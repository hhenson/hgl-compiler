//! `hgl prepare` in a project: what it writes, keeps and refuses
//! (NATIVE-4, NATIVE-7, LIB-11, LIB-12, #2353). No C++ is compiled, and
//! the command is given no SDK.

mod common;

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use common::{text, write};
use tempfile::tempdir;

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
const HEADER: &str = "native/hgraph/demo/text.hpp";
const STUB: &str = "native/hgraph/demo/text.cpp";
const NATIVE: &str = "module demo.text\nexport native const fn trim(value: str) -> str\n";

fn prepare(dir: &Path, args: &[&str], status: i32) -> Output {
    let output = Command::new(env!("CARGO_BIN_EXE_hgl"))
        .current_dir(dir)
        .env("HGL_LIBRARY_CACHE", dir.join("libraries"))
        .env_remove("HGL_HGRAPH_SDK")
        .env_remove("HGL_HGRAPH_DEPS")
        .arg("prepare")
        .args(args)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(status), "{args:?}: {output:?}");
    output
}

fn project(dir: &Path) {
    write(dir, "hgl.toml", "source = ['src']\n");
    write(dir, "src/text.hgl", NATIVE);
}

fn read(dir: &Path, path: &str) -> String {
    fs::read_to_string(dir.join(path)).unwrap()
}

/// Every file under `dir`, with its bytes.
fn tree(dir: &Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    walkdir::WalkDir::new(dir)
        .sort_by_file_name()
        .into_iter()
        .map(Result::unwrap)
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| (entry.path().to_path_buf(), fs::read(entry.path()).unwrap()))
        .collect()
}

/// The first run writes both files, from a directory below the manifest
/// too, and a second changes no byte.
#[test]
fn a_second_run_leaves_every_file_unchanged() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    project(dir);
    let first = prepare(&dir.join("src"), &["--target", "hgraph"], 0);
    assert_eq!(
        text(&first.stdout),
        format!("written    {HEADER}\nwritten    {STUB}\n")
    );
    assert!(read(dir, HEADER).contains("::hgraph::Str trim_hgl(const ::hgraph::Str& value_hgl);"));
    assert!(read(dir, STUB).contains("#include \"text.hpp\""));
    let written = tree(dir);
    assert_eq!(written.len(), 4, "nothing else is left: {written:?}");
    let second = prepare(dir, &[], 0);
    assert_eq!(
        text(&second.stdout),
        format!("unchanged  {HEADER}\nunchanged  {STUB}\n")
    );
    assert_eq!(tree(dir), written);
}

/// A changed declaration replaces the header, and so does an edit of a
/// marked one. The author's source keeps every byte, CRLF and all.
#[test]
fn a_marked_header_is_replaced_and_the_source_is_kept() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    project(dir);
    prepare(dir, &[], 0);
    let header = read(dir, HEADER);
    let source = "int mine;\r\n// no line end";
    write(dir, STUB, source);
    write(dir, HEADER, &header.replace("Str& value", "Int& value"));
    let output = prepare(dir, &[], 0);
    assert_eq!(
        text(&output.stdout),
        format!("written    {HEADER}\nunchanged  {STUB}\n")
    );
    assert_eq!(read(dir, HEADER), header);
    write(dir, "src/text.hgl", &NATIVE.replace("-> str", "-> i64"));
    prepare(dir, &[], 0);
    assert!(read(dir, HEADER).contains("::hgraph::Int trim_hgl("));
    assert_eq!(read(dir, STUB), source);
}

/// A header the author wrote is a collision: it is kept and named, no
/// source is made to include it, and the other modules are written.
#[test]
fn an_unmarked_header_is_a_collision() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    project(dir);
    write(
        dir,
        "src/maths.hgl",
        "module demo.maths\nnative const fn half(value: f64) -> f64\n",
    );
    write(dir, HEADER, "#pragma once\n");
    let output = prepare(dir, &[], 2);
    let said = text(&output.stdout);
    assert!(said.contains(&format!("refused    {HEADER}")), "{said}");
    assert!(
        said.contains("written    native/hgraph/demo/maths.hpp"),
        "{said}"
    );
    let error = text(&output.stderr);
    assert!(
        error.contains(HEADER) && error.contains("hgl prepare did not write this file"),
        "{error}"
    );
    assert_eq!(read(dir, HEADER), "#pragma once\n");
    assert!(!dir.join(STUB).exists());
}

