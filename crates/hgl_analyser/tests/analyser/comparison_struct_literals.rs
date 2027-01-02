//! Brace literals contextualized by the other operand of a symbol
//! (EXPR-9, EXPR-10, EXPR-19, TYPE-5, OPS-12).

use crate::common;

use common::module;

const NONE: [&str; 0] = [];

#[test]
fn comparison_defaults_supply_a_struct_schema_on_either_side() {
    let checked = module(
        r#"
struct Quote {
    bid: i64
    ask: i64 = 7
}
struct OrderedQuote { n: i64 }
impl const fn compare_(lhs: OrderedQuote, rhs: OrderedQuote) -> CmpResult =>
    compare_(lhs.n, rhs.n)
test struct_comparison_literals {
    let q: Quote = {bid: 8}
    assert q == ({bid: 8})
    assert ({bid: 8}) == q
    assert q != ({bid: 9})
    assert ({bid: 9}) != q
    let qs: list<Quote> = [{bid: 1}]
    assert qs == [{bid: 1}]
    let ordered: OrderedQuote = {n: 2}
    assert ordered == ({n: 2})
    assert ({n: 2}) != ordered
    assert ordered < ({n: 3})
}
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

#[test]
fn a_different_concrete_candidate_still_leaves_the_struct_literal_untyped() {
    let checked = module(
        r#"
struct Quote { bid: i64 }
struct DifferentQuote { bid: i64 }
impl const fn eq_(lhs: Quote, rhs: DifferentQuote) -> bool => true
test different_struct {
    let q: Quote = {bid: 8}
    assert q == ({bid: 8})
}
"#,
    );
    assert!(
        checked
            .findings
            .iter()
            .any(|finding| finding.code == "operator/operator.no_candidate"),
        "{}",
        checked.report
    );
}

#[test]
fn a_contextual_comparison_literal_still_checks_its_fields() {
    for (literal, expected) in [
        ("{bid: \"wrong\"}", "type/type.mismatch"),
        ("{other: 1}", "type/argument.missing"),
    ] {
        let checked = module(&format!(
            r#"struct Quote {{ bid: i64 }}
test invalid_fields {{
    let q: Quote = {{bid: 8}}
    assert q == ({literal})
}}
"#
        ));
        assert!(
            checked
                .findings
                .iter()
                .any(|finding| finding.code == expected),
            "{literal}: {}",
            checked.report
        );
    }
}

/// TYPE-14, EXPR-5, EXPR-8, OPS-2: a tuple written out beside a `T?` is read
/// as its `T`, on either side: a `null` and a nested tuple among its entries
/// are fitted, and a position of another type is rejected (#1742).
#[test]
fn a_tuple_literal_beside_a_nullable_tuple_is_read_as_its_payload() {
    let checked = module(
        r#"
struct Row { cells: tuple<tuple<str, i64>, i64> }
test fitted {
    let changed = delta<Row>(cells: (("a", 3), 4))
    assert changed.cells == (("a", 3), 4)
    assert (("a", 3), 4) != changed.cells
    assert changed.cells != (null, 4)
}
test collection_entry {
    let t: tuple<list<i64>, i64?>? = ([1], null)
    assert t == ([1], null)
}
test fixed_collection_entry {
    let t: tuple<list<i64, 1>, i64?>? = ([1], null)
    assert t == ([1], null)
}
test widened_collection_entry {
    let t: tuple<list<f64>, i64?>? = ([1], null)
    assert t == ([1], null)
    assert t != ([2.5], null)
}
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let checked = module(
        r#"
struct Row { cells: tuple<str, i64> }
test mismatch {
    let changed = delta<Row>(cells: ("a", 3))
    assert changed.cells == ("a", "b")
}
"#,
    );
    assert!(
        checked
            .findings
            .iter()
            .any(|finding| finding.code == "operator/operator.no_candidate"),
        "{}",
        checked.report
    );
}

/// TYPE-14, EXPR-8, EXPR-9, OPS-2: a literal that cannot take the shape of the
/// payload beside it is read as written, so its own rejection stands (#1742).
#[test]
fn a_literal_that_cannot_take_the_payloads_shape_keeps_its_rejection() {
    for (body, code) in [
        (
            "let changed = delta<Row>(cells: (\"a\", 3))\n    assert changed.cells == (null, 3, 4)",
            "type/null.context_type",
        ),
        (
            "let changed = delta<Row>(cells: (\"a\", 3))\n    assert changed.cells == ((null, 3, 4), 4)",
            "type/null.context_type",
        ),
        (
            "let t: tuple<dict<str, i64>, i64>? = ({\"a\": 1}, 4)\n    assert t == ([null], 4)",
            "type/sequence.context_type",
        ),
        (
            "let x: i64? = 3\n    assert x == []",
            "type/sequence.context_type",
        ),
    ] {
        let source =
            format!("struct Row {{ cells: tuple<str, i64> }}\ntest rejected {{\n    {body}\n}}\n");
        let checked = module(&source);
        assert!(
            checked.findings.iter().any(|finding| finding.code == code),
            "{body}\n{}",
            checked.report
        );
    }
}

/// EXPR-19, EXPR-9, GEN-3c: a candidate whose place stays generic takes a
/// brace operand of a symbol as it takes the named call's argument, on
/// either side, beside a candidate that takes an element (#3666). The
/// operators are ones core declares no set or dictionary candidate for.
#[test]
fn a_generic_place_takes_a_brace_operand_as_the_named_call_does() {
    let checked = module(
        r#"
impl const fn mul_<C, T>(lhs: C, rhs: set<T>) -> set<T> requires C == set<T> => rhs
impl const fn mul_<T>(lhs: set<T>, rhs: T) -> set<T> => lhs
impl const fn div_<C, T>(lhs: set<T>, rhs: C) -> C requires C == set<T> => rhs
impl const fn div_<T>(lhs: T, rhs: set<T>) -> set<T> => rhs
impl const fn mod_<C, K, V>(lhs: C, rhs: dict<K, V>) -> dict<K, V>
    requires C == dict<K, V> => rhs
impl const fn mod_<K, V>(lhs: dict<K, V>, rhs: K) -> dict<K, V> => lhs
const fn named(marks: set<i64>) -> set<i64> => mul_(marks, {,})
const fn brackets(marks: set<i64>) -> set<i64> => marks * []
const fn braces(marks: set<i64>) -> set<i64> => marks * {,}
const fn nested(groups: set<set<i64>>) -> set<set<i64>> => groups * {{1,},}
const fn nested_named(groups: set<set<i64>>) -> set<set<i64>> => mul_(groups, {{1,},})
const fn left_named(marks: set<i64>) -> set<i64> => div_({,}, marks)
const fn left(marks: set<i64>) -> set<i64> => ({,}) / marks
const fn keyed_named(rows: dict<i64, i64>) -> dict<i64, i64> => mod_(rows, {:})
const fn keyed(rows: dict<i64, i64>) -> dict<i64, i64> => rows % {:}
"#,
    );
    let brackets = "m.hgl:11:59 local:warning/sequence.braces_expected EXPR-9";
    assert_eq!(checked.summary(), [brackets], "{}", checked.report);
}

/// EXPR-19, EXPR-9: the module of #3666 as it was reported, beside the set
/// candidates of core, and with its second overload declared first.
#[test]
fn the_reported_overloads_take_a_brace_operand_in_either_order() {
    let general =
        "impl const fn add_<C, T>(lhs: C, rhs: set<T>) -> set<T> requires C == set<T> => rhs\n";
    let element = "impl const fn add_<T>(lhs: set<T>, rhs: T) -> set<T> => lhs\n";
    for operator in ["add_", "mul_"] {
        let symbol = if operator == "add_" { "+" } else { "*" };
        for overloads in [
            general.to_string(),
            format!("{general}{element}"),
            format!("{element}{general}"),
        ] {
            let checked = module(&format!(
                "{}const fn named(marks: set<i64>) -> set<i64> => {operator}(marks, {{,}})\n\
                 const fn brackets(marks: set<i64>) -> set<i64> => marks {symbol} []\n\
                 const fn braces(marks: set<i64>) -> set<i64> => marks {symbol} {{,}}\n\
                 const fn nested(groups: set<set<i64>>) -> set<set<i64>> => \
                 groups {symbol} {{{{1,}},}}\n\
                 const fn nested_named(groups: set<set<i64>>) -> set<set<i64>> => \
                 {operator}(groups, {{{{1,}},}})\n",
                overloads.replace("add_", operator)
            ));
            let line = 3 + overloads.lines().count();
            let brackets = format!("m.hgl:{line}:59 local:warning/sequence.braces_expected EXPR-9");
            assert_eq!(
                checked.summary(),
                [brackets],
                "{overloads}: {}",
                checked.report
            );
        }
    }
}

/// TYPE-5, EXPR-10: a generic place that does not take the literal leaves
/// the struct its schema, from the candidate that does.
#[test]
fn a_generic_place_that_does_not_fit_keeps_the_struct_schema() {
    let checked = module(
        r#"
struct Pair { p: i64 }
impl const fn mul_<C, T>(lhs: C, rhs: set<T>) -> C requires C == Pair => lhs
impl const fn mul_(lhs: Pair, rhs: Pair) -> Pair => rhs
const fn fields(a: Pair) -> Pair => a * ({p: 1})
const fn entries(a: Pair) -> Pair => a * {1,}
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// EXPR-19, GEN-5d, TYPE-5: the other operand determines the same
/// struct for a named operator call and a symbol (#2265).
#[test]
fn a_named_call_gives_a_struct_literal_its_candidates_type() {
    const DECLARATIONS: &str = r#"struct Pair { p: i64 }
struct Other { p: i64 }
impl const fn add_(lhs: Pair, rhs: Pair) -> Pair => lhs
operator joined<L, R>(lhs: L, rhs: R) -> bool
impl const fn joined(lhs: Pair, rhs: Pair) -> bool => true
operator split<L, R>(lhs: L, rhs: R) -> bool
impl const fn split(lhs: Pair, rhs: Pair) -> bool => true
impl const fn split(lhs: Pair, rhs: Other) -> bool => false
const fn free<L, R>(lhs: L, rhs: R) -> bool => true
operator alone<T>(row: T) -> bool
impl const fn alone(row: Pair) -> bool => true
"#;
    for call in [
        "a == ({p: 1})",
        "eq_(a, {p: 1})",
        "ne_(a, {p: 1})",
        "eq_({p: 1}, a)",
        "eq_(rows, [{p: 1}])",
        "eq_((a, 2), ({p: 1}, 2))",
        "add_(a, {p: 1}) == a",
        "joined(a, {p: 1})",
        "joined({p: 1}, a)",
        "joined(rhs: {p: 1}, lhs: a)",
    ] {
        let checked = module(&format!(
            "{DECLARATIONS}const fn uses(a: Pair, rows: list<Pair>) -> bool => {call}\n"
        ));
        assert_eq!(checked.summary(), NONE, "{call}: {}", checked.report);
    }
    // TYPE-5: field names alone never select a struct.
    for call in [
        "split(a, {p: 1})",
        "free(a, {p: 1})",
        "alone({p: 1})",
        "joined({p: 1}, {p: 1})",
    ] {
        let checked = module(&format!(
            "{DECLARATIONS}const fn uses(a: Pair) -> bool => {call}\n"
        ));
        assert!(
            checked
                .findings
                .iter()
                .any(|finding| finding.code == "name/name.unknown"),
            "{call}: {}",
            checked.report
        );
    }
}

/// GEN-5d, TYPE-5, EXPR-9: a dictionary or set with its own type can
/// identify the candidate that supplies a sibling's struct schema.
#[test]
fn a_braced_collection_can_type_a_sibling_field_literal() {
    let checked = module(
        r#"struct Pair { p: i64 }
operator joined<L, R>(lhs: L, rhs: R) -> bool
impl const fn joined(lhs: dict<str, i64>, rhs: Pair) -> bool => true
impl const fn joined(lhs: set<i64>, rhs: Pair) -> bool => true
const fn dictionary() -> bool => joined({"x": 1}, {p: 1})
const fn members() -> bool => joined(rhs: {p: 1}, lhs: {1, 2})
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// EXPR-19, TYPE-5, EXPR-9: a braced collection can supply the other
/// operand's schema without taking a struct candidate's field names.
#[test]
fn symbols_and_named_calls_agree_on_two_braced_operands() {
    let checked = module(
        r#"struct Pair { p: i64 }
impl const fn add_(lhs: Pair, rhs: dict<str, i64>) -> i64 => lhs.p
impl const fn add_(lhs: Pair, rhs: set<i64>) -> i64 => lhs.p
const fn dictionary() -> i64 => ({p: 1}) + ({"x": 1})
const fn named_dictionary() -> i64 => add_({p: 1}, {"x": 1})
const fn members() -> i64 => ({p: 1}) + ({1, 2})
const fn named_members() -> i64 => add_({p: 1}, {1, 2})
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);

    let checked = module(
        r#"struct Pair { p: i64 }
impl const fn add_(lhs: Pair, rhs: Pair) -> i64 => lhs.p + rhs.p
impl const fn add_<V>(lhs: Pair, rhs: dict<str, V>) -> i64 => lhs.p
const fn symbol(a: Pair) -> i64 => a + ({"p": "ok"})
const fn named(a: Pair) -> i64 => add_(a, {"p": "ok"})
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-5d, FN-12, TYPE-9, TYPE-11: a lifted comparison takes the schema
/// from the value held by the connection, on either side.
#[test]
fn lifted_operands_supply_their_held_struct_schema() {
    let checked = module(
        r#"struct Pair { p: i64 }
fn direct(a: atomic<Pair>) -> bool => a == ({p: 1})
fn reversed(a: atomic<Pair>) -> bool => ({p: 1}) == a
fn window(w: rolling_window<Pair, 3>) -> bool => eq_(w, [{p: 1}])
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// FN-3, FN-12, TYPE-5: the other operand's block keeps its locals while the
/// candidates of a brace literal are asked. Its atomic connection gives `T`
/// the payload that `requires` names, as the connection's own name does. A
/// local taken for a value would give the atomic, and the literal no struct
/// (#4083).
#[test]
fn a_brace_operand_beside_a_block_keeps_the_blocks_connection() {
    for operand in [
        "quote",
        "({\n        let alias = quote\n        alias\n    })",
    ] {
        for expression in [
            format!("({{n: 1}}) * {operand}"),
            format!("mul_({{n: 1}}, {operand})"),
        ] {
            let checked = module(&format!(
                r#"
struct Pair {{ p: i64 }}
struct Left {{ n: i64 }}
impl const fn mul_<T>(lhs: Left, rhs: T) -> i64 requires T == Pair => 1
fn wired(quote: atomic<Pair>) -> i64 {{
    return {expression}
}}
"#
            ));
            assert_eq!(checked.summary(), NONE, "{expression}: {}", checked.report);
        }
    }
}

/// EXPR-2, EXPR-3, EXPR-13: a keyed literal is read where it is written, so
/// an assignment in an argument after it does not reach it, and one in an
/// argument before it does. Each spelling takes the dictionary the generic
/// candidate asks for, not the struct of the other (#4083).
#[test]
fn a_keyed_literal_is_read_before_a_later_argument_assigns() {
    let checked = |count: &str, expression: &str| {
        module(&format!(
            r#"
struct Left {{ name: i64 }}
impl const fn mul_<K, V>(lhs: dict<K, V>, rhs: i64) -> str requires V == i64 => "dict"
impl const fn mul_(lhs: Left, rhs: i64) -> i64 => 1
const fn kind(name: str, size: i64) -> str {{
    var count: i64{count}
    let found = {expression}
    return found
}}
"#
        ))
    };
    let block = "{\n        count = 5\n        size\n    }";
    let before = [
        format!("({{name: count}}) * ({block})"),
        format!("mul_({{name: count}}, {block})"),
    ];
    for expression in &before {
        let assigned = checked(" = 1", expression);
        assert_eq!(
            assigned.summary(),
            NONE,
            "{expression}: {}",
            assigned.report
        );
        let unassigned = checked("", expression);
        let codes: Vec<_> = unassigned
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(codes, ["name/binding.unassigned"], "{}", unassigned.report);
    }
    let after = checked("", &format!("mul_(rhs: {block}, lhs: {{name: count}})"));
    assert_eq!(after.summary(), NONE, "{}", after.report);
}

/// EXPR-13, EXPR-3, TYPE-5: the right operand supplies its declared type
/// before the left block is read. Only the read after the block checks
/// whether the block assigned the local.
#[test]
fn a_left_field_literal_can_assign_the_right_operand() {
    let check = |assignment: &str| {
        module(&format!(
            r#"struct Pair {{ p: i64 }}
impl const fn add_(lhs: Pair, rhs: i64) -> i64 => lhs.p + rhs
const fn sum() -> i64 {{
    var n: i64
    return ({{
        {assignment}
        ({{p: 2}})
    }}) + n
}}
"#
        ))
    };
    let assigned = check("n = 1");
    assert_eq!(assigned.summary(), NONE, "{}", assigned.report);

    let unassigned = check("");
    let codes: Vec<_> = unassigned
        .findings
        .iter()
        .map(|finding| finding.code.as_str())
        .collect();
    assert_eq!(codes, ["name/binding.unassigned"], "{}", unassigned.report);
}

/// TYPE-5, EXPR-9, EXPR-10, EXPR-19: a parameter that cannot take
/// field entries contributes no competing schema, even after inference.
#[test]
fn incompatible_places_leave_the_struct_schema() {
    let checked = module(
        r#"
struct Pair { p: i64 }
struct Holder<T> { item: T }
impl const fn mul_(lhs: Pair, rhs: i64) -> Pair => lhs
impl const fn mul_(lhs: Pair, rhs: set<i64>) -> Pair => lhs
impl const fn mul_(lhs: Pair, rhs: Pair) -> Pair => rhs
impl const fn mul_(lhs: Pair, rhs: list<i64>) -> Pair => lhs
impl const fn div_<T>(lhs: Holder<T>, rhs: set<T>) -> Holder<T> => lhs
impl const fn div_<T>(lhs: Holder<T>, rhs: Pair) -> Holder<T> => lhs
const fn fields(a: Pair) -> Pair => a * ({p: 1})
const fn named(a: Pair) -> Pair => mul_(a, {p: 1})
const fn bound(h: Holder<i64>) -> Holder<i64> => h / ({p: 1})
const fn bound_named(h: Holder<i64>) -> Holder<i64> => div_(h, {p: 1})
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// EXPR-2, EXPR-3, EXPR-13, EXPR-19: a field initializer can assign
/// a local before the next argument reads it in either spelling.
#[test]
fn a_field_assignment_reaches_the_next_argument() {
    let checked = module(
        r#"
struct Left { field_only: i64 }
impl const fn mod_(lhs: Left, rhs: i64) -> i64 => lhs.field_only + rhs
const fn symbol() -> i64 {
    var x: i64
    return ({field_only: {
        x = 5
        1
    }}) % x
}
const fn named() -> i64 {
    var x: i64
    return mod_({field_only: {
        x = 5
        1
    }}, x)
}
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}
