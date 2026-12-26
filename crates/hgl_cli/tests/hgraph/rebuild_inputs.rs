//! #3476 and #3550: builds protect their source inputs from workspace writes.

use std::fs;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::Path;
use std::process::Command;

use serde_json::Value;

use super::{
    APP, NinjaTrace, SOURCE, argument, ninja_database, scratch, sdk_named, success, text, write,
};

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn executable_cannot_replace_an_input() {
    rebuild("rebuild-executable-input", "run/app-demo-app");
}

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn manifest_cannot_replace_an_input() {
    rebuild("rebuild-manifest-input", "build.ninja");
}

fn build_in(root: &Path, ninja: &NinjaTrace, input: &str) -> Command {
    let mut command = ninja.hgl(&[
        "build",
        "--target",
        "hgraph",
        "--out",
        "workspace",
        "stamped.hgl",
        input,
    ]);
    command.current_dir(root);
    command
}

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn cold_export_preserves_a_source_at_the_database_path() {
    native_output_collision("cold-export", "compile_commands.json", true, false);
}

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn reused_export_preserves_a_source_at_the_database_path() {
    native_output_collision("reused-export", "compile_commands.json", true, true);
}

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn compiler_depfiles_cannot_replace_sources() {
    native_output_collision(
        "unit-depfile",
        "obj/modules/mod-demo-stamped.o.d",
        false,
        false,
    );
    native_output_collision(
        "entry-depfile",
        "obj/applications/app-demo-app.o.d",
        false,
        false,
    );
}

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn ninja_state_cannot_replace_sources() {
    native_output_collision("ninja-log", ".ninja_log", false, false);
    native_output_collision("ninja-deps", ".ninja_deps", false, false);
}

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn ninja_lock_cannot_replace_sources() {
    native_output_collision("ninja-lock", ".ninja_lock", false, false);
}

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn ninja_build_log_compaction_cannot_replace_sources() {
    native_output_collision("ninja-log-recompact", ".ninja_log.recompact", false, false);
}

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn ninja_dependency_log_compaction_cannot_replace_sources() {
    native_output_collision(
        "ninja-deps-recompact",
        ".ninja_deps.recompact",
        false,
        false,
    );
}

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn ninja_cannot_follow_an_initially_unresolved_output_link() {
    if !sdk_named() {
        return;
    }
    let root = scratch("ninja-unresolved-output-link");
    let ninja = NinjaTrace::new(&root);
    let source = write(&root, "stamped.hgl", SOURCE);
    let app = write(&root, "app.hgl", APP);
    fs::create_dir(&ninja.workspace).unwrap();
    let log = ninja.workspace.join(".ninja_log");
    // Ninja creates obj/ before it opens the log to append its first record.
    let target = Path::new("obj/../../app.hgl");
    symlink(target, &log).unwrap();
    assert!(!log.exists());
    assert!(!ninja.workspace.join("obj").exists());

    let failed = build_in(&root, &ninja, "app.hgl").output().unwrap();
    let stderr = text(&failed.stderr);
    assert_eq!(fs::read(&source).unwrap(), SOURCE.as_bytes());
    assert!(
        fs::read(&app).is_ok_and(|bytes| bytes == APP.as_bytes()),
        "{app} changed or disappeared\n{stderr}"
    );
    assert_eq!(fs::read_link(&log).unwrap(), target);
    assert_eq!(failed.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains(log.to_str().unwrap()), "{stderr}");
    assert!(stderr.contains("unresolved symlink"), "{stderr}");
    assert_eq!(ninja.calls(), 0);

    fs::remove_file(&log).unwrap();
    success(build_in(&root, &ninja, "app.hgl").output().unwrap());
    assert_eq!(ninja.calls(), 1);
    assert_eq!(fs::read(source).unwrap(), SOURCE.as_bytes());
    assert_eq!(fs::read(app).unwrap(), APP.as_bytes());
}

