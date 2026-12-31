//! GEN-5, UNIT-14: each application's generated code calls its own
//! candidate, in its own functions and in a module's
//! (hgl-compiler#2372). The SDK case lives in `hgl_cli`'s
//! `application_candidates`.

use super::emit_with;

/// The definitions in `unit` that call the candidate of application `name`.
fn calls(files: &[hgl_hgraph::File], unit: &str, name: &str) -> usize {
    let unit = files
        .iter()
        .find(|file| file.path.ends_with(unit))
        .unwrap_or_else(|| panic!("no {unit}"));
    unit.text
        .lines()
        .filter(|line| line.contains(&format!("::hgl::{name}_hgl::m_::c_::")))
        .filter(|line| line.trim_start().starts_with("return "))
        .count()
}

#[test]
fn a_modules_function_calls_each_applications_candidate() {
    let lib = "module lib\nexport operator o(x: i64) -> i64\nexport const fn h(x: i64) -> i64 => o(x) + 100\n";
    let application = |name: &str, by: i64| {
        format!(
            "application {name}\nuse lib::{{o, h}}\nimpl const fn o(x: i64) -> i64 => x * {by}\nfn g() -> i64 => h(2)\neval g()\n"
        )
    };
    let (p, q) = (application("p", 1), application("q", 7));
    let emitted = emit_with(&[("lib.hgl", lib), ("p.hgl", &p), ("q.hgl", &q)], &|_| true);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let files = &emitted.output.files;
    // One `h` for each: the ordinary one and the instance for `q`.
    assert_eq!(calls(files, "mod-lib.cpp", "p"), 1);
    assert_eq!(calls(files, "mod-lib.cpp", "q"), 1);
}

/// UNIT-13, UNIT-14, GEN-5: each link takes the library that initializes
/// base with its own candidate, including when both entries are emitted.
#[test]
fn a_module_constant_links_with_its_applications_candidate() {
    let lib = "module lib\nexport operator o(x: i64) -> i64\nconst base: i64 = o(3)\nexport const fn h(x: i64) -> i64 => x + base\n";
    let application = |name: &str, by: i64| {
        format!(
            "application {name}\nuse lib::{{o, h}}\nimpl const fn o(x: i64) -> i64 => x * {by}\nfn g() -> i64 => h(1)\neval g()\n"
        )
    };
    let (p, q) = (application("p", 1), application("q", 7));
    let emitted = emit_with(&[("lib.hgl", lib), ("p.hgl", &p), ("q.hgl", &q)], &|_| true);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let output = &emitted.output;
    assert_eq!(output.applications.len(), 2);
    for app in &output.applications {
        let library: Vec<_> = app
            .units
            .iter()
            .map(|&i| &output.units[i])
            .filter(|unit| unit.module == "lib")
            .collect();
        assert_eq!(library.len(), 1);
        let file = output
            .files
            .iter()
            .find(|file| file.path == library[0].source)
            .unwrap();
        assert!(
            file.text
                .contains(&format!("::hgl::{}_hgl::m_::c_::", app.path)),
            "{}",
            file.text
        );
    }
}

/// UNIT-14, TST-1: a module following both applications keeps its
/// declaration order and its test links after the inventories are merged.
#[test]
fn output_is_in_module_order_across_views() {
    let lib = "module z\nexport operator o(x: i64) -> i64\nexport const base: i64 = o(3)\ntest last { assert true }\ntest first { assert true }\n";
    let app = |name: &str, by: i64| {
        format!(
            "application {name}\nuse z::{{o, base}}\nimpl const fn o(x: i64) -> i64 => x * {by}\ntest own {{ assert true }}\nfn g() -> i64 => base\neval g()\n"
        )
    };
    let (a, b) = (app("a", 1), app("b", 7));
    let emitted = emit_with(&[("z.hgl", lib), ("a.hgl", &a), ("b.hgl", &b)], &|_| true);
    let output = &emitted.output;
    let tests: Vec<_> = output
        .tests
        .iter()
        .map(hgl_hgraph::Test::identity)
        .collect();
    assert_eq!(tests, ["a::own", "b::own", "z::last", "z::first"]);
    assert!(
        output
            .units
            .is_sorted_by(|a, b| (&a.module, a.test_only) <= (&b.module, b.test_only))
    );
    assert!(output.executables.is_sorted_by(|a, b| a.module <= b.module));
    for test in &output.tests {
        let entry = &output.executables[test.executable.unwrap()];
        assert_eq!(entry.module, test.module);
        assert!(
            entry
                .units
                .iter()
                .any(|&index| output.units[index].module == test.module)
        );
    }
}
