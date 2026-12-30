//! Process lifetime and log replay in the packed SDK gate (#3791).
//! Only Linux runs the documentation examples after Core.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
#[cfg(target_os = "linux")]
use std::thread::sleep;
#[cfg(target_os = "linux")]
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
use rustix::process::{Pid, Signal, kill_process};

fn script(path: &Path, body: &str) {
    fs::write(path, format!("#!/bin/sh\nset -eu\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn packed_tool() -> std::path::PathBuf {
    // A relocated pack has its own build tool above the test programs.
    let exe = std::env::current_exe().unwrap();
    let packed = exe.parent().unwrap().join("../hgl_build_tool");
    if packed.is_file() {
        packed
    } else {
        env!("CARGO_BIN_EXE_hgl_build_tool").into()
    }
}

fn gate(root: &Path, jobs: usize, sdk: &str, core: &str, hgl: &str, flags: &str) -> Child {
    // The gate checks the mock runner's results against the source inventory.
    let docs = root.join("spec/hgl_core/hgl");
    fs::create_dir_all(&docs).unwrap();
    let source = docs.join("m.hgl");
    fs::write(&source, "module m\n\ntest example { assert true }\n").unwrap();
    let report = |outcome: &str, reason: Option<&str>| {
        serde_json::json!([{
            "module": "m", "name": "example", "kind": "executable",
            "place": {"file": source, "line": 3, "column": 6},
            "outcome": outcome, "reason": reason, "cause": null
        }])
        .to_string()
    };

    let debug = root.join("target/debug");
    fs::create_dir_all(&debug).unwrap();
    fs::create_dir(root.join("scripts")).unwrap();
    script(&root.join("scripts/check-hgraph-sdk.sh"), sdk);
    script(&debug.join("hgl_build_tool"), core);
    script(&debug.join("hgl"), hgl);

    Command::new(packed_tool())
        .current_dir(root)
        .env("CMAKE_BUILD_PARALLEL_LEVEL", jobs.to_string())
        .env("HGL_CPP_FLAGS", flags)
        .env_remove("HGL_SDK_OBJECTS")
        .env_remove("HGL_AI_RETRY_PROGRAMS")
        .env_remove("HGL_AI_RETRY_PROGRAM_IDS")
        .env("FIXTURE", root)
        .env("DOC_PASS", report("passed", None))
        .env("DOC_FAIL", report("failed", Some("broken example")))
        .env("TMPDIR", root)
        .args(["packed-sdk", "gate"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn wait(mut child: Child) -> Output {
    // wait_with_output closes stdin. Keep the write end here so the
    // fixture's blocking read can only end when the launcher stops it.
    let _writer = child.stdin.take().unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn custom_flags_disable_the_launcher_for_the_whole_gate() {
    let tree = tempfile::tempdir().unwrap();
    let check = r#"test -z "${HGL_PACKED_CXX+x}" && test -z "${HGL_PACKED_OBJECTS+x}""#;
    let child = gate(
        tree.path(),
        1,
        check,
        check,
        r#"printf '%s\n' "$DOC_PASS" > "$6""#,
        "-fsanitize=address",
    );
    let output = wait(child);
    assert!(output.status.success(), "{output:?}");
}

#[cfg(target_os = "linux")]
#[test]
fn runs_groups_in_order_with_full_jobs_and_reports_timing() {
    let tree = tempfile::tempdir().unwrap();
    let child = gate(
        tree.path(),
        4,
        r#"test "$CMAKE_BUILD_PARALLEL_LEVEL" = 4
           test -x "$HGL_PACKED_CXX"
           test -d "$HGL_PACKED_OBJECTS"
           test "$1" = 4
           test "$2" = 4
           docs_work=$(cat "$FIXTURE/docs-work")
           test ! -d "$docs_work"
           printf "runtime-build\nwarning\tworkspace/.ninja_log: missing\nunit\t0\t20\nhit\n" > "$HGL_PACKED_SDK_TIMING/fixture""#,
        r#"test "$CMAKE_BUILD_PARALLEL_LEVEL" = 4
           echo "$TMPDIR" > "$FIXTURE/core-work""#,
        r#"test "$CMAKE_BUILD_PARALLEL_LEVEL" = 4
           core_work=$(cat "$FIXTURE/core-work")
           test ! -d "$core_work"
           echo "$TMPDIR" > "$FIXTURE/docs-work"
           printf '%s\n' "$DOC_PASS" > "$6""#,
        "",
    );
    let output = wait(child);
    let log = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{output:?}");
    let job = log
        .lines()
        .find(|line| line.starts_with("SDK job sdk:"))
        .unwrap();
    assert!(job.contains("s wall") && job.contains("s user CPU") && job.contains("s system CPU"));
    assert!(log.contains("Driver runtime library builds: 1"));
    assert!(log.contains("SDK timing: workspace/.ninja_log: missing"));
    let unit = log
        .lines()
        .find(|line| line.starts_with("Generated unit"))
        .unwrap();
    assert_eq!(unit.split_whitespace().nth(2), Some("1"));
    assert!(log.contains("SDK units compiled: 0, restored: 1"));
    assert!(log.contains("Step total"));
}

#[cfg(target_os = "linux")]
#[test]
fn docs_wait_for_the_build_left_by_a_dead_core_leader() {
    let tree = tempfile::tempdir().unwrap();
    let child = gate(
        tree.path(),
        1,
        "exit 0",
        r#"echo $$ > "$FIXTURE/leader"
           "$2" build
           exit 1"#,
        r#"if [ "$1" = build ]; then
               echo $$ > "$FIXTURE/worker"
               kill -KILL "$(cat "$FIXTURE/leader")"
               read -r hold
           fi
           worker=$(cat "$FIXTURE/worker")
           if kill -0 "$worker" 2>/dev/null; then
               kill "$worker" || :
               echo 'still running'
           else
               echo 'slot clear'
           fi
           printf '%s\n' "$DOC_PASS" > "$6""#,
        "",
    );
    let output = wait(child);
    let log = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(1));
    assert!(log.contains("slot clear"), "{log}");
    assert!(log.contains("executable m::example"), "{log}");
}

#[cfg(target_os = "linux")]
#[test]
fn cancellation_during_the_sdk_wait_keeps_completed_core_and_doc_results() {
    let tree = tempfile::tempdir().unwrap();
    let root = tree.path();
    let child = gate(
        root,
        2,
        r#"echo "SDK started" > "$FIXTURE/sdk-started"
           read -r hold"#,
        "echo 'stale Core gap' >&2; exit 1",
        r#"printf '%s\n' "$DOC_FAIL" > "$6"
           exit 1"#,
        "",
    );
    // Keep the SDK blocked on stdin and wait for it to publish its startup.
    let started = root.join("sdk-started");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !started.exists() && Instant::now() < deadline {
        sleep(Duration::from_millis(10));
    }
    let sdk_started = started.exists();
    kill_process(Pid::from_child(&child), Signal::TERM).unwrap();
    let output = wait(child);
    let log = String::from_utf8_lossy(&output.stdout);
    assert!(sdk_started, "SDK fixture did not start: {output:?}");
    assert_eq!(output.status.code(), Some(143), "{output:?}");
    assert!(log.contains("stale Core gap"), "{log}");
    assert!(log.contains("executable m::example"), "{log}");
    assert!(log.contains("broken example"), "{log}");
}

#[cfg(target_os = "linux")]
#[test]
fn remaining_batches_run_exact_cases_and_reject_a_missing_case() {
    let tree = tempfile::tempdir().unwrap();
    let root = tree.path();
    let lists = root.join("crates/hgl_cli/tests/hgraph");
    fs::create_dir_all(&lists).unwrap();
    fs::write(
        lists.join("remaining.txt"),
        "documents::example\nfixtures::full\nordinary_a\nordinary_b\n",
    )
    .unwrap();
    let harness = root.join("harness");
    script(
        &harness,
        r#"test "$4" = --test-threads=1
           test "$5" = --exact
           test "$CMAKE_BUILD_PARALLEL_LEVEL" = 1
           if [ "$7" = "${MISSING_CASE:-}" ]; then
               echo 'test result: ok. 0 passed; 0 failed;'
           else
               printf 'test %s ... ok\n' "$7"
               echo 'test result: ok. 1 passed; 0 failed;'
           fi"#,
    );
    let runner = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/check-hgraph-sdk.sh");
    let run = |jobs, mode, missing| {
        Command::new(&runner)
            .current_dir(root)
            .env("MISSING_CASE", missing)
            .args([jobs, jobs, mode, "--packed"])
            .arg(&harness)
            .output()
            .unwrap()
    };
    for (jobs, mode, expected) in [
        ("1", "--remaining-documents", &["documents::example"][..]),
        ("2", "--remaining-fixtures", &["fixtures::full"][..]),
        ("2", "--remaining-tests", &["ordinary_a", "ordinary_b"][..]),
    ] {
        let output = run(jobs, mode, "");
        assert!(output.status.success(), "{output:?}");
        let log = String::from_utf8(output.stdout).unwrap();
        let cases: Vec<_> = log
            .lines()
            .filter_map(|line| line.strip_prefix("test ")?.strip_suffix(" ... ok"))
            .collect();
        assert_eq!(cases, expected);
        assert!(log.contains("Slowest SDK cases"));
    }
    let output = run("2", "--remaining-tests", "ordinary_a");
    assert!(!output.status.success(), "{output:?}");
}

#[test]
fn packed_compile_preserves_signal_status() {
    let status = Command::new(packed_tool())
        .args(["packed-compile", "--", "/bin/sh", "-c", "kill -TERM $$"])
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(143));
}

#[test]
fn concurrent_programs_share_only_matching_generated_inputs() {
    let root = tempfile::tempdir().unwrap();
    let store = root.path().join("objects");
    fs::create_dir(&store).unwrap();
    let compiler = root.path().join("compiler");
    let trace = root.path().join("trace");
    script(
        &compiler,
        r#"
        echo compile >> "$TRACE"
        sleep 0.1
        cp modules/type-row.h unit.o
        echo 'unit.o: modules/mod-demo.cpp modules/mod-demo.h modules/type-row.h' > unit.d
    "#,
    );
    let start = |program: &str, header: &str, pch: &str, timing: &str| {
        let work = root.path().join(program);
        let modules = work.join("modules");
        fs::create_dir_all(&modules).unwrap();
        fs::write(modules.join("mod-demo.cpp"), "#include \"mod-demo.h\"\n").unwrap();
        fs::write(modules.join("mod-demo.h"), "#include \"type-row.h\"\n").unwrap();
        fs::write(modules.join("type-row.h"), header).unwrap();
        fs::write(work.join("base.h"), "").unwrap();
        let suffix = if cfg!(target_os = "macos") {
            "pch"
        } else {
            "gch"
        };
        fs::write(work.join(format!("base.h.{suffix}")), pch).unwrap();
        Command::new(packed_tool())
            .current_dir(work)
            .env("TRACE", &trace)
            .env("HGL_PACKED_OBJECTS", &store)
            .env("HGL_PACKED_SDK_TIMING", timing)
            .env_remove("HGL_CPP_FLAGS")
            .args(["packed-compile", "--"])
            .arg(&compiler)
            .args([
                "-include",
                "base.h",
                "-MD",
                "-MF",
                "unit.d",
                "-c",
                "modules/mod-demo.cpp",
                "-o",
                "unit.o",
            ])
            .spawn()
            .unwrap()
    };
    let mut first = start("first", "int x;", "one", "");
    let mut second = start("renamed", "int x;", "one", "");
    assert!(first.wait().unwrap().success());
    assert!(second.wait().unwrap().success());
    let calls = || fs::read_to_string(&trace).unwrap().lines().count();
    let hit = start("missing-timing", "int x;", "one", "missing")
        .wait()
        .unwrap();
    assert!(hit.success());
    assert_eq!(calls(), 1);
    for file in ["unit.o", "unit.d"] {
        assert_eq!(
            fs::read(root.path().join("first").join(file)).unwrap(),
            fs::read(root.path().join("renamed").join(file)).unwrap()
        );
    }
    assert!(
        start("changed", "long x;", "one", "")
            .wait()
            .unwrap()
            .success()
    );
    assert_eq!(calls(), 2);
    assert_eq!(
        fs::read(root.path().join("changed/unit.o")).unwrap(),
        b"long x;"
    );
    assert!(
        start("other-pch", "long x;", "two", "")
            .wait()
            .unwrap()
            .success()
    );
    assert_eq!(calls(), 3);
}
