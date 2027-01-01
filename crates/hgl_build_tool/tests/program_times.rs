//! The tables that end a packed test step, from small programs (#5286).
#![cfg(unix)]

use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process};

#[path = "../../hgl_driver/tests/support/executable.rs"]
mod executable;
#[path = "support/pack.rs"]
mod pack;

/// Set where the packed runner has started this file as one of its programs.
/// Each test below then ends at once, but for the one that has to fail.
const PROBE: &str = "HGL_TIMES_PROBE";

fn is_probe() -> bool {
    env::var_os(PROBE).is_some()
}

/// Unpack a pack of the named programs in `root`. One with no script is this
/// test program itself.
fn unpack(root: &Path, programs: &[(&str, Option<&str>)]) {
    let names: Vec<_> = programs.iter().map(|(name, _)| *name).collect();
    pack::unpack(root, "crates/made_up", &names);
    for (name, body) in programs {
        if let Some(body) = body {
            executable::publish_executable(
                &root.join("tree/target/debug/tests").join(name),
                format!("#!/bin/sh\nset -eu\n{body}\n").as_bytes(),
                fs::Permissions::from_mode(0o755),
            );
        }
    }
    pack::launcher(root);
}

/// The step `test` with four jobs, which are two lanes.
fn step(root: &Path) -> Command {
    let mut command = Command::new(root.join("hgl-tests"));
    command
        .args(["packed", "all"])
        .env("RUST_TEST_THREADS", "4")
        .env("CARGO_BUILD_JOBS", "4")
        .env_remove("HGL_AI_RETRY_PROGRAMS")
        .env_remove("HGL_AI_RETRY_PROGRAM_IDS")
        .env_remove("HGL_HGRAPH_SDK");
    command
}

