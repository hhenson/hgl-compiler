//! `hgl prepare` in a project: what it writes, keeps and refuses
//! (NATIVE-4, NATIVE-7, SVC-30, LIB-11, LIB-12, #2353, #2357). No C++ is compiled, and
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
    prepare_with(dir, &dir.join("libraries"), args, status)
}

/// As [`prepare`], with the library cache at `cache`.
fn prepare_with(dir: &Path, cache: &Path, args: &[&str], status: i32) -> Output {
    let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .current_dir(dir)
        .env("HGL_LIBRARY_CACHE", cache)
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

/// SVC-30: a native adaptor's class is in its module's one header, which a
/// changed option, channel or struct replaces. One not written yet is a
/// warning beside it.
#[test]
fn a_native_adaptor_is_in_its_modules_header() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    project(dir);
    let source = format!(
        "{NATIVE}struct Row {{ size: i64 }}\n\
         channel lines(send: atomic<Row>) -> str\n\
         channel tables() -> tuple<str, i64>\n\
         export native adaptor tail{{name: str}} serves lines\n\
         native adaptor table serves tables\n"
    );
    write(dir, "src/text.hgl", &source);
    let output = prepare(dir, &[], 0);
    assert_eq!(
        text(&output.stdout),
        format!("written    {HEADER}\nwritten    {STUB}\n")
    );
    let error = text(&output.stderr);
    assert!(
        error.contains("the native adaptor `table` (the delta of `tuple<str, i64>`) yet"),
        "{error}"
    );
    let header = read(dir, HEADER);
    for wanted in [
        "::hgraph::Str trim_hgl(const ::hgraph::Str& value_hgl);\n",
        "struct Row_hgl\n{\n    ::hgraph::Int size_hgl;\n};\n",
        "        ::hgraph::Str name_hgl;\n",
        "static ::std::unique_ptr<tail_hgl> make(const options& given, connector& out);\n",
    ] {
        assert!(header.contains(wanted), "{wanted} in {header}");
    }
    let again = prepare(dir, &[], 0);
    assert_eq!(
        text(&again.stdout),
        format!("unchanged  {HEADER}\nunchanged  {STUB}\n")
    );
    for (now, then) in [
        ("name: str", "name: str, from: i64 = 0"),
        ("-> str\nchannel t", "\nchannel t"),
        ("size: i64", "size: f64"),
    ] {
        write(dir, "src/text.hgl", &source.replace(now, then));
        let output = prepare(dir, &[], 0);
        assert!(
            text(&output.stdout).contains(&format!("written    {HEADER}\n")),
            "{then}: {output:?}"
        );
        assert_ne!(read(dir, HEADER), header, "{then}");
    }
    // A dictionary's delta is a type of its own, which format 2 brought.
    write(
        dir,
        "src/text.hgl",
        &source.replace("-> tuple<str, i64>", "-> dict<str, i64>"),
    );
    let output = prepare(dir, &[], 0);
    assert!(!text(&output.stderr).contains("yet"), "{output:?}");
    let changed = read(dir, HEADER);
    assert!(header.contains("hgl prepare, format 1:"), "{header}");
    assert!(changed.contains("hgl prepare, format 2:"), "{changed}");
    assert!(changed.contains("struct table_hgl\n"), "{changed}");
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
    hgl_fetch::Cache::new(dir.join("libraries")).index_fixture("far", COMMIT);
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

    let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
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

    // Nor is another tree's header, reached through the link, this
    // project's to call unneeded.
    write(
        other.path(),
        "hgraph/far.hpp",
        "// Written by hgl prepare, format 1: the provider of module far for hgraph. Do not edit.\n",
    );
    let output = prepare(dir, &[], 2);
    assert!(!text(&output.stdout).contains("unneeded"), "{output:?}");
}

