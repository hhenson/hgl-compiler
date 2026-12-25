//! Keep the core gate's case accounting and the suite root selection stable.

use super::*;

const DISCOVERY: &str = "not run  executable  conformance.runtime::ready\nnot run  executable  conformance.runtime::pending\n";
const PASSING: &str = "passed   executable  conformance.runtime::ready\n";
const PENDING: &str = "not run  executable  conformance.runtime::pending\n";
const REASON: &str = "    fixture.hgl:3:4: the hgraph target does not write a graph switch yet\n";
const REJECTION: &str =
    "spec/hgl_core/tests/conformance/language/rejected/children.hgl:46 fn whole";
const NOT_REJECTED: &str = "    expected phase/payload.unguarded on line 49 of spec/hgl_core/tests/conformance/language/rejected/children.hgl: not reported\n";
const REJECTED: &Suite = &SUITES[0];
const RUNTIME: &Suite = &SUITES[2];

/// `suite` and the rejections listed for it travel together: the listed
/// names are keyed by the suite's module.
fn checked(
    inventory: &str,
    rows: &str,
    detail: &str,
    (rejected, failed_rejections): (usize, usize),
    (passed, failed, waiting): (usize, usize, usize),
    statuses: (i32, i32),
    (suite, unrejected): (&Suite, &BTreeSet<&str>),
) -> Vec<String> {
    let discovered = Run {
        status: statuses.0,
        stdout: inventory.to_owned(),
    };
    let execution = Run {
        status: statuses.1,
        stdout: format!(
            "{rows}{detail}rejection cases: {rejected} passed, {failed_rejections} failed\n\
             executable cases: {passed} passed, {failed} failed, {waiting} not run\n"
        ),
    };
    let mut expected = BTreeMap::from([("conformance.runtime::pending", "a graph switch")]);
    expected.extend(
        unrejected
            .iter()
            .map(|&name| (name, "a whole read needs `all_valid` (TIME-1)")),
    );
    verified(suite, &discovered, &execution, &expected, unrejected)
}

/// The directory that the runner is given of `suite`, in the pinned core.
fn directory(suite: &Suite) -> PathBuf {
    suite_directory(Path::new("spec/hgl_core"), suite)
}

/// What [`verify`] finds in runs of `suite` in the pinned core.
fn verified(
    suite: &Suite,
    discovered: &Run,
    result: &Run,
    expected: &Gaps<'_>,
    failing: &BTreeSet<&str>,
) -> Vec<String> {
    verify(
        CoreTarget::Hgraph,
        suite,
        &directory(suite),
        discovered,
        result,
        expected,
        failing,
    )
    .unwrap()
}

#[test]
fn only_rejection_discovery_shares_an_explicit_multi_job_budget() {
    // TST-13: both passes keep the full source root. No extra job is assumed.
    for budget in [None, Some(""), Some("invalid"), Some("0"), Some("1")] {
        assert_eq!(split_jobs(REJECTED, budget), None);
    }
    for jobs in [2, 3, 6, 9] {
        let budget = jobs.to_string();
        assert_eq!(split_jobs(REJECTED, Some(&budget)), Some(jobs - 1));
        for suite in &SUITES[1..] {
            assert_eq!(split_jobs(suite, Some(&budget)), None);
        }
    }
}

#[test]
fn each_invocation_has_only_its_own_suite_root_and_no_integration_tier() {
    // Explicitly naming core would also select its examples (TST-14, SDOC-9),
    // and `--integration` would run the real-time tier in the normal check.
    for suite in &SUITES {
        let root = Path::new("pinned-core");
        let mut suite_root = root.join("tests");
        suite_root.extend(suite.root.split('/'));
        let expected = vec![OsString::from("test"), suite_root.into_os_string()];
        assert_eq!(discovery_args(root, suite), expected);
        let execution = [expected, vec!["--target".into(), "hgraph".into()]].concat();
        let args = |records| execution_args(root, suite, CoreTarget::Hgraph, records);
        assert_eq!(args(None), execution);
        // Each suite's record is a file of its own (#3001).
        let record = Path::new("records").join(format!("{}.txt", suite.module));
        assert_eq!(
            args(Some(Path::new("records"))),
            [execution, vec!["--record".into(), record.into_os_string()]].concat(),
        );
    }
}

