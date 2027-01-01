//! The analyser against the rule on `delta<T>` (TYPE-16) and on what a
//! node publishes (TIME-7, END-3). Each test cites its rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{locals, module};
use hgl_analyser::hir::{ExprKind, Stmt};

/// TYPE-16d, GEN-7: a bare delta constructor keeps its symbolic type
/// and is checked with the properties of the instantiated type.
#[test]
fn bare_delta_constructors_are_checked_in_each_instance() {
    let checked = module(concat!(
        "const fn empty<T>() -> delta<T> => delta<T>()\n",
        "const fn atomic_empty<T>() -> delta<atomic<T>> => delta<atomic<T>>()\n",
        "const fn window_empty<T>() -> delta<rolling_window<T, 2>> => delta<rolling_window<T, 2>>()\n",
        "const fn wrong<T>() -> delta<T> => delta<T>(nothing: 1)\n",
        "const fn duplicate<T>() -> delta<T> => delta<T>(added: {1,}, added: {2,})\n",
        "const fn bad_type<T>() -> delta<T> => delta<T>(added: {\"x\",})\n",
        "const fn good() -> delta<set<i64>> => empty<set<i64>>()\n",
        "const fn scalar() -> i64 => empty<i64>()\n",
        "const fn atomic_scalar() -> i64 => atomic_empty<i64>()\n",
        "const fn window_scalar() -> i64 => window_empty<i64>()\n",
        "const fn property() -> delta<set<i64>> => wrong<set<i64>>()\n",
        "const fn repeated() -> delta<set<i64>> => duplicate<set<i64>>()\n",
        "const fn member() -> delta<set<i64>> => bad_type<set<i64>>()\n",
        "const fn hidden<T>() -> i64 {\n",
        "    let change = delta<T>()\n",
        "    let text: str = change\n",
        "    return 1\n",
        "}\n",
    ));
    let locations_and_codes: Vec<_> = checked
        .summary()
        .iter()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let line = parts.next()?.split(':').nth(1)?;
            Some((line, parts.next()?))
        })
        .map(|(line, code)| format!("{line} {code}"))
        .collect();
    assert_eq!(
        locations_and_codes,
        [
            "9 name/delta.argument_name",
            "10 name/delta.argument_name",
            "11 name/delta.argument_name",
            "12 name/delta.argument_name",
            "13 name/delta.duplicate_argument",
            "14 type/type.mismatch",
            "17 type/type.mismatch",
        ],
        "{}",
        checked.report
    );
}

/// TYPE-16d, GEN-7: the same constructor is checked in node bodies and
/// generic struct field defaults.
#[test]
fn bare_delta_constructors_in_nodes_and_defaults() {
    let checked = module(concat!(
        "struct Change<T> { value: delta<T> = delta<T>() }\n",
        "fn change<T>(trigger: i64) -> delta<T> { when { return delta<T>() } }\n",
        "const fn good_default() -> Change<set<i64>> => Change<set<i64>>()\n",
        "fn good_node(trigger: i64) -> delta<set<i64>> => change<set<i64>>(trigger)\n",
        "const fn bad_default() -> Change<i64> => Change<i64>()\n",
        "fn bad_node(trigger: i64) -> i64 => change<i64>(trigger)\n",
    ));
    let summary = checked.summary();
    assert_eq!(summary.len(), 2, "{}", checked.report);
    for report in summary {
        assert!(
            report.ends_with("name/delta.argument_name TYPE-16"),
            "{report}"
        );
    }
}

/// TYPE-16h, GEN-7l: an overlap can depend on either entry, including
/// a computed constant or an enum member supplied as a generic argument.
#[test]
fn collection_delta_overlaps_are_checked_in_each_instance() {
    let checked = module(concat!(
        "enum Side { buy, sell }\n",
        "const fn joined<const K: Side>() -> delta<set<Side>> => delta<set<Side>>(added: {K,}, removed: {Side.buy,})\n",
        "const fn keyed<const K: i64>() -> delta<dict<i64, i64>> => delta<dict<i64, i64>>(updated: {1: 5}, removed: {K + 1,})\n",
        "const fn placed<const K: i64>() -> delta<list<i64>> => delta<list<i64>>(updated: {K: 5}, removed: {0,})\n",
        "const fn set_ok() -> delta<set<Side>> => joined<Side.sell>()\n",
        "const fn dict_ok() -> delta<dict<i64, i64>> => keyed<1>()\n",
        "const fn list_ok() -> delta<list<i64>> => placed<1>()\n",
        "const fn set_bad() -> delta<set<Side>> => joined<Side.buy>()\n",
        "const fn dict_bad() -> delta<dict<i64, i64>> => keyed<0>()\n",
        "const fn list_bad() -> delta<list<i64>> => placed<0>()\n",
    ));
    let summary = checked.summary();
    assert_eq!(summary.len(), 3, "{}", checked.report);
    for (report, line) in summary.iter().zip([9, 10, 11]) {
        assert!(report.starts_with(&format!("m.hgl:{line}:")), "{report}");
        assert!(report.ends_with("type/delta.overlap TYPE-16"), "{report}");
    }
}

/// GEN-2: an ordinary payload leaves T unresolved. A distinct delta can
/// supply T, and an explicit type or another input can settle it.
#[test]
fn ordinary_payload_does_not_infer_the_operand_of_a_delta() {
    let checked = module(concat!(
        "const fn take<T>(change: delta<T>) -> i64 => 1\n",
        "const fn since<T>(change: delta<T>, last: T) -> i64 => 1\n",
        "const fn open(count: i64) -> i64 => take(count)\n",
        "const fn written(count: i64) -> i64 => take<i64>(count)\n",
        "const fn members(change: delta<set<i64>>) -> i64 => take(change)\n",
        "const fn settled(count: i64) -> i64 => since(count, count)\n",
    ));
    let summary = checked.summary();
    assert_eq!(summary.len(), 1, "{}", checked.report);
    assert!(summary[0].starts_with("m.hgl:4:"), "{}", checked.report);
    assert!(
        summary[0].contains("type/generic.unresolved"),
        "{}",
        checked.report
    );
}

/// TYPE-16: "`delta<T>` is the ordinary value type of what a temporal
/// value of T publishes in one cycle. The table gives it for each T.
/// For most T it is another type the language has ... A set's, a
/// dictionary's, and a struct's delta is a type of its own".
#[test]
fn a_delta_is_what_the_table_gives_for_its_type() {
    let checked = module(concat!(
        "enum Side { buy, sell }\n",
        "struct Quote {\n",
        "    bid: f64\n",
        "    ask: f64\n",
        "}\n",
        "const fn kinds(\n",
        // T itself; V of an atomic and of a window.
        "    a: delta<f64>, b: delta<Side>, c: delta<result<f64, error>>,\n",
        "    d: delta<atomic<Quote>>, e: delta<rolling_window<f64, 5>>,\n",
        // A list, of either kind; a tuple; a nullable.
        "    f: delta<list<f64>>, g: delta<list<Quote, 3>>, h: delta<tuple<f64, str>>,\n",
        "    i: delta<f64?>, j: delta<list<f64?>>,\n",
        // A type of its own, and the delta of one.
        "    l: delta<set<str>>, m: delta<dict<str, f64>>, n: delta<Quote>,\n",
        "    o: delta<delta<set<str>>>,\n",
        ") -> i64 => 1\n",
        // A `signal` has none; `ref` is no type, and the parser
        // rejects `delta<ref<f64>>`.
        "const fn none(a: delta<signal>, c: delta<signal?>) -> i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:15:18 shape/delta.unsupported_shape TYPE-16",
            "m.hgl:15:36 shape/delta.unsupported_shape TYPE-16",
        ]
    );
    assert_eq!(
        locals(&checked, "kinds"),
        [
            "a: f64",
            "b: Side",
            "c: result<f64, error>",
            "d: Quote",
            "e: f64",
            "f: delta<list<f64>>",
            "g: delta<list<Quote, 3>>",
            "h: delta<tuple<f64, str>>",
            "i: delta<f64?>",
            "j: delta<list<f64?>>",
            "l: delta<set<str>>",
            "m: delta<dict<str, f64>>",
            "n: delta<Quote>",
            "o: delta<set<str>>",
        ]
    );
}

