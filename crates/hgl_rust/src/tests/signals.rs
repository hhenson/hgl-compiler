//! A connection as a `signal`, and the nodes that ask or read its value, as text
//! (`graphs::reads`, `graphs::structs`). The driver's `generated::signals` compiles and
//! runs a program of them.

use crate::tests::hooks::blocked;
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

/// The text of the function `name`, after its name.
fn function<'t>(text: &'t str, name: &str) -> &'t str {
    let (_, body) = text.split_once(&format!("fn {name}(")).unwrap();
    body.split_once("\n}\n").unwrap().0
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
            "wiring.silent::<::hgl_engine::Signal>()",
        ],
    );
}

/// CTRL-13, FN-8, TST-5: an `if` gives one of two signals, a pack has an input for each,
/// and the trace of one is that of a `bool`, each `true` a tick.
#[test]
fn a_signal_from_a_branch_a_pack_and_a_trace() {
    let (text, said) = written(
        "fn either(side: bool, a: signal, b: signal) -> bool => count(if side { a } else { b })
fn several(ticks: ...signal) -> bool { when { return true } }
fn both(a: i64, b: str) -> bool => several(a, b)
test ticks { assert eval count(tick: [true, _, true]) == [true, _, true] }
",
    );
    // GEN-2, FN-8. Only an instance of a pack has an input for each entry, and only it is
    // written.
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "wiring.if_else(",
            "type In = (::hgl_engine::Signal, ::hgl_engine::Signal,);",
            "wiring.replay::<bool>(vec![(0, true), (2, true)])",
            "wiring.signal(&input0)",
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

/// TYPE-24: what stands before a property of a `bytes` is the type of the parameter, and it
/// is refused there.
#[test]
fn a_parameter_of_bytes_is_refused_first() {
    let (_, said) = written("fn whole(data: bytes) -> bool => data.is_contiguous\n");
    assert_eq!(said, ["5: the type `bytes`"]);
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
    holds(&text, &[".or_null()", "crate::watch(wiring, temp0)"]);
}

/// TYPE-12, TYPE-14, ERR-12, ERR-15, IDX-8: core's own cases of these forms, each with no
/// refusal. The driver's `core_cases_that_pass` runs those that are listed.
#[test]
fn cores_cases_are_written() {
    macro_rules! parts {
        ($($name:literal),* $(,)?) => {
            [$((
                concat!($name, ".hgl"),
                include_str!(concat!(
                    "../../../../spec/hgl_core/tests/conformance/runtime/",
                    $name,
                    ".hgl"
                )),
            )),*]
        };
    }
    const CASES: [&str; 28] = [
        "a_bound_outcome_can_feed_both_readers",
        "a_branch_uses_the_present_and_retained_payload",
        "a_date_property_ticks_with_its_input",
        "a_later_probe_finds_no_withdrawn_null",
        "a_later_probe_finds_no_withdrawn_price",
        "a_named_nullable_price_loses_validity_once",
        "a_null_is_a_valid_price_input_but_a_withdrawal_is_not",
        "a_nullable_graph_return_loses_validity_once",
        "a_signal_configuration_observes_a_selected_false",
        "a_signal_counts_the_selected_prices",
        "a_silent_cycle_reads_null",
        "a_withdrawn_nullable_equals_null",
        "a_wrapper_gives_a_signal_its_connection",
        "invalidation_clears_the_projected_payload",
        "negated_scalar_guards_run",
        "negated_scalar_subtree_in_temporal_logic",
        "null_and_number",
        "nullable_is_whole",
        "optional_configurations",
        "optional_parameters",
        "packed_connections",
        "phase_and_short_circuit_controls",
        "required_configurations",
        "required_parameters",
        "silent_cycles_publish_nothing",
        "temporal_if_reads_the_narrowed_input",
        "the_nullable_reader_tracks_the_saved_outcome",
        "a_pack_of_signals_left_empty",
    ];
    let files = parts![
        "date_properties",
        "nested_scalar_guards",
        "nullable_branches",
        "nullable_comparisons",
        "price_results",
        "price_withdrawal",
        "signal_choices",
        "signal_forms",
        "signal_traces",
    ];
    let found = blocked(&files);
    let refused: Vec<_> = CASES
        .iter()
        .filter_map(|name| {
            let (_, refusal) = found.iter().find(|(found, _)| found == name).unwrap();
            Some(format!("{name}: {}", refusal.as_ref()?))
        })
        .collect();
    assert!(refused.is_empty(), "{}", refused.join("\n"));
}

/// EXPR-2, CTRL-14: a `var` is read in its turn, before an operand after it rebinds it, by a
/// comparison, a lifted call, a tuple, a struct and a list. Of a call lowering keeps it.
/// What rebinds it can be a comprehension (EXPR-17). Nothing is kept where the operand that
/// rebinds it comes first, or where none does.
#[test]
fn an_operand_is_read_before_the_next_rebinds_it() {
    let (text, said) = written(
        "fn less(a: i64, b: i64) -> i64 { when { return a - b } }
fn compared(const gate: bool, x: i64?, y: i64?) -> bool {
    var now = x
    return now == (if gate { now = y
        y } else { x })
}
fn added(const gate: bool, x: i64, y: i64) -> i64 {
    var now = x
    return now + (if gate { now = y
        y } else { x })
}
fn called(const gate: bool, x: i64, y: i64) -> i64 {
    var now = x
    return less(now, less(if gate { now = y
        y } else { x }, x))
}
fn paired(const gate: bool, x: i64, y: i64) -> tuple<i64, i64> {
    var now = x
    return (now, if gate { now = y
        y } else { x })
}
struct Sides { bid: i64
    ask: i64 }
fn quoted(const gate: bool, x: i64, y: i64) -> Sides {
    var now = x
    return Sides(ask: now, bid: if gate { now = y
        y } else { x })
}
fn listed(const gate: bool, x: tuple<i64, i64>, y: tuple<i64, i64>) -> list<tuple<i64, i64>, 2> {
    var now = x
    return [now, if gate { now = y
        y } else { x }]
}
fn swept(const gate: bool, x: list<i64, 2>, y: list<i64, 2>) -> list<list<i64, 2>, 2> {
    var now = x
    return [now, if gate { now = [for i in 0..<2: less(y[i], x[i])]
        y } else { x }]
}
fn later(const gate: bool, x: i64, y: i64) -> i64 {
    var now = x
    return less(if gate { now = y
        y } else { x }, now)
}
fn unchanged(const gate: bool, x: i64, y: i64) -> i64 {
    var now = x
    now = y
    return less(now, if gate { y } else { x })
}
",
    );
    assert_eq!(said, [""; 0]);
    for (name, kept) in [
        ("compared", "let ahead_0 = now;"),
        ("added", "let ahead_0 = now;"),
        ("called", "let temp0 = now;"),
        ("paired", "let ahead_0 = now;"),
        ("quoted", "let ahead_0 = now;"),
        (
            "listed",
            "let ahead_0 = &*::hgl_engine::composite::stored(|| *now.as_ref());",
        ),
        (
            "swept",
            "let ahead_0 = &*::hgl_engine::composite::stored(|| *now.as_ref());",
        ),
    ] {
        let text = function(&text, name);
        let turn = text.find(kept).unwrap_or_else(|| panic!("{name}\n{text}"));
        let rebinds = text.rfind(" now = ").expect("the operand that rebinds it");
        assert!(turn < rebinds, "{name}\n{text}");
        let (_, kept) = kept.split_once(' ').expect("a `let`");
        let (kept, _) = kept.split_once(' ').expect("its name");
        assert!(text[rebinds..].contains(kept), "{name}\n{text}");
    }
    for name in ["later", "unchanged"] {
        let text = function(&text, name);
        assert!(!text.contains("ahead_"), "{name}\n{text}");
    }
}
