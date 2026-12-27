//! Signal the native test command while scripted test executables run.
//! The tool stubs let this integration test run without the C++ SDK.

#![cfg(all(feature = "nightly", any(target_os = "linux", target_os = "macos")))]

mod common;
#[path = "../../hgl_driver/tests/support/executable.rs"]
mod executable;

use std::fs::{self, File};
use std::io::{BufRead as _, BufReader, Read as _};
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use common::{stub_sdk, write};
use nix::sys::signal::{SigSet, Signal};

/// Supply the compiler macros, CMake reply and Ninja outputs the driver
/// needs to build and then reuse a stamped workspace.
fn tools(root: &Path) {
    let install = |name: &str, script: &str| {
        executable::publish_executable(
            &root.join("tools").join(name),
            script.as_bytes(),
            fs::Permissions::from_mode(0o700),
        );
    };
    let macros = if cfg!(target_os = "macos") {
        "#define __apple_build_version__ 1\n#define __clang_major__ 21\n#define __clang_minor__ 0\n#define __clang_patchlevel__ 0"
    } else {
        "#define __GNUC__ 15\n#define __GNUC_MINOR__ 0\n#define __GNUC_PATCHLEVEL__ 0"
    };
    install("cxx", &format!("#!/bin/sh\necho '{macros}'\n"));
    install(
        "cmake",
        r#"#!/bin/sh
set -e
case "$4" in
    */probe-build)
        cd "$4/.cmake/api/v1"
        mkdir reply
        echo '{"reply":{"codemodel-v2":{"jsonFile":"model"}}}' > reply/index-1
        echo '{"configurations":[{"targets":[{"name":"hgl_probe","jsonFile":"probe"}]}]}' > reply/model
        echo '{"compileGroups":[{"compileCommandFragments":[]}],"link":{"commandFragments":[]}}' > reply/probe
        ;;
esac
"#,
    );
    install(
        "ninja",
        r#"#!/bin/sh
set -e
cd "$2"
test -z "$EXPECT_REUSE" || exit 1
mkdir -p bin
sed -n 's/^build \([^:]*\): .*/\1/p' build.ninja | while read -r out; do
    case "$out" in
        obj/*) mkdir -p "${out%/*}"; : > "$out" ;;
        bin/*) cp "$HOST_SCRIPT" "$out" ;;
    esac
done
"#,
    );
    // `read` is the shell's own, so the host is one process. It has the
    // event pipe open for as long as it lives. A test named `held...` waits
    // until it is released, and any other passes at once.
    install(
        "host",
        r#"#!/bin/sh
if [ "$1" = --record ]; then shift; fi
echo "start 0" > "$1"
exec 3> "$EVENTS" 4< "$RELEASE"
echo "start $2" >&3
case "$2" in
    *::held*)
        read -r line <&4
        echo "released $2" >&3
        ;;
esac
echo "passed 0" >> "$1"
"#,
    );
}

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

fn command(root: &Path) -> Command {
    let path = std::env::join_paths(
        std::iter::once(root.join("tools"))
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let mut driver = Command::new(env!("CARGO_BIN_EXE_hgl"));
    driver
        .args([
            "test",
            "--target",
            "hgraph",
            "--integration",
            "--jobs",
            "2",
            "--no-pch",
            "--keep",
        ])
        .arg(root.join("build"))
        .arg(root.join("src"))
        .envs(stub_sdk(root))
        .env("PATH", path)
        .env("CXX", "cxx")
        .env("HGL_PROGRESS", "off")
        .env("HGL_NATIVE_CACHE", root.join("cache"))
        .env("HOST_SCRIPT", root.join("tools/host"))
        .env_remove("EXPECT_REUSE");
    driver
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
        hosts.started(&["a::held", "b::held_limited"]);
        let lock = File::open(root.join("build/.hgl-lock")).unwrap();
        assert!(matches!(lock.try_lock(), Err(fs::TryLockError::WouldBlock)));
        stop(driver, signal);
        // A host left running would say that it was released, and one
        // started since that it started.
        assert_eq!(hosts.released(), "", "{signal} left tests running");
        lock.try_lock().unwrap();
    }
}

/// TST-17, #3697: a supervisor may start `hgl` with SIGCHLD blocked. A
/// limited test that ends gives its place to the next, and a stop ends one
/// that runs, without waiting for the limit of either.
#[test]
fn a_blocked_child_signal_holds_up_no_limited_test() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    tools(root);
    // A new process has the signals blocked that its parent's thread has.
    // Those of the thread of this test end with it.
    SigSet::from(Signal::SIGCHLD).thread_block().unwrap();
    // Of two jobs, `held` has one until it is released, so `next` starts
    // only as `ends` is found to have ended. Were that at a limit, `held`,
    // whose own is the shorter, would have been ended before. Both are short
    // enough for that to fail here, and nothing waits for them otherwise.
    write(
        root,
        "src/a.hgl",
        "module a\n@timeout(40s)\nintegration_test ends { assert true }\n\
        @timeout(30s)\nintegration_test held { assert true }\n\
        test next { assert true }\n",
    );
    let (mut hosts, driver) = Hosts::spawn(root, &mut command(root));
    hosts.started(&["a::ends", "a::held", "a::next"]);
    assert_eq!(hosts.released(), "released a::held\n");
    let output = driver.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");

    write(
        root,
        "src/a.hgl",
        "module a\n@timeout(1h)\nintegration_test held { assert true }\n",
    );
    let (mut hosts, driver) = Hosts::spawn(root, &mut command(root));
    hosts.started(&["a::held"]);
    stop(driver, "-TERM");
    assert_eq!(hosts.released(), "");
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
        @timeout(50ms)\nintegration_test held { assert true }\n\
        integration_test finishes { assert true }\n",
    );
    let record = root.join("record");
    // Kept to the end, so that the held host is not released.
    let (_hosts, driver) = Hosts::spawn(root, command(root).arg("--record").arg(&record));
    let output = driver.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stdout = common::text(&output.stdout);
    assert!(
        stdout.contains("timed out: it was still running after its limit of 0.05s"),
        "{stdout}"
    );
    assert!(stdout.contains("2 passed, 1 failed, 0 not run"), "{stdout}");
    let text = fs::read_to_string(record).unwrap();
    assert!(text.contains("test a::held\nfailed 0\n"), "{text}");
    assert!(text.contains("test a::plain\npassed\n"), "{text}");
    assert!(text.contains("test a::finishes\npassed\n"), "{text}");
}
