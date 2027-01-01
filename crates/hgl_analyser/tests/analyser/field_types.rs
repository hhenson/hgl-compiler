//! The analyser against GEN-10's `field_types(S)` view: a requirement of
//! every field's type, tested in a `requires` during candidate selection
//! and for a named operator requirement, through a recursive struct, and
//! as evidence for a loop over the struct's fields. Each test cites its
//! rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{check, module};

/// The specification's example module for the view (GEN-10, GEN-16).
const EXAMPLE: &str = concat!(
    "abstract struct Tagged {\n",
    "    tag: bytes\n",
    "}\n",
    "struct Row {\n",
    "    x: i64\n",
    "}\n",
    "struct Raw {\n",
    "    x: bytes\n",
    "}\n",
    "struct Empty {}\n",
    "struct Entry : Tagged {\n",
    "    count: i64\n",
    "}\n",
    "struct Box<T> {\n",
    "    value: T\n",
    "}\n",
    "operator leaf<T>(value: T) -> str\n",
    "impl const fn leaf(value: i64) -> str => \"an integer\"\n",
    "operator shown<T>(value: T) -> str\n",
    "impl const fn shown<S>(value: S) -> str\n",
    "    requires S in struct && each T in field_types(S) { leaf(T) -> str }\n",
    "    => \"a struct\"\n",
    "const fn has_text<T>(value: T) -> bool requires shown(T) -> str => true\n",
);

/// The example, then `text` from its line 25.
fn example(text: &str) -> Vec<String> {
    module(&format!("{EXAMPLE}{text}")).judged()
}

/// GEN-10, GEN-5, GEN-16: the view of `Row` is `i64`, which `leaf` takes,
/// and `Empty` has no field, over which an `each` holds. `Box<i64>` has
/// its argument in place (TYPE-4).
#[test]
fn a_struct_whose_every_field_meets_the_requirement_selects_the_candidate() {
    assert_eq!(
        example(concat!(
            "test fields {\n",
            "    assert shown(Row(x: 7)) == \"a struct\"\n",
            "    assert shown(Empty()) == \"a struct\"\n",
            "    assert has_text(Row(x: 7))\n",
            "    assert shown(Box<i64>(value: 1)) == \"a struct\"\n",
            "}\n",
        )),
        Vec::<String>::new()
    );
}

/// GEN-10, GEN-5, GEN-16: a field that does not meet the `each` leaves
/// the struct candidate out, each rejected at the call written:
/// `Raw`'s `bytes`, the inherited `bytes` of `Entry`, listed first, and
/// `Box<bytes>`'s argument.
#[test]
fn a_field_that_fails_the_requirement_removes_the_candidate() {
    assert_eq!(
        example(concat!(
            "const fn raw(value: Raw) -> str => shown(value)\n",
            "const fn raw_text(value: Raw) -> bool => has_text(value)\n",
            "const fn entry(value: Entry) -> str => shown(value)\n",
            "const fn boxed(value: Box<bytes>) -> str => shown(value)\n",
        )),
        [
            "m.hgl:25:36 operator/operator.no_candidate GEN-5",
            "m.hgl:26:42 constraint/requires.unmet GEN-3",
            "m.hgl:27:40 operator/operator.no_candidate GEN-5",
            "m.hgl:28:45 operator/operator.no_candidate GEN-5",
        ]
    );
}

/// GEN-10: over a type that is no struct neither quantifier holds, so a
/// negated `each` holds for an `i64`. Over a struct with no field an
/// `any` does not hold. The whole `requires` decides (GEN-15).
#[test]
fn a_type_that_is_no_struct_meets_neither_quantifier() {
    assert_eq!(
        example(concat!(
            "operator other<T>(value: T) -> str\n",
            "impl const fn other<S>(value: S) -> str\n",
            "    requires !(each T in field_types(S) { leaf(T) -> str }) => \"other\"\n",
            "operator some<T>(value: T) -> str\n",
            "impl const fn some<S>(value: S) -> str\n",
            "    requires any T in field_types(S) { leaf(T) -> str } => \"some\"\n",
            "const fn number(value: i64) -> str => other(value)\n",
            "const fn raw(value: Raw) -> str => other(value)\n",
            "const fn entry(value: Entry) -> str => some(value)\n",
            "const fn row(value: Row) -> str => other(value)\n",
            "const fn empty(value: Empty) -> str => some(value)\n",
            "const fn some_number(value: i64) -> str => some(value)\n",
        )),
        [
            "m.hgl:34:36 operator/operator.no_candidate GEN-5",
            "m.hgl:35:40 operator/operator.no_candidate GEN-5",
            "m.hgl:36:44 operator/operator.no_candidate GEN-5",
        ]
    );
}

/// GEN-10, GEN-3: the view is tested in the `requires` of a function and
/// of a struct as one term of it.
#[test]
fn a_function_and_a_struct_test_the_view() {
    assert_eq!(
        example(concat!(
            "const fn leaves<S>(value: S) -> bool\n",
            "    requires each T in field_types(S) { leaf(T) -> str } => true\n",
            "struct Holder<S> requires each T in field_types(S) { leaf(T) -> str } { value: S }\n",
            "const fn row(value: Row) -> bool => leaves(value)\n",
            "const fn raw(value: Raw) -> bool => leaves(value)\n",
            "const fn held(value: Holder<Row>) -> Row => value.value\n",
            "const fn unheld(value: Holder<Raw>) -> Raw => value.value\n",
        )),
        [
            "m.hgl:29:37 constraint/requires.unmet GEN-3",
            "m.hgl:31:24 constraint/requires.unmet GEN-3",
        ]
    );
}

/// GEN-10: the view is written after the `in` of an `each` or an `any`
/// in a `requires`, and nowhere else.
#[test]
fn the_view_is_no_name_elsewhere() {
    assert_eq!(
        example("const fn outside() -> i64 { let x = field_types(1) \n return 0 }\n"),
        ["m.hgl:25:37 name/name.unknown UNIT-10"]
    );
}

/// GEN-10: the view "is given one argument, positional and written as a
/// name: given none, several, a named argument, or one that is no name,
/// it rejects (`field_types.form`)". A name in parentheses is not
/// written as a name. The trailing comma is the argument list's, so
/// `field_types(S,)` stays accepted.
#[test]
fn a_labelled_or_parenthesized_argument_is_no_name() {
    let checked = module(concat!(
        "struct Row {\n",
        "    x: i64\n",
        "}\n",
        "operator leaf<T>(value: T) -> str\n",
        "impl const fn leaf(value: i64) -> str => \"an integer\"\n",
        "const fn named<S>(value: S) -> bool\n",
        "    requires each T in field_types(s: S) { leaf(T) -> str } => true\n",
        "const fn labelled<S>(value: S) -> bool\n",
        "    requires each T in field_types(zzz: Row) { leaf(T) -> str } => true\n",
        "const fn grouped<S>(value: S) -> bool\n",
        "    requires each T in field_types((S)) { leaf(T) -> str } => true\n",
        "const fn twice<S>(value: S) -> bool\n",
        "    requires each T in field_types(((S))) { leaf(T) -> str } => true\n",
        "const fn trailing<S>(value: S) -> bool\n",
        "    requires each T in field_types(S,) { leaf(T) -> str } => true\n",
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:8:24 type/field_types.form GEN-10",
            "m.hgl:10:24 type/field_types.form GEN-10",
            "m.hgl:12:24 type/field_types.form GEN-10",
            "m.hgl:14:24 type/field_types.form GEN-10",
        ]
    );
    assert_eq!(
        checked.findings[0].message,
        "`field_types` takes one type, written as its name: `field_types(S)`"
    );
}

