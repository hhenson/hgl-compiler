//! What only a test inside the engine can see of a mesh in a graph: walks
//! that pause anywhere, and how many nodes a tick reaches.

use super::InstanceKey;
use super::graph_tests::moving_reader;
use crate::branch::Told;
use crate::common::members::Act::Set;
use crate::common::members::{Both, Div, MAP, dict, drive, said};
use crate::common::refs::{row, shows};
use crate::composite::Touched;
use crate::memory::{Lower, Stamped};
use crate::outer::{Parent, Splits, Up};
use crate::refs::To;
use crate::views::News;
use crate::{Dict, In, Join, Out, Time, Wiring, Work, trial, trial::drive_working};

fn id() -> InstanceKey {
    InstanceKey::default()
}

/// MESH-5, MESH-6, condition 6. Each of the two members has the number of its
/// evaluations in its value. In 3 each asks the other in a `capture`, and the
/// `err` of a circle is 0 here, by which the part divides. However the walks
/// are cut, the result ran once, in the cycle 1.
#[test]
fn a_broken_circle_ends_the_same_through_any_pause() {
    for seed in 0..if cfg!(miri) { 1 } else { 30 } {
        let _waits = trial::wait_one_in(Some(3), seed);
        shows("_ 10100 _ 0 10100", |w| {
            let key = row(w, "2");
            w.mesh(
                |_, key: &i64| usize::from(*key != 1),
                |all| {
                    for (own, base) in [(4_i64, (2, 2_i64)), (1, (0, 1))] {
                        all.add(
                            |w, _| {
                                let own = w.replay(vec![(0, own)]);
                                let base = w.replay(vec![base]);
                                let kept = w.capture(MAP, |p| {
                                    let base = p.outer(base);
                                    let price = p.ask(id(), base, |v: &i64| *v);
                                    p.node::<Div>((), (price,))
                                });
                                w.node::<Both>((), (own, kept.value))
                            },
                            |_| 0_i64,
                        );
                    }
                },
                |w, asks| asks.ask(w, id(), key, |v: &i64| *v),
            )
        });
    }
    said();
}

/// MESH-3, TIME-10. One member of many ticks. Of the entries that ask for one
/// each, that one alone is walked.
#[test]
fn a_tick_reaches_the_asker_of_its_member_alone() {
    let n = if cfg!(miri) { 10 } else { 1000 };
    let mut w = Wiring::new();
    let who = dict(&mut w, vec![(0, (0..n).map(|key| Set(key, key)).collect())]);
    let prices = w.mesh(
        |_, key: &i64| usize::from(*key != 0),
        |all| {
            all.add(|w, _| w.replay(vec![(0, 7_i64), (1, 8)]), |_| -1_i64);
            all.add(|_, key| key, |_| -1_i64);
        },
        |w, asks| {
            w.map(MAP, Join::Inner, (who,), |m, (key,)| {
                asks.in_member(m).ask(m, id(), key, |v: &i64| *v)
            })
        },
    );
    w.result(prices);
    let mut reached = Vec::new();
    let mut sofar = Work::default();
    drive_working(
        w,
        |_| {
            trial::counts();
        },
        |work, time, prices: In<'_, Dict<i64, i64>>| {
            let members = work.members_visited - sofar.members_visited;
            let nodes = work.evaluated - sofar.evaluated;
            sofar = work;
            let first = prices.get(0).and_then(|price| price.value()).copied();
            reached.push((time, first, members));
            if time == 2 {
                // The source, the mesh, the map, its asker and the gather.
                assert_eq!((nodes, trial::counts().told), (5, 0));
            }
        },
    )
    .unwrap();
    let all = n as u64;
    assert_eq!(
        reached,
        [(0, None, all), (1, Some(7), all), (2, Some(8), 1)]
    );
}

