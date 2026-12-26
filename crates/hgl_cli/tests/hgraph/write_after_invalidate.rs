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
        if step == 0 { return [] }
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
    # TIME-3, TIME-7, END-7: clearing [] before a vacant resize still wakes its reader.
    assert eval holds_list(step: [0, 2]) == [true, false]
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

# CTRL-9: the condition runs before the body.
fn conditioned(clear: bool) -> i64 {
    inject out
    when (if clear {
        invalidate(out)
        true
    } else { true }) { return 7 }
}

test an_invalidate_in_a_condition_precedes_the_body {
    assert eval conditioned(clear: [false]) == [7]
    assert raises("value.write_after_invalidate") { eval conditioned(clear: [false, true]) }
}

# An index or a key is read before the result is designated.
fn at_fixed(items: list<i64, 2>, clear: bool) -> ref i64 {
    inject out
    when modified(clear) {
        return items[if clear {
            invalidate(out)
            0
        } else { 1 }]
    }
}

fn at_growing(items: list<i64>, clear: bool) -> ref i64 {
    inject out
    when modified(clear) {
        out = items[if clear {
            invalidate(out)
            0
        } else { 1 }]
    }
}

fn at_key(items: dict<str, i64>, clear: bool) -> ref i64 {
    inject out
    when modified(clear) {
        return items[if clear {
            invalidate(out)
            "a"
        } else { "b" }]
    }
}

fn see_fixed(items: list<i64, 2>, clear: bool) -> i64 => seen(at_fixed(items, clear))
fn see_growing(items: list<i64>, clear: bool) -> i64 => seen(at_growing(items, clear))
fn see_key(items: dict<str, i64>, clear: bool) -> i64 => seen(at_key(items, clear))

test an_invalidate_in_an_index_precedes_the_designation {
    assert eval see_fixed(items: [[5, 6]], clear: [false]) == [6]
    assert eval see_growing(items: [[5, 6]], clear: [false]) == [6]
    assert eval see_key(items: [["a": 5, "b": 6]], clear: [false]) == [6]
    assert raises("value.write_after_invalidate") { eval see_fixed(items: [[5, 6]], clear: [true]) }
    assert raises("value.write_after_invalidate") { eval see_growing(items: [[5, 6]], clear: [true]) }
    assert raises("value.write_after_invalidate") { eval see_key(items: [["a": 5, "b": 6]], clear: [true]) }
}

# TYPE-16e: a list's size is what the earlier write left.
fn resized(step: i64) -> list<i64> {
    inject out
    when {
        if step == 0 { return [1, 2] }
        invalidate(out)
        if step != 4 { out = delta<list<i64>>(size_modified: 2) }
        if step == 2 { out = delta<list<i64>>(size_modified: -1) }
        if step == 3 { out = delta<list<i64>>(size_modified: -2) }
        out = delta<list<i64>>()
    }
}

fn holds_resized(step: i64) -> bool => holds_items(resized(step))

fn resized_inside(step: i64) -> list<list<i64>> {
    inject out
    when {
        if step == 0 { return [[1, 2]] }
        invalidate(out)
        if step == 1 { out = delta<list<list<i64>>>(updated: [0: delta<list<i64>>(size_modified: 2)]) }
        out = delta<list<list<i64>>>(updated: [0: delta<list<i64>>()])
    }
}

fn holds_rows(rows: list<list<i64>>) -> bool { when valid([]) { return valid(rows) } }
fn holds_inside(step: i64) -> bool => holds_rows(resized_inside(step))

test a_list_delta_is_read_with_the_size_the_list_has {
    assert eval holds_resized(step: [0, 1, 0, 2]) == [true, false, true, false]
    assert raises("value.write_after_invalidate") { eval resized(step: [0, 3]) }
    assert raises("value.write_after_invalidate") { eval resized(step: [0, 4]) }
    assert eval holds_inside(step: [0, 1]) == [true, false]
    assert raises("value.write_after_invalidate") { eval resized_inside(step: [0, 2]) }
}

# TYPE-9, TYPE-16g: one endpoint, which a delta that sets no field leaves.
fn optional(step: i64) -> Quote? {
    inject out
    when {
        if step == 0 { return Quote(bid: 1.0, ask: 2.0) }
        if step != 1 { invalidate(out) }
        if step < 3 { return delta<Quote>() }
        if step == 3 { return delta<Quote?>(value: delta<Quote>()) }
        if step == 4 { return delta<Quote>(bid: 4.0) }
        return delta<Quote?>()
    }
}

