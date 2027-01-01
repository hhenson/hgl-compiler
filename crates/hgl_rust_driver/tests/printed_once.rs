//! A graph as hgl-rust writes it, compiled with this test and wired. So what it prints is
//! checked with no Cargo at hand. `tests/whole.rs` of `hgl_rust` holds the text to what the
//! transpiler writes for `printed_once.hgl` beside it.

// What the head of a generated crate allows, and its style is not checked.
#![allow(unused, non_snake_case, missing_docs, clippy::all)]

use std::process::Command;

use hgl_engine::Wiring;

// Each crate of the program is a module here, and names the others from this root.
include!("goldens/printed_once/printed_once.inc");

/// Set in the process that wires the graph.
const WIRES: &str = "HGL_TEST_PRINTED_ONCE";

/// CTRL-5, FN-3, DBG-2, #5776: a `debug_print` after the early `return` prints once as the
/// graph is built, though two branches have a copy of it, and after the work of both.
#[test]
fn a_generated_graph_prints_once_and_in_order() {
    let ran = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "wires_the_graph", "--nocapture"])
        .env(WIRES, "1")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&ran.stdout);
    assert!(ran.status.success(), "{said}");
    // The test harness writes lines of its own around them.
    assert!(said.contains("other\ntail\nnoted\n"), "{said}");
    for line in ["other\n", "tail\n", "noted\n"] {
        assert_eq!(said.matches(line).count(), 1, "{said}");
    }
}

/// The other process: it has its standard output to itself.
#[test]
fn wires_the_graph() {
    if std::env::var_os(WIRES).is_none() {
        return;
    }
    let mut wiring = Wiring::new();
    let ended = wiring.replay(vec![(0, false)]);
    let x = wiring.replay(vec![(0, 7_i64)]);
    let result = printed_once::copied(&mut wiring, ended, x);
    assert!(wiring.failure().is_none());
    wiring.result(result);
    let _plan = wiring.plan();
}
