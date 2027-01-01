//! An input passed on (TIME-7): which writes publish the delta that an endpoint
//! received, and which read a value.

use super::{in_order, module};

const TYPES: &str = "module m
struct Quote { bid: i64
    ask: i64 }
struct Book { quote: Quote?
    main: Quote
    whole: atomic<Quote> }
";

/// The module of [`TYPES`] and `node`.
fn unit(node: &str) -> String {
    module(&format!("{TYPES}export {node}\n"))
}

/// TIME-7: every type with children or membership, by its name, to its own type
/// and to the nullable of it.
#[test]
fn an_input_is_passed_on_by_its_name() {
    for ty in [
        "Quote",
        "tuple<i64, str>",
        "list<i64, 2>",
        "list<i64>",
        "dict<str, i64>",
        "set<i64>",
        "Quote?",
        "list<i64>?",
    ] {
        for (inject, write) in [("", "return x"), ("    inject out\n", "out = x")] {
            let result = ty.trim_end_matches('?');
            for result in [ty.to_string(), format!("{result}?")] {
                let unit = unit(&format!(
                    "fn on(x: {ty}) -> {result} {{\n{inject}    when {{ {write} }}\n}}"
                ));
                assert!(
                    unit.contains("::hglrt::pass_on(out_, x_hgl, "),
                    "{ty} to {result}, {write}:\n{unit}"
                );
                assert!(!unit.contains("checked_whole("), "{unit}");
            }
        }
    }
}

/// TIME-7, ERR-14: a child, by its path or by the name that a `let` gives it.
#[test]
fn a_child_is_passed_on() {
    for (node, view) in [
        (
            "fn on(book: Book) -> Quote { when valid(book.main) { return book.main } }",
            "::hglrt::child<1>(book_hgl)",
        ),
        (
            "fn on(rows: list<Quote>, i: i64) -> Quote { when { return rows[i] } }",
            "::hglrt::child(rows_hgl, ",
        ),
        (
            "fn on(rows: list<Quote>, i: i64) -> Quote? { when { return rows[i] } }",
            "::hglrt::child(rows_hgl, ",
        ),
        (
            "fn on(book: dict<str, Quote>, key: str) -> Quote { when { return book[key] } }",
            "::hglrt::keyed_child(book_hgl, ",
        ),
        (
            "fn on(rows: list<Quote>, i: i64) -> Quote { when {\nlet row = rows[i]\nreturn row\n} }",
            "row_hgl(",
        ),
    ] {
        let unit = unit(node);
        in_order(&unit, &["::hglrt::pass_on(out_, ", view]);
        assert!(!unit.contains("read_bound_child("), "{unit}");
    }
}

/// TIME-7, TIME-10: a position of a fixed list is read with the designation of the
/// list, also where another input alone wakes the node.
#[test]
fn a_position_of_a_fixed_list_samples_its_list() {
    let unit = unit(
        "fn on(tick: i64, rows: list<Quote, 2>) -> Quote {\n    when modified(tick) && valid(rows[0]) { return rows[0] }\n}",
    );
    in_order(
        &unit,
        &[
            "::hglrt::pass_on(out_, ::hglrt::child(rows_hgl, 0",
            ", nullptr, ::hglrt::fn_taking(input_observer_1_, input_held_1_));",
        ],
    );
}

/// TIME-7, GEN-20: a part of the result is written inside the delta's own block,
/// so an input that received nothing adds no entry.
#[test]
fn a_part_of_the_result_takes_the_delta() {
    for (node, parts) in [
        (
            "fn on(q: Quote) -> Book {\n    inject out\n    when { out.quote = q }\n}",
            ["::hglrt::passed_on(q_hgl, ", "::hglrt::publish(", "});"],
        ),
        (
            "fn on(q: Quote) -> Book {\n    inject out\n    when { out.main = q }\n}",
            ["::hglrt::passed_on(q_hgl, ", "::hglrt::publish(", "});"],
        ),
        (
            "fn on(id: str, q: Quote) -> dict<str, Quote> {\n    inject out\n    when { out[id] = q }\n}",
            ["::hglrt::passed_on(q_hgl, ", "::hglrt::out_entry(", "});"],
        ),
    ] {
        let unit = unit(node);
        in_order(&unit, &parts);
        assert!(!unit.contains("checked_whole(q_hgl)"), "{unit}");
    }
}

/// TIME-1, TIME-7: what publishes whole, a place of another type and a copy read
/// the value.
#[test]
fn another_write_reads_the_value() {
    for node in [
        "fn on(q: i64) -> i64 { when { return q } }",
        "fn on(q: atomic<Quote>) -> atomic<Quote> { when { return q } }",
        "fn on(q: Quote) -> atomic<Quote> { when all_valid(q) { return q } }",
        "fn on(q: Quote) -> Book {\n    inject out\n    when all_valid(q) { out.whole = q }\n}",
        "fn on(q: Quote) -> Quote { when all_valid(q) {\nvar held = q\nreturn held\n} }",
    ] {
        let unit = unit(node);
        assert!(unit.contains("checked_whole(q_hgl)"), "{node}:\n{unit}");
        assert!(
            !unit.contains("pass_on(") && !unit.contains("passed_on("),
            "{node}:\n{unit}"
        );
    }
}

/// TIME-7, TYPE-11, END-5: a window passes its arrival on to what the evaluation
/// holds, and to a window in a part of the result.
#[test]
fn a_window_passes_on_what_arrived() {
    for window in [
        "rolling_window<i64, 3, 1>",
        "rolling_window<i64, 3us, 0us>",
        "rolling_window<i64?, 3, 1>",
    ] {
        let whole = unit(&format!(
            "fn on(w: {window}) -> {window} {{ when {{ return w }} }}"
        ));
        in_order(
            &whole,
            &["::hglrt::passed_on(w_hgl, ", "arrival_.hold(given_", "});"],
        );
        assert!(!whole.contains("checked_whole(w_hgl)"), "{whole}");
        let part = module(&format!(
            "module m\nstruct Recent {{ prices: {window} }}\nexport fn on(w: {window}) -> Recent {{\n    inject out\n    when {{ out.prices = w }}\n}}\n"
        ));
        in_order(
            &part,
            &["::hglrt::passed_on(w_hgl, ", "::hglrt::publish(", "});"],
        );
    }
}