#[test]
fn accepts_only_the_reviewed_case_and_source_located_reason() {
    let rows = format!("{PASSING}{PENDING}");
    let no_rejections = BTreeSet::new();
    let problems = |detail, counts, code| {
        checked(
            DISCOVERY,
            &rows,
            detail,
            (0, 0),
            counts,
            (2, code),
            (RUNTIME, &no_rejections),
        )
    };
    assert!(problems(REASON, (1, 0, 1), 2).is_empty());
    for wrong in [
        "    the interpreter could not be started\n",
        "    the hgraph target does not write a graph switch yet\n",
        "    fixture.hgl:3:4: the hgraph target does not write another construct yet\n",
    ] {
        assert!(!problems(wrong, (1, 0, 1), 2).is_empty(), "{wrong}");
    }
    assert!(!problems(REASON, (1, 0, 1), 1).is_empty());
    assert!(!problems(REASON, (2, 0, 1), 2).is_empty());
}

#[test]
fn detects_failed_new_missing_and_newly_passing_cases() {
    let no_rejections = BTreeSet::new();
    let failed = format!("{}{PENDING}", PASSING.replace("passed", "FAILED"));
    assert!(
        !checked(
            DISCOVERY,
            &failed,
            REASON,
            (0, 0),
            (0, 1, 1),
            (2, 1),
            (RUNTIME, &no_rejections)
        )
        .is_empty()
    );
    let different = format!("{PASSING}{}", PENDING.replace("::pending", "::another"));
    assert!(
        !checked(
            DISCOVERY,
            &different,
            REASON,
            (0, 0),
            (1, 0, 1),
            (2, 2),
            (RUNTIME, &no_rejections)
        )
        .is_empty()
    );

    let reduced = "not run  executable  conformance.runtime::ready\n";
    assert!(
        !checked(
            reduced,
            PASSING,
            "",
            (0, 0),
            (1, 0, 0),
            (2, 0),
            (RUNTIME, &no_rejections)
        )
        .is_empty()
    );
    let passing = format!("{PASSING}{}", PASSING.replace("::ready", "::pending"));
    assert!(
        !checked(
            DISCOVERY,
            &passing,
            "",
            (0, 0),
            (2, 0, 0),
            (2, 0),
            (RUNTIME, &no_rejections)
        )
        .is_empty()
    );
}

#[test]
fn a_suite_that_did_not_list_cases_is_rejected() {
    let stopped = Run {
        status: 1,
        stdout: "no case was run\n".into(),
    };
    assert!(
        !verified(
            RUNTIME,
            &stopped,
            &stopped,
            &BTreeMap::new(),
            &BTreeSet::new()
        )
        .is_empty()
    );
}

fn rejection_problems(
    row: &str,
    diagnosis: &str,
    rejection_counts: (usize, usize),
    listed: BTreeSet<&str>,
) -> Vec<String> {
    let rows = format!("{row}{diagnosis}{PASSING}{PENDING}");
    let discovery = format!("{row}{DISCOVERY}");
    let status = if row.starts_with("FAILED") { 1 } else { 2 };
    checked(
        &discovery,
        &rows,
        REASON,
        rejection_counts,
        (1, 0, 1),
        (status, status),
        (REJECTED, &listed),
    )
}

#[test]
fn a_listed_rejection_must_fail_by_not_being_rejected() {
    let name = BTreeSet::from(["conformance.language.rejected::children.hgl::whole"]);
    let failed = format!("FAILED   rejection   {REJECTION}\n");
    assert!(rejection_problems(&failed, NOT_REJECTED, (0, 1), name.clone()).is_empty());

    let passed = format!("passed   rejection   {REJECTION}\n");
    assert!(!rejection_problems(&passed, "", (1, 0), name.clone()).is_empty());
    let wrong = "    expected phase/payload.unguarded on line 49: found type/type.mismatch\n";
    assert!(!rejection_problems(&failed, wrong, (0, 1), name.clone()).is_empty());
    assert!(!rejection_problems(&failed, NOT_REJECTED, (0, 1), BTreeSet::new()).is_empty());
    assert!(!rejection_problems("", "", (0, 0), name).is_empty());
}

#[test]
fn a_listed_rejection_finds_a_const_function_by_its_name() {
    let row = "FAILED   rejection   spec/hgl_core/tests/conformance/language/rejected/instances.hgl:21 const fn climbed\n";
    let detail = "    expected type/generic.instance_limit on line 23 of spec/hgl_core/tests/conformance/language/rejected/instances.hgl: not reported\n";
    let listed = BTreeSet::from(["conformance.language.rejected::instances.hgl::climbed"]);
    assert!(rejection_problems(row, detail, (0, 1), listed).is_empty());
}

