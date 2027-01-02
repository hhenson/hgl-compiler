//! A project's own native value functions, from their declaration to a
//! passing test (NATIVE-4, NATIVE-7, #2354): called, validated, compiled
//! and linked for `hgl test`, `hgl build` and `hgl run`. A native adaptor's
//! provider is held to its header and linked in the same way (SVC-30, #2357);
//! `channels` binds one and runs it.
//!
//! Each test has a project directory of its own and runs `hgl` in it, as a
//! provider is found beside the manifest (LIB-12).

use std::fs;
#[cfg(unix)]
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Command;
#[cfg(unix)]
use std::time::{Duration, SystemTime};

use hgl_driver::case_results::CaseResult;
#[cfg(unix)]
use walkdir::WalkDir;

use super::checked::{cheat_sheet, unexpected_results};
use super::{scratch, sdk_named, text, write};

#[cfg(unix)]
const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

/// NATIVE-7: a declaration of each form the issue names, called as a value
/// and lifted onto a connection (FN-6).
#[cfg(unix)]
const WORDS: &str = r#"module demo.words
export native const fn shout(value: str) -> str
export native const fn root(value: f64) -> f64
export native const fn first(value: str) -> str?
export native const fn split(value: str, separator: str = ",") -> list<str>
export native const fn even(value: i64) -> bool

errors { "words.odd" }

