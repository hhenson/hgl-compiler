//! Struct literals contextualized by comparison operands (EXPR-10, TYPE-5, OPS-12).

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
