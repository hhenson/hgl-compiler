//! TIME-9, core's END-6: `last_modified(out)` is "not moved by the writes of the
//! evaluation that reads it", for each way the target writes a node's result
//! (hgl-compiler#2025). Run through the C++ emitter and the native runtime.

use super::{hgl_in, scratch, sdk_named, text, write};

const SOURCE: &str = r#"module review.own_tick

struct Quote {
    bid: i64
    ask: i64
}

fn raised(step: i64) -> i64 {
    inject out
    when {
        out = step
        if valid(out) { out = out + 1 }
    }
}

fn stamp(step: i64) -> bool {
    inject out
    when {
        let before = last_modified(out)
        out = true
        return last_modified(out) == before
    }
}

test the_specifications_example {
    assert eval raised(step: [1, 2]) == [2, 3]
    assert eval stamp(step: [1, 2]) == [true, true]
}

# A later handler, and its condition, read it as the first does. It is the time
# of the last change before the evaluation, and null where the result is not
# valid (END-6).
fn told(step: i64) -> i64 {
    inject out, clock
    cache changed: datetime? = null
    when {
        if last_modified(out) != changed { return -1 }
        if step == 0 { invalidate(out) } else { out = step }
        if last_modified(out) != changed { return -2 }
    }
    when last_modified(out) == changed {
        changed = if step == 0 { null } else { clock.evaluation_time }
    }
}

test a_later_handler_reads_the_same {
    assert eval told(step: [1, 2, 0, 0, 3]) == [1, 2, _, _, 3]
}

# A struct whose field is written, and a dictionary whose writes are staged.
fn quoted(step: i64) -> Quote {
    inject out, clock
    cache changed: datetime? = null
    when {
        out.bid = step
        if last_modified(out) == changed { out.ask = step }
        changed = clock.evaluation_time
    }
}

fn nested(step: i64) -> dict<i64, set<i64>> {
    inject out, clock
    cache changed: datetime? = null
    when {
        out = delta<dict<i64, set<i64>>>(updated: [1: delta<set<i64>>(added: [step])])
        if last_modified(out) != changed { return {:} }
        out = delta<dict<i64, set<i64>>>(updated: [2: delta<set<i64>>(added: [step])])
        changed = clock.evaluation_time
    }
}

test a_part_and_a_staged_write_do_not_move_it {
    assert eval quoted(step: [1, 2]) == [Quote(bid: 1, ask: 1), Quote(bid: 2, ask: 2)]
    assert eval nested(step: [1, 2]) == [
        [1: [1], 2: [1]],
        delta<dict<i64, set<i64>>>(updated: [1: delta<set<i64>>(added: [2]), 2: delta<set<i64>>(added: [2])]),
    ]
}

# FN-16: a designation is a write of a `ref` result.
fn chosen(step: i64, low: i64, high: i64) -> ref i64 {
    inject out
    when modified(step) {
        let before = last_modified(out)
        out = low
        if last_modified(out) == before { out = high }
    }
}

fn seen(x: i64) -> i64 { when { return x } }
fn see(step: i64, low: i64, high: i64) -> i64 => seen(chosen(step, low, high))

test a_designation_does_not_move_it {
    assert eval see(step: [1], low: [7], high: [8]) == [8]
}
"#;

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_nodes_own_writes_do_not_move_its_last_change_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("own-tick");
    let file = write(&root, "review.own_tick.hgl", SOURCE);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 4 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