/// LIB-10, LIB-11: a path library is prepared in its own directory, and a
/// fetched one never, even where a user stands in its tree.
#[test]
fn a_librarys_tree_is_not_written() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    let git = "https://example.org/far";
    let tables = format!(
        "[dependencies]\nlocal = {{ path = 'local' }}\n\
         far = {{ git = '{git}', rev = '{COMMIT}' }}\n"
    );
    write(dir, "hgl.toml", &format!("source = ['src']\n{tables}"));
    write(
        dir,
        "hgl.lock",
        &format!(
            "{}[[library]]\nname = 'far'\ngit = '{git}'\nrev = '{COMMIT}'\ncommit = '{COMMIT}'\n\
             [[library]]\nname = 'local'\npath = 'local'\n",
            tables.replace("[dep", "[project.dep")
        ),
    );
    write(dir, "src/app.hgl", "module app\n");
    let far = dir.join("libraries/far").join(COMMIT);
    for (tree, name) in [(dir.join("local"), "local"), (far.clone(), "far")] {
        write(
            &tree,
            "hgl.toml",
            &format!("source = ['lib']\n[library]\nname = '{name}'\n"),
        );
        // The temporal one is not written yet, which is its author's to know.
        write(
            &tree,
            "lib/m.hgl",
            &format!("module {name}\nnative const fn one() -> i64\nnative fn two() -> i64\n"),
        );
    }
    let before = tree(dir);
    let output = prepare(dir, &[], 0);
    assert_eq!(text(&output.stdout), "nothing to prepare for hgraph\n");
    let error = text(&output.stderr);
    assert!(
        error.contains("local has natives of its own: run `hgl prepare` there"),
        "{error}"
    );
    assert!(!error.contains("far") && !error.contains("two"), "{error}");
    assert_eq!(tree(dir), before);

    let output = Command::new(env!("CARGO_BIN_EXE_hgl"))
        .current_dir(&far)
        .env("HGL_LIBRARY_CACHE", dir.join("libraries"))
        .arg("prepare")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(text(&output.stderr).contains("LIB-11"), "{output:?}");
    assert_eq!(tree(dir), before);

    prepare(&dir.join("local"), &[], 0);
    assert!(dir.join("local/native/hgraph/local.hpp").is_file());
}

/// LIB-12: a root given has no tree to write in, and no manifest is one
/// error, which asks for no root.
#[test]
fn a_manifest_is_needed() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    let error = text(&prepare(dir, &[], 2).stderr);
    assert_eq!(
        error,
        "hgl: no hgl.toml was found here or in any parent directory\n"
    );
    project(dir);
    let before = tree(dir);
    let error = text(&prepare(dir, &["src"], 2).stderr);
    assert!(error.contains("no hgl.toml to write beside"), "{error}");
    assert_eq!(tree(dir), before);
}

/// A native not written yet is a warning beside what is, a header whose
/// module declares none any more is named and kept, and a rejected program
/// writes nothing.
#[test]
fn what_is_not_written_is_said() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    project(dir);
    write(
        dir,
        "src/more.hgl",
        "module demo.more\nnative const fn one() -> i64\nnative fn two() -> i64\n",
    );
    let output = prepare(dir, &[], 0);
    assert!(dir.join("native/hgraph/demo/more.hpp").is_file());
    let error = text(&output.stderr);
    assert!(
        error.contains("warning[target.unsupported]")
            && error.contains("a provider of the native function `two` (temporal)"),
        "{error}"
    );

    let header = read(dir, HEADER);
    write(dir, "src/text.hgl", "module demo.text\n");
    let output = prepare(dir, &[], 0);
    let said = text(&output.stdout);
    assert!(said.contains(&format!("unneeded   {HEADER}\n")), "{said}");
    assert_eq!(read(dir, HEADER), header);

    write(dir, "src/text.hgl", "module demo.text\nfn broken( {}\n");
    let before = tree(dir);
    let output = prepare(dir, &[], 1);
    assert_eq!(
        text(&output.stdout),
        "nothing written: the program is rejected\n"
    );
    assert_eq!(tree(dir), before);
}

/// Only the project's own directory is written: not what a link in it
/// leads to.
#[cfg(unix)]
#[test]
fn a_linked_directory_is_refused() {
    let dir = tempdir().unwrap();
    let other = tempdir().unwrap();
    let dir = dir.path();
    project(dir);
    std::os::unix::fs::symlink(other.path(), dir.join("native")).unwrap();
    let output = prepare(dir, &[], 2);
    assert!(text(&output.stderr).contains("is a link"), "{output:?}");
    assert_eq!(fs::read_dir(other.path()).unwrap().count(), 0);
}
