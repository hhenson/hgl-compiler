//! Helpers shared by the test files of this directory.
//!
//! Cargo compiles each file directly under `tests/` as a program of its
//! own. A file in a subdirectory is not one; the test files pull this one
//! in with `mod common;`.

// Each test file uses some of these helpers and not others; without this,
// every unused one would be a warning in that file's build.
#![allow(dead_code)]

use hgl_analyser::{Kept, ParsedFile};
use hgl_diagnostics::{Diagnostics, Severity};
use hgl_lexer::{lex, literal};
use hgl_parser::{Entry, Limits, parse};
use hgl_runner::{
    Analysis, CaseKind, Checked, Executor, Outcome, Report, Selection, check_program, run,
};
use hgl_source::SourceMap;

/// A run, reduced to lines that tests compare.
pub struct Ran {
    /// The report itself.
    pub report: Report,
    /// One line for each case, `outcome kind identity`, and under a
    /// failed one a line for each annotation no error met (`missing`)
    /// and each error no annotation expects (`unexpected`).
    pub cases: Vec<String>,
    /// One line for each thing that stopped the run: a problem as
    /// `file:line:column message`, an error of the surviving source as
    /// `file:line:column category/code`.
    pub stopped: Vec<String>,
}

/// Lexes and parses a program given as `(file name, text)` pairs and
/// runs every case of it.
pub fn run_all(files: &[(&str, &str)]) -> Ran {
    run_selected(files, &Selection::default())
}

/// Lexes and parses a program and runs the cases `selection` selects.
/// No test is run: there is nothing to run one on.
pub fn run_selected(files: &[(&str, &str)], selection: &Selection) -> Ran {
    run_on(files, selection, None)
}

/// Reads the source and front-end diagnostics for either runner entry point.
fn read(files: &[(&str, &str)]) -> (SourceMap, Vec<ParsedFile>, Diagnostics) {
    let mut sources = SourceMap::new();
    let mut front_end = Diagnostics::new();
    let mut parsed = Vec::new();
    for (name, text) in files {
        let file = sources.add(*name, *text).unwrap();
        let tokens = lex(&sources, file, &mut front_end);
        literal::validate_literals(&sources, file, &tokens, &mut front_end);
        let tree = parse(
            &sources,
            file,
            &tokens,
            Entry::SourceFile,
            Limits::default(),
            &mut front_end,
        );
        parsed.push(ParsedFile::new(file, &tree).with_source(sources.file(file).clone()));
    }
    (sources, parsed, front_end)
}

/// Checks a program through the same entry point as `hgl check`.
pub fn check(files: &[(&str, &str)]) -> Checked {
    let (sources, parsed, front_end) = read(files);
    check_program(
        &sources,
        &parsed,
        &Kept::new(),
        &front_end,
        &Diagnostics::new(),
        Analysis::Tests,
    )
}

/// Lexes and parses a program and runs the cases `selection` selects,
/// its tests on `executor` when there is one.
pub fn run_on(
    files: &[(&str, &str)],
    selection: &Selection,
    executor: Option<&mut dyn Executor>,
) -> Ran {
    let (sources, parsed, front_end) = read(files);
    let report = run(
        &sources,
        &parsed,
        &Kept::new(),
        &front_end,
        selection,
        executor,
    );

    // `file:line:column` of a byte of a file.
    let place = |file: hgl_source::FileId, offset: u32| {
        let source = sources.file(file);
        format!("{}:{}", source.name(), source.line_col(offset))
    };
    let mut cases = Vec::new();
    for case in &report.cases {
        let kind = match case.kind {
            CaseKind::Executable => "executable",
            CaseKind::Rejection => "rejection",
        };
        let outcome = match &case.outcome {
            Outcome::Passed => "passed",
            Outcome::Failed { .. } | Outcome::FailedRun(_) => "failed",
            Outcome::NotRun(_) => "not-run",
        };
        cases.push(format!("{outcome} {kind} {}", case.identity));
        // What an executor said of a test. With none, every test has
        // the one reason, and it is left out.
        if let Outcome::FailedRun(said) | Outcome::NotRun(said) = &case.outcome
            && said != hgl_runner::NO_TARGET
        {
            cases.push(format!("  said {said}"));
        }
        if let Outcome::Failed {
            missing,
            unexpected,
        } = &case.outcome
        {
            for expectation in missing {
                cases.push(format!(
                    "  missing {}/{} {}:{}",
                    expectation.category.as_str(),
                    expectation.code,
                    sources.file(expectation.at.file).name(),
                    expectation.line + 1
                ));
            }
            for diagnostic in unexpected {
                cases.push(format!(
                    "  unexpected {}/{} {}",
                    diagnostic.category.as_str(),
                    diagnostic.code.as_str(),
                    place(diagnostic.primary.file, diagnostic.primary.span.start)
                ));
            }
        }
    }
    let mut stopped = Vec::new();
    for problem in &report.problems {
        match problem.at {
            Some(at) => stopped.push(format!(
                "{} {}",
                place(at.file, at.span.start),
                problem.message
            )),
            None => stopped.push(problem.message.clone()),
        }
    }
    for diagnostic in report
        .surviving
        .as_slice()
        .iter()
        .filter(|diagnostic| diagnostic.severity == Severity::Error)
    {
        stopped.push(format!(
            "{} {}/{}",
            place(diagnostic.primary.file, diagnostic.primary.span.start),
            diagnostic.category.as_str(),
            diagnostic.code.as_str()
        ));
    }
    Ran {
        report,
        cases,
        stopped,
    }
}
