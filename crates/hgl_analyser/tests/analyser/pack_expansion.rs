//! An expansion among type arguments: the bare pack it replaces, its
//! pattern, the pack it binds, a call's expansion and the keys a named
//! pack gives (GEN-10d, GEN-28 to GEN-32).

use crate::common;

const DECLARATIONS: &str = "struct Pair<A, B> {
    first: A
    second: B
}
struct Row<...Ts> {
    cells: tuple<...Ts>
}
const fn echo<...Ts>(value: tuple<...Ts>) -> tuple<...Ts> => value
const fn count<...Ts>(items: ...Ts) -> i64 => 0
const fn same<T>(a: T, b: T) -> T => a
const fn apply<T>(g: const fn(T) -> T, x: T) -> T => g(x)
";

/// The one finding of `source` after the declarations, as its code and
/// the text it points at.
fn only(source: &str) -> (String, String) {
    let checked = common::module(&format!("{DECLARATIONS}{source}"));
    assert_eq!(checked.findings.len(), 1, "{source}\n{}", checked.report);
    let finding = &checked.findings[0];
    (finding.code.clone(), finding.primary.clone())
}

fn accepts(source: &str) {
    let checked = common::module(&format!("{DECLARATIONS}{source}"));
    assert!(!checked.rejected, "{source}\n{}", checked.report);
}

#[test]
fn a_bare_pack_among_type_arguments_is_unexpanded() {
    // GEN-10d condition 5, GEN-28 (proposed): a tuple's type, a struct's
    // generic argument, a call's and a reference's, at the name.
    for source in [
        "const fn f<...Ts>(value: tuple<Ts>) -> bool => true",
        "const fn f<...Ts>(value: tuple<i64, Ts>) -> bool => true",
        "const fn f<...Ts{2}>(value: tuple<...Ts>) -> bool {\n    let pair: Pair<Ts>? = null\n    return true\n}",
        "const fn f<...Us>(xs: tuple<...Us>) -> tuple<...Us> => echo<Us>(xs)",
        "const fn f<...Us>(xs: tuple<...Us>) -> tuple<...Us> => apply(echo<Us>, xs)",
    ] {
        let (code, primary) = only(source);
        assert_eq!(code, "type/pack.unexpanded", "{source}");
        assert!(primary == "Ts" || primary == "Us", "{source}: {primary}");
    }
}

#[test]
fn a_bare_pack_where_one_type_stands_is_no_type() {
    // GEN-10d condition 5: `list<Ts>` and `value: Ts` stay
    // `type.not_a_type`; the expansion code is for type argument lists.
    for source in [
        "const fn f<...Ts>(value: list<Ts>) -> bool => true",
        "const fn f<...Ts>(value: Ts) -> bool => true",
    ] {
        assert_eq!(only(source).0, "type/type.not_a_type", "{source}");
    }
}

#[test]
fn a_second_pack_in_a_pattern_stands_as_outside_one() {
    // GEN-30 (proposed) condition 3: the pattern's pack is the first it
    // writes, whatever the declared order.
    for generics in ["...As, ...Bs", "...Bs, ...As"] {
        let source =
            format!("const fn f<{generics}>(value: tuple<...Pair<As, Bs>>) -> bool => true");
        assert_eq!(
            only(&source),
            ("type/pack.unexpanded".to_string(), "Bs".to_string()),
            "{source}"
        );
    }
}

#[test]
fn a_pattern_that_names_no_pack_is_undeclared() {
    // GEN-30 (proposed) conditions 2 and 4: at the expansion's `...`.
    for source in [
        "const fn f(value: tuple<...i64>) -> bool => true",
        "const fn f<...Ts>(value: tuple<...tuple<...Ts>>) -> bool => true",
        "const fn f<T>(value: tuple<...list<T>>) -> bool => true",
    ] {
        assert_eq!(
            only(source),
            ("type/pack.undeclared".to_string(), "...".to_string()),
            "{source}"
        );
    }
}

