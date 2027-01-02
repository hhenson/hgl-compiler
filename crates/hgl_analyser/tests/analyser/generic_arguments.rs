//! GEN-1, GEN-2, GEN-13: what a call's arguments say a generic parameter
//! is, and what may not stand for one (#2668).

use crate::common;

use common::{body, module};
use hgl_analyser::Type;
use hgl_analyser::hir::{Node, walk_statement_nodes};

/// GEN-1a: all declared positions constrain the bound type. A temporal
/// input may bind a connection whose type another position rejects.
#[test]
fn temporal_generic_calls_check_ordinary_and_ref_positions() {
    let checked = module(
        "struct Quote { bid: f64 }
fn configured<T>(x: T, const y: T? = null) -> i64 { when { return 1 } }
fn collected<T>(x: T, const y: list<T> = []) -> i64 { when { return 1 } }
fn nested<T>(x: T, y: atomic<T>) -> i64 { when { return 1 } }
fn set_option<T>(x: T, y: set<T>? = null) -> i64 { when { return 1 } }
fn marked<T>(ref a: T) -> i64 { when { return 1 } }
fn ordinary(x: i64) -> i64 => configured(x)
fn optional(x: rolling_window<f64, 3>) -> i64 => configured(x)
fn collection(x: rolling_window<f64, 3>) -> i64 => collected(x)
fn const_signal(x: signal) -> i64 => configured(x)
fn atomic_payload(y: atomic<Quote>) -> i64 => nested(y, y)
fn set_signal(x: signal) -> i64 => set_option(x)
fn ref_window(x: rolling_window<f64, 3>) -> i64 => marked(x)
fn ref_signal(x: signal) -> i64 => marked(x)",
    );
    let codes: Vec<_> = checked
        .judging()
        .map(|finding| (finding.code.as_str(), finding.rule))
        .collect();
    assert_eq!(
        codes,
        [
            ("type/type.not_ordinary", "GEN-1a, FN-1"),
            ("type/type.not_ordinary", "GEN-1a, FN-1"),
            ("type/type.not_ordinary", "GEN-1a, FN-1"),
            ("type/type.not_ordinary", "GEN-1a, TYPE-9"),
            ("type/type.not_ordinary", "GEN-1a, TYPE-9"),
            ("function-kind/ref.position", "FN-16"),
            ("function-kind/ref.position", "FN-16"),
        ],
        "{}",
        checked.report,
    );
}

/// GEN-2a, GEN-3, ERR-9: each bad application supplies no type to later
/// checks, so the original diagnostic suffices for a TST-13 annotation.
#[test]
fn rejected_struct_applications_do_not_supply_types_to_later_checks() {
    let checked = module(
        "struct Two<A, B> {
    a: A
    b: B
}
struct Number<T> requires T in {i64, f64} { v: T }
const fn value_of<T>(n: Number<T>) -> T requires T in {i64, f64} => n.v
const fn short(x: Two<i64, i64>) -> i64 {
    let z: Two<i64> = x
    return 1
}
const fn unmet() -> str {
    let n = Number(v: \"a\")
    let alias = { n }
    return value_of(alias)
}",
    );
    let codes: Vec<_> = checked
        .judging()
        .map(|finding| finding.code.as_str())
        .collect();
    assert_eq!(
        codes,
        ["type/generic.argument_count", "constraint/requires.unmet"],
        "{}",
        checked.report,
    );
}

/// EXPR-9: the type of a parameter or a field selects what brackets make,
/// "whether or not its element types are bound", and "the entries say what
/// `T`, `K` and `V` are, as a list's do (GEN-2)" (#1317, #1318).
#[test]
fn brackets_bind_the_generics_of_a_set_and_a_dictionary() {
    let shared = concat!(
        "struct Bag<T> { values: set<T> }\n",
        "struct Book<K, V> { entries: dict<K, V> }\n",
        "struct Nest<T> { values: list<set<T>> }\n",
        "const fn members<T>(values: set<T>) -> i64 => 1\n",
        "const fn entries<K, V>(values: dict<K, V>) -> i64 => 2\n",
        "const fn listed<T>(values: list<T>) -> i64 => 3\n",
        "const fn optional<T>(values: set<T>?) -> i64 => 4\n",
        "const fn deep<K, T>(values: dict<K, set<T>>) -> i64 => 5\n",
        "const fn beside<T>(values: tuple<set<T>, T>) -> i64 => 6\n",
        "const fn bare<C>(values: C) -> C => values\n",
    );
    let accepted = module(&format!(
        "{shared}{}",
        concat!(
            "const fn bag(x: i64) -> set<i64> {\n",
            "    let made = Bag(values: {x, 2})\n",
            "    return made.values\n",
            "}\n",
            "const fn book(x: i64) -> dict<str, i64> {\n",
            "    let made = Book(entries: {\"a\": x})\n",
            "    return made.entries\n",
            "}\n",
            "const fn nest() -> set<i64> {\n",
            "    let made = Nest(values: [{1, 2}, {3,}])\n",
            "    return made.values[0]\n",
            "}\n",
            "const fn calls(x: i64) -> i64 =>\n",
            "    members({1, 2}) + members(({x,})) + entries({\"a\": x}) + listed([\"a\": x])\n",
            "const fn within(x: i64) -> i64 =>\n",
            "    optional({x,}) + deep({\"a\": {1, 2}}) + beside(({1, 2}, 3))\n",
            "const fn branches(c: bool) -> i64 => members(if c { {1,} } else { {2,} })\n",
            "const fn is_list() -> list<i64> => bare([1, 2])\n",
            "fn graph(x: i64) -> i64 => members({1, 2}) + entries({\"a\": 1}) + x\n",
            "test operand { assert members({1, 2}) == 1 }\n",
        )
    ));
    assert_eq!(accepted.summary(), [""; 0], "{}", accepted.report);

    let rejected = module(&format!(
        "{shared}{}",
        concat!(
            "const fn bag() -> set<str> {\n",
            "    let made = Bag(values: {1, 2})\n",
            "    return made.values\n",
            "}\n",
            "const fn book() -> dict<i64, bool> {\n",
            "    let made = Book(entries: {\"a\": 1})\n",
            "    return made.entries\n",
            "}\n",
            "const fn nest() -> set<str> {\n",
            "    let made = Nest(values: [{1, 2}])\n",
            "    return made.values[0]\n",
            "}\n",
            "const fn twice() -> i64 => members({1, 1})\n",
            "const fn again() -> i64 => entries({\"a\": 1, \"a\": 2})\n",
            "const fn pairs() -> i64 => members([\"a\": 1])\n",
            "const fn tuples() -> i64 => entries([(\"a\", 1)])\n",
            "const fn unknown() -> i64 => members({1, missing})\n",
            "const fn empty_set() -> i64 => members([])\n",
            "const fn empty_dict() -> i64 => entries({:})\n",
        )
    ));
    assert_eq!(
        rejected.summary(),
        [
            "m.hgl:14:12 type/type.mismatch EXPR-5",
            "m.hgl:18:12 type/type.mismatch EXPR-5",
            "m.hgl:22:12 type/type.mismatch EXPR-5",
            "m.hgl:24:40 type/set.duplicate_member EXPR-9",
            "m.hgl:25:45 type/dict.duplicate_key EXPR-9",
            "m.hgl:26:36 type/type.mismatch EXPR-5",
            "m.hgl:27:37 type/type.mismatch EXPR-5",
            "m.hgl:28:42 name/name.unknown UNIT-10",
            "m.hgl:29:40 type/sequence.context_type EXPR-9",
            "m.hgl:30:41 type/sequence.context_type EXPR-9",
        ],
        "{}",
        rejected.report
    );
}