/// A struct that holds itself through a nullable field (TYPE-6), and a
/// candidate for a nullable of a type the operator takes.
const RECURSIVE: &str = concat!(
    "struct Node {\n",
    "    value: i64\n",
    "    next: Node?\n",
    "}\n",
    "struct BadNode {\n",
    "    next: BadNode?\n",
    "    value: bytes\n",
    "}\n",
    "operator text<T>(value: T) -> str\n",
    "impl const fn text(value: i64) -> str => \"i64\"\n",
    "impl const fn text<T>(value: T?) -> str requires text(T) -> str => \"nullable\"\n",
    "impl const fn text<S>(value: S) -> str\n",
    "    requires S in struct && each T in field_types(S) { text(T) -> str }\n",
    "    => \"struct\"\n",
    "operator untext<T>(value: T) -> str\n",
    "impl const fn untext<S>(value: S) -> str\n",
    "    requires S in struct && !(each T in field_types(S) { text(T) -> str })\n",
    "    => \"not text\"\n",
);

/// GEN-10: testing `text(Node?)` comes through the view to the same
/// requirement of the same types with no negation on the way, so it
/// holds there and `Node` meets the `each`: the negated candidate is
/// none for it. `BadNode`'s `bytes` still fails the `each`, the field
/// that holds itself listed before it. Without the rule the recursion
/// ends at the depth bound, the `each` is not told, and `untext(node)`
/// is not rejected.
#[test]
fn a_requirement_met_again_through_the_view_holds_there() {
    let checked = module(&format!(
        "{RECURSIVE}{}",
        concat!(
            "const fn node(value: Node) -> str => untext(value)\n",
            "const fn bad(value: BadNode) -> str => untext(value)\n",
        )
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:20:38 operator/operator.no_candidate GEN-5, GEN-16"]
    );
}

/// GEN-16, GEN-24: a cycle through a `!` rejects at the call that began the
/// whole test (`requires.cycle`): `text(Node?)` under `untext`'s `!`
/// comes back to itself through `text`'s `each`, and the repeat stands
/// under the `!` of `!(!text(T) -> str)`, so whether `untext` takes a
/// `Node` turns on which is tested first.
#[test]
fn a_requirement_met_again_through_a_negation_rejects() {
    let checked = module(&format!(
        "{}{}",
        RECURSIVE.replace(
            "{ text(T) -> str }\n    => \"struct\"",
            "{ !(!text(T) -> str) }\n    => \"struct\""
        ),
        "const fn node(value: Node) -> str => untext(value)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:20:38 constraint/requires.cycle GEN-16"]
    );
}

/// GEN-10, GEN-7, CTRL-12: where the `each` is a positive conjunct, a
/// loop over a value of `S` is judged where it is declared with a field
/// of a type `leaf` takes. Each instance has the loop's passes for its
/// own fields. Under a disjunction the `each` makes nothing known:
/// `S == Raw` admits a `Raw` whatever its fields.
#[test]
fn a_positive_each_makes_its_operations_known_in_a_field_loop() {
    assert_eq!(
        example(concat!(
            "operator listed<T>(value: T) -> str\n",
            "impl const fn listed<S>(value: S) -> str\n",
            "    requires S in struct && each T in field_types(S) { leaf(T) -> str }\n",
            "{\n",
            "    var out = \"\"\n",
            "    for name, item in value { out = out + name + leaf(item) }\n",
            "    return out\n",
            "}\n",
            "operator either<T>(value: T) -> str\n",
            "impl const fn either<S>(value: S) -> str\n",
            "    requires S in struct && (S == Raw || each T in field_types(S) { leaf(T) -> str })\n",
            "{\n",
            "    var out = \"\"\n",
            "    for name, item in value { out = out + leaf(item) }\n",
            "    return out\n",
            "}\n",
            "const fn row(value: Row) -> str => listed(value)\n",
            "const fn boxed(value: Box<i64>) -> str => listed(value)\n",
            "const fn raw(value: Raw) -> str => listed(value)\n",
        )),
        [
            "m.hgl:38:43 operator/operator.no_candidate GEN-5",
            "m.hgl:43:36 operator/operator.no_candidate GEN-5",
        ]
    );
}

/// GEN-10: the view of a struct named where the declaration is written,
/// `field_types(Row)`, is read as the view of a `Row` given through `S`.
#[test]
fn the_view_of_a_struct_named_directly() {
    assert_eq!(
        example(concat!(
            "const fn guarded(value: i64) -> i64\n",
            "    requires each F in field_types(Row) { F == bytes } => value\n",
            "const fn allowed(value: i64) -> i64\n",
            "    requires each F in field_types(Row) { F == i64 } => value\n",
            "const fn call() -> i64 => guarded(1) + allowed(1)\n",
        )),
        ["m.hgl:29:27 constraint/requires.unmet GEN-3"]
    );
}

/// GEN-10, GEN-6: a candidate's option keeps the value the call gives
/// it, or its default, beside the view.
#[test]
fn an_option_beside_the_view_keeps_its_value() {
    assert_eq!(
        example(concat!(
            "operator pick<T, const mode: i64 = 1>(value: T) -> i64\n",
            "impl const fn pick<S, const mode: i64 = 1>(value: S) -> i64\n",
            "    requires mode == 1 && each F in field_types(S) { F == i64 } => 1\n",
            "const fn wrong() -> i64 => pick(Row(x: 1), mode: 2)\n",
            "const fn given() -> i64 => pick(Row(x: 1), mode: 1)\n",
            "const fn defaulted() -> i64 => pick(Row(x: 1))\n",
        )),
        ["m.hgl:28:28 operator/operator.no_candidate GEN-5"]
    );
}

/// GEN-10, TYPE-4: a field written with the struct's type pack has the
/// pack's arguments in place.
#[test]
fn a_field_of_a_struct_type_pack_has_the_pack_in_place() {
    assert_eq!(
        example(concat!(
            "struct Packed<...Ts> { data: tuple<...Ts> }\n",
            "const fn packed<S>(value: S) -> bool\n",
            "    requires each F in field_types(S) { F == tuple<i64, bool> } => true\n",
            "const fn pair(value: Packed<i64, bool>) -> bool => packed(value)\n",
            "const fn other(value: Packed<i64, str>) -> bool => packed(value)\n",
        )),
        ["m.hgl:29:52 constraint/requires.unmet GEN-3"]
    );
}

/// GEN-10, CTRL-12: an `each` over `field_types(S)` that must hold says
/// `S` is a struct, so a loop over a value of `S` takes its fields, beside
/// `S == Row` or alone.
#[test]
fn a_positive_each_over_the_view_makes_s_a_struct_for_a_loop() {
    assert_eq!(
        example(concat!(
            "const fn fixed<S>(value: S) -> str\n",
            "    requires S == Row && each F in field_types(S) { leaf(F) -> str }\n",
            "{\n",
            "    var out = \"\"\n",
            "    for name, item in value { out = out + leaf(item) }\n",
            "    return out\n",
            "}\n",
            "const fn alone<S>(value: S) -> str\n",
            "    requires each F in field_types(S) { leaf(F) -> str }\n",
            "{\n",
            "    var out = \"\"\n",
            "    for name, item in value { out = out + leaf(item) }\n",
            "    return out\n",
            "}\n",
            "const fn negated<S>(value: S) -> str\n",
            "    requires !(each F in field_types(S) { leaf(F) -> str })\n",
            "{\n",
            "    for name, item in value { }\n",
            "    return \"\"\n",
            "}\n",
            "const fn row(value: Row) -> str => fixed(value) + alone(value)\n",
        )),
        ["m.hgl:42:23 type/type.mismatch CTRL-12"]
    );
}

/// A generic function under `requires`, with `body` in its loop over the
/// fields of a value of `S`. `both` is an operator with
/// a candidate for an `i64` and for a `str`.
fn field_loop(requires: &str, body: &str) -> Vec<String> {
    module(&format!(
        concat!(
            "struct Quote {{ size: i64 }}\n",
            "operator both<T>(value: T) -> str\n",
            "impl const fn both(value: i64) -> str => \"i64\"\n",
            "impl const fn both(value: str) -> str => \"str\"\n",
            "const fn looped<S>(quote: S) -> i64\n",
            "    requires {requires}\n",
            "{{\n",
            "    var total = 0\n",
            "    for name, value in quote {{\n",
            "        {body}\n",
            "    }}\n",
            "    return total\n",
            "}}\n",
            "test fields {{ assert looped(Quote(size: 2)) >= 0 }}\n",
        ),
        requires = requires,
        body = body
    ))
    .summary()
}

/// GEN-10h, GEN-3b: a membership or an equality an `each` states of a
/// field's type authorizes on the field what every listed type has a
/// candidate for, as it does on a value of a plain `T`.
#[test]
fn an_each_that_lists_the_field_types_makes_their_operations_known() {
    let either = "each T in field_types(S) { T in {i64, f64} }";
    let only = "each T in field_types(S) { T == i64 }";
    for (requires, body) in [
        (either, "if value + value > value { total += 1 }"),
        (
            "S in struct && (each T in field_types(S) { T in {i64, f64} } || each U in field_types(S) { U in {f64, i64} })",
            "if value > 0 { total += 1 }",
        ),
        (
            "each T in field_types(S) { T in {i64, f64} || T in {i64, f64} }",
            "if value > 0 { total += 1 }",
        ),
        (
            "each T in field_types(S) { T in {i64, str} && T != str }",
            "if value > 0 { total += 1 }",
        ),
        (either, "if value > 0 { total += 1 }"),
        (only, "if value > 0 { total += 1 }"),
        (only, "total += value"),
        ("each T in field_types(S) { T in {i64} }", "total += value"),
        ("each T in field_types(S) { i64 == T }", "total += value"),
        (only, "let text = both(value)"),
        (
            "each T in field_types(S) { T in {i64, str} }",
            "let text = both(value)",
        ),
        (
            "S == Quote && each T in field_types(S) { T in {i64, str} && both(T) -> str }",
            "let text = both(value)",
        ),
        // Each of the two bounds holds of the field.
        (
            "each T in field_types(S) { T in {i64, f64} } && each U in field_types(S) { U in {i64, str} }",
            "total += value",
        ),
    ] {
        assert_eq!(
            field_loop(requires, body),
            Vec::<String>::new(),
            "{requires}: {body}"
        );
    }
}

/// GEN-10h, GEN-7b: a field membership supplies operations only in
/// positive position, whether negation surrounds the view or its body.
#[test]
fn field_membership_keeps_its_polarity_across_the_quantifier() {
    let body = "if value > 0 { total += 1 }";
    for requires in [
        "each T in field_types(S) { !!(T in {i64, f64}) }",
        "!!(each T in field_types(S) { T in {i64, f64} })",
        "each T in field_types(S) { !!(T in {i64, f64}) || T in {f64, i64} }",
        "!(S in abstract struct || !(each T in field_types(S) { T in {i64, f64} }))",
    ] {
        assert_eq!(
            field_loop(requires, body),
            Vec::<String>::new(),
            "{requires}"
        );
    }
    // Quote's i64 satisfies the exclusion, but other permitted types
    // need not support comparison with zero.
    for requires in [
        "each T in field_types(S) { !(T in {f64}) }",
        "S in struct && !(each T in field_types(S) { T in {f64} })",
    ] {
        let reports = field_loop(requires, body);
        assert!(
            matches!(reports.as_slice(), [error] if error.contains("operator.no_candidate")),
            "{requires}: {reports:?}"
        );
    }
}

/// A generic function under `outer`, whose loop over the fields of an `S`
/// gives each to `inner`, a generic function with the `requires` and the
/// result given. The declaration alone must settle the membership.
fn field_given(outer: &str, inner: (&str, &str)) -> Vec<String> {
    let (requires, result) = inner;
    module(&format!(
        concat!(
            "struct Point {{ x: i64 }}\n",
            "struct Quote {{\n    size: i64\n    price: f64\n}}\n",
            "struct Line {{\n    from: Point\n    to: Point\n}}\n",
            "operator leaf<T>(value: T) -> bool\n",
            "impl const fn leaf(value: i64) -> bool => true\n",
            "impl const fn leaf(value: f64) -> bool => true\n",
            "const fn inner<X>(v: X) -> bool requires {requires} => {result}\n",
            "const fn outer<S>(quote: S) -> bool requires {outer} {{\n",
            "    var all = true\n",
            "    for name, value in quote {{ all = inner(value) }}\n",
            "    return all\n",
            "}}\n",
        ),
        outer = outer,
        requires = requires,
        result = result
    ))
    .summary()
}

/// GEN-7c, GEN-10h: a call given the field value of a loop is judged where
/// it is declared, and holds where the callee's `requires` holds for all
/// the `each` admits.
#[test]
fn a_field_value_satisfies_a_callee_by_what_the_each_states() {
    let either = "each T in field_types(S) { T in {i64, f64} }";
    for (outer, inner) in [
        (either, ("X in {i64, f64}", "v > 0")),
        (either, ("X in {i64, f64, str}", "true")),
        (either, ("X != str", "true")),
        (
            "each T in field_types(S) { T != str }",
            ("X != str", "true"),
        ),
        (
            "each T in field_types(S) { T in {i64, str} && T != str }",
            ("X in {i64}", "true"),
        ),
        (
            "S in struct && (each T in field_types(S) { T != str } || each U in field_types(S) { str != U })",
            ("X != str", "true"),
        ),
        (either, ("lt_(X, X) -> bool", "v < v")),
        // GEN-7c.6: operator conjuncts wait for the concrete pass.
        ("S in struct", ("lt_(X, X) -> bool", "v < v")),
        (
            "each T in field_types(S) { T == i64 }",
            ("X == i64", "v == 1"),
        ),
        (
            "each T in field_types(S) { T in struct }",
            ("X in struct", "true"),
        ),
        (
            "each T in field_types(S) { T == Point }",
            ("X in struct", "true"),
        ),
        (
            "S in struct && each T in field_types(S) { T in struct || T in abstract struct }",
            ("X in struct || X in abstract struct", "true"),
        ),
    ] {
        assert_eq!(
            field_given(outer, inner),
            Vec::<String>::new(),
            "{outer}: {inner:?}"
        );
    }
}

/// GEN-7c.6, GEN-16i.1/3: only the helper calls leaf. The call is
/// admitted, and the caller's redundant operator requirement warns.
#[test]
fn a_helpers_operator_use_does_not_count_as_a_field_loop_use() {
    assert_eq!(
        field_given(
            "each T in field_types(S) { leaf(T) -> bool }",
            ("leaf(X) -> bool", "leaf(v)"),
        ),
        ["m.hgl:15:73 warning/requires.unused GEN-16i"]
    );
}

/// GEN-7c: where the `each` admits a type the callee does not, or makes
/// nothing known (GEN-10h, condition 2), the call rejects where it is
/// declared, once.
#[test]
fn a_field_value_a_callee_may_not_take_rejects_where_the_loop_is_declared() {
    let either = "each T in field_types(S) { T in {i64, f64} }";
    for (outer, requires) in [
        (either, "X in {str}"),
        (either, "X in {i64}"),
        (either, "X != i64"),
        ("each T in field_types(S) { T != str }", "X != i64"),
        (
            "each T in field_types(S) { T in {i64} || T != str }",
            "X in {i64}",
        ),
        (
            "each T in field_types(S) { T in {i64, str} && T != str }",
            "X in {str}",
        ),
        (either, "X in struct"),
        ("S in struct", "X in {i64, f64}"),
        ("S in struct", "X in struct"),
        ("each T in field_types(S) { T in struct }", "X in enum"),
        ("each T in field_types(S) { !T in struct }", "X in struct"),
        (
            "S in struct && (S == Quote || each T in field_types(S) { T in {i64, f64} })",
            "X in {i64, f64}",
        ),
    ] {
        let reports = field_given(outer, (requires, "true"));
        assert_eq!(reports.len(), 1, "{outer}: {requires}: {reports:?}");
        assert!(
            reports[0].contains("requires.unmet"),
            "{outer}: {requires}: {reports:?}"
        );
    }
}

/// GEN-7c: each of two field values is judged by what the `each` states,
/// for every combination, and one inside a type as the field value is.
#[test]
fn field_values_of_two_loops_are_judged_together() {
    let given = |requires: &str| {
        module(&format!(
            concat!(
                "const fn pair<X, Y>(v: list<X>, w: Y) -> bool requires {requires} => true\n",
                "const fn outer<S>(quote: S) -> bool\n",
                "    requires each T in field_types(S) {{ T in {{i64, f64}} }}\n",
                "{{\n",
                "    var all = true\n",
                "    for name, value in quote {{\n",
                "        for other, second in quote {{ all = pair([value], second) }}\n",
                "    }}\n",
                "    return all\n",
                "}}\n",
            ),
            requires = requires
        ))
        .summary()
    };
    assert_eq!(
        given("X in {i64, f64} && Y in {i64, f64}"),
        Vec::<String>::new()
    );
    for requires in [
        "X in {i64, f64} && Y in {i64}",
        "X in {i64} && Y in {i64, f64}",
        "X == Y",
    ] {
        let reports = given(requires);
        assert_eq!(reports.len(), 1, "{requires}: {reports:?}");
        assert!(
            reports[0].contains("requires.unmet"),
            "{requires}: {reports:?}"
        );
    }
}

/// GEN-7d, GEN-10h: equal types have one choice between them. Listing
/// the same alternatives independently does not guarantee a conversion.
#[test]
fn a_field_equal_to_a_parameter_converts_with_that_parameter() {
    for (names, field) in [("name", "getattr_(row, name)"), ("name, value", "value")] {
        for (bound, target, accepted) in [
            ("T == U", "U", true),
            ("U == T", "U", true),
            ("T in {i64, str}", "U", false),
            // GEN-7d.1: the field depends on U but has a distinct type.
            ("T == list<U>", "list<U>", true),
            ("list<U> == T", "list<U>", true),
            ("T in {list<U>}", "list<U>", true),
            ("T in {list<i64>, list<str>}", "list<U>", false),
            ("T == list<U>", "U", false),
        ] {
            for domain in ["U in {i64, str} && ", ""] {
                let reports = module(&format!(
                    "const fn outer<S, U>(row: S, other: U)
    requires {domain}each T in field_types(S) {{ {bound} }}
{{
    for {names} in row {{ let x: {target} = {field} }}
}}
"
                ))
                .summary();
                let case = format!("{names}, {domain}{bound}, {target}: {reports:?}");
                assert_eq!(reports.len(), usize::from(!accepted), "{case}");
                assert!(accepted || reports[0].contains("type.mismatch"), "{case}");
            }
        }
    }
}

/// GEN-19b, GEN-7: in a loop with one name `getattr_(quote, name)` is the
/// field a second name would bind, and is judged as that is.
#[test]
fn a_field_read_by_the_name_of_a_loop_has_the_type_a_second_name_has() {
    let summary = |requires: &str, names: &str, statement: &str| {
        module(&format!(
            concat!(
                "operator leaf<T>(value: T) -> str\n",
                "impl const fn leaf(value: i64) -> str => \"i64\"\n",
                "impl const fn leaf(value: str) -> str => \"str\"\n",
                "const fn inner<X>(v: X) -> bool requires X in {{i64, str}} => true\n",
                "const fn outer<S>(quote: S) requires {requires} {{\n",
                "    for {names} in quote {{ {statement} }}\n",
                "}}\n",
            ),
            requires = requires,
            names = names,
            statement = statement
        ))
        .summary()
    };
    let known = "each T in field_types(S) { leaf(T) -> str }";
    let listed = "each T in field_types(S) { T in {i64, str} }";
    let numbers = "each T in field_types(S) { T in {i64, f64} }";
    for (requires, statement, code) in [
        (known, "let text = leaf(FIELD)", None),
        (listed, "let text = leaf(FIELD)", None),
        (listed, "let held = inner(FIELD)", None),
        (numbers, "let more = FIELD > 0", None),
        // GEN-3e.3, GEN-7d, GEN-10h: the exact type of each selected field
        // proves the conversion for either spelling of the field.
        (
            "each T in field_types(S) { T in {i64, str} && T != str }",
            "let size: i64 = FIELD",
            None,
        ),
        (
            "each T in field_types(S) { T is i64 }",
            "let size: i64 = FIELD",
            None,
        ),
        (
            "each T in field_types(S) { T is str }",
            "let size: i64 = FIELD",
            Some("type.mismatch"),
        ),
        (
            "S in struct",
            "let text = leaf(FIELD)",
            Some("operator.no_candidate"),
        ),
        (
            numbers,
            "let text = leaf(FIELD)",
            Some("operator.no_candidate"),
        ),
        (
            "S in struct",
            "let more = FIELD + 1",
            Some("operator.no_candidate"),
        ),
        (
            "S in struct",
            "let flag: bool = FIELD",
            Some("type.mismatch"),
        ),
        (
            "S in struct",
            "let held = inner(FIELD)",
            Some("requires.unmet"),
        ),
        (numbers, "let held = inner(FIELD)", Some("requires.unmet")),
    ] {
        for (names, field) in [("name", "getattr_(quote, name)"), ("name, value", "value")] {
            let reports = summary(requires, names, &statement.replace("FIELD", field));
            let what = format!("{requires}: {names}: {statement}: {reports:?}");
            assert_eq!(reports.len(), usize::from(code.is_some()), "{what}");
            assert!(code.is_none_or(|code| reports[0].contains(code)), "{what}");
        }
    }
}

/// GEN-3b, condition 3: an operation one listed type has no candidate for
/// rejects where the loop is declared. GEN-10h, condition 2: an `each` that
/// need not hold makes nothing known, and GEN-10: one over another
/// parameter's fields speaks for no field of `S`.
#[test]
fn an_each_that_lists_the_field_types_makes_no_other_operation_known() {
    assert_eq!(
        field_loop(
            "each T in field_types(S) { T in {i64, f64} }",
            "let text = both(value)"
        ),
        ["m.hgl:11:20 operator/operator.no_candidate GEN-5"]
    );
    // Two fields need not be of one type.
    assert_eq!(
        field_loop(
            "each T in field_types(S) { T in {i64, f64} }",
            "for other, second in quote { let sum = value + second }"
        ),
        Vec::<String>::new()
    );
    assert_eq!(
        field_loop(
            "each T in field_types(S) { T in {i64, str} }",
            "for other, second in quote { let sum = value + second }"
        ),
        ["m.hgl:11:54 operator/operator.no_candidate OPS-1"]
    );
    assert_eq!(
        field_loop(
            "S in struct && (S == Quote || each T in field_types(S) { T in {i64, str} })",
            "let text = both(value)"
        ),
        ["m.hgl:11:20 operator/operator.no_candidate GEN-5"]
    );
}

/// GEN-10: an enum named where the declaration is written is no struct,
/// so neither quantifier over its view holds.
#[test]
fn the_view_of_an_enum_named_directly_holds_for_neither_quantifier() {
    assert_eq!(
        example(concat!(
            "enum Side { buy, sell }\n",
            "const fn every(value: i64) -> i64\n",
            "    requires each F in field_types(Side) { F == i64 } => 17\n",
            "const fn some(value: i64) -> i64\n",
            "    requires any F in field_types(Side) { F == i64 } => 41\n",
            "const fn not_every(value: i64) -> i64\n",
            "    requires !(each F in field_types(Side) { F == i64 }) => 5\n",
            "const fn call() -> i64 => every(1) + some(1) + not_every(1)\n",
        )),
        [
            "m.hgl:32:27 constraint/requires.unmet GEN-3",
            "m.hgl:32:38 constraint/requires.unmet GEN-3",
        ]
    );
}

/// GEN-10, GEN-17: a field written as a member of the struct's type pack,
/// `Ts[key]`, is the member at the key the struct's arguments give, as a
/// read of the field finds it.
#[test]
fn a_field_indexed_into_a_struct_type_pack_takes_its_member() {
    assert_eq!(
        example(concat!(
            "struct Pick<const key: i64, ...Ts> { value: Ts[key] }\n",
            "const fn picked<S>(value: S) -> bool\n",
            "    requires each F in field_types(S) { F == i64 } => true\n",
            "const fn first(value: Pick<0, i64, str>) -> bool => picked(value)\n",
            "const fn second(value: Pick<1, i64, str>) -> bool => picked(value)\n",
            "const fn read(value: Pick<0, i64, str>) -> i64 => value.value\n",
        )),
        ["m.hgl:29:54 constraint/requires.unmet GEN-3"]
    );
}

/// GEN-10, UNIT-2: a type named through a module alias, `s::Row`, is read
/// as the same type named through an import.
#[test]
fn the_view_of_a_type_named_through_an_alias() {
    let checked = check(&[
        (
            "sides.hgl",
            "module sides\nexport enum Side { buy, sell }\nexport struct Row { n: i64 }\n",
        ),
        (
            "m.hgl",
            concat!(
                "module m\n",
                "use sides as s\n",
                "use sides::{Row}\n",
                "const fn some_side(value: i64) -> i64\n",
                "    requires any F in field_types(s::Side) { F == str } => 1\n",
                "const fn every_text(value: i64) -> i64\n",
                "    requires each F in field_types(s::Row) { F == str } => 2\n",
                "const fn imported(value: i64) -> i64\n",
                "    requires each F in field_types(Row) { F == str } => 3\n",
                "const fn every_integer(value: i64) -> i64\n",
                "    requires each F in field_types(s::Row) { F == i64 } => 4\n",
                "const fn call() -> i64 => some_side(1) + every_text(1) + imported(1) + every_integer(1)\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:12:27 constraint/requires.unmet GEN-3",
            "m.hgl:12:42 constraint/requires.unmet GEN-3",
            "m.hgl:12:58 constraint/requires.unmet GEN-3",
        ]
    );
}

/// GEN-10: a struct whose only parameter is a pack that admits none is
/// named bare, with the empty pack.
#[test]
fn the_view_of_a_bare_struct_with_an_empty_pack() {
    assert_eq!(
        example(concat!(
            "struct Pack<...Ts> { value: bool }\n",
            "const fn text(value: i64) -> i64\n",
            "    requires each F in field_types(Pack) { F == str } => 37\n",
            "const fn flag(value: i64) -> i64\n",
            "    requires each F in field_types(Pack) { F == bool } => 38\n",
            "const fn call() -> i64 => text(1) + flag(1)\n",
        )),
        ["m.hgl:30:27 constraint/requires.unmet GEN-3"]
    );
}

/// GEN-10: the view takes one type, written as its name. Anything else
/// rejects where it is written.
#[test]
fn the_view_takes_one_type() {
    assert_eq!(
        example(concat!(
            "const fn none(value: i64) -> i64 requires each F in field_types() { F == str } => 1\n",
            "const fn two(value: i64) -> i64 requires each F in field_types(Row, Row) { F == str } => 1\n",
            "const fn number(value: i64) -> i64 requires each F in field_types(3) { F == str } => 1\n",
            "const fn local(value: i64) -> i64 requires each F in field_types(value) { F == str } => 1\n",
        )),
        [
            "m.hgl:25:53 type/field_types.form GEN-10",
            "m.hgl:26:52 type/field_types.form GEN-10",
            "m.hgl:27:55 type/field_types.form GEN-10",
            "m.hgl:28:66 type/type.not_a_type GEN-10",
        ]
    );
}

/// GEN-10, GEN-15: an `each` both alternatives of a disjunction state is
/// one the whole `requires` cannot hold without, so a field loop may use
/// it. One that only one alternative states says nothing in the body.
#[test]
fn an_each_both_alternatives_state_makes_its_operations_known() {
    assert_eq!(
        example(concat!(
            "const fn shared<S>(value: S) -> str\n",
            "    requires (each F in field_types(S) { leaf(F) -> str } && S == Row)\n",
            "        || (each F in field_types(S) { leaf(F) -> str } && S != Row)\n",
            "{\n",
            "    var out = \"\"\n",
            "    for name, item in value { out = out + leaf(item) }\n",
            "    return out\n",
            "}\n",
            "const fn one_side<S>(value: S) -> str\n",
            "    requires S in struct && ((each F in field_types(S) { leaf(F) -> str } && S == Row)\n",
            "        || S == Raw)\n",
            "{\n",
            "    var out = \"\"\n",
            "    for name, item in value { out = out + leaf(item) }\n",
            "    return out\n",
            "}\n",
            "const fn row(value: Row) -> str => shared(value)\n",
        )),
        ["m.hgl:38:43 operator/operator.no_candidate GEN-5"]
    );
}

/// Operators with candidates for `i64` alone, for the disjunction tests.
const MARKS: &str = concat!(
    "struct Label<const text: str> {}\n",
    "operator mark<T, U>(value: T, label: U) -> str\n",
    "impl const fn mark(value: i64, label: i64) -> str => \"marked\"\n",
    "impl const fn mark(value: i64, label: Label<\"a b\">) -> str => \"spaced\"\n",
);

/// GEN-10, GEN-15: alternatives share an operation when it resolves to
/// the same requirement of the field: the quantifier's name does not
/// matter, a conjunct one alternative adds is not shared, and a constant
/// in a type is compared by what it is.
#[test]
fn alternatives_share_resolved_operations() {
    assert_eq!(
        example(&format!(
            "{MARKS}{}",
            concat!(
                "const fn renamed<S>(value: S) -> str\n",
                "    requires each F in field_types(S) { leaf(F) -> str }\n",
                "        || each G in field_types(S) { leaf(G) -> str }\n",
                "{\n",
                "    var out = \"\"\n",
                "    for name, item in value { out = out + leaf(item) }\n",
                "    return out\n",
                "}\n",
                "const fn extra<S>(value: S) -> str\n",
                "    requires each F in field_types(S) { leaf(F) -> str && mark(F, i64) -> str }\n",
                "        || each F in field_types(S) { leaf(F) -> str }\n",
                "{\n",
                "    var out = \"\"\n",
                "    for name, item in value { out = out + leaf(item) + mark(item, 1) }\n",
                "    return out\n",
                "}\n",
                "const fn spaced<S>(value: S) -> str\n",
                "    requires each F in field_types(S) { mark(F, Label<\"a b\">) -> str }\n",
                "        || each F in field_types(S) { mark(F, Label<\"ab\">) -> str }\n",
                "{\n",
                "    var out = \"\"\n",
                "    for name, item in value { out = out + mark(item, Label<\"a b\">()) }\n",
                "    return out\n",
                "}\n",
                "const fn both<S>(value: S) -> str\n",
                "    requires each F in field_types(S) { mark(F, Label<\"a b\">) -> str }\n",
                "        || each G in field_types(S) { mark(G, Label<\"a b\">) -> str }\n",
                "{\n",
                "    var out = \"\"\n",
                "    for name, item in value { out = out + mark(item, Label<\"a b\">()) }\n",
                "    return out\n",
                "}\n",
            )
        )),
        [
            "m.hgl:42:56 operator/operator.no_candidate GEN-5",
            "m.hgl:50:43 operator/operator.no_candidate GEN-5",
        ]
    );
}

/// GEN-10, UNIT-2: an `each` over `field_types(s::Row)` speaks for no
/// generic parameter named `Row`; one over `field_types(S)` speaks for
/// a loop over a value of `S`.
#[test]
fn an_aliased_subject_speaks_for_no_parameter_of_its_name() {
    let checked = check(&[
        ("sides.hgl", "module sides\nexport struct Row { n: i64 }\n"),
        (
            "m.hgl",
            concat!(
                "module m\n",
                "use sides as s\n",
                "operator leaf<T>(value: T) -> str\n",
                "impl const fn leaf(value: i64) -> str => \"an integer\"\n",
                "const fn collide<Row, S>(value: Row, other: S) -> str\n",
                "    requires Row in struct && each F in field_types(s::Row) { leaf(F) -> str }\n",
                "        && each F in field_types(S) { leaf(F) -> str }\n",
                "{\n",
                "    var out = \"\"\n",
                "    for name, item in value { out = out + leaf(item) }\n",
                "    for name, item in other { out = out + leaf(item) }\n",
                "    return out\n",
                "}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:43 operator/operator.no_candidate GEN-5"]
    );
}

/// GEN-10, GEN-13: a generic value parameter or a type pack is no one
/// type, and the view of it rejects where it is written. A type
/// parameter is one.
#[test]
fn the_view_of_a_value_or_a_pack_parameter_rejects() {
    assert_eq!(
        example(concat!(
            "const fn value_n<const N: i64>() -> i64\n",
            "    requires each F in field_types(N) { F == i64 } => 1\n",
            "const fn pack_ts<...Ts>(items: ...Ts) -> i64\n",
            "    requires each F in field_types(Ts) { F == i64 } => 1\n",
            "const fn plain_t<T>(value: T) -> i64\n",
            "    requires each F in field_types(T) { F == i64 } => 1\n",
        )),
        [
            "m.hgl:26:36 type/type.not_a_type GEN-10",
            "m.hgl:28:36 type/type.not_a_type GEN-10",
        ]
    );
}

/// GEN-10, GEN-15: inside an `each` body too, a disjunction makes known
/// what both alternatives require alike, and not what one alone does.
#[test]
fn a_disjunction_inside_the_each_body_shares_its_operations() {
    assert_eq!(
        example(&format!(
            "{MARKS}{}",
            concat!(
                "const fn either<S>(value: S) -> str\n",
                "    requires each F in field_types(S) { leaf(F) -> str || leaf(F) -> str }\n",
                "{\n",
                "    var out = \"\"\n",
                "    for name, item in value { out = out + leaf(item) }\n",
                "    return out\n",
                "}\n",
                "const fn one_arm<S>(value: S) -> str\n",
                "    requires each F in field_types(S) { (leaf(F) -> str && mark(F, Label<\"a b\">) -> str) || leaf(F) -> str }\n",
                "{\n",
                "    var out = \"\"\n",
                "    for name, item in value { out = out + leaf(item) + mark(item, Label<\"a b\">()) }\n",
                "    return out\n",
                "}\n",
                "const fn both_arms<S>(value: S) -> str\n",
                "    requires each F in field_types(S) { (leaf(F) -> str && mark(F, Label<\"a b\">) -> str) || (mark(F, Label<\"a b\">) -> str && leaf(F) -> str) }\n",
                "{\n",
                "    var out = \"\"\n",
                "    for name, item in value { out = out + leaf(item) + mark(item, Label<\"a b\">()) }\n",
                "    return out\n",
                "}\n",
                "const fn row(value: Row) -> str => either(value) + both_arms(value)\n",
            )
        )),
        ["m.hgl:40:56 operator/operator.no_candidate GEN-5"]
    );
}

/// GEN-10, TYPE-3: a field of a struct that takes a type pack is read with
/// the pack's types in place, so `row.cells[2]` is the `i64` of the written
/// `Row<str, i64>`, and a use against another type is a mismatch (#1689).
#[test]
fn a_field_of_a_struct_with_a_pack_is_read_with_the_pack_in_place() {
    let source = |read: &str| {
        format!(
            "module m\n\
             struct Row<...Ts> {{ cells: tuple<str, ...Ts> }}\n\
             test concrete {{\n\
             \x20   let row = Row<str, i64>(cells: (\"minor;\", \"GBP\", 250))\n\
             \x20   {read}\n\
             }}\n"
        )
    };
    let accepted = check(&[("m.hgl", &source("let n: i64 = row.cells[2]"))]);
    assert!(!accepted.rejected, "{}", accepted.report);
    let rejected = check(&[("m.hgl", &source("let n: str = row.cells[2]"))]);
    assert!(
        rejected
            .findings
            .iter()
            .any(|finding| finding.code == "type/type.mismatch"),
        "{}",
        rejected.report
    );
}

/// GEN-10, TYPE-5, TYPE-16: a construction that writes a pack struct's
/// arguments fits each field against the pack's types, a field left out is
/// the nullable it is, and the delta's property has the pack in place
/// (#1689).
#[test]
fn a_pack_struct_construction_and_delta_have_the_pack_in_place() {
    let source = |body: &str| {
        format!(
            "module m\n\
             struct Row<...Ts> {{ cells: tuple<str, ...Ts> }}\n\
             struct OptionalRow<...Ts> {{ cells: tuple<...Ts>? }}\n\
             test concrete {{\n{body}\n}}\n"
        )
    };
    let wrong = check(&[(
        "m.hgl",
        &source("    let r = Row<str, i64>(cells: (\"a\", \"b\", \"wrong\"))"),
    )]);
    assert!(
        wrong
            .findings
            .iter()
            .any(|finding| finding.code == "type/type.mismatch"),
        "{}",
        wrong.report
    );
    let accepted = check(&[(
        "m.hgl",
        &source(concat!(
            "    let o = OptionalRow<i64>()\n",
            "    let n: tuple<i64>? = o.cells\n",
            "    let d = delta<Row<str, i64>>(cells: (\"a\", \"b\", 3))\n",
            "    let c: delta<tuple<str, str, i64>>? = d.cells\n",
            "    let e = delta<Row<str, i64>>()",
        )),
    )]);
    assert!(!accepted.rejected, "{}", accepted.report);
    let mismatch = check(&[(
        "m.hgl",
        &source(concat!(
            "    let d = delta<Row<str, i64>>(cells: (\"a\", \"b\", 3))\n",
            "    let c: delta<tuple<str, str, str>>? = d.cells",
        )),
    )]);
    assert!(
        mismatch
            .findings
            .iter()
            .any(|finding| finding.code == "type/type.mismatch"),
        "{}",
        mismatch.report
    );
}

/// GEN-10, EXPR-7: a pack the construction has not settled (arguments left
/// out, `Row(cells: ...)`) has no known arity, so a later position of its
/// field is not a `tuple.index` finding (#1689).
#[test]
fn an_unsettled_pack_keeps_its_arity_unknown() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Row<...Ts> { cells: tuple<str, ...Ts> }\n",
            "test inferred {\n",
            "    assert Row(cells: (\"minor;\", \"GBP\", 250)).cells[2] == 250\n",
            "    let row = Row(cells: (\"minor;\", \"GBP\", 250))\n",
            "    assert row.cells[1] == \"GBP\"\n",
            "}\n",
        ),
    )]);
    assert!(!checked.rejected, "{}", checked.report);
}

