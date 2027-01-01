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
        assert_eq!(
            late, *codes,
            "{call} with {chosen}, in a graph\n{}",
            checked.report
        );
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
const NO_CANDIDATE: &[&str] = &["operator/operator.no_candidate"];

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
            ("1", "same({1: chosen}, {1: chosen})", &[]),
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
            // GEN-2b, GEN-2e: so does one given to a bare `V` that it decided
            // as a struct (#2277).
            ("Box(val: 1.5)", "same(chosen, Box(val: 1))", &[]),
            ("1.5", "same(mk(chosen), mk(1))", &[]),
            ("1.5", "same(mk(1), mk(chosen))", MISMATCH),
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
            // EXPR-9: select the whole ordinary list so its type is
            // unsized and the later empty list can take its element type.
            ("[1]", "f((1, chosen), mk((1, [])))", &[]),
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
            ("[1]", "f((1, chosen), mk((1, id([]))))", &[]),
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
            // EXPR-9, TYPE-10: the field supplies the literal's list
            // shape even when the connected entry settled first.
            if payload == "L<i64?>" {
                let mut lists = Vec::new();
                walk_statements(&instance.statements, &mut |value| {
                    if matches!(value.kind, hgl_analyser::hir::ExprKind::Sequence(_)) {
                        lists.push(value.ty.to_string());
                    }
                });
                assert_eq!(lists, ["list<i64?>"]);
            }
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

/// EXPR-9, ERR-9: key validation agrees between a literal and its call,
/// including a collection nested inside an argument.
#[test]
fn braced_key_faults_are_reported_once_at_calls() {
    check(
        "const fn table<K, V>(a: dict<K, V>) -> bool => true\n\
         const fn nested<V>(a: list<set<V>>) -> bool => true\n\
         operator unique_op<V>(a: set<V>) -> bool\n\
         impl const fn unique_op<V>(a: set<V>) -> bool => true",
        &[
            ("1.5", "table({1: 1, chosen: 2})", &["type/key.unstable"]),
            ("1", "table({1.5: 1, 2: chosen})", &["type/key.unstable"]),
            ("1", "table({1: chosen, null: 2})", &["type/nullable.key"]),
            ("1.5", "nested([{1, chosen}])", &["type/key.unstable"]),
            ("1.5", "unique_op({1, chosen})", &["type/key.unstable"]),
        ],
    );
}

/// GEN-7, EXPR-9: the unplaced read can fit a bracketed member to a
/// fixed list type supplied by a sibling once the graph settles.
#[test]
fn a_braced_set_can_take_its_member_type_from_a_late_entry() {
    let checked = late_pack_call(
        "const fn fixed() -> list<i64, 2> => [1, 2]\n\
         const fn unique<V>(a: set<V>) -> bool => true",
        "fixed()",
        "unique({chosen, [1, 2]})",
    );
    settled_graph(&checked);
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

/// GEN-2, EXPR-9, ERR-9: a late entry takes the collection type of its
/// parameter as it does directly, with one report for an invalid key.
#[test]
fn a_literal_with_a_late_entry_is_the_collection_of_its_place() {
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
            ("1", "unique({1, chosen})", &[]),
            ("1.5", "unique({1, chosen})", &["type/key.unstable"]),
            ("1", "sets({chosen,}, {1, 2})", &[]),
            ("1", "sets({,}, {chosen,})", &[]),
            ("1", "table({1: 1, chosen: 2})", &[]),
            ("1.5", "table({1: 1, 2: chosen})", &[]),
            ("1.5", "tables({2: chosen}, {1: 1})", &[]),
            ("1", "tables({:}, {1: chosen})", &[]),
            ("1", "tables({1: 1, 2: chosen, 3: null}, {1: null})", &[]),
            ("1", "nested([{1: chosen}])", &[]),
            ("1", "absent({1: chosen})", &[]),
            ("1.5", "given(Table(d: {1: 1, 2: chosen}))", &[]),
        ],
    );
}

/// GEN-7, CTRL-13: select the temporal condition in wrapper<i64>.
fn late_graph(declarations: &str, result: &str, statements: &str) -> super::Checked {
    super::late_graph_body(declarations, "1", result, statements)
}

/// GEN-7: check the instance itself, including its nested arguments.
fn settled_graph(checked: &super::Checked) -> Body {
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(checked, body(checked, "run_it"));
    assert_settled(&instance, "wrapper");
    walk_statements(&instance.statements, &mut |value| {
        assert!(!matches!(value.kind, super::ExprKind::Unread), "{value:?}");
    });
    instance
}

/// GEN-2, FN-17d: a bare callback takes its input from the later
/// argument and can give the result its type.
#[test]
fn late_graph_callbacks() {
    let declarations = "const fn gid<U>(x: U) -> U => x\n\
        const fn ap<P, R>(f: const fn(P) -> R, x: P) -> R => f(x)";
    for call in [
        "return ap(neg_, chosen)",
        "let y = ap(gid, chosen)\nreturn y",
        "let y = ap(fn(x) => x + 1, chosen)\nreturn y",
    ] {
        settled_graph(&late_graph(declarations, "i64", call));
    }
    let bad = late_graph(
        declarations,
        "i64",
        "let y = ap(fn(x) => !x, chosen)\nreturn 0",
    );
    assert_eq!(bad.summary().len(), 1, "{}", bad.report);
    assert_eq!(bad.findings[0].code, "type/type.mismatch");
}

/// GEN-2b, TYPE-10: a declared or written unsized list takes a fixed list.
#[test]
fn late_graph_fixed_lists() {
    let checked = late_graph(
        "const fn value(xs: list<f64>) -> f64 => xs[0]\n\
         const fn head<V>(xs: list<V>) -> V => xs[0]\n\
         const fn one<U>(xs: U) -> i64 => 1\n\
         const fn all<...Ts>(xs: ...Ts) -> i64 => 1",
        "f64",
        "let p: list<f64, 2> = [1.0, 2.0]\n\
         let xs = if predicate(input) { p }\n\
         let both = value(if true { xs } else { xs })\n\
         let v = value(xs)\nlet h = head(xs)\n\
         let a = one<list<f64>>(if predicate(input) { p })\n\
         let b = all<list<f64>>(if predicate(input) { p })\n\
         let c = value(({ p }))\nreturn h",
    );
    let instance = settled_graph(&checked);
    let mut branches = Vec::new();
    walk_statements(&instance.statements, &mut |value| {
        if matches!(
            value.kind,
            super::ExprKind::If {
                otherwise: Some(_),
                ..
            }
        ) {
            branches.push(value.ty.to_string());
        }
    });
    assert_eq!(branches, ["list<f64, 2>"]);
}

/// TYPE-10, CTRL-13: an unsized parameter still requires both branches
/// of its argument to have one type.
#[test]
fn late_graph_branch_list_sizes() {
    let checked = late_graph(
        "const fn value(xs: list<f64>) -> f64 => xs[0]",
        "f64",
        "let p: list<f64, 2> = [1.0, 2.0]\n\
         let q: list<f64, 1> = [3.0]\n\
         let xs = if predicate(input) { p }\n\
         return value(if true { xs } else { q })",
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/type.mismatch");
}

/// GEN-8, ERR-9: an unrelated diagnostic does not decide this call.
#[test]
fn late_graph_unresolved_local() {
    for earlier in ["", "let wrong: str = chosen\n"] {
        let checked = late_graph(
            "const fn unused<P, Q>(a: Q) -> i64 => 1",
            "i64",
            &format!("{earlier}return unused(chosen)"),
        );
        assert!(
            checked.report.contains("leaves `P` unresolved"),
            "{}",
            checked.report
        );
        assert_eq!(
            checked
                .findings
                .iter()
                .filter(|f| f.code == "type/generic.unresolved")
                .count(),
            1,
            "{}",
            checked.report
        );
    }
}

/// GEN-3, GEN-16: save the selected answer on a call with written types.
#[test]
fn late_graph_answers() {
    let checked = late_graph(
        "operator show<U>(v: U) -> i64\n\
         impl const fn show(v: i64?) -> i64 => 7\n\
         const fn show_it<U>(v: U?) -> i64 requires show(U?) -> i64 => show(v)",
        "i64",
        "return show_it<T>(chosen)",
    );
    let instance = settled_graph(&checked);
    let (_, _, _, answers) = super::first_call(&instance);
    assert!(
        matches!(
            answers.as_slice(),
            [hgl_analyser::hir::Answer::Candidate { .. }]
        ),
        "{answers:?}"
    );
}

/// GEN-3, GEN-10: the ordinary input waits, although the pack is
/// written. The instance call must carry the rejection.
#[test]
fn late_graph_pack_requirement() {
    let bad = late_graph(
        "const fn bad_pack<...Ps>(x: i64, rest: ...Ps) -> bool\n\
             requires each U in types(Ps) { U in {str, bool} } => true",
        "bool",
        "return bad_pack<i64>(chosen, 1)",
    );
    assert_eq!(
        bad.summary(),
        ["m.hgl:11:24 constraint/requires.unmet GEN-3"],
        "{}",
        bad.report
    );
}

/// GEN-3, GEN-7, FMT-4, FN-18: nested calls made only on replay
/// still instantiate their bodies, including a callback given bare.
#[test]
fn late_graph_nested_calls() {
    let checked = late_graph(
        "const fn bad_fmt<V>(const p: str, x: V) -> str => format(p, x)\n\
         const fn show{const p: str = \"{:x}\"}(v: f64) -> str => format(p, v)\n\
         const fn apply<V>(f: const fn(V) -> str, v: V) -> str => f(v)\n\
         struct One<V> requires V == i64 { v: V }\n\
         const fn wrap_one<V>(v: V) -> One<V> requires V == i64 => One(v: v)\n\
         const fn takes<V>(a: V) -> bool => true",
        "bool",
        "let x = if predicate(input) { 1.5 }\n\
         return takes(bad_fmt(\"{:x}\", x)) && takes(apply(show, x)) && takes(wrap_one(x))",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:49 type/format.specifier FMT-4",
            "m.hgl:16:24 constraint/requires.unmet GEN-3",
            "m.hgl:16:24 type/format.specifier FMT-4"
        ],
        "{}",
        checked.report
    );
}

