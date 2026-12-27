//! COUNTS. Only virtual input time advances. No duration is a gate.

use std::sync::Arc;

use crate::common::members::{Act::Set, Count, Div, MAP, dict, drive, gives};
use crate::common::{Alone, Step, Ticks, chained};
use crate::{CapturedError, Dict, In, Join, Wiring, trial};

/// A million subsequent source publications. Neither the host nor any
/// node in it or below its error is evaluated again.
#[test]
fn permanent_failure_retires_the_host() {
    let mut w = Wiring::new();
    let later = if cfg!(miri) { 10 } else { 1_000_000 };
    let tick = w.node::<Ticks>(later + 1, ());
    let c = w.capture_with_restart(MAP, false, |p| {
        let x = p.outer(tick);
        // Ticks starts at one. Only the first divisor is zero.
        let divisor = p.node::<Step>(-1, (x,));
        p.node::<Div>((), (divisor,))
    });
    w.result(c.error);
    let mut run = Alone::start(&Arc::new(w.plan()), 1).unwrap();
    run.wake(tick.node());
    run.cycle(1).unwrap();
    let error = run.result::<CapturedError>().unwrap();
    assert!(error.modified());
    assert_eq!(
        error.value().unwrap().failure.code,
        "numeric.division_by_zero"
    );
    trial::counts();
    for now in 2..=later + 1 {
        run.wake(tick.node());
        run.cycle(now).unwrap();
    }
    assert_eq!(trial::counts().nodes, later as usize);
    assert_eq!(
        run.result::<CapturedError>().unwrap().last_modified(),
        Some(1)
    );
    run.stop().unwrap();
}

/// The unused tail is live by FN-3 but never walked. The width of the
/// due set costs only its depth when the head fails.
#[test]
fn failure_does_not_walk_the_tail() {
    let mut w = Wiring::new();
    let c = w.capture(MAP, |p| {
        let x = p.replay(vec![(0, 0)]);
        let fail = p.node::<Div>((), (x,));
        chained(p, fail, if cfg!(miri) { 8 } else { 10_000 })
    });
    w.result(c.error);
    drive(
        w,
        |_| {
            trial::counts();
        },
        |_, error: In<'_, CapturedError>| {
            let counts = trial::counts();
            assert!(error.modified());
            // Host, source, division, error notification.
            assert_eq!(counts.nodes, 4);
            assert!(counts.words < 40);
        },
    )
    .unwrap();
}

/// Pauses between member writes and the host epilogue cannot start a
/// second walk, swallow the failure or lose a completed member.
#[test]
fn paused_map_finishes_each_due_member_once() {
    for seed in 0..if cfg!(miri) { 1 } else { 30 } {
        let _waits = trial::wait_one_in(Some(2), seed);
        let mut w = Wiring::new();
        let d = dict(
            &mut w,
            vec![(0, vec![Set(1, 0), Set(2, 4)]), (1, vec![Set(1, 6)])],
        );
        let c = w.capture(MAP, |p| {
            let d = p.outer(d);
            p.map(MAP, Join::Inner, (d,), |m, (x,)| {
                let v = m.node::<Div>((), (x,));
                m.node::<Count>((), (v,))
            })
        });
        w.result(c.value);
        gives::<Dict<i64, i64>>(w, &["0 {2: 103}", "1 {1: 102, 2: 103}"]);
    }
}