/// GEN-10: each occurrence of `...Ts` in a field expands the whole
/// sequence, so the type-size bound charges the sequence's combined weight:
/// 50 occurrences over 100 types are built (and a mismatch is found), 101
/// are over the bound and stay unknown (#1689).
#[test]
fn a_pack_expansion_is_charged_its_combined_weight() {
    let source = |occurrences: usize| {
        let cells = vec!["...Ts"; occurrences].join(", ");
        let types = vec!["i64"; 100].join(", ");
        format!(
            "module m\n\
             struct Row<...Ts> {{ cells: tuple<{cells}> }}\n\
             const fn first(row: Row<{types}>) -> str => row.cells[0]\n"
        )
    };
    let built = check(&[("m.hgl", &source(50))]);
    assert!(
        built
            .findings
            .iter()
            .any(|finding| finding.code == "type/type.mismatch"),
        "{}",
        built.report
    );
    let over = check(&[("m.hgl", &source(101))]);
    assert!(
        over.findings
            .iter()
            .all(|finding| finding.code != "type/type.mismatch"),
        "{}",
        over.report
    );
}

/// GEN-13 and GEN-17: a bound key that selects one member charges a
/// single element, even when the whole pack would exceed the field's bound.
#[test]
fn a_known_pack_key_charges_a_single_member() {
    let wide = format!("tuple<{}>", vec!["i64"; 250].join(", "));
    let rest = vec![wide.as_str(); 24].join(", ");
    let source = format!(
        "module m\n\
         struct Pick<const k: i64, ...Ts> {{ value: list<Ts[k]> }}\n\
         const fn wrong(p: Pick<0, i64, {rest}>) -> str => p.value\n"
    );
    let checked = check(&[("m.hgl", &source)]);
    assert!(
        checked
            .judging()
            .any(|finding| finding.code == "type/type.mismatch"),
        "{}",
        checked.report
    );
}

