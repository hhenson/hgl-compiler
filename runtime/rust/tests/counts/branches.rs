//! CTRL-2. The host runs one child only and shares one frame across arms.
//! Count the retained bytes separately from the allocation-free cycles.

use super::counted;
use crate::common::branches::{
    EarlierAlarm, IF, SWITCH, StoppingCounter, TogetherAlarm, Toggle, Total, desc, map_counts,
    map_in_branch,
};
use crate::common::keyed::Counted;
use crate::common::members::{
    Act::{self, Remove, Set},
    Both, MAP, Script, dict, drive,
};
use crate::common::timed::Sum;
use crate::common::waits::{Earliest, PastAlarm};
use crate::common::{Alone, START, Ticks};
use hgl_engine::{
    Alarm, Cx, Dict, Fault, In, Join, NodeDesc, Out, Piece, Time, Timer, Wire, Wiring, stored,
};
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
        let key = m.key::<i64>();
        m.switch(SWITCH, key, |cases| {
            cases.default(|b| {
                let x = b.outer(x);
                b.node::<Counted>((), (x,))
            })
        })
    });
}

/// CTRL-2, MAP-7. Removing key 1 leaves key 2 in slot 1. On return
/// it takes slot 0, whose switch previously selected a different case.
#[test]
fn member_switch_follows_held_key() {
    check_reentry(
        3,
        1,
        vec![
            (0, vec![Set(1, 7), Set(2, 8)]),
            (2, vec![Remove(1), Set(2, 9)]),
        ],
        |m, _, x| {
            let key = m.key();
            m.switch(SWITCH, key, |cases| {
                for label in [1, 2] {
                    cases.case(label, |b| {
                        let x = b.outer(x);
                        b.node::<Counted>((), (x,))
                    });
                }
            })
        },
    );
}

/// CTRL-2, END-10. Retiring a live subscription and starting a fresh
/// one for the same key must both reuse the map's capacity.
#[test]
fn map_reuses_subscriptions() {
    for keys in [1, 5] {
        // Grow one key at a time, then retire and restore all of them at once.
        let mut inputs = vec![(0, vec![Set(1, 7)])];
        inputs.extend((2..=keys).map(|key| (key, vec![Set(key, 7)])));
        check_reentry((keys + 1).max(3), keys, inputs, |m, d, _| {
            let key = m.key();
            let all = m.outer_dict(d);
            let x = m.select(all, key);
            m.node::<Counted>((), (x,))
        });
    }
}

/// CTRL-2, MAP-5/7. The right side reserves slot zero for key 1.
/// On return the left side presents four unmatched keys before it.
#[test]
fn inner_join_reuses_member_and_subscription() {
    check_inner_join(true);
}

/// CTRL-2, MAP-5. A sparse join needs its warmed frame even without a
/// subscription or a nested host to keep track of the returning key.
#[test]
fn inner_join_reuses_member_alone() {
    check_inner_join(false);
}

fn check_inner_join(select: bool) {
    let mut w = Wiring::new();
    let side = w.replay(vec![(0, false), (1, true), (3, false), (4, true)]);
    let other = w.replay(vec![(0, 99)]);
    let keys = [2, 3, 4, 5, 1].map(|key| Set(key, 7));
    let left = dict(&mut w, vec![(0, vec![Act::Clear]), (2, keys.into())]);
    let right = dict(&mut w, vec![(0, vec![Set(1, 7)])]);
    let result = w.if_else(
        IF,
        side,
        |a| {
            let left = a.outer(left);
            let right = a.outer(right);
            let counts = a.map(MAP, Join::Inner, (left, right), |m, (_, value)| {
                let value = if select {
                    let key = m.key();
                    let all = m.outer_dict(right);
                    m.select(all, key)
                } else {
                    value
                };
                m.node::<Counted>((), (value,))
            });
            a.node::<Total>((), (counts,))
        },
        |b| b.outer(other),
    );
    count_flips(w, result, (2, 1), &[(3, Some(99)), (4, Some(1))]);
}

/// Each alarm fires before the next one is set.
const STAGGERED: [hgl_engine::Time; 5] = [1, 6, 11, 16, 21];

/// CTRL-2, TIME-11. All five members ask for the same time on re-entry.
#[test]
fn member_alarms_on_return() {
    check_member_alarms::<PastAlarm>();
}

