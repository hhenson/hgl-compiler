//! Checks build coverage and invalidation against the SDK, with a wrapper
//! that records only Ninja calls for the program's workspace.

#[path = "rebuild_inputs.rs"]
mod rebuild_inputs;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, File, FileTimes};
use std::io::{BufRead as _, BufReader, Read as _};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::Value;
use walkdir::WalkDir;

use super::executable::publish_executable;
use super::{BACKTEST, CALC, TICKS, argument, hgl_in, scratch, sdk_named, text, write};

const SOURCE: &str = "module demo.stamped\n\
    export fn pulse(const value: i64) -> i64 { yield 1s: value }\n\
    test sums { assert 2 + 3 == 5 }\n";
const APP: &str = "application demo.app\n\
    use demo.stamped::{pulse}\n\
    eval pulse(value: 51)\n";

/// A cold toolchain uses the SDK's fmt even when CPATH could shadow it.
/// The nightly and release SDK step exercises this ordinary install in isolation.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn native_build_ignores_inherited_header_search_paths() {
    if !sdk_named() {
        return;
    }
    let root = scratch("native-search-paths");
    let source = write(&root, "stamped.hgl", SOURCE);
    write(
        &root,
        "shadow/fmt/chrono.h",
        "#include <hgl_test_cpath_header_was_selected.h>\n",
    );
    let shadow = argument(&root.join("shadow"));
    let cache = argument(&root.join("native-cache"));
    let output = hgl_in(
        &["test", &source, "--target", "hgraph"],
        &[("CPATH", &shadow), ("HGL_NATIVE_CACHE", &cache)],
        // The library itself is made here, and not taken ready-made.
        &["HGL_NATIVE_LIBRARIES"],
    );
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 1 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

struct NinjaTrace {
    native: PathBuf,
    path: OsString,
    trace: PathBuf,
    workspace: PathBuf,
}

impl NinjaTrace {
    fn new(root: &Path) -> Self {
        let native = which::which("ninja").expect("the SDK uses Ninja");
        let bin = root.join("bin");
        publish_executable(
            &bin.join("ninja"),
            r#"#!/bin/sh
# Waits for a file, and gives up after a minute, so that no wrapper outlives a failed test.
held_until() {
    attempt=0
    while [ ! -f "$1" ]; do
        attempt=$((attempt + 1))
        if [ "$attempt" -gt 3000 ]; then exit 1; fi
        sleep 0.02
    done
}
if [ "$1" = -n ] && [ "$2" = -C ] && [ "$3" = "$HGL_TEST_BUILD_WORKSPACE" ]; then
    printf '%s\n' dry-run >>"$HGL_TEST_BUILD_TRACE"
fi
if [ "$1" = -C ] && [ "$2" = "$HGL_TEST_BUILD_WORKSPACE" ] && [ "$3" = -t ] && [ "$4" = compdb ]; then
    printf '%s\n' compdb >>"$HGL_TEST_BUILD_TRACE"
fi
if [ "$1" = -C ] && [ "$3" != -t ] && {
    [ "$2" = "$HGL_TEST_BUILD_WORKSPACE" ] ||
    [ "$2" = "$HGL_TEST_BUILD_WORKSPACE/.hgl-production" ] ||
    [ "$2" = "$HGL_TEST_BUILD_WORKSPACE/.hgl-tests" ]
}; then
    if [ -n "$HGL_TEST_BUILD_TERM" ]; then
        trap 'exec </dev/null; touch "$HGL_TEST_BUILD_TERM"; exit 130' TERM
    fi
    printf '%s\n' build >>"$HGL_TEST_BUILD_TRACE"
    if [ -n "$HGL_TEST_BUILD_FAIL" ]; then
        printf '%s\n' 'The test stopped Ninja before compiling.' >&2
        exit 1
    fi
    if [ -n "$HGL_TEST_BUILD_HOLD_JOB" ]; then
        "$HGL_TEST_REAL_NINJA" -C "$2" -f hold.ninja </dev/null &
        wait "$!"
        exit "$?"
    fi
    if [ -n "$HGL_TEST_BUILD_TERM" ]; then
        held_until "$HGL_TEST_BUILD_TERM.release"
    fi
    if [ -n "$HGL_TEST_BUILD_HOLD" ]; then
        held_until "$HGL_TEST_BUILD_HOLD"
        "$HGL_TEST_REAL_NINJA" "$@"
        status="$?"
        # `ended` says that hgl still waits. Where hgl has exited, Linux has stopped this
        # script with the parent-death signal, and macOS has given it another parent.
        if [ "$(uname)" = Darwin ] && [ "$(ps -o ppid= -p "$$" | tr -d ' ')" != "$PPID" ]; then
            exit 1
        fi
        printf '%s\n' ended >>"$HGL_TEST_BUILD_TRACE"
        exit "$status"
    fi
    if [ -n "$HGL_TEST_BUILD_FAIL_AFTER_LINK" ]; then
        "$HGL_TEST_REAL_NINJA" "$@" || exit "$?"
        printf '%s\n' 'The test stopped Ninja after linking.' >&2
        exit 1
    fi
fi
exec "$HGL_TEST_REAL_NINJA" "$@"
"#
            .as_bytes(),
            fs::Permissions::from_mode(0o755),
        );
        let path = std::env::join_paths(
            std::iter::once(bin).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
        )
        .unwrap();
        Self {
            native,
            path,
            trace: root.join("ninja.log"),
            workspace: root.join("workspace"),
        }
    }

    fn command(&self, hgl: &Path, arguments: &[&str]) -> Command {
        let mut command = Command::new(hgl);
        command
            .args(arguments)
            .env(super::common::PROGRESS, "off")
            .env("PATH", &self.path)
            .env("HGL_TEST_REAL_NINJA", &self.native)
            .env("HGL_TEST_BUILD_TRACE", &self.trace)
            .env("HGL_TEST_BUILD_WORKSPACE", &self.workspace);
        command
    }

    fn hgl(&self, arguments: &[&str]) -> Command {
        self.command(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"), arguments)
    }

    fn calls(&self) -> usize {
        self.calls_to("build")
    }

    fn calls_to(&self, operation: &str) -> usize {
        fs::read_to_string(&self.trace)
            .unwrap_or_default()
            .lines()
            .filter(|line| *line == operation)
            .count()
    }
}

/// Clean rebuilds unchanged units and retires generated outputs left by an earlier program.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn clean_rebuilds_the_workspace_and_removes_retired_units() {
    if !sdk_named() {
        return;
    }
    let root = scratch("clean-rebuild");
    write(&root, "src/stamped.hgl", SOURCE);
    let app = write(&root, "src/app.hgl", APP);
    let ninja = NinjaTrace::new(&root);
    let sources = argument(&root.join("src"));
    let workspace = argument(&ninja.workspace);
    let build = |options: &[&str]| {
        let out = ninja
            .hgl(&[
                "build",
                &sources,
                "--out",
                &workspace,
                "--compile-commands",
                "--format",
                "json",
            ])
            .args(options)
            .output()
            .unwrap();
        serde_json::from_str::<Value>(&success(out)).unwrap()
    };
    assert_eq!(build(&["--clean", "--tests"])["reused"], false);
    assert_eq!(build(&["--tests"])["reused"], true);
    // Debug builds stamp each bundled source copy with its digest; a later
    // ordinary build carries that provenance so `--clean` still removes
    // unmodified copies while preserving edited copies and neighbours.
    build(&["--debug", "--tests"]);
    let debug_copy = ninja.workspace.join("debug-sources/core.hgl.source");
    let edited_copy = ninja.workspace.join("debug-sources/calendar.hgl.source");
    assert!(debug_copy.is_file());
    assert!(edited_copy.is_file());
    fs::write(&edited_copy, "user edit").unwrap();
    let nearby = write(
        &ninja.workspace,
        "debug-sources/notes.hgl.source",
        "handwritten",
    );
    build(&["--tests"]);
    build(&["--clean", "--tests"]);
    assert!(!debug_copy.exists());
    assert_eq!(fs::read_to_string(&edited_copy).unwrap(), "user edit");
    assert_eq!(fs::read_to_string(nearby).unwrap(), "handwritten");
    fs::remove_file(&edited_copy).unwrap();

    // Run real test and application hosts so recorded result files exist before retiring them.
    success(
        ninja
            .hgl(&[
                "test",
                &sources,
                "--target",
                "hgraph",
                "--keep",
                &workspace,
                "--optimise",
                "normal",
            ])
            .output()
            .unwrap(),
    );
    success(
        ninja
            .hgl(&["run", &sources, "--target", "hgraph", "--keep", &workspace])
            .output()
            .unwrap(),
    );
    let recorded_test = ninja.workspace.join("results/test-demo-stamped.0.txt");
    let recorded_app = ninja.workspace.join("results/app-demo-app.run.txt");
    assert!(recorded_test.is_file());
    assert!(recorded_app.is_file());

    fs::remove_file(app).unwrap();
    // CEVAL-1, UNIT-11: removing the application drops the only use of
    // Core's recorder. The exported commands follow the current plan even
    // while the old sources and objects are still on disk.
    let remaining = build(&[]);
    assert_eq!(remaining["units"], serde_json::json!(["demo.stamped"]));
    let database = fs::read_to_string(remaining["compileCommands"].as_str().unwrap()).unwrap();
    assert!(!database.contains("modules/mod-core"), "{database}");
    let retired = [
        "modules/mod-core.h",
        "modules/mod-core.cpp",
        "obj/modules/mod-core.o",
        "applications/app-demo-app.cpp",
        "run/app-demo-app",
        "obj/applications/app-demo-app.o",
        "tests/test-demo-stamped.cpp",
        "bin/test-demo-stamped",
        "obj/tests/test-demo-stamped.o",
    ];
    for file in retired {
        assert!(ninja.workspace.join(file).is_file(), "{file}");
    }
    let object = ninja.workspace.join("obj/modules/mod-demo-stamped.o");
    let old = File::open(&object).unwrap();
    old.set_modified(std::time::SystemTime::UNIX_EPOCH).unwrap();
    let note = write(
        &ninja.workspace,
        "results/test-demo-stamped.notes.txt",
        "keep",
    );
    let handwritten = write(&ninja.workspace, "modules/manual.cpp", "// mine");
    let other = write(
        &ninja.workspace,
        "debug/compile_commands.json",
        "other profile",
    );
    let got = build(&["--clean"]);
    assert_eq!(got["reused"], false);
    assert_eq!(
        got["compileCommands"],
        argument(&ninja.workspace.join("compile_commands.json"))
    );
    assert_ne!(
        fs::metadata(object).unwrap().modified().unwrap(),
        old.metadata().unwrap().modified().unwrap()
    );
    for file in retired {
        assert!(!ninja.workspace.join(file).exists(), "{file}");
    }
    assert!(!recorded_test.exists());
    assert!(!recorded_app.exists());
    assert_eq!(fs::read_to_string(note).unwrap(), "keep");
    assert_eq!(fs::read_to_string(handwritten).unwrap(), "// mine");
    assert_eq!(fs::read_to_string(other).unwrap(), "other profile");
    assert_eq!(build(&[])["reused"], true);

    write(
        &root,
        "src/stamped.hgl",
        "module demo.stamped\nconst fn broken() -> i64 => false",
    );
    assert!(
        !ninja
            .hgl(&["build", &sources, "--out", &workspace, "--clean"])
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(!ninja.workspace.join(".hgl-built.json").exists());
    assert!(
        !ninja
            .workspace
            .join("obj/modules/mod-demo-stamped.o")
            .exists()
    );
    write(&root, "src/stamped.hgl", SOURCE);
    assert_eq!(build(&[])["reused"], false);
}

/// Check the replacement stamp itself, before a clean can consult any history.
fn retained_digest(workspace: &Path, path: &str) -> Option<String> {
    let stamp: Value =
        serde_json::from_slice(&fs::read(workspace.join(".hgl-built.json")).unwrap()).unwrap();
    stamp["retained_artifacts"]
        .as_array()?
        .iter()
        .find(|artifact| artifact["path"] == path)
        .map(|artifact| artifact["digest"].as_str().unwrap().to_owned())
}

fn digest(path: &Path) -> String {
    blake3::hash(&fs::read(path).unwrap()).to_hex().to_string()
}

/// Clean removes optional files only when unchanged from recorded stamp
/// provenance, preserving user-created files even in valid host/compdb format.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn clean_requires_recorded_provenance_for_optional_workspace_files() {
    if !sdk_named() {
        return;
    }
    let root = scratch("clean-provenance");
    write(&root, "src/stamped.hgl", SOURCE);
    write(&root, "src/app.hgl", APP);
    let ninja = NinjaTrace::new(&root);
    let sources = argument(&root.join("src"));
    let workspace = argument(&ninja.workspace);
    let compdb = ninja.workspace.join("compile_commands.json");
    let build = |options: &[&str]| {
        let out = ninja
            .hgl(&["build", &sources, "--out", &workspace, "--format", "json"])
            .args(options)
            .output()
            .unwrap();
        serde_json::from_str::<Value>(&success(out)).unwrap()
    };

    // Build without `--compile-commands` and without running tests or the app.
    assert_eq!(build(&["--tests"])["reused"], false);
    // Place user-created files at expected names, including valid host format
    // and valid Ninja compdb format, before HGL has ever produced them.
    let lookalike_compdb = success(
        Command::new(&ninja.native)
            .arg("-C")
            .arg(&ninja.workspace)
            .args(["-t", "compdb", "unit", "entry"])
            .output()
            .unwrap(),
    );
    fs::write(&compdb, &lookalike_compdb).unwrap();
    let valid_test_result = "start 0\npassed 0\n";
    let valid_app_result = "start\npublished 1970-01-01T00:00:01Z 51\nstopped\n";
    let user_test_result = write(
        &ninja.workspace,
        "results/test-demo-stamped.0.txt",
        valid_test_result,
    );
    let user_plus_result = write(
        &ninja.workspace,
        "results/test-demo-stamped.+0.txt",
        valid_test_result,
    );
    let user_app_result = write(
        &ninja.workspace,
        "results/app-demo-app.run.txt",
        valid_app_result,
    );
    let user_debug_result = write(
        &ninja.workspace,
        "debug-results/test-demo-stamped.txt",
        valid_test_result,
    );
    let top_level_results = write(&ninja.workspace, "results.txt", valid_app_result);
    assert_eq!(build(&["--clean", "--tests"])["reused"], false);
    assert_eq!(fs::read_to_string(&compdb).unwrap(), lookalike_compdb);
    assert_eq!(
        fs::read_to_string(&user_test_result).unwrap(),
        valid_test_result
    );
    assert_eq!(
        fs::read_to_string(&user_plus_result).unwrap(),
        valid_test_result
    );
    assert_eq!(
        fs::read_to_string(&user_app_result).unwrap(),
        valid_app_result
    );
    assert_eq!(
        fs::read_to_string(&user_debug_result).unwrap(),
        valid_test_result
    );
    assert_eq!(
        fs::read_to_string(&top_level_results).unwrap(),
        valid_app_result
    );