/// TYPE-16: "In a generic declaration it stays as written until T is
/// known ... Such a delta is no T: a held complete value is not a
/// delta, and neither converts to the other. It is atomic: it has
/// properties, none is assigned". A set's delta has "the properties
/// `added` and `removed`, each a `set<K>`".
#[test]
fn a_delta_is_a_value_with_properties_that_are_read() {
    let checked = module(concat!(
        "struct TimedValue<T> {\n",
        "    at: datetime\n",
        "    value: delta<T>\n",
        "}\n",
        "const fn arrived(change: delta<set<str>>) -> set<str> => change.added\n",
        "const fn uses(change: delta<set<str>>, members: set<str>, stamp: datetime) -> i64 {\n",
        // In a generic struct the field is the delta of what T is.
        "    let scalar = TimedValue<f64>(at: stamp, value: 1.5)\n",
        "    let whole: f64 = scalar.value\n",
        "    let sets = TimedValue<set<str>>(at: stamp, value: change)\n",
        "    let kept: delta<set<str>> = sets.value\n",
        // Bound, stored, given, and read.
        "    let gone = change.removed\n",
        "    let came = arrived(change)\n",
        // No T, either way; no property of that name; none assigned.
        "    let complete: set<str> = change\n",
        "    let partial: delta<set<str>> = members\n",
        "    let wrong = change.missing\n",
        "    var held = change\n",
        "    held.added = {,}\n",
        "    return 1\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:30 type/type.mismatch EXPR-5",
            "m.hgl:15:36 type/type.mismatch EXPR-5",
            "m.hgl:16:24 name/member.unknown TYPE-16",
            "m.hgl:18:5 name/binding.immutable TYPE-16",
        ]
    );
    assert_eq!(
        locals(&checked, "uses")[3..9],
        [
            "scalar: TimedValue<f64>",
            "whole: f64",
            "sets: TimedValue<set<str>>",
            "kept: delta<set<str>>",
            "gone: set<str>",
            "came: set<str>",
        ]
    );
}

/// TYPE-16: a dictionary's delta is "a type of its own, with the
/// properties `updated`, a `dict<K, delta<V>>` of each key added or
/// changed with its delta, and `removed`, a `set<K>`". "A set's and a
/// dictionary's delta is constructed by its properties, by name:
/// `delta<set<i64>>(added: {1, 2}, removed: {3,})`,
/// `delta<dict<i64, i64>>(updated: {7: 10}, removed: {9,})`. A property
/// left out is empty." The constructor of a struct's delta is proposed,
/// and is not read.
#[test]
fn a_sets_and_a_dictionarys_delta_is_made_from_its_properties() {
    let checked = module(concat!(
        "struct Quote {\n    bid: f64\n    ask: f64\n}\n",
        "const fn joined(name: str) -> delta<set<str>> => delta<set<str>>(added: {name,})\n",
        // In any order.
        "const fn swapped(old: str, new: str) -> delta<set<str>> =>\n",
        "    delta<set<str>>(removed: {old,}, added: {new,})\n",
        "const fn priced(name: str, price: f64) -> delta<dict<str, f64>> =>\n",
        "    delta<dict<str, f64>>(updated: {name: price}, removed: {,})\n",
        "const fn uses(change: delta<dict<str, f64>>, sets: delta<dict<str, set<i64>>>) -> i64 {\n",
        "    let gone = change.removed\n",
        "    let moved = change.updated\n",
        // The value's own delta, where the value has one.
        "    let inner = sets.updated\n",
        "    let none = change.added\n",
        "    return 1\n",
        "}\n",
        // A name that is no property, one given twice, and values of
        // another type.
        "const fn wrong_name() -> delta<set<str>> => delta<set<str>>(updated: {\"a\",})\n",
        "const fn twice() -> delta<set<str>> => delta<set<str>>(added: {\"a\",}, added: {\"b\",})\n",
        "const fn wrong_type() -> delta<set<str>> => delta<set<str>>(added: {1,})\n",
        "const fn wrong_key() -> delta<dict<str, f64>> => delta<dict<str, f64>>(removed: {1,})\n",
        // Proposed, and not read.
        "const fn of_struct() -> delta<Quote> => delta<Quote>(bid: 1.0)\n",
        // TIME-7: a hook publishes a delta it makes.
        "fn made(name: str) -> set<str> {\n",
        "    when { return delta<set<str>>(added: {name,}) }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:15:23 name/member.unknown TYPE-16",
            "m.hgl:18:61 name/delta.argument_name TYPE-16",
            "m.hgl:19:71 name/delta.duplicate_argument TYPE-16",
            "m.hgl:20:69 type/type.mismatch EXPR-5",
            "m.hgl:21:82 type/type.mismatch EXPR-5",
        ]
    );
    assert_eq!(
        locals(&checked, "uses")[2..5],
        [
            "gone: set<str>",
            "moved: dict<str, f64>",
            "inner: dict<str, delta<set<i64>>>",
        ]
    );
    // The construction is kept with each property at its position:
    // `removed`, the second, is written first in `swapped`.
    let module = checked.program.module("m").expect("module m exists");
    let index = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == "swapped")
        .expect("`swapped` is declared");
    let body = module.bodies[index].as_ref().expect("it has a body");
    let Some(Stmt::Return {
        value: Some(value), ..
    }) = body.statements.first()
    else {
        panic!("an arrow body is one return");
    };
    let ExprKind::Delta { arguments } = &value.kind else {
        panic!("the value is a delta's construction: {:?}", value.kind);
    };
    let positions: Vec<Option<usize>> = arguments
        .iter()
        .map(|argument| argument.parameter)
        .collect();
    assert_eq!(positions, [Some(1), Some(0)]);
    assert_eq!(value.ty.to_string(), "delta<set<str>>");
}

/// TYPE-16: a nullable's delta is "a type of its own, an optional, with
/// the property `value`, a `delta<V>?`: null for a published null".
/// "`delta<i64?>()` is a published null. In a tuple's position or a
/// struct's field, null leaves the position or the field as it was ...
/// A `delta<V>` is a value where a `delta<V?>` is expected, as a T is
/// where a `T?` is". A struct's delta has "a property for each field
/// `name: F`, of the same name and of type `delta<F>?`".
#[test]
fn a_nullables_delta_is_an_optional_and_a_structs_has_its_fields() {
    let checked = module(concat!(
        "struct Quote {\n    bid: f64\n    note: str? = null\n}\n",
        "enum Side { buy, sell }\n",
        // Null is no tick; the optional holds what was published.
        "const fn seen(change: delta<i64?>?) -> str {\n",
        "    if change == null { return \"no tick\" }\n",
        "    if change.value == null { return \"a null\" }\n",
        "    return \"a value\"\n",
        "}\n",
        "const fn made() -> i64 {\n",
        "    let empty = delta<i64?>()\n",
        "    let seven = delta<i64?>(value: 7)\n",
        // A `delta<V>` where a `delta<V?>` is expected.
        "    let direct: delta<i64?> = 7\n",
        "    let wide: delta<f64?> = 1\n",
        "    let position: tuple<delta<i64?>?, delta<i64?>?> = (7, null)\n",
        // Null is no delta; a value of another type; no such property.
        "    let absent: delta<i64?> = null\n",
        "    let wrong = delta<i64?>(value: \"a\")\n",
        "    let other = delta<i64?>(added: 1)\n",
        // A form that takes its type from its place is the `delta<V>`:
        // an enum's member; a list's and a set's delta is no literal,
        // and a list's `updated` holds its entries to its positions.
        "    let moved: delta<list<i64>?> = delta<list<i64>>(updated: {0: 7})\n",
        "    let side: delta<Side?> = .buy\n",
        "    let good: delta<result<i64, str>?> = ok(1)\n",
        "    let bad: delta<result<i64, str>?> = err(\"no\")\n",
        "    let keyed: delta<list<i64>?> = delta<list<i64>>(updated: {\"wrong\": \"wrong\"})\n",
        "    return 1\n",
        "}\n",
        // A branch gives the whole optional, or what it holds.
        "const fn chosen(flag: bool) -> delta<i64?> => if flag { delta<i64?>() } else { 7 }\n",
        // A struct's delta: a property for each field.
        "const fn bids(change: delta<Quote>) -> f64? => change.bid\n",
        "const fn notes(change: delta<Quote>) -> delta<str?>? => change.note\n",
        "const fn cleared_note() -> delta<Quote> => delta<Quote>(bid: 1.0, note: delta<str?>())\n",
        "const fn noted() -> delta<Quote> => delta<Quote>(note: \"n\")\n",
        "const fn no_field() -> delta<Quote> => delta<Quote>(ask: 1.0)\n",
        // A field that is nullable: its property is a `delta<F>?`.
        // Null leaves it as it was.
        "struct Held {\n    items: list<i64>? = null\n}\n",
        "const fn held() -> delta<Held> => delta<Held>(items: delta<list<i64>>(updated: {0: 7}))\n",
        "const fn kept() -> delta<Held> => delta<Held>(items: null)\n",
        "const fn held_wrong() -> delta<Held> => delta<Held>(items: delta<list<i64>>(updated: {\"wrong\": \"wrong\"}))\n",
        // TIME-7: `return null` publishes a null, as the delta does.
        "fn cleared(command: i64) -> i64? {\n",
        "    when {\n",
        "        if command == 0 { return null }\n",
        "        if command == 1 { return delta<i64?>() }\n",
        "        return command\n",
        "    }\n",
        "}\n",
        "fn relayed(value: i64?) -> i64? {\n",
        "    when { return delta_value(value) }\n",
        "}\n",
        // TST-5: a cell written `null` is a published null. One
        // written as the delta is that delta, in a block as outside it.
        "test nulls {\n",
        "    assert eval cleared(command: [0, 2]) == [null, 2]\n",
        "    assert eval relayed(value: [null, _, 3]) == [null, _, 3]\n",
        "    assert eval cleared(command: [1, 2]) == [delta<i64?>(), 2]\n",
        "    assert eval cleared(command: [1, 0]) == [{ delta<i64?>() }, (null)]\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:18:31 type/type.mismatch TYPE-14",
            "m.hgl:19:36 type/type.mismatch EXPR-5",
            "m.hgl:20:29 name/delta.argument_name TYPE-16",
            // The key and the value of the entry, each against the
            // dictionary a list's `updated` is.
            "m.hgl:25:63 type/type.mismatch EXPR-5",
            "m.hgl:25:72 type/type.mismatch EXPR-5",
            "m.hgl:33:53 name/delta.argument_name TYPE-16",
            // Through the `?` of a struct delta's property.
            "m.hgl:39:87 type/type.mismatch EXPR-5",
            "m.hgl:39:96 type/type.mismatch EXPR-5",
        ]
    );
    assert_eq!(
        locals(&checked, "made"),
        [
            "empty: delta<i64?>",
            "seven: delta<i64?>",
            "direct: delta<i64?>",
            "wide: delta<f64?>",
            "position: tuple<delta<i64?>?, delta<i64?>?>",
            "absent: delta<i64?>",
            "wrong: delta<i64?>",
            "other: delta<i64?>",
            "moved: delta<list<i64>?>",
            "side: delta<Side?>",
            "good: delta<result<i64, str>?>",
            "bad: delta<result<i64, str>?>",
            "keyed: delta<list<i64>?>",
        ]
    );
}

