//! A graph's loop over a range of constant bounds, whose name is a constant in
//! each pass (CTRL-16, EXPR-16, #1277), as `hgl test` runs it on the hgraph
//! target.

use super::{hgl_in, scratch, sdk_named, text, write};

const PASSES: &str = r#"module demo.range_passes

const fn label<const K: i64>() -> f64 requires K in {0, 1} => 1.0
const fn scaled<const K: i64>(price: f64) -> f64 => price * K

fn total(price: f64) -> f64 {
    var sum = price
    for i in 0..<1 {
        if i == 0 { sum = sum + price } else { sum = sum + "text" }
    }
    return sum
}
fn both(price: f64) -> list<f64, 1> => [for i in 0..<1: if i == 0 { price } else { price + "text" }]
fn firsts(pair: tuple<f64, f64>) -> list<f64, 2> => [for i in 0..<2: pair[i]]
fn labels(price: f64) -> list<f64, 2> => [for i in 0..<2: price + label<i>()]
fn scales(price: f64) -> list<f64, 3> => [for i in 1..<4: scaled<i>(price)]
fn total_of<const N: i64>(price: f64) -> f64 {
    var sum = price
    for i in 0..<N {
        for j in 0..<i {
            if j == 0 { sum = sum + scaled<i>(price) } else { sum = sum + "text" }
        }
    }
    return sum
}
fn total_of_two(price: f64) -> f64 => total_of<2>(price)
fn summed<...As>(args: ...As) -> i64 {
    var s = args[0]
    for i in 1..<3 { s = s + args[i] }
    return s
}
fn summed_from(args: ...i64) -> i64 {
    var s = args[0]
    for i in 0..<2 { s = s + args[i + 1] }
    return s
}
struct Row<const N: i64> requires N in {0, 1} { value: f64 }
fn rows(price: f64) -> f64 {
    var sum = price
    for i in 0..<2 { sum = sum + Row<i>(value: price).value }
    return sum
}

test passes_run {
    assert eval total(price: [1.5, 2.0]) == [3.0, 4.0]
    assert eval both(price: [1.5]) == [[1.5]]
    assert eval firsts(pair: [(1.0, 2.0)]) == [[1.0, 2.0]]
    assert eval labels(price: [1.5]) == [[2.5, 2.5]]
    assert eval scales(price: [2.0]) == [[2.0, 4.0, 6.0]]
    assert eval total_of_two(price: [1.5]) == [3.0]
    assert eval summed([1], [10], [100]) == [111]
    assert eval summed_from([1], [10], [100]) == [111]
    assert eval rows(price: [1.5]) == [4.5]
}
"#;

/// CTRL-16, EXPR-7 (#4491): past the pass limit the runtime guard keeps
/// every read of the two-element list in bounds.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_guarded_index_runs_past_the_pass_limit() {
    if !sdk_named() {
        return;
    }
    let root = scratch("guarded-index");
    let file = write(
        &root,
        "m.hgl",
        include_str!("fixtures/collections/guarded_index.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let (stdout, stderr) = (text(&output.stdout), text(&output.stderr));
    assert_eq!(output.status.code(), Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains("passed   executable  m::prefix\n"),
        "{stdout}{stderr}"
    );
}

/// CTRL-16, EXPR-7, EXPR-17, GEN-7j, FN-19: each pass composes the branch, the
/// element, the instance and the pack entry that its value of the name selects.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn the_passes_of_a_constant_range_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("range-passes");
    let file = write(&root, "demo.range_passes.hgl", PASSES);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let (stdout, stderr) = (text(&output.stdout), text(&output.stderr));
    assert_eq!(output.status.code(), Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains("passed   executable  demo.range_passes::passes_run\n"),
        "{stdout}{stderr}"
    );
}
