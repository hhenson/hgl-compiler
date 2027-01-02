//! The driver on a program whose nodes are written by hand,
//! `tests/goldens/scalar`: `chain_10` and `chain_out_10` of the baseline
//! programs, as the crates of `bench.common` and `bench.scalar` and the `main`.
//! All but the nodes is what the transpiler writes, which a test of `hgl_rust`
//! compares. Its HGL is in `hgl/`, and `hgraph.txt` is hgraph's record of that,
//! made with `hgl test hgl --target hgraph --record hgraph.txt`. `generated` is
//! of programs that the transpiler writes whole.
//!
//! The tests that build it need Cargo, which the hosts that run the tests of a
//! pull request do not have. The builder runs them (`pr-rust-cases` of
//! `recipe.toml` for a change of the Rust target, `hgl-rust-cargo` on main), and
//! by hand `cargo test -p hgl_rust_driver -- --ignored` does.

use std::fs;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::{Barrier, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use hgl_analyser::core_base::supply_core;
use hgl_diagnostics::Location;
use hgl_driver::launch::run_cases;
use hgl_driver::record::TestRecord;
use hgl_driver::target::{LimitArgs, Optimisation};
use hgl_rust::{Crate, File, Test};
use hgl_source::Span;

use super::*;
use crate::profile::Profile;

mod generated;
mod packs;
mod shared_runtime;

const COMMON: &str = "crates/bench_common/src/lib.rs";
const SCALAR: &str = "crates/bench_scalar/src/lib.rs";
const MAIN: &str = "program/src/main.rs";

fn golden() -> PathBuf {
    hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("tests/goldens/scalar")
}

/// The files and crates of the hand-made program, with no test.
fn written_by_hand() -> Output {
    let files = [COMMON, SCALAR, MAIN].map(|path| File {
        path: path.to_string(),
        text: fs::read_to_string(golden().join(path)).unwrap(),
    });
    let made = |name: &str, uses: &[&str]| Crate {
        name: name.to_string(),
        uses: uses.iter().map(ToString::to_string).collect(),
    };
    Output {
        files: files.into(),
        crates: vec![
            made("bench_common", &["hgl_engine", "hgl_value_rules"]),
            made(
                "bench_scalar",
                &[
                    "bench_common",
                    "hgl_engine",
                    "hgl_test_host",
                    "hgl_value_rules",
                ],
            ),
            made(hgl_rust::PROGRAM, &["bench_scalar", "hgl_test_host"]),
        ],
        tests: Vec::new(),
    }
}

/// A program with its checked HGL, as `hgl test` has them.
struct Checked {
    output: Output,
    report: Report,
    sources: SourceMap,
    arguments: TestArgs,
}

impl Checked {
    fn prepare(arguments: &TestArgs) -> (SourceMap, hgl_runner::PreparedRun) {
        Self::prepare_parsed(Self::parse(arguments))
    }

    /// The same for a program with a part of core of its own, which stands beside the
    /// pinned core here. The driver takes a file of `module core` for the whole of core and
    /// supplies none (UNIT-11). An operator has no declaration then, and no test can run.
    fn prepare_beside_core(arguments: &TestArgs) -> (SourceMap, hgl_runner::PreparedRun) {
        let mut parsed = Self::parse(arguments);
        assert_eq!(parsed.supplied, 0, "the program has no part of core");
        let core = supply_core(&mut parsed.sources, &mut parsed.diagnostics);
        parsed.files.extend(core.unwrap());
        Self::prepare_parsed(parsed)
    }

    fn parse(arguments: &TestArgs) -> Parsed {
        let limits = hgl_parser::Limits::default();
        let inputs = ProgramSources::read(&arguments.roots).ok().unwrap();
        parse_sources(&inputs, limits, None, true).ok().unwrap()
    }

    fn prepare_parsed(parsed: Parsed) -> (SourceMap, hgl_runner::PreparedRun) {
        let sources = parsed.sources;
        let prepared = hgl_runner::prepare_all(
            &sources,
            &parsed.files,
            &parsed.kept,
            &parsed.diagnostics,
            &Selection::default(),
            &[],
        );
        (sources, prepared)
    }

    /// Check and transpile a single module in the test's scratch directory.
    fn from_source(directory: &Path, source: &str) -> Self {
        let file = directory.join("m.hgl");
        fs::write(&file, source).unwrap();
        let arguments = arguments(&file, &directory.join("w"));
        let (sources, prepared) = Self::prepare(&arguments);
        Self {
            output: transpiled(&prepared.program.unwrap(), &mut Diagnostics::new()),
            report: prepared.report,
            sources,
            arguments,
        }
    }

    /// The hand-made program, to be built in `keep`.
    fn new(keep: &Path) -> Self {
        let arguments = arguments(&golden().join("hgl"), keep);
        let (sources, prepared) = Self::prepare(&arguments);
        let report = prepared.report;
        let mut output = written_by_hand();
        output.tests = report
            .cases
            .iter()
            .map(|case| {
                let (module, name) = case.identity.split_once("::").unwrap();
                let text = sources.file(case.file).text();
                let start = text.find(&format!("test {name} ")).unwrap();
                let start = (start + text[start..].find("eval").unwrap()) as u32;
                Test {
                    module: module.to_string(),
                    name: name.to_string(),
                    integration: false,
                    timeout: None,
                    blocked: None,
                    statements: vec![Location::new(case.file, Span::new(start, start + 4))],
                }
            })
            .collect();
        assert_eq!(output.tests.len(), 2);
        Self {
            output,
            report,
            sources,
            arguments,
        }
    }

    /// The program with `from`, which the file `path` has once, made `to`.
    fn with(&self, path: &str, from: &str, to: &str) -> Output {
        let mut output = self.output.clone();
        let mut files = output.files.iter_mut();
        let file = files.find(|file| file.path == path).unwrap();
        assert_eq!(file.text.matches(from).count(), 1, "{from}");
        file.text = file.text.replace(from, to);
        output
    }

    /// NUM-3, NUM-12: fail both cases without changing the source length.
    fn divides_by_zero(&self) -> Output {
        self.with(SCALAR, "modulo(sum, 1000003)", "modulo(sum, 0      )")
    }

    /// Builds `output` and runs its tests: how many crates were compiled, and
    /// the outcome and ending of each test. The error is that of the build.
    fn run(&self, output: &Output) -> Result<(usize, Vec<(CaseOutcome, String)>), String> {
        let (compiled, ran) = self.records(output)?;
        let ran = ran
            .into_iter()
            .map(|(outcome, record)| (outcome, record.ending()));
        Ok((compiled, ran.collect()))
    }

    /// As [`Self::run`], with the whole record of each test.
    fn records(&self, output: &Output) -> Result<(usize, Vec<(CaseOutcome, TestRecord)>), String> {
        let cases = self.report.cases.iter();
        let cases: Vec<_> = cases
            .map(|case| test_case(case, output, &self.sources))
            .collect();
        let chosen: Vec<_> = cases.iter().collect();
        build_and_run(&self.arguments, output, &chosen, true)
    }

    /// The place of the only statement of test `index`, as a report has it.
    fn place(&self, index: usize) -> String {
        place(&self.sources, self.output.tests[index].statements[0])
    }
}

/// Build once and hold the workspace lock until all selected cases finish.
/// Return the number of crates compiled and each outcome in selection order.
fn build_and_run(
    args: &TestArgs,
    output: &Output,
    chosen: &[&TestCase],
    recording: bool,
) -> Result<(usize, Vec<(CaseOutcome, TestRecord)>), String> {
    let workspace = Workspace::open(args.keep.as_deref(), &args.roots)?;
    let built = workspace.build(output, args.jobs, args.optimisation)?;
    let jobs = args.jobs.map(|jobs| jobs.to_string());
    let host = Host {
        directory: &workspace.directory,
        executable: &|_| built.executable.clone(),
        enforces_time_limits: false,
        libraries: None,
        jobs: jobs.as_deref(),
        written: &|_| {},
    };
    Ok((built.compiled, run_cases(chosen, Ok(&host), recording)))
}

/// The arguments of `hgl test ROOT --keep KEEP`.
fn arguments(root: &Path, keep: &Path) -> TestArgs {
    let limits = hgl_parser::Limits::default();
    TestArgs {
        roots: vec![SourcePath::given(root.to_path_buf())],
        debug_build: None,
        optimisation: Optimisation::None,
        keep: Some(keep.to_path_buf()),
        record: None,
        results_json: None,
        limits: LimitArgs {
            nesting_limit: limits.nesting,
            tree_depth_limit: limits.tree_depth,
            lowering: Limits::default(),
        },
        denied: vec![],
        // `CARGO_BUILD_JOBS` says, which the builder sets.
        jobs: None,
        no_pch: false,
    }
}

/// What a standalone `cargo build` in the workspace says on standard error.
fn built_by_hand(directory: &Path) -> String {
    said_by(by_hand(directory, "build"))
}

/// What `cargo` says on standard error. It has to succeed.
fn said_by(mut cargo: std::process::Command) -> String {
    let output = cargo.output().unwrap();
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        output.status.success(),
        "{said}{}",
        String::from_utf8_lossy(&output.stdout)
    );
    said
}

