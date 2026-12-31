//! A run in real time, by clocks that the test writes, and one that is stepped
//! from outside. Nothing here waits or reads a clock.

use std::sync::Arc;

use hgl_engine::{Driver, FOREVER, Next, NodeId, Refusal, Run, Time, Wiring};

use crate::nodes::{Act, Play, log, play};
use crate::timed::{Once, OnceAfter};

/// A run from 100 on whose nodes wake so long after the start, and a source
/// for what arrives.
fn waking(after: &[i64], end: Time) -> (Run, NodeId) {
    let mut wiring = Wiring::new();
    let source = wiring.node::<Play>(0, ());
    for (after, id) in after.iter().zip(1..) {
        let after = *after;
        wiring.node::<Once>(OnceAfter { id, after }, (source,));
    }
    let run = Run::start(&Arc::new(wiring.plan()), 100, end).expect("it starts");
    log();
    (run, source.node())
}

fn at(clock: Time) -> Driver {
    Driver::RealTime {
        clock,
        arrival: false,
    }
}

fn with_arrival(clock: Time) -> Driver {
    Driver::RealTime {
        clock,
        arrival: true,
    }
}

/// Runs all cycles that follow while the clock says this, and gives their
/// times and what comes then.
fn caught_up(run: &mut Run, clock: Time) -> (Vec<Time>, Next) {
    let mut cycles = Vec::new();
    loop {
        match run.next(at(clock)) {
            Next::Cycle(now) => {
                run.cycle(now).expect("no node fails");
                cycles.push(now);
            }
            next => return (cycles, next),
        }
    }
}

/// CRUN-5, CRUN-3: each wake runs at its own time, also if the clock is far
/// ahead. Two at one time share a cycle.
#[test]
fn a_late_clock_catches_up() {
    let (mut run, _) = waking(&[5, 6, 6, 40], FOREVER);
    assert_eq!(run.next(at(103)), Next::Wait(105));
    assert_eq!(caught_up(&mut run, 120), (vec![105, 106], Next::Wait(140)));
    let mut said = log();
    said.sort_unstable();
    assert_eq!(
        said,
        [
            "run 1 woken at 105",
            "run 2 woken at 106",
            "run 3 woken at 106"
        ]
    );
    assert_eq!(caught_up(&mut run, 140), (vec![140], Next::Wait(FOREVER)));
}

/// CSVC-1: an arrival before a wake has a cycle of its own, and one after it
/// waits for the cycle after.
#[test]
fn an_arrival_has_its_own_cycle() {
    let (mut run, source) = waking(&[50], FOREVER);
    let arrive = |run: &mut Run, clock| {
        play(&[(0, Act::Write(1))]);
        assert_eq!(run.next(with_arrival(clock)), Next::Cycle(clock));
        run.root_mut().wake(source);
        run.cycle(clock).expect("no node fails");
    };
    arrive(&mut run, 120);
    assert_eq!(log(), ["run 0"]);
    // The clock passed the wake at 150: that comes first, without the arrival.
    assert_eq!(run.next(with_arrival(160)), Next::Cycle(150));
    run.cycle(150).expect("no node fails");
    assert_eq!(log(), ["run 1 woken at 150"]);
    arrive(&mut run, 160);
    // The clock stands still: a step of 1 us (CRUN-3), waiting until the clock
    // reaches it (CSVC-1, CRUN-5).
    assert_eq!(run.next(with_arrival(160)), Next::Wait(161));
    assert_eq!(run.next(with_arrival(161)), Next::Cycle(161));
}

/// CRUN-2.
#[test]
fn a_wake_at_the_end_does_not_run() {
    let (mut run, _) = waking(&[49, 50], 150);
    // The end is what is left to wait for, and then there is nothing.
    assert_eq!(run.next(at(120)), Next::Wait(149));
    assert_eq!(caught_up(&mut run, 149), (vec![149], Next::Wait(150)));
    assert_eq!(run.next(with_arrival(150)), Next::End);
    assert_eq!(run.next(Driver::Simulation), Next::End);
    log();
    run.end().expect("it stops");
    // By rank: the two that woke, then the source.
    assert_eq!(log(), ["stop 2", "stop 1", "stop 0 at 149, out never"]);
}

#[test]
fn a_step_past_a_wake_is_refused() {
    let (mut run, _) = waking(&[5], 200);
    let step = |to| Driver::Step { to };
    assert_eq!(run.next(step(110)), Next::Refused(Refusal::WakeBefore(105)));
    assert_eq!(run.next(step(99)), Next::Refused(Refusal::Past));
    assert_eq!(run.next(step(103)), Next::Cycle(103));
    run.cycle(103).expect("no node fails");
    assert_eq!(log(), [""; 0]);
    // The wake was kept, and a step to its time runs it.
    assert_eq!(run.next(step(105)), Next::Cycle(105));
    run.cycle(105).expect("no node fails");
    assert_eq!(log(), ["run 1 woken at 105"]);
    assert_eq!(run.next(step(110)), Next::Cycle(110));
    assert_eq!(run.next(step(200)), Next::Refused(Refusal::End));
}

#[test]
#[should_panic(expected = "a cycle lies at the end of the run or after")]
fn no_cycle_runs_at_the_end() {
    let (mut run, _) = waking(&[], 150);
    let _ = run.cycle(150);
}

/// CRUN-2, CRUN-3. With no stated end, latest_end is still exclusive.
#[test]
fn bounded_run_stops_before_latest_end() {
    use hgl_engine::{Given, RunConfig};

    let mut w = Wiring::new();
    let x = w.replay(vec![(FOREVER - 3, 1), (FOREVER - 2, 2)]);
    w.result(x);
    let given = Given::simulation();
    let bounds = RunConfig::default().bounds(&given).unwrap();
    let mut run = Run::start_with(&Arc::new(w.plan()), bounds, given).unwrap();
    assert_eq!(run.next(Driver::Simulation), Next::Cycle(FOREVER - 2));
    run.cycle(FOREVER - 2).unwrap();
    assert_eq!(run.next(Driver::Simulation), Next::End);
    assert_eq!(run.next(with_arrival(FOREVER - 1)), Next::End);
    assert_eq!(
        run.next(Driver::Step { to: FOREVER - 1 }),
        Next::Refused(Refusal::End)
    );
    run.end().unwrap();
}
