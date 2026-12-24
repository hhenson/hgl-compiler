//! TIME-10, TYPE-16, END-3, END-10: a reader of a fixed list that takes
//! another list whole (a `ref` result, a temporal `if`, a projection that
//! moves) samples the new list. Its first delta holds the new list's values
//! and no removal the new list made as it was taken (TYPE-16e.1, TIME-7); a
//! reader that keeps its list, a stable list whose bid alone switches, and a
//! list assembled from separate connections, still report a real removal
//! (hgl-compiler#2169).
//! The recording and `delta_value` reads are each checked.

use super::{hgl_in, scratch, sdk_named, text, write};

/// Cases for the `#2169` repro (first selection and kept, each read by a
/// handler and as a recording), a simultaneous bid update, a temporal `if`,
/// a second removal after a refill, a passive reader first probed at the
/// removal, a switch from a list that held the ask, a bid-only switch (by
/// value and by `ref`), a stable list whose forwarding bid switches as the ask
/// withdraws, a whole switch between lists that share a bid link and the new
/// ask is invalid, the review's two stable-and-shared cases (a list whose
/// withdrawing position changes producer; a whole switch with a quiet shared
/// bid), a shrink that moves the last row and one that keeps the first (each
/// recorded and read by `delta_value`), a list captured into a branch by a
/// temporal `if` (stable, and whole-switched under a node whose `ref` result
/// follows a child), a whole switch onto a shared row of a list of lists, and onto a shared row of
/// windows (its arrival of the cycle is held, a first one too; a continuing one is received), whole,
/// read at a position (`delta_value(q[0])`), read through a bound row (`let row = q[0]`), and read
/// by a reader that first evaluates at the switch; a `stop` that reads the quiet bid of the last switch, and quiet shared rows
/// (projected and bound) that a whole switch samples and a kept list leaves silent.
const SOURCE: &str = r#"module probe.list_whole_selection

fn pick(go: bool, ref a: list<i64, 2>, ref b: list<i64, 2>) -> ref list<i64, 2> {
    when modified(go) {
        if go { return b }
        return a
    }
}

fn report(q: list<i64, 2>) -> tuple<bool, bool> {
    when modified(q) {
        let change = delta_value(q)
        let held: dict<i64, i64> = {0: 8}
        let gone: set<i64> = {1,}
        return (change.updated == held, change.removed == gone)
    }
    # TIME-5, END-3: a stop reads the delta of the list as the evaluation does.
    stop {
        if modified(q) {
            let last = delta_value(q)
        }
    }
}

fn read(go: bool, a: list<i64, 2>, b: list<i64, 2>) -> tuple<bool, bool> =>
    report(pick(go, a, b))

fn probe(step: bool, q: list<i64, 2>) -> tuple<bool, bool> {
    when modified(step) && valid(q) {
        let change = delta_value(q)
        let held: dict<i64, i64> = {0: 8}
        let gone: set<i64> = {1,}
        return (change.updated == held, change.removed == gone)
    }
}

fn probe_pick(step: bool, go: bool, a: list<i64, 2>, b: list<i64, 2>) -> tuple<bool, bool> =>
    probe(step, pick(go, a, b))

fn if_read(go: bool, a: list<i64, 2>, b: list<i64, 2>) -> tuple<bool, bool> {
    let q = if go { b } else { a }
    return report(q)
}

fn offer_until_zero(x: i64) -> i64 {
    inject out
    when {
        if x == 0 { invalidate(out) } else { return x }
    }
}

fn bid(go: bool, a: i64, b: i64) -> i64 {
    when modified(go) || modified(a) || modified(b) {
        if go { return b }
        return a
    }
}

fn separate(go: bool, a: i64, b: i64, ask: i64) -> tuple<bool, bool> {
    let q: list<i64, 2> = [bid(go, a, b), offer_until_zero(ask)]
    return report(q)
}

test first_selection {
    assert eval read([_, true], [delta<list<i64, 2>>(updated: {0: 7})],
        [[8, 9], delta<list<i64, 2>>(removed: {1,})]) == [_, (true, false)]
}
test first_selection_recording {
    assert eval pick([_, true], [delta<list<i64, 2>>(updated: {0: 7})],
        [[8, 9], delta<list<i64, 2>>(removed: {1,})]) == [_, delta<list<i64, 2>>(updated: {0: 8})]
}
test kept_selection {
    assert eval read([true, true], [delta<list<i64, 2>>(updated: {0: 7})],
        [[8, 9], delta<list<i64, 2>>(removed: {1,})]) == [(false, false), (false, true)]
}
test kept_selection_recording {
    assert eval pick([true, true], [delta<list<i64, 2>>(updated: {0: 7})],
        [[8, 9], delta<list<i64, 2>>(removed: {1,})]) == [[8, 9], delta<list<i64, 2>>(removed: {1,})]
}
test second_removal_after_refill_recording {
    assert eval pick([_, true, _, true], [_],
        [[8, 9], delta<list<i64, 2>>(removed: {1,}), [8, 9], delta<list<i64, 2>>(removed: {1,})])
        == [_, delta<list<i64, 2>>(updated: {0: 8}), [8, 9], delta<list<i64, 2>>(removed: {1,})]
}
test second_removal_after_refill_reader {
    assert eval read([_, true, _, true], [_],
        [[8, 9], delta<list<i64, 2>>(removed: {1,}), [8, 9], delta<list<i64, 2>>(removed: {1,})])
        == [_, (true, false), (false, false), (false, true)]
}
test passive_probe_first_read_switching {
    assert eval probe_pick([_, true], [false, true], [delta<list<i64, 2>>(updated: {0: 7})],
        [[8, 9], delta<list<i64, 2>>(removed: {1,})]) == [_, (true, false)]
}
test passive_probe_first_read_staying {
    assert eval probe_pick([_, true], [true, true], [delta<list<i64, 2>>(updated: {0: 7})],
        [[8, 9], delta<list<i64, 2>>(removed: {1,})]) == [_, (false, true)]
}
test simultaneous_bid_update {
    assert eval if_read([false, true], [delta<list<i64, 2>>(updated: {0: 7})],
        [[5, 9], delta<list<i64, 2>>(updated: {0: 8}, removed: {1,})]) == [(false, false), (true, false)]
}
test temporal_if_switch {
    assert eval if_read([false, true], [delta<list<i64, 2>>(updated: {0: 7})],
        [[8, 9], delta<list<i64, 2>>(removed: {1,})]) == [(false, false), (true, false)]
}
test bid_only_switch_keeps_the_ask_loss {
    assert eval separate([false, true], [7], [8], [9, 0]) == [(false, false), (true, true)]
}