/// Cargo's `command` in an emitted workspace, offline and with the emitted profile.
fn by_hand(directory: &Path, command: &str) -> std::process::Command {
    let mut cargo = std::process::Command::new("cargo");
    cargo
        .args([command, "--offline", "--quiet"])
        .args(cargo::OWN_BUILD_DIRECTORY)
        .env_remove("CARGO_TARGET_DIR")
        // The gate builds the test harness with debug = 0. Use the emitted
        // profile here so Cargo doesn't ask rustc to strip its debug info.
        .env_remove("CARGO_PROFILE_DEV_DEBUG")
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .current_dir(directory);
    cargo
}

/// How many test threads there are, where the environment says it. The builder
/// has as many as the step has jobs, and gives each test's Cargo one job.
fn test_threads() -> Option<NonZeroUsize> {
    std::env::var("RUST_TEST_THREADS").ok()?.parse().ok()
}

/// Gives `cargo` the jobs of all the test threads: for a test that runs [`alone`].
fn with_all_jobs(mut cargo: std::process::Command) -> std::process::Command {
    if let Some(threads) = test_threads() {
        cargo.env("CARGO_BUILD_JOBS", threads.to_string());
    }
    cargo
}

/// Read by each test that has a [`scratch`] directory, written by one [`alone`].
static RUNNING: RwLock<()> = RwLock::new(());

