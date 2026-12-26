//! CTRL-2. The host runs one child only and reuses each visited slab.
//! Count the retained bytes separately from the allocation-free cycles.

use super::counted;
use crate::common::branches::{IF, SWITCH, StoppingCounter, Toggle, desc, map_in_branch};
use crate::common::keyed::Counted;
use crate::common::members::drive;
use crate::common::{Alone, START, Ticks};
use hgl_engine::{Cx, Fault, In, NodeDesc, Out, Piece, Wire, Wiring, stored};
use std::cell::Cell;
use std::sync::Arc;

thread_local! {
    static RUNS: Cell<[usize;2]> = const { Cell::new([0;2]) };
}

stored! { struct Probe {} }
impl Piece for Probe {
    const DESC: &'static NodeDesc = &desc("probe", 1);
    type Consts = i64;
    type In = (i64,);
    type Out = i64;

    fn init(_: &i64) -> Result<Self, Fault> {
        Ok(Self {})
    }

    fn run(
        &mut self,
        id: &i64,
        (x,): (In<'_, i64>,),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let mut runs = RUNS.get();
        runs[*id as usize] += 1;
        RUNS.set(runs);
        out.write(*x.value().unwrap());
        Ok(())
    }
}

fn probe(b: &mut Wiring, id: i64, x: Wire<i64>) -> Wire<i64> {
    let x = b.outer(x);
    b.node::<Probe>(id, (x,))
}

/// CTRL-2, CTRL-13. Both children read x. Every selector tick flips
/// branches. Every input tick must reach only the selected child.
#[test]
fn flips_ticks_and_quiet_cycles() {
    let mut w = Wiring::new();
    let key = w.node::<Toggle>((), ());
    let x = w.node::<Ticks>(100, ());
    let result = w.switch(SWITCH, key, |cases| {
        cases.case(true, |b| probe(b, 0, x));
        cases.default(|b| probe(b, 1, x));
    });
    w.result(result);
    let plan = Arc::new(w.plan());
    let mut run = Alone::start(&plan, START).unwrap();
    let mut now = START;
    let mut cycle = |flip: bool, tick: bool, expected: [usize; 2]| {
        now += 1;
        let ((), made) = counted(|| {
            if flip {
                run.wake(key.node());
            }
            if tick {
                run.wake(x.node());
            }
            run.cycle(now).unwrap();
        });
        assert_eq!(RUNS.take(), expected);
        made
    };
    let first = cycle(true, true, [1, 0]);
    let second = cycle(true, false, [0, 1]);
    println!(
        "frame {} bytes, retained at each first selection {first:?} {second:?}",
        plan.frame_bytes()
    );
    for _ in 0..10 {
        assert_eq!(cycle(true, false, [1, 0]).allocations, 0);
        assert_eq!(cycle(true, false, [0, 1]).allocations, 0);
        assert_eq!(cycle(false, true, [0, 1]).allocations, 0);
        assert_eq!(cycle(false, false, [0, 0]).allocations, 0);
    }
    run.stop().unwrap();
}

/// CTRL-2. The inner selector stays held across A → B → A. The counter
/// must start over each time A returns, using the same frame storage.
#[test]
fn nested_flips_reuse_storage() {
    let mut w = Wiring::new();
    let side = w.node::<Toggle>((), ());
    let key = w.node::<Ticks>(1, ());
    let x = w.node::<Ticks>(100, ());
    let result = w.if_else(
        IF,
        side,
        |a| {
            let key = a.outer(key);
            let x = a.outer(x);
            a.switch(SWITCH, key, |cases| {
                cases.case(1, |b| {
                    let x = b.outer(x);
                    b.node::<Counted>((), (x,))
                });
            })
        },
        |b| b.outer(x),
    );
    w.result(result);
    let plan = Arc::new(w.plan());
    let mut run = Alone::start(&plan, START).unwrap();
    let mut now = START;
    run.wake(key.node());
    run.wake(x.node());
    let mut cycle = |node, expected| {
        now += 1;
        let ((), made) = counted(|| {
            run.wake(node);
            run.cycle(now).unwrap();
        });
        assert_eq!(run.result::<i64>().unwrap().value(), Some(&expected));
        made
    };
    let first = cycle(side.node(), 1);
    assert_eq!(cycle(x.node(), 2).allocations, 0);
    let second = cycle(side.node(), 2);
    println!(
        "nested frame {} bytes, retained at each first selection {first:?} {second:?}",
        plan.frame_bytes()
    );
    for tick in 3..13 {
        assert_eq!(cycle(side.node(), 1).allocations, 0);
        assert_eq!(cycle(x.node(), 2).allocations, 0);
        assert_eq!(cycle(side.node(), tick).allocations, 0);
    }
    run.stop().unwrap();
}

/// CTRL-2, MAP-7. At 4us the same two keys start fresh counters. The
/// branch already has room for them from the tick at 2us.
#[test]
fn map_reuses_storage_for_held_keys() {
    for other in [None, Some(99)] {
        check_map_flip(other, |m, x| m.node::<Counted>((), (x,)));
    }
}

/// CTRL-2, MAP-7. Each returning member needs its own switch storage.
#[test]
fn map_reuses_member_switches() {
    check_map_flip(Some(99), |m, x| {
        let key = m.key();
        m.switch(SWITCH, key, |cases| {
            cases.default(|b| {
                let x = b.outer(x);
                b.node::<Counted>((), (x,))
            })
        })
    });
}

/// END-4. Ending a map needs no list of deferred removals.
#[test]
fn map_stops_without_allocating() {
    check_map_flip(Some(99), |m, x| m.node::<StoppingCounter>((), (x,)));
}

fn check_map_flip(other: Option<i64>, member: impl FnOnce(&mut Wiring, Wire<i64>) -> Wire<i64>) {
    let mut w = Wiring::new();
    let result = map_in_branch(&mut w, other, member);
    w.result(result);
    let before = Cell::new(super::counts());
    let mut returns = 0;
    drive(
        w,
        |_| before.set(super::counts()),
        |time, result: In<'_, i64>| {
            let made = super::counts() - before.get();
            if time == 2 {
                assert_eq!(result.value(), Some(&3));
            }
            if matches!(time, 3 | 5 | 9) {
                assert_eq!(result.value().copied(), other);
                assert_eq!(made.allocations, 0, "time={time} {made:?}");
            }
            // CTRL-2, END-10. Held keys, different keys, then a return
            // after all members had left before the previous exit.
            if matches!(time, 4 | 7 | 11) {
                assert_eq!(result.value(), Some(&2));
                assert_eq!(made.allocations, 0, "time={time} {made:?}");
                returns += 1;
            }
        },
    )
    .unwrap();
    assert_eq!(returns, if other.is_some() { 3 } else { 1 });
}