/// END-3: "`delta_value(x)` returns what `x` published this cycle, a
/// `delta<T>` for an endpoint of T (the language's TYPE-16). For a
/// scalar it is the value published". TIME-7: "A runtime return
/// publishes to its result": a complete value, or what the result
/// publishes in one cycle, which core's cases relay with `return
/// delta_value(input)`. TYPE-9: "`atomic<V>` stops expansion at a
/// complete ordinary V".
#[test]
fn a_node_publishes_a_whole_value_or_a_delta() {
    let checked = module(concat!(
        "struct Quote {\n",
        "    bid: f64\n",
        "    ask: f64\n",
        "}\n",
        "const fn arrived(change: delta<set<str>>) -> set<str> => change.added\n",
        // A delta relayed; a whole value; `out` assigned either.
        "fn relay(members: set<str>) -> set<str> {\n",
        "    inject out\n",
        "    when {\n",
        "        let change = delta_value(members)\n",
        "        out = change\n",
        "        out = members\n",
        "        return delta_value(members)\n",
        "    }\n",
        "}\n",
        // An atomic result takes its V, and an atomic input as it is.
        "fn arrivals(members: set<str>) -> atomic<set<str>> {\n",
        "    when { return arrived(delta_value(members)) }\n",
        "}\n",
        "fn pass(quote: atomic<Quote>) -> atomic<Quote> {\n",
        "    when { return quote }\n",
        "}\n",
        "fn made(bid: f64) -> atomic<Quote> {\n",
        "    when { return Quote(bid: bid, ask: bid) }\n",
        "}\n",
        // A scalar's delta is the scalar; a list's has `updated`.
        // Under a `?` that marks an input that may be left out, the
        // delta is the shape's.
        "fn scalars(price: f64, rows: list<f64>, window: rolling_window<f64, 5>? = null) -> f64 {\n",
        "    when {\n",
        "        let moved: dict<i64, f64> = delta_value(rows).updated\n",
        "        let latest: f64 = delta_value(window)\n",
        "        return delta_value(price)\n",
        "    }\n",
        "}\n",
        // Neither the result nor its delta.
        "fn wrong(members: set<str>, others: set<i64>) -> set<str> {\n",
        "    when { return delta_value(others) }\n",
        "}\n",
        "fn source() -> set<str> {\n",
        "    yield 1s: 7\n",
        "}\n",
        // A delta written out takes its type from the result's delta: a
        // position that did not change is null. What is neither a
        // complete value nor the delta is reported once, as the value.
        "fn pairs(first: f64, second: f64) -> tuple<f64, f64> {\n",
        "    inject out\n",
        "    when {\n",
        "        out = (first, null)\n",
        "        out = (first, second)\n",
        "        return (1, null)\n",
        "    }\n",
        "}\n",
        "fn wrong_pairs(first: f64) -> tuple<f64, f64> {\n",
        "    when { return (first, \"a\") }\n",
        "}\n",
        // A `signal` publishes nothing of its own, and the `delta_value`
        // of a `ref` parameter is not read (FN-16).
        "fn ticked(probe: signal, ref pointer: f64) -> bool {\n",
        "    when {\n",
        "        let first = delta_value(probe)\n",
        "        let second = delta_value(pointer)\n",
        "        return true\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:33:19 type/type.mismatch EXPR-5",
            "m.hgl:36:15 type/type.mismatch EXPR-5",
            "m.hgl:47:27 type/type.mismatch EXPR-5",
            "m.hgl:51:21 shape/delta.unsupported_shape TYPE-16",
            "m.hgl:52:22 phase/ref.read FN-16",
        ]
    );
    assert_eq!(locals(&checked, "relay")[2..], ["change: delta<set<str>>"]);
}

/// TYPE-16: "In a generic declaration it stays as written until T is
/// known". TIME-7 and END-3, in the bodies core's eval replay and
/// recorder have: a source of T yields the `delta<T>` an entry holds,
/// and a recorder stores `delta_value(input)` as one. A scalar, a
/// nullable and a set are told apart once T is known, and a value that
/// is no delta of the output's shape is rejected.
#[test]
fn a_generic_delta_is_published_and_recorded() {
    let checked = module(concat!(
        "struct EvalEntry<T> {\n",
        "    time: datetime\n",
        "    value: delta<T>\n",
        "}\n",
        "native const fn appended<T>(items: list<T>, item: T) -> list<T>\n",
        "fn eval_replay<T>(const items: list<EvalEntry<T>>) -> T {\n",
        "    for item in items {\n",
        "        yield item.time: item.value\n",
        "    }\n",
        "}\n",
        "fn eval_record<T>(input: T) {\n",
        "    cache entries: list<EvalEntry<T>> = []\n",
        "    inject clock, global_state\n",
        "    when valid(input) && modified(input) {\n",
        "        entries = appended(entries, EvalEntry<T>(\n",
        "            time: clock.evaluation_time,\n",
        "            value: delta_value(input)\n",
        "        ))\n",
        "    }\n",
        "    stop { put(global_state, \"result\", entries) }\n",
        "}\n",
        "fn positive(value: i64) -> i64 {\n",
        "    when {\n",
        "        if value > 0 { return value }\n",
        "    }\n",
        "}\n",
        "fn wired_positive(const items: list<EvalEntry<i64>>) {\n",
        "    let replayed = eval_replay<i64>(items)\n",
        "    let filtered = positive(replayed)\n",
        "    eval_record<i64>(filtered)\n",
        "}\n",
        // Once T is known the entry's value is that T's delta: the
        // scalar itself, the optional of a nullable, a set's delta.
        "const fn made(at: datetime, change: delta<set<str>>, members: set<str>) -> i64 {\n",
        "    let scalar = EvalEntry<i64>(time: at, value: 7)\n",
        "    let nullable = EvalEntry<i64?>(time: at, value: delta<i64?>())\n",
        "    let structural = EvalEntry<set<str>>(time: at, value: change)\n",
        "    let whole = EvalEntry<set<str>>(time: at, value: members)\n",
        "    let absent = EvalEntry<i64>(time: at, value: null)\n",
        "    return 1\n",
        "}\n",
        // An entry of another shape than the source's output; a whole
        // value where the entry holds a delta.
        "fn replay_other<T, U>(const items: list<EvalEntry<U>>) -> T {\n",
        "    for item in items {\n",
        "        yield item.time: item.value\n",
        "    }\n",
        "}\n",
        "fn record_whole<T>(input: T) {\n",
        "    cache entries: list<EvalEntry<T>> = []\n",
        "    inject clock\n",
        "    when {\n",
        "        entries = appended(entries, EvalEntry<T>(time: clock.evaluation_time, value: input))\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:37:54 type/type.mismatch EXPR-5",
            "m.hgl:38:50 type/type.mismatch TYPE-14",
            "m.hgl:43:26 type/type.mismatch EXPR-5",
            "m.hgl:50:86 type/type.mismatch EXPR-5",
        ]
    );
    assert_eq!(
        locals(&checked, "made")[3..],
        [
            "scalar: EvalEntry<i64>",
            "nullable: EvalEntry<i64?>",
            "structural: EvalEntry<set<str>>",
            "whole: EvalEntry<set<str>>",
            "absent: EvalEntry<i64>",
        ]
    );
}