/// Waits until no test has a [`scratch`] directory, and lets none have one while
/// the value lives. The caller may then use the jobs of all the test threads.
fn alone() -> RwLockWriteGuard<'static, ()> {
    // A test that failed poisons the lock, which guards no data.
    RUNNING.write().unwrap_or_else(PoisonError::into_inner)
}

/// A directory for a test's workspace, removed when the value is dropped.
pub(crate) struct Scratch {
    directory: tempfile::TempDir,
    _running: RwLockReadGuard<'static, ()>,
}

impl Scratch {
    /// The directory, which is there until the value is dropped.
    pub(crate) fn path(&self) -> &Path {
        self.directory.path()
    }
}

/// A new directory. A test has one at a time: a second could wait for a test that
/// is to run [`alone`], which waits for the first.
pub(crate) fn scratch() -> Scratch {
    Scratch {
        _running: RUNNING.read().unwrap_or_else(PoisonError::into_inner),
        directory: tempfile::tempdir().unwrap(),
    }
}

/// Every text of an outcome.
fn said(outcome: &CaseOutcome) -> &str {
    match outcome {
        CaseOutcome::Passed => "passed",
        other => other.reason().unwrap(),
    }
}

/// CTRL-5: `test` and `emit` lower under the limits that the command gives. What follows
/// the outer `if` is written in both of its branches. The default limit admits that one
/// extra copy, and a limit of zero does not.
#[test]
fn the_commands_limits_reach_lowering() {
    let directory = scratch();
    let source = include_str!("../../hgl_cli/tests/fixtures/demo.copied_continuation.hgl");
    let mut checked = Checked::from_source(directory.path(), source);
    let text = hgl_lower::reasons::CONTINUATION_LIMIT.text;
    let blocked = &checked.output.tests[0].blocked;
    assert!(blocked.is_none(), "{blocked:?}");

    // No case can run, so Cargo is not started.
    let results = directory.path().join("results.json");
    checked.arguments.limits.lowering.returning_passes = 0;
    checked.arguments.results_json = Some(results.clone());
    let _ = HglRust.test(&checked.arguments, &Selection::default(), None);
    let rows: Vec<hgl_driver::case_results::CaseResult> =
        serde_json::from_slice(&fs::read(results).unwrap()).unwrap();
    assert_eq!(rows.len(), 1);
    let reason = rows[0].reason.as_deref().unwrap();
    assert!(reason.contains(text), "{reason}");

    let (sources, prepared) = Checked::prepare(&checked.arguments);
    let program = prepared.program.unwrap();
    let writes = |name: &str, limits: &Limits| {
        let out = directory.path().join(name);
        let (trees, diagnostics) = (SourceTrees::default(), Diagnostics::new());
        let _ = HglRust.emit(&program, &sources, &trees, limits, diagnostics, &out);
        out.join("Cargo.toml").exists()
    };
    assert!(writes("default", &Limits::default()));
    assert!(!writes("limited", &checked.arguments.limits.lowering));
}

/// A module named after a Windows device needs a safe results file stem.
#[test]
fn a_device_name_is_safe_in_a_results_file() {
    let directory = scratch();
    let checked = Checked::from_source(directory.path(), "module con\ntest smoke { }\n");
    let case = test_case(&checked.report.cases[0], &checked.output, &checked.sources);
    let Action::Run(test) = case.action else {
        panic!("expected a runnable test");
    };
    assert_eq!(test.module, "con");
    assert_eq!(test.stem, "test-con");
}

