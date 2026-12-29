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

use hgl_analyser::open_calls::OpenCall;
use hgl_analyser::{
    ParsedFile, Program, analyse, analyse_for_rejections, analyse_open_calls, analyse_production,
};
use hgl_diagnostics::{Diagnostic, Diagnostics};
use hgl_source::SourceMap;

use crate::discovery::Discovery;
use crate::{Case, CaseKind, Problem};

/// How the surviving source is analysed for a command. Its rejection
/// cases are checked in the tests' view, documentation examples among
/// them, whatever the command reads (TST-13, SDOC-9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Analysis {
    /// With its tests and documentation examples, as `hgl check` reads
    /// it.
    Tests,
    /// With its tests and without its documentation examples, as `hgl
    /// emit` writes it.
    TestsWithoutExamples,
    /// For a production build or run (TST-1, TST-2), without its
    /// documentation examples.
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
    /// error of the surviving source would stop a run (TST-14).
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
/// `files` are the program's parsed files, with nothing left out and
/// their documentation examples read, and `front_end` holds what the
/// lexer and parser reported for them. `examples` holds what the parser
/// reported for the examples, where the caller kept it apart: an error
/// of it inside a rejection owner is its case's; any other is no error
/// of the surviving source for an analysis without the examples, which
/// neither rejects nor stops a case (SDOC-6), and is one for
/// [`Analysis::Tests`]. A program with no annotation is analysed once, as
/// it would be with annotations read as comments.
///
/// Each case is checked in the tests' view of the whole surviving
/// source, whatever `analysis` is: a case may be a test's (TST-13). That
/// view may reject what the command reads: a production build reads no
/// test candidate (TST-1), and `hgl emit` no example. The command is not
/// rejected by it; each case is still checked, and judged by its own
/// errors, not by those the surviving source has in that view.
pub fn check_program(
    sources: &SourceMap,
    files: &[ParsedFile],
    front_end: &Diagnostics,
    examples: &Diagnostics,
    analysis: Analysis,
) -> Checked {
    let mut read = front_end.clone();
    for diagnostic in examples.as_slice() {
        read.emit(diagnostic.clone());
    }
    let discovery = Discovery::of(sources, files, &read);
    let surviving_files = discovery.without(files, None);
    let mut surviving = match analysis {
        Analysis::Tests => discovery.surviving_front_end.clone(),
        Analysis::TestsWithoutExamples | Analysis::Production => {
            let mut apart: Vec<&Diagnostic> = examples.as_slice().iter().collect();
            let mut kept = Diagnostics::new();
            for diagnostic in discovery.surviving_front_end.as_slice() {
                match apart.iter().position(|of| *of == diagnostic) {
                    Some(at) => {
                        apart.swap_remove(at);
                    }
                    None => kept.emit(diagnostic.clone()),
                }
            }
            kept
        }
    };
    // The tests' view of the whole surviving source is the program
    // `hgl check` reads, and serves the cases too.
    let (program, checks) = match analysis {
        Analysis::Tests => {
            let (program, checks) = analyse_for_rejections(&surviving_files, &mut surviving);
            (program, Some(checks))
        }
        Analysis::TestsWithoutExamples => (
            analyse(&without_examples(&surviving_files), &mut surviving),
            None,
        ),
        Analysis::Production => (
            analyse_production(&without_examples(&surviving_files), &mut surviving),
            None,
        ),
    };
    let mut problems = discovery.problems.clone();
    problems.extend(discovery.unaccepted_codes(files, &program));
    let mut cases = Vec::new();
    // TST-14: invalid metadata or a surviving error stops the cases.
    if problems.is_empty() && !surviving.has_errors() && !discovery.owning.is_empty() {
        // Declared here so that `checks` may borrow it.
        let analysed;
        let mut baseline = Diagnostics::new();
        let checks = match &checks {
            Some(checks) => checks,
            None => {
                analysed = analyse_for_rejections(&surviving_files, &mut baseline).1;
                &analysed
            }
        };
        let outcomes = discovery.check_cases(sources, files, &discovery.owning, checks, &baseline);
        for (owner, outcome, expected) in outcomes {
            cases.push(Case {
                identity: discovery.identity(sources, owner),
                site: discovery.site(sources, owner),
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
        Analysis::TestsWithoutExamples => analyse(&without_examples(&surviving_files), diagnostics),
        Analysis::Production => {
            analyse_production(&without_examples(&surviving_files), diagnostics)
        }
    }
}

/// The operator calls of the surviving program's bodies that another
/// program could redirect (CORE-11, [`hgl_analyser::open_calls`]). The
/// program is analysed once more to be asked, and what that reports is left
/// out: [`check_program`] has reported it.
pub fn open_calls(
    sources: &SourceMap,
    files: &[ParsedFile],
    front_end: &Diagnostics,
) -> Vec<OpenCall> {
    let discovery = Discovery::of(sources, files, front_end);
    let files = without_examples(&discovery.without(files, None));
    analyse_open_calls(&files, &mut Diagnostics::new()).1
}

/// `files` with no documentation example: what a command that reads none
/// analyses (SDOC-9).
fn without_examples(files: &[ParsedFile]) -> Vec<ParsedFile> {
    files
        .iter()
        .cloned()
        .map(|mut file| {
            file.examples.clear();
            file
        })
        .collect()
}
