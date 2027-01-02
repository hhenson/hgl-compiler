//! The launcher of changed SDK fixtures (#4478), in a process of its own as
//! a test step starts it. Shell scripts stand in for the SDK and its harness.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process, test_kill_process_group};

#[path = "../../hgl_driver/tests/support/executable.rs"]
mod executable;
#[path = "support/link.rs"]
mod link;

use executable::publish_executable;
use link::Link;

/// The limit of a run that must not reach it: no test waits for it. The
/// variable that sets it takes a fraction.
const AMPLE: Duration = Duration::from_millis(86_400_500);
const FIXTURES: &str = "crates/hgl_cli/tests/hgraph/fixtures";

fn script(path: &Path, body: &str) {
    publish_executable(
        path,
        format!("#!/bin/sh\nset -eu\n{body}\n").as_bytes(),
        fs::Permissions::from_mode(0o755),
    );
}

/// An unpacked archive whose comparison names `changed`, with a fixture for
/// each of `present` and `harness` for the SDK harness.
fn unpacked(root: &Path, changed: &[&str], present: &[&str], harness: &str) {
    let tree = root.join("tree");
    let debug = tree.join("target/debug");
    script(&debug.join("tests/hgl_cli-test-hgraph"), harness);
    fs::write(
        debug.join("programs.json"),
        r#"{"kind":"full","programs":[{"crate_dir":"crates/hgl_cli","kind":"test","label":"tests/hgraph.rs","path":"target/debug/tests/hgl_cli-test-hgraph"}]}"#,
    )
    .unwrap();
    fs::write(
        debug.join("changed-test-cases.json"),
        r#"{"Compared":{"cases":[],"deferred_harnesses":[],"unexamined_harnesses":[]}}"#,
    )
    .unwrap();
    let paths: String = changed
        .iter()
        .map(|path| format!("{FIXTURES}/{path}\0"))
        .collect();
    for list in ["changed-test-paths", "changed-and-removed-paths"] {
        fs::write(debug.join(list), &paths).unwrap();
    }
    for path in present {
        let path = tree.join(FIXTURES).join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "module m\ntest passes { assert true }\n").unwrap();
    }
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

fn launcher(root: &Path, limit: Duration) -> Command {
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
        .env(
            "HGL_CHANGED_FIXTURE_SECONDS",
            limit.as_secs_f64().to_string(),
        )
        .env_remove("HGL_HGRAPH_SDK")
        .env_remove("HGL_NATIVE_LIBRARIES")
        .env_remove("HGL_CPP_FLAGS")
        .args(["packed", "sdk-fixtures", "--sdk", "sdk.tar"]);
    command
}

fn launch(root: &Path, limit: Duration) -> Output {
    launcher(root, limit).output().unwrap()
}

/// The limit comes from the environment. One of no seconds is over before
/// the harness starts, so every fixture fails the step (#5599). The
/// unit tests of `sdk_fixtures.rs` move a clock of their own to the limit,
/// and one of `children.rs` stops a real process group.
#[test]
fn a_limit_that_is_over_fails_every_fixture() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    let both = ["calls/a.hgl", "calls/b.hgl"];
    pack_sdk(&root);
    unpacked(&root, &both, &both, r#"echo "$@" >> "$STARTED""#);
    let output = launch(&root, Duration::ZERO);
    let log = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(!root.join("started").exists(), "{log}");
    for path in both {
        let error = format!("error: {FIXTURES}/{path} did not run in the step's time limit");
        assert!(log.contains(&error), "{log}");
    }
    assert!(log.contains("Ran 0 changed SDK fixtures"), "{log}");
}

