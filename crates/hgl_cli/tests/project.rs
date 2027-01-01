//! CLI project discovery before compilation (LIB-10 to LIB-14).
//! Each test uses a private project and cache without network access.

mod common;
#[path = "project/manifest_roots.rs"]
mod manifest_roots;

use std::path::Path;
use std::process::{Command, Output};

use common::{text, write};
use tempfile::tempdir;

const COMMANDS: &[&[&str]] = &[
    &["check"],
    &["test"],
    &["build"],
    &["run"],
    &["doc", "--format", "json"],
    &["emit", "--out", "out"],
];
const SOURCE: &str = "source = ['src']\n";
const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
const HINT: &str = "`std` is missing from `hgl.toml`. Run `hgl add std`";

fn run(dir: &Path, args: &[&str], status: i32) -> Output {
    let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .current_dir(dir)
        .env("HGL_LIBRARY_CACHE", dir.join("libraries"))
        .env("HGL_PROGRESS", "off")
        .args(args)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(status), "{args:?}: {output:?}");
    output
}

fn local(dir: &Path, extra: &str) {
    let entry = "pricing = { path = 'local' }";
    write(
        dir,
        "hgl.toml",
        &format!("{SOURCE}[dependencies]\n{entry}\n"),
    );
    write(
        dir,
        "hgl.lock",
        &format!(
            "[project.dependencies]\n{entry}\n[[library]]\nname = 'pricing'\npath = 'local'\n"
        ),
    );
    write(
        dir,
        "local/hgl.toml",
        &format!("source = ['lib']\ntests = ['absent']\n[library]\nname = 'pricing'\n{extra}"),
    );
}

fn locked(dir: &Path, test: bool) {
    let table = if test {
        "test-dependencies"
    } else {
        "dependencies"
    };
    let entry = "std = '2026.12.1'";
    write(
        dir,
        "hgl.toml",
        &format!("{SOURCE}tests = ['cases']\n[{table}]\n{entry}\n"),
    );
    write(
        dir,
        "hgl.lock",
        &format!(
            "[project.{table}]\n{entry}\n[[library]]\nname = 'std'\nrelease = '2026.12.1'\n\
         git = '{}'\ncommit = '{COMMIT}'\ntest = {test}\n",
            hgl_manifest::STD_ADDRESS
        ),
    );
}

/// LIB-12: clap's missing argument plus the result of the upward search.
#[test]
fn no_manifest_explains_the_missing_root() {
    let dir = tempdir().unwrap();
    for args in COMMANDS {
        let error = text(&run(dir.path(), args, 2).stderr);
        assert!(
            error.contains("the following required arguments were not provided")
                && error.contains("<ROOT>...")
                && error.contains("no hgl.toml was found"),
            "{error}"
        );
    }
}

/// LIB-6, LIB-10, LIB-12: the nearest manifest sets the base directory.
/// Source alone needs no lock. Only test reads the project's tests.
#[test]
fn project_roots_are_relative_to_the_manifest_two_directories_up() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("project");
    let cwd = project.join("one/two");
    std::fs::create_dir_all(&cwd).unwrap();
    write(dir.path(), "hgl.toml", "invalid");
    write(&project, "hgl.toml", SOURCE);
    write(
        &project,
        "src/app.hgl",
        "module app\nexport fn value() {}\n",
    );
    write(&project, "outside.hgl", "invalid");
    let doc = run(&cwd, &["doc", "--format", "json"], 0);
    assert!(text(&doc.stdout).contains("value"));
    run(&cwd, &["emit", "--out", "out"], 0);
    assert!(cwd.join("out/modules/mod-app.cpp").is_file());
    write(
        &project,
        "hgl.toml",
        &format!("{SOURCE}tests = ['cases']\n[dependencies]\n[test-dependencies]\n"),
    );
    write(
        &project,
        "cases/tests.hgl",
        "module cases\nuse app::{value}\ntest included { assert true }\n",
    );
    let check = run(&cwd, &["check"], 0);
    assert!(text(&check.stdout).contains("checked 1 file"));
    let test = run(&cwd, &["test"], 2);
    assert!(text(&test.stdout).contains("cases::included"), "{test:?}");
}

