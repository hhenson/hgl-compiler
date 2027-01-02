//! The ordinary code of a graph, which runs once as the graph is built (FN-3).

use super::*;

/// FN-3, CTRL-12, CTRL-15, CTRL-17, EXPR-2, EXPR-3, EXPR-18, ERR-17: statements, settings,
/// loops and ordinary values as connections, and a failure in each, which is that of the first
/// form that fails.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_graph_runs_its_ordinary_code_once() {
    // `the_program_that_cargo_runs_is_written_whole` of `hgl_rust` checks the same file.
    let source =
        hgl_test_paths::fixture!("crates/hgl_rust_driver/tests/goldens/graph_code/graph_code.hgl");
    let directory = scratch();
    let workspace = directory.path().join("w");
    shared_runtime::write_to(&workspace);
    let made = Checked::from_source(directory.path(), source);
    let (_, ran) = made.run(&made.output).unwrap();
    let ((last, _), others) = ran.split_last().unwrap();
    for (outcome, _) in others {
        assert!(matches!(outcome, CaseOutcome::Passed), "{outcome:?}");
    }
    // ERR-17.3. The operation that failed, and not the graph that asked for it.
    let line = 1 + source
        .lines()
        .position(|line| line.contains("=> 12 // n"))
        .unwrap();
    let failed = format!("m.hgl:{line}: numeric.division_by_zero, in build");
    assert!(said(last).contains(&failed), "{last:?}");

    // ERR-17, DBG-2. The second position of the `map` does not print after the first failed.
    let output = streams_of(&made, &workspace, "graph_code::printed_once");
    assert_eq!(output.stdout, b"plain\n");
}
