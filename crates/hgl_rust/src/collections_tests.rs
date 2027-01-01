//! Sets and dictionaries in nodes, graphs and traces as text (`collections`,
//! `nodes::keyed`). The driver's `generated::keyed` compiles and runs a program of
//! them.

use crate::tests::{module, written};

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

/// COLL-3, COLL-11, CORE-11: the private lookup reads an input in place and
/// searches a local set by key, just as the public candidate does.
#[test]
fn private_set_lookup_uses_the_input_and_value_paths() {
    let (output, said) = written(&[
        (
            "private.hgl",
            r#"module core part private_checks
native const fn _set_has<T>(store: set<T>, key: T) -> bool
export fn probe(ids: set<str>, id: str) -> bool {
    when {
        let snapshot: set<str> = ids
        return _set_has(ids, id) && _set_has(snapshot, id)
    }
}
"#,
        ),
        (
            "m.hgl",
            "module m\nfn known(ids: set<str>, id: str) -> bool => probe(ids, id)\n",
        ),
    ]);
    assert!(said.is_empty(), "{said:?}");
    let core = output
        .files
        .iter()
        .find(|file| file.path == "crates/core_/src/lib.rs")
        .unwrap();
    holds(&core.text, &["temp3.has(&temp4)", "temp3.contains(&temp4)"]);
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

/// END-4, END-11: a node that takes a scalar away refuses a later write of the evaluation,
/// and one that never does asks nothing.
#[test]
fn a_node_takes_a_scalar_away() {
    let (text, said) = module(
        "module m
fn shown(x: i64) -> i64 {
    inject out
    when {
        if x < 0 { invalidate(out) }
    }
    when {
        if x != 0 { return x }
    }
}
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "let temp7 = ::std::cell::Cell::new(false);",
            "let _ = { temp7.set(true); temp0.invalidate() };",
            "if temp7.get() { return Err(::hgl_engine::Fault::new(\"value.write_after_invalidate\", crate::at(8))); }",
        ],
    );
    let (text, said) = module("module m\nfn same(x: i64) -> i64 { when { return x } }\n");
    assert_eq!(said, [""; 0]);
    assert!(!text.contains("temp7"), "{text}");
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

/// TYPE-9, TIME-1, TIME-9, CTRL-12, COLL-1, COLL-2: an entry that is a struct lies in
/// the dictionary with a view of each part. A loop reads each entry whole.
/// TIME-7: returning the entry forwards its change through those views.
#[test]
fn a_node_reads_the_parts_of_an_entry() {
    let (text, said) = module(
        "module m
struct Quote {
    bid: f64
    ask: f64
}
fn bid(book: dict<str, Quote>, id: str) -> f64 {
    when valid(book[id].bid) && modified(book[id].bid) { return book[id].bid }
}
fn asked(book: dict<str, Quote>, id: str) -> bool {
    when { return all_valid(book[id]) && valid(book[id]) && has(book, id) && len(book) > 1 }
}
fn total(book: dict<str, Quote>) -> f64 {
    when {
        var sum = 0.0
        for id, quote in book { sum += quote.ask }
        return sum
    }
}
fn entry(book: dict<str, Quote>, id: str) -> Quote {
    when all_valid(book[id]) { return book[id] }
}
fn second(rows: dict<i64, list<f64, 2>>, i: i64) -> f64 {
    when all_valid(rows[1]) { return rows[1][i] }
}
",
    );
    assert_eq!(said, [""; 0]);
    let quote = "::hgl_engine::composite::Both<::hgl_engine::composite::Leaf<f64>, \
                 ::hgl_engine::composite::Both<::hgl_engine::composite::Leaf<f64>, ()>>";
    holds(
        &text,
        &[
            &format!(
                "book: Wire<::hgl_engine::Dict<::hgl_engine::types::Str, \
                 ::hgl_engine::composite::InPlace<{quote}>>>"
            ),
            "::hgl_engine::composite::valid(&book.parts((id.value().cloned())",
            "::hgl_engine::composite::modified(&book.parts(",
            ").first.value().cloned())",
            "::hgl_engine::composite::all_valid(&book.parts(",
            "::forwarded(&book.parts(",
            "book.child((id.value().cloned())",
            "temp3.has(&temp4)",
            "?.size()).unwrap_or(i64::MAX)",
            "for (id, quote) in ((book.wholes()).ok_or_else(",
            "quote.rest.first.clone()",
            "::hgl_engine::composite::position(&rows.parts(1_i64), ",
        ],
    );
}

/// TIME-7, TYPE-16, END-11: an entry is written whole, by a part, by a change and by
/// the change that an input received. Each is a change of its parts.
#[test]
fn a_node_writes_the_parts_of_an_entry() {
    let (text, said) = module(
        "module m
struct Quote {
    bid: f64
    ask: f64
}
fn whole(id: str, p: f64) -> dict<str, Quote> {
    inject out
    when { out[id] = Quote(bid: p, ask: p) }
}
fn one_side(id: str, p: f64) -> dict<str, Quote> {
    inject out
    when { out[id].ask = p }
}
fn row(id: str, i: i64, p: f64) -> dict<str, list<f64, 2>> {
    inject out
    when { out[id][i] = p }
}
fn changed(id: str, p: f64) -> dict<str, Quote> {
    when {
        if p < 0.0 { return delta<dict<str, Quote>>(removed: {id,}) }
        return delta<dict<str, Quote>>(updated: {id: delta<Quote>(ask: p)})
    }
}
fn latest(id: str, quote: Quote) -> dict<str, Quote> {
    inject out
    when valid(id) && all_valid(quote) { out[id] = quote }
}
fn passed(book: dict<str, Quote>) -> dict<str, Quote> { when { return book } }
fn only(id: str, p: f64) -> dict<str, Quote> { when { return {id: Quote(bid: p, ask: p)} } }
fn cleared(id: str) -> dict<str, Quote> {
    inject out
    when { invalidate(out[id]) }
}
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "as ::hgl_engine::composite::EntryParts>::given({ let temp3: f64 = ",
            "temp0.change_entry(temp2, temp3, crate::at(8))?;",
            "temp4.rest.first = temp3;",
            "temp0.change_entry(temp2, temp4, crate::at(12))?;",
            "let temp5: usize = (::hgl_engine::composite::place_of(2, ",
            "temp4.0[temp5] = temp3;",
            "::hgl_engine::composite::Moved::<f64>::from(Some(",
            "::hgl_engine::composite::Both { first: ::std::default::Default::default(), rest: ",
            "::hgl_engine::collections::DictDelta { updated: ::std::vec::Vec::new(), \
             removed: temp4 }",
            "::forwarded(&quote);",
            "if let Some(temp2) = book.changes() {",
            "temp0.change(temp2, crate::at(28))?;",
            "temp0.replace_wholes(temp2, crate::at(29))?;",
            "temp0.invalidate_entry(",
        ],
    );
}