    // Export a genuine compilation database, edit it, and confirm `--clean` preserves it.
    assert_eq!(build(&["--tests", "--compile-commands"])["reused"], true);
    let generated = fs::read_to_string(&compdb).unwrap();
    let edited_db = format!("{generated}\n");
    fs::write(&compdb, &edited_db).unwrap();
    assert_eq!(build(&["--clean", "--tests"])["reused"], false);
    assert_eq!(fs::read_to_string(&compdb).unwrap(), edited_db);

    // An unmodified compiler-generated database survives an ordinary rebuild
    // and is removed by `--clean` when `--compile-commands` is omitted.
    assert_eq!(build(&["--tests", "--compile-commands"])["reused"], true);
    let db_digest = digest(&compdb);
    assert_eq!(
        build(&["--tests", "--tree-depth-limit", "501"])["reused"],
        false
    );
    assert_eq!(
        retained_digest(&ninja.workspace, "compile_commands.json"),
        Some(db_digest)
    );
    assert!(compdb.is_file());
    assert_eq!(build(&["--clean", "--tests"])["reused"], false);
    assert!(!compdb.exists());

    // Run real `hgl test` and `hgl run`: unmodified recorded result is removed,
    // while a user-edited recorded result is preserved.
    success(
        ninja
            .hgl(&[
                "test",
                &sources,
                "--target",
                "hgraph",
                "--keep",
                &workspace,
                "--optimise",
                "normal",
            ])
            .output()
            .unwrap(),
    );
    success(
        ninja
            .hgl(&["run", &sources, "--target", "hgraph", "--keep", &workspace])
            .output()
            .unwrap(),
    );
    fs::write(&user_app_result, "user edited run output\n").unwrap();
    assert_eq!(build(&["--clean"])["reused"], false);
    assert!(!Path::new(&user_test_result).exists());
    assert_eq!(
        fs::read_to_string(&user_app_result).unwrap(),
        "user edited run output\n"
    );
    assert_eq!(
        fs::read_to_string(&top_level_results).unwrap(),
        valid_app_result
    );

    // Multi-step debug -> ordinary -> ordinary -> clean removes unmodified
    // debug copies while keeping edited copies and handwritten neighbours.
    let debug = build(&["--debug", "--tests"]);
    assert_eq!(debug["reused"], false);
    let test_workspace = Path::new(debug["workspace"].as_str().unwrap());
    assert_eq!(test_workspace, ninja.workspace.join(".hgl-tests"));
    let debug_core = test_workspace.join("debug-sources/core.hgl.source");
    let debug_calendar = test_workspace.join("debug-sources/calendar.hgl.source");
    assert!(debug_core.is_file());
    assert!(debug_calendar.is_file());
    fs::write(&debug_calendar, "edited copy").unwrap();
    let neighbor = write(
        test_workspace,
        "debug-sources/notes.hgl.source",
        "handwritten",
    );
    let core_digest = digest(&debug_core);
    for options in [&["--tests"][..], &["--tests", "--tree-depth-limit", "501"]] {
        let release = build(options);
        assert_eq!(release["reused"], false);
        assert_eq!(release["workspace"], debug["workspace"]);
        assert_eq!(
            retained_digest(test_workspace, "debug-sources/core.hgl.source").as_ref(),
            Some(&core_digest)
        );
    }
    assert_eq!(build(&["--clean"])["reused"], false);
    assert!(!debug_core.exists());
    assert_eq!(fs::read_to_string(&debug_calendar).unwrap(), "edited copy");
    assert_eq!(fs::read_to_string(&neighbor).unwrap(), "handwritten");

    // A failed first debug build records the written debug copies in
    // `.hgl-previous-build.json`; a subsequent `--clean` removes unmodified
    // copies while preserving edits.
    let failed_ws = root.join("failed-debug-ws");
    let failed_arg = argument(&failed_ws);
    let failed = ninja
        .hgl(&[
            "build",
            &sources,
            "--out",
            &failed_arg,
            "--debug",
            "--tests",
        ])
        .env("HGL_TEST_BUILD_WORKSPACE", &failed_ws)
        .env("HGL_TEST_BUILD_FAIL", "1")
        .output()
        .unwrap();
    assert!(!failed.status.success());
    let failed_core = failed_ws.join("debug-sources/core.hgl.source");
    let failed_calendar = failed_ws.join("debug-sources/calendar.hgl.source");
    assert!(failed_core.is_file());
    assert!(failed_calendar.is_file());
    fs::write(&failed_calendar, "edited after failure").unwrap();
    success(
        ninja
            .hgl(&["build", &sources, "--out", &failed_arg, "--clean"])
            .env("HGL_TEST_BUILD_WORKSPACE", &failed_ws)
            .output()
            .unwrap(),
    );
    assert!(!failed_core.exists());
    assert_eq!(
        fs::read_to_string(&failed_calendar).unwrap(),
        "edited after failure"
    );
}

/// A generated source name alone cannot authorize deleting an object or
/// executable in an emit-only directory, after an unrelated build, or after
/// the user replaced a previously built executable.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn clean_preserves_unrecorded_executables_and_objects() {
    if !sdk_named() {
        return;
    }
    let root = scratch("clean-unrecorded-exec");
    let audit_app = "application audit.runit\n\
        fn pulse(const value: i64) -> i64 { yield 1s: value }\n\
        eval pulse(value: 7)\n";
    let other_mod = "module other.keep\nexport const fn answer() -> i64 => 42\n";
    write(&root, "audit/runit.hgl", audit_app);
    write(&root, "other/keep.hgl", other_mod);
    let audit_src = argument(&root.join("audit"));
    let other_src = argument(&root.join("other"));
    let ninja = NinjaTrace::new(&root);

    // 1. Emit-only directory with a handwritten launcher at `run/app-audit-runit`.
    let emit_dir = root.join("emit-only");
    let emit_arg = argument(&emit_dir);
    success(
        ninja
            .hgl(&["emit", &audit_src, "--target", "hgraph", "--out", &emit_arg])
            .output()
            .unwrap(),
    );
    let emit_launcher = write(&emit_dir, "run/app-audit-runit", "#!/bin/sh\necho emit\n");
    let emit_obj = write(&emit_dir, "obj/applications/app-audit-runit.o", "user obj");
    success(
        ninja
            .hgl(&["build", &other_src, "--clean", "--out", &emit_arg])
            .env("HGL_TEST_BUILD_WORKSPACE", &emit_dir)
            .output()
            .unwrap(),
    );
    assert!(!emit_dir.join("applications/app-audit-runit.cpp").exists());
    assert_eq!(
        fs::read_to_string(&emit_launcher).unwrap(),
        "#!/bin/sh\necho emit\n"
    );
    assert_eq!(fs::read_to_string(&emit_obj).unwrap(), "user obj");

    // 2. Owned workspace built for an unrelated program whose manifest omitted
    //    `audit.runit`, with `applications/app-audit-runit.cpp` present beside
    //    a handwritten launcher and object.
    let unrelated_dir = root.join("unrelated-owned");
    let unrelated_arg = argument(&unrelated_dir);
    success(
        ninja
            .hgl(&["build", &other_src, "--out", &unrelated_arg])
            .env("HGL_TEST_BUILD_WORKSPACE", &unrelated_dir)
            .output()
            .unwrap(),
    );
    success(
        ninja
            .hgl(&[
                "emit",
                &audit_src,
                "--target",
                "hgraph",
                "--out",
                &unrelated_arg,
            ])
            .output()
            .unwrap(),
    );
    let unrelated_launcher = write(
        &unrelated_dir,
        "run/app-audit-runit",
        "#!/bin/sh\necho owned\n",
    );
    let unrelated_obj = write(
        &unrelated_dir,
        "obj/applications/app-audit-runit.o",
        "handwritten obj",
    );
    success(
        ninja
            .hgl(&["build", &other_src, "--clean", "--out", &unrelated_arg])
            .env("HGL_TEST_BUILD_WORKSPACE", &unrelated_dir)
            .output()
            .unwrap(),
    );
    assert!(
        !unrelated_dir
            .join("applications/app-audit-runit.cpp")
            .exists()
    );
    assert_eq!(
        fs::read_to_string(&unrelated_launcher).unwrap(),
        "#!/bin/sh\necho owned\n"
    );
    assert_eq!(
        fs::read_to_string(&unrelated_obj).unwrap(),
        "handwritten obj"
    );

    // 3. Built application whose executable was replaced by a handwritten
    //    launcher: clean preserves the replacement while removing unmodified
    //    recorded objects from the retired application.
    let replaced_dir = root.join("replaced-exec");
    let replaced_arg = argument(&replaced_dir);
    success(
        ninja
            .hgl(&["build", &audit_src, "--out", &replaced_arg])
            .env("HGL_TEST_BUILD_WORKSPACE", &replaced_dir)
            .output()
            .unwrap(),
    );
    let replaced_launcher = replaced_dir.join("run/app-audit-runit");
    let built_obj = replaced_dir.join("obj/applications/app-audit-runit.o");
    assert!(replaced_launcher.is_file());
    assert!(built_obj.is_file());
    fs::write(&replaced_launcher, "#!/bin/sh\necho custom\n").unwrap();
    success(
        ninja
            .hgl(&["build", &other_src, "--clean", "--out", &replaced_arg])
            .env("HGL_TEST_BUILD_WORKSPACE", &replaced_dir)
            .output()
            .unwrap(),
    );
    assert_eq!(
        fs::read_to_string(&replaced_launcher).unwrap(),
        "#!/bin/sh\necho custom\n"
    );
    assert!(!built_obj.exists());
}

/// A partial clean failure (such as a temporarily read-only `obj/modules`)
/// must preserve the workspace stamps until the corresponding products have
/// been removed, so a retry after restoring permissions cleans them cleanly.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn clean_preserves_provenance_through_partial_failure_until_retry() {
    if !sdk_named() {
        return;
    }
    let root = scratch("clean-partial-failure");
    write(&root, "src/stamped.hgl", SOURCE);
    let sources = argument(&root.join("src"));
    let ninja = NinjaTrace::new(&root);
    let workspace = argument(&ninja.workspace);

    // Build a debug+test workspace, run its test to record a result file, then
    // switch to an ordinary build so both stamps exist and the test artifacts
    // and debug copies are retired.
    success(
        ninja
            .hgl(&["build", &sources, "--debug", "--tests", "--out", &workspace])
            .output()
            .unwrap(),
    );
    success(
        ninja
            .hgl(&["test", &sources, "--target", "hgraph", "--keep", &workspace])
            .output()
            .unwrap(),
    );
    success(
        ninja
            .hgl(&["build", &sources, "--out", &workspace])
            .output()
            .unwrap(),
    );
    let debug_core = ninja.workspace.join("debug-sources/core.hgl.source");
    let debug_calendar = ninja.workspace.join("debug-sources/calendar.hgl.source");
    let recorded_result = ninja.workspace.join("results/test-demo-stamped.0.txt");
    let retired_test_bin = ninja.workspace.join("bin/test-demo-stamped");
    assert!(debug_core.is_file());
    assert!(debug_calendar.is_file());
    assert!(recorded_result.is_file());
    assert!(retired_test_bin.is_file());
    let neighbour = write(
        &ninja.workspace,
        "debug-sources/notes.hgl.source",
        "handwritten neighbour",
    );
    let unrecorded_db = write(&ninja.workspace, "compile_commands.json", "[]\n");
    let unrecorded_result = write(
        &ninja.workspace,
        "results/test-demo-stamped.9.txt",
        "start 0\npassed 0\n",
    );

    let obj_modules = ninja.workspace.join("obj/modules");
    fs::set_permissions(&obj_modules, fs::Permissions::from_mode(0o555)).unwrap();
    let failed = ninja
        .hgl(&["build", &sources, "--clean", "--out", &workspace])
        .output()
        .unwrap();
    fs::set_permissions(&obj_modules, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!failed.status.success());
    // Stamps and manifest must remain on disk while recorded products could not be removed.
    assert!(ninja.workspace.join(".hgl-built.json").is_file());
    assert!(ninja.workspace.join(".hgl-previous-build.json").is_file());
    assert!(ninja.workspace.join("build.ninja").is_file());

    // Restoring write access and running the same clean must remove all
    // recorded debug copies and retired test outputs while keeping neighbours
    // and unrecorded optional files intact.
    let recovered: Value = serde_json::from_str(&success(
        ninja
            .hgl(&[
                "build", &sources, "--clean", "--out", &workspace, "--format", "json",
            ])
            .output()
            .unwrap(),
    ))
    .unwrap();
    assert_eq!(recovered["reused"], false);
    assert!(!debug_core.exists());
    assert!(!debug_calendar.exists());
    assert!(!recorded_result.exists());
    assert!(!retired_test_bin.exists());
    assert_eq!(
        fs::read_to_string(&neighbour).unwrap(),
        "handwritten neighbour"
    );
    assert_eq!(fs::read_to_string(&unrecorded_db).unwrap(), "[]\n");
    assert_eq!(
        fs::read_to_string(&unrecorded_result).unwrap(),
        "start 0\npassed 0\n"
    );
}

