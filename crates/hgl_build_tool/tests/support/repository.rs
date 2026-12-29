//! A temporary Git repository, for the tests of `check-lists` and `hgl_release_notes`.

use std::path::Path;
use std::process::Command;

/// Run `git ARGS` in `root`, free of the user's configuration.
pub fn git(root: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(root)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["-c", "user.name=test", "-c", "user.email=test@invalid"])
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "{args:?}");
}

/// A new, empty repository.
pub fn repository() -> std::io::Result<tempfile::TempDir> {
    let tree = tempfile::tempdir()?;
    git(tree.path(), &["init", "-q"]);
    Ok(tree)
}
