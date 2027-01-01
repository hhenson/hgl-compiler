//! The test runner: decides which cases a program holds and whether each
//! passes.
//!
//! ```text
//! (parser) --> syntax trees ---+
//!                              +--[run]--> report: each case and its outcome
//! lexer and parser diagnostics-+     |
//!                                    +-- calls the analyser, once for the
//!                                        program and once for each case
//! ```
//!
//! The runner is not a stage of the pipeline: it drives the stages. A
//! program holds two kinds of case (TST-15):
//!
//! * an **executable** case is a named test. Running one needs a target
//!   and a host to run the written program on, which the runner knows
//!   nothing of: it hands the tests to an [`Executor`], and lists them
//!   as not run when it is given none;
//! * a **rejection** case is a declaration, import or test that is
//!   expected to be rejected, marked with `# expect-error` annotations
//!   (TST-12). The runner checks these now.
//!
//! # How a rejection case is checked (TST-13)
//!
//! 1. `annotation` reads every `# expect-error` comment.
//! 2. `owner` finds the item each applies to: its *owner*.
//! 3. The program is analysed with every owner left out. What is left,
//!    the *surviving* source, must be accepted. An error of the lexer or
//!    parser is an owner's when it is inside that owner, and the
//!    surviving source's otherwise.
//! 4. For each owner, the program is analysed again with that owner put
//!    back. Every error then reported must be one an annotation expects,
//!    by category, code, file and line, and every annotation must be met
//!    by one error.
//!
//! The owner is put back and nothing else is changed: "no stubs or
//! placeholder overloads are inserted".

mod annotation;
mod checked;
mod discovery;
mod owner;
mod site;

pub use discovery::{RejectionSource, inventory, rejection_identities, rejection_sources};
pub use site::{CaseSite, Place};

use std::collections::{HashMap, HashSet};

use hgl_analyser::denied::{self, Denied};
use hgl_analyser::{Kept, ParsedFile, Program, analyse_for_rejections};
use hgl_diagnostics::{Diagnostic, Diagnostics, Location, Severity};
use hgl_parser::SyntaxNode;
use hgl_source::{FileId, SourceFile, SourceMap};
use serde::{Deserialize, Serialize};

pub use annotation::Expectation;
use annotation::{MatchRegion, match_line};
pub use checked::{Analysis, Checked, check_program, open_calls, surviving_program};
use discovery::Discovery;
use owner::file_owner;

/// Why no executable case is run when the run is given no
/// [`Executor`].
pub const NO_TARGET: &str = "no target was given to run a test on";

/// What runs executable cases: a target, and the host it runs a
/// program on. The runner knows no target; whoever starts a run gives
/// it one.
pub trait Executor {
    /// Runs the named tests `tests` of `program`, each given as
    /// `module.path::name`, and gives the outcome of each in the order
    /// asked. `program` is the surviving source, analysed and accepted.
    ///
    /// An outcome is [`Outcome::Passed`], [`Outcome::FailedRun`] or
    /// [`Outcome::NotRun`]. A test given no outcome is counted as not
    /// run.
    fn execute(&mut self, program: &Program, tests: &[String]) -> Vec<Outcome>;
}

/// Which cases to run (TST-14).
#[derive(Debug, Clone, Default)]
pub struct Selection {
    /// Names of tests, as `name` or `module.path::name`. When empty,
    /// every name is selected. Declaration and import rejection cases
    /// are independent of this filter.
    pub tests: Vec<String>,
    /// Select no executable case: a rejection-only run (TST-15).
    pub rejections_only: bool,
    /// Select the integration tests too (TST-17): "An integration test
    /// is run only when it is asked for; a run of a module's tests
    /// leaves it out." One that `tests` names is asked for as well.
    pub integration: bool,
    /// Select integration tests, their rejection cases, and declaration-owned cases.
    pub integration_only: bool,
    /// Display names of source files in the selected paths. `None` means
    /// there is no path filter. An empty set selects no cases.
    pub source_files: Option<HashSet<String>>,
}