fn shouted(value: str) -> str { return shout(value) }
fn rooted(value: f64) -> f64 { return root(value) }
fn parts(value: str) -> list<str> { return split(value) }
fn roots(values: dict<str, f64>) -> dict<str, f64> { return map(root, values) }
fn firsts(value: str) -> str? { return first(value) }
const fn half(value: i64) -> i64 expect even(value) raises "words.odd" { return value // 2 }
fn halves(value: i64) -> i64 expect even(value) raises "words.odd" {
    when modified(value) { return value // 2 }
}
const fn twice<T>(value: T, by: const fn(T) -> T) -> T { return by(by(value)) }
fn starts(value: str) -> str {
    when {
        let head = first(value)
        if head != null { return head }
    }
}

test values {
    assert shout("abc") == "ABC"
    assert root(16.0) == 4.0
    assert first("") == null
    assert first("xy") == "x"
    assert split("a,b") == ["a", "b"]
    assert split("a-b", separator: "-") == ["a", "b"]
    assert twice(81.0, root) == 3.0
}
test lifted {
    assert eval shouted(value: ["a", _, "b"]) == ["A", _, "B"]
    assert eval rooted(value: [4.0, 9.0]) == [2.0, 3.0]
    assert eval roots(values: [{"a": 4.0, "b": 9.0}]) == [{"a": 2.0, "b": 3.0}]
    assert eval parts(value: ["a,b", "c"]) == [["a", "b"], ["c"]]
    assert eval starts(value: ["ab", "", "c"]) == ["a", _, "c"]
    assert eval firsts(value: ["ab", "", "c"]) == ["a", null, "c"]
}
test expected {
    assert half(4) == 2
    assert raises("words.odd") { let x = half(3) }
    assert eval halves(value: [4, 6]) == [2, 3]
    assert raises("words.odd") { eval halves(value: [4, 3]) }
}
test fails { assert raises("numeric.out_of_range") { let x = root(-1.0) } }
"#;

#[cfg(unix)]
const WORDS_CPP: &str = r#"#include "words.hpp"

#include "help/upper.hpp"

#include <cmath>
#include <hglrt/failure.h>

namespace hgl_native::demo_hgl::words_hgl::n_
{
::hgraph::Str shout_hgl(const ::hgraph::Str& value_hgl)
{
    auto result = value_hgl;
    for (char& c : result) { c = help::upper(c); }
    return result;
}
::hgraph::Float root_hgl(::hgraph::Float value_hgl)
{
    if (value_hgl < 0) { ::hglrt::fail("numeric.out_of_range", "no root"); }
    return std::sqrt(value_hgl);
}
::std::optional<::hgraph::Str> first_hgl(const ::hgraph::Str& value_hgl)
{
    if (value_hgl.empty()) { return std::nullopt; }
    return value_hgl.substr(0, 1);
}
::hgraph::Bool even_hgl(::hgraph::Int value_hgl) { return value_hgl % 2 == 0; }
::hglrt::list<::hgraph::Str> split_hgl(const ::hgraph::Str& value_hgl, const ::hgraph::Str& separator_hgl)
{
    ::hglrt::list<::hgraph::Str> parts;
    for (std::size_t start = 0;;)
    {
        const auto end = value_hgl.find(separator_hgl, start);
        parts.push_back(value_hgl.substr(start, end - start));
        if (end == ::hgraph::Str::npos) { return parts; }
        start = end + separator_hgl.size();
    }
}
}
"#;

/// A header of the author's own, found from the provider directory.
#[cfg(unix)]
const UPPER: &str = "#pragma once\n#include <cctype>\n\
    namespace help { inline char upper(char c) { return static_cast<char>(std::toupper(c)); } }\n";

/// An application of `module` that calls four of its native functions as
/// values, in a source, and lifted onto the arguments that source had. They
/// are, in order, of the forms #2354 names: a `str` result, an `f64` one, a
/// `list<str>` one and a nullable one.
#[cfg(unix)]
fn forms(application: &str, module: &str, [text, number, parts, head]: [&str; 4]) -> String {
    format!(
        r#"application {application}
use {module}::{{{text}, {number}, {parts}, {head}}}
struct Forms {{
    from: str
    square: f64
    text: str
    number: f64
    parts: list<str>
    head: str?
}}
const fn known(value: str?) -> str {{
    if value != null {{ return value }}
    return "none"
}}
fn called(const from: str, const square: f64) -> Forms {{
    yield 1s: Forms(from: from, square: square, text: {text}(from), number: {number}(square),
        parts: {parts}(from), head: {head}(from))
}}
fn joined(value: Forms, text: str, number: f64, parts: list<str>, head: str?) -> list<str> {{
    when all_valid(value) && valid(value.parts[1]) && valid(parts[1]) {{
        return [
            format("{{}} {{}} {{}} {{}}", value.text, value.number, value.parts[1], known(value.head)),
            format("{{}} {{}} {{}} {{}}", text, number, parts[1], known(head)),
        ]
    }}
}}
fn both(const from: str, const square: f64) -> list<str> {{
    let value = called(from, square)
    return joined(value, {text}(value.from), {number}(value.square), {parts}(value.from),
        {head}(value.from))
}}
eval both(from: "a,b", square: 81.0)
"#
    )
}

/// Runs an application of [`forms`] in `directory`: each kind of call gives
/// `wanted`.
#[cfg(unix)]
fn runs(directory: &Path, arguments: &[&str], wanted: &str) {
    let (status, output, errors) = hgl(directory, arguments);
    assert_eq!(status, Some(0), "{output}{errors}");
    let both = format!("updated: {{0: \"{wanted}\", 1: \"{wanted}\"}}");
    assert!(output.contains(&both), "{both} in {output}");
}

/// #519's probe: one function, which gives twice its argument.
const TWICE: &str = "module demo.twice\nexport native const fn twice(value: i64) -> i64\n\
    test probe { assert twice(2) == 4 }\n";

fn twice(body: &str) -> String {
    format!(
        "#include \"twice.hpp\"\nnamespace hgl_native::demo_hgl::twice_hgl::n_\n{{\n{body}\n}}\n"
    )
}

const TWICE_BODY: &str = "::hgraph::Int twice_hgl(::hgraph::Int value) { return 2 * value; }";

/// `hgl` with `arguments`, to be run in `directory`.
fn command(directory: &Path, arguments: &[&str]) -> Command {
    let mut command = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"));
    command
        .current_dir(directory)
        .env(super::common::PROGRESS, "off")
        .env("HGL_LIBRARY_CACHE", directory.join("libraries"))
        .args(arguments);
    command
}

/// Runs `hgl` in `directory` and gives its status, output and errors.
fn hgl(directory: &Path, arguments: &[&str]) -> (Option<i32>, String, String) {
    let output = command(directory, arguments).output().unwrap();
    (
        output.status.code(),
        text(&output.stdout),
        text(&output.stderr),
    )
}

/// Runs the project's tests in its own workspace: whether they pass, and
/// what was printed.
fn tested(directory: &Path) -> (bool, String) {
    test_result(directory, &["test", "--target", "hgraph"])
}

fn test_result(directory: &Path, arguments: &[&str]) -> (bool, String) {
    let (status, output, errors) = hgl(directory, arguments);
    (status == Some(0), output + &errors)
}

fn prepared(directory: &Path) {
    let (status, output, errors) = hgl(directory, &["prepare"]);
    assert_eq!(status, Some(0), "{output}{errors}");
}

/// A project of [`TWICE`] with its provider.
fn twice_project(name: &str) -> PathBuf {
    let root = scratch(name);
    write(&root, "hgl.toml", "source = ['src']\n");
    write(&root, "src/twice.hgl", TWICE);
    prepared(&root);
    write(&root, "native/hgraph/demo/twice.cpp", &twice(TWICE_BODY));
    root
}

/// UNIT-13, FN-3, CTRL-5 (#2429): both branches go on to what follows, and the
/// first copy of it alone makes the constant. The provider's call after that read
/// gives each copy its own result, and not the one that made the constant.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_constant_first_read_after_a_selection_keeps_its_calls_apart_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("providers/cold-constant");
    write(&root, "hgl.toml", "source = ['src']\n");
    write(
        &root,
        "src/cold.hgl",
        r#"module demo.cold
native const fn echo(flag: bool) -> bool
const SEED: bool = echo(true)
fn flag(x: i64, const seen: bool) -> bool { when { return seen } }
fn chosen(b: bool, c: bool, x: i64) -> bool {
    if b { if c { return true } }
    let first = SEED
    let second = echo(false)
    return flag(x, first && second)
}
test cold {
    assert eval chosen(b: [true, false], c: [false], x: [1, 2]) == [false, false]
}
"#,
    );
    prepared(&root);
    write(
        &root,
        "native/hgraph/demo/cold.cpp",
        "#include \"cold.hpp\"\nnamespace hgl_native::demo_hgl::cold_hgl::n_\n{\n\
         ::hgraph::Bool echo_hgl(::hgraph::Bool flag) { return flag; }\n}\n",
    );
    let (passed, said) = tested(&root);
    assert!(passed, "{said}");
    assert!(said.contains("1 passed, 0 failed, 0 not run"), "{said}");
}

/// #3689: a provider compile error leaves the previous executable on
/// disk. Running it again would recreate the result file and pass.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_failed_build_runs_no_older_executable() {
    if !sdk_named() {
        return;
    }
    let root = twice_project("providers/failed_build");
    let arguments = ["test", "--target", "hgraph", "--keep", "build"];
    let (status, stdout, stderr) = hgl(&root, &arguments);
    assert_eq!(status, Some(0), "{stdout}{stderr}");
    assert!(
        stdout.starts_with("passed   executable  demo.twice::probe\n"),
        "{stdout}"
    );
    let kept = root.join("build");
    let executable = kept
        .join("bin")
        .join(format!("test-demo-twice{}", std::env::consts::EXE_SUFFIX));
    let result = kept.join("results/test-demo-twice.0.txt");
    fs::remove_file(&result).unwrap();

    write(
        &root,
        "native/hgraph/demo/twice.cpp",
        "#error controlled provider failure\n",
    );
    let (status, stdout, stderr) = hgl(&root, &arguments);
    assert_eq!(status, Some(2), "{stdout}{stderr}");
    assert!(
        stdout.starts_with("not run  executable  demo.twice::probe\n"),
        "{stdout}"
    );
    assert!(stdout.contains("controlled provider failure"), "{stdout}");
    assert!(
        stdout.ends_with("executable cases: 0 passed, 0 failed, 1 not run\n"),
        "{stdout}"
    );
    assert!(executable.is_file());
    assert!(!kept.join(".hgl-built.json").exists());
    assert!(!result.exists());
}

/// #5722: a source of the cheat sheet with a name like `not_yet_twice.hgl` holds
/// what the target refuses for a form. One whose provider does not compile is
/// not run either, and is no such refusal.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_provider_that_does_not_compile_is_no_refusal_of_a_document() {
    if !sdk_named() {
        return;
    }
    let root = scratch("providers/no_refusal");
    write(&root, "hgl.toml", "source = ['src']\n");
    let source = TWICE.replace("demo.twice", "demo.not_yet_twice");
    write(&root, "src/not_yet_twice.hgl", &source);
    prepared(&root);
    write(
        &root,
        "native/hgraph/demo/not_yet_twice.cpp",
        "#error controlled provider failure\n",
    );
    let arguments = ["test", "--target", "hgraph", "--results-json", "cases.json"];
    let (status, stdout, stderr) = hgl(&root, &arguments);
    assert_eq!(status, Some(2), "{stdout}{stderr}");
    assert!(stdout.contains("controlled provider failure"), "{stdout}");
    let rows = fs::read(root.join("cases.json")).unwrap();
    let rows: Vec<CaseResult> = serde_json::from_slice(&rows).unwrap();
    let problems = unexpected_results(&cheat_sheet(), &rows);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].starts_with("`demo.not_yet_twice::probe`: the target is to refuse"),
        "{problems:?}"
    );
}