fn last_quote(rows: list<list<i64, 2>>) -> list<i64, 2> => rows[-1]
fn first_quote(rows: list<list<i64, 2>>) -> list<i64, 2> => rows[0]

test last_row_moves_recording {
    assert eval last_quote(rows: [
        delta<list<list<i64, 2>>>(updated: {
            0: delta<list<i64, 2>>(updated: {0: 8, 1: 9}),
            1: delta<list<i64, 2>>(updated: {0: 7}),
        }, size_modified: 2),
        delta<list<list<i64, 2>>>(updated: {0: delta<list<i64, 2>>(removed: {1,})}, size_modified: 1),
    ]) == [delta<list<i64, 2>>(updated: {0: 7}), delta<list<i64, 2>>(updated: {0: 8})]
}
test first_row_keeps_loss_recording {
    assert eval first_quote(rows: [
        delta<list<list<i64, 2>>>(updated: {
            0: delta<list<i64, 2>>(updated: {0: 8, 1: 9}),
            1: delta<list<i64, 2>>(updated: {0: 7}),
        }, size_modified: 2),
        delta<list<list<i64, 2>>>(updated: {0: delta<list<i64, 2>>(removed: {1,})}, size_modified: 1),
    ]) == [[8, 9], delta<list<i64, 2>>(removed: {1,})]
}

test switch_from_a_held_ask {
    assert eval read([false, true], [[7, 9]],
        [[8, 9], delta<list<i64, 2>>(removed: {1,})]) == [(false, false), (true, false)]
}
test switch_from_a_held_ask_recording {
    assert eval pick([false, true], [[7, 9]],
        [[8, 9], delta<list<i64, 2>>(removed: {1,})]) == [[7, 9], delta<list<i64, 2>>(updated: {0: 8})]
}
test switch_onto_old_vacancy {
    assert eval read([false, true], [[7, 9], _, _],
        [delta<list<i64, 2>>(updated: {0: 8}), _, _]) == [(false, false), (true, false)]
}

fn pick_bid(go: bool, ref a: i64, ref b: i64) -> ref i64 {
    when modified(go) {
        if go { return b }
        return a
    }
}
fn separate_ref(go: bool, a: i64, b: i64, ask: i64) -> tuple<bool, bool> {
    let q: list<i64, 2> = [pick_bid(go, a, b), offer_until_zero(ask)]
    return report(q)
}
test bid_ref_switch_keeps_the_ask_loss {
    assert eval separate_ref([false, true], [7], [8], [9, 0]) == [(false, false), (true, true)]
}

fn stable_pick(stay: bool, go: bool, a: i64, b: i64, ask: i64) -> tuple<bool, bool> {
    let q: list<i64, 2> = [pick_bid(go, a, b), offer_until_zero(ask)]
    return report(pick(stay, q, q))
}
fn stable_pick_rec(stay: bool, go: bool, a: i64, b: i64, ask: i64) -> list<i64, 2> {
    let q: list<i64, 2> = [pick_bid(go, a, b), offer_until_zero(ask)]
    return pick(stay, q, q)
}
test stable_list_with_a_forwarding_bid_change_keeps_the_ask_loss {
    assert eval stable_pick([true, _], [false, true], [7], [8], [9, 0]) == [(false, false), (true, true)]
}
test stable_list_with_a_forwarding_bid_change_keeps_the_ask_loss_recording {
    assert eval stable_pick_rec([true, _], [false, true], [7], [8], [9, 0])
        == [[7, 9], delta<list<i64, 2>>(updated: {0: 8}, removed: {1,})]
}

fn shared_bid(go: bool, x: i64, vacant: i64, ask: i64) -> tuple<bool, bool> {
    let left: list<i64, 2> = [x, vacant]
    let right: list<i64, 2> = [x, offer_until_zero(ask)]
    return report(pick(go, left, right))
}
fn shared_bid_rec(go: bool, x: i64, vacant: i64, ask: i64) -> list<i64, 2> {
    let left: list<i64, 2> = [x, vacant]
    let right: list<i64, 2> = [x, offer_until_zero(ask)]
    return pick(go, left, right)
}
test a_whole_switch_sharing_the_bid_link_with_an_invalid_ask {
    assert eval shared_bid([false, true], [7, 8], [_], [9, 0]) == [(false, false), (true, false)]
}
test a_whole_switch_sharing_the_bid_link_with_an_invalid_ask_recording {
    assert eval shared_bid_rec([false, true], [7, 8], [_], [9, 0])
        == [delta<list<i64, 2>>(updated: {0: 7}), delta<list<i64, 2>>(updated: {0: 8})]
}

