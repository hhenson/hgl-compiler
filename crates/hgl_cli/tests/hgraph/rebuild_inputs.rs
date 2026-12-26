//! #3476: a rebuild must leave explicit sources intact before Ninja runs.

use std::fs;
use std::os::unix::fs::{PermissionsExt as _, symlink};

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

fn rebuild(name: &str, output: &str) {
    if !sdk_named() {
        return;
    }
    let root = scratch(name);
    let source = write(&root, "stamped.hgl", SOURCE);
    let app = write(&root, "app.hgl", APP);
    let ninja = NinjaTrace::new(&root);
    let build = |input: &str| {
        let mut command = ninja.hgl(&[
            "build",
            "--target",
            "hgraph",
            "--out",
            "workspace",
            "stamped.hgl",
            input,
        ]);
        command.current_dir(&root);
        command
    };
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
