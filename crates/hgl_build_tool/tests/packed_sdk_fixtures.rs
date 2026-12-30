//! The launcher of changed SDK fixtures (#4478), in a process of its own as
//! a test step starts it. Shell scripts stand in for the SDK and its harness.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};
use std::time::{Duration, Instant};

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

/// An unpacked archive whose comparison names `changed`, with a fixture for
/// each of `present`.
fn unpacked(root: &Path, changed: &[&str], present: &[&str], harness: &str) {
    let tree = root.join("tree");
    let debug = tree.join("target/debug");
    script(&debug.join("tests/hgl_cli-test-hgraph"), harness);
    fs::write(
        debug.join("programs.json"),
        r#"{"programs":[{"crate_dir":"crates/hgl_cli","kind":"test","label":"tests/hgraph.rs","path":"target/debug/tests/hgl_cli-test-hgraph"}]}"#,
    )
    .unwrap();
    fs::write(
        debug.join("changed-test-cases.json"),
        r#"{"Compared":{"cases":[],"deferred_harnesses":[],"unexamined_harnesses":0}}"#,
    )
    .unwrap();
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
    fs::create_dir_all(tree.join("crates/hgl_cli")).unwrap();
}

fn launch(root: &Path, seconds: &str) -> Output {
    let launcher = root.join("hgl-tests");
    publish_executable(
        &launcher,
        fs::File::open(hgl_test_paths::path!("CARGO_BIN_EXE_hgl_build_tool")).unwrap(),
        fs::Permissions::from_mode(0o755),
    );
    Command::new(launcher)
        .current_dir(root)
        .env("STARTED", root.join("started"))
        .env("HGL_CHANGED_FIXTURE_SECONDS", seconds)
        .env_remove("HGL_HGRAPH_SDK")
        .args(["packed", "sdk-fixtures", "--sdk", "sdk.tar"])
        .output()
        .unwrap()
}

/// Pack a `with-sdk` that names an SDK, as the real one does.
fn pack_sdk(root: &Path) {
    script(
        &root.join("packed/with-sdk"),
        "export HGL_HGRAPH_SDK=stand-in\nexec \"$@\"",
    );
    let packed = Command::new("tar")
        .current_dir(root)
        .args(["-cf", "sdk.tar", "-C", "packed", "with-sdk"])
        .status()
        .unwrap();
    assert!(packed.success());
}

/// The running fixture is stopped at the limit, with its whole process
/// group, and it and the next one are left to the landing gate.
#[test]
fn a_fixture_at_the_limit_is_stopped_and_deferred() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    let both = ["calls/slow.hgl", "calls/z.hgl"];
    unpacked(
        &root,
        &both,
        &both,
        r#"if [ "$1" = --list ]; then echo 'fixtures::calls: test'; exit 0; fi
echo "$HGL_FIXTURE_FILE" >> "$STARTED"
sleep 120
echo "$HGL_FIXTURE_FILE ended" >> "$STARTED""#,
    );
    pack_sdk(&root);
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
    unpacked(&root, &both, &both, "sleep 120");
    pack_sdk(&root);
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

/// The archive is missing here, so unpacking it would fail.
#[test]
fn a_deleted_fixture_does_not_unpack_the_sdk() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    unpacked(&root, &["calls/deleted.hgl"], &[], "exit 1");
    let output = launch(&root, "10");
    assert!(output.status.success(), "{output:?}");
    let log = String::from_utf8_lossy(&output.stdout);
    assert!(log.contains("No changed SDK fixtures to run"), "{log}");
}