fn pick_bid_list(go: bool, x: i64, a: i64, ask: i64) -> tuple<bool, bool> {
    let q: list<i64, 2> = [x, pick_bid(go, a, offer_until_zero(ask))]
    return report(q)
}
fn pick_bid_list_rec(go: bool, x: i64, a: i64, ask: i64) -> list<i64, 2> {
    return [x, pick_bid(go, a, offer_until_zero(ask))]
}
test p2a_stable_list_withdrawing_position_changes_producer {
    assert eval pick_bid_list([false, true], [7, 8], [6], [9, 0]) == [(false, false), (true, true)]
}
test p2a_recording {
    assert eval pick_bid_list_rec([false, true], [7, 8], [6], [9, 0])
        == [[7, 6], delta<list<i64, 2>>(updated: {0: 8}, removed: {1,})]
}
test p2b_whole_switch_with_quiet_shared_bid {
    assert eval shared_bid([false, true], [8, _], [7], [9, 0]) == [(false, false), (true, false)]
}
test p2b_recording {
    assert eval shared_bid_rec([false, true], [8, _], [7], [9, 0])
        == [delta<list<i64, 2>>(updated: {0: 8, 1: 7}), delta<list<i64, 2>>(updated: {0: 8})]
}

fn last_row_report(rows: list<list<i64, 2>>) -> tuple<bool, bool> => report(rows[-1])
fn first_row_report(rows: list<list<i64, 2>>) -> tuple<bool, bool> => report(rows[0])

test last_row_moves_reader {
    assert eval last_row_report(rows: [
        delta<list<list<i64, 2>>>(updated: {
            0: delta<list<i64, 2>>(updated: {0: 8, 1: 9}),
            1: delta<list<i64, 2>>(updated: {0: 7}),
        }, size_modified: 2),
        delta<list<list<i64, 2>>>(updated: {0: delta<list<i64, 2>>(removed: {1,})}, size_modified: 1),
    ]) == [(false, false), (true, false)]
}
test first_row_keeps_loss_reader {
    assert eval first_row_report(rows: [
        delta<list<list<i64, 2>>>(updated: {
            0: delta<list<i64, 2>>(updated: {0: 8, 1: 9}),
            1: delta<list<i64, 2>>(updated: {0: 7}),
        }, size_modified: 2),
        delta<list<list<i64, 2>>>(updated: {0: delta<list<i64, 2>>(removed: {1,})}, size_modified: 1),
    ]) == [(false, false), (false, true)]
}

fn captured_switch(go: bool, sel: bool, a: list<i64, 2>, b: list<i64, 2>) -> tuple<bool, bool> {
    let q = pick(sel, a, b)
    return if go { report(q) } else { (false, false) }
}
test captured_whole_switch_inside_a_branch {
    assert eval captured_switch([true, _], [false, true], [[7, 9]],
        [[8, 9], delta<list<i64, 2>>(removed: {1,})]) == [(false, false), (true, false)]
}
fn captured_kept(open: bool, go: bool, x: i64, a: i64, ask: i64) -> tuple<bool, bool> {
    let q: list<i64, 2> = [x, pick_bid(go, a, offer_until_zero(ask))]
    return if open { report(q) } else { (false, false) }
}
test captured_stable_list_keeps_the_loss {
    assert eval captured_kept([true, _], [false, true], [7, 8], [6], [9, 0]) == [(false, false), (true, true)]
}

fn pick_child(q: list<i64, 2>) -> ref i64 {
    when modified(q) {
        let gone: set<i64> = {1,}
        if delta_value(q).removed == gone { return q[1] }
        return q[0]
    }
}
fn captured_child(go: bool, sel: bool, a: list<i64, 2>, b: list<i64, 2>) -> i64 {
    let q = pick(sel, a, b)
    return if go { pick_child(q) } else { 0 }
}
test captured_child_designation_survives_a_whole_switch {
    assert eval captured_child([true, _], [false, true], [[7, 9]],
        [[8, 9], delta<list<i64, 2>>(removed: {1,})]) == [7, 8]
}

fn pick_rows(go: bool, ref a: list<list<i64, 2>, 2>, ref b: list<list<i64, 2>, 2>) -> ref list<list<i64, 2>, 2> {
    when modified(go) {
        if go { return b }
        return a
    }
}
fn row_report(q: list<list<i64, 2>, 2>) -> tuple<bool, bool> {
    when modified(q) {
        let change = delta_value(q)
        let row: dict<i64, i64> = {0: 8, 1: 9}
        let none: set<i64> = []
        return (change.updated[0].updated == row, change.removed == none)
    }
}
fn shared_row(go: bool, row: list<i64, 2>, a: list<i64, 2>, b: list<i64, 2>) -> tuple<bool, bool> {
    let left: list<list<i64, 2>, 2> = [row, a]
    let right: list<list<i64, 2>, 2> = [row, b]
    return row_report(pick_rows(go, left, right))
}
fn shared_row_rec(go: bool, row: list<i64, 2>, a: list<i64, 2>, b: list<i64, 2>) -> list<list<i64, 2>, 2> {
    let left: list<list<i64, 2>, 2> = [row, a]
    let right: list<list<i64, 2>, 2> = [row, b]
    return pick_rows(go, left, right)
}
test a_whole_switch_samples_a_shared_nested_row {
    assert eval shared_row([false, true], [[8, 9], _], [[1, 2]], [[3, 4]]) == [(true, true), (true, true)]
}
test a_whole_switch_samples_a_shared_nested_row_recording {
    assert eval shared_row_rec([false, true], [[8, 9], _], [[1, 2]], [[3, 4]]) == [
        delta<list<list<i64, 2>, 2>>(updated: {
            0: delta<list<i64, 2>>(updated: {0: 8, 1: 9}),
            1: delta<list<i64, 2>>(updated: {0: 1, 1: 2}),
        }),
        delta<list<list<i64, 2>, 2>>(updated: {
            0: delta<list<i64, 2>>(updated: {0: 8, 1: 9}),
            1: delta<list<i64, 2>>(updated: {0: 3, 1: 4}),
        }),
    ]
}

