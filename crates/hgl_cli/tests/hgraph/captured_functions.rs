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

# ERR-8, END-10: payload and clear must not recreate a failed sink.
fn fail_on_designation(ref target: i64) {
    state value: i64 = 0
    when modified(target) {
        let failure: result<i64, error> = err(error(message: "designated"))
        value = failure
    }
}
fn observed(sel: i64, x: i64) -> str =>
    capture(fail_on_designation, designate(sel, x)).error.message

test captured_reference {
    assert eval observed([1, _, 2, _, 1], [_, 7, _, 9]) == ["designated", _, _, _, "designated"]
    assert eval gate([0, 1, _, 2, 1], [_, _, 7, _, 9], [1, 1, 1, 0, 1]) == [_, _, _, "gate.closed", _]
}

# ERR-8: the option belongs to the boundary, including when it is a parameter.
fn counted(x: i64, n: i64) -> i64 {
    state count: i64 = 0
    when {
        count += 1
        return count * 100 + 12 // x + n
    }
}
fn policy(x: i64, n: i64, const restart: bool) -> i64 =>
    capture{restart: restart}(counted, x, n).value
fn once(x: i64) -> i64 => capture{restart: false}(node, x).value
fn keyed(xs: dict<str, i64>) -> dict<str, i64> => map(once, xs)

fn once_in_branch(on: bool, x: i64) -> i64 => if on { once(x) } else { -1 }

test restart_policy {
    assert eval once_in_branch([true, _, _, false, true], [2, 0, 5]) == [5, _, _, -1, 2]
    assert eval policy([2, 0, _, _, 3], [1, 2, _, 3], true) == [107, _, _, _, 107]
    assert eval policy([2, 0, _, _, 3], [1, 2, _, 3], false) == [107]
    assert eval keyed([["a": 2, "b": 5], delta<dict<str, i64>>(updated: ["a": 0]),
        delta<dict<str, i64>>(updated: ["a": 5, "b": 2])]) ==
        [["a": 5, "b": 2], _, delta<dict<str, i64>>(updated: ["b": 5])]
    # ERR-8.6: a late member stays ended until its key leaves and re-enters.
    assert eval keyed([["b": 5], delta<dict<str, i64>>(updated: ["a": 2]),
        delta<dict<str, i64>>(updated: ["a": 0]), delta<dict<str, i64>>(updated: ["a": 5]),
        delta<dict<str, i64>>(removed: {"a",}), delta<dict<str, i64>>(updated: ["a": 5])]) ==
        [["b": 2], delta<dict<str, i64>>(updated: ["a": 5]), _, _,
        delta<dict<str, i64>>(removed: {"a",}), delta<dict<str, i64>>(updated: ["a": 2])]
}