/// LIB-10, LIB-11: a library's tree and the cache are not written, nor
/// searched for old headers, where they lie under the project's own
/// `native/hgraph/`.
#[test]
fn another_tree_inside_the_directory_is_not_written() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    let table = "dependencies]\nlocal = { path = 'native/hgraph/vendor' }\n";
    write(dir, "hgl.toml", &format!("source = ['src']\n[{table}"));
    write(
        dir,
        "hgl.lock",
        &format!("[project.{table}[[library]]\nname = 'local'\npath = 'native/hgraph/vendor'\n"),
    );
    write(
        dir,
        "native/hgraph/vendor/hgl.toml",
        "source = ['lib']\n[library]\nname = 'local'\n",
    );
    write(dir, "native/hgraph/vendor/lib/m.hgl", "module local\n");
    let old = "// Written by hgl prepare, format 1: the provider of module old for hgraph. Do \
               not edit.\n";
    write(dir, "native/hgraph/vendor/old.hpp", old);
    write(dir, "native/hgraph/kept/old.hpp", old);
    for module in ["kept", "vendor"] {
        write(
            dir,
            &format!("src/{module}.hgl"),
            &format!("module {module}.calc\nnative const fn one() -> i64\n"),
        );
    }
    let before = tree(dir);
    let output = prepare_with(dir, &dir.join("native/hgraph/kept"), &[], 2);
    assert_eq!(
        text(&output.stdout),
        "refused    native/hgraph/kept/calc.hpp\nrefused    native/hgraph/vendor/calc.hpp\n"
    );
    let error = text(&output.stderr);
    assert!(
        error.contains("vendor has its own hgl.toml") && error.contains("is the library cache"),
        "{error}"
    );
    assert_eq!(tree(dir), before);
}

/// LIB-11, #2488: the first run must leave the cache absent even where
/// its name takes a different path to the provider directory.
#[test]
fn a_missing_cache_is_refused_through_an_alias() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    project(dir);
    let cache = Path::new("src/../native/hgraph/demo");
    let output = prepare_with(dir, cache, &[], 2);
    assert_eq!(text(&output.stdout), format!("refused    {HEADER}\n"));
    assert!(
        text(&output.stderr).contains("is the library cache"),
        "{output:?}"
    );
    assert!(!dir.join("native").exists());

    // A sibling with the same prefix is a different directory.
    prepare_with(dir, Path::new("src/../native/hgraph/demos"), &[], 0);
    assert!(dir.join(HEADER).is_file() && dir.join(STUB).is_file());
}

/// LIB-11: resolve a link before following `..` in the cache name, and
/// follow a link even when the target itself is missing.
#[cfg(unix)]
#[test]
fn a_missing_cache_under_a_linked_prefix_is_refused() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    project(dir);
    fs::create_dir_all(dir.join("native/hgraph/other")).unwrap();
    std::os::unix::fs::symlink("native/hgraph/other", dir.join("alias")).unwrap();
    std::os::unix::fs::symlink("native/hgraph/demo", dir.join("direct")).unwrap();
    std::os::unix::fs::symlink("direct", dir.join("chain")).unwrap();
    for cache in ["alias/../demo", "direct", "chain/"] {
        let output = prepare_with(dir, Path::new(cache), &[], 2);
        assert!(
            text(&output.stderr).contains("is the library cache"),
            "{output:?}"
        );
        assert!(!dir.join("native/hgraph/demo").exists());
    }
}

/// LIB-11, #2488: after leaving an absent directory, the next component
/// can be an existing link to the cache.
#[cfg(unix)]
#[test]
fn a_cache_link_after_a_missing_component_is_followed() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    project(dir);
    std::os::unix::fs::symlink("native/hgraph/demo", dir.join("direct")).unwrap();
    let output = prepare_with(dir, Path::new("native/../direct"), &[], 2);
    assert_eq!(text(&output.stdout), format!("refused    {HEADER}\n"));
    assert!(!dir.join("native").exists());
}

/// LIB-11: the cache name can differ in case before either name exists.
#[test]
fn a_missing_cache_is_protected_across_case_aliases() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    project(dir);
    for cache in ["native/hgraph/Demo", "Native/HGraph/demo"] {
        let output = prepare_with(dir, Path::new(cache), &[], 2);
        assert_eq!(text(&output.stdout), format!("refused    {HEADER}\n"));
        assert!(!dir.join("native").exists());
    }
}