/// TIME-1, CTRL-12, TYPE-10: a dictionary read whole is a list of plain entries, in a
/// local, in a loop and written out. A fixed list in a local is written back as an entry.
#[test]
fn a_dictionary_of_composites_is_an_ordinary_value() {
    let (text, said) = module(
        "module m
struct Quote {
    bid: f64
    ask: f64
}
fn held(book: dict<str, Quote>, id: str) -> f64 {
    when {
        let snapshot: dict<str, Quote> = book
        var sum = 0.0
        for k, q in snapshot { sum += q.bid }
        for k, q in ({id: Quote(bid: 1.0, ask: 2.0)}) { sum += q.ask }
        return if has(snapshot, id) && len(snapshot) > 0 { sum } else { 0.0 }
    }
}
fn copied(rows: dict<str, list<f64, 2>>) -> dict<str, list<f64, 2>> {
    inject out
    when { for k, row in rows { out[k] = row } }
}
",
    );
    assert_eq!(said, [""; 0]);
    let plain = "::hgl_engine::composite::Both<f64, ::hgl_engine::composite::Both<f64, ()>>";
    holds(
        &text,
        &[
            &format!(
                "let snapshot: ::std::vec::Vec<(::hgl_engine::types::Str, {plain})> = \
                 (book.wholes()).ok_or_else("
            ),
            "for (k, q) in (snapshot.clone()) {",
            &format!("::hgl_engine::collections::dict::<::hgl_engine::types::Str, {plain}>("),
            "let temp3 = &snapshot; ",
            "snapshot.len()",
            "let row = row.0.to_vec();",
            "::given(::hgl_engine::composite::row::<f64, 2>(&row));",
        ],
    );
}