fn native_output_collision(name: &str, output: &str, export: bool, warm: bool) {
    if !sdk_named() {
        return;
    }
    for alias in ["direct", "symlink", "hard-link"] {
        let root = scratch(&format!("{name}-{alias}"));
        let ninja = NinjaTrace::new(&root);
        let source = write(&root, "stamped.hgl", SOURCE);
        let relative = format!("workspace/{output}");
        let collision = write(&root, &relative, APP);
        if output == ".ninja_log.recompact" {
            // Ninja compacts a build log when it has enough redundant records.
            let records = "0\t1\t0\tobj/modules/mod-demo-stamped.o\t0\n".repeat(101);
            write(
                &root,
                "workspace/.ninja_log",
                &format!("# ninja log v7\n{records}"),
            );
        }
        let input = match alias {
            "symlink" => {
                fs::create_dir(root.join("src")).unwrap();
                symlink(&collision, root.join("src/app.hgl")).unwrap();
                "src"
            }
            "hard-link" => {
                fs::hard_link(&collision, root.join("linked.hgl")).unwrap();
                "linked.hgl"
            }
            _ => &relative,
        };
        let build = |input: &str, flags: &[&str]| {
            build_in(&root, &ninja, input)
                .env_remove("NINJA_STATUS")
                .args(["--format", "json"])
                .args(flags)
                .output()
                .unwrap()
        };
        let json = |output| serde_json::from_str::<Value>(&success(output)).unwrap();
        if warm {
            assert_eq!(json(build(input, &[]))["reused"], false);
            assert_eq!(json(build(input, &[]))["reused"], true);
            assert_eq!(ninja.calls(), 1);
        }
        let progress: &[_] = if output == ".ninja_lock" {
            &["--progress", "plain"]
        } else {
            &[]
        };
        let flags: &[_] = if export {
            &["--compile-commands"]
        } else {
            progress
        };
        let failed = build(input, flags);
        let stderr = text(&failed.stderr);
        assert_eq!(fs::read(&source).unwrap(), SOURCE.as_bytes());
        assert!(
            fs::read(&collision).is_ok_and(|bytes| bytes == APP.as_bytes()),
            "{collision} changed or disappeared\n{stderr}"
        );
        if alias == "symlink" {
            assert_eq!(fs::read(root.join("src/app.hgl")).unwrap(), APP.as_bytes());
        } else if alias == "hard-link" {
            assert_eq!(fs::read(root.join(input)).unwrap(), APP.as_bytes());
        }
        assert_eq!(failed.status.code(), Some(2), "{name} {alias}: {stderr}");
        assert!(stderr.contains(&collision), "{stderr}");
        assert!(stderr.contains("would overwrite input"), "{stderr}");
        assert_eq!(ninja.calls(), usize::from(warm));
        assert_eq!(ninja.calls_to("dry-run"), 0, "{name} {alias}: collision");
        assert_eq!(ninja.calls_to("compdb"), 0);
        if warm {
            assert_eq!(json(build(input, &[]))["reused"], true);
            assert_eq!(ninja.calls(), 1);
            assert_eq!(fs::read(&collision).unwrap(), APP.as_bytes());
        }

        let app = root.join("app.hgl");
        fs::rename(&collision, &app).unwrap();
        let control = json(build("app.hgl", progress));
        assert_eq!(control["reused"], false);
        assert_eq!(
            ninja.calls_to("dry-run"),
            usize::from(!progress.is_empty()),
            "{name} {alias}: cold recovery"
        );
        assert_eq!(json(build("app.hgl", &[]))["reused"], true);
        let exported = json(build("app.hgl", &["--compile-commands"]));
        assert_eq!(exported["reused"], true);
        let database = ninja.workspace.join("compile_commands.json");
        assert_eq!(exported["compileCommands"], argument(&database));
        let commands = ninja_database(&ninja, &database);
        assert!(commands.contains("modules/mod-demo-stamped.cpp"));
        assert!(commands.contains("applications/app-demo-app.cpp"));
        assert_eq!(ninja.calls(), usize::from(warm) + 1);
        assert_eq!(ninja.calls_to("compdb"), 1);
        assert_eq!(fs::read(source).unwrap(), SOURCE.as_bytes());
        assert_eq!(fs::read(app).unwrap(), APP.as_bytes());
    }
}

