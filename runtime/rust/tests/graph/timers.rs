//! Timers, and failures, against hgraph: the programs and cells of
//! hgl-compiler#3026, of hgl `d36fa74f` with hgraph 0.9.41. Then what a wake
//! does by the rules.

use std::sync::Arc;

use hgl_engine::{Driver, FOREVER, Next, Phase, Run, Wire, Wiring};

use crate::common::timed::{Alarmed, AtStart, Divides, Hooked, Idle, Over, Sum};
use crate::common::{START, every};
use crate::nodes::log;
use crate::timed::{Asks, Given, List, MS, Once, OnceAfter, S, Ticking, simulate};

fn given(wiring: &mut Wiring, list: List) -> Wire<i64> {
    wiring.node::<Given>(list as i64, ())
}

/// The hint stays at the first of 1000 times, moves once, and makes one cycle.
#[test]
fn a_timer_that_is_set_again_fires_once() {
    let times = if cfg!(miri) { 20 } else { 1000 };
    let mut wiring = Wiring::new();
    let x = wiring.node::<Ticking>(every(1, times), ());
    let idle = wiring.node::<Idle>((), (x,));
    wiring.result(idle);
    let record = simulate(wiring.plan());
    assert_eq!(
        record.lines,
        [format!("cell 0 {} 1", 30 * S + times), "ended 0".to_owned()]
    );
    // One for `x` and one for `idle`.
    assert_eq!(record.hints, 2);
    let expected: Vec<_> = (1..=times).chain([30 * S + times]).collect();
    assert_eq!(record.cycles, expected);
}

#[test]
fn a_source_yields_at_its_times() {
    let mut wiring = Wiring::new();
    let ticks = wiring.node::<Ticking>(every(10 * MS, 3), ());
    wiring.result(ticks);
    let record = simulate(wiring.plan());
    assert_eq!(
        record.lines,
        [
            "cell 0 10000 1",
            "cell 0 20000 2",
            "cell 0 30000 3",
            "ended 0"
        ]
    );
}

#[test]
fn an_input_goes_before_an_alarm() {
    let mut wiring = Wiring::new();
    let x = given(&mut wiring, List::Alarm);
    let made = wiring.node::<Alarmed>((), (x,));
    wiring.result(made);
    let expected = [
        "cell 0 0 1",
        "cell 0 2 2",
        "cell 0 4 -1",
        "cell 0 5 3",
        "cell 0 7 -1",
        "ended 0",
    ];
    assert_eq!(simulate(wiring.plan()).lines, expected);
}

/// CAP-4.
#[test]
fn a_wake_asked_for_in_start_is_the_first_evaluation() {
    let mut wiring = Wiring::new();
    let x = given(&mut wiring, List::Late);
    let made = wiring.node::<AtStart>((), (x,));
    wiring.result(made);
    let record = simulate(wiring.plan());
    assert_eq!(record.lines, ["cell 0 0 5", "ended 0"]);
    assert_eq!(record.cycles, [0, 1]);
}

#[test]
fn a_division_by_zero_is_reported() {
    let mut wiring = Wiring::new();
    let x = given(&mut wiring, List::OneZero);
    let made = wiring.node::<Divides>((), (x,));
    wiring.result(made);
    let record = simulate(wiring.plan());
    assert_eq!(
        record.lines,
        ["cell 0 0 12", "broke 0 numeric.division_by_zero"]
    );
    assert_eq!(record.cycles, [0, 1]);
    let failed = record.failed.expect("it fails");
    assert_eq!(
        failed.to_string(),
        "timers.hgl:40: numeric.division_by_zero, in run of `divides`"
    );
    assert_eq!((failed.first.phase, failed.stop), (Phase::Run, None));
}

/// ERR-17: `over(pass(pass(x))) + div(y)`, wired in this order.
#[test]
fn the_failure_of_the_lower_rank_is_reported_first() {
    let mut wiring = Wiring::new();
    let x = given(&mut wiring, List::OneZero);
    let passed = crate::common::chained(&mut wiring, x, 1);
    let passed = crate::common::chained(&mut wiring, passed, 1);
    let over = wiring.node::<Over>((), (passed,));
    let y = given(&mut wiring, List::Both);
    let divided = wiring.node::<Divides>((), (y,));
    let sum = wiring.node::<Sum>((), (over, divided));
    wiring.result(sum);
    let record = simulate(wiring.plan());
    assert_eq!(
        record.lines,
        ["cell 0 0 13", "broke 0 numeric.division_by_zero"]
    );
    assert_eq!(record.failed.expect("it fails").first.node.name, "divides");
}

