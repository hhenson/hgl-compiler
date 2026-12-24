//! TIME-7, core's END-4: a write that gives `out` a value after the same
//! evaluation invalidated it fails at the write,
//! `value.write_after_invalidate`, where the program does not show it to the
//! compiler (hgl-compiler#2023). Run through the C++ emitter and the native
//! runtime, for each form of a result.

use super::{hgl_in, scratch, sdk_named, text, write};

/// Each node invalidates its result where `clear` is true, or its step says
/// so, and then writes it: the write is accepted, as another path reaches it.
const SOURCE: &str = r#"module review.write_after_invalidate

struct Quote {
    bid: f64
    ask: f64
}

fn gated(step: i64, clear: bool) -> i64 {
    inject out
    when {
        if clear { invalidate(out) }
        out = step
    }
}

test a_scalar_write_fails {
    assert eval gated(step: [1, 2], clear: [false, false]) == [1, 2]
    assert raises("value.write_after_invalidate") { eval gated(step: [1], clear: [true]) }
    assert raises("value.write_after_invalidate") { eval gated(step: [1, 2], clear: [false, true]) }
}

# TIME-3: in an earlier handler of the evaluation. The mark ends with it.
fn handlers(clear: bool, step: i64) -> i64 {
    inject out
    when modified(clear) { if clear { invalidate(out) } }
    when modified(step) { return step }
}

test a_write_in_a_later_handler_fails {
    assert eval handlers(clear: [false, true, _], step: [1, _, 3]) == [1, _, 3]
    assert raises("value.write_after_invalidate") { eval handlers(clear: [true], step: [1]) }
}

fn written_first(step: i64) -> i64 {
    inject out
    when {
        out = step
        if step == 2 { invalidate(out) }
    }
}

test a_write_before_the_invalidate_is_no_error {
    assert eval written_first(step: [1, 2, 3]) == [1, _, 3]
}

fn nullable(step: i64, clear: bool) -> i64? {
    inject out
    when {
        if clear { invalidate(out) }
        if step == 0 { return null }
        return step
    }
}

test null_is_a_value {
    assert raises("value.write_after_invalidate") { eval nullable(step: [0], clear: [true]) }
}

# A struct's delta that sets no field gives it no value.
fn quoted(step: i64) -> Quote {
    inject out
    when {
        if step != 1 { invalidate(out) }
        if step == 1 { return Quote(bid: 1.0, ask: 2.0) }
        if step == 2 { return delta<Quote>() }
        if step == 3 { out.bid = 3.0 }
        if step == 4 { return delta<Quote>(ask: 4.0) }
        return Quote(bid: 5.0, ask: 5.0)
    }
}

fn holds(q: Quote) -> bool { when valid([]) { return valid(q) } }
fn holds_quote(step: i64) -> bool => holds(quoted(step))

test a_struct_write_fails_where_it_sets_a_field {
    assert eval holds_quote(step: [1, 2, 1]) == [true, false, true]
    assert raises("value.write_after_invalidate") { eval quoted(step: [3]) }
    assert raises("value.write_after_invalidate") { eval quoted(step: [4]) }
    assert raises("value.write_after_invalidate") { eval quoted(step: [5]) }
}

fn listed(step: i64) -> list<i64> {
    inject out
    when {
        if step != 1 { invalidate(out) }
        if step == 1 { return [1, 2] }
        if step == 2 { return delta<list<i64>>(size_modified: 2) }
        if step == 3 { return delta<list<i64>>() }
        return delta<list<i64>>(updated: [0: 7])
    }
}

fn holds_items(items: list<i64>) -> bool { when valid([]) { return valid(items) } }
fn holds_list(step: i64) -> bool => holds_items(listed(step))

test a_list_write_fails_where_it_gives_a_position_or_leaves_none {
    assert eval holds_list(step: [1, 2, 1]) == [true, false, true]
    assert raises("value.write_after_invalidate") { eval listed(step: [1, 3]) }
    assert raises("value.write_after_invalidate") { eval listed(step: [1, 4]) }
}

fn members(step: i64) -> set<i64> {
    inject out
    when {
        if step != 1 { invalidate(out) }
        if step == 1 { return [1] }
        if step == 2 { out = delta<set<i64>>(removed: [1]) }
        out = delta<set<i64>>(added: [2])
    }
}

fn book(step: i64) -> dict<str, i64> {
    inject out
    when {
        if step != 1 { invalidate(out) }
        if step == 1 { return ["a": 1] }
        if step == 2 { return delta<dict<str, i64>>() }
        return {:}
    }
}

# Staged: a write of a nested collection beside another.
fn nested(step: i64) -> dict<str, set<i64>> {
    inject out
    when {
        if step == 2 { invalidate(out) }
        out = delta<dict<str, set<i64>>>(removed: ["z"])
        out = ["a": [step]]
    }
}

test any_write_of_a_collection_fails {
    assert raises("value.write_after_invalidate") { eval members(step: [1, 2]) }
    assert raises("value.write_after_invalidate") { eval members(step: [1, 3]) }
    assert raises("value.write_after_invalidate") { eval book(step: [1, 2]) }
    assert raises("value.write_after_invalidate") { eval book(step: [1, 3]) }
    assert eval nested(step: [1]) == [["a": [1]]]
    assert raises("value.write_after_invalidate") { eval nested(step: [1, 2]) }
}

# FN-16: any designation is a value of a `ref` result.
fn chosen(flag: bool, ref low: i64) -> ref i64 {
    inject out
    when modified(flag) {
        if flag { invalidate(out) }
        return low
    }
}

fn chosen_later(flag: bool, ref low: i64) -> ref i64 {
    inject out
    when modified(flag) && flag { invalidate(out) }
    when modified(flag) { out = low }
}

fn followed(flag: bool, a: i64) -> ref i64 {
    inject out
    when modified(flag) {
        if flag { invalidate(out) }
        return a
    }
}

fn dropped(flag: bool, a: i64) -> ref i64 {
    inject out
    when modified(flag) {
        out = a
        if flag { invalidate(out) }
    }
}

fn seen(x: i64) -> i64 { when { return x } }
fn see_chosen(flag: bool, a: i64) -> i64 => seen(chosen(flag, a))
fn see_later(flag: bool, a: i64) -> i64 => seen(chosen_later(flag, a))
fn see_followed(flag: bool, a: i64) -> i64 => seen(followed(flag, a))
fn see_dropped(flag: bool, a: i64) -> i64 => seen(dropped(flag, a))

test a_designation_fails {
    assert eval see_chosen(flag: [false], a: [7]) == [7]
    assert raises("value.write_after_invalidate") { eval see_chosen(flag: [true], a: [7]) }
    assert raises("value.write_after_invalidate") { eval see_later(flag: [true], a: [7]) }
    assert raises("value.write_after_invalidate") { eval see_followed(flag: [true], a: [7]) }
}

test a_designation_before_the_invalidate_is_no_error {
    assert eval see_dropped(flag: [false, true, false], a: [7, _, _]) == [7, _, 7]
}
"#;

/// TIME-7: "Any other violation fails at the write as the program runs".
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_write_after_an_invalidate_fails_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("write-after-invalidate");
    let file = write(&root, "review.write_after_invalidate.hgl", SOURCE);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 9 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
