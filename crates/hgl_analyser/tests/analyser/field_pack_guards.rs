//! Analyser coverage for pack membership guards in struct field passes.

/// CTRL-16, GEN-7j: only the field passes selected by the concrete pack
/// keys and the current field name check the nested type-test branch.
#[test]
fn field_passes_select_negated_and_compound_pack_guards() {
    crate::common::as_annotated(
        "field_pack_guards.hgl",
        include_str!("fixtures/field_pack_guards.hgl"),
    );
}

/// CTRL-16, GEN-7j, GEN-17c: read direct arms after a concrete pack
/// selects them. A guard with a runtime operand still checks both arms.
#[test]
fn field_passes_defer_only_constant_pack_guards() {
    crate::common::as_annotated(
        "field_pack_guards.deferred.hgl",
        include_str!("fixtures/field_pack_guards.deferred.hgl"),
    );
}

/// CTRL-16 and EXPR-34: naming a value test inside deferred arms preserves
/// its narrowing even through a deep chain of pack guards.
#[test]
fn deeply_nested_pack_guards_keep_value_test_narrowing() {
    let depth = 24;
    let text = format!(
        r#"module field_pack_guards.nested
abstract struct Shape {{ name: str }}
struct Round : Shape {{ radius: f64 }}
struct Point {{ x: i64 }}
const POINT: Point = Point(x: 1)
const KEY: str = "a"
const fn nested_admission<...Ps>(shape: Shape, args: ...{{Ps}}) -> i64 {{
    for name in POINT {{
        {open}
        if shape is Round {{ let radius: f64 = shape.radius }}
        {close}
    }}
    return 0
}}
const PRESENT: i64 = nested_admission(Round(name: "r", radius: 1.0), a: 1)
const ABSENT: i64 = nested_admission(Round(name: "r", radius: 1.0), b: 1)
"#,
        open = "if !(KEY in arg_keys(Ps)) { ".repeat(depth),
        close = "}".repeat(depth),
    );
    crate::common::as_annotated("field_pack_guards.nested.hgl", &text);
}