# TYPE-11, TIME-10: a window row the old list also held keeps its producer through a whole switch,
# so its arrival of the cycle is held, not received; a continuing arrival still is.
fn make_fixed(x: i64) -> list<rolling_window<i64, 2, 1>, 1> {
    when {
        if x == 0 { return delta<list<rolling_window<i64, 2, 1>, 1>>(removed: [0]) }
        return delta<list<rolling_window<i64, 2, 1>, 1>>(updated: {0: x})
    }
}
fn pick_wins(go: bool, ref a: list<list<rolling_window<i64, 2, 1>, 1>, 2>,
             ref b: list<list<rolling_window<i64, 2, 1>, 1>, 2>) -> ref list<list<rolling_window<i64, 2, 1>, 1>, 2> {
    when modified(go) {
        if go { return b }
        return a
    }
}
fn win_report(go: bool, q: list<list<rolling_window<i64, 2, 1>, 1>, 2>) -> tuple<bool, bool, bool> {
    when modified(q) {
        let inner = delta_value(q).updated[0].updated
        let none: dict<i64, i64> = {:}
        let nine: dict<i64, i64> = {0: 9}
        return (inner == none, inner == nine, go)
    }
}
fn shared_wins(go: bool, x: i64, a: i64, b: i64) -> tuple<bool, bool, bool> {
    let row = make_fixed(x)
    let left: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(a)]
    let right: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(b)]
    return win_report(go, pick_wins(go, left, right))
}
fn shared_wins_rec(go: bool, x: i64, a: i64, b: i64) -> list<list<rolling_window<i64, 2, 1>, 1>, 2> {
    let row = make_fixed(x)
    let left: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(a)]
    let right: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(b)]
    return pick_wins(go, left, right)
}
test a_whole_switch_holds_a_shared_window_arrival {
    assert eval shared_wins([false, true, _], [7, 8, 9], [1], [2]) == [(true, false, false), (true, false, true), (false, true, true)]
}
test a_whole_switch_holds_a_shared_window_arrival_recording {
    assert eval shared_wins_rec([false, true, _], [7, 8, 9], [1], [2]) == [
        delta<list<list<rolling_window<i64, 2, 1>, 1>, 2>>(updated: {0: delta<list<rolling_window<i64, 2, 1>, 1>>(), 1: delta<list<rolling_window<i64, 2, 1>, 1>>()}),
        delta<list<list<rolling_window<i64, 2, 1>, 1>, 2>>(updated: {0: delta<list<rolling_window<i64, 2, 1>, 1>>(), 1: delta<list<rolling_window<i64, 2, 1>, 1>>()}),
        delta<list<list<rolling_window<i64, 2, 1>, 1>, 2>>(updated: {0: delta<list<rolling_window<i64, 2, 1>, 1>>(updated: {0: 9})}),
    ]
}

fn win_guarded(go: bool, q: list<list<rolling_window<i64, 2, 1>, 1>, 2>) -> tuple<bool, bool, bool> {
    when modified(q) && valid(q[0]) {
        let inner = delta_value(q).updated[0].updated
        let none: dict<i64, i64> = {:}
        let nine: dict<i64, i64> = {0: 9}
        return (inner == none, inner == nine, go)
    }
}
fn shared_wins_late(go: bool, x: i64, a: i64, b: i64) -> tuple<bool, bool, bool> {
    let row = make_fixed(x)
    let left: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(a)]
    let right: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(b)]
    return win_guarded(go, pick_wins(go, left, right))
}
test a_whole_switch_holds_a_shared_windows_first_arrival {
    assert eval shared_wins_late([false, true, _], [_, 8, 9], [1], [2]) == [
        _, (true, false, true), (false, true, true),
    ]
}
test a_whole_switch_holds_a_shared_windows_first_arrival_recording {
    assert eval shared_wins_rec([false, true, _], [_, 8, 9], [1], [2]) == [
        delta<list<list<rolling_window<i64, 2, 1>, 1>, 2>>(updated: {1: delta<list<rolling_window<i64, 2, 1>, 1>>()}),
        delta<list<list<rolling_window<i64, 2, 1>, 1>, 2>>(updated: {0: delta<list<rolling_window<i64, 2, 1>, 1>>(), 1: delta<list<rolling_window<i64, 2, 1>, 1>>()}),
        delta<list<list<rolling_window<i64, 2, 1>, 1>, 2>>(updated: {0: delta<list<rolling_window<i64, 2, 1>, 1>>(updated: {0: 9})}),
    ]
}
test a_stable_list_keeps_a_shared_windows_first_arrival {
    assert eval shared_wins_late([false, false, _], [_, 8, 9], [1], [2]) == [
        _, (false, false, false), (false, true, false),
    ]
}

fn win_projected(go: bool, q: list<list<rolling_window<i64, 2, 1>, 1>, 2>) -> tuple<bool, bool, bool> {
    when modified(q[0]) {
        let inner = delta_value(q[0]).updated
        let none: dict<i64, i64> = {:}
        let nine: dict<i64, i64> = {0: 9}
        return (inner == none, inner == nine, go)
    }
}
fn shared_wins_projected(go: bool, x: i64, a: i64, b: i64) -> tuple<bool, bool, bool> {
    let row = make_fixed(x)
    let left: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(a)]
    let right: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(b)]
    return win_projected(go, pick_wins(go, left, right))
}
test a_projected_row_is_sampled_by_a_whole_switch {
    assert eval shared_wins_projected([false, true, _], [7, 8, 9], [1], [2]) == [
        (true, false, false), (true, false, true), (false, true, true),
    ]
}