/// LIB-12: a failed lookup stops discovery before the outer project.
#[cfg(unix)]
#[test]
fn check_stops_at_a_manifest_loop_unless_given_a_root() {
    let dir = tempdir().unwrap();
    let outer = dir.path().canonicalize().unwrap();
    let cwd = outer.join("inner/sub");
    let link = outer.join("inner/hgl.toml");
    write(&outer, "hgl.toml", SOURCE);
    write(&outer, "src/app.hgl", "module app\n");
    write(&cwd, "given.hgl", "module given\n");
    std::os::unix::fs::symlink("hgl.toml", &link).unwrap();

    let failed = run(&cwd, &["check"], 2);
    assert!(
        text(&failed.stderr).contains(&link.display().to_string()),
        "{failed:?}"
    );
    assert!(failed.stdout.is_empty());
    run(&cwd, &["check", "given.hgl"], 0);

    std::fs::remove_file(link).unwrap();
    let check = run(&cwd, &["check"], 0);
    assert!(text(&check.stdout).contains("checked 1 file"));
}

/// LIB-10, LIB-12: fetching the outer path dependency would create both locks.
#[cfg(unix)]
#[test]
fn fetch_stops_at_a_manifest_loop_before_locking_the_outer_project() {
    let dir = tempdir().unwrap();
    let outer = dir.path().canonicalize().unwrap();
    let cwd = outer.join("inner/sub");
    let link = outer.join("inner/hgl.toml");
    std::fs::create_dir_all(&cwd).unwrap();
    std::os::unix::fs::symlink("hgl.toml", &link).unwrap();
    let manifest = format!("{SOURCE}[dependencies]\npricing = {{ path = 'local' }}\n");
    write(&outer, "hgl.toml", &manifest);
    write(
        &outer,
        "local/hgl.toml",
        "source = ['lib']\n[library]\nname = 'pricing'\n",
    );

    let failed = run(&cwd, &["fetch"], 2);
    assert!(
        text(&failed.stderr).contains(&link.display().to_string()),
        "{failed:?}"
    );
    assert!(failed.stdout.is_empty());
    assert_eq!(
        std::fs::read_to_string(outer.join("hgl.toml")).unwrap(),
        manifest
    );
    assert!(!outer.join(hgl_fetch::FETCH_LOCK_FILE).try_exists().unwrap());
    let lock = outer.join(hgl_manifest::LOCK_FILE);
    assert!(!lock.try_exists().unwrap());

    std::fs::remove_file(link).unwrap();
    run(&cwd, &["fetch"], 0);
    assert!(std::fs::read_to_string(lock).unwrap().contains("pricing"));
}

/// LIB-6: source is required and both lists stay in the manifest's directory.
#[test]
fn missing_source_and_invalid_roots_name_the_manifest_and_key() {
    let dir = tempdir().unwrap();
    for (manifest, key) in [
        ("", "source"),
        ("source = ['../outside']", "source"),
        ("source = ['/outside']", "source"),
        ("source = ['src']\ntests = ['one/../../outside']", "tests"),
        ("source = ['src']\ntests = ['/outside']", "tests"),
    ] {
        write(dir.path(), "hgl.toml", manifest);
        let error = text(&run(dir.path(), &["check"], 2).stderr);
        assert!(
            error.contains("hgl.toml") && error.contains(&format!("`{key}`")),
            "{error}"
        );
    }
}

/// LIB-7, LIB-10, LIB-12, FND-12: read the live library's source only.
#[test]
fn a_path_is_relative_to_the_project_and_uses_the_live_source() {
    let dir = tempdir().unwrap();
    local(
        dir.path(),
        &format!("compiler = '{}'\n", hgl_manifest::compiler_release()),
    );
    write(dir.path(), "local/hgl.lock", "invalid");
    write(
        dir.path(),
        "local/lib/p.hgl",
        "module pricing\nexport fn quote() {}\n",
    );
    write(
        dir.path(),
        "src/app.hgl",
        "module app\nuse pricing::{quote}\n",
    );
    let output = run(&dir.path().join("src"), &["check"], 0);
    assert!(text(&output.stdout).contains("checked 2 files"));
}

