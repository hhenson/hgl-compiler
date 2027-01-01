//! What a test works out for a trace, and the recordings that it keeps (TST-5, TST-7,
//! TST-16). The driver's `record_fixtures_match_hgraph` and
//! `computed_traces_run_and_fail_in_place` compile and run programs of these forms.

use super::module;

/// The `parts` stand in `text`, each after the one before it.
fn in_order(text: &str, parts: &[&str]) {
    let mut rest = text;
    for part in parts {
        let Some(at) = rest.find(part) else {
            panic!("no `{part}` in its place in\n{text}");
        };
        rest = &rest[at + part.len()..];
    }
}

const FUNCTIONS: &str = "module m
const fn twice(n: i64) -> i64 => n + n
const fn listed(ticks: list<tuple<datetime, i64>>) -> list<tuple<datetime, i64>> => ticks
fn passed(x: i64) -> i64 => x
fn maybe(x: i64?) -> i64? => x
fn both(x: i64, y: i64) -> i64 => x + y
";

/// The text of a module of [`FUNCTIONS`] and `rest`, all of which is written.
fn written(rest: &str) -> String {
    let (text, said) = module(&format!("{FUNCTIONS}{rest}"));
    assert_eq!(said, [""; 0]);
    text
}

/// EXPR-2, RUN-4, TST-3: cells to the left of a run are worked out before it, those of its
/// inputs as it is wired, and those to its right once it has ended.
#[test]
fn computed_cells_are_bound_in_the_order_written() {
    let text = written(
        "test left { assert [twice(1)] == eval both(x: [twice(2), 5], y: [twice(3)]) }
test right { assert eval passed(x: [1]) == [twice(4)] }
",
    );
    in_order(
        &text,
        &[
            "pub fn left(",
            "test.reach(1);",
            "let cell2: i64 = (||",
            ")()?;",
            "let _seen = test.keep::<i64>(1, None, |wiring, _started| {",
            "let cell0: i64 = match (||",
            "Err(fault) => { wiring.fail(fault); return; } };",
            "let cell1: i64 = match (||",
            "let input0 = wiring.replay::<i64>(vec![(0, cell0), (1, 5)]);",
            "let input1 = wiring.replay::<i64>(vec![(0, cell1)]);",
            "_seen.expect(::hgl_test_host::Expected { cells: &[(0, cell2)], negated: false, left: true })?;",
            "pub fn right(",
            "let _seen = test.keep::<i64>(1, None, |wiring, _started| {",
            "let cell0: i64 = (||",
            "_seen.expect(::hgl_test_host::Expected { cells: &[(0, cell0)], negated: false, left: false })?;",
        ],
    );
}

/// TYPE-14, EXPR-5, FN-15: a nullable cell takes a value of its payload, a literal is fitted
/// to its type, and a `var` is read where it is written.
#[test]
fn a_cell_has_the_type_of_its_trace() {
    let text = written(
        "fn price(x: f64) -> f64 => x
test nullable { eval maybe(x: [null, twice(1)]) }
test fitted { eval price(x: [1]) }
test variable {
    var size = 1
    size += 1
    let same = size
    eval both(x: [size], y: [same])
}
",
    );
    in_order(
        &text,
        &[
            "let cell0: ::std::option::Option<i64> = match (||",
            "vec![(0, None), (1, cell0)]",
            "wiring.replay::<f64>(vec![(0, 1.0)])",
            "let cell0: i64 = match (||",
            "vec![(0, cell0)]",
            "vec![(0, same)]",
        ],
    );
}

/// TST-7, ERR-19: a time that only the test knows is taken from the start of the run, and
/// checked there. In an expectation the times need only rise.
#[test]
fn a_computed_time_counts_from_the_start_of_the_run() {
    let text = written(
        "test times {
    let opening = @2026-01-05T09:30:00Z
    assert eval{start: opening} passed(x: [opening: 1, opening + 2us: 2]) == [opening: 1]
    eval passed(x: [1us + 1us: 5])
    eval{start: opening} passed(x: [@2026-01-05T09:30:00Z: 1])
}
",
    );
    in_order(
        &text,
        &[
            "let _seen = test.keep::<i64>(2, Some((",
            "let cell0: ::hgl_value_rules::temporal::DateTime = match",
            "let cell1: ::hgl_value_rules::temporal::DateTime = match",
            "::hgl_test_host::input_times(&[((cell0.micros() - _started), crate::at(",
            "((cell1.micros() - _started), crate::at(",
            "], _started) { Ok(value) => value,",
            "vec![((cell0.micros() - _started), 1), ((cell1.micros() - _started), 2)]",
            "let cell2: ::hgl_value_rules::temporal::DateTime = (||",
            "let _started = _seen.start();",
            "::hgl_test_host::ordered_times(&[((cell2.micros() - _started), crate::at(",
            "cells: &[((cell2.micros() - _started), 1)]",
            "test.keep::<i64>(3, None, |wiring, _started| {",
            "let cell3: ::hgl_value_rules::temporal::Duration = match",
            "vec![(cell3.micros(), 5)]",
            "vec![((1767605400000000 - _started), 1)]",
        ],
    );
}