/// EXPR-9, GEN-8: an empty sequence that leaves a generic open rejects
/// wherever the call stands, an operand's place among them: that place
/// says nothing of a parameter the result does not name (#729).
#[test]
fn an_empty_list_in_an_operand_leaves_no_generic_open() {
    let checked = module(concat!(
        "const fn in_list<T>(values: list<T>) -> i64 => 1\n",
        "const fn in_pack<...Ts>(values: list<tuple<...Ts>>) -> i64 => 1\n",
        "const fn beside<T>(values: list<T>, other: T) -> i64 => 1\n",
        "const fn apart<K, T>(keys: list<K>, other: T) -> T => other\n",
        "const fn first<T>(values: list<T>, other: T) -> T => other\n",
        "test bad {\n",
        "    assert in_list([]) == 1\n",
        "    assert in_pack([]) == 1\n",
        "    assert 1 == in_list([])\n",
        "    assert apart([], 1) == 1\n",
        "}\n",
        "test good {\n",
        "    assert in_list<i64>([]) == 1\n",
        "    assert beside([], 1) == 1\n",
        "    assert first([], 1) == 1\n",
        "    assert in_list([1]) == 1\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:20 type/sequence.context_type EXPR-9",
            "m.hgl:9:20 type/sequence.context_type EXPR-9",
            "m.hgl:10:25 type/sequence.context_type EXPR-9",
            "m.hgl:11:18 type/sequence.context_type EXPR-9",
        ],
        "{}",
        checked.report
    );
}

/// GEN-1a: "Occurrence requirements intersect", and an ordinary position
/// asks an ordinary value type (TYPE-12): the parameter and the result of a
/// `const fn`, given to a temporal function too, are such positions, and a
/// window and an `atomic` are no such types (#1359, #1360). A `delta<T>`
/// asks what TYPE-16 asks.
#[test]
fn an_ordinary_position_takes_no_window_and_no_atomic() {
    let shared = concat!(
        "struct Quote { bid: f64 }\n",
        "struct Change<T> { value: i64\n    change: delta<T> }\n",
        "fn applied<T>(f: const fn(T) -> T, x: T) -> T => f(x)\n",
        "fn passed<T>(x: T) -> T => x\n",
        "const fn kept<T>(x: T) -> T => x\n",
        "const fn published<T>(change: delta<T>) -> delta<T> => change\n",
        "const fn changed<T>(change: Change<T>) -> i64 => change.value\n",
    );
    let accepted = module(&format!(
        "{shared}{}",
        concat!(
            "fn plain(x: i64) -> i64 => applied(fn(v) => v, x)\n",
            "fn window(w: rolling_window<f64, 5>) -> rolling_window<f64, 5> => passed(w)\n",
            "fn whole(q: atomic<Quote>) -> atomic<Quote> => passed<atomic<Quote>>(q)\n",
            "fn payload(q: atomic<Quote>) -> Quote => kept<Quote>(q)\n",
            "const fn change(c: delta<atomic<Quote>>) -> delta<atomic<Quote>> =>\n",
            "    published<atomic<Quote>>(c)\n",
            "fn field(c: Change<atomic<Quote>>) -> i64 { when all_valid(c) { return changed(c) } }\n",
        )
    ));
    assert_eq!(accepted.summary(), [""; 0], "{}", accepted.report);

    let rejected = module(&format!(
        "{shared}{}",
        concat!(
            "fn window(w: rolling_window<f64, 5>) -> rolling_window<f64, 5> =>\n",
            "    applied(fn(v) => v, w)\n",
            "fn wrapped(q: atomic<Quote>) -> atomic<Quote> => applied(fn(v) => v, q)\n",
            "fn written(q: atomic<Quote>) -> atomic<Quote> => kept<atomic<Quote>>(q)\n",
        )
    ));
    assert_eq!(
        rejected.summary(),
        [
            "m.hgl:11:5 type/type.not_ordinary FN-1",
            "m.hgl:12:50 type/type.not_ordinary FN-1",
            "m.hgl:13:50 type/type.not_ordinary FN-1",
        ],
        "{}",
        rejected.report
    );
}

/// GEN-13a: a constraint says a parameter's kind: a membership in a set of
/// types, or an equality with one, makes it a type, and one with literals a
/// value. `X == X` holds of either and says nothing (#1369).
#[test]
fn a_constraint_says_the_kind_of_a_parameter() {
    let checked = module(concat!(
        "struct Row { v: i64 }\n",
        "const fn member<T>() -> bool requires T in {i64, f64} => true\n",
        "const fn equal<T>() -> bool requires T == Row => true\n",
        "const fn number<N>() -> bool requires N in {1, 2} => true\n",
        "const fn good() -> bool => member<i64>() && equal<Row>() && number<1>()\n",
        "const fn a() -> bool => member<1>()\n",
        "const fn b() -> bool => equal<1>()\n",
        "const fn c() -> bool => number<i64>()\n",
        "const fn both<X>(xs: list<i64, X>) -> bool requires X in {i64, f64} => true\n",
        "struct Crate<X> requires X == X { v: i64 }\n",
        "struct Told<X> requires X == X && X in {i64} { v: i64 }\n",
        "const fn reflexive<X>() -> bool requires X == X => true\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:32 type/generic.argument_kind GEN-14",
            "m.hgl:8:31 type/generic.argument_kind GEN-14",
            "m.hgl:9:32 type/generic.argument_kind GEN-14",
            "m.hgl:10:53 type/generic.kind_conflict GEN-13",
            "m.hgl:11:14 type/generic.kind_unresolved GEN-13",
        ],
        "{}",
        checked.report
    );
}

/// EXPR-9, CTRL-10, TYPE-14: brackets in a branch, a block or beside a
/// `null` say what the generics are too, whichever of them has the entries.
#[test]
fn brackets_beside_a_null_and_in_a_branch_bind_the_generics() {
    let checked = module(concat!(
        "const fn optional<T>(values: set<T>?) -> i64 => 1\n",
        "const fn nested<T>(values: list<set<T>?>) -> i64 => 1\n",
        "const fn sets<T>(values: list<set<T>>) -> i64 => 1\n",
        "const fn first(c: bool) -> i64 => optional(if c { {1,} } else { null })\n",
        "const fn second(c: bool) -> i64 => optional(if c { null } else { {1,} })\n",
        "const fn entries() -> i64 => nested([{1,}, null]) + nested([null, {1,}])\n",
        "const fn branches(c: bool) -> i64 => sets([if c { {1,} } else { {2,} }])\n",
        "const fn block() -> i64 => sets([{ {1,} }])\n",
    ));
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
}

/// GEN-5d, FN-6: a connection says a lifted function's parameter by the
/// value passed, "an `atomic<S>` as its S", at any depth but in a `delta`.
/// TYPE-9: an `atomic<U?>` may be the ordinary `U?`, so a body that writes
/// one is not rejected where it is declared. A struct membership can
/// prove that the `?` on an atomic input only marks omission (TYPE-14).
#[test]
fn an_atomic_given_to_a_lifted_function_says_its_payload() {
    let shared = concat!(
        "struct Quote { bid: f64 }\n",
        "const fn one<T>(x: T) -> i64 => 1\n",
        "const fn kept<T>(x: T) -> T => x\n",
        "const fn valued<T>(x: dict<str, T>) -> i64 => 1\n",
        "const fn plain(x: dict<str, Quote>) -> i64 => 1\n",
    );
    let accepted = module(&format!(
        "{shared}{}",
        concat!(
            "fn counted(q: atomic<Quote>) -> i64 => one(q)\n",
            "fn bound(q: atomic<Quote>) -> f64 {\n    let x = kept(q)\n    return x.bid\n}\n",
            "fn optional(q: atomic<Quote>) -> Quote? => kept(q)\n",
            "fn deep(q: dict<str, atomic<Quote>>) -> i64 => valued(q) + plain(q)\n",
            "fn outer<U>(q: atomic<U?>) -> atomic<U?> => kept<atomic<U?>>(q)\n",
            "fn made(x: i64?) -> i64? => outer<i64>(x)\n",
            "fn changed<U>(q: atomic<delta<U>>) -> atomic<delta<U>> => kept<atomic<delta<U>>>(q)\n",
            "struct Trade { size: i64 }\n",
            "const fn one_of<U>(x: U) -> i64 requires U in {Quote, Trade} => 1\n",
            "fn count<T>(x: atomic<T>?) -> i64 requires T in {Quote, Trade} => one_of(x)\n",
            "fn count_quote(x: atomic<Quote>) -> i64 => count(x)\n",
            "fn count_trade(x: atomic<Trade>) -> i64 => count(x)\n",
        )
    ));
    assert_eq!(accepted.summary(), [""; 0], "{}", accepted.report);

    let rejected = module(&format!(
        "{shared}{}",
        "fn placed(q: atomic<Quote>) -> atomic<Quote> => kept(q)\n"
    ));
    assert_eq!(
        rejected.summary(),
        ["m.hgl:7:49 type/type.not_ordinary FN-1"],
        "{}",
        rejected.report
    );
}