/// LIB-10, LIB-12, TYPE-7, TIME-5: a library's public node needs its
/// private helper and enum. The same tree as the project keeps everything.
#[test]
fn a_dependency_is_pruned_only_for_its_consumer() {
    let root = tempdir().unwrap();
    let dir = root.path();
    local(dir, "");
    write(
        dir,
        "local/lib/p.hgl",
        r#"module pricing
enum Side { buy, sell }
const fn selected(side: Side) -> bool => side == Side.buy
export fn quote(x: bool) -> bool {
    when { return selected(Side.buy) }
}
export const fn unrelated() -> bool => false
"#,
    );
    write(
        dir,
        "src/app.hgl",
        "module app\nuse pricing::{quote}\nfn kept(x: bool) -> bool => quote(x)\n",
    );
    run(dir, &["emit", "--out", "out"], 0);
    let modules = dir.join("out/modules");
    let unit = std::fs::read_to_string(modules.join("mod-pricing.cpp")).unwrap();
    assert!(
        unit.contains("quote_hgl") && unit.contains("selected_hgl"),
        "{unit}"
    );
    assert!(!unit.contains("unrelated_hgl"));
    assert!(
        !std::fs::read_to_string(modules.join("mod-pricing.h"))
            .unwrap()
            .contains("unrelated_hgl")
    );
    assert!(
        std::fs::read_to_string(modules.join("type-pricing.h"))
            .unwrap()
            .contains("Side_hgl")
    );
    run(&dir.join("local"), &["emit", "--out", "own"], 0);
    let own = std::fs::read_to_string(dir.join("local/own/modules/mod-pricing.cpp")).unwrap();
    assert!(own.contains("unrelated_hgl"));
}

/// TYPE-3, TYPE-14: registration can be the only use of a concrete leaf.
#[test]
fn a_nullable_parent_keeps_its_library_schemas() {
    let root = tempdir().unwrap();
    let dir = root.path();
    local(dir, "");
    write(
        dir,
        "local/lib/p.hgl",
        r#"module pricing
export abstract struct Shape { id: i64 }
struct Round : Shape { radius: i64 }
export abstract struct Item<T> { value: T }
struct Tagged<T> : Item<T> {}
struct Other { x: i64 }
"#,
    );
    write(
        dir,
        "src/app.hgl",
        r#"module app
use pricing::{Shape, Item}
struct Probe {
    item: Shape? = null
    next: Item<i64>? = null
}
"#,
    );
    run(dir, &["emit", "--out", "out"], 0);
    let types = std::fs::read_to_string(dir.join("out/modules/type-pricing.h")).unwrap();
    assert!(types.contains("Round_hgl>::value_meta()"), "{types}");
    assert!(!types.contains("Other_hgl"));
    let header = std::fs::read_to_string(dir.join("out/modules/mod-app.h")).unwrap();
    assert!(
        header.contains("Tagged_hgl<::hgraph::Int>>::value_meta()"),
        "{header}"
    );
    assert!(!dir.join("out/modules/mod-pricing.cpp").exists());
}

/// GEN-13, TYPE-7: only the applied argument names the enumerator in C++.
#[test]
fn an_inferred_value_argument_keeps_its_enum() {
    let root = tempdir().unwrap();
    let dir = root.path();
    local(dir, "");
    write(
        dir,
        "local/lib/side.hgl",
        "module pricing\nexport enum Side { buy, sell }\nenum Other { left, right }\n",
    );
    write(
        dir,
        "src/app.hgl",
        r#"module app
use pricing::{Side}
struct Box<V> requires type(V) == Side { value: i64 }
struct Order { bid: Box<Side.buy> }
"#,
    );
    run(dir, &["emit", "--out", "out"], 0);
    let modules = dir.join("out/modules");
    let app = std::fs::read_to_string(modules.join("type-app.h")).unwrap();
    assert!(
        app.contains("#include \"type-pricing.h\"") && app.contains("Side_hgl::buy_hgl"),
        "{app}"
    );
    let enums = std::fs::read_to_string(modules.join("type-pricing.h")).unwrap();
    assert!(
        enums.contains("enum class Side_hgl") && !enums.contains("Other_hgl"),
        "{enums}"
    );
}