fn win_bound(go: bool, q: list<list<rolling_window<i64, 2, 1>, 1>, 2>) -> tuple<bool, bool, bool> {
    when modified(q) {
        let row = q[0]
        if modified(row) {
            let inner = delta_value(row).updated
            let none: dict<i64, i64> = {:}
            let nine: dict<i64, i64> = {0: 9}
            return (inner == none, inner == nine, go)
        }
    }
}
fn shared_wins_bound(go: bool, x: i64, a: i64, b: i64) -> tuple<bool, bool, bool> {
    let row = make_fixed(x)
    let left: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(a)]
    let right: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(b)]
    return win_bound(go, pick_wins(go, left, right))
}
test a_bound_row_is_sampled_by_a_whole_switch {
    assert eval shared_wins_bound([false, true, _], [7, 8, 9], [1], [2]) == [
        (true, false, false), (true, false, true), (false, true, true),
    ]
}

fn win_stepped(step: bool, go: bool, q: list<list<rolling_window<i64, 2, 1>, 1>, 2>) -> tuple<bool, bool, bool> {
    when modified(step) {
        if modified(q) {
            let inner = delta_value(q).updated[0].updated
            let none: dict<i64, i64> = {:}
            let nine: dict<i64, i64> = {0: 9}
            return (inner == none, inner == nine, go)
        }
    }
}
fn shared_wins_stepped(step: bool, go: bool, x: i64, a: i64, b: i64) -> tuple<bool, bool, bool> {
    let row = make_fixed(x)
    let left: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(a)]
    let right: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(b)]
    return win_stepped(step, go, pick_wins(go, left, right))
}
test a_passive_reader_first_evaluated_at_the_switch {
    assert eval shared_wins_stepped([_, true, true], [false, true, _], [7, 8, 9], [1], [2]) == [
        _, (true, false, true), (false, true, true),
    ]
}

# TIME-5, TIME-10, END-3: the last evaluation's delta, read in `stop` with the observer it was given.
fn stop_checked(q: list<i64, 2>) -> tuple<bool, bool> {
    when modified(q) {
        let change = delta_value(q)
        let held: dict<i64, i64> = {0: 8}
        let gone: set<i64> = {1,}
        return (change.updated == held, change.removed == gone)
    }
    stop {
        if modified(q) {
            let last = delta_value(q)
            let held: dict<i64, i64> = {0: 8}
            let none: set<i64> = []
            let agreed: list<i64> = if last.updated == held && last.removed == none { [0] } else { [] }
            let checked = agreed[0]
        }
    }
}
fn shared_bid_stop(go: bool, x: i64, vacant: i64, ask: i64) -> tuple<bool, bool> {
    let left: list<i64, 2> = [x, vacant]
    let right: list<i64, 2> = [x, offer_until_zero(ask)]
    return stop_checked(pick(go, left, right))
}
test a_stop_reads_the_quiet_bid_of_a_whole_switch {
    assert eval shared_bid_stop([false, true], [8, _], [7], [9, 0]) == [(false, false), (true, false)]
}

fn shared_wins_quiet_projected(go: bool, x: i64, a: i64, b: i64) -> tuple<bool, bool, bool> {
    let row = make_fixed(x)
    let left: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(a)]
    let right: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(b)]
    return win_projected(go, pick_wins(go, left, right))
}
fn shared_wins_quiet_bound(go: bool, x: i64, a: i64, b: i64) -> tuple<bool, bool, bool> {
    let row = make_fixed(x)
    let left: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(a)]
    let right: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(b)]
    return win_bound(go, pick_wins(go, left, right))
}
test a_quiet_projected_row_is_sampled_by_a_whole_switch {
    assert eval shared_wins_quiet_projected([false, true, _], [7, _, 9], [1], [2]) == [
        (true, false, false), (true, false, true), (false, true, true),
    ]
}
test a_quiet_bound_row_is_sampled_by_a_whole_switch {
    assert eval shared_wins_quiet_bound([false, true, _], [7, _, 9], [1], [2]) == [
        (true, false, false), (true, false, true), (false, true, true),
    ]
}
test a_quiet_row_a_stable_list_keeps_stays_silent {
    assert eval shared_wins_quiet_projected([false, false, _], [7, _, 9], [1], [2]) == [
        (true, false, false), _, (false, true, false),
    ]
}

# TIME-8, CAP-4: a node that schedules a dated wake and has no `stop` of its own is given one that
# finishes its drop log; it reads no input, so it takes no observer.
fn dated_report(q: list<i64, 2>) -> tuple<bool, bool> {
    inject scheduler, clock
    when modified(q) {
        schedule(scheduler, clock.evaluation_time)
        let change = delta_value(q)
        let held: dict<i64, i64> = {0: 8}
        let gone: set<i64> = {1,}
        return (change.updated == held, change.removed == gone)
    }
}
test a_generated_stop_takes_no_observer {
    assert eval dated_report([[5, 6], delta<list<i64, 2>>(updated: {0: 8}, removed: {1,})]) == [(false, false), (true, true)]
}

