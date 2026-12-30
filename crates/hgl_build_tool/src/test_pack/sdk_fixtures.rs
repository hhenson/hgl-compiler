//! Run the SDK fixtures that a change adds or edits (#4478), each through
//! its suite of the SDK harness. A Ready run has a short time limit. The
//! landing gate's lists hold most suites, and `--landing` runs the changed
//! fixtures of the others there.

use std::collections::BTreeSet;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use hgl_driver::source::parse_program_as_written;
use hgl_driver::tree::SourcePath;

use super::{Pack, Program, Report, changed, checked, children, execute_harness, sdk_harness};
use crate::{
    Result,
    packed::{self, timing},
};

/// How long the fixtures may take, in a Ready run and in the landing gate.
/// HGL_CHANGED_FIXTURE_SECONDS replaces either.
const LIMITS: [u64; 2] = [600, 4200];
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

/// TST-14, TST-17: whether `file` has a case that the suite of `case` runs,
/// or any case at all where no suite runs its folder. A companion module
/// has none.
fn has_cases(file: &Path, case: Option<&Case>) -> Result<bool> {
    if case.is_some_and(|case| case.file.is_none()) {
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
        case.is_none_or(|case| case.test == "fixtures::integration"),
    )
    .iter()
    .any(|(_, place)| place.file == shown))
}

/// The SDK tests in the harness, or None where it did not list them in time.
/// A filter that names no test would pass.
fn listed(tree: &Path, program: &Program, deadline: Instant) -> Result<Option<BTreeSet<String>>> {
    let output = changed::discovery_output(
        Command::new(tree.join(&program.path))
            .current_dir(tree.join(&program.crate_dir))
            .env("HGL_TEST_ROOT", tree)
            .args(["--list", "--ignored", "--format=terse"]),
        deadline,
    )?;
    let Some(output) = output else {
        return Ok(None);
    };
    Ok(Some(
        std::str::from_utf8(&output)?
            .lines()
            .filter_map(|line| line.strip_suffix(": test"))
            .map(str::to_owned)
            .collect(),
    ))
}

/// The tests that the landing gate runs from its lists.
fn gate_tests(tree: &Path) -> Result<BTreeSet<String>> {
    let mut tests = BTreeSet::new();
    for list in ["gate.txt", "integration.txt"] {
        let names = fs::read_to_string(tree.join(HARNESS).join(list))?;
        tests.extend(names.lines().map(str::to_owned));
    }
    Ok(tests)
}

/// Archive the launcher with only what [`start`] reads, so that a step with
/// no fixture to run does not unpack the test programs.
pub(super) fn pack(stage: &Path, archive: &Path) -> Result<()> {
    let tree = stage.join("tree");
    let mut files: Vec<PathBuf> = changed::comparison_files(&tree)
        .into_iter()
        .map(PathBuf::from)
        .collect();
    files.extend(["gate.txt", "integration.txt"].map(|list| Path::new(HARNESS).join(list)));
    if let Some(diff) = changed::fixture_paths(&tree)? {
        let fixtures = changed_fixtures(&tree, &diff);
        files.extend(fixtures.iter().map(|file| Path::new(FIXTURES).join(file)));
    }
    checked(
        Command::new("tar")
            .current_dir(stage)
            .arg("-cf")
            .arg(std::path::absolute(archive)?)
            .arg("hgl-tests")
            .args(files.iter().map(|file| Path::new("tree").join(file))),
    )
}

/// The fixtures for this run, from the pack's comparison. Without one a
/// Ready run says so and passes. The landing gate fails, for no later step
/// would run what it leaves out.
fn selected(tree: &Path, landing: bool) -> Result<BTreeSet<PathBuf>> {
    let Some(diff) = changed::fixture_paths(tree)? else {
        if landing {
            return Err("no base given: the changed SDK fixtures are not known".into());
        }
        println!("no base given: the change's own SDK fixtures were not run");
        return Ok(BTreeSet::new());
    };
    let mut fixtures = changed_fixtures(tree, &diff);
    if landing {
        let gate = gate_tests(tree)?;
        fixtures.retain(|fixture| suite_case(fixture, &gate).is_none());
    }
    if fixtures.is_empty() {
        println!("No changed SDK fixtures to run");
    }
    Ok(fixtures)
}

