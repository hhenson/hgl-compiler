//! Prints diagnostics and outcomes shared by CLI and target commands.

use crate::case_results::write_results;
use crate::outln;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;
use std::sync::OnceLock;

use hgl_analyser::{CallableLimits, Program};
use hgl_diagnostics::{Diagnostic, Diagnostics, Severity, render};
use hgl_lower::Limits;
use hgl_runner::{CaseKind, Problem, Report};
use hgl_source::SourceMap;
use serde::{Deserialize, Serialize};

use crate::case_outcome::{CaseOutcome, Status};
use crate::progress;
use crate::{EXIT_FAILED, EXIT_REJECTED};

/// Extra CLI advice for one diagnostic. Like the progress sink, it applies
/// to the single command in this process, including its target driver.
type Hint = fn(&SourceMap, &Diagnostic) -> Option<&'static str>;

static HINT: OnceLock<Hint> = OnceLock::new();

/// Installs advice for diagnostics of this invocation (LIB-14).
pub fn install_hint(hint: Hint) {
    let _ = HINT.set(hint);
}

/// The first applicable hint, with the index of its diagnostic. A
/// repeated error needs the advice only once.
pub fn hint(sources: &SourceMap, diagnostics: &Diagnostics) -> Option<(usize, &'static str)> {
    let advise = HINT.get()?;
    diagnostics
        .as_slice()
        .iter()
        .enumerate()
        .find_map(|(index, diagnostic)| advise(sources, diagnostic).map(|message| (index, message)))
}

fn print_diagnostics(sources: &SourceMap, diagnostics: &Diagnostics) -> std::io::Result<()> {
    render::to_stderr(sources, diagnostics)?;
    if let Some((_, message)) = hint(sources, diagnostics) {
        eprintln!("hgl: {message}");
    }
    Ok(())
}

/// Prints the diagnostics, in source order, and gives the exit status
/// they call for.
pub fn report(sources: &SourceMap, mut diagnostics: Diagnostics) -> ExitCode {
    // The stages report in their own order; show them in source order.
    diagnostics.sort_by_location();
    progress::diagnostics(diagnostics.as_slice().len());
    if let Err(error) = print_diagnostics(sources, &diagnostics) {
        eprintln!("hgl: cannot write diagnostics: {error}");
        return ExitCode::from(EXIT_FAILED);
    }
    if diagnostics.has_errors() {
        ExitCode::from(EXIT_REJECTED)
    } else {
        ExitCode::SUCCESS
    }
}

/// A successful check's warnings, rendered with source locations for reuse
/// when the build can skip analysis (TIME-3, ERR-1).
#[derive(Default, Deserialize, Serialize)]
pub struct Warnings {
    count: usize,
    text: String,
    // Each rendered warning's file, source position and byte range in text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    positions: Vec<WarningPosition>,
}

#[derive(Deserialize, Serialize)]
struct WarningPosition {
    file: usize,
    source: u32,
    start: usize,
    end: usize,
}

impl Warnings {
    /// Captures warnings in source order while the checked source is available.
    pub fn new(sources: &SourceMap, diagnostics: &Diagnostics) -> Self {
        let mut diagnostics = diagnostics.clone();
        debug_assert!(!diagnostics.has_errors());
        diagnostics.sort_by_location();
        let mut text = String::new();
        let positions = diagnostics
            .as_slice()
            .iter()
            .map(|diagnostic| {
                let start = text.len();
                render::append(sources, diagnostic, &mut text);
                WarningPosition {
                    file: diagnostic.primary.file.index(),
                    source: diagnostic.primary.span.start,
                    start,
                    end: text.len(),
                }
            })
            .collect();
        Self {
            count: diagnostics.len(),
            text,
            positions,
        }
    }

