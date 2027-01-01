//! A native type of a module, from its provider to the places a program has
//! for a value (NATIVE-6, NATIVE-7, #2833): the values, properties and
//! structs that cross, equality the author defines, and a dictionary, a
//! `state`, a `subscribe`, a `publish`, a `response` and a struct of one.

use std::path::Path;
use std::process::Command;

use super::{scratch, sdk_named, text, write};

const WIRES: &str =
    hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.native_types/wires.hgl");
const WIRES_CPP: &str =
    hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.native_types/wires.cpp");
const USERS: &str =
    hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.native_types/users.hgl");
const FORMS: &str =
    hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.native_types/forms.hgl");
const STRUCTS: &str =
    hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.native_types/structs.hgl");
const FAILING: &str =
    hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.native_types/failing.hgl");
/// Modules with nothing beside what each tries: the name, the module and its
/// provider.
const ALONE: [(&str, &str, &str); 4] = [
    (
        "peers",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.native_types/alone/peers.hgl"),
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.native_types/alone/peers.cpp"),
    ),
    (
        "outcomes",
        hgl_test_paths::fixture!(
            "crates/hgl_cli/tests/fixtures/demo.native_types/alone/outcomes.hgl"
        ),
        hgl_test_paths::fixture!(
            "crates/hgl_cli/tests/fixtures/demo.native_types/alone/outcomes.cpp"
        ),
    ),
    (
        "replies",
        hgl_test_paths::fixture!(
            "crates/hgl_cli/tests/fixtures/demo.native_types/alone/replies.hgl"
        ),
        hgl_test_paths::fixture!(
            "crates/hgl_cli/tests/fixtures/demo.native_types/alone/replies.cpp"
        ),
    ),
    (
        "sides",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.native_types/alone/sides.hgl"),
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.native_types/alone/sides.cpp"),
    ),
];
const SOURCE: &str = "native/hgraph/demo/wires.cpp";

/// Runs `hgl` in `project`: its status, and all it says.
fn hgl(project: &Path, arguments: &[&str]) -> (Option<i32>, String) {
    let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .current_dir(project)
        .env(super::common::PROGRESS, "off")
        .args(arguments)
        .output()
        .unwrap();
    (
        output.status.code(),
        text(&output.stdout) + &text(&output.stderr),
    )
}

/// A project of the fixture's provider and `sources`.
fn project(name: &str, sources: &[(&str, &str)]) -> std::path::PathBuf {
    let root = scratch(name);
    write(&root, "hgl.toml", "source = ['src']\n");
    write(&root, "src/wires.hgl", WIRES);
    for (path, source) in sources {
        write(&root, path, source);
    }
    let (status, said) = hgl(&root, &["prepare"]);
    assert_eq!(status, Some(0), "{said}");
    write(&root, SOURCE, WIRES_CPP);
    root
}

/// Every case passes but the one whose provider gives an empty value, which
/// fails at its call and names the function.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_native_type_is_a_value_of_the_program() {
    if !sdk_named() {
        return;
    }
    let sources = [
        ("src/users.hgl", USERS),
        ("src/forms.hgl", FORMS),
        ("src/structs.hgl", STRUCTS),
        ("src/failing.hgl", FAILING),
    ];
    let root = project("native-types", &sources);
    let (status, said) = hgl(&root, &["test", "--target", "hgraph"]);
    assert_eq!(status, Some(1), "{said}");
    let passed = (WIRES.to_owned() + USERS + FORMS + STRUCTS)
        .matches("\ntest ")
        .count();
    let summary = format!("{passed} passed, 1 failed, 0 not run");
    assert!(said.contains(&summary), "{summary} in {said}");
    let empty = "failing.hgl:6:33: the native function `demo.wires::lost` gives no value";
    assert!(said.contains(empty), "{said}");
}

/// NATIVE-7, LIB-15f: a function of a type that its author left out is named
/// before anything is linked, with its declaration and its prototype.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_function_a_native_type_lacks_is_named() {
    if !sdk_named() {
        return;
    }
    let root = project("native-types-lacking", &[]);
    let lacking: String = WIRES_CPP
        .lines()
        .filter(|line| !line.contains("Wire_hgl::hash(") && !line.contains("Wire_hgl::number_hgl("))
        .map(|line| format!("{line}\n"))
        .collect();
    write(&root, SOURCE, &lacking);
    let (status, said) = hgl(&root, &["test", "--target", "hgraph"]);
    assert_eq!(status, Some(2), "{said}");
    for (part, prototype) in [
        ("hash", "static ::std::size_t hash(const data& value);"),
        (
            "number",
            "static ::hgraph::Int number_hgl(const data& value);",
        ),
    ] {
        let wanted = format!("`{part}` of the native type `Wire` is not defined in");
        assert!(said.contains(&wanted), "{wanted} in {said}");
        assert!(said.contains(prototype), "{prototype} in {said}");
    }
}

/// NATIVE-6, NATIVE-7, EXPR-2 (#2868): a module with no adaptor and one
/// conversion or one `result` builds, as each header brings what it names. A
/// provider's failure in a property comes before that of a later argument, and
/// in a place's key before that of the value (FN-15, EXPR-18).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_module_with_one_native_type_builds_alone() {
    if !sdk_named() {
        return;
    }
    let root = scratch("native-types-alone");
    write(&root, "hgl.toml", "source = ['src']\n");
    for (name, module, _) in ALONE {
        write(&root, &format!("src/{name}.hgl"), module);
    }
    let (status, said) = hgl(&root, &["prepare"]);
    assert_eq!(status, Some(0), "{said}");
    for (name, _, provider) in ALONE {
        write(&root, &format!("native/hgraph/demo/{name}.cpp"), provider);
    }
    let (status, said) = hgl(&root, &["test", "--target", "hgraph"]);
    assert_eq!(status, Some(1), "{said}");
    assert!(said.contains("3 passed, 7 failed, 0 not run"), "{said}");
    let member = "a provider's value has an enum value that is none of its members";
    assert_eq!(said.matches(member).count(), 6, "{said}");
    // ERR-17.3: the failing conversion belongs to the property read.
    let (_, sides, _) = ALONE.iter().find(|(name, _, _)| *name == "sides").unwrap();
    let line = sides
        .lines()
        .position(|s| s.contains("pick(w.side,"))
        .unwrap()
        + 1;
    let report = said
        .split_once("demo.sides::alone\n")
        .unwrap()
        .1
        .lines()
        .next()
        .unwrap();
    assert!(
        report.contains(member) && report.ends_with(&format!("sides.hgl:{line}")),
        "{said}"
    );
    assert!(!said.contains("numeric.division_by_zero"), "{said}");
    assert_eq!(
        said.matches("value.index_out_of_range").count(),
        1,
        "{said}"
    );
}
