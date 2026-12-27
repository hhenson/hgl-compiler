//! LIB-6 and LIB-12 at the CLI boundary, before a source file is read.

use std::path::Path;

use tempfile::tempdir;

use super::{run, text, write};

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
        let error = text(&run(dir, &[command], 2).stderr);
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

/// LIB-6: report unknown keys even when a selected directory is missing.
#[test]
fn unknown_key_warning_precedes_root_failure() {
    let dir = tempdir().unwrap();
    write(
        dir.path(),
        "hgl.toml",
        "source = ['absent']\nfuture = true\n",
    );
    let stderr = text(&run(dir.path(), &["check"], 2).stderr);
    let (warning, error) = stderr
        .split_once('\n')
        .unwrap_or_else(|| panic!("{stderr}"));
    assert!(
        warning.contains("warning: unknown key `future` is ignored"),
        "{stderr}"
    );
    assert!(
        error.contains("hgl.toml: `source`: cannot resolve") && error.contains("absent"),
        "{stderr}"
    );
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
    super::local(project, "");
    write(project, "src/app.hgl", "module app\n");
    std::os::unix::fs::symlink("../src", project.join("local/lib")).unwrap();
    let error = text(&run(project, &["check"], 2).stderr);
    assert!(
        error.contains("local/hgl.toml: `source`") && error.contains("leaves"),
        "{error}"
    );
}
