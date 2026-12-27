//! GEN-2, FN-3 and TIME-3 through the generated Rust crates and engine plan.

use super::*;

const SOURCE: &str = include_str!("../../../tests/goldens/sinks/sinks.hgl");

/// Compare the cells and fault from #3103, plus the direct-graph case of
/// hgl_spec#643. The last test wires one generic sink with three scalar types.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn scalar_sink_records_match_hgraph() {
    let directory = scratch();
    let (status, made) = ran(directory.path(), &[("sinks.hgl", SOURCE)]);
    assert_eq!(format!("{status:?}"), format!("{:?}", ExitCode::FAILURE));
    let expected = include_str!("../../../tests/goldens/sinks/hgraph.txt").replacen(
        "target hgraph\n",
        "target hgl-rust\n",
        1,
    );
    let three = "test bench.sinks::three\neval 43\ncell 0 1\ncell 1 0\nended\npassed\n";
    assert_eq!(made, expected + three);
}

/// FN-3. A plan has one record for each retained node. A passive sink
/// retains its inputs, including inside a directly called graph.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn scalar_sink_plans_contain_only_live_nodes() {
    let directory = scratch();
    let mut output = Checked::from_source(directory.path(), SOURCE).output;
    let main = output
        .files
        .iter_mut()
        .find(|file| file.path == MAIN)
        .unwrap();
    main.text = r#"
use bench_sinks::{direct, kept, unused};
use hgl_engine::{Wire, Wiring};

fn main() {
    for (graph, expected) in [(unused as fn(&mut Wiring, Wire<i64>) -> Wire<i64>, 1), (kept, 3), (direct, 2)] {
        let mut wiring = Wiring::new();
        let x = wiring.replay(vec![(0, 1_i64), (1, 0)]);
        let result = graph(&mut wiring, x);
        wiring.result(result);
        assert_eq!(wiring.plan().nodes(), expected);
    }
}
"#
    .into();
    let program = output
        .crates
        .iter_mut()
        .find(|made| made.name == hgl_rust::PROGRAM)
        .unwrap();
    program.uses.push("hgl_engine".into());

    let workspace = Workspace::open(Some(directory.path()), &[]).unwrap();
    let built = workspace.build(&output, None).unwrap();
    let ran = std::process::Command::new(built.executable)
        .output()
        .unwrap();
    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );
}