/// Each level has one profile, with every setting written. The carried crates
/// are at level three in each.
#[test]
fn optimisation_chooses_the_whole_profile() {
    let output = written_by_hand();
    for (level, name, settings) in [
        (
            Optimisation::None,
            "dev",
            "opt-level = 0\nlto = false\npanic = \"unwind\"\noverflow-checks = true\n\
             debug-assertions = true\ndebug = \"line-tables-only\"\n",
        ),
        (
            Optimisation::Normal,
            "dev",
            "opt-level = 2\nlto = false\npanic = \"unwind\"\noverflow-checks = true\n\
             debug-assertions = true\ndebug = \"line-tables-only\"\n",
        ),
        (
            Optimisation::Full,
            "release",
            "opt-level = 3\nlto = true\npanic = \"unwind\"\noverflow-checks = true\n\
             debug-assertions = false\ndebug = \"line-tables-only\"\ncodegen-units = 1\n",
        ),
    ] {
        let manifests = crate::manifests::of(&output, &Default::default(), Profile::of(level));
        let root = manifests
            .iter()
            .find(|file| file.path == "Cargo.toml")
            .unwrap();
        let manifest: toml::Table = root.text.parse().unwrap();
        let profiles = manifest["profile"].as_table().unwrap();
        assert_eq!(profiles.len(), 1, "{level:?}");
        let mut profile = profiles[name].as_table().unwrap().clone();
        let packages = profile.remove("package");
        assert_eq!(
            profile,
            settings.parse::<toml::Table>().unwrap(),
            "{level:?}"
        );

        // No generated crate has a level of its own, and no crate has one in a
        // release build.
        let mut expected = toml::Table::new();
        if level != Optimisation::Full {
            for runtime in hgl_rust::runtime::CRATES {
                let own = "opt-level = 3".parse().unwrap();
                expected.insert(runtime.name.to_string(), toml::Value::Table(own));
            }
        }
        let packages = packages.map_or_else(toml::Table::new, |packages| {
            packages.as_table().unwrap().clone()
        });
        assert_eq!(packages, expected, "{level:?}");
    }
}

/// Real Cargo builds at each level give the same record: what each run
/// published, and how each test ended.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn generated_rust_runs_at_each_optimisation_level() {
    let directory = scratch();
    shared_runtime::write_to(directory.path());
    let mut checked = Checked::new(directory.path());
    let (_, expected) = checked.records(&checked.output).unwrap();
    assert!(
        expected
            .iter()
            .all(|(outcome, _)| matches!(outcome, CaseOutcome::Passed))
    );
    for level in [Optimisation::Normal, Optimisation::Full] {
        checked.arguments.optimisation = level;
        let (_, ran) = checked.records(&checked.output).unwrap();
        assert_eq!(ran.len(), expected.len());
        for ((outcome, record), (_, expected)) in ran.iter().zip(&expected) {
            assert!(matches!(outcome, CaseOutcome::Passed), "{level:?}");
            assert_eq!(record, expected, "{level:?}");
        }
        assert_eq!(checked.run(&checked.output).unwrap().0, 0);
    }
}

/// The driver writes a manifest for every package, whose dependencies are
/// where it says, and nothing else is needed: `hgl` carries the rest.
#[test]
fn the_manifests_name_every_package_and_its_place() {
    let output = written_by_hand();
    let directory = scratch();
    let workspace = Workspace::open(Some(directory.path()), &[]).unwrap();
    let count = workspace.write(&output).unwrap();
    let files = hgl_rust::runtime::FILES;
    assert_eq!(count, output.files.len() + files.len() + 7);

    let read = |path: &str| fs::read_to_string(directory.path().join(path)).unwrap();
    assert_eq!(
        read("Cargo.toml"),
        "# Written by the hgl compiler. Do not edit.\n\n\
         [workspace]\nresolver = \"3\"\nmembers = [\n    \"crates/bench_common\",\n    \
         \"crates/bench_scalar\",\n    \"program\",\n    \"runtime/engine\",\n    \
         \"runtime/test_host\",\n    \"runtime/value_rules\",\n]\n\n\
         [profile.dev]\nopt-level = 0\nlto = false\npanic = \"unwind\"\n\
         overflow-checks = true\ndebug-assertions = true\ndebug = \"line-tables-only\"\n\n\
         [profile.dev.package.hgl_engine]\nopt-level = 3\n\n\
         [profile.dev.package.hgl_test_host]\nopt-level = 3\n\n\
         [profile.dev.package.hgl_value_rules]\nopt-level = 3\n"
    );
    let host = read("runtime/test_host/Cargo.toml");
    let parsed: toml::Table = host.parse().unwrap();
    let version = parsed["package"]["version"].as_str().unwrap();
    let digest = blake3::Hash::from_hex(version.strip_prefix("0.0.0+").unwrap()).unwrap();
    assert_eq!(
        host,
        format!(
            "# Written by the hgl compiler. Do not edit.\n\n\
             [package]\nname = \"hgl_test_host\"\nversion = \"0.0.0+{digest}\"\nedition = \"2024\"\n\
             rust-version = \"{}\"\npublish = false\n\n\
             [dependencies]\nhgl_engine = {{ path = \"../../runtime/engine\" }}\nhgl_value_rules = {{ path = \"../../runtime/value_rules\" }}\n",
            hgl_rust::runtime::OLDEST_RUST
        )
    );
    let root: toml::Table = read("Cargo.toml").parse().unwrap();
    let mut packages = Vec::new();
    for member in root["workspace"]["members"].as_array().unwrap() {
        let member = member.as_str().unwrap();
        let manifest: toml::Table = read(&format!("{member}/Cargo.toml")).parse().unwrap();
        let name = manifest["package"]["name"].as_str().unwrap().to_string();
        // #3580, #5623: Cargo must recognise the counters' switches in the engine's
        // carried sources. They have no dependencies and are off by default.
        if member == "runtime/engine" {
            let features = manifest["features"].as_table().unwrap();
            assert_eq!(features.len(), 2);
            for feature in ["table-reads", "work-counts"] {
                assert!(features[feature].as_array().unwrap().is_empty());
            }
        } else {
            assert!(!manifest.contains_key("features"), "{name}");
        }
        let generated = !member.starts_with("runtime/");
        // Only the carried crates say which Rust they need.
        let package = manifest["package"].as_table().unwrap();
        assert_eq!(package.contains_key("rust-version"), !generated, "{name}");
        let uses = manifest["dependencies"].as_table().unwrap();
        for (used, at) in uses {
            let at = format!("{member}/{}/Cargo.toml", at["path"].as_str().unwrap());
            let found: toml::Table = read(&at).parse().unwrap();
            assert_eq!(found["package"]["name"].as_str(), Some(used.as_str()));
        }
        packages.push(name);
    }
    assert_eq!(packages.len(), 6);
}

