//! Publication provenance (#3975) and the shell helper `check_archive_checksums`, which
//! `scripts/check-debug-release.sh` checks the two archives with before it
//! unpacks either (hgl-compiler#1819). The function is taken from that script
//! as written, so the test runs the code the release check runs.

// The helper runs under Bash and a digest tool, which Windows need not provide
// (#1914), so the whole file is Unix-only, as hgraph_commit.rs is.
#![cfg(unix)]

use std::path::Path;
use std::process::{Command, Output};

#[path = "support/branches.rs"]
mod branches;
#[path = "../../hgl_driver/tests/support/executable.rs"]
mod executable;
#[path = "support/repository.rs"]
mod repository;
#[path = "support/shell.rs"]
mod shell;

use shell::{shell, workspace};

/// The check script's text.
fn script() -> String {
    std::fs::read_to_string(workspace().join("scripts/check-debug-release.sh")).unwrap()
}

/// Whether `tool` runs: `shasum` and `sha256sum` are each on some systems
/// only.
fn runs(tool: &str) -> bool {
    Command::new(tool)
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

/// The digest tools a release is checked with, as the `checksum` array of
/// `scripts/check-debug-release.sh` names them, of those this system has.
fn checksum_tools() -> Vec<&'static str> {
    let tools: Vec<_> = [("sha256sum", "sha256sum"), ("shasum", "shasum -a 256")]
        .into_iter()
        .filter(|(tool, _)| runs(tool))
        .map(|(_, array)| array)
        .collect();
    assert!(!tools.is_empty(), "neither sha256sum nor shasum runs");
    tools
}

/// `check_archive_checksums DIRECTORY ARCHIVE...` with `checksum=(TOOL)`,
/// the function as the check script defines it, sourced from its own file.
fn check(tool: &str, directory: &Path, archives: &[&str]) -> Output {
    let text = script();
    let start = text
        .find("check_archive_checksums() {")
        .expect("the check script defines check_archive_checksums");
    let end = start + text[start..].find("\n}\n").expect("the function ends") + "\n}\n".len();
    let helper_dir = tempfile::tempdir().unwrap();
    let helper = helper_dir.path().join("check-archive-checksums.sh");
    std::fs::write(&helper, &text[start..end]).unwrap();
    shell()
        .arg("-c")
        .arg(format!(
            r#"set -euo pipefail; source "$1"; shift; checksum=({tool}); check_archive_checksums "$@""#
        ))
        .arg("bash")
        .arg(&helper)
        .arg(directory)
        .args(archives)
        .output()
        .expect("bash runs")
}

/// The SHA-256 digest of `bytes`, as `tool` gives it.
fn digest(tool: &str, bytes: &[u8]) -> String {
    use std::io::Write as _;
    let mut words = tool.split(' ');
    let mut child = Command::new(words.next().unwrap())
        .args(words)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("the digest tool runs");
    child.stdin.take().unwrap().write_all(bytes).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout).unwrap()[..64].to_string()
}

/// #4138: what `scripts/pack/keep-runtime` packs is the one library that the
/// packed `hgl` kept, and nothing of an earlier build.
#[test]
fn keep_runtime_packs_the_one_library_that_hgl_kept() {
    use std::os::unix::fs::PermissionsExt as _;

    let root = tempfile::tempdir().unwrap();
    let at = |path: &str| root.path().join(path);
    for directory in ["tree/target/debug", "build/kept-runtime/libraries/stale"] {
        std::fs::create_dir_all(at(directory)).unwrap();
    }
    // Stands in for hgl.
    let hgl = r#"#!/bin/sh
set -eu
test "$1" = build
for source do :; done
test -f "$source"
if [ -n "$KEEPS_NOTHING" ]; then exit 0; fi
mkdir -p "$HGL_NATIVE_LIBRARIES/key/runtime/lib"
printf '%s' "$HGL_HGRAPH_SDK" > "$HGL_NATIVE_LIBRARIES/key/digest"
"#;
    let program = at("tree/target/debug/hgl");
    executable::publish_executable(
        &program,
        hgl.as_bytes(),
        std::fs::Permissions::from_mode(0o755),
    );
    let tar = |arguments: &[&str]| {
        let status = Command::new("tar")
            .current_dir(root.path())
            .args(arguments)
            .status()
            .unwrap();
        assert!(status.success(), "{arguments:?}");
    };
    tar(&["-czf", "build/test-programs.tar.gz", "tree"]);
    let run = |keeps_nothing: &str| {
        shell()
            .arg(workspace().join("scripts/pack/keep-runtime"))
            .current_dir(root.path())
            .env("HGL_AI_BUILD_DIR", at("build"))
            .env("HGL_AI_HGRAPH_TAG", "test")
            .env("HGL_SDK_HGRAPH_SDKS", "sdks")
            .env("HGL_SDK_HGRAPH_DEPS", "deps")
            .env("KEEPS_NOTHING", keeps_nothing)
            .output()
            .unwrap()
    };
    let output = run("");
    assert!(output.status.success(), "{output:?}");
    tar(&["-xf", "build/kept-runtime.tar"]);
    let digest = std::fs::read_to_string(at("libraries/key/digest")).unwrap();
    assert_eq!(digest, "sdks/hgraph-sdk-test");
    assert_eq!(std::fs::read_dir(at("libraries")).unwrap().count(), 1);

    assert!(!run("yes").status.success());
    assert!(!at("build/kept-runtime.tar").exists());
}

