//! The note that names what was probably meant, on a report of an unknown
//! name (#5507).

use crate::common;

use common::{Checked, Finding, check};

/// The one report at the name `written`.
fn report_of<'c>(checked: &'c Checked, written: &str) -> &'c Finding {
    let mut at = (checked.findings.iter()).filter(|finding| finding.primary == written);
    match (at.next(), at.next()) {
        (Some(found), None) => found,
        _ => panic!("one report at `{written}`:\n{}", checked.report),
    }
}

/// Checks that the last note of the report at each name of module `m` is the
/// one given, and that the report with `None` has no note.
fn notes(source: &str, expected: &[(&str, Option<&str>)]) {
    let checked = check(&[("m.hgl", &format!("module m\n{source}"))]);
    for &(written, note) in expected {
        let found = report_of(&checked, written);
        let last = found.notes.last().map(String::as_str);
        assert_eq!(last, note, "{}", checked.report);
    }
}

/// The program of the issue.
#[test]
fn a_field_and_a_function() {
    let source = r#"module m

struct Quote {
    bid: f64
    quantity: i64
}

const fn worth(q: Quote) -> f64 => q.bdi

const fn total(a: i64, b: i64) -> i64 => totl(a, b)
"#;
    let checked = check(&[("m.hgl", source)]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:38 name/member.unknown EXPR-7",
            "m.hgl:10:42 name/name.unknown UNIT-10",
        ],
        "{}",
        checked.report
    );
    assert_eq!(checked.findings[0].notes, ["`Quote` has a field `bid`"]);
    assert_eq!(
        checked.findings[1].notes,
        ["`total` is declared in this module, at line 10"]
    );
}

/// UNIT-10: a parameter, a constant and a written type.
#[test]
fn names_in_scope() {
    notes(
        "const fn doubled(value: i64) -> i64 => vaule * 2\n\
         const depth: i64 = 3\n\
         const fn deep() -> i64 => dpeth\n\
         struct Quote { bid: f64 }\n\
         const fn kept(q: Qoute) -> i64 => 1\n\
         const fn half(x: f46) -> i64 => 1\n",
        &[
            ("vaule", Some("`value` is a parameter, at line 2")),
            (
                "dpeth",
                Some("`depth` is declared in this module, at line 3"),
            ),
            (
                "Qoute",
                Some("`Quote` is declared in this module, at line 5"),
            ),
            ("f46", Some("`f64` is a type of the language")),
        ],
    );
}

/// TYPE-5, EXPR-2, EXPR-10: a field at a construction, a named argument and
/// an option in braces.
#[test]
fn names_of_arguments() {
    notes(
        "struct Quote {\n\
         bid: f64\n\
         quantity: i64\n\
         }\n\
         const fn made() -> Quote => Quote(bdi: 1.0, quantity: 2)\n\
         const fn less(first: i64, second: i64) -> i64 => first - second\n\
         const fn called() -> i64 => less(first: 1, secnod: 2)\n\
         const fn scaled{factor: i64 = 2}(x: i64) -> i64 => x * factor\n\
         const fn configured() -> i64 => scaled{facotr: 3}(1)\n",
        &[
            ("bdi", Some("`Quote` has a field `bid`")),
            ("secnod", Some("`less` has a parameter `second`")),
            ("facotr", Some("`scaled` has an option `factor`")),
        ],
    );
}

/// A name that the call gives elsewhere cannot be given again.
#[test]
fn a_name_already_given_is_no_candidate() {
    notes(
        "const fn less(first: i64, second: i64 = 1) -> i64 => first - second\n\
         const fn called() -> i64 => less(first: 1, fisrt: 2)\n",
        &[("fisrt", None)],
    );
}

/// TYPE-7: a member of an enum, and the enum itself as the receiver.
#[test]
fn members_of_an_enum() {
    notes(
        "enum Side { buy, sell }\n\
         const fn named() -> Side => Side.sel\n\
         const fn of_enum() -> Side => Sdie.buy\n",
        &[
            ("sel", Some("`Side` has a member `sell`")),
            ("Sdie", Some("`Side` is declared in this module, at line 2")),
        ],
    );
}

