//! Run the SDK fixtures that a change adds or edits (#4478), each through
//! the suite of the SDK harness that the landing gate runs it with.

use std::collections::BTreeSet;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use hgl_driver::source::parse_program_as_written;
use hgl_driver::tree::SourcePath;

use super::{Pack, Program, Report, changed, children, execute_harness, sdk_harness};
use crate::{Result, packed::timing};

const LIMIT: Duration = Duration::from_secs(600);
const HARNESS: &str = "crates/hgl_cli/tests/hgraph";
const FIXTURES: &str = "crates/hgl_cli/tests/hgraph/fixtures";

/// The variable by which a suite of `hgraph/fixtures.rs` runs one file.
const FILE: &str = "HGL_FIXTURE_FILE";

/// The fixture beside the suites' folders, and its own test, which expects
/// some of its cases to fail.
const ALONE: (&str, &str) = (
    "demo.nullable_delta_expectations.hgl",
    "nullable_delta_expectations::nullable_delta_expectations_run_on_the_sdk",
);

/// The harness's test for one fixture.
#[derive(Debug, PartialEq, Eq)]
struct Case {
    test: String,
    /// The fixture's path in its suite's folder. None where the test has
    /// that one fixture only.
    file: Option<PathBuf>,
}

/// The changed fixtures that the tree still has, by their paths in [`FIXTURES`].
fn changed_fixtures(tree: &Path, diff: &[u8]) -> BTreeSet<PathBuf> {
    diff.split(|&byte| byte == 0)
        .map(|entry| Path::new(OsStr::from_bytes(entry)))
        .filter(|path| path.extension() == Some(OsStr::new("hgl")) && tree.join(path).is_file())
        .filter_map(|path| path.strip_prefix(FIXTURES).ok())
        .map(Path::to_owned)
        .collect()
}

/// The nearest folder above `fixture` that is a suite runs it. A suite's
/// test is named by its folder, with `_` for `/`.
fn suite_case(fixture: &Path, tests: &BTreeSet<String>) -> Option<Case> {
    if fixture == Path::new(ALONE.0) {
        return tests.contains(ALONE.1).then(|| Case {
            test: ALONE.1.to_owned(),
            file: None,
        });
    }
    fixture.ancestors().skip(1).find_map(|folder| {
        let test = format!("fixtures::{}", folder.to_str()?.replace('/', "_"));
        let file = fixture.strip_prefix(folder).ok()?.to_owned();
        tests.contains(&test).then_some(Case {
            test,
            file: Some(file),
        })
    })
}

/// TST-14, TST-17: whether the suite of `case` has a case written in `file`.
/// A companion module can have none.
fn has_cases(file: &Path, case: &Case) -> Result<bool> {
    if case.file.is_none() {
        return Ok(true);
    }
    let parsed = parse_program_as_written(
        &[SourcePath::given(file.to_owned())],
        Default::default(),
        true,
    )
    .map_err(|_| format!("cannot read {}", file.display()))?;
    let shown = file.display().to_string();
    Ok(hgl_runner::inventory(
        &parsed.sources,
        &parsed.files,
        &parsed.diagnostics,
        case.test == "fixtures::integration",
    )
    .iter()
    .any(|(_, place)| place.file == shown))
}

/// The SDK tests in the harness. A filter that names no test would pass.
fn listed(tree: &Path, program: &Program) -> Result<BTreeSet<String>> {
    let output = crate::output(
        Command::new(tree.join(&program.path))
            .current_dir(tree.join(&program.crate_dir))
            .env("HGL_TEST_ROOT", tree)
            .args(["--list", "--ignored", "--format=terse"]),
    )?;
    Ok(std::str::from_utf8(&output.stdout)?
        .lines()
        .filter_map(|line| line.strip_suffix(": test"))
        .map(str::to_owned)
        .collect())
}

/// Who runs a fixture that this step had no time for.
fn later(tree: &Path, test: &str) -> Result<&'static str> {
    for list in ["gate.txt", "integration.txt"] {
        let names = fs::read_to_string(tree.join(HARNESS).join(list))?;
        if names.lines().any(|name| name == test) {
            return Ok("the landing gate runs it");
        }
    }
    Ok("the nightly run has it, and the landing gate does not")
}

/// Run the fixtures of the pack's comparison with the packed SDK.
pub(super) fn run(tree: &Path, pack: &Pack) -> Result<u8> {
    let Some(diff) = changed::fixture_paths(tree)? else {
        println!("no base given: the change's own SDK fixtures were not run");
        return Ok(0);
    };
    let fixtures = changed_fixtures(tree, &diff);
    if fixtures.is_empty() {
        println!("No changed SDK fixtures");
        return Ok(0);
    }
    // Without an SDK the harness's tests pass and check nothing.
    if env::var_os("HGL_HGRAPH_SDK").is_none_or(|sdk| sdk.is_empty()) {
        return Err("HGL_HGRAPH_SDK is not set: start this command through with-sdk".into());
    }
    children::watch()?;
    run_fixtures(tree, sdk_harness(pack)?, &fixtures, LIMIT)
}