fn holds_optional_input(q: Quote?) -> bool { when valid([]) { return valid(q) } }
fn holds_optional(step: i64) -> bool => holds_optional_input(optional(step))

test a_nullable_struct_write_fails_where_it_sets_a_field_or_a_null {
    assert eval holds_optional(step: [0, 1, 2, 0, 3]) == [true, _, false, true, false]
    assert raises("value.write_after_invalidate") { eval optional(step: [0, 4]) }
    assert raises("value.write_after_invalidate") { eval optional(step: [0, 5]) }
}

# EXPR-9: the last entry of a key counts.
fn replaced(i: i64) -> list<Quote, 2> {
    inject out
    when {
        invalidate(out)
        out = delta<list<Quote, 2>>(updated: [0: delta<Quote>(bid: 1.0), i: delta<Quote>()])
    }
}

test a_replaced_entry_gives_nothing {
    assert eval replaced(i: [0]) == [_]
    assert raises("value.write_after_invalidate") { eval replaced(i: [1]) }
    assert raises("value.index_out_of_range") { eval replaced(i: [2]) }
}

# TYPE-16f: an update outside the size its delta gives fails as such.
fn shrunk(step: i64) -> list<Quote> {
    inject out
    when {
        invalidate(out)
        out = delta<list<Quote>>(size_modified: 2)
        out = delta<list<Quote>>(updated: [0: delta<Quote>()], size_modified: -2)
    }
}

test an_update_outside_the_reduced_list_fails {
    assert raises("value.index_out_of_range") { eval shrunk(step: [1]) }
}

# FN-19: an entry of a pack is an input. One that received nothing writes
# nothing where it is passed on, which is hgl-compiler#2417's.
fn first(clear: bool, xs: ...set<i64>) -> set<i64> {
    inject out
    when {
        if clear { invalidate(out) }
        return xs[0]
    }
}

fn first_of(clear: bool, a: set<i64>, b: set<i64>) -> set<i64> => first(clear, a, b)

test an_entry_of_a_pack_passed_on_fails_where_it_received_a_value {
    assert eval first_of(clear: [false], a: [[1]], b: [[2]]) == [[1]]
    assert raises("value.write_after_invalidate") { eval first_of(clear: [true], a: [[1]], b: [[2]]) }
}

# END-4, END-11: a part of the result alone (hgl-compiler#2024).
fn one_part(step: i64) -> Quote {
    inject out
    when {
        if step == 1 { out = Quote(bid: 1.0, ask: 2.0) } else { invalidate(out.ask) }
        if step == 2 { out.bid = 3.0 }
        if step == 3 { out.ask = 3.0 }
        if step == 4 { out = Quote(bid: 4.0, ask: 4.0) }
        if step == 5 { out = delta<Quote>(ask: 5.0) }
        if step == 6 { out = delta<Quote>(bid: 6.0) }
    }
}

test a_write_fails_where_it_gives_an_invalidated_part_a_value {
    assert eval one_part(step: [1, 2]) == [Quote(bid: 1.0, ask: 2.0), delta<Quote>(bid: 3.0, removed: ["ask"])]
    assert eval one_part(step: [1, 6]) == [Quote(bid: 1.0, ask: 2.0), delta<Quote>(bid: 6.0, removed: ["ask"])]
    assert raises("value.write_after_invalidate") { eval one_part(step: [1, 3]) }
    assert raises("value.write_after_invalidate") { eval one_part(step: [1, 4]) }
    assert raises("value.write_after_invalidate") { eval one_part(step: [1, 5]) }
}

# At an index that only the run knows, and one counted from the end.
fn element(step: i64, at: i64) -> list<i64> {
    inject out
    when {
        if step == 1 { out = [1, 2, 3] } else {
            invalidate(out[at])
            out = delta<list<i64>>(updated: [step: 7])
        }
    }
}

test a_write_fails_where_it_gives_an_invalidated_position_a_value {
    assert eval element(step: [1, 2], at: [0]) == [[1, 2, 3], delta<list<i64>>(updated: [2: 7], removed: [0])]
    assert raises("value.write_after_invalidate") { eval element(step: [1, 2], at: [2]) }
    assert raises("value.write_after_invalidate") { eval element(step: [1, 2], at: [-1]) }
}