/// Checks a successful build's reuse decision and names the test phase on failure.
fn built_twice(root: &Path, out: &str, phase: &str, reused: bool) {
    let arguments = ["build", "--tests", "--format", "json", "--out", out];
    let (status, output, errors) = hgl(root, &arguments);
    assert_eq!(status, Some(0), "{phase}: {output}{errors}");
    let built: serde_json::Value = serde_json::from_str(&output).unwrap();
    assert_eq!(built["reused"], reused, "{phase}: {output}");
}

/// Checks that a build rejects a missing provider input and names it.
fn missing_twice_input(root: &Path, out: &str, phase: &str, input: &str) {
    let arguments = ["build", "--tests", "--format", "json", "--out", out];
    let (status, output, errors) = hgl(root, &arguments);
    assert_eq!(status, Some(2), "{phase}: {output}{errors}");
    assert!(
        errors.contains("demo.twice") && errors.contains(input),
        "{phase}: {output}{errors}"
    );
}

/// Every file under `directory` with its bytes.
#[cfg(unix)]
fn files(directory: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    WalkDir::new(directory)
        .sort_by_file_name()
        .into_iter()
        .map(Result::unwrap)
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| (entry.path().to_path_buf(), fs::read(entry.path()).unwrap()))
        .collect()
}

/// Holds a tree read-only while it lives, and lets it be removed after.
#[cfg(unix)]
struct ReadOnly<'a>(&'a Path);

#[cfg(unix)]
impl<'a> ReadOnly<'a> {
    fn new(tree: &'a Path) -> Self {
        let held = Self(tree);
        held.set(0o555, 0o444);
        held
    }

    fn set(&self, directories: u32, files: u32) {
        use std::os::unix::fs::PermissionsExt as _;
        // A directory is opened again before what it holds is reached.
        for entry in WalkDir::new(self.0).into_iter().map(Result::unwrap) {
            let mode = if entry.file_type().is_dir() {
                directories
            } else {
                files
            };
            fs::set_permissions(entry.path(), fs::Permissions::from_mode(mode)).unwrap();
        }
    }
}

#[cfg(unix)]
impl Drop for ReadOnly<'_> {
    fn drop(&mut self) {
        self.set(0o755, 0o644);
    }
}

/// NATIVE-4, NATIVE-7, FN-6, FN-20: each type in scope is called as a value and on
/// a connection, in tests and in an application, and a failure is HGL's. The
/// tree is read-only for every build and keeps every byte. An unchanged one
/// is reused, and an edit to the source, or to a header it includes, is
/// built, whatever time the file is given.
#[cfg(unix)]
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_projects_own_provider_is_built_reused_and_built_again() {
    if !sdk_named() {
        return;
    }
    let root = scratch("providers/own");
    let project = root.join("project");
    write(&project, "hgl.toml", "source = ['src']\n");
    write(&project, "src/words.hgl", WORDS);
    let words = ["shout", "root", "split", "first"];
    let app = forms("demo.app", "demo.words", words);
    write(&project, "src/app.hgl", &app);
    prepared(&project);
    let source = "native/hgraph/demo/words.cpp";
    write(&project, source, WORDS_CPP);
    let help = "native/hgraph/help/upper.hpp";
    write(&project, help, UPPER);
    let before = files(&project);
    let workspace = super::argument(&root.join("workspace"));
    let test = || {
        test_result(
            &project,
            &[
                "test",
                "--target",
                "hgraph",
                "--keep",
                &workspace,
                "--optimise",
                "normal",
            ],
        )
    };
    let build = |reused: bool| {
        let arguments = ["build", "--tests", "--format", "json", "--out", &workspace];
        let (status, output, errors) = hgl(&project, &arguments);
        assert_eq!(status, Some(0), "{output}{errors}");
        let built: serde_json::Value = serde_json::from_str(&output).unwrap();
        assert_eq!(built["reused"], reused, "{output}");
    };
    {
        let _held = ReadOnly::new(&project);
        // Build both hosts once. Both commands must use this workspace.
        build(false);
        build(true);
        let (passed, said) = test();
        assert!(passed, "{said}");
        assert!(said.contains("4 passed, 0 failed, 0 not run"), "{said}");
        runs(
            &project,
            &["run", "--application", "demo.app", "--keep", &workspace],
            "A,B 9.0 b a",
        );
        let results = root.join("workspace/results");
        assert!(results.join("test-demo-words.0.txt").is_file());
        assert!(results.join("app-demo-app.run.txt").is_file());
        assert_eq!(files(&project), before);
    }

    // An older time is no reason to keep the object of the other text.
    let set_time = |path: &str, seconds| {
        File::options()
            .write(true)
            .open(project.join(path))
            .unwrap()
            .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
    };
    for (path, now, then) in [
        (source, "sqrt(value_hgl)", "cbrt(value_hgl)"),
        (help, "toupper(c)", "tolower(c)"),
    ] {
        let right = fs::read_to_string(project.join(path)).unwrap();
        write(&project, path, &right.replace(now, then));
        let (passed, said) = test();
        assert!(!passed, "{path}: {said}");
        assert!(
            said.contains("FAILED   executable  demo.words::values"),
            "{said}"
        );
        write(&project, path, &right);
        set_time(path, 1);
        let (passed, said) = test();
        assert!(passed, "{path}: {said}");
    }
    // Only the times change after the last restore. Both files must still hit.
    set_time(source, 2);
    set_time(help, 2);
    build(true);
}

