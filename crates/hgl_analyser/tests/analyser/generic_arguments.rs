//! GEN-1, GEN-2, GEN-13: what a call's arguments say a generic parameter
//! is, and what may not stand for one (#2668).

use crate::common;

use common::module;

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
            "    let made = Bag(values: [x, 2])\n",
            "    return made.values\n",
            "}\n",
            "const fn book(x: i64) -> dict<str, i64> {\n",
            "    let made = Book(entries: [\"a\": x])\n",
            "    return made.entries\n",
            "}\n",
            "const fn nest() -> set<i64> {\n",
            "    let made = Nest(values: [[1, 2], [3]])\n",
            "    return made.values[0]\n",
            "}\n",
            "const fn calls(x: i64) -> i64 =>\n",
            "    members([1, 2]) + members(([x])) + entries([\"a\": x]) + listed([\"a\": x])\n",
            "const fn within(x: i64) -> i64 =>\n",
            "    optional([x]) + deep([\"a\": [1, 2]]) + beside(([1, 2], 3))\n",
            "const fn branches(c: bool) -> i64 => members(if c { [1] } else { [2] })\n",
            "const fn is_list() -> list<i64> => bare([1, 2])\n",
            "fn graph(x: i64) -> i64 => members([1, 2]) + entries([\"a\": 1]) + x\n",
            "test operand { assert members([1, 2]) == 1 }\n",
        )
    ));
    assert_eq!(accepted.summary(), [""; 0], "{}", accepted.report);

    let rejected = module(&format!(
        "{shared}{}",
        concat!(
            "const fn bag() -> set<str> {\n",
            "    let made = Bag(values: [1, 2])\n",
            "    return made.values\n",
            "}\n",
            "const fn book() -> dict<i64, bool> {\n",
            "    let made = Book(entries: [\"a\": 1])\n",
            "    return made.entries\n",
            "}\n",
            "const fn nest() -> set<str> {\n",
            "    let made = Nest(values: [[1, 2]])\n",
            "    return made.values[0]\n",
            "}\n",
            "const fn twice() -> i64 => members([1, 1])\n",
            "const fn again() -> i64 => entries([\"a\": 1, \"a\": 2])\n",
            "const fn pairs() -> i64 => members([\"a\": 1])\n",
            "const fn tuples() -> i64 => entries([(\"a\", 1)])\n",
            "const fn unknown() -> i64 => members([1, missing])\n",
            "const fn empty_set() -> i64 => members([])\n",
            "const fn empty_dict() -> i64 => entries([])\n",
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
