//! List subscripts and their failures on the native hgraph target.

use super::{hgl_in, scratch, sdk_named, text, write};

/// The SDK list cases include a checked failure during graph composition.
pub(super) const LIST_CASES: &str = concat!(
    include_str!("../../../hgl_hgraph/tests/fixtures/demo.lists.hgl"),
    // NUM-1, NUM-2, GEN-21: lowering leaves overflowing negation
    // for the checked index expression in the composition function.
    r#"
const minimum: i64 = -9223372036854775808
fn select(xs: list<i64>) -> i64 => xs[-minimum]
test index_overflow {
    assert raises("numeric.out_of_range") { eval select(xs: [[3]]) }
}
"#,
);

/// EXPR-3: "An index outside a list fails where it is evaluated". The
/// test is reported at the statement of it that was running, inside a
/// function it called, with the runtime library's text of the failure.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_failure_is_reported_at_its_statement() {
    if !sdk_named() {
        return;
    }
    let root = scratch("index");
    let file = write(
        &root,
        "src/demo.index.hgl",
        concat!(
            "module demo.index\n",
            "\n",
            "const fn first(values: list<i64>) -> i64 => values[0]\n",
            "\n",
            "test outside {\n",
            "    let none: list<i64> = []\n",
            "    assert first(none) == 0\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    let rows: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        rows[0], "FAILED   executable  demo.index::outside",
        "{stdout}"
    );
    assert!(
        rows[1].starts_with(&format!("    {file}:7:5: "))
            && rows[1].contains("the index 0 is outside a"),
        "{stdout}"
    );
}

