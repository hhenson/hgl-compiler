//! TIME-10, IDX-6, END-10 (#2170) on the native hgraph target. A selector
//! must run when its key loses validity, including through a nested read.

use super::{hgl_in, scratch, sdk_named, text, write};

const SOURCE: &str = r#"module demo.dictionary_selection

fn price(book: dict<i64, i64>, route: dict<i64, i64>) -> i64 => book[route[1]]

fn status(step: i64, ref x: i64) -> tuple<bool, bool> {
    when modified(step) && valid(step) { return (valid(x), modified(x)) }
}

fn watch(step: i64, book: dict<i64, i64>, route: dict<i64, i64>) -> tuple<bool, bool> =>
    status(step, book[route[1]])

test disconnect_and_recover {
    assert eval price([{0: 7}, {0: 8}, {0: 9}, _], [{1: 0}, {:}, _, {1: 0}]) == [7, _, _, 9]
    assert eval price([{0: 7}], [{1: 0}, {:}, _, {1: 0}]) == [7, _, _, 7]
}

# A passive ref sees the empty designation once. A valid unmatched key
# keeps it empty but resumes watching for the entry.
test empty_selection {
    assert eval watch([0, 1, 2, 3], [{0: 7}], [{1: 0}, {:}, {1: 2}, {1: 0}]) ==
        [(true, true), (true, true), (true, false), (true, true)]
    assert eval watch([0, 1, 2], [{0: 7}, {0: 8}, _], [_, _, {1: 0}]) ==
        [(true, true), (true, false), (true, true)]
    assert eval price([{0: 7}, _, _, {2: 9}], [{1: 0}, {:}, {1: 2}, _]) == [7, _, _, 9]
}

fn key(on: bool) -> i64 {
    inject out
    when {
        if on { return 0 }
        invalidate(out)
    }
}

fn activity(x: i64) -> tuple<bool, bool> {
    when valid([]) { return (valid(x), modified(x)) }
}

fn observe(book: dict<i64, i64>, on: bool) -> tuple<bool, bool> =>
    activity(book[key(on)])

# An ordinary reader wakes once without a tick on loss, then samples
# the held price on recovery.
test invalidated_key {
    assert eval observe([{0: 7}, _, {0: 8}, _], [true, false, _, true]) ==
        [(true, true), (false, false), _, (true, true)]
}

# TIME-10, FN-16, END-10: sample a live child, let it expire, then
# designate a missing entry twice. Only the first write wakes the follower.
fn choose(step: i64, ref sampled: i64, book: dict<i64, i64>) -> ref i64 {
    when modified(step) && valid(step) {
        if step == 1 { return sampled }
        return book[2]
    }
}

fn changed(ref x: i64) -> bool {
    when valid([]) { return modified(x) }
}

fn after_expiry(step: i64, book: dict<i64, i64>) -> bool =>
    changed(choose(step, book[1], book))

test withdraw_once_after_expiry {
    assert eval after_expiry([1, _, 2, 3], [{1: 7}, {:}, _, _]) == [true, _, true, _]
}
"#;

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn dictionary_selection_recovers_after_key_loss() {
    if !sdk_named() {
        return;
    }
    let root = scratch("dictionary-selection");
    let file = write(&root, "demo.dictionary_selection.hgl", SOURCE);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 4 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// TIME-7 (#2227): nothing of a removed entry shows when its key returns.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_restored_entry_holds_only_what_is_set_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("restored-entries");
    let program = include_str!("../fixtures/demo.restored_entries.hgl");
    let file = write(&root, "restored_entries.hgl", program);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    let passed = "executable cases: 11 passed, 0 failed, 0 not run";
    assert!(stdout.contains(passed), "{stdout}{}", text(&output.stderr));
}
