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
            "let t: tuple<dict<str, i64>, i64>? = ([\"a\": 1], 4)\n    assert t == ([null], 4)",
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
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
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
