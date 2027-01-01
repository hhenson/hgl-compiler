//! Struct connections in graphs (TIME-9a, EXPR-34), compiled and run.

use super::*;

const SOURCE: &str =
    hgl_test_paths::fixture!("crates/hgl_rust_driver/tests/goldens/shapes/shapes.hgl");

/// TIME-9a.1–2, EXPR-34.8–9: a leaf passes through graph calls with its
/// fields. A cast and a test ask it as the graph is built, and an eval's trace
/// of an abstract struct fails there. hgraph has no record of it yet (#3967).
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_leaf_keeps_its_fields_through_graph_calls() {
    let directory = scratch();
    let record = record(directory.path(), &[("shapes.hgl", SOURCE)]);
    let runs: Vec<_> = record
        .lines()
        .filter(|line| !line.starts_with("eval ") && *line != "ended")
        .collect();
    let expected = [
        ("passed", &["cell 0 2", "cell 1 5", "cell 1 5"][..]),
        ("other", &["cell 0 0"]),
        ("tested", &["cell 0 1", "cell 0 3", "cell 0 -1", "cell 0 4"]),
        ("made", &["cell 0 6", "cell 2 8"]),
        ("nested", &["cell 0 10", "cell 1 11"]),
        ("chosen", &["cell 0 2", "cell 0 0"]),
        (
            "null_child",
            &[
                "cell 0 4", "cell 1 5", "cell 0 8", "cell 0 2", "cell 0 6", "cell 1 7",
            ],
        ),
        ("unknown", &["broke struct.unknown"; 2]),
        ("unknown_child", &["broke struct.unknown"]),
    ];
    let mut lines = vec!["target hgl-rust".to_string()];
    for (test, cells) in expected {
        lines.push(format!("test bench.shapes::{test}"));
        lines.extend(cells.iter().map(ToString::to_string));
        lines.push("passed".into());
    }
    assert_eq!(runs, lines);
}

/// FN-3, TIME-9a: carrying a struct makes no node, and a field that nothing
/// reads leaves none. A graph that failed names the cast (ERR-17).
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_struct_connection_makes_no_node() {
    let directory = scratch();
    let mut output = Checked::from_source(directory.path(), SOURCE).output;
    run_probe(
        directory.path(),
        &mut output,
        r#"
use hgl_engine::{StructType, StructWire, Wiring, types::Str};

const ROUND: StructType = StructType {
    name: "bench.shapes.Round",
    open: false,
    parents: &["bench.shapes.Shape"],
};
const SHAPE: StructType = StructType { name: "bench.shapes.Shape", open: true, parents: &[] };

fn main() {
    for (ty, failed) in [(&ROUND, false), (&SHAPE, true)] {
        let mut wiring = Wiring::new();
        let name = wiring.replay::<Str>(vec![(0, "a".into())]);
        let size = wiring.replay::<i64>(vec![(0, 2)]);
        let shape = StructWire::new(ty, [("name", name.into()), ("radius", size.into())]);
        let result = bench_shapes::radius(&mut wiring, shape);
        if failed {
            let failure = wiring.failure().unwrap();
            assert_eq!(failure.code, "struct.unknown");
            assert_eq!((failure.at.file, failure.at.line), ("m.hgl", 21));
        } else {
            wiring.result(result);
            assert_eq!(wiring.plan().nodes(), 1);
        }
    }
}
"#,
    );
}
