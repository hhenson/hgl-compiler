//! GEN-2, FN-3 and TIME-3 through the generated Rust crates and engine plan.

use super::*;

const SOURCE: &str =
    hgl_test_paths::fixture!("crates/hgl_rust_driver/tests/goldens/sinks/sinks.hgl");

/// Compare the cells and fault from #3103, plus the direct-graph case of
/// hgl_spec#643. The `three` case wires one generic sink with three scalar
/// types. The `late_fault` case keeps the cell captured before division fails.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn scalar_sink_records_match_hgraph() {
    let directory = scratch();
    let (status, made) = ran(directory.path(), &[("sinks.hgl", SOURCE)]);
    assert_eq!(format!("{status:?}"), format!("{:?}", ExitCode::FAILURE));
    let expected = hgl_test_paths::fixture!(
        "crates/hgl_rust_driver/tests/goldens/sinks/hgraph.txt"
    )
    .replacen("target hgraph\n", "target hgl-rust\n", 1);
    let three = "test bench.sinks::three\neval 43\ncell 0 1\ncell 1 0\nended\npassed\n";
    let late = "test bench.sinks::late_fault\neval 50\ncell 0 0\ncell 1 -1\nbroke numeric.division_by_zero\nfailed 50\n";
    assert_eq!(made, expected + three + late);
}

/// FN-3. A plan has one record for each retained node. A passive sink
/// retains its inputs, including inside a directly called graph.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn scalar_sink_plans_contain_only_live_nodes() {
    let directory = scratch();
    let mut output = Checked::from_source(directory.path(), SOURCE).output;
    run_probe(
        directory.path(),
        &mut output,
        r#"
use bench_sinks::{direct, kept, three, unused};
use hgl_engine::{Wire, Wiring};

fn main() {
    for (graph, expected) in [(unused as fn(&mut Wiring, Wire<i64>) -> Wire<i64>, 1), (kept, 3), (direct, 2)] {
        let mut wiring = Wiring::new();
        let x = wiring.replay(vec![(0, 1_i64), (1, 0)]);
        let result = graph(&mut wiring, x);
        wiring.result(result);
        assert_eq!(wiring.plan().nodes(), expected);
    }

    for calls in [1, 2] {
        let mut wiring = Wiring::new();
        let x = wiring.replay(vec![(0, 1_i64)]);
        let reading = wiring.replay(vec![(0, 1.5_f64)]);
        let on = wiring.replay(vec![(0, true)]);
        let result = three(&mut wiring, x, reading, on);
        for _ in 1..calls {
            three(&mut wiring, x, reading, on);
        }
        wiring.result(result);
        // Three distinct replays and three passive sinks, even on a repeat.
        assert_eq!(wiring.plan().nodes(), 6);
    }
}
"#,
    );
}
