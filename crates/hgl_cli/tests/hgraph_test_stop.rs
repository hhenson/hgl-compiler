//! Signal the native test command while scripted test executables run.
//! The tool stubs let this integration test run without the C++ SDK.

#![cfg(all(feature = "nightly", any(target_os = "linux", target_os = "macos")))]

mod common;
#[path = "../../hgl_driver/tests/support/executable.rs"]
mod executable;

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use common::{HGRAPH_COMMIT, HGRAPH_TAG, write};

/// Supply the compiler macros, CMake reply and Ninja outputs the driver
/// needs to build and then reuse a stamped workspace.
fn tools(root: &Path) {
    write(root, "sdk/lib/cmake/hgraph/hgraphConfig.cmake", "");
    write(
        root,
        "sdk/hgl-sdk.txt",
        &format!("tag={HGRAPH_TAG}\ncommit={HGRAPH_COMMIT}\n"),
    );
    for dir in ["deps/include", "deps/lib"] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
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
    // exec keeps the recorded PID and leaves no grandchildren.
    install(
        "host",
        r#"#!/bin/sh
if [ "$1" = --record ]; then shift; fi
echo "start 0" > "$1"
if [ -n "$STARTS" ]; then
    echo "$$ $2" >> "$STARTS"
else
    case "$2" in
        *expires) ;;
        *) echo "passed 0" >> "$1"; exit 0 ;;
    esac
fi
exec sleep 30
"#,
    );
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
        .env("PATH", path)
        .env("CXX", "cxx")
        .env("HGL_PROGRESS", "off")
        .env("HGL_NATIVE_CACHE", root.join("cache"))
        .env("HGL_HGRAPH_SDK", root.join("sdk"))
        .env("HGL_HGRAPH_DEPS", root.join("deps"))
        .env("HOST_SCRIPT", root.join("tools/host"))
        .env_remove("EXPECT_REUSE")
        .env_remove("STARTS");
    driver
}

fn signal(which: &str, pid: &str) -> bool {
    Command::new("kill")
        .args([which, pid])
        .stderr(Stdio::null())
        .status()
        .unwrap()
        .success()
}

/// TST-17, #2216: signal only the driver with a limited test and a plain
/// test running in separate modules. A third launch must stay queued.
#[test]
fn stopping_hgl_alone_reaps_running_tests() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    tools(root);
    write(root, "src/a.hgl", "module a\ntest plain { assert true }\n");
    write(
        root,
        "src/b.hgl",
        "module b\nintegration_test limited { assert true }\n",
    );
    write(root, "src/c.hgl", "module c\ntest queued { assert true }\n");
    let workspace = root.join("build");
    for stop in ["-INT", "-TERM"] {
        let starts = root.join(stop);
        let mut driver = command(root)
            .env("EXPECT_REUSE", if stop == "-TERM" { "yes" } else { "" })
            .env("STARTS", &starts)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let started = Instant::now();
        let runs = loop {
            let runs = fs::read_to_string(&starts).unwrap_or_default();
            if runs.lines().count() >= 2 && runs.ends_with('\n') {
                break runs;
            }
            if driver.try_wait().unwrap().is_some() || started.elapsed() > Duration::from_secs(20) {
                let _ = driver.kill();
                panic!(
                    "tests did not start: {:?}",
                    driver.wait_with_output().unwrap()
                );
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let lock = fs::File::open(workspace.join(".hgl-lock")).unwrap();
        assert!(matches!(lock.try_lock(), Err(fs::TryLockError::WouldBlock)));
        let pids: Vec<_> = runs
            .lines()
            .map(|line| line.split_whitespace().next().unwrap())
            .collect();
        assert!(pids.iter().all(|pid| signal("-0", pid)));
        assert!(signal(stop, &driver.id().to_string()));
        let output = driver.wait_with_output().unwrap();
        let mut survivors = Vec::new();
        for pid in pids {
            if signal("-0", pid) {
                signal("-TERM", pid);
                survivors.push(pid);
            }
        }
        assert!(survivors.is_empty(), "{stop} left {survivors:?}");
        assert_eq!(output.status.code(), Some(130), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        assert!(runs.contains("limited") && runs.contains("plain"), "{runs}");
        assert_eq!(fs::read_to_string(&starts).unwrap().lines().count(), 2);
        lock.try_lock().unwrap();
    }
}

/// TST-17: a timeout still ends only its own executable. Both a plain
/// test and another integration test can finish and keep their records.
#[test]
fn a_timeout_is_local_to_one_launch() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    tools(root);
    write(
        root,
        "src/a.hgl",
        "module a\ntest plain { assert true }\n\
        @timeout(50ms)\nintegration_test expires { assert true }\n\
        integration_test finishes { assert true }\n",
    );
    let record = root.join("record");
    let output = command(root).arg("--record").arg(&record).output().unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stdout = common::text(&output.stdout);
    assert!(
        stdout.contains("timed out: it was still running after its limit of 0.05s"),
        "{stdout}"
    );
    assert!(stdout.contains("2 passed, 1 failed, 0 not run"), "{stdout}");
    let text = fs::read_to_string(record).unwrap();
    assert!(text.contains("test a::expires\nfailed 0\n"), "{text}");
    assert!(text.contains("test a::plain\npassed\n"), "{text}");
    assert!(text.contains("test a::finishes\npassed\n"), "{text}");
}