/// CTRL-2, TIME-11. Five starts ask for 32, then five runs ask for 31.
/// The replacement hints must fit and cause no cycle at 32.
#[test]
fn earlier_alarms_on_return() {
    check_member_alarms::<EarlierAlarm>();
}

fn check_member_alarms<P: Piece<Consts = (), In = (i64,), Out = i64>>() {
    let mut w = Wiring::new();
    let side = w.replay(vec![(0, false), (1, true), (26, false), (27, true)]);
    let inputs = (1..=5)
        .zip(STAGGERED)
        .map(|(key, at)| (at, vec![Set(key, 1)]));
    let d = dict(&mut w, inputs.collect());
    let result = map_counts(&mut w, side, d, Some(99), |m, _, x| m.node::<P>((), (x,)));
    check_alarms(w, result, (25, -5));
}

/// CTRL-2, TIME-11. The branch's own queue receives five hints too.
#[test]
fn flat_alarms_on_return() {
    let mut w = Wiring::new();
    let side = w.replay(vec![(0, false), (1, true), (26, false), (27, true)]);
    let other = w.replay(vec![(0, 99)]);
    let inputs = STAGGERED.map(|at| w.replay(vec![(at, 1)]));
    let result = w.if_else(
        IF,
        side,
        |a| {
            let alarms = inputs.map(|x| {
                let x = a.outer(x);
                a.node::<PastAlarm>((), (x,))
            });
            alarms
                .into_iter()
                .reduce(|x, y| a.node::<Sum>((), (x, y)))
                .unwrap()
        },
        |b| b.outer(other),
    );
    check_alarms(w, result, (25, -5));
}

/// CTRL-2. No hint until both held inputs look new on return.
#[test]
fn first_alarms_on_return() {
    let mut w = Wiring::new();
    let side = w.replay(vec![(0, false), (1, true), (26, false), (27, true)]);
    let other = w.replay(vec![(0, 99)]);
    let x = w.replay(vec![(1, 1)]);
    let y = w.replay(vec![(6, 1)]);
    let result = w.if_else(
        IF,
        side,
        |a| {
            let inputs = (a.outer(x), a.outer(y));
            a.node::<TogetherAlarm>((), inputs)
        },
        |b| b.outer(other),
    );
    check_alarms(w, result, (6, 0));
}

/// CTRL-2, MAP-5. Neither the branch nor its map has queued a hint
/// when the two split entries first arrive on separate walks.
#[test]
fn first_member_alarms_on_return() {
    let mut w = Wiring::new();
    let side = w.replay(vec![(0, false), (1, true), (26, false), (27, true)]);
    let other = w.replay(vec![(0, 99)]);
    let x = dict(&mut w, vec![(1, vec![Set(1, 1)])]);
    let y = dict(&mut w, vec![(6, vec![Set(1, 1)])]);
    let result = w.if_else(
        IF,
        side,
        |a| {
            let splits = (a.outer(x), a.outer(y));
            let alarms = a.map(MAP, Join::Outer, splits, |m, inputs| {
                m.node::<TogetherAlarm>((), inputs)
            });
            a.node::<Total>((), (alarms,))
        },
        |b| b.outer(other),
    );
    check_alarms(w, result, (6, 0));
}

fn check_alarms(w: Wiring, result: Wire<i64>, before: (hgl_engine::Time, i64)) {
    let (last, _) = count_flips(
        w,
        result,
        before,
        &[(26, Some(99)), (27, Some(5)), (31, Some(-5))],
    );
    assert_eq!(last, 31, "a superseded hint must not wake the graph");
}

stored! { struct Delays { initial: Time, earlier: Time } }
stored! { struct AlarmSink { alarm: Alarm } }

impl Piece for AlarmSink {
    const DESC: &'static NodeDesc = &desc("alarm sink", 103);
    const STARTS: bool = true;
    const SINK: bool = true;
    type Consts = Delays;
    type In = (i64,);
    type Out = ();

    fn init(_: &Delays) -> Result<Self, Fault> {
        Ok(Self {
            alarm: Alarm::new(),
        })
    }

    fn timer(&mut self) -> Option<Timer<'_>> {
        Some(Timer::Alarm(&mut self.alarm))
    }

    fn start(&mut self, delays: &Delays, cx: &mut Cx<'_>) -> Result<(), Fault> {
        self.alarm.after(delays.initial, cx, Self::DESC.at)
    }

    fn run(
        &mut self,
        delays: &Delays,
        (x,): (In<'_, i64>,),
        _: &mut Out<'_, ()>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if x.modified() {
            self.alarm.after(delays.earlier, cx, Self::DESC.at)?;
        }
        Ok(())
    }
}

