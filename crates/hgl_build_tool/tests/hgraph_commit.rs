//! The lock of hgraph's tag to one commit (`HGRAPH_COMMIT`) and to the
//! files of that commit (`HGRAPH_SOURCE_TREE`): the checks of
//! `scripts/hgraph-dependencies.sh` that `scripts/package-release.sh` asks of
//! a staged tree, a clone and each SDK stamp, fresh or cached, and
//! `scripts/provision-hgraph-sdk.sh` of a cached SDK, a checkout and a staged
//! tree (hgl-compiler#1775), and the SDK and dependency prefixes
//! `runtime/hgraph` takes (hgl-compiler#1804). Also the test files that it is
//! told to build (hgl-compiler#5317).

// Every test here runs Bash, which Windows need not provide (#1914). The provisioning
// tests were already Unix-only (#1817); the helpers of the other tests would be dead
// code on Windows, so the whole file is Unix-only.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[path = "../../hgl_driver/tests/support/executable.rs"]
mod executable;
#[path = "support/shell.rs"]
mod shell;

use shell::{shell, workspace};

/// The commit of an earlier hgraph release.
const OTHER_COMMIT: &str = "07ec1072b4e9cd2ba3a74f4ebf93c3c286e2d274";

/// `require_hgraph_commit EXPECTED COMMIT WHAT`, run by bash with the
/// dependencies script sourced.
fn require(expected: &str, commit: &str) -> Output {
    let script = workspace().join("scripts/hgraph-dependencies.sh");
    shell()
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
    let output = require(&locked, OTHER_COMMIT);
    assert!(!output.status.success(), "{output:?}");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(
        said.contains(OTHER_COMMIT) && said.contains(&locked),
        "{said}"
    );
    let output = require(&locked, "");
    assert!(!output.status.success(), "{output:?}");
}

#[test]
fn a_lock_that_is_not_a_commit_is_refused() {
    let output = require("0.9.36", "0.9.36");
    assert!(!output.status.success(), "{output:?}");
}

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
    shell()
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

#[test]
fn packaging_distinguishes_debug_from_release() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hgl-sdk.txt");
    let (tag, locked) = (tag(), locked());
    std::fs::write(
        &path,
        format!("tag={tag}\ncommit={locked}\narrow=off\nbuild-type=Debug"),
    )
    .unwrap();
    let accepts = |build| {
        sourced(
            "require_hgraph_stamp",
            &[path.to_str().unwrap(), &tag, &locked, build],
        )
        .status
        .success()
    };
    assert!(accepts("Debug"));
    assert!(!accepts("Release"));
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
    executable::publish_executable(
        path,
        format!("#!/bin/sh\n{body}\n").as_bytes(),
        std::fs::Permissions::from_mode(0o755),
    );
}

/// `git ARGUMENTS` in `directory`, which must succeed, as its output.
#[cfg(unix)]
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
    let mut command = shell();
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
    written(OTHER_COMMIT);
    let output = provision(&scripts, &tag, root.path(), &sdk, &[]);
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{said}");
    assert!(
        said.contains(OTHER_COMMIT) && said.contains(&locked),
        "{said}"
    );

    written(&locked);
    for (key, value) in [
        ("HGL_HGRAPH_BUILD_TYPE", "Debug"),
        ("HGL_HGRAPH_INSTALL_RPATH", "other"),
    ] {
        let output = provision(&scripts, &tag, root.path(), &sdk, &[(key, value)]);
        assert!(!output.status.success(), "{output:?}");
    }
    let output = provision(&scripts, &tag, root.path(), &sdk, &[]);
    assert!(output.status.success(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("already holds"),
        "{output:?}"
    );
}

/// The tag a pinned stand-in of this checkout pins.
#[cfg(unix)]
const FIXTURE_TAG: &str = "9.9.9";

/// A repository of hgraph's shape, a submodule left out, tagged
/// [`FIXTURE_TAG`], and a copy of this checkout's scripts beside pins of
/// that tag, its commit and its tree, as the checkout pins hgraph's: the
/// scripts, the checkout and its commit.
#[cfg(unix)]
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

