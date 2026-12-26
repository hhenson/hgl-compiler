//! The engine's own `replay`: traces by the calls that a generated `eval` makes.
//! The cells are those of hgraph for the same programs in HGL, which
//! `crates/hgl_rust_driver` compares (hgl-compiler#3098).

use std::sync::Arc;

use hgl_engine::{Driver, FOREVER, Instance, Next, Plan, Run, Sched, Time, Wiring};

use crate::common::START;
use crate::common::timed::{Divides, Sum};
use crate::nodes::log;
use crate::timed::{Breaks, Record, simulate};

/// The plan of `passed(x: cells)`.
fn passed(cells: Vec<(Time, i64)>) -> Plan {
    let mut wiring = Wiring::new();
    let x = wiring.replay(cells);
    wiring.result(x);
    wiring.plan()
}

fn ran(cells: Vec<(Time, i64)>) -> Record {
    simulate(passed(cells))
}

/// CEVAL-2: a silent slot adds no event and an empty list schedules no work, so
/// `[]` and `[_, _]` are the same list and make no cycle.
#[test]
fn a_trace_with_no_value_makes_no_cycle() {
    let record = ran(vec![]);
    assert_eq!(record.lines, ["ended 0"]);
    assert_eq!((record.cycles, record.hints), (vec![], 0));
}

/// `[1, _, 2]`, `[_, _, 3, _]` and `[2us: 5, 7us: 6]`: a cycle for each value and
/// none beside them, one hint at a time (CEVAL-3, TST-6, TST-7).
#[test]
fn each_value_has_a_cycle_of_its_own() {
    for (cells, lines, cycles) in [
        (
            vec![(0, 1), (2, 2)],
            vec!["cell 0 0 1", "cell 0 2 2"],
            vec![0, 2],
        ),
        (vec![(2, 3)], vec!["cell 0 2 3"], vec![2]),
        (
            vec![(2, 5), (7, 6)],
            vec!["cell 0 2 5", "cell 0 7 6"],
            vec![2, 7],
        ),
    ] {
        let mut record = ran(cells);
        assert_eq!(record.lines.pop().as_deref(), Some("ended 0"));
        assert_eq!(
            (record.lines, record.cycles),
            (lines.iter().map(ToString::to_string).collect(), cycles)
        );
        assert_eq!(record.hints, 1);
    }
}

/// CEVAL-3: a value that is there again is published again.
#[test]
fn every_value_is_published_as_it_is() {
    let values = [-1, i64::MAX, i64::MAX, i64::MIN, 0];
    let mut expected: Vec<_> = (0..)
        .zip(values)
        .map(|(at, value)| format!("cell 0 {at} {value}"))
        .collect();
    expected.push("ended 0".to_owned());
    assert_eq!(ran((0..).zip(values).collect()).lines, expected);
}

/// `x + y` with `x: [1, _, 2]` and `y: [10, 20]`.
#[test]
fn two_traces_with_a_value_at_one_time_make_one_cycle() {
    let mut wiring = Wiring::new();
    let x = wiring.replay(vec![(0, 1), (2, 2)]);
    let y = wiring.replay(vec![(0, 10), (1, 20)]);
    let sum = wiring.node::<Sum>((), (x, y));
    wiring.result(sum);
    let record = simulate(wiring.plan());
    assert_eq!(record.cycles, [0, 1, 2]);
    assert_eq!(
        record.lines,
        ["cell 0 0 11", "cell 0 1 21", "cell 0 2 22", "ended 0"]
    );
}