/// #5623. A program that turns the feature `work-counts` on reads the work of its run.
/// The engine's own tests count without the feature, so they do not show this.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_program_with_the_feature_reads_the_work_of_its_run() {
    let main = r#"
use std::sync::Arc;

use hgl_engine::collections::{DictDelta, DictEdit};
use hgl_engine::{Dict, Driver, FOREVER, Join, Next, NodeDesc, Place, Run, Wiring, Work};

const MAP: &NodeDesc = &NodeDesc { name: "map", at: Place { file: "main.rs", line: 1 } };

fn main() {
    let mut wiring = Wiring::new();
    let two = DictEdit::Whole(vec![(1, 1), (2, 2)]);
    let one_left = DictEdit::Delta(DictDelta { updated: vec![], removed: vec![2] });
    let keys = wiring.replay_edits::<Dict<i64, i64>>(vec![(0, two), (1, one_left)]);
    let made = wiring.map(MAP, Join::Inner, (keys,), |member, _| {
        member.replay(vec![(0, 7_i64)])
    });
    wiring.result(made);
    let mut run = Run::start(&Arc::new(wiring.plan()), 1, FOREVER).unwrap();
    let mut seen = Vec::new();
    while let Next::Cycle(now) = run.next(Driver::Simulation) {
        run.cycle(now).unwrap();
        seen.push(run.work());
    }
    run.finish().unwrap();
    // The source and the map in each cycle, and at first the node of each member.
    let first = Work { evaluated: 4, members_visited: 2, filtered: 0, started: 2, stopped: 0 };
    assert_eq!(seen, [first, Work { evaluated: 6, stopped: 1, ..first }]);
}
"#;
    let output = Output {
        files: vec![File {
            path: MAIN.to_string(),
            text: main.to_string(),
        }],
        crates: vec![Crate {
            name: hgl_rust::PROGRAM.to_string(),
            uses: ["hgl_engine".to_string()].into(),
        }],
        tests: Vec::new(),
    };
    let directory = scratch();
    let workspace = Workspace::open(Some(directory.path()), &[]).unwrap();
    workspace.write(&output).unwrap();
    let mut cargo = by_hand(directory.path(), "run");
    cargo.args(["--package", hgl_rust::PROGRAM]);
    cargo.args(["--features", "hgl_engine/work-counts"]);
    assert_eq!(said_by(cargo), "");
}

/// The unsafe code is all in the engine: generated code forbids it.
#[test]
fn every_generated_crate_forbids_unsafe_code() {
    for file in written_by_hand().files {
        let forbids = file.text.starts_with("#![forbid(unsafe_code)]\n");
        assert!(forbids, "{}", file.path);
    }
}

/// A file with the same text keeps its time, by which Cargo knows that nothing
/// changed.
#[test]
fn an_unchanged_file_is_not_written_again() {
    let directory = scratch();
    let path = directory.path().join(SCALAR);
    let mut output = written_by_hand();
    let workspace = Workspace::open(Some(directory.path()), &[]).unwrap();
    workspace.write(&output).unwrap();
    // A file with no permission to write would still be replaced by a rename:
    // the time is what shows it.
    let old = std::time::SystemTime::UNIX_EPOCH;
    let set = |path: &Path| {
        fs::File::options()
            .write(true)
            .open(path)?
            .set_modified(old)
    };
    let time = |path: &Path| fs::metadata(path).unwrap().modified().unwrap();
    set(&path).unwrap();
    workspace.write(&output).unwrap();
    assert_eq!(time(&path), old);
    output.files[1].text.push('\n');
    workspace.write(&output).unwrap();
    assert_ne!(time(&path), old);
}

