//! The launcher of changed SDK fixtures (#4478), in a process of its own as
//! a test step starts it. Shell scripts stand in for the SDK and its harness.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};
use std::thread::sleep;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process, test_kill_process_group};

#[path = "../../hgl_driver/tests/support/executable.rs"]
mod executable;

use executable::publish_executable;

const FIXTURES: &str = "crates/hgl_cli/tests/hgraph/fixtures";

fn script(path: &Path, body: &str) {
    publish_executable(
        path,
        format!("#!/bin/sh\nset -eu\n{body}\n").as_bytes(),
        fs::Permissions::from_mode(0o755),
    );
}

const COMPARED: &str =
    r#"{"Compared":{"cases":[],"deferred_harnesses":[],"unexamined_harnesses":0}}"#;

/// The pack's folder `sdk-fixtures`: a comparison that names `changed`, and a
/// fixture for each of `present`.
fn unpacked(root: &Path, changed: &[&str], present: &[&str]) {
    comparison(&root.join("sdk-fixtures"), changed, present);
}

fn comparison(tree: &Path, changed: &[&str], present: &[&str]) {
    let debug = tree.join("target/debug");
    fs::create_dir_all(&debug).unwrap();
    fs::write(debug.join("changed-test-cases.json"), COMPARED).unwrap();
    let paths: String = changed
        .iter()
        .map(|path| format!("{FIXTURES}/{path}\0"))
        .collect();
    fs::write(debug.join("changed-test-paths"), paths).unwrap();
    for path in present {
        let path = tree.join(FIXTURES).join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "module m\ntest passes { assert true }\n").unwrap();
    }
}

/// Pack the test programs, with `harness` for the SDK harness, and a
/// `with-sdk` that names an SDK, as the real one does.
fn archives(root: &Path, fixtures: &[&str], harness: &str) {
    let packed = root.join("packed");
    let tree = packed.join("tree");
    let debug = tree.join("target/debug");
    comparison(&tree, fixtures, fixtures);
    script(&debug.join("tests/hgl_cli-test-hgraph"), harness);
    fs::write(
        debug.join("programs.json"),
        r#"{"programs":[{"crate_dir":"crates/hgl_cli","kind":"test","label":"tests/hgraph.rs","path":"target/debug/tests/hgl_cli-test-hgraph"}]}"#,
    )
    .unwrap();
    script(
        &packed.join("with-sdk"),
        "export HGL_HGRAPH_SDK=stand-in\nexec \"$@\"",
    );
    for (archive, member) in [("programs.tar.gz", "tree"), ("sdk.tar", "with-sdk")] {
        let status = Command::new("tar")
            .current_dir(&packed)
            .arg(if member == "tree" { "-czf" } else { "-cf" })
            .arg(root.join(archive))
            .arg(member)
            .status()
            .unwrap();
        assert!(status.success());
    }
}

fn launcher(root: &Path, seconds: &str) -> Command {
    let launcher = root.join("hgl-tests");
    publish_executable(
        &launcher,
        fs::File::open(hgl_test_paths::path!("CARGO_BIN_EXE_hgl_build_tool")).unwrap(),
        fs::Permissions::from_mode(0o755),
    );
    let mut command = Command::new(launcher);
    command
        .current_dir(root)
        .env("STARTED", root.join("started"))
        .env("HGL_CHANGED_FIXTURE_SECONDS", seconds)
        .env_remove("HGL_HGRAPH_SDK")
        .args(["packed", "sdk-fixtures"])
        .args(["--programs", "programs.tar.gz", "--sdk", "sdk.tar"]);
    command
}

fn launch(root: &Path, seconds: &str) -> Output {
    launcher(root, seconds).output().unwrap()
}