/// TYPE-16: "A list's delta, for `list<V>` and `list<V, N>` alike, has
/// `updated`, each changed position with its delta; `removed`, the
/// positions that lost their value ... and `size_modified`" ("an
/// `i64?`"). "A property left out is empty, or null for ... a list's
/// `size_modified`." "A delta that names one member, key or position
/// both as added or updated and as removed is malformed. A constant one
/// is rejected (`delta.overlap`). A run makes no check."
#[test]
fn a_lists_delta_has_its_properties_and_a_constant_overlap_is_rejected() {
    let checked = module(concat!(
        "const fn uses(change: delta<list<i64, 2>>) -> i64 {\n",
        "    let moved = change.updated\n",
        "    let gone = change.removed\n",
        "    let size = change.size_modified\n",
        "    return 1\n",
        "}\n",
        "const fn shrunk(size: i64) -> delta<list<i64>> => delta<list<i64>>(size_modified: size)\n",
        "const fn placed(slot: i64, value: i64) -> delta<list<i64>> =>\n",
        "    delta<list<i64>>(updated: {slot: value}, removed: {slot,})\n",
        // A list's delta is no dictionary.
        "const fn plain() -> delta<list<i64>> => [0: 1]\n",
        // Constant overlaps, of a list, a dictionary and a set.
        "const fn listed() -> delta<list<i64>> => delta<list<i64>>(updated: {0: 1}, removed: {0,})\n",
        "const fn keyed() -> delta<dict<str, i64>> =>\n",
        "    delta<dict<str, i64>>(removed: {\"a\",}, updated: {\"a\": 1})\n",
        "const fn members() -> delta<set<str>> => delta<set<str>>(added: {\"a\",}, removed: {\"a\",})\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:11:41 type/type.mismatch EXPR-5",
            "m.hgl:12:86 type/delta.overlap TYPE-16",
            "m.hgl:14:54 type/delta.overlap TYPE-16",
            "m.hgl:15:83 type/delta.overlap TYPE-16",
        ]
    );
    assert_eq!(
        locals(&checked, "uses")[1..],
        ["moved: dict<i64, i64>", "gone: set<i64>", "size: i64?",]
    );
}

/// TYPE-16i: "A struct's `removed` holds the name of each field ... A name
/// in a struct's `removed` that is no field of the struct ... a constant one
/// rejects (`member.unknown`)." TYPE-16h.2: an overlap "rejects only where a
/// constant entry in `removed` names a field ... and the compiler can tell
/// that the field's property ... cannot be null". TYPE-16i.7: "A struct with
/// a field of its own named `removed` keeps that name for the field".
#[test]
fn a_structs_delta_names_the_fields_that_lost_their_value() {
    let checked = module(concat!(
        "struct Pair {\n    a: i64\n    b: i64\n    tag: i64?\n}\n",
        "struct Own {\n    removed: i64\n}\n",
        "const B: str = \"b\"\n",
        "const fn uses(change: delta<Pair>, own: delta<Own>) -> i64 {\n",
        "    let gone = change.removed\n",
        "    let field = own.removed\n",
        "    return 1\n",
        "}\n",
        // What only the run knows, and what may be null, is no overlap.
        "const fn named(name: str) -> delta<Pair> => delta<Pair>(b: 1, removed: {name,})\n",
        "const fn may(b: i64?) -> delta<Pair> => delta<Pair>(b: b, removed: {\"b\",})\n",
        "const fn nothing() -> delta<Pair> => delta<Pair>(b: null, removed: {\"b\",})\n",
        "const fn other() -> delta<Pair> => delta<Pair>(a: 1, removed: {\"b\", \"tag\"})\n",
        "const fn own() -> delta<Own> => delta<Own>(removed: 2)\n",
        // Line 21 on: each a rejection.
        "const fn both() -> delta<Pair> => delta<Pair>(b: 1, removed: {\"b\",})\n",
        "const fn before() -> delta<Pair> => delta<Pair>(removed: {B,}, b: 1)\n",
        "const fn null_set() -> delta<Pair> => delta<Pair>(tag: delta<i64?>(), removed: {\"tag\",})\n",
        "const fn stranger() -> delta<Pair> => delta<Pair>(removed: {\"c\",})\n",
        "const fn names() -> delta<Own> => delta<Own>(removed: {\"removed\",})\n",
        "const fn numbers() -> delta<Pair> => delta<Pair>(removed: {1,})\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:21:63 type/delta.overlap TYPE-16",
            "m.hgl:22:67 type/delta.overlap TYPE-16",
            "m.hgl:23:81 type/delta.overlap TYPE-16",
            "m.hgl:24:61 name/member.unknown TYPE-16",
            "m.hgl:25:55 type/type.mismatch EXPR-5",
            "m.hgl:26:60 type/type.mismatch EXPR-5",
        ]
    );
    assert_eq!(
        locals(&checked, "uses")[2..],
        ["gone: set<str>", "field: i64?"]
    );
}

/// GEN-7, TYPE-16h.2, TYPE-16i: a name or a position in `removed` that a generic
/// value parameter gives is judged in each instance.
#[test]
fn a_generic_removal_is_judged_in_each_instance() {
    let checked = module(concat!(
        "struct Pair {\n a: i64\n b: i64\n}\n",
        "const fn drop_at<const K: i64>() -> delta<tuple<i64, i64>> =>\n",
        "    delta<tuple<i64, i64>>(removed: {K,})\n",
        "const fn beside<const K: i64>() -> delta<tuple<i64, i64>> =>\n",
        "    delta<tuple<i64, i64>>(updated: (1, null), removed: {K,})\n",
        "const fn drop_name<const K: str>() -> delta<Pair> =>\n",
        "    delta<Pair>(a: 1, removed: {K,})\n",
        "test t {\n",
        "    let a = drop_at<1>()\n",
        "    let b = drop_at<2>()\n",
        "    let c = drop_at<-1>()\n",
        "    let d = beside<1>()\n",
        "    let e = beside<0>()\n",
        "    let f = drop_name<\"b\">()\n",
        "    let g = drop_name<\"missing\">()\n",
        "    let h = drop_name<\"a\">()\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:13 type/delta.index_bounds TYPE-16",
            "m.hgl:15:13 type/delta.index_bounds TYPE-16",
            "m.hgl:17:13 type/delta.overlap TYPE-16",
            "m.hgl:19:13 name/member.unknown TYPE-16",
            "m.hgl:20:13 type/delta.overlap TYPE-16",
        ],
        "{}",
        checked.report
    );
}