/// GEN-13, EXPR-5: the type-size bound charges only the arguments a field
/// can take. `cells` names no parameter, so a heavy list argument for `Ns`,
/// or a heavy type in a pack it never names, leaves its type known and the
/// mismatch found (#1861). `a_pack_expansion_is_charged_its_combined_weight`
/// keeps the bound where the field does expand the pack.
#[test]
fn a_field_is_not_charged_an_argument_it_does_not_name() {
    let cells = vec!["i64"; 100].join(", ");
    let zeros = vec!["0"; 100].join(", ");
    for (parameters, argument) in [
        ("const Ns: list<i64>", format!("[{zeros}]")),
        ("...Ts", format!("Key<[{zeros}]>")),
    ] {
        let checked = check(&[(
            "m.hgl",
            &format!(
                "module m\n\
                 struct Key<const Ns: list<i64>> {{ id: i64 }}\n\
                 struct Row<{parameters}> {{ cells: tuple<{cells}> }}\n\
                 const fn first(row: Row<{argument}>) -> str => row.cells[0]\n"
            ),
        )]);
        assert!(
            checked
                .findings
                .iter()
                .any(|finding| finding.code == "type/type.mismatch"),
            "{parameters}: {}",
            checked.report
        );
    }
}

/// GEN-10, EXPR-5: where a construction leaves the pack unsettled, the
/// fields that do not name it keep their types, so a use against another
/// type is still a mismatch (#1689).
#[test]
fn an_unsettled_pack_keeps_the_other_fields_known() {
    let source = |read: &str| {
        format!(
            "module m\n\
             struct Row<...Ts> {{\n    id: i64\n    cells: tuple<...Ts>\n}}\n\
             test inferred {{\n\
             \x20   let row = Row(id: 1, cells: (\"GBP\", 250))\n\
             \x20   {read}\n\
             }}\n"
        )
    };
    let accepted = check(&[("m.hgl", &source("let n: i64 = row.id"))]);
    assert!(!accepted.rejected, "{}", accepted.report);
    let rejected = check(&[("m.hgl", &source("let bad: str = row.id"))]);
    assert!(
        rejected
            .findings
            .iter()
            .any(|finding| finding.code == "type/type.mismatch"),
        "{}",
        rejected.report
    );
}