/// TYPE-3, TYPE-14, UNIT-1: neither the parent nor its wrapper has an
/// object. A different part of the consuming module supplies the object.
#[test]
fn a_nested_parent_registers_sibling_library_leaves_in_the_consumer() {
    let root = tempdir().unwrap();
    let dir = root.path();
    local(dir, "");
    write(
        dir,
        "local/lib/base.hgl",
        "module pricing.base\nexport abstract struct Shape { id: i64 }\n",
    );
    write(
        dir,
        "local/lib/leaves.hgl",
        "module pricing.leaves\nuse pricing.base::{Shape}\nstruct Round : Shape { radius: i64 }\n",
    );
    write(
        dir,
        "local/lib/wrap.hgl",
        "module pricing.wrap\nuse pricing.base::{Shape}\nexport struct Probe { item: Shape? = null }\n",
    );
    write(
        dir,
        "src/types.hgl",
        "module app part types\nuse pricing.wrap::{Probe}\nstruct Holder { probe: Probe }\n",
    );
    write(
        dir,
        "src/app.hgl",
        "module app\nconst fn keep() -> bool => true\n",
    );
    run(dir, &["emit", "--out", "out"], 0);
    let modules = dir.join("out/modules");
    let header = std::fs::read_to_string(modules.join("mod-app.h")).unwrap();
    assert!(
        header.contains("#include \"type-pricing-leaves.h\""),
        "{header}"
    );
    let types = std::fs::read_to_string(modules.join("type-pricing-leaves.h")).unwrap();
    assert!(types.contains("Round_hgl>::value_meta()"), "{types}");
    assert!(!modules.join("mod-app.part-types.cpp").exists());
}

/// LIB-10 to LIB-12: read the lock's exact commit and respect its test mark.
#[test]
fn cached_source_is_selected_by_name_commit_and_test_mark() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    let tree = dir.join("libraries/std").join(COMMIT);
    write(
        &tree,
        "hgl.toml",
        "source = ['hgl']\ntests = ['absent']\n[library]\nname = 'std'\n",
    );
    write(
        &tree,
        "hgl/math.hgl",
        "module std.math\nexport fn value() {}\n",
    );
    hgl_fetch::Cache::new(dir.join("libraries")).index_fixture("std", COMMIT);
    write(dir, "libraries/std/other/invalid.hgl", "invalid");
    write(dir, "src/app.hgl", "module app\nuse std.math::{value}\n");
    locked(dir, false);
    run(dir, &["check"], 0);
    run(dir, &["emit", "--out", "out"], 0);
    assert!(!dir.join("out/modules/mod-std-math.cpp").exists());
    locked(dir, true);
    write(dir, "src/app.hgl", "module app\n");
    write(
        dir,
        "cases/test.hgl",
        "module cases\nuse std.math::{value}\n",
    );
    let check = run(dir, &["check"], 0);
    assert!(text(&check.stdout).contains("checked 1 file"));
    run(dir, &["test"], 0);
}

/// LIB-7, LIB-11, LIB-13: a rev uses the cached manifest too. A library
/// with the wrong name is refused even under the compiler override.
#[test]
fn a_locked_revision_checks_the_cached_library() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    let tree = dir.join("libraries/pricing").join(COMMIT);
    let entry = format!("pricing = {{ git = 'https://example.org/pricing', rev = '{COMMIT}' }}");
    write(dir, "hgl.toml", &format!("{SOURCE}[dependencies]\n{entry}"));
    write(
        dir,
        "hgl.lock",
        &format!(
            "[project.dependencies]\n{entry}\n[[library]]\nname = 'pricing'\n\
        git = 'https://example.org/pricing'\nrev = '{COMMIT}'\ncommit = '{COMMIT}'"
        ),
    );
    write(
        &tree,
        "hgl.toml",
        "source = ['lib']\n[library]\nname = 'other'\n",
    );
    hgl_fetch::Cache::new(dir.join("libraries")).index_fixture("pricing", COMMIT);
    let args = ["check", "--ignore-library-compiler"];
    let error = text(&run(dir, &args, 2).stderr);
    assert!(
        error.contains("library.name") && error.contains("pricing"),
        "{error}"
    );
    write(
        &tree,
        "hgl.toml",
        "source = ['lib']\n[library]\nname = 'pricing'\ncompiler = '9999.1.1'",
    );
    hgl_fetch::Cache::new(dir.join("libraries")).index_fixture("pricing", COMMIT);
    assert!(text(&run(dir, &["check"], 2).stderr).contains("9999.1.1"));
    write(&tree, "lib/p.hgl", "module pricing\n");
    hgl_fetch::Cache::new(dir.join("libraries")).index_fixture("pricing", COMMIT);
    write(dir, "src/app.hgl", "module app\nuse pricing as p\n");
    run(dir, &args, 0);
}

