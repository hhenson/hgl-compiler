//! What `hgl check`, `doc`, `emit`, `build` and `run` report on a
//! program read with its rejection cases (TST-12, TST-13, TST-14).
//!
//! The runner leaves every rejection owner out of the program and checks
//! each case ([`hgl_runner::check_program`]). This module turns what it
//! found into diagnostics: the surviving source's as they are, an error
//! for each annotation no error met and for each error no annotation
//! expects, and an error for invalid metadata. The errors annotations
//! met are kept apart, as expected, and reject nothing.

use hgl_analyser::{ParsedFile, Program};
use hgl_diagnostics::{Category, Code, Diagnostic, Diagnostics};
use hgl_runner::{Analysis, Outcome, check_program};
use hgl_source::SourceMap;

/// The local code of invalid `expect-error` metadata, or of an
/// annotation that applies to a line nothing owns (TST-12, TST-14). The
/// specification catalogues none.
pub const INVALID_ANNOTATION: &str = "annotation.invalid";

/// The local code of an annotation no error of its case met (TST-13).
/// It has the annotation's category. The specification catalogues none.
pub const UNMET_ANNOTATION: &str = "annotation.unmet";

/// An error an annotation expected, and the case it is one of.
pub struct Expected {
    /// The error, as the stages reported it.
    pub diagnostic: Diagnostic,
    /// The identity of its rejection case (TST-15).
    pub case: String,
}

/// A program checked with its rejection owners left out (TST-13).
pub struct CheckedProgram {
    /// The surviving program.
    pub program: Program,
    /// What to report: the surviving source's diagnostics, the errors of
    /// the cases that failed, and invalid metadata.
    pub diagnostics: Diagnostics,
    /// The errors annotations met, in source order.
    pub expected: Vec<Expected>,
    /// How many rejection cases were checked and passed.
    pub passed: usize,
    /// How many rejection cases were checked and failed.
    pub failed: usize,
    /// How many rejection cases were not checked.
    pub unchecked: usize,
}

/// Checks the program `files` make, as [`hgl_runner::check_program`]
/// does, and gives what to report on it.
pub fn check(
    sources: &SourceMap,
    files: &[ParsedFile],
    front_end: &Diagnostics,
    analysis: Analysis,
) -> CheckedProgram {
    let checked = check_program(sources, files, front_end, analysis);
    let mut diagnostics = checked.surviving;
    for problem in checked.problems {
        // Every problem the runner finds before selecting is in a file;
        // only an unknown selector has no place, and here there is none.
        let Some(at) = problem.at else { continue };
        diagnostics.emit(
            Diagnostic::error(
                Category::Parse,
                Code::Local(INVALID_ANNOTATION),
                at,
                problem.message,
            )
            .with_rule("TST-14"),
        );
    }
    let mut expected = Vec::new();
    let (mut passed, mut failed, mut unchecked) = (0, 0, 0);
    for case in checked.cases {
        expected.extend(case.expected.into_iter().map(|diagnostic| Expected {
            diagnostic,
            case: case.identity.clone(),
        }));
        let (missing, unexpected) = match case.outcome {
            Outcome::Failed {
                missing,
                unexpected,
            } => (missing, unexpected),
            Outcome::Passed => {
                passed += 1;
                continue;
            }
            // A production build or run whose tests' view rejects the
            // surviving source checks no case, and is not rejected by it
            // (`hgl_runner::UNCHECKED`).
            Outcome::NotRun(_) | Outcome::FailedRun(_) => {
                unchecked += 1;
                continue;
            }
        };
        failed += 1;
        for expectation in missing {
            diagnostics.emit(
                Diagnostic::error(
                    expectation.category,
                    Code::Local(UNMET_ANNOTATION),
                    expectation.at,
                    format!(
                        "this annotation expects {}/{} on line {}, and the rejection case `{}` \
                         reports none there",
                        expectation.category.as_str(),
                        expectation.code,
                        expectation.line + 1,
                        case.identity,
                    ),
                )
                .with_rule("TST-13"),
            );
        }
        for diagnostic in unexpected {
            let local = if diagnostic.code.is_catalogued() {
                ""
            } else {
                ": its code is the compiler's own, which no annotation can expect"
            };
            diagnostics.emit(diagnostic.with_note(format!(
                "reported by the rejection case `{}`, and no annotation of it expects this \
                 (TST-13){local}",
                case.identity
            )));
        }
    }
    expected.sort_by_key(|expected| {
        let at = expected.diagnostic.primary;
        (at.file.index(), at.span.start, at.span.end)
    });
    CheckedProgram {
        program: checked.program,
        diagnostics,
        expected,
        passed,
        failed,
        unchecked,
    }
}