# TYPE-11, TIME-10, END-8: `modified` alone samples a valid position of a list a reader is given.
fn win_modified(go: bool, q: list<list<rolling_window<i64, 2, 1>, 1>, 2>) -> tuple<bool, bool, bool> {
    when modified(q) {
        let row = q[0]
        return (modified(q[0]), modified(row), go)
    }
}
fn shared_wins_modified(go: bool, x: i64, a: i64, b: i64) -> tuple<bool, bool, bool> {
    let row = make_fixed(x)
    let left: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(a)]
    let right: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(b)]
    return win_modified(go, pick_wins(go, left, right))
}
test modified_alone_samples_a_quiet_bound_row {
    assert eval shared_wins_modified([false, true, _], [7, _, 9], [1], [2]) == [
        (true, true, false), (true, true, true), (true, true, true),
    ]
}
test modified_alone_keeps_a_quiet_row_of_a_stable_list_silent {
    assert eval shared_wins_modified([false, false, _], [7, _, 9], [1], [2]) == [
        (true, true, false), _, (true, true, false),
    ]
}

# A sampled window is modified with no delta (TYPE-11): the delta read stays unavailable.
fn win_sampled(go: bool, q: list<list<rolling_window<i64, 2, 1>, 1>, 2>) -> tuple<bool, bool, bool> {
    when modified(q[0]) {
        let inner = delta_value(q[0]).updated
        let none: dict<i64, i64> = {:}
        return (inner == none, modified(q[0][0]), go)
    }
}
fn shared_wins_sampled(go: bool, x: i64, a: i64, b: i64) -> tuple<bool, bool, bool> {
    let row = make_fixed(x)
    let left: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(a)]
    let right: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(b)]
    return win_sampled(go, pick_wins(go, left, right))
}
test a_quiet_shared_window_is_modified_by_a_whole_switch {
    assert eval shared_wins_sampled([false, true, _], [7, _, 9], [1], [2]) == [
        (true, true, false), (true, true, true), (false, true, true),
    ]
}

# FN-14, END-8, TIME-10: a helper given a bound row reads it as the reader does.
fn win_helper(go: bool, q: list<list<rolling_window<i64, 2, 1>, 1>, 2>) -> tuple<bool, bool, bool> {
    when modified(q) {
        let row = q[0]
        let via: bool = (fn() => modified(row))()
        return (modified(row), via, go)
    }
}
fn win_helper_only(go: bool, q: list<list<rolling_window<i64, 2, 1>, 1>, 2>) -> tuple<bool, bool> {
    when modified(q) {
        let row = q[0]
        let via: bool = (fn() => modified(row))()
        return (via, go)
    }
}
fn shared_wins_helper(go: bool, x: i64, a: i64, b: i64) -> tuple<bool, bool, bool> {
    let row = make_fixed(x)
    let left: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(a)]
    let right: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(b)]
    return win_helper(go, pick_wins(go, left, right))
}
fn shared_wins_helper_only(go: bool, x: i64, a: i64, b: i64) -> tuple<bool, bool> {
    let row = make_fixed(x)
    let left: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(a)]
    let right: list<list<rolling_window<i64, 2, 1>, 1>, 2> = [row, make_fixed(b)]
    return win_helper_only(go, pick_wins(go, left, right))
}
test a_helper_reads_a_quiet_bound_row_as_modified {
    assert eval shared_wins_helper([false, true, _], [7, _, 9], [1], [2]) == [
        (true, true, false), (true, true, true), (true, true, true),
    ]
}
test a_helper_alone_reads_a_quiet_bound_row_as_modified {
    assert eval shared_wins_helper_only([false, true, _], [7, _, 9], [1], [2]) == [
        (true, false), (true, true), (true, true),
    ]
}
test a_helper_reads_a_quiet_row_of_a_stable_list_as_silent {
    assert eval shared_wins_helper_only([false, false, _], [7, _, 9], [1], [2]) == [
        (true, false), _, (true, false),
    ]
}

# ERR-14, END-8: a bound row of a list that is not observed (a growing one) reads plain.
fn changed(q: list<i64>) -> bool {
    when modified(q) {
        let item = q[0]
        return modified(item)
    }
}
test a_local_selector_of_an_unobserved_list_reads_plain {
    assert eval changed([[7]]) == [true]
}

# END-3, END-8, FN-14: a helper reads the delta of a bound row as the reader does, on a quiet bid.
fn held_report(q: list<i64, 2>) -> tuple<bool, bool> {
    when modified(q) {
        let held = q[0]
        let via: bool = (fn() => if modified(held) { delta_value(held) == 8 } else { false })()
        return (modified(held), via)
    }
}
fn shared_held(go: bool, x: i64, vacant: i64, ask: i64) -> tuple<bool, bool> {
    let left: list<i64, 2> = [x, vacant]
    let right: list<i64, 2> = [x, offer_until_zero(ask)]
    return held_report(pick(go, left, right))
}
test a_helper_reads_the_delta_of_a_quiet_bound_row {
    assert eval shared_held([false, true], [8, _], [7], [9, 0]) == [(true, true), (true, true)]
}

# FN-14, ERR-14, END-8: a helper that binds a row of its captured list reads with that list's standing.
fn changed_inside(q: list<i64>) -> bool {
    when modified(q) {
        return (fn() -> bool {
            let item = q[0]
            return modified(item)
        })()
    }
}
test a_helper_binding_a_row_of_an_unobserved_list_reads_plain {
    assert eval changed_inside([[7]]) == [true]
}

