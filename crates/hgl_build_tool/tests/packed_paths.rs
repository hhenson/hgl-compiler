//! Exercise the packed runner with a small archive and this test as its harness.
#![cfg(unix)]

use std::env;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

use hgl_test_paths::path;

#[path = "../../hgl_driver/tests/support/executable.rs"]
mod executable;

/// Put the build tool in `directory` as the pack's launcher. A child writes
/// it: a program that another test starts meanwhile would inherit a file this
/// process had open for writing, and the launcher could not run (#5714).
fn launcher(directory: &Path) -> std::io::Result<PathBuf> {
    let launcher = directory.join("hgl-tests");
    let tool = fs::File::open(path!("CARGO_BIN_EXE_hgl_build_tool"))?;
    let permissions = tool.metadata()?.permissions();
    executable::publish_executable(&launcher, tool, permissions);
    Ok(launcher)
}

/// #2548: all three paths must follow the extraction, even with the builder's
/// executable still present. A marker distinguishes the child from its parent.
#[test]
fn packed_paths_follow_the_extraction() -> std::io::Result<()> {
    if env::var_os("HGL_PATH_PROBE").is_some() {
        let manifest = env::current_dir()?;
        let tree = manifest.parent().unwrap().parent().unwrap();
        assert_eq!(path!("CARGO_MANIFEST_DIR"), manifest);
        assert_eq!(path!("CARGO_TARGET_TMPDIR"), tree.join("target/tmp"));
        assert_eq!(fs::read(path!("CARGO_BIN_EXE_hgl_build_tool"))?, b"packed");
        return fs::write(path!("CARGO_TARGET_TMPDIR").join("passed"), "");
    }

    let scratch = tempfile::tempdir()?;
    let root = scratch.path().canonicalize()?;
    let tree = root.join("tree");
    let debug = tree.join("target/debug");
    fs::create_dir_all(tree.join("crates/hgl_build_tool"))?;
    fs::create_dir_all(debug.join("tests"))?;
    fs::write(debug.join("hgl_build_tool"), "packed")?;
    // Keep the archive small. The runner executes the original harness.
    symlink(env::current_exe()?, debug.join("tests/probe"))?;
    fs::write(
        debug.join("programs.json"),
        r#"{"kind":"full","programs":[{"crate_dir":"crates/hgl_build_tool","kind":"test","label":"probe","path":"target/debug/tests/probe"}]}"#,
    )?;
    let destination = root.join("a longer checkout");
    fs::create_dir(&destination)?;
    assert!(
        Command::new("tar")
            .current_dir(&root)
            .args(["-cf", "pack.tar", "tree"])
            .status()?
            .success()
    );
    assert!(
        Command::new("tar")
            .current_dir(&destination)
            .args(["-xf", "../pack.tar"])
            .status()?
            .success()
    );
    let launcher = launcher(&destination)?;
    let output = Command::new(launcher)
        .env("HGL_PATH_PROBE", "1")
        .args(["packed", "crate", "hgl_build_tool"])
        .output()?;
    assert!(output.status.success(), "{output:?}");
    assert!(
        fs::read_dir(destination)?
            .flatten()
            .any(|entry| entry.path().join("target/tmp/passed").is_file())
    );
    Ok(())
}

/// #4900: train's workspace step must reject a pull-request archive before
/// relocating it, even when the manifest is otherwise readable.
#[test]
fn train_refuses_a_pull_request_pack() -> std::io::Result<()> {
    // The relocated probe reuses this harness with only a dummy tool.
    if env::var_os("HGL_PATH_PROBE").is_some() {
        return Ok(());
    }
    let scratch = tempfile::tempdir()?;
    let root = scratch.path();
    let debug = root.join("tree/target/debug");
    fs::create_dir_all(&debug)?;
    fs::write(
        debug.join("programs.json"),
        r#"{"kind":"pull-request","programs":[]}"#,
    )?;
    let launcher = launcher(root)?;
    for args in [
        &["packed", "all", "--lists-passed"][..],
        &[
            "packed",
            "run",
            "target/debug/hgl_build_tool",
            "check-lists",
            "--no-pins",
        ],
        &["packed", "--pull-request", "all"],
        &["packed", "sdk-fixtures", "--landing"],
        &["packed", "sdk", "integration"],
        &[
            "packed",
            "run",
            "target/debug/hgl_build_tool",
            "packed-sdk",
            "gate-core",
        ],
    ] {
        let output = Command::new(&launcher).args(args).output()?;
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("requires a full test pack"),
            "{output:?}"
        );
        assert!(debug.exists());
    }
    // #4900: an explicitly requested check can need an omitted program.
    let output = Command::new(&launcher)
        .args([
            "packed",
            "--pull-request",
            "sdk-fixtures",
            "--sdk",
            "absent.tar",
        ])
        .output()?;
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("missing program hgl_cli-test-hgraph"),
        "{output:?}"
    );
    Ok(())
}