fn alarm_sinks<const N: usize>(
    w: &mut Wiring,
    x: Wire<i64>,
    initial: [Time; N],
    earlier: [Time; N],
) {
    for (initial, earlier) in initial.into_iter().zip(earlier) {
        w.node::<AlarmSink>(Delays { initial, earlier }, (x,));
    }
}

/// CTRL-2, TIME-11. Warm the arm with no input, then publish while away.
/// At START + 3 the low five bits of NumberHasher give buckets 0 through
/// 27 in a 32-bucket index. The first replacement needs bucket 28 while
/// the old bucket still counts against capacity.
#[test]
fn clustered_alarms_on_return() {
    let initial = [
        49, 77, 36, 39, 169, 123, 40, 28, 32, 66, 30, 41, 33, 55, 58, 51, 26, 63, 130, 45, 64, 42,
        101, 27, 31, 78, 37, 62,
    ];
    let earlier = 25;
    let mut w = Wiring::new();
    let side = w.replay(vec![(0, false), (1, true), (2, false), (3, true)]);
    let held = w.replay(vec![(2, 5)]);
    let other = w.replay(vec![(0, 99)]);
    let result = w.if_else(
        IF,
        side,
        |a| {
            let x = a.outer(held);
            alarm_sinks(a, x, initial, [earlier; 28]);
            x
        },
        |b| b.outer(other),
    );
    let checks = [(2, Some(99)), (3, Some(5)), (3 + earlier, Some(5))];
    assert_eq!(count_flips(w, result, (0, 99), &checks), (3 + earlier, 5));
}

/// CTRL-2, TIME-11. Three members start in turn and share deadlines.
/// The first start fills the index in part.
#[test]
fn clustered_member_alarms_on_return() {
    let initial = [65, 70, 72, 78, 92, 114, 125, 132];
    let earlier = [13, 18, 20, 24, 26, 30, 45, 52];
    let mut w = Wiring::new();
    let side = w.replay(vec![(0, false), (1, true), (2, false), (3, true)]);
    let d = dict(&mut w, vec![(0, vec![Set(1, 1), Set(2, 1), Set(3, 1)])]);
    let result = map_counts(&mut w, side, d, Some(99), |m, _, x| {
        alarm_sinks(m, x, initial, earlier);
        m.node::<Counted>((), (x,))
    });
    let mut checks = vec![(2, Some(99)), (3, Some(3))];
    checks.extend(earlier.map(|delay| (3 + delay, Some(3))));
    let (last, cycles) = count_flips(w, result, (1, 3), &checks);
    assert_eq!(last, 3 + earlier[7]);
    assert_eq!(cycles, 2 + checks.len(), "stale deadline woke the graph");
}

/// CTRL-2, TIME-11. Two timers per member. One wakes after four
/// microseconds, the other after the delay given by its input.
#[test]
fn distinct_alarms_on_return() {
    let mut w = Wiring::new();
    let side = w.replay(vec![(0, false), (1, true), (31, false), (32, true)]);
    let inputs = (1..=5).map(|key| (6 * key - 5, vec![Set(key, key)]));
    let d = dict(&mut w, inputs.collect());
    let result = map_counts(&mut w, side, d, Some(99), |m, _, x| {
        let fixed = m.node::<PastAlarm>((), (x,));
        let varying = m.node::<Earliest>((), (x,));
        m.node::<Sum>((), (fixed, varying))
    });
    count_flips(
        w,
        result,
        (30, -10),
        &[
            (31, Some(99)),
            (32, Some(30)),
            (33, Some(28)),
            (34, Some(25)),
            (35, Some(21)),
            (36, Some(-4)),
            (37, Some(-10)),
        ],
    );
}

/// CTRL-2. Each member wants two distinct keys, one absent (END-10).
/// The list of changes has to hold six heads even with just three members.
#[test]
fn subscriptions_can_outnumber_members() {
    let inputs = (1..=3).map(|key| (key, vec![Set(key, key + 10)])).collect();
    check_reentry(4, 3, inputs, |m, d, other| {
        let key = m.key();
        let all = m.outer_dict(d);
        let a = m.select(all, key);
        let b = m.select(all, other);
        let both = m.node::<Both>((), (a, b));
        m.node::<Counted>((), (both,))
    });
}