fn run_fixtures(
    tree: &Path,
    program: &Program,
    fixtures: &BTreeSet<PathBuf>,
    limit: Duration,
) -> Result<u8> {
    let clock = Instant::now();
    let deadline = clock + limit;
    let start = timing::now();
    let timings = tempfile::tempdir()?;
    let tests = listed(tree, program)?;
    let report = Report::default();
    let mut ran = 0;
    let mut failed = Vec::new();
    let mut left = Vec::new();
    for fixture in fixtures {
        let shown = Path::new(FIXTURES).join(fixture);
        let Some(case) = suite_case(fixture, &tests) else {
            left.push(format!("{} (no suite runs its folder)", shown.display()));
            continue;
        };
        if !has_cases(&tree.join(&shown), &case)? {
            left.push(format!("{} (it has no case of its own)", shown.display()));
            continue;
        }
        let began = Instant::now();
        let code = if began >= deadline {
            None
        } else {
            println!("Running {}", shown.display());
            execute_harness(
                tree,
                program,
                &report,
                Some(&case.test),
                |command| {
                    command
                        .env_remove(FILE)
                        .env("HGL_PACKED_SDK_TIMING", timings.path())
                        .args(["--ignored", "--exact", "--color=never", "--"])
                        .arg(&case.test);
                    if let Some(file) = &case.file {
                        command.env(FILE, file);
                    }
                },
                |child| children::wait_until(child, deadline),
            )
            .map_err(|error| error.to_string())?
        };
        let Some(code) = code else {
            left.push(format!(
                "{} (the step's time limit; {})",
                shown.display(),
                later(tree, &case.test)?
            ));
            continue;
        };
        ran += 1;
        println!("{} took {:.2?}", shown.display(), began.elapsed());
        if code != 0 {
            failed.push(shown);
        }
    }
    let elapsed = clock.elapsed();
    timing::report(timings.path(), start, elapsed, io::stdout().lock())?;
    println!("Ran {ran} changed SDK fixtures in {elapsed:.2?}");
    for fixture in left {
        println!("not run here: {fixture}");
    }
    for fixture in &failed {
        println!("error: {} failed", fixture.display());
    }
    Ok(u8::from(!failed.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::executable::publish_executable;
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const PASSES: &str = "module m\ntest passes { assert true }\n";

    /// Stands in for the SDK harness and records each run.
    const STAND_IN: &str = r#"#!/bin/sh
if [ "$1" = --list ]; then
    echo 'fixtures::calls: test'
    echo 'fixtures::full_graph: test'
    exit 0
fi
test "$1 $2 $4" = '--ignored --exact --' || exit 2
echo "$5 $HGL_FIXTURE_FILE" >> "$HGL_TEST_ROOT/ran"
case "$HGL_FIXTURE_FILE" in
    bad.hgl) exit 101 ;;
    slow.hgl) exec sleep 60 ;;
esac
"#;

    fn pack(fixtures: &[(&str, &str)]) -> Result<(tempfile::TempDir, Program)> {
        let root = tempfile::tempdir()?;
        let tree = root.path();
        for (path, source) in fixtures {
            let path = tree.join(FIXTURES).join(path);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, source)?;
        }
        fs::write(tree.join(HARNESS).join("gate.txt"), "fixtures::calls\n")?;
        fs::write(tree.join(HARNESS).join("integration.txt"), "")?;
        let path = PathBuf::from("target/debug/tests/hgl_cli-test-hgraph");
        publish_executable(
            &tree.join(&path),
            STAND_IN.as_bytes(),
            fs::Permissions::from_mode(0o755),
        );
        let program = Program {
            crate_dir: "crates/hgl_cli".into(),
            kind: "test".into(),
            label: "tests/hgraph.rs".into(),
            path,
        };
        Ok((root, program))
    }

    fn all(fixtures: &[(&str, &str)]) -> BTreeSet<PathBuf> {
        fixtures.iter().map(|(path, _)| path.into()).collect()
    }

    #[test]
    fn only_live_sdk_fixtures_are_taken_from_the_diff() -> Result<()> {
        let (root, _) = pack(&[("calls/one.hgl", PASSES), ("full/graph/two.hgl", PASSES)])?;
        let diff = b"crates/hgl_cli/tests/hgraph/fixtures/calls/one.hgl\0\
                     crates/hgl_cli/tests/hgraph/fixtures/calls/deleted.hgl\0\
                     crates/hgl_cli/tests/hgraph/gate.txt\0\
                     crates/hgl_cli/tests/fixtures/other.hgl\0";
        assert_eq!(
            changed_fixtures(root.path(), diff),
            BTreeSet::from([PathBuf::from("calls/one.hgl")])
        );
        assert!(changed_fixtures(root.path(), b"").is_empty());
        Ok(())
    }

    #[test]
    fn a_fixture_runs_in_the_suite_of_its_folder() {
        let tests = ["fixtures::calls", "fixtures::full_graph", ALONE.1];
        let tests = BTreeSet::from(tests.map(str::to_owned));
        let suite = |test: &str, file: &str| {
            Some(Case {
                test: test.into(),
                file: Some(file.into()),
            })
        };
        let of = |path: &str| suite_case(Path::new(path), &tests);
        assert_eq!(of("calls/a.hgl"), suite("fixtures::calls", "a.hgl"));
        assert_eq!(of("calls/in/a.hgl"), suite("fixtures::calls", "in/a.hgl"));
        assert_eq!(
            of("full/graph/a.hgl"),
            suite("fixtures::full_graph", "a.hgl")
        );
        assert_eq!(of("full/new/a.hgl"), None);
        assert_eq!(of("a.hgl"), None);
        assert_eq!(of(ALONE.0).unwrap().file, None);
    }

    /// Each fixture runs even after one fails. A companion has no case.
    #[test]
    fn each_changed_fixture_runs_once_and_a_failure_is_kept() -> Result<()> {
        let fixtures = [
            ("calls/bad.hgl", PASSES),
            ("calls/library.hgl", "module library\n"),
            ("full/graph/good.hgl", PASSES),
            ("unknown/other.hgl", PASSES),
        ];
        let (root, program) = pack(&fixtures)?;
        let tree = root.path();
        fs::create_dir_all(tree.join(&program.crate_dir))?;
        let run = |fixtures: &BTreeSet<PathBuf>| run_fixtures(tree, &program, fixtures, LIMIT);
        assert_eq!(run(&all(&fixtures))?, 1);
        assert_eq!(
            fs::read_to_string(tree.join("ran"))?,
            "fixtures::calls bad.hgl\nfixtures::full_graph good.hgl\n"
        );
        assert_eq!(run(&all(&fixtures[1..]))?, 0);
        Ok(())
    }

    /// The fixture that runs at the limit is stopped, and none starts after
    /// it. Neither fails the step.
    #[test]
    fn what_does_not_fit_is_left_to_a_later_run() -> Result<()> {
        let fixtures = [("calls/slow.hgl", PASSES), ("full/graph/z.hgl", PASSES)];
        let (root, program) = pack(&fixtures)?;
        let tree = root.path();
        let limit = Duration::from_secs(2);
        assert_eq!(run_fixtures(tree, &program, &all(&fixtures), limit)?, 0);
        // A slow host can reach the limit before the first fixture starts.
        let ran = fs::read_to_string(tree.join("ran")).unwrap_or_default();
        assert!(!ran.contains("z.hgl"), "{ran}");
        assert_eq!(later(tree, "fixtures::calls")?, "the landing gate runs it");
        assert!(later(tree, "fixtures::full_graph")?.contains("nightly"));
        Ok(())
    }

    /// [`suite_case`] finds a suite by its folder's name.
    #[test]
    fn each_suite_is_named_by_its_folder() {
        let mut suites = 0;
        for line in include_str!("../../../hgl_cli/tests/hgraph/fixtures.rs").lines() {
            let Some(suite) = line.strip_prefix("suite!(") else {
                continue;
            };
            let (name, folder) = suite
                .strip_suffix("\");")
                .and_then(|suite| suite.split_once(", \""))
                .unwrap_or_else(|| panic!("unread suite: {line}"));
            assert_eq!(name, folder.replace('/', "_"));
            suites += 1;
        }
        assert!(suites > 0, "no suite");
    }

    /// A fixture is built here as the gate builds it, and only after it has
    /// checked.
    #[test]
    fn the_steps_build_as_the_gate_does() {
        let tests: toml::Value = toml::from_str(include_str!("../../../../tests.toml")).unwrap();
        let step = |name: String| {
            tests["step"]
                .as_array()
                .unwrap()
                .iter()
                .find(|step| step["name"].as_str() == Some(name.as_str()))
                .unwrap_or_else(|| panic!("missing {name}"))
        };
        let needs = |step: &toml::Value| -> BTreeSet<String> {
            let needs = step["needs"].as_array().unwrap().iter();
            needs.map(|need| need.as_str().unwrap().into()).collect()
        };
        for prefix in ["", "macos-"] {
            let own = step(format!("{prefix}run-changed-fixtures"));
            let gate = step(format!("{prefix}gate-sdk"));
            let mut env = gate["env"].as_table().unwrap().clone();
            // Only the gate retries a failed program.
            env.remove("HGL_AI_RETRY_PROGRAMS");
            assert_eq!(own["env"].as_table().unwrap(), &env, "{prefix}");
            assert_eq!(own["platforms"], gate["platforms"], "{prefix}");
            let mut expected = needs(gate);
            expected.remove("step:check-lists");
            expected.insert("step:check-changed-fixtures".into());
            assert_eq!(needs(own), expected, "{prefix}");
        }
    }
}