/// #5593: the packed test program of hgl_rust_driver runs as `cargo test` would
/// run it, its result is the script's, and a pack without it fails. #5596: one
/// of its tests makes the engine crates that are packed for the others.
#[test]
fn the_packed_rust_driver_tests_run_as_cargo_runs_them() {
    use std::os::unix::fs::PermissionsExt as _;

    let root = tempfile::tempdir().unwrap();
    // `pwd` in the script gives the path without symbolic links.
    let root = root.path().canonicalize().unwrap();
    let at = |path: &str| root.join(path);
    for directory in [
        "build",
        "crates/hgl_rust_driver",
        "tools",
        "toolchain/bin",
        "tree/target/debug/tests",
    ] {
        std::fs::create_dir_all(at(directory)).unwrap();
    }
    let program = |path: &str, text: &str| {
        executable::publish_executable(
            &at(path),
            format!("#!/bin/sh\nset -eu\n{text}\n").as_bytes(),
            std::fs::Permissions::from_mode(0o755),
        );
    };
    program("tools/rustc", r#"echo "$ROOT/toolchain""#);
    program("tools/cargo", r#"echo "$*" > "$ROOT/fetched""#);
    program("toolchain/bin/cargo", "echo pinned");
    let packed = "tree/target/debug/tests/hgl_rust_driver-lib-hgl_rust_driver";
    program(
        packed,
        r#"if [ "$1" = --list ]; then
  if [ "${3:-}" = --skip ]; then
    echo "$LISTED" | sed "/^$4: test\$/d"
  else
    echo "$LISTED"
  fi
  exit 0
fi
if [ "${2:-}" = --exact ]; then
  mkdir -p "$HGL_KEPT_ENGINE"
  echo "$3" > "$HGL_KEPT_ENGINE/made_by"
  exit "$RESULT"
fi
cat "$HGL_KEPT_ENGINE/made_by"
echo "$* $CARGO_BUILD_JOBS $RUST_TEST_THREADS $(cargo)"
pwd
echo "$CARGO_MANIFEST_DIR"
exit "$RESULT""#,
    );
    let pack = |member: &str| {
        let status = Command::new("tar")
            .current_dir(&root)
            .args(["-czf", "build/test-programs.tar.gz", member])
            .status()
            .unwrap();
        assert!(status.success());
    };
    let path = std::env::var("PATH").unwrap();
    let run_in = |build: &Path, arguments: &[&str], listed: &str, result: &str| {
        shell()
            .arg(workspace().join("scripts/pack/run-rust-driver-tests"))
            .args(arguments)
            .current_dir(&root)
            .env("HGL_AI_BUILD_DIR", build)
            .env("CARGO_BUILD_JOBS", "6")
            .env("CARGO_TARGET_DIR", "out")
            .env("PATH", format!("{}:{path}", at("tools").display()))
            .env("ROOT", &root)
            .env("LISTED", listed)
            .env("RESULT", result)
            .output()
            .unwrap()
    };
    let run_with = |arguments: &[&str], listed: &str, result: &str| {
        run_in(&at("build"), arguments, listed, result)
    };
    let run = |listed: &str, result: &str| run_with(&[], listed, result);
    let packing = "tests::shared_runtime::kept_engine_crates_are_fresh_to_cargo";
    let listed = format!("one: test\n{packing}: test\ntwo: test\n\n3 tests, 0 benchmarks");
    let listed = listed.as_str();
    pack("tree");

    // No archive is made without the test, or where it fails.
    let engine = ["pack-engine"];
    for (listed, result) in [("0 tests, 0 benchmarks", "0"), (listed, "101")] {
        assert!(!run_with(&engine, listed, result).status.success());
        assert!(!at("build/kept-engine.tar").exists());
    }
    // The tests have nothing to take then.
    assert!(!run(listed, "0").status.success());

    let folder = at("crates/hgl_rust_driver").display().to_string();
    // #5713: a relative build directory is one of the workspace, not of the crate.
    for build in [at("build"), "build".into()] {
        let output = run_in(&build, &engine, listed, "0");
        assert!(output.status.success(), "{output:?}");
        // It stays in Cargo's directory for a later build.
        assert!(at("out/kept-engine/made_by").exists());

        let output = run_in(&build, &[], listed, "0");
        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!(
                "run-rust-driver-tests: 2 tests\n\
                 {packing}\n\
                 --ignored --skip {packing} 1 6 pinned\n{folder}\n{folder}\n"
            )
        );
        assert!(!at("build/rust-driver-tests").exists());
        // The next directory makes an archive of its own.
        std::fs::remove_dir_all(at("out")).unwrap();
        std::fs::rename(at("build/kept-engine.tar"), at("kept-engine.tar")).unwrap();
    }
    std::fs::rename(at("kept-engine.tar"), at("build/kept-engine.tar")).unwrap();
    let fetched = std::fs::read_to_string(at("fetched")).unwrap();
    assert_eq!(fetched, "fetch --locked\n");

    // A program without such a test would pass, and so would one that has only
    // the test of the packing step (#5874).
    let only_packing = format!("{packing}: test\n\n1 test, 0 benchmarks");
    for listed in ["0 tests, 0 benchmarks", only_packing.as_str()] {
        let output = run(listed, "0");
        assert_eq!(output.status.code(), Some(1));
        let errors = String::from_utf8(output.stderr).unwrap();
        assert!(errors.contains("lists no ignored test"), "{errors}");
    }

    // The program of the run that failed is still there, and is not taken again.
    assert_eq!(run(listed, "101").status.code(), Some(101));
    assert!(at("build/rust-driver-tests").join(packed).exists());
    pack("tools");
    assert!(!run(listed, "0").status.success());
}

/// #5317: a pull request builds the C++ test files that it adds or edits, and
/// every one where there is no base or it only removes some.
#[test]
fn changed_runtime_tests_are_those_added_or_edited() {
    let root = repository::repository().unwrap();
    let root = root.path();
    let tests = root.join("runtime/hgraph/tests");
    std::fs::create_dir_all(&tests).unwrap();
    let write = |name: &str, text: &str| std::fs::write(tests.join(name), text).unwrap();
    let commit = |branch: &str| branches::commit(root, branch);
    let listed = |base: Option<&str>| {
        let script = workspace().join("scripts/pack/changed-runtime-tests");
        branches::output(shell().arg(script), root, base)
    };
    for name in ["edited_tests.cpp", "kept_tests.cpp", "removed_tests.cpp"] {
        write(name, name);
    }
    commit("base");
    write("edited_tests.cpp", "edited");
    write("new_tests.cpp", "new");
    write("helper.h", "no test file");
    std::fs::write(root.join("other_tests.cpp"), "elsewhere").unwrap();
    commit("edits");
    std::fs::remove_file(tests.join("removed_tests.cpp")).unwrap();
    commit("removes");

    assert_eq!(listed(Some("base")), "edited_tests.cpp;new_tests.cpp\n");
    for base in [None, Some("none"), Some("unknown"), Some("edits")] {
        assert_eq!(listed(base), "", "{base:?}");
    }
}

/// #5510: the comparison of the C++ before and after a change names what
/// differs, and never fails the step, also where it cannot compare.
#[test]
fn compare_emit_with_base_informs_and_never_fails() {
    let root = repository::repository().unwrap();
    let root = root.path();
    let other = tempfile::tempdir().unwrap();
    // Each commit has a stand-in for the `hgl` that it builds to, and one for
    // Cargo names the file as built.
    let commit = |branch: &str, hgl: &str| {
        branches::program(&root.join("hgl"), hgl);
        branches::commit(root, branch);
    };
    branches::program(
        &other.path().join("bin/cargo"),
        r#"if grep -q 'does not build' hgl; then echo 'error: no' >&2; exit 101; fi
printf '{"executable":null}\n{"reason":"x","executable":"%s/hgl","fresh":true}\n' "$PWD"
"#,
    );
    for path in [
        "spec/hgl_core/tests/one.hgl",
        "spec/hgl_core/hgl/core.hgl",
        "crates/a/fixtures/two.hgl",
        "examples/three/main.hgl",
    ] {
        branches::write(root, path, "module m\n");
    }
    branches::stage(root, "scripts/compare-emit.sh");
    // `hgl emit --out DIRECTORY PROGRAM`. The directory of one program stays empty.
    let emits = r#"mkdir -p "$3"
case $4 in */three) ;; *) seq 1 30 > "$3/main.cpp" ;; esac
echo "wrote 1 file for m to $3"
"#;
    let changed = r#"case $4 in
  *two.hgl) seq 101 130 > "$3/main.cpp" ;;
  *one.hgl) exit 1 ;;
  */three) rmdir "$3" ;;