/// EXPR-17, EXPR-9: a pass per field, one element type, and the
/// surrounding list type supplies the element for an empty layout.
#[test]
fn field_comprehensions_check_the_entries_of_each_pass() {
    let checked = module(
        "struct Empty {}\n\
         const fn empty(q: Empty) -> list<str> => [for name in q: name]\n\
         const fn names<S>(q: S) -> list<str> requires S in struct => [for name in q: name]\n\
         const fn take(const labels: list<str>) -> str => labels[0]\n\
         struct Quote { bid: i64 }\n\
         fn first(const q: Quote) -> str => take([for name in q: name])\n",
    );
    assert!(checked.summary().is_empty(), "{}", checked.report);
    for (fields, code) in [
        ("", "sequence.context_type"),
        ("bid: i64\n    label: str", "type.mismatch"),
    ] {
        let checked = module(&format!(
            "struct Row {{\n    {fields}\n}}\n\
             const fn entries(row: Row) {{ let xs = [for name, value in row: value] }}\n"
        ));
        let errors = checked.summary();
        assert!(
            matches!(errors.as_slice(), [error] if error.contains(code)),
            "{}",
            checked.report
        );
    }
}

/// CTRL-15, GEN-7: a generic graph statement waits for its layout.
#[test]
fn graph_field_statement_accepts_a_struct_requirement() {
    let checked = module(
        "export fn touch<S>(q: S) -> S requires S in struct {\n    for name in q {}\n    return q\n}\n",
    );
    assert!(checked.judged().is_empty(), "{}", checked.report);
}