# A whole list that grows is not told until it is written.
fn replaced_whole(step: i64, at: i64) -> list<i64> {
    inject out
    when {
        invalidate(out[at])
        out = [step]
    }
}

fn replaced_first(step: i64) -> list<i64> {
    inject out
    when {
        if step == 1 { out = [1] } else {
            invalidate(out[0])
            out = [7]
        }
    }
}

test a_whole_list_fails_where_it_gives_an_invalidated_position_a_value {
    assert raises("value.write_after_invalidate") { eval replaced_first(step: [1, 2]) }
    assert raises("value.write_after_invalidate") { eval replaced_whole(step: [7], at: [0]) }
    assert eval replaced_whole(step: [7], at: [1]) == [[7]]
}

# Below a position that the list does not have yet: the place is the one that
# the index names, and an index outside the inner list fails (EXPR-3, EXPR-7).
fn vacant(i: i64, j: i64) -> list<list<i64, 2>> {
    inject out
    when {
        invalidate(out[i][j])
        out = [[1, 2]]
    }
}

test a_place_below_a_vacant_position_is_told {
    assert eval vacant(i: [1], j: [0]) == [[[1, 2]]]
    assert raises("value.write_after_invalidate") { eval vacant(i: [0], j: [-1]) }
    assert raises("value.index_out_of_range") { eval vacant(i: [0], j: [2]) }
}

# In a later handler.
fn later(clear: bool, step: f64) -> Quote {
    inject out
    when modified(clear) { if clear { invalidate(out.ask) } }
    when modified(step) { out = Quote(bid: step, ask: step) }
}

test a_write_of_a_part_in_a_later_handler_fails {
    assert eval later(clear: [false, true], step: [1.0]) == [Quote(bid: 1.0, ask: 1.0), delta<Quote>(removed: ["ask"])]
    assert raises("value.write_after_invalidate") { eval later(clear: [false, true], step: [1.0, 2.0]) }
}

# An index or a key on the path (hgl-compiler#3077): a write beside the part
# that was taken is published, and one of the part fails.
struct Wide {
    rows: list<i64>
    ask: i64
    book: dict<str, i64>
}

const LAST: i64 = -1

fn beside(tick: signal) -> list<i64, 2> {
    inject out
    when modified(tick) {
        out = [1, 2]
        invalidate(out[0])
        out[1] = 5
    }
}

fn position(step: i64, i: i64) -> list<i64, 2> {
    inject out
    when {
        if step == 0 { out = [1, 2] } else { invalidate(out[0]) }
        if step == 1 { out[i] = 5 }
        if step == 2 { out[-2] = 5 }
        if step == 3 { out[LAST] = 6 }
    }
}

test a_position_fails_where_it_is_the_one_invalidated {
    let kept = delta<list<i64, 2>>(updated: [1: 5], removed: [0])
    assert eval beside(tick: [true]) == [delta<list<i64, 2>>(updated: [1: 5])]
    assert eval position(step: [0, 1], i: [1]) == [[1, 2], kept]
    assert eval position(step: [0, 1], i: [-1]) == [[1, 2], kept]
    assert eval position(step: [0, 3], i: [0]) == [[1, 2], delta<list<i64, 2>>(updated: [1: 6], removed: [0])]
    assert raises("value.write_after_invalidate") { eval position(step: [0, 1], i: [0]) }
    assert raises("value.write_after_invalidate") { eval position(step: [0, 1], i: [-2]) }
    assert raises("value.write_after_invalidate") { eval position(step: [0, 2], i: [0]) }
}

# The position in the list is no field of the struct it holds.
fn field_at(step: i64, i: i64) -> list<Quote, 2> {
    inject out
    when {
        if step == 0 { out = [Quote(bid: 1.0, ask: 2.0), Quote(bid: 3.0, ask: 4.0)] } else { invalidate(out[0].ask) }
        if step == 1 { out[i].ask = 9.0 }
        if step == 2 { out[0].bid = 9.0 }
        if step == 3 { out[0] = Quote(bid: 9.0, ask: 9.0) }
        if step == 4 { out[1] = Quote(bid: 9.0, ask: 9.0) }
    }
}