/// #4138: the harness gets the runtime library that the build packed, marked
/// so that `hgl` adds nothing. A build without one, or flags that it was not
/// made with, leave the variable unset. The log says which.
#[test]
fn a_packed_runtime_library_is_named_to_the_harness() {
    let packed = "The build packed a runtime library";
    for (archive, flags, said) in [
        (true, "", packed),
        (false, "", "The build packed no runtime library"),
        (
            true,
            "-fsanitize=address",
            "No packed runtime library has these C++ flags",
        ),
    ] {
        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        pack_sdk(&root);
        unpacked(
            &root,
            &["calls/a.hgl"],
            &["calls/a.hgl"],
            r#"if [ "$1" = --list ]; then echo 'fixtures::calls: test'; exit 0; fi
if [ -z "${HGL_NATIVE_LIBRARIES+x}" ]; then echo unset > "$STARTED"; exit 0; fi
test -f "$HGL_NATIVE_LIBRARIES/.read-only"
cat "$HGL_NATIVE_LIBRARIES/key/digest" > "$STARTED""#,
        );
        if archive {
            let key = root.join("made/libraries/key");
            fs::create_dir_all(&key).unwrap();
            fs::write(key.join("digest"), "packed\n").unwrap();
            fs::create_dir_all(root.join("artifacts/kept-runtime")).unwrap();
            let made = Command::new("tar")
                .current_dir(&root)
                .args(["-cf", "artifacts/kept-runtime/kept-runtime.tar"])
                .args(["-C", "made", "libraries"])
                .status()
                .unwrap();
            assert!(made.success());
        }
        let output = launcher(&root, AMPLE)
            .env("HGL_CPP_FLAGS", flags)
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{output:?}");
        assert_eq!(log.matches(said).count(), 1, "{log}");
        let started = fs::read_to_string(root.join("started")).unwrap();
        let wanted = if said == packed {
            "packed\n"
        } else {
            "unset\n"
        };
        assert_eq!(started, wanted, "{log}");
    }
}

/// A stop during the listing stops the harness too.
#[test]
fn a_stop_during_the_listing_stops_the_harness() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    let one = ["calls/a.hgl"];
    pack_sdk(&root);
    unpacked(&root, &one, &one, "echo $$ >&0\nread -r hold");
    // The harness blocks on this socket, which stays open to the test's end.
    let (mut link, input) = Link::new();
    let mut step = launcher(&root, AMPLE).stdin(input).spawn().unwrap();
    let harness: i32 = link.line(&mut step).parse().unwrap();
    // `with-sdk` replaced itself, so this is the launcher.
    kill_process(Pid::from_child(&step), Signal::TERM).unwrap();
    link.ended(&mut step);
    assert_eq!(step.wait().unwrap().code(), Some(143));
    let harness = Pid::from_raw(harness).unwrap();
    // macOS denies the probe while an ended process is not yet reaped.
    assert!(test_kill_process_group(harness).is_err());
}

/// #5599: without a comparison base the changed fixtures are not known, and
/// a step that checked nothing must not pass.
#[test]
fn each_fixture_step_fails_without_a_base() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    unpacked(&root, &[], &[], "exit 1");
    let plan = root.join("tree/target/debug/changed-test-cases.json");
    fs::write(plan, r#""NoBase""#).unwrap();
    let ready = launch(&root, AMPLE);
    let landing = launcher(&root, AMPLE).arg("--landing").output().unwrap();
    let check = Command::new(root.join("hgl-tests"))
        .current_dir(&root)
        .args(["packed", "check-fixtures"])
        .output()
        .unwrap();
    for output in [ready, landing, check] {
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let log = String::from_utf8_lossy(&output.stderr);
        assert!(log.contains("no base given"), "{log}");
    }
}

/// The SDK's archive is missing here, so unpacking it would fail.
#[test]
fn a_deleted_fixture_does_not_unpack_the_sdk() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    unpacked(&root, &["calls/deleted.hgl"], &[], "exit 1");
    let output = launch(&root, AMPLE);
    assert!(output.status.success(), "{output:?}");
    let log = String::from_utf8_lossy(&output.stdout);
    assert!(log.contains("No changed SDK fixtures to run"), "{log}");
}
