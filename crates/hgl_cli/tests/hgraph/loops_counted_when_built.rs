//! A composition loop over an ordinary iterable whose count is known only
//! when the graph is built (EXPR-17, #1637), a range with such a bound
//! among them (EXPR-16, #2605), as `hgl test` sees it on the hgraph target.

use super::{hgl_in, scratch, sdk_named, text, write};

/// `shifted_unsized` and the two rejections of `examples.loop_forms`, and
/// a fixed result over a call that awaits selection: each instance's call
/// owns its one rejection, also with a connected entry (GEN-7 I3).
const LOOPS: &str = concat!(
    "module demo.loops_counted\n",
    "\n",
    "fn shifted_unsized(const xs: list<i64>, offset: i64) -> list<i64> =>\n",
    "    [for x in xs: x + offset]\n",
    "\n",
    "fn first_fixed<N>(items: list<i64, N>) -> i64 => items[0]\n",
    "\n",
    "# expect-error(type, \"type.mismatch\")\n",
    "fn first(const xs: list<i64>, offset: i64) -> i64 => first_fixed([for x in xs: x + offset])\n",
    "\n",
    "# expect-error(type, \"type.mismatch\")\n",
    "fn sized(const xs: list<i64>, offset: i64) -> list<i64, 2> => [for x in xs: x + offset]\n",
    "\n",
    "operator items<T>(value: T) -> list<i64>\n",
    "impl const fn items<T>(value: T) -> list<i64> => [10, 20]\n",
    "impl fn items(value: i64) -> list<i64> {\n",
    "    when { return [value, value + 1] }\n",
    "}\n",
    "\n",
    "fn direct<T>(const seed: T) -> list<i64, 2> => [for x in items(seed): x + 1]\n",
    "\n",
    "# expect-error(type, \"for.sequence\")\n",
    "fn temporal() -> list<i64, 2> => direct(seed: 1)\n",
    "\n",
    "fn bound<T>(const seed: T, offset: i64) -> list<i64, 2> {\n",
    "    let got = [for x in items(seed): x + offset]\n",
    "    return got\n",
    "}\n",
    "\n",
    "# expect-error(type, \"for.sequence\")\n",
    "fn bound_temporal(offset: i64) -> list<i64, 2> => bound(seed: 1, offset: offset)\n",
    "\n",
    "# expect-error(type, \"type.mismatch\")\n",
    "fn bound_ordinary(offset: i64) -> list<i64, 2> => bound(seed: \"s\", offset: offset)\n",
    "\n",
    "test shifted_unsized_runs {\n",
    "    assert eval shifted_unsized(xs: [10, 20], offset: [1, _, 2]) == [[11, 21], _, [12, 22]]\n",
    "}\n",
);

/// EXPR-17, TYPE-10: the loop is a connection of `list<i64>`, whose count
/// the graph's building gives (#1327), and a fixed-size consumer rejects it.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_loop_counted_when_built_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("loops-counted-when-built");
    let file = write(&root, "demo.loops_counted.hgl", LOOPS);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    assert_eq!(
        text(&output.stdout),
        format!(
            "passed   rejection   {file}:9 fn first\n\
             passed   rejection   {file}:12 fn sized\n\
             passed   rejection   {file}:23 fn temporal\n\
             passed   rejection   {file}:31 fn bound_temporal\n\
             passed   rejection   {file}:34 fn bound_ordinary\n\
             passed   executable  demo.loops_counted::shifted_unsized_runs\n\
             rejection cases: 5 passed, 0 failed\n\
             executable cases: 1 passed, 0 failed, 0 not run\n"
        ),
        "{}",
        text(&output.stderr)
    );
    assert_eq!(output.status.code(), Some(0));
}

/// Each bound a range takes where the graph is built: a `const` parameter,
/// a local, a call awaiting selection and the name of a pass over such a
/// range. A generic value parameter and a call on constants keep the count
/// at compile time (GEN-8c, EXPR-17).
const RANGES: &str = r#"module demo.ranges_counted

operator pick<T>(value: T) -> i64
impl const fn pick<T>(value: T) -> i64 => 2
impl fn pick(value: i64) -> i64 {
    when { return value }
}
const fn one() -> i64 => 1
const fn total(items: list<i64>) -> i64 {
    var sum = 0
    for item in items { sum += item }
    return sum
}

fn ladder(offset: i64, const n: i64) -> list<i64> => [for i in 0..<n: offset + i]
fn local_bound(offset: i64) -> list<i64> {
    let n = 3
    return [for i in 1..<n: offset + i]
}
fn called(offset: i64) -> list<i64, 2> => [for i in 0..<(one() + 1): offset + i]
struct Lots { n: i64 }
const A: Lots = Lots(n: 1)
const B: Lots = Lots(n: 2)
impl const fn add_(lhs: Lots, rhs: Lots) -> i64 => lhs.n + rhs.n
fn added(offset: i64) -> list<i64, 3> => [for i in 0..<(A + B): offset + i]
fn selected<T>(const seed: T, offset: i64) -> list<i64> {
    let row = [for i in 0..<pick(seed): offset + i]
    return row
}
fn at_text(offset: i64) -> list<i64> => selected("s", offset)
fn ordinary(x: i64) -> i64 {
    let n = 3
    return x + total([for i in 0..<n: i])
}
fn nested(x: i64, const n: i64) -> i64 {
    var sum = x
    for i in 0..<n {
        for step in [for j in 0..<i: j + 1] { sum = sum + step }
    }
    return sum
}
fn generic<const N: i64>(offset: i64) -> list<i64, N> => [for i in 0..<N: offset + i]
fn at_two(offset: i64) -> list<i64, 2> => generic<2>(offset)

fn first_fixed<N>(items: list<i64, N>) -> i64 => items[0]

fn sized(offset: i64) -> i64 {
    let n = 3
    # expect-error(type, "type.mismatch")
    return first_fixed([for i in 0..<n: i + offset])
}

test ranges_run {
    assert eval ladder(offset: [10, _, 20], n: 2) == [[10, 11], _, [20, 21]]
    assert eval ladder(offset: [10], n: 0) == [[]]
    assert eval local_bound(offset: [10]) == [[11, 12]]
    assert eval called(offset: [10]) == [[10, 11]]
    assert eval added(offset: [10]) == [[10, 11, 12]]
    assert eval at_text(offset: [10]) == [[10, 11]]
    assert eval ordinary(x: [10]) == [13]
    assert eval nested(x: [10], n: 3) == [14]
    assert eval at_two(offset: [10]) == [[10, 11]]
}
"#;

/// EXPR-16, EXPR-17 (#2605): a range whose bound is known only when the
/// graph is built composes its passes there, none for an empty range.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_range_counted_when_built_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("ranges-counted-when-built");
    let file = write(&root, "demo.ranges_counted.hgl", RANGES);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    assert_eq!(
        text(&output.stdout),
        format!(
            "passed   rejection   {file}:47 fn sized\n\
             passed   executable  demo.ranges_counted::ranges_run\n\
             rejection cases: 1 passed, 0 failed\n\
             executable cases: 1 passed, 0 failed, 0 not run\n"
        ),
        "{}",
        text(&output.stderr)
    );
    assert_eq!(output.status.code(), Some(0));
}
