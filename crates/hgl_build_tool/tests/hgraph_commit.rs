//! The lock of hgraph's tag to one commit (`HGRAPH_COMMIT`) and to the
//! files of that commit (`HGRAPH_SOURCE_TREE`): the checks of
//! `scripts/hgraph-dependencies.sh` that `scripts/package-release.sh` asks of
//! a staged tree, a clone and each SDK stamp, fresh or cached, and
//! `scripts/provision-hgraph-sdk.sh` of a cached SDK, a checkout and a staged
//! tree (hgl-compiler#1775).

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

/// The commit of hgraph's release before, which the tag never names.
const OTHER: &str = "07ec1072b4e9cd2ba3a74f4ebf93c3c286e2d274";

/// The pinned tag.
fn tag() -> String {
    std::fs::read_to_string(workspace().join("HGRAPH_TAG"))
        .expect("HGRAPH_TAG is read")
        .trim()
        .to_string()
}

/// `FUNCTION ARGUMENTS...` of the dependencies script, run by bash.
fn sourced(function: &str, arguments: &[&str]) -> Output {
    let script = workspace().join("scripts/hgraph-dependencies.sh");
    Command::new("bash")
        .arg("-c")
        .arg(format!(
            r#"set -euo pipefail; source "$1"; shift; {function} "$@""#
        ))
        .arg("bash")
        .arg(script)
        .args(arguments)
        .output()
        .expect("bash runs")
}

/// A stamp written to a file in `directory`, as its path.
fn stamp(directory: &Path, text: &str) -> String {
    let path = directory.join("hgl-sdk.txt");
    std::fs::write(&path, text).unwrap();
    path.to_str().unwrap().to_string()
}

#[test]
fn a_stamp_of_the_pinned_identity_is_accepted_for_its_build() {
    let (tag, locked) = (tag(), locked());
    let directory = tempfile::tempdir().unwrap();
    let release = format!("tag={tag}\ncommit={locked}\narrow=off\ncompiler=GCC 15.2.0\n");
    let path = stamp(directory.path(), &release);
    assert!(
        sourced("require_hgraph_stamp", &[&path, &tag, &locked])
            .status
            .success()
    );
    assert!(
        !sourced("require_hgraph_stamp", &[&path, &tag, &locked, "Debug"])
            .status
            .success()
    );
    let path = stamp(directory.path(), &format!("{release}build-type=Debug\n"));
    assert!(
        sourced("require_hgraph_stamp", &[&path, &tag, &locked, "Debug"])
            .status
            .success()
    );
    assert!(
        !sourced("require_hgraph_stamp", &[&path, &tag, &locked, "Release"])
            .status
            .success()
    );
}

/// A Debug stamp with the locked commit and another tag or Arrow, as a
/// cached package could hold, is refused, as is one of another commit.
#[test]
fn a_stamp_of_another_tag_arrow_or_commit_is_refused() {
    let (tag, locked) = (tag(), locked());
    let directory = tempfile::tempdir().unwrap();
    for text in [
        format!("tag=0.9.35\ncommit={locked}\narrow=off\nbuild-type=Debug\n"),
        format!("tag={tag}\ncommit={locked}\narrow=on\nbuild-type=Debug\n"),
        format!("tag={tag}\ncommit={OTHER}\narrow=off\nbuild-type=Debug\n"),
    ] {
        let path = stamp(directory.path(), &text);
        let output = sourced("require_hgraph_stamp", &[&path, &tag, &locked, "Debug"]);
        assert!(!output.status.success(), "{text}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("has no"),
            "{output:?}"
        );
    }
}

/// A tree of files as an archive of a tag lays them out, with a submodule
/// the archive leaves empty, under the name the release takes its commit
/// from.
fn archive(root: &Path, commit: &str, contents: &str) -> PathBuf {
    let tree = root.join(format!("hgraph-{commit}"));
    std::fs::create_dir_all(tree.join("src")).unwrap();
    std::fs::create_dir_all(tree.join("external/spec")).unwrap();
    std::fs::write(tree.join("src/node.cpp"), contents).unwrap();
    std::fs::write(
        tree.join(".gitmodules"),
        "[submodule \"external/spec\"]\n\tpath = external/spec\n\turl = https://example.invalid/spec.git\n",
    )
    .unwrap();
    std::fs::write(
        tree.join("CMakeLists.txt"),
        "option(HGRAPH_WITH_ARROW \"Arrow\" OFF)\n",
    )
    .unwrap();
    tree
}

/// The git tree ID git gives `tree`'s files committed as they are, the
/// submodule's files left out, as `git write-tree` of a checkout of the tag
/// without its submodules gives it.
fn committed_tree(tree: &Path) -> String {
    let git = |arguments: &[&str]| {
        let output = Command::new("git")
            .arg("-C")
            .arg(tree)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(arguments)
            .output()
            .expect("git runs");
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_string()
    };
    git(&["init", "--quiet"]);
    git(&["add", "--all", "--", ".", ":(exclude)external/spec"]);
    let id = git(&["write-tree"]);
    std::fs::remove_dir_all(tree.join(".git")).unwrap();
    id
}

