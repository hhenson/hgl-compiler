//! A native type of a module, from its provider to the places a program has
//! for a value (NATIVE-6, NATIVE-7, #2833): the values, properties and
//! structs that cross, equality the author defines, and a dictionary, a
//! `state`, a `subscribe`, a `publish`, a `response` and a struct of one.

use std::path::Path;
use std::process::Command;

use super::{scratch, sdk_named, text, write};

const WIRES: &str = include_str!("../fixtures/demo.native_types/wires.hgl");
const WIRES_CPP: &str = include_str!("../fixtures/demo.native_types/wires.cpp");
const USERS: &str = include_str!("../fixtures/demo.native_types/users.hgl");
const FORMS: &str = include_str!("../fixtures/demo.native_types/forms.hgl");
const STRUCTS: &str = include_str!("../fixtures/demo.native_types/structs.hgl");
const FAILING: &str = include_str!("../fixtures/demo.native_types/failing.hgl");
const SOURCE: &str = "native/hgraph/demo/wires.cpp";

/// Runs `hgl` in `project`: its status, and all it says.
fn hgl(project: &Path, arguments: &[&str]) -> (Option<i32>, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_hgl"))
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