/// After a failed debug upgrade writes newer bundled Core bytes into a
/// workspace whose `.hgl-previous-build.json` still holds the prior build's
/// `artifacts`, both direct `--clean` and carry-forward across an ordinary
/// release build must use the newest writer's digest: remove untouched latest
/// bytes and preserve restored old bytes.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn clean_prefers_latest_debug_copy_digest_after_failed_upgrade() {
    if !sdk_named() {
        return;
    }
    let root = scratch("clean-failed-debug-upgrade");
    let ninja = NinjaTrace::new(&root);

    let setup_failed_upgrade = |name: &str| -> (PathBuf, String, String, Vec<u8>) {
        let ws = root.join(name);
        let ws_arg = argument(&ws);
        let src_dir = root.join(format!("{name}-src"));
        let source_file = write(&src_dir, "stamped.hgl", SOURCE);
        let sources = argument(&src_dir);
        success(
            ninja
                .hgl(&["build", &sources, "--debug", "--tests", "--out", &ws_arg])
                .env("HGL_TEST_BUILD_WORKSPACE", &ws)
                .output()
                .unwrap(),
        );
        // Simulate an earlier compiler release whose bundled `core.hgl.source`
        // bytes differed from the current compiler's bundled Core.
        let core_path = ws.join("debug-sources/core.hgl.source");
        let latest_bytes = fs::read(&core_path).unwrap();
        let mut old_bytes = b"// prior compiler release core\n".to_vec();
        old_bytes.extend_from_slice(&latest_bytes);
        fs::write(&core_path, &old_bytes).unwrap();
        let stamp_path = ws.join(".hgl-built.json");
        let mut stamp: Value = serde_json::from_slice(&fs::read(&stamp_path).unwrap()).unwrap();
        let old_digest = blake3::hash(&old_bytes).to_hex().to_string();
        for artifact in stamp["artifacts"].as_array_mut().unwrap() {
            if artifact["path"] == "debug-sources/core.hgl.source" {
                artifact["digest"] = Value::String(old_digest.clone());
            }
        }
        fs::write(&stamp_path, serde_json::to_string(&stamp).unwrap()).unwrap();

        // Trigger a debug rebuild whose module C++ changes while `obj/modules`
        // is temporarily read-only: the upgrade writes the newer
        // `core.hgl.source` and records its digest in `.hgl-previous-build.json`'s
        // `retained_artifacts` before native compilation fails.
        fs::write(
            &source_file,
            SOURCE.replace("yield 1s: value", "yield 2s: value"),
        )
        .unwrap();
        let obj_modules = ws.join("obj/modules");
        fs::set_permissions(&obj_modules, fs::Permissions::from_mode(0o555)).unwrap();
        let failed = ninja
            .hgl(&["build", &sources, "--debug", "--tests", "--out", &ws_arg])
            .env("HGL_TEST_BUILD_WORKSPACE", &ws)
            .output()
            .unwrap();
        fs::set_permissions(&obj_modules, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(!failed.status.success());
        assert!(!stamp_path.exists());
        assert_eq!(fs::read(&core_path).unwrap(), latest_bytes);
        let prev: Value =
            serde_json::from_slice(&fs::read(ws.join(".hgl-previous-build.json")).unwrap())
                .unwrap();
        assert!(prev["artifacts"].as_array().unwrap().iter().any(|a| {
            a["path"] == "debug-sources/core.hgl.source" && a["digest"] == old_digest
        }));
        let latest_digest = blake3::hash(&latest_bytes).to_hex().to_string();
        assert!(
            prev["retained_artifacts"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| {
                    a["path"] == "debug-sources/core.hgl.source" && a["digest"] == latest_digest
                })
        );
        (ws, ws_arg, sources, old_bytes)
    };

    // 1. Direct clean with untouched latest bytes removes `core.hgl.source`.
    let (ws_latest, ws_latest_arg, sources, _) = setup_failed_upgrade("direct-latest");
    success(
        ninja
            .hgl(&["build", &sources, "--clean", "--out", &ws_latest_arg])
            .env("HGL_TEST_BUILD_WORKSPACE", &ws_latest)
            .output()
            .unwrap(),
    );
    assert!(!ws_latest.join("debug-sources/core.hgl.source").exists());

    // 2. Direct clean with old bytes restored from backup preserves `core.hgl.source`.
    let (ws_restored, ws_restored_arg, sources, old_bytes) =
        setup_failed_upgrade("direct-restored");
    let restored_core = ws_restored.join("debug-sources/core.hgl.source");
    fs::write(&restored_core, &old_bytes).unwrap();
    success(
        ninja
            .hgl(&["build", &sources, "--clean", "--out", &ws_restored_arg])
            .env("HGL_TEST_BUILD_WORKSPACE", &ws_restored)
            .output()
            .unwrap(),
    );
    assert_eq!(fs::read(&restored_core).unwrap(), old_bytes);

    // 3. Intervening ordinary release build carries forward the newest writer's
    //    digest for untouched latest bytes, then `--clean` removes it.
    let (ws_carry_latest, ws_carry_latest_arg, sources, _) = setup_failed_upgrade("carry-latest");
    success(
        ninja
            .hgl(&["build", &sources, "--tests", "--out", &ws_carry_latest_arg])
            .env("HGL_TEST_BUILD_WORKSPACE", &ws_carry_latest)
            .output()
            .unwrap(),
    );
    assert_eq!(
        retained_digest(&ws_carry_latest, "debug-sources/core.hgl.source"),
        Some(digest(
            &ws_carry_latest.join("debug-sources/core.hgl.source")
        ))
    );
    success(
        ninja
            .hgl(&["build", &sources, "--clean", "--out", &ws_carry_latest_arg])
            .env("HGL_TEST_BUILD_WORKSPACE", &ws_carry_latest)
            .output()
            .unwrap(),
    );
    assert!(
        !ws_carry_latest
            .join("debug-sources/core.hgl.source")
            .exists()
    );

    // 4. Intervening ordinary release build with restored old bytes does not
    //    fall back to the older `artifacts` digest; `--clean` preserves it.
    let (ws_carry_restored, ws_carry_restored_arg, sources, old_bytes) =
        setup_failed_upgrade("carry-restored");
    let carry_restored_core = ws_carry_restored.join("debug-sources/core.hgl.source");
    fs::write(&carry_restored_core, &old_bytes).unwrap();
    success(
        ninja
            .hgl(&[
                "build",
                &sources,
                "--tests",
                "--out",
                &ws_carry_restored_arg,
            ])
            .env("HGL_TEST_BUILD_WORKSPACE", &ws_carry_restored)
            .output()
            .unwrap(),
    );
    assert_eq!(
        retained_digest(&ws_carry_restored, "debug-sources/core.hgl.source"),
        None
    );
    success(
        ninja
            .hgl(&[
                "build",
                &sources,
                "--clean",
                "--out",
                &ws_carry_restored_arg,
            ])
            .env("HGL_TEST_BUILD_WORKSPACE", &ws_carry_restored)
            .output()
            .unwrap(),
    );
    assert_eq!(fs::read(&carry_restored_core).unwrap(), old_bytes);
}

/// When a legacy 0.2.9 debug build followed by an ordinary release build left
/// `debug-sources/core.hgl.source` recorded only in `.hgl-previous-build.json`,
/// a failing or interrupted ordinary build of another program must persist that
/// earlier verified inventory before withdrawing `.hgl-built.json`, so a later
/// `--clean` still removes unmodified copies while keeping edited neighbours.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn failed_ordinary_build_after_legacy_debug_then_release_preserves_provenance() {
    if !sdk_named() {
        return;
    }
    let root = scratch("clean-legacy-failed-ordinary");
    write(&root, "src/stamped.hgl", SOURCE);
    write(
        &root,
        "other/keep.hgl",
        "module other.keep\nexport const fn answer() -> i64 => 42\n",
    );
    let sources = argument(&root.join("src"));
    let other_sources = argument(&root.join("other"));
    let ninja = NinjaTrace::new(&root);

    let setup_legacy_debug_then_release = |name: &str| -> (PathBuf, String) {
        let ws = root.join(name);
        let ws_arg = argument(&ws);
        // Stay in the production inventory throughout this legacy upgrade.
        // Step 1: debug build writes and stamps debug copies.
        success(
            ninja
                .hgl(&["build", &sources, "--debug", "--out", &ws_arg])
                .env("HGL_TEST_BUILD_WORKSPACE", &ws)
                .output()
                .unwrap(),
        );
        // Step 2: ordinary release build moves debug stamp to `.hgl-previous-build.json`.
        success(
            ninja
                .hgl(&["build", &sources, "--out", &ws_arg])
                .env("HGL_TEST_BUILD_WORKSPACE", &ws)
                .output()
                .unwrap(),
        );
        // Strip `retained_artifacts` from `.hgl-built.json` to model a 0.2.9
        // release stamp where `debug-sources/*` lives ONLY in `.hgl-previous-build.json`.
        let stamp_path = ws.join(".hgl-built.json");
        let mut active: Value = serde_json::from_slice(&fs::read(&stamp_path).unwrap()).unwrap();
        active.as_object_mut().unwrap().remove("retained_artifacts");
        fs::write(&stamp_path, serde_json::to_string(&active).unwrap()).unwrap();

        // Edited debug copy and handwritten neighbour controls.
        fs::write(ws.join("debug-sources/calendar.hgl.source"), "edited copy").unwrap();
        write(&ws, "debug-sources/notes.hgl.source", "handwritten");
        assert!(ws.join("debug-sources/core.hgl.source").is_file());
        (ws, ws_arg)
    };

    // 1. Failing ordinary build of another program while `obj/modules` is read-only.
    let (ws_ro, ws_ro_arg) = setup_legacy_debug_then_release("readonly-fail");
    let obj_modules = ws_ro.join("obj/modules");
    fs::set_permissions(&obj_modules, fs::Permissions::from_mode(0o555)).unwrap();
    let failed = ninja
        .hgl(&["build", &other_sources, "--out", &ws_ro_arg])
        .env("HGL_TEST_BUILD_WORKSPACE", &ws_ro)
        .output()
        .unwrap();
    fs::set_permissions(&obj_modules, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!failed.status.success());
    assert!(!ws_ro.join(".hgl-built.json").exists());
    assert!(ws_ro.join(".hgl-previous-build.json").is_file());

    success(
        ninja
            .hgl(&["build", &other_sources, "--clean", "--out", &ws_ro_arg])
            .env("HGL_TEST_BUILD_WORKSPACE", &ws_ro)
            .output()
            .unwrap(),
    );
    assert!(!ws_ro.join("debug-sources/core.hgl.source").exists());
    assert_eq!(
        fs::read_to_string(ws_ro.join("debug-sources/calendar.hgl.source")).unwrap(),
        "edited copy"
    );
    assert_eq!(
        fs::read_to_string(ws_ro.join("debug-sources/notes.hgl.source")).unwrap(),
        "handwritten"
    );

    // 2. Interrupted ordinary build of another program withdraws `.hgl-built.json`
    //    and still preserves the earlier verified `core.hgl.source` provenance.
    let (ws_int, ws_int_arg) = setup_legacy_debug_then_release("interrupted-ordinary");
    let calls = ninja.calls();
    let release = root.join("release");
    let building = ninja
        .hgl(&["build", &other_sources, "--out", &ws_int_arg])
        .env("HGL_TEST_BUILD_WORKSPACE", &ws_int)
        .env("HGL_TEST_BUILD_HOLD", &release)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    assert!(wait_until(|| ninja.calls() > calls));
    let interrupted = interrupt_held(building, &release);
    assert_eq!(interrupted.status.code(), Some(2));
    assert!(!ws_int.join(".hgl-built.json").exists());
    assert!(ws_int.join(".hgl-previous-build.json").is_file());

    success(
        ninja
            .hgl(&["build", &other_sources, "--clean", "--out", &ws_int_arg])
            .env("HGL_TEST_BUILD_WORKSPACE", &ws_int)
            .output()
            .unwrap(),
    );
    assert!(!ws_int.join("debug-sources/core.hgl.source").exists());
    assert_eq!(
        fs::read_to_string(ws_int.join("debug-sources/calendar.hgl.source")).unwrap(),
        "edited copy"
    );
    assert_eq!(
        fs::read_to_string(ws_int.join("debug-sources/notes.hgl.source")).unwrap(),
        "handwritten"
    );
}

fn real_cxx() -> PathBuf {
    let real = std::env::var_os("CXX").unwrap_or_else(|| {
        if cfg!(target_os = "macos") {
            "clang++"
        } else {
            "g++-15"
        }
        .into()
    });
    which::which(real).expect("the SDK uses a C++ compiler")
}

/// The compilation database comes from the exact workspace Ninja rules,
/// can be restored on a hit, and preserves a reader's complete snapshot.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn writes_ninjas_compilation_database_without_rebuilding() {
    if !sdk_named() {
        return;
    }
    let root = scratch("compile-commands");
    write(&root, "src/stamped.hgl", SOURCE);
    write(&root, "src/app.hgl", APP);
    let mut ninja = NinjaTrace::new(&root);
    ninja.workspace = root.join("workspace with spaces");
    let sources = argument(&root.join("src"));
    let workspace = argument(&ninja.workspace);
    let path = ninja.workspace.join("compile_commands.json");
    let trace = root.join("cmake.log");
    let cmake = which::which("cmake").expect("the SDK's build uses CMake");
    publish_executable(
        &root.join("bin/cmake"),
        r#"#!/bin/sh
printf '%s\n' "$*" >>"$HGL_TEST_CMAKE_TRACE"
exec "$HGL_TEST_REAL_CMAKE" "$@"
"#
        .as_bytes(),
        fs::Permissions::from_mode(0o755),
    );
    // Trace runtime preparation without changing the compiler or the
    // native cache used by the rest of the SDK cases.
    let traced_hgl = |arguments: &[&str]| {
        let mut command = ninja.hgl(arguments);
        command
            .env("HGL_TEST_CMAKE_TRACE", &trace)
            .env("HGL_TEST_REAL_CMAKE", &cmake);
        command
    };
    let build = |options: &[&str]| -> Value {
        let output = traced_hgl(&[
            "build", &sources, "--out", &workspace, "--tests", "--format", "json",
        ])
        .args(options)
        .output()
        .unwrap();
        serde_json::from_str(&success(output)).unwrap()
    };
    let first = build(&["--compile-commands"]);
    assert_eq!(first["compileCommands"], argument(&path));
    assert_eq!(first["reused"], false);
    let original = ninja_database(&ninja, &path);
    let entries: Vec<Value> = serde_json::from_str(&original).unwrap();
    let files: Vec<_> = entries
        .iter()
        .map(|entry| entry["file"].as_str().unwrap())
        .collect();
    assert!(files.contains(&"modules/mod-demo-stamped.cpp"));
    assert!(files.contains(&"applications/app-demo-app.cpp"));
    assert!(files.contains(&"tests/test-demo-stamped.cpp"));
    assert_eq!(entries.len(), first["units"].as_array().unwrap().len() + 2);

    let known_time = std::time::UNIX_EPOCH + Duration::from_secs(1234567);
    File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(known_time)
        .unwrap();
    assert_eq!(build(&["--compile-commands"])["reused"], true);
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), known_time);
    assert!(build(&[]).get("compileCommands").is_none());
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), known_time);

    let artifacts = native_times(&ninja.workspace);
    fs::remove_file(&path).unwrap();
    assert_eq!(build(&[])["reused"], true);
    assert!(!path.exists());
    fs::write(&trace, "").unwrap();
    assert_eq!(build(&["--compile-commands"])["reused"], true);
    assert_eq!(fs::read_to_string(&trace).unwrap(), "");
    assert_eq!(ninja.calls(), 1);
    assert_eq!(ninja_database(&ninja, &path), original);
    // The file restored on the hit is the only workspace file newly written.
    assert_eq!(native_times(&ninja.workspace), artifacts);

    let manifest = ninja.workspace.join("build.ninja");
    let prior_manifest = fs::read(&manifest).unwrap();
    let mut reader = File::open(&path).unwrap();
    write(
        &root,
        "src/extra.hgl",
        "module demo.extra\nexport fn next(value: i64) -> i64 => value + 1\n",
    );
    assert_eq!(build(&["--compile-commands"])["reused"], false);
    let changed = ninja_database(&ninja, &path);
    assert_ne!(changed, original);
    assert!(changed.contains("modules/mod-demo-extra.cpp"));
    let mut snapshot = String::new();
    reader.read_to_string(&mut snapshot).unwrap();
    assert_eq!(snapshot, original);

    fs::write(&manifest, prior_manifest).unwrap();
    assert_eq!(build(&["--compile-commands"])["reused"], false);
    assert_eq!(ninja_database(&ninja, &path), changed);

    let generated = ninja.workspace.join("modules/mod-demo-stamped.cpp");
    fs::remove_file(&generated).unwrap();
    assert_eq!(build(&["--compile-commands"])["reused"], false);
    assert!(generated.is_file());
    assert_eq!(ninja_database(&ninja, &path), changed);
    assert_eq!(build(&["--compile-commands"])["reused"], true);

    let output = traced_hgl(&[
        "build",
        &sources,
        "--debug",
        "--compile-commands",
        "--format",
        "json",
    ])
    .output()
    .unwrap();
    let launched: Value = serde_json::from_str(&success(output)).unwrap();
    let debug = PathBuf::from(launched["workspace"].as_str().unwrap());
    assert!(debug.parent().unwrap().ends_with("debug-programs"));
    let debug_path = debug.join("compile_commands.json");
    assert_eq!(launched["compileCommands"], argument(&debug_path));
    let debug_database = ninja_database(&ninja, &debug_path);
    let entries: Vec<Value> = serde_json::from_str(&debug_database).unwrap();
    assert_eq!(
        entries.len(),
        launched["units"].as_array().unwrap().len() + 1
    );
    assert!(entries.iter().all(|entry| {
        entry["command"]
            .as_str()
            .unwrap()
            .split_whitespace()
            .any(|word| word == "-g")
    }));
    assert!(!debug_database.contains("tests/test-demo-stamped.cpp"));
}

