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
    Kept, ParsedFile, Program, analyse_for_rejections, analyse_open_calls, analyse_production,
    analyse_with,
};
use hgl_diagnostics::Diagnostics;
use hgl_source::SourceMap;

use crate::discovery::{Discovery, Places, surviving_examples};
use crate::{Case, CaseKind, Problem};

/// How the surviving source is analysed for a command. Each checks the
/// named tests (TST-24). The rejection cases are checked in the tests' view,
/// documentation examples among them, whatever the command reads (TST-13,
/// SDOC-9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Analysis {
    /// With its tests and documentation examples, as `hgl check` reads
    /// it.
    Tests,
    /// With its tests and without its documentation examples, as `hgl
    /// emit` writes it.
    TestsWithoutExamples,
    /// For a production build or run: with the errors of its tests, no test
    /// in its program (TST-1, TST-2), and without its documentation examples.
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
/// it would be with annotations read as comments. Each analysis here shares
/// the core in `kept`.
///
/// Each case is checked in the tests' view of the whole surviving
/// source, whatever `analysis` is: a case may be a test's (TST-13). Its
/// examples may reject what a command without them accepts. That command
/// is not rejected by it; each case is still checked, and judged by its
/// own errors: not by those the surviving source has in that view, and not
/// by one that its owner causes in an example of that source (TST-24). An
/// error in the owner's own example stays the case's.
pub fn check_program(
    sources: &SourceMap,
    files: &[ParsedFile],
    kept: &Kept,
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
        // SDOC-6: `read` has the examples' diagnostics after the front end's.
        Analysis::TestsWithoutExamples | Analysis::Production => {
            discovery.surviving_among_first(front_end.len())
        }
    };
    // The tests' view of the whole surviving source is the program
    // `hgl check` reads, and serves the cases too.
    let (program, checks) = match analysis {
        Analysis::Tests => {
            let (program, checks) = analyse_for_rejections(&surviving_files, kept, &mut surviving);
            (program, Some(checks))
        }
        Analysis::TestsWithoutExamples => (
            analyse_with(&without_examples(&surviving_files), kept, &mut surviving),
            None,
        ),
        Analysis::Production => (
            analyse_production(&without_examples(&surviving_files), kept, &mut surviving),
            None,
        ),
    };
    let mut problems = discovery.problems.clone();
    problems.extend(discovery.unaccepted_codes(files, kept, &program));
    let mut cases = Vec::new();
    // TST-14: invalid metadata or a surviving error stops the cases.
    if problems.is_empty() && !surviving.has_errors() && !discovery.owning.is_empty() {
        // Declared here so that `checks` may borrow it.
        let analysed;
        let mut baseline = Diagnostics::new();
        let (checks, baseline) = match &checks {
            Some(checks) => (checks, &surviving),
            None => {
                analysed = analyse_for_rejections(&surviving_files, kept, &mut baseline).1;
                (&analysed, &baseline)
            }
        };
        let passed_over = match analysis {
            Analysis::Tests => Places::default(),
            Analysis::TestsWithoutExamples | Analysis::Production => {
                surviving_examples(&surviving_files)
            }
        };
        let owning = &discovery.owning;
        let found = discovery.check_cases(sources, files, owning, checks, baseline, &passed_over);
        for warning in found.warnings {
            surviving.emit(warning);
        }
        for (owner, outcome, expected) in found.outcomes {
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
    kept: &Kept,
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
        Analysis::Tests => analyse_with(&surviving_files, kept, diagnostics),
        Analysis::TestsWithoutExamples => {
            analyse_with(&without_examples(&surviving_files), kept, diagnostics)
        }
        Analysis::Production => {
            analyse_production(&without_examples(&surviving_files), kept, diagnostics)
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
    kept: &Kept,
    front_end: &Diagnostics,
) -> Vec<OpenCall> {
    let discovery = Discovery::of(sources, files, front_end);
    let files = without_examples(&discovery.without(files, None));
    analyse_open_calls(&files, kept, &mut Diagnostics::new()).1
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

#[cfg(test)]
mod tests {
    use std::fmt::Write;

    use super::*;
    use crate::Outcome;
    use crate::discovery::{ORIGIN_READS, PLACE_READS};
    use crate::test_support::Parsed;

    /// What the parser says of a helper after an example's statements.
    const LATE_HELPER: &str = "a test helper must precede the test's statements";

    /// A documentation comment whose example has that error.
    const LATE_EXAMPLE: &str = concat!(
        "/** Example.\n\nExamples:\n    ```hgl\n",
        "    assert true\n",
        "    const fn late() -> bool => true\n",
        "    ```\n*/\n",
    );

    /// [`check_program`] as a command that keeps the examples apart.
    fn check(parsed: &Parsed, analysis: Analysis) -> Checked {
        check_program(
            &parsed.sources,
            &parsed.files,
            &Kept::new(),
            &parsed.front_end,
            &parsed.examples,
            analysis,
        )
    }

    /// SDOC-6, TST-13: the examples' errors are parted from the surviving
    /// source's in no more than linear work, and looked up among the owners
    /// and the surviving examples by binary search (TST-24). An owner's example error
    /// stays its case's; a surviving example's is not reported.
    #[test]
    fn example_errors_are_parted_in_linear_work() {
        for count in [64, 128] {
            let mut text = String::from("module m\n");
            for index in 0..count {
                text.push_str("# expect-error(type, \"type.mismatch\")\n");
                text.push_str(LATE_EXAMPLE);
                writeln!(text, "const fn owned_{index}() -> i64 => \"text\"").unwrap();
            }
            for index in 0..count {
                text.push_str(LATE_EXAMPLE);
                writeln!(text, "const fn kept_{index}() -> i64 => 1").unwrap();
            }
            let parsed = Parsed::of(&text);
            assert!(parsed.front_end.is_empty(), "{:?}", parsed.front_end);
            assert_eq!(parsed.examples.len(), 2 * count);

            for analysis in [Analysis::Production, Analysis::TestsWithoutExamples] {
                ORIGIN_READS.set(0);
                PLACE_READS.set(0);
                let checked = check(&parsed, analysis);
                let reads = ORIGIN_READS.get();
                assert!((1..=count).contains(&reads), "{analysis:?}: {reads}");
                // One lookup for each of the `2 * count` examples and for
                // each diagnostic of a case, two and a few to spare. A scan
                // of the owners or of the examples reads more than this.
                let lookup = count.ilog2() as usize + 2;
                let places = PLACE_READS.get();
                assert!(
                    (count..=8 * count * lookup).contains(&places),
                    "{analysis:?}: {places}"
                );
                assert!(!checked.prevented(), "{analysis:?}");
                assert!(
                    checked
                        .surviving
                        .as_slice()
                        .iter()
                        .all(|diagnostic| diagnostic.message != LATE_HELPER),
                    "{analysis:?}: {:?}",
                    checked.surviving
                );
                assert_eq!(checked.cases.len(), count, "{analysis:?}");
                for case in &checked.cases {
                    let Outcome::Failed {
                        missing,
                        unexpected,
                    } = &case.outcome
                    else {
                        panic!("{analysis:?}: {case:?}");
                    };
                    assert!(missing.is_empty(), "{analysis:?}: {missing:?}");
                    assert_eq!(unexpected.len(), 1, "{analysis:?}: {unexpected:?}");
                    assert_eq!(unexpected[0].message, LATE_HELPER);
                    assert_eq!(case.expected.len(), 1, "{analysis:?}: {case:?}");
                    assert_eq!(case.expected[0].code.as_str(), "type.mismatch");
                }
            }
        }
    }

    /// SDOC-6, TST-14: only the examples' errors are left out. The
    /// surviving source's own error stays, and stops the cases.
    #[test]
    fn a_surviving_error_beside_an_example_error_is_kept() {
        let parsed = Parsed::of(&format!(
            "module m\n{LATE_EXAMPLE}const fn kept() -> str => \"a\\q\"\n"
        ));
        assert_eq!(parsed.front_end.len(), 1, "{:?}", parsed.front_end);
        assert_eq!(parsed.examples.len(), 1, "{:?}", parsed.examples);
        for analysis in [Analysis::Production, Analysis::TestsWithoutExamples] {
            let checked = check(&parsed, analysis);
            let surviving = checked.surviving.as_slice();
            assert!(checked.prevented(), "{analysis:?}");
            assert!(
                surviving.contains(&parsed.front_end.as_slice()[0]),
                "{analysis:?}: {surviving:?}"
            );
            assert!(
                !surviving.contains(&parsed.examples.as_slice()[0]),
                "{analysis:?}: {surviving:?}"
            );
        }
    }
}