fn log(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// The columns of a program in the first table: processor seconds, wall
/// seconds, threads and tests.
fn row(log: &str, program: &str) -> Option<[f64; 4]> {
    let (_, tables) = log.split_once("\nTest programs by processor time")?;
    let (programs, _) = tables.split_once("\nSlowest tests")?;
    let line = programs
        .lines()
        .find(|line| line.ends_with(&format!("  crates/made_up {program}")))?;
    let mut columns = line.split_whitespace().map(|n| n.parse().unwrap());
    Some(std::array::from_fn(|_| columns.next().unwrap()))
}

/// The two run side by side, where the use of all children would mix them.
#[test]
fn processor_time_goes_to_the_program_that_used_it() {
    if is_probe() {
        return;
    }
    let scratch = tempfile::tempdir().unwrap();
    let sleeps = "sleep 2";
    let computes = "i=0; while [ $i -lt 300000 ]; do i=$((i+1)); done";
    unpack(
        scratch.path(),
        &[("sleeps", Some(sleeps)), ("computes", Some(computes))],
    );
    let output = step(scratch.path()).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let log = log(&output);
    let [computed, _, threads, tests] = row(&log, "computes").expect(&log);
    let [slept, wall, ..] = row(&log, "sleeps").expect(&log);
    assert!(computed > 4.0 * slept, "{log}");
    assert!(wall >= 2.0, "{log}");
    assert_eq!((threads, tests), (2.0, 0.0), "{log}");
    assert!(log.find("made_up computes\n") < log.find("made_up sleeps\n"));
    // Neither is in the order list, and one of them took nearly all the time.
    let note = "LONGEST_FIRST: crates/made_up computes is not listed";
    assert!(log.contains(note), "{log}");
}

/// The tester ends a step at its time limit with TERM.
#[test]
fn a_program_ended_by_the_time_limit_has_a_line() {
    if is_probe() {
        return;
    }
    let scratch = tempfile::tempdir().unwrap();
    let hangs = r#": > "$HGL_TEST_ROOT/../started"; sleep 600"#;
    unpack(scratch.path(), &[("hangs", Some(hangs))]);
    let child = step(scratch.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let limit = Instant::now() + Duration::from_secs(60);
    while !scratch.path().join("started").exists() {
        assert!(Instant::now() < limit, "the program did not start");
        sleep(Duration::from_millis(10));
    }
    kill_process(Pid::from_child(&child), Signal::TERM).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(!output.status.success(), "{output:?}");
    let log = log(&output);
    assert!(log.contains("hangs interrupted by SIGTERM"), "{log}");
    assert!(row(&log, "hangs").is_some(), "{log}");
    // The shares of a run that was cut say nothing about the order.
    assert!(!log.contains("LONGEST_FIRST"), "{log}");
}

/// A program that cannot start has no time, so the shares of the others are not
/// those of the whole workspace.
#[test]
fn a_missing_program_leaves_out_the_advice() {
    if is_probe() {
        return;
    }
    let scratch = tempfile::tempdir().unwrap();
    let computes = "i=0; while [ $i -lt 1000 ]; do i=$((i+1)); done";
    unpack(
        scratch.path(),
        &[("computes", Some(computes)), ("missing", Some("exit 0"))],
    );
    fs::remove_file(scratch.path().join("tree/target/debug/tests/missing")).unwrap();
    let output = step(scratch.path()).output().unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let log = log(&output);
    assert!(log.contains("error: could not start"), "{log}");
    assert!(row(&log, "computes").is_some(), "{log}");
    assert!(row(&log, "missing").is_none(), "{log}");
    assert!(!log.contains("LONGEST_FIRST"), "{log}");
}

/// A real libtest has to take the options and give the times, also with one
/// thread. The log has nothing of them.
#[test]
fn the_tests_of_a_failed_program_have_their_times() {
    if is_probe() {
        return;
    }
    for jobs in ["4", "1"] {
        let scratch = tempfile::tempdir().unwrap();
        unpack(scratch.path(), &[("probe", None)]);
        let output = step(scratch.path())
            .env("RUST_TEST_THREADS", jobs)
            .env(PROBE, "1")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(101), "{output:?}");
        let log = log(&output);
        let (transcript, slowest) = log.split_once("\nSlowest tests").expect(&log);
        for line in [
            "test a_failed_test_of_the_probe ... FAILED",
            "test processor_time_goes_to_the_program_that_used_it ... ok",
        ] {
            assert!(transcript.lines().any(|said| said == line), "{line}: {log}");
        }
        assert!(!transcript.contains("s>\n"), "{log}");
        assert!(!transcript.contains("deprecated"), "{log}");
        // The ignored test is not counted.
        let (_, passed) = transcript
            .split_once("\ntest result: FAILED. ")
            .expect(&log);
        let (passed, rest) = passed.split_once(" passed; ").expect(&log);
        assert!(rest.starts_with("1 failed; 1 ignored;"), "{log}");
        let [.., tests] = row(&log, "probe").expect(&log);
        assert_eq!(tests, passed.parse::<f64>().unwrap() + 1.0, "{log}");
        for (test, lines) in [
            ("a_failed_test_of_the_probe", 1),
            ("processor_time_goes_to_the_program_that_used_it", 1),
            ("an_ignored_test_of_the_probe", 0),
        ] {
            let end = format!("  {test} (crates/made_up probe)");
            let named = slowest.lines().filter(|line| line.ends_with(&end)).count();
            assert_eq!(named, lines, "{test}: {log}");
        }
    }
}

/// Fails only as a part of the packed program of the test above.
#[test]
fn a_failed_test_of_the_probe() {
    assert!(!is_probe(), "the probe has one failed test");
}

/// The ignored test of the same program.
#[test]
#[ignore = "is there to be ignored in the packed program"]
fn an_ignored_test_of_the_probe() {}

#[test]
fn a_retry_shows_only_what_it_ran() {
    if is_probe() {
        return;
    }
    let scratch = tempfile::tempdir().unwrap();
    unpack(
        scratch.path(),
        &[("first", Some("exit 0")), ("second", Some("exit 0"))],
    );
    let output = step(scratch.path())
        .env("HGL_AI_RETRY_PROGRAMS", "1")
        .env("HGL_AI_RETRY_PROGRAM_IDS", r#"["second"]"#)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let log = log(&output);
    assert!(row(&log, "second").is_some(), "{log}");
    assert!(row(&log, "first").is_none(), "{log}");
    assert!(!log.contains("LONGEST_FIRST"), "{log}");
}
