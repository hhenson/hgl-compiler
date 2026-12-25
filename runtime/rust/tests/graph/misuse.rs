//! What the wiring and an instance refuse. What does not compile is in the
//! engine's `src/refused.rs`.

use std::sync::Arc;

use hgl_engine::{Wire, Wiring};

use crate::common::Alone;
use crate::nodes::{Pass, Play};

/// A wiring with one source.
fn source() -> (Wiring, Wire<i64>) {
    let mut wiring = Wiring::new();
    let wire = wiring.node::<Play>(1, ());
    (wiring, wire)
}

#[test]
#[should_panic(expected = "a wire of one wiring used in another")]
fn a_node_refuses_a_wire_of_another_wiring() {
    let ((_, wire), (mut other, _)) = (source(), source());
    other.node::<Pass>(2, (wire,));
}

#[test]
#[should_panic(expected = "a wire of one wiring used in another")]
fn the_result_refuses_a_wire_of_another_wiring() {
    let ((_, wire), (mut other, _)) = (source(), source());
    other.result(wire);
}

#[test]
#[should_panic(expected = "a node of one wiring used on an instance of another")]
fn an_instance_refuses_a_node_of_another_wiring() {
    let ((wiring, _), (_, other)) = (source(), source());
    let mut run = Alone::start(&Arc::new(wiring.plan()), 5).expect("it starts");
    run.wake(other.node());
}

#[test]
#[should_panic(expected = "a run has one result")]
fn a_run_has_one_result() {
    let (mut wiring, wire) = source();
    wiring.result(wire);
    wiring.result(wire);
}

#[test]
#[should_panic(expected = "the result has another type")]
fn a_result_is_read_as_its_type() {
    let (mut wiring, wire) = source();
    wiring.result(wire);
    let run = Alone::start(&Arc::new(wiring.plan()), 5).expect("it starts");
    run.result::<f64>();
}

#[test]
#[should_panic(expected = "a graph starts at a time above 0")]
fn a_graph_does_not_start_at_never() {
    let (wiring, _) = source();
    let _ = Alone::start(&Arc::new(wiring.plan()), hgl_engine::NEVER);
}