/// The `bool`s of a trace, and a trace that nothing reads (FN-3).
#[test]
fn a_trace_is_of_any_type_and_may_be_unused() {
    let mut wiring = Wiring::new();
    wiring.replay::<i64>(vec![(0, 1), (1, 1)]);
    let flag = wiring.replay(vec![(0, true), (2, false)]);
    wiring.result(flag);
    let plan = Arc::new(wiring.plan());
    assert_eq!(plan.nodes(), 1);
    let mut run = Run::start(&plan, START, FOREVER).expect("it starts");
    let mut seen = Vec::new();
    while let Next::Cycle(now) = run.next(Driver::Simulation) {
        run.cycle(now).expect("no node fails");
        let flag = run.root().result::<bool>().and_then(|flag| flag.value());
        seen.push((now - START, flag.copied()));
    }
    assert_eq!(seen, [(0, Some(true)), (2, Some(false))]);
    run.end().expect("it stops");
}

/// CRUN-2: no cycle runs at the end or after it, and the run ends as any other.
/// The start is that of each run.
#[test]
fn a_run_may_end_before_its_trace() {
    let plan = Arc::new(passed(vec![(0, 1), (2, 2), (3, 3), (9, 4)]));
    for start in [START, START + 500] {
        let mut run = Run::start(&plan, start, start + 3).expect("it starts");
        let mut cycles = Vec::new();
        while let Next::Cycle(now) = run.next(Driver::Simulation) {
            run.cycle(now).expect("no node fails");
            cycles.push(now - start);
        }
        assert_eq!(cycles, [0, 2]);
        run.end().expect("it stops");
        let value = run.root().result::<i64>().and_then(|x| x.value());
        assert_eq!(value, Some(&2));
    }
}

/// A node that fails ends the run with values of the trace to come (CRUN-6).
#[test]
fn a_failure_ends_a_trace() {
    let mut wiring = Wiring::new();
    let x = wiring.replay(vec![(0, 1), (1, 0), (2, 1)]);
    let gives = wiring.node::<Breaks>(1, (x,));
    let made = wiring.node::<Divides>((), (gives,));
    wiring.result(made);
    let record = simulate(wiring.plan());
    assert_eq!(
        record.lines,
        ["cell 0 0 12", "broke 0 numeric.division_by_zero"]
    );
    assert_eq!(record.cycles, [0, 1]);
    assert_eq!(log(), ["init 1", "start 1", "stop 1"]);
}

/// CRUN-3: no cycle runs at `forever` or after it, up to the last `i64`.
#[test]
fn a_time_that_no_run_gets_to_makes_no_cycle() {
    for late in [FOREVER - START, i64::MAX] {
        let record = ran(vec![(1, 1), (late, 2)]);
        assert_eq!(record.lines, ["cell 0 1 1", "ended 0"]);
        assert_eq!(record.cycles, [1]);
    }
}

/// A second walk at one time does not take the next value.
#[test]
fn a_value_is_published_once() {
    let mut wiring = Wiring::new();
    let x = wiring.replay(vec![(0, 1), (4, 2)]);
    wiring.result(x);
    let plan = Arc::new(wiring.plan());
    let mut sched = Sched::new(START, FOREVER);
    let mut made = Instance::start(&plan, START, &mut sched).expect("it starts");
    let value = |made: &Instance| made.result::<i64>().and_then(|x| x.value()).copied();
    for (now, expected) in [(START, 1), (START + 4, 2)] {
        assert_eq!(sched.next(&mut made, Driver::Simulation), Next::Cycle(now));
        sched.begin(&mut made, now).expect("no clock is read");
        for _ in 0..2 {
            made.cycle(now, &mut sched).expect("no node fails");
            assert_eq!(value(&made), Some(expected));
            made.wake(x.node());
        }
        made.cycle(now, &mut sched).expect("no node fails");
    }
    assert_eq!(sched.next(&mut made, Driver::Simulation), Next::End);
    made.end(sched.given()).expect("it stops");
}

#[test]
#[should_panic(expected = "the cells of a trace have rising times, from 0 on")]
fn times_that_do_not_rise_are_refused() {
    passed(vec![(1, 1), (1, 2)]);
}

#[test]
#[should_panic(expected = "the cells of a trace have rising times, from 0 on")]
fn a_time_before_the_start_is_refused() {
    passed(vec![(-1, 1), (1, 2)]);
}