impl Selection {
    /// Whether a named test is selected (TST-14, TST-17).
    pub fn selects(&self, test: &str, integration: bool) -> bool {
        if self.integration_only && !integration {
            return false;
        }
        let named = self.tests.iter().any(|selector| matches(selector, test));
        named
            || (self.tests.is_empty()
                && (!integration || self.integration || self.integration_only))
    }

    /// Whether a case satisfies the source, name and kind filters.
    pub fn selects_case(
        &self,
        identity: &str,
        kind: CaseKind,
        selection: CaseSelection,
        file: &str,
    ) -> bool {
        if (self.rejections_only && kind == CaseKind::Executable)
            || self
                .source_files
                .as_ref()
                .is_some_and(|files| !files.contains(file))
        {
            return false;
        }
        match selection {
            // TST-14: declaration-owned cases always run within the selected paths.
            CaseSelection::Always => true,
            // TST-17: a rejection case follows the kind of its owning test.
            CaseSelection::Named { integration } => self.selects(identity, integration),
        }
    }

    /// Any selectors that name neither an executable nor a rejection test.
    pub fn unknown(&self, names: &[&str]) -> Vec<Problem> {
        self.tests
            .iter()
            .filter(|selector| !names.iter().any(|name| matches(selector, name)))
            .map(|selector| Problem {
                at: None,
                message: format!("no test is named `{selector}` (TST-14)"),
            })
            .collect()
    }
}

fn matches(selector: &str, test: &str) -> bool {
    // Module paths are dot-separated and contain no `::`, so the first `::`
    // separates the module path from the test's bare name (TST-14, SDOC-9).
    selector == test
        || test
            .split_once("::")
            .is_some_and(|(_, name)| name == selector)
}

/// Something that stops a run before any case is checked (TST-14):
/// invalid metadata, an annotation nothing can own, an unknown selector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// Where it is, when it is in a source file.
    pub at: Option<Location>,
    /// What is wrong.
    pub message: String,
}

impl Problem {
    /// A problem at a place in a source file.
    pub(crate) fn at(at: Location, message: impl Into<String>) -> Problem {
        Problem {
            at: Some(at),
            message: message.into(),
        }
    }
}

/// The two kinds of case (TST-15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaseKind {
    /// A named test, to be run.
    #[serde(alias = "Executable")]
    Executable,
    /// A declaration, import or test expected to be rejected.
    #[serde(alias = "Rejection")]
    Rejection,
}

/// What became of a case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// It passed.
    Passed,
    /// A rejection case whose errors and annotations do not match one to
    /// one (TST-13).
    Failed {
        /// Annotations no error met.
        missing: Vec<Expectation>,
        /// Errors no annotation expects.
        unexpected: Vec<Diagnostic>,
    },
    /// An executable case that ran and did not pass: an assertion did
    /// not hold or an error escaped, with what the target said of it.
    FailedRun(String),
    /// It was selected and could not be run, with the reason.
    NotRun(String),
}

/// One selected case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case {
    /// What names the case (TST-15): `module.path::name` for a test; the
    /// file, the line the owner starts on and a few words for it
    /// otherwise.
    pub identity: String,
    /// The written identity and place, also kept across a native build.
    pub site: CaseSite,
    /// The source where the case is written, including an example's comment.
    pub file: FileId,
    /// Its kind.
    pub kind: CaseKind,
    /// Whether this case can be selected by name and is an integration test.
    /// Declaration- and import-owned cases ignore named selectors.
    pub selection: CaseSelection,
    /// What became of it.
    pub outcome: Outcome,
    /// For a rejection case, the errors its annotations met (TST-13):
    /// what a command that checks or builds the program reports as
    /// expected. Empty for an executable case.
    pub expected: Vec<Diagnostic>,
}

/// How a case is selected after discovery (TST-14, TST-17).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaseSelection {
    /// A declaration- or import-owned rejection independent of name filters.
    Always,
    /// A named executable or rejection test.
    Named {
        /// Whether it must be asked for as an integration test.
        integration: bool,
    },
}

