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
