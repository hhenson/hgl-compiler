//! TIME-10, END-4, END-10, SET-1, MAP-1 (#2342, #3091, #3196, hgl_core#690) on the
//! native hgraph target. An ordinary reader of a saved reference loses the
//! value in the cycle that removes the entry or the position, and is woken
//! once. The reference is not written, so a `ref` follower stays quiet.

use super::{hgl_in, scratch, sdk_named, text, write};

const SOURCE: &str = r#"module demo.saved_entries

struct Quote {
    bid: f64
    sizes: list<f64>
}

fn hold(poke: i64, ref price: f64) -> ref f64 {
    when modified(poke) { return price }
}
fn is_live(price: f64) -> bool {
    when valid([]) { return valid(price) }
}
fn value(qty: f64, price: f64) -> f64 {
    when { return qty * price }
}
fn stamped(pulse: i64, price: f64) -> bool {
    when modified(pulse) && valid(pulse) { return last_modified(price) != null }
}
fn notices(ref price: f64) -> i64 {
    state n: i64 = 0
    when modified(price) {
        n += 1
        return n
    }
}
fn twice(x: f64) -> f64 {
    when { return x * 2.0 }
}

fn entry(poke: i64, book: dict<str, f64>) -> bool => is_live(hold(poke, book["a"]))
fn worth(poke: i64, book: dict<str, f64>, qty: f64) -> f64 => value(qty, hold(poke, book["a"]))
fn time_held(pulse: i64, poke: i64, book: dict<str, f64>) -> bool => stamped(pulse, hold(poke, book["a"]))
fn notice(poke: i64, book: dict<str, f64>) -> i64 => notices(hold(poke, book["a"]))
fn nested(poke: i64, books: dict<str, dict<str, f64>>) -> bool => is_live(hold(poke, books["x"]["a"]))
fn position(poke: i64, prices: list<f64>) -> bool => is_live(hold(poke, prices[1]))
fn mapped_entry(poke: i64, book: dict<str, f64>) -> bool => is_live(hold(poke, map(twice, book)["a"]))
fn mapped_position(poke: i64, prices: list<f64>) -> bool => is_live(hold(poke, map(twice, prices)[1]))
fn itself(book: dict<str, f64>) -> dict<str, f64> {
    when { return book }
}
fn mapped_nested(poke: i64, books: dict<i64, dict<str, f64>>) -> bool => is_live(hold(poke, map(itself, books)[1]["a"]))
fn child(poke: i64, book: dict<str, f64>) -> bool => is_live(hold(poke, book["a"]))
fn quotes(xs: list<f64>) -> Quote {
    when { return Quote(bid: 1.0, sizes: xs) }
}
fn same(xs: list<f64>) -> list<f64> {
    when { return xs }
}
fn row(x: f64) -> dict<str, f64> {
    when {
        if x > 5.0 { return ["a": x, "b": x] }
        return ["b": x]
    }
}
fn holds(poke: i64, ref book: dict<str, f64>) -> ref dict<str, f64> {
    when modified(poke) { return book }
}
fn book_live(book: dict<str, f64>) -> bool {
    when valid([]) { return valid(book) }
}
fn hold_list(poke: i64, ref xs: list<f64>) -> ref list<f64> {
    when modified(poke) { return xs }
}
fn list_live(xs: list<f64>) -> bool {
    when valid([]) { return valid(xs) }
}
fn hold_zero(poke: i64, ref xs: list<i64, 0>) -> ref list<i64, 0> {
    when modified(poke) { return xs }
}
fn zero_live(xs: list<i64, 0>) -> bool {
    when valid([]) { return valid(xs) }
}
fn hold_set(poke: i64, ref ks: set<str>) -> ref set<str> {
    when modified(poke) { return ks }
}
fn keys_live(ks: set<str>) -> bool {
    when valid([]) { return valid(ks) }
}
fn echo(books: dict<str, dict<str, f64>>) -> dict<str, dict<str, f64>> {
    when { return books }
}
fn in_struct(poke: i64, xs: list<f64>) -> bool => is_live(hold(poke, quotes(xs).sizes[1]))
fn in_rows(poke: i64, xs: list<list<f64>>) -> bool => is_live(hold(poke, map(same, xs)[0][1]))
fn in_row_dict(poke: i64, xs: list<f64>) -> bool => is_live(hold(poke, map(row, xs)[0]["a"]))
fn row_dict_gone(poke: i64, xs: list<f64>) -> bool => is_live(hold(poke, map(row, xs)[1]["a"]))
fn in_mapped_list(poke: i64, xs: dict<i64, list<f64>>) -> bool => is_live(hold(poke, map(same, xs)[1][1]))
fn deep(poke: i64, xs: dict<str, dict<str, dict<str, f64>>>) -> bool => is_live(hold(poke, xs["x"]["y"]["z"]))
fn saved_book(poke: i64, books: dict<str, dict<str, f64>>) -> bool => book_live(holds(poke, books["x"]))
fn saved_row_book(poke: i64, books: list<dict<str, f64>>) -> bool => book_live(holds(poke, books[0]))
fn saved_row_list(poke: i64, rows: list<list<f64>>) -> bool => list_live(hold_list(poke, rows[0]))
fn saved_row_zero(poke: i64, rows: list<list<i64, 0>>) -> bool => zero_live(hold_zero(poke, rows[0]))
fn saved_row_set(poke: i64, sets: list<set<str>>) -> bool => keys_live(hold_set(poke, sets[0]))
fn saved_row_keys(poke: i64, books: list<dict<str, f64>>) -> bool => keys_live(keys(holds(poke, books[0])))
fn saved_row_mapped(poke: i64, books: list<dict<str, f64>>) -> dict<str, f64> => map(twice, holds(poke, books[0]))
fn saved_row_mapped_keys(poke: i64, books: list<dict<str, f64>>) -> set<str> => keys(map(twice, holds(poke, books[0])))
fn saved_nested_row_keys(poke: i64, books: list<dict<str, dict<str, f64>>>) -> bool => keys_live(keys(holds(poke, books[0]["x"])))
fn mapped_whole(xs: list<f64>) -> list<f64> => map(twice, xs)
fn kept(x: f64) -> f64 {
    when x > 5.0 { return x }
}
fn clip(x: f64) -> f64 {
    inject out
    when {
        if x < 0.0 { invalidate(out) } else { out = x }
    }
}
fn row_of(book: dict<str, f64>) -> dict<str, f64> => map(kept, book)
fn row_keys(books: list<dict<str, f64>>) -> set<str> => keys(map(row_of, books)[0])
fn saved_silent_row_keys(poke: i64, books: list<dict<str, f64>>) -> bool => keys_live(keys(holds(poke, map(row_of, books)[0])))
fn saved_silent_row_mapped_keys(poke: i64, books: list<dict<str, f64>>) -> set<str> => keys(map(twice, holds(poke, map(row_of, books)[0])))
fn clipped(xs: list<f64>) -> list<f64> => map(clip, xs)
fn in_a_map(poke: i64, books: dict<i64, dict<str, f64>>) -> dict<i64, bool> => map(child, poke, books)

