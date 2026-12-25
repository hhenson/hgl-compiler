//! The metadata a built program needs to run. It contains source locations
//! and checked rejection outcomes so reuse needs no parsed program.

use std::time::Duration;

use hgl_diagnostics::Category;
use hgl_hgraph::Output;
use hgl_runner::{Case, CaseKind, CaseSelection, Report, Selection};
use hgl_source::SourceMap;
use serde::{Deserialize, Serialize};

use crate::case_outcome::{CaseOutcome, place};

/// The units and executable entries of a successful build.
#[derive(Deserialize, Serialize)]
pub(super) struct Program {
    pub(super) units: Vec<String>,
    pub(super) applications: Vec<Application>,
    pub(super) tests: Option<Vec<TestCase>>,
}

/// A program's named application and what it needs from its host (RUN-3).
#[derive(Deserialize, Serialize)]
pub(super) struct Application {
    pub(super) path: String,
    pub(super) real_time: bool,
    pub(super) blocked: Option<String>,
    /// It is blocked as its run fails admission (RUN-2), and not by a form
    /// the target does not write yet.
    #[serde(default)]
    pub(super) rejected: bool,
}

/// A checked rejection, a blocked test, or an executable case (TST-15).
#[derive(Deserialize, Serialize)]
pub(super) struct TestCase {
    pub(super) identity: String,
    /// The written source name, separate from the identity printed to users.
    /// Older stamps can still supply their artifact inventory.
    #[serde(default)]
    pub(super) file: String,
    pub(super) kind: CaseKind,
    pub(super) selection: CaseSelection,
    pub(super) action: Action,
}

#[derive(Deserialize, Serialize)]
pub(super) enum Action {
    Checked(CaseOutcome),
    Run(NativeTest),
}

/// The host entry, its per-test timeout and its generated source map.
#[derive(Deserialize, Serialize)]
pub(super) struct NativeTest {
    /// The containing module, also the executable's module. A stamp
    /// without this field can still provide old artifact digests.
    #[serde(default)]
    pub(super) module: String,
    pub(super) stem: String,
    pub(super) timeout: Option<Duration>,
    pub(super) statements: Vec<(usize, String)>,
}

impl NativeTest {
    /// The place in the source of the statement that starts at or before
    /// `line` of the generated file, `FILE:LINE:COLUMN` (`place`).
    pub(super) fn statement(&self, line: usize) -> Option<&str> {
        self.statements
            .iter()
            .rev()
            .find(|(start, _)| *start <= line)
            .map(|(_, at)| at.as_str())
    }

    /// The line of that place.
    pub(super) fn source_line(&self, line: usize) -> Option<usize> {
        self.statement(line)?.rsplit(':').nth(1)?.parse().ok()
    }
}

impl Program {
    pub(super) fn new(output: &Output, report: Option<&Report>, sources: &SourceMap) -> Self {
        Self {
            units: output
                .units
                .iter()
                .map(|unit| {
                    if unit.test_only {
                        format!("test:{}", unit.module)
                    } else {
                        unit.module.clone()
                    }
                })
                .collect(),
            applications: output
                .applications
                .iter()
                .map(|app| Application {
                    path: app.path.clone(),
                    real_time: app.real_time,
                    blocked: app.blocked.as_ref().map(|diagnostic| {
                        format!(
                            "{}: {}",
                            place(sources, diagnostic.primary),
                            diagnostic.message
                        )
                    }),
                    // What is not written yet is a report of the build.
                    rejected: app
                        .blocked
                        .as_ref()
                        .is_some_and(|diagnostic| diagnostic.category != Category::Build),
                })
                .collect(),
            tests: report.map(|report| {
                report
                    .cases
                    .iter()
                    .map(|case| TestCase::new(case, output, sources))
                    .collect()
            }),
        }
    }
}

impl TestCase {
    fn new(case: &Case, output: &Output, sources: &SourceMap) -> Self {
        let action = match case.kind {
            CaseKind::Rejection => {
                Action::Checked(CaseOutcome::from_runner(&case.outcome, sources))
            }
            CaseKind::Executable => match output
                .tests
                .iter()
                .find(|test| test.identity() == case.identity)
            {
                Some(test) => match test.executable {
                    Some(index) => Action::Run(NativeTest {
                        module: output.executables[index].module.clone(),
                        stem: output.executables[index].stem.clone(),
                        timeout: test.limit(),
                        statements: test
                            .statements()
                            .iter()
                            .map(|(line, at)| (*line, place(sources, *at)))
                            .collect(),
                    }),
                    None => {
                        Action::Checked(CaseOutcome::NotRun(test.blocked.as_ref().map_or_else(
                            || "the target gave it no outcome".to_string(),
                            |diagnostic| {
                                format!(
                                    "{}: {}",
                                    place(sources, diagnostic.primary),
                                    diagnostic.message
                                )
                            },
                        )))
                    }
                },
                None => Action::Checked(CaseOutcome::NotRun(
                    "the target wrote no such test".to_string(),
                )),
            },
        };
        Self {
            identity: case.identity.clone(),
            file: sources.file(case.file).name().to_string(),
            kind: case.kind,
            selection: case.selection,
            action,
        }
    }

    pub(super) fn selected(&self, selection: &Selection) -> bool {
        selection.selects_case(&self.identity, self.kind, self.selection, &self.file)
    }
}
