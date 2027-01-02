//! The SDK gate in a relocated test pack (#3791). Groups in each
//! selection share one compiler and runtime cache.
//! Each command has its own working directory and its own result group.

use std::env;
use std::fs;
use std::io::{self, Seek, Write};
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use hgl_driver::case_outcome::Status;
use hgl_driver::case_results::CaseResult;
use hgl_runner::CaseKind;
use serde_json::{Value, json};

use crate::Result;

#[cfg(unix)]
pub(super) mod objects;
mod pool;
pub(crate) mod programs;
pub(crate) mod timing;

#[cfg(unix)]
pub(crate) mod children;

#[cfg(not(unix))]
pub(crate) mod children {
    //! No test packs on Windows. The ordinary check-lists command runs Cargo.
    use crate::Result;
    use std::process::{Child, Command, ExitStatus};

    pub(super) fn watch() -> Result<()> {
        Err("test packs require a Unix host".into())
    }

    /// Start an ordinary test command.
    pub(crate) fn spawn(command: &mut Command) -> std::io::Result<Child> {
        command.spawn()
    }

    pub(super) use spawn as spawn_sdk;

    /// Wait for an ordinary test command.
    pub(crate) fn wait(mut child: Child) -> Result<ExitStatus> {
        Ok(child.wait()?)
    }
}

/// Which groups to run from the test pack.
#[derive(Clone, Copy, clap::ValueEnum)]
pub(crate) enum Suite {
    /// Run both halves of the gate together.
    Gate,
    /// Run Core conformance and, on Linux, Core documentation.
    GateCore,
    /// Run the SDK cases named in gate.txt.
    GateSdk,
    /// Run Core and the full SDK selection for the build flags.
    Full,
    /// Run Core and the plain SDK cases outside the serial integration list.
    FullParallel,
    /// Run the serial SDK integration list.
    Integration,
    /// Run the fixture cases in remaining.txt.
    RemainingFixtures,
    /// Run the ordinary and document cases in remaining.txt.
    RemainingTests,
    /// Run the isolated ordinary runtime build used for nightly and release runs.
    ReleaseRuntime,
}