/// #3442: a manifest left by a failed write says nothing about the sources
/// that were already in the package.
#[test]
fn retrying_a_partial_workspace_write_preserves_handwritten_sources() {
    let directory = scratch();
    let root = directory.path();
    let hand = root.join("crates/bench_common/src/hand.rs");
    let original = b"fn hand_written() {}\n";
    fs::create_dir_all(hand.parent().unwrap()).unwrap();
    fs::write(&hand, original).unwrap();
    fs::write(root.join("runtime"), "blocked").unwrap();

    let output = written_by_hand();
    for _ in 0..2 {
        let workspace = Workspace::open(Some(root), &[]).unwrap();
        let error = workspace.write(&output).unwrap_err();
        assert!(error.starts_with("runtime/engine/Cargo.toml"), "{error}");
        assert!(root.join("crates/bench_common/Cargo.toml").is_file());
        assert!(!root.join(COMMON).exists());
        assert_eq!(fs::read(&hand).unwrap(), original);
    }

    fs::remove_file(root.join("runtime")).unwrap();
    let workspace = Workspace::open(Some(root), &[]).unwrap();
    workspace.write(&output).unwrap();
    workspace.write(&output).unwrap();
    assert_eq!(fs::read(hand).unwrap(), original);
}

/// #3442, #3173: after a source fails, prune one written before it but
/// preserve a pre-existing file that the writer never reached.
#[test]
fn a_partial_write_records_only_the_sources_it_wrote() {
    let directory = scratch();
    let root = directory.path();
    let mut output = written_by_hand();
    let main = root.join(MAIN);
    let original = fs::read(golden().join(MAIN)).unwrap();
    fs::create_dir_all(root.join(SCALAR)).unwrap();
    fs::create_dir_all(main.parent().unwrap()).unwrap();
    fs::write(&main, &original).unwrap();
    {
        let workspace = Workspace::open(Some(root), &[]).unwrap();
        let error = workspace.write(&output).unwrap_err();
        assert!(error.starts_with(SCALAR), "{error}");
        assert!(root.join(COMMON).is_file());
    }

    output.crates.clear();
    output.files.clear();
    let workspace = Workspace::open(Some(root), &[]).unwrap();
    workspace.write(&output).unwrap();
    assert!(!root.join(COMMON).exists());
    assert_eq!(fs::read(main).unwrap(), original);
}

/// #3442: a missing record in an older workspace cannot prove ownership,
/// even if the current output happens to match.
#[test]
fn a_workspace_does_not_adopt_unrecorded_sources() {
    let directory = scratch();
    let root = directory.path();
    let workspace = Workspace::open(Some(root), &[]).unwrap();
    let mut output = written_by_hand();
    workspace.write(&output).unwrap();
    let record = root.join(".hgl-rust-sources.json");
    fs::remove_file(&record).unwrap();
    workspace.write(&output).unwrap();
    output.crates.truncate(1);
    output.files.truncate(1);
    workspace.write(&output).unwrap();
    assert_eq!(
        fs::read(root.join(MAIN)).unwrap(),
        fs::read(golden().join(MAIN)).unwrap()
    );
}

/// #3442: a foreign object or array must survive a retry. Restoring the
/// driver's versioned object lets cleanup resume on the next open.
#[test]
fn retrying_preserves_foreign_source_records() {
    let directory = scratch();
    let root = directory.path();
    let record = root.join(".hgl-rust-sources.json");
    let mut output = written_by_hand();
    let open = || Workspace::open(Some(root), &[]).unwrap();
    open().write(&output).unwrap();
    let valid = fs::read_to_string(&record).unwrap();
    output.crates.truncate(1);
    output.files.truncate(1);

    for foreign in [r#"{"notes":"keep"}"#, r#"[{"notes":"keep"}]"#] {
        fs::write(&record, foreign).unwrap();
        for _ in 0..2 {
            let result = open().write(&output);
            assert_eq!(fs::read_to_string(&record).unwrap(), foreign);
            assert!(result.is_err());
            assert!(root.join(MAIN).is_file());
        }
    }

    fs::write(&record, format!(" \n{valid}")).unwrap();
    open().write(&output).unwrap();
    assert!(!root.join(MAIN).exists());
}