/// EXPR-3, EXPR-7, GEN-21 and TYPE-16: list subscripts count from the end
/// for value reads, assignments and fixed-list connections. Bounds still
/// fail with their code, and a delta's positions are absolute.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn negative_list_indices_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("negative-list-indices");
    let file = write(
        &root,
        "demo.negative_list_indices.hgl",
        include_str!("../fixtures/demo.negative_list_indices.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 9 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// EXPR-7, GEN-21, TIME-1, TIME-10: a constant index below zero on a growing
/// list connection follows the child counted from the list's current
/// end: not valid while the list is empty, the last child as it grows
/// and shrinks, silent while the list does not change, and a nonnegative
/// constant stays a direct child selection (Core #209's control).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_negative_constant_index_follows_a_growing_lists_end() {
    if !sdk_named() {
        return;
    }
    let root = scratch("growing-index");
    let file = write(
        &root,
        "src/demo.growing_index.hgl",
        concat!(
            "module demo.growing_index\n",
            "\n",
            "fn last(values: list<i64>) -> i64 => values[-1]\n",
            "fn second(values: list<i64>) -> i64 => values[1]\n",
            "fn by_parameter(values: list<i64>, const n: i64) -> i64 => values[n]\n",
            "\n",
            "test last_growing {\n",
            "    assert eval last(values: [[3], [3, 8], _]) == [3, 8, _]\n",
            "}\n",
            "\n",
            "test last_from_empty {\n",
            "    assert eval last(values: [[], [3], [3, 8], [3, 8, 21], _]) == [_, 3, 8, 21, _]\n",
            "}\n",
            "\n",
            "test last_silent_hold {\n",
            "    assert eval last(values: [[3], [3, 8], _, _, _]) == [3, 8, _, _, _]\n",
            "}\n",
            "\n",
            "test last_shrinks {\n",
            "    assert eval last(values: [[3, 8], [3], [3, 8, 21], _]) == [8, 3, 21, _]\n",
            "}\n",
            "\n",
            "fn present(step: i64, item: i64) -> bool {\n",
            "    when valid([]) { return valid(item) }\n",
            "}\n",
            "fn has_second(step: i64, values: list<i64>) -> bool => present(step, second(values))\n",
            "\n",
            "test second_is_a_direct_child {\n",
            "    assert eval second(values: [[3], [3, 8], [3], [3, 9], _]) == [_, 8, _, 9, _]\n",
            "    assert eval has_second(step: [0, 1, 2, 3], values: [[3], [3, 8], [3], [3, 9]]) ==\n",
            "        [false, true, false, true]\n",
            "}\n",
            "\n",
            "fn pick(flag: bool, ref a: list<i64>, ref b: list<i64>) -> ref list<i64> {\n",
            "    when modified(flag) {\n",
            "        if flag { return b }\n",
            "        return a\n",
            "    }\n",
            "}\n",
            "\n",
            "fn selected(flag: bool, a: list<i64>, b: list<i64>) -> i64 => pick(flag, a, b)[1]\n",
            "\n",
            "# FN-16, TIME-10: switching to a held list samples its position.\n",
            "test projection_follows_retargeting {\n",
            "    assert eval selected(\n",
            "        flag: [false, true, _, false],\n",
            "        a: [[1, 2], _, [1, 3], _],\n",
            "        b: [[4, 5], _, _, _],\n",
            "    ) == [2, 5, _, 3]\n",
            "}\n",
            "\n",
            "test parameter_negative {\n",
            "    assert eval by_parameter(values: [[], [3], [3, 8], _], n: -1) == [_, 3, 8, _]\n",
            "}\n",
            "\n",
            "test parameter_nonnegative {\n",
            "    assert eval by_parameter(values: [[3], [3, 8], _], n: 1) == [_, 8, _]\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        stdout.lines().collect::<Vec<&str>>(),
        [
            "passed   executable  demo.growing_index::last_growing",
            "passed   executable  demo.growing_index::last_from_empty",
            "passed   executable  demo.growing_index::last_silent_hold",
            "passed   executable  demo.growing_index::last_shrinks",
            "passed   executable  demo.growing_index::second_is_a_direct_child",
            "passed   executable  demo.growing_index::projection_follows_retargeting",
            "passed   executable  demo.growing_index::parameter_negative",
            "passed   executable  demo.growing_index::parameter_nonnegative",
            "rejection cases: 0 passed, 0 failed",
            "executable cases: 8 passed, 0 failed, 0 not run",
        ],
        "{stdout}{}",
        text(&output.stderr)
    );
}

/// FN-16, EXPR-7, TIME-10: a `ref` result that designates `prices[-1]` of a
/// growing list follows its last position as the list grows and shrinks. An
/// index still below the first position designates nothing until the list
/// reaches it.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_designated_position_counts_from_the_end_the_list_has() {
    if !sdk_named() {
        return;
    }
    let root = scratch("designated-from-the-end");
    let file = write(
        &root,
        "demo.last.hgl",
        r#"module demo.last

fn latest(poke: i64, prices: list<f64>) -> ref f64 {
    when modified(poke) { return prices[-1] }
}
fn at(idx: i64, prices: list<f64>) -> ref f64 {
    when modified(idx) && valid(idx) { return prices[idx] }
}
fn latest_valid(poke: i64, prices: list<f64>) -> ref f64 {
    when modified(poke) && valid(prices) { return prices[-1] }
}
fn latest_ref(poke: i64, ref prices: list<f64>) -> ref f64 {
    when modified(poke) { return prices[-1] }
}
fn assigned(poke: i64, prices: list<f64>) -> ref f64 {
    inject out
    when modified(poke) { out = prices[-1] }
}
test from_the_end {
    assert eval latest(poke: [1], prices: [[10.0, 20.0]]) == [20.0]
    assert eval latest_valid(poke: [1], prices: [[10.0, 20.0]]) == [20.0]
    assert eval latest_ref(poke: [1], prices: [[10.0, 20.0]]) == [20.0]
    assert eval assigned(poke: [1], prices: [[10.0, 20.0]]) == [20.0]
    assert eval at(idx: [-1], prices: [[10.0, 20.0]]) == [20.0]
}
test grows {
    assert eval latest(poke: [1, _, _], prices: [[10.0], [10.0, 20.0], [10.0, 20.0, 30.0]]) == [10.0, 20.0, 30.0]
    assert eval latest_ref(poke: [1, _, _], prices: [[10.0], [10.0, 20.0], [10.0, 20.0, 30.0]]) == [10.0, 20.0, 30.0]
}
test shrinks {
    assert eval latest(poke: [1, _], prices: [[10.0, 20.0], [10.0]]) == [20.0, 10.0]
}
test below_the_first {
    assert eval at(idx: [-3, _], prices: [[10.0, 20.0], [10.0, 20.0, 30.0]]) == [_, 10.0]
}
test before_the_list {
    assert eval at(idx: [-1, _], prices: [_, [10.0, 20.0]]) == [_, 20.0]
}
"#,
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(stdout.contains("5 passed, 0 failed"), "{stdout}");
}

/// TIME-1 (#2221): a guarded child below a list is read alone.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_guarded_child_below_a_list_is_read_alone_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("list-child-guards");
    let program = include_str!("../fixtures/demo.list_child_guards.hgl");
    let file = write(&root, "list_child_guards.hgl", program);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    let passed = "executable cases: 15 passed, 0 failed, 0 not run";
    assert!(stdout.contains(passed), "{stdout}{}", text(&output.stderr));
}