#[test]
fn accepts_the_hgraph_targets_words_even_when_every_case_is_listed() {
    let rows = "not run  executable  conformance.runtime::pending\n";
    let reason = "    fixture.hgl:3:4: the hgraph target does not write an eval yet\n";
    let counts =
        "rejection cases: 0 passed, 0 failed\nexecutable cases: 0 passed, 0 failed, 1 not run\n";
    let inventory = Run {
        status: 2,
        stdout: rows.into(),
    };
    let result = Run {
        status: 2,
        stdout: format!("{rows}{reason}{counts}"),
    };
    let expected = BTreeMap::from([("conformance.runtime::pending", "an eval")]);
    assert!(verified(RUNTIME, &inventory, &result, &expected, &BTreeSet::new()).is_empty());
    assert_eq!(gaps_of(CoreTarget::Hgraph, &result).unwrap(), expected);

    let other = Run {
        status: 2,
        stdout: result.stdout.replace("hgraph target", "other target"),
    };
    assert!(!verified(RUNTIME, &inventory, &other, &expected, &BTreeSet::new()).is_empty());
    assert!(gaps_of(CoreTarget::Hgraph, &other).unwrap().is_empty());
}

#[test]
fn writes_only_hgraph_gaps_and_preserves_the_failing_tables() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let file = scratch.path().join("unsupported_cases.toml");
    let tables = "# Rejection header\n[rejections]\n\"missing\" = [\"conformance.runtime::x::name\"]\n\n# Difference header\n[differences]\n\"hgl_core#1\" = [\n    \"conformance.runtime::other\",\n]\n";
    let old =
        format!("# Header\n\n\"stale reason\" = [\"conformance.runtime::stale\"]\n\n{tables}");
    let gaps = BTreeMap::from([("conformance.runtime::pending", "an \"eval\"")]);
    write_list(&file, &old, &gaps)?;
    assert_eq!(
        fs::read_to_string(&file)?,
        format!(
            "# Header\n\n\"an \\\"eval\\\"\" = [\n    \"conformance.runtime::pending\",\n]\n\n{tables}"
        ),
    );
    Ok(())
}

#[test]
fn a_rejection_key_keeps_the_nested_path_under_its_own_root() {
    let nested = "spec/hgl_core/tests/conformance/language/rejected/programs/bell.hgl:5 fn cold";
    assert_eq!(
        rejection_key(REJECTED, &directory(REJECTED), nested).as_deref(),
        Some("conformance.language.rejected::programs/bell.hgl::cold"),
    );
    assert_eq!(rejection_key(RUNTIME, &directory(RUNTIME), nested), None);
    let other = "spec/hgl_core/tests/conformance/language/rejected_more/bell.hgl:5 fn cold";
    assert_eq!(rejection_key(REJECTED, &directory(REJECTED), other), None);
    // A directory of the suite may be named as one above it is (#1515).
    for inner in ["tests", "tests/conformance/language/rejected"] {
        let named = format!("{}/{inner}/bell.hgl:5 fn cold", REJECTED.root);
        let name = format!("spec/hgl_core/tests/{named}");
        assert_eq!(
            rejection_key(REJECTED, &directory(REJECTED), &name),
            Some(format!(
                "conformance.language.rejected::{inner}/bell.hgl::cold"
            )),
        );
        // And so may one above the checkout.
        let core = Path::new("/work/tests/core");
        assert_eq!(
            rejection_key(
                REJECTED,
                &suite_directory(core, REJECTED),
                &format!("/work/tests/core/tests/{named}")
            ),
            Some(format!(
                "conformance.language.rejected::{inner}/bell.hgl::cold"
            )),
        );
    }
}

/// TST-14 (#1514): a real-time case that lost its integration marker is
/// listed and passes in the normal run, with every count right.
#[test]
fn a_realtime_case_in_the_normal_run_is_named() {
    let none = BTreeSet::new();
    let problems = |module: &str| {
        let ran = format!("{PASSING}passed   executable  {module}::host_clock\n");
        let inventory = Run {
            status: 2,
            stdout: ran.replace("passed  ", "not run "),
        };
        let result = Run {
            status: 0,
            stdout: format!(
                "{ran}rejection cases: 0 passed, 0 failed\n\
                 executable cases: 2 passed, 0 failed, 0 not run\n"
            ),
        };
        verified(RUNTIME, &inventory, &result, &BTreeMap::new(), &none)
    };
    assert_eq!(
        problems("conformance.runtime.realtime"),
        [
            "a real-time case is in the normal run, without its integration marker: executable \
             conformance.runtime.realtime::host_clock"
        ]
    );
    assert!(problems("conformance.runtime.other").is_empty());

    // A rejection case of the tier is known by its file.
    let rejection = "spec/hgl_core/tests/conformance/runtime/realtime/host_clock.hgl:4 fn ticking";
    let inventory = Run {
        status: 2,
        stdout: format!("passed   rejection   {rejection}\n{DISCOVERY}"),
    };
    let result = Run {
        status: 0,
        stdout: format!(
            "passed   rejection   {rejection}\n{PASSING}{}\
             rejection cases: 1 passed, 0 failed\n\
             executable cases: 2 passed, 0 failed, 0 not run\n",
            PENDING.replace("not run ", "passed  "),
        ),
    };
    assert_eq!(
        verified(RUNTIME, &inventory, &result, &BTreeMap::new(), &none),
        [format!(
            "a real-time case is in the normal run, without its integration marker: \
             rejection {rejection}"
        )]
    );
}