/// Unpack the test programs and the SDK over the small archive of [`pack`]
/// and start again with them, only where there is a fixture to run.
pub(super) fn start(root: &Path, programs: &Path, sdk: &Path, landing: bool) -> Result<u8> {
    if selected(&root.join("tree"), landing)?.is_empty() {
        return Ok(0);
    }
    let unpack = |archive: &Path, members: &[&str]| {
        let archive = std::path::absolute(archive)?;
        checked(
            Command::new("tar")
                .current_dir(root)
                .arg("-xf")
                .arg(archive)
                .args(members),
        )
    };
    // Not `hgl-tests`, which is running.
    unpack(programs, &["tree"])?;
    unpack(sdk, &[])?;
    Err(Command::new(root.join("with-sdk"))
        .arg(env::current_exe()?)
        .args(["packed", "sdk-fixtures"])
        .args(landing.then_some("--landing"))
        .exec()
        .into())
}

/// Run the fixtures of the pack's comparison with the packed SDK.
pub(super) fn run(tree: &Path, pack: &Pack, landing: bool) -> Result<u8> {
    let fixtures = selected(tree, landing)?;
    if fixtures.is_empty() {
        return Ok(0);
    }
    // Without an SDK the harness's tests pass and check nothing.
    if env::var_os("HGL_HGRAPH_SDK").is_none_or(|sdk| sdk.is_empty()) {
        return Err("HGL_HGRAPH_SDK is not set: start this command through with-sdk".into());
    }
    let limit = match env::var("HGL_CHANGED_FIXTURE_SECONDS") {
        Ok(value) => value.parse()?,
        Err(env::VarError::NotPresent) => LIMITS[usize::from(landing)],
        Err(error) => return Err(error.into()),
    };
    children::watch()?;
    let limit = Duration::from_secs(limit);
    run_fixtures(tree, sdk_harness(pack)?, &fixtures, limit, landing)
}

