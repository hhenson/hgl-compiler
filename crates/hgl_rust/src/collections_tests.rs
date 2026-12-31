//! Sets and dictionaries in nodes, graphs and traces as text (`collections`,
//! `nodes::keyed`). The driver's `generated::keyed` compiles and runs a program of
//! them.

use crate::tests::module;

/// Asserts that `text` has each of `parts`.
fn holds(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "no `{part}` in\n{text}");
    }
}

/// TIME-1, CTRL-12, COLL-1 to COLL-3, END-8: an input is read in place, and an entry
/// by its key.
#[test]
fn a_node_reads_a_collection_in_place() {
    let (text, said) = module(
        "module m
fn total(book: dict<str, f64>) -> f64 {
    when {
        var sum = 0.0
        for id, worth in book { sum += worth }
        return sum
    }
}
fn count(ids: set<str>) -> i64 { when { return len(ids) } }
fn at(book: dict<i64, f64>, id: i64) -> f64 { when valid(book[id]) { return book[id] } }
fn known(ids: set<str>, id: str) -> bool { when { return has(ids, id) } }
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "book: Wire<::hgl_engine::Dict<::hgl_engine::types::Str, f64>>",
            "ids: Wire<::hgl_engine::Set<::hgl_engine::types::Str>>",
            "for (id, worth) in ((book.value()).ok_or_else(",
            "?.entries()) {",
            "?.size()).unwrap_or(i64::MAX)",
            "book.child((id.value().copied())",
            ").valid()",
            ".value().cloned()",
            "temp3.has(&temp4)",
        ],
    );
}

/// TIME-7, TYPE-16, END-11: an entry, a whole value, a change and an `invalidate`. An
/// input that is passed on is published as the change it received.
#[test]
fn a_node_writes_a_collection() {
    let (text, said) = module(
        "module m
fn latest(id: str, price: f64) -> dict<str, f64> {
    inject out
    when { out[id] = price }
}
fn seen(id: str) -> set<str> { when { return delta<set<str>>(added: {id,}) } }
fn only(id: str) -> set<str> { when { return {id,} } }
fn passed(book: dict<str, f64>) -> dict<str, f64> { when { return book } }
fn cleared(x: i64) -> dict<i64, i64> {
    inject out
    when {
        if x < 0 { invalidate(out) } else { return delta<dict<i64, i64>>(removed: {x,}) }
    }
}
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "temp0.put(temp2, temp3, crate::at(4))?;",
            "::hgl_engine::collections::SetDelta { added: temp3, \
             removed: ::std::vec::Vec::new() }",
            "temp0.apply(temp2, crate::at(6))?;",
            "::hgl_engine::collections::set::<::hgl_engine::types::Str>(::std::vec![",
            "temp0.replace(temp2, crate::at(7))?;",
            "if let Some(temp2) = book.delta() {",
            "let _ = temp0.invalidate();",
            "::hgl_engine::collections::DictDelta { updated: ::std::vec::Vec::new(), \
             removed: temp4 }",
        ],
    );
}

/// TIME-10, IDX-6, TST-5: a graph follows the entry of a key, and a cell is a whole
/// value or a change.
#[test]
fn a_graph_selects_an_entry_and_a_trace_has_edits() {
    let (text, said) = module(
        "module m
fn one(book: dict<str, f64>) -> f64 => book[\"VOD\"]
fn kept(ids: set<i64>) -> set<i64> { when { return ids } }
test t {
    eval one([{\"VOD\": 1.0}, delta<dict<str, f64>>(removed: {\"VOD\",})])
    assert eval kept([{1, 2}]) == [{2, 1}]
}
",
    );
    assert_eq!(said, [""; 0]);
    let key = "::hgl_engine::types::Str::from(\"VOD\")";
    holds(
        &text,
        &[
            &format!("wiring.replay::<::hgl_engine::types::Str>(vec![(0, {key})])"),
            "wiring.select(book, temp",
            &format!("::hgl_engine::collections::DictEdit::Whole(vec![({key}, 1.0)])"),
            &format!(
                "::hgl_engine::collections::DictEdit::Delta(\
                 ::hgl_engine::collections::DictDelta {{ updated: vec![], removed: vec![{key}] }})"
            ),
            "wiring.replay_edits::<::hgl_engine::Set<i64>>(vec![(0, \
             ::hgl_engine::collections::SetEdit::Whole(vec![1, 2]))])",
            "test.evaluate::<::hgl_engine::collections::SetRecord<i64>>(2, None, ",
            "cells: &[(0, ::hgl_engine::collections::SetEdit::Whole(vec![2, 1]))]",
        ],
    );
}

/// What is left of the slice is named where it stands: a dictionary of structs, and a
/// call that is lifted over one.
#[test]
fn every_other_form_of_a_collection_is_named() {
    let (_, said) = module(
        "module m
struct Quote {
    bid: f64
    ask: f64
}
fn bid(book: dict<str, Quote>, id: str) -> f64 {
    when valid(book[id].bid) { return book[id].bid }
}
fn counted(ids: set<str>) -> i64 => len(ids)
",
    );
    assert_eq!(
        said,
        [
            "6: the type `dict<str, Quote>` of the input `book`",
            "9: the lifted call of `len`",
        ]
    );
}
