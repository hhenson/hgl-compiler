//! What a test works out for a trace, and the recordings that it keeps (TST-5, TST-7,
//! TST-16). The driver's `recordings_match_the_sdk` and
//! `computed_traces_run_and_fail_in_place` compile and run programs of these forms.

use super::{module, refusals};

/// The `parts` stand in `text`, each after the one before it.
pub(super) fn in_order(text: &str, parts: &[&str]) {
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
            "let _seen = test.keep::<i64>(1, None, ::hgl_test_host::Kept::Whole, |wiring, _started| {",
            "let cell0: i64 = match (||",
            "Err(fault) => { wiring.fail(fault); return; } };",
            "let cell1: i64 = match (||",
            "let input0 = wiring.replay::<i64>(vec![(0, cell0), (1, 5)]);",
            "let input1 = wiring.replay::<i64>(vec![(0, cell1)]);",
            "_seen.expect(::hgl_test_host::Expected { cells: &[(0, cell2)], negated: false, left: true, within: None })?;",
            "pub fn right(",
            "let _seen = test.keep::<i64>(1, None, ::hgl_test_host::Kept::Whole, |wiring, _started| {",
            "let cell0: i64 = (||",
            "_seen.expect(::hgl_test_host::Expected { cells: &[(0, cell0)], negated: false, left: false, within: None })?;",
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
            "_seen.expect_timed(&[((cell2.micros() - _started), crate::at(",
            "cells: &[((cell2.micros() - _started), 1)]",
            "test.keep::<i64>(3, None, ::hgl_test_host::Kept::Change, |wiring, _started| {",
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
            "let seen = test.keep::<i64>(1, None, ::hgl_test_host::Kept::Whole, |wiring, _started| {",
            "let again = seen.clone();",
            "test.reach(3);",
            "seen.expect(::hgl_test_host::Expected { cells: &[(0, 1), (1, 2)], negated: false, left: false, within: None })?;",
            "again.compare(&seen, true, None)?;",
            "let _right = test.keep::<i64>(5, None, ::hgl_test_host::Kept::Change, |wiring, _started| {",
            "let cell0 = match seen.replayed(_started, crate::at(",
            "let input0 = wiring.replay::<i64>(cell0);",
            "seen.compare(&_right, false, None)?;",
            "test.keep::<::std::option::Option<i64>>(6, None,",
            "cell1.into_iter().map(|(time, value)| (time, Some(value))).collect()",
            "seen.publications()",
            "again.publications()",
        ],
    );
}

/// TYPE-9, TYPE-16g, EXPR-2, TST-7: a null keeps its turn among cells that are worked out, and
/// so does its time.
#[test]
fn a_null_keeps_its_turn_among_computed_cells() {
    let text = written(
        "struct Quote {
    bid: f64
    ask: f64
}
fn kept(ids: set<i64>?) -> set<i64>? { when { return ids } }
fn quoted(quote: Quote?) -> Quote? { when { return quote } }
test nulls {
    let ids = {1, 2}
    eval kept(ids: [ids, null, {twice(1), 1}])
    let opening = @2026-01-05T09:30:00Z
    let quote = Quote(bid: 1.0, ask: 2.0)
    eval{start: opening} quoted(quote: [opening: null, opening + 2us: quote])
}
",
    );
    in_order(
        &text,
        &[
            "(0, ::hgl_engine::collections::NullEdit::Held(\
             ::hgl_engine::collections::SetEdit::Whole(cell0.into_vec())))",
            "(1, ::hgl_engine::collections::NullEdit::Null)",
            "(2, ::hgl_engine::collections::NullEdit::Held(\
             ::hgl_engine::collections::SetEdit::Whole(vec![cell1, 1])))",
            "::hgl_test_host::input_times(&[((cell2.micros() - _started), ",
            "((cell3.micros() - _started), ",
            "((cell2.micros() - _started), ::hgl_engine::composite::null::<",
            "((cell3.micros() - _started), ::hgl_engine::composite::present::<",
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
fn booked(book: dict<i64, i64>) -> dict<i64, i64> { when { return book } }
test wholes {
    let ids = {1, 2}
    assert eval kept(ids: [ids]) == [{twice(1), 1}]
    let xs = [1, 2]
    eval grown(xs: [xs])
    let quote = Quote(bid: 1.0, ask: 2.0)
    assert eval quoted(quote: [quote]) == [quote]
    eval pair(xs: [[twice(2), 7]])
    let book = {1: 2}
    assert eval booked(book: [book]) == [book]
}
",
    );
    in_order(
        &text,
        &[
            "SetEdit::Whole(cell0.into_vec())",
            "let cell1: i64 = (||",
            "SetEdit::Whole(vec![cell1, 1])",
            "ListEdit::Whole(cell2)",
            "(0, cell3.first.clone())",
            "(0, cell3.rest.first.clone())",
            "first: cell4.first.clone()",
            "(0, cell5)",
            "(0, 7)",
            "DictEdit::Whole(cell6.into_vec())",
            "DictEdit::Whole(cell7.into_vec())",
        ],
    );
}

