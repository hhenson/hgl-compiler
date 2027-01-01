//! Sets and dictionaries in nodes, graphs and traces as text (`collections`,
//! `nodes::keyed`). The driver's `generated::keyed` compiles and runs a program of
//! them.

use crate::tests::{module, refusals, written};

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
    assert_eq!(core.text.matches("temp3.has(&temp4)").count(), 2);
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
            "temp0.replace(temp2.into_vec(), crate::at(7))?;",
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
            "let _cleared = ::std::cell::Cell::new(false);",
            "let _ = { _cleared.set(true); temp0.invalidate() };",
            "if _cleared.get() { return Err(::hgl_engine::Fault::new(\"value.write_after_invalidate\", crate::at(8))); }",
        ],
    );
    let (text, said) = module("module m\nfn same(x: i64) -> i64 { when { return x } }\n");
    assert_eq!(said, [""; 0]);
    assert!(!text.contains("_cleared"), "{text}");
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
                "let snapshot: ::hgl_engine::collections::Entries<::hgl_engine::types::Str, {plain}> = \
                 ::hgl_engine::collections::dict((book.wholes()).ok_or_else("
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

/// TYPE-16i: a cell takes a part of an entry away by its name. One whose entry is not
/// written is named by the type of that entry.
#[test]
fn an_entry_of_a_trace_that_is_not_written_is_named() {
    let (text, said) = module(
        "module m
const fn named() -> str => \"ask\"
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
test u { eval kept([delta<dict<str, Quote>>(updated: {\"a\": delta<Quote>(removed: {named(),})})]) }
",
    );
    assert_eq!(
        said,
        ["14: this entry of the type `delta<Quote>` in a trace"]
    );
    holds(
        &text,
        &["rest: ::hgl_engine::composite::Both { first: ::hgl_engine::composite::Moved::Lost,"],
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

/// TYPE-10, TYPE-16c, TYPE-25, FN-15. What has no form yet is named where it stands: a
/// dictionary of growing lists, a key of a connection that has parts, the change of an
/// entry that has a struct in it, and a place in a call that a nullable leads to.
#[test]
fn every_other_form_of_a_collection_is_named() {
    let (_, said) = module(
        "module m
struct Quote {
    bid: f64
    ask: f64
}
fn first(rows: dict<str, list<f64>>, id: str) -> f64 {
    when valid(rows[id][0]) { return rows[id][0] }
}
fn counted(ids: set<tuple<str, i64>>) -> i64 { when { return len(ids) } }
struct Line { main: Quote }
fn changed(book: dict<str, Line>) -> i64 { when { return len(delta_value(book).updated) } }
struct Desk { sizes: list<i64> }
const fn grown(x: i64) -> i64 {
    var desk: Desk? = Desk(sizes: [])
    if desk != null { append(desk.sizes, x) }
    return x
}
",
    );
    assert_eq!(
        said,
        [
            "6: the type `dict<str, list<f64>>` of the input `rows`",
            "9: the type `set<tuple<str, i64>>` of the input `ids`",
            "11: the argument type `dict<str, delta<Line>>` of `len`",
            "15: this place in a call of `append`",
        ]
    );
}

/// TYPE-9, TIME-7: a node has no part of an output that can hold a null yet. The refusal has
/// the name in the catalogue that one of any other output has.
#[test]
fn a_part_of_a_nullable_output_is_named() {
    let said = refusals(
        "module m
fn again(step: i64) -> list<i64>? {
    inject out
    when {
        if valid(out[0]) { return null }
        return [step]
    }
}
",
    );
    let said: Vec<_> = said.iter().map(|(name, said)| (*name, &**said)).collect();
    assert_eq!(said, [(Some("OUTPUT_PART"), "5: a part of this output")]);
}

/// TYPE-16c, END-3: a property is taken from the change that an input received, and of a
/// change in a local that property alone is copied.
#[test]
fn a_node_reads_the_properties_of_a_change() {
    let (text, said) = module(
        "module m
struct Quote {
    bid: f64
    ask: f64
}
fn gone(book: dict<str, f64>, id: str) -> bool {
    when modified(book) { return has(delta_value(book).removed, id) }
}
fn at(book: dict<str, f64>, id: str) -> f64 {
    when modified(book) {
        let change = delta_value(book)
        return change.updated[id]
    }
}
fn joined(ids: set<str>) -> set<str> { when { return delta_value(ids).added } }
fn withdrawn(book: dict<str, Quote>) -> i64 {
    when { return len(delta_value(book).removed) }
}
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "(book.delta()).ok_or_else(",
            "?).removed); let temp4",
            "let temp3 = &change.updated; ",
            "::hgl_engine::collections::delta_entry(temp3, &temp4).cloned()",
            "\"value.missing_key\"",
            "(ids.delta()).ok_or_else(",
            "?).added);",
            "(book.changes()).ok_or_else(",
        ],
    );
}

/// FN-6, FN-11, FN-12, COLL-5, TIME-7: a lifted function takes the members or the entries
/// as a list and publishes a collection whole. `len` and `has` read the engine's own.
#[test]
fn a_call_is_lifted_over_a_collection() {
    let (text, said) = module(
        "module m
struct Quote {
    bid: f64
    ask: f64
}
const fn total(book: dict<str, f64>) -> i64 => len(book)
const fn same(ids: set<str>) -> set<str> => ids
const fn kept(book: dict<str, Quote>) -> dict<str, Quote> => book
fn totalled(book: dict<str, f64>) -> i64 => total(book)
fn again(ids: set<str>) -> set<str> => same(ids)
fn whole(book: dict<str, Quote>) -> dict<str, Quote> => kept(book)
fn size(ids: set<str>) -> i64 => len(ids)
fn known(book: dict<str, f64>, id: str) -> bool => has(book, id)
fn quoted(book: dict<str, Quote>) -> bool => has(book, \"VOD\")
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "let Some(p0) = p0.value().map(|held| held.entries().collect::<::hgl_engine::collections::Entries<::hgl_engine::types::Str, f64>>())",
            "let Some(p0) = p0.value().map(|held| held.members().collect::<::hgl_engine::collections::Members<::hgl_engine::types::Str>>())",
            "let Some(p0) = p0.wholes()",
            "out.replace((crate::same(p0)?).into_vec(), Self::DESC.at)?;",
            "out.replace_wholes((crate::kept(p0)?).into_vec(), Self::DESC.at)?;",
            "if let Some(p0) = p0.value() {",
            "out.write(i64::try_from(p0.size()).unwrap_or(i64::MAX));",
            "out.write(p0.has(&p1));",
            "let Some(p0) = p0.value().filter(|_| p0.all_whole())",
            "out.write(p0.has(&settings.p1.clone()));",
        ],
    );
}

/// LIST-1, LIST-2, COLL-4, SET-1, FN-15: a native changes the local itself, after what it
/// is given is evaluated. The keys of an input are read in place.
#[test]
fn a_native_changes_a_local_in_place() {
    let (text, said) = module(
        "module m
fn kept(ids: set<str>, id: str) -> i64 {
    when {
        var rest: set<str> = ids
        remove(rest, id)
        return len(rest)
    }
}
const fn grown(n: i64) -> list<i64> {
    var xs: list<i64> = []
    append(xs, n)
    extend(xs, [n, n])
    return xs
}
const fn without(book: dict<str, i64>, id: str) -> set<str> {
    var rest = book
    remove(rest, id)
    return keys(rest)
}
fn named(book: dict<str, i64>) -> i64 { when { return len(keys(book)) } }
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "let temp3 = &mut rest; temp3.remove_member(&temp4) };",
            "let temp3 = &mut xs; temp3.push(temp4) };",
            "let temp3 = &mut xs; temp3.extend(temp4) };",
            "let temp3 = &mut rest; temp3.remove_entry(&temp4) };",
            "(rest).iter().map(|temp5| temp5.0.clone()).collect::<",
            "?.valid_keys().collect::<",
        ],
    );
}

/// FN-15, EXPR-2, LIST-1, COLL-4: a place inside a local is looked up after its key or
/// index and what the call is given, which are evaluated in the order written.
#[test]
fn a_native_changes_a_place_inside_a_local() {
    let (text, said) = module(
        "module m
struct Desk {
    name: str
    sizes: list<i64>
}
const fn grown(x: i64) -> list<list<i64>> {
    var rows: list<list<i64>> = [[]]
    append(rows[x], 7)
    append(item: 8, values: rows[x])
    return rows
}
const fn sized(x: i64) -> Desk {
    var desk = Desk(name: \"a\", sizes: [])
    append(desk.sizes, x)
    return desk
}
const fn cut(books: dict<str, set<str>>, desk: str, id: str) -> dict<str, set<str>> {
    var rest = books
    remove(rest[desk], id)
    return rest
}
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "{ let temp10: i64 = x; let temp4: i64 = 7_i64; let temp3 = &mut rows; \
             let temp3 = (::hgl_engine::collections::element_mut(temp3, temp10)).ok_or_else(",
            "{ let temp4: i64 = 8_i64; let temp10: i64 = x; let temp3 = &mut rows; ",
            "\"value.index_out_of_range\"",
            "let temp3 = &mut desk; let temp3 = &mut temp3.rest.first; temp3.push(temp4) };",
            "(::hgl_engine::collections::entry_mut(temp3, &temp10)).ok_or_else(",
            "\"value.missing_key\"",
            "temp3.remove_member(&temp4) };",
        ],
    );
}

/// TYPE-16c, TYPE-16i: the change of each entry that has parts is a value of its own. A
/// field of it is null where it was not given, and it names what lost its value.
#[test]
fn a_node_reads_the_change_of_an_entry_with_parts() {
    let source = include_str!("../../../hgl_rust_driver/tests/goldens/places.hgl");
    let (output, said) = written(&[("places.hgl", source)]);
    assert_eq!(said, [""; 0]);
    let text: String = output.files.iter().map(|file| file.text.as_str()).collect();
    holds(
        &text,
        &[
            "(book.changes()).ok_or_else(",
            "let bid: ::std::option::Option<i64> = change.first.update();",
            "let change: ::hgl_engine::collections::DictDelta<::hgl_engine::types::Str, <",
            "let temp3 = &change.updated; ",
            "::hgl_engine::collections::delta_entry(temp3, &temp4).cloned()",
            "temp3.first.update()",
            "Some((temp5 as i64, temp6.update()?))",
        ],
    );
}

/// TYPE-16c, TYPE-16d: a change names what lost its value. One that is written out has its
/// type with it, so that a property can be read at once.
#[test]
fn a_change_with_parts_is_written_out_and_names_what_it_lost() {
    let (text, said) = module(
        "module m
struct Quote {
    bid: f64
    ask: f64
}
fn lost(book: dict<str, Quote>, id: str) -> bool {
    when modified(book) {
        let change = delta_value(book)
        if has(change.updated, id) { return has(change.updated[id].removed, \"ask\") }
    }
}
const fn given(x: f64) -> delta<Quote> => delta<Quote>(bid: x)
const fn read(x: f64) -> f64? => delta<Quote>(bid: x).bid
const fn left(id: str) -> set<str> => delta<dict<str, Quote>>(removed: {id,}).removed
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "::hgl_engine::composite::lost::<",
            "::hgl_engine::types::Str::from([\"bid\", \"ask\"][temp5])",
            "fn given(",
            " as ::hgl_engine::composite::EntryParts>::Change = ::hgl_engine::composite::Both { \
             first: temp3, rest: ",
            "; temp2 }).first.update()",
            "let temp5: ::hgl_engine::collections::DictDelta<::hgl_engine::types::Str, <",
            "removed: temp4 }; temp5 }).removed",
        ],
    );
}

/// EXPR-3, EXPR-18, ERR-6: a field of a local and what several steps lead to are written in
/// place, after each key, each index and the value are evaluated.
#[test]
fn a_part_of_a_local_is_written_in_place() {
    let (text, said) = module(
        "module m
struct Quote {
    bid: i64
    ask: i64
}
const fn moved(quotes: dict<str, Quote>, id: str, by: i64) -> dict<str, Quote> {
    var book = quotes
    book[id].ask += by
    return book
}
const fn placed(x: i64) -> list<dict<str, i64>> {
    var rows: list<dict<str, i64>> = [{:}]
    rows[-1][\"a\"] = x
    return rows
}
",
    );
    assert_eq!(said, [""; 0]);
    let core = "::hgl_engine::collections";
    holds(
        &text,
        &[
            "let temp10: ::hgl_engine::types::Str = id.clone();",
            &format!("let temp3 = &book; let temp3 = ({core}::entry(temp3, &temp10)).ok_or_else("),
            "let temp3 = &temp3.rest.first; temp3.clone() }",
            "let temp3 = &mut book;\n",
            &format!("let temp3 = ({core}::entry_mut(temp3, &temp10)).ok_or_else("),
            "let temp3 = &mut temp3.rest.first;\n        *temp3 = temp4;\n",
            &format!("let temp3 = ({core}::element_mut(temp3, temp10)).ok_or_else("),
            &format!("{core}::put(temp3, temp11, temp4);"),
        ],
    );
}

/// COLL-7, COLL-11, TYPE-1: a key with parts is compared and hashed by all of them. One
/// that holds an `f64` has no form.
#[test]
fn a_key_can_have_parts() {
    let (text, said) = module(
        "module m
struct Listing {
    venue: str
    line: i64
}
const fn held(venue: str) -> i64 {
    let book: dict<tuple<str, i64>, i64> = {(venue, 1): 2}
    let listed: set<Listing> = {Listing(line: 1, venue: venue),}
    return book[(venue, 1)] + len(listed)
}
",
    );
    assert_eq!(said, [""; 0]);
    let key = "::hgl_engine::composite::Both<::hgl_engine::types::Str, \
               ::hgl_engine::composite::Both<i64, ()>>";
    holds(
        &text,
        &[
            &format!("let book: ::hgl_engine::collections::Entries<{key}, i64> = "),
            &format!("::hgl_engine::collections::set::<{key}>("),
            "::hgl_engine::collections::entry(temp3, &temp4)",
        ],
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
        core.matches("::hgl_engine::collections::insert_set_member(temp3, temp4)")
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

/// TST-7, ERR-19, EXPR-2: a member of an early edit is worked out before its time is checked.
#[test]
fn early_input_cannot_hide_a_computed_set_member() {
    let (text, said) = module(
        "module m
fn kept(ids: set<i64>) -> set<i64> { when { return ids } }
test t { eval kept([@1970-01-01T00:00Z: {1 // 0,}]) }
",
    );
    assert_eq!(said, [""; 0]);
    let member = text.find("let cell0: i64").unwrap();
    assert!(member < text.find("trace.before_start").unwrap(), "{text}");
}

/// EXPR-3, COLL-1 to COLL-4, IDX-4. State and cache use the same index as
/// locals. A fallback read borrows the cache across its two scalar arguments.
#[test]
fn growing_state_and_editing_cache_use_indexed_values() {
    let source = include_str!("../../../hgl_cli/tests/hgraph/fixtures/collections/w1.hgl");
    let (output, said) = written(&[("w1.hgl", source)]);
    assert!(said.is_empty(), "{said:?}");
    let text: String = output.files.iter().map(|file| file.text.as_str()).collect();
    holds(
        &text,
        &[
            "::hgl_engine::collections::Entries<i64, i64>",
            "::hgl_engine::collections::Members<i64>",
            "::hgl_engine::collections::put(temp3, temp10, temp4)",
            "::hgl_engine::collections::entry(temp3, &temp4)",
            "::hgl_engine::collections::get(temp3, temp4, temp5)",
            "temp3.remove_member(&temp4)",
            "temp3.remove_entry(&temp4)",
        ],
    );
    assert!(!text.contains("self.m.clone()"), "{text}");
}

/// TYPE-10, TIME-1, TIME-7. Removing a key (COLL-4) forces a whole snapshot
/// and publication. An unchanged input would forward its delta directly.
#[test]
fn a_dictionary_converts_rows_outside_the_index() {
    let (text, said) = module(
        "module m
struct Book { levels: list<i64, 2> }
fn filtered(books: dict<i64, Book>) -> dict<i64, Book> {
    when {
        var snapshot: dict<i64, Book> = books
        remove(snapshot, 0)
        return snapshot
    }
}
",
    );
    assert!(said.is_empty(), "{said:?}");
    holds(
        &text,
        &[
            "let mut snapshot: ::hgl_engine::collections::Entries<i64, ",
            "::hgl_engine::collections::dict(::hgl_engine::composite::ordinary::<::std::vec::Vec<(i64, ",
            "let temp3 = &mut snapshot; temp3.remove_entry(&temp4)",
            "::hgl_engine::composite::engine::<::std::vec::Vec<(i64, ",
            "(snapshot.clone()).into_vec()",
            "temp0.replace_wholes(temp2, ",
        ],
    );
}

/// TYPE-10, TYPE-16c, TYPE-16e, TIME-7, END-8, END-11: a node reads a list that grows, its
/// positions and its change, and publishes each of them.
#[test]
fn a_node_has_a_list_that_grows() {
    let (text, said) = module(
        "module m
fn same(xs: list<i64>) -> list<i64> { when { return xs } }
fn total(xs: list<f64>) -> f64 {
    when {
        var sum = 0.0
        for x in xs { sum += x }
        return sum
    }
}
fn long(xs: list<i64>) -> i64 { when { return len(xs) } }
fn at(xs: list<i64>, i: i64) -> i64 { when valid(xs[i]) { return xs[i] } }
fn resized(xs: list<i64>) -> i64? {
    when modified(xs) { return delta_value(xs).size_modified }
}
fn placed(i: i64, x: i64) -> list<i64> {
    inject out
    when {
        if x < 0 { invalidate(out[i]) } else { out[i] = x }
    }
}
fn cut(n: i64) -> list<i64> {
    when {
        if n < 0 { return delta<list<i64>>(size_modified: n) }
        return [n]
    }
}
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "xs: Wire<::hgl_engine::Dict<i64, i64>>",
            "if let Some(temp2) = xs.position_delta() {",
            "temp0.apply_positions(temp2, ",
            "xs.value().and_then(|temp3| temp3.listed(Some(f64::NAN)))",
            "xs.value().and_then(|temp3| temp3.listed_length(false))",
            "xs.at_position(temp4).valid()",
            "xs.at_position(temp4).value().cloned()",
            ").size_modified",
            "temp0.invalidate_position(temp4)",
            "temp0.put_position(temp2, temp3, ",
            "size_modified: temp5 }",
            "temp0.replace_positions(temp2, ",
        ],
    );
}

/// FN-6, FN-12, CTRL-13, FN-3: a list that grows in a lifted call, from a branch, and
/// written out as a connection.
#[test]
fn a_graph_has_a_list_that_grows() {
    let (text, said) = module(
        "module m
const fn first(xs: list<i64>) -> i64 => xs[0]
const fn one(x: i64) -> list<i64> => [x]
fn head(xs: list<i64>) -> i64 => first(xs)
fn lifted(x: i64) -> list<i64> => one(x)
fn long(xs: list<i64>) -> i64 => len(xs)
fn rows(on: bool, xs: list<i64>) -> list<i64> => if on { xs }
fn fixed() -> i64 => head([1, 2])
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "let Some(p0) = p0.value()",
            "let p0 = p0.listed(None).ok_or_else(|| Fault::new(\"value.unset_read\", Self::DESC.at))?;",
            "out.replace_positions(",
            "p0.listed_length(false).ok_or_else(",
            "wiring.if_then(",
            "wiring.replay_list::<i64>(vec![(0, ::hgl_engine::collections::ListEdit::Whole(vec![1, 2]))])",
        ],
    );
}

/// TYPE-9, TYPE-14, TIME-7, TIME-9, ERR-12: a nullable set, dictionary or list has the
/// connection of its V, and a node tests it, reads it whole or a child of it, and gives one.
#[test]
fn a_node_has_a_nullable_collection() {
    let (text, said) = module(
        "module m
fn same(row: set<i64>?) -> set<i64>? { when { return row } }
fn present(row: list<i64>?) -> bool { when { return row != null } }
fn size(row: set<i64>?) -> i64 {
    when {
        if row == null { return 0 } else { return len(row) }
    }
}
fn entry(row: dict<str, i64>?) -> i64 { when all_valid(row) { return row[\"a\"] } }
fn made(step: i64) -> list<i64>? {
    when {
        if step == 0 { return null }
        if step == 1 { return [1, 2] }
        return delta<list<i64>>(updated: {0: step})
    }
}
fn widened(row: set<i64>) -> i64 => size(row)
fn nothing() -> i64 => size(null)
fn either(on: bool, row: set<i64>?) -> set<i64>? => if on { row }
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "row: Wire<::hgl_engine::Set<i64>>",
            "if let Some(temp2) = row.delta() {",
            "if row.null() == Some(true) { temp0.publish_null(",
            "temp0.publish_present(|temp0| temp0.apply(temp2, ",
            "(!(row.null()).ok_or_else(",
            "(row.null() != Some(true)).then_some(())",
            "row.all_valid()",
            "temp0.publish_present(|temp0| temp0.replace_positions(temp2, ",
            "temp0.publish_present(|temp0| temp0.apply_positions(temp2, ",
            "wiring.replay_nullable::<::hgl_engine::Set<i64>, \
             ::hgl_engine::collections::SetEdit<i64>>(vec![(0, \
             ::hgl_engine::collections::NullEdit::Null)])",
            "wiring.if_then(",
        ],
    );
}

/// END-6, TYPE-9: when a position was last published, of a list that grows, of its nullable
/// and of the node's own result.
#[test]
fn a_position_has_a_time_of_its_own() {
    let (text, said) = module(
        "module m
fn plain(xs: list<i64>, i: i64) -> datetime? { when valid(i) { return last_modified(xs[i]) } }
fn held(row: list<i64>?) -> datetime? { when { return last_modified(row[0]) } }
fn own(x: i64) -> list<i64> {
    inject out
    when {
        out[0] = x
        if last_modified(out[0]) == null { out[1] = x }
    }
}
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "xs.at_position(temp4).last_modified()",
            "row.at_position(temp4).last_modified()",
            "temp0.position_modified(temp4)",
        ],
    );
}
