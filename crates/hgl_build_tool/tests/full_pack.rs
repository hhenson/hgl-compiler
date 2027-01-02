//! #5379: a pull request's pack that has to be the whole workspace's, from its
//! creation to a run of it. Scripts stand in for Cargo and for the test program,
//! since the tester has no Cargo.
#![cfg(unix)]

use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[path = "../../hgl_driver/tests/support/executable.rs"]
mod executable;
#[path = "support/repository.rs"]
mod repository;

use repository::{git, repository};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Answers as Cargo does for a workspace with one test program.
const CARGO: &str = r#"
if [ "$1" = metadata ]; then
    if [ -n "${NO_METADATA-}" ]; then echo "no metadata today" >&2; exit 101; fi
    exec cat "$STAND_IN/metadata.json"
fi
for given do if [ "$given" = --doc ]; then exit 0; fi; done
cat "$STAND_IN/built.json"
"#;

/// The Git of the machine, but for the comparison that a test takes away.
const GIT: &str = r#"
if [ "$1" = diff ] && [ -n "${NO_DIFF-}" ]; then echo "no diff today" >&2; exit 3; fi
PATH=$REAL_PATH exec git "$@"
"#;

fn script(path: &Path, body: &str) {
    executable::publish_executable(
        path,
        format!("#!/bin/sh\nset -eu\n{body}\n").as_bytes(),
        fs::Permissions::from_mode(0o755),
    );
}

/// A repository of two commits, the second with a file that no rule knows, and
/// the folder of the stand-ins.
fn workspace() -> Result<(tempfile::TempDir, tempfile::TempDir)> {
    let source = repository()?;
    let root = source.path().canonicalize()?;
    let member = root.join("crates/sample");
    fs::create_dir_all(member.join("tests"))?;
    fs::write(member.join("Cargo.toml"), "")?;
    fs::write(member.join("tests/probe.rs"), "")?;
    git(&root, &["add", "."]);
    git(&root, &["commit", "-qm", "base"]);
    fs::write(root.join("odd.bin"), "")?;
    git(&root, &["add", "."]);
    git(&root, &["commit", "-qm", "change"]);

    let stand_in = tempfile::tempdir()?;
    let tools = stand_in.path();
    script(&tools.join("bin/cargo"), CARGO);
    script(&tools.join("bin/git"), GIT);
    // It shows what the list checks would read of the workspace.
    script(
        &tools.join("probe"),
        r#"cat "$HGL_TEST_ROOT/target/debug/workspace.json""#,
    );
    let manifest = member.join("Cargo.toml");
    let target = serde_json::json!({
        "name": "probe",
        "kind": ["test"],
        "test": true,
        "doctest": false,
        "src_path": member.join("tests/probe.rs"),
    });
    let metadata = serde_json::json!({
        "packages": [{
            "name": "sample",
            "manifest_path": manifest,
            "dependencies": [],
            "targets": [target],
        }],
    });
    fs::write(tools.join("metadata.json"), metadata.to_string())?;
    let built = serde_json::json!({
        "reason": "compiler-artifact",
        "manifest_path": manifest,
        "target": target,
        "profile": { "test": true },
        "executable": tools.join("probe"),
    });
    fs::write(tools.join("built.json"), format!("{built}\n"))?;
    Ok((source, stand_in))
}

/// Make the pack of the change since `base`, and give its place too.
fn pack(
    source: &Path,
    stand_in: &Path,
    base: Option<&str>,
    fault: Option<&str>,
) -> Result<(Output, PathBuf)> {
    let archive = stand_in.join("pack.tar.gz");
    let path = env::var("PATH")?;
    let mut command = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl_build_tool"));
    command
        .current_dir(source.canonicalize()?)
        .env_remove("HGL_AI_BASE_SHA")
        .env("PATH", format!("{}/bin:{path}", stand_in.display()))
        .env("REAL_PATH", path)
        .env("STAND_IN", stand_in)
        .args(["pack-tests", "--pull-request"])
        .arg(&archive);
    if let Some(base) = base {
        command.env("HGL_AI_BASE_SHA", base);
    }
    if let Some(fault) = fault {
        command.env(fault, "1");
    }
    Ok((command.output()?, archive))
}

fn last_line(output: &Output) -> String {
    let errors = String::from_utf8_lossy(&output.stderr);
    errors.lines().last().unwrap_or_default().to_owned()
}

#[test]
fn a_full_pack_names_its_cause_and_has_the_workspace() -> Result<()> {
    let (source, stand_in) = workspace()?;
    for (base, cause, command) in [
        (
            None,
            "no comparison base",
            &["packed", "crate", "sample"][..],
        ),
        (
            Some("HEAD^"),
            "unknown input: odd.bin",
            &["packed", "--pull-request", "changed"],
        ),
    ] {
        let (output, archive) = pack(source.path(), stand_in.path(), base, None)?;
        assert!(output.status.success(), "{output:?}");
        assert_eq!(last_line(&output), format!("Full test pack: {cause}"));

        let tester = tempfile::tempdir()?;
        let unpacked = Command::new("tar")
            .current_dir(tester.path())
            .arg("-xzf")
            .arg(&archive)
            .status()?;
        assert!(unpacked.success());
        // The tester has neither the stand-ins nor the builder's folders.
        let carried = tester.path().join("tree/target/debug/workspace.json");
        let carried = fs::read_to_string(carried)?;
        assert!(
            carried.contains(r#""manifest_path":"crates/sample/Cargo.toml""#),
            "{carried}"
        );
        let run = Command::new(tester.path().join("hgl-tests"))
            .args(command)
            .output()?;
        assert!(run.status.success(), "{run:?}");
        if base.is_none() {
            let shown = String::from_utf8_lossy(&run.stdout);
            assert!(shown.contains(&carried), "{shown}");
        }
        fs::remove_file(archive)?;
    }
    Ok(())
}

/// A pack without the workspace, or without the changed tests, would fail at the
/// tester or pass there unseen.
#[test]
fn what_no_pack_can_do_without_ends_the_step_with_its_cause() -> Result<()> {
    let (source, stand_in) = workspace()?;
    for (fault, causes) in [
        (
            "NO_METADATA",
            ["no test pack without Cargo's metadata", "no metadata today"],
        ),
        ("NO_DIFF", ["Full test pack: git", "no diff today"]),
    ] {
        let (output, archive) = pack(source.path(), stand_in.path(), Some("HEAD^"), Some(fault))?;
        assert!(!output.status.success(), "{output:?}");
        let last = last_line(&output);
        for cause in causes {
            assert!(last.contains(cause), "{last}");
        }
        assert!(!archive.exists());
    }
    Ok(())
}
