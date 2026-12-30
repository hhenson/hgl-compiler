//! The cases of a program as a target driver runs them. They hold source
//! locations and checked rejection outcomes, so that a driver can keep them
//! beside its build and reuse it with no parsed program.

use std::time::Duration;

use hgl_runner::{Case, CaseKind, CaseSelection, Selection};
use hgl_source::SourceMap;
use serde::{Deserialize, Serialize};

use crate::case_outcome::CaseOutcome;

/// A checked rejection, a blocked test, or an executable case (TST-15).
#[derive(Deserialize, Serialize)]
pub struct TestCase {
    /// Its name as printed to users (TST-15).
    pub identity: String,
    /// The written name and position, independent of the printed identity.
    /// Older stamps can still supply their artifact inventory.
    #[serde(default)]
    pub site: hgl_runner::CaseSite,
    /// Whether it is a rejection or a named test.
    pub kind: CaseKind,
    /// What selects it.
    pub selection: CaseSelection,
    /// What gives its outcome.
    pub action: Action,
}

/// What gives a case its outcome.
#[derive(Deserialize, Serialize)]
pub enum Action {
    /// Nothing is run: the outcome is known.
    Checked(CaseOutcome),
    /// A built executable runs it.
    Run(NativeTest),
}

/// The host entry, its per-test timeout and its generated source map.
#[derive(Deserialize, Serialize)]
pub struct NativeTest {
    /// The containing module, also the executable's module. A stamp
    /// without this field can still provide old artifact digests.
    #[serde(default)]
    pub module: String,
    /// The stem of the build artifacts of its executable.
    pub stem: String,
    /// How long it may run (TST-17).
    pub timeout: Option<Duration>,
    /// The line in the generated file, counted from 1, at which each of its
    /// statements starts, and its place in the source.
    pub statements: Vec<(usize, String)>,
}

impl NativeTest {
    /// The place in the source of the statement that starts at or before
    /// `line` of the generated file, `FILE:LINE:COLUMN` (`place`).
    pub fn statement(&self, line: usize) -> Option<&str> {
        self.statements
            .iter()
            .rev()
            .find(|(start, _)| *start <= line)
            .map(|(_, at)| at.as_str())
    }

    /// The line of that place.
    pub fn source_line(&self, line: usize) -> Option<usize> {
        self.statement(line)?.rsplit(':').nth(1)?.parse().ok()
    }
}

impl TestCase {
    /// Builds the inventory entry for a runner case (TST-15).
    /// Looks up a target action only for executable cases, with `None`
    /// indicating that the target did not write the test.
    pub fn from_runner(
        case: &Case,
        sources: &SourceMap,
        target_action: impl FnOnce() -> Option<Action>,
    ) -> Self {
        let action = match case.kind {
            CaseKind::Rejection => {
                Action::Checked(CaseOutcome::from_runner(&case.outcome, sources))
            }
            CaseKind::Executable => target_action().unwrap_or_else(|| {
                Action::Checked(CaseOutcome::NotRun("the target wrote no such test".into()))
            }),
        };
        Self {
            identity: case.identity.clone(),
            site: case.site.clone(),
            kind: case.kind,
            selection: case.selection,
            action,
        }
    }

    /// Whether `selection` takes the case.
    pub fn selected(&self, selection: &Selection) -> bool {
        selection.selects_case(
            &self.identity,
            self.kind,
            self.selection,
            &self.site.place.file,
        )
    }
}

#[cfg(test)]
mod tests {
    //! Check the shared decisions before either target builds a test.

    use hgl_runner::{CaseSite, Outcome, Place};

    use super::*;

    #[test]
    fn only_executables_look_up_a_target_action() {
        // TST-15: keep the written site and selection in the inventory.
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "module m").unwrap();
        let mut case = Case {
            identity: "m::check".into(),
            site: CaseSite {
                module: "m".into(),
                name: "check".into(),
                place: Place {
                    file: "m.hgl".into(),
                    line: 2,
                    column: 1,
                },
            },
            file,
            kind: CaseKind::Rejection,
            selection: CaseSelection::Named { integration: true },
            outcome: Outcome::Passed,
            expected: Vec::new(),
        };

        let rejection = TestCase::from_runner(&case, &sources, || panic!("target lookup"));
        assert_eq!(rejection.identity, case.identity);
        assert_eq!(rejection.site, case.site);
        assert_eq!(rejection.kind, case.kind);
        assert_eq!(rejection.selection, case.selection);
        assert!(matches!(
            rejection.action,
            Action::Checked(CaseOutcome::Passed)
        ));

        case.kind = CaseKind::Executable;
        let missing = TestCase::from_runner(&case, &sources, || None);
        assert!(matches!(
            missing.action,
            Action::Checked(CaseOutcome::NotRun(reason))
                if reason == "the target wrote no such test"
        ));

        let present = TestCase::from_runner(&case, &sources, || {
            Some(Action::Checked(CaseOutcome::NotRun(
                "the target gave it no outcome".into(),
            )))
        });
        assert!(matches!(
            present.action,
            Action::Checked(CaseOutcome::NotRun(reason))
                if reason == "the target gave it no outcome"
        ));
    }
}