#[test]
fn a_rejection_only_root_lists_no_executable_case() {
    // The language pack's rejected root alone (TST-14): its runner reports
    // no executable case and exits 0 in both runs.
    let rows = format!("passed   rejection   {REJECTION}\n");
    let counts = "rejection cases: 1 passed, 0 failed\nexecutable cases: none selected\n";
    let run = |stdout: String| Run { status: 0, stdout };
    let inventory = run(rows.clone());
    let result = run(format!("{rows}{counts}"));
    let none = BTreeSet::new();
    assert!(verified(REJECTED, &inventory, &result, &BTreeMap::new(), &none).is_empty());
    // The same output from a root that must list executable cases.
    assert!(!verified(RUNTIME, &inventory, &result, &BTreeMap::new(), &none).is_empty());
    // Zero counts written in the long form do not match an empty selection.
    let long =
        "rejection cases: 1 passed, 0 failed\nexecutable cases: 0 passed, 0 failed, 0 not run\n";
    assert!(
        !verified(
            REJECTED,
            &inventory,
            &run(format!("{rows}{long}")),
            &BTreeMap::new(),
            &none
        )
        .is_empty()
    );
    // A rejected root that lists no rejection case.
    let only = run(PASSING.to_owned());
    let counts =
        "rejection cases: 0 passed, 0 failed\nexecutable cases: 1 passed, 0 failed, 0 not run\n";
    let passing = run(format!("{PASSING}{counts}"));
    assert!(
        !verified(
            REJECTED,
            &Run { status: 2, ..only },
            &passing,
            &BTreeMap::new(),
            &none
        )
        .is_empty()
    );
}

#[test]
fn listed_names_belong_to_a_suite_module() -> Result<()> {
    let known: KnownGaps = toml::from_str(
        "\"an eval\" = [\"conformance.runtime::pending\"]\n[rejections]\n\"missing\" = [\"conformance.language.rejected::programs/bell.hgl::cold\"]\n",
    )?;
    assert!(listed_cases(&known).is_ok());
    let old: KnownGaps = toml::from_str("\"an eval\" = [\"conformance::pending\"]\n")?;
    assert!(listed_cases(&old).is_err());
    Ok(())
}

#[test]
fn a_listed_difference_fails_by_its_trace_alone() -> Result<()> {
    let known: KnownGaps =
        toml::from_str("[differences]\n\"hgl_core#1\" = [\"conformance.runtime::other\"]\n")?;
    let (gaps, failing) = listed_cases(&known)?;
    let row = |status: &str| format!("{status} executable  conformance.runtime::other\n");
    let inventory = Run {
        status: 2,
        stdout: row("not run "),
    };
    let result = |status, detail: &str, counts| Run {
        status: i32::from(status == "FAILED  "),
        stdout: format!(
            "{}{detail}rejection cases: 0 passed, 0 failed\nexecutable cases: {counts}, 0 not run\n",
            row(status)
        ),
    };
    let problems = |run: &Run| verified(RUNTIME, &inventory, run, &gaps, &failing);

    let trace = "    x.hgl:3:4: the traces differ at 2us from the start: the eval has 7, and the trace written out has nothing\n";
    assert_eq!(
        problems(&result("FAILED  ", trace, "0 passed, 1 failed")),
        Vec::<String>::new()
    );
    // Another failure, and a case that passes and is to leave the list.
    let raised = "    x.hgl:3:4: the node failed\n";
    assert_eq!(
        problems(&result("FAILED  ", raised, "0 passed, 1 failed")),
        ["listed difference is now FAILED: conformance.runtime::other"]
    );
    assert_eq!(
        problems(&result("passed  ", "", "1 passed, 0 failed")),
        ["listed difference is now passed: conformance.runtime::other"]
    );
    Ok(())
}
