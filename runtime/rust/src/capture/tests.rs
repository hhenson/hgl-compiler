//! COUNTS. Only virtual input time advances. No duration is a gate.

use std::sync::Arc;

use crate::common::branch_parts::tell;
use crate::common::members::{Act::Set, Count, Div, MAP, dict, drive, gives, said};
use crate::common::{Alone, Step, Ticks, branches::Check, branches::IF};
use crate::{CapturedError, Dict, In, Join, Wiring, trial, trial::drive_working};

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
    let before = run.given().state.work.get().evaluated;
    for now in 2..=later + 1 {
        run.wake(tick.node());
        run.cycle(now).unwrap();
    }
    assert_eq!(
        run.given().state.work.get().evaluated - before,
        later as u64
    );
    assert_eq!(
        run.result::<CapturedError>().unwrap().last_modified(),
        Some(1)
    );
    run.stop().unwrap();
}

/// ERR-8.5. Each graph is asked once for each leaf that it gives on, however deep the
/// selections around it are.
#[test]
fn a_failure_asks_each_graph_once_for_a_leaf() {
    const LEAVES: usize = 8;
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 1), (1, 0)]);
    let on = w.replay(vec![(0, true)]);
    let c = w.capture_with_restart(MAP, false, |p| {
        let (x, on) = (p.outer(x), p.outer(on));
        p.node::<Check>((), (x,));
        p.if_then(IF, on, |p| {
            let (x, on) = (p.outer(x), p.outer(on));
            p.if_then(IF, on, |p| [p.outer(x); LEAVES])
        })
    });
    tell(&mut w, 0, c.value[0]);
    w.result(c.error);
    trial::counts();
    drive::<CapturedError>(w, |_| {}, |_, _| {}).unwrap();
    // The part, the selection in it, and the one in that.
    assert_eq!(trial::counts().reached, 3 * LEAVES);
}

/// ERR-8. All readers of the source are due together. The first
/// fails, leaving a dense set of independent sinks below the root.
#[test]
fn failure_does_not_walk_the_tail() {
    let _watch = trial::watch_end();
    let mut w = Wiring::new();
    let width: usize = if cfg!(miri) { 128 } else { 10_000 };
    let c = w.capture(MAP, |p| {
        let x = p.replay(vec![(0, 0)]);
        let first = p.node::<Div>((), (x,));
        for _ in 0..width {
            p.node::<Check>((), (x,));
        }
        first
    });
    w.result(c.error);
    drive_working(
        w,
        |_| {
            trial::counts();
        },
        |work, _, error: In<'_, CapturedError>| {
            let counts = trial::counts();
            assert!(error.modified());
            // Host, source, division, error notification.
            assert_eq!(work.evaluated, 4);
            assert!(counts.pending_words > width / 64);
            assert_eq!(counts.cleared_words, 1);
            assert_eq!(counts.end_accesses, 1);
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

/// ERR-7, TIME-3. A tick of one part wakes no node of the other one. Both tick at first,
/// then the second alone, then the first alone.
#[test]
fn a_part_wakes_its_own_readers() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 1), (2, 2)]);
    let y = w.replay(vec![(0, 7), (1, 8)]);
    let c = w.capture(MAP, |p| [p.outer(x), p.outer(y)]);
    for (number, part) in c.value.into_iter().enumerate() {
        tell(&mut w, number as i64, part);
    }
    w.result(x);
    said();
    let (mut nodes, mut sofar) = (Vec::new(), 0);
    drive_working(
        w,
        |_| {},
        |work, _, _: In<'_, i64>| {
            nodes.push(work.evaluated - sofar);
            sofar = work.evaluated;
        },
    )
    .unwrap();
    // Both sources, the host and the reader of each part. Later the source that ticks, the
    // host and the reader of its part: no node lies between them.
    assert_eq!(nodes, [5, 3, 3]);
    assert_eq!(said(), ["0 1", "1 7", "1 8", "0 2"]);
}