fn rebuild(name: &str, output: &str) {
    if !sdk_named() {
        return;
    }
    let root = scratch(name);
    let source = write(&root, "stamped.hgl", SOURCE);
    let app = write(&root, "app.hgl", APP);
    let ninja = NinjaTrace::new(&root);
    let build = |input: &str| build_in(&root, &ninja, input);
    success(build("app.hgl").output().unwrap());
    assert_eq!(ninja.calls(), 1);

    // Move the only copy over a previous output. Even a failed rebuild
    // used to consume it before the wrapper could stop Ninja.
    let collision = ninja.workspace.join(output);
    fs::rename(&app, &collision).unwrap();
    let reject = |input: &str| {
        let failed = build(input)
            .env("HGL_TEST_BUILD_FAIL", "1")
            .output()
            .unwrap();
        assert_eq!(fs::read(&source).unwrap(), SOURCE.as_bytes());
        assert_eq!(fs::read(&collision).unwrap(), APP.as_bytes());
        let stderr = text(&failed.stderr);
        assert_eq!(failed.status.code(), Some(2), "{stderr}");
        assert!(stderr.contains("would overwrite input"), "{stderr}");
        assert_eq!(ninja.calls(), 1);
    };
    reject(&format!("workspace/{output}"));

    // Directory discovery follows .hgl links. The workspace file can still
    // be the only copy even when its name is absent from the command line.
    fs::create_dir(root.join("src")).unwrap();
    symlink(&collision, root.join("src/app.hgl")).unwrap();
    reject("src");

    fs::rename(&collision, &app).unwrap();
    // An unrelated stale output can be replaced without read permission.
    fs::write(&collision, "old output").unwrap();
    fs::set_permissions(&collision, fs::Permissions::from_mode(0o200)).unwrap();
    let failed = build("app.hgl")
        .env("HGL_TEST_BUILD_FAIL", "1")
        .output()
        .unwrap();
    assert!(!failed.status.success());
    let stderr = text(&failed.stderr);
    assert!(
        stderr.contains("The test stopped Ninja before compiling."),
        "{stderr}"
    );
    assert_eq!(ninja.calls(), 2);
    assert_eq!(fs::read(&source).unwrap(), SOURCE.as_bytes());
    assert_eq!(fs::read(&app).unwrap(), APP.as_bytes());

    success(build("app.hgl").output().unwrap());
    assert_eq!(ninja.calls(), 3);
    assert!(collision.is_file());
    assert_eq!(fs::read(source).unwrap(), SOURCE.as_bytes());
    assert_eq!(fs::read(app).unwrap(), APP.as_bytes());
}

/// #3476: both failure paths can withdraw a stamp before a key exists.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn invalid_sdk_preserves_a_linked_stamp_input() {
    early_failure("stamp-invalid-sdk", true);
}

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn unreadable_source_preserves_a_linked_stamp_input() {
    early_failure("stamp-read-error", false);
}

fn early_failure(name: &str, bad_sdk: bool) {
    if !bad_sdk && !sdk_named() {
        return;
    }
    let root = scratch(name);
    let source = write(&root, "stamped.hgl", SOURCE);
    let app = write(&root, "workspace/.hgl-built.json", APP);
    let link = root.join("src/app.hgl");
    fs::create_dir(root.join("src")).unwrap();
    symlink(&app, &link).unwrap();
    let ninja = NinjaTrace::new(&root);
    let mut build = build_in(&root, &ninja, "src");
    if bad_sdk {
        build.env("HGL_HGRAPH_SDK", root.join("missing-sdk"));
    } else {
        let unreadable = write(&root, "src/unreadable.hgl", "module unreadable");
        fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::File::open(unreadable).is_ok() {
            eprintln!("This user can read mode 000 files");
            return;
        }
    }
    let failed = build.output().unwrap();
    assert!(!failed.status.success());
    assert_eq!(fs::read(source).unwrap(), SOURCE.as_bytes());
    assert!(link.is_symlink());
    assert_eq!(fs::read(&link).unwrap(), APP.as_bytes());
    assert_eq!(fs::read(app).unwrap(), APP.as_bytes());
    assert_eq!(ninja.calls(), 0);
    let stderr = text(&failed.stderr);
    let expected = if bad_sdk {
        "would overwrite input"
    } else {
        "unreadable.hgl"
    };
    assert!(stderr.contains(expected), "{stderr}");
}