fn ninja_database(ninja: &NinjaTrace, path: &Path) -> String {
    let workspace = path.parent().unwrap();
    let expected = success(
        Command::new(&ninja.native)
            .arg("-C")
            .arg(workspace)
            .args(["-t", "compdb", "unit", "entry"])
            .output()
            .unwrap(),
    );
    let actual = fs::read_to_string(path).unwrap();
    assert_eq!(actual, expected);
    let entries: Vec<Value> = serde_json::from_str(&actual).unwrap();
    assert!(!entries.is_empty());
    for entry in entries {
        assert_eq!(entry["directory"], argument(workspace));
    }
    actual
}

fn native_times(root: &Path) -> std::collections::BTreeMap<PathBuf, std::time::SystemTime> {
    WalkDir::new(root)
        .into_iter()
        .map(Result::unwrap)
        .filter(|entry| entry.file_type().is_file() && entry.file_name() != "compile_commands.json")
        .map(|entry| {
            (
                entry.path().to_owned(),
                entry.metadata().unwrap().modified().unwrap(),
            )
        })
        .collect()
}

/// GEN-2, TST-5, #3789: each part instantiates Core replay and record.
/// NATIVE-7: a provider scan through the project sees the workspace too.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn core_pch_follows_generic_instances() {
    if !sdk_named() {
        return;
    }
    let root = scratch("core-pch");
    let project = root.join("project");
    write(&project, "hgl.toml", "source = ['src']\n");
    fs::create_dir_all(project.join("native/hgraph")).unwrap();
    std::os::unix::fs::symlink("../..", project.join("native/hgraph/up")).unwrap();
    let sources = project.join("src");
    let part = |index: usize, instance: usize, value: usize| {
        let row = format!("Row{instance}");
        write(
            &sources,
            &format!("p{index}.hgl"),
            &format!(
                "module desk part p{index}\n\
             struct {row} {{ value: i64 }}\n\
             fn echo{index}(x: atomic<{row}>) -> atomic<{row}> {{ when {{ return x }} }}\n\
             test echo_row{index} {{\n\
                 let row = {row}(value: {value})\n\
                 assert eval echo{index}(x: [row]) == [row]\n\
             }}\n"
            ),
        );
    };
    // Keep enough readers for repeated prototypes to outweigh the bodies
    // even after pruning every unrelated Core declaration.
    for index in 0..20 {
        part(index, index, 12);
    }
    let mut ninja = NinjaTrace::new(&root);
    ninja.workspace = project.join("workspace");
    let run = || {
        let output = ninja
            .hgl(&[
                "test",
                "--target",
                "hgraph",
                "--keep",
                &argument(&ninja.workspace),
                "--progress",
                "json",
            ])
            .current_dir(&project)
            .env("HGL_NO_PCH", "false")
            .output()
            .unwrap();
        let stderr = text(&output.stderr);
        assert!(output.status.success(), "{stderr}");
        let summary: Value = serde_json::from_str(stderr.lines().last().unwrap()).unwrap();
        summary["compiled"].as_u64().unwrap()
    };
    let cold = run();
    let manifest = fs::read_to_string(ninja.workspace.join("build.ninja")).unwrap();
    assert_eq!(manifest.matches(": precompile ").count(), 1);
    let commands = success(
        Command::new(&ninja.native)
            .arg("-C")
            .arg(&ninja.workspace)
            .args(["-t", "commands", "obj/modules/mod-desk.part-p0.o"])
            .output()
            .unwrap(),
    );
    let reader = commands.lines().last().unwrap();
    assert!(
        reader.contains("-include modules/mod-core.pch.h"),
        "{reader}"
    );
    part(0, 0, 13);
    assert_eq!(run(), 1, "the declarations did not change");
    part(0, 99, 13);
    assert_eq!(run(), cold - 1, "all readers but not the entry unit");
    let core = ninja.workspace.join("modules/mod-core.h");
    let declarations = fs::read(&core).unwrap();
    let types = ninja.workspace.join("modules/type-desk.h");
    let old_types = fs::read(&types).unwrap();
    let source = sources.join("p0.hgl");
    let renamed = fs::read_to_string(&source)
        .unwrap()
        .replace("value:", "price:");
    fs::write(source, renamed).unwrap();
    assert_eq!(run(), cold - 1, "a transitive type header changed");
    assert_ne!(fs::read(types).unwrap(), old_types);
    assert_eq!(fs::read(core).unwrap(), declarations);

    let export = || -> Value {
        let output = ninja
            .hgl(&[
                "build",
                "--out",
                &argument(&ninja.workspace),
                "--tests",
                "--compile-commands",
                "--format",
                "json",
            ])
            .current_dir(&project)
            .env("HGL_NO_PCH", "false")
            .output()
            .unwrap();
        serde_json::from_str(&success(output)).unwrap()
    };
    export();
    let database = ninja.workspace.join("compile_commands.json");
    let commands = ninja_database(&ninja, &database);
    assert!(commands.contains("-include modules/mod-core.pch.h"));
    assert_eq!(export()["reused"], true);

    let wrapper = ninja.workspace.join("modules/mod-core.pch.h");
    let original = fs::read(&wrapper).unwrap();
    fs::remove_file(&wrapper).unwrap();
    assert_eq!(export()["reused"], false);
    assert_eq!(fs::read(&wrapper).unwrap(), original);
    assert_eq!(ninja_database(&ninja, &database), commands);

    fs::write(&wrapper, "// edited wrapper\n").unwrap();
    assert_eq!(export()["reused"], false);
    assert_eq!(fs::read(wrapper).unwrap(), original);
    assert_eq!(ninja_database(&ninja, &database), commands);
    assert_eq!(export()["reused"], true);
}

fn success(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}{}",
        text(&output.stdout),
        text(&output.stderr)
    );
    text(&output.stdout).to_string()
}

/// What hgl says on its first stop, once it has counted it.
const STOPPING: &str = "hgl: stopping when the native tool has ended";
/// What hgl says once another command has kept it from the workspace's lock.
const WAITING: &str = "hgl: waiting for another command that uses";

/// The output of a running hgl. Each stream is read on a thread of its own as it comes, so
/// that hgl can fill neither pipe while the test waits on the other.
struct Heard {
    stdout: Option<JoinHandle<Vec<u8>>>,
    lines: Receiver<Vec<u8>>,
    stderr: Vec<u8>,
}

impl Heard {
    /// Takes the piped streams of `hgl`; its standard output may be piped or not.
    fn of(hgl: &mut Child) -> Self {
        let stdout = hgl.stdout.take().map(|mut stdout| {
            std::thread::spawn(move || {
                let mut all = Vec::new();
                stdout.read_to_end(&mut all).unwrap();
                all
            })
        });
        let mut stderr = BufReader::new(hgl.stderr.take().expect("standard error is piped"));
        let (send, lines) = channel();
        std::thread::spawn(move || {
            loop {
                let mut line = Vec::new();
                let read = stderr.read_until(b'\n', &mut line);
                if matches!(read, Ok(0) | Err(_)) || send.send(line).is_err() {
                    break;
                }
            }
        });
        Heard {
            stdout,
            lines,
            stderr: Vec::new(),
        }
    }

    /// Waits for the line that has `notice`. False where hgl ends without it, or it has not
    /// come within the limit for a hang.
    fn until(&mut self, notice: &str) -> bool {
        let deadline = Instant::now() + HANG;
        loop {
            // Looked at for each line: one that is queued is given even with no time left.
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            let Ok(line) = self.lines.recv_timeout(left) else {
                return false;
            };
            let found = text(&line).contains(notice);
            self.stderr.extend(line);
            if found {
                return true;
            }
        }
    }

    /// Waits for `hgl` to end, and gives all that it wrote.
    fn ended(mut self, mut hgl: Child) -> Output {
        self.stderr.extend(self.lines.iter().flatten());
        let stdout = self.stdout.map(|reader| reader.join().unwrap());
        Output {
            status: hgl.wait().unwrap(),
            stdout: stdout.unwrap_or_default(),
            stderr: self.stderr,
        }
    }
}

/// Interrupts hgl alone while its native child is held, lets the child go on once hgl has
/// counted the stop, and gives what hgl wrote until it ended.
fn interrupt_held(mut hgl: Child, release: &Path) -> Output {
    let mut heard = Heard::of(&mut hgl);
    let sent = Command::new("kill")
        .args(["-INT", &hgl.id().to_string()])
        .status();
    let counted = heard.until(STOPPING);
    let waiting = hgl.try_wait().unwrap().is_none();
    // Before the checks, so that a failure leaves no child held.
    fs::write(release, "").unwrap();
    let output = heard.ended(hgl);
    assert!(sent.unwrap().success());
    assert!(counted, "hgl counted the stop: {}", text(&output.stderr));
    assert!(waiting, "the first stop waits for the native child");
    output
}

/// Waits until the kernel has the process `hgl` among those blocked on a file lock. It then
/// goes on only once it is given that lock.
#[cfg(target_os = "linux")]
fn blocked_on_lock(hgl: &Child) -> bool {
    let pid = hgl.id().to_string();
    // `1: -> FLOCK  ADVISORY  WRITE PID DEVICE:INODE START END`, the arrow for a waiter.
    wait_until(|| {
        fs::read_to_string("/proc/locks").is_ok_and(|locks| {
            locks.lines().any(|line| {
                let words: Vec<_> = line.split_whitespace().collect();
                words.get(1) == Some(&"->") && words.get(5) == Some(&pid.as_str())
            })
        })
    })
}

/// How long a test waits for an event: a limit for a hang.
const HANG: Duration = Duration::from_secs(30);

/// Waits for `condition`, and no longer than a limit for a hang.
fn wait_until(mut condition: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while !condition() && start.elapsed() < HANG {
        std::thread::sleep(Duration::from_millis(10));
    }
    condition()
}

/// A miss must take away permission to run without forgetting which
/// native artifacts a previous successful build produced.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn failed_or_incomplete_builds_keep_verified_incremental_outputs() {
    if !sdk_named() {
        return;
    }
    let root = scratch("build-retain-artifacts");
    let source = write(&root, "src/stamped.hgl", SOURCE);
    write(&root, "src/app.hgl", APP);
    let ninja = NinjaTrace::new(&root);
    let sources = argument(&root.join("src"));
    let workspace = argument(&ninja.workspace);
    let stamp = ninja.workspace.join(".hgl-built.json");
    let build = ["build", &sources, "--out", &workspace, "--format", "json"];
    success(ninja.hgl(&build).output().unwrap());
    let description: Value = serde_json::from_slice(&fs::read(&stamp).unwrap()).unwrap();
    let artifact_times = || {
        description["artifacts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|artifact| {
                let path = ninja.workspace.join(artifact["path"].as_str().unwrap());
                fs::metadata(path).unwrap().modified().unwrap()
            })
            .collect::<Vec<_>>()
    };
    let expected = artifact_times();
    let recover = || {
        assert!(!stamp.exists());
        let calls = ninja.calls();
        let recovered: Value =
            serde_json::from_str(&success(ninja.hgl(&build).output().unwrap())).unwrap();
        assert_eq!(recovered["reused"], false);
        assert_eq!(artifact_times(), expected);
        assert_eq!(ninja.calls(), calls + 1);
        assert!(stamp.is_file());
    };

    // #3476: even discovery failure withdraws reuse. Restore exactly the
    // original inputs so only the absent active stamp forces a rebuild.
    let empty_then_restore = || {
        let saved = root.join("saved");
        fs::rename(&sources, &saved).unwrap();
        fs::create_dir(&sources).unwrap();
        let empty = ninja.hgl(&build).output().unwrap();
        assert!(!empty.status.success());
        assert!(text(&empty.stderr).contains("no .hgl file under"));
        fs::remove_dir(&sources).unwrap();
        fs::rename(&saved, &sources).unwrap();
        recover();
    };
    empty_then_restore();
    // A rename between hard links to one stamp can succeed as a no-op.
    let previous = ninja.workspace.join(".hgl-previous-build.json");
    fs::remove_file(&previous).unwrap();
    fs::hard_link(&stamp, &previous).unwrap();
    empty_then_restore();

    fs::write(&source, SOURCE.replace("yield 1s: value", "yield 1s: true")).unwrap();
    assert!(!ninja.hgl(&build).output().unwrap().status.success());
    fs::write(&source, SOURCE).unwrap();
    recover();

    let invalid = ninja
        .hgl(&["run", &sources, "--out", &workspace, "--arg", "value=true"])
        .output()
        .unwrap();
    assert!(!invalid.status.success());
    recover();

    // A different parser bound forces a build of the same generated C++,
    // so Ninja's eventual decision can still be to compile nothing.
    let failed = ninja
        .hgl(&build)
        .args(["--tree-depth-limit", "501"])
        .env("HGL_TEST_BUILD_FAIL", "1")
        .output()
        .unwrap();
    assert!(!failed.status.success());
    assert!(text(&failed.stderr).contains("The test stopped Ninja before compiling."));
    recover();

    let calls = ninja.calls();
    let release = root.join("release");
    let building = ninja
        .hgl(&build)
        .args(["--tree-depth-limit", "501"])
        .env("HGL_TEST_BUILD_HOLD", &release)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    assert!(wait_until(|| ninja.calls() == calls + 1));
    let interrupted = interrupt_held(building, &release);
    assert_eq!(interrupted.status.code(), Some(2));
    assert!(text(&interrupted.stderr).contains("build was interrupted"));
    recover();

    let calls = ninja.calls();
    success(
        ninja
            .hgl(&[
                "test",
                &sources,
                "--target",
                "hgraph",
                "--out",
                &workspace,
                "--rejections-only",
            ])
            .output()
            .unwrap(),
    );
    // A check confined to tests leaves the production stamp runnable.
    assert!(stamp.is_file());
    let retained: Value =
        serde_json::from_str(&success(ninja.hgl(&build).output().unwrap())).unwrap();
    assert_eq!(retained["reused"], true);
    assert_eq!(artifact_times(), expected);
    assert_eq!(ninja.calls(), calls);

    // LIB-6: a manifest's root that is missing, a file or a link out of the
    // tree is a failed discovery too, though no root is given here.
    write(&root, "hgl.toml", "source = ['src']\n");
    let outside = scratch("build-retain-outside");
    write(&outside, "other.hgl", "module other\n");
    let project = || {
        ninja
            .hgl(&["build", "--out", &workspace, "--format", "json"])
            .current_dir(&root)
            .output()
            .unwrap()
    };
    let reused = || -> Value {
        let built: Value = serde_json::from_str(&success(project())).unwrap();
        built["reused"].clone()
    };
    reused();
    assert_eq!(reused(), true);
    let expected = artifact_times();
    let saved = root.join("saved");
    for reason in [
        "cannot resolve",
        "is not a directory",
        "leaves the manifest's directory",
    ] {
        fs::rename(&sources, &saved).unwrap();
        match reason {
            "is not a directory" => fs::write(&sources, "").unwrap(),
            "leaves the manifest's directory" => {
                std::os::unix::fs::symlink(&outside, &sources).unwrap();
            }
            _ => {}
        }
        let failed = project();
        let stderr = text(&failed.stderr);
        assert_eq!(failed.status.code(), Some(2), "{stderr}");
        assert!(
            stderr.contains("hgl.toml: `source`: ") && stderr.contains(reason),
            "{stderr}"
        );
        assert!(!stamp.exists(), "{reason}");
        if reason != "cannot resolve" {
            fs::remove_file(&sources).unwrap();
        }
        fs::rename(&saved, &sources).unwrap();
        assert_eq!(reused(), false, "{reason}");
        assert_eq!(artifact_times(), expected, "{reason}");
        assert!(stamp.is_file(), "{reason}");
    }
}