esac
"#;
    commit("broken", "does not build\n");
    commit("base", emits);
    commit("same", &format!("# Another text.\n{emits}"));
    let run = |base: Option<&str>, seconds: &str| {
        let mut command = shell();
        branches::programs_first(&mut command, &other.path().join("bin"));
        command
            .arg(workspace().join("scripts/compare-emit-with-base.sh"))
            .env("HGL_AI_BUILD_DIR", other.path().join("build"))
            .env("HGL_COMPARE_SECONDS", seconds)
            .env("HGL_EMIT_JOBS", "2");
        branches::output(&mut command, root, base)
    };
    let said = run(Some("base"), "60");
    assert!(said.contains("pr-compare-emit: no difference\n"), "{said}");
    assert!(said.contains("programs compared: 4 "), "{said}");
    for (base, why) in [
        (None, "the build has no base"),
        (Some("none"), "the build has no base"),
        (Some("unknown"), "no merge base with unknown"),
        (Some("broken"), "hgl of the base"),
    ] {
        let said = run(base, "60");
        let why = format!("pr-compare-emit: not compared: {why}");
        assert!(said.contains(&why), "{base:?}: {said}");
        assert!(!said.contains("no difference"), "{base:?}: {said}");
    }

    commit("changed", &format!("{emits}{changed}"));
    let said = run(Some("base"), "60");
    let names = "the C++ or the output of 3 of 4 programs differs ('/' in a name is written '_'):\n  \
                 crates_a_fixtures_two.hgl\n  dir_examples_three\n  spec_hgl_core_tests_one.hgl\n";
    assert!(said.contains(names), "{said}");
    let missing = "--- dir_examples_three\nonly the base has an output directory\n";
    assert!(said.contains(missing), "{said}");
    let (_, shown) = said.split_once("--- crates_a_fixtures_two.hgl\n").unwrap();
    let (shown, rest) = shown.split_once("... ").unwrap();
    assert_eq!(shown.lines().count(), 12, "{said}");
    assert!(shown.contains("\n< 1\n"), "{said}");
    assert!(rest.contains("more lines\n"), "{said}");
    assert!(said.contains("> exit 1\n"), "{said}");

    commit("slow", "sleep 60\n");
    let said = run(Some("base"), "2");
    assert!(said.contains("not compared: stopped"), "{said}");

    commit("unbuilt", "does not build\n");
    let said = run(Some("base"), "60");
    assert!(
        said.contains("not compared: hgl of the change was not built"),
        "{said}"
    );
}

