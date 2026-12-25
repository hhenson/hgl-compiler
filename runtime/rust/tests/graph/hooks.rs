//! Starting and stopping an instance (CRUN-6, RUN-4).

use std::sync::Arc;

use hgl_engine::{Failure, Instance, NodeId, Phase, Plan, Storage, Wiring};

use crate::nodes::{Act, Pass, Play, Quiet, Run, fail, log, play};

/// Two chains that meet in no node: 1 is read by 2 and 2 by 3, and 4 by 5. By
/// rank they are 1, 4, 2, 5, 3. The value of 3 is the result, and a sink keeps
/// 5.
fn two_chains() -> (Arc<Plan>, [NodeId; 2]) {
    let mut wiring = Wiring::new();
    let source = wiring.node::<Play>(1, ());
    let second = wiring.node::<Pass>(2, (source,));
    let third = wiring.node::<Pass>(3, (second,));
    let other = wiring.node::<Play>(4, ());
    let fifth = wiring.node::<Pass>(5, (other,));
    wiring.node::<Quiet>((), (fifth,));
    wiring.result(third);
    (Arc::new(wiring.plan()), [source.node(), other.node()])
}

/// The failure of a start.
fn refused(plan: &Arc<Plan>) -> Failure {
    Instance::start(plan, 5).err().expect("it does not start")
}

#[test]
fn state_is_made_in_the_order_of_memory_and_hooks_run_by_rank() {
    let (plan, [source, other]) = two_chains();
    let mut run = Run(Instance::start(&plan, 5).expect("it starts"));
    let made = ["init 1", "init 2", "init 3", "init 4", "init 5"];
    let started = [1, 4, 2, 5, 3].map(|id| format!("start {id} at 5"));
    assert_eq!(log(), [&made.map(str::to_owned)[..], &started].concat());

    run.walk(
        10,
        &[source, other],
        &[(1, Act::Write(3)), (4, Act::Write(4))],
    );
    run.walk(20, &[other], &[(4, Act::Write(5))]);
    run.0.stop().expect("it stops");
    // They read the time of the last cycle, and the values that it left.
    let stopped = [(3, 10), (5, 20), (2, 10), (4, 20), (1, 10)];
    assert_eq!(
        log(),
        stopped.map(|(id, out)| format!("stop {id} at 20, out {out}"))
    );
}

#[test]
fn a_start_that_fails_stops_what_had_started() {
    let (plan, _) = two_chains();
    // The failure of a `stop` after it is not the first.
    fail(&["start 2", "stop 4"]);
    let failed = refused(&plan);
    assert_eq!((failed.phase, failed.fault.at.line), (Phase::Start, 2));
    assert_eq!(failed.node.name, "Pass");
    let said = log().split_off(5);
    let expected = [
        "start 1 at 5",
        "start 4 at 5",
        "start 2 at 5",
        "stop 4 at 5, out never",
        "stop 1 at 5, out never",
    ];
    assert_eq!(said, expected);
}

#[test]
fn an_init_that_fails_starts_nothing() {
    let (plan, _) = two_chains();
    fail(&["init 3"]);
    let failed = refused(&plan);
    assert_eq!((failed.phase, failed.fault.at.line), (Phase::Init, 3));
    assert_eq!(log(), ["init 1", "init 2", "init 3"]);
    // The plan is as good as before.
    fail(&[]);
    let run = Instance::start(&plan, 5).expect("it starts");
    run.stop().expect("it stops");
}

#[test]
fn a_stop_that_fails_does_not_end_the_stopping() {
    let (plan, _) = two_chains();
    let run = Run(Instance::start(&plan, 5).expect("it starts"));
    log();
    fail(&["stop 5", "stop 4"]);
    let failed = run.0.stop().expect_err("two nodes fail");
    assert_eq!((failed.phase, failed.fault.at.line), (Phase::Stop, 5));
    assert_eq!(
        log(),
        [3, 5, 2, 4, 1].map(|id| format!("stop {id} at 5, out never"))
    );
}

/// Every node that started is stopped, also the one that failed.
#[test]
fn a_graph_is_stopped_after_a_cycle_that_failed() {
    let (plan, [source, _]) = two_chains();
    let mut run = Run(Instance::start(&plan, 5).expect("it starts"));
    log();
    fail(&["run 2"]);
    play(&[(1, Act::Write(3))]);
    run.0.wake(source);
    assert_eq!(run.0.cycle(10).expect_err("a node fails").phase, Phase::Run);
    run.0.stop().expect("it stops");
    let expected = [
        "run 1",
        "run 2 3 new",
        "stop 3 at 10, out never",
        "stop 5 at 10, out never",
        "stop 2 at 10, out never",
        "stop 4 at 10, out never",
        // What was written before the failure stays (ERR-8).
        "stop 1 at 10, out 10",
    ];
    assert_eq!(log(), expected);
}

#[test]
fn an_instance_goes_on_when_another_stops() {
    for storage in [Storage::DepthFirst, Storage::Wired] {
        let mut wiring = Wiring::new();
        let source = wiring.node::<Play>(1, ());
        let made = wiring.node::<Pass>(2, (source,));
        wiring.result(made);
        wiring.store(storage);
        let plan = Arc::new(wiring.plan());
        let [mut one, mut two] =
            [5, 7].map(|now| Run(Instance::start(&plan, now).expect("it starts")));
        let source = [source.node()];
        one.walk(10, &source, &[(1, Act::Write(3))]);
        assert_eq!((one.result(), two.result()), (Some((3, 10)), None));
        two.walk(8, &source, &[(1, Act::Write(4))]);
        assert_eq!((one.result(), two.result()), (Some((3, 10)), Some((4, 8))));
        one.0.stop().expect("it stops");
        drop(plan);
        log();
        assert_eq!(two.walk(9, &source, &[(1, Act::Write(5))]), ["run 2 5 new"]);
        assert_eq!(two.result(), Some((5, 9)));
        two.0.stop().expect("it stops");
    }
}
