//! Case outcomes for CLI reports and the target's saved test inventory.

use std::fmt::Write as _;

use hgl_diagnostics::Location;
use hgl_runner::Outcome;
use hgl_source::SourceMap;
use serde::{Deserialize, Serialize};

/// The case outcome and the details the CLI prints under its row.
#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) enum CaseOutcome {
    /// The selected case passed.
    Passed,
    /// The selected case failed, with details for its report.
    Failed(String),
    /// The selected case could not run, with the reason.
    NotRun(String),
}

impl CaseOutcome {
    /// Formats the runner's outcome for the CLI's report.
    pub(crate) fn from_runner(outcome: &Outcome, sources: &SourceMap) -> Self {
        match outcome {
            Outcome::Passed => Self::Passed,
            Outcome::FailedRun(reason) => Self::Failed(reason.clone()),
            Outcome::NotRun(reason) => Self::NotRun(reason.clone()),
            Outcome::Failed {
                missing,
                unexpected,
            } => {
                let mut details = String::new();
                for expectation in missing {
                    let _ = writeln!(
                        details,
                        "expected {}/{} on line {} of {}: not reported",
                        expectation.category.as_str(),
                        expectation.code,
                        expectation.line + 1,
                        sources.file(expectation.at.file).name()
                    );
                }
                for diagnostic in unexpected {
                    let local = if diagnostic.code.is_catalogued() {
                        ""
                    } else {
                        " (a compiler-local code, which no annotation can expect)"
                    };
                    let _ = writeln!(
                        details,
                        "reported {}/{} at {}, not expected{local}: {}",
                        diagnostic.category.as_str(),
                        diagnostic.code.as_str(),
                        place(sources, diagnostic.primary),
                        diagnostic.message
                    );
                }
                Self::Failed(details)
            }
        }
    }
}

/// Formats a source location for case and application reports.
pub(crate) fn place(sources: &SourceMap, at: Location) -> String {
    let source = sources.file(at.file);
    format!("{}:{}", source.name(), source.line_col(at.span.start))
}
