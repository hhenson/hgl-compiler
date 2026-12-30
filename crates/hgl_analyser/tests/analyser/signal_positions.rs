//! A connection of `signal` or of `signal?` as an entry of a tuple or of
//! a list written out, or given to a field it would decide the type of
//! (TYPE-5, EXPR-8, EXPR-9; TYPE-12: a signal is part of no other type).

use crate::common;

use common::module;

/// The structs the cases construct.
const STRUCTS: &str = concat!(
    "struct Box<T> {\n    value: T\n}\n",
    "struct OptBox<T> {\n    value: T?\n}\n",
    "struct Pair<T> {\n    first: T\n    second: T\n}\n",
    "struct Quote {\n    bid: f64\n    ask: f64\n}\n",
);

/// The findings of `body`, written after [`STRUCTS`], each as its line
/// within `body`, column, code and rule.
fn findings(body: &str) -> Vec<String> {
    let checked = module(&format!("{STRUCTS}{body}"));
    // `module m` and the structs come first.
    let offset = 1 + STRUCTS.lines().count();
    checked
        .findings
        .iter()
        .map(|finding| {
            let at = finding.at.to_string();
            let mut parts = at.rsplitn(3, ':');
            let column = parts.next().unwrap();
            let line: usize = parts.next().unwrap().parse().unwrap();
            format!(
                "{}:{column} {} {}",
                line - offset,
                finding.code,
                finding.rule
            )
        })
        .collect()
}

/// EXPR-8: "An entry that is a connection of `signal` or of `signal?`
/// rejects ... Where the entry would be its position's type it rejects
/// with `signal.position`." EXPR-9: a list's entry "rejects as a tuple's
/// does: `[tick, tick]`".
#[test]
fn a_signal_is_no_entry_of_a_tuple_or_a_list() {
    assert_eq!(
        findings(concat!(
            // e01
            "fn e01(tick: signal, bid: f64) -> f64 {\n    let both = (tick, bid)\n    return both[1]\n}\n",
            // e02
            "fn e02(bid: f64, tick: signal? = null) -> f64 {\n    let both = (tick, bid)\n    return both[1]\n}\n",
            // e03: each entry rejects.
            "fn e03(tick: signal, bid: f64) -> f64 {\n    let both = [tick, tick]\n    return bid\n}\n",
            // An entry of another type beside it is not judged against
            // it (ERR-9).
            "fn mixed(tick: signal, bid: f64) -> f64 {\n    let both = [tick, bid]\n    return bid\n}\n",
            // A tuple given to a field of `T`, and a list in a field.
            "fn nested(tick: signal, bid: f64) -> f64 {\n    let held = Box(value: (tick, bid))\n    let listed = Box(value: [tick])\n    return bid\n}\n",
        )),
        [
            "2:17 type/signal.position EXPR-8",
            "6:17 type/signal.position EXPR-8",
            "10:17 type/signal.position EXPR-9",
            "10:23 type/signal.position EXPR-9",
            "14:17 type/signal.position EXPR-9",
            "18:28 type/signal.position EXPR-8",
            "19:30 type/signal.position EXPR-9",
        ]
    );
}

/// EXPR-9: a key and a value of a dictionary in braces reject as the
/// bracket form's do, and where the place expects another type a signal is a
/// value of another type (#1584).
#[test]
fn a_signal_is_no_entry_of_a_dictionary() {
    assert_eq!(
        findings(concat!(
            "fn a(tick: signal, bid: f64) -> f64 {\n    let held = {tick: 1}\n    return bid\n}\n",
            "fn b(tick: signal, bid: f64) -> f64 {\n    let held = {\"a\": tick, \"b\": bid}\n    return bid\n}\n",
            "fn c(tick: signal, bid: f64) -> f64 {\n    let held: dict<str, i64> = {\"a\": tick}\n    return bid\n}\n",
        )),
        [
            "2:17 type/signal.position EXPR-9",
            "6:22 type/signal.position EXPR-9",
            "10:38 type/type.mismatch EXPR-5",
        ]
    );
}

/// EXPR-33: the literal's own checks hold for one that is a call of core's
/// `make_set_` or `make_dict_`, and none is said to have no candidate.
#[test]
fn a_literal_with_a_connection_keeps_its_checks() {
    assert_eq!(
        findings(concat!(
            "fn a(bid: i64) -> set<i64> => {bid, 1, 1}\n",
            "fn b(name: str, bid: f64) -> dict<str, f64> => {name: bid, \"a\": 1.0, \"a\": 2.0}\n",
            "fn c(bid: i64) -> set<str> => {bid}\n",
            "fn d(key: i64, bid: f64) -> dict<str, f64> => {key: bid}\n",
            "impl const fn make_set_(members: ...i64) -> set<i64> => {7,}\n",
        )),
        [
            "1:40 type/set.duplicate_member EXPR-9",
            "2:70 type/dict.duplicate_key EXPR-9",
            "3:32 type/type.mismatch EXPR-5",
            "4:48 type/type.mismatch EXPR-5",
        ]
    );
}