#[derive(Clone, Copy)]
enum Job {
    Harness(&'static str),
    Core(Option<&'static str>),
    Docs,
}

impl Job {
    fn id(self) -> String {
        match self {
            Self::Harness(flag) => format!("sdk:{}", &flag[2..]),
            Self::Core(module) => format!("core:{}", module.unwrap_or("all")),
            Self::Docs => "core:docs".into(),
        }
    }
}

fn sdk_plan(suite: Suite, standalone: bool, split: bool) -> Vec<Job> {
    let mut plan = Vec::new();
    if !standalone
        && matches!(
            suite,
            Suite::Gate | Suite::GateCore | Suite::Full | Suite::FullParallel
        )
    {
        if split {
            plan.extend(crate::core_gate::modules().map(|m| Job::Core(Some(m))));
        } else {
            plan.push(Job::Core(None));
        }
        if cfg!(target_os = "linux") {
            plan.push(Job::Docs);
        }
    }
    match suite {
        Suite::Gate | Suite::GateSdk if split => {
            plan.extend([Job::Harness("--gate-runtime"), Job::Harness("--gate-rest")]);
        }
        Suite::Gate | Suite::GateSdk => plan.push(Job::Harness("--gate")),
        Suite::GateCore => {}
        Suite::Full => plan.push(Job::Harness("--full")),
        Suite::FullParallel => plan.push(Job::Harness("--full-parallel")),
        Suite::Integration => plan.push(Job::Harness("--integration")),
        Suite::RemainingFixtures => plan.push(Job::Harness("--remaining-fixtures")),
        Suite::RemainingTests => plan.extend([
            Job::Harness("--remaining-tests"),
            Job::Harness("--remaining-documents"),
        ]),
        Suite::ReleaseRuntime => plan.push(Job::Harness("--release-runtime")),
    }
    plan
}

/// The survey spans all jobs, including tests that replace the object store.
struct GateFiles {
    timings: tempfile::TempDir,
    store: Option<tempfile::TempDir>,
    survey: Option<tempfile::NamedTempFile>,
    #[cfg(unix)]
    earlier: Option<objects::reuse::Earlier>,
}

/// Run each group in the selected plan. A standalone SDK harness has the full grant.
pub(crate) fn sdk(suite: Suite, root: &Path, standalone: Option<&Path>) -> Result<u8> {
    if standalone.is_some() && matches!(suite, Suite::GateCore) {
        return Err("gate-core requires packed-sdk".into());
    }
    let jobs = env::var("CMAKE_BUILD_PARALLEL_LEVEL")
        .unwrap_or_else(|_| "1".into())
        .parse::<std::num::NonZeroUsize>()?
        .get();
    let report = programs::Report::from_env()?;
    let parallel = jobs > 1
        && !report.is_retry()
        && !matches!(
            suite,
            Suite::Integration
                | Suite::ReleaseRuntime
                | Suite::RemainingFixtures
                | Suite::RemainingTests
        );
    let plan = sdk_plan(suite, standalone.is_some(), report.enabled || parallel);
    children::watch()?;
    // Full suites bypass sharing. Selective retries still share
    // objects, but cannot supply a complete inventory for comparison.
    let share = matches!(suite, Suite::Gate | Suite::GateCore | Suite::GateSdk) && shares_objects();
    let survey = share && matches!(suite, Suite::GateCore | Suite::GateSdk) && !report.is_retry();
    let files = GateFiles {
        timings: tempfile::tempdir()?,
        store: share.then(tempfile::tempdir).transpose()?,
        survey: survey.then(tempfile::NamedTempFile::new).transpose()?,
        #[cfg(unix)]
        earlier: if share {
            objects::reuse::Earlier::open(io::stdout().lock())?
        } else {
            None
        },
    };
    let clock = Instant::now();
    let start = timing::now();
    let step = Step {
        root,
        standalone,
        report: &report,
        files: &files,
    };
    let run = |job: Job| {
        let code = step.run(job, jobs, Selection::Batch)?;
        report.result(io::stdout().lock(), &job.id(), code == 0)?;
        Ok(code)
    };
    let result = report.run(
        io::stdout(),
        &plan,
        Job::id,
        || {
            if parallel {
                let before = timing::child_cpu();
                let result = pool::run(&step, &plan, jobs);
                // RUSAGE_CHILDREN counts all waits, including overlapping groups.
                timing::job(
                    "pool",
                    clock.elapsed(),
                    before.zip(timing::child_cpu()),
                    io::stdout().lock(),
                )?;
                return result;
            }
            let mut code = 0;
            for &job in &plan {
                code = first_failure(code, run(job)?);
            }
            Ok(code)
        },
        run,
    );
    let wall = clock.elapsed();
    #[cfg(unix)]
    if let Some(survey) = &files.survey
        && matches!(result, Ok(0))
    {
        objects::report(survey.path(), io::stdout().lock())?;
    }
    #[cfg(unix)]
    if let Some(earlier) = &files.earlier
        && matches!(result, Ok(0))
    {
        earlier.save(io::stdout().lock())?;
    }
    timing::report(files.timings.path(), start, wall, io::stdout().lock())?;
    result
}

/// Whether the step's programs may share compiled units. Custom flags,
/// including sanitizers, bypass sharing.
pub(crate) fn shares_objects() -> bool {
    env::var_os("HGL_CPP_FLAGS").is_none_or(|flags| flags.is_empty())
        && env::var_os("HGL_SDK_OBJECTS").is_none_or(|value| value != "0")
}

#[cfg(unix)]
fn link(target: &Path, at: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, at)
}

/// No test packs on Windows, as for [`children`].
#[cfg(not(unix))]
fn link(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

fn first_failure(first: u8, next: u8) -> u8 {
    if first == 0 { next } else { first }
}

struct Step<'a> {
    root: &'a Path,
    standalone: Option<&'a Path>,
    report: &'a programs::Report,
    files: &'a GateFiles,
}

#[derive(Clone, Copy)]
enum Selection<'a> {
    Batch,
    Root,
    Inventory(&'a Path),
    Case(&'a str),
}

impl Step<'_> {
    fn run(&self, job: Job, jobs: usize, selection: Selection<'_>) -> Result<u8> {
        let Self {
            root,
            standalone,
            report,
            files,
        } = *self;
        let hgl = root.join("target/debug/hgl");
        let work = tempfile::tempdir()?;
        // The generated C++ names its sources as the command line does. So
        // Core is given by a relative path, which is the same in each run
        // (#5595), and the command keeps a working directory of its own.
        let core = Path::new("hgl_core");
        if !matches!(job, Job::Harness(_)) {
            link(&root.join("spec/hgl_core"), &work.path().join(core))?;
        }
        let cases = work.path().join("cases.json");
        let mut command = match job {
            Job::Harness(mode) => {
                let harness =
                    standalone.unwrap_or(Path::new("target/debug/tests/hgl_cli-test-hgraph"));
                let (jobs, threads) = if mode.starts_with("--remaining-") {
                    let variable = if mode == "--remaining-documents" {
                        "HGL_SDK_DOCUMENT_THREADS"
                    } else {
                        "HGL_SDK_CASE_THREADS"
                    };
                    let threads = env::var(variable)?
                        .parse::<std::num::NonZeroUsize>()?
                        .get()
                        .min(jobs);
                    let native_jobs = env::var("HGL_SDK_NATIVE_JOBS")?
                        .parse::<std::num::NonZeroUsize>()?
                        .get();
                    (jobs.min(threads.saturating_mul(native_jobs)), threads)
                } else {
                    (jobs, 1)
                };
                let mut command = Command::new(root.join("scripts/check-hgraph-sdk.sh"));
                command
                    .current_dir(root)
                    .arg(jobs.to_string())
                    .arg(threads.to_string())
                    .arg(mode);
                match selection {
                    Selection::Inventory(path) => {
                        command.arg("--inventory").arg(path);
                    }
                    Selection::Case(name) => {
                        command.args(["--case", name]);
                    }
                    Selection::Batch | Selection::Root => {}
                }
                command.arg("--packed").arg(harness);
                command
            }
            Job::Core(module) => {
                let mut command = Command::new(root.join("target/debug/hgl_build_tool"));
                command
                    .current_dir(work.path())
                    .arg("check-core")
                    .arg(&hgl)
                    .arg(core);
                if let Some(module) = module {
                    command.args(["--only-suite", module]);
                }
                command
            }
            Job::Docs => {
                let mut command = Command::new(&hgl);
                command
                    .current_dir(work.path())
                    .arg("test")
                    .arg(core.join("hgl"))
                    .args(["--target", "hgraph", "--results-json"])
                    .arg(&cases);
                command
            }
        };
        command
            .env_remove("BASH_ENV")
            .env_remove("MAKEFLAGS")
            .env("CTEST_PARALLEL_LEVEL", jobs.to_string())
            .env_remove("HGL_PACKED_CXX")
            .env_remove("HGL_PACKED_OBJECTS")
            .env_remove("HGL_PACKED_OBJECT_SURVEY");
        #[cfg(unix)]
        objects::reuse::offer(
            &mut command,
            files.earlier.as_ref(),
            root,
            work.path(),
            io::stdout().lock(),
        )?;
        if let Some(survey) = &files.survey {
            command.env("HGL_PACKED_OBJECT_SURVEY", survey.path());
        }
        if let Some(store) = &files.store {
            command
                .env("HGL_PACKED_CXX", env::current_exe()?)
                .env("HGL_PACKED_OBJECTS", store.path());
        }
        command
            .env("HGL_TEST_ROOT", root)
            .env("HGL_PACKED_SDK_TIMING", files.timings.path())
            .env("TMPDIR", work.path())
            .env("CMAKE_BUILD_PARALLEL_LEVEL", jobs.to_string());
        let mut log = programs::Report::capture(&mut command)?;
        let clock = Instant::now();
        let child = if matches!(job, Job::Harness(_)) {
            children::spawn_sdk(&mut command)?
        } else {
            children::spawn(&mut command)?
        };
        let serial = matches!(selection, Selection::Batch);
        let before = serial.then(timing::child_cpu).flatten();
        let status = children::wait(child);
        let cpu = before.zip(serial.then(timing::child_cpu).flatten());
        let wall = clock.elapsed();
        // Keep each Cargo group together and replay partial output on cancellation.
        log.rewind()?;
        let mut out = io::stdout().lock();
        report.replay(io::BufReader::new(log), &mut out)?;
        if serial {
            timing::job(&job.id(), wall, cpu, &mut out)?;
        }
        let status = status?;
        let mut passed = status.success();
        if matches!(job, Job::Docs) {
            // A failed command may leave no usable report. It still finished,
            // so allow the tester to retry just the documentation.
            let docs = || -> Result<Vec<CaseResult>> {
                let mut results: Vec<CaseResult> = serde_json::from_slice(&fs::read(cases)?)?;
                // The command's own directory is not that of this process.
                for result in &mut results {
                    let file = &mut result.site.place.file;
                    *file = work.path().join(&*file).to_string_lossy().into_owned();
                }
                Ok(results)
            };
            let directory = work.path().join(core).join("hgl");
            match docs().and_then(|results| report_docs(&directory, &results, &mut out)) {
                Ok(ok) => passed &= ok,
                Err(error) => {
                    writeln!(out, "error: Core documentation: {error}")?;
                    passed = false;
                }
            }
        }

        // Standalone packed sdk previously exec'd the script directly. Keep
        // its status even when the tester also requests a Boolean record.
        #[cfg(unix)]
        if standalone.is_some() {
            return Ok(crate::test_pack::exit_code(status));
        }
        Ok(u8::from(!passed))
    }
}

#[test]
fn sdk_plan_keeps_serial_retry_order() {
    let mut expected: Vec<_> = crate::core_gate::modules()
        .map(|module| format!("core:{module}"))
        .collect();
    if cfg!(target_os = "linux") {
        expected.push("core:docs".into());
    }
    let ids = |suite, standalone, report| {
        sdk_plan(suite, standalone, report)
            .into_iter()
            .map(Job::id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(Suite::GateCore, false, true), expected);
    assert_eq!(
        ids(Suite::GateSdk, false, true),
        ["sdk:gate-runtime", "sdk:gate-rest"]
    );
    assert_eq!(ids(Suite::GateSdk, false, false), ["sdk:gate"]);
    expected.extend(["sdk:gate-runtime".into(), "sdk:gate-rest".into()]);
    assert_eq!(ids(Suite::Gate, false, true), expected);
    assert_eq!(
        ids(Suite::Gate, true, true),
        ["sdk:gate-runtime", "sdk:gate-rest"]
    );
    assert_eq!(ids(Suite::Gate, true, false), ["sdk:gate"]);
    assert_eq!(ids(Suite::Full, true, true), ["sdk:full"]);
    assert_eq!(ids(Suite::FullParallel, true, true), ["sdk:full-parallel"]);
    assert_eq!(ids(Suite::Integration, false, true), ["sdk:integration"]);
    assert_eq!(ids(Suite::Integration, true, false), ["sdk:integration"]);
    assert_eq!(
        ids(Suite::RemainingFixtures, true, true),
        ["sdk:remaining-fixtures"]
    );
    assert_eq!(
        ids(Suite::RemainingTests, true, true),
        ["sdk:remaining-tests", "sdk:remaining-documents"]
    );
    assert_eq!(
        ids(Suite::ReleaseRuntime, true, false),
        ["sdk:release-runtime"]
    );
}

/// The steps of `tests.toml`, for the tests of how the gate is split.
#[cfg(test)]
struct TesterSteps(Vec<toml::Value>);

#[cfg(test)]
impl TesterSteps {
    fn read() -> Self {
        let mut tests: toml::Table = toml::from_str(include_str!("../../../tests.toml")).unwrap();
        match tests.remove("step") {
            Some(toml::Value::Array(steps)) => Self(steps),
            _ => panic!("tests.toml has no steps"),
        }
    }

    fn named(&self, name: &str) -> &toml::Value {
        self.0
            .iter()
            .find(|step| step["name"].as_str() == Some(name))
            .unwrap_or_else(|| panic!("missing {name}"))
    }
}

/// #4451: independent steps on each platform must cover the whole reported gate.
#[test]
fn split_steps_cover_the_packed_gate() {
    use clap::ValueEnum;
    use std::collections::HashSet;

    let steps = TesterSteps::read();
    let mut expected: Vec<_> = sdk_plan(Suite::Gate, false, true)
        .into_iter()
        .map(Job::id)
        .collect();
    expected.sort();
    for (platform, prefix) in [("linux", ""), ("macos", "macos-")] {
        let mut groups = Vec::new();
        let mut cargo_groups = HashSet::new();
        for (suffix, peer) in [("core", "sdk"), ("sdk", "core")] {
            let name = format!("{prefix}gate-{suffix}");
            let step = steps.named(&name);
            let cargo_group = step["cargo_group"].as_str().unwrap();
            assert!(
                cargo_groups.insert(cargo_group),
                "{name} shares cargo_group {cargo_group} with the other gate step"
            );
            // #4499: waiting for `test` made the split gate longer than the whole.
            let needs = step["needs"].as_array().unwrap();
            for other in [format!("step:{prefix}gate-{peer}"), "step:test".into()] {
                assert!(
                    !needs
                        .iter()
                        .any(|need| need.as_str() == Some(other.as_str())),
                    "{name} depends on {other}"
                );
            }
            let platforms = step["platforms"].as_array().unwrap();
            assert_eq!(platforms.len(), 1, "{name} platforms");
            assert_eq!(platforms[0].as_str(), Some(platform), "{name} platform");
            let triggers = step["on"].as_array().unwrap();
            for trigger in ["main", "workflow-dispatch"] {
                assert!(
                    triggers.iter().any(|on| on.as_str() == Some(trigger)),
                    "{name} does not run on {trigger}"
                );
            }
            let (_, selection) = step["run"]
                .as_str()
                .unwrap()
                .rsplit_once(" packed-sdk ")
                .unwrap_or_else(|| panic!("{name} must run packed-sdk"));
            let suite = Suite::from_str(selection, false).unwrap();
            groups.extend(sdk_plan(suite, false, true).into_iter().map(Job::id));
        }
        // Compare sorted lists so a duplicate group also fails the check.
        groups.sort();
        assert_eq!(groups, expected, "{platform} gate groups");
    }
}

/// #5595: the gates that share objects on Linux take those of earlier runs.
/// The name is the one that `packed/objects/reuse.rs` reads.
#[test]
fn the_linux_gates_take_kept_objects() {
    let steps = TesterSteps::read();
    let mut taking: Vec<_> = steps
        .0
        .iter()
        .filter_map(|step| {
            let directory = step.get("env")?.get("HGL_SDK_KEPT_OBJECTS")?;
            assert_eq!(directory.as_str(), Some("${HGL_AI_REUSE_DIR}"));
            step["name"].as_str()
        })
        .collect();
    taking.sort_unstable();
    assert_eq!(taking, ["gate-core", "gate-sdk"]);
}

/// #4532: the integration programs run beside the end of the SDK half. They
/// take the place of the Core half, so they wait for it and ask for no more.
#[test]
fn integration_waits_for_the_core_half_alone() {
    let steps = TesterSteps::read();
    for prefix in ["", "macos-"] {
        let step = steps.named(&format!("{prefix}sdk-integration"));
        let core = steps.named(&format!("{prefix}gate-core"));
        let sdk = steps.named(&format!("{prefix}gate-sdk"));
        let gates: Vec<_> = step["needs"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|need| need.as_str())
            .filter(|need| need.starts_with("step:") && *need != "step:check-lists")
            .collect();
        assert_eq!(gates, [format!("step:{prefix}gate-core")]);
        // As for the two halves: steps of one cargo group are not side by side.
        assert_ne!(
            step["cargo_group"].as_str().unwrap(),
            sdk["cargo_group"].as_str().unwrap(),
            "{prefix}sdk-integration shares its cargo_group with the SDK half"
        );
        for grant in ["job_budget_mib", "memcap_gb"] {
            assert!(
                step[grant].as_integer().unwrap() <= core[grant].as_integer().unwrap(),
                "{prefix}sdk-integration has a larger {grant} than the Core half"
            );
        }
    }
}

/// #5109: nightly and release need both halves of the plain SDK list.
#[test]
fn full_sdk_requires_the_serial_integration_list() {
    let plan: toml::Value = toml::from_str(include_str!("../../../tests.toml")).unwrap();
    let release = plan["release"]["steps"].as_array().unwrap();
    let steps = TesterSteps::read();
    for prefix in ["", "macos-"] {
        let serial_name = format!("{prefix}sdk-integration-full");
        let parallel_name = format!("{prefix}sdk-full");
        for (name, command) in [
            (&parallel_name, " packed-sdk full-parallel"),
            (&serial_name, " packed sdk integration"),
        ] {
            let step = steps.named(name);
            assert_eq!(
                step["on"].as_array().unwrap(),
                &[toml::Value::from("nightly"), toml::Value::from("release")]
            );
            assert!(step["run"].as_str().unwrap().ends_with(command));
            assert!(
                release
                    .iter()
                    .any(|required| required.as_str() == Some(name.as_str()))
            );
        }
        let serial = steps.named(&serial_name);
        // The planner only accepts dependencies declared before their consumer.
        let mut precedes_serial = steps.0.iter().take_while(|step| *step != serial);
        assert!(precedes_serial.any(|step| step["name"].as_str() == Some(parallel_name.as_str())));
        assert!(
            serial["needs"]
                .as_array()
                .unwrap()
                .contains(&toml::Value::from(format!("step:{parallel_name}")))
        );
    }
}

/// #4676: the tester runs one step of a cargo group at a time, so the
/// workspace tests and the pins' check share theirs with no other step.
#[test]
fn the_workspace_tests_and_the_pins_have_cargo_groups_of_their_own() {
    let steps = TesterSteps::read();
    for (group, members) in [
        ("workspace-tests", &["test", "test-full"][..]),
        ("pins", &["check-lists-pins"]),
    ] {
        let mut found: Vec<_> = steps
            .0
            .iter()
            .filter(|step| step.get("cargo_group").and_then(toml::Value::as_str) == Some(group))
            .filter_map(|step| step["name"].as_str())
            .collect();
        // Sorted, so the order in the file is free and a duplicate still fails.
        found.sort_unstable();
        assert_eq!(found, members, "{group}");
    }
}

#[test]
fn sdk_batches_keep_the_first_failure_code() {
    for (codes, expected) in [([0, 137], 137), ([101, 137], 101), ([137, 0], 137)] {
        assert_eq!(codes.into_iter().fold(0, first_failure), expected);
    }
}

/// TST-15: preserve the individual outcomes and their full explanations
/// as libtest JSON. The harness summary belongs only to the SDK cases.
fn report_docs(directory: &Path, cases: &[CaseResult], mut log: impl io::Write) -> Result<bool> {
    let passed = show_docs(cases, &mut log)?;
    let problems = crate::core_gate::inventory_problems(directory, cases)?;
    for problem in &problems {
        writeln!(log, "error: Core documentation: {problem}")?;
    }
    Ok(passed && problems.is_empty())
}

fn show_docs(cases: &[CaseResult], mut log: impl io::Write) -> Result<bool> {
    writeln!(log, "\n     Running core-doc-examples")?;
    if cases.is_empty() {
        return Err("no Core documentation cases selected".into());
    }
    for case in cases {
        writeln!(log, "{}", event(case))?;
    }
    Ok(cases.iter().all(|case| case.outcome == Status::Passed))
}

fn event(case: &CaseResult) -> Value {
    let site = &case.site;
    let at = &site.place;
    let name = match case.kind {
        CaseKind::Executable => format!("executable {}::{}", site.module, site.name),
        CaseKind::Rejection => format!(
            "rejection {}:{}:{} {}",
            at.file, at.line, at.column, site.name
        ),
    };
    let event = match case.outcome {
        Status::Passed => "ok",
        Status::Failed => "failed",
        Status::NotRun => "ignored",
    };
    json!({"type": "test", "name": name, "event": event, "stdout": case.reason})
}

/// TST-15: one event per case, including the explanation behind each failure.
#[test]
fn documentation_results_keep_the_cases_and_their_reasons() -> Result<()> {
    let row = |outcome, reason: Option<&str>| CaseResult {
        site: hgl_runner::CaseSite {
            module: "demo".into(),
            name: "Box#example-1".into(),
            place: Default::default(),
        },
        kind: CaseKind::Executable,
        outcome,
        reason: reason.map(str::to_owned),
        cause: None,
    };
    let reason = "box.hgl:5:9: assertion failed\n    expected 7";
    let mut cases = [
        row(Status::Passed, None),
        row(Status::Failed, Some(reason)),
        row(Status::NotRun, Some("target unavailable")),
    ];
    cases[0].site.name = "ordinary".into();
    cases[2].site.name = "other".into();
    let mut log = Vec::new();
    assert!(!show_docs(&cases, &mut log)?);
    let log = String::from_utf8(log)?;
    let events = log
        .lines()
        .skip(2)
        .map(serde_json::from_str)
        .collect::<serde_json::Result<Vec<Value>>>()?;
    assert_eq!(events.len(), 3);
    assert_eq!(events[0]["event"], "ok");
    assert_eq!(
        events[1],
        json!({"type":"test","event":"failed","name":"executable demo::Box#example-1","stdout": reason})
    );
    assert_eq!(events[2]["event"], "ignored");
    assert!(show_docs(&cases[..1], io::sink())?);
    assert!(show_docs(&[], io::sink()).is_err());
    Ok(())
}

/// SDOC-9, TST-15: a passing example cannot stand in for another example.
#[test]
fn documentation_reports_must_include_every_example() -> Result<()> {
    let root = tempfile::tempdir()?;
    let file = root.path().join("demo.hgl");
    let example = "/** Value.\n\nExamples:\n    ~~~hgl\n    assert true\n    ~~~\n*/";
    fs::write(
        &file,
        format!(
            "module demo\n{example}\nconst fn a() -> i64 => 1\n{example}\nconst fn b() -> i64 => 2\n"
        ),
    )?;
    let parsed = hgl_driver::source::parse_program_as_written(
        &[hgl_driver::tree::SourcePath::given(file)],
        Default::default(),
        true,
    )
    .unwrap();
    let cases: Vec<_> =
        hgl_runner::inventory(&parsed.sources, &parsed.files, &parsed.diagnostics, false)
            .into_iter()
            .map(|(kind, site)| CaseResult {
                site,
                kind,
                outcome: Status::Passed,
                reason: None,
                cause: None,
            })
            .collect();
    assert_eq!(cases.len(), 2);
    assert!(report_docs(root.path(), &cases, io::sink())?);
    let mut log = Vec::new();
    assert!(!report_docs(root.path(), &cases[..1], &mut log)?);
    assert!(String::from_utf8(log)?.contains(&format!("demo.hgl:{}:", cases[1].site.place.line)));
    Ok(())
}