/// EXPR-2, FN-15: a `const` argument of a run that holds its parts is worked out before the
/// cells that follow it, and a `var` is read there.
#[test]
fn a_held_argument_is_read_where_it_is_written() {
    let text = written(
        "fn scaled(x: i64, const scale: i64, const by: i64) -> i64 => x * scale + by
test held {
    var n = 2
    n += 1
    eval scaled(scale: n, by: twice(3), x: [twice(1), twice(2)])
}
",
    );
    in_order(
        &text,
        &[
            "let cell0: i64 = match (|| -> ::std::result::Result<i64, ::hgl_engine::Fault> { Ok(n) })()",
            "let cell1: i64 = match",
            "let cell2: i64 = match",
            "let cell3: i64 = match",
            "vec![(0, cell2), (1, cell3)]",
            ", cell0, cell1)",
        ],
    );
}

/// EXPR-2, TYPE-16c: the properties of a change are worked out in the order written, which
/// need not be that of the edit.
#[test]
fn a_change_is_worked_out_as_written() {
    let text = written(
        "struct Quote { bid: i64 }
fn kept(ids: set<i64>) -> i64 { when { return len(ids) } }
fn grown(xs: list<i64>) -> list<i64> => xs
fn priced(book: dict<i64, Quote>) -> i64 { when { return len(book) } }
test changes {
    eval kept(ids: [delta<set<i64>>(removed: {twice(1),}, added: {twice(2),})])
    eval kept(ids: [delta<set<i64>>(added: {twice(1),}, removed: {twice(2),})])
    eval grown(xs: [delta<list<i64>>(removed: {twice(1),}, updated: {0: twice(2)})])
    eval priced(book: [delta<dict<i64, Quote>>(removed: {twice(1),}, updated: {7: delta<Quote>(bid: twice(2))})])
}
",
    );
    in_order(
        &text,
        &[
            "added: vec![cell1], removed: vec![cell0]",
            "added: vec![cell2], removed: vec![cell3]",
            "updated: vec![(0, cell5)], removed: vec![cell4]",
            "Moved::Given(cell7)",
            "removed: vec![cell6]",
        ],
    );
}

/// TYPE-2, CEVAL-2: whether a literal offset still gives an instant depends on a start that
/// only the test knows.
#[test]
fn a_literal_offset_is_checked_against_a_computed_start() {
    let text = written(
        "test far {
    let opening = @2026-01-05T09:30:00Z
    eval{start: opening} passed(x: [253402300799999998us: 1])
}
",
    );
    let check = "::hgl_test_host::input_times(&[(253402300799999998, crate::at(9))], _started)";
    assert!(text.contains(check), "{text}");
}

