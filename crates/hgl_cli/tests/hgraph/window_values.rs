//! Compiler integration for reads of a window's held value on the hgraph SDK.

use super::{hgl_in, scratch, sdk_named, text, write};

/// TYPE-11 and FN-12: a value candidate of a graph-level operator takes
/// a window's connection as the `list<V>` it holds, and the call is
/// lifted over the window (#997). The written and the inferred generic
/// call publish alike; nothing is published before the window is
/// `all_valid` (its minimum), and an arrival past its maximum evicts
/// the oldest held value: `[_,5,5,9]`, as the issue's case has it.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_rolling_window_payload_reaches_an_operator_value_candidate_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("window_payload");
    let file = write(
        &root,
        "src/audit/window.hgl",
        concat!(
            "module audit.window\n",
            "operator most_recent<T>(w:list<T>) -> T\n",
            "impl const fn most_recent(w:list<i64>) -> i64 => w[0]\n",
            "fn written(w:rolling_window<i64,3,2>) -> i64 => most_recent<i64>(w)\n",
            "fn inferred(w:rolling_window<i64,3,2>) -> i64 => most_recent(w)\n",
            "fn ticks(x:i64) -> rolling_window<i64,3,2> { when { return x } }\n",
            "fn via_call(x:i64) -> i64 => written(ticks(x))\n",
            "test read_written { assert eval written([5,9,11,13]) == [_,5,5,9] }\n",
            "test read_inferred { assert eval inferred([5,9,11,13]) == [_,5,5,9] }\n",
            "test read_via_call { assert eval via_call([5,9,11,13]) == [_,5,5,9] }\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert_eq!(
        stdout,
        "passed   executable  audit.window::read_written\n\
         passed   executable  audit.window::read_inferred\n\
         passed   executable  audit.window::read_via_call\n\
         rejection cases: 0 passed, 0 failed\n\
         executable cases: 3 passed, 0 failed, 0 not run\n"
    );
}

/// TYPE-11, ERR-14: a direct index of a window's value, `readings[0]`
/// in a hook, reads the ordinary `list<V>` the window read gives, oldest
/// first, no child of the endpoint (#899). The indexed read publishes
/// once the window is `all_valid`, and an arrival past its maximum
/// evicts the oldest held value: `[_, 3, 4]`, as the issue's case has
/// it.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_direct_window_value_index_reads_the_held_list_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("window_index");
    let file = write(
        &root,
        "src/audit/window_index.hgl",
        concat!(
            "module audit.window_index\n",
            "fn oldest(readings: rolling_window<i64, 2>) -> i64 {\n",
            "    when {\n",
            "        if all_valid(readings) { return readings[0] }\n",
            "    }\n",
            "}\n",
            "test reads_the_oldest_held_value {\n",
            "    assert eval oldest(readings: [3, 4, 5]) == [_, 3, 4]\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert_eq!(
        stdout,
        "passed   executable  audit.window_index::reads_the_oldest_held_value\n\
         rejection cases: 0 passed, 0 failed\n\
         executable cases: 1 passed, 0 failed, 0 not run\n"
    );
}
