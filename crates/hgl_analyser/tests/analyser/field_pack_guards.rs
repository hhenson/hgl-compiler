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

/// CTRL-16, GEN-17, ERR-9: a selected pack lookup reports its own failure
/// before an operator can use the member's type.
#[test]
fn selected_field_pack_members_report_the_lookup_once() {
    let source = r#"module field_pack_guards.selected_member

struct Point { x: i64 }
const POINT: Point = Point(x: 1)
const FIRST: i64 = 0
const SECOND: i64 = 1

const fn ident<T>(value: T) -> T => value
const fn read_second<...Ps>(items: ...Ps) -> i64 {
    for name in POINT {
        if FIRST in arg_keys(Ps) { ARM }
    }
    return 0
}

const SKIPPED: i64 = read_second()
# expect-error(type, "pack.name")
const MISSING: i64 = read_second(7)
const PRESENT: i64 = read_second(7, 8)
"#;
    for arm in [
        "let n = 1 + ident<Ps[SECOND]>(7)",
        "let v = ident<Ps[SECOND]>(7)\n            let n = 1 + v",
    ] {
        crate::common::as_annotated(
            "field_pack_guards.selected_member.hgl",
            &source.replace("ARM", arm),
        );
    }
}

/// GEN-7b, GEN-17: a compound or a direct guard establishes the key. Arithmetic on
/// parameters of the reflected type still needs a stated type bound.
#[test]
fn field_pack_guards_check_reflected_operands() {
    for (bound, diagnostic) in [
        (
            "",
            "# expect-error(operator, \"operator.no_candidate\")\n            ",
        ),
        (" requires Ps[key] == i64", ""),
    ] {
        let text = format!(
            r#"module field_pack_guards.reflected
struct Point {{ x: i64 }}
const POINT: Point = Point(x: 1)
const key: str = "item"
const fn ident<T>(value: T) -> T => value

const fn total<...Ps>(f: const fn(...{{Ps}}) -> i64, a: Ps[key], b: Ps[key]) -> i64{bound} {{
    for name in POINT {{
        if GUARD {{
            {diagnostic}let n = ADDITION
        }}
    }}
    return 0
}}
"#,
        );
        for guard in ["(key in arg_keys(Ps)) == true", "key in arg_keys(Ps)"] {
            for addition in ["a + b", "ident<Ps[key]>(a) + b"] {
                crate::common::as_annotated(
                    "field_pack_guards.reflected.hgl",
                    &text.replace("GUARD", guard).replace("ADDITION", addition),
                );
            }
        }
    }
}

/// GEN-7b and GEN-17c: a Boolean comparison establishes the tested key.
/// The split lookup still needs a bound to prove the addition.
#[test]
fn boolean_field_pack_guards_check_operands_of_present_member_type() {
    for (bound, diagnostic) in [
        (
            "",
            "# expect-error(operator, \"operator.no_candidate\")\n            ",
        ),
        (" requires Ps[SECOND] == i64", ""),
    ] {
        let source = format!(
            r#"module field_pack_guards.boolean_member
struct Point {{ x: i64 }}
const POINT: Point = Point(x: 1)
const SECOND: i64 = 1
const YES: bool = true
const fn ident<T>(value: T) -> T => value

const fn read_second<...Ps>(items: ...Ps) -> i64{bound} {{
    for name in POINT {{
        if (SECOND in arg_keys(Ps)) == BOOL_SIDE {{
            let v = ident<Ps[SECOND]>(7)
            {diagnostic}let n = 1 + v
        }}
    }}
    return 0
}}
"#,
        );
        for boolean in ["YES", "true"] {
            crate::common::as_annotated(
                "field_pack_guards.boolean_member.hgl",
                &source.replace("BOOL_SIDE", boolean),
            );
        }
    }
}

/// GEN-17 and ERR-9: the minimum length of a named pack leaves its numeric
/// keys open. A selected missing lookup reports once at the call.
#[test]
fn named_pack_length_does_not_establish_a_numeric_key() {
    crate::common::as_annotated(
        "field_pack_guards.named_key.hgl",
        r#"module field_pack_guards.named_key
struct Point { x: i64 }
const POINT: Point = Point(x: 1)
const FIRST: i64 = 0
const KEY: str = "a"
const fn ident<T>(value: T) -> T => value

const fn read_second<...Ps{1:*}>(items: ...{Ps}) -> i64 {
    for name in POINT {
        if KEY in arg_keys(Ps) {
            let v = ident<Ps[FIRST]>(7)
            let n = 1 + v
        }
    }
    return 0
}

const SKIPPED: i64 = read_second(b: 7)
# expect-error(type, "pack.name")
const MISSING: i64 = read_second(a: 7)
"#,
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