/// TYPE-9, TYPE-10, TYPE-14: a fixed list in an entry or an `atomic` has another form in
/// the engine than in value code, and a nullable part takes a value of its payload.
#[test]
fn a_computed_value_takes_the_form_of_its_trace() {
    let text = written(
        "struct Tag { size: i64? }
struct Row { sides: list<i64, 2> }
struct Mark { size: i64 }
fn marked(book: dict<str, Mark>) -> dict<str, Mark> { when { return book } }
fn rows(book: dict<str, list<i64, 2>>) -> dict<str, list<i64, 2>> { when { return book } }
fn tagged(tag: Tag) -> i64 { when { return 1 } }
fn whole(row: atomic<Row>) -> i64 { when { return 1 } }
test forms {
    let book: dict<str, list<i64, 2>> = {\"a\": [1, 2]}
    assert eval rows(book: [book]) == [book]
    eval tagged(tag: [Tag(size: twice(1))])
    let row = Row(sides: [1, 2])
    eval whole(row: [row])
    let marks: dict<str, Mark> = {\"a\": Mark(size: 1)}
    assert eval marked(book: [marks]) == [marks]
}
",
    );
    let entry = "into_iter().map(|(key, held)| (key, ::hgl_engine::composite::Row([held[0].clone(), \
                 held[1].clone()]))).collect())";
    in_order(
        &text,
        &[
            &format!("EntriesEdit::Whole(cell0.{entry}"),
            &format!("EntriesEdit::Whole(cell1.{entry}"),
            "let cell2: ::std::option::Option<i64> = match",
            "(0, cell2)",
            "::hgl_engine::composite::Row([cell3.first[0].clone(), cell3.first[1].clone()])",
            "EntriesEdit::Whole(cell4.into_vec())",
            "EntriesEdit::Whole(cell5.into_vec())",
        ],
    );
}

/// TYPE-9, COLL-2: a dictionary of structs that is worked out is published, and compared,
/// without the index that value code holds.
#[test]
fn a_computed_dictionary_of_structs_is_given_whole() {
    let text = written(
        "struct Quote {
    bid: f64
    ask: f64
}
fn booked(book: dict<str, Quote>) -> dict<str, Quote> { when { return book } }
test wholes {
    let book = {\"a\": Quote(bid: 1.0, ask: 3.0)}
    assert eval booked(book: [book]) == [book]
}
",
    );
    in_order(
        &text,
        &[
            "EntriesEdit::Whole(cell0.into_vec())",
            "EntriesEdit::Whole(cell1.into_vec())",
        ],
    );
}

/// TYPE-5: a struct that holds the one before it twice has 2^40 leaves. It is refused before
/// any of them is written.
#[test]
fn a_computed_value_of_endless_parts_is_refused_at_once() {
    let mut source = String::from("module m\nstruct S0 { v: i64 }\n");
    for depth in 1..=40 {
        let held = depth - 1;
        source.push_str(&format!(
            "struct S{depth} {{\n    a: S{held}\n    b: S{held}\n}}\n"
        ));
    }
    source.push_str("const fn none() -> list<S40> => []\n");
    source.push_str("fn seen(x: S40) -> i64 => 1\n");
    source.push_str("test large { eval seen(x: [none()[0]]) }\n");
    let (_, said) = module(&source);
    assert!(
        said.iter()
            .any(|said| said.ends_with(": a cell of a trace that is no literal")),
        "{said:?}"
    );
}

/// TST-4, TST-16, EXPR-13: a kept recording is compared after the options, with cells on
/// either side or with another recording. The options are checked before the times of cells. Results of one type share a record type.
#[test]
fn a_kept_trace_is_compared_after_the_options() {
    let text = written(
        "struct Quote { bid: f64 }
fn price(x: f64) -> f64 => x
fn same(q: Quote) -> Quote => q
const fn half(x: f64) -> f64 => x / 2.0
test cells {
    let seen = eval price(x: [1.0])
    assert seen =={abs: 0.5} [half(2.0)]
    assert [half(3.0)] !={rel: 0.25} seen
}
test parts {
    let seen = eval same(q: [Quote(bid: 1.0)])
    assert seen =={abs: 0.5} eval same(q: [Quote(bid: 1.5)])
}
test times {
    var t = 1us
    assert eval price(x: [0us: 1.0]) =={abs: 0.5} [t: 1.0]
}
",
    );
    in_order(
        &text,
        &[
            "pub fn cells(",
            "let temp1: f64 = 0.5_f64;",
            "let cell0: f64 = (||",
            "let _started = seen.start();",
            "seen.expect(::hgl_test_host::Expected { cells: &[(0, cell0)], negated: false, left: false, \
             within: Some(::hgl_test_host::Within { abs: temp1, rel: 0.0,",
            "let cell1: f64 = (||",
            "let temp1: f64 = 0.25_f64;",
            "seen.expect(::hgl_test_host::Expected { cells: &[(0, cell1)], negated: true, left: true, \
             within: Some(::hgl_test_host::Within { abs: 0.0, rel: temp1,",
            "pub fn parts(",
            "let temp1: f64 = 0.5_f64;",
            "seen.compare(&_right, false, Some(::hgl_test_host::Within { abs: temp1, rel: 0.0,",
            "pub fn times(",
            "let temp1: f64 = 0.5_f64;",
            "let _started = _left.start();",
            "_left.expect_timed(&[(",
            "::hgl_test_host::Expected {",
            "within: Some(::hgl_test_host::Within { abs: temp1, rel: 0.0,",
        ],
    );
    let parts = text.split_once("pub fn parts(").unwrap().1;
    let parts = parts.split_once("pub fn times(").unwrap().0;
    assert_eq!(parts.matches("struct Entry").count(), 1, "{parts}");
}

/// TST-3, TST-4, CTRL-10: a comparison that is a value is a block that gives it, under a
/// `let`, in a condition and in the branch that it selects. Its runs are made there.
#[test]
fn a_comparison_of_traces_is_a_value() {
    let text = written(
        "fn price(x: f64) -> f64 => x
test values {
    let seen = eval price(x: [1.0])
    let close = seen =={abs: 0.5} [1.5]
    assert close && seen != [1.5]
    if [2.0] == eval price(x: [2.0]) { assert close }
    assert (if close { seen == eval price(x: [1.0]) } else { false })
}
",
    );
    in_order(
        &text,
        &[
            "let close: bool = {",
            "test.reach(2);",
            "let temp1: f64 = 0.5_f64;",
            "::hgl_test_host::holds(seen.expect(::hgl_test_host::Expected { cells: &[(0, 1.5)], \
             negated: false, left: false, within: Some(::hgl_test_host::Within { abs: temp1,",
            "let temp0: bool = (close && {",
            "::hgl_test_host::holds(seen.expect(::hgl_test_host::Expected { cells: &[(0, 1.5)], \
             negated: true, left: false, within: None }))?",
            "test.check(3, || Ok(temp0))?;",
            "if {",
            "let _right = test.keep::<f64>(4, None, ::hgl_test_host::Kept::Whole,",
            "::hgl_test_host::holds(_right.expect(",
            "let temp0: bool = (if close {",
            "let _right = test.keep::<f64>(5, None, ::hgl_test_host::Kept::Change,",
            "::hgl_test_host::holds(seen.compare(&_right, false, None))?",
        ],
    );
}

/// TST-4, TST-5. A comparison in a cell of an expectation is worked out after the run, as a
/// statement of the test, and can make a run of its own. The cells of the trace around it
/// keep their names and their order.
#[test]
fn a_comparison_is_a_cell_of_an_expectation() {
    let text = written(
        "fn price(x: f64) -> f64 => x
fn echo(on: bool) -> bool => on
fn flags(on: list<bool>) -> list<bool> => on
test values {
    let seen = eval price(x: [1.0])
    assert eval echo([true]) == [(seen =={abs: 0.5} [1.5])]
    assert eval echo([true, false]) == [twice(1) == 2, seen == eval price(x: [2.0])]
    assert eval flags([[true]]) == [[seen == [1.0]]]
}
",
    );
    in_order(
        &text,
        &[
            "let _seen = test.keep::<bool>(2,",
            "let cell0: bool = (|| -> ::std::result::Result<bool, ::hgl_test_host::TestFailure> { Ok({",
            "test.reach(2);",
            "let temp1: f64 = 0.5_f64;",
            "::hgl_test_host::holds(seen.expect(::hgl_test_host::Expected { cells: &[(0, 1.5)],",
            "})()?;",
            "_seen.expect(::hgl_test_host::Expected { cells: &[(0, cell0)],",
            "let _seen = test.keep::<bool>(3,",
            "let cell1: bool = (|| -> ::std::result::Result<bool, ::hgl_engine::Fault> {",
            "let cell2: bool = (|| -> ::std::result::Result<bool, ::hgl_test_host::TestFailure> { Ok({",
            "let _right = test.keep::<f64>(3,",
            "::hgl_test_host::holds(seen.compare(&_right, false, None))?",
            "_seen.expect(::hgl_test_host::Expected { cells: &[(0, cell1), (1, cell2)],",
            "let cell3: bool = (|| -> ::std::result::Result<bool, ::hgl_test_host::TestFailure> { Ok({",
            "::hgl_test_host::holds(seen.expect(::hgl_test_host::Expected { cells: &[(0, 1.0)],",
        ],
    );
}

/// TST-4, CEVAL-2, RUN-4, RUN-6. What a run is given can be a comparison of recordings: a
/// cell, an ordinary argument and a bound. The run has the test then, so nothing in it
/// names `test`, and a run inside it is refused.
#[test]
fn a_comparison_is_given_to_a_run() {
    let given = "fn price(x: f64) -> f64 => x
fn echo(on: bool) -> bool => on
fn gated(x: i64, const on: bool) -> i64 { when { if on { return x } } }
";
    let text = written(&format!(
        "{given}test values {{
    let seen = eval price(x: [1.0])
    eval echo([seen =={{abs: 0.5}} [1.5]])
    eval gated([1], on: seen != [2.0])
    eval{{length: if seen == [1.0] {{ 1us }} else {{ 2us }}}} passed(x: [1])
}}
"
    ));
    let held = "::hgl_test_host::holds_in_run(seen.expect(";
    let parts = text.split_once("test.eval::<bool>(2,").unwrap().1;
    let (cell, rest) = parts.split_once("test.eval::<i64>(3,").unwrap();
    let (argument, bound) = rest.split_once("test.reach(4);").unwrap();
    for part in [cell, argument, bound] {
        assert!(part.contains(held), "{part}");
        assert!(!part.contains("test.reach("), "{part}");
    }
    assert!(
        cell.contains("Err(fault) => { wiring.fail(fault); return; }"),
        "{cell}"
    );

    let said = refusals(&format!(
        "{FUNCTIONS}{given}test nested {{ eval echo([eval price(x: [1.0]) == [1.0]]) }}\n"
    ));
    assert_eq!(
        said,
        [(
            Some("RUN_GIVEN"),
            "10: an `eval` in what another run is given".to_owned()
        )]
    );
}

