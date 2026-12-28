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

/// GEN-5c condition 6, FN-12: a value function takes the window that an
/// operator's call gives as the list it holds, the window declared, written in
/// the call or decided by the argument (#4071). Nothing is published before
/// the window holds three.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_value_function_reads_the_window_an_operator_gives_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("window_output");
    let file = write(
        &root,
        "src/audit/window_output.hgl",
        concat!(
            "module audit.window_output\n",
            "operator recent<V>(value: V) -> rolling_window<V, 3>\n",
            "impl fn recent<V>(value: V) -> rolling_window<V, 3> { when { return value } }\n",
            "operator same<T>(value: T) -> T\n",
            "impl fn same<T>(value: T) -> T => value\n",
            "operator made<T, V, O>(value: V) -> O requires O in {T, result<T, error>}\n",
            "impl fn made(value: f64) -> rolling_window<f64, 3> { when { return value } }\n",
            "const fn total(prices: list<f64>) -> f64 => prices[0] + prices[1] + prices[2]\n",
            "const fn size(prices: list<f64>?) -> i64 => if prices == null { 0 } else { len(prices) }\n",
            "fn declared(price: f64) -> f64 => total(recent(price))\n",
            "fn written(price: f64) -> f64 => total(made<rolling_window<f64, 3>>(price))\n",
            "fn nullable(price: f64) -> i64 => size(same(recent(price)))\n",
            "test reads_declared { assert eval declared([1.0, 2.0, 3.0, 7.0]) == [_, _, 6.0, 12.0] }\n",
            "test reads_written { assert eval written([1.0, 2.0, 3.0, 7.0]) == [_, _, 6.0, 12.0] }\n",
            "test reads_nullable { assert eval nullable([1.0, 2.0, 3.0, 7.0]) == [_, _, 3, 3] }\n",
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
        "passed   executable  audit.window_output::reads_declared\n\
         passed   executable  audit.window_output::reads_written\n\
         passed   executable  audit.window_output::reads_nullable\n\
         rejection cases: 0 passed, 0 failed\n\
         executable cases: 3 passed, 0 failed, 0 not run\n"
    );
}
