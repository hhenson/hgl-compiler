//! CTRL-2, TYPE-16, END-3: on branch entry (sampled rebind), a list reader
//! reports the held state from nothing instead of the producer's prior
//! removals or size delta (hgl-compiler#1494).

use super::{hgl_in, scratch, sdk_named, text, write};

/// Cases covering the `#1494` repro, the five paired `hgl_core#651` cases,
/// passive bindings joining while vacant positions drop or empty, sparse
/// forwarding, nested lists, struct and tuple fields, lists of windows,
/// `ref` rebinding, and deferred map children.
const SOURCE: &str = r#"module probe.list_branch_entry

fn size(readings: list<i64>) -> i64? {
    when modified(readings) { return delta_value(readings).size_modified }
}

fn read_size(values: list<i64>) -> i64? {
    when modified(values) { return delta_value(values).size_modified }
}

fn gated_size(open: bool, values: list<i64>) -> i64? {
    if open { read_size(values) }
}

test a_branch_list_delta_carries_the_held_size {
    assert eval gated_size(
        open: [false, _, true],
        values: [[10, 20], delta<list<i64>>(updated: [1: 21]), _],
    ) == [_, _, 2]
}

fn branch_list_size(open: bool, values: list<i64>) -> i64? {
    if open { size(values) }
}

test a_branch_reads_the_held_list_size {
    assert eval branch_list_size(
        open: [false, _, true],
        values: [[10, 20], delta<list<i64>>(updated: {1: 21}), _],
    ) == [_, _, 2]
    assert eval branch_list_size(
        open: [false, true, true],
        values: [[10, 20], delta<list<i64>>(updated: {1: 21}), [11, 22]],
    ) == [_, 2, null]
}

test a_branch_samples_the_length_of_a_sparse_list {
    assert eval branch_list_size(
        open: [false, true, false, true],
        values: [delta<list<i64>>(updated: {1: 8}, size_modified: 4), _, _, _],
    ) == [_, 4, _, 4]
}

test a_branch_distinguishes_an_empty_sample_from_a_shrink_to_zero {
    assert eval branch_list_size(
        open: [false, true, _, _],
        values: [[10, 20], [], [10], []],
    ) == [_, null, 1, 0]
}

fn list_readers(direct: list<i64>, selected: list<i64>) -> tuple<bool, bool, bool, bool> {
    when modified(selected) {
        let a = delta_value(direct)
        let b = delta_value(selected)
        let lost: set<i64> = {1,}
        let none: set<i64> = []
        let held: dict<i64, i64> = {0: 10}
        return (a.removed == lost, b.removed == none, a.updated == held, b.updated == held)
    }
}

fn compare_list_readers(open: bool, values: list<i64>) -> tuple<bool, bool, bool, bool> {
    let selected = if open { values }
    return list_readers(values, selected)
}

test only_the_continuing_list_reader_sees_a_removal_on_entry {
    assert eval compare_list_readers(
        open: [false, true, _],
        values: [[10, 20], delta<list<i64>>(removed: {1,}), [10]],
    ) == [_, (true, true, false, true), (true, false, true, true)]
}

fn fixed_list_dropped_one(values: list<i64, 2>) -> bool {
    when modified(values) { return delta_value(values).removed == {1,} }
}

fn branch_fixed_list_loss(open: bool, values: list<i64, 2>) -> bool {
    if open { fixed_list_dropped_one(values) }
}

test a_fixed_list_sample_has_no_earlier_position_to_remove {
    assert eval branch_fixed_list_loss(
        open: [false, true, _, _],
        values: [[10, 20], delta<list<i64, 2>>(removed: {1,}), [10, 21], delta<list<i64, 2>>(removed: {1,})],
    ) == [_, false, false, true]
}

fn observe(pulse: bool, direct: list<i64>, selected: list<i64>) -> tuple<bool, bool, bool> {
    when modified(pulse) {
        let b = delta_value(selected)
        let a = delta_value(direct)
        let dropped: set<i64> = {2, 3}
        let held: dict<i64, i64> = {1: 8}
        return (a.removed == dropped, b.removed == dropped, b.updated == held)
    }
}

fn seen(pulse: bool, open: bool, xs: list<i64>) -> tuple<bool, bool, bool> {
    let selected = if open { xs }
    return observe(pulse, xs, selected)
}

