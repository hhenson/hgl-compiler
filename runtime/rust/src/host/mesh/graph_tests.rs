//! Whole-plan cases of mesh.md §7. The negative numbers in the small
//! hand-wired plans stand for distinct circle errors (MESH-6).

use super::{Graphs, InstanceKey, Instances, Limit};
use crate::common::keys::Desk;
use crate::common::members::{Cell, Count, Div, Hooked, MAP, Pair, Random, Row, Size, said};
use crate::types::Str;
use crate::{Join, Key, Plan, Wire, Wiring};

fn id() -> InstanceKey {
    InstanceKey::default()
}
fn ask<K: Key>(w: &mut Wiring, key: Wire<K>) -> Wire<i64> {
    w.ask(id(), key, |v: &i64| *v)
}
fn alias<K: Key>(script: Vec<(i64, K)>) -> Plan {
    Wiring::mesh_plan::<K, _>(|w, _| {
        let key = w.replay(script);
        ask(w, key)
    })
}
fn number(_: InstanceKey, key: &i64) -> usize {
    *key as usize
}
fn error(key: &i64) -> i64 {
    -1 - key
}

// MESH-5. The single shared leaf ticks twice. Count encodes how
// often each arm ran. Both arms must reach the pair before it runs.
#[test]
fn diamond() {
    let mut host = Graphs::new(number);
    host.implementation(
        Wiring::mesh_plan::<i64, _>(|w, _| {
            let a = w.replay(vec![(0, 1_i64)]);
            let b = w.replay(vec![(0, 2_i64)]);
            let left = ask(w, a);
            let right = ask(w, b);
            w.node::<Pair>((), (left, right))
        }),
        error,
    );
    for _ in 0..2 {
        host.implementation(
            Wiring::mesh_plan::<i64, _>(|w, _| {
                let key = w.replay(vec![(0, 3_i64)]);
                let base = ask(w, key);
                w.node::<Count>((), (base,))
            }),
            error,
        );
    }
    host.implementation(
        Wiring::mesh_plan::<i64, _>(|w, _| w.replay(vec![(0, 5_i64), (1, 6)])),
        error,
    );
    host.request(id(), 0);
    for (now, value) in [(1, 10605), (2, 20806)] {
        let work = host.cycle(now).unwrap();
        assert_eq!(work.completed, 4);
        assert_eq!(host.read::<i64>(id(), &0), Some((now, Some(&value))));
    }
    host.release(id(), 0);
    assert_eq!(host.cycle(3).unwrap().stops, 4);
}

// MESH-5. First choose a member from another member's result, then
// reverse yesterday's edge while both selections change.
#[test]
fn the_first_result_chooses_the_second_ask() {
    let mut host = Graphs::new(number);
    host.implementation(
        Wiring::mesh_plan::<i64, _>(|w, _| {
            let first = w.replay(vec![(0, 1_i64)]);
            let second = ask(w, first);
            ask(w, second)
        }),
        error,
    );
    host.implementation(
        Wiring::mesh_plan::<i64, _>(|w, _| w.replay(vec![(0, 2_i64), (1, 3)])),
        error,
    );
    host.implementation(alias(vec![(0, 3_i64), (1, 4)]), error);
    host.implementation(alias(vec![(0, 4_i64), (1, 2)]), error);
    host.implementation(
        Wiring::mesh_plan::<i64, _>(|w, _| w.replay(vec![(0, 10_i64), (1, 11)])),
        error,
    );
    host.request(id(), 0);
    for now in 1..=2 {
        host.cycle(now).unwrap();
        assert_eq!(host.read::<i64>(id(), &0), Some((now, Some(&(9 + now)))));
    }
    host.end().unwrap();
}