/// LIB-11, #3706: the project can have a second name of its own, here in
/// another case, while the directories below it are missing. Whether it
/// has depends on the filesystem of `TMPDIR`.
#[test]
fn a_missing_cache_is_protected_under_another_name_of_the_project() {
    let dir = tempdir().unwrap();
    let project_dir = dir.path().join("demo");
    fs::create_dir(&project_dir).unwrap();
    project(&project_dir);
    let other = dir.path().join("Demo");
    if !other.exists() {
        // Names that differ in case are two here.
        return;
    }
    for (existing, cache) in [
        ("", "native/hgraph/demo"),
        ("native", "native/HGraph/demo"),
        ("native/hgraph", "Native/hgraph/Demo"),
    ] {
        fs::create_dir_all(project_dir.join(existing)).unwrap();
        let output = prepare_with(&project_dir, &other.join(cache), &[], 2);
        assert_eq!(text(&output.stdout), format!("refused    {HEADER}\n"));
        assert!(!project_dir.join("native/hgraph/demo").exists());
    }
}

/// LIB-11, #3706: a link to `file/` or `file/.` leads nowhere, so it is
/// an error and not the file. A missing target may still end so.
#[cfg(unix)]
#[test]
fn a_cache_link_that_needs_a_directory_does_not_lead_to_a_file() {
    use std::os::unix::fs::symlink;

    let dir = tempdir().unwrap();
    let dir = dir.path();
    project(dir);
    for (i, target) in ["hgl.toml/", "hgl.toml/."].into_iter().enumerate() {
        let (alias, chain) = (format!("alias{i}"), format!("chain{i}"));
        symlink(target, dir.join(&alias)).unwrap();
        symlink(&alias, dir.join(&chain)).unwrap();
        for cache in [alias, chain] {
            let output = prepare_with(dir, Path::new(&cache), &[], 2);
            assert!(
                text(&output.stderr).contains("cannot resolve the library cache"),
                "{target}: {output:?}"
            );
            assert!(!dir.join("native").exists());
        }
    }
    // #4425: the same endings written in the cache's own name.
    for cache in [
        "hgl.toml/",
        "hgl.toml/.",
        "hgl.toml/.//",
        "src/../hgl.toml/.",
    ] {
        let output = prepare_with(dir, Path::new(cache), &[], 2);
        assert!(
            text(&output.stderr).contains("cannot resolve the library cache"),
            "{cache}: {output:?}"
        );
        assert!(!dir.join("native").exists());
    }
    prepare_with(dir, Path::new("elsewhere/."), &[], 0);
    fs::remove_dir_all(dir.join("native")).unwrap();
    symlink("elsewhere/.", dir.join("missing")).unwrap();
    prepare_with(dir, Path::new("missing"), &[], 0);
    assert!(dir.join(HEADER).is_file() && dir.join(STUB).is_file());
}

/// LIB-11: the last allowed link still has a target. One more must fail
/// explicitly, even if the target would be outside the provider tree.
#[cfg(unix)]
#[test]
fn the_cache_link_limit_counts_expansions() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    project(dir);
    let mut target = String::from("native/hgraph/demo");
    for i in 1..=41 {
        let name = format!("link{i}");
        std::os::unix::fs::symlink(target, dir.join(&name)).unwrap();
        target = name;
    }
    let output = prepare_with(dir, Path::new("link40"), &[], 2);
    assert!(
        text(&output.stderr).contains("is the library cache"),
        "{output:?}"
    );
    assert!(!dir.join("native").exists());
    fs::remove_file(dir.join("link1")).unwrap();
    std::os::unix::fs::symlink("elsewhere", dir.join("link1")).unwrap();
    let output = prepare_with(dir, Path::new("link41"), &[], 2);
    assert!(
        text(&output.stderr).contains("too many symlinks"),
        "{output:?}"
    );
    assert!(!dir.join("native").exists());
    prepare_with(dir, Path::new("link40"), &[], 0);
    assert!(dir.join(HEADER).is_file() && dir.join(STUB).is_file());
}

/// LIB-11: even an absent path can resolve to the project or an ancestor.
#[test]
fn a_missing_cache_can_contain_the_project() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    project(dir);
    for cache in ["native/..", "native/../.."] {
        let output = prepare_with(dir, Path::new(cache), &[], 2);
        assert!(text(&output.stderr).contains("LIB-11"), "{output:?}");
        assert!(!dir.join("native").exists());
    }
}

