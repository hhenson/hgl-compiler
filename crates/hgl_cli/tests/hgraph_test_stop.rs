//! Signal the native test command while scripted test executables run.
//! The tool stubs let this integration test run without the C++ SDK.

#![cfg(all(feature = "nightly", any(target_os = "linux", target_os = "macos")))]

mod common;
#[path = "common/stub_tools.rs"]
mod stub_tools;

use std::fs::{self, File};
use std::io::{BufRead as _, BufReader, Read as _};
use std::path::Path;
use std::process::{Child, Command, Stdio};

use common::write;
use stub_tools::{command, tools};

/// The pipes between a test and its hosts. Every wait on them ends with
/// an event, whatever the load of the machine.
struct Hosts {
    /// A line as each host starts, and one as it is released. It ends once
    /// `hgl` and every host have.
    events: BufReader<File>,
    /// The held hosts wait until this is dropped.
    release: File,
}

impl Hosts {
    /// Makes the pipes in `root` and starts `driver` with them. `hgl` has
    /// the event pipe as its standard input, which it does not read: that
    /// keeps the pipe open until it exits, and no longer.
    fn spawn(root: &Path, driver: &mut Command) -> (Hosts, Child) {
        let pipe = |name: &str| {
            let path = root.join(name);
            let _ = fs::remove_file(&path);
            assert!(
                Command::new("mkfifo")
                    .arg(&path)
                    .status()
                    .unwrap()
                    .success()
            );
            // Open for both, a pipe does not wait for its other end.
            let both = File::options().read(true).write(true).open(&path).unwrap();
            (path, both)
        };
        let (events, both) = pipe("events");
        let (release, held) = pipe("release");
        let hosts = Hosts {
            events: BufReader::new(File::open(&events).unwrap()),
            release: held,
        };
        let child = driver
            .env("EVENTS", events)
            .env("RELEASE", release)
            .stdin(both)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        // The command's own copy of the pipe would keep it open.
        driver.stdin(Stdio::null());
        (hosts, child)
    }

    /// Reads as many events as there are `tests`: they are the start of
    /// each of those, in any order, and of no other.
    fn started(&mut self, tests: &[&str]) {
        let mut started: Vec<_> = (0..tests.len())
            .map(|_| {
                let mut line = String::new();
                self.events.read_line(&mut line).unwrap();
                line
            })
            .collect();
        let mut expected: Vec<_> = tests.iter().map(|test| format!("start {test}\n")).collect();
        started.sort();
        expected.sort();
        assert_eq!(started, expected);
    }

    /// Lets the hosts still running go on, and gives the events left once
    /// all have ended.
    fn released(mut self) -> String {
        drop(self.release);
        let mut rest = String::new();
        self.events.read_to_string(&mut rest).unwrap();
        rest
    }
}

/// Asks the driver alone to stop, and waits for it.
fn stop(driver: Child, signal: &str) {
    // It is not waited for yet, so its process number is its own.
    let signalled = Command::new("kill")
        .args([signal, &driver.id().to_string()])
        .status()
        .unwrap();
    assert!(signalled.success());
    let output = driver.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(130), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
}

/// TST-17, #2216: signal only the driver with a limited test and a plain
/// test running in separate modules. A third launch must stay queued.
#[test]
fn stopping_hgl_alone_reaps_running_tests() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    tools(root);
    write(root, "src/a.hgl", "module a\ntest held { assert true }\n");
    write(
        root,
        "src/b.hgl",
        "module b\nintegration_test held_limited { assert true }\n",
    );
    write(
        root,
        "src/c.hgl",
        "module c\ntest held_queued { assert true }\n",
    );
    for (signal, reuse) in [("-INT", ""), ("-TERM", "yes")] {
        let (mut hosts, driver) = Hosts::spawn(root, command(root).env("EXPECT_REUSE", reuse));
        hosts.started(&["a::held", "b::held_limited@60000000"]);
        let lock = File::open(root.join("build/.hgl-lock")).unwrap();
        assert!(matches!(lock.try_lock(), Err(fs::TryLockError::WouldBlock)));
        stop(driver, signal);
        // A host left running would say that it was released, and one
        // started since that it started.
        assert_eq!(hosts.released(), "", "{signal} left tests running");
        lock.try_lock().unwrap();
    }
}

/// TST-17: a test that reaches its limit fails, and the others keep their
/// records. That its end leaves a running one alone is a unit test of
/// `hgl_driver`'s launches.
#[test]
fn a_timeout_is_local_to_one_launch() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    tools(root);
    write(
        root,
        "src/a.hgl",
        "module a\ntest plain { assert true }\n\
        @timeout(50ms)\nintegration_test times_out { assert true }\n\
        integration_test finishes { assert true }\n",
    );
    let record = root.join("record");
    let (_hosts, driver) = Hosts::spawn(root, command(root).arg("--record").arg(&record));
    let output = driver.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stdout = common::text(&output.stdout);
    assert!(
        stdout.contains("timed out: it was still running after its limit of 50ms"),
        "{stdout}"
    );
    assert!(stdout.contains("2 passed, 1 failed, 0 not run"), "{stdout}");
    let text = fs::read_to_string(record).unwrap();
    assert!(text.contains("test a::times_out\nfailed 0\n"), "{text}");
    assert!(text.contains("test a::plain\npassed\n"), "{text}");
    assert!(text.contains("test a::finishes\npassed\n"), "{text}");
}
