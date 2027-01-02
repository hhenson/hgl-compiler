//! Exercise the packed runner with a small archive and this test as its harness.
#![cfg(unix)]

use std::env;
use std::fs;
use std::process::Command;

use hgl_test_paths::path;

#[path = "../../hgl_driver/tests/support/executable.rs"]
mod executable;
#[path = "support/pack.rs"]
mod pack;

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
    // Keep the archive small. The runner executes the original harness.
    pack::unpack(&root, "crates/hgl_build_tool", &["probe"]);
    fs::write(root.join("tree/target/debug/hgl_build_tool"), "packed")?;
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
    let launcher = pack::launcher(&destination);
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

/// #5832: the build tool can be named by a symbolic link with a relative target.
/// The launcher is then the tool, and no link that leads nowhere.
#[test]
fn a_linked_tool_gives_a_whole_launcher() -> std::io::Result<()> {
    // The relocated probe runs each test of this harness again.
    if env::var_os("HGL_PATH_PROBE").is_some() {
        return Ok(());
    }
    let scratch = tempfile::tempdir()?;
    let bin = scratch.path().join("bin");
    let destination = scratch.path().join("destination");
    fs::create_dir(&bin)?;
    fs::create_dir(&destination)?;
    fs::write(bin.join("actual-tool"), "tool")?;
    let link = bin.join("hgl_build_tool");
    std::os::unix::fs::symlink("actual-tool", &link)?;
    let launcher = pack::launcher_of(&link, &destination);
    assert!(fs::symlink_metadata(&launcher)?.is_file());
    assert_eq!(fs::read(launcher)?, b"tool");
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
    let launcher = pack::launcher(root);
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