/// LIB-11: a denied lookup must not turn an ordinary directory into the
/// cache or hide the old headers it contains.
#[cfg(unix)]
#[test]
fn a_denied_cache_lookup_does_not_hide_old_headers() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempdir().unwrap();
    let dir = dir.path();
    project(dir);
    prepare(dir, &[], 0);
    write(dir, "hgl.toml", "source = []\n");
    let locked = dir.join("locked");
    fs::create_dir(&locked).unwrap();
    let permissions = fs::metadata(&locked).unwrap().permissions();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o600)).unwrap();
    if locked.join("..").try_exists().is_ok() {
        fs::set_permissions(&locked, permissions).unwrap();
        return;
    }
    let cache = Path::new("locked/../native/hgraph");
    let output = prepare_with(dir, cache, &[], 2);
    project(dir);
    fs::remove_file(dir.join(STUB)).unwrap();
    prepare_with(dir, cache, &[], 2);
    fs::remove_file(dir.join(HEADER)).unwrap();
    for (alias, target) in [("dot", "locked/."), ("dot-slash", "locked/.//")] {
        std::os::unix::fs::symlink(target, dir.join(alias)).unwrap();
        let dot = prepare_with(dir, Path::new(alias), &[], 2);
        assert!(!dir.join(HEADER).exists());
        assert!(!dir.join(STUB).exists());
        assert!(
            text(&dot.stderr).contains("cannot resolve the library cache"),
            "{target}: {dot:?}"
        );
        // #4425: the name itself can end so, with no link.
        let named = prepare_with(dir, Path::new(target), &[], 2);
        assert!(!dir.join(HEADER).exists() && !dir.join(STUB).exists());
        assert!(
            text(&named.stderr).contains("cannot resolve the library cache"),
            "{target}: {named:?}"
        );
    }
    fs::set_permissions(&locked, permissions).unwrap();
    assert!(text(&output.stderr).contains("locked"), "{output:?}");
    assert!(
        text(&output.stdout).contains(&format!("unneeded   {HEADER}")),
        "{output:?}"
    );
}

/// A name that is there and is no file is neither replaced nor taken for
/// the author's source, and a comment that only starts as the mark does
/// is the author's.
#[test]
fn an_entry_that_is_not_ours_is_kept() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    project(dir);
    // LEX-1: no module is called `demo.1`, so no header was written for it.
    for mine in [
        "// Written by hgl prepare, format notes follow\n",
        "// Written by hgl prepare, format 1: the provider of module demo.1 for hgraph. Do not \
         edit.\nint mine;\n",
    ] {
        write(dir, HEADER, mine);
        let output = prepare(dir, &[], 2);
        assert_eq!(text(&output.stdout), format!("refused    {HEADER}\n"));
        assert!(
            text(&output.stderr).contains("hgl prepare did not write this file"),
            "{output:?}"
        );
        assert_eq!(read(dir, HEADER), mine);
        assert!(!dir.join(STUB).exists());
    }

    fs::remove_file(dir.join(HEADER)).unwrap();
    fs::create_dir(dir.join(STUB)).unwrap();
    let output = prepare(dir, &[], 2);
    assert_eq!(
        text(&output.stdout),
        format!("written    {HEADER}\nrefused    {STUB}\n")
    );

    #[cfg(unix)]
    {
        let link = |path: &str, to: &Path| {
            std::os::unix::fs::symlink(to, dir.join(path)).unwrap();
        };
        fs::remove_dir(dir.join(STUB)).unwrap();
        link(STUB, &dir.join("gone.cpp"));
        let output = prepare(dir, &[], 2);
        let said = text(&output.stdout);
        assert!(said.contains(&format!("refused    {STUB}")), "{said}");
        // A source kept elsewhere is the author's choice.
        write(dir, "gone.cpp", "int mine;\n");
        prepare(dir, &[], 0);
        assert_eq!(read(dir, STUB), "int mine;\n");

        fs::remove_file(dir.join(HEADER)).unwrap();
        link(HEADER, &dir.join("gone.hpp"));
        prepare(dir, &[], 2);
        assert!(fs::symlink_metadata(dir.join(HEADER)).unwrap().is_symlink());
        assert!(!dir.join("gone.hpp").exists());
    }
}