// MESH-6. A steady circle does not tick again. Repair to a cold
// member loses the errors together, then an ordinary tick wakes all.
#[test]
fn text_circle_and_repair() {
    let mut host = Graphs::new(|_, key: &Str| match key.as_str() {
        "a" => 0,
        "b" => 1,
        "c" => 2,
        _ => 3,
    });
    for name in ["b", "c"] {
        host.implementation(alias(vec![(0, Str::from(name))]), |_| -1_i64);
    }
    host.implementation(
        alias(vec![
            (0, Str::from("a")),
            (1, Str::from("a")),
            (2, Str::from("cold")),
        ]),
        |_| -1_i64,
    );
    host.implementation(
        Wiring::mesh_plan::<Str, _>(|w, _| w.replay(vec![(1, 9_i64)])),
        |_| -1_i64,
    );
    host.request(id(), Str::from("a"));
    for (time, visible) in [
        (1, (1, Some(&-1))),
        (2, (1, Some(&-1))),
        (3, (-3, None)),
        (4, (4, Some(&9))),
    ] {
        host.cycle(time).unwrap();
        for name in ["a", "b", "c"] {
            assert_eq!(host.read::<i64>(id(), &Str::from(name)), Some(visible));
        }
    }
    host.release(id(), Str::from("a"));
    assert_eq!(host.cycle(5).unwrap().stops, 4);
}

fn basket() -> Plan {
    Wiring::mesh_plan::<i64, _>(|w, _| {
        let target = w.replay(vec![(0, 1_i64)]);
        let digits = ask(w, target);
        let rows = w.node::<Row>((), (digits,));
        let legs = w.map(MAP, Join::Inner, (rows,), |inner, (entry,)| {
            let key = inner.key();
            let price = ask(inner, entry);
            inner.node::<Hooked>((), (key, entry, price))
        });
        w.node::<Size>((), (digits, legs))
    })
}

fn basket_host() -> Graphs<i64> {
    let mut host = Graphs::new(number);
    host.implementation(basket(), error);
    host.implementation(
        Wiring::mesh_plan::<i64, _>(|w, _| w.replay(vec![(0, 23_i64)])),
        error,
    );
    host.request(id(), 0);
    said();
    host
}

// MESH-5. One pause before the map, one for both legs together.
// A nested wake on the second turn reaches just the selected leg.
#[test]
fn selection_then_map() {
    let mut host = basket_host();
    host.implementation(
        Wiring::mesh_plan::<i64, _>(|w, _| w.replay(vec![(0, 2_i64), (1, 4)])),
        error,
    );
    host.implementation(Wiring::mesh_plan::<i64, _>(|_, key| key), error);
    let work = host.cycle(1).unwrap();
    assert_eq!((work.starts, work.pauses), (4, 2));
    assert_eq!(host.read::<i64>(id(), &0), Some((1, Some(&43))));
    assert_eq!(host.cycle(2).unwrap().completed, 2);
    host.end().unwrap();
    let log = said();
    assert_eq!(log.iter().filter(|s| s.starts_with("start")).count(), 2);
    assert!(log.iter().any(|s| s.starts_with("stop 1 after 2 ")));
    assert!(log.iter().any(|s| s.starts_with("stop 0 after 1 ")));
}

// MESH-4, ERR-8. Even the two inner nodes that have only started
// get their stop when a requested dependency fails during the pause.
#[test]
fn stop_while_paused() {
    let mut host = basket_host();
    for _ in 0..2 {
        host.implementation(
            Wiring::mesh_plan::<i64, _>(|w, _| {
                let zero = w.replay(vec![(0, 0_i64)]);
                w.node::<Div>((), (zero,))
            }),
            error,
        );
    }
    assert_eq!(host.cycle(1).unwrap_err().code, "numeric.division_by_zero");
    host.end().unwrap();
    let log = said();
    assert_eq!(
        log.iter()
            .filter(|s| s.starts_with("stop") && s.contains("after 0"))
            .count(),
        2
    );
}

