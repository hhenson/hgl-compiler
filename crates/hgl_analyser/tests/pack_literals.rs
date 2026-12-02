//! Literals a dependent argument pack captures take the type the
//! candidate's `requires` admits for them (EXPR-9, MAP-2, GEN-17).

mod common;

use common::check;

const CALLBACKS: &str = r#"module m
fn add_bonus(member: i64, catalog: dict<str, i64>) -> i64 => member + 1
fn add_two(member: i64, bonus: i64) -> i64 => member + bonus
"#;

fn accepts(body: &str) {
    let checked = check(&[("m.hgl", &format!("{CALLBACKS}{body}"))]);
    assert!(!checked.rejected, "{}", checked.report);
}

fn rejects(body: &str, code: &str) {
    let checked = check(&[("m.hgl", &format!("{CALLBACKS}{body}"))]);
    assert!(
        checked.findings.iter().any(|finding| finding.code == code),
        "{}",
        checked.report
    );
}

#[test]
fn an_inline_dictionary_is_given_whole_to_a_dictionary_parameter() {
    // MAP-2: an argument of its parameter's type is given whole. EXPR-9:
    // the place, `catalog: dict<str, i64>`, makes the pairs a dictionary,
    // as the typed binding does.
    accepts(
        r#"fn inline_catalog(items: dict<str, i64>) -> dict<str, i64> =>
    map(add_bonus, items, ["bonus": 5])
fn named_catalog(items: dict<str, i64>) -> dict<str, i64> =>
    map(add_bonus, items, catalog: ["bonus": 5])
fn typed_catalog(items: dict<str, i64>) -> dict<str, i64> {
    let catalog: dict<str, i64> = ["bonus": 5]
    return map(add_bonus, items, catalog)
}
fn unplaced(items: dict<str, i64>) -> dict<str, i64> {
    let out = map(add_bonus, items, ["bonus": 5])
    return out
}
"#,
    );
}

#[test]
fn an_inline_dictionary_is_whole_in_the_forms_by_position() {
    // MAP-1, MAP-2: the native unsized candidate and the HGL candidate
    // over lists of a fixed size take it whole as well.
    accepts(
        r#"fn growing(items: list<i64>) -> list<i64> =>
    map(add_bonus, items, ["bonus": 5])
fn fixed(items: list<i64, 2>) -> list<i64, 2> =>
    map(add_bonus, items, ["bonus": 5])
"#,
    );
}

#[test]
fn an_inline_dictionary_of_members_is_split() {
    // MAP-2: a `dict<K, P>` for a parameter of type `P` is split.
    accepts(
        r#"fn split(bonus: i64) -> dict<str, i64> =>
    map(add_two, ["a": 1, "b": 2], bonus)
"#,
    );
}

#[test]
fn a_literal_that_is_no_admitted_type_has_no_candidate() {
    // MAP-2, GEN-5: neither `dict<str, i64>` nor `dict<K, dict<str, i64>>`.
    rejects(
        r#"fn neither(items: dict<str, i64>) -> dict<str, i64> =>
    map(add_bonus, items, [1, 2])
"#,
        "operator/operator.no_candidate",
    );
    rejects(
        r#"fn wrong_value(items: dict<str, i64>) -> dict<str, i64> =>
    map(add_bonus, items, ["bonus": "five"])
"#,
        "operator/operator.no_candidate",
    );
    // MAP-1: a positional split and a keyed result.
    rejects(
        r#"fn mixed(items: list<i64>) -> dict<str, i64> =>
    map(add_bonus, items, ["bonus": 5])
"#,
        "operator/operator.no_candidate",
    );
}