/// Reusing an output directory removes generated sources and packages that
/// the new output no longer has, including the test runner.
#[test]
fn rewriting_a_workspace_prunes_stale_generated_files() {
    let directory = scratch();
    let workspace = Workspace::open(Some(directory.path()), &[]).unwrap();
    let mut output = written_by_hand();
    let old = "runtime/engine/src/old.rs";
    let edited = "runtime/engine/src/edited.rs";
    output.files.extend([old, edited].map(|path| File {
        path: path.to_string(),
        text: String::new(),
    }));
    workspace.write(&output).unwrap();
    let stale = workspace.directory.join(old);
    assert!(stale.is_file());
    workspace.write(&output).unwrap();
    let edited = workspace.directory.join(edited);
    fs::write(&edited, "saved edits").unwrap();
    let unrelated = workspace.directory.join("crates/other/src/lib.rs");
    fs::create_dir_all(unrelated.parent().unwrap()).unwrap();
    fs::write(&unrelated, "").unwrap();

    output.crates.truncate(1);
    output.files.truncate(1);
    workspace.write(&output).unwrap();
    assert!(workspace.directory.join(COMMON).is_file());
    assert!(!workspace.directory.join("crates/bench_scalar").exists());
    assert!(!workspace.directory.join("program").exists());
    assert!(!stale.exists());
    assert_eq!(fs::read_to_string(edited).unwrap(), "saved edits");
    assert!(unrelated.is_file());
}

/// The hand-made program publishes what hgraph's does, cell by cell, through
/// the whole of `hgl test --record`. Built again it compiles nothing, and a
/// changed crate alone is compiled, with the program that links it.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn the_record_is_hgraphs_and_a_second_run_compiles_nothing() {
    let directory = scratch();
    let checked = Checked::new(&directory.path().join("w"));
    let record = directory.path().join("record.txt");
    let status = run_tests(
        &checked.output,
        &checked.report,
        &checked.sources,
        &checked.arguments,
        &checked.arguments.roots,
        &Selection::default(),
        Some(RecordFile::create(&record, TARGET).unwrap()),
    );
    assert_eq!(format!("{status:?}"), format!("{:?}", ExitCode::SUCCESS));
    let hgraphs = fs::read_to_string(golden().join("hgraph.txt")).unwrap();
    let expected = hgraphs.replacen("target hgraph\n", "target hgl-rust\n", 1);
    assert_eq!(fs::read_to_string(&record).unwrap(), expected);

    let (compiled, _) = checked.run(&checked.output).unwrap();
    assert_eq!(compiled, 0);
    let changed = checked.with(SCALAR, "const FILE", "// Changed.\nconst FILE");
    assert_eq!(checked.run(&changed).unwrap().0, 2);
}

/// #3439: a prior write (for example, by `hgl emit`) can leave different
/// bytes with the old timestamp. The next run need not write anything.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_changed_source_with_the_same_time_rebuilds_the_executable() {
    let directory = scratch();
    shared_runtime::write_to(directory.path());
    let checked = Checked::new(directory.path());
    let path = directory.path().join(SCALAR);
    let (_, passed) = checked.run(&checked.output).unwrap();
    assert_eq!(passed.len(), 2);
    assert!(
        passed
            .iter()
            .all(|(case, _)| matches!(case, CaseOutcome::Passed))
    );
    let old = fs::metadata(&path).unwrap().modified().unwrap();

    let write = |output| {
        let workspace = Workspace::open(Some(directory.path()), &[]).unwrap();
        workspace.write(output).unwrap();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(old)
            .unwrap();
    };
    let divides = checked.divides_by_zero();
    write(&divides);

    // NUM-3, NUM-12: both cases must now fail. Only the changed crate and its
    // executable need compiling, and a repeat should reuse both.
    for expected in [2, 0] {
        let (compiled, ran) = checked.run(&divides).unwrap();
        assert_eq!(ran.len(), 2);
        for (case, _) in ran {
            assert!(matches!(case, CaseOutcome::Failed(_)), "{case:?}");
            assert!(said(&case).contains("numeric.division_by_zero"));
        }
        assert_eq!(compiled, expected);
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), old);
    }
    write(&checked.output);
    assert_eq!(checked.run(&checked.output).unwrap().1, passed);
}