test a_passive_binding_joins_as_two_vacant_positions_leave {
    assert eval seen(
        pulse: [_, _, true],
        open: [false, _, true],
        xs: [delta<list<i64>>(updated: {1: 8}, size_modified: 4), _, delta<list<i64>>(size_modified: -2)],
    ) == [_, _, (true, false, true)]
}

test a_passive_binding_joins_before_the_same_first_read {
    assert eval seen(
        pulse: [_, _, true],
        open: [false, true, _],
        xs: [delta<list<i64>>(updated: {1: 8}, size_modified: 4), _, delta<list<i64>>(size_modified: -2)],
    ) == [_, _, (true, true, false)]
}

fn observe_empty(pulse: bool, direct: list<i64>, selected: list<i64>) -> tuple<i64?, i64?, bool, bool> {
    when modified(pulse) {
        let b = delta_value(selected)
        let a = delta_value(direct)
        let all_four: set<i64> = {0, 1, 2, 3}
        let none: set<i64> = []
        return (a.size_modified, b.size_modified, a.removed == all_four, b.removed == none)
    }
}

fn seen_empty(pulse: bool, open: bool, xs: list<i64>) -> tuple<i64?, i64?, bool, bool> {
    let selected = if open { xs }
    return observe_empty(pulse, xs, selected)
}

test vacancies_cleared_to_empty_distinguish_entry_time {
    assert eval seen_empty(
        pulse: [_, _, true],
        open: [false, _, true],
        xs: [delta<list<i64>>(size_modified: 4), _, []],
    ) == [_, _, (0, null, true, true)]
    assert eval seen_empty(
        pulse: [_, _, true],
        open: [false, true, _],
        xs: [delta<list<i64>>(size_modified: 4), _, []],
    ) == [_, _, (0, 0, true, false)]
}

fn vacant_then_fill_size(open: bool, xs: list<i64>) -> i64? {
    let selected = if open { xs }
    return read_size(selected)
}

test vacant_list_filled_after_entry_has_no_size_change {
    assert eval vacant_then_fill_size(
        open: [false, true, _],
        xs: [delta<list<i64>>(size_modified: 4), _, delta<list<i64>>(updated: {1: 8})],
    ) == [_, _, null]
}

fn read_branch_growing_list_delta(values: list<i64>) -> list<i64> {
    when modified(values) { return delta_value(values) }
}

fn branch_growing_list_delta(open: bool, values: list<i64>) -> list<i64> {
    if open { read_branch_growing_list_delta(values) }
}

test forwarded_sparse_list_preserves_trailing_vacancies {
    assert eval branch_growing_list_delta(
        open: [false, true],
        values: [delta<list<i64>>(updated: {1: 8}, size_modified: 4), _],
    ) == [_, delta<list<i64>>(updated: {1: 8}, size_modified: 4)]
    assert eval branch_growing_list_delta(
        open: [false, true],
        values: [[10, 20], delta<list<i64>>(removed: {1,})],
    ) == [_, delta<list<i64>>(updated: {0: 10}, size_modified: 2)]
}

fn read_size_checked(values: list<i64>) -> tuple<bool, i64?, bool> {
    when modified(values) {
        let d = delta_value(values)
        let none: set<i64> = []
        return (d.size_modified != null, d.size_modified, d.removed == none)
    }
}

fn branch_size_checked(open: bool, values: list<i64>) -> tuple<bool, i64?, bool> {
    if open { read_size_checked(values) }
}

test clear_without_shrink_and_shrink_without_write {
    assert eval branch_size_checked(
        open: [false, true],
        values: [[10, 20], delta<list<i64>>(removed: {1,})],
    ) == [_, (true, 2, true)]
    assert eval branch_size_checked(
        open: [false, true],
        values: [[10, 20], delta<list<i64>>(size_modified: 1)],
    ) == [_, (true, 1, true)]
    assert eval branch_size_checked(
        open: [false, true],
        values: [[10, 20], []],
    ) == [_, (false, null, true)]
    assert eval branch_size_checked(
        open: [false, true],
        values: [[10, 20], delta<list<i64>>(updated: {1: 21}, removed: {0,})],
    ) == [_, (true, 2, true)]
}