/// UNIT-2: a name in a `use`, a module, an alias and a name after one. What
/// is private to another module is no candidate (UNIT-3).
#[test]
fn modules_and_their_exports() {
    let pricing = "module pricing\n\
                   export const fn shared() -> i64 => 1\n\
                   const fn hidden() -> i64 => 2\n";
    let source = "module m\n\
                  use pricing::{shraed}\n\
                  use pricing::{hiddne}\n\
                  use pricng::{other}\n\
                  use pricing as prices\n\
                  const fn aliased() -> i64 => prcies::shared()\n\
                  const fn qualified() -> i64 => prices::sharde()\n\
                  const fn secret() -> i64 => prices::hidedn()\n";
    let checked = check(&[("m.hgl", source), ("pricing.hgl", pricing)]);
    for (written, note) in [
        ("shraed", Some("module `pricing` declares `shared`")),
        ("hiddne", None),
        ("pricng", Some("a source file declares module `pricing`")),
        ("prcies", Some("`prices` is an alias of module `pricing`")),
        ("sharde", Some("module `pricing` declares `shared`")),
        ("hidedn", None),
    ] {
        let found = report_of(&checked, written);
        let last = found.notes.last().map(String::as_str);
        assert_eq!(last, note, "{}", checked.report);
    }
}

/// UNIT-10, TST-2: what is not in scope, or cannot stand there, is no
/// candidate: a parameter of another function, a test's helper, and a
/// function where a type is written.
#[test]
fn a_name_out_of_scope_is_no_candidate() {
    notes(
        "const fn first(quotation: i64) -> i64 => quotation\n\
         const fn second() -> i64 => quotatoin\n\
         test t {\n\
         const fn assistant() -> i64 => 1\n\
         assert assistant() == 1\n\
         }\n\
         const fn third() -> i64 => assistnat()\n\
         const fn surcharge(x: i64) -> i64 => x\n\
         const fn fourth(x: surchrage) -> i64 => 1\n",
        &[
            ("quotatoin", None),
            ("assistnat", None),
            ("surchrage", None),
        ],
    );
}

#[test]
fn two_names_as_near_give_no_note() {
    notes(
        "const quantity1: i64 = 1\n\
         const quantity2: i64 = 2\n\
         const fn read() -> i64 => quantity3\n\
         struct Level {\n\
         price1: i64\n\
         price2: i64\n\
         }\n\
         const fn field(level: Level) -> i64 => level.price3\n",
        &[("quantity3", None), ("price3", None)],
    );
}

/// EXPR-9: a label of a struct literal is looked up as a name too, and that
/// report is dropped. A dictionary's key is a name, and its report is kept.
#[test]
fn a_key_of_a_dictionary_is_a_name_in_scope() {
    notes(
        "const fn keyed(price: i64) -> dict<i64, i64> => {prcie: 1}\n",
        &[("prcie", Some("`price` is a parameter, at line 2"))],
    );
    let accepted = check(&[(
        "m.hgl",
        "module m\n\
         struct Quote { bid: f64 }\n\
         const fn made(bdi: f64) -> Quote => {bid: bdi}\n",
    )]);
    assert!(accepted.findings.is_empty(), "{}", accepted.report);
}

/// The searches of one analysis share an allowance, so that many unknown
/// names cost no more than it. Each is reported all the same.
#[test]
fn many_unknown_names_are_all_reported() {
    let count = 10_000;
    let mut source = String::from("module m\n");
    for index in 0..count {
        source += &format!("const fn name{index:05}() -> i64 => nmae{index:05}()\n");
    }
    let checked = check(&[("m.hgl", &source)]);
    assert_eq!(checked.findings.len(), count);
    assert_eq!(
        checked.findings[0].notes,
        ["`name00000` is declared in this module, at line 2"]
    );
    let noted = (checked.findings.iter()).filter(|finding| !finding.notes.is_empty());
    let noted = noted.count();
    assert!((1..1_000).contains(&noted), "{noted}");
}