// MESH-6. Two paths from the basket back to itself, with one
// alias steady from the previous cycle.
#[test]
fn both_ways_round() {
    let mut host = basket_host();
    host.implementation(alias(vec![(0, 3_i64)]), error);
    host.implementation(alias(vec![(0, 1_i64), (1, 0)]), error);
    host.cycle(1).unwrap();
    host.cycle(2).unwrap();
    for key in [0, 2, 3] {
        assert_eq!(host.read::<i64>(id(), &key), Some((2, Some(&error(&key)))));
    }
    assert_eq!(host.read::<i64>(id(), &1), Some((1, Some(&23))));
    host.release(id(), 0);
    assert_eq!(host.cycle(3).unwrap().stops, 4);
    said();
}

// MESH-2, MESH-9. A struct key, a different result type in the
// other plan, and an inline ask across instance boundaries.
#[test]
fn instances_and_struct_keys() {
    let mut names = Instances::new(3);
    let (base, fresh) = names.intern("price", "x", 1, "first").unwrap();
    assert!(fresh);
    assert_eq!(
        names.intern("price", "x", 1, "recursive"),
        Ok((base, false))
    );
    let (other, _) = names.intern("price", "y", 1, "second").unwrap();
    let (option, _) = names.intern("price", "x", 2, "third").unwrap();
    assert_ne!(other, option);
    assert_eq!(
        names.intern("price", "x", 3, "fourth"),
        Err(Limit {
            code: "graph.instance_limit",
            at: "fourth"
        })
    );
    assert!(names.intern("cost", "x", 1, "other mesh").is_ok());
    let mut host = Graphs::new(|instance, _: &Desk| usize::from(instance != id()));
    host.implementation(
        Wiring::mesh_plan::<Desk, _>(|w, key| w.ask(other, key, |v: &Desk| v.floor)),
        |_| -1_i64,
    );
    host.implementation(Wiring::mesh_plan::<Desk, _>(|_, key| key), |k| k.clone());
    let key = Desk {
        city: Str::from("A city name long enough to use shared storage"),
        floor: 7,
    };
    host.request(base, key.clone());
    host.request(option, key.clone());
    assert_eq!(host.cycle(1).unwrap().starts, 3);
    assert_eq!(host.read::<i64>(base, &key), Some((1, Some(&7))));
    host.end().unwrap();
}

// MESH-4, MESH-5. Member 1 switches to asking its reader at the
// same time as that reader moves away. The earlier edge must be
// questioned first. A new reader can still resume the paused member.
#[test]
fn last_reader_leaves_during_a_pause() {
    for rejoin in [false, true] {
        let mut host = Graphs::new(number);
        host.implementation(alias(vec![(0, 1_i64), (1, 2)]), error);
        host.implementation(
            Wiring::mesh_plan::<i64, _>(|w, _| {
                let choice = w.replay(vec![(0, false), (1, true)]);
                w.if_else(
                    MAP,
                    choice,
                    |inside| {
                        let key = inside.replay(vec![(0, 0_i64)]);
                        ask(inside, key)
                    },
                    |inside| inside.replay(vec![(0, 7_i64)]),
                )
            }),
            error,
        );
        host.implementation(Wiring::mesh_plan::<i64, _>(|_, key| key), error);
        host.implementation(alias(vec![(1, 1_i64)]), error);
        host.request(id(), 0);
        if rejoin {
            host.request(id(), 3);
        }
        host.cycle(1).unwrap();
        assert_eq!(host.read::<i64>(id(), &0), Some((1, Some(&7))));
        let work = host.cycle(2).unwrap();
        assert!(work.pauses >= 1);
        assert_eq!(work.stops, usize::from(!rejoin));
        assert_eq!(host.read::<i64>(id(), &1), rejoin.then_some((2, Some(&2))));
        host.end().unwrap();
    }
}

