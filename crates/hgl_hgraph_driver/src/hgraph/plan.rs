//! The metadata a built program needs to run. It contains source locations
//! and the selectable rejection owners. Outcomes are local to a test run.

use std::collections::HashMap;

use hgl_diagnostics::Category;
use hgl_driver::cases::{Action, NativeTest, TestCase};
use hgl_driver::report::Warnings;
use hgl_hgraph::{Executable, Output, Test};
use hgl_runner::{Case, CaseKind, CaseSelection, PreparedRun, RejectionOwner, Selection};
use hgl_source::SourceMap;
use serde::{Deserialize, Serialize};

use crate::case_outcome::{CaseOutcome, place};

/// The units and executable entries of a successful build.
#[derive(Deserialize, Serialize)]
pub(super) struct Program {
    pub(super) units: Vec<String>,
    pub(super) applications: Vec<Application>,
    pub(super) tests: Option<Vec<TestCase>>,
    /// Owners in the source snapshot, including those omitted by this selection.
    #[serde(default)]
    pub(super) rejection_owners: Option<Vec<RejectionOwner>>,
    /// The current selection's outcomes, computed afresh on a cache hit.
    #[serde(skip)]
    pub(super) rejections: Vec<TestCase>,
    /// The source warnings to show again on a reused build.
    #[serde(default)]
    pub(super) warnings: Warnings,
    /// Owner warnings from a build with tests, which checks the full inventory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) build_owner_warnings: Option<Warnings>,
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

impl Program {
    pub(super) fn new(
        output: &Output,
        prepared: Option<PreparedRun>,
        sources: &SourceMap,
        warnings: Warnings,
    ) -> Self {
        let (tests, rejection_owners, rejections) = match prepared {
            Some(prepared) => {
                // TST-15: index each qualified identity once, keeping the first.
                let mut tests = HashMap::with_capacity(output.tests.len());
                for test in &output.tests {
                    tests.entry(test.identity()).or_insert(test);
                }
                let (rejections, executable) = prepared
                    .report
                    .cases
                    .iter()
                    .map(|case| Self::case(case, &tests, &output.executables, sources))
                    .partition(|case| case.kind == CaseKind::Rejection);
                (
                    Some(executable),
                    Some(prepared.rejection_owners),
                    rejections,
                )
            }
            None => (None, None, Vec::new()),
        };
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
            warnings,
            build_owner_warnings: None,
            tests,
            rejection_owners,
            rejections,
        }
    }

    /// Checks names using both inventories before a reused build is launched.
    pub(super) fn unknown(&self, selection: &Selection) -> Vec<hgl_runner::Problem> {
        let names: Vec<_> = self
            .tests
            .iter()
            .flatten()
            .map(|case| case.identity.as_str())
            .chain(
                self.rejection_owners
                    .iter()
                    .flatten()
                    .filter(|owner| matches!(owner.selection, CaseSelection::Named { .. }))
                    .map(|owner| owner.identity.as_str()),
            )
            .collect();
        selection.unknown(&names)
    }

    /// The current rejection outcomes followed by selected executable cases.
    pub(super) fn chosen<'a>(
        &'a self,
        rejections: &'a [TestCase],
        selection: &Selection,
    ) -> Vec<&'a TestCase> {
        rejections
            .iter()
            .chain(self.tests.iter().flatten())
            .filter(|case| case.selected(selection))
            .collect()
    }

    /// What a build and a run need to know of `case`.
    fn case(
        case: &Case,
        tests: &HashMap<String, &Test>,
        executables: &[Executable],
        sources: &SourceMap,
    ) -> TestCase {
        TestCase::from_runner(case, sources, || {
            let test = tests.get(&case.identity)?;
            Some(match test.executable {
                Some(index) => Action::Run(NativeTest {
                    module: executables[index].module.clone(),
                    stem: executables[index].stem.clone(),
                    timeout: test.limit(),
                    statements: test
                        .statements()
                        .iter()
                        .map(|(line, at)| (*line, place(sources, *at)))
                        .collect(),
                }),
                None => Action::Checked(test.blocked.as_ref().map_or_else(
                    || CaseOutcome::NotRun("the target gave it no outcome".into()),
                    |diagnostic| CaseOutcome::blocked(diagnostic, sources),
                )),
            })
        })
    }
}

#[cfg(test)]
pub(super) mod tests {
    //! Check the test inventory before a native build or run.

    use std::time::Duration;

    use hgl_diagnostics::Diagnostics;
    use hgl_driver::source::{Parsed, ProgramSources, parse_sources};

    use super::*;

    /// What `hgl test` has of `inputs` before it lowers their program, which is accepted.
    /// `examples` says whether the documentation examples are parsed too.
    pub(in crate::hgraph) fn accepted(
        inputs: &ProgramSources,
        examples: bool,
    ) -> (Parsed, PreparedRun, hgl_analyser::Program) {
        let parsed = parse_sources(inputs, Default::default(), None, examples).unwrap();
        let mut prepared = hgl_runner::prepare_all(
            &parsed.sources,
            &parsed.files,
            &parsed.kept,
            &parsed.diagnostics,
            &Default::default(),
            &[],
        );
        let program = prepared.program.take().unwrap();
        (parsed, prepared, program)
    }

    #[test]
    fn each_case_uses_the_first_test_with_its_qualified_identity() {
        // TST-15, TST-17: the same bare name has different limits and
        // statement locations in the two modules.
        let a = b"module a
test check {
    assert true
}
";
        let b = b"module b
@timeout(5s)
integration_test check {
    assert true
    assert true
}
";
        let inputs = ProgramSources {
            files: vec![("a.hgl".into(), a.to_vec()), ("b.hgl".into(), b.to_vec())],
            trees: Default::default(),
        };
        let (parsed, mut prepared, program) = accepted(&inputs, false);
        let mut diagnostics = Diagnostics::new();
        let lowered = hgl_lower::Lowered::of(&program, &Default::default(), &mut diagnostics);
        let mut output = hgl_hgraph::transpile_for(&lowered, &|_| true, None, &mut diagnostics);
        assert!(!diagnostics.has_errors());

        // List cases in the opposite order. A later duplicate of b::check
        // points to a different executable, limit and statement map.
        output.tests.sort_by(|a, b| a.module.cmp(&b.module));
        prepared
            .report
            .cases
            .sort_by(|a, b| b.identity.cmp(&a.identity));
        let mut duplicate = output.tests[0].clone();
        duplicate.module = "b".into();
        output.tests.push(duplicate);

        let plan = Program::new(
            &output,
            Some(prepared),
            &parsed.sources,
            Warnings::default(),
        );
        let cases = plan.tests.unwrap();
        let [b, a] = cases.as_slice() else {
            panic!("expected two cases");
        };
        assert_eq!(b.identity, "b::check");
        assert_eq!(a.identity, "a::check");
        let (Action::Run(b), Action::Run(a)) = (&b.action, &a.action) else {
            panic!("expected both cases to run");
        };
        assert_eq!(b.module, "b");
        assert_eq!(b.timeout, Some(Duration::from_secs(5)));
        let lines = output.tests[1].statements();
        assert_eq!(
            b.statements,
            [
                (lines[0].0, "b.hgl:4:5".into()),
                (lines[1].0, "b.hgl:5:5".into())
            ]
        );
        assert_eq!(a.module, "a");
        assert_eq!(a.timeout, None);
        assert_eq!(
            a.statements,
            [(output.tests[0].statements()[0].0, "a.hgl:3:5".into())]
        );
    }
}
