//! A program as the commands that check or build it read it: with its
//! rejection owners left out, and each rejection case checked
//! (TST-12, TST-13, TST-14, TST-18).
//!
//! ```text
//! parsed files --[Discovery]--> surviving source --[analyse]--> program
//!                     |
//!                     +--> each rejection case, its owner put back --> matched or not
//! ```
//!
//! `hgl check`, `hgl doc`, `hgl emit`, `hgl build` and `hgl run` call
//! this, so a rejection case on their path rejects nothing when its
//! annotations are met (#1940, owner report 2026-12-19). `hgl test`
//! selects cases the same way, through the same [`Discovery`].

use hgl_analyser::{ParsedFile, Program, analyse, analyse_for_rejections, analyse_production};
use hgl_diagnostics::Diagnostics;
use hgl_source::SourceMap;

use crate::discovery::Discovery;
use crate::{Case, CaseKind, Outcome, Problem};

/// Why a production command checked no rejection case: the surviving
/// source is rejected in the tests' view, which it does not read.
pub const UNCHECKED: &str =
    "not checked: the surviving source is rejected with its tests; `hgl check` reports why";

/// How the surviving source is analysed for a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Analysis {
    /// With its tests, as `hgl check` reads it.
    Tests,
    /// For a production build or run (TST-1, TST-2).
    Production,
}

/// A program checked with its rejection owners left out.
pub struct Checked {
    /// The surviving program: every rejection owner left out (TST-13).
    pub program: Program,
    /// What the stages reported on the surviving source, warnings
    /// among it.
    pub surviving: Diagnostics,
    /// Invalid metadata and annotations nothing can own (TST-14).
    pub problems: Vec<Problem>,
    /// Each rejection case, in source order, with its outcome and the
    /// errors its annotations met. None is listed where `problems` or an
    /// error of the surviving source would stop a run (TST-14). For a
    /// production analysis whose surviving source only the tests' view
    /// rejects, each is listed [`Outcome::NotRun`] with [`UNCHECKED`].
    pub cases: Vec<Case>,
}

impl Checked {
    /// True when a problem or a surviving error kept the cases from
    /// being checked (TST-14).
    pub fn prevented(&self) -> bool {
        !self.problems.is_empty() || self.surviving.has_errors()
    }
}

/// Checks a program as `hgl check` and `hgl build` do: the surviving
/// source analysed as `analysis` says, and then every rejection case,
/// integration tests' among them (TST-13).
///
/// `files` are the program's parsed files, with nothing left out, and
/// `front_end` holds what the lexer and parser reported for them. A
/// program with no annotation is analysed once, as it would be with
/// annotations read as comments. Each case is checked in the tests'
/// view, whatever `analysis` is: a case may be a test's (TST-13).
pub fn check_program(
    sources: &SourceMap,
    files: &[ParsedFile],
    front_end: &Diagnostics,
    analysis: Analysis,
) -> Checked {
    let discovery = Discovery::of(sources, files, front_end);
    let surviving_files = discovery.without(files, None);
    let mut surviving = discovery.surviving_front_end.clone();
    // The tests' view of the whole surviving source serves the cases
    // too, where they need the whole of it.
    let (program, whole) = match analysis {
        Analysis::Tests => {
            let (program, checks) = analyse_for_rejections(&surviving_files, &mut surviving);
            (program, Some(checks))
        }
        Analysis::Production => (analyse_production(&surviving_files, &mut surviving), None),
    };
    let problems = discovery.problems.clone();
    let mut cases = Vec::new();
    // TST-14: invalid metadata or a surviving error stops the cases.
    if problems.is_empty() && !surviving.has_errors() {
        let outcomes =
            match discovery.check_cases(sources, files, &discovery.owning, whole.as_ref()) {
                Ok(outcomes) => outcomes,
                Err(rejected) => match analysis {
                    // The surviving source, in the view the command reads,
                    // is rejected: no case is checked (TST-14).
                    Analysis::Tests => {
                        for error in rejected.as_slice() {
                            surviving.emit(error.clone());
                        }
                        Vec::new()
                    }
                    // Only the tests' view rejects the surviving source: a
                    // production build or run is not rejected by what its
                    // tests do (TST-1, TST-2). Its cases cannot be checked;
                    // `hgl check` and `hgl test` say why.
                    Analysis::Production => discovery
                        .owning
                        .iter()
                        .map(|&owner| (owner, Outcome::NotRun(UNCHECKED.to_string()), Vec::new()))
                        .collect(),
                },
            };
        for (owner, outcome, expected) in outcomes {
            cases.push(Case {
                identity: discovery.identity(sources, owner),
                file: discovery.file(owner),
                kind: CaseKind::Rejection,
                selection: discovery.selection(owner),
                outcome,
                expected,
            });
        }
    }
    Checked {
        program,
        surviving,
        problems,
        cases,
    }
}

/// The surviving program alone: `files` with every rejection owner left
/// out, analysed as `analysis` says, and no case checked. A run's
/// replacements read the program again this way (RUN-2), once
/// [`check_program`] has checked its cases.
pub fn surviving_program(
    sources: &SourceMap,
    files: &[ParsedFile],
    front_end: &Diagnostics,
    analysis: Analysis,
    diagnostics: &mut Diagnostics,
) -> Program {
    let discovery = Discovery::of(sources, files, front_end);
    let surviving_files = discovery.without(files, None);
    for diagnostic in discovery.surviving_front_end.as_slice() {
        diagnostics.emit(diagnostic.clone());
    }
    match analysis {
        Analysis::Tests => analyse(&surviving_files, diagnostics),
        Analysis::Production => analyse_production(&surviving_files, diagnostics),
    }
}