#[test]
fn a_pattern_is_written_once_for_each_type() {
    // GEN-30, GEN-31 (proposed): `tuple<...list<Ts>>` binds the pack from
    // the lists' element types and gives one list for each.
    accepts(
        "const fn columns<...Ts>(value: tuple<...list<Ts>>) -> tuple<...list<Ts>> => value
const fn pairs<...As>(value: tuple<...Pair<As, i64>>) -> tuple<...Pair<As, i64>> => value
test t {
    let both = columns(([1, 2], [\"a\"]))
    let typed: tuple<list<i64>, list<str>> = both
    let none: tuple<> = columns(())
    let paired = pairs((Pair<str, i64>(first: \"a\", second: 1),))
    let paired_typed: tuple<Pair<str, i64>> = paired
}",
    );
    let checked = common::module(&format!(
        "{DECLARATIONS}const fn columns<...Ts>(value: tuple<...list<Ts>>) -> bool => true
test t {{ assert columns(([1], 2)) }}"
    ));
    assert!(checked.rejected, "{}", checked.report);
}

#[test]
fn an_expansion_gives_a_struct_its_pack() {
    // GEN-10d condition 3, GEN-31: a struct's result and its matching.
    accepts(
        "const fn row<...Ts>(value: tuple<...Ts>) -> Row<...Ts> => Row<...Ts>(cells: value)
const fn unrow<...Ts>(value: Row<...Ts>) -> tuple<...Ts> => value.cells
test t {
    let made = row((1, \"a\"))
    let typed: Row<i64, str> = made
    let back: tuple<i64, str> = unrow(made)
}",
    );
}

#[test]
fn an_expansion_binds_what_the_fixed_arguments_leave() {
    // GEN-31 (proposed) condition 2: from the front and from the back.
    accepts(
        "const fn after<...Ts>(value: tuple<bool, ...Ts>) -> bool
    requires tuple<...Ts> == tuple<i64, str> => true
const fn around<...Ts>(value: tuple<bool, ...Ts, str>) -> bool
    requires tuple<...Ts> == tuple<i64, f64> => true
test t {
    assert after((true, 1, \"a\"))
    assert around((true, 1, 2.0, \"z\"))
}",
    );
    let checked = common::module(&format!(
        "{DECLARATIONS}const fn after<...Ts>(value: tuple<bool, ...Ts>) -> bool
    requires tuple<...Ts> == tuple<i64, str> => true
test t {{ assert after((true, 1)) }}"
    ));
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|f| f.code.as_str())
            .collect::<Vec<_>>(),
        ["constraint/requires.unmet"],
        "{}",
        checked.report
    );
}

#[test]
fn a_call_expansion_is_for_the_callee_pack_alone() {
    // GEN-29 (proposed) condition 1: at the expansion's `...`.
    assert_eq!(
        only("const fn f<...Us>(xs: tuple<...Us>) -> tuple<...Us> => same<...Us>(xs, xs)"),
        ("type/generic.argument_count".to_string(), "...".to_string())
    );
    accepts("const fn relay<...Us>(xs: tuple<...Us>) -> tuple<...Us> => echo<...Us>(xs)");
}

#[test]
fn arguments_written_out_for_a_callers_pack_hold_for_every_pack() {
    // GEN-29a (proposed) condition 3: one beyond the least the caller's
    // pack may hold rejects at that argument, fewer than the most at the
    // closing parenthesis.
    for (source, primary) in [
        (
            "const fn f<...Us>(xs: tuple<...Us>) -> i64 => count<...Us>(1)",
            "1",
        ),
        (
            "const fn f<...Us{2}>(xs: tuple<...Us>) -> i64 => count<...Us>(xs[0])",
            ")",
        ),
        (
            "const fn f<...Us{1:2}>(xs: tuple<...Us>) -> i64 => count<...Us>(xs[0])",
            ")",
        ),
    ] {
        assert_eq!(
            only(source),
            ("type/pack.cardinality".to_string(), primary.to_string()),
            "{source}"
        );
    }
    accepts("const fn f<...Us{2}>(xs: tuple<...Us>) -> i64 => count<...Us>(xs[0], xs[1])");
}

#[test]
fn a_named_pack_gives_keys_to_the_types_an_expansion_decided() {
    // GEN-32 (proposed) conditions 2 to 4: the tuple decides the types,
    // the named arguments their keys, and the two are held to each other.
    let declared = "const fn defaulted<...Ks>(defaults: tuple<...Ks>, kwargs: ...{Ks}) -> bool
    requires any k in arg_keys(Ks) { k == \"size\" } => true
";
    accepts(&format!(
        "{declared}test t {{ assert defaulted((0, \"\"), size: 2, side: \"bid\") }}"
    ));
    for (call, code) in [
        ("defaulted((0, \"\"), size: 2)", "type/pack.cardinality"),
        (
            "defaulted((0, \"\"), size: 2, side: 3)",
            "type/type.mismatch",
        ),
        (
            "defaulted((0, \"\"), length: 2, side: \"bid\")",
            "constraint/requires.unmet",
        ),
    ] {
        let checked = common::module(&format!(
            "{DECLARATIONS}{declared}test t {{ assert {call} }}"
        ));
        assert!(
            checked.findings.iter().any(|finding| finding.code == code),
            "{call}\n{}",
            checked.report
        );
    }
}