fn nested_info(rows: list<list<i64>>) -> tuple<i64?, i64?, bool> {
    when modified(rows) {
        let d = delta_value(rows)
        let inner = d.updated[0]
        let none: set<i64> = []
        return (d.size_modified, inner.size_modified, inner.removed == none)
    }
}

fn branch_nested_info(open: bool, rows: list<list<i64>>) -> tuple<i64?, i64?, bool> {
    if open { nested_info(rows) }
}

fn nested_child_info(rows: list<list<i64>>) -> tuple<i64?, bool> {
    when modified(rows) {
        if modified(rows[0]) {
            let inner = delta_value(rows[0])
            let none: set<i64> = []
            return (inner.size_modified, inner.removed == none)
        }
    }
}

fn branch_nested_child_info(open: bool, rows: list<list<i64>>) -> tuple<i64?, bool> {
    if open { nested_child_info(rows) }
}

test nested_list_entry_reports_inner_size_and_no_removals {
    assert eval branch_nested_info(
        open: [false, true, _],
        rows: [
            [[10, 20]],
            delta<list<list<i64>>>(updated: {0: delta<list<i64>>(updated: {1: 21})}),
            delta<list<list<i64>>>(updated: {0: delta<list<i64>>(updated: {1: 22})}),
        ],
    ) == [_, (1, 2, true), (null, null, true)]
    assert eval branch_nested_info(
        open: [false, true],
        rows: [[[10, 20]], delta<list<list<i64>>>(updated: {0: delta<list<i64>>(removed: {1,})})],
    ) == [_, (1, 2, true)]
    assert eval branch_nested_info(
        open: [false, true],
        rows: [[[10, 20]], delta<list<list<i64>>>(updated: {0: delta<list<i64>>(removed: {0, 1}, size_modified: 0)})],
    ) == [_, (1, null, true)]
    assert eval branch_nested_child_info(
        open: [false, true],
        rows: [[[10, 20]], delta<list<list<i64>>>(updated: {0: delta<list<i64>>(removed: {1,})})],
    ) == [_, (2, true)]
}

struct Box {
    xs: list<i64>
    y: i64
}

fn box_info(b: Box) -> tuple<i64?, bool> {
    when modified(b) {
        let d = delta_value(b).xs
        let none: set<i64> = []
        return (d.size_modified, d.removed == none)
    }
}

fn branch_box_info(open: bool, b: Box) -> tuple<i64?, bool> {
    if open { box_info(b) }
}

fn box_child_info(b: Box) -> tuple<i64?, bool> {
    when modified(b) {
        if modified(b.xs) {
            let d = delta_value(b.xs)
            let none: set<i64> = []
            return (d.size_modified, d.removed == none)
        }
    }
}

fn branch_box_child_info(open: bool, b: Box) -> tuple<i64?, bool> {
    if open { box_child_info(b) }
}

test struct_holding_list_entry {
    assert eval branch_box_info(
        open: [false, true],
        b: [Box(xs: [10, 20], y: 1), delta<Box>(xs: delta<list<i64>>(updated: {1: 21}))],
    ) == [_, (2, true)]
    assert eval branch_box_info(
        open: [false, true],
        b: [Box(xs: [10, 20], y: 1), delta<Box>(xs: delta<list<i64>>(removed: {1,}))],
    ) == [_, (2, true)]
    assert eval branch_box_info(
        open: [false, true],
        b: [Box(xs: [10, 20], y: 1), delta<Box>(y: 2)],
    ) == [_, (2, true)]
    assert eval branch_box_child_info(
        open: [false, true],
        b: [Box(xs: [10, 20], y: 1), delta<Box>(xs: delta<list<i64>>(removed: {1,}))],
    ) == [_, (2, true)]
}

fn tuple_info(t: tuple<list<i64>, i64>) -> tuple<i64?, bool> {
    when modified(t) {
        let td = delta_value(t)
        let d = td.updated[0]
        let none: set<i64> = []
        if d != null {
            return (d.size_modified, d.removed == none)
        }
        return (null, false)
    }
}

fn branch_tuple_info(open: bool, t: tuple<list<i64>, i64>) -> tuple<i64?, bool> {
    if open { tuple_info(t) }
}