    /// Captures the warnings of a lowered program: the analyser's and
    /// lowering's own (ERR-10, MESH-10). An error of lowering is not shown
    /// here: the test or the application that it blocks reports it (RUN-2).
    pub fn lowered(sources: &SourceMap, diagnostics: &Diagnostics) -> Self {
        let mut warnings = Diagnostics::new();
        for diagnostic in diagnostics.as_slice() {
            if diagnostic.severity == Severity::Warning {
                warnings.emit(diagnostic.clone());
            }
        }
        Self::new(sources, &warnings)
    }

    /// Captures the warnings of a program that no target goes on to write.
    /// `analysed` is what its check reported; lowering is asked for its own
    /// under the command's `limits` (FN-17, CTRL-5).
    pub fn checked_under(
        sources: &SourceMap,
        program: &Program,
        analysed: &Diagnostics,
        limits: &Limits,
    ) -> Self {
        let mut diagnostics = analysed.clone();
        hgl_lower::limits::check(program, limits, &mut diagnostics);
        Self::lowered(sources, &diagnostics)
    }

    /// [`Warnings::checked_under`] with the two limits apart, for the callers
    /// that still take them from a target.
    pub fn checked(
        sources: &SourceMap,
        program: &Program,
        analysed: &Diagnostics,
        limits: CallableLimits,
        passes: usize,
    ) -> Self {
        let limits = Limits {
            callable: limits,
            returning_passes: passes,
        };
        Self::checked_under(sources, program, analysed, &limits)
    }

    /// Reports these warnings and restored-owner warnings in source order.
    pub fn show_with(&self, owners: &Self) -> Result<(), ExitCode> {
        if owners.count == 0 {
            return self.show();
        }
        let mut ordered: Vec<_> = [(self, &self.positions), (owners, &owners.positions)]
            .into_iter()
            .flat_map(|(warnings, positions)| {
                positions.iter().filter_map(move |position| {
                    warnings
                        .text
                        .get(position.start..position.end)
                        .map(|text| ((position.file, position.source), text))
                })
            })
            .collect();
        if ordered.len() != self.count + owners.count {
            // Older stamps recorded only the rendered text.
            self.show()?;
            return owners.show();
        }
        ordered.sort_by_key(|&(position, _)| position);
        let text: String = ordered.into_iter().map(|(_, text)| text).collect();
        Self {
            count: self.count + owners.count,
            text,
            positions: Vec::new(),
        }
        .show()
    }

    /// Reports captured warnings to stderr and adds them to the summary.
    pub fn show(&self) -> Result<(), ExitCode> {
        if self.count == 0 {
            return Ok(());
        }
        progress::diagnostics(self.count);
        io::stderr()
            .lock()
            .write_all(self.text.as_bytes())
            .map_err(|error| {
                let _ = writeln!(
                    io::stderr().lock(),
                    "hgl: cannot write diagnostics: {error}"
                );
                ExitCode::from(EXIT_FAILED)
            })
    }
}

/// Prints runner selection and preparation problems.
pub fn write_problems(sources: &SourceMap, problems: &[Problem]) {
    progress::end();
    for problem in problems {
        match problem.at {
            Some(at) => {
                let source = sources.file(at.file);
                eprintln!(
                    "{}:{}: {}",
                    source.name(),
                    source.line_col(at.span.start),
                    problem.message
                );
            }
            None => eprintln!("hgl: {}", problem.message),
        }
    }
}

/// Prints problems that prevented running a test selection.
pub fn print_problems(sources: &SourceMap, problems: &[Problem]) -> ExitCode {
    write_problems(sources, problems);
    outln!("no case was run");
    ExitCode::from(EXIT_REJECTED)
}

/// Reports what stopped test preparation before any case (TST-14).
pub fn print_test_prevention(sources: &SourceMap, report: &Report, summary: bool) -> ExitCode {
    write_problems(sources, &report.problems);
    progress::diagnostics(report.surviving.as_slice().len());
    if let Err(error) = print_diagnostics(sources, &report.surviving) {
        eprintln!("hgl: cannot write diagnostics: {error}");
        return ExitCode::from(EXIT_FAILED);
    }
    if summary {
        outln!("no case was run");
    }
    ExitCode::from(EXIT_REJECTED)
}