/// The result of a run.
#[derive(Debug, Clone, Default)]
pub struct Report {
    /// Problems that prevent any case from being checked (TST-14).
    pub problems: Vec<Problem>,
    /// Diagnostics of the surviving source, with rejection owners omitted.
    /// Errors prevent case checking under TST-14, and warnings are reported.
    pub surviving: Diagnostics,
    /// The selected cases, rejection cases first, each in source order.
    pub cases: Vec<Case>,
}

impl Report {
    /// True when the run was stopped before any case was checked.
    pub fn prevented(&self) -> bool {
        !self.problems.is_empty() || self.surviving.has_errors()
    }

    /// How many cases of `kind` have an outcome that `test` accepts.
    pub fn count(&self, kind: CaseKind, test: impl Fn(&Outcome) -> bool) -> usize {
        self.cases
            .iter()
            .filter(|case| case.kind == kind && test(&case.outcome))
            .count()
    }

    /// TST-15: "Success requires every selected executable and required
    /// rejection case to pass." A run that was stopped did not succeed.
    /// A run with no cases succeeds and is evidence of nothing.
    pub fn succeeded(&self) -> bool {
        !self.prevented()
            && self
                .cases
                .iter()
                .all(|case| case.outcome == Outcome::Passed)
    }
}

/// True when an `# expect-error` annotation applies to the file's
/// `module` or `application` line so that the whole file owns a
/// rejection case (TST-18, TST-19).
///
/// The driver uses this for every command that leaves rejection owners
/// out (`check`, `doc`, `emit`, `test`, `build`, `run`), so an annotated
/// `module core` file does not suppress the compiler-supplied mandatory
/// Core module for surviving files (UNIT-11, TST-13).
pub fn file_owns_case(source: &SourceFile, file: FileId, root: &SyntaxNode) -> bool {
    let Some((_, header_lines)) = file_owner(source, file, root) else {
        return false;
    };
    let mut ignored = Vec::new();
    let (expectations, _) = annotation::read(source, file, root, &mut ignored);
    expectations
        .iter()
        .any(|expectation| header_lines.contains(&expectation.line))
}

/// Runs the selected cases of a program.
///
/// `files` are the program's parsed files, with nothing left out, and
/// `front_end` holds what the lexer and parser reported for them.
/// `kept` is the core that the analyses share (UNIT-11). `executor` runs
/// the executable cases; with none, they are listed and not run.
pub fn run(
    sources: &SourceMap,
    files: &[ParsedFile],
    kept: &Kept,
    front_end: &Diagnostics,
    selection: &Selection,
    executor: Option<&mut dyn Executor>,
) -> Report {
    let PreparedRun {
        mut report,
        program,
        ..
    } = prepare(sources, files, kept, front_end, selection, &[]);
    if let (Some(executor), Some(program)) = (executor, program) {
        let chosen: Vec<_> = report
            .cases
            .iter_mut()
            .filter(|case| case.kind == CaseKind::Executable)
            .collect();
        if !chosen.is_empty() {
            let names: Vec<_> = chosen.iter().map(|case| case.identity.clone()).collect();
            let mut outcomes = executor.execute(&program, &names).into_iter();
            for case in chosen {
                case.outcome = outcomes.next().unwrap_or_else(|| {
                    Outcome::NotRun("the target gave it no outcome".to_string())
                });
            }
        }
    }
    report
}

/// A rejection owner's selectable identity, before it is judged (TST-14, TST-17).
#[derive(Deserialize, Serialize)]
pub struct RejectionOwner {
    /// Its printed identity, including the qualified name for a test.
    pub identity: String,
    /// The owner's source file.
    pub file: String,
    /// What selects the owner.
    pub selection: CaseSelection,
}

impl RejectionOwner {
    /// Whether this run asks to judge the owner.
    pub fn selected(&self, selection: &Selection) -> bool {
        selection.selects_case(
            &self.identity,
            CaseKind::Rejection,
            self.selection,
            &self.file,
        )
    }
}