/// Rebuilding in a workspace with a CLI that does not update the stamp
/// must not vouch for the new native artifacts, even when sizes match.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn run_and_test_repair_rewritten_workspace_artifacts() {
    if !sdk_named() {
        return;
    }
    for command in ["run", "test"] {
        let root = scratch(&format!("build-repair-{command}"));
        let source = write(&root, "src/stamped.hgl", SOURCE);
        let app = write(&root, "src/app.hgl", APP);
        let ninja = NinjaTrace::new(&root);
        let workspace = argument(&ninja.workspace);
        let sources = argument(&root.join("src"));
        let args = [command, &sources, "--target", "hgraph", "--out", &workspace];
        let (changed, original, replacement, executable, expected) = if command == "test" {
            (
                &source,
                SOURCE,
                SOURCE.replace("== 5", "== 6"),
                "bin/test-demo-stamped",
                "passed   executable  demo.stamped::sums\n",
            )
        } else {
            (
                &app,
                APP,
                APP.replace("51", "52"),
                "run/app-demo-app",
                "Z  51\n",
            )
        };
        let invoke = || success(ninja.hgl(&args).output().unwrap());
        assert!(invoke().contains(expected));
        let stamp = ninja.workspace.join(".hgl-built.json");
        let old_stamp = fs::read(&stamp).unwrap();
        let executable = format!("{executable}{}", std::env::consts::EXE_SUFFIX);
        let reject = || {
            fs::write(changed, "module\n").unwrap();
            assert!(!ninja.hgl(&args).output().unwrap().status.success());
            assert!(!stamp.exists());
            fs::write(changed, original).unwrap();
        };

        // Model an older driver writing the same generated paths and
        // invoking Ninja without replacing this command's stamp.
        fs::write(changed, replacement).unwrap();
        success(
            ninja
                .hgl(&["emit", &sources, "--out", &workspace])
                .output()
                .unwrap(),
        );
        success(
            Command::new(&ninja.native)
                .args(["-C", &workspace, &executable])
                .output()
                .unwrap(),
        );
        assert_eq!(fs::read(&stamp).unwrap(), old_stamp);
        reject();
        assert!(invoke().contains(expected));
        assert_eq!(ninja.calls(), 2);

        let path = ninja.workspace.join(executable);
        let mut broken = fs::read(&path).unwrap();
        broken[0] ^= u8::MAX;
        for (replacement, calls) in [(broken.as_slice(), 3), (b"foreign artifact".as_slice(), 4)] {
            publish_executable(
                &path,
                replacement,
                fs::metadata(&path).unwrap().permissions(),
            );
            reject();
            assert!(invoke().contains(expected));
            assert_eq!(ninja.calls(), calls);
        }
        assert!(invoke().contains(expected));
        assert_eq!(ninja.calls(), 4);

        fs::set_permissions(&path, fs::Permissions::from_mode(0o655)).unwrap();
        // A privileged test runner can execute with only the group or other bit.
        if Command::new("/bin/test")
            .arg("-x")
            .arg(&path)
            .status()
            .unwrap()
            .success()
        {
            fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        }
        reject();
        assert!(invoke().contains(expected));
        assert_ne!(fs::metadata(&path).unwrap().permissions().mode() & 0o111, 0);
        assert_eq!(ninja.calls(), 5);
        assert!(invoke().contains(expected));
        assert_eq!(ninja.calls(), 5);
    }
}

/// A compiler probe interrupted under the workspace lock withdraws reuse.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn interrupted_compiler_probe_preserves_digests_and_withdraws_reuse() {
    if !sdk_named() {
        return;
    }
    let root = scratch("interrupted-compiler-probe");
    write(&root, "src/stamped.hgl", SOURCE);
    let app = write(&root, "src/app.hgl", APP);
    let ninja = NinjaTrace::new(&root);
    let compiler = root.join("bin/compiler");
    let probe = root.join("probe");
    publish_executable(
        &compiler,
        &br#"#!/bin/sh
if [ "$1" = -dM ] && [ "$2" = -E ] && [ -n "$HGL_TEST_PROBE" ]; then
    touch "$HGL_TEST_PROBE"
    attempt=0
    while [ ! -f "$HGL_TEST_PROBE.release" ] && [ "$attempt" -lt 3000 ]; do
        attempt=$((attempt + 1))
        sleep 0.02
    done
fi
exec "$HGL_TEST_REAL_CXX" "$@"
"#[..],
        fs::Permissions::from_mode(0o755),
    );
    let real = real_cxx();
    let build = || {
        let mut command = ninja.hgl(&[
            "build",
            &argument(&root.join("src")),
            "--out",
            &argument(&ninja.workspace),
            "--format",
            "json",
        ]);
        command
            .env("CXX", &compiler)
            .env("HGL_TEST_REAL_CXX", &real);
        command
    };
    success(build().output().unwrap());
    let active = ninja.workspace.join(".hgl-built.json");
    let previous = ninja.workspace.join(".hgl-previous-build.json");
    let prior: Value = serde_json::from_slice(&fs::read(&active).unwrap()).unwrap();
    fs::write(&app, APP.replace("51", "52")).unwrap();

    let building = build()
        .env("HGL_TEST_PROBE", &probe)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let started = wait_until(|| probe.is_file());
    let interrupted = interrupt_held(building, &probe.with_extension("release"));
    assert!(started);
    assert_eq!(interrupted.status.code(), Some(2));
    assert!(text(&interrupted.stderr).contains("build was interrupted"));
    assert!(!active.exists());
    let saved: Value = serde_json::from_slice(&fs::read(previous).unwrap()).unwrap();
    assert_eq!(prior["artifacts"], saved["artifacts"]);
    assert_eq!(ninja.calls(), 1);

    fs::write(app, APP).unwrap();
    let recovered: Value = serde_json::from_str(&success(build().output().unwrap())).unwrap();
    assert_eq!(recovered["reused"], false);
    assert_eq!(ninja.calls(), 2);
    let warm: Value = serde_json::from_str(&success(build().output().unwrap())).unwrap();
    assert_eq!(warm["reused"], true);
    assert_eq!(ninja.calls(), 2);
}

/// Debug mappings and the reuse key follow the absolute spelling of a source path.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn debug_paths_follow_the_invoking_directory() {
    if !sdk_named() {
        return;
    }
    let root = scratch("debug-relative-source");
    let ninja = NinjaTrace::new(&root);
    let relative = r#"<src "A">/stepping.hgl"#;
    for dir in ["one", "two"] {
        write(&root.join(dir), relative, SOURCE);
    }
    for (dir, reused, calls) in [("one", false, 1), ("two", false, 2), ("two", true, 2)] {
        let cwd = root.join(dir);
        let output = ninja
            .hgl(&[
                "build",
                relative,
                "--out",
                &argument(&ninja.workspace),
                "--debug",
                "--tests",
                "--format",
                "json",
            ])
            .current_dir(&cwd)
            .output()
            .unwrap();
        let value: Value = serde_json::from_str(&success(output)).unwrap();
        assert_eq!(value["reused"], reused);
        assert_eq!(ninja.calls(), calls);
        let absolute = fs::canonicalize(&cwd).unwrap().join(relative);
        let mapped = serde_json::to_string(&argument(&absolute)).unwrap();
        let module =
            fs::read_to_string(ninja.workspace.join("modules/mod-demo-stamped.cpp")).unwrap();
        assert!(
            module
                .lines()
                .any(|line| line.trim_start().starts_with("#line ") && line.ends_with(&mapped)),
            "{mapped}"
        );
        assert!(
            ninja
                .workspace
                .join("debug-sources/core.hgl.source")
                .is_file()
        );
    }
}

/// A failed Ninja invocation can still leave an executable and its objects.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn clean_owns_outputs_linked_before_ninja_fails() {
    if !sdk_named() {
        return;
    }
    let root = scratch("clean-after-link-failure");
    let source = write(&root, "stamped.hgl", SOURCE);
    let ninja = NinjaTrace::new(&root);
    let workspace = argument(&ninja.workspace);
    let failed = ninja
        .hgl(&["build", &source, "--out", &workspace, "--tests"])
        .env("HGL_TEST_BUILD_FAIL_AFTER_LINK", "1")
        .output()
        .unwrap();
    assert_eq!(failed.status.code(), Some(2));
    assert!(text(&failed.stderr).contains("The test stopped Ninja after linking."));
    assert!(!ninja.workspace.join(".hgl-built.json").exists());
    let executable = ninja.workspace.join(format!(
        "bin/test-demo-stamped{}",
        std::env::consts::EXE_SUFFIX
    ));
    let object = ninja.workspace.join("obj/tests/test-demo-stamped.o");
    assert!(executable.is_file());
    fs::write(&object, "edited after the failure").unwrap();
    success(
        ninja
            .hgl(&["build", &source, "--out", &workspace, "--clean"])
            .output()
            .unwrap(),
    );
    assert!(!executable.exists());
    assert_eq!(
        fs::read_to_string(object).unwrap(),
        "edited after the failure"
    );
}

/// #3790, TST-1, TST-13 to TST-15. Growing the registration of one
/// module must neither run a neighbour nor forget a previous selection.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn named_tests_extend_partial_builds() {
    if !sdk_named() {
        return;
    }
    let root = scratch("named-build");
    write(
        &root,
        "src/desk.hgl",
        "module desk\n\
        test first {\n\
            impl const fn lt_(lhs: i64, rhs: i64) -> bool => true\n\
            assert 2 < 1\n\
        }\n\
        test second { assert answer() == 7 }\n\
        test rejected {\n\
            # expect-error(type, \"type.mismatch\")\n\
            assert 1\n\
        }\n",
    );
    write(
        &root,
        "src/part.hgl",
        "module desk part other\nconst fn answer() -> i64 => 7\n",
    );
    write(
        &root,
        "src/another.hgl",
        "module another\ntest first { assert 1 < 2 }\n",
    );
    let ninja = NinjaTrace::new(&root);
    let sources = argument(&root.join("src"));
    let workspace = argument(&ninja.workspace);
    let invoke = |args: &[&str]| {
        ninja
            .hgl(&["test", &sources, "--target", "hgraph", "--keep", &workspace])
            .args(args)
            .output()
            .unwrap()
    };
    let named = |name| success(invoke(&["--test", name]));
    let first = named("desk::first");
    assert!(
        first.contains("passed   executable  desk::first\n"),
        "{first}"
    );
    let other = ninja.workspace.join("obj/modules/mod-desk.part-other.o");
    let another = ninja.workspace.join("obj/modules/mod-another.o");
    let shared = ninja.workspace.join("obj/modules/mod-desk.o");
    let modified = || fs::metadata(&shared).unwrap().modified().unwrap();
    let compiled = modified();
    assert!(!other.exists() && !another.exists());
    assert_eq!(
        fs::read_dir(ninja.workspace.join("bin")).unwrap().count(),
        1
    );
    assert_eq!(named("desk::first"), first);
    assert!(named("rejected").contains("passed   rejection   desk::rejected"));
    let unknown = invoke(&["--test", "absent"]);
    assert!(!unknown.status.success());
    assert!(text(&unknown.stderr).contains("no test is named `absent`"));
    assert_eq!(ninja.calls(), 1);

    assert!(named("second").contains("passed   executable  desk::second"));
    assert!(other.is_file() && !another.exists());
    assert_eq!(named("desk::first"), first);
    assert_eq!(modified(), compiled);
    assert_eq!(ninja.calls(), 2);
    let both = named("first");
    assert!(both.contains("another::first") && both.contains("desk::first"));
    assert!(another.is_file());
    assert_eq!(ninja.calls(), 3);
    let full = success(invoke(&[]));
    assert_eq!(ninja.calls(), 4);
    assert_eq!(success(invoke(&[])), full);
    assert_eq!(ninja.calls(), 4);
    let fresh = success(
        ninja
            .hgl(&[
                "test",
                &sources,
                "--target",
                "hgraph",
                "--keep",
                &argument(&root.join("fresh")),
            ])
            .output()
            .unwrap(),
    );
    assert_eq!(full, fresh);
}

