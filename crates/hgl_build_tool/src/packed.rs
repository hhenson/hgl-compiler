//! The plain SDK gate in a relocated test pack (#3791). Core, its
//! documentation and the SDK harness share one compiler and runtime cache.
//! Each command has its own working directory and its own result group.

use std::env;
use std::fs;
use std::io::{self, Seek};
use std::path::Path;
use std::process::Command;

use hgl_driver::case_outcome::Status;
use hgl_driver::case_results::CaseResult;
use hgl_runner::CaseKind;
use serde_json::{Value, json};

use crate::Result;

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

    pub(super) use spawn as spawn_sdk_pool;

    /// Wait for an ordinary test command.
    pub(crate) fn wait(mut child: Child) -> Result<ExitStatus> {
        Ok(child.wait()?)
    }
}

/// Run the packed workspace with its original scheduler.
pub(crate) fn workspace() -> Result<bool> {
    children::watch()?;
    let mut command = Command::new("scripts/run-test-programs");
    command.args(["--packed", "target/debug/programs.json"]);
    if cfg!(target_os = "linux") {
        crate::list_checks::workspace(&mut command)
    } else {
        Ok(children::wait(children::spawn(&mut command)?)?.success())
    }
}

/// Which ignored SDK cases to run alongside Core.
#[derive(Clone, Copy, clap::ValueEnum)]
pub(crate) enum Suite {
    Gate,
    Full,
}

/// Split the grant between the SDK harness and Core. With just one job
/// wait for the SDK before starting Core. Never skip a group on failure.
pub(crate) fn sdk(suite: Suite) -> Result<bool> {
    let jobs = env::var("CMAKE_BUILD_PARALLEL_LEVEL")
        .unwrap_or_else(|_| "1".into())
        .parse::<std::num::NonZeroUsize>()?
        .get();
    let sdk_jobs = jobs.div_ceil(2);
    let cases = if cfg!(target_os = "macos") {
        sdk_jobs
    } else {
        sdk_jobs.min(8)
    };
    children::watch()?;
    let mut command = Command::new("scripts/check-hgraph-sdk.sh");
    command
        .arg(sdk_jobs.to_string())
        .arg(cases.to_string())
        .arg(match suite {
            Suite::Gate => "--gate",
            Suite::Full => "--full",
        })
        .args(["--packed", "target/debug/tests/hgl_cli-test-hgraph"]);
    let mut log = tempfile::tempfile()?;
    let child = children::spawn_sdk_pool(&mut command)?;
    let core = || run_core((jobs / 2).max(1), &log);
    let (sdk, core) = if jobs == 1 {
        let status = children::wait(child)?;
        (Ok(status), core())
    } else {
        let result = core();
        // Even on cancellation, replay the completed Core work below.
        (children::wait(child), result)
    };

    // Keep Core's "Running ..." headers out of the SDK transcript. Replay
    // both streams verbatim so diagnostics keep their original locations.
    log.rewind()?;
    io::copy(&mut log, &mut io::stdout())?;
    let passed = sdk?.success();
    Ok(core? && passed)
}

fn run_core(jobs: usize, log: &fs::File) -> Result<bool> {
    let root = env::current_dir()?;
    let hgl = root.join("target/debug/hgl");
    let core = root.join("spec/hgl_core");
    let mut check = Command::new(root.join("target/debug/hgl_build_tool"));
    check.arg("check-core").arg(&hgl).arg(&core);
    let work = tempfile::tempdir()?;
    let mut passed = run(&mut check, jobs, work.path(), log)?;
    if cfg!(target_os = "linux") {
        let docs = tempfile::tempdir()?;
        let report = docs.path().join("cases.json");
        let mut command = Command::new(&hgl);
        command
            .arg("test")
            .arg(core.join("hgl"))
            .args(["--target", "hgraph", "--results-json"])
            .arg(&report);
        passed &= run(&mut command, jobs, docs.path(), log)?;
        let cases: Vec<CaseResult> = serde_json::from_slice(&fs::read(report)?)?;
        passed &= report_docs(&cases, log)?;
    }
    Ok(passed)
}

fn run(command: &mut Command, jobs: usize, work: &Path, log: &fs::File) -> Result<bool> {
    command
        .current_dir(work)
        .env("TMPDIR", work)
        .env("CMAKE_BUILD_PARALLEL_LEVEL", jobs.to_string())
        .stdout(log.try_clone()?)
        .stderr(log.try_clone()?);
    Ok(children::wait(children::spawn(command)?)?.success())
}

/// TST-15: preserve the individual outcomes and their full explanations
/// as libtest JSON. The harness summary belongs only to the SDK cases.
fn report_docs(cases: &[CaseResult], mut log: impl io::Write) -> Result<bool> {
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
    assert!(!report_docs(&cases, &mut log)?);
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
    assert!(report_docs(&cases[..1], io::sink())?);
    assert!(report_docs(&[], io::sink()).is_err());
    Ok(())
}