/// A checked test run before its executable cases are handed to a target.
pub struct PreparedRun {
    /// Rejection outcomes and the selected executable cases.
    pub report: Report,
    /// The surviving program, if it was accepted and the selection is valid.
    pub program: Option<Program>,
    /// The selectable owners of the complete inventory, independent of outcomes.
    pub rejection_owners: Vec<RejectionOwner>,
    /// Warnings from restored owners, kept separately for reusable inventories.
    pub rejection_warnings: Diagnostics,
    /// Whether unknown selectors alone prevented the run.
    pub unknown_selectors: bool,
}

/// Checks the surviving program and its selected rejections, and lists
/// executable cases before running a target. What the checks of `denied`
/// report rejects the surviving source.
pub fn prepare(
    sources: &SourceMap,
    files: &[ParsedFile],
    kept: &Kept,
    front_end: &Diagnostics,
    selection: &Selection,
    denied: &[Denied],
) -> PreparedRun {
    let mut prepared = prepare_cases(
        sources,
        files,
        kept,
        front_end,
        Some(selection),
        denied,
        false,
    );
    for warning in prepared.rejection_warnings.as_slice() {
        prepared.report.surviving.emit(warning.clone());
    }
    prepared.rejection_warnings = Diagnostics::new();
    prepared
}

/// Validates names against the full inventory and judges selected rejection
/// owners. Lists every executable so a native build can serve later selections.
pub fn prepare_all(
    sources: &SourceMap,
    files: &[ParsedFile],
    kept: &Kept,
    front_end: &Diagnostics,
    selection: &Selection,
    denied: &[Denied],
) -> PreparedRun {
    prepare_cases(
        sources,
        files,
        kept,
        front_end,
        Some(selection),
        denied,
        true,
    )
}

/// Checks every rejection owner for a build with tests and lists all executables.
pub fn prepare_build(
    sources: &SourceMap,
    files: &[ParsedFile],
    kept: &Kept,
    front_end: &Diagnostics,
    denied: &[Denied],
) -> PreparedRun {
    prepare_cases(sources, files, kept, front_end, None, denied, true)
}