/// #3476: check the whole removal list before deleting even a verified binary.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn clean_preserves_an_explicit_log_input() {
    clean_collision("clean-explicit-log", false);
}

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn clean_preserves_a_linked_log_input() {
    clean_collision("clean-linked-log", true);
}

fn clean_collision(name: &str, linked: bool) {
    if !sdk_named() {
        return;
    }
    let root = scratch(name);
    let source = write(&root, "stamped.hgl", SOURCE);
    let app = write(&root, "app.hgl", APP);
    let ninja = NinjaTrace::new(&root);
    let build =
        |input: &str, flags: &[&str]| build_in(&root, &ninja, input).args(flags).output().unwrap();
    success(build("app.hgl", &[]));
    let log = ninja.workspace.join(".ninja_log");
    fs::rename(&app, &log).unwrap();
    let input = if linked {
        fs::create_dir(root.join("src")).unwrap();
        symlink(&log, root.join("src/app.hgl")).unwrap();
        "src"
    } else {
        "workspace/.ninja_log"
    };
    let failed = build(input, &["--clean"]);
    assert!(!failed.status.success());
    assert_eq!(fs::read(&source).unwrap(), SOURCE.as_bytes());
    assert_eq!(fs::read(&log).unwrap(), APP.as_bytes());
    if linked {
        assert_eq!(fs::read(root.join("src/app.hgl")).unwrap(), APP.as_bytes());
    }
    assert!(ninja.workspace.join("run/app-demo-app").is_file());
    assert!(ninja.workspace.join(".hgl-built.json").is_file());
    assert_eq!(ninja.calls(), 1);
    let stderr = text(&failed.stderr);
    assert!(stderr.contains("would overwrite input"), "{stderr}");

    fs::rename(&log, &app).unwrap();
    success(build("app.hgl", &["--clean"]));
    assert_eq!(ninja.calls(), 2);
    assert_eq!(fs::read(source).unwrap(), SOURCE.as_bytes());
    assert_eq!(fs::read(app).unwrap(), APP.as_bytes());
    assert!(log.is_file());
}

#[cfg(target_os = "linux")]
fn retarget_on_lock(
    ninja: &NinjaTrace,
    command: &mut Command,
    alias: &Path,
    other: &str,
) -> std::process::Output {
    use nix::sys::inotify::{AddWatchFlags, InitFlags, Inotify};
    use std::process::Stdio;

    let path = ninja.workspace.join(".hgl-lock");
    let lock = fs::File::open(&path).unwrap();
    lock.lock().unwrap();
    // Only the child opens the lock after we install the watch. It cannot
    // acquire the lock until we have replaced the link and released ours.
    let watch = Inotify::init(InitFlags::IN_CLOEXEC).unwrap();
    watch
        .add_watch(path.as_path(), AddWatchFlags::IN_OPEN)
        .unwrap();
    let child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let events = watch.read_events().unwrap();
    assert!(events[0].mask.contains(AddWatchFlags::IN_OPEN));
    fs::remove_file(alias).unwrap();
    symlink(other, alias).unwrap();
    drop(lock);
    child.wait_with_output().unwrap()
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "exercises --test-path with a deliberately absent SDK"]
fn selector_keeps_the_second_directory_alias_after_lock_handoff() {
    let root = scratch("selector-alias-change");
    let ninja = NinjaTrace::new(&root);
    write(&root, "workspace/.hgl-lock", "");
    let stamp = write(&root, "workspace/.hgl-built.json", SOURCE);
    let other = write(
        &root,
        "other.hgl",
        "module demo.other\ntest other { assert true }\n",
    );
    fs::create_dir(root.join("src")).unwrap();
    let alias = root.join("src/a.hgl");
    let selected = root.join("src/b.hgl");
    symlink(&stamp, &alias).unwrap();
    symlink(&stamp, &selected).unwrap();
    let mut test = ninja.hgl(&[
        "test",
        "src",
        "--test-path",
        "src/b.hgl",
        "--target",
        "hgraph",
        "--keep",
        "workspace",
    ]);
    test.current_dir(&root)
        .env("HGL_HGRAPH_SDK", root.join("missing-sdk"));
    let failed = retarget_on_lock(&ninja, &mut test, &alias, &other);
    assert_eq!(fs::read(&selected).unwrap(), SOURCE.as_bytes());
    assert_eq!(fs::read(&stamp).unwrap(), SOURCE.as_bytes());
    assert_eq!(fs::read(&alias).unwrap(), fs::read(other).unwrap());
    assert!(!failed.status.success());
    assert!(text(&failed.stderr).contains("source paths changed during test selection"));
    assert_eq!(ninja.calls(), 0);
}