#[test]
fn a_start_that_fails_stops_the_one_before() {
    let mut wiring = Wiring::new();
    let x = given(&mut wiring, List::Late);
    let good = wiring.node::<Hooked>(1, (x,));
    let bad = wiring.node::<Hooked>(0, (good,));
    wiring.result(bad);
    let record = simulate(wiring.plan());
    assert_eq!(record.lines, ["broke 0 numeric.division_by_zero"]);
    assert_eq!(record.failed.expect("it fails").first.phase, Phase::Start);
    assert_eq!(log(), ["started 1", "stopped 1"]);
}

/// The cycles of a node that asks for the wakes of `list`, and when it gives 1.
fn asked(list: List) -> (Vec<i64>, Vec<String>) {
    let mut wiring = Wiring::new();
    let after = given(&mut wiring, list);
    let made = wiring.node::<Asks>((), (after,));
    wiring.result(made);
    let mut record = simulate(wiring.plan());
    assert_eq!(record.lines.pop().as_deref(), Some("ended 0"));
    (record.cycles, record.lines)
}

/// CAP-4, CRUN-4: there is no cycle for a wake that was withdrawn.
#[test]
fn only_the_last_wake_asked_for_makes_a_cycle() {
    let one = |at| vec![format!("cell 0 {at} 1")];
    assert_eq!(asked(List::Later), (vec![0, 1, 7], one(7)));
    assert_eq!(asked(List::Earlier), (vec![0, 1, 3], one(3)));
    assert_eq!(asked(List::Cleared), (vec![0, 1], vec![]));
}

/// CAP-4: the hint for 9 is out of date from 1 on. When it comes first, the node has
/// one for 24 already and gets no second.
#[test]
fn a_hint_that_is_out_of_date_is_not_moved() {
    let mut wiring = Wiring::new();
    let x = given(&mut wiring, List::Again);
    let asks = wiring.node::<Asks>((), (x,));
    wiring.result(asks);
    let mut run = Run::start(&Arc::new(wiring.plan()), START, FOREVER).expect("it starts");
    let mut cycles = Vec::new();
    while let Next::Cycle(now) = run.next(Driver::Simulation) {
        cycles.push((now - START, run.hints()));
        run.cycle(now).expect("no node fails");
    }
    // At 1: 9 and that of `x`. At 3: 9, 3 and that of `x`.
    assert_eq!(cycles, [(0, 1), (1, 2), (3, 3), (4, 2), (24, 1)]);
    run.end().expect("it stops");
}

/// CAP-4: a time that has passed gives no wake, and leaves the pending one in
/// place.
#[test]
fn a_wake_in_the_past_is_dropped() {
    let at_5 = vec!["cell 0 5 1".to_owned()];
    assert_eq!(asked(List::Dropped), (vec![0, 1, 2, 5], at_5));
}

/// The mark of a delivery stands around the body of its node, and no longer: a
/// second walk at the same time does not see it.
#[test]
fn a_wake_is_delivered_to_one_evaluation() {
    let mut wiring = Wiring::new();
    let x = given(&mut wiring, List::Late);
    let once = wiring.node::<Once>(OnceAfter { id: 1, after: 5 }, (x,));
    let plan = std::sync::Arc::new(wiring.plan());
    let mut sched = hgl_engine::Sched::new(10, 100);
    let mut made = hgl_engine::Instance::start(&plan, 10, &mut sched).expect("it starts");
    log();
    sched.begin(&mut made, 15).expect("no clock is read");
    made.cycle(15, &mut sched).expect("no node fails");
    made.wake(once.node());
    made.cycle(15, &mut sched).expect("no node fails");
    assert_eq!(log(), ["run 1 woken at 15", "run 1 at 15"]);
}