fn prepare_cases(
    sources: &SourceMap,
    files: &[ParsedFile],
    kept: &Kept,
    front_end: &Diagnostics,
    selection: Option<&Selection>,
    denied: &[Denied],
    complete: bool,
) -> PreparedRun {
    // 1. The annotations, diagnostic match regions, and 2. what can own them.
    let discovery = Discovery::of(sources, files, front_end);
    let mut report = Report {
        problems: discovery.problems.clone(),
        ..Report::default()
    };
    for diagnostic in discovery.surviving_front_end.as_slice() {
        report.surviving.emit(diagnostic.clone());
    }

    // 3. The surviving source: every owner left out (TST-13, TST-18).
    let mut surviving = Diagnostics::new();
    let surviving_files = discovery.without(files, None);
    let (program, checks) = analyse_for_rejections(&surviving_files, kept, &mut surviving);
    report
        .problems
        .extend(discovery.unaccepted_codes(files, kept, &program));
    // Asked whatever else is wrong, so that every call is reported.
    denied::check(&program, denied, &mut surviving);
    for diagnostic in surviving.as_slice() {
        report.surviving.emit(diagnostic.clone());
    }

    // The tests there are to select: those of the surviving source, to
    // run, and those that own a rejection case.
    let executable: Vec<_> = program
        .modules
        .iter()
        .flat_map(|module| {
            module.tests.iter().map(|test| {
                (
                    format!("{}::{}", module.path, test.name),
                    &module.path,
                    test,
                )
            })
        })
        .collect();
    let rejected_tests = discovery.rejected_tests(sources);

    // TST-14: "Unknown selectors reject."
    let names: Vec<_> = executable
        .iter()
        .map(|(identity, _, _)| identity)
        .chain(rejected_tests.iter())
        .map(String::as_str)
        .collect();
    let unknown = selection.map_or_else(Vec::new, |selection| selection.unknown(&names));
    let unknown_selectors = !report.prevented() && !unknown.is_empty();
    report.problems.extend(unknown);
    // TST-14: "Invalid metadata, ambiguous boundaries, or surviving-source
    // errors prevent execution."
    if report.prevented() {
        report.surviving.sort_by_location();
        return PreparedRun {
            report,
            program: None,
            rejection_owners: Vec::new(),
            rejection_warnings: Diagnostics::new(),
            unknown_selectors,
        };
    }

    // 4. Each rejection case: its owner put back, alone (TST-13).
    let mut chosen = Vec::new();
    let mut rejection_owners = Vec::new();
    for &owner in &discovery.owning {
        let entry = RejectionOwner {
            identity: discovery.identity(sources, owner),
            file: sources.file(discovery.file(owner)).name().to_owned(),
            selection: discovery.selection(owner),
        };
        if selection.is_none_or(|selection| entry.selected(selection)) {
            chosen.push(owner);
        }
        if complete {
            rejection_owners.push(entry);
        }
    }
    // The surviving source has no error for a case to be judged by here.
    let found = discovery.check_cases(sources, files, &chosen, &checks, &surviving);
    let mut rejection_warnings = Diagnostics::new();
    for warning in found.warnings {
        rejection_warnings.emit(warning);
    }
    for (owner, outcome, expected) in found.outcomes {
        report.cases.push(Case {
            identity: discovery.identity(sources, owner),
            site: discovery.site(sources, owner),
            file: discovery.file(owner),
            kind: CaseKind::Rejection,
            selection: discovery.selection(owner),
            outcome,
            expected,
        });
    }

    // The executable cases will be run by the target where one is named.
    for (identity, module, test) in executable {
        let case_selection = CaseSelection::Named {
            integration: test.integration,
        };
        if complete
            || selection.is_some_and(|selection| {
                selection.selects_case(
                    &identity,
                    CaseKind::Executable,
                    case_selection,
                    sources.file(test.at.file).name(),
                )
            })
        {
            report.cases.push(Case {
                identity,
                site: CaseSite {
                    module: module.clone(),
                    name: test.name.clone(),
                    place: Place::new(sources, test.at.file, test.at.span.start),
                },
                file: test.at.file,
                kind: CaseKind::Executable,
                selection: case_selection,
                outcome: Outcome::NotRun(NO_TARGET.to_string()),
                expected: Vec::new(),
            });
        }
    }
    PreparedRun {
        report,
        program: Some(program),
        rejection_owners,
        rejection_warnings,
        unknown_selectors,
    }
}

/// TST-13, ERR-1: only errors take part in rejection-case matching.
fn errors(diagnostics: &Diagnostics) -> impl Iterator<Item = &Diagnostic> {
    diagnostics
        .as_slice()
        .iter()
        .filter(|diagnostic| diagnostic.severity == Severity::Error)
}

/// TST-13: an error meets an annotation when category, code, file and
/// matched line are the same. The matched line is that of the first
/// character of its primary range (the EOF position's line for an EOF
/// error), moved to the opening line when inside a text block or block
/// or documentation comment, or to the declaration's line when inside a
/// declaration's documentation comment that TST-12 redirects there. A
/// code local to this compiler meets none.
fn meets(
    sources: &SourceMap,
    match_regions: &HashMap<FileId, Vec<MatchRegion>>,
    diagnostic: &Diagnostic,
    expectation: &Expectation,
) -> bool {
    let file = diagnostic.primary.file;
    let regions = match_regions.get(&file).map_or(&[][..], Vec::as_slice);
    diagnostic.code.is_catalogued()
        && diagnostic.category == expectation.category
        && diagnostic.code.as_str() == expectation.code
        && file == expectation.at.file
        && match_line(sources.file(file), regions, diagnostic.primary.span.start)
            == expectation.line
}

/// Reads source text for the unit tests of this crate's modules.
#[cfg(test)]
mod test_support {
    use hgl_analyser::ParsedFile;
    use hgl_diagnostics::Diagnostics;
    use hgl_lexer::{lex, literal};
    use hgl_parser::documentation::parse_examples;
    use hgl_parser::{Entry, Limits, parse};
    use hgl_source::SourceMap;

