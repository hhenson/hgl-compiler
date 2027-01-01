//! What a generated program writes to its process's streams, and the line of a conversion
//! that fails. The test `formatted_text_on_the_sdk` of `hgl_cli` holds hgraph to the same.

use super::*;

/// OUT-1, OUT-2, DBG-1, DBG-2, EXPR-2, OPS-8, ERR-17: every byte on its own stream, in the
/// order of the calls, and each failure at the line that fails.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn streams_and_failures_are_those_of_hgraph() {
    let source = include_str!("../../../tests/goldens/lines.hgl");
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

    let built = Workspace::open(Some(&workspace), &[])
        .unwrap()
        .build(&made.output, None, Optimisation::None)
        .unwrap();
    let output = std::process::Command::new(built.executable)
        .arg(directory.path().join("results"))
        .arg("demo.lines::streams")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"abcd\n\0ef\nvalue 7\nat *1\nat *2\nRL\n");
    assert_eq!(output.stderr, b"ijkl\nseen\n");
}
