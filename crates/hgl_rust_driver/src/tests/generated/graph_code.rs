//! The ordinary code of a graph, which runs once as the graph is built (FN-3).

use super::*;

/// FN-3, CTRL-12, CTRL-15, CTRL-17, EXPR-2, EXPR-3, EXPR-18, ERR-17: statements, settings,
/// loops and ordinary values as connections, and a failure in each, which is that of the first
/// form that fails.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_graph_runs_its_ordinary_code_once() {
    // `the_program_that_cargo_runs_is_written_whole` of `hgl_rust` checks the same file.
    let source = include_str!("../../../tests/goldens/graph_code/graph_code.hgl");
    let directory = scratch();
    let file = directory.path().join("m.hgl");
    fs::write(&file, source).unwrap();
    let (outcomes, _) = recorded(&file, directory.path());
    let (last, others) = outcomes.split_last().unwrap();
    for outcome in others {
        assert!(matches!(outcome, CaseOutcome::Passed), "{outcome:?}");
    }
    // ERR-17.3. The operation that failed, and not the graph that asked for it.
    let line = 1 + source
        .lines()
        .position(|line| line.contains("=> 12 // n"))
        .unwrap();
    let failed = format!("m.hgl:{line}: numeric.division_by_zero, in build");
    assert!(said(last).contains(&failed), "{last:?}");
}