fn check_reentry(
    exit: hgl_engine::Time,
    fresh_total: i64,
    inputs: Script<Vec<Act>>,
    member: impl FnOnce(&mut Wiring, Wire<Dict<i64, i64>>, Wire<i64>) -> Wire<i64>,
) {
    let mut w = Wiring::new();
    let side = w.replay(vec![(0, false), (1, true), (exit, false), (exit + 1, true)]);
    let d = dict(&mut w, inputs);
    let result = map_counts(&mut w, side, d, Some(99), member);
    count_flips(
        w,
        result,
        (2, 2),
        &[(exit, Some(99)), (exit + 1, Some(fresh_total))],
    );
}

/// END-4. Ending a map needs no list of deferred removals.
#[test]
fn map_stops_without_allocating() {
    check_map_flip(Some(99), |m, x| m.node::<StoppingCounter>((), (x,)));
}

fn check_map_flip(other: Option<i64>, member: impl FnOnce(&mut Wiring, Wire<i64>) -> Wire<i64>) {
    let mut w = Wiring::new();
    let result = map_in_branch(&mut w, other, member);
    // CTRL-2, END-10. Held keys, different keys, then a return
    // after all members had left before the previous exit.
    let flips = [
        (3, other),
        (4, Some(2)),
        (5, other),
        (7, Some(2)),
        (9, other),
        (11, Some(2)),
    ];
    count_flips(
        w,
        result,
        (2, 3),
        if other.is_some() { &flips } else { &flips[..2] },
    );
}

fn count_flips(
    mut w: Wiring,
    result: Wire<i64>,
    before_flip: (hgl_engine::Time, i64),
    flips: &[(hgl_engine::Time, Option<i64>)],
) -> (Time, usize) {
    w.result(result);
    let mut last = 0;
    let mut cycles = 0;
    let before = Cell::new(super::counts());
    let mut measured = Vec::with_capacity(flips.len());
    drive(
        w,
        |_| before.set(super::counts()),
        |time, result: In<'_, i64>| {
            let made = super::counts() - before.get();
            last = time;
            cycles += 1;
            if time == before_flip.0 {
                assert_eq!(result.value(), Some(&before_flip.1));
            }
            if let Some(&(at, expected)) = flips.get(measured.len())
                && time == at
            {
                assert_eq!(result.value().copied(), expected);
                measured.push((time, made));
            }
        },
    )
    .unwrap();
    assert_eq!(measured.len(), flips.len());
    assert!(
        measured.iter().all(|(_, made)| made.allocations == 0),
        "{measured:?}"
    );
    (last, cycles)
}

/// CTRL-2, CTRL-13. One map member visits every equal-sized arm once.
/// Each counter starts fresh in the same space (dynamic-children §3).
#[test]
fn bounded_member_switch_storage() {
    let visit = |arms| {
        let mut w = Wiring::new();
        let inputs = (0..arms).map(|i| (i, vec![Set(1, i)])).collect();
        let d = dict(&mut w, inputs);
        let results = w.map(MAP, Join::Inner, (d,), |m, (x,)| {
            m.switch(SWITCH, x, |cases| {
                for i in 0..arms {
                    cases.case(i, |b| {
                        let x = b.outer(x);
                        b.node::<Counted>((), (x,))
                    });
                }
            })
        });
        let total = w.node::<Total>((), (results,));
        w.result(total);
        let mut before = super::counts();
        let mut warm = before;
        let mut last = before;
        let mut visits = 0;
        drive(
            w,
            |t| {
                if t == 0 {
                    before = super::counts();
                }
            },
            |t, result: In<'_, i64>| {
                assert_eq!(t, visits);
                visits += 1;
                assert!(result.modified());
                assert_eq!(result.value(), Some(&1));
                last = super::counts();
                if t == 0 {
                    warm = last;
                }
            },
        )
        .unwrap();
        assert_eq!(visits, arms);
        println!(
            "{arms} arms, first {:?}, further {:?}",
            warm - before,
            last - warm
        );
        (warm - before, last - warm)
    };
    let (one, _) = visit(1);
    let (first, further) = visit(100);
    assert_eq!(further, super::NOTHING);
    assert_eq!(first, one);
}