/// #5510: `pr-rust-cases` runs the cases that its change selects. libtest passes a filter that
/// fits no test, so a module that lost its last ignored test has every case run.
#[test]
fn a_selection_without_a_test_runs_every_rust_case() {
    let root = repository::repository().unwrap();
    let root = root.path();
    let other = tempfile::tempdir().unwrap();
    branches::program(
        &other.path().join("bin/cargo"),
        r#"all="$*"
case $all in
  *--list) printf 'tests::packs::two: test\ntests::generated::maps::one: test\n' ;;
  *--ignored*) echo "ran:${all##*--ignored}" ;;
esac
"#,
    );
    branches::stage(root, "scripts/rust-cases-of-change");
    branches::commit(root, "base");

    let recipe = std::fs::read_to_string(workspace().join("recipe.toml")).unwrap();
    let recipe: toml::Table = recipe.parse().unwrap();
    let mut steps = recipe["step"].as_array().unwrap().iter();
    let step = steps
        .find(|step| step["name"].as_str() == Some("pr-rust-cases"))
        .unwrap();
    let run = |base: Option<&str>| {
        let mut command = Command::new("/bin/sh");
        branches::programs_first(&mut command, &other.path().join("bin"));
        command
            .args(["-c", step["run"].as_str().unwrap()])
            .env("HGL_AI_BUILD_DIR", other.path());
        branches::output(&mut command, root, base)
    };
    let module = |name: &str| format!("crates/hgl_rust_driver/src/tests/generated/{name}.rs");
    branches::write(root, &module("maps"), "");
    branches::commit(root, "maps");
    let said = run(Some("base"));
    assert!(said.contains("\ntests::packs::two: test\n"), "{said}");
    assert!(
        said.ends_with("\nran: tests::generated::maps::\n"),
        "{said}"
    );
    assert_eq!(run(None), "ran:\n");

    // One filter that fits no test is enough, also beside one that fits.
    branches::write(root, &module("hooks"), "");
    branches::commit(root, "hooks");
    for base in ["base", "maps"] {
        let said = run(Some(base));
        let why = "Every case runs: no ignored test is in tests::generated::hooks::\n";
        assert_eq!(said, format!("{why}ran:\n"), "{base}");
    }
}

