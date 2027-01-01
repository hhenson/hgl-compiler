//! A connection as a `signal`, and the nodes that ask or read its value, as text
//! (`graphs::reads`, `graphs::structs`). The driver's `generated::signals` compiles and
//! runs a program of them.

use crate::tests::module;

/// Two nodes with a `signal`, and `source` after them.
fn written(source: &str) -> (String, Vec<String>) {
    module(&format!(
        "module m
struct Quote {{ bid: i64 }}
fn count(tick: signal) -> bool {{ when modified(tick) {{ return valid(tick) }} }}
fn beside(x: i64, tick: signal?) -> bool {{ when modified(x, tick) && valid([]) {{ return modified(tick) }} }}
{source}"
    ))
}

/// Each of `parts` is in `text`.
fn holds(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// TYPE-12: a node has a port that carries nothing, and asks when it ticked and whether it
/// is valid. Any connection is taken as one, whole. One left out never ticks (UNIT-8).
#[test]
fn a_connection_is_taken_as_a_signal() {
    let (text, said) = written(
        "fn of_text(beat: str) -> bool => count(beat)
fn of_pair(beat: tuple<i64, bool>) -> bool => count(beat)
fn of_quote(quote: Quote) -> bool => count(quote)
fn passed_on(tick: signal) -> bool => count(tick)
fn alone(x: i64) -> bool => beside(x)
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "fn count(wiring: &mut Wiring, tick: Wire<::hgl_engine::Signal>) -> Wire<bool> {",
            "type In = (::hgl_engine::Signal,);",
            "if tick.modified() {",
            "tick.valid()",
            "wiring.signal(&beat)",
            "wiring.signal(&*beat)",
            "wiring.signal(&quote.clone())",
            "fn passed_on(wiring: &mut Wiring, tick: Wire<::hgl_engine::Signal>)",
            "wiring.replay::<::hgl_engine::Signal>(vec![])",
        ],
    );
}

/// CTRL-13, FN-8, TST-5: an `if` gives one of two signals, a pack has an input for each,
/// and the trace of one has a tick for each `true`.
#[test]
fn a_signal_from_a_branch_a_pack_and_a_trace() {
    let (text, said) = written(
        "fn either(side: bool, a: signal, b: signal) -> bool => count(if side { a } else { b })
fn several(ticks: ...signal) -> bool { when { return true } }
fn both(a: i64, b: str) -> bool => several(a, b)
test ticks { assert eval count(tick: [true, _, true]) == [true, _, true] }
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "wiring.if_else(",
            "type In = (::hgl_engine::Signal, ::hgl_engine::Signal,);",
            "wiring.replay::<::hgl_engine::Signal>(vec![(0, ::hgl_engine::Signal), (2, ::hgl_engine::Signal)])",
        ],
    );
}

/// FMT-6, FMT-8, DBG-8: core writes both with a node that has the `trigger` as a signal.
#[test]
fn a_trigger_is_a_signal() {
    let (text, said) = written(
        "fn told(price: i64, beat: bool) -> str {
    debug_print{trigger: beat}(\"{*}\", price)
    return format{trigger: beat, sample: 2}(\"at {*}\", price)
}
fn beats(beat: str) -> str => format{trigger: beat}(\"beat\")
",
    );
    assert_eq!(said, [""; 0]);
    assert_eq!(text.matches("wiring.signal(&beat)").count(), 3, "{text}");
}

/// TYPE-14, OPS-2, ERR-12: a null question and a comparison read one that lost its value
/// as null. What a test proved is the payload, and a null or a loss ends it.
#[test]
fn a_nullable_connection_is_asked_and_read() {
    let (text, said) = written(
        "fn absent(x: i64?) -> bool => x == null
fn there(x: str?) -> bool => null != x
fn same(a: f64?, b: f64?) -> bool => a == b
fn other(a: i64?, b: i64?) -> bool => a != b
fn or_zero(x: i64?) -> i64 => if x != null { x } else { 0 }
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "Some(whole) => out.write(whole.is_none()),",
            "None => out.write(true),",
            "Some(whole) => out.write(whole.is_some()),",
            "None => out.write(false),",
            "out.write(left.value().unwrap_or(&null) == right.value().unwrap_or(&null));",
            "out.write(left.value().unwrap_or(&null) != right.value().unwrap_or(&null));",
            "wiring.present(x)",
        ],
    );
}

/// IDX-8: a property is read at each tick, a `datetime` in UTC.
#[test]
fn a_property_of_a_connection_is_read() {
    let (text, said) = written(
        "fn month(trade: date) -> i64 => trade.month
fn year(at: datetime) -> i64 => at.year
fn hour(at: time) -> i64 => at.hour
fn minute(at: datetime) -> i64 => at.minute
fn rest(at: civil_datetime) -> i64 => at.microsecond
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "out.write(i64::from(whole.parts().1)),",
            "out.write(i64::from(whole.date().parts().0)),",
            "out.write(whole.micros().div_euclid(3_600_000_000).rem_euclid(24)),",
            "out.write(whole.time().micros().div_euclid(60_000_000).rem_euclid(60)),",
            "out.write(whole.time().micros().div_euclid(1).rem_euclid(1_000_000)),",
            "None => {},",
        ],
    );
}

/// ERR-15: a `result` given where a node takes a `T?` is read by a node of its own.
#[test]
fn a_result_is_given_as_a_nullable() {
    let (text, said) = written(
        "fn quote(x: i64) -> result<i64, error> { when valid(x) { return ok(x) } }
fn watch(p: i64?) -> bool { when valid(p) { return p == null } }
fn watched(x: i64) -> bool {
    let r = quote(x)
    return watch(r)
}
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[".or_null()", "crate::watch(wiring, default_arg_0)"],
    );
}