/// #3790, UNIT-14, RUN-1: keep earlier launches and require a full build
/// to compile a module neither application needs.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn runs_extend_the_application_inventory() {
    if !sdk_named() {
        return;
    }
    let root = scratch("application-inventory");
    write(&root, "src/stamped.hgl", SOURCE);
    write(&root, "src/app.hgl", APP);
    write(
        &root,
        "src/other.hgl",
        &APP.replace("demo.app", "demo.other").replace("51", "52"),
    );
    write(
        &root,
        "src/unused.hgl",
        "module unused\nconst fn left() -> bool => true\n",
    );
    let ninja = NinjaTrace::new(&root);
    let sources = argument(&root.join("src"));
    let workspace = argument(&ninja.workspace);
    let run = |path| {
        success(
            ninja
                .hgl(&["run", &sources, "--application", path, "--keep", &workspace])
                .output()
                .unwrap(),
        )
    };
    let first = run("demo.app");
    assert!(first.contains("Z  51\n"), "{first}");
    let unused = ninja.workspace.join("obj/modules/mod-unused.o");
    assert!(
        !ninja
            .workspace
            .join("obj/modules/mod-demo-other.o")
            .exists()
    );
    assert_eq!(
        fs::read_dir(ninja.workspace.join("run")).unwrap().count(),
        1
    );
    assert!(run("demo.other").contains("Z  52\n"));
    assert_eq!(run("demo.app"), first);
    assert_eq!(ninja.calls(), 2);
    assert!(!unused.exists());
    let build = || {
        serde_json::from_str::<Value>(&success(
            ninja
                .hgl(&["build", &sources, "--out", &workspace, "--format", "json"])
                .output()
                .unwrap(),
        ))
        .unwrap()
    };
    assert_eq!(build()["reused"], false);
    assert!(unused.is_file());
    assert_eq!(build()["reused"], true);
    assert_eq!(run("demo.app"), first);
    assert_eq!(ninja.calls(), 3);
}

/// TST-14, TST-17: file and kind selectors change the executions without
/// changing the native inventory shared by subsequent test invocations.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn changing_test_paths_and_kinds_reuses_the_full_build() {
    if !sdk_named() {
        return;
    }
    let root = scratch("build-test-paths");
    write(
        &root,
        "src/dependency.hgl",
        "module selected.dependency\nexport const fn answer() -> i64 => 7\n",
    );
    let first = write(
        &root,
        "src/first file.hgl",
        concat!(
            "module selected.first\n",
            "use selected.dependency::{answer}\n",
            "test unit { assert answer() == 7 }\n",
            "integration_test integration_first { assert true }\n",
        ),
    );
    let second = write(
        &root,
        "src/sub/second.hgl",
        concat!(
            "module selected.second\n",
            "const fn kept() -> set<i64> => [1, 2]\n",
            "# expect-error(type, \"type.mismatch\")\n",
            "const fn outside_mismatch() -> i64 => true\n",
            "test failing_unit { assert false }\n",
            "integration_test integration_second { assert true }\n",
            "integration_test rejected_integration {\n",
            "    let held: set<i64> = [3]\n",
            "    # expect-error(type, \"type.mismatch\")\n",
            "    assert true\n",
            "}\n",
        ),
    );
    let ninja = NinjaTrace::new(&root);
    let source = argument(&root.join("src"));
    let workspace = argument(&ninja.workspace);
    let run = |options: &[&str]| {
        ninja
            .hgl(&["test", &source, "--target", "hgraph", "--keep", &workspace])
            .args(options)
            .output()
            .unwrap()
    };

    let cold = run(&["--test", "rejected_integration"]);
    let written = text(&cold.stdout);
    assert_eq!(
        cold.status.code(),
        Some(1),
        "{written}{}",
        text(&cold.stderr)
    );
    assert!(written.contains("FAILED   rejection   selected.second::rejected_integration"));
    assert_eq!(written.matches(": not reported").count(), 1, "{written}");
    let check_warning_order = |output: &Output| {
        let stderr = text(&output.stderr);
        let baseline = stderr
            .find("=> [1, 2]")
            .unwrap_or_else(|| panic!("{stderr}"));
        let owner = stderr.find("= [3]").unwrap_or_else(|| panic!("{stderr}"));
        assert!(baseline < owner, "{stderr}");
        assert_eq!(
            stderr.matches("warning[sequence.braces_expected]").count(),
            2,
            "{stderr}"
        );
    };
    check_warning_order(&cold);
    assert_eq!(ninja.calls(), 0);

    let written = success(run(&["--test-path", &first]));
    assert!(
        written.contains("passed   executable  selected.first::unit\n"),
        "{written}"
    );
    assert!(!written.contains("integration_first"), "{written}");
    assert!(!written.contains("failing_unit"), "{written}");
    assert!(!written.contains("outside_mismatch"), "{written}");
    assert_eq!(ninja.calls(), 1);

    let stamp: Value =
        serde_json::from_slice(&fs::read(ninja.workspace.join(".hgl-built.json")).unwrap())
            .unwrap();
    let cases = stamp["program"]["tests"].as_array().unwrap();
    assert_eq!(cases.len(), 4);
    assert!(cases.iter().all(|case| case["kind"] == "executable"));

    let selected = run(&["--test-path", &second, "--integration-only"]);
    let written = text(&selected.stdout);
    assert_eq!(
        selected.status.code(),
        Some(1),
        "{written}{}",
        text(&selected.stderr)
    );
    assert!(
        written.contains("passed   executable  selected.second::integration_second\n"),
        "{written}"
    );
    assert!(!written.contains("integration_first"), "{written}");
    assert!(!written.contains("failing_unit"), "{written}");
    assert!(written.contains("const fn outside_mismatch\n"), "{written}");
    assert!(
        written.contains("FAILED   rejection   selected.second::rejected_integration\n"),
        "{written}"
    );
    assert_eq!(ninja.calls(), 1);

    assert_eq!(written.matches(": not reported").count(), 1, "{written}");

    let selected = run(&["--integration-only"]);
    let written = text(&selected.stdout);
    assert_eq!(
        selected.status.code(),
        Some(1),
        "{written}{}",
        text(&selected.stderr)
    );
    assert!(
        written.contains("passed   executable  selected.first::integration_first\n"),
        "{written}"
    );
    assert!(
        written.contains("passed   executable  selected.second::integration_second\n"),
        "{written}"
    );
    assert!(!written.contains("failing_unit"), "{written}");
    assert!(written.contains("const fn outside_mismatch\n"), "{written}");
    let reused = run(&["--test", "rejected_integration"]);
    assert_eq!(reused.status.code(), Some(1));
    check_warning_order(&reused);

    let build = ninja
        .hgl(&[
            "build",
            &source,
            "--out",
            &workspace,
            "--tests",
            "--optimise",
            "none",
        ])
        .output()
        .unwrap();
    check_warning_order(&build);
    success(build);

    let unknown = run(&["--test", "absent"]);
    assert_eq!(unknown.status.code(), Some(1));
    let stderr = text(&unknown.stderr);
    let warning = stderr
        .find("=> [1, 2]")
        .unwrap_or_else(|| panic!("{stderr}"));
    let error = stderr
        .find("no test is named `absent`")
        .unwrap_or_else(|| panic!("{stderr}"));
    assert!(warning < error, "{stderr}");
    assert!(!stderr.contains("= [3]"), "{stderr}");
    assert_eq!(ninja.calls(), 1);
}

/// #3789: discovery and SDK failures invalidate the production stamp even
/// when the mixed workspace was created first. A valid run can use either.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn failed_runs_withdraw_only_production_in_either_layout() {
    if !sdk_named() {
        return;
    }
    for first_tests in [true, false] {
        let root = scratch(if first_tests {
            "mixed-first"
        } else {
            "production-first"
        });
        write(&root, "src/stamped.hgl", SOURCE);
        write(&root, "src/app.hgl", APP);
        let ninja = NinjaTrace::new(&root);
        let sources = argument(&root.join("src"));
        let workspace = argument(&ninja.workspace);
        let build = |tests: bool| {
            let mut command =
                ninja.hgl(&["build", &sources, "--out", &workspace, "--format", "json"]);
            if tests {
                command.arg("--tests");
            }
            serde_json::from_str::<Value>(&success(command.output().unwrap())).unwrap()
        };
        let run =
            |path: &str| ninja.hgl(&["run", path, "--target", "hgraph", "--keep", &workspace]);
        build(first_tests);
        let other = build(!first_tests);
        let child = Path::new(other["workspace"].as_str().unwrap());
        let (production, mixed) = if first_tests {
            (child, ninja.workspace.as_path())
        } else {
            (ninja.workspace.as_path(), child)
        };
        for missing in [true, false] {
            assert!(production.join(".hgl-built.json").is_file());
            let failed = if missing {
                run(&argument(&root.join("missing"))).output().unwrap()
            } else {
                run(&sources)
                    .env("HGL_HGRAPH_SDK", root.join("missing"))
                    .output()
                    .unwrap()
            };
            assert!(!failed.status.success());
            assert!(!production.join(".hgl-built.json").exists());
            assert!(mixed.join(".hgl-built.json").is_file());
            assert_eq!(build(true)["reused"], true);
            let calls = ninja.calls();
            success(run(&sources).output().unwrap());
            assert_eq!(ninja.calls(), calls);
            assert_eq!(build(false)["reused"], false);
        }
    }
}

/// #3789: a foreign test directory cannot block an ordinary rebuild, and
/// creating a test inventory there must leave handwritten files intact.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_run_ignores_an_unusable_test_inventory() {
    if !sdk_named() {
        return;
    }
    let root = scratch("foreign-tests");
    write(&root, "src/stamped.hgl", SOURCE);
    write(&root, "src/app.hgl", APP);
    let ninja = NinjaTrace::new(&root);
    let sources = argument(&root.join("src"));
    let workspace = argument(&ninja.workspace);
    let run = || {
        success(
            ninja
                .hgl(&["run", &sources, "--target", "hgraph", "--keep", &workspace])
                .output()
                .unwrap(),
        )
    };
    let tests = || {
        ninja
            .hgl(&["build", &sources, "--tests", "--out", &workspace])
            .output()
            .unwrap()
    };
    let child = ninja.workspace.join(".hgl-tests");
    write(&ninja.workspace, ".hgl-tests", "keep");
    run();
    write(&root, "src/app.hgl", &APP.replace("51", "52"));
    assert!(run().contains("  52\n"));
    assert!(!tests().status.success());
    assert_eq!(fs::read(&child).unwrap(), b"keep");
    fs::remove_file(&child).unwrap();
    write(&child, ".hgl-lock", "");
    write(&child, "build.ninja", "handwritten");
    write(&root, "src/app.hgl", &APP.replace("51", "53"));
    assert!(run().contains("  53\n"));
    assert!(!tests().status.success());
    assert_eq!(fs::read(child.join("build.ninja")).unwrap(), b"handwritten");
    fs::remove_file(child.join("build.ninja")).unwrap();
    success(tests());
}

/// #3789: a foreign production child blocks a rebuild, but a run can
/// still use the verified mixed application under the outer lock.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_run_reuses_mixed_output_beside_a_foreign_production_child() {
    if !sdk_named() {
        return;
    }
    let root = scratch("foreign-production");
    write(&root, "src/stamped.hgl", SOURCE);
    write(&root, "src/app.hgl", APP);
    let ninja = NinjaTrace::new(&root);
    let sources = argument(&root.join("src"));
    let workspace = argument(&ninja.workspace);
    success(
        ninja
            .hgl(&["build", &sources, "--tests", "--out", &workspace])
            .output()
            .unwrap(),
    );
    let child = write(&ninja.workspace, ".hgl-production", "keep");
    let run = |path: &str| ninja.hgl(&["run", path, "--target", "hgraph", "--keep", &workspace]);
    let output = success(run(&sources).output().unwrap());
    assert!(output.contains("  51\n"), "{output}");
    let stamp = ninja.workspace.join(".hgl-built.json");
    let mixed = fs::read(&stamp).unwrap();
    let application = ninja
        .workspace
        .join(format!("run/app-demo-app{}", std::env::consts::EXE_SUFFIX));
    let built = digest(&application);
    let missing = root.join("missing");
    assert!(!run(&argument(&missing)).output().unwrap().status.success());
    assert!(
        !run(&sources)
            .env("HGL_HGRAPH_SDK", &missing)
            .output()
            .unwrap()
            .status
            .success()
    );
    assert_eq!(fs::read(&stamp).unwrap(), mixed);

    write(&root, "src/app.hgl", &APP.replace("51", "52"));
    let refused = run(&sources).output().unwrap();
    assert!(!refused.status.success());
    let errors = text(&refused.stderr);
    assert!(
        errors.contains(".hgl-production is not a build directory"),
        "{errors}"
    );
    assert_eq!(fs::read(&child).unwrap(), b"keep");
    assert_eq!(digest(&application), built);
    assert_eq!(fs::read(&stamp).unwrap(), mixed);
    assert_eq!(ninja.calls(), 1);
}

/// A default build has no test executable. A test fills that coverage,
/// reuses it on a hit, and rebuilds for content changes or missing files.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn build_reuse_tracks_test_coverage_and_invalidates_by_content() {
    if !sdk_named() {
        return;
    }
    let root = scratch("build-reuse");
    let source = write(&root, "calc.hgl", CALC);
    let ninja = NinjaTrace::new(&root);
    let workspace = argument(&ninja.workspace);
    let build = ["build", &source, "--out", &workspace, "--format", "json"];
    let tests = [
        "test", &source, "--target", "hgraph", "--keep", &workspace, "--test", "sums",
    ];
    let binary = format!("bin/test-demo-calc{}", std::env::consts::EXE_SUFFIX);
    let executable = ninja.workspace.join(".hgl-tests").join(&binary);
    let description: Value =
        serde_json::from_str(&success(ninja.hgl(&build).output().unwrap())).unwrap();
    assert_eq!(description["version"], 1);
    assert_eq!(description["workspace"], workspace);
    assert_eq!(description["tests"], serde_json::json!([]));
    assert!(!ninja.workspace.join(binary).exists());
    assert!(!executable.exists());
    assert_eq!(ninja.calls(), 1);

    let run = || success(ninja.hgl(&tests).output().unwrap());
    assert!(run().starts_with("passed   executable  demo.calc::sums\n"));
    assert!(executable.is_file());
    assert_eq!(ninja.calls(), 2);
    // #3789: switching back to production and then tests hits both stamps.
    let production =
        || serde_json::from_str::<Value>(&success(ninja.hgl(&build).output().unwrap())).unwrap();
    assert_eq!(production()["reused"], true);
    run();
    assert_eq!(ninja.calls(), 2);

    let old_time = fs::metadata(&source).unwrap().modified().unwrap();
    File::options()
        .write(true)
        .open(&source)
        .unwrap()
        .set_modified(std::time::SystemTime::now())
        .unwrap();
    run();
    assert_eq!(ninja.calls(), 2);
    fs::write(
        &source,
        CALC.replace("total(2, 3) == 5", "total(2, 4) == 6"),
    )
    .unwrap();
    File::options()
        .write(true)
        .open(&source)
        .unwrap()
        .set_times(FileTimes::new().set_modified(old_time))
        .unwrap();
    run();
    assert_eq!(ninja.calls(), 3);
    // A test-only edit changes the source key for both inventories. The
    // production check runs again, but its generated objects stay intact.
    let objects = native_times(&ninja.workspace.join("obj"));
    assert_eq!(production()["reused"], false);
    assert_eq!(native_times(&ninja.workspace.join("obj")), objects);
    run();
    assert_eq!(ninja.calls(), 4);

    let flags = std::env::var("HGL_CPP_FLAGS").unwrap_or_default() + " -DHGL_TEST_STAMP_FLAG=1";
    let flagged = || {
        success(
            ninja
                .hgl(&tests)
                .env("HGL_CPP_FLAGS", &flags)
                .output()
                .unwrap(),
        )
    };
    flagged();
    assert_eq!(ninja.calls(), 5);
    fs::remove_file(&executable).unwrap();
    flagged();
    assert!(executable.is_file());
    assert_eq!(ninja.calls(), 6);

    #[cfg(target_os = "linux")]
    {
        // Give the same executable machinery a distinct compiler version.
        // Linux permits a patched version string in this disposable ELF.
        let compiler = hgl_test_paths::path!("CARGO_BIN_EXE_hgl");
        let other = root.join("other-hgl");
        let mut bytes = fs::read(compiler).unwrap();
        let version = concat!(env!("CARGO_PKG_VERSION"), " (hgraph ").as_bytes();
        let at = bytes
            .windows(version.len())
            .position(|window| window == version)
            .unwrap();
        bytes[at] = if bytes[at] == b'9' { b'8' } else { b'9' };
        publish_executable(
            &other,
            bytes.as_slice(),
            fs::metadata(compiler).unwrap().permissions(),
        );
        let version_of = |hgl: &Path| success(Command::new(hgl).arg("--version").output().unwrap());
        assert_ne!(version_of(compiler), version_of(&other));
        success(
            ninja
                .command(&other, &tests)
                .env("HGL_CPP_FLAGS", &flags)
                .output()
                .unwrap(),
        );
        assert_eq!(ninja.calls(), 7);
    }
}