/// A graph without a mesh does no work for one: graphs of every host, with
/// references, collections, a `capture` that restarts, and values that a branch or a
/// `capture` copies part by part. That the count sees the work where there is a mesh
/// is the second half.
#[test]
fn a_graph_without_a_mesh_does_no_work_for_one() {
    let steps = if cfg!(miri) { 10 } else { 300 };
    trial::counts();
    crate::common::members::random(1, steps);
    crate::common::members::random_nested(1, steps);
    crate::common::branches::random(1, steps);
    crate::common::branch_parts::random_parts(1, steps);
    crate::common::refs_model::random_refs(1, steps);
    let mut w = Wiring::new();
    let by = row(&mut w, "2 0 1 4");
    let kept = w.capture(MAP, |part| {
        let by = part.outer(by);
        part.node::<Div>((), (by,))
    });
    w.result(kept.value);
    drive(w, |_| {}, |_, _: In<'_, i64>| {}).unwrap();
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 1_i64), (1, 2), (2, 3)]);
    let y = w.replay(vec![(0, 4_i64), (2, 5)]);
    let parts = w.capture(MAP, |part| [part.outer(x), part.outer(y)]);
    w.result(parts.value[0]);
    let mut values: Vec<i64> = Vec::new();
    let see = |_, part: In<'_, i64>| values.extend(part.value().filter(|_| part.modified()));
    drive(w, |_| {}, see).unwrap();
    assert_eq!(values, [1, 2, 3]);
    let mut w = Wiring::new();
    let who = dict(&mut w, vec![(0, vec![Set(1, 4)]), (1, vec![Set(1, 5)])]);
    let shares = w.map(MAP, Join::Inner, (who,), |m, (by,)| {
        m.node::<Div>((), (by,))
    });
    w.result(shares);
    let mut did = Work::default();
    drive_working(w, |_| {}, |work, _, _: In<'_, Dict<i64, i64>>| did = work).unwrap();
    assert!(did.evaluated > 0 && did.members_visited > 0);
    let counts = trial::counts();
    assert!(counts.asked > 0);
    assert_eq!(counts.mesh, 0);

    // The reader moves from 1, which ticks, to 2, so the first value of 1 is kept.
    let mut host = moving_reader(|now: &i64, old| now - old.copied().unwrap_or(0));
    host.wire(|w, _| w.replay(vec![(0, 3_i64), (1, 30)]), |_| -1);
    host.wire(|w, _| w.replay(vec![(0, 5_i64)]), |_| -1);
    host.cycle(1).unwrap();
    trial::counts();
    assert_eq!(host.cycle(2).unwrap().retained, 1);
    assert!(trial::counts().mesh > 0);
    assert_eq!(host.read::<i64>(id(), &0), Some((2, Some(&2))));
    host.end().unwrap();
    said();
}

/// Nor does it hold memory for one. An output in evaluation has what a collection
/// needs to end its edit, and no more. What every host makes for each walk of a child,
/// a member of a `map`, a branch, a part or a step, is what the child reads through it:
/// with no field for a mesh there is none to fill. Nor has what a host notes as it
/// copies a result one. What a run, a plan and a frame
/// allocate is counted in `tests/counts.rs`.
#[test]
fn nothing_in_a_walk_has_room_for_a_mesh() {
    #[expect(dead_code, reason = "only its size is asked")]
    struct Around<'c> {
        host: Lower<'c>,
        parent: Option<Parent<'c>>,
        splits: &'c Splits<'c>,
        slots: &'c [u32],
        valid: u8,
        started: Time,
        stops: bool,
    }
    assert_eq!(size_of::<Up<'_>>(), size_of::<Around<'_>>());

    #[expect(dead_code, reason = "only its size is asked")]
    struct Plain<'c, T> {
        place: &'c mut Stamped<T>,
        now: Time,
        entry: Time,
        last: Time,
        changed: bool,
        keyed: bool,
        finish: Option<fn(&mut T)>,
        named: Option<To<i64>>,
    }
    assert_eq!(size_of::<Out<'_, i64>>(), size_of::<Plain<'_, i64>>());

    #[expect(dead_code, reason = "only its size is asked")]
    struct Copied {
        news: News,
        parts: Vec<u32>,
        lists: bool,
        touched: Option<Touched>,
        next: usize,
        ticked: bool,
    }
    assert_eq!(size_of::<Told>(), size_of::<Copied>());
}

/// A node may lend its output to a thread that it waits for, whatever a mesh keeps.
#[test]
fn an_output_can_go_to_another_thread() {
    const fn goes<T: Send + Sync>() {}
    const { goes::<Out<'static, i64>>() }
    let mut place = Stamped::never(0_i64);
    let mut out = Out::new(&mut place, 1);
    std::thread::scope(|threads| {
        threads.spawn(|| out.write(7));
    });
    assert_eq!((out.changed(), *out.stored()), (true, 7));
}