/// TST-3, TST-4. An option can hold statements of the test. In a cell of an expectation they
/// are written, as the test is free then. In what a run is given each is refused where it
/// stands: an assertion in an option, in a cell, in an argument and in a bound.
#[test]
fn a_statement_inside_a_comparison_needs_the_test() {
    let given = "fn price(x: f64) -> f64 => x
fn echo(on: bool) -> bool => on
fn gated(x: i64, const on: bool) -> i64 { when { if on { return x } } }
";
    let text = written(&format!(
        "{given}test expected {{
    let seen = eval price(x: [1.0])
    assert eval echo([true]) == [seen =={{abs: {{
        assert true
        0.5
    }}}} [1.5]]
}}
"
    ));
    in_order(
        &text,
        &[
            "let _seen = test.keep::<bool>(2,",
            "let cell0: bool = (|| -> ::std::result::Result<bool, ::hgl_test_host::TestFailure> { Ok({",
            "let temp1: f64 = ",
            "test.check(2, || Ok(true))?;",
            "::hgl_test_host::holds(seen.expect(",
            "})()?;",
        ],
    );

    let said = refusals(&format!(
        "{FUNCTIONS}{given}test option {{
    let seen = eval price(x: [1.0])
    eval echo([seen =={{abs: {{
        assert true
        0.5
    }}}} [1.5]])
}}
test cell {{
    let seen = eval price(x: [1.0])
    eval echo([{{
        assert raises(\"numeric.division_by_zero\") {{ eval price(x: [1.0]) }}
        seen == [1.0]
    }}])
}}
test argument {{
    let seen = eval price(x: [1.0])
    eval gated([1], on: {{
        assert true
        seen == [1.0]
    }})
}}
test bound {{
    let seen = eval price(x: [1.0])
    eval{{length: if seen =={{abs: {{
        assert true
        0.5
    }}}} [1.0] {{ 1us }} else {{ 2us }}}} passed(x: [1])
}}
"
    ));
    let refused = |line: u32| {
        let said = format!("{line}: a statement of the test in what another run is given");
        (Some("RUN_GIVEN"), said)
    };
    assert_eq!(said, [13, 20, 27, 34].map(refused));
}