/// #5426: the archive of a landing group holds one CTest entry and no test
/// program. Its build needs no SDK, which that of a single change does.
#[test]
fn a_landing_group_packs_no_runtime_test() {
    let root = repository::repository().unwrap();
    let root = root.path();
    let build = root.join("build");
    let run = |subject: &str| {
        repository::git(root, &["commit", "-q", "--allow-empty", "-m", subject]);
        shell()
            .arg(workspace().join("scripts/pack/build-changed-runtime"))
            .arg("cpp-changed")
            .current_dir(root)
            .env("HGL_AI_BUILD_DIR", &build)
            .env_remove("HGL_SDK_HGRAPH_SDKS")
            .output()
            .unwrap()
    };
    let output = run("Runtime: a change");
    assert!(!output.status.success(), "{output:?}");
    assert!(!build.exists());

    // What an interrupted build of a single change left is not packed.
    let left = build.join("cpp-changed.pack/runtime");
    std::fs::create_dir_all(&left).unwrap();
    std::fs::write(left.join("hglrt_tests"), "left").unwrap();
    let output = run("Batch: merge #1");
    assert!(output.status.success(), "{output:?}");
    let listed = Command::new("tar")
        .arg("-tzf")
        .arg(build.join("cpp-changed.tar.gz"))
        .output()
        .unwrap();
    assert!(listed.status.success(), "{listed:?}");
    let listed = String::from_utf8(listed.stdout).unwrap();
    assert_eq!(listed, "runtime/\nruntime/CTestTestfile.cmake\n");
}