/// Each refusal precedes even discovery of the absent project source.
/// LIB-10, LIB-11, LIB-13: JSON mode preserves stderr and status.
fn refusal(dir: &Path, message: &str) -> String {
    let error = text(&run(dir, &["check"], 2).stderr);
    assert!(error.contains(message), "{error}");
    assert_eq!(error.lines().count(), 1, "{error}");
    for args in COMMANDS[1..]
        .iter()
        .copied()
        .chain([&["check", "--json"][..]])
    {
        let output = run(dir, args, 2);
        assert!(output.stdout.is_empty());
        assert_eq!(text(&output.stderr), error, "{args:?}");
    }
    error
}

/// LIB-10, LIB-11: missing and stale locks, changed path dependencies and,
/// under `--offline`, an absent locked commit each give the recovery command.
#[test]
fn lock_and_tree_refusals_ask_for_fetch_before_reading_source() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    write(
        dir,
        "hgl.toml",
        &format!("{SOURCE}[dependencies]\nstd = '2026.12.1'"),
    );
    assert!(refusal(dir, "run `hgl fetch`").contains("hgl.lock"));
    write(dir, "hgl.lock", "");
    assert!(refusal(dir, "run `hgl fetch`").contains("dependencies.std"));
    local(dir, "[dependencies]\nstd = '2026.12.1'\n");
    assert!(refusal(dir, "run `hgl fetch`").contains("pricing"));
    locked(dir, false);
    for args in COMMANDS
        .iter()
        .copied()
        .chain([&["check", "--ignore-library-compiler"][..], &["prepare"]])
    {
        let output = run(dir, &[args, &["--offline"]].concat(), 2);
        let error = text(&output.stderr);
        assert!(
            error.contains("run `hgl fetch`") && error.contains(COMMIT),
            "{args:?}: {error}"
        );
        assert!(output.stdout.is_empty());
    }
    assert!(!dir.join("libraries").exists());
}

/// LIB-10 to LIB-12: a library that only a path library names is read from
/// where that library says, and its row is held to what names it.
#[test]
fn a_path_librarys_own_library_is_used() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    local(dir, "[dependencies]\nrates = { path = '../rates' }\n");
    write(
        dir,
        "rates/hgl.toml",
        "source = ['lib']\n[library]\nname = 'rates'\n",
    );
    write(
        dir,
        "rates/lib/r.hgl",
        "module rates\nexport fn rate() {}\n",
    );
    write(
        dir,
        "local/lib/p.hgl",
        "module pricing\nuse rates::{rate}\nexport fn quote() {}\n",
    );
    write(dir, "src/app.hgl", "module app\nuse pricing::{quote}\n");
    assert!(refusal(dir, "run `hgl fetch`").contains("pricing"));
    run(dir, &["fetch"], 0);
    let checked = run(dir, &["check"], 0);
    assert!(text(&checked.stdout).contains("checked 3 files"));

    let lock = std::fs::read_to_string(dir.join("hgl.lock")).unwrap();
    assert!(lock.contains("path = \"local/../rates\""), "{lock}");
    let marked = lock.replace(
        "path = \"local/../rates\"\n",
        "path = \"local/../rates\"\ntest = true\n",
    );
    assert_ne!(marked, lock);
    write(dir, "hgl.lock", &marked);
    assert!(refusal(dir, "run `hgl fetch`").contains("rates"));
}

/// LIB-16: a library has the modules that begin with its whole name, and a
/// project adds none to them. LIB-12: roots given are not held to either.
#[test]
fn a_module_outside_its_librarys_names_is_refused() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    local(dir, "");
    write(dir, "src/app.hgl", "module app\n");
    write(dir, "local/lib/p.hgl", "module pricing.curve\n");
    run(dir, &["check"], 0);

    write(dir, "local/lib/p.hgl", "module pricingx.curve\n");
    for args in COMMANDS {
        let error = text(&run(dir, args, 1).stderr);
        assert!(
            error.contains("module.owner")
                && error.contains("pricingx.curve")
                && error.contains("p.hgl"),
            "{args:?}: {error}"
        );
    }
    run(dir, &["check", "src", "local/lib"], 0);

    write(dir, "local/lib/p.hgl", "module pricing.curve\n");
    for module in ["pricing.extra", "pricing.curve part more"] {
        write(dir, "src/app.hgl", &format!("module {module}\n"));
        let error = text(&run(dir, &["check"], 1).stderr);
        assert!(
            error.contains("module.owner") && error.contains("a project cannot add"),
            "{error}"
        );
        run(dir, &["check", "src", "local/lib"], 0);
    }
    // A library with no source file keeps its names.
    write(dir, "src/app.hgl", "module pricing.extra\n");
    write(
        dir,
        "local/hgl.toml",
        "source = []\n[library]\nname = 'pricing'\n",
    );
    let error = text(&run(dir, &["check"], 1).stderr);
    assert!(error.contains("a project cannot add"), "{error}");
    run(dir, &["check", "src"], 0);
    // A name that only begins alike is the project's to use.
    write(dir, "src/app.hgl", "module pricingx.curve\n");
    run(dir, &["check"], 0);
}

