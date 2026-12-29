//! Compiler integration for reads of a window's held value on the hgraph SDK.

use super::graph_control::run_two_sdk_cases;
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

/// GEN-5c, GEN-2b: a generic candidate that the written type of an untyped
/// binding selects makes the window of that size, in a generic caller too:
/// the mean waits for three prices, and a fourth evicts the first.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_window_converted_in_an_untyped_binding_holds_its_prices_on_the_sdk() {
    let _ = run_two_sdk_cases(
        "window_conversion",
        "src/audit/conversion.hgl",
        concat!(
            "module audit.conversion\n",
            "impl fn convert<T, Max, Min>(value: T) -> rolling_window<T, Max, Min> {\n",
            "    when { return value }\n",
            "}\n",
            "const fn mean(prices: list<f64>) -> f64 => (prices[0] + prices[1] + prices[2]) / 3.0\n",
            "fn bound(price: f64) -> f64 {\n",
            "    let window = convert<rolling_window<f64, 3>>(price)\n",
            "    return mean(window)\n",
            "}\n",
            "fn counted<T>(price: T) -> i64 {\n",
            "    let window = convert<rolling_window<T, 3>>(price)\n",
            "    return len(window)\n",
            "}\n",
            "fn count(price: f64) -> i64 => counted(price)\n",
            "test read_bound { assert eval bound([1.0, 2.0, 3.0, 7.0]) == [_, _, 2.0, 4.0] }\n",
            "test read_count { assert eval count([1.0, 2.0, 3.0, 7.0]) == [_, _, 3, 3] }\n",
        ),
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

/// FN-12, TYPE-11, END-9: the same two-pass reader sees partial, wrapped
/// and expiring windows. The oldest member makes order observable.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_window_reader_can_scan_twice_and_index_on_the_sdk() {
    let _ = run_two_sdk_cases(
        "window_scans",
        "src/audit/scans.hgl",
        "module audit.scans
const fn total(xs: list<i64>) -> i64 {
    var sum: i64 = 0
    for x in xs { sum += x }
    return sum
}
const fn score(xs: list<i64>) -> i64 {
    var sum = total(xs)
    for x in xs { sum += x }
    return sum + xs[0] + len(xs)
}
fn count(w: rolling_window<i64, 3, 2>) -> i64 => score(w)
fn recent(w: rolling_window<i64, 3us, 0s>) -> i64 => score(w)
test wrapped { assert eval count([1, 2, 3, 4]) == [_, 9, 16, 23] }
test expired { assert eval recent([1, 2]) == [4, 9, _, _, 7] }
",
    );
}

/// FN-12, FN-18, EXPR-3, EXPR-17: borrow through an alias with a named
/// index and produce an independent result from a list comprehension.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn window_arguments_aliases_and_comprehensions_on_the_sdk() {
    let _ = run_two_sdk_cases(
        "window_arguments",
        "src/audit/arguments.hgl",
        "module audit.arguments
const fn pick(xs: list<i64>, i: i64) -> i64 => xs[i]
const fn oldest(xs: list<i64>) -> i64 {
    let ys = xs
    return pick(i: 0, xs: ys)
}
const fn squares(xs: list<i64>) -> list<i64> => [for x in xs: x * x]
fn indexed(w: rolling_window<i64, 2, 1>) -> i64 => pick(w, -1) + oldest(w)
fn squared(w: rolling_window<i64, 2, 1>) -> list<i64> => squares(w)
test indices { assert eval indexed([2, 3, 4]) == [4, 5, 7] }
test outputs { assert eval squared([2, 3, 4]) == [[4], [4, 9], [9, 16]] }
",
    );
}
