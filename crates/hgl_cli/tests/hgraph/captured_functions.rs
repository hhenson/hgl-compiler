//! ERR-7, FN-17: a capture of a function parameter covers whatever the
//! instance is given for it, a node, a graph, an operator or a value
//! function, as the call without `capture` calls it (hgl-compiler#2391).

use super::{hgl_in, scratch, sdk_named, text, write};

/// Each callable fails on 0 and then succeeds: the capture's `.value` is
/// silent on that cycle and its `.error` ticks.
const SOURCE: &str = r#"module probe.captured_function

fn node(x: i64) -> i64 { when { return 10 // x } }
fn composed(x: i64) -> i64 => node(x) + 1
const fn ordinary(x: i64) -> i64 => 10 // x
operator pick<T>(value: T) -> T
impl fn pick(value: i64) -> i64 { when { return 10 // value } }

fn guarded(step: fn(i64) -> i64, value: i64) -> i64? {
    let seen = capture(step, value)
    return seen.value
}

fn failed(step: fn(i64) -> i64, value: i64) -> str {
    let seen = capture(step, value)
    return seen.error.code
}

fn a_node(value: i64) -> i64? => guarded(node, value)
fn a_graph(value: i64) -> i64? => guarded(composed, value)
fn an_operator(value: i64) -> i64? => guarded(pick, value)

test node_value { assert eval a_node([5, 0, 2]) == [2, _, 5] }
test graph_value { assert eval a_graph([5, 0, 2]) == [3, _, 6] }
test operator_value { assert eval an_operator([5, 0, 2]) == [2, _, 5] }

fn node_code(value: i64) -> str => failed(node, value)
fn graph_code(value: i64) -> str => failed(composed, value)
fn operator_code(value: i64) -> str => failed(pick, value)

test node_error { assert eval node_code([5, 0, 2]) == [_, "numeric.division_by_zero", _] }
test graph_error { assert eval graph_code([5, 0, 2]) == [_, "numeric.division_by_zero", _] }
test operator_error { assert eval operator_code([5, 0, 2]) == [_, "numeric.division_by_zero", _] }

# FN-17: an argument by the name the function type writes.
fn named(step: fn(price: i64) -> i64, value: i64) -> i64? => capture(step, price: value).value
fn priced(price: i64) -> i64 { when { return 10 // price } }
fn a_name(value: i64) -> i64? => named(priced, value)

test named_argument { assert eval a_name([5, 0, 2]) == [2, _, 5] }

# FN-6: a value function is lifted where it is given a connection.
fn lifted(step: const fn(i64) -> i64, value: i64) -> i64? => capture(step, value).value
fn a_value_function(value: i64) -> i64? => lifted(ordinary, value)

test lifted_value { assert eval a_value_function([5, 0, 2]) == [2, _, 5] }
"#;

/// ERR-7: `capture` "names a callable and gives it the arguments its own
/// call takes".
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn captured_function_parameters_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("captured-functions");
    let file = write(&root, "probe.captured_function.hgl", SOURCE);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 8 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