/// GEN-3, GEN-7p, ERR-9: a call that a graph's instance rejects makes no
/// instance, so its body adds no report. The call beside it is accepted,
/// and what its body applies is told with its own path. The conditions are
/// memberships: `V == i64` would give `V` its type before `x` has one (GEN-2d),
/// and the argument would be refused before the `requires` is judged.
#[test]
fn late_graph_rejected_call_is_not_followed() {
    let checked = late_graph(
        "struct One<V> requires V in {str} { v: V }\n\
         struct Wide<V> { one: One<V>? }\n\
         const fn wrap_one<V>(v: V) -> One<V> requires V in {str} => One(v: v)\n\
         const fn open_one<V>(v: V) -> bool {\n\
             let w: Wide<V>? = null\n\
             return true\n\
         }\n\
         const fn takes<V>(a: V) -> bool => true",
        "bool",
        "let x = if predicate(input) { 1.5 }\n\
         return takes(wrap_one(x)) && open_one(x)",
    );
    assert_eq!(checked.findings.len(), 2, "{}", checked.report);
    for finding in &checked.findings {
        assert_eq!(
            finding.code, "constraint/requires.unmet",
            "{}",
            checked.report
        );
    }
    for (told, count) in [
        ("the `requires` of `wrap_one` does not hold", 1),
        ("the `requires` of `One` does not hold", 1),
        ("makes the instance `open_one<f64>`", 1),
        ("makes the instance `wrap_one<f64>`", 0),
    ] {
        assert_eq!(
            checked.report.matches(told).count(),
            count,
            "{told}: {}",
            checked.report
        );
    }
}

/// GEN-2, EXPR-9: an inferred struct without a pack keeps the field
/// whose empty brackets need their sibling's dictionary type.
#[test]
fn late_graph_contextual_fields() {
    let checked = late_graph(
        "struct Nested<K, V> { a: list<dict<K, V>>\n b: list<dict<K, V>> }",
        "list<dict<i64, i64>>",
        "let n = Nested(a: [{:}], b: [{1: chosen}])\nreturn n.a",
    );
    settled_graph(&checked);
}

/// EXPR-9, ERR-9, TYPE-1, TYPE-14: judge the key once it has its type and
/// require a place for a null inside a tuple in a dictionary.
#[test]
fn late_graph_key_and_null_checks() {
    let checked = late_graph(
        "struct Unique<V> { s: set<V> }\nconst fn takes<V>(a: V) -> bool => true",
        "bool",
        "let x = if predicate(input) { 1.5 }\n\
         let kept = {x, 1}\n\
         let unplaced = {1: (1, null)}\n\
         let late_null = {1: (chosen, null)}\n\
         return takes({x, 1}) && takes(Unique(s: {1, x})) && takes(Unique(s: {1, chosen, null}))",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:11:24 type/null.context_type TYPE-14",
            "m.hgl:12:30 type/null.context_type TYPE-14",
            "m.hgl:15:24 type/key.unstable TYPE-1",
            "m.hgl:15:24 type/key.unstable TYPE-1",
            "m.hgl:15:24 type/key.unstable TYPE-1",
            "m.hgl:15:24 type/nullable.key TYPE-14",
        ],
        "{}",
        checked.report
    );
}

/// ERR-9, GEN-7: a constructor's first key fault covers only its own field.
#[test]
fn late_graph_keys_in_sibling_fields() {
    let checked = late_graph(
        "struct PairOfSets<V> { a: set<V>\n b: set<V> }\nconst fn takes<V>(a: V) -> bool => true",
        "bool",
        "let x = if predicate(input) { 1.5 }\n\
         return takes(PairOfSets(b: {1, x}, a: {x, 1}))",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:13:24 type/key.unstable TYPE-1",
            "m.hgl:13:24 type/key.unstable TYPE-1",
        ],
        "{}",
        checked.report
    );
}

/// ERR-9, GEN-7: two literals in one argument can have the same bad key.
#[test]
fn late_graph_keys_in_one_tuple_field() {
    let checked = late_graph(
        "struct PairOfSets<V> { pair: tuple<set<V>, set<V>> }\n\
         const fn takes<V>(a: V) -> bool => true",
        "bool",
        "let x = if predicate(input) { 1.5 }\n\
         return takes(PairOfSets(pair: ({1, x}, {x, 1})))",
    );
    let codes: Vec<_> = checked.judging().map(|f| f.code.as_str()).collect();
    assert_eq!(codes, ["type/key.unstable"; 2], "{}", checked.report);
}