#[test]
fn a_staged_tree_is_known_by_its_files_not_its_name() {
    let root = tempfile::tempdir().unwrap();
    let locked = locked();
    let staged = archive(root.path(), &locked, "the tag's node\n");
    let expected = committed_tree(&staged);
    // A submodule's files, where a stager filled it, are not the tag's own.
    std::fs::write(staged.join("external/spec/README"), "spec\n").unwrap();
    let output = sourced("hgraph_source_tree", &[staged.to_str().unwrap()]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), expected);

    // Other contents under the same name give another tree.
    let other = tempfile::tempdir().unwrap();
    let unrelated = archive(other.path(), &locked, "unrelated fixture\n");
    let output = sourced("hgraph_source_tree", &[unrelated.to_str().unwrap()]);
    assert!(output.status.success(), "{output:?}");
    assert_ne!(String::from_utf8_lossy(&output.stdout).trim(), expected);
}

/// The SDK's provisioning, `scripts/provision-hgraph-sdk.sh TAG DIR`, with
/// `set` in its environment, a stand-in GCC 15 and a dependency prefix of
/// stand-in tools: what it decides before it builds anything.
fn provision(root: &Path, dir: &Path, set: &[(&str, &str)]) -> Output {
    let deps = root.join("deps");
    std::fs::create_dir_all(deps.join("bin")).unwrap();
    let tool = |path: &Path, body: &str| {
        std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    };
    for name in ["cmake", "ninja"] {
        tool(&deps.join("bin").join(name), "echo \"$0 ran\" >&2; exit 9");
    }
    let compiler = root.join("g++");
    tool(
        &compiler,
        "case \"$*\" in *-dM*) echo '#define __GNUC__ 15';; *) echo 15.2.0;; esac",
    );
    let mut command = Command::new("bash");
    command
        .arg(workspace().join("scripts/provision-hgraph-sdk.sh"))
        .arg(tag())
        .arg(dir)
        .env("HGL_HGRAPH_DEPS", &deps)
        .env("CXX", &compiler)
        .env("TMPDIR", root)
        .env_remove("HGL_HGRAPH_SOURCE")
        .env_remove("HGL_HGRAPH_COMMIT")
        .env_remove("HGL_HGRAPH_EXPECTED_COMMIT")
        .env_remove("HGL_HGRAPH_INSTALL_RPATH")
        .env_remove("HGL_HGRAPH_BUILD_TYPE");
    for (name, value) in set {
        command.env(name, value);
    }
    command.output().expect("bash runs")
}

/// An SDK provisioned for the tag from another commit, as a cache may hold
/// one, is refused, and one of the locked commit is kept as it is.
#[cfg(unix)]
#[test]
fn a_cached_sdk_of_the_tag_at_another_commit_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let (tag, locked) = (tag(), locked());
    let sdk = root.path().join("sdk");
    std::fs::create_dir_all(&sdk).unwrap();
    let deps = root.path().join("deps");
    let written = |commit: &str| {
        std::fs::write(
            sdk.join("hgl-sdk.txt"),
            format!(
                "tag={tag}\ncommit={commit}\narrow=off\ncompiler=GCC 15.2.0\ndependencies={}\n",
                deps.display()
            ),
        )
        .unwrap()
    };
    written(OTHER);
    let output = provision(root.path(), &sdk, &[]);
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{said}");
    assert!(said.contains(OTHER) && said.contains(&locked), "{said}");

    written(&locked);
    let output = provision(root.path(), &sdk, &[]);
    assert!(output.status.success(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("already holds"),
        "{output:?}"
    );
}

/// A staged tree named for the locked commit whose files are not the tag's
/// is refused before anything is built, as is a checkout of the tag at
/// another commit.
#[cfg(unix)]
#[test]
fn a_staged_or_checked_out_source_not_of_the_locked_commit_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let (tag, locked) = (tag(), locked());
    let staged = archive(root.path(), &locked, "unrelated fixture\n");
    let output = provision(
        root.path(),
        &root.path().join("sdk-staged"),
        &[
            ("HGL_HGRAPH_SOURCE", staged.to_str().unwrap()),
            ("HGL_HGRAPH_COMMIT", &locked),
        ],
    );
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{said}");
    assert!(said.contains("HGRAPH_SOURCE_TREE"), "{said}");
    assert!(!said.contains(" ran"), "{said}");

    // A checkout whose tag names another commit than the lock.
    let checkout = root.path().join("checkout");
    std::fs::create_dir_all(&checkout).unwrap();
    std::fs::write(
        checkout.join("CMakeLists.txt"),
        "option(HGRAPH_WITH_ARROW \"Arrow\" OFF)\n",
    )
    .unwrap();
    for arguments in [
        &["init", "--quiet"][..],
        &["add", "--all"],
        &["commit", "--quiet", "-m", "other"],
        &["tag", &tag],
    ] {
        let status = Command::new("git")
            .arg("-C")
            .arg(&checkout)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.invalid",
                "-c",
                "tag.gpgSign=false",
                "-c",
                "commit.gpgSign=false",
            ])
            .args(arguments)
            .status()
            .expect("git runs");
        assert!(status.success());
    }
    let output = provision(
        root.path(),
        &root.path().join("sdk-checkout"),
        &[("HGL_HGRAPH_SOURCE", checkout.to_str().unwrap())],
    );
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{said}");
    assert!(
        said.contains("locks the tag to") && said.contains(&locked),
        "{said}"
    );
    assert!(!said.contains(" ran"), "{said}");
}
