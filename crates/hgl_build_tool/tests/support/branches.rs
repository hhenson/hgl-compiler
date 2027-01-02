//! What a script finds that compares a branch with its base, as a build step does: files and
//! commits of a temporary repository, and programs in place of Cargo and others.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::Command;

use super::executable::publish_executable;
use super::repository::git;
use super::shell::workspace;

/// Writes the file `path` of `root`, and makes its folder.
pub(super) fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// Copies the workspace's file `path` to the same place in `root`.
pub(super) fn stage(root: &Path, path: &str) {
    let text = fs::read_to_string(workspace().join(path)).unwrap();
    write(root, path, &text);
}

/// Writes the shell script `text` as the program `path`.
pub(super) fn program(path: &Path, text: &str) {
    let text = format!("#!/bin/sh\n{text}");
    publish_executable(path, text.as_bytes(), fs::Permissions::from_mode(0o755));
}

/// Has `command` find the programs of `folder` before those of the host.
pub(super) fn programs_first(command: &mut Command, folder: &Path) {
    let path = std::env::var("PATH").unwrap();
    command.env("PATH", format!("{}:{path}", folder.display()));
}

/// Commits every file of `root`, and names the commit `branch`.
pub(super) fn commit(root: &Path, branch: &str) {
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", branch]);
    git(root, &["branch", branch]);
}

/// What `script` prints in `root` where the builder gives `base`, or gives none. It has to
/// succeed.
pub(super) fn output(script: &mut Command, root: &Path, base: Option<&str>) -> String {
    script.current_dir(root).env_remove("HGL_AI_BASE_SHA");
    if let Some(base) = base {
        script.env("HGL_AI_BASE_SHA", base);
    }
    let output = script.output().unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}
