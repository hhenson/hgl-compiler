//! TIME-10, END-4, END-10 (#2342, hgl_core#690) on the native hgraph target.
//! An ordinary reader of a saved reference loses the value in the cycle that
//! removes the entry or the position, and is woken once. The reference is
//! not written, so a `ref` follower stays quiet.

use super::{hgl_in, scratch, sdk_named, text, write};

const SOURCE: &str = r#"module demo.saved_entries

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
test within_a_map {
    assert eval in_a_map(poke: [1], books: [[1: ["a": 1.0, "b": 2.0]], [1: ["b": 2.0]]]) == [[1: true], [1: false]]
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
        stdout.contains("executable cases: 8 passed, 0 failed, 0 not run"),
        "{stdout}"
    );
}