/// Writes the path library `name` in a directory of its name, with one
/// source file.
fn path_library(dir: &Path, name: &str, tables: &str, source: &str) {
    write(
        dir,
        &format!("{name}/hgl.toml"),
        &format!("source = ['lib']\n[library]\nname = '{name}'\n{tables}"),
    );
    write(dir, &format!("{name}/lib/m.hgl"), source);
}

/// Runs a command that refuses one `use` (LIB-12) and gives what it says.
fn undeclared(dir: &Path, args: &[&str]) -> String {
    let error = text(&run(dir, args, 1).stderr);
    let count = error
        .matches("error[module/import.undeclared_library]")
        .count();
    assert_eq!(count, 1, "{args:?}: {error}");
    error
}

/// LIB-12: a library's file uses what that library's own manifest names. That
/// the project names it too is not enough. Roots given are not checked.
#[test]
fn a_library_names_the_libraries_it_uses() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    write(
        dir,
        "hgl.toml",
        &format!("{SOURCE}[dependencies]\na = {{ path = 'a' }}\nb = {{ path = 'b' }}\n"),
    );
    write(
        dir,
        "src/app.hgl",
        "module app\nuse a::{twice}\nuse b::{one}\nconst fn two() -> i64 => twice(one())\n",
    );
    let source = "module a\nuse b::{one}\nexport const fn twice(x: i64) -> i64 => x + one()\n";
    path_library(dir, "a", "", source);
    path_library(
        dir,
        "b",
        "",
        "module b\nexport const fn one() -> i64 => 1\n",
    );
    run(dir, &["fetch"], 0);
    let manifest = Path::new("a").join("hgl.toml").display().to_string();
    for args in COMMANDS {
        let error = undeclared(dir, args);
        assert!(
            error.contains(&manifest)
                && error.contains("the library `b`")
                && error.contains("through the project")
                && error.contains("a `path` to "),
            "{args:?}: {error}"
        );
    }
    run(dir, &["check", "src", "a/lib", "b/lib"], 0);

    path_library(dir, "a", "[dependencies]\nb = { path = '../b' }\n", source);
    run(dir, &["fetch"], 0);
    run(dir, &["check"], 0);
}

/// LIB-12: `[test-dependencies]` are for the files under `tests` only.
#[test]
fn a_test_dependency_is_used_in_tests_only() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    write(
        dir,
        "hgl.toml",
        &format!("{SOURCE}tests = ['cases']\n[test-dependencies]\na = {{ path = 'a' }}\n"),
    );
    path_library(
        dir,
        "a",
        "",
        "module a\nexport const fn one() -> i64 => 1\n",
    );
    write(dir, "src/app.hgl", "module app\n");
    write(dir, "cases/t.hgl", "module cases\nuse a::{one}\n");
    run(dir, &["fetch"], 0);
    run(dir, &["test"], 0);

    write(dir, "src/app.hgl", "module app\nuse a::{one}\n");
    let error = undeclared(dir, &["test"]);
    assert!(
        error.contains("app.hgl") && error.contains("`[test-dependencies]` only"),
        "{error}"
    );
    // Without the tests the library is in no root (UNIT-2).
    let error = text(&run(dir, &["check"], 1).stderr);
    assert!(
        error.contains("import.unknown_module") && !error.contains("undeclared_library"),
        "{error}"
    );

    // A `source` root may reach the tests too. They are tests all the same,
    // and what is not under `tests` is none.
    write(
        dir,
        "hgl.toml",
        "source = ['.']\ntests = ['cases']\n[test-dependencies]\na = { path = 'a' }\n",
    );
    let error = undeclared(dir, &["test"]);
    assert!(error.contains("app.hgl"), "{error}");
    write(dir, "src/app.hgl", "module app\n");
    run(dir, &["test"], 0);
}