/// LIB-10, LIB-11, LIB-15b: a path library and a fetched one bring their providers.
/// Neither tree is written. What is wrong with one is said to who can
/// repair it.
#[cfg(unix)]
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_librarys_provider_is_built_from_its_own_tree() {
    if !sdk_named() {
        return;
    }
    let root = scratch("providers/libraries");
    let git = "https://example.org/far";
    let tables = format!(
        "[dependencies]\nlocal = {{ path = 'local' }}\n\
         far = {{ git = '{git}', rev = '{COMMIT}' }}\n"
    );
    write(&root, "hgl.toml", &format!("source = ['src']\n{tables}"));
    write(
        &root,
        "hgl.lock",
        &format!(
            "{}[[library]]\nname = 'far'\ngit = '{git}'\nrev = '{COMMIT}'\ncommit = '{COMMIT}'\n\
             [[library]]\nname = 'local'\npath = 'local'\n",
            tables.replace("[dep", "[project.dep")
        ),
    );
    write(
        &root,
        "src/app.hgl",
        r#"module app
use local::{give_local, name_local, half_local, pair_local, root_local, split_local, head_local}
use far::{give_far, name_far, half_far, pair_far, root_far, split_far, head_far}

fn names(value: str) -> str { return name_far(name_local(value)) }
fn halves(value: f64) -> f64? { return half_far(value) }
fn near_halves(value: f64) -> f64? { return half_local(value) }
fn pairs(value: i64) -> list<i64> { return pair_far(give_local(value)) }
fn near_pairs(value: i64) -> list<i64> { return pair_local(value) }
fn roots(value: f64) -> f64 { return root_far(value) }
fn near_roots(value: f64) -> f64 { return root_local(value) }
fn splits(value: str) -> list<str> { return split_far(value) }
fn near_splits(value: str) -> list<str> { return split_local(value) }
fn heads(value: str) -> str? { return head_far(value) }
fn near_heads(value: str) -> str? { return head_local(value) }

test both { assert give_far(1) + give_local(1) == 30 }
test values {
    assert name_far(name_local("a")) == "a local far"
    assert half_far(3.0) == 1.5
    assert half_local(-3.0) == null
    assert pair_far(1) == [1, 20]
    assert pair_local(1) == [1, 10]
    assert root_far(16.0) == 4.0
    assert root_local(9.0) == 3.0
    assert split_far("a,b") == ["a,b", "a,b far"]
    assert split_local("a,b") == ["a,b", "a,b local"]
    assert head_far("xy") == "x"
    assert head_far("") == null
    assert head_local("xy") == "x"
    assert head_local("") == null
}
test lifted {
    assert eval names(value: ["a", _, "b"]) == ["a local far", _, "b local far"]
    assert eval halves(value: [3.0, -1.0]) == [1.5, null]
    assert eval near_halves(value: [-1.0, 3.0]) == [null, 1.5]
    assert eval pairs(value: [1, 2]) == [[10, 200], [20, 400]]
    assert eval near_pairs(value: [1, 2]) == [[1, 10], [2, 20]]
    assert eval roots(value: [4.0, 9.0]) == [2.0, 3.0]
    assert eval near_roots(value: [9.0, 4.0]) == [3.0, 2.0]
    assert eval splits(value: ["a", "b"]) == [["a", "a far"], ["b", "b far"]]
    assert eval near_splits(value: ["a", "b"]) == [["a", "a local"], ["b", "b local"]]
    assert eval heads(value: ["ab", "", "c"]) == ["a", null, "c"]
    assert eval near_heads(value: ["ab", "", "c"]) == ["a", null, "c"]
}
"#,
    );
    for name in ["local", "far"] {
        let functions =
            ["name", "root", "split", "head"].map(|function| format!("{function}_{name}"));
        let app = forms(
            &format!("demo.{name}"),
            name,
            functions.each_ref().map(String::as_str),
        );
        write(&root, &format!("src/run_{name}.hgl"), &app);
    }
    let far = root.join("libraries/far").join(COMMIT);
    for (tree, name, gives) in [(root.join("local"), "local", 10), (far.clone(), "far", 20)] {
        write(
            &tree,
            "hgl.toml",
            &format!("source = ['lib']\n[library]\nname = '{name}'\n"),
        );
        write(
            &tree,
            "lib/m.hgl",
            &format!(
                "module {name}\nexport native const fn give_{name}(value: i64) -> i64\n\
                 export native const fn name_{name}(value: str) -> str\n\
                 export native const fn half_{name}(value: f64) -> f64?\n\
                 export native const fn pair_{name}(value: i64) -> list<i64>\n\
                 export native const fn root_{name}(value: f64) -> f64\n\
                 export native const fn split_{name}(value: str) -> list<str>\n\
                 export native const fn head_{name}(value: str) -> str?\n"
            ),
        );
        // The author prepares it in a checkout, which is no cache.
        let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
            .current_dir(&tree)
            .env("HGL_LIBRARY_CACHE", root.join("no-cache"))
            .arg("prepare")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        write(
            &tree,
            &format!("native/hgraph/{name}.cpp"),
            &format!(
                "#include \"{name}.hpp\"\n#include <cmath>\nnamespace hgl_native::{name}_hgl::n_\n{{\n\
                 ::hgraph::Int give_{name}_hgl(::hgraph::Int value) {{ return {gives} * value; }}\n\
                 ::hgraph::Str name_{name}_hgl(const ::hgraph::Str& value) {{ return value + \" {name}\"; }}\n\
                 ::std::optional<::hgraph::Float> half_{name}_hgl(::hgraph::Float value)\n\
                 {{ if (value < 0) {{ return ::std::nullopt; }} return value / 2; }}\n\
                 ::hglrt::list<::hgraph::Int> pair_{name}_hgl(::hgraph::Int value)\n\
                 {{ return {{value, {gives} * value}}; }}\n\
                 ::hgraph::Float root_{name}_hgl(::hgraph::Float value) {{ return std::sqrt(value); }}\n\
                 ::hglrt::list<::hgraph::Str> split_{name}_hgl(const ::hgraph::Str& value)\n\
                 {{ return {{value, value + \" {name}\"}}; }}\n\
                 ::std::optional<::hgraph::Str> head_{name}_hgl(const ::hgraph::Str& value)\n\
                 {{ if (value.empty()) {{ return ::std::nullopt; }} return value.substr(0, 1); }}\n}}\n"
            ),
        );
    }
    hgl_fetch::Cache::new(root.join("libraries")).index_fixture("far", COMMIT);
    let near = root.join("local");
    let before = (files(&near), files(&far));
    {
        let (_near, _far) = (ReadOnly::new(&near), ReadOnly::new(&far));
        let (passed, said) = tested(&root);
        assert!(passed, "{said}");
        runs(
            &root,
            &["run", "--application", "demo.local"],
            "a,b local 9.0 a,b local a",
        );
        runs(
            &root,
            &["run", "--application", "demo.far"],
            "a,b far 9.0 a,b far a",
        );
    }
    assert_eq!((files(&near), files(&far)), before);

    // LIB-15f: a later format is said of the library and not of its user.
    let header = far.join("native/hgraph/far.hpp");
    let right = fs::read_to_string(&header).unwrap();
    fs::write(&header, right.replace("format 1:", "format 99:")).unwrap();
    hgl_fetch::Cache::new(root.join("libraries")).index_fixture("far", COMMIT);
    let (passed, said) = tested(&root);
    assert!(
        !passed
            && said.contains(&format!(
                "the library `far` at {COMMIT}: use the hgl that wrote it, or a later one, or \
                 another release"
            )),
        "{said}"
    );

    fs::remove_file(header).unwrap();
    hgl_fetch::Cache::new(root.join("libraries")).index_fixture("far", COMMIT);
    fs::remove_file(root.join("local/native/hgraph/local.cpp")).unwrap();
    let (passed, said) = tested(&root);
    assert!(!passed, "{said}");
    let line = |file: &str| {
        said.lines()
            .find(|line| line.contains(file))
            .unwrap_or_else(|| panic!("{file} is named: {said}"))
            .to_string()
    };
    let fetched = line("far.hpp is missing");
    assert!(
        fetched.contains(&format!("the library `far` at {COMMIT}"))
            && fetched.contains("use another release")
            && !fetched.contains("hgl prepare"),
        "{fetched}"
    );
    let near = line("local.cpp is missing");
    assert!(near.contains("Run `hgl prepare` in "), "{near}");
}