/// A run that breaks fails its test at the file, line and column of its
/// statement. One that ends the process stops its own test, and those after
/// it in the process are not run.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_failure_has_its_place_and_a_stop_is_one_tests_own() {
    let directory = scratch();
    shared_runtime::write_to(directory.path());
    let checked = Checked::new(directory.path());
    let divides = checked.divides_by_zero();
    let (compiled, ran) = checked.run(&divides).unwrap();
    // The three generated crates: Cargo takes the copied runtime for its own.
    assert_eq!(compiled, 3);
    for (index, (outcome, ending)) in ran.iter().enumerate() {
        assert!(matches!(outcome, CaseOutcome::Failed(_)));
        assert_eq!(
            said(outcome),
            format!(
                "{}: scalar.hgl:6: numeric.division_by_zero, in run of `step`",
                checked.place(index)
            )
        );
        assert_eq!(*ending, format!("failed {}", 24 + index));
    }
    assert!(checked.place(0).ends_with("scalar.hgl:24:17"));

    // FN-3, RUN-4. Stop after the complete statement so its graph guard has dropped.
    let stops = |at: &str| checked.with(SCALAR, at, &format!("{at} std::process::exit(7);"));
    let (_, ran) = checked
        .run(&stops("let temp0 = { let Some(_graph) = wiring.enter_graph(crate::at(24)) else { return; }; crate::chain(wiring, 1000, 10) };"))
        .unwrap();
    assert!(
        ran.iter()
            .all(|(end, _)| matches!(end, CaseOutcome::NotRun(_)))
    );
    assert!(said(&ran[0].0).ends_with("while running this test"));
    assert!(said(&ran[1].0).ends_with("before this test"));
    assert_eq!((&*ran[0].1, &*ran[1].1), ("stopped", "not run"));

    let (_, ran) = checked
        .run(&stops("let temp0 = { let Some(_graph) = wiring.enter_graph(crate::at(25)) else { return; }; crate::chain_out(wiring, 1000, 10) };"))
        .unwrap();
    assert_eq!((&*ran[0].1, &*ran[1].1), ("passed", "stopped"));
}

/// Two runs of one workspace take turns: one builds, and the other finds it
/// built.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn two_runs_at_once_in_a_workspace_both_pass() {
    let directory = scratch();
    let checked = Checked::new(directory.path());
    let start = Barrier::new(2);
    let run = || {
        start.wait();
        checked.run(&checked.output).unwrap()
    };
    let (one, other) = std::thread::scope(|scope| {
        let one = scope.spawn(run);
        (run(), one.join().unwrap())
    });
    let mut compiled = [one.0, other.0];
    compiled.sort_unstable();
    assert_eq!(compiled, [0, 6]);
    for (_, ending) in one.1.iter().chain(&other.1) {
        assert_eq!(ending, "passed");
    }
}

/// What `hgl emit` writes is all that Cargo needs, with no option but
/// `--offline`. Code that does not compile is said to be the compiler's fault.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn the_emitted_workspace_builds_and_a_fault_in_it_is_ours() {
    let _alone = alone();
    let directory = tempfile::tempdir().unwrap();
    let checked = Checked::new(directory.path());
    Workspace::open(Some(directory.path()), &[])
        .unwrap()
        .write(&checked.output)
        .unwrap();
    // Build the program from a fresh workspace before running its tests.
    assert_eq!(built_by_hand(directory.path()), "");
    assert!(directory.path().join("target/debug").is_dir());
    // This compiles and runs the engine's own tests too.
    let tests = with_all_jobs(by_hand(directory.path(), "test"));
    assert_eq!(said_by(tests), "");

    let broken = checked.with(SCALAR, "const FILE: &str", "const FILE: i64");
    let reason = checked.run(&broken).unwrap_err();
    for part in [
        "which is a fault of hgl and not of the program. It is in ",
        &directory.path().display().to_string(),
        "error[E0308]: mismatched types",
        "crates/bench_scalar/src/lib.rs:14",
    ] {
        assert!(reason.contains(part), "{part}\n{reason}");
    }
}

/// TST-14, TST-17: a kept Cargo workspace serves changing selections.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn selected_rejections_are_checked_with_a_cold_or_kept_workspace() {
    let directory = scratch();
    let source = directory.path().join("m.hgl");
    fs::write(
        &source,
        r#"module m
test unit { assert true }
integration_test live {
    # expect-error(type, "type.mismatch")
    assert true
}
"#,
    )
    .unwrap();
    let cold = arguments(&source, &directory.path().join("cold"));
    let mut kept = arguments(&source, &directory.path().join("kept"));
    let result = directory.path().join("result.json");
    kept.results_json = Some(result.clone());
    let selection = Selection {
        tests: vec!["unit".into(), "live".into()],
        ..Selection::default()
    };
    assert_eq!(
        test(&cold, &selection, None, None).unwrap(),
        ExitCode::from(hgl_driver::EXIT_REJECTED)
    );
    assert_eq!(
        test(&kept, &Selection::default(), None, None).unwrap(),
        ExitCode::SUCCESS
    );
    let said = fs::read_to_string(&result).unwrap();
    assert!(
        said.contains(r#""name":"unit""#) && !said.contains(r#""name":"live""#),
        "{said}"
    );
    fs::remove_file(&result).unwrap();
    assert_eq!(
        test(&kept, &selection, None, None).unwrap(),
        ExitCode::from(hgl_driver::EXIT_REJECTED)
    );
    let said = fs::read_to_string(result).unwrap();
    assert!(
        said.contains(r#""name":"unit""#)
            && said.contains(r#""name":"live""#)
            && said.contains("not reported"),
        "{said}"
    );
}
