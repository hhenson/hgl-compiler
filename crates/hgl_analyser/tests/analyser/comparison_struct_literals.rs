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
