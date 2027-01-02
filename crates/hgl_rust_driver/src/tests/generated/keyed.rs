//! Sets and dictionaries in nodes and graphs: of scalars, and of structs, tuples and
//! fixed lists.

use super::*;

/// Runs `source` and holds its cells to the assertions in it.
fn passes(source: &str) {
    let directory = scratch();
    record(directory.path(), &[("m.hgl", source)]);
}

/// TIME-1. The SDK fixture and the generated Rust program both fail a whole
/// read of a partial quote and answer the same questions for a complete one.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn an_incomplete_entry_fails_a_whole_dictionary_read() {
    matches_its_record("whole_reads/hgraph.txt");
}

/// TIME-7, TIME-1b.6, ERR-14: the dictionary of Core's case
/// `a_whole_dictionary_distinguishes_unset_and_partial_entries`. A node that returns it as it
/// is passes on each change, and nothing where an entry was given no part. One that returns
/// a copy reads it whole, which fails where an entry is there in part. `passing_cases.toml`
/// lists the mismatch of that case, which ends at its first assertion (hgl_core#726).
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_dictionary_is_passed_on_by_its_change() {
    passes(
        "module m
fn publish_book(step: i64) -> dict<str, tuple<i64, i64>> {
    when {
        if step == 0 { return {\"ready\": (7, 8)} }
        let unset: delta<tuple<i64, i64>> = (null, null)
        if step == 1 { return delta<dict<str, tuple<i64, i64>>>(updated: {\"unset\": unset}) }
        let partial: delta<tuple<i64, i64>> = (3, null)
        return delta<dict<str, tuple<i64, i64>>>(updated: {\"partial\": partial})
    }
}
fn relay_book(probe: i64, book: dict<str, tuple<i64, i64>>) -> dict<str, tuple<i64, i64>> {
    when modified(probe) && valid(book) { return book }
}
fn copy_book(probe: i64, book: dict<str, tuple<i64, i64>>) -> dict<str, tuple<i64, i64>> {
    when modified(probe) && valid(book) {
        let whole: dict<str, tuple<i64, i64>> = book
        return whole
    }
}
fn relayed(step: i64) -> dict<str, tuple<i64, i64>> => relay_book(step, publish_book(step))
fn copied(step: i64) -> dict<str, tuple<i64, i64>> => copy_book(step, publish_book(step))
test changes {
    assert eval relayed([0, 1, 2]) == [
        {\"ready\": (7, 8)},
        _,
        delta<dict<str, tuple<i64, i64>>>(updated: {\"partial\": (3, null)})
    ]
}
test wholes {
    assert eval copied([0, 1]) == [{\"ready\": (7, 8)}, {\"ready\": (7, 8)}]
    assert raises(\"value.unset_read\") { eval copied([0, 1, 2]) }
}
",
    );
}

/// END-5, TIME-7. Passing on a loss cancels a temporary field. Starting
/// with both fields instead makes the same loss a publication.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_forwarded_loss_of_a_temporary_field_is_silent() {
    passes(
        "module m
struct Pair {
    a: i64
    b: i64
}
fn store(step: i64, p: Pair) -> dict<i64, Pair> {
    inject out
    when {
        if step == 1 { out[0].a = 7 }
        else {
            out[0].b = 9
            out[0] = p
        }
    }
}
fn tick(book: dict<i64, Pair>) -> i64 {
    when modified(book) { return 1 }
}
fn watch(step: i64, a: i64, d: dict<i64, i64>) -> i64 =>
    tick(store(step, Pair(a: a, b: d[0])))
test cancelled {
    assert eval watch([1, 2], [7, _], [{0: 8}, delta<dict<i64, i64>>(removed: {0,})]) == [1, _]
}
test held_before {
    assert eval watch([0, 2], [7, _], [{0: 8}, delta<dict<i64, i64>>(removed: {0,})]) == [1, 1]
}
",
    );
}

/// TYPE-16c, TYPE-16i: the change of an entry names the field that it lost, and a part of
/// a change that a node makes is as it was written.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn the_change_of_an_entry_names_what_it_lost() {
    passes(
        "module m
struct Pair {
    a: i64
    b: i64
}
fn store(p: Pair) -> dict<i64, Pair> {
    inject out
    when { out[0] = p }
}
fn lost(book: dict<i64, Pair>) -> i64 {
    when modified(book) {
        var count = 0
        for id, change in delta_value(book).updated {
            if has(change.removed, \"b\") { count += len(change.removed) }
        }
        return count
    }
}
fn watch(a: i64, d: dict<i64, i64>) -> i64 => lost(store(Pair(a: a, b: d[0])))
const fn bid(x: i64) -> delta<Pair> => delta<Pair>(a: x)
test a_lost_field {
    assert eval watch([7, _], [{0: 8}, delta<dict<i64, i64>>(removed: {0,})]) == [0, 1]
}
test a_change_as_a_value {
    assert bid(3).a == 3
    assert bid(3).b == null
    assert bid(3) == bid(3) && bid(3) != bid(4)
}
test a_property_read_at_once {
    assert delta<Pair>(a: 3).a == 3
    assert len(delta<dict<i64, Pair>>(removed: {0,}).removed) == 1
}
",
    );
}

/// The laws of an evaluation (S1 to S7) on generated code: a write after a removal
/// (END-5) and after an `invalidate` of another key, of the same one and of the
/// whole (END-4, END-11), a failure between two writes (ERR-5), and the time of an
/// entry of `out` that is removed and written again, which stays the one from before
/// (END-6, TIME-9). The hgraph target writes no `invalidate` of an entry, so its record
/// is left out.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn an_evaluation_keeps_its_laws_in_generated_code() {
    passes(
        "module m
fn restored(id: str, x: i64) -> dict<str, i64> {
    inject out
    when {
        out = delta<dict<str, i64>>(removed: {id,})
        if x > 0 { out[id] = x }
    }
}
fn barred(id: str, other: str) -> dict<str, i64> {
    inject out
    when {
        out[other] = 1
        invalidate(out[id])
        out[other] = 2
    }
}
fn cut(x: i64) -> dict<str, i64> {
    inject out
    when {
        out[\"a\"] = 1
        out[\"b\"] = 6 // x
    }
}
fn emptied(x: i64) -> dict<i64, i64> {
    inject out
    when { if x < 0 { invalidate(out) } else { out[x] = x } }
}
fn alive(book: dict<i64, i64>) -> bool { when valid([]) { return valid(book) } }
fn watched(x: i64) -> bool => alive(emptied(x))
fn dated(id: str, x: i64) -> dict<str, i64> {
    inject out
    when {
        out = delta<dict<str, i64>>(removed: {id,})
        out[id] = x
        if last_modified(out[id]) != null { out[id] = x + 10 }
    }
}
test a_restored_entry_keeps_its_time_from_before {
    assert eval dated([\"a\", \"a\", \"b\"], [1, 2, 3]) == [
        {\"a\": 1},
        delta<dict<str, i64>>(updated: {\"a\": 12}),
        delta<dict<str, i64>>(updated: {\"b\": 3}),
    ]
}
test removed_and_added_again {
    assert eval restored([\"a\", \"a\", \"a\"], [1, 2, 0]) == [
        {\"a\": 1},
        delta<dict<str, i64>>(updated: {\"a\": 2}),
        delta<dict<str, i64>>(removed: {\"a\",}),
    ]
}
test written_beside_an_invalidated_entry {
    assert eval barred([\"x\", \"a\"], [\"a\", \"b\"]) == [
        {\"a\": 2},
        delta<dict<str, i64>>(updated: {\"b\": 2}, removed: {\"a\",}),
    ]
    assert raises(\"value.write_after_invalidate\") { eval barred([\"a\"], [\"a\"]) }
}
test a_failure_between_two_writes {
    assert raises(\"numeric.division_by_zero\") { eval cut([0]) }
}
test the_whole_loses_its_value {
    assert eval watched([1, -1, -1, 2]) == [true, false, _, true]
}
",
    );
}

/// TIME-7, COLL-2, COLL-7, TIME-10, UNIT-7, ERR-17: an input that is passed on gives
/// the change it received, a set in a local is a list of its own, a text is followed
/// by its key, and a graph that gives a dictionary compiles where a default can end
/// it early.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn collections_compile_in_the_other_places() {
    passes(
        "module m
const fn step() -> i64 => 1 + 1
const fn offset(x: i64, by: i64 = step()) -> i64 => x + by
fn relayed(book: dict<i64, i64>, tick: bool) -> dict<i64, i64> {
    when valid(book) { return book }
}
fn knows(book: dict<str, i64>, id: str) -> bool { when { return has(book, id) } }
fn absent(book: dict<str, i64>, id: str) -> bool {
    when { return last_modified(book[id]) == null }
}
fn sum_of(a: i64, b: i64) -> i64 {
    when {
        let held: set<i64> = {a, b}
        var sum = len(held)
        for x in held { sum += x }
        return sum
    }
}
fn outcomes(x: i64) -> i64 {
    when {
        let seen: set<CmpResult> = {CmpResult.less, CmpResult.greater}
        let named: dict<CmpResult, i64> = {CmpResult.less: x}
        return len(seen) + len(named)
    }
}
fn kept(id: i64, x: i64) -> dict<i64, i64> {
    when { return {id: x} }
}
fn early(id: i64, x: i64) -> dict<i64, i64> => kept(id, offset(x))
fn name_of(names: dict<i64, str>, id: i64) -> str => names[id]
test passes_on {
    assert eval relayed([{1: 1}, delta<dict<i64, i64>>(updated: {2: 2}), _], [_, _, true]) == [
        {1: 1},
        delta<dict<i64, i64>>(updated: {2: 2}),
        _,
    ]
}
test reads {
    assert eval knows([{\"a\": 1}], [\"a\", \"b\"]) == [true, false]
    assert eval absent([{\"a\": 1}], [\"a\", \"b\"]) == [false, true]
    assert eval sum_of([1, 1], [2, 1]) == [5, 2]
    assert eval outcomes([1]) == [3]
}
test composes {
    assert eval early([1, 2], [1, 2]) == [{1: 3}, {2: 4}]
    assert eval name_of([{1: \"x\", 2: \"y\"}], [1, 2, 3]) == [\"x\", \"y\", _]
}
",
    );
}

/// TIME-7, TIME-10, TYPE-5, TYPE-16, END-4, END-11, COLL-1, COLL-2: an entry of parts in
/// the places that the golden program leaves out. A struct in a struct, a change that a
/// node makes, an input and a part of one passed on, an entry that a graph gives to
/// another node, one that moves with its key, an `invalidate`, and a text. TIME-1: `len` and
/// `has` read the dictionary whole, so they fail where an entry has a part with no value.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn entries_of_parts_compile_in_the_other_places() {
    passes(
        "module m
struct Quote {
    bid: i64
    ask: i64
}
struct Line {
    name: str
    main: Quote
}
fn lined(id: str, x: i64) -> dict<str, Line> {
    inject out
    when {
        if x == 1 { out[id] = Line(main: Quote(bid: x, ask: 9), name: id) }
        if x == 2 { out[id].main.bid = x }
        if x == 3 { return delta<dict<str, Line>>(updated: {id: delta<Line>(main: delta<Quote>(ask: x))}) }
        if x == 4 { out[id].main = Quote(bid: x, ask: x) }
        if x == 5 { return {id: Line(name: \"new\", main: Quote(bid: x, ask: x))} }
    }
}
fn relayed(book: dict<str, Quote>, tick: bool) -> dict<str, Quote> {
    when valid(book) { return book }
}
fn latest(id: str, quote: Quote) -> dict<str, Quote> {
    inject out
    when valid(id) && all_valid(quote) { out[id] = quote }
}
fn mains(book: dict<str, Line>, id: str) -> dict<str, Quote> {
    inject out
    when valid(book[id].main) { out[id] = book[id].main }
}
fn main_of(id: str, x: i64) -> dict<str, Quote> => mains(lined(id, x), id)
fn width(q: Quote) -> i64 { when all_valid(q) { return q.ask - q.bid } }
fn width_of(book: dict<i64, Quote>, id: i64) -> i64 => width(book[id])
fn pair_of(book: dict<i64, tuple<i64, bool>>) -> bool {
    let pair = book[1]
    return pair[1]
}
fn counted(n: i64, x: i64) -> dict<i64, tuple<i64, bool>> {
    when {
        if x == 1 { return {n: (x, true)} }
        return delta<dict<i64, tuple<i64, bool>>>(updated: {n: (x, null)})
    }
}
fn dropped(id: str, x: i64) -> dict<str, Quote> {
    inject out
    when {
        if x == 0 { invalidate(out[id]) } else { out[id].bid = x }
        if x < 0 { out[id].ask = x }
    }
}
fn barred(id: str) -> dict<str, Quote> {
    inject out
    when {
        invalidate(out[id])
        out[id].bid = 1
    }
}
fn snapped(book: dict<str, Quote>, id: str) -> i64 {
    when {
        let snapshot: dict<str, Quote> = book
        var sum = 0
        for k, q in snapshot { sum += q.bid }
        for k, q in ({id: Quote(bid: 10, ask: 20)}) { sum += q.ask }
        return if has(snapshot, id) { sum + len(snapshot) } else { -sum }
    }
}
fn restored(book: dict<str, Quote>, x: i64) -> dict<str, Quote> {
    inject out
    when {
        out = book
        let before: dict<str, Quote> = out
        out[\"x\"] = Quote(bid: x, ask: x)
        if x < 0 { out = before }
    }
}
fn copied(rows: dict<str, list<i64, 2>>) -> dict<str, list<i64, 2>> {
    inject out
    when { for k, row in rows { out[k] = row } }
}
fn last(x: i64) -> list<i64, 2> {
    when {
        let xs: list<i64, 2> = [x, x + 1]
        return xs
    }
}
fn last_of(x: i64) -> i64 {
    let xs = last(x)
    return xs[1]
}
fn told(book: dict<str, Quote>, id: str) -> str {
    when {
        let one: bool = valid(book[id])
        return format(\"{} {}\", one, all_valid(book[id]))
    }
}
fn sized(book: dict<str, Quote>, id: str) -> str {
    when { return format(\"{} {}\", len(book), has(book, id)) }
}
test changes_of_parts {
    assert eval lined([\"a\", \"a\", \"a\", \"a\", \"b\"], [1, 2, 3, 4, 5]) == [
        {\"a\": Line(name: \"a\", main: Quote(bid: 1, ask: 9))},
        delta<dict<str, Line>>(updated: {\"a\": delta<Line>(main: delta<Quote>(bid: 2))}),
        delta<dict<str, Line>>(updated: {\"a\": delta<Line>(main: delta<Quote>(ask: 3))}),
        delta<dict<str, Line>>(updated: {\"a\": delta<Line>(main: delta<Quote>(bid: 4, ask: 4))}),
        {\"b\": Line(name: \"new\", main: Quote(bid: 5, ask: 5))},
    ]
}
test passed_on {
    assert eval relayed([{\"a\": Quote(bid: 1, ask: 2)}, delta<dict<str, Quote>>(updated: {\"a\": delta<Quote>(ask: 3)}), _], [_, _, true]) == [
        {\"a\": Quote(bid: 1, ask: 2)},
        delta<dict<str, Quote>>(updated: {\"a\": delta<Quote>(ask: 3)}),
        _,
    ]
    assert eval latest([\"a\", _, \"a\"], [Quote(bid: 1, ask: 2), delta<Quote>(ask: 3), _]) == [
        {\"a\": Quote(bid: 1, ask: 2)},
        delta<dict<str, Quote>>(updated: {\"a\": delta<Quote>(ask: 3)}),
        _,
    ]
    assert eval main_of([\"a\", \"a\"], [1, 2]) == [
        {\"a\": Quote(bid: 1, ask: 9)},
        delta<dict<str, Quote>>(updated: {\"a\": delta<Quote>(bid: 2)}),
    ]
}
test in_a_graph {
    assert eval width_of([
        {1: Quote(bid: 1, ask: 3), 2: Quote(bid: 1, ask: 9)},
        delta<dict<i64, Quote>>(updated: {2: delta<Quote>(bid: 2)}),
        _,
        delta<dict<i64, Quote>>(removed: {1,}),
    ], [1, _, 2, 2]) == [2, _, 7, _]
    assert eval pair_of([{1: (1, true)}, delta<dict<i64, tuple<i64, bool>>>(updated: {2: (1, false)}), {1: (2, false)}]) == [true, _, false]
}
test a_position_of_a_tuple {
    assert eval counted([7, 7, 8], [1, 2, 3]) == [
        {7: (1, true)},
        delta<dict<i64, tuple<i64, bool>>>(updated: {7: (2, null)}),
        delta<dict<i64, tuple<i64, bool>>>(updated: {8: (3, null)}),
    ]
}
test a_value_taken_away {
    assert eval dropped([\"a\", \"b\", \"b\"], [1, -1, 0]) == [
        delta<dict<str, Quote>>(updated: {\"a\": delta<Quote>(bid: 1)}),
        delta<dict<str, Quote>>(updated: {\"b\": delta<Quote>(bid: -1, ask: -1)}),
        delta<dict<str, Quote>>(removed: {\"b\",}),
    ]
    assert raises(\"value.write_after_invalidate\") { eval barred([\"a\"]) }
}
test whole_values {
    assert eval snapped([{\"a\": Quote(bid: 1, ask: 2), \"b\": Quote(bid: 3, ask: 4)}], [\"a\", \"c\"]) == [26, -24]
    assert raises(\"value.unset_read\") {
        eval snapped([delta<dict<str, Quote>>(updated: {\"a\": delta<Quote>(bid: 1)})], [\"a\"])
    }
    assert eval restored([{\"a\": Quote(bid: 1, ask: 2)}], [5]) == [
        {\"a\": Quote(bid: 1, ask: 2), \"x\": Quote(bid: 5, ask: 5)},
    ]
    assert eval restored([{\"a\": Quote(bid: 1, ask: 2)}], [-5]) == [{\"a\": Quote(bid: 1, ask: 2)}]
    assert eval copied([{\"a\": [1, 2]}]) == [{\"a\": [1, 2]}]
    assert eval last_of([1, 2]) == [2, 3]
}
test asked {
    assert eval told([delta<dict<str, Quote>>(updated: {\"a\": delta<Quote>(bid: 1)}), {\"a\": Quote(bid: 1, ask: 1)}], [\"a\", _, \"b\"]) == [
        \"true false\", \"true true\", \"false false\",
    ]
    assert eval sized([{\"a\": Quote(bid: 1, ask: 1)}], [\"a\", \"b\"]) == [\"1 true\", \"1 false\"]
    assert raises(\"value.unset_read\") {
        eval sized([delta<dict<str, Quote>>(updated: {\"a\": delta<Quote>(bid: 1)})], [\"a\"])
    }
}
",
    );
}

/// TIME-1, TIME-7, END-5, END-6, END-8, END-11, IDX-7, TYPE-16f, SOURCE-1, ERR-8: what a node writes
/// at a position of a list that grows, a position with no value, a source of one, one that a
/// graph writes out, and one in a `capture`.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_list_that_grows_has_positions() {
    passes(
        "module m
fn placed(i: i64, x: i64) -> list<i64> {
    inject out
    when {
        if x < 0 { invalidate(out[i]) } else { out[i] = x }
    }
}
fn totals(x: f64) -> list<f64> {
    inject out
    when {
        if !valid(out) { return [x] }
        out[-1] = x
        out[len(out)] = out[-1] * 2.0
    }
}
fn twice_at_first(x: f64) -> list<f64> {
    inject out
    when {
        out[0] = x
        if last_modified(out[0]) == null { out[1] = x }
    }
}
fn same(xs: list<f64>) -> list<f64> { when { return xs } }
fn gaps(xs: list<f64>) -> i64 { when { return len(xs) } }
fn length(xs: list<i64>) -> i64 { when { return len(xs) } }
fn all_there(xs: list<i64>) -> bool { when valid(xs) { return all_valid(xs) } }
const fn sum(xs: list<i64>) -> i64 {
    var total = 0
    for x in xs { total += x }
    return total
}
fn summed(xs: list<i64>) -> i64 => sum(xs)
fn made() -> i64 => length([1, 2, 3])
fn counting(const n: i64) -> list<i64> {
    yield 1us: [n]
    yield 1us: delta<list<i64>>(updated: {1: n + 1})
}
fn counted() -> list<i64> => counting(4)
fn halves(xs: list<i64>, by: i64) -> list<i64> { when valid(xs[0]) && valid(by) { return [for_each(xs[0], by)] } }
const fn for_each(x: i64, by: i64) -> i64 => x // by
fn held_back(xs: list<i64>, by: i64) -> list<i64> => capture(halves, xs, by).value
test positions {
    assert eval placed([0, 2, 0, 0], [5, 7, 6, -1]) == [
        [5],
        delta<list<i64>>(updated: {2: 7}, size_modified: 3),
        delta<list<i64>>(updated: {0: 6}),
        delta<list<i64>>(removed: {0,}),
    ]
    assert raises(\"value.index_out_of_range\") { eval placed([-1], [5]) }
    assert eval totals([1.0, 2.0]) == [[1.0], [2.0, 4.0]]
    assert eval twice_at_first([1.0, 2.0]) == [[1.0, 1.0], delta<list<f64>>(updated: {0: 2.0})]
}
test a_gap {
    assert eval gaps([[1.0], delta<list<f64>>(updated: {2: 3.0})]) == [1, 3]
    assert eval same([[1.0], delta<list<f64>>(updated: {2: 3.0})]) == [
        [1.0],
        delta<list<f64>>(updated: {2: 3.0}, size_modified: 3),
    ]
    assert eval all_there([[1], delta<list<i64>>(updated: {2: 3}), delta<list<i64>>(updated: {1: 2})])
        == [true, false, true]
    assert raises(\"value.unset_read\") {
        eval length([[1], delta<list<i64>>(updated: {2: 3})])
    }
    assert raises(\"value.unset_read\") {
        eval summed([[1], delta<list<i64>>(updated: {2: 3})])
    }
}
test sources {
    assert eval made() == [3]
    assert eval counted() == [_, [4], delta<list<i64>>(updated: {1: 5}, size_modified: 2)]
}
test captured {
    assert eval held_back([[8]], [2, 4]) == [[4], [2]]
}
",
    );
}

/// EXPR-3, COLL-1 to COLL-4. State growth and cache edits across evaluations.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn ordinary_collections_keep_their_index() {
    let directory = scratch();
    let source =
        hgl_test_paths::fixture!("crates/hgl_cli/tests/hgraph/fixtures/collections/w1.hgl");
    record(directory.path(), &[("w1.hgl", source)]);
}
