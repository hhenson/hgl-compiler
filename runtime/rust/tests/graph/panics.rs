//! A panic in a node: a fault of the engine or of native code. It ends the
//! graph as a failure does, and the report names the node (CRUN-6).

use std::sync::Arc;

use hgl_engine::{Driver, FOREVER, Failure, Failures, Next, Phase, Plan, Run, Wiring};

use crate::common::every;
use crate::nodes::{fail, log, panic_in};
use crate::timed::{Breaks, Ticking};

/// Counts, and gives the count through three nodes that may break at 3.
fn three() -> Arc<Plan> {
    let mut wiring = Wiring::new();
    let ticks = wiring.node::<Ticking>(every(1, 100), ());
    let last = (1..4).fold(ticks, |last, id| wiring.node::<Breaks>(id, (last,)));
    wiring.result(last);
    Arc::new(wiring.plan())
}

/// Runs it until it fails, and gives how, with what the nodes said after they
/// had started.
fn failed(plan: &Arc<Plan>) -> (Failures, Vec<String>) {
    let mut run = Run::start(plan, 10, FOREVER).expect("it starts");
    log();
    loop {
        let Next::Cycle(now) = run.next(Driver::Simulation) else {
            panic!("it goes on until it fails");
        };
        if let Err(failed) = run.cycle(now) {
            assert_eq!(now, 13);
            let said = log();
            // It has ended: no cycle follows, and nothing is stopped again.
            assert_eq!(run.next(Driver::Simulation), Next::End);
            assert_eq!((run.end(), log().len()), (Ok(()), 0));
            return (failed, said);
        }
    }
}

/// That a failure is the panic of this step of a node.
fn is_panic(failure: &Failure, phase: Phase, step: &str) {
    assert_eq!((failure.code, failure.phase), (Failure::PANIC, phase));
    // It has the place of the node: a panic knows none in HGL.
    assert_eq!((failure.node.name, failure.at), ("breaks", failure.node.at));
    assert_eq!(failure.panic, Some(format!("told to panic in {step}")));
}

#[test]
fn a_panic_ends_the_graph_and_names_its_node() {
    panic_in(&["break 2"]);
    let (failures, said) = failed(&three());
    is_panic(&failures.first, Phase::Run, "break 2");
    assert_eq!(failures.stop, None);
    assert_eq!(said, ["break 1", "break 2", "stop 3", "stop 2", "stop 1"]);
    assert_eq!(
        failures.to_string(),
        "timed.hgl:1: engine.panic, in run of `breaks`: told to panic in break 2"
    );
}

#[test]
fn a_panic_in_a_stop_does_not_end_the_stopping() {
    panic_in(&["break 2", "stop 3", "stop 2"]);
    let (failures, said) = failed(&three());
    is_panic(&failures.first, Phase::Run, "break 2");
    is_panic(
        &failures.stop.expect("a stop panics"),
        Phase::Stop,
        "stop 3",
    );
    assert_eq!(said, ["break 1", "break 2", "stop 3", "stop 2", "stop 1"]);
}

#[test]
fn a_stop_may_panic_after_a_failure() {
    fail(&["break 3"]);
    panic_in(&["stop 1"]);
    let (failures, said) = failed(&three());
    assert_eq!((failures.first.at.line, failures.first.panic), (3, None));
    is_panic(
        &failures.stop.expect("a stop panics"),
        Phase::Stop,
        "stop 1",
    );
    assert_eq!(said.len(), 6);
}

#[test]
fn a_panic_in_a_start_stops_what_had_started() {
    panic_in(&["start 2"]);
    let failures = Run::start(&three(), 10, FOREVER)
        .err()
        .expect("it does not start");
    is_panic(&failures.first, Phase::Start, "start 2");
    let made = ["init 1", "init 2", "init 3", "start 1", "start 2", "stop 1"];
    assert_eq!(log(), made);
}

#[test]
fn a_panic_in_an_init_starts_nothing() {
    panic_in(&["init 2"]);
    let plan = three();
    let failures = Run::start(&plan, 10, FOREVER)
        .err()
        .expect("it does not start");
    is_panic(&failures.first, Phase::Init, "init 2");
    assert_eq!(log(), ["init 1", "init 2"]);
    // The plan is as good as before.
    panic_in(&[]);
    Run::start(&plan, 10, FOREVER)
        .expect("it starts")
        .end()
        .expect("it stops");
}