/// #4676: `with-sdk` puts the packed linker first on the `PATH`, and adds
/// none where the pack has none, as on macOS. The log of a Linux step names
/// the linker of the host and the version of the packed one. A pack whose
/// linker is missing or does not run fails, though the host has one.
#[test]
fn with_sdk_gives_the_packed_linker_where_there_is_one() {
    use std::os::unix::fs::PermissionsExt as _;

    let root = tempfile::tempdir().unwrap();
    // The script resolves its own directory.
    let pack = root.path().canonicalize().unwrap();
    let script = pack.join("with-sdk");
    std::fs::copy(workspace().join("scripts/pack/with-sdk"), &script).unwrap();
    let program = |path: &Path, prints: &str| {
        executable::publish_executable(
            path,
            format!("#!/bin/sh\necho {prints}\n").as_bytes(),
            std::fs::Permissions::from_mode(0o755),
        );
    };
    // The PATH that the command gets, and the log.
    let host = pack.join("host");
    let start = || {
        shell()
            .arg(&script)
            .args(["/bin/sh", "-c", r#"printf "%s" "$PATH""#])
            .env("HGL_SDK_HGRAPH_DEPS", "/deps")
            .env("PATH", format!("{}:/usr/bin:/bin", host.display()))
            .output()
            .unwrap()
    };
    let run = || {
        let output = start();
        assert!(output.status.success(), "{output:?}");
        let text = |bytes| String::from_utf8(bytes).unwrap();
        (text(output.stdout), text(output.stderr))
    };
    program(&host.join("uname"), "Darwin");
    let (path, log) = run();
    assert!(path.starts_with("/deps/bin:"));
    assert_eq!(log, "");

    program(&host.join("uname"), "Linux");
    program(&host.join("ld.lld"), "LLD 1");
    let packed = pack.join("lld/bin/gcc-ld");
    program(&packed.join("ld.lld"), "LLD 2");
    let (path, log) = run();
    assert!(path.starts_with(&format!("{}:/deps/bin:", packed.display())));
    let expected = format!(
        "with-sdk: ld.lld of the host: {}\nwith-sdk: ld.lld of the pack: LLD 2\n",
        host.join("ld.lld").display()
    );
    assert_eq!(log, expected);

    let linker = packed.join("ld.lld");
    let fails = || {
        let output = start();
        assert!(!output.status.success(), "{output:?}");
        assert!(output.stdout.is_empty(), "the command ran: {output:?}");
        let log = String::from_utf8(output.stderr).unwrap();
        assert!(!log.contains("ld.lld of the pack"), "{log}");
    };
    std::fs::set_permissions(&linker, std::fs::Permissions::from_mode(0o644)).unwrap();
    fails();
    std::fs::remove_file(&linker).unwrap();
    fails();
}

const RELEASE: &str = "hgl-9.9.9-linux-x86_64.tar.gz";
const DEBUG: &str = "hgl-debug-9.9.9-linux-x86_64.tar.gz";

#[test]
fn provenance_names_the_tag_and_build_commits_and_binds_all_four_archives() {
    // The publish job runs on Ubuntu and uses sha256sum.
    if !runs("sha256sum") {
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let archives = [
        "hgl-9.9.9-macos-arm64.tar.gz",
        RELEASE,
        "hgl-debug-9.9.9-macos-arm64.tar.gz",
        DEBUG,
    ];
    for archive in archives {
        std::fs::write(directory.path().join(archive), archive).unwrap();
    }
    let tag = "a".repeat(40);
    let merge = "b".repeat(40);
    let manifest = |build: &str| {
        shell()
            .current_dir(directory.path())
            .arg(workspace().join("scripts/release-provenance.sh"))
            .args([&tag, build])
            .args(archives)
            .output()
            .unwrap()
    };
    for build in [&tag, &merge] {
        let output = manifest(build);
        assert!(output.status.success(), "{output:?}");
        let mut expected = format!("# tag-commit={tag}\n# build-commit={build}\n");
        for archive in archives {
            let sum = digest("sha256sum", archive.as_bytes());
            expected.push_str(&format!("{sum}  {archive}\n"));
        }
        assert_eq!(output.stdout, expected.as_bytes());
    }
    assert!(!manifest("").status.success());
    std::fs::remove_file(directory.path().join(DEBUG)).unwrap();
    assert!(!manifest(&merge).status.success());
}

/// A release's two archives, each with the checksum file packaging writes
/// for it.
fn release_pair(directory: &Path, tool: &str) {
    for (archive, bytes) in [(RELEASE, &b"release"[..]), (DEBUG, &b"debug"[..])] {
        std::fs::write(directory.join(archive), bytes).unwrap();
        std::fs::write(
            directory.join(format!("{archive}.sha256")),
            format!("{}  {archive}\n", digest(tool, bytes)),
        )
        .unwrap();
    }
}

/// Matching pairs pass, an archive whose bytes are not its checksum file's
/// is refused, and so is each archive whose checksum file names the other,
/// in both directions, though every digest in it is right (hgl-compiler#1819).
#[test]
fn each_archive_is_checked_against_its_own_checksum_file() {
    for tool in checksum_tools() {
        let directory = tempfile::tempdir().unwrap();
        let directory = directory.path();
        release_pair(directory, tool);
        let output = check(tool, directory, &[RELEASE, DEBUG]);
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{tool}: {output:?}");
        assert_eq!(said, format!("{RELEASE}: OK\n{DEBUG}: OK\n"), "{tool}");
        // The binary-mode form names the archive too.
        let release_sum = directory.join(format!("{RELEASE}.sha256"));
        let entry = std::fs::read_to_string(&release_sum).unwrap();
        std::fs::write(&release_sum, entry.replace("  ", " *")).unwrap();
        let output = check(tool, directory, &[RELEASE, DEBUG]);
        assert!(output.status.success(), "{tool} binary mode: {output:?}");
        release_pair(directory, tool);

        let refused = |what: &str, because: &str| {
            let output = check(tool, directory, &[RELEASE, DEBUG]);
            let said = String::from_utf8_lossy(&output.stderr);
            assert!(!output.status.success(), "{tool} {what}: {output:?}");
            assert!(said.contains(because), "{tool} {what}: {said}");
        };
        for (archive, other) in [(RELEASE, DEBUG), (DEBUG, RELEASE)] {
            let sidecar = directory.join(format!("{archive}.sha256"));
            let other_sidecar = directory.join(format!("{other}.sha256"));
            // A wrong digest.
            std::fs::write(directory.join(archive), "changed").unwrap();
            refused(&format!("{archive} changed"), "'s digest is");
            release_pair(directory, tool);
            // The checksum file a copy of the other's.
            std::fs::copy(&other_sidecar, &sidecar).unwrap();
            refused(
                &format!("{archive} with {other}'s checksum file"),
                &format!("{archive}.sha256 names {other}, not {archive}"),
            );
            // The checksum file holding both entries.
            let both = format!(
                "{}{}",
                std::fs::read_to_string(&other_sidecar).unwrap(),
                std::fs::read_to_string(&other_sidecar)
                    .unwrap()
                    .replace(other, archive)
            );
            std::fs::write(&sidecar, both).unwrap();
            refused(
                &format!("{archive} with two entries"),
                "does not hold one entry",
            );
            // No checksum file at all.
            std::fs::remove_file(&sidecar).unwrap();
            refused(&format!("{archive} without one"), "has no checksum file");
            release_pair(directory, tool);
        }
    }
}

/// `scripts/check-debug-release.sh` checks both archives with the function,
/// and no longer with `-c`, which follows the name inside a checksum file,
/// before it unpacks either.
#[test]
fn the_debug_release_check_binds_checksums_before_unpacking() {
    let script = script();
    assert!(script.contains("check_archive_checksums() {"));
    assert!(!script.contains("}\" -c "), "a checksum -c is back");
    let checked = script
        .find(r#"check_archive_checksums "$archives" "$name.tar.gz" "$debug_name.tar.gz""#)
        .expect("both archives are checked");
    let unpacked = script.find("tar -x").expect("the archives are unpacked");
    assert!(checked < unpacked);
}

// #5103. The operator supplies the pin while its reference script still exists.
#[test]
#[ignore = "set RULE_HEAD_ROOT to the pinned checkout with Python 3 available"]
fn rule_heads_match_python_on_pin_and_hidden_fault() {
    let root = std::path::PathBuf::from(std::env::var_os("RULE_HEAD_ROOT").unwrap());
    let seed = tempfile::tempdir().unwrap();
    let bad = seed.path().join("hidden.md");
    std::fs::write(&bad, "~~~md\n- **BAD-1. Title.** Hidden.\n~~~\n").unwrap();
    for (extra, expected) in [(None, 0), (Some(&bad), 1)] {
        let mut reference = Command::new("python3");
        reference
            .arg("-B")
            .arg(root.join("scripts/check_rule_heads.py"));
        let mut tool = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl_build_tool"));
        tool.args(["check-rule-heads", "--nested-dir", "spec"]);
        let run = |command: &mut Command| {
            let output = command.arg(root.join("spec")).args(extra).output().unwrap();
            assert_eq!(output.status.code(), Some(expected), "{output:?}");
            String::from_utf8(output.stdout).unwrap()
        };
        assert_eq!(
            run(&mut tool),
            run(&mut reference).replace("check_rule_heads:", "check-rule-heads:")
        );
    }
}

// #5103. Reuse the actual language checkout so both readers verify its HEAD.
#[test]
#[ignore = "set CONFORMANCE_ROOT to the pinned checkout with Python 3 and Git available"]
fn conformance_matches_python_on_pin_and_unknown_rule() {
    use hgl_test_paths::copy::{Entry, copy_tree};
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    let pin = PathBuf::from(std::env::var_os("CONFORMANCE_ROOT").unwrap())
        .canonicalize()
        .unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    symlink(pin.join("spec"), root.join("spec")).unwrap();
    copy_tree(
        &pin.join("tests"),
        &root.join("tests"),
        &mut |from, to, entry| {
            match entry {
                Entry::Directory => fs::create_dir(to)?,
                Entry::File => {
                    fs::copy(from, to)?;
                }
                Entry::Finished(_) => {}
                _ => panic!("unexpected fixture {}", from.display()),
            }
            Ok(())
        },
    )
    .unwrap();
    let tool = || {
        let mut command = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl_build_tool"));
        command.arg("check-conformance").arg(root).arg(
            hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("tests/fixtures/conformance.toml"),
        );
        command
    };
    let reference = || {
        let mut command = Command::new("python3");
        command
            .arg("-B")
            .arg(pin.join("scripts/check_conformance.py"))
            .arg("--repo-root")
            .arg(root);
        command
    };
    let map = root.join("derived.json");
    let read = |mut command: Command| {
        let output = command.arg("--map").arg(&map).output().unwrap();
        assert!(output.status.success(), "{output:?}");
        let mut value: serde_json::Value =
            serde_json::from_slice(&fs::read(&map).unwrap()).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .remove("generated_by")
            .unwrap();
        value
    };
    assert_eq!(read(reference()), read(tool()));
    assert!(
        tool()
            .arg("--check-map")
            .arg(&map)
            .status()
            .unwrap()
            .success()
    );
    fs::write(&map, "{}").unwrap();
    assert_eq!(
        tool().arg("--check-map").arg(&map).status().unwrap().code(),
        Some(1)
    );
    fs::remove_file(&map).unwrap();
    fs::write(root.join("tests/conformance/runtime/seed.hgl"),
        "module conformance.runtime part seed\n/**\nRules:\n    UNLISTED-999\nStatus:\n    agreed\n*/\ntest seed { assert true }\n").unwrap();
    for mut command in [reference(), tool()] {
        let output = command.arg("--map").arg(&map).output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("UNLISTED-999"),
            "{output:?}"
        );
        assert!(!map.exists());
    }
}

// #5167. Keep the pinned pages unchanged and add one invalid accepted module.
#[test]
#[ignore = "set CONFORMANCE_ROOT and HGL_BIN with Python 3 available"]
fn accepted_matches_python_on_pin_and_rejected_module() {
    use std::{fs, path::PathBuf};

    let pin = PathBuf::from(std::env::var_os("CONFORMANCE_ROOT").unwrap());
    let hgl = std::env::var_os("HGL_BIN").unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let pages = tmp.path().join("spec");
    fs::create_dir(&pages).unwrap();
    for entry in fs::read_dir(pin.join("spec")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|s| s == "md") {
            fs::copy(&path, pages.join(path.file_name().unwrap())).unwrap();
        }
    }
    let manifest = pin.join("scripts/spec_accepted_fragments.json");
    for fault in [false, true] {
        if fault {
            fs::write(pages.join("seed.md"), "```hgl\nmodule seed\nlet =\n```\n").unwrap();
        }
        let mut reference = Command::new("python3");
        reference
            .arg("-B")
            .arg(pin.join("scripts/check_spec_accepted.py"))
            .arg("--repo-root")
            .arg(tmp.path())
            .arg("--manifest")
            .arg(&manifest);
        let mut tool = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl_build_tool"));
        tool.arg("check-spec-accepted").arg(&pages).arg(&manifest);
        let run = |mut cmd: Command| {
            let output = cmd
                .arg("--hgl")
                .arg(&hgl)
                .arg("--core-dir")
                .arg(pin.join("hgl"))
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(i32::from(fault)), "{output:?}");
            if fault {
                assert!(
                    String::from_utf8_lossy(&output.stderr).contains("seed.md:3:"),
                    "{output:?}"
                );
            }
            output.stdout
        };
        assert_eq!(run(reference), run(tool));
    }
}

// #5167. A successful exit and the host's pass record are both required.
#[test]
fn native_output_checks_stream_bytes_and_case_result() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    let keep = tempfile::tempdir().unwrap();
    let program = r#"#!/bin/sh
test "$2" = m.part::x || exit 2
printf 'start 0\n%s 0\n' "$RESULT" > "$1"
printf '%b' "$OUT"
printf '%b' "$ERR" >&2
exit "$STATUS"
"#;
    executable::publish_executable(
        &keep.path().join("bin/test-m-part"),
        program.as_bytes(),
        fs::Permissions::from_mode(0o755),
    );
    let file = keep.path().join("lines.json");
    fs::write(
        &file,
        r#"{"m.part::x":{"stdout":["a",["b","c"]],"stderr":[]}}"#,
    )
    .unwrap();
    for (out, err, result, status, code) in [
        ("a\nb\nc\n", "", "passed", "0", 0),
        ("a\nc\nb\n", "", "passed", "0", 0),
        ("b\na\nc\n", "", "passed", "0", 1),
        ("a\nb\nc", "", "passed", "0", 1),
        ("a\nb\nc\n", "\n", "passed", "0", 1),
        ("a\nb\nc\n", "", "failed", "0", 1),
        ("a\nb\nc\n", "", "passed", "1", 1),
    ] {
        let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl_build_tool"))
            .arg("check-run-output")
            .arg(&file)
            .args(["--no-build", "--keep"])
            .arg(keep.path())
            .env("OUT", out)
            .env("ERR", err)
            .env("RESULT", result)
            .env("STATUS", status)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(code), "{output:?}");
    }
}