# ERR-8, ERR-4: the three Core regressions in captured_failures,
# capture_progress and error_provenance, with the new lifetime expectations.
# ERR-8.5: the new window replaces the old history on its first arrival.
fn rolling(x: i64) -> rolling_window<i64, 2, 1> {
    when { return 56 // x }
}
fn samples(w: rolling_window<i64, 2, 1>) -> list<i64> {
    when { return w }
}
fn fresh_window(x: i64) -> list<i64> => samples(capture(rolling, x).value)

# ERR-8.6: one failing member ends the part containing all members.
fn whole(xs: dict<str, i64>) -> dict<str, i64> => capture(map, attempt_number, xs).value

# SET-1: adding and removing a silent member changes the key set alone.
fn positive(x: i64) -> i64 { when { if x != 0 { return 8 // (x + 1) } } }
fn observed_keys(xs: dict<i64, i64>) -> set<i64> => keys(capture(map, positive, xs).value)

# ERR-8.5: the new part starts silently and later replaces both the
# history of key 2 and the old membership of key 1.
fn book_window(x: i64) -> dict<i64, rolling_window<i64, 2, 1>> {
    when {
        if x < 0 { return }
        let sample = 56 // x
        if x == 8 {
            return delta<dict<i64, rolling_window<i64, 2, 1>>>(updated: {1: sample, 2: sample})
        }
        return delta<dict<i64, rolling_window<i64, 2, 1>>>(updated: {2: sample})
    }
}
fn book_keys(x: i64) -> set<i64> => keys(capture(book_window, x).value)

test fresh_parts {
    assert eval book_keys([8, 0, -1, 7]) == [{1, 2}, _, _, delta<set<i64>>(removed: {1,})]
    assert eval observed_keys([{1: 0}]) == [{1,}]
    # ERR-8.5: retain even silent membership until the successor publishes.
    assert eval observed_keys([{1: 0}, {1: -1}, delta<dict<i64, i64>>(updated: {2: 0}, removed: {1,}),
        {2: 1}]) == [{1,}, _, _, delta<set<i64>>(added: {2,}, removed: {1,})]
    assert eval observed_keys([{2: 7}, delta<dict<i64, i64>>(updated: {1: 0}),
        delta<dict<i64, i64>>(removed: {1,})]) == [{2,}, {1, 2}, delta<set<i64>>(removed: {1,})]
    assert eval fresh_window([8, 0, 7, 8]) == [[7], _, [8], [8, 7]]
    assert eval whole([["a": 8, "b": 5], delta<dict<str, i64>>(updated: ["a": -1]),
        delta<dict<str, i64>>(updated: ["a": 9, "b": 6])]) ==
        [["a": 1, "b": 1], _, delta<dict<str, i64>>(updated: ["a": 1, "b": 1])]
    assert eval successful_attempts(value: [8, -1, _, 9]) == [1, _, _, 1]
    assert eval watch_pass(d: 0, move_wake: false) == [_, "7 and failure"]
    assert eval watch_pass(d: 0, move_wake: true) == [_, "7 and failure"]
    let first_failure = earliest_start + 1us
    assert eval time_at_outer_boundary(value: [8, -1], repeat: [_, _, _, true, _, true]) ==
        [_, _, _, first_failure]
    assert eval time_at_outer_boundary(value: [8, -1], repeat: [_, _, _, true, _, true, _, true]) ==
        [_, _, _, first_failure, _, _, _, earliest_start + 5us]
}

# SOURCE-3, ERR-8: examples.closing_prices.
fn timed(x: i64, const t: datetime) -> i64 {
    let p = price_at(x)
    return if p > 0 { stamped(t) } else { -1 }
}
fn restarted(x: i64, const t: datetime) -> i64 {
    let c = capture{restart: true}(timed, x, t)
    return status(c.value, c.error)
}

test source_restart {
    assert eval day([2, _, _, _, 0], earliest_start) == [_, _, _, 7, 0]
    assert eval day([2, _, _, 0, 2], earliest_start) == [_, _, _, 0, _, 8]
    assert eval restarted([2, _, _, 0, 2], earliest_start) == [_, _, _, 0, _, 4]
    assert eval restarted([2, _, _, 0, _, 2], earliest_start) == [_, _, _, 0, _, 5]
    assert eval restarted([2, _, _, 0], earliest_start) == [_, _, _, 0]
}
"#;

/// ERR-8, SOURCE-3: use the pinned programs with the revised assertions.
/// Each Core part starts with its helpers, then the first documented test.
fn capture_source() -> String {
    let mut source = SOURCE.to_owned();
    for part in [
        include_str!("../../../../spec/hgl_core/tests/conformance/runtime/captured_failures.hgl"),
        include_str!("../../../../spec/hgl_core/tests/conformance/runtime/capture_progress.hgl"),
        include_str!("../../../../spec/hgl_core/tests/conformance/runtime/error_provenance.hgl"),
    ] {
        let (_, body) = part.split_once('\n').expect("module header");
        source.push_str(body.split_once("/**").expect("first test").0);
    }
    let spec = include_str!("../../../../spec/hgl_spec/spec/language/control-flow-and-sources.md");
    let (_, prices) = spec
        .split_once("module examples.closing_prices\n")
        .expect("closing prices");
    source.push_str(prices.split_once("```").expect("end of module").0);
    source
}

/// ERR-7: `capture` "names a callable and gives it the arguments its own
/// call takes".
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn captured_function_parameters_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("captured-functions");
    let file = write(&root, "probe.captured_function.hgl", &capture_source());
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 22 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// FN-14, UNIT-12: an anonymous function that calls another takes on what
/// the other captures. Here each has a name the function has already.
const SAME_NAMES: &str = r#"module probe.captured_names

fn node(x: i64) -> i64 { when { return 10 // x } }

# FN-6: a value function, lifted by a direct call and inside a `capture`.
fn direct(step: const fn(i64) -> i64, value: i64) -> i64 => step(value)
fn lifted(step: const fn(i64) -> i64, value: i64) -> i64? => capture(step, value).value

fn direct_outer(step: const fn(i64) -> i64, value: i64) -> i64 => direct(fn(y) => step(y) + 1, value)
fn direct_nested(y: i64, value: i64) -> i64 => direct_outer(fn(x) => y // x, value)
fn lifted_outer(step: const fn(i64) -> i64, value: i64) -> i64? => lifted(fn(y) => step(y) + 1, value)
fn lifted_nested(y: i64, value: i64) -> i64? => lifted_outer(fn(x) => y // x, value)

test direct_lift { assert eval direct_nested([20, _, 30], [5, 2, _]) == [5, 11, 16] }
test captured_lift { assert eval lifted_nested([20, _, _, 30], [5, 0, 2, _]) == [5, _, 11, 16] }

# A connection and a configuration of one name.
fn mixed_outer(step: const fn(i64) -> i64, value: i64, const k: i64) -> i64? =>
    lifted(fn(x) => step(x) + k, value)
fn mixed(k: i64, value: i64) -> i64? => mixed_outer(fn(x) => k // x, value, 100)

test connection_and_configuration { assert eval mixed([20, _, _], [5, 0, 2]) == [104, _, 110] }

# An opaque configuration, whose node hgraph does not intern (NUM-2).
fn scaled(step: const fn(f64) -> f64, value: f64) -> f64 => step(value)
fn scaled_outer(step: const fn(f64) -> f64, value: f64, const k: list<f64>) -> f64 =>
    scaled(fn(x) => step(x) + k[0], value)
fn scaled_nested(value: f64, const k: list<f64>) -> f64 =>
    scaled_outer(fn(x) => x * k[0], value, [0.5])

test opaque_configurations { assert eval scaled_nested([1.0, 2.0], [3.0]) == [3.5, 6.5] }

# Three deep: each function has a `y`.
fn deep_outer(step: const fn(i64) -> i64, y: i64, value: i64) -> i64? =>
    lifted_outer(fn(x) => step(x) * y, value)
fn deep(y: i64, by: i64, value: i64) -> i64? => deep_outer(fn(x) => y // x, by, value)

test three_deep { assert eval deep([20, _, _], [3, _, 5], [5, 0, 2]) == [13, _, 51] }

# ERR-7: the configurations of a captured temporal function.
fn guarded(step: fn(i64) -> i64, value: i64) -> i64? => capture(step, value).value
fn outer(step: fn(i64) -> i64, value: i64, const k: i64) -> i64? =>
    guarded(fn(y) => step(y) + k, value)
fn nested(const k: i64, value: i64) -> i64? => outer(fn(x) => node(x) + k * 10, value, k + 1)
fn beside(k: i64, value: i64) -> i64? => outer(fn(x) => node(x) + k * 10, value, 7)

test configurations { assert eval nested(3, [5, 0, 2]) == [36, _, 39] }
test configuration_beside_connection { assert eval beside([3, _, _], [5, 0, 2]) == [39, _, 42] }
"#;

/// UNIT-12, ERR-7: each keeps its own value, whatever name it shares.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn captures_of_one_name_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("captured-names");
    let file = write(&root, "probe.captured_names.hgl", SAME_NAMES);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 7 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