/// TST-5, TST-7. With a tolerance what a dictionary holds is kept at the times of the whole
/// cells alone, or nowhere. Where only the test knows a time it is kept at each.
#[test]
fn a_tolerance_keeps_no_more_than_the_cells_read() {
    let text = written(
        "fn booked(book: dict<i64, f64>) -> dict<i64, f64> { when { return book } }
test changes {
    assert eval booked(book: [{1: 1.0}]) =={abs: 0.5} [delta<dict<i64, f64>>(updated: {1: 1.5})]
}
test whole {
    assert [_, {1: 1.0}] !={abs: 0.5} eval booked(book: [{1: 1.0}])
    assert eval booked(book: [0us: {1: 1.0}]) =={abs: 0.5} [0us: {1: 1.0}, 7us: {1: 2.0}]
}
test late {
    let t = 1us
    assert eval booked(book: [0us: {1: 1.0}]) =={abs: 0.5} [t: {1: 1.0}]
}
",
    );
    in_order(
        &text,
        &[
            "pub fn changes(",
            "::hgl_test_host::Kept::Change,",
            "pub fn whole(",
            "::hgl_test_host::Kept::At(&[1]),",
            "::hgl_test_host::Kept::At(&[0, 7]),",
            "pub fn late(",
            "::hgl_test_host::Kept::Whole,",
        ],
    );
}