    /// A program of one file, `m.hgl`, with its examples' diagnostics
    /// kept apart, as a production build reads it (SDOC-6).
    pub(crate) struct Parsed {
        pub sources: SourceMap,
        pub files: Vec<ParsedFile>,
        /// What the lexer and parser reported for the file.
        pub front_end: Diagnostics,
        /// What the parser reported for its documentation examples.
        pub examples: Diagnostics,
    }

    impl Parsed {
        /// Lexes and parses `text`.
        pub(crate) fn of(text: &str) -> Parsed {
            let mut sources = SourceMap::new();
            let file = sources.add("m.hgl", text).unwrap();
            let limits = Limits::default();
            let mut front_end = Diagnostics::new();
            let tokens = lex(&sources, file, &mut front_end);
            literal::validate_literals(&sources, file, &tokens, &mut front_end);
            let entry = Entry::SourceFile;
            let tree = parse(&sources, file, &tokens, entry, limits, &mut front_end);
            let mut parsed = ParsedFile::new(file, &tree).with_source(sources.file(file).clone());
            let mut examples = Diagnostics::new();
            parsed.examples = parse_examples(&sources, file, &parsed.root, limits, &mut examples);
            Parsed {
                sources,
                files: vec![parsed],
                front_end,
                examples,
            }
        }
    }
}

#[cfg(test)]
mod selector_tests {
    use super::matches;

    /// TST-14, SDOC-9: a module path has no `::`, so splitting at the first
    /// `::` lets bare and qualified selectors match error-code examples whose
    /// code contains `::`, while rejecting the trailing fragment alone.
    #[test]
    fn selector_matching_preserves_embedded_separators_in_test_names() {
        let identity = "examples.orders::[error desk::lot]#example-1";
        assert!(matches(identity, identity));
        assert!(matches("[error desk::lot]#example-1", identity));
        assert!(!matches("lot]#example-1", identity));
        assert!(!matches("desk::lot]#example-1", identity));
    }
}

#[cfg(test)]
mod selection_tests {
    //! Count restored owners at the boundary between inventory and judging.

    use super::*;
    use crate::discovery::OWNERS_SENT;

    #[test]
    fn full_inventory_judges_only_selected_owners() {
        // TST-14, TST-17: inventory includes names that the current run excludes.
        let run = |control: &str, selection: &Selection| {
            let text = format!(
                r#"module m
test unit {{ assert true }}
integration_test live {{
    # expect-error(type, "type.mismatch")
    assert true
}}
{control}"#
            );
            let parsed = test_support::Parsed::of(&text);
            OWNERS_SENT.set(usize::MAX);
            prepare_all(
                &parsed.sources,
                &parsed.files,
                &Kept::new(),
                &parsed.front_end,
                selection,
                &[],
            )
        };

        let default = run("", &Selection::default());
        assert_eq!(OWNERS_SENT.get(), 0);
        assert_eq!(default.rejection_owners[0].identity, "m::live");
        assert_eq!(default.report.cases.len(), 1);
        assert_eq!(default.report.cases[0].identity, "m::unit");

        let selection = Selection {
            tests: vec!["live".into()],
            ..Selection::default()
        };
        let selected = run("", &selection);
        assert_eq!(OWNERS_SENT.get(), 1);
        assert!(matches!(&selected.report.cases[0].outcome,
            Outcome::Failed { missing, unexpected } if missing.len() == 1 && unexpected.is_empty()));
        assert_eq!(selected.report.cases[1].identity, "m::unit");

        let control = "# expect-error(type, \"type.mismatch\")\nconst fn wrong() -> i64 => true\n";
        let declaration = run(control, &Selection::default());
        assert_eq!(OWNERS_SENT.get(), 1);
        assert_eq!(declaration.report.cases[0].outcome, Outcome::Passed);

        let unknown = Selection {
            tests: vec!["absent".into()],
            ..Selection::default()
        };
        assert!(run(control, &unknown).report.prevented());
        assert_eq!(OWNERS_SENT.get(), usize::MAX);
    }
}