/// TST-14, TST-15: after the runner validated the selectors, a selection
/// with no executable needs only the rejection outcomes already computed.
/// Leave the complete inventory intact when a target still needs it.
/// `warn` shows the program's warnings before the outcomes, given what the
/// analyser reported. It is called only where the selection ends here: a
/// target that goes on shows them once it has lowered the program.
pub fn checked_selection(
    sources: &SourceMap,
    report: &mut Report,
    selection: &hgl_runner::Selection,
    json: Option<&Path>,
    warn: impl FnOnce(&Diagnostics) -> Result<(), ExitCode>,
) -> Option<ExitCode> {
    if report.prevented() {
        return Some(print_report(sources, report, None));
    }
    let selected = |case: &hgl_runner::Case| {
        selection.selects_case(
            &case.identity,
            case.kind,
            case.selection,
            &case.site.place.file,
        )
    };
    if report
        .cases
        .iter()
        .any(|case| case.kind == CaseKind::Executable && selected(case))
    {
        return None;
    }
    if let Err(status) = warn(&report.surviving) {
        return Some(status);
    }
    report.cases.retain(selected);
    Some(if report.cases.is_empty() {
        print_empty_test_selection(selection.source_files.is_some(), json)
    } else {
        print_report(sources, report, json)
    })
}

/// Prints the outcome of a checked test selection.
pub fn print_report(sources: &SourceMap, report: &Report, json: Option<&Path>) -> ExitCode {
    if report.prevented() {
        return print_test_prevention(sources, report, true);
    }
    let outcomes: Vec<_> = report
        .cases
        .iter()
        .map(|case| {
            (
                case.identity.as_str(),
                case.kind,
                CaseOutcome::from_runner(&case.outcome, sources),
            )
        })
        .collect();
    let shown = print_outcomes(&outcomes);
    write_results(
        json,
        report.cases.iter().map(|case| &case.site),
        &outcomes,
        shown,
    )
}

/// Reports an empty selection (TST-15). A path selection also gives the
/// zero counts consumed by callers that run a file or directory.
pub fn print_empty_test_selection(path_selected: bool, json: Option<&Path>) -> ExitCode {
    progress::end();
    outln!("no case was selected: this run shows nothing");
    if path_selected {
        outln!("rejection cases: 0 passed, 0 failed");
        outln!("executable cases: 0 passed, 0 failed, 0 not run");
    }
    write_results(json, std::iter::empty(), &[], ExitCode::SUCCESS)
}

/// Prints current or cached case details and their separate totals (TST-14).
pub fn print_outcomes(cases: &[(&str, CaseKind, CaseOutcome)]) -> ExitCode {
    // The phases' lines come before the outcomes.
    progress::end();
    if cases.is_empty() {
        return print_empty_test_selection(false, None);
    }
    show_outcomes(cases, |line| outln!("{line}"))
}