/// GEN-7, GEN-19b, EXPR-7: both spellings project the symbolic field
/// from the atomic receiver before checking the declaration.
#[test]
fn atomic_field_reads_check_the_projected_type() {
    for (names, read) in [("name", "getattr_(row, name)"), ("name, value", "value")] {
        let lists = "each F in field_types(S) { F is list<i64> }";
        for (bounds, expected, accepts) in [
            ("S in struct", "bool", false),
            (lists, "atomic<list<i64>>", true),
            (lists, "list<i64>", false),
        ] {
            let checked = module(&format!(
                "fn inspect<S>(row: atomic<S>) -> i64 requires {bounds} {{
    for {names} in row {{ let projected: {expected} = {read} }}
    return 0
}}
"
            ));
            let reports = checked.summary();
            assert_eq!(reports.len(), usize::from(!accepts), "{}", checked.report);
            assert!(
                accepts || reports[0].contains("type.mismatch"),
                "{}",
                checked.report
            );
        }
    }
}

/// EXPR-17, TYPE-10, GEN-7: even before counting fields, the result is fixed.
#[test]
fn graph_field_list_requires_a_sized_result() {
    let declaration =
        "export fn names<S>(q: S) -> list<str> requires S in struct => [for name in q: name]\n";
    let mismatch = "m.hgl:2:63 type/type.mismatch EXPR-5";
    assert_eq!(module(declaration).judged(), [mismatch]);

    // GEN-7 I6: the concrete pass still checks the instance at the call.
    let called = module(&format!(
        "{declaration}struct Quote {{ bid: i64 }}\nfn use_names(q: Quote) -> list<str> => names(q)\n"
    ));
    assert_eq!(
        called.judged(),
        [mismatch, "m.hgl:4:40 type/type.mismatch EXPR-5"]
    );
}