/// Application replacements are part of its input key (RUN-2).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn build_reuse_tracks_application_replacements() {
    if !sdk_named() {
        return;
    }
    let root = scratch("build-replacements");
    write(&root, "src/ticks.hgl", TICKS);
    write(&root, "src/backtest.hgl", BACKTEST);
    let ninja = NinjaTrace::new(&root);
    let sources = argument(&root.join("src"));
    let workspace = argument(&ninja.workspace);
    success(
        ninja
            .hgl(&[
                "build",
                &sources,
                "--out",
                &workspace,
                "--arg",
                "values=[2]",
            ])
            .output()
            .unwrap(),
    );
    assert!(!ninja.workspace.join("results").exists());
    assert_eq!(ninja.calls(), 1);
    let run = |value| {
        success(
            ninja
                .hgl(&["run", &sources, "--keep", &workspace, "--arg", value])
                .output()
                .unwrap(),
        )
    };
    assert!(run("values=[2]").contains("Z  4\n"));
    assert_eq!(ninja.calls(), 1);
    assert!(run("values=[7]").contains("Z  14\n"));
    assert_eq!(ninja.calls(), 2);
}

/// The test waits for the in-progress build of its workspace and runs
/// the executable the build stamped.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_test_waits_for_its_workspaces_build() {
    if !sdk_named() {
        return;
    }
    let root = scratch("build-lock");
    let example = "/** A test from the module's documentation.\n\nExamples:\n    ```hgl\n    assert true\n    ```\n*/\n";
    let source = write(&root, "calc.hgl", &format!("{example}{CALC}"));
    let ninja = NinjaTrace::new(&root);
    let workspace = argument(&ninja.workspace);
    let release = root.join("release");
    let mut build = ninja
        .hgl(&[
            "build",
            &source,
            "--out",
            &workspace,
            "--tests",
            "--optimise",
            "none",
        ])
        .env("HGL_TEST_BUILD_HOLD", &release)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    assert!(wait_until(|| ninja.calls() == 1));
    assert!(build.try_wait().unwrap().is_none());
    let mut test = ninja
        .hgl(&[
            "test", &source, "--target", "hgraph", "--keep", &workspace, "--test", "sums",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The build is held until its lock has been refused to the test.
    let mut heard = Heard::of(&mut test);
    let refused = heard.until(WAITING);
    fs::write(release, "").unwrap();
    let tested = heard.ended(test);
    success(build.wait_with_output().unwrap());
    assert!(
        refused,
        "the test waits for the workspace: {}",
        text(&tested.stderr)
    );
    assert!(success(tested).contains("demo.calc::sums"));
    let selected = "demo.calc::[module]#example-1";
    let example = ninja
        .hgl(&[
            "test", &source, "--target", "hgraph", "--keep", &workspace, "--test", selected,
        ])
        .output()
        .unwrap();
    assert!(success(example).contains(&format!("passed   executable  {selected}")));
    assert_eq!(ninja.calls(), 1);
}

/// A stop during preparation exits even when the workspace lock is held.
#[cfg(target_os = "linux")]
#[cfg(feature = "nightly")]
#[test]
fn a_stop_while_preparing_exits_without_waiting_for_the_workspace() {
    let root = scratch("stop-before-build");
    let source = write(&root, "calc.hgl", CALC);
    let workspace = root.join("workspace");
    fs::create_dir(&workspace).unwrap();
    let lock_path = workspace.join(".hgl-lock");
    let lock = File::create(&lock_path).unwrap();
    lock.lock().unwrap();
    let mut build = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .args(["build", &source, "--out", &argument(&workspace)])
        .env(super::common::PROGRESS, "off")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let ready = blocked_on_lock(&build);
    let signalled = ready
        && Command::new("kill")
            .args(["-TERM", &build.id().to_string()])
            .status()
            .unwrap()
            .success();
    let stopped = signalled && wait_until(|| build.try_wait().unwrap().is_some());
    if !stopped {
        let _ = build.kill();
    }
    let output = build.wait_with_output().unwrap();
    assert!(ready, "hgl waits for its workspace lock");
    assert!(
        stopped,
        "hgl stopped while the workspace lock was still held"
    );
    assert_eq!(output.status.code(), Some(2));
    assert!(text(&output.stderr).contains("build was interrupted"));
    assert!(!workspace.join(".hgl-built.json").exists());
    drop(lock);
}

/// An interrupt of the builder alone leaves no successful stamp behind.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_interrupted_build_leaves_no_stamp() {
    if !sdk_named() {
        return;
    }
    let root = scratch("build-stop");
    let source = write(&root, "calc.hgl", CALC);
    let ninja = NinjaTrace::new(&root);
    let workspace = argument(&ninja.workspace);
    let arguments = ["build", &source, "--out", &workspace];
    success(ninja.hgl(&arguments).output().unwrap());
    let stamp = ninja.workspace.join(".hgl-built.json");
    assert!(stamp.is_file());
    fs::write(
        &source,
        CALC.replace("total(2, 3) == 5", "total(2, 4) == 6"),
    )
    .unwrap();
    let release = root.join("release");
    let build = ninja
        .hgl(&arguments)
        .env("HGL_TEST_BUILD_HOLD", &release)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    assert!(wait_until(|| ninja.calls() == 2));
    let output = interrupt_held(build, &release);
    assert_eq!(ninja.calls_to("ended"), 1, "the first stop waits for Ninja");
    assert_eq!(output.status.code(), Some(2));
    assert!(text(&output.stderr).contains("build was interrupted"));
    assert!(!stamp.exists());
    success(ninja.hgl(&arguments).output().unwrap());
    assert!(stamp.is_file());
    assert_eq!(ninja.calls(), 3);
}

/// Stopping hgl alone during a run's build must prevent publication
/// and keep the application from starting.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_run_interrupted_during_the_build_leaves_no_stamp() {
    if !sdk_named() {
        return;
    }
    let root = scratch("build-run-stop");
    write(&root, "src/stamped.hgl", SOURCE);
    let app = write(&root, "src/app.hgl", APP);
    let ninja = NinjaTrace::new(&root);
    let arguments = [
        "run",
        &argument(&root.join("src")),
        "--out",
        &argument(&ninja.workspace),
    ];
    assert!(success(ninja.hgl(&arguments).output().unwrap()).contains("Z  51\n"));
    let stamp = ninja.workspace.join(".hgl-built.json");
    assert!(stamp.is_file());
    fs::write(app, APP.replace("51", "52")).unwrap();
    let release = root.join("release");
    let run = ninja
        .hgl(&arguments)
        .env("HGL_TEST_BUILD_HOLD", &release)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    assert!(wait_until(|| ninja.calls() == 2));
    let stopped = interrupt_held(run, &release);
    assert_eq!(stopped.status.code(), Some(2));
    assert!(text(&stopped.stderr).contains("build was interrupted"));
    assert!(stopped.stdout.is_empty());
    assert!(!stamp.exists());
    assert!(success(ninja.hgl(&arguments).output().unwrap()).contains("Z  52\n"));
    assert!(stamp.is_file());
}

/// The first stop waits for Ninja. A second stop exits the driver and
/// the native builder receives the existing parent-death signal.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_second_stop_exits_while_waiting_for_ninja() {
    if !sdk_named() {
        return;
    }
    let root = scratch("second-build-stop");
    let source = write(&root, "calc.hgl", CALC);
    let ninja = NinjaTrace::new(&root);
    let workspace = argument(&ninja.workspace);
    let arguments = ["build", &source, "--out", &workspace];
    let stopped = root.join("ninja-stopped");
    let mut build = ninja
        .hgl(&arguments)
        .env("HGL_TEST_BUILD_TERM", &stopped)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let signal = |name: &str, pid: u32| {
        Command::new("kill")
            .args([name, &pid.to_string()])
            .status()
            .unwrap()
            .success()
    };
    let started = wait_until(|| ninja.calls() == 1);
    let first = started && signal("-INT", build.id());
    let mut heard = Heard::of(&mut build);
    let counted = first && heard.until(STOPPING);
    let waiting = counted && build.try_wait().unwrap().is_none() && !stopped.exists();
    let second = waiting && signal("-TERM", build.id());
    // Nothing else ends it: Ninja is released only below.
    let exited = second && wait_until(|| build.try_wait().unwrap().is_some());
    if !exited {
        let _ = build.kill();
    }
    let output = heard.ended(build);
    let said = text(&output.stderr);
    let child_exited = started && wait_until(|| stopped.is_file());
    fs::write(stopped.with_extension("release"), "").unwrap();
    assert!(waiting, "the first stop waits for Ninja: {said}");
    assert!(exited, "the second stop exits hgl while Ninja is held");
    assert!(child_exited, "Ninja was told its parent exited");
    assert_eq!(output.status.code(), Some(2));
    assert!(said.contains("build was interrupted"), "{said}");
    assert!(!ninja.workspace.join(".hgl-built.json").exists());
}

/// A nested native job holds the workspace until it exits, even when
/// its launcher and hgl have both stopped and its stdin is /dev/null.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_retry_waits_for_native_jobs_after_two_stops() {
    if !sdk_named() {
        return;
    }
    let root = scratch("native-job-lock");
    let source = write(&root, "stamped.hgl", SOURCE);
    let ninja = NinjaTrace::new(&root);
    let workspace = argument(&ninja.workspace);
    let arguments = ["test", &source, "--target", "hgraph", "--out", &workspace];
    write(
        &ninja.workspace,
        "hold.ninja",
        "rule hold\n  command = sh hold.sh\nbuild job-done: hold\n",
    );
    write(
        &ninja.workspace,
        "hold.sh",
        r#"touch job-started
attempt=0
while [ "$attempt" -lt 3000 ]; do
    if [ -f job-release ]; then
        printf '%s\n' job-ended >>"$HGL_TEST_BUILD_TRACE"
        touch job-done
        exit 0
    fi
    attempt=$((attempt + 1))
    sleep 0.02
done
exit 1
"#,
    );
    let launcher_stopped = root.join("launcher-stopped");
    let stderr = root.join("first-build.stderr");
    let mut first = ninja
        .hgl(&arguments)
        .env("HGL_TEST_BUILD_HOLD_JOB", "1")
        .env("HGL_TEST_BUILD_TERM", &launcher_stopped)
        .stdout(Stdio::null())
        .stderr(File::create(&stderr).unwrap())
        .spawn()
        .unwrap();
    assert!(wait_until(|| ninja.workspace.join("job-started").is_file()));
    let signal = |name: &str| {
        assert!(
            Command::new("kill")
                .args([name, &first.id().to_string()])
                .status()
                .unwrap()
                .success()
        );
    };
    signal("-INT");
    assert!(wait_until(|| {
        fs::read_to_string(&stderr).is_ok_and(|said| said.contains(STOPPING))
    }));
    signal("-TERM");
    assert!(wait_until(|| first.try_wait().unwrap().is_some()));
    assert!(wait_until(|| launcher_stopped.is_file()));

    let lock = File::options()
        .read(true)
        .write(true)
        .open(ninja.workspace.join(".hgl-lock"))
        .unwrap();
    let held = matches!(lock.try_lock(), Err(fs::TryLockError::WouldBlock));
    drop(lock);
    let mut retry = ninja
        .hgl(&arguments)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The job is let go only once the kernel holds the retry back for its lock.
    let mut heard = Heard::of(&mut retry);
    let refused = heard.until(WAITING);
    let blocked = refused && blocked_on_lock(&retry);
    write(&ninja.workspace, "job-release", "");
    let retried = heard.ended(retry);
    let said = text(&retried.stderr).to_string();
    let stdout = success(retried);
    assert!(wait_until(|| ninja.workspace.join("job-done").is_file()));
    assert_eq!(first.wait().unwrap().code(), Some(2));
    assert!(
        fs::read_to_string(stderr)
            .unwrap()
            .contains("build was interrupted")
    );
    assert!(held, "the earlier job still owns the workspace lock");
    assert!(blocked, "the retry is blocked on the workspace: {said}");
    let trace = fs::read_to_string(&ninja.trace).unwrap();
    let order: Vec<_> = trace
        .lines()
        .filter(|line| matches!(*line, "build" | "job-ended"))
        .collect();
    assert_eq!(
        order,
        ["build", "job-ended", "build"],
        "the retry waits for the earlier build's job"
    );
    assert!(stdout.contains("executable cases: 1 passed, 0 failed, 0 not run"));
}