/// The running fixture is stopped at the limit, with its whole process
/// group, and it and the next one are left to the landing gate.
#[test]
fn a_fixture_at_the_limit_is_stopped_and_deferred() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    let both = ["calls/slow.hgl", "calls/z.hgl"];
    unpacked(&root, &both, &both);
    archives(
        &root,
        &both,
        r#"if [ "$1" = --list ]; then echo 'fixtures::calls: test'; exit 0; fi
echo "$HGL_FIXTURE_FILE" >> "$STARTED"
sleep 120
echo "$HGL_FIXTURE_FILE ended" >> "$STARTED""#,
    );
    let clock = Instant::now();
    let output = launch(&root, "20");
    let log = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{output:?}");
    assert!(clock.elapsed() < Duration::from_secs(100), "{log}");
    assert_eq!(
        fs::read_to_string(root.join("started")).unwrap(),
        "slow.hgl\n"
    );
    for path in both {
        let deferred = format!("not run here: {FIXTURES}/{path} (the step's time limit;");
        assert!(log.contains(&deferred), "{log}");
        assert!(!log.contains(&format!("{path} took")), "{log}");
    }
    assert!(log.contains("Ran 0 changed SDK fixtures"), "{log}");
}

/// A harness that does not list its tests cannot hold the step.
#[test]
fn a_stalled_listing_defers_every_fixture() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    let both = ["calls/a.hgl", "calls/b.hgl"];
    unpacked(&root, &both, &both);
    archives(&root, &both, "sleep 120");
    let clock = Instant::now();
    let output = launch(&root, "1");
    let log = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{output:?}");
    assert!(clock.elapsed() < Duration::from_secs(100), "{log}");
    for path in both {
        assert!(
            log.contains(&format!("not run here: {FIXTURES}/{path} ")),
            "{log}"
        );
    }
}

/// A stop during the listing stops the harness too, and at once.
#[test]
fn a_stop_during_the_listing_stops_the_harness() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    let one = ["calls/a.hgl"];
    unpacked(&root, &one, &one);
    archives(
        &root,
        &one,
        r#"echo $$ > "$STARTED.new"
mv "$STARTED.new" "$STARTED"
sleep 120"#,
    );
    let clock = Instant::now();
    let mut step = launcher(&root, "110").spawn().unwrap();
    let started = root.join("started");
    while !started.exists() {
        assert!(step.try_wait().unwrap().is_none(), "no listing began");
        assert!(
            clock.elapsed() < Duration::from_secs(60),
            "no listing began"
        );
        sleep(Duration::from_millis(10));
    }
    let harness: i32 = fs::read_to_string(started).unwrap().trim().parse().unwrap();
    // `with-sdk` replaced itself, so this is the launcher.
    kill_process(Pid::from_child(&step), Signal::TERM).unwrap();
    let stopped = Instant::now();
    assert_eq!(step.wait().unwrap().code(), Some(143));
    assert!(stopped.elapsed() < Duration::from_secs(40));
    let harness = Pid::from_raw(harness).unwrap();
    // macOS denies the probe while an ended process is not yet reaped.
    assert!(test_kill_process_group(harness).is_err());
}

/// Nothing after the landing gate would run the fixtures.
#[test]
fn only_the_landing_gate_fails_without_a_base() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    let debug = root.join("sdk-fixtures/target/debug");
    fs::create_dir_all(&debug).unwrap();
    fs::write(debug.join("changed-test-cases.json"), r#""NoBase""#).unwrap();
    let ready = launch(&root, "10");
    assert!(ready.status.success(), "{ready:?}");
    let log = String::from_utf8_lossy(&ready.stdout);
    assert!(log.contains("no base given"), "{log}");
    let landing = launcher(&root, "10").arg("--landing").output().unwrap();
    assert_eq!(landing.status.code(), Some(1), "{landing:?}");
    let log = String::from_utf8_lossy(&landing.stderr);
    assert!(log.contains("no base given"), "{log}");
}

/// Both archives are missing here, so unpacking either would fail.
#[test]
fn a_deleted_fixture_unpacks_nothing() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    unpacked(&root, &["calls/deleted.hgl"], &[]);
    let output = launch(&root, "10");
    assert!(output.status.success(), "{output:?}");
    let log = String::from_utf8_lossy(&output.stdout);
    assert!(log.contains("No changed SDK fixtures to run"), "{log}");
}