/// LIB-15f, NATIVE-7, #519: a header that is not what the declarations give, and a
/// source that is not there, stop the build before any C++ is compiled.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_header_that_is_not_the_declarations_stops_the_build() {
    if !sdk_named() {
        return;
    }
    let root = twice_project("providers/headers");
    let (passed, said) = tested(&root);
    assert!(passed, "{said}");
    let header = "native/hgraph/demo/twice.hpp";
    let source = "native/hgraph/demo/twice.cpp";
    let right = fs::read_to_string(root.join(header)).unwrap();
    let refused = |wanted: &[&str]| {
        let (passed, said) = tested(&root);
        assert!(!passed, "{said}");
        // LIB-15f: the declaration is named, whatever is wrong.
        for wanted in wanted.iter().chain(&["`twice` of ", "src/twice.hgl:2:24"]) {
            assert!(said.contains(wanted), "{wanted:?} in {said}");
        }
        assert!(!said.contains("FAILED"), "nothing is compiled: {said}");
    };
    let repair = "Run `hgl prepare`, and commit the result";

    fs::remove_file(root.join(header)).unwrap();
    refused(&["demo/twice.hpp is missing", repair]);

    write(&root, header, &format!("{right}// and more\n"));
    refused(&[
        "demo/twice.hpp is not what hgl prepare writes for the module, from line 10",
        repair,
    ]);
    write(&root, header, &right.replace('\n', "\r\n"));
    refused(&["has other line ends", repair]);
    write(&root, header, "#pragma once\n");
    refused(&["was not written by hgl prepare", repair]);
    write(&root, header, &right.replace("format 1:", "format 99:"));
    let format = hgl_hgraph::provider::FORMAT;
    let later = format!("has format 99, and this hgl writes format {format}");
    refused(&[later.as_str()]);

    // The declaration changes, and the committed header does not.
    write(&root, header, &right);
    write(
        &root,
        "src/twice.hgl",
        &TWICE.replace("i64)", "f64)").replace("(2)", "(2.0)"),
    );
    refused(&[
        "does not declare the native function `twice` of ",
        "src/twice.hgl:2:24 as `::hgraph::Int twice_hgl(::hgraph::Float value_hgl);`",
        repair,
    ]);
    write(&root, "src/twice.hgl", TWICE);

    fs::remove_file(root.join(source)).unwrap();
    refused(&["demo/twice.cpp is missing", repair]);
    assert!(!root.join(source).exists(), "a build writes no source");
}

/// #3790, NATIVE-7: both partial plans check even an unrelated provider
/// before linking, and recheck a changed provider after a successful launch.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn selected_launches_check_providers() {
    if !sdk_named() {
        return;
    }
    let root = twice_project("providers/selected");
    write(
        &root,
        "src/app.hgl",
        "application demo.app\n\
        use demo.twice::{twice}\n\
        fn pulse(const value: i64) -> i64 { yield 1s: twice(value) }\n\
        eval pulse(value: 3)\n",
    );
    // Neither launch imports this module. Its provider is checked but
    // is absent from both executables' link inputs.
    write(
        &root,
        "src/spare.hgl",
        "module demo.spare\nexport native const fn spare(value: i64) -> i64\n",
    );
    prepared(&root);
    let spare = "native/hgraph/demo/spare.cpp";
    let stub = fs::read_to_string(root.join(spare)).unwrap();
    let source = "native/hgraph/demo/twice.cpp";
    // #3789: run first so production owns build and tests use its child.
    for (arguments, target) in [
        (&["run", "--keep", "build"][..], "run/app-demo-app"),
        (
            &[
                "test", "--target", "hgraph", "--test", "probe", "--keep", "build",
            ][..],
            ".hgl-tests/bin/test-demo-twice",
        ),
    ] {
        let executable = root
            .join("build")
            .join(format!("{target}{}", std::env::consts::EXE_SUFFIX));
        write(&root, source, &twice(TWICE_BODY));
        write(&root, spare, &stub);
        let (passed, said) = test_result(&root, arguments);
        assert!(
            !passed && said.contains("the native function `spare` is not defined"),
            "{said}"
        );
        assert!(
            !executable.exists(),
            "linked {target} before checking spare"
        );

        write(&root, spare, &twice(TWICE_BODY).replace("twice", "spare"));
        let (passed, said) = test_result(&root, arguments);
        assert!(passed, "{said}");
        assert!(
            executable.is_file(),
            "missing {target} after {arguments:?}: {said}"
        );
        fs::remove_file(root.join(source)).unwrap();
        let (passed, said) = test_result(&root, arguments);
        assert!(!passed && said.contains("twice.cpp is missing"), "{said}");
        write(&root, source, &twice(""));
        let (passed, said) = test_result(&root, arguments);
        assert!(
            !passed && said.contains("the native function `twice` is not defined"),
            "{said}"
        );
    }
}