fn run_fixtures(
    tree: &Path,
    program: &Program,
    fixtures: &BTreeSet<PathBuf>,
    limit: Duration,
    landing: bool,
) -> Result<u8> {
    let clock = Instant::now();
    let deadline = clock + limit;
    let start = timing::now();
    let timings = tempfile::tempdir()?;
    let store = packed::shares_objects()
        .then(tempfile::tempdir)
        .transpose()?;
    let launcher = env::current_exe()?;
    let tests = listed(tree, program, deadline)?;
    let report = Report::default();
    let mut ran = 0;
    let mut failed = Vec::new();
    let mut late = Vec::new();
    for fixture in fixtures {
        let shown = Path::new(FIXTURES).join(fixture);
        let Some(tests) = tests.as_ref().filter(|_| Instant::now() < deadline) else {
            late.push(shown);
            continue;
        };
        let case = suite_case(fixture, tests);
        if !has_cases(&tree.join(&shown), case.as_ref())? {
            println!(
                "not run here: {} (it has no case of its own)",
                shown.display()
            );
            continue;
        }
        let Some(case) = case else {
            failed.push(format!(
                "{} has cases, and no suite of {HARNESS}/fixtures.rs runs its folder",
                shown.display()
            ));
            continue;
        };
        // Reading the file took time too.
        if Instant::now() >= deadline {
            late.push(shown);
            continue;
        }
        println!("Running {}", shown.display());
        let began = Instant::now();
        let code = execute_harness(
            tree,
            program,
            &report,
            Some(&case.test),
            |command| {
                command
                    .env_remove(FILE)
                    .env_remove("HGL_PACKED_CXX")
                    .env_remove("HGL_PACKED_OBJECTS")
                    .env("HGL_PACKED_SDK_TIMING", timings.path())
                    .args(["--ignored", "--exact", "--color=never", "--"])
                    .arg(&case.test);
                if let Some(file) = &case.file {
                    command.env(FILE, file);
                }
                if let Some(store) = &store {
                    command
                        .env("HGL_PACKED_CXX", &launcher)
                        .env("HGL_PACKED_OBJECTS", store.path());
                }
            },
            |child| children::wait_until(child, deadline),
        )
        .map_err(|error| error.to_string())?;
        let Some(code) = code else {
            late.push(shown);
            continue;
        };
        ran += 1;
        println!("{} took {:.2?}", shown.display(), began.elapsed());
        if code != 0 {
            failed.push(format!("{} failed", shown.display()));
        }
    }
    let elapsed = clock.elapsed();
    timing::report(timings.path(), start, elapsed, io::stdout().lock())?;
    println!("Ran {ran} changed SDK fixtures in {elapsed:.2?}");
    for fixture in late {
        let fixture = fixture.display();
        if landing {
            // No later step would run it.
            failed.push(format!("{fixture} did not run in the step's time limit"));
        } else {
            println!("not run here: {fixture} (the step's time limit; the landing gate runs it)");
        }
    }
    for failure in &failed {
        println!("error: {failure}");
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
            ("unknown/library.hgl", "module library\n"),
        ];
        let (root, program) = pack(&fixtures)?;
        let tree = root.path();
        let limit = Duration::from_secs(600);
        let run =
            |fixtures: &[(&str, &str)]| run_fixtures(tree, &program, &all(fixtures), limit, false);
        assert_eq!(run(&fixtures)?, 1);
        assert_eq!(
            fs::read_to_string(tree.join("ran"))?,
            "fixtures::calls bad.hgl\nfixtures::full_graph good.hgl\n"
        );
        assert_eq!(run(&fixtures[1..])?, 0);
        Ok(())
    }

    /// No other run would find a case in a folder that has no suite.
    #[test]
    fn a_case_that_no_suite_runs_fails() -> Result<()> {
        for source in [PASSES, "module m\nintegration_test live { assert true }\n"] {
            let fixtures = [("unknown/other.hgl", source)];
            let (root, program) = pack(&fixtures)?;
            let limit = Duration::from_secs(600);
            let code = run_fixtures(root.path(), &program, &all(&fixtures), limit, false)?;
            assert_eq!(code, 1);
            assert!(!root.path().join("ran").exists());
        }
        Ok(())
    }

    /// The landing gate runs what a Ready run had no time for, by its lists
    /// or by the step for the other suites.
    #[test]
    fn the_landing_step_has_the_suites_that_the_gate_lists_leave_out() -> Result<()> {
        let fixtures = [("calls/one.hgl", PASSES), ("full/graph/two.hgl", PASSES)];
        let (root, program) = pack(&fixtures)?;
        let tree = root.path();
        let gate = gate_tests(tree)?;
        let mut left = all(&fixtures);
        left.retain(|fixture| suite_case(fixture, &gate).is_none());
        assert_eq!(left, all(&fixtures[1..]));
        assert_eq!(
            run_fixtures(tree, &program, &left, Duration::ZERO, true)?,
            1
        );
        assert_eq!(
            run_fixtures(tree, &program, &left, Duration::ZERO, false)?,
            0
        );
        assert!(!tree.join("ran").exists());
        Ok(())
    }

    /// The small archive is enough to choose the fixtures of either step.
    #[test]
    fn the_small_archive_holds_what_the_choice_reads() -> Result<()> {
        let fixtures = [
            ("calls/one.hgl", PASSES),
            ("calls/same.hgl", PASSES),
            ("full/graph/two.hgl", PASSES),
        ];
        let (root, _) = pack(&fixtures)?;
        let stage = tempfile::tempdir()?;
        fs::write(stage.path().join("hgl-tests"), "")?;
        let tree = stage.path().join("tree");
        fs::rename(root.path(), &tree)?;
        fs::write(
            tree.join("target/debug/changed-test-cases.json"),
            r#"{"Compared":{"cases":[],"deferred_harnesses":[],"unexamined_harnesses":0}}"#,
        )?;
        fs::write(
            tree.join("target/debug/changed-test-paths"),
            format!("{FIXTURES}/calls/one.hgl\0{FIXTURES}/full/graph/two.hgl\0"),
        )?;
        let archive = stage.path().join("small.tar");
        super::pack(stage.path(), &archive)?;

        let small = tempfile::tempdir()?;
        let mut unpack = Command::new("tar");
        checked(unpack.current_dir(small.path()).arg("-xf").arg(&archive))?;
        assert!(small.path().join("hgl-tests").exists());
        let tree = small.path().join("tree");
        let changed = [fixtures[0], fixtures[2]];
        assert_eq!(selected(&tree, false)?, all(&changed));
        assert_eq!(selected(&tree, true)?, all(&changed[1..]));
        assert!(!tree.join(FIXTURES).join("calls/same.hgl").exists());
        assert!(!tree.join("target/debug/tests").exists());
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
            let gate = step(format!("{prefix}gate-sdk"));
            let mut env = gate["env"].as_table().unwrap().clone();
            // Only the gate retries a failed program.
            env.remove("HGL_AI_RETRY_PROGRAMS");
            for (name, trigger, first) in [
                ("run", "pull-request", "step:check-changed-fixtures"),
                ("gate", "train", "step:check-lists"),
            ] {
                let own = step(format!("{prefix}{name}-changed-fixtures"));
                assert_eq!(own["env"].as_table().unwrap(), &env, "{prefix}{name}");
                assert_eq!(own["platforms"], gate["platforms"], "{prefix}{name}");
                let on = own["on"].as_array().unwrap();
                assert_eq!(on, &[toml::Value::from(trigger)], "{prefix}{name}");
                let landing = own["run"].as_str().unwrap().ends_with(" --landing");
                assert_eq!(landing, name == "gate", "{prefix}{name}");
                let mut expected = needs(gate);
                expected.remove("step:check-lists");
                expected.insert(first.into());
                assert_eq!(needs(own), expected, "{prefix}{name}");
            }
        }
    }
}