// #5167. Build independently, then replay both kept builds with one extra expected line.
#[test]
#[ignore = "set CONFORMANCE_ROOT and HGL_BIN with Python 3 and the hgraph SDK available"]
fn run_output_matches_python_on_pin_and_wrong_line() {
    use std::{fs, path::PathBuf};

    let pin = PathBuf::from(std::env::var_os("CONFORMANCE_ROOT").unwrap());
    let hgl = PathBuf::from(std::env::var_os("HGL_BIN").unwrap())
        .canonicalize()
        .unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let original = pin.join("tests/core_conformance/run_output.json");
    let fault = tmp.path().join("wrong.json");
    let mut cases: serde_json::Value =
        serde_json::from_slice(&fs::read(&original).unwrap()).unwrap();
    let (name, case) = cases.as_object_mut().unwrap().iter_mut().next().unwrap();
    let failed = format!("FAILED   {name}");
    case["stdout"].as_array_mut().unwrap().push("extra".into());
    fs::write(&fault, serde_json::to_vec(&cases).unwrap()).unwrap();
    for (file, code) in [(original.canonicalize().unwrap(), 0), (fault, 1)] {
        let mut reference = Command::new("python3");
        reference
            .args(["-B", "scripts/check_run_output.py", "--expectations"])
            .arg(&file);
        let mut tool = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl_build_tool"));
        tool.arg("check-run-output").arg(&file).args([
            "tests/core_conformance",
            "tests/conformance/runtime",
            "--core-dir",
            "hgl",
        ]);
        let run = |mut cmd: Command, keep: &str| {
            if code == 1 {
                cmd.arg("--no-build");
            }
            let output = cmd
                .current_dir(&pin)
                .arg("--hgl")
                .arg(&hgl)
                .arg("--keep")
                .arg(tmp.path().join(keep))
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(code), "{output:?}");
            let text = String::from_utf8(output.stdout).unwrap();
            if code == 1 {
                assert!(text.lines().any(|line| line == failed), "{text}");
            }
            text.lines()
                .find(|s| s.starts_with("run output cases:"))
                .unwrap()
                .to_owned()
        };
        assert_eq!(run(reference, "python"), run(tool, "rust"));
    }
}
