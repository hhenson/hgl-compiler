//! Commits on named branches of a temporary repository, and a script that compares one with
//! its base, as a build step does.

use std::path::Path;
use std::process::Command;

use super::repository::git;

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
