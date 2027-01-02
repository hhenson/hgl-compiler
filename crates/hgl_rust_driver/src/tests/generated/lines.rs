//! What a generated program writes to its process's streams, and the line of a conversion
//! that fails. The test `formatted_text_on_the_sdk` of `hgl_cli` holds hgraph to the same.

use super::*;

/// OUT-1, OUT-2, DBG-1, DBG-2, EXPR-2, OPS-8, ERR-17: every byte on its own stream, in the
/// order of the calls, and each failure at the line that fails.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn streams_and_failures_are_those_of_hgraph() {
    let source = hgl_test_paths::fixture!("crates/hgl_rust_driver/tests/goldens/lines.hgl");
    let directory = scratch();
    let workspace = directory.path().join("w");
    shared_runtime::write_to(&workspace);
    let made = Checked::from_source(directory.path(), source);
    let (_, ran) = made.run(&made.output).unwrap();
    assert_eq!(ran.len(), 3);
    assert!(matches!(ran[0].0, CaseOutcome::Passed), "{:?}", ran[0].0);
    let lines = source.lines().zip(1..);
    let failing = lines.filter(|(line, _)| line.contains("# fails here"));
    for ((outcome, _), (_, line)) in ran[1..].iter().zip(failing) {
        let place = format!("m.hgl:{line}: convert.invalid");
        assert!(said(outcome).contains(&place), "{outcome:?}");
    }

    let output = streams_of(&made, &workspace, "demo.lines::streams");
    assert_eq!(output.stdout, b"abcd\n\0ef\nvalue 7\nat *1\nat *2\nRL\n");
    assert_eq!(output.stderr, b"ijkl\nseen\n");
}

/// CTRL-5, FN-3, DBG-2, FN-9: both branches that go on have a copy of what follows the
/// early `return`. Its text is written once as the graph is built, after that of each branch,
/// also by a graph that it calls. The store counts one visit of each statement.
/// `tests/printed_once.rs` runs the same `copied` with no Cargo.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn what_follows_a_return_prints_once() {
    let copied = hgl_test_paths::fixture!(
        "crates/hgl_rust_driver/tests/goldens/printed_once/printed_once.hgl"
    );
    let rest = r#"
fn times(n: i64, const k: i64) -> i64 { when { return n * k } }
fn visited(n: i64) -> i64 {
    inject global_state
    let visits: i64 = get(global_state, "visits")
    put(global_state, "visits", visits + 1)
    return times(n, visits)
}
fn guarded(b: bool, c: bool, n: i64) -> i64 {
    inject global_state
    put(global_state, "visits", 1)
    if b { if c { return 100 } }
    let first = visited(n)
    if c { if b { return 200 } }
    let second = visited(n)
    return first * 10 + second
}

test once {
    assert eval copied([false, true], [7]) == [7, 7]
    assert eval guarded([false, true, false, true], [false, _, true, _], [1]) == [12, 12, 12, 100]
}
"#;
    let directory = scratch();
    let workspace = directory.path().join("w");
    shared_runtime::write_to(&workspace);
    let made = Checked::from_source(directory.path(), &format!("{copied}{rest}"));
    // The host ends well with a failed case too, and each line is out before the case
    // compares: so look at its own result.
    let (_, ran) = made.run(&made.output).unwrap();
    assert_eq!(ran.len(), 1);
    assert!(matches!(ran[0].0, CaseOutcome::Passed), "{:?}", ran[0].0);

    let output = streams_of(&made, &workspace, "printed::once");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).as_ref(),
        "other\ntail\nnoted\n"
    );
}