/// LIB-15g, NATIVE-7: a function the source does not define, or defines with other
/// parameters or another result, stops the build before anything runs, and
/// is named as HGL declares it.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_function_the_source_does_not_define_stops_the_build() {
    if !sdk_named() {
        return;
    }
    let root = twice_project("providers/definitions");
    let source = "native/hgraph/demo/twice.cpp";
    for (body, wanted) in [
        // What `hgl prepare` leaves: no definition.
        ("", "the native function `twice` is not defined in "),
        // One no other object can link, and one of a longer name.
        (
            "static ::hgraph::Int twice(::hgraph::Int value) { return value; }\n\
             ::hgraph::Int twice_hgl2(::hgraph::Int value) { return twice(value); }",
            "the native function `twice` is not defined in ",
        ),
        (
            "::hgraph::Int twice_hgl(::hgraph::Float) { return 4; }",
            "the native function `twice` is defined with another signature in ",
        ),
        (
            "::hgraph::Float twice_hgl(::hgraph::Int) { return 4; }",
            "`twice` is declared in its header as",
        ),
    ] {
        write(&root, source, &twice(body));
        let (passed, said) = tested(&root);
        assert!(!passed, "{body}: {said}");
        for wanted in [wanted, "src/twice.hgl:2:24", "demo/twice.cpp"] {
            assert!(said.contains(wanted), "{wanted:?} in {said}");
        }
        assert!(
            said.contains("not run  executable  demo.twice::probe"),
            "{said}"
        );
        assert!(!said.contains("undefined reference"), "{said}");
    }
    write(&root, source, &twice(TWICE_BODY));
    let (passed, said) = tested(&root);
    assert!(passed, "{said}");
}

/// SVC-30: adaptors of each direction a channel has, one with a struct.
const WIRES: &str = "module demo.wires\n\
    struct Order {\n    name: str\n    size: i64?\n}\n\
    export channel lines() -> result<str?, error>\n\
    export channel orders(send: atomic<Order>)\n\
    export native adaptor tail{name: str, follow: bool = false} serves lines\n\
    export native adaptor desk serves orders\n\
    export native const fn twice(value: i64) -> i64\n\
    test probe { assert twice(2) == 4 }\n";

const WIRES_CPP: &str = r#"#include "wires.hpp"

#include <atomic>
#include <thread>

namespace hgl_native::demo_hgl::wires_hgl::n_
{
::hgraph::Int twice_hgl(::hgraph::Int value) { return 2 * value; }

namespace
{
struct Tail final : tail_hgl
{
    Tail(const options& given, connector& out) : name{given.name_hgl}, follow{given.follow_hgl}, out{out} {}
    ~Tail() override { if (reader.joinable()) { reader.join(); } }
    void start() override
    {
        reader = std::thread([this] {
            out.send_blocking(::std::optional<::hgraph::Str>{name});
            if (!follow) { out.send_blocking(::std::nullopt); }
        });
    }
    void stop() override { stopped = true; }
    ::hgraph::Str name;
    bool follow;
    connector& out;
    std::atomic<bool> stopped{false};
    std::thread reader;
};

struct Desk final : desk_hgl
{
    explicit Desk(connector& out) : out{out} {}
    void start() override {}
    void stop() override {}
    void on_input(const Order_hgl& value) override
    {
        if (value.size_hgl.value_or(0) < 0) { out.end_failed(::hglrt::make_error(value.name_hgl)); }
    }
    connector& out;
};
}

::std::unique_ptr<tail_hgl> tail_hgl::make(const options& given, connector& out)
{
    return ::std::make_unique<Tail>(given, out);
}
::std::unique_ptr<desk_hgl> desk_hgl::make(const options&, connector& out)
{
    return ::std::make_unique<Desk>(out);
}
}
"#;

/// SVC-30, NATIVE-7, LIB-15f, LIB-15g: a native adaptor's provider is built
/// with the module's functions. A `make` that is not defined and a header of
/// another declaration stop the build and name the adaptor. A class that
/// leaves out what its channel needs does not compile.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_native_adaptors_provider_is_held_to_its_declaration() {
    if !sdk_named() {
        return;
    }
    let root = scratch("providers/adaptors");
    write(&root, "hgl.toml", "source = ['src']\n");
    write(&root, "src/wires.hgl", WIRES);
    prepared(&root);
    let source = "native/hgraph/demo/wires.cpp";
    write(&root, source, WIRES_CPP);
    let (passed, said) = tested(&root);
    assert!(passed, "{said}");

    let refused = |wanted: &[&str]| {
        let (passed, said) = tested(&root);
        assert!(!passed, "{said}");
        for wanted in wanted {
            assert!(said.contains(wanted), "{wanted:?} in {said}");
        }
        assert!(!said.contains("undefined reference"), "{said}");
    };
    let (without, _) = WIRES_CPP
        .split_once("::std::unique_ptr<desk_hgl> desk_hgl::make")
        .unwrap();
    write(&root, source, &format!("{without}}}\n"));
    refused(&[
        "src/wires.hgl:9:23: the native adaptor `desk` is not defined in ",
        "static ::std::unique_ptr<desk_hgl> make(const options& given, connector& out);",
    ]);
    let without = WIRES_CPP.replace(
        "void on_input(const Order_hgl& value) override",
        "void f(const Order_hgl& value)",
    );
    write(&root, source, &without);
    // GCC and Apple clang both call the class abstract. What else they say
    // differs, and a report is shown only up to a number of lines.
    refused(&[
        "abstract class",
        "demo/wires.cpp is the provider of module demo.wires",
    ]);

    write(&root, source, WIRES_CPP);
    write(
        &root,
        "src/wires.hgl",
        &WIRES.replace("size: i64?", "size: i64"),
    );
    refused(&[
        "does not declare `struct Order_hgl` as the native adaptor `desk` of ",
        "Run `hgl prepare`, and commit the result",
    ]);
    write(
        &root,
        "src/wires.hgl",
        &WIRES
            .replace("follow: bool", "follow: i64")
            .replace("false", "0"),
    );
    refused(&["does not declare `struct tail_hgl` as the native adaptor `tail` of "]);
}

