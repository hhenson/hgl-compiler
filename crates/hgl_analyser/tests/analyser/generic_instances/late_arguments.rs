//! An argument whose type settles only in the instance of a generic graph
//! leaves the call read as the direct call with that type is (GEN-2, GEN-7,
//! EXPR-5, EXPR-9, #2641).

use super::pack_replay::both_codes;
use super::{NONE, body, instance_called_by, late};

const HELPERS: &str = "\
struct Box<V> {
    val: V
}
abstract struct Base { count: i64 }
struct Child : Base {}
struct Other : Base {}
const fn as_base() -> Base => Child(count: 2)
const fn id<V>(value: V) -> V => value
const fn mk<V>(val: V) -> Box<V> => Box(val: val)
const fn same<V>(a: V, b: V) -> bool => true
const fn three<V>(a: V, b: V, c: V) -> bool => true
";

/// Holds both readings of each call to the codes given.
fn check(declaration: &str, cases: &[(&str, &str, &[&str])]) {
    let declarations = format!("{HELPERS}{declaration}");
    for (chosen, call, codes) in cases {
        let [early, late] = both_codes(&declarations, chosen, call);
        assert_eq!(early, *codes, "{call} with {chosen}, directly");
        assert_eq!(late, *codes, "{call} with {chosen}, in a graph");
    }
}

const MISMATCH: &[&str] = &["type/type.mismatch"];

/// GEN-2, GEN-12, EXPR-5: a tuple beside an earlier argument that settles
/// late decides none of what that one does (#2095).
#[test]
fn a_literal_waits_for_an_earlier_argument() {
    for declaration in [
        "const fn f<U, ...Ps>(u: U, a: tuple<U?, ...Ps>) -> bool => true",
        "const fn f<U, V>(u: U, a: tuple<U?, V>) -> bool => true",
    ] {
        check(
            declaration,
            &[
                ("1.5", "f(chosen, (1, 1))", &[]),
                ("1", "f(chosen, (1, 1))", &[]),
                ("\"a\"", "f(chosen, (1, 1))", MISMATCH),
            ],
        );
    }
}

/// GEN-2, EXPR-8, EXPR-9: a list whose tuples differ by a `?` leaves the
/// parameter to the argument that has a type of its own (#2108).
#[test]
fn a_list_of_two_types_leaves_the_parameter_to_a_later_argument() {
    let list = "f([(if true { 1 }, 1), (1, 1)], chosen)";
    for declaration in [
        "const fn f<V>(a: list<V>, b: V) -> bool => true",
        "const fn f<V, W>(a: list<tuple<V, W>>, b: tuple<V, W>) -> bool => true",
        "const fn f<...Ps>(a: list<tuple<...Ps>>, b: tuple<...Ps>) -> bool => true",
    ] {
        check(
            declaration,
            &[("(1, 1)", list, &[]), ("(1.5, 1)", list, &[])],
        );
    }
}

/// GEN-2, GEN-12, EXPR-5, EXPR-9: the place that an earlier argument settles
/// reaches a later one, its aggregates and its generic calls (#2114).
#[test]
fn a_settled_place_reaches_a_later_argument() {
    check(
        "",
        &[
            ("1", "same((chosen, 1.5), (1, id(1)))", &[]),
            ("1", "same({1: chosen}, [1: chosen])", &[]),
            ("1", "same([(chosen, 1.5)], [(1, id(1))])", &[]),
            ("1.5", "same(chosen, id(1))", &[]),
            ("1.5", "same(chosen, if true { 1 } else { 2 })", &[]),
            ("1.5", "same([chosen], [1])", &[]),
            (
                "1.5",
                "same((chosen, 1), {\nlet one = 1\n(1, id(one))\n})",
                &[],
            ),
            ("Box(val: 1.5)", "same((chosen, 1), (Box(val: 1), 2))", &[]),
            // The earlier argument still decides, and nothing widens it.
            ("1.5", "same([1], [chosen])", MISMATCH),
            ("\"a\"", "same(chosen, id(1))", MISMATCH),
            // GEN-2: one given to a bare `V` that is a struct keeps its type.
            ("Box(val: 1.5)", "same(chosen, Box(val: 1))", MISMATCH),
            ("1.5", "same(mk(chosen), mk(1))", MISMATCH),
        ],
    );
}

/// GEN-2, EXPR-5: the settled pack reaches the argument of a generic call
/// through the result of that call (#2148).
#[test]
fn a_settled_pack_reaches_the_argument_of_a_generic_call() {
    check(
        "const fn f<...Ps>(a: tuple<...Ps>, b: Box<tuple<...Ps>>) -> bool => true",
        &[
            ("1", "f((1, [chosen]), mk((1, [])))", &[]),
            (
                "1",
                "f((1, [chosen]), mk((1, if true { if true { [1] } else { [2] } })))",
                &[],
            ),
            ("1", "f((1, [chosen]), mk((1, [\"a\"])))", MISMATCH),
        ],
    );
}

