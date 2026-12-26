//! LIB-6 and LIB-12 at the CLI boundary, before source discovery.

mod common;

use std::path::Path;
use std::process::Command;

use common::{text, write};
use tempfile::tempdir;

fn run(dir: &Path, args: &[&str], status: i32) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_hgl"))
        .current_dir(dir)
        .env("HGL_PROGRESS", "off")
        .args(args)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(status), "{args:?}: {output:?}");
    text(&output.stderr)
}

/// LIB-6: exercise the same root in each list alongside a good source.
/// LIB-12: only `test` selects the project's test directories.
fn refused(dir: &Path, root: &str, reason: &str) {
    write(dir, "src/app.hgl", "module app\n");
    for (key, command) in [("source", "check"), ("tests", "test")] {
        let manifest = if key == "source" {
            format!("source = ['src', '{root}']\n")
        } else {
            format!("source = ['src']\ntests = ['{root}']\n")
        };
        write(dir, "hgl.toml", &manifest);
        if key == "tests" {
            run(dir, &["check"], 0);
        }
        let error = run(dir, &[command], 2);
        for expected in [&format!("hgl.toml: `{key}`"), root, reason] {
            assert!(error.contains(expected), "{error}");
        }
    }
}

/// LIB-6, LIB-12: only an explicit argument may name a single file.
#[test]
fn files_are_only_explicit_roots() {
    let dir = tempdir().unwrap();
    write(dir.path(), "m.hgl", "module other\n");
    refused(dir.path(), "m.hgl", "not a directory");
    write(dir.path(), "hgl.toml", "source = ['m.hgl']\n");
    run(dir.path(), &["check", "m.hgl"], 0);
}

/// LIB-6: an unresolved directory must also name its manifest and key.
#[test]
fn missing_directories_are_reported_at_the_key() {
    let dir = tempdir().unwrap();
    refused(dir.path(), "absent", "cannot resolve");
}

/// LIB-6: follow links in any component and compare whole path components.
#[cfg(unix)]
#[test]
fn linked_roots_must_stay_in_the_tree() {
    use std::os::unix::fs::symlink;

    let dir = tempdir().unwrap();
    let project = dir.path().join("app");
    write(&project, "inside/m.hgl", "module inside\n");
    write(dir.path(), "app-shared/lib/m.hgl", "module other\n");
    symlink("../app-shared", project.join("outside")).unwrap();
    refused(&project, "outside", "leaves");
    refused(&project, "outside/lib", "leaves");
    symlink("inside/m.hgl", project.join("file")).unwrap();
    refused(&project, "file", "not a directory");

    symlink("inside", project.join("alias")).unwrap();
    write(
        &project,
        "hgl.toml",
        "source = ['src']\ntests = ['alias']\n",
    );
    run(&project, &["test"], 0);
}

/// LIB-6, LIB-12: a path library's boundary is its own manifest directory.
#[cfg(unix)]
#[test]
fn a_library_cannot_use_the_projects_source_as_its_root() {
    let dir = tempdir().unwrap();
    let project = dir.path();
    let entry = "local = { path = 'local' }";
    write(project, "src/app.hgl", "module app\n");
    write(
        project,
        "hgl.toml",
        &format!("source = ['src']\n[dependencies]\n{entry}\n"),
    );
    write(
        project,
        "hgl.lock",
        &format!("[project.dependencies]\n{entry}\n[[library]]\nname = 'local'\npath = 'local'\n"),
    );
    write(
        project,
        "local/hgl.toml",
        "source = ['lib']\n[library]\nname = 'local'\n",
    );
    std::os::unix::fs::symlink("../src", project.join("local/lib")).unwrap();
    let error = run(project, &["check"], 2);
    assert!(
        error.contains("local/hgl.toml: `source`") && error.contains("leaves"),
        "{error}"
    );
}