/// NATIVE-7, #2512: a build is not reused where its manifest has since left the native
/// with no provider, nor where a file it is compiled from cannot be seen. A
/// pipe beside the providers is no input, and is not waited for. The
/// project's directory has a name Ninja would split.
#[cfg(unix)]
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_build_that_no_longer_holds_is_not_reused() {
    use std::os::unix::fs::PermissionsExt as _;
    // #4831: clear a previous run's links even if this run lacks the SDK.
    let root = scratch("providers/a|b $c");
    if !sdk_named() {
        fs::remove_dir(&root).unwrap();
        return;
    }
    let (both, moved) = (
        "source = ['src', 'cases']\n",
        "source = ['src']\ntests = ['cases']\n",
    );
    write(&root, "hgl.toml", both);
    write(&root, "src/other.hgl", "module demo.other\n");
    write(&root, "cases/twice.hgl", TWICE);
    prepared(&root);
    write(&root, "native/hgraph/demo/twice.cpp", &twice(TWICE_BODY));
    let passes = || {
        let (passed, said) = tested(&root);
        assert!(passed, "{said}");
    };
    passes();

    // LIB-16: changing the owner alone invalidates the previous success.
    write(
        &root,
        "hgl.toml",
        &format!("{both}[library]\nname = 'pricing'\n"),
    );
    let (passed, said) = tested(&root);
    assert!(!passed && said.contains("module.owner"), "{said}");

    write(&root, "hgl.toml", moved);
    let (passed, said) = tested(&root);
    assert!(
        !passed && said.contains("`twice` (declared under the manifest's `tests`"),
        "{said}"
    );
    write(&root, "hgl.toml", both);
    passes();

    let made = Command::new("mkfifo")
        .arg(root.join("native/hgraph/pipe"))
        .status()
        .unwrap();
    assert!(made.success());
    passes();

    // #2530: the link leads to another directory and every file is as it
    // was. Links that lead nowhere are beside it.
    let provider = "native/hgraph/demo/twice.cpp";
    let picked = twice(TWICE_BODY).replace("2 *", "PICKED *");
    write(
        &root,
        provider,
        &format!("#include \"pick/value.hpp\"\n{picked}"),
    );
    write(&root, "native/hgraph/demo/value.hpp", "#define PICKED 2\n");
    write(&root, "native/hgraph/value.hpp", "#define PICKED 3\n");
    let link = |target: &str, name: &str| {
        std::os::unix::fs::symlink(target, root.join("native/hgraph").join(name)).unwrap();
    };
    link("scratch", "scratch");
    link("value.hpp/none", "through");
    link(".", "demo/pick");
    passes();
    let pick = root.join("native/hgraph/demo/pick");
    fs::remove_file(&pick).unwrap();
    link("..", "demo/pick");
    let (passed, said) = tested(&root);
    // Built, and its check of the value fails: a build that failed lists
    // the test as not run.
    assert!(
        !passed
            && said.contains("FAILED   executable  demo.twice::probe\n")
            && said.contains("0 passed, 1 failed, 0 not run"),
        "{said}"
    );
    fs::remove_file(&pick).unwrap();
    link(".", "demo/pick");
    passes();

    let hidden = root.join("native/hgraph/demo");
    let set = |mode| fs::set_permissions(&hidden, fs::Permissions::from_mode(mode)).unwrap();
    set(0o311);
    // Root lists it all the same.
    let listed = fs::read_dir(&hidden).is_ok();
    let (passed, said) = tested(&root);
    set(0o755);
    assert!(
        listed || (!passed && said.contains("demo may hold a provider's files")),
        "{said}"
    );
    passes();
    // The next test step walks this tree and cannot follow "through".
    fs::remove_dir_all(&root).unwrap();
}

/// NATIVE-7, LIB-15f, #3477: a workspace under `toolchains` still needs
/// the provider's source even when it can reuse the build.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_workspace_under_toolchains_still_reads_its_provider_source() {
    missing_provider_under_toolchains("source", "twice.cpp");
}

/// NATIVE-7, LIB-15f, #3477: the same ownership check protects the header.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_workspace_under_toolchains_still_reads_its_provider_header() {
    missing_provider_under_toolchains("header", "twice.hpp");
}

fn missing_provider_under_toolchains(name: &str, missing: &str) {
    if !sdk_named() {
        return;
    }
    let root = twice_project(&format!("providers/{name}/toolchains/demo"));
    built_twice(&root, ".", &format!("cold build with {name}"), false);
    built_twice(&root, ".", &format!("unchanged warm {name}"), true);
    fs::remove_file(root.join("native/hgraph/demo").join(missing)).unwrap();
    missing_twice_input(&root, ".", &format!("warm missing {name}"), missing);
    missing_twice_input(&root, "cold", &format!("cold missing {name}"), missing);
}

/// NATIVE-7, #3477: a locked project cannot borrow another directory's cache
/// ownership, even under a hash-shaped name.
#[cfg(unix)]
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn symlinked_toolchain_evidence_does_not_hide_providers() {
    if !sdk_named() {
        return;
    }
    for (evidence, contents, missing) in [
        (
            "description.json",
            r#"{"family":"gcc","compiler":"g++","compile":[],"link":[],"header":null,"libraries":[]}"#,
            "twice.cpp",
        ),
        (
            ".hgl-toolchain",
            "HGL hgraph toolchain cache\n",
            "twice.hpp",
        ),
    ] {
        let root = twice_project(&format!(
            "providers/borrowed-{evidence}/toolchains/0123456789abcdef"
        ));
        let foreign = root.parent().unwrap().join("fedcba9876543210");
        write(&foreign, ".hgl-lock", "");
        let target = write(&foreign, evidence, contents);
        std::os::unix::fs::symlink(target, root.join(evidence)).unwrap();

        built_twice(&root, ".", &format!("cold with borrowed {evidence}"), false);
        built_twice(&root, ".", &format!("warm with borrowed {evidence}"), true);
        fs::remove_file(root.join("native/hgraph/demo").join(missing)).unwrap();
        missing_twice_input(&root, ".", &format!("warm without {missing}"), missing);
        missing_twice_input(&root, "cold", &format!("cold without {missing}"), missing);
    }
}