/// TST-4, TST-16, CEVAL-2, TYPE-14: a recording is compared, replayed at its instants and
/// given to a value function.
#[test]
fn a_recording_is_kept_and_read() {
    let text = written(
        "test kept {
    let seen = eval passed(x: [1, 2])
    let again = seen
    assert seen == [1, 2]
    assert again != seen
    assert seen == eval passed(x: seen)
    eval maybe(x: seen)
    assert listed(seen) == listed(again)
}
",
    );
    in_order(
        &text,
        &[
            "let seen = test.keep::<i64>(1, None, |wiring, _started| {",
            "let again = seen.clone();",
            "test.reach(3);",
            "seen.expect(::hgl_test_host::Expected { cells: &[(0, 1), (1, 2)], negated: false, left: false })?;",
            "again.compare(&seen, true)?;",
            "let _right = test.keep::<i64>(5, None, |wiring, _started| {",
            "let cell0 = match seen.replayed(_started, crate::at(",
            "let input0 = wiring.replay::<i64>(cell0);",
            "seen.compare(&_right, false)?;",
            "test.keep::<::std::option::Option<i64>>(6, None,",
            "cell1.into_iter().map(|(time, value)| (time, Some(value))).collect()",
            "seen.publications()",
            "again.publications()",
        ],
    );
}

/// TST-5, TYPE-5, TYPE-10, COLL-1: a whole collection or struct is worked out once. A
/// member of one that is written out is worked out alone.
#[test]
fn a_computed_whole_value_is_given_to_each_part() {
    let text = written(
        "struct Quote {
    bid: f64
    ask: f64
}
fn kept(ids: set<i64>) -> set<i64> { when { return ids } }
fn grown(xs: list<i64>) -> list<i64> => xs
fn quoted(quote: Quote) -> Quote { when { return quote } }
fn pair(xs: list<i64, 2>) -> list<i64, 2> { when { return xs } }
test wholes {
    let ids = {1, 2}
    assert eval kept(ids: [ids]) == [{twice(1), 1}]
    let xs = [1, 2]
    eval grown(xs: [xs])
    let quote = Quote(bid: 1.0, ask: 2.0)
    assert eval quoted(quote: [quote]) == [quote]
    eval pair(xs: [[twice(2), 7]])
}
",
    );
    in_order(
        &text,
        &[
            "SetEdit::Whole(cell0)",
            "let cell1: i64 = (||",
            "SetEdit::Whole(vec![cell1, 1])",
            "ListEdit::Whole(cell2)",
            "(0, cell3.first.clone())",
            "(0, cell3.rest.first.clone())",
            "first: cell4.first.clone()",
            "(0, cell5)",
            "(0, 7)",
        ],
    );
}

/// Each form that stays is named where it stands.
#[test]
fn what_no_trace_takes_is_named() {
    let (_, said) = module(&format!(
        "{FUNCTIONS}fn kept(ids: set<i64>) -> set<i64> {{ when {{ return ids }} }}
test changed {{
    let change = delta<set<i64>>(added: {{1,}})
    eval kept(ids: [change])
}}
test replayed {{
    let seen = eval kept(ids: [{{1,}}])
    eval kept(ids: seen)
}}
test compared {{
    let seen = eval kept(ids: [{{1,}}])
    assert seen == eval kept(ids: [{{1,}}])
}}
"
    ));
    assert_eq!(
        said,
        [
            "10: a change in a trace that is not written out",
            "14: a trace that is not written out",
            "18: a comparison of two recordings that are not of one scalar",
        ]
    );
}