/// GEN-2, GEN-7: a later argument of an abstract parent widens what an
/// earlier one decided, where it settles late (#2457).
#[test]
fn an_argument_that_settles_late_widens_an_earlier_one() {
    check(
        "const fn optional<V>(a: V, b: V?) -> bool => true\n\
         const fn listed<V>(a: list<V>, b: V) -> bool => true",
        &[
            ("as_base()", "same(Child(count: 1), chosen)", &[]),
            ("as_base()", "same(chosen, Child(count: 1))", &[]),
            ("as_base()", "optional(Child(count: 1), chosen)", &[]),
            ("as_base()", "listed([Child(count: 1)], chosen)", &[]),
            (
                "as_base()",
                "three(Child(count: 1), chosen, Other(count: 3))",
                &[],
            ),
            (
                "Child(count: 2)",
                "three(Child(count: 1), chosen, as_base())",
                &[],
            ),
            (
                "Child(count: 2)",
                "three(Child(count: 1), chosen, Other(count: 3))",
                MISMATCH,
            ),
            ("Other(count: 2)", "same(Child(count: 1), chosen)", MISMATCH),
        ],
    );
}

/// GEN-2, GEN-7: the result has the type the parameter was widened to, or
/// the one decided where the late argument does not widen it (#2457).
#[test]
fn a_widened_parameter_gives_the_result_its_type() {
    for (chosen, result) in [("as_base()", "Base"), ("Child(count: 2)", "Child")] {
        let checked = late(&format!(
            "{HELPERS}\
             const fn first<U>(a: U, b: U) -> U => a\n\
             fn wide<T>(const input: T) -> i64 {{\n\
                 let chosen = if predicate(input) {{ {chosen} }}\n\
                 let kept = first(Child(count: 1), chosen)\n\
                 return kept.count\n\
             }}\n\
             fn widened() -> i64 => wide(1)\n"
        ));
        assert_eq!(checked.summary(), NONE, "{chosen}: {}", checked.report);
        let instance = instance_called_by(&checked, body(&checked, "widened"));
        assert_eq!(instance.locals[2].ty.to_string(), result, "{chosen}");
    }
}

/// EXPR-9, EXPR-5: a dictionary's entries share the type they have once a
/// late one settles, whichever is written first (#2128).
#[test]
fn a_dictionary_value_that_settles_late_widens_the_others() {
    for (chosen, dictionary, result) in [
        ("1.5", "{1: 1, 2: chosen}", "dict<i64, f64>"),
        ("1.5", "{1: chosen, 2: 1}", "dict<i64, f64>"),
        ("1", "{1: 1, 2: chosen}", "dict<i64, i64>"),
        ("1", "{1: chosen, 2: null}", "dict<i64, i64?>"),
        (
            "as_base()",
            "{1: chosen, 2: Child(count: 1)}",
            "dict<i64, Base>",
        ),
    ] {
        let checked = late(&format!(
            "{HELPERS}\
             fn wrapper<T>(const input: T) -> bool {{\n\
                 let chosen = if predicate(input) {{ {chosen} }}\n\
                 let kept = {dictionary}\n\
                 return true\n\
             }}\n\
             fn run_it() -> bool => wrapper(1)\n"
        ));
        assert_eq!(checked.summary(), NONE, "{dictionary}: {}", checked.report);
        let instance = instance_called_by(&checked, body(&checked, "run_it"));
        assert_eq!(instance.locals[2].ty.to_string(), result, "{dictionary}");
    }
}

/// EXPR-9, TYPE-1: a late entry does not join two types, nor make a key of
/// a type that is none (#2128).
#[test]
fn a_dictionary_that_settles_late_is_judged_as_a_direct_one() {
    let unstable: &[&str] = &["type/key.unstable"];
    check(
        "const fn takes<V>(a: V) -> bool => true",
        &[
            ("\"a\"", "takes({1: 1, 2: chosen})", MISMATCH),
            (
                "as_base()",
                "takes({1: Child(count: 1), 2: chosen})",
                MISMATCH,
            ),
            // A name that holds an `i64` is no literal, and is not widened.
            ("1", "takes({1: chosen, 2: 1.5})", MISMATCH),
            ("1.5", "takes({chosen: 1, 2: 1})", unstable),
            ("1.5", "takes({chosen: 1})", unstable),
        ],
    );
}