test tuple_holding_list_entry {
    assert eval branch_tuple_info(
        open: [false, true],
        t: [([10, 20], 1), (delta<list<i64>>(removed: {1,}), null)],
    ) == [_, (2, true)]
}

fn write_win_list(x: i64) -> list<rolling_window<i64, 3, 1>> {
    when modified(x) {
        if x == 1 {
            return delta<list<rolling_window<i64, 3, 1>>>(updated: {0: 10}, size_modified: 3)
        }
        return delta<list<rolling_window<i64, 3, 1>>>(updated: {0: x})
    }
}

fn win_list_info(ws: list<rolling_window<i64, 3, 1>>) -> tuple<i64?, bool> {
    when modified(ws) {
        let d = delta_value(ws)
        let none: dict<i64, i64> = []
        return (d.size_modified, d.updated == none)
    }
}

fn branch_win_list(open: bool, x: i64) -> tuple<i64?, bool> {
    let ws = write_win_list(x)
    if open { win_list_info(ws) }
}

test win_list_entry_reports_size_without_arrival {
    assert eval branch_win_list(
        open: [false, true, _],
        x: [1, 2, 3],
    ) == [_, (3, true), (null, false)]
}

fn pick_list(sel: i64, a: list<i64>, b: list<i64>) -> ref list<i64> {
    when modified(sel) {
        if sel == 1 { return a }
        if sel == 2 { return b }
    }
}

fn list_detail(xs: list<i64>) -> tuple<i64?, bool, bool> {
    when modified(xs) {
        let d = delta_value(xs)
        let none: set<i64> = []
        return (d.size_modified, d.removed == none, d.updated == {0: 10})
    }
}

fn ref_list_info(sel: i64, a: list<i64>, b: list<i64>) -> tuple<i64?, bool, bool> {
    let chosen = pick_list(sel, a, b)
    return list_detail(chosen)
}

test ref_list_rebind_samples {
    assert eval ref_list_info(
        sel: [_, 1, 2],
        a: [[10, 20], delta<list<i64>>(removed: {1,}), _],
        b: [[30], _, delta<list<i64>>(updated: {0: 10})],
    ) == [_, (2, true, true), (1, true, true)]
}

fn map_child_delta(key: str, entry: i64, xs: list<i64>) -> tuple<i64?, bool> {
    when modified(xs) {
        let d = delta_value(xs)
        let none: set<i64> = []
        return (d.size_modified, d.removed == none)
    }
}

fn map_over_dict(keys: dict<str, i64>, xs: list<i64>) -> dict<str, tuple<i64?, bool>> =>
    map(map_child_delta, keys, xs)

test map_second_key_samples_list {
    assert eval map_over_dict(
        keys: [{"a": 1}, {"a": 1, "b": 2}],
        xs: [[10, 20], []],
    ) == [{"a": (2, true)}, {"a": (0, false), "b": (null, true)}]
    assert eval map_over_dict(
        keys: [{"a": 1}, {"a": 1, "b": 2}],
        xs: [[10, 20], delta<list<i64>>(updated: {1: 21})],
    ) == [{"a": (2, true)}, {"a": (null, true), "b": (2, true)}]
}

fn key_once(key: i64, v: i64) -> i64 {
    when valid(key) { return key }
}

fn map_forwarded_positions(open: bool, values: list<i64>) -> list<i64> {
    let forwarded = if open { read_branch_growing_list_delta(values) }
    return map(key_once, forwarded)
}

test mapped_forwarded_sparse_list_keeps_vacant_positions {
    assert eval map_forwarded_positions(
        open: [false, true],
        values: [delta<list<i64>>(updated: {1: 8}, size_modified: 4), _],
    ) == [_, [0, 1, 2, 3]]
    assert eval map_forwarded_positions(
        open: [false, true],
        values: [[10, 20], delta<list<i64>>(removed: {1,})],
    ) == [_, [0, 1]]
}
"#;

/// CTRL-2, TYPE-16, END-3: sampled rebind of growing and fixed lists reports
/// held nonzero size and omits prior removals, while continuing readers keep
/// the producer's delta.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn list_branch_entry_deltas_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("list-branch-entry");
    let file = write(&root, "probe.list_branch_entry.hgl", SOURCE);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 19 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