/// NATIVE-7, #2544, #2800, #3477: a link above the providers leads the scan into a
/// build directory in the project. What the build writes there is no input:
/// the first build succeeds, the next reuses it, and a header of the
/// project's that the link reaches is still one, under `obj/` or `modules/`.
#[cfg(unix)]
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_build_directory_a_link_reaches_is_no_input() {
    if !sdk_named() {
        return;
    }
    let root = twice_project("providers/outputs");
    write(&root, "value.hpp", "#define PICKED 2\n");
    write(&root, "build/obj/value.hpp", "#define OFFSET 0\n");
    write(
        &root,
        "build/obj/modules/mod-options.i",
        "#define SCALE 1\n",
    );
    write(&root, "build/modules/mod-options.h", "#define ADJUST 0\n");
    let picked = twice(TWICE_BODY).replace("2 *", "((PICKED + OFFSET) * SCALE + ADJUST) *");
    write(
        &root,
        "native/hgraph/demo/twice.cpp",
        &format!(
            "#include \"../up/value.hpp\"\n\
             #include \"../up/build/obj/value.hpp\"\n\
             #include \"../up/build/obj/modules/mod-options.i\"\n\
             #include \"../up/build/modules/mod-options.h\"\n\
             {picked}"
        ),
    );
    std::os::unix::fs::symlink("../..", root.join("native/hgraph/up")).unwrap();
    built_twice(&root, "build", "cold build with handwritten headers", false);
    built_twice(&root, "build", "unchanged warm headers", true);
    let inputs = root.join("build/modules/prov-demo-twice.inputs");
    for (header, edit) in [
        ("value.hpp", "#define PICKED (1 + 1)\n"),
        ("build/obj/value.hpp", "#define OFFSET (1 - 1)\n"),
        ("build/obj/modules/mod-options.i", "#define SCALE (2 - 1)\n"),
        ("build/modules/mod-options.h", "#define ADJUST (3 - 3)\n"),
    ] {
        let before = fs::read(&inputs).unwrap();
        write(&root, header, edit);
        built_twice(&root, "build", &format!("warm edit to {header}"), false);
        assert_ne!(fs::read(&inputs).unwrap(), before, "{header}");
        built_twice(&root, "build", &format!("unchanged warm {header}"), true);
    }
    fs::remove_file(root.join("build/modules/mod-options.h")).unwrap();
    missing_twice_input(&root, "build", "warm missing include", "mod-options.h");
    missing_twice_input(&root, "cold", "cold missing include", "mod-options.h");
}

/// NATIVE-7, #3477: handwritten includes with executable-like names are
/// tracked by both the reuse key and the provider's input digest.
#[cfg(unix)]
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn handwritten_headers_beside_executables_are_provider_inputs() {
    if !sdk_named() {
        return;
    }
    let root = twice_project("providers/headers-beside-executables");
    let headers = [
        (
            "bin/test-options.h",
            "#define OFFSET 0\n",
            "#define OFFSET (1 - 1)\n",
        ),
        (
            "run/app-options.h",
            "#define SCALE 2\n",
            "#define SCALE (1 + 1)\n",
        ),
    ];
    for (header, original, _) in headers {
        write(&root.join("build"), header, original);
    }
    let body = twice(TWICE_BODY).replace("2 *", "(SCALE + OFFSET) *");
    write(
        &root,
        "native/hgraph/demo/twice.cpp",
        &format!(
            "#include \"../up/build/bin/test-options.h\"\n\
             #include \"../up/build/run/app-options.h\"\n\
             {body}"
        ),
    );
    std::os::unix::fs::symlink("../..", root.join("native/hgraph/up")).unwrap();
    built_twice(&root, "build", "cold with both headers", false);
    built_twice(&root, "build", "warm with both headers", true);

    let inputs = root.join("build/modules/prov-demo-twice.inputs");
    for (header, _, edit) in headers {
        let before = fs::read(&inputs).unwrap();
        let path = write(&root.join("build"), header, edit);
        built_twice(&root, "build", &format!("warm edit to {header}"), false);
        assert_ne!(fs::read(&inputs).unwrap(), before, "{header}");
        built_twice(&root, "build", &format!("warm with edited {header}"), true);
        fs::remove_file(&path).unwrap();
        missing_twice_input(&root, "build", &format!("warm without {header}"), header);
        let (directory, _) = header.split_once('/').unwrap();
        let cold = format!("cold-{directory}");
        missing_twice_input(&root, &cold, &format!("cold without {header}"), header);
        fs::write(path, edit).unwrap();
        built_twice(
            &root,
            "build",
            &format!("first recovery with {header}"),
            false,
        );
        built_twice(
            &root,
            "build",
            &format!("warm after restoring {header}"),
            true,
        );
    }
}

/// NATIVE-7, #3477: check all output paths before a generated header
/// replaces a handwritten include reached through a directory link.
#[cfg(unix)]
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn generated_headers_cannot_overwrite_linked_provider_inputs() {
    if !sdk_named() {
        return;
    }
    let root = twice_project("providers/generated-header-collision");
    let header = "build/modules/mod-demo-twice.h";
    let handwritten = "#define PICKED 2\n";
    write(&root, header, handwritten);
    let source = "native/hgraph/demo/twice.cpp";
    let provider = format!(
        "#include \"../up/{header}\"\n{}",
        twice(TWICE_BODY).replace("2 *", "PICKED *")
    );
    write(&root, source, &provider);
    std::os::unix::fs::symlink("../..", root.join("native/hgraph/up")).unwrap();
    let (status, output, errors) = hgl(
        &root,
        &["build", "--tests", "--format", "json", "--out", "build"],
    );
    assert_eq!(fs::read(root.join(header)).unwrap(), handwritten.as_bytes());
    assert_eq!(status, Some(2), "{output}{errors}");
    assert!(
        errors.contains("would overwrite input") && errors.contains("mod-demo-twice.h"),
        "{errors}"
    );
    assert!(!root.join("build/build.ninja").exists());
    assert_eq!(fs::read_dir(root.join("build/modules")).unwrap().count(), 1);

    let safe = "build/modules/mod-options.h";
    fs::rename(root.join(header), root.join(safe)).unwrap();
    write(&root, source, &provider.replace(header, safe));
    built_twice(
        &root,
        "build",
        "first build after moving the include",
        false,
    );
    built_twice(&root, "build", "warm after moving the include", true);
    assert_eq!(fs::read(root.join(safe)).unwrap(), handwritten.as_bytes());
}

/// LIB-12, #519: roots given on the command line have no tree, and a native
/// declared under the manifest's `tests` has no prepared provider. A call
/// of either is not written, and why is said.
#[test]
fn a_native_with_no_provider_says_why() {
    let root = scratch("providers/none");
    write(&root, "hgl.toml", "source = ['src']\ntests = ['cases']\n");
    write(&root, "src/twice.hgl", TWICE);
    write(
        &root,
        "cases/more.hgl",
        "module demo.more\nnative const fn one() -> i64\ntest its_own { assert one() == 1 }\n",
    );
    let (status, output, errors) = hgl(&root, &["test", "src", "--target", "hgraph"]);
    assert_eq!(status, Some(2), "{output}{errors}");
    assert!(
        output.contains(
            "the hgraph target does not write the native function `twice` (a source root given \
             has no hgl.toml to keep its provider beside) yet"
        ),
        "{output}"
    );
    let arguments = ["test", "--target", "hgraph", "--test", "demo.more::its_own"];
    let (status, output, errors) = hgl(&root, &arguments);
    assert_eq!(status, Some(2), "{output}{errors}");
    assert!(
        output.contains("`one` (declared under the manifest's `tests`, for which no provider"),
        "{output}"
    );
}
