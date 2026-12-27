//! What the wiring and an instance refuse. What does not compile is in the
//! engine's `src/refused.rs`.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use hgl_engine::{FOREVER, Instance, NEVER, Sched, Wire, Wiring};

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
    let _ = Alone::start(&Arc::new(wiring.plan()), NEVER);
}

/// What `refused` says as it panics.
fn said<T>(refused: impl FnOnce() -> T) -> &'static str {
    let refused = || drop(refused());
    let said = catch_unwind(AssertUnwindSafe(refused)).expect_err("it is refused");
    said.downcast_ref::<&str>().expect("a text")
}

/// The run has a good start, and the instance in it has none.
#[test]
fn an_instance_does_not_start_at_never_or_before() {
    let plan = Arc::new(source().0.plan());
    for now in [NEVER, NEVER - 1] {
        let mut sched = Sched::new(5, FOREVER);
        let said = said(|| Instance::start(&plan, now, &mut sched));
        assert_eq!(said, "a graph starts at a time above 0");
    }
}

/// CRUN-2, CRUN-3. A graph may start at latest_end but has no cycle there.
#[test]
fn a_graph_starts_before_forever() {
    let plan = Arc::new(source().0.plan());
    let refusal = "a graph starts before `forever`";
    for now in [FOREVER, FOREVER + 1] {
        assert_eq!(said(|| Sched::new(now, FOREVER)), refusal);
        let mut sched = Sched::new(5, FOREVER);
        let said = said(|| Instance::start(&plan, now, &mut sched));
        assert_eq!(said, refusal);
    }
    let last = FOREVER - 1;
    let mut run = Alone::start(&plan, last).expect("it starts");
    for now in [last, FOREVER] {
        let past = said(|| run.cycle(now));
        assert_eq!(past, "a cycle lies at the end of the run or after");
    }
    run.stop().unwrap();
}