test an_entry {
    assert eval entry(poke: [1], book: [["a": 10.0], []]) == [true, false]
    assert eval entry(poke: [1], book: [["a": 10.0], ["b": 2.0]]) == [true, false]
    assert eval entry(poke: [1, _, _, 1], book: [["a": 1.0], [], ["a": 3.0], _]) == [true, false, _, true]
    assert eval worth(poke: [1], book: [["a": 10.0], []], qty: [1.0, 2.0]) == [10.0, _]
    assert eval time_held(pulse: [0, 1, 2], poke: [1], book: [["a": 1.0], []]) == [true, false, false]
}
test the_reference_is_quiet {
    assert eval notice(poke: [1, _, 1, 1], book: [["a": 1.0], []]) == [1, _, 2, _]
}
test a_nested_entry {
    assert eval nested(poke: [1], books: [["x": ["a": 1.0, "b": 2.0]], ["x": ["b": 2.0]]]) == [true, false]
    assert eval nested(poke: [1], books: [["x": ["a": 1.0]], []]) == [true, false]
}
test a_position {
    assert eval position(poke: [1], prices: [[10.0, 20.0], [10.0]]) == [true, false]
    assert eval position(poke: [1], prices: [[10.0, 20.0], delta<list<f64>>(size_modified: 1)]) == [true, false]
}
test a_mapped_entry { assert eval mapped_entry(poke: [1], book: [["a": 1.0], []]) == [true, false] }
test a_mapped_position { assert eval mapped_position(poke: [1], prices: [[1.0, 2.0], [1.0]]) == [true, false] }
test a_mapped_nested_entry {
    assert eval mapped_nested(poke: [1], books: [[1: ["a": 1.0, "b": 2.0]], [1: ["b": 2.0]]]) == [true, false]
}
test a_position_within {
    assert eval in_struct(poke: [1], xs: [[1.0, 2.0], [1.0]]) == [true, false]
    assert eval in_rows(poke: [1], xs: [[[1.0, 2.0]], [[1.0]]]) == [true, false]
    assert eval in_mapped_list(poke: [1], xs: [[1: [1.0, 2.0]], [1: [1.0]]]) == [true, false]
}
test an_entry_of_a_position {
    assert eval in_row_dict(poke: [1], xs: [[9.0], [1.0]]) == [true, false]
    assert eval row_dict_gone(poke: [1], xs: [[9.0, 9.0], [9.0]]) == [true, false]
}
test an_entry_at_depth {
    assert eval deep(poke: [1], xs: [["x": ["y": ["z": 1.0]]], []]) == [true, false]
    assert eval deep(poke: [1], xs: [["x": ["y": ["z": 1.0]]], ["x": []]]) == [true, false]
}
test an_entry_that_is_a_dictionary {
    assert eval saved_book(poke: [1], books: [["x": ["a": 1.0]], []]) == [true, false]
    assert eval saved_book(poke: [1], books: [["x": []], []]) == [true, false]
}
test the_change_is_the_same {
    assert eval echo(books: [["x": ["a": 1.0, "b": 2.0], "y": []], ["x": ["b": 2.0]], []]) == [["x": ["a": 1.0, "b": 2.0], "y": []], ["x": ["b": 2.0]], []]
    assert eval mapped_whole(xs: [[1.0, 2.0], [1.0], [], [3.0]]) == [[2.0, 4.0], [2.0], [], [6.0]]
}
test positions_without_a_value {
    assert eval row_keys(books: [[["a": 1.0]], [["a": 1.0, "b": 2.0]], [["b": 9.0]]]) == [{"a",}, {"a", "b"}, {"b",}]
    assert eval clipped(xs: [[10.0], [-1.0, -2.0], [-1.0, 5.0], [3.0, 5.0]]) == [[10.0], _, delta<list<f64>>(updated: [1: 5.0]), [3.0, 5.0]]
    assert eval clipped(xs: [[-1.0, 2.0, 3.0], [-1.0, -2.0], [4.0, -2.0]]) == [delta<list<f64>>(updated: [1: 2.0, 2: 3.0], size_modified: 3), _, delta<list<f64>>(updated: [0: 4.0])]
    assert eval clipped(xs: [[1.0, 2.0], [-1.0, -2.0], [], [1.0]]) == [[1.0, 2.0], _, [], [1.0]]
}
test within_a_map {
    assert eval in_a_map(poke: [1], books: [[1: ["a": 1.0, "b": 2.0]], [1: ["b": 2.0]]]) == [[1: true], [1: false]]
}
test a_dropped_collection_position {
    assert eval saved_row_book(poke: [1], books: [[["a": 1.0]], []]) == [true, false]
    assert eval saved_row_list(poke: [1], rows: [[[1.0]], []]) == [true, false]
    assert eval saved_row_set(poke: [1], sets: [[{"a",}], []]) == [true, false]
}
# TIME-10, END-10: the reference still points to the same slot when it loses
# a valid empty value. The ordinary reader wakes in the removal cycle.
test a_dropped_empty_position {
    assert eval saved_row_book(poke: [1], books: [[[]], []]) == [true, false]
    assert eval saved_row_list(poke: [1], rows: [[[]], []]) == [true, false]
    assert eval saved_row_set(poke: [1], sets: [[{,}], []]) == [true, false]
    assert eval saved_row_zero(poke: [1], rows: [[[]], []]) == [true, false]
    assert eval saved_row_keys(poke: [1], books: [[[]], []]) == [true, false]
}
test a_dropped_dictionary_position {
    assert eval saved_row_keys(poke: [1], books: [[["a": 1.0]], []]) == [true, false]
    assert eval saved_row_mapped(poke: [1], books: [[["a": 1.0]], []]) == [["a": 2.0], []]
    assert eval saved_row_mapped_keys(poke: [1], books: [[["a": 1.0]], []]) == [{"a",}, {,}]
    assert eval saved_nested_row_keys(poke: [1], books: [[["x": ["a": 1.0]]], []]) == [true, false]
    assert eval saved_silent_row_keys(poke: [1], books: [[["a": 1.0]], []]) == [true, false]
    assert eval saved_silent_row_mapped_keys(poke: [1], books: [[["a": 1.0]], []]) == [{"a",}, {,}]
}
"#;

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_saved_entry_is_lost_in_the_removal_cycle() {
    if !sdk_named() {
        return;
    }
    let root = scratch("saved-entries");
    let file = write(&root, "saved_entries.hgl", SOURCE);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.contains("executable cases: 17 passed, 0 failed, 0 not run"),
        "{stdout}"
    );
}
