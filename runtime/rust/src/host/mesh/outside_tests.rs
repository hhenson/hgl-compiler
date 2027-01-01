//! What only a test inside the engine can see of a mesh in a graph: walks
//! that pause anywhere, and how many nodes a tick reaches.

use super::InstanceKey;
use crate::common::members::Act::Set;
use crate::common::members::{Both, Div, MAP, dict, said};
use crate::common::refs::{row, shows};
use crate::{Dict, In, Join, Wiring, Work, trial, trial::drive_working};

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