/// Two names that differ in case alone are one on some systems: neither
/// two modules' nor a module's and an entry already there are written.
#[test]
fn a_spelling_that_differs_in_case_alone_is_refused() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    project(dir);
    write(
        dir,
        "src/other.hgl",
        "module Demo.other\nnative const fn one() -> i64\n",
    );
    let output = prepare(dir, &[], 2);
    let mut said: Vec<_> = text(&output.stdout).lines().map(str::to_string).collect();
    said.sort();
    assert_eq!(
        said,
        [
            "refused    native/hgraph/Demo/other.hpp".to_string(),
            format!("refused    {HEADER}")
        ]
    );
    assert!(!dir.join("native").exists());

    fs::remove_file(dir.join("src/other.hgl")).unwrap();
    fs::create_dir_all(dir.join("native/hgraph/Demo")).unwrap();
    let output = prepare(dir, &[], 2);
    assert!(
        text(&output.stderr).contains("Demo differs from it in case alone"),
        "{output:?}"
    );
    fs::rename(
        dir.join("native/hgraph/Demo"),
        dir.join("native/hgraph/demo"),
    )
    .unwrap();
    write(dir, "native/hgraph/demo/Text.cpp", "int mine;\n");
    let output = prepare(dir, &[], 2);
    assert_eq!(
        text(&output.stdout),
        format!("written    {HEADER}\nrefused    {STUB}\n")
    );
}

/// An old header is named where the project has no source file left.
#[test]
fn a_project_with_no_source_names_its_old_headers() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    project(dir);
    prepare(dir, &[], 0);
    write(dir, "hgl.toml", "source = []\n");
    let output = prepare(dir, &[], 0);
    assert_eq!(
        text(&output.stdout),
        format!("nothing to prepare for hgraph\nunneeded   {HEADER}\n")
    );
}

/// #2488: even without sources, a failed lookup during the stale header
/// scan is an error. Only a missing directory is harmless.
#[cfg(unix)]
#[test]
fn the_header_scan_reports_a_denied_root_lookup() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempdir().unwrap();
    let dir = dir.path();
    write(dir, "hgl.toml", "source = []\n");
    prepare(dir, &[], 0);
    let native = dir.join("native");
    let root = native.join("hgraph");
    fs::create_dir_all(&root).unwrap();
    let permissions = fs::metadata(&native).unwrap().permissions();
    fs::set_permissions(&native, fs::Permissions::from_mode(0o600)).unwrap();
    if root.try_exists().is_ok() {
        // A privileged user can still search this directory.
        fs::set_permissions(&native, permissions).unwrap();
        return;
    }
    let output = prepare(dir, &[], 2);
    fs::set_permissions(&native, permissions).unwrap();
    let error = text(&output.stderr);
    assert!(
        error.contains("looking for headers") && error.contains("native/hgl.toml"),
        "{error}"
    );
}

/// #2488: a failed ownership lookup skips that directory while the scan
/// continues through the rest of the project's tree.
#[cfg(unix)]
#[test]
fn the_header_scan_reports_a_denied_nested_lookup() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempdir().unwrap();
    let dir = dir.path();
    project(dir);
    prepare(dir, &[], 0);
    write(dir, "hgl.toml", "source = []\n");
    let readable = "native/hgraph/other/text.hpp";
    write(dir, readable, &read(dir, HEADER));

    let nested = dir.join("native/hgraph/demo");
    let permissions = fs::metadata(&nested).unwrap().permissions();
    fs::set_permissions(&nested, fs::Permissions::from_mode(0o600)).unwrap();
    if nested.join("hgl.toml").try_exists().is_ok() {
        // A privileged user can still search this directory.
        fs::set_permissions(&nested, permissions).unwrap();
        return;
    }
    let output = prepare(dir, &[], 2);
    fs::set_permissions(&nested, permissions).unwrap();
    let error = text(&output.stderr);
    assert!(
        error.contains("looking for headers") && error.contains("native/hgraph/demo/hgl.toml"),
        "{error}"
    );
    assert_eq!(
        text(&output.stdout),
        format!("nothing to prepare for hgraph\nunneeded   {readable}\n")
    );
}

/// The help offers no root, as none is taken.
#[test]
fn the_help_shows_no_root() {
    let dir = tempdir().unwrap();
    let help = prepare(dir.path(), &["--help"], 0);
    assert!(!text(&help.stdout).contains("ROOT"), "{help:?}");
}