test a_field_below_a_position_fails_where_it_is_the_one_invalidated {
    let whole: list<Quote, 2> = [Quote(bid: 1.0, ask: 2.0), Quote(bid: 3.0, ask: 4.0)]
    let taken = delta<Quote>(removed: ["ask"])
    assert eval field_at(step: [0, 1], i: [1]) == [whole, delta<list<Quote, 2>>(updated: [0: taken, 1: delta<Quote>(ask: 9.0)])]
    assert eval field_at(step: [0, 2], i: [0]) == [whole, delta<list<Quote, 2>>(updated: [0: delta<Quote>(bid: 9.0, removed: ["ask"])])]
    assert eval field_at(step: [0, 4], i: [0]) == [whole, delta<list<Quote, 2>>(updated: [0: taken, 1: delta<Quote>(bid: 9.0, ask: 9.0)])]
    assert raises("value.write_after_invalidate") { eval field_at(step: [0, 1], i: [0]) }
    assert raises("value.write_after_invalidate") { eval field_at(step: [0, 3], i: [0]) }
}

fn wide(step: i64, i: i64) -> Wide {
    inject out
    when {
        if step < 4 { invalidate(out.ask) }
        if step == 4 || step == 5 { invalidate(out.rows) }
        if step == 6 { invalidate(out.book) }
        if step == 1 || step == 4 { out.rows[0] = 5 }
        if step == 2 || step == 5 { out.rows[i] = 5 }
        if step == 3 || step == 6 { out.book["a"] = 5 }
    }
}

test a_position_or_an_entry_of_a_field_fails_where_the_field_was_invalidated {
    let row = delta<Wide>(rows: delta<list<i64>>(updated: [0: 5], size_modified: 1))
    assert eval wide(step: [1], i: [0]) == [row]
    assert eval wide(step: [2], i: [0]) == [row]
    assert eval wide(step: [3], i: [0]) == [delta<Wide>(book: delta<dict<str, i64>>(updated: ["a": 5]))]
    assert raises("value.write_after_invalidate") { eval wide(step: [4], i: [0]) }
    assert raises("value.write_after_invalidate") { eval wide(step: [5], i: [0]) }
    assert raises("value.write_after_invalidate") { eval wide(step: [6], i: [0]) }
}

# TIME-7, END-11: growing-list Reach::Known and Reach::Entry check invalidation
# before extending the list or adding an entry (hgl-compiler#3183).
struct RowBooks {
    rows: list<dict<str, i64>>
    ask: i64
}

fn growing_known(step: i64) -> list<i64> {
    inject out
    when {
        if step == 0 { out = [1] }
        if step == 1 { invalidate(out) }
        if step == 2 { invalidate(out[2]) }
        if step == 3 { invalidate(out[0]) }
        if step > 0 { out[2] = 5 }
    }
}

test a_growing_known_position_fails_before_resizing {
    assert eval growing_known(step: [0, 3]) == [[1], delta<list<i64>>(updated: [2: 5], removed: [0], size_modified: 3)]
    assert raises("value.write_after_invalidate") { eval growing_known(step: [1]) }
    assert raises("value.write_after_invalidate") { eval growing_known(step: [0, 1]) }
    assert raises("value.write_after_invalidate") { eval growing_known(step: [0, 2]) }
}

fn growing_entry(step: i64) -> RowBooks {
    inject out
    when {
        if step == 1 { invalidate(out.ask) }
        if step == 2 { invalidate(out.rows[0]) }
        if step == 3 { invalidate(out) }
        if step == 4 { invalidate(out.rows) }
        if step == 5 { invalidate(out.rows[2]) }
        if step > 0 { out.rows[2]["a"] = 5 }
    }
}

test an_entry_below_a_growing_list_fails_before_resizing {
    let entered = delta<RowBooks>(rows: delta<list<dict<str, i64>>>(updated: [2: delta<dict<str, i64>>(updated: ["a": 5])], size_modified: 3))
    assert eval growing_entry(step: [1]) == [entered]
    assert eval growing_entry(step: [2]) == [entered]
    assert raises("value.write_after_invalidate") { eval growing_entry(step: [3]) }
    assert raises("value.write_after_invalidate") { eval growing_entry(step: [4]) }
    assert raises("value.write_after_invalidate") { eval growing_entry(step: [5]) }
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
        stdout.ends_with("executable cases: 26 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
