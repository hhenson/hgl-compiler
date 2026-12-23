//! TIME-9's read of an optional child under `all_valid`, run through the C++
//! emitter and native runtime (hgl-compiler#2065): null where the child is not
//! valid, for a field, a tuple position and a fixed-list position, read where
//! it is written or through an inferred `let` (ERR-14).

use super::{hgl_in, scratch, sdk_named, text, write};

/// Each parent publishes with its optional child unset, then, where the case
/// has more cycles, with a published null and a value. The controls are what
/// stays as it was: `valid` of the child, a read at an index known when the
/// program runs, one past the end, and a dictionary entry, which an anonymous
/// function that captured it reads as its caller does (FN-14).
const SOURCE: &str = r#"module audit.optional_children

struct Tagged {
    amount: i64
    tag: i64?
}
struct Book { tags: list<i64?, 2> }

fn field(x: Tagged) -> i64? { when all_valid(x) { return x.tag } }
fn field_present(x: Tagged) -> bool { when all_valid(x) { return x.tag != null } }
fn field_valid(x: Tagged) -> bool { when all_valid(x) { return valid(x.tag) } }
fn field_or(x: Tagged) -> i64 {
    when all_valid(x) {
        if x.tag != null { return x.tag }
        return -1
    }
}

test a_field {
    assert eval field(x: [delta<Tagged>(amount: 1), delta<Tagged>(tag: delta<i64?>()), delta<Tagged>(tag: delta<i64?>(value: 3))]) == [null, null, 3]
    assert eval field_present(x: [delta<Tagged>(amount: 1), delta<Tagged>(tag: delta<i64?>()), delta<Tagged>(tag: delta<i64?>(value: 3))]) == [false, false, true]
    assert eval field_or(x: [delta<Tagged>(amount: 1), delta<Tagged>(tag: delta<i64?>(value: 3))]) == [-1, 3]
}
test valid_tells_unset_from_null {
    assert eval field_valid(x: [delta<Tagged>(amount: 1), delta<Tagged>(tag: delta<i64?>()), delta<Tagged>(tag: delta<i64?>(value: 3))]) == [false, true, true]
}

fn first_only(a: i64) -> tuple<i64, i64?> {
    when {
        let change: delta<tuple<i64, i64?>> = (a, null)
        return change
    }
}
fn position(x: tuple<i64, i64?>) -> i64? { when all_valid(x) { return x[1] } }
fn position_absent(x: tuple<i64, i64?>) -> bool { when all_valid(x) { return x[1] == null } }
fn position_valid(x: tuple<i64, i64?>) -> bool { when all_valid(x) { return valid(x[1]) } }
fn position_after(a: i64) -> i64? => position(first_only(a))
fn position_absent_after(a: i64) -> bool => position_absent(first_only(a))
fn position_valid_after(a: i64) -> bool => position_valid(first_only(a))

test a_tuple_position {
    assert eval position_after(a: [1]) == [null]
    assert eval position_absent_after(a: [1]) == [true]
    assert eval position_valid_after(a: [1]) == [false]
    assert eval position(x: [(1, null), (2, 5)]) == [null, 5]
}

fn element(x: list<i64?, 2>) -> i64? { when all_valid(x) { return x[1] } }
fn element_absent(x: list<i64?, 2>) -> bool { when all_valid(x) { return x[1] == null } }
fn gap(x: list<i64?>) -> i64? { when all_valid(x) { return x[0] } }

test a_list_position {
    assert eval element(x: [delta<list<i64?, 2>>(updated: {0: delta<i64?>(value: 1)}), delta<list<i64?, 2>>(updated: {1: delta<i64?>(value: 4)})]) == [null, 4]
    assert eval element_absent(x: [delta<list<i64?, 2>>(updated: {0: delta<i64?>(value: 1)}), delta<list<i64?, 2>>(updated: {1: delta<i64?>(value: 4)})]) == [true, false]
    assert eval gap(x: [delta<list<i64?>>(updated: {1: delta<i64?>(value: 1)})]) == [null]
}

fn below(b: Book) -> i64? { when all_valid(b.tags) { return b.tags[1] } }
fn below_valid(b: Book) -> bool { when all_valid(b.tags) { return valid(b.tags[1]) } }
fn row_field(rows: list<Tagged, 2>) -> i64? { when all_valid(rows[0]) { return rows[0].tag } }

test a_position_of_a_list_in_a_field {
    assert eval below(b: [delta<Book>(tags: delta<list<i64?, 2>>(updated: {0: delta<i64?>(value: 1)}))]) == [null]
    assert eval below_valid(b: [delta<Book>(tags: delta<list<i64?, 2>>(updated: {0: delta<i64?>(value: 1)}))]) == [false]
}
test a_field_of_a_list_position {
    assert eval row_field(rows: [delta<list<Tagged, 2>>(updated: {0: delta<Tagged>(amount: 1)})]) == [null]
}

fn bound(x: Tagged) -> i64? {
    when all_valid(x) {
        let t = x.tag
        let again = t
        return again
    }
}
fn bound_required(x: Tagged) -> i64 {
    when all_valid(x) {
        let t = x.tag
        let n: i64 = t
        return n
    }
}
fn guarded_nullable(parts: list<i64?, 2>) -> i64 {
    when all_valid(parts) {
        let entry = parts[0]
        if entry != null && valid(entry) { return entry + 6 }
        return 0
    }
}

