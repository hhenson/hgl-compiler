//! #3476: a rebuild must leave explicit sources intact before Ninja runs.

use std::fs;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::Path;
use std::process::Command;

use super::{APP, NinjaTrace, SOURCE, scratch, sdk_named, success, text, write};

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn executable_cannot_replace_an_input() {
    rebuild("rebuild-executable-input", "run/app-demo-app");
}

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn manifest_cannot_replace_an_input() {
    rebuild("rebuild-manifest-input", "build.ninja");
}

fn build_in(root: &Path, ninja: &NinjaTrace, input: &str) -> Command {
    let mut command = ninja.hgl(&[
        "build",
        "--target",
        "hgraph",
        "--out",
        "workspace",
        "stamped.hgl",
        input,
    ]);
    command.current_dir(root);
    command
}

fn rebuild(name: &str, output: &str) {
    if !sdk_named() {
        return;
    }
    let root = scratch(name);
    let source = write(&root, "stamped.hgl", SOURCE);
    let app = write(&root, "app.hgl", APP);
    let ninja = NinjaTrace::new(&root);
    let build = |input: &str| build_in(&root, &ninja, input);
    success(build("app.hgl").output().unwrap());
    assert_eq!(ninja.calls(), 1);

    // Move the only copy over a previous output. Even a failed rebuild
    // used to consume it before the wrapper could stop Ninja.
    let collision = ninja.workspace.join(output);
    fs::rename(&app, &collision).unwrap();
    let reject = |input: &str| {
        let failed = build(input)
            .env("HGL_TEST_BUILD_FAIL", "1")
            .output()
            .unwrap();
        assert_eq!(fs::read(&source).unwrap(), SOURCE.as_bytes());
        assert_eq!(fs::read(&collision).unwrap(), APP.as_bytes());
        let stderr = text(&failed.stderr);
        assert_eq!(failed.status.code(), Some(2), "{stderr}");
        assert!(stderr.contains("would overwrite input"), "{stderr}");
        assert_eq!(ninja.calls(), 1);
    };
    reject(&format!("workspace/{output}"));

    // Directory discovery follows .hgl links. The workspace file can still
    // be the only copy even when its name is absent from the command line.
    fs::create_dir(root.join("src")).unwrap();
    symlink(&collision, root.join("src/app.hgl")).unwrap();
    reject("src");

    fs::rename(&collision, &app).unwrap();
    // An unrelated stale output can be replaced without read permission.
    fs::write(&collision, "old output").unwrap();
    fs::set_permissions(&collision, fs::Permissions::from_mode(0o200)).unwrap();
    let failed = build("app.hgl")
        .env("HGL_TEST_BUILD_FAIL", "1")
        .output()
        .unwrap();
    assert!(!failed.status.success());
    let stderr = text(&failed.stderr);
    assert!(
        stderr.contains("The test stopped Ninja before compiling."),
        "{stderr}"
    );
    assert_eq!(ninja.calls(), 2);
    assert_eq!(fs::read(&source).unwrap(), SOURCE.as_bytes());
    assert_eq!(fs::read(&app).unwrap(), APP.as_bytes());

    success(build("app.hgl").output().unwrap());
    assert_eq!(ninja.calls(), 3);
    assert!(collision.is_file());
    assert_eq!(fs::read(source).unwrap(), SOURCE.as_bytes());
    assert_eq!(fs::read(app).unwrap(), APP.as_bytes());
}

/// #3476: both failure paths can withdraw a stamp before a key exists.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn invalid_sdk_preserves_a_linked_stamp_input() {
    early_failure("stamp-invalid-sdk", true);
}

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn unreadable_source_preserves_a_linked_stamp_input() {
    early_failure("stamp-read-error", false);
}

fn early_failure(name: &str, bad_sdk: bool) {
    if !bad_sdk && !sdk_named() {
        return;
    }
    let root = scratch(name);
    let source = write(&root, "stamped.hgl", SOURCE);
    let app = write(&root, "workspace/.hgl-built.json", APP);
    let link = root.join("src/app.hgl");
    fs::create_dir(root.join("src")).unwrap();
    symlink(&app, &link).unwrap();
    let ninja = NinjaTrace::new(&root);
    let mut build = build_in(&root, &ninja, "src");
    if bad_sdk {
        build.env("HGL_HGRAPH_SDK", root.join("missing-sdk"));
    } else {
        let unreadable = write(&root, "src/unreadable.hgl", "module unreadable");
        fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::File::open(unreadable).is_ok() {
            eprintln!("This user can read mode 000 files");
            return;
        }
    }
    let failed = build.output().unwrap();
    assert!(!failed.status.success());
    assert_eq!(fs::read(source).unwrap(), SOURCE.as_bytes());
    assert!(link.is_symlink());
    assert_eq!(fs::read(&link).unwrap(), APP.as_bytes());
    assert_eq!(fs::read(app).unwrap(), APP.as_bytes());
    assert_eq!(ninja.calls(), 0);
    let stderr = text(&failed.stderr);
    let expected = if bad_sdk {
        "would overwrite input"
    } else {
        "unreadable.hgl"
    };
    assert!(stderr.contains(expected), "{stderr}");
}

/// #3476: check the whole removal list before deleting even a verified binary.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn clean_preserves_an_explicit_log_input() {
    clean_collision("clean-explicit-log", false);
}

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn clean_preserves_a_linked_log_input() {
    clean_collision("clean-linked-log", true);
}

fn clean_collision(name: &str, linked: bool) {
    if !sdk_named() {
        return;
    }
    let root = scratch(name);
    let source = write(&root, "stamped.hgl", SOURCE);
    let app = write(&root, "app.hgl", APP);
    let ninja = NinjaTrace::new(&root);
    let build =
        |input: &str, flags: &[&str]| build_in(&root, &ninja, input).args(flags).output().unwrap();
    success(build("app.hgl", &[]));
    let log = ninja.workspace.join(".ninja_log");
    fs::rename(&app, &log).unwrap();
    let input = if linked {
        fs::create_dir(root.join("src")).unwrap();
        symlink(&log, root.join("src/app.hgl")).unwrap();
        "src"
    } else {
        "workspace/.ninja_log"
    };
    let failed = build(input, &["--clean"]);
    assert!(!failed.status.success());
    assert_eq!(fs::read(&source).unwrap(), SOURCE.as_bytes());
    assert_eq!(fs::read(&log).unwrap(), APP.as_bytes());
    if linked {
        assert_eq!(fs::read(root.join("src/app.hgl")).unwrap(), APP.as_bytes());
    }
    assert!(ninja.workspace.join("run/app-demo-app").is_file());
    assert!(ninja.workspace.join(".hgl-built.json").is_file());
    assert_eq!(ninja.calls(), 1);
    let stderr = text(&failed.stderr);
    assert!(stderr.contains("would overwrite input"), "{stderr}");

    fs::rename(&log, &app).unwrap();
    success(build("app.hgl", &["--clean"]));
    assert_eq!(ninja.calls(), 2);
    assert_eq!(fs::read(source).unwrap(), SOURCE.as_bytes());
    assert_eq!(fs::read(app).unwrap(), APP.as_bytes());
    assert!(log.is_file());
}