/// LIB-12, TST-18, UNIT-2: a module that only a rejection case's file declares
/// is no module of the program, whichever library it is in.
#[test]
fn a_rejection_cases_module_is_unknown_and_not_undeclared() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    write(
        dir,
        "hgl.toml",
        &format!("{SOURCE}[dependencies]\na = {{ path = 'a' }}\n"),
    );
    write(dir, "src/app.hgl", "module app\nuse b::{one}\n");
    path_library(
        dir,
        "a",
        "[dependencies]\nb = { path = '../b' }\n",
        "module a\n",
    );
    path_library(
        dir,
        "b",
        "",
        "# expect-error(module, \"import.unknown_module\")\nmodule b\nuse b.missing::{one}\n",
    );
    run(dir, &["fetch"], 0);
    let error = text(&run(dir, &["check"], 1).stderr);
    assert_eq!(
        error.matches("error[module/import.unknown_module]").count(),
        1,
        "{error}"
    );
    assert!(!error.contains("undeclared_library"), "{error}");
}

/// LIB-12, UNIT-11: a file's own tree and the prelude need no entry.
#[test]
fn a_projects_own_modules_and_the_prelude_need_no_entry() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    write(dir, "hgl.toml", SOURCE);
    write(
        dir,
        "src/own.hgl",
        "module own.piece\nexport const fn one() -> i64 => 1\n",
    );
    write(
        dir,
        "src/app.hgl",
        "module app\nuse own.piece::{one}\nconst fn two() -> i64 => one() + 1\n",
    );
    write(
        dir,
        "src/prelude.hgl",
        "module plain\nconst fn size(x: i64) -> i64 => abs(x)\n",
    );
    run(dir, &["check"], 0);
}

/// LIB-12, LIB-14, UNIT-3: what an exported signature reaches is used with no
/// entry for its library. A `use` of that library needs one.
#[test]
fn a_librarys_types_are_used_without_naming_their_library() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    local(dir, "[dependencies]\nstd = { path = '../std' }\n");
    path_library(
        dir,
        "std",
        "",
        "module std.stream\nexport struct Reading { value: i64 }\n\
         export const fn reading(x: i64) -> Reading => Reading(value: x)\n",
    );
    write(
        dir,
        "local/lib/p.hgl",
        "module pricing.curve\nuse std.stream::{Reading, reading}\n\
         export const fn mid(x: i64) -> Reading => reading(x)\n\
         export const fn spread(from: Reading) -> i64 => from.value\n",
    );
    let app = "module app\nuse pricing.curve::{mid, spread}\n";
    let body = "const fn both() -> i64 => spread(mid(1)) + mid(2).value\n";
    write(dir, "src/app.hgl", &format!("{app}{body}"));
    run(dir, &["fetch"], 0);
    run(dir, &["check"], 0);

    write(
        dir,
        "src/app.hgl",
        &format!("{app}use std.stream::{{reading}}\n{body}"),
    );
    // `hgl add std` would write a release, which this source is not.
    let entry = "std = { path = \"local/../std\" }";
    for args in COMMANDS {
        let error = undeclared(dir, args);
        assert!(
            error.contains("the build has `std` through the library `pricing`")
                && error.contains(&format!("by hand: `{entry}`")),
            "{error}"
        );
        assert_eq!(error.matches(HINT).count(), 1, "{error}");
    }
    // Each `use` is refused, and LIB-14's advice is given once for them all.
    write(dir, "src/more.hgl", "module more\nuse std.stream as s\n");
    let error = text(&run(dir, &["check"], 1).stderr);
    let refused = "error[module/import.undeclared_library]";
    assert_eq!(error.matches(refused).count(), 2, "{error}");
    assert_eq!(error.matches(HINT).count(), 1, "{error}");
    let json = run(dir, &["check", "--json"], 1);
    let report: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(report["diagnostics"].as_array().unwrap().len(), 2);
    assert_eq!(text(&json.stdout).matches(HINT).count(), 1);
    run(dir, &["check", "src", "local/lib", "std/lib"], 0);

    write(
        dir,
        "hgl.toml",
        &format!("{SOURCE}[dependencies]\npricing = {{ path = 'local' }}\n{entry}\n"),
    );
    run(dir, &["fetch"], 0);
    run(dir, &["check"], 0);
}