/// TYPE-5: "Where the field's type is a type parameter, `value: T`, or
/// the nullable of one, `value: T?`, and that connection is what decides
/// the parameter, the connection would be that field's type, and rejects
/// (`signal.position`) ... `Pair(first: tick, second: bid)` rejects at
/// `first`."
#[test]
fn a_signal_decides_no_field_type_parameter() {
    let checked = module(&format!(
        "{STRUCTS}{}",
        "fn e07(tick: signal, bid: f64) -> f64 {\n    let held = Pair(first: tick, second: bid)\n    return bid\n}\n"
    ));
    assert_eq!(
        checked.findings[0].message,
        "this is a `signal`, and would be the type of the field `first`"
    );
    assert_eq!(
        findings(concat!(
            // e04
            "fn e04(tick: signal, bid: f64) -> f64 {\n    let held = Box(value: tick)\n    return bid\n}\n",
            // e05
            "fn e05(tick: signal, bid: f64) -> f64 {\n    let held = OptBox(value: tick)\n    return bid\n}\n",
            // e06
            "fn e06(bid: f64, tick: signal? = null) -> f64 {\n    let held = Box(value: tick)\n    return bid\n}\n",
            // e07: at `first`, and nothing at `second`.
            "fn e07(tick: signal, bid: f64) -> f64 {\n    let held = Pair(first: tick, second: bid)\n    return bid\n}\n",
            // Inside a field of another constructor.
            "fn inner(tick: signal, bid: f64) -> f64 {\n    let held = Box(value: Box(value: tick))\n    return bid\n}\n",
        )),
        [
            "2:27 type/signal.position TYPE-5",
            "6:30 type/signal.position TYPE-5",
            "10:27 type/signal.position TYPE-5",
            "14:28 type/signal.position TYPE-5",
            "18:38 type/signal.position TYPE-5",
        ]
    );
}

/// TYPE-5: "Where the parameter is decided before that connection is
/// checked, by the generic arguments the constructor writes, by the type
/// its place expects, or by another field ... a signal is a value of
/// another type (`type.mismatch`)". EXPR-8: "Where the place expects
/// another type of that position, it rejects as a value of another type
/// does."
#[test]
fn a_signal_given_where_another_type_is_expected_is_a_mismatch() {
    assert_eq!(
        findings(concat!(
            // e08
            "fn e08(tick: signal, bid: f64) -> f64 {\n    let held = Pair(first: bid, second: tick)\n    return bid\n}\n",
            // e09
            "fn e09(tick: signal, bid: f64) -> f64 {\n    let held = Box<i64>(value: tick)\n    return bid\n}\n",
            // e10
            "fn e10(tick: signal, bid: f64) -> f64 {\n    let held: Box<i64> = Box(value: tick)\n    return bid\n}\n",
            // e11
            "fn e11(tick: signal, ask: f64) -> f64 {\n    let quote = Quote(bid: tick, ask: ask)\n    return quote.ask\n}\n",
            // e12
            "fn e12(tick: signal, bid: f64) -> f64 {\n    let p: tuple<f64, f64> = (tick, bid)\n    return bid\n}\n",
            // e13
            "fn e13(tick: signal, bid: f64) -> f64 {\n    let held: Box<f64> = {value: tick}\n    return bid\n}\n",
            // A list whose element type is expected.
            "fn listed(tick: signal, bid: f64) -> f64 {\n    let l: list<f64> = [tick, bid]\n    return bid\n}\n",
        )),
        [
            "2:41 type/type.mismatch EXPR-5",
            "6:32 type/type.mismatch EXPR-5",
            "10:37 type/type.mismatch EXPR-5",
            "14:28 type/type.mismatch EXPR-5",
            "18:31 type/type.mismatch EXPR-5",
            "22:34 type/type.mismatch EXPR-5",
            "26:25 type/type.mismatch EXPR-5",
        ]
    );
}

/// A tuple, a list and a constructor given connections of `f64` are
/// accepted, and so is a `signal` given to a `signal` input (TYPE-12).
#[test]
fn connections_of_ordinary_values_are_accepted() {
    assert_eq!(
        findings(concat!(
            "fn ticks(tick: signal, bid: f64) -> f64 {\n    return bid\n}\n",
            "fn given(tick: signal, bid: f64) -> f64 {\n    return ticks(tick, bid)\n}\n",
            "fn entries(bid: f64, ask: f64) -> f64 {\n",
            "    let both = (bid, ask)\n",
            "    let listed = [bid, ask]\n",
            "    let typed: tuple<f64, f64> = (bid, ask)\n",
            "    let typed_list: list<f64> = [bid, ask]\n",
            "    return both[1]\n}\n",
            "fn fields(bid: f64, ask: f64) -> f64 {\n",
            "    let held = Box(value: bid)\n",
            "    let optional = OptBox(value: bid)\n",
            "    let pair = Pair(first: bid, second: ask)\n",
            "    let quote = Quote(bid: bid, ask: ask)\n",
            "    let keyed: Box<f64> = {value: bid}\n",
            "    return quote.ask\n}\n",
        )),
        Vec::<String>::new()
    );
}
