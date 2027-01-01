//! Case outcomes for CLI reports and the target's saved test inventory.

use std::fmt::Write as _;

use hgl_diagnostics::{Diagnostic, Location};
use hgl_runner::Outcome;
use hgl_source::SourceMap;
use serde::{Deserialize, Serialize};

/// The case outcome and the details the CLI prints under its row.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum CaseOutcome {
    /// The selected case passed.
    Passed,
    /// The selected case failed, with details for its report.
    Failed(String),
    /// The selected case could not run, with the reason.
    NotRun(String),
    /// TST-13: an expected error was absent and no other error took its place.
    Missing(String),
    /// The host located a comparison of unequal traces in the source.
    Difference(String),
    /// A target diagnostic, with the form the target cannot write yet.
    Unsupported {
        /// Unwritten form.
        form: String,
        /// The refusal's name in its catalogue, where it has one.
        reason: Option<String>,
        /// Full source-located message.
        details: String,
    },
}

/// The three outcomes reported by `hgl test` (TST-14, TST-15).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// The case passed.
    Passed,
    /// The case failed.
    Failed,
    /// The case was selected but could not run.
    NotRun,
}

impl CaseOutcome {
    /// The outcome apart from its explanation.
    pub fn status(&self) -> Status {
        match self {
            Self::Passed => Status::Passed,
            Self::Failed(_) | Self::Missing(_) | Self::Difference(_) => Status::Failed,
            Self::NotRun(_) | Self::Unsupported { .. } => Status::NotRun,
        }
    }

    /// Everything printed under a case row, including a shared reason.
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Passed => None,
            Self::Failed(text)
            | Self::Missing(text)
            | Self::Difference(text)
            | Self::NotRun(text)
            | Self::Unsupported { details: text, .. } => Some(text),
        }
    }

    /// A test blocked by a source diagnostic before execution. The notes of
    /// one follow its message: the issue that tracks an unwritten form.
    pub fn blocked(diagnostic: &Diagnostic, sources: &SourceMap) -> Self {
        let mut details = format!(
            "{}: {}",
            place(sources, diagnostic.primary),
            diagnostic.message
        );
        for note in &diagnostic.notes {
            let _ = write!(details, " ({note})");
        }
        match &diagnostic.unsupported_form {
            Some(form) => Self::Unsupported {
                form: form.to_string(),
                reason: diagnostic.unsupported_reason.map(str::to_owned),
                details,
            },
            None => Self::NotRun(details),
        }
    }

    /// Formats the runner's outcome for the CLI's report.
    pub fn from_runner(outcome: &Outcome, sources: &SourceMap) -> Self {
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
                if unexpected.is_empty() && !missing.is_empty() {
                    Self::Missing(details)
                } else {
                    Self::Failed(details)
                }
            }
        }
    }
}

/// Formats a source location for case and application reports.
pub fn place(sources: &SourceMap, at: Location) -> String {
    let source = sources.file(at.file);
    format!("{}:{}", source.name(), source.line_col(at.span.start))
}

#[cfg(test)]
mod tests {
    use hgl_diagnostics::{Category, Code};
    use hgl_source::Span;

    use super::*;

    /// A test that a form stops shows the issue that tracks it (#4758).
    #[test]
    fn a_blocked_case_shows_the_notes_of_its_diagnostic() {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "module m\n").expect("one file");
        let at = Location::new(file, Span::new(0, 6));
        let mut diagnostic =
            Diagnostic::error(Category::Build, Code::Local("some.code"), at, "not written")
                .with_note("tracked by an issue");
        diagnostic.unsupported_form = Some("a form".into());
        assert_eq!(
            CaseOutcome::blocked(&diagnostic, &sources),
            CaseOutcome::Unsupported {
                form: "a form".to_string(),
                reason: None,
                details: "m.hgl:1:1: not written (tracked by an issue)".to_string(),
            }
        );
        diagnostic.unsupported_reason = Some("A_FORM");
        let named = CaseOutcome::blocked(&diagnostic, &sources);
        assert!(
            matches!(&named, CaseOutcome::Unsupported { reason: Some(name), .. } if name == "A_FORM"),
            "{named:?}"
        );
    }
}