# TIME-10, FN-14, END-8: a list captured into a helper keeps the reader's standing.
fn captured_report(q: list<i64, 2>) -> tuple<bool, bool> {
    when modified(q) {
        let via: bool = (fn() -> bool {
            let item = q[0]
            return valid(item) && modified(q[0])
        })()
        return (modified(q[0]), via)
    }
}
fn captured_only(q: list<i64, 2>) -> tuple<bool, bool> {
    when modified(q) {
        let via: bool = (fn() -> bool {
            let item = q[0]
            return modified(item)
        })()
        return (via, true)
    }
}
fn captured_delta(q: list<i64, 2>) -> tuple<bool, bool> {
    when modified(q) {
        let via: bool = (fn() -> bool {
            let item = q[0]
            return if modified(item) { delta_value(item) == 8 } else { false }
        })()
        return (via, true)
    }
}
fn captured_nested(q: list<i64, 2>) -> tuple<bool, bool> {
    when modified(q) {
        let via: bool = (fn() -> bool {
            let item = q[0]
            return (fn() -> bool => modified(item))()
        })()
        return (via, true)
    }
}
fn shared_captured(go: bool, x: i64, vacant: i64, ask: i64) -> tuple<bool, bool> {
    let left: list<i64, 2> = [x, vacant]
    let right: list<i64, 2> = [x, offer_until_zero(ask)]
    return captured_report(pick(go, left, right))
}
fn shared_captured_only(go: bool, x: i64, vacant: i64, ask: i64) -> tuple<bool, bool> {
    let left: list<i64, 2> = [x, vacant]
    let right: list<i64, 2> = [x, offer_until_zero(ask)]
    return captured_only(pick(go, left, right))
}
fn shared_captured_delta(go: bool, x: i64, vacant: i64, ask: i64) -> tuple<bool, bool> {
    let left: list<i64, 2> = [x, vacant]
    let right: list<i64, 2> = [x, offer_until_zero(ask)]
    return captured_delta(pick(go, left, right))
}
fn shared_captured_nested(go: bool, x: i64, vacant: i64, ask: i64) -> tuple<bool, bool> {
    let left: list<i64, 2> = [x, vacant]
    let right: list<i64, 2> = [x, offer_until_zero(ask)]
    return captured_nested(pick(go, left, right))
}
test a_helper_capturing_the_list_reads_a_quiet_position_as_modified {
    assert eval shared_captured([false, true], [8, _], [7], [9, 0]) == [(true, true), (true, true)]
}
test a_helper_alone_capturing_the_list_reads_a_quiet_position_as_modified {
    assert eval shared_captured_only([false, true], [8, _], [7], [9, 0]) == [(true, true), (true, true)]
}
test a_helper_capturing_the_list_reads_the_delta_of_a_quiet_position {
    assert eval shared_captured_delta([false, true], [8, _], [7], [9, 0]) == [(true, true), (true, true)]
}
test a_nested_helper_reads_a_quiet_position_as_modified {
    assert eval shared_captured_nested([false, true], [8, _], [7], [9, 0]) == [(true, true), (true, true)]
}
test a_helper_capturing_a_stable_list_keeps_a_quiet_position_silent {
    assert eval shared_captured_only([false, false], [8, _], [7], [9, 0]) == [(true, true), _]
}

# TIME-3, TIME-10, END-10: a switch between asks that never published wakes the
# subscribed reader, though nothing under the list publishes.
test a_switch_between_unpublished_asks_wakes_the_reader {
    assert eval shared_captured_only([false, true, _], [8, _, _], [_, _, 7], [_, _, 9])
        == [(true, true), (true, true), (false, true)]
}
test a_switch_between_unpublished_asks_is_recorded {
    assert eval shared_bid_rec([false, true, _], [8, _, _], [_, _, 7], [_, _, 9])
        == [delta<list<i64, 2>>(updated: {0: 8}), delta<list<i64, 2>>(updated: {0: 8}),
            delta<list<i64, 2>>(updated: {1: 9})]
}
test a_repeated_designation_stays_silent {
    assert eval shared_captured_only([false, false, _], [8, _, _], [_, _, 7], [_, _, 9])
        == [(true, true), _, (false, true)]
}

# TIME-3, END-4: a switch from a valid list to one with nothing valid is a loss.
# It wakes the reader once, with no tick, and a handler that requires the list
# does not run for it.
fn count_wakes(q: list<i64, 2>) -> i64 {
    state n: i64 = 0
    when {
        n += 1
        if valid(q) && modified(q) {
            let change = delta_value(q)
        }
        return n
    }
}
fn count_wakes_beside(q: list<i64, 2>, other: i64) -> i64 {
    state n: i64 = 0
    when valid(other) {
        n += 1
        if valid(q) && modified(q) {
            let change = delta_value(q)
        }
        return n
    }
}
fn invalid_one(go: bool, a: list<i64, 2>, b: list<i64, 2>) -> i64 => count_wakes(pick(go, a, b))
fn invalid_two(go: bool, a: list<i64, 2>, b: list<i64, 2>, other: i64) -> i64 => count_wakes_beside(pick(go, a, b), other)
test a_switch_to_nothing_valid_does_not_wake {
    assert eval invalid_one([false, true], [[8, 9], _], [_, _]) == [1, _]
}
test a_switch_to_nothing_valid_is_a_loss_beside_another_input {
    assert eval invalid_two([false, true], [[8, 9], _], [_, _], [1, _]) == [1, 2]
}
test a_switch_to_nothing_valid_then_valid_wakes {
    assert eval invalid_two([false, true, _], [[8, 9], _, _], [_, _, delta<list<i64, 2>>(updated: {0: 5})], [1, _, _]) == [1, 2, 3]
}