/// TYPE-14, TYPE-16c, TST-5. A nullable `size_modified` in a list delta keeps its single
/// `Option` layer instead of wrapping an `Option<i64>` in `Some(...)`.
#[test]
fn nullable_size_in_a_list_delta_is_not_wrapped_twice() {
    let text = written(
        "fn grown(xs: list<i64>?) -> list<i64>? { when { return xs } }
fn plain(xs: list<i64>) -> list<i64> => xs
test nullable_size {
    let n: i64? = null
    let k: i64 = 2
    var m: i64? = null
    assert eval grown(xs: [delta<list<i64>?>(value: delta<list<i64>>(size_modified: n))]) == [delta<list<i64>?>(value: delta<list<i64>>(size_modified: n))]
    eval plain(xs: [
        delta<list<i64>>(size_modified: n),
        delta<list<i64>>(size_modified: k),
        delta<list<i64>>(size_modified: m),
        delta<list<i64>>(size_modified: 3),
        delta<list<i64>>(size_modified: null),
    ])
}
",
    );
    assert!(!text.contains("size_modified: Some(n)"), "{text}");
    assert!(!text.contains("size_modified: Some(m)"), "{text}");
    in_order(
        &text,
        &[
            "pub fn nullable_size(",
            "size_modified: n",
            "size_modified: n",
            "let cell0: ::std::option::Option<i64> = match (||",
            "size_modified: n",
            "size_modified: Some(k)",
            "size_modified: cell0",
            "size_modified: Some(3)",
            "size_modified: None",
        ],
    );
}