/// EXPR-9, EXPR-17: any supplies no element type for zero passes.
#[test]
fn empty_field_list_needs_an_element_type() {
    for entry in ["[]", "[for name in q: name]"] {
        let checked = module(&format!(
            "struct Empty {{}}\nconst fn empty(q: Empty) -> any => {entry}\n"
        ));
        assert!(
            matches!(checked.summary().as_slice(), [error] if error.contains("sequence.context_type")),
            "{}",
            checked.report
        );
    }
}

/// GEN-7c, GEN-10h: the inner each ranges over the current field's type.
#[test]
fn nested_field_test_proves_a_helper_requirement() {
    let source = "const fn inspect<U>(x: U) -> bool requires each V in field_types(U) { V != str } => true\n\
         const fn walk<S>(q: S) requires S in struct && each T in field_types(S) { each F in field_types(T) { F != str } } {\n\
         \x20   for name, value in q { let inspected = inspect(value) }\n}\n";
    let checked = module(source);
    assert!(checked.summary().is_empty(), "{}", checked.report);
    let different = module(&source.replace("F != str", "F != bool"));
    assert!(
        matches!(different.summary().as_slice(), [error] if error.contains("requires.unmet")),
        "{}",
        different.report
    );
}

/// GEN-7 I6, EXPR-17: an ordinary iterable gives an ordinary list.
/// The connected form checks the actual field count in the instance.
#[test]
fn graph_field_count_is_decided_by_the_layout() {
    let source = "struct Quote { bid: i64 }\n\
        fn ordinary<S>(const q: S) -> list<str> requires S in struct => [for name in q: name]\n\
        fn names<S>(q: S) -> list<str, 1> requires S in struct => [for name in q: name]\n\
        fn labels(q: Quote) -> list<str, 1> => names(q)\n";
    let checked = module(source);
    assert!(checked.summary().is_empty(), "{}", checked.report);
    let wrong = module(&source.replace("bid: i64", "bid: i64\n    ask: i64"));
    assert!(
        matches!(wrong.summary().as_slice(), [error] if error.contains("type.mismatch")),
        "{}",
        wrong.report
    );
}