/// LIB-12, LIB-14: the project's advice is not for a library that lacks the
/// entry, whatever its directory is called.
#[test]
fn a_library_that_lacks_std_gets_no_advice_for_the_project() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    local(dir, "[dependencies]\nstd = { path = '../std' }\n");
    let named = "which the project's a";
    write(
        dir,
        "hgl.toml",
        &format!(
            "{SOURCE}[dependencies]\npricing = {{ path = 'local' }}\na = {{ path = \"{named}\" }}\n"
        ),
    );
    write(dir, "src/app.hgl", "module app\n");
    write(dir, "local/lib/p.hgl", "module pricing\n");
    path_library(dir, "std", "", "module std.stream\n");
    write(
        dir,
        &format!("{named}/hgl.toml"),
        "source = ['lib']\n[library]\nname = 'a'\n",
    );
    write(
        dir,
        &format!("{named}/lib/m.hgl"),
        "module a\nuse std.stream as s\n",
    );
    run(dir, &["fetch"], 0);
    let error = undeclared(dir, &["check"]);
    assert!(
        error.contains(named) && error.contains("Run `hgl add std` in that directory"),
        "{error}"
    );
    assert!(!error.contains(HINT), "{error}");
}

/// LIB-6, LIB-10, LIB-11: fetch cannot repair an invalid lock or an
/// unreadable or invalid manifest in a tree that is already present.
#[test]
fn invalid_locks_and_library_manifests_do_not_suggest_fetch() {
    let dir = tempdir().unwrap();
    let dir = dir.path();
    local(dir, "compiler = 'invalid'\n");
    let path = refusal(dir, "`library.compiler`");

    write(dir, "hgl.lock", "[");
    let lock = refusal(dir, "hgl.lock");

    locked(dir, false);
    let tree = dir.join("libraries/std").join(COMMIT);
    std::fs::create_dir_all(&tree).unwrap();
    hgl_fetch::Cache::new(dir.join("libraries")).index_fixture("std", COMMIT);
    let missing = refusal(dir, "hgl.toml");
    write(&tree, "hgl.toml", "source = 42");
    hgl_fetch::Cache::new(dir.join("libraries")).index_fixture("std", COMMIT);
    let cached = refusal(dir, "`source`");

    for error in [path, lock, missing, cached] {
        assert!(!error.contains("hgl fetch"), "{error}");
    }
}

/// LIB-13, FND-12: the override is specific to the version check.
#[test]
fn a_later_compiler_is_required_unless_overridden() {
    let dir = tempdir().unwrap();
    local(dir.path(), "compiler = '9999.12.10'\n");
    let error = refusal(dir.path(), "--ignore-library-compiler");
    assert!(
        error.contains("9999.12.10")
            && error.contains(&hgl_manifest::compiler_release().to_string())
    );
    write(dir.path(), "local/lib/p.hgl", "module pricing\n");
    write(dir.path(), "src/app.hgl", "module app\n");
    run(dir.path(), &["check", "--ignore-library-compiler"], 0);
}

/// UNIT-2, LIB-12, LIB-14: only an unknown std import gets the extra line.
#[test]
fn only_project_commands_explain_a_missing_std_dependency() {
    let dir = tempdir().unwrap();
    write(
        dir.path(),
        "src/app.hgl",
        "module app\nuse std.math as math\nuse std.text as text\n",
    );
    write(dir.path(), "hgl.toml", SOURCE);
    for args in COMMANDS {
        let error = text(&run(dir.path(), args, 1).stderr);
        assert!(error.contains("import.unknown_module"), "{error}");
        assert_eq!(error.matches(HINT).count(), 1, "{error}");
    }
    let json = run(dir.path(), &["check", "--json"], 1);
    let report: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert!(
        report["diagnostics"][0]["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|note| note == HINT)
    );
    assert_eq!(text(&json.stdout).matches(HINT).count(), 1);
    write(
        dir.path(),
        "src/app.hgl",
        "module app\nuse stdout as output\n",
    );
    let error = text(&run(dir.path(), &["check"], 1).stderr);
    assert!(error.contains("import.unknown_module") && !error.contains(HINT));
}

/// LIB-12: a root bypasses even a manifest that cannot be parsed.
#[test]
fn explicit_roots_bypass_the_manifest_and_its_hints() {
    let dir = tempdir().unwrap();
    write(dir.path(), "hgl.toml", "invalid");
    write(
        dir.path(),
        "src/app.hgl",
        "module app\nuse std.math as math\n",
    );
    for args in COMMANDS {
        let mut args = args.to_vec();
        args.push("src");
        let error = text(&run(dir.path(), &args, 1).stderr);
        assert!(
            error.contains("import.unknown_module") && !error.contains(HINT),
            "{error}"
        );
    }
}