/// A checkout whose `.git` is a file naming its Git directory elsewhere, a
/// linked worktree or a clone made with `--separate-git-dir`, is checked as
/// a checkout: at the tag it is built, and moved off the tag it is refused
/// before CMake runs, whatever `HGL_HGRAPH_COMMIT` claims. A Git-free
/// archive of the tag's files still needs that commit (hgl-compiler#1800).
#[cfg(unix)]
#[test]
fn a_checkout_with_a_git_file_is_checked_as_a_checkout() {
    let root = tempfile::tempdir().unwrap();
    let (scripts, checkout, commit) = pinned(root.path());
    let run = |name: &str, source: &Path, set: &[(&str, &str)]| {
        let mut set = set.to_vec();
        set.push(("HGL_HGRAPH_SOURCE", source.to_str().unwrap()));
        provision(
            &scripts,
            FIXTURE_TAG,
            root.path(),
            &root.path().join(name),
            &set,
        )
    };
    let linked = root.path().join("linked");
    git_in(
        &checkout,
        &[
            "worktree",
            "add",
            "--quiet",
            "--detach",
            linked.to_str().unwrap(),
            FIXTURE_TAG,
        ],
    );
    let separate = root.path().join("separate");
    git_in(
        root.path(),
        &[
            "clone",
            "--quiet",
            "--separate-git-dir",
            root.path().join("separate.git").to_str().unwrap(),
            checkout.to_str().unwrap(),
            separate.to_str().unwrap(),
        ],
    );
    for (name, source) in [("linked", &linked), ("separate", &separate)] {
        assert!(source.join(".git").is_file(), "{name}: .git is no file");
        // At the tag: its files are the tag's, its `.git` file not among
        // them, and it reaches the build.
        let output = run(&format!("sdk-{name}-tagged"), source, &[]);
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(said.contains("cmake ran"), "{name}: {said}");

        // HEAD moved off the tag: refused, though HGL_HGRAPH_COMMIT names
        // the locked commit, and CMake never runs.
        git_in(
            source,
            &["commit", "--quiet", "--allow-empty", "-m", "moved"],
        );
        let output = run(
            &format!("sdk-{name}-moved"),
            source,
            &[("HGL_HGRAPH_COMMIT", &commit)],
        );
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{name}: {said}");
        assert!(
            said.contains(&format!("not at the tag {FIXTURE_TAG} ({commit})")),
            "{name}: {said}"
        );
        assert!(!said.contains(" ran"), "{name}: {said}");
    }

    // A `.git` file that names no Git directory is refused, not taken for
    // an archive.
    let broken = archive(root.path(), "broken", "the tag's node\n");
    std::fs::write(broken.join(".git"), "gitdir: /nonexistent/hgl-1800\n").unwrap();
    let output = run("sdk-broken", &broken, &[("HGL_HGRAPH_COMMIT", &commit)]);
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{said}");
    assert!(said.contains("finds no repository of its own"), "{said}");
    assert!(!said.contains(" ran"), "{said}");

    // A `.git` that is a dangling link, or an incomplete directory, inside a
    // Git repository of its own parent is refused, not taken for an archive
    // or read as the parent's checkout: Git would read the parent's HEAD, which
    // is the commit the tag is checked against here.
    let outer = root.path().join("outer");
    std::fs::create_dir_all(&outer).unwrap();
    git_in(&outer, &["init", "--quiet"]);
    git_in(
        &outer,
        &["commit", "--quiet", "--allow-empty", "-m", "outer"],
    );
    for name in ["dangling", "incomplete"] {
        let inner = archive(&outer, name, "the tag's node\n");
        if name == "dangling" {
            std::os::unix::fs::symlink(root.path().join("no-such-git"), inner.join(".git"))
                .unwrap();
        } else {
            std::fs::create_dir(inner.join(".git")).unwrap();
        }
        let output = run(
            &format!("sdk-{name}"),
            &inner,
            &[("HGL_HGRAPH_COMMIT", &commit)],
        );
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{name}: {said}");
        assert!(
            said.contains("finds no repository of its own"),
            "{name}: {said}"
        );
        assert!(!said.contains(" ran"), "{name}: {said}");
    }

    // A Git-free archive of the tag's files is built with its commit given,
    // and refused without it.
    let staged = root.path().join("staged");
    std::fs::create_dir_all(&staged).unwrap();
    let archived = archive(&staged, &commit, "the tag's node\n");
    let output = run("sdk-archive", &archived, &[("HGL_HGRAPH_COMMIT", &commit)]);
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(said.contains("cmake ran"), "{said}");
    let output = run("sdk-archive-uncommitted", &archived, &[]);
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{said}");
    assert!(said.contains("has no .git"), "{said}");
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

/// Configures `runtime/hgraph` into a new build directory of `root`, with
/// the SDK and dependency prefixes given, and returns CMake's output.
fn configure_runtime(root: &Path, name: &str, sdk: &Path, deps: &Path) -> Output {
    Command::new("cmake")
        .arg("-S")
        .arg(workspace().join("runtime/hgraph"))
        .arg("-B")
        .arg(root.join(format!("build-{name}")))
        .arg("-DBUILD_TESTING=OFF")
        .arg(format!("-DHGL_HGRAPH_SDK={}", sdk.display()))
        .arg(format!("-DHGL_HGRAPH_DEPS={}", deps.display()))
        .env_remove("HGL_HGRAPH_SDK")
        .env_remove("HGL_HGRAPH_DEPS")
        .output()
        .expect("CMake runs")
}

/// CMake's messages, wrapped over lines, joined as one line of words.
fn words(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether `cmake` runs on `PATH`: the configure test needs it, and skips
/// without it.
fn cmake_runs() -> bool {
    Command::new("cmake")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

/// CMake's `if` takes a path ending in `-NOTFOUND` as false, so the runtime
/// tests its SDK and dependency prefixes as strings. A prefix of that suffix
/// that exists is not refused as unnamed: it goes on to a later check, the
/// stamp or the compiler the runtime needs (GCC 15, Apple clang 21), which
/// this test accepts whichever host runs it. A prefix not named at all, empty
/// SDK or empty dependency prefix, is still refused as unnamed
/// (hgl-compiler#1804). Without CMake on `PATH` the test returns early, and
/// says so on standard error.
#[test]
fn a_prefix_ending_in_notfound_is_checked_as_any_other() {
    if !cmake_runs() {
        eprintln!("skipped: no cmake on PATH; the runtime's prefix checks did not run");
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let sdk = root.join("sdk-NOTFOUND");
    let deps = root.join("deps-NOTFOUND");
    let plain = root.join("plain");
    for directory in [&sdk, &deps, &plain] {
        std::fs::create_dir_all(directory).unwrap();
    }
    for (name, sdk, deps) in [
        ("sdk-suffixed", &sdk, &plain),
        ("deps-suffixed", &plain, &deps),
    ] {
        let output = configure_runtime(root, name, sdk, deps);
        let said = words(&output.stderr);
        assert!(!output.status.success(), "{name}: {said}");
        assert!(!said.contains("must name"), "{name}: {said}");
        assert!(
            said.contains("holds no hgl-sdk.txt")
                || said.contains("needs GCC 15 or later")
                || said.contains("needs Apple clang 21 or later"),
            "{name}: {said}"
        );
    }

    for (name, sdk, deps) in [
        ("unnamed-sdk", Path::new(""), plain.as_path()),
        ("unnamed-deps", plain.as_path(), Path::new("")),
    ] {
        let output = configure_runtime(root, name, sdk, deps);
        let said = words(&output.stderr);
        assert!(!output.status.success(), "{name}: {said}");
        assert!(
            said.contains("must name the hgraph SDK and its dependencies"),
            "{name}: {said}"
        );
    }
}

/// The files of `tests/` that each of the two test programs of `runtime/hgraph`
/// compiles where `HGLRT_TEST_FILES` is `selected`, as `PROGRAM FILE`, or what
/// CMake said where it refused.
///
/// The project is the real one. The packages are stand-ins, and CMake is told what
/// the compiler is instead of asking one, so no host needs the SDK or GCC 15.
fn runtime_test_sources(root: &Path, name: &str, selected: &str) -> Result<Vec<String>, String> {
    let build = root.join(format!("build-{name}"));
    let output = Command::new("cmake")
        .arg("-S")
        .arg(root.join("runtime/hgraph"))
        .arg("-B")
        .arg(&build)
        .args(["-G", "Unix Makefiles"])
        .args([
            "-DCMAKE_MAKE_PROGRAM=/bin/sh",
            "-DCMAKE_CXX_COMPILER=/bin/sh",
            "-DCMAKE_CXX_COMPILER_FORCED=ON",
            "-DCMAKE_CXX_COMPILER_ID_RUN=ON",
            "-DCMAKE_CXX_COMPILER_ID=GNU",
            "-DCMAKE_CXX_COMPILER_VERSION=15.0",
            "-DCMAKE_CXX_COMPILE_FEATURES=cxx_std_23",
            "-DCMAKE_HAVE_LIBC_PTHREAD=ON",
            "-DCMAKE_EXPORT_COMPILE_COMMANDS=ON",
        ])
        .arg(format!("-DHGL_HGRAPH_SDK={}", root.join("sdk").display()))
        .arg(format!("-DHGL_HGRAPH_DEPS={}", root.join("deps").display()))
        .arg(format!("-DHGLRT_TEST_FILES={selected}"))
        .output()
        .expect("CMake runs");
    if !output.status.success() {
        return Err(words(&output.stderr));
    }
    let commands = std::fs::read(build.join("compile_commands.json")).unwrap();
    let commands: serde_json::Value = serde_json::from_slice(&commands).unwrap();
    let mut found = Vec::new();
    for command in commands.as_array().unwrap() {
        let file = command["file"].as_str().unwrap();
        let object = command["output"].as_str().unwrap();
        for program in ["hglrt_tests", "hglrt_integration_tests"] {
            if object.contains(&format!("{program}.dir/"))
                && let Some((_, file)) = file.rsplit_once("/hgraph/tests/")
            {
                found.push(format!("{program} {file}"));
            }
        }
    }
    found.sort_unstable();
    Ok(found)
}

/// #5317: CMake builds the test files that `HGLRT_TEST_FILES` names and no
/// other, each in the program that lists it, and refuses a file that neither
/// lists. Without CMake on `PATH` the test returns early, as the one above.
#[test]
fn the_runtime_builds_only_the_selected_test_files() {
    if !cmake_runs() {
        eprintln!("skipped: no cmake on PATH; the selection of test files did not run");
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    // A copy, so that the pins above the folder ask for no SDK stamp.
    let source = workspace().join("runtime/hgraph");
    for entry in walkdir::WalkDir::new(&source) {
        let entry = entry.unwrap();
        let copy = root
            .join("runtime/hgraph")
            .join(entry.path().strip_prefix(&source).unwrap());
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(copy).unwrap();
        } else {
            std::fs::copy(entry.path(), copy).unwrap();
        }
    }
    let hgraph = "
foreach(name hgraph::runtime hgraph::wiring)
    add_library(${name} SHARED IMPORTED)
    set_property(TARGET ${name} PROPERTY IMPORTED_LOCATION \"${HGL_HGRAPH_SDK}/lib/hgraph\")
endforeach()
add_library(fmt::fmt SHARED IMPORTED)
set_property(TARGET fmt::fmt PROPERTY IMPORTED_LOCATION \"${HGL_HGRAPH_DEPS}/lib/fmt\")
";
    for (path, text) in [
        ("sdk/lib/hgraph", ""),
        ("sdk/lib/cmake/hgraph/hgraphConfig.cmake", hgraph),
        ("deps/lib/fmt", ""),
        ("deps/lib/cmake/fmt/fmtConfig.cmake", ""),
        ("deps/lib/cmake/spdlog/spdlogConfig.cmake", ""),
        ("deps/lib/cmake/simdjson/simdjsonConfig.cmake", ""),
        (
            "deps/lib/cmake/doctest/doctestConfig.cmake",
            "add_library(doctest::doctest INTERFACE IMPORTED)",
        ),
        (
            "deps/lib/cmake/doctest/doctestConfigVersion.cmake",
            "set(PACKAGE_VERSION_COMPATIBLE TRUE)",
        ),
    ] {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    let selected = runtime_test_sources(root, "some", "host_tests.cpp;timing_run_tests.cpp");
    assert_eq!(
        selected.unwrap(),
        [
            "hglrt_integration_tests main.cpp",
            "hglrt_integration_tests timing_run_tests.cpp",
            "hglrt_tests host_entry.cpp",
            "hglrt_tests host_tests.cpp",
            "hglrt_tests main.cpp",
        ]
    );
    let every = runtime_test_sources(root, "every", "").unwrap();
    for file in ["hglrt_tests any_tests.cpp", "hglrt_tests host_tests.cpp"] {
        assert!(every.iter().any(|found| found == file), "{file}: {every:?}");
    }
    let refused = runtime_test_sources(root, "unknown", "host_tests.cpp;unlisted_tests.cpp");
    let said = refused.unwrap_err();
    assert!(
        said.contains("no test program of runtime/hgraph/CMakeLists.txt has unlisted_tests.cpp"),
        "{said}"
    );
}
