//! UNIT-14: what a program of several applications writes, in module order.

use super::emit_with;

/// UNIT-14, TST-1: a module following both applications keeps its
/// declaration order and its test links, and is written once.
#[test]
fn output_of_two_applications_is_in_module_order() {
    let lib = "module z\nexport operator o<T>(x: T) -> i64\nimpl const fn o<T>(x: T) -> i64 => 3\nexport const base: i64 = o(3)\ntest last { assert true }\ntest first { assert true }\n";
    let app = |name: &str| {
        format!(
            "application {name}\nuse z::{{base}}\ntest own {{ assert true }}\nfn g() -> i64 => base\neval g()\n"
        )
    };
    let (a, b) = (app("a"), app("b"));
    let emitted = emit_with(&[("z.hgl", lib), ("a.hgl", &a), ("b.hgl", &b)], &|_| true);
    let output = &emitted.output;
    let written = (output.units.iter()).filter(|unit| unit.module == "z" && !unit.test_only);
    assert_eq!(written.count(), 1);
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
