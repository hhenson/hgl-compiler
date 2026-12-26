//! An argument whose type settles only in the instance of a generic graph
//! leaves the call read as the direct call with that type is (GEN-2, GEN-7,
//! EXPR-5, EXPR-9, #2641).

use super::pack_replay::{call_codes, early_pack_call};
use super::{NONE, body, instance_called_by, late, late_pack_call, walk_statements};
use hgl_analyser::hir::Body;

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
        let early = call_codes(&early_pack_call(&declarations, chosen, call));
        assert_eq!(early, *codes, "{call} with {chosen}, directly");
        let checked = late_pack_call(&declarations, chosen, call);
        let late = call_codes(&checked);
        assert_eq!(late, *codes, "{call} with {chosen}, in a graph");
        if codes.is_empty() {
            let instance = instance_called_by(&checked, body(&checked, "run_it"));
            assert_settled(&instance, call);
        }
    }
}

/// GEN-7: the instance leaves no part of the call without its type.
fn assert_settled(instance: &Body, call: &str) {
    walk_statements(&instance.statements, &mut |value| {
        let ty = value.ty.to_string();
        assert!(!ty.contains('_'), "{call}: {ty} in {:?}", value.kind);
    });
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
            // GEN-7: parentheses change nothing.
            (
                "1",
                "f((1, [chosen]), (mk((1, if true { if true { [1] } else { [2] } }))))",
                &[],
            ),
            ("1", "f((1, [chosen]), mk((1, id([]))))", &[]),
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

const NULL_CONTEXT: &str = "type/null.context_type";
const SEQUENCE_CONTEXT: &str = "type/sequence.context_type";

/// GEN-8, EXPR-9, TYPE-14: a part that no other argument gives a type reports
/// what it lacks, though a part beside it settles late.
#[test]
fn a_part_that_nothing_gives_a_type_is_reported() {
    check(
        "const fn takes<U, W>(x: tuple<U, W>) -> bool => true\n\
         const fn boxed<U, W>(x: tuple<U, Box<W>>) -> bool => true\n\
         const fn both<U, W>(x: tuple<U, W>, y: tuple<U, W>) -> bool => true\n\
         const fn boxes<U, W>(x: tuple<U, Box<W>>, y: tuple<U, Box<W>>) -> bool => true\n\
         const fn beside<U, W>(x: tuple<U, W>, u: U) -> bool => true",
        &[
            ("1", "takes((chosen, null))", &[NULL_CONTEXT]),
            ("1", "takes((chosen, []))", &[SEQUENCE_CONTEXT]),
            ("1", "takes((chosen, id([])))", &[SEQUENCE_CONTEXT]),
            ("1", "boxed((chosen, mk((1, []))))", &[SEQUENCE_CONTEXT]),
            (
                "1",
                "boxed((chosen, Box(val: (1, []))))",
                &[SEQUENCE_CONTEXT],
            ),
            ("1", "beside((chosen, null), 2)", &[NULL_CONTEXT]),
            // Neither argument helps the other.
            (
                "1",
                "both((chosen, null), (chosen, null))",
                &[NULL_CONTEXT, NULL_CONTEXT],
            ),
            (
                "1",
                "boxes((chosen, mk((1, []))), (chosen, mk((1, []))))",
                &[SEQUENCE_CONTEXT, SEQUENCE_CONTEXT],
            ),
            // The other argument gives it.
            ("1", "both((chosen, []), (chosen, [1]))", &[]),
            (
                "1",
                "boxes((chosen, mk((1, []))), (chosen, mk((1, [2]))))",
                &[],
            ),
            ("1", "same((chosen, mk([])), (1, mk([2])))", &[]),
        ],
    );
}

/// GEN-8, ERR-9: a call inside another that waits reports each part once.
#[test]
fn a_nested_call_reports_a_part_without_a_type_once() {
    let part = "(chosen, mk((1, [])))";
    let inner = format!("(chosen, inner({part}, {part}))");
    let declarations = "\
        const fn inner<A, B>(p: tuple<A, Box<B>>, q: tuple<A, Box<B>>) -> Box<B> => p[1]\n\
        const fn outer<U, W>(x: tuple<U, Box<W>>, y: tuple<U, Box<W>>) -> bool => true";
    check(
        declarations,
        &[
            (
                "1",
                &format!("outer({inner}, {inner})"),
                &[SEQUENCE_CONTEXT; 4],
            ),
            (
                "1",
                &format!("outer({inner}, {part})"),
                &[SEQUENCE_CONTEXT; 3],
            ),
        ],
    );
}

/// EXPR-9, TYPE-14: a `null` beside a late value makes the type the values
/// share a `T?`, where the place is a dictionary known in part too.
#[test]
fn a_null_beside_a_late_dictionary_value_makes_it_nullable() {
    for (chosen, entries, result) in [
        ("1", "{1: 1, 2: chosen, 3: null}", "S<i64?>"),
        ("1", "{1: null, 2: chosen}", "S<i64?>"),
        ("1.5", "{1: 1, 2: chosen, 3: null}", "S<f64?>"),
        ("1.5", "{1: 1, 2: chosen}", "S<f64>"),
    ] {
        let payload = &result[2..result.len() - 1];
        let checked = late(&format!(
            "struct S<V> {{ d: dict<i64, V> }}\n\
             fn wrapper<T>(const input: T) -> dict<i64, {payload}> {{\n\
                 let chosen = if predicate(input) {{ {chosen} }}\n\
                 let kept = S(d: {entries})\n\
                 return kept.d\n\
             }}\n\
             fn run_it() -> dict<i64, {payload}> => wrapper(1)\n"
        ));
        assert_eq!(checked.summary(), NONE, "{entries}: {}", checked.report);
        let instance = instance_called_by(&checked, body(&checked, "run_it"));
        assert_eq!(instance.locals[2].ty.to_string(), result, "{entries}");
        assert_settled(&instance, entries);
    }
}

/// EXPR-9, TYPE-14: that holds where the dictionary's own place is still open,
/// in an entry of another collection or an argument of a generic call.
#[test]
fn a_null_beside_a_late_value_is_kept_in_an_open_place() {
    for (kept, other, payload, fits) in [
        ("{1: S(d: ENTRIES), 2: other}", "null", "S<i64?>", true),
        ("{1: S(d: ENTRIES), 2: other}", "1", "S<i64>", false),
        ("{1: S(d: ENTRIES)}", "1", "S<i64?>", true),
        ("{1: S(d: ENTRIES)}", "1", "S<i64>", false),
        ("{1: wrap(ENTRIES), 2: other}", "null", "S<i64?>", true),
        ("{1: wrap(ENTRIES), 2: other}", "1", "S<i64>", false),
        ("{1: id(S(d: ENTRIES))}", "1", "S<i64?>", true),
        ("{1: L(l: [1, chosen, null])}", "1", "L<i64?>", true),
        ("{1: L(l: [1, chosen, null])}", "1", "L<i64>", false),
    ] {
        let kept = kept.replace("ENTRIES", "{1: 1, 2: chosen, 3: null}");
        let checked = late(&format!(
            "struct S<V> {{ d: dict<i64, V> }}\n\
             struct L<V> {{ l: list<V> }}\n\
             const fn id<V>(value: V) -> V => value\n\
             const fn wrap<V>(d: dict<i64, V>) -> S<V> => S(d: d)\n\
             fn wrapper<T>(const input: T) -> dict<i64, {payload}> {{\n\
                 let chosen = if predicate(input) {{ 1 }}\n\
                 let other = S(d: {{1: 1, 2: {other}}})\n\
                 let kept = {kept}\n\
                 return kept\n\
             }}\n\
             fn run_it() -> dict<i64, {payload}> => wrapper(1)\n"
        ));
        if fits {
            assert_eq!(checked.summary(), NONE, "{kept}: {}", checked.report);
            let instance = instance_called_by(&checked, body(&checked, "run_it"));
            assert_settled(&instance, &kept);
        } else {
            let codes = checked.findings.iter().map(|finding| finding.code.as_str());
            assert!(codes.clone().next().is_some(), "{kept} as {payload}");
            assert!(
                codes.clone().all(|code| [code] == *MISMATCH),
                "{kept} as {payload}"
            );
        }
    }
}

/// ERR-9, TYPE-1, TYPE-14: a late key is reported once, with its settled type.
#[test]
fn a_late_dictionary_key_is_reported_once() {
    for (chosen, call, code) in [
        ("1.5", "keyed({chosen: 1})", "type/key.unstable"),
        ("1.5", "takes({chosen: 1})", "type/key.unstable"),
        (
            "1",
            "keyed({1: 1, chosen: 2, null: 3})",
            "type/nullable.key",
        ),
        (
            "1",
            "takes({1: 1, chosen: 2, null: 3})",
            "type/nullable.key",
        ),
    ] {
        let checked = late_pack_call(
            "const fn keyed<K>(d: dict<K, i64>) -> bool => true\n\
             const fn takes<V>(d: V) -> bool => true",
            chosen,
            call,
        );
        let codes: Vec<_> = (checked.findings.iter())
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(codes, [code], "{call}: {}", checked.report);
        assert!(!checked.report.contains("`_"), "{call}: {}", checked.report);
    }
}

/// GEN-2, EXPR-9: a list that decides last keeps no struct of its own, and is
/// read in the type the later argument gives (#2108).
#[test]
fn a_list_that_decides_last_takes_the_structs_of_its_place() {
    let list = "f([(if true { 1 }, Box(val: 1)), (1, Box(val: 1))], chosen)";
    for declaration in [
        "const fn f<V, W>(a: list<tuple<V, W>>, b: tuple<V, W>) -> bool => true",
        "const fn f<...Ps>(a: list<tuple<...Ps>>, b: tuple<...Ps>) -> bool => true",
    ] {
        check(declaration, &[("(1, Box(val: 1.5))", list, &[])]);
    }
    check(
        "const fn f<V, W>(b: tuple<V, W>, a: list<tuple<V, W>>) -> bool => true",
        &[(
            "(1, Box(val: 1.5))",
            "f(chosen, [(if true { 1 }, Box(val: 1)), (1, Box(val: 1))])",
            &[],
        )],
    );
}

/// GEN-2, EXPR-9: brackets with a late entry are the set or the dictionary
/// that their parameter writes, as they are directly (#2668).
#[test]
fn brackets_with_a_late_entry_are_the_collection_of_their_place() {
    check(
        "const fn unique<V>(a: set<V>) -> bool => true\n\
         const fn sets<V>(a: set<V>, b: set<V>) -> bool => true\n\
         const fn table<K, V>(a: dict<K, V>) -> bool => true\n\
         const fn tables<K, V>(a: dict<K, V>, b: dict<K, V>) -> bool => true\n\
         const fn nested<K, V>(a: list<dict<K, V>>) -> bool => true\n\
         const fn absent<V>(a: dict<i64, V>?) -> bool => true\n\
         struct Table<K, V> { d: dict<K, V> }\n\
         const fn given<V>(a: V) -> bool => true",
        &[
            ("1", "unique([1, chosen])", &[]),
            ("1.5", "unique([1, chosen])", &["type/key.unstable"]),
            ("1", "sets([chosen], [1, 2])", &[]),
            ("1", "sets([], [chosen])", &[]),
            ("1", "table([1: 1, chosen: 2])", &[]),
            ("1.5", "table([1: 1, 2: chosen])", &[]),
            ("1.5", "tables([2: chosen], [1: 1])", &[]),
            ("1", "tables([], [1: chosen])", &[]),
            ("1", "tables([1: 1, 2: chosen, 3: null], [1: null])", &[]),
            ("1", "nested([[1: chosen]])", &[]),
            ("1", "absent([1: chosen])", &[]),
            ("1.5", "given(Table(d: [1: 1, 2: chosen]))", &[]),
        ],
    );
}
