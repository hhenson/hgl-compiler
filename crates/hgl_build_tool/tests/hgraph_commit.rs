//! The release's lock of hgraph's tag to one commit (`HGRAPH_COMMIT`):
//! `scripts/hgraph-dependencies.sh`'s `require_hgraph_commit`, which
//! `scripts/package-release.sh` asks of a staged tree, a clone and each SDK
//! stamp, fresh or cached (hgl-compiler#1775).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The workspace root, two levels above this crate.
fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `require_hgraph_commit EXPECTED COMMIT WHAT`, run by bash with the
/// dependencies script sourced.
fn require(expected: &str, commit: &str) -> Output {
    let script = workspace().join("scripts/hgraph-dependencies.sh");
    Command::new("bash")
        .arg("-c")
        .arg(r#"set -euo pipefail; source "$1"; require_hgraph_commit "$2" "$3" "the stamp""#)
        .arg("bash")
        .arg(script)
        .arg(expected)
        .arg(commit)
        .output()
        .expect("bash runs")
}

/// The pinned commit.
fn locked() -> String {
    std::fs::read_to_string(workspace().join("HGRAPH_COMMIT"))
        .expect("HGRAPH_COMMIT is read")
        .trim()
        .to_string()
}

#[test]
fn the_locked_commit_is_accepted() {
    let locked = locked();
    let output = require(&locked, &locked);
    assert!(output.status.success(), "{output:?}");
}

/// The tag's name alone, and a source and stamps that agree with each other,
/// do not make a release: another commit of the same tag is refused.
#[test]
fn another_commit_of_the_same_tag_is_refused() {
    let locked = locked();
    let other = "07ec1072b4e9cd2ba3a74f4ebf93c3c286e2d274";
    let output = require(&locked, other);
    assert!(!output.status.success(), "{output:?}");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(said.contains(other) && said.contains(&locked), "{said}");
    let output = require(&locked, "");
    assert!(!output.status.success(), "{output:?}");
}

#[test]
fn a_lock_that_is_not_a_commit_is_refused() {
    let output = require("0.9.36", "0.9.36");
    assert!(!output.status.success(), "{output:?}");
}
