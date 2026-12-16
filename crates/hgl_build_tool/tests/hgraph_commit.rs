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
/// cached package could hold, is refused, as is one of another commit, one
/// whose tag differs only where a pattern would match any character, and
/// one with a second, conflicting line of a field.
#[test]
fn a_stamp_of_another_tag_arrow_or_commit_is_refused() {
    let (tag, locked) = (tag(), locked());
    let directory = tempfile::tempdir().unwrap();
    for text in [
        format!("tag=0.9.35\ncommit={locked}\narrow=off\nbuild-type=Debug\n"),
        format!("tag={tag}\ncommit={locked}\narrow=on\nbuild-type=Debug\n"),
        format!("tag={tag}\ncommit={OTHER}\narrow=off\nbuild-type=Debug\n"),
        format!(
            "tag={}\ncommit={locked}\narrow=off\nbuild-type=Debug\n",
            tag.replace('.', "-")
        ),
        format!("tag={tag}\ncommit={OTHER}\ncommit={locked}\narrow=off\nbuild-type=Debug\n"),
        format!("tag={tag}\ncommit={locked}\ncommit={OTHER}\narrow=off\nbuild-type=Debug\n"),
        format!("tag={tag}\ncommit={locked}\narrow=off\narrow=on\nbuild-type=Debug\n"),
        format!("tag={tag}\ntag=0.9.35\ncommit={locked}\narrow=off\nbuild-type=Debug\n"),
        // A later line of a field with no value is a second line all the same.
        format!("tag={tag}\ncommit={locked}\narrow=off\nbuild-type=Debug\ncommit=\n"),
        format!("tag={tag}\ntag=\ncommit={locked}\narrow=off\nbuild-type=Debug\n"),
        format!("tag={tag}\ncommit={locked}\narrow=off\nbuild-type=Debug\narrow=\n"),
        // A field inside another line's value is no line of its own.
        format!("comment=x;tag={tag}\ncommit={locked}\narrow=off\nbuild-type=Debug\n"),
    ] {
        let path = stamp(directory.path(), &text);
        let output = sourced("require_hgraph_stamp", &[&path, &tag, &locked, "Debug"]);
        assert!(!output.status.success(), "{text}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("has not the one line"),
            "{output:?}"
        );
    }
    // A second build type, blank or not, leaves the build unknown.
    let identity = format!("tag={tag}\ncommit={locked}\narrow=off\n");
    for (text, build) in [
        (
            format!("{identity}build-type=Debug\nbuild-type=Release\n"),
            "Debug",
        ),
        (
            format!("{identity}build-type=Debug\nbuild-type=\n"),
            "Debug",
        ),
        (format!("{identity}build-type=\n"), "Release"),
    ] {
        let path = stamp(directory.path(), &text);
        let output = sourced("require_hgraph_stamp", &[&path, &tag, &locked, build]);
        assert!(!output.status.success(), "{text}");
    }
    // A NUL byte, which a command substitution would drop, in a value or in
    // another line before a second tag line, leaves no stamp to read.
    for text in [
        format!("tag={tag}\0\ncommit={locked}\narrow=off\nbuild-type=Debug\n"),
        format!("tag={tag}\ncommit={locked}\narrow=off\nbuild-type=Debug\0\n"),
        format!(
            "tag={tag}\ncommit={locked}\narrow=off\nbuild-type=Debug\ncomment=x\0y\ntag=0.9.35\n"
        ),
    ] {
        let path = stamp(directory.path(), &text);
        let output = sourced("require_hgraph_stamp", &[&path, &tag, &locked, "Debug"]);
        assert!(!output.status.success(), "{text:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("NUL byte"),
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

/// Makes `path` an executable shell script of `body`.
#[cfg(unix)]
fn tool(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// `git ARGUMENTS` in `directory`, which must succeed, as its output.
fn git_in(directory: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(directory)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(["-c", "commit.gpgSign=false", "-c", "tag.gpgSign=false"])
        .args(arguments)
        .output()
        .expect("git runs");
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

/// The SDK's provisioning, `SCRIPTS/provision-hgraph-sdk.sh TAG DIR`, with
/// `set` in its environment, a stand-in of the platform's supported
/// compiler (GCC 15 on Linux, Apple clang 21 on macOS) and a dependency
/// prefix of stand-in tools that say when they run: what it decides before
/// it builds anything, and that it reaches the build where it should.
#[cfg(unix)]
fn provision(scripts: &Path, tag: &str, root: &Path, dir: &Path, set: &[(&str, &str)]) -> Output {
    let deps = root.join("deps");
    std::fs::create_dir_all(deps.join("bin")).unwrap();
    for name in ["cmake", "ninja"] {
        tool(&deps.join("bin").join(name), "echo \"$0 ran\" >&2; exit 9");
    }
    let compiler = root.join("c++");
    if cfg!(target_os = "macos") {
        tool(
            &compiler,
            "case \"$*\" in *-dM*) echo '#define __apple_build_version__ 21000000'; echo '#define __clang__ 1';; *) echo 21.0.0;; esac",
        );
    } else {
        tool(
            &compiler,
            "case \"$*\" in *-dM*) echo '#define __GNUC__ 15';; *) echo 15.2.0;; esac",
        );
    }
    let mut command = Command::new("bash");
    command
        .arg(scripts.join("provision-hgraph-sdk.sh"))
        .arg(tag)
        .arg(dir)
        .env("HGL_HGRAPH_DEPS", &deps)
        .env("CXX", &compiler)
        .env("TMPDIR", root)
        .env_remove("HGL_HGRAPH_SOURCE")
        .env_remove("HGL_HGRAPH_COMMIT")
        .env_remove("HGL_HGRAPH_INSTALL_RPATH")
        .env_remove("HGL_HGRAPH_BUILD_TYPE")
        .env_remove("HGL_HGRAPH_DATE_SOURCE");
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
    let scripts = workspace().join("scripts");
    written(OTHER);
    let output = provision(&scripts, &tag, root.path(), &sdk, &[]);
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{said}");
    assert!(said.contains(OTHER) && said.contains(&locked), "{said}");

    // A second, conflicting commit line, either way round, a tag that
    // differs only where a pattern would match any character, Arrow, a
    // second blank line of a field and a field only inside another line
    // make no SDK of the locked tag and commit to keep.
    let tail = format!(
        "arrow=off\ncompiler=GCC 15.2.0\ndependencies={}\n",
        deps.display()
    );
    for text in [
        format!("tag={tag}\ncommit={OTHER}\ncommit={locked}\n{tail}"),
        format!("tag={tag}\ncommit={locked}\ncommit={OTHER}\n{tail}"),
        format!("tag={}\ncommit={locked}\n{tail}", tag.replace('.', "-")),
        format!("tag={tag}\ncommit={locked}\narrow=on\n{tail}"),
        // A later blank line of a field is a second line all the same.
        format!("tag={tag}\ncommit={locked}\n{tail}commit=\n"),
        format!("tag={tag}\ncommit={locked}\n{tail}tag=\n"),
        format!("tag={tag}\ncommit={locked}\n{tail}arrow=\n"),
        // A field inside another line's value is no line of its own.
        format!("comment=x;tag={tag}\ncommit={locked}\n{tail}"),
        // A NUL byte, which a command substitution would drop, anywhere.
        format!("tag={tag}\0\ncommit={locked}\n{tail}"),
        format!("tag={tag}\ncommit={locked}\n{tail}build-type=Debug\0\n"),
        format!("tag={tag}\ncommit={locked}\n{tail}comment=x\0y\ntag=0.9.35\n"),
    ] {
        std::fs::write(sdk.join("hgl-sdk.txt"), &text).unwrap();
        let output = provision(&scripts, &tag, root.path(), &sdk, &[]);
        assert!(!output.status.success(), "{text}: {output:?}");
        assert!(
            !String::from_utf8_lossy(&output.stdout).contains("already holds"),
            "{text}"
        );
    }

    written(&locked);
    let output = provision(&scripts, &tag, root.path(), &sdk, &[]);
    assert!(output.status.success(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("already holds"),
        "{output:?}"
    );
}

/// The tag a pinned stand-in of this checkout pins.
const FIXTURE_TAG: &str = "9.9.9";

/// A repository of hgraph's shape, a submodule left out, tagged
/// [`FIXTURE_TAG`], and a copy of this checkout's scripts beside pins of
/// that tag, its commit and its tree, as the checkout pins hgraph's: the
/// scripts, the checkout and its commit.
fn pinned(root: &Path) -> (PathBuf, PathBuf, String) {
    let checkout = archive(root, "checkout", "the tag's node\n");
    let checkout = {
        let named = root.join("checkout");
        std::fs::rename(&checkout, &named).unwrap();
        named
    };
    git_in(&checkout, &["init", "--quiet"]);
    git_in(
        &checkout,
        &["add", "--all", "--", ".", ":(exclude)external/spec"],
    );
    git_in(&checkout, &["commit", "--quiet", "-m", "release"]);
    git_in(&checkout, &["tag", FIXTURE_TAG]);
    let commit = git_in(&checkout, &["rev-parse", "HEAD"]);
    let tree = git_in(&checkout, &["rev-parse", "HEAD^{tree}"]);
    let compiler = root.join("compiler");
    let scripts = compiler.join("scripts");
    std::fs::create_dir_all(&scripts).unwrap();
    for script in [
        "provision-hgraph-sdk.sh",
        "hgraph-dependencies.sh",
        "gather-dsyms.sh",
        "keep-lto-objects.sh",
    ] {
        std::fs::copy(
            workspace().join("scripts").join(script),
            scripts.join(script),
        )
        .unwrap();
    }
    for (file, value) in [
        ("HGRAPH_TAG", FIXTURE_TAG),
        ("HGRAPH_COMMIT", &commit),
        ("HGRAPH_SOURCE_TREE", &tree),
    ] {
        std::fs::write(compiler.join(file), format!("{value}\n")).unwrap();
    }
    (scripts, checkout, commit)
}

/// A checkout of the locked commit is built, and one whose tracked or
/// added files differ from the tag's is refused before CMake runs.
#[cfg(unix)]
#[test]
fn a_checkout_of_the_locked_commit_with_other_files_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let (scripts, checkout, _) = pinned(root.path());
    let source = checkout.to_str().unwrap();
    let run = |name: &str| {
        provision(
            &scripts,
            FIXTURE_TAG,
            root.path(),
            &root.path().join(name),
            &[("HGL_HGRAPH_SOURCE", source)],
        )
    };
    // As tagged: it reaches the build (the stand-in CMake).
    let said = String::from_utf8_lossy(&run("sdk-tagged").stderr).into_owned();
    assert!(said.contains("cmake ran"), "{said}");

    // A tracked file changed: refused, and CMake never runs.
    std::fs::write(
        checkout.join("CMakeLists.txt"),
        "option(HGRAPH_WITH_ARROW \"Arrow\" OFF)\nadd_definitions(-DOTHER)\n",
    )
    .unwrap();
    let output = run("sdk-changed");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{said}");
    assert!(said.contains("HGRAPH_SOURCE_TREE"), "{said}");
    assert!(!said.contains(" ran"), "{said}");
    git_in(&checkout, &["checkout", "--", "CMakeLists.txt"]);

    // A file added: refused too.
    std::fs::write(checkout.join("src/extra.cpp"), "int extra;\n").unwrap();
    let output = run("sdk-added");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{said}");
    assert!(said.contains("HGRAPH_SOURCE_TREE"), "{said}");
}

/// A staged tree named for the locked commit is built where its files are
/// the tag's, and refused where they are not, whatever else the
/// environment claims of the commit.
#[cfg(unix)]
#[test]
fn a_staged_tree_of_other_files_under_the_locked_commit_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let (scripts, _, commit) = pinned(root.path());
    let staged = root.path().join("staged");
    std::fs::create_dir_all(&staged).unwrap();
    let tag_files = archive(&staged, &commit, "the tag's node\n");
    let run = |name: &str, tree: &Path| {
        provision(
            &scripts,
            FIXTURE_TAG,
            root.path(),
            &root.path().join(name),
            &[
                ("HGL_HGRAPH_SOURCE", tree.to_str().unwrap()),
                ("HGL_HGRAPH_COMMIT", &commit),
                ("HGL_HGRAPH_EXPECTED_COMMIT", &commit),
            ],
        )
    };
    let said = String::from_utf8_lossy(&run("sdk-staged", &tag_files).stderr).into_owned();
    assert!(said.contains("cmake ran"), "{said}");

    let other = root.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    let unrelated = archive(&other, &commit, "unrelated fixture\n");
    let output = run("sdk-unrelated", &unrelated);
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{said}");
    assert!(said.contains("HGRAPH_SOURCE_TREE"), "{said}");
    assert!(!said.contains(" ran"), "{said}");
}

/// A checkout whose tag names another commit than the lock is refused.
#[cfg(unix)]
#[test]
fn a_checkout_of_the_tag_at_another_commit_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let (tag, locked) = (tag(), locked());
    let checkout = root.path().join("checkout");
    std::fs::create_dir_all(&checkout).unwrap();
    std::fs::write(
        checkout.join("CMakeLists.txt"),
        "option(HGRAPH_WITH_ARROW \"Arrow\" OFF)\n",
    )
    .unwrap();
    git_in(&checkout, &["init", "--quiet"]);
    git_in(&checkout, &["add", "--all"]);
    git_in(&checkout, &["commit", "--quiet", "-m", "other"]);
    git_in(&checkout, &["tag", &tag]);
    let output = provision(
        &workspace().join("scripts"),
        &tag,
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