/// Renders the case rows and totals, one line at a time.
fn show_outcomes(
    cases: &[(&str, CaseKind, CaseOutcome)],
    mut line: impl FnMut(std::fmt::Arguments<'_>),
) -> ExitCode {
    let mut rejected = 0;
    let mut rejection_failures = 0;
    let mut passed = 0;
    let mut failed = 0;
    let mut skipped = 0;
    let all_untargeted = cases.iter().all(|(_, kind, outcome)| match outcome {
        CaseOutcome::NotRun(reason) => {
            *kind == CaseKind::Executable && reason == hgl_runner::NO_TARGET
        }
        _ => *kind == CaseKind::Rejection,
    });
    for (identity, kind, outcome) in cases {
        let label = match outcome.status() {
            Status::Passed => "passed",
            Status::Failed => "FAILED",
            Status::NotRun => "not run",
        };
        let kind_label = match kind {
            CaseKind::Rejection => "rejection",
            CaseKind::Executable => "executable",
        };
        line(format_args!("{label:<8} {kind_label:<11} {identity}"));
        match (kind, outcome.status()) {
            (CaseKind::Rejection, Status::Passed) => rejected += 1,
            (CaseKind::Rejection, Status::Failed) => rejection_failures += 1,
            (CaseKind::Executable, Status::Passed) => passed += 1,
            (CaseKind::Executable, Status::Failed) => failed += 1,
            (_, Status::NotRun) => skipped += 1,
        }
        if all_untargeted && outcome.status() == Status::NotRun {
            continue;
        }
        let Some(details) = outcome.reason() else {
            continue;
        };
        for detail in details.lines() {
            line(format_args!("    {detail}"));
        }
    }
    line(format_args!(
        "rejection cases: {rejected} passed, {rejection_failures} failed"
    ));
    if passed + failed + skipped == 0 {
        line(format_args!("executable cases: none selected"));
    } else if all_untargeted {
        line(format_args!(
            "executable cases: {skipped} not run: {}",
            hgl_runner::NO_TARGET
        ));
    } else {
        line(format_args!(
            "executable cases: {passed} passed, {failed} failed, {skipped} not run"
        ));
    }
    if rejection_failures + failed > 0 {
        ExitCode::from(EXIT_REJECTED)
    } else if skipped > 0 {
        ExitCode::from(EXIT_FAILED)
    } else {
        ExitCode::SUCCESS
    }
}

/// `1 file`, `2 files`.
pub fn count(number: usize, noun: &str) -> String {
    let plural = if number == 1 { "" } else { "s" };
    format!("{number} {noun}{plural}")
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use hgl_runner::{NO_TARGET, Outcome};

    use super::*;

    /// TST-14, TST-15: only a selection without executable work can
    /// finish from checked outcomes. Its JSON contains only selected rows.
    #[test]
    fn checked_rejections_can_finish_before_lowering() {
        use hgl_runner::{Case, CaseSelection, CaseSite, Selection};
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "module m").unwrap();
        let case = |kind| Case {
            identity: "m::t".into(),
            site: CaseSite::default(),
            file,
            kind,
            selection: CaseSelection::Named { integration: false },
            outcome: Outcome::Passed,
            expected: Vec::new(),
        };
        let mut report = Report {
            cases: vec![case(CaseKind::Rejection), case(CaseKind::Executable)],
            ..Report::default()
        };
        let mut selection = Selection::default();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("report.json");
        // The target shows the warnings of a run that goes on.
        let unasked = |_: &Diagnostics| -> Result<(), ExitCode> { panic!("the run goes on") };
        assert!(
            checked_selection(&sources, &mut report, &selection, Some(&path), unasked).is_none()
        );
        assert_eq!(report.cases.len(), 2);
        assert!(!path.exists());
        selection.rejections_only = true;
        let mut warned = false;
        let warn = |_: &Diagnostics| {
            warned = true;
            Ok(())
        };
        assert_eq!(
            checked_selection(&sources, &mut report, &selection, Some(&path), warn),
            Some(ExitCode::SUCCESS)
        );
        assert!(warned);
        let rows: Vec<crate::case_results::CaseResult> =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].kind, CaseKind::Rejection);
    }

    /// ERR-1, ERR-10: a lowered program's warnings are kept, and an error of
    /// lowering is left to what it blocks.
    #[test]
    fn lowered_warnings_leave_the_errors_out() {
        use hgl_diagnostics::{Category, Code, Location};
        use hgl_source::Span;
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "module m").unwrap();
        let at = Location::new(file, Span::empty(0));
        let code = || Code::Local("test.code");
        let mut diagnostics = Diagnostics::new();
        diagnostics.emit(Diagnostic::error(Category::Build, code(), at, "blocked"));
        diagnostics.emit(Diagnostic::warning(Category::Type, code(), at, "dropped"));
        let warnings = Warnings::lowered(&sources, &diagnostics);
        assert_eq!(warnings.count, 1);
        assert!(warnings.text.contains("dropped"), "{}", warnings.text);
        assert!(!warnings.text.contains("blocked"), "{}", warnings.text);
    }

    /// ERR-10: lowering's warning of a dropped call is shown after what the
    /// check reported, with the limits in one value and with them apart.
    #[test]
    fn checked_warnings_are_lowerings_too() {
        use hgl_analyser::ParsedFile;
        use hgl_parser::{Entry, parse};
        let text = "module m\nfn charge(x: i64) -> i64 { when { return x + 1 } }\n\
                    fn invoice(x: i64) -> i64 {\n    charge(x)\n    return x\n}\n";
        let mut sources = SourceMap::new();
        let mut analysed = Diagnostics::new();
        let mut files = Vec::new();
        for (name, text) in [("m.hgl", text)]
            .into_iter()
            .chain(hgl_analyser::CORE_FILES)
        {
            let file = sources.add(name, text).unwrap();
            let tokens = hgl_lexer::lex(&sources, file, &mut analysed);
            let entry = Entry::SourceFile;
            let limits = hgl_parser::Limits::DEFAULT;
            let tree = parse(&sources, file, &tokens, entry, limits, &mut analysed);
            files.push(ParsedFile::new(file, &tree).with_source(sources.file(file).clone()));
        }
        let program = hgl_analyser::analyse(&files, &mut analysed);
        assert!(analysed.is_empty(), "{analysed:?}");
        let limits = Limits::default();
        let warnings = Warnings::checked_under(&sources, &program, &analysed, &limits);
        assert_eq!(warnings.count, 1, "{}", warnings.text);
        assert!(warnings.text.contains("statement.no_effect"));
        let (callable, passes) = (limits.callable, limits.returning_passes);
        let apart = Warnings::checked(&sources, &program, &analysed, callable, passes);
        assert_eq!(apart.text, warnings.text);
    }

    /// TST-14 and TST-15: mixed outcomes keep the reason with each case.
    #[test]
    fn mixed_reports_keep_each_explanation() {
        for (outcome, label, status) in [
            (Outcome::NotRun(NO_TARGET.into()), "not run", EXIT_FAILED),
            (
                Outcome::FailedRun(NO_TARGET.into()),
                "FAILED",
                EXIT_REJECTED,
            ),
        ] {
            let cases = [
                ("m::first", CaseKind::Executable, CaseOutcome::Passed),
                (
                    "m::second",
                    CaseKind::Executable,
                    CaseOutcome::from_runner(&outcome, &SourceMap::new()),
                ),
                (
                    "m::third",
                    CaseKind::Executable,
                    CaseOutcome::NotRun("the target gave it no outcome".into()),
                ),
            ];
            let mut output = String::new();
            assert_eq!(
                show_outcomes(&cases, |line| writeln!(output, "{line}").unwrap()),
                ExitCode::from(status)
            );
            assert!(
                output.contains(&format!(
                    "{label:<8} executable  m::second\n    {NO_TARGET}\n"
                )),
                "{output}"
            );
            assert!(
                output
                    .contains("not run  executable  m::third\n    the target gave it no outcome\n"),
                "{output}"
            );
        }
    }

    /// An untargeted run shares one reason across all executable cases.
    #[test]
    fn all_untargeted_cases_share_one_explanation() {
        let cases = [
            (
                "m::first",
                CaseKind::Executable,
                CaseOutcome::NotRun(NO_TARGET.into()),
            ),
            (
                "m::second",
                CaseKind::Executable,
                CaseOutcome::NotRun(NO_TARGET.into()),
            ),
        ];
        let mut output = String::new();
        assert_eq!(
            show_outcomes(&cases, |line| writeln!(output, "{line}").unwrap()),
            ExitCode::from(EXIT_FAILED)
        );
        assert_eq!(output.matches(NO_TARGET).count(), 1);
        assert!(output.contains(&format!("executable cases: 2 not run: {NO_TARGET}\n")));
    }
}