/// #3476: two explicit inputs can stop being aliases while another build
/// holds the workspace. Discovery must see the names after the lock passes.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn clean_keeps_an_explicit_input_after_an_alias_changes() {
    if !sdk_named() {
        return;
    }
    let root = scratch("clean-alias-change");
    let source = write(&root, "stamped.hgl", SOURCE);
    let app = write(&root, "app.hgl", APP);
    let ninja = NinjaTrace::new(&root);
    success(build_in(&root, &ninja, "app.hgl").output().unwrap());
    let log = ninja.workspace.join(".ninja_log");
    fs::rename(&app, &log).unwrap();
    let alias = root.join("a.hgl");
    symlink(&log, &alias).unwrap();
    let other = write(&root, "other.hgl", "module demo.other\n");

    let failed = retarget_on_lock(
        &ninja,
        build_in(&root, &ninja, "a.hgl").args(["workspace/.ninja_log", "--clean"]),
        &alias,
        &other,
    );
    assert_eq!(fs::read(&log).unwrap(), APP.as_bytes());
    assert_eq!(fs::read(&source).unwrap(), SOURCE.as_bytes());
    assert_eq!(fs::read(&alias).unwrap(), b"module demo.other\n");
    assert_eq!(failed.status.code(), Some(2));
    let stderr = text(&failed.stderr);
    assert!(stderr.contains("would overwrite input"), "{stderr}");
    assert_eq!(ninja.calls(), 1);
}

/// #3476: a failed walk must not mistake an input for a stamp. Exercise
/// both a link visited before the failure and one in a later root.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn discovery_failure_preserves_linked_stamp_inputs() {
    if !sdk_named() {
        return;
    }
    let root = scratch("discovery-stamp-link");
    let source = write(&root, "stamped.hgl", SOURCE);
    let app = write(&root, "app.hgl", APP);
    let ninja = NinjaTrace::new(&root);
    success(build_in(&root, &ninja, "app.hgl").output().unwrap());
    let link = root.join("src/app.hgl");
    fs::create_dir(root.join("src")).unwrap();
    fs::create_dir(root.join("empty")).unwrap();
    let stamp = ninja.workspace.join(".hgl-built.json");
    let previous = ninja.workspace.join(".hgl-previous-build.json");
    // Make two valid stamps with different keys and restore the active
    // one before each order so both exercise withdrawal.
    success(
        build_in(&root, &ninja, "app.hgl")
            .args(["--tree-depth-limit", "501"])
            .output()
            .unwrap(),
    );
    let active = fs::read(&stamp).unwrap();
    let earlier = fs::read(&previous).unwrap();
    assert_ne!(active, earlier);
    let check = |path: &Path, contents: &[u8]| {
        symlink(path, &link).unwrap();
        for (first, second) in [("src", "empty"), ("empty", "src")] {
            if path == previous {
                fs::write(&stamp, &active).unwrap();
            }
            let failure = build_in(&root, &ninja, first)
                .args([second, "--clean"])
                .output()
                .unwrap();
            assert!(!failure.status.success());
            assert!(text(&failure.stderr).contains("no .hgl file under"));
            assert_eq!(fs::read(&link).unwrap(), contents);
            if path == previous {
                assert!(!stamp.exists());
            }
            assert_eq!(fs::read(&source).unwrap(), SOURCE.as_bytes());
            assert!(ninja.workspace.join("run/app-demo-app").is_file());
        }
        fs::remove_file(&link).unwrap();
    };
    // Even a valid stamp may itself have been selected as an input.
    check(&stamp, &active);
    check(&previous, &earlier);
    for path in [&previous, &stamp] {
        fs::rename(&app, path).unwrap();
        check(path, APP.as_bytes());
        fs::rename(path, &app).unwrap();
        assert!(!stamp.exists());
    }
    assert_eq!(ninja.calls(), 2);
}