test an_inferred_let {
    assert eval bound(x: [delta<Tagged>(amount: 1), delta<Tagged>(tag: delta<i64?>()), delta<Tagged>(tag: delta<i64?>(value: 3))]) == [null, null, 3]
    assert eval guarded_nullable(parts: [
        delta<list<i64?, 2>>(updated: {1: delta<i64?>(value: 1)}),
        delta<list<i64?, 2>>(updated: {0: delta<i64?>()}),
        delta<list<i64?, 2>>(updated: {0: delta<i64?>(value: 7)}),
    ]) == [0, 0, 13]
}
test an_inferred_let_where_a_value_is_required {
    assert raises("value.null") { eval bound_required(x: [delta<Tagged>(amount: 1)]) }
    assert raises("value.null") { eval bound_required(x: [Tagged(amount: 1, tag: null)]) }
}

fn at_index(x: list<i64?, 2>, i: i64) -> bool { when { return x[i] == null } }
fn at_index_bound(x: list<i64?, 2>, i: i64) -> bool {
    when {
        let entry = x[i]
        return entry == null
    }
}
fn past_end(x: list<i64?>) -> i64? { when all_valid(x) { return x[3] } }

test an_index_known_when_it_runs_is_checked {
    assert raises("value.unset_read") { eval at_index(x: [delta<list<i64?, 2>>(updated: {0: delta<i64?>(value: 1)})], i: [1]) }
    assert raises("value.unset_read") { eval at_index_bound(x: [delta<list<i64?, 2>>(updated: {0: delta<i64?>(value: 1)})], i: [1]) }
}
test a_position_past_the_end_is_no_child {
    assert raises("value.unset_read") { eval past_end(x: [[1]]) }
}

fn entry(d: dict<str, i64?>) -> i64? { when all_valid(d) { return d["b"] } }
fn entry_bound(d: dict<str, i64?>) -> i64? {
    when all_valid(d) {
        let t = d["b"]
        return t
    }
}
fn clearing(a: i64) -> i64? {
    inject out
    when {
        if a < 0 { invalidate(out) } else { return a }
    }
}
fn cleared(d: dict<str, i64>) -> i64? => entry(map(clearing, d))
fn cleared_bound(d: dict<str, i64>) -> i64? => entry_bound(map(clearing, d))

test a_dictionary_entry_keeps_its_check {
    assert raises("value.unset_read") { eval entry(d: [{"a": 1}]) }
    assert raises("value.unset_read") { eval entry_bound(d: [{"a": 1}]) }
    assert raises("value.unset_read") { eval cleared(d: [{"a": 1, "b": -1}]) }
    assert raises("value.unset_read") { eval cleared_bound(d: [{"a": 1, "b": -1}]) }
}

const fn call(f: const fn() -> i64?) -> i64? => f()
fn captured(d: dict<str, i64?>) -> i64? {
    when all_valid(d) {
        let t = d["b"]
        return (fn() -> i64? => t)()
    }
}
fn captured_twice(d: dict<str, i64?>) -> i64? {
    when all_valid(d) {
        let t = d["b"]
        return (fn() -> i64? {
            let again = t
            return (fn() -> i64? => again)()
        })()
    }
}
fn passed(d: dict<str, i64?>) -> i64? {
    when all_valid(d) {
        let t = d["b"]
        return call(fn() -> i64? => t)
    }
}
fn bound_inside(d: dict<str, i64?>) -> i64? {
    when all_valid(d) {
        return (fn() -> i64? {
            let t = d["b"]
            return t
        })()
    }
}
fn captured_valid(d: dict<str, i64?>) -> bool {
    when all_valid(d) {
        let t = d["b"]
        return (fn() -> bool => valid(t))()
    }
}
fn cleared_captured(d: dict<str, i64>) -> i64? => captured(map(clearing, d))
fn cleared_twice(d: dict<str, i64>) -> i64? => captured_twice(map(clearing, d))
fn cleared_passed(d: dict<str, i64>) -> i64? => passed(map(clearing, d))
fn cleared_inside(d: dict<str, i64>) -> i64? => bound_inside(map(clearing, d))
fn cleared_valid(d: dict<str, i64>) -> bool => captured_valid(map(clearing, d))

test a_captured_dictionary_entry_keeps_its_check {
    assert raises("value.unset_read") { eval cleared_captured(d: [{"a": 1, "b": -1}]) }
    assert raises("value.unset_read") { eval cleared_twice(d: [{"a": 1, "b": -1}]) }
    assert raises("value.unset_read") { eval cleared_passed(d: [{"a": 1, "b": -1}]) }
    assert raises("value.unset_read") { eval cleared_inside(d: [{"a": 1, "b": -1}]) }
    assert eval cleared_valid(d: [{"a": 1, "b": -1}]) == [false]
    assert eval cleared_passed(d: [{"a": 1, "b": 2}]) == [2]
}

fn field_passed(x: Tagged) -> i64? {
    when all_valid(x) {
        let t = x.tag
        return call(fn() -> i64? => t)
    }
}

test a_captured_field_is_null {
    assert eval field_passed(x: [delta<Tagged>(amount: 1), delta<Tagged>(tag: delta<i64?>(value: 3))]) == [null, 3]
}
"#;

/// TIME-9: "Read as the child under `all_valid`, `order.note`, an optional
/// child that is not valid is null, as it is in the whole value".
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_unset_optional_child_reads_as_null_under_all_valid_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("optional-children");
    let file = write(&root, "audit.optional_children.hgl", SOURCE);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 13 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
