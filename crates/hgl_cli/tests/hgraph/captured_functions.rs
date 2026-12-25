//! ERR-7, FN-17: a capture of a function parameter covers whatever the
//! instance is given for it, a node, a graph, an operator or a value
//! function, as the call without `capture` calls it (hgl-compiler#2391),
//! or an anonymous function with what it captures (FN-14, #2461).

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

# FN-14, FN-17: an anonymous function, and what it captures of the graph it
# is written in: a connection, a configuration, or both.
fn anonymous(value: i64) -> i64? => guarded(fn(x) => node(x) + 1, value)
fn anonymous_code(value: i64) -> str => failed(fn(x) => node(x) + 1, value)
fn anonymous_value(value: i64) -> i64? => lifted(fn(x) => 10 // x, value)
fn over(top: i64, value: i64) -> i64? => guarded(fn(x) => top // x, value)
fn over_constant(value: i64, const top: i64) -> i64? => lifted(fn(x) => top // x, value)
fn shifted(value: i64, by: i64, const k: i64) -> i64? => guarded(fn(x) => node(x) + by + k, value)

test anonymous_graph { assert eval anonymous([5, 0, 2]) == [3, _, 6] }
test anonymous_error { assert eval anonymous_code([5, 0, 2]) == [_, "numeric.division_by_zero", _] }
test anonymous_lifted { assert eval anonymous_value([5, 0, 2]) == [2, _, 5] }
test captured_connection { assert eval over([10, _, _, 20], [5, 0, 2, _]) == [2, _, 5, 10] }
test captured_configuration { assert eval over_constant([5, 0, 2], 10) == [2, _, 5] }
test captured_both { assert eval shifted([5, 0, 2, _], [1, _, _, 2], 100) == [103, _, 106, 107] }

# One anonymous function calls another; and one written in a branch.
fn outer(step: fn(i64) -> i64, value: i64) -> i64? => guarded(fn(y) => step(y) + 1, value)
fn nested(top: i64, value: i64) -> i64? => outer(fn(x) => top // x, value)
fn branch(on: bool, top: i64, value: i64) -> i64? =>
    if on { guarded(fn(x) => top // x, value) } else { guarded(node, value) }

test nested_anonymous { assert eval nested([10, _, _], [5, 0, 2]) == [3, _, 6] }
test in_a_branch { assert eval branch([true, _, _, false], [20, _, _, _], [5, 0, 2, _]) == [4, _, 10, 5] }

# ERR-14: an absent captured `i64?` fails as it does given to a named function.
const fn divided(x: i64, top: i64?) -> i64 => top // x
fn lifted_code(step: const fn(i64) -> i64, value: i64) -> str => capture(step, value).error.code
fn absent_named(value: i64, top: i64?) -> str => capture(divided, value, top).error.code
fn absent_captured(value: i64, top: i64?) -> str => lifted_code(fn(x) => top // x, value)

test absent_given { assert eval absent_named([5, _, 0], [_, 10, _]) == ["value.null", _, "numeric.division_by_zero"] }
test absent_capture { assert eval absent_captured([5, _, 0], [_, 10, _]) == ["value.null", _, "numeric.division_by_zero"] }

# TIME-10, FN-16: a captured `ref` result keeps its designation inside.
errors { "gate.closed" }

fn designate(sel: i64, a: i64) -> ref i64 {
    inject out
    when modified(sel) && valid([]) {
        if sel == 1 { return a }
        if sel == 2 { invalidate(out) }
    }
}

fn checked(ref target: i64, permit: i64)
    expect permit == 1 raises "gate.closed"
{
    when modified(target) && valid([]) { }
}

fn watched(step: fn(i64), value: i64) -> str => capture(step, value).error.code

fn gate(sel: i64, a: i64, permit: i64) -> str {
    let target = designate(sel, a)
    return watched(fn(p) => checked(target, p), permit)
}

test captured_reference {
    assert eval gate([0, 1, _, 2, 1], [_, _, 7, _, 9], [1, 1, 1, 0, 1]) == [_, _, _, "gate.closed", _]
}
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
        stdout.ends_with("executable cases: 19 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