/// #3476: simulate an editor publishing a new inode during identification,
/// after the workspace indexed the input but before the driver reads it.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn atomic_save_during_compiler_probe_preserves_manifest_input() {
    if !sdk_named() {
        return;
    }
    let root = scratch("probe-atomic-save");
    let ninja = NinjaTrace::new(&root);
    let source = write(&root, "stamped.hgl", SOURCE);
    let manifest = "workspace/build.ninja";
    write(&root, manifest, APP);
    let edited = APP.replace("51", "52");
    let compiler = root.join("bin/save-on-probe");
    super::publish_executable(
        &compiler,
        r#"#!/bin/sh
if [ "$1" = -dM ] && [ -f "$HGL_TEST_SAVE" ]; then
    mv "$HGL_TEST_SAVE" "$HGL_TEST_INPUT" || exit 1
fi
exec "$HGL_TEST_REAL_CXX" "$@"
"#
        .as_bytes(),
        fs::Permissions::from_mode(0o755),
    );
    let save_during_probe = |input: &str| {
        let app = root.join(input);
        let saved = write(&root, "saved", &edited);
        let calls = ninja.calls();
        let failed = build_in(&root, &ninja, input)
            .env("CXX", &compiler)
            .env("HGL_TEST_REAL_CXX", super::real_cxx())
            .env("HGL_TEST_SAVE", &saved)
            .env("HGL_TEST_INPUT", &app)
            .env("HGL_TEST_BUILD_FAIL", "1")
            .output()
            .unwrap();
        assert!(!Path::new(&saved).exists(), "{}", text(&failed.stderr));
        assert_eq!(fs::read(&source).unwrap(), SOURCE.as_bytes());
        assert_eq!(fs::read_to_string(app).unwrap(), edited);
        assert!(!failed.status.success());
        assert!(text(&failed.stderr).contains("changed during the build"));
        assert_eq!(ninja.calls(), calls);
    };
    save_during_probe(manifest);
    assert_eq!(ninja.calls(), 0);

    // A failed warm build must withdraw reuse even when the original APP
    // and compiler are restored before the next invocation.
    let build = || {
        let output = build_in(&root, &ninja, "app.hgl")
            .args(["--format", "json"])
            .output()
            .unwrap();
        serde_json::from_str::<serde_json::Value>(&success(output)).unwrap()
    };
    let app = root.join("app.hgl");
    fs::rename(root.join(manifest), &app).unwrap();
    fs::write(&app, APP).unwrap();
    assert_eq!(build()["reused"], false);
    let stamp = ninja.workspace.join(".hgl-built.json");
    assert!(stamp.is_file());
    let calls = ninja.calls();
    save_during_probe("app.hgl");
    assert!(!stamp.exists());
    assert!(ninja.workspace.join(".hgl-previous-build.json").is_file());
    fs::write(&app, APP).unwrap();
    assert_eq!(build()["reused"], false);
    assert!(stamp.is_file());
    assert_eq!(build()["reused"], true);
    assert_eq!(ninja.calls(), calls + 1);
}

/// #3476: the optional sources for a checked case bypass the native plan.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn checked_case_keeps_its_header_input_without_ninja() {
    use super::super::debug_tests::ALPHA;

    if !sdk_named() {
        return;
    }
    let root = scratch("checked-header-input");
    let ninja = NinjaTrace::new(&root);
    let header = "workspace/modules/mod-debug-alpha.h";
    let input = write(&root, header, ALPHA);
    let check = |path: &str| {
        let output = ninja
            .hgl(&[
                "test",
                "--target",
                "hgraph",
                "--keep",
                "workspace",
                "--test",
                "debug.alpha::rejected",
                path,
            ])
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(success(output).contains("debug.alpha::rejected"));
        assert_eq!(ninja.calls(), 0);
    };
    check(header);
    assert_eq!(fs::read_to_string(&input).unwrap(), ALPHA);
    let separate = root.join("alpha.hgl");
    fs::rename(&input, &separate).unwrap();
    check("alpha.hgl");
    assert_eq!(fs::read_to_string(separate).unwrap(), ALPHA);
    assert!(Path::new(&input).is_file());
}