/// TYPE-16i: a cell whose entry is not written is named by the type of that entry.
#[test]
fn an_entry_of_a_trace_that_is_not_written_is_named() {
    let (_, said) = module(
        "module m
struct Quote {
    bid: f64
    ask: f64
}
fn kept(book: dict<str, Quote>) -> dict<str, Quote> { when { return book } }
test t {
    eval kept([
        {\"a\": Quote(bid: 1.0, ask: 2.0)},
        delta<dict<str, Quote>>(updated: {\"a\": delta<Quote>(removed: {\"ask\",})}),
    ])
}
",
    );
    assert_eq!(
        said,
        ["10: this entry of the type `delta<Quote>` in a trace"]
    );
}

/// TIME-1, TIME-10, TST-5, TYPE-16: a graph follows each part of an entry by itself, and
/// a cell gives whole entries or the parts that it names. A record has their names.
#[test]
fn a_graph_and_a_trace_have_the_parts_of_an_entry() {
    let (text, said) = module(
        "module m
struct Quote {
    bid: f64
    ask: f64
}
fn ask(book: dict<str, Quote>) -> f64 => book[\"a\"].ask
fn kept(book: dict<str, Quote>) -> dict<str, Quote> { when { return book } }
test t {
    eval ask([{\"a\": Quote(bid: 1.0, ask: 2.0)}])
    assert eval kept([{\"a\": Quote(ask: 2.0, bid: 1.0)}]) == [
        delta<dict<str, Quote>>(updated: {\"a\": delta<Quote>(ask: 2.0)}, removed: {\"b\",}),
    ]
}
",
    );
    assert_eq!(said, [""; 0]);
    let key = "::hgl_engine::types::Str::from(\"a\")";
    let both = "::hgl_engine::composite::Both";
    holds(
        &text,
        &[
            "{ let entry = wiring.select_parts(book, temp",
            "(\"bid\", entry.first.into()), (\"ask\", entry.rest.first.into()), ]) }",
            ".field_or_silent::<f64>(\"ask\", wiring)",
            "wiring.replay_entries::<::hgl_engine::types::Str, ",
            &format!(
                "::hgl_engine::collections::EntriesEdit::Whole(vec![({key}, \
                 {both} {{ first: 1.0, rest: {both} {{ first: 2.0, rest: () }} }})])"
            ),
            "struct Entry0;",
            "::hgl_engine::composite::Names { ty: \"m::Quote\", \
             kind: ::hgl_engine::composite::Kind::Struct, parts: &[(\"bid\", ",
            "test.evaluate::<::hgl_engine::collections::EntriesRecord<",
            "::hgl_engine::collections::EntriesCell::new(",
            &format!(
                "updated: vec![({key}, {both} {{ first: ::hgl_engine::composite::Moved::Kept, \
                 rest: {both} {{ first: ::hgl_engine::composite::Moved::Given(2.0), rest: () }} }})]"
            ),
        ],
    );
}

/// TYPE-10, FN-6. A dictionary of growing lists and a lifted set call
/// are still declined at their respective sites.
#[test]
fn every_other_form_of_a_collection_is_named() {
    let (_, said) = module(
        "module m
fn first(rows: dict<str, list<f64>>, id: str) -> f64 {
    when valid(rows[id][0]) { return rows[id][0] }
}
fn counted(ids: set<str>) -> i64 => len(ids)
",
    );
    assert_eq!(
        said,
        [
            "2: the type `dict<str, list<f64>>` of the input `rows`",
            "5: the lifted call of `len`",
        ]
    );
}

/// NATIVE-7, FN-15, COLL-8, COLL-11. Core's private native receives the
/// local itself for a set of scalars and for a set of atomic list payloads.
#[test]
fn private_set_insertion_mutates_the_local() {
    let (output, said) = crate::tests::written(&[
        (
            "insert.hgl",
            r#"module core part insertion_check
native const fn _set_insert<T>(var values: set<T>, member: T)

export const fn insert_int(input: set<i64>, member: i64) -> set<i64> {
    var values = input
    _set_insert(values, member)
    return values
}

export fn count_atomic(member: atomic<list<i64, 2>>) -> i64 {
    when {
        let whole: list<i64, 2> = member
        var values: set<list<i64, 2>> = {,}
        _set_insert(values, whole)
        _set_insert(values, whole)
        return len(values)
    }
}
"#,
        ),
        (
            "m.hgl",
            r#"module m
test insertion {
    let old: set<i64> = {1,}
    assert len(insert_int(old, 1)) == 1
    assert len(insert_int(old, 2)) == 2
    assert len(old) == 1
    assert eval count_atomic([[1, 2]]) == [1]
}
"#,
        ),
    ]);
    assert!(said.is_empty(), "{said:?}");
    let core = output
        .files
        .iter()
        .map(|file| file.text.as_str())
        .collect::<String>();
    assert!(
        core.contains("member.value().map(|temp3| temp3.0.to_vec())"),
        "{core}"
    );
    assert_eq!(
        core.matches("::hgl_engine::collections::insert_set_member(&mut values, temp3)")
            .count(),
        3,
        "{}",
        core
    );
}

/// COLL-1, CORE-11: private length calls read the ordinary collection values.
#[test]
fn private_lengths_read_collection_sizes() {
    let (output, said) = crate::tests::written(&[
        (
            "lengths.hgl",
            r#"module core part length_check
native const fn _list_len<T>(values: list<T>) -> i64
native const fn _set_len<T>(values: set<T>) -> i64
native const fn _dict_len<K, V>(values: dict<K, V>) -> i64

export const fn sizes(xs: list<i64>, ys: set<i64>, zs: dict<str, i64>) -> i64 =>
    _list_len(xs) + _set_len(ys) + _dict_len(zs)
"#,
        ),
        (
            "m.hgl",
            r#"module m
test lengths {
    let members: set<i64> = {1,}
    assert sizes([1, 2], members, {"a": 1}) == 4
}
"#,
        ),
    ]);
    assert!(said.is_empty(), "{said:?}");
    let text = output
        .files
        .iter()
        .map(|file| file.text.as_str())
        .collect::<String>();
    holds(&text, &["(&xs).len()", "ys.len()", "zs.len()"]);
}

/// TST-7, ERR-19: checking an early edit still validates its members.
#[test]
fn early_input_cannot_hide_a_computed_set_member() {
    let (_, said) = module(
        "module m
fn kept(ids: set<i64>) -> set<i64> { when { return ids } }
test t { eval kept([@1970-01-01T00:00Z: {1 // 0,}]) }
",
    );
    assert_eq!(said, ["3: a cell of a trace that is no literal"]);
}