/// GEN-2b, TYPE-10: only a written or expected type can accept another size.
#[test]
fn late_graph_inferred_size() {
    let checked = late_graph(
        "const fn same<U>(x: U, y: U) -> i64 => 1",
        "i64",
        "let p: list<f64, 2> = [1.0, 2.0]\n\
         let xs = if predicate(input) { p }\n\
         let growing: list<f64> = [1.0]\n\
         return same(growing, xs)",
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/type.mismatch");
}

/// GEN-7, FN-17, FMT-4: the callback is not present until replay.
#[test]
fn late_graph_callback_body() {
    let checked = late_graph(
        "const fn show{const p: str = \"{:x}\"}(v: f64) -> str => format(p, v)\n\
         const fn apply<V>(f: const fn(V) -> str, v: V) -> str => f(v)",
        "str",
        "let x = if predicate(input) { 1.5 }\nreturn apply(show, x)",
    );
    assert_eq!(checked.summary().len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/format.specifier");
}

/// GEN-7a D1, FN-17a/b, FN-18: calling the wrapper cannot change
/// a callback's phase, configuration, fixed inputs or fixed result.
#[test]
fn late_graph_uncalled_callback() {
    let positional = "const fn ap<P, R>(f: const fn(P) -> R, x: P) -> R => f(x)";
    let named = "const fn ap<P, R>(f: const fn(item: P) -> R, x: P) -> R => f(item: x)";
    let use_gid = "let y = ap(gid, chosen)\nreturn 0";
    let mismatch = ["m.hgl:9:12 type/type.mismatch FN-17"];
    let written = "native const fn gid<V, U>(x: U) -> V\n";
    let returned = ["m.hgl:9:11 type/type.mismatch FN-17"];
    let void = "const fn ap<P>(f: const fn(P), x: P) -> i64 => 1";
    let repeat = "const fn gid<V, U>(x: V, y: U) -> U => y\n";
    let tag = "const fn gid<const N: i64, U>(x: U) -> U => x\n";
    let identity = "return ap(gid, chosen)";
    let tuple = "const fn gid<...Ts>(x: tuple<...Ts>) -> tuple<...Ts> => x\n";
    for (extra, declaration, chosen, call, expected) in [
        (
            "",
            positional,
            "1",
            "return ap(true, chosen)",
            &["m.hgl:8:11 type/function.argument FN-17"][..],
        ),
        (
            "const fn two<U>(a: U, b: U) -> U => a\n",
            positional,
            "1",
            "return ap(two, chosen)",
            &returned,
        ),
        (
            "const fn gid<U>(other: U) -> U => other\n",
            named,
            "1",
            use_gid,
            &mismatch,
        ),
        (
            "const fn gid<U>(item: U) -> U => item\n",
            named,
            "1",
            use_gid,
            &NONE,
        ),
        (
            "fn gid<U>(x: U) -> U => x\n",
            positional,
            "1",
            use_gid,
            &mismatch,
        ),
        (
            "const fn gid<U>{const n: i64}(x: U) -> U => x\n",
            positional,
            "1",
            use_gid,
            &["m.hgl:9:12 type/type.mismatch FN-18"],
        ),
        (
            "const fn gid<U>(x: U) -> str => \"\"\n",
            positional,
            "1",
            "return ap(gid, chosen)",
            &returned,
        ),
        (
            "const fn gid<U>(x: U) -> U => x\n",
            positional,
            "1",
            use_gid,
            &NONE,
        ),
        (
            "const fn gid<U>{const n: i64 = 1}(x: U) -> U => x\n",
            positional,
            "1",
            use_gid,
            &NONE,
        ),
        // FN-17b: even an empty pack leaves the two fixed inputs.
        (
            "const fn two<U>(a: U, b: U, rest: ...i64) -> U => a\n",
            positional,
            "1",
            "return ap(two, chosen)",
            &returned,
        ),
        // GEN-8, FN-17d: the template supplies only the unwritten suffix.
        (
            written,
            positional,
            "1",
            "return ap(gid<str>, chosen)",
            &returned,
        ),
        (
            written,
            positional,
            "1",
            "return ap(gid<i64>, chosen)",
            &NONE,
        ),
        // GEN-17b: only the element depends on the pack.
        (
            "native const fn gid<const K: i64, ...Ts>(x: tuple<...Ts>) -> list<Ts[K]>\n",
            positional,
            "(1,)",
            "return ap(gid<0>, chosen)",
            &returned,
        ),
        (
            "native const fn gid<const K: i64, ...Ts>(x: tuple<...Ts>) -> Ts[K]\n",
            positional,
            "(1,)",
            "return ap(gid<0>, chosen)",
            &NONE,
        ),
        // GEN-10c: a mandatory entry counts even before the pack settles.
        (
            "const fn gid<U>(x: U, rest: ...i64{1}) -> U => x\n",
            positional,
            "1",
            identity,
            &returned,
        ),
        // GEN-1b, GEN-8: the written result no longer admits absence.
        (written, void, "1", "return ap(gid<i64>, chosen)", &returned),
        ("native const fn gid<U>(x: U)\n", void, "1", identity, &NONE),
        // GEN-10: an open expansion is still part of a tuple.
        (tuple, positional, "(1,)", identity, &returned),
        (
            tuple,
            "const fn ap<P>(f: const fn(P) -> tuple<i64>, x: P) -> i64 => 1",
            "(1,)",
            identity,
            &NONE,
        ),
        // FN-17d: one generic cannot stand for two fixed types.
        (
            repeat,
            "const fn ap<P>(f: const fn(P, str) -> i64, x: P) -> i64 => f(x, \"\")",
            "1",
            identity,
            &returned,
        ),
        (
            repeat,
            "const fn ap<P>(f: const fn(P, i64) -> i64, x: P) -> i64 => f(x, 1)",
            "1",
            identity,
            &NONE,
        ),
        // FN-17d.3-4: a generic with no source must be supplied.
        (
            tag,
            positional,
            "1",
            identity,
            &["m.hgl:9:11 type/generic.unresolved FN-17"],
        ),
        (tag, positional, "1", "return ap(gid<1>, chosen)", &NONE),
        (
            "const fn gid<const N: i64 = 1, U>(x: U) -> U => x\n",
            positional,
            "1",
            "return ap(gid<1>, chosen)",
            &NONE,
        ),
    ] {
        check_uncalled(extra, declaration, chosen, call, expected);
    }
}

/// GEN-7a D1: check the declaration without instantiating the wrapper.
fn check_uncalled(extra: &str, declaration: &str, chosen: &str, call: &str, expected: &[&str]) {
    let checked = late(&format!(
        "{extra}{declaration}\n\
             fn wrapper<T>(const input: T) -> i64 {{\n\
                 let chosen = if predicate(input) {{ {chosen} }}\n\
                 {call}\n\
             }}\n"
    ));
    assert_eq!(
        checked.summary(),
        expected,
        "{extra} {call}: {}",
        checked.report
    );
}

/// FN-17b/d, GEN-7a D1: every fixed position constrains the callback,
/// including partial tuples and the required entries of a value pack.
#[test]
fn late_graph_uncalled_callback_constraints() {
    let mismatch = ["m.hgl:9:11 type/type.mismatch FN-17"];
    let two = "const fn ap<P>(f: const fn(P, i64) -> i64, x: P) -> i64 => f(x, 1)";
    let pair = "const fn gid<U>(a: U, b: U) -> i64 => 1\n";
    let member =
        "native const fn gid<const K: i64 = 0, U, ...Ts>(x: U, tag: tuple<...Ts>) -> Ts[K]\n";
    let tag = "const fn ap<P>(f: const fn(P, tuple<i64>) -> i64, x: P) -> i64 => 1";
    let bare = "return ap(gid, chosen)";
    let tuple = "const fn ap<P>(f: const fn(P) -> tuple<i64>, x: P) -> i64 => 1";
    for (extra, declaration, call, expected) in [
        // GEN-10c: the fixed result alone supplies the pack's width.
        (
            "const fn gid<...Ts{2}>(x: tuple<...Ts>) -> tuple<...Ts> => x\n",
            tuple,
            bare,
            &["m.hgl:9:11 type/pack.cardinality GEN-10"][..],
        ),
        (
            "const fn gid<...Ts{1}>(x: tuple<...Ts>) -> tuple<...Ts> => x\n",
            tuple,
            bare,
            &NONE,
        ),
        (
            "const fn gid<U>(x: U, rest: ...str{1}) -> U => x\n",
            two,
            bare,
            &mismatch,
        ),
        (
            "const fn gid<U>(x: U, rest: ...str) -> U => x\n",
            two,
            bare,
            &mismatch,
        ),
        (
            "const fn gid<U>(x: U, y: i64) -> U => x\n",
            two,
            bare,
            &NONE,
        ),
        (
            pair,
            "const fn ap<P>(f: const fn(tuple<P, i64>, tuple<P, str>) -> i64, x: P) -> i64 => 1",
            bare,
            &mismatch,
        ),
        (
            pair,
            "const fn ap<P>(f: const fn(tuple<P, i64>, tuple<P, i64>) -> i64, x: P) -> i64 => 1",
            bare,
            &NONE,
        ),
        (
            "const fn gid<U>(a: list<U>, b: U) -> i64 => 1\n",
            "const fn ap<P>(f: const fn(list<tuple<P, i64>>, tuple<P, str>) -> i64, x: P) -> i64 => 1",
            bare,
            &mismatch,
        ),
        // GEN-17b, GEN-8: a written key selects from the captured tag.
        (
            member,
            tag,
            "return ap(gid<1>, chosen)",
            &["m.hgl:9:11 type/pack.name GEN-17"],
        ),
        (member, tag, "return ap(gid<0>, chosen)", &NONE),
        // FN-17d.3–4: the template supplies neither K nor J.
        (
            "native const fn gid<const K: i64 = J, const J: i64 = 0, U, ...Ts>(x: U, tag: tuple<...Ts>) -> Ts[K]\n",
            tag,
            "return ap(gid<0, 0>, chosen)",
            &NONE,
        ),
        (
            "const fn gid<const N: i64 = N, U>(x: U) -> U => x\n",
            "const fn ap<P, R>(f: const fn(P) -> R, x: P) -> R => f(x)",
            bare,
            &["m.hgl:9:11 type/generic.unresolved FN-17"],
        ),
    ] {
        check_uncalled(extra, declaration, "1", call, expected);
    }
    // GEN-2d, GEN-17b: an input size can still override the default
    // key even after the tag has supplied the whole pack.
    check_uncalled(
        "native const fn gid<const K: i64 = 0, ...Ts>(x: list<i64, K>, tag: tuple<...Ts>) -> Ts[K]\n",
        "const fn ap<P>(f: const fn(P, tuple<str, i64>) -> i64, x: P) -> i64 => 1",
        "[1]",
        bare,
        &NONE,
    );
}

/// GEN-7a D1, FN-17a, GEN-5d: the two fixed inputs must agree as
/// values passed by lifting, even while the last input remains open.
#[test]
fn late_graph_uncalled_callback_infers_from_held_inputs() {
    let gid = "const fn gid<U, V>(a: U, b: U, c: V) -> i64 => 1\n";
    let mismatch = ["m.hgl:9:11 type/type.mismatch FN-17"];
    for (element, expected) in [("i64", &NONE[..]), ("str", &mismatch)] {
        let ap = format!(
            "fn ap<P>(f: fn(dict<str, rolling_window<i64, 2>>, dict<str, list<{element}>>, P) -> i64, x: P) -> i64 => 1"
        );
        check_uncalled(gid, &ap, "1", "return ap(gid, chosen)", expected);
    }
}

/// GEN-2d, TYPE-10, FN-17b: the open tuple member cannot supply N
/// through the separate size expression. The reference writes N.
#[test]
fn late_graph_uncalled_callback_fixed_size() {
    let gid = "const fn gid<const N: i64, U>(x: tuple<U, list<i64, N * 2>>) -> i64 => 1\n";
    let mismatch = ["m.hgl:9:11 type/type.mismatch FN-17"];
    for (size, expected) in [(2, &NONE[..]), (3, &mismatch)] {
        let ap = format!(
            "const fn ap<P>(f: const fn(tuple<P, list<i64, {size}>>) -> i64, x: P) -> i64 => 1"
        );
        check_uncalled(gid, &ap, "1", "return ap(gid<1>, chosen)", expected);
    }
}

/// GEN-2, FN-17b/d: every fixed input at P must agree while the
/// instance still has to supply P. A different parameter may differ.
#[test]
fn late_graph_uncalled_callback_repeated_input() {
    let mismatch = ["m.hgl:9:11 type/type.mismatch FN-17"];
    let ap = "const fn ap<P>(f: const fn(P, P, P) -> i64, x: P) -> i64 => 1";
    for (second, expected) in [("i64", &NONE[..]), ("str", &mismatch)] {
        let gid = format!("const fn gid<U>(a: i64, b: {second}, c: U) -> i64 => 1\n");
        check_uncalled(&gid, ap, "1", "return ap(gid, chosen)", expected);
    }
    check_uncalled(
        "const fn gid<U>(a: i64, b: str, c: U) -> i64 => 1\n",
        "const fn ap<P, Q>(f: const fn(P, Q, P) -> i64, x: P, y: Q) -> i64 => 1",
        "1",
        "let other = if predicate(input) { \"s\" }\nreturn ap(gid, chosen, other)",
        &NONE,
    );
}

/// FN-17d.5: replay infers U and the pack after the reference writes its keys.
#[test]
fn late_graph_callback_replay_written_keys() {
    settled_graph(&late_graph(
        "native const fn gid<const K: i64, const J: i64, U, ...Ts>(x: U, tag: tuple<...Ts>) -> Ts[K]\n\
         const fn ap<P>(f: const fn(P, tuple<i64>) -> i64, x: P) -> i64 => 1",
        "i64",
        "return ap(gid<0, 0>, chosen)",
    ));
}

const UNARY_AP: &str = "const fn ap<P>(f: const fn(P) -> i64, x: P) -> i64 => 1";

/// GEN-17b.5, FN-17d: only the instance knows the width of the tuple.
#[test]
fn late_graph_callback_replay_member() {
    for (signature, template) in [
        ("(x: tuple<...Ts>) -> Ts[K]", UNARY_AP),
        (
            "(x: tuple<...Ts>, y: Ts[K]) -> i64",
            "const fn ap<P>(f: const fn(P, i64) -> i64, x: P) -> i64 => 1",
        ),
    ] {
        let read = |key| {
            super::late_graph_body(
                &format!("native const fn gid<const K: i64, ...Ts>{signature}\n{template}"),
                "(1,)",
                "i64",
                &format!("return ap(gid<{key}>, chosen)"),
            )
        };
        settled_graph(&read(0));
        let missing = read(1);
        assert_eq!(
            missing.summary(),
            ["m.hgl:11:23 type/pack.name GEN-17"],
            "{}",
            missing.report
        );
    }
}

/// GEN-10d, FN-17b: a first open capture cannot mask two later
/// incompatible bindings of the same pack (GEN-7a D1).
#[test]
fn late_graph_callback_replay_captures() {
    for (last, expected) in [
        ("i64", &NONE[..]),
        ("str", &["m.hgl:9:11 type/type.mismatch FN-17"]),
    ] {
        check_uncalled(
            "const fn gid<...Ts>(a: tuple<...Ts>, b: tuple<...Ts>, c: tuple<...Ts>) -> i64 => 1\n",
            &format!(
                "const fn ap<P>(f: const fn(tuple<P>, tuple<i64>, tuple<{last}>) -> i64, x: P) -> i64 => 1"
            ),
            "1",
            "return ap(gid, chosen)",
            expected,
        );
    }
}

/// FN-8, GEN-10d, FN-17b: the captured pack supplies the suffix types.
#[test]
fn late_graph_callback_replay_suffix() {
    for (rest, last, expected) in [
        ("str", "str", &NONE[..]),
        ("...Ts", "i64", &["m.hgl:9:11 type/type.mismatch FN-17"]),
    ] {
        check_uncalled(
            &format!("const fn gid<U, ...Ts>(x: U, tag: tuple<...Ts>, rest: {rest}) -> i64 => 1\n"),
            &format!("const fn ap<P>(f: const fn(P, tuple<str>, {last}) -> i64, x: P) -> i64 => 1"),
            "1",
            "return ap(gid, chosen)",
            expected,
        );
    }
    // GEN-10d: the first tag fixes the width and the next one
    // fixes the types. The last input must match the second member.
    check_uncalled(
        "const fn gid<...Ts>(a: tuple<...Ts>, b: tuple<...Ts>, rest: ...Ts) -> i64 => 1\n",
        "const fn ap<P>(f: const fn(tuple<str, P>, tuple<str, i64>, str, str) -> i64, x: P) -> i64 => 1",
        "1",
        "return ap(gid, chosen)",
        &["m.hgl:9:11 type/type.mismatch FN-17"],
    );
}

/// GEN-2d.7, GEN-8c: a written divisor decides whether the default
/// fails, even when the wrapper is never called (GEN-7a D1).
#[test]
fn late_graph_callback_replay_failed_default() {
    for (divisor, expected) in [
        ("2", &NONE[..]),
        ("0", &["m.hgl:9:11 type/generic.argument_constant GEN-8"]),
    ] {
        check_uncalled(
            "const fn gid<const D: i64, const N: i64 = 10 // D, U>(x: U) -> i64 => 1\n",
            UNARY_AP,
            "1",
            &format!("return ap(gid<{divisor}>, chosen)"),
            expected,
        );
    }
}

/// GEN-2, GEN-10, FN-17d: a settled tuple pack supplies the operator's
/// second input before the callback gives the call its result.
#[test]
fn late_graph_tuple_pack_callback() {
    let check = |types: &str, tag: &str| {
        late_graph(
            &format!(
                "operator pick_pair<A, B, C>(x: A, tag: B) -> C\n\
                 impl const fn pick_pair(x: i64, tag: tuple<{types}>) -> i64 => x\n\
                 const fn pair_call<P, R, ...Ts>(tag: tuple<...Ts>, cb: const fn(P, tuple<...Ts>) -> R, x: P) -> R => cb(x, tag)"
            ),
            "i64",
            &format!("let y = pair_call({tag}, pick_pair, chosen)\nreturn y"),
        )
    };
    settled_graph(&check("i64", "(1,)"));
    settled_graph(&check("i64, bool", "(1, true)"));
    let bad = check("i64", "(true,)");
    assert_eq!(
        bad.summary(),
        ["m.hgl:13:23 operator/operator.no_candidate FN-17"],
        "{}",
        bad.report
    );
}

/// FN-17d, GEN-2, GEN-12: neg_ gives add_ its second input, so its
/// result can be inferred even when add_ comes first.
#[test]
fn late_graph_dependent_callbacks() {
    let checked = late_graph(
        "const fn combine<A, B, C>(g: const fn(A, B) -> C, f: const fn(A) -> B, x: A) -> C => g(x, f(x))",
        "i64",
        "let y = combine(add_, neg_, chosen)\nreturn y",
    );
    settled_graph(&checked);
    // Each pass supplies just one of B, C and D.
    let chain = late_graph(
        "const fn chain<A, B, C, D>(h: const fn(C) -> D, g: const fn(B) -> C, f: const fn(A) -> B, x: A) -> D => h(g(f(x)))",
        "i64",
        "let y = chain(neg_, neg_, neg_, chosen)\nreturn y",
    );
    settled_graph(&chain);
}

/// EXPR-9, TYPE-1: a complete first key fixes the tuple type even
/// when the other key still needs the instance.
#[test]
fn late_graph_tuple_keys() {
    let check = |a: &str, b: &str| {
        late_graph(
            "",
            "i64",
            &format!("let d = {{({a}, 0): 1, ({b}, chosen): 2}}\nreturn chosen"),
        )
    };
    let bad = check("1.5", "2.5");
    assert_eq!(
        bad.summary(),
        ["m.hgl:8:9 type/key.unstable TYPE-1"],
        "{}",
        bad.report
    );
    settled_graph(&check("1", "2"));
}

/// GEN-8: a single parameter remains open after replay.
fn assert_unresolved(checked: &super::Checked, parameter: &str) {
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(
        checked.findings[0].code, "type/generic.unresolved",
        "{}",
        checked.report
    );
    assert!(
        checked
            .report
            .contains(&format!("leaves `{parameter}` unresolved")),
        "{}",
        checked.report
    );
}

/// GEN-8, FN-17: a callback needs its template even when an unrelated
/// parameter is still missing.
#[test]
fn late_graph_unresolved_beside_callback() {
    let declaration = "const fn unused<P, Q>(f: const fn(Q) -> Q, x: Q) -> i64 => 1";
    let checked = late_graph(declaration, "i64", "return unused(neg_, chosen)");
    assert_unresolved(&checked, "P");
    // GEN-10: a settled pack does not change the callback's reading.
    let packed = late_graph(
        "const fn unused<P, Q, ...Ts>(f: const fn(Q) -> Q, x: Q, rest: ...Ts) -> i64 => 1",
        "i64",
        "return unused(neg_, chosen, 1)",
    );
    assert_unresolved(&packed, "P");
    // ERR-9: a fault in the callback itself takes precedence.
    let bad = late_graph(declaration, "i64", "return unused(fn(x) => !x, chosen)");
    assert_eq!(bad.findings.len(), 1, "{}", bad.report);
    assert_eq!(bad.findings[0].code, "type/type.mismatch", "{}", bad.report);
}

/// TYPE-10: the unsized list exception stops at the outer parameter.
#[test]
fn late_graph_nested_list_sizes() {
    for rows in ["[p]", "{ [p] }", "if true { [p] } else { [p] }"] {
        let checked = late(&format!(
            "const fn rows(xs: list<list<i64>>) -> i64 => 1\n\
             const fn outer(p: list<i64, 2>) -> i64 => rows({rows})\n"
        ));
        assert!(!checked.findings.is_empty(), "{rows}: {}", checked.report);
        assert!(
            checked
                .findings
                .iter()
                .all(|f| f.code == "type/type.mismatch"),
            "{}",
            checked.report
        );
    }
}

/// GEN-2b.3, TYPE-10: a callback result decides the exact list size.
#[test]
fn late_graph_callback_decides_size() {
    let check = |call: &str| {
        late_graph(
            "const fn make(x: i64) -> list<f64> => [1.0]\n\
         const fn same<U>(f: const fn(i64) -> U, y: U) -> i64 => 1",
            "i64",
            &format!(
                "let p: list<f64, 2> = [1.0, 2.0]\n\
         let xs = if predicate(input) {{ p }}\n\
         return {call}"
            ),
        )
    };
    let checked = check("same(make, xs)");
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/type.mismatch");
    settled_graph(&check("same<list<f64>>(make, xs)"));
}

/// EXPR-9: check the inferred column types as well as acceptance.
fn assert_collection(body: &Body, entries: &str, expected: &str) {
    let collection = body
        .locals
        .iter()
        .find(|local| local.name == "d")
        .expect("local d");
    assert_eq!(collection.ty.to_string(), expected, "{entries}");
}

/// EXPR-9, TYPE-14: a whole sibling supplies a nested null's place
/// anywhere in the column, even after an incomplete first tuple.
#[test]
fn late_graph_dictionary_tuple_context() {
    for entries in [
        "1: exemplar, 2: (chosen, null)",
        "1: (chosen, null), 2: exemplar",
        "1: (chosen, keep(null)), 2: exemplar",
        "1: exemplar, 2: (chosen, keep(null))",
        "1: (chosen, maybe), 2: exemplar, 3: (chosen, null)",
        "1: (chosen, null), 2: exemplar, 3: (chosen, maybe)",
    ] {
        let checked = late_graph(
            "const fn keep<T>(x: T?) -> T? => x",
            "i64",
            &format!(
                "let exemplar: tuple<i64, i64?> = (1, null)\n\
                      let maybe: i64? = null\n\
                      let d = {{{entries}}}\n\
                      return chosen"
            ),
        );
        assert_collection(
            &settled_graph(&checked),
            entries,
            "dict<i64, tuple<i64, i64?>>",
        );
    }
}

/// EXPR-9, TYPE-14: a complete sibling supplies the nullable position
/// in either order even when there is no graph input to wait for.
#[test]
fn direct_dictionary_tuple_context() {
    for entries in ["1: exemplar, 2: (1, null)", "1: (1, null), 2: exemplar"] {
        let checked = super::module(&format!(
            "const fn direct() -> i64 {{\n\
                let exemplar: tuple<i64, i64?> = (1, null)\n\
                let d = {{{entries}}}\n\
                return 0\n\
            }}\n"
        ));
        assert_eq!(checked.summary(), NONE, "{entries}: {}", checked.report);
        let direct = body(&checked, "direct");
        assert_settled(direct, entries);
        assert_collection(direct, entries, "dict<i64, tuple<i64, i64?>>");
    }
}

/// CTRL-10, EXPR-9, TYPE-14: neither a tuple's own inferred shape nor a
/// second tuple with the same hole supplies a type for a null.
#[test]
fn dictionary_tuple_positions_without_context() {
    for (entries, count) in [
        ("1: (1, null)", 1),
        ("1: (1, null), 2: (2, null)", 2),
        ("1: { let n = 1\n (n, null) }", 1),
        ("1: if flag { (1, null) } else { (2, null) }", 2),
    ] {
        let checked = super::module(&format!(
            "const fn direct(flag: bool) -> i64 {{\n    let d = {{{entries}}}\n    return 0\n}}\n"
        ));
        assert_eq!(checked.findings.len(), count, "{}", checked.report);
        for finding in &checked.findings {
            assert_eq!(finding.code, "type/null.context_type", "{}", checked.report);
            assert_eq!(finding.primary, "null");
        }
    }
}

/// EXPR-5, EXPR-9, TYPE-14: a null typed inside a call or another
/// dictionary leaves the later literal free to widen in the instance.
#[test]
fn late_graph_dictionary_call_context() {
    let numeric = "dict<i64, tuple<f64, i64>>";
    for (declaration, entries, result) in [
        (
            "const fn tag(x: i64?) -> i64 => 0",
            "1: (chosen, tag(null)), 2: (1, 0)",
            numeric,
        ),
        (
            "const fn tag<T>(x: T, y: T?) -> i64 => 0",
            "1: (chosen, tag(chosen, null)), 2: (1, 0)",
            numeric,
        ),
        (
            "const fn keep<T>(x: T) -> T => x",
            "1: (chosen, keep(chosen)), 2: (1, 0)",
            "dict<i64, tuple<f64, f64>>",
        ),
        (
            "",
            "1: (chosen, {1: 0, 2: null}), 2: (1, {1: 0, 2: null})",
            "dict<i64, tuple<f64, dict<i64, i64?>>>",
        ),
    ] {
        let checked = super::late_graph_body(
            declaration,
            "1.5",
            "i64",
            &format!("let d = {{{entries}}}\nreturn 0"),
        );
        assert_collection(&settled_graph(&checked), entries, result);
    }
}

/// EXPR-5, EXPR-9, TYPE-14: the inner dictionary supplies its own
/// nullable place while the input that decides the payload is pending.
#[test]
fn late_graph_dictionary_pending_null() {
    let entries = "1: (chosen, x), 2: (1, x), 3: (chosen, {1: chosen, 2: null})";
    let checked = super::late_graph_body(
        "",
        "1.5",
        "i64",
        &format!("let x = {{1: 1.5, 2: null}}\nlet d = {{{entries}}}\nreturn 0"),
    );
    assert_collection(
        &settled_graph(&checked),
        entries,
        "dict<i64, tuple<f64, dict<i64, f64?>>>",
    );
}

/// GEN-8, GEN-12, FN-17: a capture between written arguments does
/// not occupy the position of a block kept for diagnostic replay.
#[test]
fn late_graph_capture_before_block() {
    let checked = late_graph(
        "const fn keep<P, Q>(g: const fn(i64) -> i64, x: P, y: P) -> i64 => g(1)",
        "i64",
        "let offset = 1\nreturn keep(fn(n) => n + offset, y: { 1 }, x: chosen)",
    );
    assert_unresolved(&checked, "Q");
}

/// FN-17, GEN-2: the second callback keeps its written position when
/// the first callback adds a synthetic capture.
#[test]
fn late_graph_capture_before_operator() {
    let checked = late_graph(
        "const fn both<P, R>(g: const fn(i64) -> i64, f: const fn(P) -> R, x: P) -> R => f(x)",
        "i64",
        "let offset = 1\nreturn both(fn(n) => n + offset, neg_, chosen)",
    );
    let instance = settled_graph(&checked);
    let mut slots = Vec::new();
    walk_statements(&instance.statements, &mut |value| {
        if let super::ExprKind::Call { arguments, .. } = &value.kind
            && arguments.len() == 4
        {
            slots.extend(arguments.iter().map(|argument| argument.parameter));
        }
    });
    assert_eq!(slots, [Some(0), Some(3), Some(1), Some(2)]);
}

/// FN-17d.5: the written output leaves convert's input for the template.
#[test]
fn late_graph_partial_operator() {
    let checked = late_graph(
        "const fn widened<P>(f: const fn(P) -> f64, x: P) -> f64 => f(x)",
        "f64",
        "return widened(convert<f64>, chosen)",
    );
    settled_graph(&checked);
}

/// FN-17d, ERR-9: the input selects no negation. An open result is
/// a consequence of the failed selection.
#[test]
fn late_graph_failed_selection() {
    for (generics, parameters, arguments) in [("", "", ""), (", ...Ts", ", rest: ...Ts", ", 1")] {
        let checked = late_graph(
            &format!(
                "const fn ap<P, R{generics}>(f: const fn(P) -> R, x: P{parameters}) -> R => f(x)"
            ),
            "i64",
            &format!(
                "let flag = if predicate(input) {{ true }}\nlet y = ap(neg_, flag{arguments})\nreturn 0"
            ),
        );
        assert_eq!(
            checked.summary(),
            ["m.hgl:12:23 operator/operator.no_candidate FN-17"],
            "{generics} {}",
            checked.report
        );
    }
}

/// EXPR-9, GEN-2, FN-17d: the result of a late callback gives an
/// empty list its element type.
#[test]
fn late_graph_callback_result_context() {
    let checked = late_graph(
        "const fn collect<P, R>(f: const fn(P) -> R, x: P, ys: list<R>) -> i64 => 1",
        "i64",
        "return collect(neg_, chosen, [])",
    );
    settled_graph(&checked);
}

/// GEN-17b.5: the member in a result type must exist even when the
/// graph instance needs to finish only the ordinary argument.
#[test]
fn late_graph_written_pack_member() {
    let pick = |index| {
        late_graph(
            "native const fn pick<const K: i64, ...Ts>(x: i64, values: ...Ts) -> Ts[K]",
            "i64",
            &format!("let y = pick<{index}, i64>(chosen, 1)\nreturn chosen"),
        )
    };
    let bad = pick(1);
    assert_eq!(
        bad.summary(),
        ["m.hgl:11:23 type/pack.name GEN-17"],
        "{}",
        bad.report
    );
    settled_graph(&pick(0));
}

/// EXPR-9, GEN-8: an empty list has its element type even when the
/// call still lacks an unrelated generic.
#[test]
fn late_graph_unresolved_beside_empty_list() {
    let checked = late_graph(
        "const fn unused<P, Q>(x: Q, ys: list<Q>) -> i64 => 1",
        "i64",
        "return unused(chosen, [])",
    );
    assert_unresolved(&checked, "P");
}

/// EXPR-9, TYPE-14: an earlier entry supplies the whole nested
/// dictionary, including the nullable position of its value.
#[test]
fn late_graph_nested_sibling_context() {
    let checked = late_graph(
        "",
        "i64",
        "let exemplar: dict<i64, tuple<i64, i64?>> = {0: (1, null)}\n\
         let d = {1: exemplar, 2: {0: (chosen, null)}}\n\
         return chosen",
    );
    settled_graph(&checked);
}

/// GEN-2e, GEN-5l.6, GEN-7 (#4200): a constructor with a field that the graph
/// settles and a part that only the candidate gives a type is selected for
/// once the first has settled, and so is one that settles whole and takes
/// another type from the candidate.
#[test]
fn late_graph_constructor_waits_for_the_candidate() {
    let picks = |first: &str, second: &str| {
        format!(
            "enum Side {{ buy, sell }}\n\
             struct Box<V> {{ value: V }}\n\
             operator pick<V>(a: V) -> i64\n\
             impl const fn pick(a: {first}) -> i64 => 1\n\
             impl const fn pick(a: {second}) -> i64 => 2"
        )
    };
    for (first, second, given) in [
        (
            "Box<tuple<i64, Side?>>",
            "Box<tuple<i64, Side>>",
            "Box(value: (chosen, .buy))",
        ),
        (
            "Box<tuple<Side?, i64>>",
            "Box<tuple<Side, i64>>",
            "{ Box(value: (.buy, chosen)) }",
        ),
        (
            "Box<Box<tuple<i64, Side?>>>",
            "Box<Box<tuple<i64, Side>>>",
            "Box(value: Box(value: (chosen, .buy)))",
        ),
        (
            "tuple<Box<Side?>, i64>",
            "tuple<Box<Side>, i64>",
            "(Box(value: .buy), chosen)",
        ),
        ("Box<i64?>", "Box<i64>", "Box(value: chosen)"),
        ("Box<str>", "Box<i64?>", "Box(value: chosen)"),
    ] {
        let checked = late_graph(
            &picks(first, second),
            "i64",
            &format!("return pick({given})"),
        );
        let called = super::called(&checked, &settled_graph(&checked));
        assert!(
            called.contains(&format!("pick({second})")),
            "{given}: {called:?}"
        );
        assert!(
            !called.iter().any(|callee| callee == "none"),
            "{given}: {called:?}"
        );
    }
    // The candidate is asked, so a member that no enum has is no longer let by.
    let checked = late_graph(
        &picks("Box<tuple<i64, Side?>>", "Box<tuple<i64, Side>>"),
        "i64",
        "return pick(Box(value: (chosen, .hold)))",
    );
    let codes: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
    assert_eq!(
        codes,
        ["operator/operator.no_candidate"],
        "{}",
        checked.report
    );
}

/// GEN-2, GEN-5, GEN-7 (#4200): an operator's call in the constructor whose
/// result only the candidate says does not hold the outer call back once the
/// graph has settled the rest. Both then select their candidate.
#[test]
fn late_graph_constructor_gives_a_nested_call_its_place() {
    for (place, given) in [
        ("Box<tuple<i64, i64>>", "Box(value: (chosen, make()))"),
        ("Box<tuple<i64, i64>>", "Box(value: (make(), chosen))"),
        (
            "Box<Box<tuple<i64, i64>>>",
            "Box(value: Box(value: (chosen, make())))",
        ),
    ] {
        let checked = late_graph(
            &format!(
                "struct Box<V> {{ value: V }}\n\
                 operator make<R>() -> R\n\
                 impl const fn make() -> i64 => 1\n\
                 impl const fn make() -> bool => true\n\
                 operator pick<V>(a: V) -> i64\n\
                 impl const fn pick(a: {place}) -> i64 => 1"
            ),
            "i64",
            &format!("return pick({given})"),
        );
        let instance = settled_graph(&checked);
        let called = super::called(&checked, &instance);
        for callee in [format!("pick({place})"), "make()".to_string()] {
            assert!(called.contains(&callee), "{given}: {called:?}");
        }
        assert!(
            !called.iter().any(|callee| callee == "none"),
            "{given}: {called:?}"
        );
        // The two candidates of `make` differ in their result alone.
        let mut results = Vec::new();
        walk_statements(&instance.statements, &mut |value| {
            if let super::ExprKind::Call {
                callee: super::Callee::Candidate { .. },
                arguments,
                ..
            } = &value.kind
                && arguments.is_empty()
            {
                results.push(value.ty.to_string());
            }
        });
        assert_eq!(results, ["i64"], "{given}");
    }
}

/// The struct of two fields and the calls that the cases below read.
const PLACES: &str = "\
const fn lost<V, W>(a: V) -> W? => null
const fn no_entries<W>() -> list<W> => []
struct Two<V> {
    first: V
    second: V
}
struct Three<V> {
    a: V
    b: V
    c: V
}
struct Listed<V> {
    first: V
    rest: list<V>
}
abstract struct Shape<V> { size: V }
struct Square<V> : Shape<V> { side: V }
";

/// Reads each of `cases`, a late value and the statements beside it, in a
/// `const fn` and in a generic graph, and gives both. `ITEM` is the graph's
/// parameter, and the `i64` given for it in the direct reading.
fn both_readings(cases: &[(&str, &str)]) -> [super::Checked; 2] {
    let mut direct = format!("{HELPERS}{PLACES}");
    let mut graph = format!("{}{direct}", super::LATE_PREAMBLE);
    for (index, (chosen, statements)) in cases.iter().enumerate() {
        let (early, late) = (
            statements.replace("ITEM", "i64"),
            statements.replace("ITEM", "T"),
        );
        direct += &format!(
            "const fn direct_{index}(shape: Shape<i64>, maybe: f64?) -> bool {{\n\
             let chosen = {chosen}\n{early}\nreturn true\n}}\n"
        );
        graph += &format!(
            "fn wrapper_{index}<T>(const input: T, const shape: Shape<T>, const maybe: f64?) \
             -> bool {{\n\
             let chosen = if predicate(input) {{ {chosen} }}\n{late}\nreturn true\n}}\n\
             fn run_{index}() -> bool => wrapper_{index}(1, Square(size: 1, side: 1), 2.0)\n"
        );
    }
    [super::module(&direct), super::module(&graph)]
}

/// GEN-2, GEN-8, EXPR-5, EXPR-9, CTRL-13 (#4693, #4695): the
/// first input supplies the missing result parameter or both arm types.
/// Check the actual generic bindings, including both arms of the graph.
#[test]
fn a_late_place_decides_open_results_and_disagreeing_branches() {
    for (first, second, name, expected) in [
        ("chosen", "lost(1)", "lost(", vec!["lost(V) <i64, f64>"]),
        (
            "mk(chosen)",
            "if flag { mk(1.0) } else { mk(2) }",
            "mk(",
            vec!["mk(V) <f64>"; 3],
        ),
    ] {
        for expression in [
            format!("same({first}, {second})"),
            format!("Two(first: {first}, second: {second})"),
            format!("{{1: {first}, 2: {second}}}"),
        ] {
            let statements = format!("let flag = maybe != null\nlet result_value = {expression}");
            let [direct, graph] = both_readings(&[("1.5", &statements)]);
            for checked in [&direct, &graph] {
                assert_eq!(checked.summary(), NONE, "{expression}\n{}", checked.report);
            }
            let instance = instance_called_by(&graph, body(&graph, "run_0"));
            for (checked, read) in [(&direct, body(&direct, "direct_0")), (&graph, &instance)] {
                let mut calls = super::called(checked, read);
                calls.retain(|call| call.starts_with(name));
                assert_eq!(calls, expected, "{expression}");
            }
        }
    }
}

/// GEN-8, EXPR-9 (#4693, #5295): an open result cannot be its own witness. The
/// set holds a call that is never null: a nullable element is a fault of its
/// own, whatever its type is (TYPE-14).
#[test]
fn a_collection_without_a_result_witness_reports_the_missing_type() {
    for entries in ["{1: lost(1)}", "[lost(1)]", "{no_entries(),}"] {
        for checked in both_readings(&[("1.5", &format!("let d = {entries}"))]) {
            assert_unresolved(&checked, "W");
        }
    }
}

/// EXPR-9, TYPE-14 (#4693, #5295): the open result's question mark belongs
/// to the call. Only an actual null here makes the collection nullable. In
/// composition a connection among the entries fixes the length of a list.
#[test]
fn an_open_result_does_not_make_the_collection_nullable() {
    let pairs = "list<tuple<i64, f64>>";
    for (chosen, entries, now, late) in [
        ("1.5", "{1: chosen, 2: lost(1)}", "dict<i64, f64>", None),
        ("1.5", "{1: lost(1), 2: chosen}", "dict<i64, f64>", None),
        (
            "1.5",
            "{1: lost(1), 2: chosen, 3: null}",
            "dict<i64, f64?>",
            None,
        ),
        (
            "1.5",
            "[chosen, lost(1)]",
            "list<f64>",
            Some("list<f64, 2>"),
        ),
        (
            "1.5",
            "[lost(1), chosen]",
            "list<f64>",
            Some("list<f64, 2>"),
        ),
        (
            "1.5",
            "[lost(1), chosen, null]",
            "list<f64?>",
            Some("list<f64?, 3>"),
        ),
        ("1", "{lost(1), chosen}", "set<i64>", None),
        // The call is in an entry that takes its type from its place whole.
        (
            "1.5",
            "[(1, lost(1)), (2, chosen)]",
            pairs,
            Some("list<tuple<i64, f64>, 2>"),
        ),
        (
            "1.5",
            "[(2, chosen), (1, lost(1))]",
            pairs,
            Some("list<tuple<i64, f64>, 2>"),
        ),
        (
            "1.5",
            "[[lost(1)], [chosen]]",
            "list<list<f64>>",
            Some("list<list<f64, 1>, 2>"),
        ),
    ] {
        let statements = format!("let d = {entries}");
        let [direct, graph] = both_readings(&[(chosen, &statements)]);
        for checked in [&direct, &graph] {
            assert_eq!(checked.summary(), NONE, "{entries}\n{}", checked.report);
        }
        assert_collection(body(&direct, "direct_0"), entries, now);
        let instance = instance_called_by(&graph, body(&graph, "run_0"));
        assert_collection(&instance, entries, late.unwrap_or(now));
        assert_settled(&instance, entries);
    }
}

/// GEN-8, CTRL-13: replay still checks an incompatible generic argument
/// and a parameter that cannot be inferred from the result.
#[test]
fn a_late_place_keeps_independent_errors() {
    check(
        "const fn unused<V, W>(a: V) -> V => a",
        &[
            (
                "1.5",
                "same(chosen, unused(1))",
                &["type/generic.unresolved"],
            ),
            (
                "1.5",
                "same(mk(chosen), if true { mk(1.0) } else { mk(\"x\") })",
                MISMATCH,
            ),
        ],
    );
}

/// GEN-8, ERR-9 (#5188): the body reports the inner call, which waits for
/// nothing. The outer one waits, and its own open parameter is reported in the
/// instance, also where it is the same parameter of the same function.
#[test]
fn a_nested_call_does_not_hide_what_the_outer_one_leaves_open() {
    for first in ["chosen", "id(chosen)", "{ id(chosen) }"] {
        for (inner, left) in [("pair", "W"), ("other", "X")] {
            let checked = super::late_graph_body(
                "const fn pair<V, U, W>(a: V, b: U) -> V => a\n\
                 const fn other<V, U, X>(a: V, b: U) -> V => a\n\
                 const fn id<T>(x: T) -> T => x",
                "1.5",
                "bool",
                &format!("let y = pair({first}, {inner}(1, 1))\nreturn true"),
            );
            let mut found: Vec<_> = (checked.findings.iter())
                .map(|finding| (finding.code.as_str(), finding.primary.as_str()))
                .collect();
            found.sort_unstable();
            // No argument of `pair` names `W`, whatever became of the inner
            // call, and also where another argument still waits (#5218).
            let code = "type/generic.unresolved";
            assert_eq!(
                found,
                [(code, inner), (code, "wrapper(1)")],
                "{first}\n{}",
                checked.report
            );
            for name in [left, "W"] {
                let message = format!("leaves `{name}` unresolved");
                assert!(checked.report.contains(&message), "{}", checked.report);
            }
        }
    }
}

/// GEN-2, EXPR-5, EXPR-9 (#2977): a generic call in a constructor's field, or
/// among a dictionary's values, is read in the place that settles late, alone
/// and inside what passes its place on.
#[test]
fn a_settled_place_reaches_a_field_and_a_dictionary_value() {
    let cases = [
        // GEN-2e: the struct's order decides, not the order written.
        ("1.5", "let a = Two(first: chosen, second: id(1))"),
        ("1.5", "let a = Two(second: id(1), first: chosen)"),
        ("1.5", "let a = Two(first: mk(chosen), second: mk(1))"),
        ("1.5", "let a = Two(first: (chosen, 1), second: (id(1), 2))"),
        ("1.5", "let a = Two(first: {1: chosen}, second: {1: id(1)})"),
        ("1.5", "let a = Listed(first: chosen, rest: [id(1)])"),
        (
            "1.5",
            "let a = Two(first: chosen, second: {\nlet one = 1\nid(one + 1)\n})",
        ),
        ("1.5", "let b = {1: chosen, 2: id(1)}"),
        ("1.5", "let b = {1: id(1), 2: chosen}"),
        ("1.5", "let b = {1: 1, 2: chosen, 3: id(id(1) + 2)}"),
        ("1.5", "let b = {1: mk(chosen), 2: mk(1), 3: Box(val: 2)}"),
        ("1.5", "let b = {1: (chosen, 1), 2: (id(1), id(2))}"),
        ("1.5", "let b = {1: {1: chosen}, 2: {1: id(1)}}"),
        (
            "1.5",
            "let b = {1: chosen, 2: if true { 1 } else { id(2) }}",
        ),
        (
            "1.5",
            "let b = {1: Two(first: chosen, second: id(1)), 2: Two(first: id(1), second: 2)}",
        ),
        // ERR-12, EXPR-34: what a test proved still holds as it is read again.
        (
            "1.5",
            "if maybe != null {\nlet b = {1: (chosen, 1.0), 2: (id(1), id(maybe))}\n}",
        ),
        (
            "1.5",
            "if maybe != null {\n\
             let a = Two(first: (chosen, 1.0), second: (id(1), id(maybe)))\n}",
        ),
        (
            "1.5",
            "if shape is Square<ITEM> {\nlet b = {1: (chosen, 1), 2: (id(1), id(shape.side))}\n}",
        ),
        // GEN-8: what the call writes is read again too.
        ("1.5", "let b = {1: (chosen, 1), 2: (id(1), id<i64>(2))}"),
    ];
    let [direct, graph] = both_readings(&cases);
    assert_eq!(direct.summary(), NONE, "{}", direct.report);
    assert_eq!(graph.summary(), NONE, "{}", graph.report);
    for (index, (_, statements)) in cases.iter().enumerate() {
        let caller = body(&graph, &format!("run_{index}"));
        let instance = instance_called_by(&graph, caller);
        // CTRL-10: an `if` that is a statement, and its block, have no type.
        walk_statements(&instance.statements, &mut |value| {
            let ty = value.ty.to_string();
            let statement = matches!(
                value.kind,
                super::ExprKind::If { .. } | super::ExprKind::Block { .. }
            );
            assert!(
                statement || !ty.contains('_'),
                "{statements}: {ty} in {:?}",
                value.kind
            );
        });
    }
}

/// GEN-2b, EXPR-5, EXPR-9 (#2977): the settled place decides the generic
/// arguments of the call as the direct reading has it, also where the type
/// that the call has alone would fit there.
#[test]
fn a_settled_place_decides_the_arguments_of_a_call_that_fits_it() {
    let cases = [
        ("as_base()", "let b = {1: chosen, 2: id(Child(count: 2))}"),
        (
            "as_base()",
            "let b = {1: (chosen, 1), 2: (id(Child(count: 2)), id(1))}",
        ),
        (
            "as_base()",
            "let a = Two(first: chosen, second: id(Child(count: 2)))",
        ),
        // GEN-1c: a struct at a bare parameter is read alone, to widen it.
        ("as_base()", "let a = same(chosen, id(Child(count: 2)))"),
        ("as_base()", "let a = same(id(Child(count: 2)), chosen)"),
        (
            "as_base()",
            "let a = Two(first: id(Child(count: 2)), second: chosen)",
        ),
        (
            "as_base()",
            "let a = Two(first: (chosen, 1), second: (id(Child(count: 2)), 1))",
        ),
        (
            "as_base()",
            "let a = Two<Base>(first: chosen, second: id(Child(count: 2)))",
        ),
        // CTRL-10: a block with state in any argument has each one read in its
        // place alone, wherever the block stands.
        (
            "as_base()",
            "let a = three(chosen, id(Child(count: 2)), {\nvar n = 1\nn = 2\nas_base()\n})",
        ),
        (
            "as_base()",
            "let a = three({\nvar n = 1\nn = 2\nas_base()\n}, id(Child(count: 2)), chosen)",
        ),
        (
            "as_base()",
            "let a = three(id(Child(count: 2)), chosen, id({\nvar n = 1\nn = 2\nas_base()\n}))",
        ),
        (
            "as_base()",
            "let a = Three(a: chosen, b: id(Child(count: 2)), c: {\n\
             var n = 1\nn = 2\nas_base()\n})",
        ),
        ("1.5", "let b = {1: chosen, 2: null, 3: id(2.5)}"),
        ("1.5", "let b = {1: chosen, 2: id(1), 3: id<f64>(2)}"),
        // GEN-8: what the call writes is kept.
        (
            "as_base()",
            "let b = {1: chosen, 2: id<Child>(Child(count: 2))}",
        ),
        (
            "as_base()",
            "let one = 1\nlet b = {1: chosen, 2: id<Child>(Child(count: id(one) + 1))}",
        ),
    ];
    let [direct, graph] = both_readings(&cases);
    assert_eq!(direct.summary(), NONE, "{}", direct.report);
    assert_eq!(graph.summary(), NONE, "{}", graph.report);
    let calls = |checked: &super::Checked, read: &Body| {
        let mut calls = super::called(checked, read);
        calls.retain(|call| call.starts_with("id("));
        calls
    };
    for (index, (_, statements)) in cases.iter().enumerate() {
        let early = calls(&direct, body(&direct, &format!("direct_{index}")));
        let caller = body(&graph, &format!("run_{index}"));
        let late = calls(&graph, &instance_called_by(&graph, caller));
        assert!(!early.is_empty(), "{statements}");
        assert_eq!(late, early, "{statements}");
    }
}

/// EXPR-9, TYPE-1, ERR-9 (#4707): the settled key type reaches the generic
/// call. Only the unstable key is reported, in either order.
#[test]
fn a_generic_key_beside_a_late_float_is_judged_as_in_a_direct_dictionary() {
    let cases = [
        ("1.5", "let b = {chosen: 1, id(1): 2}"),
        ("1.5", "let b = {id(1): 1, chosen: 2}"),
        ("1.5", "let b = {chosen: chosen, id(1): id(2)}"),
    ];
    for case in cases {
        for checked in both_readings(&[case]) {
            assert_eq!(
                call_codes(&checked),
                ["type/key.unstable"],
                "{}",
                checked.report
            );
        }
    }
}

/// EXPR-5, EXPR-9, ERR-9 (#2977): one that does not fit the settled place
/// either is reported once, as the direct reading reports it.
#[test]
fn a_field_or_a_dictionary_entry_that_never_fits_is_reported_once() {
    let cases = [
        ("\"a\"", "let a = Two(first: chosen, second: id(1))"),
        ("1.5", "let a = Two(first: id(1), second: chosen)"),
        ("1", "let a = Two(first: chosen, second: id(1.5))"),
        ("\"a\"", "let b = {1: chosen, 2: id(1)}"),
        ("\"a\"", "let b = {chosen: 1, id(1): 2}"),
        ("1.5", "let b = {1: chosen, 2: mk(1)}"),
        ("1.5", "let b = {1: chosen, 2: id<i64>(1)}"),
    ];
    for checked in both_readings(&cases) {
        let codes = call_codes(&checked);
        assert_eq!(codes, [MISMATCH[0]; 7], "{}", checked.report);
    }
}

/// GEN-2b.6, GEN-7, TYPE-10: the instance uses the same nested parent
/// evidence as a direct call, even with another open parameter.
#[test]
fn a_late_list_can_supply_a_parent() {
    check(
        "const fn choose<V>(a: V, b: list<V>) -> bool => true\n\
         const fn both<V, W>(a: V, b: tuple<list<V>, W>) -> bool => true\n\
         const fn repeated<V>(a: V, b: tuple<V, list<V>>) -> bool => true",
        &[
            ("[as_base()]", "choose(Child(count: 1), chosen)", &[]),
            ("([as_base()], 2)", "both(Child(count: 1), chosen)", &[]),
            (
                "[as_base()]",
                "repeated(Child(count: 1), (Child(count: 2), chosen))",
                &[],
            ),
            // GEN-2b.7: a sibling cannot widen Child to a common parent.
            (
                "[Other(count: 3)]",
                "repeated(Child(count: 1), (Child(count: 2), chosen))",
                MISMATCH,
            ),
        ],
    );
}

/// GEN-2b.6, GEN-7, GEN-10: the parent is visible only after the last
/// argument fixes the first pack's width. Check both direct and late calls.
#[test]
fn a_later_pack_width_exposes_a_parent() {
    check(
        "const fn split<T, ...Us, ...Vs>(a: T, b: tuple<...Us, list<T>, ...Vs>, c: tuple<...Us>) -> bool => true",
        &[(
            "(1, [as_base()], true)",
            "split(Child(count: 1), chosen, (1,))",
            &[],
        )],
    );
}

/// GEN-2b.6, GEN-7: the first tuple entry widens Round to Solid.
/// The second still has to settle and widens Solid to Shape in replay.
#[test]
fn a_partial_tuple_can_widen_the_same_parameter_twice() {
    check(
        "abstract struct Shape { id: i64 }\n\
         abstract struct Solid : Shape {}\n\
         struct Round : Solid {}\n\
         const fn as_solid() -> Solid => Round(id: 1)\n\
         const fn as_shape() -> Shape => Round(id: 2)\n\
         const fn repeated<V>(a: V, b: tuple<V, list<V>>) -> bool => true",
        &[(
            "[as_shape()]",
            "repeated(Round(id: 0), (as_solid(), chosen))",
            &[],
        )],
    );
}

/// GEN-2, EXPR-5, EXPR-9 (#5277): the settled place reaches an operator's call
/// beside it through the operand that reads by its place.
#[test]
fn a_settled_place_reaches_an_operand_of_a_symbol() {
    let cases = [
        ("1.5", "let a = Two(first: chosen, second: id(1) + 2)"),
        ("1.5", "let b = {1: chosen, 2: id(1) + 2}"),
        ("1.5", "let c = same(chosen, id(1) + 2)"),
        // What the operands have alone stays where it is the settled type.
        ("1", "let a = Two(first: chosen, second: id(1) + 2)"),
        ("true", "let a = Two(first: chosen, second: id(1) == 2)"),
    ];
    for checked in both_readings(&cases) {
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
    }
}

/// GEN-2, EXPR-5, ERR-9 (#5277): an operator's call beside a settled place is
/// accepted or rejected in the graph as it is directly, and reported once.
#[test]
fn an_operand_in_a_settled_place_is_judged_as_in_a_direct_reading() {
    check(
        "operator plus<V>(a: V, b: V) -> V\n\
         impl const fn plus(a: i64, b: i64) -> i64 => a\n\
         impl const fn plus(a: f64, b: f64) -> f64 => a\n",
        &[
            ("1.5", "same(chosen, id(1) + 2)", &[]),
            ("1.5", "same(chosen, 2 + id(1))", &[]),
            ("1.5", "same(chosen, plus(id(1), 2))", &[]),
            // GEN-5: no candidate gives the type that the place asks for.
            ("1.5", "same(chosen, -id(1))", NO_CANDIDATE),
            ("\"a\"", "same(chosen, -id(1))", NO_CANDIDATE),
            ("\"a\"", "same(chosen, id(1) + 2)", NO_CANDIDATE),
        ],
    );
}

/// GEN-2, EXPR-5, EXPR-9 (#5298): in a dictionary inside another, the type of the
/// column reaches the calls inside an entry, also where the entry has that type
/// alone.
#[test]
fn a_nested_column_decides_the_calls_inside_its_entries() {
    for (chosen, ty) in [("1.5", "f64"), ("1", "i64")] {
        let statement = "let d = {1: {1: mk(chosen), 2: mk(id(1))}}";
        let [direct, graph] = both_readings(&[(chosen, statement)]);
        for checked in [&direct, &graph] {
            assert_eq!(checked.summary(), NONE, "{chosen}\n{}", checked.report);
        }
        let instance = instance_called_by(&graph, body(&graph, "run_0"));
        for (checked, read) in [(&direct, body(&direct, "direct_0")), (&graph, &instance)] {
            assert_dictionary(read, chosen, &format!("dict<i64, dict<i64, Box<{ty}>>>"));
            let mut calls = super::called(checked, read);
            calls.retain(|call| call.starts_with("mk(") || call.starts_with("id("));
            calls.sort();
            let [id, mk] = ["id", "mk"].map(|name| format!("{name}(V) <{ty}>"));
            assert_eq!(calls, [id, mk.clone(), mk], "{chosen}");
        }
    }
}