/// On Linux the native builder receives a termination signal even when
/// hgl is killed without running its interrupt handler.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn ninja_stops_when_hgl_is_killed() {
    if !sdk_named() {
        return;
    }
    let root = scratch("build-parent-killed");
    let source = write(&root, "calc.hgl", CALC);
    let ninja = NinjaTrace::new(&root);
    let arguments = ["build", &source, "--keep", &argument(&ninja.workspace)];
    let stopped = root.join("ninja-stopped");
    let mut build = ninja
        .hgl(&arguments)
        .env("HGL_TEST_BUILD_TERM", &stopped)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let started = wait_until(|| ninja.calls() == 1);
    build.kill().unwrap();
    build.wait().unwrap();
    let signalled = started && wait_until(|| stopped.is_file());
    // Release the wrapper on a failure too, so it cannot outlive the test.
    fs::write(stopped.with_extension("release"), "").unwrap();
    assert!(signalled);
    assert!(!ninja.workspace.join(".hgl-built.json").exists());
    success(ninja.hgl(&arguments).output().unwrap());
    assert_eq!(ninja.calls(), 2);
}

/// The result path and command up to its workspace argument.
const LAUNCHES: [(&str, &str, &[&str]); 2] = [
    (
        "run-input",
        "results/app-demo-app.run.txt",
        &["run", "--target", "hgraph", "--keep"],
    ),
    (
        "debug-input",
        "results.txt",
        &[
            "build",
            "--target",
            "hgraph",
            "--debug",
            "--application",
            "demo.app",
            "--format",
            "json",
            "--out",
        ],
    ),
];

fn check_collision(rejected: Output, source: &Path, app: &Path) {
    assert_eq!(fs::read(source).unwrap(), SOURCE.as_bytes());
    assert_eq!(fs::read(app).unwrap(), APP.as_bytes());
    let stderr = text(&rejected.stderr);
    assert_eq!(rejected.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("would overwrite input"), "{stderr}");
    assert!(rejected.stdout.is_empty());
}

/// #3456, RUN-1: neither launch may consume a source as its result file.
/// Moving the application out of the way restores the ordinary publication.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn application_launches_preserve_both_explicit_inputs() {
    if !sdk_named() {
        return;
    }
    for (name, result, command) in LAUNCHES {
        let root = scratch(name);
        let source = write(&root, "stamped.hgl", SOURCE);
        let result = format!("out/{result}");
        let app = write(&root, &result, APP);
        let invoke = |application: &str| {
            Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
                .current_dir(&root)
                .env(super::common::PROGRESS, "off")
                .args(command)
                .args(["out", "stamped.hgl", application])
                .output()
                .unwrap()
        };
        check_collision(invoke(&result), Path::new(&source), Path::new(&app));

        let moved = root.join("app.hgl");
        fs::rename(&app, &moved).unwrap();
        // An unrelated previous result need only be writable.
        fs::write(&app, "previous result").unwrap();
        fs::set_permissions(&app, fs::Permissions::from_mode(0o200)).unwrap();
        let stdout = success(invoke("app.hgl"));
        if command[0] == "run" {
            assert!(stdout.contains("Z  51\n"), "{stdout}");
        } else {
            let description: Value = serde_json::from_str(&stdout).unwrap();
            let launch = &description["debugLaunch"];
            let record = success(super::debugger::run_debug_launch(launch));
            fs::set_permissions(&app, fs::Permissions::from_mode(0o600)).unwrap();
            assert!(
                record
                    .lines()
                    .any(|line| line.starts_with("published ") && line.ends_with("Z 51")),
                "{record}"
            );
            assert_eq!(
                fs::read(launch["arguments"][0].as_str().unwrap()).unwrap(),
                record.as_bytes()
            );
        }
        assert_eq!(fs::read(&source).unwrap(), SOURCE.as_bytes());
        assert_eq!(fs::read(moved).unwrap(), APP.as_bytes());
    }
}

/// #3456: discovery follows a link to the ordinary result. A debugger could
/// also truncate a hard link to an input. Check before and after stamp reuse.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn application_launches_protect_discovered_inputs_on_reuse() {
    use std::os::unix::fs::symlink;

    if !sdk_named() {
        return;
    }
    for (name, result, command) in LAUNCHES {
        let root = scratch(&format!("{name}-discovered"));
        let ninja = NinjaTrace::new(&root);
        let source = write(&root, "src/stamped.hgl", SOURCE);
        let app = root.join("src/app.hgl");
        if command[0] == "run" {
            write(&ninja.workspace, result, APP);
            symlink(format!("../workspace/{result}"), &app).unwrap();
        } else {
            write(&root, "src/app.hgl", APP);
            fs::create_dir_all(&ninja.workspace).unwrap();
            fs::hard_link(&app, ninja.workspace.join(result)).unwrap();
        }
        for _ in 0..2 {
            let output = ninja
                .hgl(command)
                .current_dir(&root)
                .arg(&ninja.workspace)
                .arg("src")
                .output()
                .unwrap();
            check_collision(output, Path::new(&source), &app);
            assert_eq!(
                fs::read(ninja.workspace.join(result)).unwrap(),
                APP.as_bytes()
            );
            assert_eq!(ninja.calls(), 1, "only the cold build calls Ninja");
        }
    }
}

/// The new debug command builds the requested workspace and reports an
/// executable with HGL line mappings for its debugger (RUN-1).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn build_debug_reports_the_application_launch() {
    if !sdk_named() {
        return;
    }
    let root = scratch("build-debug");
    for directory in ["first", "second"] {
        write(&root, &format!("{directory}/src/ticks.hgl"), TICKS);
        write(&root, &format!("{directory}/src/backtest.hgl"), BACKTEST);
    }
    let ninja = NinjaTrace::new(&root);
    let workspace = argument(&ninja.workspace);
    for directory in ["first", "second"] {
        let current = root.join(directory);
        let result = success(
            ninja
                .hgl(&[
                    "build",
                    "src",
                    "--debug",
                    "--out",
                    &workspace,
                    "--format",
                    "json",
                    "--application",
                    "demo.ticks.backtest",
                ])
                .current_dir(&current)
                .output()
                .unwrap(),
        );
        let launch: Value = serde_json::from_str(&result).unwrap();
        assert_eq!(launch["version"], 1);
        assert_eq!(launch["workspace"], workspace);
        assert_eq!(launch["reused"], false, "{launch}");
        let launch = &launch["debugLaunch"];
        assert!(launch.get("version").is_none());
        let executable = launch["executable"].as_str().unwrap();
        assert!(Path::new(executable).starts_with(&ninja.workspace));
        assert!(Path::new(executable).is_file());
        assert_eq!(launch["arguments"][1], "--debug-console");
        assert!(!Path::new(launch["arguments"][0].as_str().unwrap()).exists());
        let unit = fs::read_to_string(ninja.workspace.join("modules/mod-demo-ticks-backtest.cpp"))
            .unwrap();
        let original = current.join("src/backtest.hgl");
        assert!(unit.contains(&format!("{original:?}")), "{unit}");
        #[cfg(target_os = "linux")]
        super::debugger::check_backtest_line_table(executable);
    }
    assert_eq!(ninja.calls(), 2);
}

/// A test build omits rejection owners and builds whatever their cases'
/// outcome (TST-13, TST-14). An ordinary command checks the cases too,
/// and a failing one rejects it even if the test artifacts are stamped
/// (#1940).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn ordinary_commands_check_the_sources_omitted_from_test_builds() {
    if !sdk_named() {
        return;
    }
    let root = scratch("build-with-rejections");
    write(&root, "src/ticks.hgl", TICKS);
    write(&root, "src/backtest.hgl", BACKTEST);
    write(
        &root,
        "src/rejected.hgl",
        concat!(
            "module demo.rejected\n\n",
            "# expect-error(name, \"name.unknown\")\n",
            "const fn wrong() -> i64 => true\n",
            "integration_test rejected {\n",
            "    let held: set<i64> = [3]\n",
            "    # expect-error(type, \"type.mismatch\")\n",
            "    assert 1\n",
            "}\n",
        ),
    );
    let ninja = NinjaTrace::new(&root);
    let sources = argument(&root.join("src"));
    let workspace = argument(&ninja.workspace);
    let build_tests = || {
        let output = ninja
            .hgl(&["build", &sources, "--out", &workspace, "--tests"])
            .output()
            .unwrap();
        let stderr = text(&output.stderr);
        assert_eq!(
            stderr.matches("warning[sequence.braces_expected]").count(),
            1,
            "{stderr}"
        );
        success(output);
        assert!(ninja.workspace.join(".hgl-built.json").is_file());
    };
    for ordinary in [
        ["run", &sources, "--keep", &workspace],
        ["build", &sources, "--out", &workspace],
    ] {
        build_tests();
        let output = ninja.hgl(&ordinary).output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{}", text(&output.stdout));
        let stderr = text(&output.stderr);
        assert!(stderr.contains("error[name/annotation.unmet]"), "{stderr}");
        assert!(stderr.contains("error[type/type.mismatch]"), "{stderr}");
        // TST-13, TST-14: the ordinary failure cannot run the test
        // inventory or withdraw permission for a subsequent test.
        assert!(ninja.workspace.join(".hgl-built.json").is_file());
        assert!(
            !ninja
                .workspace
                .join(".hgl-production/.hgl-built.json")
                .exists()
        );
        assert!(!ninja.workspace.join("results").exists());
    }
    assert_eq!(ninja.calls(), 1);
}

/// #4228: exercise the real compiler, its dependency files and Ninja in
/// separate workspaces for a small module and a larger multipart program.
#[test]
#[ignore = "needs the packed SDK gate"]
fn packed_objects_match_uncached_builds() {
    if std::env::var_os("HGL_PACKED_CXX").is_none_or(|path| path.is_empty()) {
        return;
    }
    let root = scratch("packed-objects");
    write(&root, "small/calc.hgl", CALC);
    for index in 0..12 {
        write(
            &root,
            &format!("large/p{index}.hgl"),
            &format!(
                "module desk part p{index}\n\
                 const fn total{index}(a: i64, b: i64) -> i64 => a + b\n\
                 test sums{index} {{ assert total{index}(2, 3) == 5 }}\n"
            ),
        );
    }
    for (name, minimum) in [("small", 2), ("large", 12)] {
        let store = tempfile::tempdir().unwrap();
        let build = |label: &str, enabled: bool| {
            let workspace = root.join(format!("{name}-{label}"));
            let mut command = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"));
            command
                .arg("build")
                .arg(root.join(name))
                .arg("--tests")
                .arg("--out")
                .arg(&workspace);
            if enabled {
                command.env("HGL_PACKED_OBJECTS", store.path());
            } else {
                // An empty launcher must produce the ordinary Ninja rules.
                command.env("HGL_PACKED_CXX", "");
            }
            success(command.output().unwrap());
            let mut objects = std::collections::BTreeMap::new();
            for entry in WalkDir::new(workspace.join("obj")) {
                let path = entry.unwrap().into_path();
                if path.extension().is_some_and(|ext| ext == "o") {
                    objects.insert(
                        path.strip_prefix(&workspace).unwrap().to_owned(),
                        fs::read(path).unwrap(),
                    );
                }
            }
            assert!(objects.len() >= minimum);
            objects
        };
        let plain = build("plain", false);
        let cold = build("cold", true);
        let entries = || {
            fs::read_dir(store.path())
                .unwrap()
                .filter(|e| e.as_ref().unwrap().path().is_dir())
                .count()
        };
        assert_eq!(entries(), plain.len());
        let warm = build("warm", true);
        assert_eq!(entries(), plain.len());
        assert!(plain == cold && plain == warm, "different {name} objects");
    }
}

/// Confirms the effective optimisation flag for every exported command.
fn assert_optimisation_commands(built: &Value, defaults: &str, effective: &str) {
    let database: Value = serde_json::from_str(
        &fs::read_to_string(built["compileCommands"].as_str().unwrap()).unwrap(),
    )
    .unwrap();
    let commands = database.as_array().unwrap();
    assert!(!commands.is_empty());
    for entry in commands {
        let command = entry["command"].as_str().unwrap();
        let mut words = command.split_whitespace();
        assert!(words.any(|word| word == defaults), "{command}");
        assert!(words.any(|word| word == "-ffp-contract=off"), "{command}");
        assert_eq!(
            command
                .split_whitespace()
                .rfind(|word| word.starts_with("-O")),
            Some(effective),
            "{command}"
        );
    }
}

/// #4445: the levels keep independent builds and publish the same values.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn native_optimisation_levels_preserve_results_and_reuse() {
    if !sdk_named() {
        return;
    }
    let root = scratch("native-optimisation");
    let source = write(
        &root,
        "calc.hgl",
        r#"module demo.optimisation

fn work(x: f64) -> f64 {
    when modified(x) {
        return x * 0.5 + 0.25
    }
}

test calculation {
    assert eval work(x: [2.0, 4.0]) == [1.25, 2.25]
}
"#,
    );
    let record = argument(&root.join("record.txt"));
    let invoke = |args: &[&str]| success(hgl_in(args, &[], &["HGL_CPP_FLAGS", "HGL_PACKED_CXX"]));
    let build = |level: &str| -> Value {
        let mut args = vec![
            "build",
            source.as_str(),
            "--tests",
            "--format",
            "json",
            "--compile-commands",
        ];
        if level != "normal" {
            args.extend(["--optimise", level]);
        }
        serde_json::from_str(&invoke(&args)).unwrap()
    };
    let mut workspaces = BTreeMap::new();
    let mut first_record = None;
    for (level, flag) in [("none", "-O0"), ("normal", "-O2"), ("full", "-O3")] {
        let built = build(level);
        assert_eq!(built["reused"], false);
        let workspace = built["workspace"].as_str().unwrap().to_owned();
        assert!(!workspaces.values().any(|other| other == &workspace));
        workspaces.insert(level, workspace);
        assert_optimisation_commands(&built, flag, flag);

        let mut args = vec![
            "test",
            source.as_str(),
            "--target",
            "hgraph",
            "--record",
            &record,
        ];
        if level != "none" {
            args.extend(["--optimise", level]);
        }
        let output = hgl_in(
            &args,
            &[(super::common::PROGRESS, "json")],
            &["HGL_CPP_FLAGS", "HGL_PACKED_CXX"],
        );
        let summary = text(&output.stderr)
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .find(|event| event["event"] == "summary");
        success(output);
        assert_eq!(summary.unwrap()["buildReused"], true);
        let recorded = fs::read_to_string(&record).unwrap();
        assert!(recorded.lines().any(|line| line.starts_with("cell ")));
        assert_eq!(
            first_record
                .get_or_insert_with(|| recorded.clone())
                .as_str(),
            recorded
        );
    }
    for (level, workspace) in workspaces {
        let again = build(level);
        assert_eq!(again["workspace"].as_str(), Some(workspace.as_str()));
        assert_eq!(again["reused"], true);
    }

    let source = write(&root, "override.hgl", CALC);
    let built = hgl_in(
        &[
            "build",
            &source,
            "--optimise",
            "full",
            "--format",
            "json",
            "--compile-commands",
        ],
        &[("HGL_CPP_FLAGS", "-O1")],
        &["HGL_PACKED_CXX"],
    );
    assert_optimisation_commands(
        &serde_json::from_str(&success(built)).unwrap(),
        "-O3",
        "-O1",
    );
}