/// FMT-5, TYPE-16c: a tuple's delta has a text, and so has a collection's delta
/// of tuples, one that names no change among them.
#[test]
fn a_tuples_delta_has_a_text() {
    let checked = module(concat!(
        "const fn none() -> str => convert<str>(delta<list<tuple<i64, i64>>>())\n",
        "const fn one(change: delta<tuple<f64, str>>) -> str => convert<str>(change)\n",
        "const fn alone(change: delta<tuple<f64>>) -> str => convert<str>(change)\n",
        "const fn keyed(change: delta<dict<str, tuple<i64, i64?>>>) -> str => convert<str>(change)\n",
        "const fn placed(change: delta<list<tuple<i64, i64>, 2>>) -> str => format(\"{}\", change)\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// TYPE-16 and EXPR-9: static overlap and bounds checks inspect entries
/// in braced collection arguments, including alongside bracketed ones.
#[test]
fn braced_delta_arguments_check_constant_entries() {
    let checked = module(concat!(
        "const fn non_overlapping() -> delta<list<i64, 2>> => delta<list<i64, 2>>(updated: {1: 5}, removed: {0,})\n",
        "const fn symbolic(k: i64) -> delta<list<i64>> => delta<list<i64>>(updated: {k: 5}, removed: {k,})\n",
        "const fn sets() -> delta<set<str>> => delta<set<str>>(added: {\"a\",}, removed: {\"a\",})\n",
        "const fn books() -> delta<dict<str, i64>> => delta<dict<str, i64>>(updated: {\"a\": 1}, removed: {\"a\",})\n",
        "const fn both() -> delta<list<i64, 2>> => delta<list<i64, 2>>(updated: {1: 1}, removed: {1,})\n",
        "const fn high() -> delta<list<i64, 2>> => delta<list<i64, 2>>(updated: {2: 1})\n",
        "const fn low() -> delta<list<i64, 2>> => delta<list<i64, 2>>(removed: {-1,})\n",
    ));
    let codes: Vec<_> = checked
        .findings
        .iter()
        .map(|finding| finding.code.as_str())
        .collect();
    assert_eq!(
        codes,
        [
            "type/delta.overlap",
            "type/delta.overlap",
            "type/delta.overlap",
            "type/delta.index_bounds",
            "type/delta.index_bounds"
        ]
    );
}

/// TYPE-16f.7 (#1310): "An `updated` entry at or past the size that a
/// `size_modified` written in the same delta gives contradicts it:
/// where the compiler sees both, a constant delta whose size is no
/// reduction, it rejects (`delta.index_bounds`)". The entry's value
/// plays no part in the contradiction, a position below the size is
/// admitted, and a negative `size_modified` is a count to reduce by,
/// whose new size the compiler does not see.
#[test]
fn a_constant_updated_position_rejects_at_or_past_a_constant_size_modified() {
    let checked = module(concat!(
        "const SIZE: i64 = 1\n",
        "const fn moved(reading: i64) -> delta<list<i64>> =>\n",
        "    delta<list<i64>>(updated: {3: reading}, size_modified: 1)\n",
        "const fn written(reading: i64) -> delta<list<i64>> =>\n",
        "    delta<list<i64>>(updated: {3: 5}, size_modified: 1)\n",
        "const fn before(reading: i64) -> delta<list<i64>> =>\n",
        "    delta<list<i64>>(updated: {0: reading}, size_modified: 1)\n",
        "const fn reduced(reading: i64) -> delta<list<i64>> =>\n",
        "    delta<list<i64>>(updated: {3: reading}, size_modified: -1)\n",
        "const fn symbolic(slot: i64, reading: i64) -> delta<list<i64>> =>\n",
        "    delta<list<i64>>(updated: {slot: reading}, size_modified: 1)\n",
        // A size of zero leaves no updated position.
        "const fn empty() -> delta<list<i64>> =>\n",
        "    delta<list<i64>>(updated: {0: 1}, size_modified: 0)\n",
        // The size is a constant the one reader reads by value.
        "const fn named(reading: i64) -> delta<list<i64>> =>\n",
        "    delta<list<i64>>(updated: {3: reading}, size_modified: SIZE)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:32 type/delta.index_bounds TYPE-16",
            "m.hgl:6:32 type/delta.index_bounds TYPE-16",
            "m.hgl:14:32 type/delta.index_bounds TYPE-16",
            "m.hgl:16:32 type/delta.index_bounds TYPE-16",
        ],
        "{}",
        checked.report
    );
}

/// TYPE-16f.1 and GEN-7 (#1693): a bound that names a generic value
/// parameter is held in each instance, which reads the body again with
/// the parameter's argument in place. A generic `size_modified`, a
/// generic updated key and a generic fixed-list size each reject at the
/// call of an instance whose value makes them out of bounds; the
/// instances that keep them in bounds pass.
#[test]
fn a_generic_delta_bound_is_held_in_each_instance() {
    let checked = module(concat!(
        "const fn resized<const N: i64>(reading: i64) -> delta<list<i64>> =>\n",
        "    delta<list<i64>>(updated: {1: reading}, size_modified: N)\n",
        "const fn keyed<const K: i64>(reading: i64) -> delta<list<i64>> =>\n",
        "    delta<list<i64>>(updated: {K: reading}, size_modified: 2)\n",
        "const fn fixed<const N: i64>() -> delta<list<i64, N>> =>\n",
        "    delta<list<i64, N>>(updated: {2: 1})\n",
        "test t {\n",
        "    let one: delta<list<i64>> = resized<1>(5)\n",
        "    let two: delta<list<i64>> = resized<2>(5)\n",
        "    let k3: delta<list<i64>> = keyed<3>(5)\n",
        "    let k1: delta<list<i64>> = keyed<1>(5)\n",
        "    let f2: delta<list<i64, 2>> = fixed<2>()\n",
        "    let f3: delta<list<i64, 3>> = fixed<3>()\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:33 type/delta.index_bounds TYPE-16",
            "m.hgl:11:32 type/delta.index_bounds TYPE-16",
            "m.hgl:13:35 type/delta.index_bounds TYPE-16",
        ],
        "{}",
        checked.report
    );
}

/// TYPE-16 and TYPE-9: `delta<atomic<W?>>` for a composite W (a list, a
/// struct or a tuple) is a type of its own with property `value: W?`,
/// keeps its spelling, is constructed by name, is its own delta and
/// atomic, and rejects unknown/duplicate/non-nullable constructors and
/// unstable key storage.
#[test]
fn atomic_nullable_composite_delta_is_an_optional_of_its_own() {
    let checked = module(concat!(
        "struct Quote { bid: f64 }\n",
        "const fn shapes(\n",
        "    a: delta<atomic<list<i64>?>>,\n",
        "    b: delta<atomic<Quote?>>,\n",
        "    c: delta<atomic<tuple<i64, str>?>>,\n",
        "    d: delta<delta<atomic<list<i64>?>>>,\n",
        "    f: delta<atomic<list<i64>>>,\n",
        "    g: delta<atomic<Quote>>,\n",
        "    h: delta<atomic<tuple<i64, str>>>,\n",
        ") -> i64 => 1\n",
        "fn atomic_of_delta(e: atomic<delta<atomic<list<i64>?>>>) -> delta<atomic<list<i64>?>> => e\n",
        "const fn own_ok(maybe: list<i64>?, maybe_q: Quote?) -> i64 {\n",
        "    let empty_list: delta<atomic<list<i64>?>> = delta<atomic<list<i64>?>>()\n",
        "    let full_list: delta<atomic<list<i64>?>> = delta<atomic<list<i64>?>>(value: [1, 2])\n",
        "    let null_list: delta<atomic<list<i64>?>> = delta<atomic<list<i64>?>>(value: null)\n",
        "    let opt_list: delta<atomic<list<i64>?>> = delta<atomic<list<i64>?>>(value: maybe)\n",
        "    let read_list: list<i64>? = full_list.value\n",
        "    let empty_q: delta<atomic<Quote?>> = delta<atomic<Quote?>>()\n",
        "    let full_q: delta<atomic<Quote?>> = delta<atomic<Quote?>>(value: Quote(bid: 1.5))\n",
        "    let opt_q: delta<atomic<Quote?>> = delta<atomic<Quote?>>(value: maybe_q)\n",
        "    let read_q: Quote? = full_q.value\n",
        "    let empty_t: delta<atomic<tuple<i64, str>?>> = delta<atomic<tuple<i64, str>?>>()\n",
        "    let full_t: delta<atomic<tuple<i64, str>?>> = delta<atomic<tuple<i64, str>?>>(value: (1, \"a\"))\n",
        "    let read_t: tuple<i64, str>? = full_t.value\n",
        "    return 1\n",
        "}\n",
        "const fn own_bad(d: delta<atomic<list<i64>?>>, other_d: delta<list<i64>?>) -> i64 {\n",
        "    let as_whole: list<i64>? = d\n",
        "    let as_list_delta: delta<list<i64>?> = d\n",
        "    let from_list_delta: delta<atomic<list<i64>?>> = other_d\n",
        "    let missing = d.other\n",
        "    var held = d\n",
        "    held.value = [1]\n",
        "    let bad_arg = delta<atomic<list<i64>?>>(other: [1])\n",
        "    let dup_arg = delta<atomic<list<i64>?>>(value: [1], value: [2])\n",
        "    let non_null_list = delta<atomic<list<i64>>>(value: [1, 2])\n",
        "    let non_null_tuple = delta<atomic<tuple<i64, str>>>(value: (1, \"a\"))\n",
        "    let non_null_struct = delta<atomic<Quote>>()\n",
        "    return 1\n",
        "}\n",
        "const fn unstable_key(s: set<delta<atomic<list<f64>?>>>) -> i64 => 1\n",
    ));
    assert_eq!(
        locals(&checked, "shapes"),
        [
            "a: delta<atomic<list<i64>?>>",
            "b: delta<atomic<Quote?>>",
            "c: delta<atomic<tuple<i64, str>?>>",
            "d: delta<atomic<list<i64>?>>",
            "f: list<i64>",
            "g: Quote",
            "h: tuple<i64, str>",
        ]
    );
    assert_eq!(
        locals(&checked, "atomic_of_delta"),
        ["e: delta<atomic<list<i64>?>>"]
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:29:32 type/type.mismatch EXPR-5",
            "m.hgl:30:44 type/type.mismatch EXPR-5",
            "m.hgl:31:54 type/type.mismatch EXPR-5",
            "m.hgl:32:21 name/member.unknown TYPE-16",
            "m.hgl:34:5 name/binding.immutable TYPE-16",
            "m.hgl:35:45 name/delta.argument_name TYPE-16",
            "m.hgl:36:57 name/delta.duplicate_argument TYPE-16",
            "m.hgl:37:50 name/delta.argument_name TYPE-16",
            "m.hgl:38:57 name/delta.argument_name TYPE-16",
            "m.hgl:39:27 name/delta.argument_name TYPE-16",
            "m.hgl:42:30 type/key.unstable TYPE-1",
        ]
    );
}

/// TYPE-16, TIME-7 and TST-16: `delta<atomic<W?>>` is the delta wherever
/// the atomic stands: a struct's field, a tuple's position, a list's and
/// a dictionary's `updated` entry, a generic field given a nullable,
/// `delta_value` of such a connection, a `return` of it, and a trace of
/// it — checked for both a list and a struct/tuple under the atomic.
#[test]
fn atomic_nullable_composite_delta_everywhere_it_stands() {
    let checked = module(concat!(
        "struct Quote { bid: f64 }\n",
        "struct Page {\n",
        "    lines: atomic<list<i64>?>\n",
        "    title: str\n",
        "}\n",
        "struct Card {\n",
        "    quote: atomic<Quote?>\n",
        "    pair: atomic<tuple<i64, str>?>\n",
        "}\n",
        "struct Snapshot<T> { v: atomic<T> }\n",
        "const fn containers_ok() -> i64 {\n",
        "    let p_none: delta<Page> = delta<Page>()\n",
        "    let p_unchanged: delta<Page> = delta<Page>(lines: null)\n",
        "    let p_null: delta<Page> = delta<Page>(lines: delta<atomic<list<i64>?>>())\n",
        "    let p_bare: delta<Page> = delta<Page>(lines: [1, 2])\n",
        "    let p_empty: delta<Page> = delta<Page>(lines: [])\n",
        "    let p_val: delta<Page> = delta<Page>(lines: delta<atomic<list<i64>?>>(value: [1, 2]))\n",
        "    let p_prop: delta<atomic<list<i64>?>>? = p_null.lines\n",
        "    let c_ok: delta<Card> = delta<Card>(quote: delta<atomic<Quote?>>(), pair: (1, \"a\"))\n",
        "    let c_q: delta<atomic<Quote?>>? = c_ok.quote\n",
        "    let c_p: delta<atomic<tuple<i64, str>?>>? = c_ok.pair\n",
        "    let tup_l: delta<tuple<atomic<list<i64>?>, str>> = (delta<atomic<list<i64>?>>(), null)\n",
        "    let tup_l2: delta<tuple<atomic<list<i64>?>, str>> = ([1, 2], \"x\")\n",
        "    let tup_q: delta<tuple<atomic<Quote?>, i64>> = (Quote(bid: 1.0), null)\n",
        "    let list_d: delta<list<atomic<list<i64>?>>> =\n",
        "        delta<list<atomic<list<i64>?>>>(updated: {0: delta<atomic<list<i64>?>>(), 1: [1, 2], 2: []})\n",
        "    let dict_d: delta<dict<str, atomic<Quote?>>> =\n",
        "        delta<dict<str, atomic<Quote?>>>(updated: {\"a\": delta<atomic<Quote?>>(), \"b\": Quote(bid: 2.0)})\n",
        "    let list_t: delta<list<atomic<tuple<i64, str>?>>> =\n",
        "        delta<list<atomic<tuple<i64, str>?>>>(updated: {0: (1, \"a\"), 1: delta<atomic<tuple<i64, str>?>>()})\n",
        "    let snap_l: delta<Snapshot<list<i64>?>> = delta<Snapshot<list<i64>?>>(v: delta<atomic<list<i64>?>>())\n",
        "    let snap_l_prop: delta<atomic<list<i64>?>>? = snap_l.v\n",
        "    let snap_q: delta<Snapshot<Quote?>> = delta<Snapshot<Quote?>>(v: Quote(bid: 3.0))\n",
        "    let snap_q_prop: delta<atomic<Quote?>>? = snap_q.v\n",
        "    let snap_i: delta<Snapshot<i64?>> = delta<Snapshot<i64?>>(v: delta<i64?>())\n",
        "    let snap_i_prop: delta<i64?>? = snap_i.v\n",
        "    let snap_plain: delta<Snapshot<list<i64>>> = delta<Snapshot<list<i64>>>(v: [1])\n",
        "    let snap_plain_prop: list<i64>? = snap_plain.v\n",
        "    return 1\n",
        "}\n",
        "const fn containers_bad(s: delta<Snapshot<list<i64>?>>) -> i64 {\n",
        "    let field_wrong: delta<Page> = delta<Page>(lines: 3)\n",
        "    let field_list_delta: delta<Page> =\n",
        "        delta<Page>(lines: delta<list<i64>?>(value: delta<list<i64>>(updated: {0: 1})))\n",
        "    let card_wrong: delta<Card> = delta<Card>(quote: delta<Quote>(bid: 1.0))\n",
        "    let tup_wrong: delta<tuple<atomic<list<i64>?>, str>> = (delta<list<i64>?>(), null)\n",
        "    let snap_wrong: list<i64>? = s.v\n",
        "    return 1\n",
        "}\n",
        "fn relay_list(x: atomic<list<i64>?>) -> atomic<list<i64>?> {\n",
        "    when {\n",
        "        let d: delta<atomic<list<i64>?>> = delta_value(x)\n",
        "        return d\n",
        "    }\n",
        "}\n",
        "fn emit_list(x: atomic<list<i64>?>) -> atomic<list<i64>?> {\n",
        "    when {\n",
        "        if x == null { return delta<atomic<list<i64>?>>() }\n",
        "        return delta<atomic<list<i64>?>>(value: [1, 2])\n",
        "    }\n",
        "}\n",
        "fn emit_list_whole(x: atomic<list<i64>?>) -> atomic<list<i64>?> {\n",
        "    when {\n",
        "        if x == null { return null }\n",
        "        return [1, 2]\n",
        "    }\n",
        "}\n",
        "fn relay_quote(q: atomic<Quote?>) -> atomic<Quote?> {\n",
        "    when {\n",
        "        let d: delta<atomic<Quote?>> = delta_value(q)\n",
        "        return d\n",
        "    }\n",
        "}\n",
        "fn bad_returns(x: atomic<list<i64>?>) -> atomic<list<i64>?> {\n",
        "    when {\n",
        "        let wrong: list<i64>? = delta_value(x)\n",
        "        return delta<list<i64>?>(value: delta<list<i64>>(updated: {0: 1}))\n",
        "    }\n",
        "}\n",
        "fn bad_quote_return(q: atomic<Quote?>) -> atomic<Quote?> {\n",
        "    when {\n",
        "        return delta<Quote>(bid: 1.0)\n",
        "    }\n",
        "}\n",
        "const fn see_list(entries: list<tuple<datetime, delta<atomic<list<i64>?>>>>) -> i64 => 1\n",
        "const fn see_list_bad(entries: list<tuple<datetime, list<i64>?>>) -> i64 => 1\n",
        "const fn see_quote(entries: list<tuple<datetime, delta<atomic<Quote?>>>>) -> i64 => 1\n",
        "test trace_shapes {\n",
        "    let t = eval relay_list(x: [null, [1, 2], delta<atomic<list<i64>?>>(), delta<atomic<list<i64>?>>(value: [3])])\n",
        "    assert t == [null, [1, 2], delta<atomic<list<i64>?>>(), [3]]\n",
        "    let ok_l = see_list(t)\n",
        "    let bad_l = see_list_bad(t)\n",
        "    let tq = eval relay_quote(q: [null, Quote(bid: 1.0), delta<atomic<Quote?>>()])\n",
        "    let ok_q = see_quote(tq)\n",
        "    let bad_cell = eval relay_list(x: [delta<list<i64>?>()])\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:43:55 type/type.mismatch EXPR-5",
            "m.hgl:45:28 type/type.mismatch EXPR-5",
            "m.hgl:46:54 type/type.mismatch EXPR-5",
            "m.hgl:47:61 type/type.mismatch EXPR-5",
            "m.hgl:48:34 type/type.mismatch EXPR-5",
            "m.hgl:77:33 type/type.mismatch EXPR-5",
            "m.hgl:78:16 type/type.mismatch EXPR-5",
            "m.hgl:83:16 type/type.mismatch EXPR-5",
            "m.hgl:93:30 type/type.mismatch EXPR-5",
            "m.hgl:96:40 type/type.mismatch EXPR-5",
        ]
    );
    assert!(
        checked
            .report
            .contains("the property `lines` is `delta<atomic<list<i64>?>>?`"),
        "{}",
        checked.report
    );
}

/// TYPE-16 and TYPE-14: W is admitted where `delta<atomic<W?>>` is
/// expected, and `null` rejects with a note naming `delta<atomic<W?>>()`.
#[test]
fn atomic_nullable_composite_bare_value_and_null_rejection() {
    let checked = module(concat!(
        "struct Quote { bid: f64 }\n",
        "const fn bare_ok() -> i64 {\n",
        "    let a: delta<atomic<list<i64>?>> = [1, 2]\n",
        "    let b: delta<atomic<list<i64>?>> = []\n",
        "    let c: delta<atomic<Quote?>> = Quote(bid: 1.0)\n",
        "    let d: delta<atomic<tuple<i64, str>?>> = (1, \"a\")\n",
        "    let e: delta<list<atomic<list<i64>?>>> = delta<list<atomic<list<i64>?>>>(updated: {0: [1, 2]})\n",
        "    return 1\n",
        "}\n",
        "const fn null_rejected() -> i64 {\n",
        "    let a: delta<atomic<list<i64>?>> = null\n",
        "    let b: delta<list<atomic<list<i64>?>>> = delta<list<atomic<list<i64>?>>>(updated: {0: null})\n",
        "    let c: delta<dict<str, atomic<Quote?>>> = delta<dict<str, atomic<Quote?>>>(updated: {\"k\": null})\n",
        "    let d: delta<list<atomic<tuple<i64, str>?>>> = delta<list<atomic<tuple<i64, str>?>>>(updated: {0: null})\n",
        "    return 1\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:12:40 type/type.mismatch TYPE-14",
            "m.hgl:13:91 type/type.mismatch TYPE-14",
            "m.hgl:14:95 type/type.mismatch TYPE-14",
            "m.hgl:15:103 type/type.mismatch TYPE-14",
        ]
    );
    assert!(
        checked
            .report
            .contains("a published null is `delta<atomic<list<i64>?>>()`"),
        "{}",
        checked.report
    );
    assert!(
        checked
            .report
            .contains("a published null is `delta<atomic<Quote?>>()`"),
        "{}",
        checked.report
    );
    assert!(
        checked
            .report
            .contains("a published null is `delta<atomic<tuple<i64, str>?>>()`"),
        "{}",
        checked.report
    );
}

/// TYPE-9, TYPE-11, TYPE-16, TIME-7 and TST-16: `atomic<i64?>` still
/// normalizes to `i64?`; a window of a nullable composite V has delta
/// `delta<atomic<V>>`, while a window of `f64?` still has `delta<f64?>`.
#[test]
fn atomic_nullable_scalar_and_windows_of_nullable_composites() {
    let checked = module(concat!(
        "struct Quote { bid: f64 }\n",
        "const fn scalar_atomic_unchanged(\n",
        "    a: delta<atomic<i64?>>,\n",
        "    b: delta<rolling_window<f64?, 3>>,\n",
        "    c: delta<rolling_window<list<i64>?, 3>>,\n",
        "    d: delta<rolling_window<Quote?, 3>>,\n",
        "    e: delta<rolling_window<tuple<i64, str>?, 3>>,\n",
        ") -> i64 {\n",
        "    let ok_scalar: delta<list<atomic<i64?>>> = delta<list<atomic<i64?>>>(updated: {0: 3})\n",
        "    let ok_win_f64: delta<rolling_window<f64?, 3>> = delta<f64?>(value: 1.0)\n",
        "    let ok_win_list: delta<rolling_window<list<i64>?, 3>> = delta<atomic<list<i64>?>>(value: [1, 2])\n",
        "    let ok_win_list_null: delta<rolling_window<list<i64>?, 3>> = delta<atomic<list<i64>?>>()\n",
        "    let ok_win_list_bare: delta<rolling_window<list<i64>?, 3>> = [1, 2]\n",
        "    let ok_win_quote: delta<rolling_window<Quote?, 3>> = delta<atomic<Quote?>>(value: Quote(bid: 1.0))\n",
        "    let ok_win_tuple: delta<rolling_window<tuple<i64, str>?, 3>> = delta<atomic<tuple<i64, str>?>>(value: (1, \"a\"))\n",
        "    return 1\n",
        "}\n",
        "const fn bad_scalar_and_windows() -> i64 {\n",
        "    let bad_scalar_null: delta<list<atomic<i64?>>> = delta<list<atomic<i64?>>>(updated: {0: null})\n",
        "    let bad_win_list: delta<rolling_window<list<i64>?, 3>> =\n",
        "        delta<list<i64>?>(value: delta<list<i64>>(updated: {0: 1}))\n",
        "    let bad_win_quote: delta<rolling_window<Quote?, 3>> =\n",
        "        delta<Quote?>(value: delta<Quote>(bid: 1.0))\n",
        "    let bad_non_null_win = delta<rolling_window<list<i64>, 3>>()\n",
        "    return 1\n",
        "}\n",
        "fn win_relay(w: rolling_window<list<i64>?, 3>) -> rolling_window<list<i64>?, 3> {\n",
        "    when {\n",
        "        let d: delta<atomic<list<i64>?>> = delta_value(w)\n",
        "        return d\n",
        "    }\n",
        "}\n",
        "fn win_emit(w: rolling_window<Quote?, 3>) -> rolling_window<Quote?, 3> {\n",
        "    when {\n",
        "        return delta<atomic<Quote?>>()\n",
        "    }\n",
        "}\n",
        "fn win_bad_return(w: rolling_window<list<i64>?, 3>) -> rolling_window<list<i64>?, 3> {\n",
        "    when {\n",
        "        return delta<list<i64>?>(value: delta<list<i64>>(updated: {0: 1}))\n",
        "    }\n",
        "}\n",
        "const fn see_win(entries: list<tuple<datetime, delta<atomic<list<i64>?>>>>) -> i64 => 1\n",
        "test win_trace {\n",
        "    let t = eval win_relay(w: [null, [1, 2], delta<atomic<list<i64>?>>()])\n",
        "    let seen = see_win(t)\n",
        "}\n",
    ));
    assert_eq!(
        locals(&checked, "scalar_atomic_unchanged")[..5],
        [
            "a: delta<i64?>",
            "b: delta<f64?>",
            "c: delta<atomic<list<i64>?>>",
            "d: delta<atomic<Quote?>>",
            "e: delta<atomic<tuple<i64, str>?>>",
        ]
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:20:93 type/type.mismatch TYPE-14",
            "m.hgl:22:9 type/type.mismatch EXPR-5",
            "m.hgl:24:9 type/type.mismatch EXPR-5",
            "m.hgl:25:28 name/delta.argument_name TYPE-16",
            "m.hgl:41:16 type/type.mismatch EXPR-5",
        ]
    );
    assert!(
        checked
            .report
            .contains("a published null is `delta<i64?>()`"),
        "{}",
        checked.report
    );
}

/// GEN-2, TYPE-9, TYPE-11, TYPE-16 and TIME-7: symbolic `delta<atomic<T>>`
/// and `delta<rolling_window<T, M>>` resolve `T` from concrete arguments
/// at a call (both non-nullable values and optional deltas), and a generic
/// window/atomic hook publishes `delta_value` of its own shape while a
/// concrete non-nullable window still rejects a delta that is not its V.
#[test]
fn generic_atomic_and_window_deltas_infer_and_publish() {
    let checked = module(concat!(
        "struct Quote { bid: f64 }\n",
        "const fn take_atomic<T>(d: delta<atomic<T>>) -> list<T> => []\n",
        "const fn take_atomic_opt<T>(d: delta<atomic<T?>>) -> list<T> => []\n",
        "const fn take_window<T>(d: delta<rolling_window<T, 3>>) -> list<T> => []\n",
        "const fn calls_ok(\n",
        "    a_list: delta<atomic<list<i64>>>,\n",
        "    a_i64: delta<atomic<i64>>,\n",
        "    a_quote: delta<atomic<Quote>>,\n",
        "    a_opt_list: delta<atomic<list<i64>?>>,\n",
        "    a_opt_i64: delta<atomic<i64?>>,\n",
        "    a_opt_quote: delta<atomic<Quote?>>,\n",
        "    w_i64: delta<rolling_window<i64, 3>>,\n",
        "    w_list: delta<rolling_window<list<i64>, 3>>,\n",
        "    w_opt_f64: delta<rolling_window<f64?, 3>>,\n",
        "    w_opt_list: delta<rolling_window<list<i64>?, 3>>,\n",
        "    w_opt_quote: delta<rolling_window<Quote?, 3>>,\n",
        ") -> i64 {\n",
        "    let c1 = take_atomic(a_list)\n",
        "    let c2 = take_atomic(a_i64)\n",
        "    let c3 = take_atomic(a_quote)\n",
        "    let c4 = take_atomic(a_opt_list)\n",
        "    let c5 = take_atomic(a_opt_i64)\n",
        "    let c6 = take_atomic(a_opt_quote)\n",
        "    let c7 = take_atomic_opt(a_opt_list)\n",
        "    let c8 = take_atomic_opt(a_opt_i64)\n",
        "    let c9 = take_atomic_opt([1, 2])\n",
        "    let c10 = take_atomic_opt(3)\n",
        "    let c11 = take_window(w_i64)\n",
        "    let c12 = take_window(w_list)\n",
        "    let c13 = take_window(w_opt_f64)\n",
        "    let c14 = take_window(w_opt_list)\n",
        "    let c15 = take_window(w_opt_quote)\n",
        "    return 1\n",
        "}\n",
        "const fn calls_bad(maybe: list<i64>?) -> i64 {\n",
        "    let bad1 = take_atomic(maybe)\n",
        "    let bad2 = take_window(maybe)\n",
        "    return 1\n",
        "}\n",
        "fn relay_window<T>(w: rolling_window<T, 3>) -> rolling_window<T, 3> {\n",
        "    when {\n",
        "        let d: delta<rolling_window<T, 3>> = delta_value(w)\n",
        "        return d\n",
        "    }\n",
        "}\n",
        "fn relay_window_bounds<T>(w: rolling_window<T, 3>) -> rolling_window<T, 5> {\n",
        "    when { return delta_value(w) }\n",
        "}\n",
        "fn relay_atomic<T>(x: atomic<T>) -> atomic<T> {\n",
        "    when { return delta_value(x) }\n",
        "}\n",
        "fn relay_atomic_to_window<T>(x: atomic<T>) -> rolling_window<T, 3> {\n",
        "    when { return delta_value(x) }\n",
        "}\n",
        "fn use_relays(\n",
        "    wi: rolling_window<i64, 3>,\n",
        "    wf: rolling_window<f64?, 3>,\n",
        "    wl: rolling_window<list<i64>, 3>,\n",
        "    wol: rolling_window<list<i64>?, 3>,\n",
        "    al: atomic<list<i64>>,\n",
        "    aol: atomic<list<i64>?>,\n",
        ") -> rolling_window<list<i64>?, 3> {\n",
        "    let r1 = relay_window(wi)\n",
        "    let r2 = relay_window(wf)\n",
        "    let r3 = relay_window(wl)\n",
        "    let r4 = relay_window(wol)\n",
        "    let r5 = relay_window_bounds(wol)\n",
        "    let r6 = relay_atomic(al)\n",
        "    let r7 = relay_atomic(aol)\n",
        "    let r8 = relay_atomic_to_window(aol)\n",
        "    return r4\n",
        "}\n",
        "fn bad_concrete_window_list(w: rolling_window<list<i64>, 3>) -> rolling_window<list<i64>, 3> {\n",
        "    when { return delta<list<i64>>(updated: {0: 1}) }\n",
        "}\n",
        "fn bad_concrete_window_opt(w: rolling_window<list<i64>, 3>) -> rolling_window<list<i64>, 3> {\n",
        "    when { return delta<atomic<list<i64>?>>() }\n",
        "}\n",
        "fn bad_concrete_window_i64(w: rolling_window<i64, 3>) -> rolling_window<i64, 3> {\n",
        "    when { return delta<i64?>(value: 1) }\n",
        "}\n",
        "fn bad_generic_window<T>(w: rolling_window<T, 3>) -> rolling_window<T, 3> {\n",
        "    when { return delta<list<i64>>(updated: {0: 1}) }\n",
        "}\n",
    ));
    assert_eq!(
        locals(&checked, "calls_ok")[11..],
        [
            "c1: list<list<i64>>",
            "c2: list<i64>",
            "c3: list<Quote>",
            "c4: list<list<i64>?>",
            "c5: list<i64?>",
            "c6: list<Quote?>",
            "c7: list<list<i64>>",
            "c8: list<i64>",
            "c9: list<list<i64>>",
            "c10: list<i64>",
            "c11: list<i64>",
            "c12: list<list<i64>>",
            "c13: list<f64?>",
            "c14: list<list<i64>?>",
            "c15: list<Quote?>",
        ]
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:37:28 type/type.mismatch EXPR-5",
            "m.hgl:38:28 type/type.mismatch EXPR-5",
            "m.hgl:75:19 type/type.mismatch EXPR-5",
            "m.hgl:78:19 type/type.mismatch EXPR-5",
            "m.hgl:81:19 type/type.mismatch EXPR-5",
            "m.hgl:84:19 type/type.mismatch EXPR-5",
        ]
    );
}