/// GEN-1a: each ordinary position holds, whatever type it stands in: a
/// set's element, a dictionary's key, a result, a `const fn`'s input, and a
/// struct's argument where a field has the parameter outside a `delta`.
#[test]
fn no_position_hides_an_atomic() {
    let checked = module(concat!(
        "struct Quote { bid: f64 }\n",
        "struct Both<T> { value: T\n    change: delta<T> }\n",
        "struct Only<T> { value: i64\n    change: delta<T> }\n",
        "struct Hold<T> { both: Both<T> }\n",
        "struct Tree<T> { value: T\n    next: Tree<T>? }\n",
        "const fn member<T>(x: set<T>) -> i64 => 1\n",
        "const fn key<K>(x: dict<K, i64>) -> i64 => 1\n",
        "const fn success<T>(x: result<T, error>) -> i64 => 1\n",
        "const fn input<T>(x: const fn(T) -> i64) -> i64 => 1\n",
        "const fn both<T>(x: Both<T>?) -> i64 => 1\n",
        "const fn only<T>(x: Only<T>?) -> i64 => 1\n",
        "const fn hold<T>(x: Hold<T>?) -> i64 => 1\n",
        "const fn tree<T>(x: Tree<T>?) -> i64 => 1\n",
        "fn good() -> i64 => only<atomic<Quote>>(null)\n",
        "fn a() -> i64 => member<atomic<Quote>>({,})\n",
        "fn b() -> i64 => key<atomic<Quote>>({:})\n",
        "fn c() -> i64 => success<atomic<Quote>>(err(error(message: \"e\")))\n",
        "fn d() -> i64 => input<atomic<Quote>>(fn(v) => 1)\n",
        "fn e() -> i64 => both<atomic<Quote>>(null)\n",
        "fn f() -> i64 => hold<atomic<Quote>>(null)\n",
        "fn g() -> i64 => tree<list<atomic<Quote>>>(null)\n",
    ));
    let lines = [19, 20, 21, 22, 23, 24, 25];
    assert_eq!(
        checked.summary(),
        lines.map(|line| format!("m.hgl:{line}:18 type/type.not_ordinary FN-1")),
        "{}",
        checked.report
    );
}

/// GEN-13a: an equality carries a type's evidence from one parameter to the
/// other, in either order. TYPE-18: a value may itself be a type, so an
/// equality with one does not make a default's parameter conflict.
#[test]
fn an_equality_carries_the_kind_of_a_parameter() {
    let checked = module(concat!(
        "const fn same<T, U>(x: T) -> bool requires U == T => true\n",
        "const fn chain<A, B, C>(xs: list<i64, C>) -> bool\n",
        "    requires A == B && B in {i64} && C == A => true\n",
        "const fn held<U>(x: Type = U) -> i64 requires U == i64 => 1\n",
        "const fn a() -> bool => same<i64, i64>(1)\n",
        "const fn b() -> bool => same<i64, 1>(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:38 type/generic.kind_conflict GEN-13",
            "m.hgl:7:35 type/generic.argument_kind GEN-14",
        ],
        "{}",
        checked.report
    );
}

/// TYPE-11, ERR-14: the `atomic` in a `delta<atomic<V>>` is no payload a
/// lifted function reads, so a window's `delta_value` given to a nullable
/// parameter is read there as any other is, and one that is a value already
/// is marked as taken where a `T?` is (TYPE-14).
#[test]
fn a_delta_of_an_atomic_is_given_as_any_delta() {
    let checked = module(concat!(
        "const fn optional(d: delta<atomic<list<i64>?>>?) -> i64 => 1\n",
        "fn timed(w: rolling_window<list<i64>?, 3s, 1s>) -> i64 {\n",
        "    when modified(w) { return optional(delta_value(w)) }\n",
        "}\n",
        "const fn relay(d: delta<atomic<list<i64>?>>) -> i64 => optional(d)\n",
    ));
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
    let mut widened = Vec::new();
    walk_statement_nodes(&body(&checked, "relay").statements, &mut |node| {
        if let Node::Expression(value) = node
            && matches!(value.ty, Type::Delta(_))
        {
            widened.push(value.widened);
        }
    });
    assert_eq!(widened, [true]);
}

/// GEN-1a, TYPE-16: a parameter a struct has only inside a `delta`, through
/// the argument of another struct too, takes an `atomic`. One it has outside
/// as well, at any such depth, takes none.
#[test]
fn a_delta_in_a_nested_struct_takes_an_atomic() {
    let checked = module(concat!(
        "struct Quote { bid: f64 }\n",
        "struct Box<U> { value: U }\n",
        "struct Only<U> { change: delta<U> }\n",
        "struct Snap<T> { change: Box<delta<T>> }\n",
        "struct Wrapped<T> { inner: Box<Only<T>> }\n",
        "struct Chain<T> { change: delta<T>\n    next: Chain<T>? }\n",
        "struct Deep<T> { inner: Box<Box<T>> }\n",
        "struct Late<T> { next: Late<T>?\n    value: Box<T> }\n",
        "const fn snap<T>(s: Snap<T>) -> i64 => 1\n",
        "const fn wrapped<T>(s: Wrapped<T>) -> i64 => 1\n",
        "const fn chain<T>(s: Chain<T>?) -> i64 => 1\n",
        "const fn deep<T>(s: Deep<T>?) -> i64 => 1\n",
        "const fn late<T>(s: Late<T>?) -> i64 => 1\n",
        "fn a(s: Snap<atomic<Quote>>) -> i64 => snap<atomic<Quote>>(s)\n",
        "fn b(s: Snap<atomic<Quote>>) -> i64 => snap(s)\n",
        "fn c(s: Wrapped<atomic<Quote>>) -> i64 => wrapped<atomic<Quote>>(s)\n",
        "fn d() -> i64 => chain<atomic<Quote>>(null)\n",
        "fn e() -> i64 => deep<atomic<Quote>>(null)\n",
        "fn f() -> i64 => late<atomic<Quote>>(null)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:21:18 type/type.not_ordinary FN-1",
            "m.hgl:22:18 type/type.not_ordinary FN-1",
        ],
        "{}",
        checked.report
    );
}

/// GEN-13: constraints that make a parameter a value and a type conflict,
/// whichever is written first.
#[test]
fn the_order_of_two_constraints_says_nothing() {
    let checked = module(concat!(
        "const fn a<N>() -> bool requires N in {1, 2} && N in {i64, f64} => true\n",
        "const fn b<N>() -> bool requires N in {i64, f64} && N in {1, 2} => true\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:49 type/generic.kind_conflict GEN-13",
            "m.hgl:3:53 type/generic.kind_conflict GEN-13",
        ],
        "{}",
        checked.report
    );
}