# TIME-3, TIME-10, END-10: hgraph would schedule a reader at start for an active
# observer; before any designation it publishes nothing.
fn count_open(q: list<i64, 2>) -> i64 {
    state n: i64 = 0
    when valid([]) {
        n += 1
        if valid(q) && modified(q) {
            let change = delta_value(q)
        }
        return n
    }
}
fn invalid_open(go: bool, a: list<i64, 2>, b: list<i64, 2>) -> i64 => count_open(pick(go, a, b))
test startup_before_a_designation_adds_no_evaluation {
    assert eval invalid_open([_, true], [[8, 9], _], [[5, 6], _]) == [_, 1]
}
test a_first_designation_at_start_wakes_once {
    assert eval invalid_open([false, _], [[8, 9], _], [[5, 6], _]) == [1, _]
}


# TIME-3, TIME-10, TYPE-16e.1: what a reader of a switch between quiet lists
# sees: once, however it reads, and only where something wakes it.
fn quiet_report(q: list<i64, 2>) -> tuple<bool, bool> {
    when modified(q) {
        let change = delta_value(q)
        let held: dict<i64, i64> = {0: 8}
        let gone: set<i64> = []
        return (change.updated == held, change.removed == gone)
    }
}
fn passive_report(step: bool, q: list<i64, 2>) -> tuple<bool, bool> {
    when modified(step) && valid(q) {
        if modified(q) {
            let change = delta_value(q)
            let held: dict<i64, i64> = {0: 8}
            return (step, change.updated == held)
        }
        return (step, false)
    }
}
fn checked_report(q: list<i64, 2>) -> tuple<bool, bool> {
    when modified(q) {
        let read: result<delta<list<i64, 2>>, error> = delta_value(q)
        return (is_ok(read), true)
    }
}
fn counted(q: list<i64, 2>) -> i64 {
    state n: i64 = 0
    when modified(q) {
        let change = delta_value(q)
        n += 1
        return n
    }
}
fn toggled(on: bool, q: list<i64, 2>) -> bool {
    when modified(on) {
        if on { activate(q) } else { passivate(q) }
    }
    when modified(q) {
        let change = delta_value(q)
        return true
    }
}
fn quiet(go: bool, x: i64, vacant: i64, ask: i64) -> tuple<bool, bool> {
    let left: list<i64, 2> = [x, vacant]
    let right: list<i64, 2> = [x, offer_until_zero(ask)]
    return quiet_report(pick(go, left, right))
}
fn quiet_rec(go: bool, x: i64, vacant: i64, ask: i64) -> list<i64, 2> {
    let left: list<i64, 2> = [x, vacant]
    let right: list<i64, 2> = [x, offer_until_zero(ask)]
    return pick(go, left, right)
}
fn quiet_passive(step: bool, go: bool, x: i64, vacant: i64, ask: i64) -> tuple<bool, bool> {
    let left: list<i64, 2> = [x, vacant]
    let right: list<i64, 2> = [x, offer_until_zero(ask)]
    return passive_report(step, pick(go, left, right))
}
fn quiet_checked(go: bool, x: i64, vacant: i64, ask: i64) -> tuple<bool, bool> {
    let left: list<i64, 2> = [x, vacant]
    let right: list<i64, 2> = [x, offer_until_zero(ask)]
    return checked_report(pick(go, left, right))
}
fn quiet_counted(go: bool, x: i64, vacant: i64, ask: i64) -> i64 {
    let left: list<i64, 2> = [x, vacant]
    let right: list<i64, 2> = [x, offer_until_zero(ask)]
    return counted(pick(go, left, right))
}
fn quiet_toggled(on: bool, go: bool, x: i64, vacant: i64, ask: i64) -> bool {
    let left: list<i64, 2> = [x, vacant]
    let right: list<i64, 2> = [x, offer_until_zero(ask)]
    return toggled(on, pick(go, left, right))
}
test a_repeat_records_nothing {
    assert eval quiet_rec([false, false, _], [8, _, _], [_, _, 7], [_, _, 9])
        == [delta<list<i64, 2>>(updated: {0: 8}), _, delta<list<i64, 2>>(updated: {1: 7})]
}
test a_first_selection_of_quiet_held_positions_samples_once {
    assert eval quiet([_, true, _], [8, _, _], [_, _, _], [_, _, _]) == [_, (true, true), _]
}
test a_first_selection_of_quiet_held_positions_is_recorded {
    assert eval quiet_rec([_, true, _], [8, _, _], [_, _, _], [_, _, _])
        == [_, delta<list<i64, 2>>(updated: {0: 8}), _]
}
test a_passive_reader_is_not_woken_by_a_switch {
    assert eval quiet_passive([true, _, _], [false, true, _], [8, _, _], [_, _, _], [_, _, _])
        == [(true, true), _, _]
}
test a_passive_reader_woken_in_the_switch_cycle_samples {
    assert eval quiet_passive([true, false, _], [false, true, _], [8, _, _], [_, _, _], [_, _, _])
        == [(true, true), (false, true), _]
}
test a_checked_read_samples_the_switch {
    assert eval quiet_checked([false, true], [8, _], [_, _], [_, _]) == [(true, true), (true, true)]
}
test a_switch_with_a_simultaneous_tick_wakes_once {
    assert eval quiet_counted([false, true, _], [8, _, _], [_, _, _], [_, 9, _]) == [1, 2, _]
}
test a_passivated_reader_is_not_woken_by_a_switch {
    assert eval quiet_toggled([false, _, _], [false, true, _], [8, _, _], [_, _, _], [_, _, _])
        == [true, _, _]
}
"#;

/// TIME-10, TYPE-16, END-3: a position moved to another producer holds no
/// removal the reader never had, and one that kept its producer keeps its own.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn list_whole_selection_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("list-whole-selection");
    let file = write(&root, "probe.list_whole_selection.hgl", SOURCE);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 75 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