/// TYPE-16, ERR-9: recovery at a missing argument list leaves the
/// constructor unread. A written empty list still checks its shape.
#[test]
fn missing_and_empty_delta_argument_lists_are_distinct() {
    let prefix = "module m\nconst fn f() -> delta<i64> => delta<i64>";
    let missing = common::check_broken(&[("m.hgl", prefix)]);
    assert!(missing.front_end_errors > 0);
    assert!(missing.summary().is_empty(), "{}", missing.report);
    let empty = common::check(&[("m.hgl", &format!("{prefix}()\n"))]);
    assert!(
        empty.report.contains("delta.argument_name"),
        "{}",
        empty.report
    );
}

/// TYPE-8, TYPE-16a, TYPE-16d, GEN-7 (#2082): `delta<any>` is `any`, which has
/// no constructor, written or as an instance gives it. `delta<any?>` is a type
/// of its own, and has one.
#[test]
fn the_delta_of_a_box_has_no_constructor() {
    let checked = module(concat!(
        "const fn made<T>() -> delta<T> => delta<T>()\n",
        "const fn good() -> delta<any?> => delta<any?>()\n",
        "const fn good_value() -> delta<any?> => delta<any?>(value: 1)\n",
        "const fn good_instance() -> delta<any?> => made<any?>()\n",
        "const fn empty() -> any => delta<any>()\n",
        "const fn named() -> any => delta<any>(value: 1)\n",
        "const fn instance() -> any => made<any>()\n",
    ));
    let summary = checked.summary();
    assert_eq!(summary.len(), 3, "{}", checked.report);
    for report in &summary {
        assert!(
            report.ends_with("name/delta.argument_name TYPE-16"),
            "{}",
            checked.report
        );
    }
}

/// TYPE-10, TYPE-16e, ERR-18: a position error takes precedence in the same phase.
#[test]
fn a_constant_size_change_rejects_a_fixed_delta() {
    let checked = module(
        "test t {
    let kept = delta<list<i64, 2>>(size_modified: 2)
    let smaller = delta<list<i64, 2>>(size_modified: 1)
    let reduced = delta<list<i64, 2>>(size_modified: -1)
    let outside = delta<list<i64, 2>>(updated: {1: 9}, size_modified: 1)
}",
    );
    let codes: Vec<_> = checked
        .findings
        .iter()
        .map(|finding| finding.code.as_str())
        .collect();
    assert_eq!(
        codes,
        [
            "type/delta.size_mismatch",
            "type/delta.size_mismatch",
            "type/delta.index_bounds"
        ],
        "{}",
        checked.report
    );
}