/// TST-4, TST-5, TYPE-16g. A comparison on a nullable collection keeps the whole value at
/// the times of whole non-null cells alone, and keeps only changes when every cell is a
/// delta or null.
#[test]
fn a_nullable_collection_comparison_keeps_only_whole_cells() {
    let text = written(
        "fn grown(xs: list<i64>?) -> list<i64>? { when { return xs } }
fn booked(book: dict<i64, f64>?) -> dict<i64, f64>? { when { return book } }
test deltas {
    let compared = eval grown(xs: [[1]]) == [delta<list<i64>?>(value: delta<list<i64>>(updated: {0: 1}, size_modified: 1))]
    assert compared
}
test null_and_delta {
    let compared = eval grown(xs: [null, [1]]) == [null, delta<list<i64>>(updated: {0: 1}, size_modified: 1)]
    assert compared
}
test whole {
    let compared = eval grown(xs: [null, [1], delta<list<i64>>(updated: {1: 2}, size_modified: 2)]) == [null, [1], delta<list<i64>>(updated: {1: 2}, size_modified: 2)]
    assert compared
}
test tolerance {
    assert eval booked(book: [{1: 1.0}]) =={abs: 0.5} [delta<dict<i64, f64>>(updated: {1: 1.5})]
}
test late {
    let t = 1us
    let compared = eval grown(xs: [0us: [1]]) == [t: [1]]
    assert compared
}
",
    );
    in_order(
        &text,
        &[
            "pub fn deltas(",
            "::hgl_test_host::Kept::Change,",
            "pub fn null_and_delta(",
            "::hgl_test_host::Kept::Change,",
            "pub fn whole(",
            "::hgl_test_host::Kept::At(&[1]),",
            "pub fn tolerance(",
            "::hgl_test_host::Kept::Change,",
            "pub fn late(",
            "::hgl_test_host::Kept::Whole,",
        ],
    );
}

/// TST-4, TST-5, TST-16 and CEVAL-2: each form that stays is named where it stands, with its
/// name in the catalogue.
#[test]
fn what_no_trace_takes_is_named() {
    let said = refusals(&format!(
        "{FUNCTIONS}fn kept(ids: set<i64>) -> set<i64> {{ when {{ return ids }} }}
test changed {{
    let change = delta<set<i64>>(added: {{1,}})
    eval kept(ids: [change])
}}
test replayed {{
    let seen = eval kept(ids: [{{1,}}])
    eval kept(ids: seen)
}}
fn kept_null(ids: set<i64>?) -> set<i64>? {{ when {{ return ids }} }}
test replayed_null {{
    let seen = eval kept_null(ids: [{{1,}}, null])
    eval kept_null(ids: seen)
}}
"
    ));
    let said: Vec<_> = said.iter().map(|(name, said)| (*name, &**said)).collect();
    assert_eq!(
        said,
        [
            (
                Some("TRACE_CHANGE"),
                "10: a change in a trace that is not written out"
            ),
            (
                Some("TRACE_UNWRITTEN"),
                "14: a trace that is not written out"
            ),
            (
                Some("TRACE_UNWRITTEN"),
                "19: a trace that is not written out"
            ),
        ]
    );
}