/// GEN-13a/b, TYPE-18: an exact query excludes descriptors even
/// when the default or forwarded slot would accept one.
#[test]
fn any_settles_value_kind_evidence() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Pick<X, N> requires X in {i64, N} && type(N) == any { v: i64 } #! type/generic.kind_unresolved GEN-13
const fn bad_query<U>() -> i64 requires type(U) == any && U in {i64, f64} => 1 #! type/generic.kind_conflict GEN-13
const fn bad_default<U>(x: any = U) -> i64 requires type(U) == any && U in {i64, f64} => 1 #! type/generic.kind_conflict GEN-13
struct AnySlot<const K: any> { v: i64 }
struct BadSlot<U> requires U == i64 && type(U) == any { s: AnySlot<U> } #! type/generic.kind_conflict GEN-13
const fn optional<U>(x: any? = U) -> i64 requires type(U) == any? && U in {i64, f64} => 1 #! type/generic.kind_conflict GEN-13
"#,
    )]);
}

/// TYPE-8, TYPE-18, GEN-5d: a default boxes a descriptor without
/// changing the type of the value parameter that supplies it.
#[test]
fn any_default_boxes_a_type_descriptor() {
    let checked = module(concat!(
        "const fn held<U>(x: any = U) -> i64 requires type(U) == Type && U == i64 => 1\n",
        "const fn use_held() -> i64 => held<type(1)>()\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// GEN-13a, GEN-5d, TYPE-8: the destination alone leaves a descriptor
/// possible for both defaults and forwarded value parameters.
#[test]
fn any_destinations_allow_descriptors() {
    let checked = module(concat!(
        "const fn defaulted<U>(x: any = U) -> i64 requires U in {i64, f64} => 1\n",
        "const fn optional<U>(x: any? = U) -> i64 requires U in {i64, f64} => 1\n",
        "struct AnySlot<const K: any> { v: i64 }\n",
        "struct Forward<U> requires U == i64 { s: AnySlot<U> }\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// GEN-13a, EXPR-5: a struct argument in the signature gives an
/// unmarked value parameter its expected type at a call.
#[test]
fn written_value_arguments_fit_their_places_in_the_signature() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Held<T, const n: T> { v: T }
const fn plain<N>() -> Held<i64, N> => Held<i64, N>(v: 1)
const fn good() -> i64 => plain<1>().v
const fn bad() -> i64 => plain<"bad">().v #! type/type.mismatch EXPR-5
feed sample<T, N>() -> Held<T, N>
fn good_feed() -> i64 => sample<i64, 1>().v
fn bad_feed() -> i64 => sample<i64, "bad">().v #! type/type.mismatch EXPR-5
"#,
    )]);
}

/// GEN-2, EXPR-9: empty brackets leave nested collection types to the
/// nonempty branches or entries beside them, in either order.
#[test]
fn empty_brackets_leave_nested_collection_inference_to_their_siblings() {
    let checked = module(concat!(
        "const fn deep<K, T>(values: dict<K, set<T>>) -> i64 => 5\n",
        "const fn deep_list<T>(values: list<dict<str, set<T>>>) -> i64 => 6\n",
        "const fn first(c: bool) -> i64 => deep(if c { [] } else { {\"a\": {1, 2}} })\n",
        "const fn last(c: bool) -> i64 => deep(if c { {\"a\": {1, 2}} } else { [] })\n",
        "const fn entry_first() -> i64 => deep_list([[], {\"a\": {1, 2}}])\n",
        "const fn entry_last() -> i64 => deep_list([{\"a\": {1, 2}}, []])\n",
    ));
    // Each empty literal is the dictionary of its siblings, and warns (#4062).
    assert_eq!(
        checked.summary(),
        ["4:47", "5:69", "6:45", "7:59"]
            .map(|at| format!("m.hgl:{at} local:warning/sequence.braces_expected EXPR-9")),
        "{}",
        checked.report
    );
}

/// GEN-2, EXPR-9: the empty brace forms take nested collection types from
/// the branches or entries beside them as empty brackets do, in either order.
#[test]
fn empty_braces_leave_nested_collection_inference_to_their_siblings() {
    let checked = module(concat!(
        "const fn levels<K, T>(values: dict<K, set<T>>) -> i64 => 5\n",
        "const fn members<T>(values: set<T>) -> i64 => 6\n",
        "const fn many<K, T>(values: list<dict<K, set<T>>>) -> i64 => 7\n",
        "const fn groups<T>(values: list<set<T>>) -> i64 => 8\n",
        "const fn a(c: bool) -> i64 => levels(if c { {:} } else { {\"a\": {1, 2}} })\n",
        "const fn b(c: bool) -> i64 => levels(if c { {\"a\": {1, 2}} } else { {:} })\n",
        "const fn d(c: bool) -> i64 => members(if c { {,} } else { {1, 2} })\n",
        "const fn e(c: bool) -> i64 => members(if c { {1, 2} } else { {,} })\n",
        "const fn f(c: bool, n: bool) -> i64 => members(if c { {,} } else { if n { {,} } else { {1, 2} } })\n",
        "const fn g() -> i64 => many([{:}, {\"a\": {1, 2}}])\n",
        "const fn h() -> i64 => many([{\"a\": {1, 2}}, {:}])\n",
        "const fn i() -> i64 => groups([{,}, {1, 2}])\n",
        "const fn j() -> i64 => groups([{1, 2}, {,}])\n",
        "const fn k(c: bool) -> i64 {\n",
        "    let kept = if c { {,} } else { {1, 2} }\n",
        "    return members(kept)\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
}

/// GEN-2, EXPR-9: empty braces still reject where no branch gives a type,
/// and where the branch beside them is the other kind of collection.
#[test]
fn empty_braces_reject_where_no_branch_supplies_their_type() {
    let checked = module(concat!(
        "const fn levels<K, T>(values: dict<K, set<T>>) -> i64 => 5\n",
        "const fn members<T>(values: set<T>) -> i64 => 6\n",
        "const fn a(c: bool) -> i64 => levels(if c { {:} } else { {:} })\n",
        "const fn b(c: bool) -> i64 => members(if c { {,} } else { {,} })\n",
        "const fn d(c: bool) -> i64 => levels(if c { {,} } else { {\"a\": {1, 2}} })\n",
        "const fn e(c: bool) -> i64 => members(if c { {:} } else { {1, 2} })\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:45 type/sequence.context_type EXPR-9",
            "m.hgl:5:46 type/sequence.context_type EXPR-9",
            "m.hgl:5:59 type/sequence.context_type EXPR-9",
            "m.hgl:6:45 type/sequence.context_type EXPR-9",
            "m.hgl:7:46 type/sequence.context_type EXPR-9",
            "m.hgl:7:46 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-1a, FN-1, TYPE-12: type pack entries in a value function stand
/// in ordinary positions.
#[test]
fn a_value_function_pack_requires_ordinary_types() {
    let checked = module(concat!(
        "struct Quote { bid: f64 }\n",
        "const fn kept_pack<...Ts>(xs: ...Ts) -> i64 => 1\n",
        "const fn good() -> i64 => kept_pack<i64, str>(1, \"bid\")\n",
        "fn bad_pack(q: atomic<Quote>) -> i64 => kept_pack<atomic<Quote>>(q)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:41 type/type.not_ordinary FN-1"],
        "{}",
        checked.report
    );
}

/// CTRL-10, EXPR-9: a nested conditional can supply the type of an
/// empty sibling through its own nonempty arm.
#[test]
fn a_nested_conditional_supplies_an_empty_branch_type() {
    let checked = module(concat!(
        "const fn first(a: bool, b: bool) -> list<i64> {\n",
        "    let xs = if a { [] } else { if b { [] } else { [1] } }\n",
        "    return xs\n",
        "}\n",
        "const fn last(a: bool, b: bool) -> list<i64> {\n",
        "    let xs = if a { if b { [] } else { [1] } } else { [] }\n",
        "    return xs\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
}

/// GEN-1a, GEN-17: the call's constant key selects the reflected member
/// that stands in the ordinary signature. The temporal callback can hold
/// the atomic member itself.
#[test]
fn a_constant_key_selects_a_pack_member_in_an_ordinary_position() {
    let checked = module(concat!(
        "struct Quote { bid: f64 }\n",
        "fn read_quote(quote: atomic<Quote>, count: i64) -> i64 => count\n",
        "fn select<const K: str, ...Ps>(read: fn(...{Ps}) -> i64, apply: const fn(Ps[K]) -> i64) -> i64 => 1\n",
        "fn accepted() -> i64 => select<\"count\">(read_quote, fn(x) => 1)\n",
        "fn rejected() -> i64 => select<\"quote\">(read_quote, fn(x) => 1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:25 type/type.not_ordinary FN-1"],
        "{}",
        checked.report
    );
}

/// GEN-13a, EXPR-5: the signature's place controls compile-time arithmetic.
#[test]
fn a_signature_placement_contextualizes_constant_arithmetic() {
    let checked = module(concat!(
        "struct Held<T, const n: T> { v: T }\n",
        "feed real<N>() -> Held<f64, N>\n",
        "fn large() -> f64 => real<9223372036854775807 + 1>().v\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// GEN-2, GEN-13a: a named value can give an empty list its element type.
#[test]
fn a_signature_placement_infers_the_type_of_an_empty_input() {
    let checked = module(concat!(
        "struct Held<T, const n: T> { v: T }\n",
        "const fn pick<T, N>(x: list<T>) -> Held<T, N> => Held<T, N>(v: x[0])\n",
        "const fn read() -> i64 => pick(N: 1, x: []).v\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// GEN-13a, EXPR-5: one written value must fit every signature placement.
#[test]
fn all_signature_placements_are_checked() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Held<T, const n: T> { v: T }
struct Outer<T, N> { held: Held<T, N> }
feed both<T, U, N>() -> tuple<Outer<T, N>, Outer<U, N>>
fn good() -> tuple<Outer<i64, 1>, Outer<i64, 1>> => both<i64, i64, 1>()
fn bad() -> i64 {
    let pair = both<i64, str, 1>() #! type/type.mismatch EXPR-5
    return 1
}
"#,
    )]);
}

/// GEN-2, GEN-13a: either order of struct slots exposes the same bindings.
#[test]
fn any_signature_placement_can_infer_an_open_type() {
    let checked = module(concat!(
        "struct Held<T, const n: T> { v: T }\n",
        "feed left<N, T>() -> tuple<Held<i64, N>, Held<T, N>>\n",
        "feed right<N, T>() -> tuple<Held<T, N>, Held<i64, N>>\n",
        "fn use_both() -> i64 {\n",
        "    let a = left<1>()\n",
        "    let b = right<1>()\n",
        "    return 1\n",
        "}\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// CTRL-12, GEN-13a, EXPR-5: a field name is checked in every struct slot.
#[test]
fn a_field_name_must_fit_all_signature_placements() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Row { bid: str }
struct Held<T, const n: T> { v: T }
const fn both<T, U, N>() -> tuple<Held<T, N>, Held<U, N>>? => null
const fn scan(row: Row) {
    for field, value in row {
        let good = both<str, str, field>()
        let bad = both<str, i64, field>() #! type/type.mismatch EXPR-5
    }
}
"#,
    )]);
}

/// GEN-13a, EXPR-5: repeated paths through a recursive struct retain its slot type.
#[test]
fn shared_paths_to_recursive_structs_keep_the_value_placement() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Held<const n: i64> { v: i64 }
struct Leaf<N> { tail: Branch<N>? = null
    held: Held<N> }
struct Left<N> { leaf: Leaf<N>? = null }
struct Right<N> { leaf: Leaf<N>? = null }
struct Branch<N> { left: Left<N>? = null
    right: Right<N>? = null }
feed sample<N>() -> Branch<N>
fn read() -> Branch<1> => sample<1>()
fn bad() {
    let rejected = sample<"bad">() #! type/type.mismatch EXPR-5
}
"#,
    )]);
}

/// GEN-10, GEN-13a, EXPR-5: a symbolic placement cannot hide a fixed mismatch.
#[test]
fn a_symbolic_pack_placement_does_not_hide_a_fixed_slot() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Held<T, const n: T> { v: T }
const fn both<N, ...Ts>(tag: tuple<...Ts>) -> tuple<Held<tuple<...Ts>, N>, Held<i64, N>>? => null
const fn forward<const V: tuple<...Us>, ...Us>(tag: tuple<...Us>) -> bool {
    let rejected = both<V, ...Us>(tag) #! type/type.mismatch EXPR-5
    return true
}
const fn widened<N, ...Ts>(tag: tuple<...Ts>) -> tuple<Held<tuple<...Ts>, N>, Held<tuple<f64>, N>>? => null
const fn literal<...Us>(tag: tuple<...Us>) -> bool {
    let accepted = widened<(1,), ...Us>(tag)
    return true
}
const fn concrete() -> bool => literal((1.0,))
"#,
    )]);
}

/// GEN-1a, TYPE-14, TYPE-16a, FN-17: the `?` of a temporal callback's input
/// marks omission as that of a declaration's own does, and a `delta<V?>` of a
/// V that is no ordinary value type is a `delta<V>`. A `?` deeper in either
/// asks an ordinary value type.
#[test]
fn a_nullable_callback_input_or_delta_may_be_of_a_temporal_type() {
    let declared = "struct Quote { bid: f64 }
fn relay<T>(f: fn(T?) -> i64, x: T) -> i64 => f(x)
fn watch<T>(x: T, d: delta<T?>) -> i64 { when { return 1 } }
fn sink(w: rolling_window<f64, 3>? = null) -> i64 { when { return 1 } }
fn listed<T>(x: T, d: delta<list<T?>>? = null) -> i64 { when { return 1 } }
fn inner<T>(x: T, d: delta<atomic<T>>? = null) -> i64 { when { return 1 } }
";
    let accepted = module(&format!(
        "{declared}fn caller(w: rolling_window<f64, 3>) -> i64 => relay(sink, w) + watch(w, 1.0)
fn whole(q: atomic<Quote>) -> i64 => watch(q, Quote(bid: 1.0))"
    ));
    assert!(accepted.summary().is_empty(), "{}", accepted.report);
    let refused = module(&format!(
        "{declared}fn caller(w: rolling_window<f64, 3>) -> i64 => listed(w) + inner(w)"
    ));
    let rules: Vec<_> = (refused.judging())
        .map(|finding| (finding.code.as_str(), finding.rule))
        .collect();
    assert_eq!(
        rules,
        [
            ("type/type.not_ordinary", "GEN-1a, TYPE-14"),
            ("type/type.not_ordinary", "GEN-1a, TYPE-9"),
        ],
        "{}",
        refused.report
    );
}

/// GEN-1a, TYPE-12: a struct with a window in a field is no ordinary value
/// type, though the type a call binds names no window itself.
#[test]
fn a_struct_with_a_window_is_refused_in_ordinary_positions() {
    let checked = module(
        "struct Win { w: rolling_window<f64, 3> }
fn configured<T>(x: T, const y: T? = null) -> i64 { when { return 1 } }
fn wrapped<T>(x: T, y: atomic<T>? = null) -> i64 { when { return 1 } }
fn passed<T>(x: T, y: T? = null) -> i64 { when { return 1 } }
fn caller(x: Win) -> i64 => configured(x) + wrapped(x) + passed(x)",
    );
    let rules: Vec<_> = (checked.judging())
        .map(|finding| (finding.code.as_str(), finding.rule))
        .collect();
    assert_eq!(
        rules,
        [
            ("type/type.not_ordinary", "GEN-1a, FN-1"),
            ("type/type.not_ordinary", "GEN-1a, TYPE-9"),
        ],
        "{}",
        checked.report
    );
}

/// GEN-1a, FN-1, FN-17: a value callback in a temporal signature
/// needs ordinary types for both its input and its result.
#[test]
fn nested_value_callbacks_require_ordinary_arguments() {
    for (template, callback) in [
        ("const fn(T) -> i64", "fn(v) => 1"),
        ("const fn(i64) -> list<T>", "fn(v) => []"),
    ] {
        let checked = module(&format!(
            "struct Quote {{ bid: i64 }}
fn apply<T>(x: T, f: {template}) -> T => x
fn caller(x: atomic<Quote>) {{ let ignored = apply(x, {callback}) }}"
        ));
        assert!(
            checked
                .judging()
                .any(|f| f.code == "type/type.not_ordinary"),
            "{}",
            checked.report
        );
    }
}

/// GEN-1a, TYPE-12, TYPE-16: only the first pack position is ordinary.
#[test]
fn a_pack_member_can_stand_only_inside_a_delta() {
    let checked = module(
        "const FIRST: i64 = 0
const SECOND: i64 = 1
struct Changes<...Ts> { first: Ts[FIRST]
    change: delta<Ts[SECOND]> }
const fn read_change<T>(x: Changes<i64, T>?) -> i64 => 1
const OK: i64 = read_change<rolling_window<f64, 5>>(null)",
    );
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// EXPR-9, GEN-2: a complete sibling supplies the nested collection type.
#[test]
fn an_empty_collection_inside_an_entry_can_take_a_sibling_type() {
    for (ty, empty, full) in [
        ("dict<str, set<T>>", r#"["a": []]"#, r#"["b": [1, 2]]"#),
        ("tuple<i64, set<T>>", "(1, [])", "(2, [1, 2])"),
        ("list<set<T>>", "[[]]", "[[1, 2]]"),
    ] {
        let checked = module(&format!(
            "const fn deep<T>(values: list<{ty}>) -> i64 => 1
const A: i64 = deep([{empty}, {full}])
const B: i64 = deep([{full}, {empty}])"
        ));
        // EXPR-9: brackets used for a set or dictionary can warn.
        assert!(!checked.rejected, "{}", checked.report);
        assert!(
            checked
                .judging()
                .all(|finding| finding.code == "local:warning/sequence.braces_expected"),
            "{}",
            checked.report
        );
    }
}

/// EXPR-9: an inner entry can settle its own empty sibling before the
/// resulting list supplies the outer element type.
#[test]
fn an_internally_typed_sequence_supplies_an_outer_empty_sibling() {
    let checked = module(
        "const fn nested() -> list<list<list<i64>>> {
    let xs = [[], [[], [1]]]
    return xs
}",
    );
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// EXPR-9, GEN-2, CTRL-10: neither empty arm supplies an element type.
/// A complete sibling can supply it in either order, as can one full arm.
#[test]
fn nested_empty_arms_take_the_outer_sibling_type() {
    let checked = module(
        "const fn deep<T>(xs: list<list<list<T>>>) -> i64 => 1
const fn first(c: bool) -> i64 => deep([[[], if c { [] } else { [] }], [[1]]])
const fn last(c: bool) -> i64 => deep([[[1]], [[], if c { [] } else { [] }]])
const fn inside(c: bool) -> i64 => deep([[], [[], if c { [] } else { [1] }]])",
    );
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// Checks `text` after the struct of the #4170 cases against its marks.
#[track_caller]
fn placed(text: &str) {
    let text = format!("module m\nstruct Held<T, const n: T> {{ v: T }}\n{text}");
    common::marked(&[("m.hgl", &text)]);
}

/// GEN-8, GEN-13a, EXPR-5: a struct in an operator's signature gives its
/// plain value parameter a type, as one in a function's does (#4170).
#[test]
fn an_operators_written_value_fits_its_place_in_the_signature() {
    placed(
        r#"operator made<N>() -> Held<i64, N>?
impl const fn made<N>() -> Held<i64, N>? => null
const fn good() -> bool => made<1>() == null
const fn bad() -> bool => made<"bad">() == null #! type/type.mismatch EXPR-5
"#,
    );
}

/// GEN-8c, GEN-13a, EXPR-5: so where the value is given by name (#4170).
#[test]
fn an_operators_named_value_fits_its_place_in_the_signature() {
    placed(
        r#"operator made<N>() -> Held<i64, N>?
impl const fn made<N>() -> Held<i64, N>? => null
const fn good() -> bool => made{N: 1}() == null
const fn bad() -> bool => made{N: "bad"}() == null #! type/type.mismatch EXPR-5
"#,
    );
}

/// GEN-13a, EXPR-5: the `1` of an operator's call is an `f64` where the
/// signature places it in one, so the result is the type written (#4170).
#[test]
fn an_operators_written_value_takes_the_type_of_its_place() {
    placed(
        r#"operator real<N>() -> Held<f64, N>?
impl const fn real<N>() -> Held<f64, N>? => null
const fn direct<N>() -> Held<f64, N>? => null
const fn by_function() -> Held<f64, 1>? => direct<1>()
const fn by_operator() -> Held<f64, 1>? => real<1>()
const fn large() -> bool => real<9223372036854775807 + 1>() == null
"#,
    );
}

/// GEN-8, GEN-13a, EXPR-5: an `instantiate` request holds its value to the
/// place in the signature (#4170).
#[test]
fn an_instantiated_value_fits_its_place_in_the_signature() {
    placed(
        r#"const fn made<N>() -> Held<i64, N>? => null
instantiate made<1>
instantiate made<"bad"> #! type/type.mismatch EXPR-5
"#,
    );
}

/// GEN-8, GEN-13a, EXPR-5: and reads it in that type, as a call does (#4170).
#[test]
fn an_instantiated_value_is_computed_in_the_type_of_its_place() {
    placed(
        r#"const fn real<N>() -> Held<f64, N>? => null
const fn called() -> bool => real<9223372036854775807 + 1>() == null
instantiate real<9223372036854775807 + 1>
"#,
    );
}

/// GEN-3c, GEN-13a, EXPR-5: also where the request leaves out the parameter
/// that types the place, and its `requires` or its default gives it (#4170).
#[test]
fn an_instantiated_value_fits_a_place_typed_by_an_omitted_parameter() {
    placed(
        r#"const fn made<N, T>() -> Held<T, N>? requires T == i64 => null
instantiate made<1>
instantiate made<"bad"> #! type/type.mismatch EXPR-5
const fn marked<const N: T, T>() -> i64 requires T == i64 => 1
instantiate marked<1>
instantiate marked<"bad"> #! type/type.mismatch EXPR-5
const fn real<N, T>() -> Held<T, N>? requires T == f64 => null
instantiate real<9223372036854775807 + 1>
const fn marked_real<const N: T, T>() -> i64 requires T == f64 => 1
instantiate marked_real<9223372036854775807 + 1>
instantiate marked<9223372036854775807 + 1> #! type/constant.failure GEN-8
"#,
    );
}

/// GEN-3c, GEN-13a, EXPR-5: so does one of an operator, whose own `requires`
/// gives the type (#4170).
#[test]
fn an_operators_instantiated_value_fits_a_place_typed_by_its_requires() {
    placed(
        r#"operator made<N, T>() -> Held<T, N>? requires T == i64
impl const fn made<N, T>() -> Held<T, N>? requires T == i64 => null
instantiate made<1>
instantiate made<"bad"> #! type/type.mismatch EXPR-5
operator marked<const N: T, T>() -> i64 requires T == i64
impl const fn marked<const N: T, T>() -> i64 requires T == i64 => 1
instantiate marked<1>
instantiate marked<"bad"> #! type/type.mismatch EXPR-5
operator real<N, T>() -> Held<T, N>? requires T == f64
impl const fn real<N, T>() -> Held<T, N>? requires T == f64 => null
instantiate real<9223372036854775807 + 1>
operator marked_real<const N: T, T>() -> i64 requires T == f64
impl const fn marked_real<const N: T, T>() -> i64 requires T == f64 => 1
instantiate marked_real<9223372036854775807 + 1>
"#,
    );
}

/// TYPE-10, EXPR-5: a size is an integer constant, and an `i64` is no value of
/// an `f64` place, so no one constant is both (#4170).
#[test]
fn a_size_is_no_value_of_a_place_of_another_type() {
    placed(
        r#"const fn whole<N>() -> tuple<list<i64, N>, Held<i64, N>>? => null
const fn mixed<N>() -> tuple<list<i64, N>, Held<f64, N>>? => null
const fn good() -> bool => whole<2>() == null
const fn bad() -> bool => mixed<2>() == null #! type/list.size TYPE-10
"#,
    );
}

/// GEN-7, GEN-13a, TYPE-10: the size of a list is an `i64`, whoever passes
/// it on, called or not (#4170).
#[test]
fn a_forwarded_value_fits_the_size_of_a_list() {
    placed(
        r#"const fn sized<N>() -> list<i64, N>? => null
const fn good<const M: i64>() -> bool => sized<M>() == null
const fn bad<const M: str>() -> bool => sized<M>() == null #! type/type.mismatch EXPR-5
"#,
    );
}

/// GEN-13a, TYPE-14: an `i64` fits an `i64?` and an `i64`, whichever place
/// the signature has first (#4170).
#[test]
fn the_order_of_signature_placements_does_not_matter() {
    placed(
        r#"const fn nonnull_first<N>() -> tuple<Held<i64, N>, Held<i64?, N>>? => null
const fn nullable_first<N>() -> tuple<Held<i64?, N>, Held<i64, N>>? => null
const fn first() -> bool => nonnull_first<1>() == null
const fn second() -> bool => nullable_first<1>() == null
"#,
    );
}

/// GEN-8, GEN-13a, EXPR-5: one argument of a request has one type in every
/// place of the signature, as one of a call has (#5885).
#[test]
fn an_instantiated_value_has_one_type_in_every_place() {
    placed(
        r#"const fn both<N, X>(x: X) -> tuple<Held<i64, N>, Held<f64, N>>? => null
instantiate both<1, _> #! type/type.mismatch EXPR-5
instantiate both<1, str> #! type/type.mismatch EXPR-5
const fn swapped<N>() -> tuple<Held<f64, N>, Held<i64, N>>? => null
instantiate swapped<1> #! type/type.mismatch EXPR-5
const fn lists<N>() -> tuple<Held<list<i64>, N>, Held<list<f64>, N>>? => null
instantiate lists<[1]> #! type/type.mismatch EXPR-5
instantiate lists<[]> #! type/type.mismatch EXPR-5
const fn mixed<N>() -> tuple<list<i64, N>, Held<f64, N>>? => null
instantiate mixed<2> #! type/type.mismatch EXPR-5
"#,
    );
}

/// GEN-13a, TYPE-3, TYPE-10, TYPE-14: places of two types admit one value that
/// is of both, whichever the signature has first (#5885).
#[test]
fn an_instantiated_value_can_fit_places_of_two_types() {
    placed(
        r#"const fn nonnull_first<N>() -> tuple<Held<i64, N>, Held<i64?, N>>? => null
const fn nullable_first<N>() -> tuple<Held<i64?, N>, Held<i64, N>>? => null
instantiate nonnull_first<1>, nullable_first<1>
const fn sized_first<N>() -> tuple<Held<list<i64, 2>, N>, Held<list<i64>, N>>? => null
const fn sized_last<N>() -> tuple<Held<list<i64>, N>, Held<list<i64, 2>, N>>? => null
instantiate sized_first<[1, 2]>, sized_last<[1, 2]>
instantiate sized_last<[1]> #! type/type.mismatch EXPR-5
const fn whole<N>() -> tuple<list<i64, N>, Held<i64, N>>? => null
instantiate whole<2>
"#,
    );
}

/// TYPE-10, TYPE-14: two places can each admit more than the other, and the
/// value has the type that both admit, whichever comes first (#5885).
#[test]
fn an_instantiated_value_takes_the_type_that_two_places_share() {
    placed(
        r#"const fn optional_first<N>() -> tuple<Held<list<i64, 2>?, N>, Held<list<i64>, N>>? => null
const fn optional_last<N>() -> tuple<Held<list<i64>, N>, Held<list<i64, 2>?, N>>? => null
instantiate optional_first<[1, 2]>, optional_last<[1, 2]>
instantiate optional_first<[1]> #! type/type.mismatch EXPR-5
instantiate optional_last<[1]> #! type/type.mismatch EXPR-5
instantiate optional_first<null> #! type/type.mismatch EXPR-5
const fn open_parts<T, U, N>() -> tuple<Held<tuple<T, str>, N>, Held<tuple<i64, U>, N>>? => null
instantiate open_parts<_, _, (1, "a")>
instantiate open_parts<_, _, ("a", "a")> #! type/type.mismatch EXPR-5
const fn boxed_and_optional<N>() -> tuple<Held<any, N>, Held<i64?, N>>? => null
const NONE: i64? = null
const BAD_NONE: str? = null
instantiate boxed_and_optional<1>
instantiate boxed_and_optional<NONE>
instantiate boxed_and_optional<null> #! type/type.mismatch EXPR-5
instantiate boxed_and_optional<BAD_NONE> #! type/type.mismatch EXPR-5
const fn optional_and_boxed<N>() -> tuple<Held<i64?, N>, Held<any, N>>? => null
instantiate optional_and_boxed<1>, optional_and_boxed<NONE>
instantiate optional_and_boxed<null> #! type/type.mismatch EXPR-5
const fn boxed_optional<N>() -> tuple<Held<any?, N>, Held<i64?, N>>? => null
instantiate boxed_optional<1>, boxed_optional<null>, boxed_optional<NONE>
instantiate boxed_optional<BAD_NONE> #! type/type.mismatch EXPR-5
const fn dict_open_first<M, N>() -> tuple<Held<dict<str, list<i64, M>>, N>, Held<dict<str, list<i64, 2>>, N>>? => null
const fn dict_fixed_first<M, N>() -> tuple<Held<dict<str, list<i64, 2>>, N>, Held<dict<str, list<i64, M>>, N>>? => null
instantiate dict_open_first<_, {"a": [1, 2]}>, dict_fixed_first<_, {"a": [1, 2]}>
instantiate dict_open_first<_, {"a": [1]}> #! type/type.mismatch EXPR-5
instantiate dict_fixed_first<_, {"a": [1]}> #! type/type.mismatch EXPR-5
const fn dict_growing_and_fixed<N>() -> tuple<Held<dict<str, list<i64>>, N>, Held<dict<str, list<i64, 2>>, N>>? => null
instantiate dict_growing_and_fixed<{"a": [1, 2]}> #! type/type.mismatch EXPR-5
"#,
    );
}

/// GEN-13a, TYPE-3, TYPE-14: a `null` is of one type too. A value of a struct
/// that inherits from two is of both, and a `null` says no such struct (#5885).
#[test]
fn an_instantiated_null_is_of_no_two_unrelated_structs() {
    placed(
        r#"abstract struct Left {}
abstract struct Right {}
struct One: Left { x: i64 }
struct Two: Right { x: i64 }
struct Joint: Left, Right { x: i64 }
const JOINT: Joint = Joint(x: 1)
const ONE: One = One(x: 1)
const fn apart<N>() -> tuple<Held<One?, N>, Held<Two?, N>>? => null
instantiate apart<null> #! type/type.mismatch EXPR-5
const fn related<N>() -> tuple<Held<Left?, N>, Held<One?, N>>? => null
const fn same<N>() -> tuple<Held<One?, N>, Held<One?, N>>? => null
instantiate related<null>, related<ONE>, same<null>
const fn parents<N>() -> tuple<Held<Left?, N>, Held<Right?, N>>? => null
instantiate parents<JOINT>
instantiate parents<ONE> #! type/type.mismatch EXPR-5
instantiate parents<null> #! type/type.mismatch EXPR-5
"#,
    );
}

/// GEN-8, GEN-10, GEN-13a: a pack that a request leaves out is open, and the
/// entries beside it are not. One that it writes has its types (#5885).
#[test]
fn a_pack_in_a_place_hides_no_wrong_fixed_entry() {
    placed(
        r#"const fn first<N, ...Ts>() -> Held<tuple<str, ...Ts>, N>? => null
instantiate first<(7, 1)> #! type/type.mismatch EXPR-5
instantiate first<("a", 1)>, first<("a",)>, first<("a", 1, true)>
instantiate first<("a", 1), i64>
instantiate first<("a", 1, true), _>
instantiate first<(7, 1, true), _> #! type/type.mismatch EXPR-5
instantiate first<("a", 1, true), _, bool>
instantiate first<("a", 1, 7), _, bool> #! type/type.mismatch EXPR-5
instantiate first<("a", 1), str> #! type/type.mismatch EXPR-5
instantiate first<("a", 1), i64, i64> #! type/type.mismatch EXPR-5
instantiate first<1> #! type/type.mismatch EXPR-5
instantiate first<null> #! type/type.mismatch EXPR-5
const fn first_opt<N, ...Ts>() -> Held<tuple<str, ...Ts>?, N>? => null
instantiate first_opt<null>, first_opt<("a", 1)>
const fn paired_pack<N, ...Ts>() -> Held<tuple<tuple<...Ts>, tuple<...Ts>>, N>? => null
instantiate paired_pack<((1,), (2,))>
instantiate paired_pack<((1,), (1, 2))> #! type/type.mismatch EXPR-5
const fn bounded_pack<N, ...Ts{0:1}>() -> Held<tuple<str, ...Ts>, N>? => null
instantiate bounded_pack<("a",)>, bounded_pack<("a", 1)>
instantiate bounded_pack<("a", 1, 2)> #! type/type.mismatch EXPR-5
struct Many<...Ts> { items: tuple<...Ts> }
struct TaggedMany<A, ...Ts> {
    tag: A
    items: tuple<...Ts>
}
const MANY_ONE: Many<i64> = Many(items: (1,))
const MANY_TWO: Many<i64, str> = Many(items: (1, "a"))
const TAGGED_GOOD: TaggedMany<str, i64> = TaggedMany(tag: "a", items: (1,))
const TAGGED_BAD: TaggedMany<i64, str> = TaggedMany(tag: 1, items: ("a",))
const fn many_held<N, ...Ts>() -> Held<Many<...Ts>, N>? => null
instantiate many_held<MANY_ONE>, many_held<MANY_TWO>
instantiate many_held<1> #! type/type.mismatch EXPR-5
instantiate many_held<null> #! type/type.mismatch EXPR-5
const fn many_bounded<N, ...Ts{0:1}>() -> Held<Many<...Ts>, N>? => null
instantiate many_bounded<MANY_ONE>
instantiate many_bounded<MANY_TWO> #! type/type.mismatch EXPR-5
const fn tagged_held<N, ...Ts>() -> Held<TaggedMany<str, ...Ts>, N>? => null
instantiate tagged_held<TAGGED_GOOD>
instantiate tagged_held<TAGGED_BAD> #! type/type.mismatch EXPR-5
instantiate tagged_held<1> #! type/type.mismatch EXPR-5
const fn last<N, ...Ts>() -> Held<tuple<...Ts, str>, N>? => null
instantiate last<(1, 7)> #! type/type.mismatch EXPR-5
instantiate last<(1, 7, "a")>, last<("a",)>
const fn bound<N, T, ...Ts>() -> Held<tuple<T, ...Ts>, N>? requires T == str => null
instantiate bound<(7, 1)> #! type/type.mismatch EXPR-5
instantiate bound<(7, 1, true)> #! type/type.mismatch EXPR-5
instantiate bound<("a", 1)>, bound<("a", 1, true)>
const fn huge_unrelated<N, ...Ts, ...Us{9223372036854775807}>(x: tuple<...Us>) -> Held<tuple<...Ts>, N>? => null
instantiate huge_unrelated<(1,)>
const fn empty_list_pack<N, ...Ts>() -> tuple<Held<list<tuple<...Ts>>, N>, Held<list<tuple<i64>>, N>>? => null
instantiate empty_list_pack<[]>
const fn two_slots_pack<A, B, ...Ts>() -> tuple<Held<tuple<...Ts>, A>, Held<tuple<...Ts>, B>>? => null
instantiate two_slots_pack<(1,), (2,)>
instantiate two_slots_pack<(1,), (1, 2)> #! type/type.mismatch EXPR-5
"#,
    );
}

/// GEN-3c, GEN-13a, TYPE-10: the size of a list is an `i64` also where the
/// `requires` types the value's other place (#5885).
#[test]
fn a_list_size_is_checked_beside_a_place_typed_by_requires() {
    placed(
        r#"const fn mixed<N, X, T>(x: X) -> tuple<list<i64, N>, Held<T, N>>? requires T == f64 => null
instantiate mixed<2, _> #! type/type.mismatch EXPR-5
const fn whole<N, X, T>(x: X) -> tuple<list<i64, N>, Held<T, N>>? requires T == i64 => null
instantiate whole<2, _>
"#,
    );
}

/// GEN-8, GEN-13a, EXPR-5: an open `_` leaves the rest of the place's type to
/// hold the value to (#5885).
#[test]
fn an_open_part_of_a_place_hides_no_wrong_fixed_part() {
    placed(
        r#"const fn tagged<T, N>() -> Held<tuple<T, str>, N>? => null
instantiate tagged<_, (1, 7)> #! type/type.mismatch EXPR-5
instantiate tagged<i64, (1, 7)> #! type/type.mismatch EXPR-5
instantiate tagged<_, (1, "a")>, tagged<i64, (1, "a")>
const fn rated<T, N>() -> Held<tuple<T, f64>, N>? => null
instantiate rated<_, (1, 7)>, rated<_, ("a", 7.5)>
const fn plain<T, N>() -> Held<T, N>? => null
instantiate plain<_, 1>, plain<_, "a">
const fn beside<T, N>() -> tuple<Held<T, N>, Held<list<f64>, N>>? => null
instantiate beside<_, [1]>
instantiate beside<_, ["a"]> #! type/type.mismatch EXPR-5
"#,
    );
}

/// GEN-7, GEN-13a, EXPR-5, TYPE-10: a plain parameter that is the size of a
/// list is an `i64` also where it is passed on to a marked one (#5885).
#[test]
fn a_plain_list_size_passed_on_is_an_integer() {
    placed(
        r#"struct Label<const s: str> { v: i64 }
struct Count<const n: i64> { v: i64 }
const fn plain<N>(xs: list<i64, N>) -> bool {
    let count: Count<N>? = null
    let label: Label<N>? = null #! type/type.mismatch EXPR-5
    return true
}
const fn marked<const N: i64>(xs: list<i64, N>) -> bool {
    let count: Count<N>? = null
    let label: Label<N>? = null #! type/type.mismatch EXPR-5
    return true
}
const fn open<T, N>(xs: list<T, N>) -> bool {
    let held: Held<T, N>? = null
    return true
}
"#,
    );
}
