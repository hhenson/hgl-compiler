//! The cases of a program as a target driver runs them. They hold source
//! locations and checked rejection outcomes, so that a driver can keep them
//! beside its build and reuse it with no parsed program.

use std::time::Duration;

use hgl_runner::{CaseKind, CaseSelection, Selection};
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