// MESH-4, MESH-5. Recompute the reachable DAG by recursion each
// turn. Cell's output includes its lifetime run count. The leaves
// tick once per turn of their lifetime, including their first.
#[test]
fn random_diamonds_and_handovers() {
    const N: usize = 10;
    type Shape = [Option<(usize, usize)>; N];
    fn visit(i: usize, edges: &Shape, live: &mut [bool; N]) {
        if !std::mem::replace(&mut live[i], true)
            && let Some((a, b)) = edges[i]
        {
            visit(a, edges, live);
            visit(b, edges, live);
        }
    }
    fn model(i: usize, edges: &Shape, age: &[i64; N]) -> i64 {
        if let Some((a, b)) = edges[i] {
            model(a, edges, age) * 10 + model(b, edges, age) + 1000 * age[i]
        } else {
            age[i]
        }
    }
    let turns = if cfg!(miri) { 5 } else { 60 };
    for seed in 0..if cfg!(miri) { 1 } else { 20 } {
        let mut random = Random::new(seed);
        let mut host = Graphs::new(number);
        let mut edges: Shape = [None; N];
        for (i, edge) in edges.iter_mut().enumerate() {
            let plan = if i >= N - 2 || random.below(5) == 0 {
                Wiring::mesh_plan::<i64, _>(|w, _| {
                    w.replay((0..turns).map(|t| (t, t + 1)).collect())
                })
            } else {
                let mut pick = || i + 1 + random.below((N - i - 1) as u64) as usize;
                let (a, b) = (pick(), pick());
                *edge = Some((a, b));
                Wiring::mesh_plan::<i64, _>(|w, _| {
                    let left = w.replay(vec![(0, a as i64)]);
                    let right = w.replay(vec![(0, b as i64)]);
                    let l = ask(w, left);
                    let r = ask(w, right);
                    w.node::<Cell>((), (l, r))
                })
            };
            host.implementation(plan, error);
        }
        let mut age = [0; N];
        let mut clients = [false; N];
        for now in 1..=turns {
            let mut live = [false; N];
            for (i, client) in clients.iter_mut().enumerate() {
                if random.below(4) == 0 {
                    *client = !*client;
                    if *client {
                        host.request(id(), i as i64)
                    } else {
                        host.release(id(), i as i64)
                    }
                }
                if *client {
                    visit(i, &edges, &mut live);
                }
            }
            for (n, held) in age.iter_mut().zip(live) {
                *n = if held { *n + 1 } else { 0 };
            }
            let work = host.cycle(now).unwrap();
            assert_eq!(work.completed, live.iter().filter(|&&v| v).count());
            for (i, held) in live.into_iter().enumerate() {
                let expected = held.then(|| model(i, &edges, &age));
                assert_eq!(
                    host.read::<i64>(id(), &(i as i64)),
                    expected.as_ref().map(|v| (now, Some(v))),
                    "seed {seed} turn {now} key {i}"
                );
            }
        }
        host.end().unwrap();
    }
}

// MESH-5. The graph bench reports times. Work is a release gate.
#[test]
fn sparse_tick_reaches_three_plans() {
    for size in if cfg!(miri) {
        [10, 20]
    } else {
        [1_000, 100_000]
    } {
        let mut host = Graphs::new(|_, key: &i64| (*key).min(3) as usize);
        host.implementation(
            Wiring::mesh_plan::<i64, _>(|w, _| w.replay(vec![(0, 1_i64), (1, 2)])),
            error,
        );
        host.implementation(alias(vec![(0, 0_i64)]), error);
        host.implementation(alias(vec![(0, 1_i64)]), error);
        host.implementation(Wiring::mesh_plan::<i64, _>(|_, key| key), error);
        for key in 2..size {
            host.request(id(), key);
        }
        assert_eq!(host.cycle(1).unwrap().starts, size as usize);
        let work = host.cycle(2).unwrap();
        assert_eq!((work.completed, work.pauses), (3, 0));
        assert_eq!(host.read::<i64>(id(), &2), Some((2, Some(&2))));
        host.end().unwrap();
    }
}
