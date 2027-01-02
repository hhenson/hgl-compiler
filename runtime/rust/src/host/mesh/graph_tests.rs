//! Whole-plan cases of mesh.md §7. The negative numbers in the small
//! hand-wired plans stand for distinct circle errors (MESH-6).

use super::{Graphs, InstanceKey, Instances, Limit};
use crate::common::keys::Desk;
use crate::common::members::{Cell, Count, Div, Hooked, MAP, Pair, Random, Row, Size, said};
use crate::types::Str;
use crate::{Cx, Fault, In, Join, Key, Out, Piece, Plan, Wire, Wiring};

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
    let failed = host.cycle(1).unwrap_err();
    assert_eq!(failed.code, "numeric.division_by_zero");
    assert!(matches!(failed.path.steps[0].key.as_ref(), "2" | "3"));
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

// MESH-2.2, TYPE-25.4: only id belongs to the key. The first price
// stays visible to a reader that joins later with another price.
#[test]
fn a_live_member_keeps_the_first_payload() {
    #[derive(Clone, Default, Eq)]
    struct Item {
        id: i64,
        price: i64,
    }
    crate::stored::registered! { [] Item { Self { id, price } } }
    crate::value_struct! { impl Item, 1, keys::Item { id: i64, price: i64 } }

    impl PartialEq for Item {
        fn eq(&self, other: &Self) -> bool {
            self.id == other.id
        }
    }

    impl std::hash::Hash for Item {
        fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
            self.id.hash(state);
        }
    }

    let mut names = Instances::new(2);
    let (quote, _) = names.intern("quote", "", (), "quote").unwrap();
    let (reader, _) = names.intern("read", "", (), "read").unwrap();
    let mut host = Graphs::new(move |instance, _: &Item| usize::from(instance == reader));
    host.implementation(Wiring::mesh_plan::<Item, _>(|_, key| key), |k| k.clone());
    host.implementation(
        Wiring::mesh_plan::<Item, _>(|w, key| w.ask(quote, key, |v: &Item| v.price)),
        |_| -1_i64,
    );
    let first = Item { id: 1, price: 7 };
    let later = Item { id: 1, price: 9 };
    host.request(quote, first);
    assert_eq!(host.cycle(1).unwrap().starts, 1);
    host.cycle(2).unwrap();
    host.request(reader, later.clone());
    assert_eq!(host.cycle(3).unwrap().starts, 1);
    assert_eq!(host.read::<i64>(reader, &later), Some((3, Some(&7))));
    host.end().unwrap();
}

// MESH-4, MESH-5. Member 1 switches to asking its reader at the
// same time as that reader moves away. The earlier edge must be
// questioned first. A new reader can still resume the paused member.
#[test]
fn last_reader_leaves_during_a_pause() {
    for rejoin in [false, true] {
        said();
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
                        let digits = inside.replay(vec![(0, 1_i64)]);
                        let rows = inside.node::<Row>((), (digits,));
                        let legs = inside.map(MAP, Join::Inner, (rows,), |inner, (entry,)| {
                            let leg = inner.key();
                            let to = inner.outer(key);
                            let price = ask(inner, to);
                            inner.node::<Hooked>((), (leg, entry, price))
                        });
                        inside.node::<Size>((), (key, legs))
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
        assert_eq!(host.read::<i64>(id(), &1), rejoin.then_some((2, Some(&10))));
        host.end().unwrap();
        let log = said();
        assert_eq!(log.iter().filter(|s| s.starts_with("start")).count(), 1);
        let stops: Vec<_> = log.iter().filter(|s| s.starts_with("stop")).collect();
        assert_eq!(stops.len(), 1);
        assert!(stops[0].contains(if rejoin { "after 1" } else { "after 0" }));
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

// CAP-8, FN-9, CRUN-7. The store is shared while wiring and during
// a run. A later start sees a run write, a new run sees the seed.
#[test]
fn clock_and_wiring_store() {
    use crate::common::given::{Based, Clocked};
    let mut host = Graphs::new(number);
    host.implementation(
        Wiring::mesh_plan::<i64, _>(|w, key| {
            w.global_state().put("base", 40_i64, MAP.at).unwrap();
            w.node::<Clocked>((), (key,))
        }),
        error,
    );
    for _ in 1..=2 {
        host.wire(
            |w, key| {
                assert_eq!(w.global_state().get::<i64>("base", MAP.at).unwrap(), 40);
                w.node::<Based>((), (key,))
            },
            error,
        );
    }
    host.request(id(), 0);
    host.request(id(), 1);
    host.cycle(1).unwrap();
    assert_eq!(host.read::<i64>(id(), &0), Some((1, Some(&7))));
    assert_eq!(host.read::<i64>(id(), &1), Some((1, Some(&41))));
    host.request(id(), 2);
    host.cycle(2).unwrap();
    assert_eq!(host.read::<i64>(id(), &2), Some((2, Some(&43))));
    host.end().unwrap();
    host.request(id(), 2);
    let work = host.cycle(3).unwrap();
    assert_eq!((work.starts, work.stops), (1, 0));
    assert_eq!(host.read::<i64>(id(), &2), Some((3, Some(&42))));
    host.end().unwrap();
}

/// Panics as it is copied for the first time.
struct FailsToCopy(std::sync::Arc<std::sync::atomic::AtomicBool>);
impl Clone for FailsToCopy {
    fn clone(&self) -> Self {
        let again = self.0.swap(true, std::sync::atomic::Ordering::Relaxed);
        assert!(again, "copy");
        Self(self.0.clone())
    }
}

// ERR-8, FN-9. The copy of the store that a run begins with is a part of its
// first turn. The requests for that turn go with it.
#[test]
fn a_store_that_cannot_be_copied_fails_the_turn() {
    let mut host = Graphs::new(number);
    host.wire(
        |w, key| {
            let value = FailsToCopy(Default::default());
            w.global_state().put("value", value, MAP.at).unwrap();
            key
        },
        error,
    );
    host.request(id(), 0);
    let failed = host.cycle(1).unwrap_err();
    assert_eq!(failed.code, crate::Failure::PANIC);
    assert_eq!(failed.panic.as_deref(), Some("copy"));
    assert_eq!(host.cycle(2).unwrap().starts, 0);
    host.end().unwrap();
}

// ERR-8, ERR-17. Both a dispatch during creation and a circle
// factory during a walk can fail with other hooks already started.
#[test]
fn panics_stop_live_members_and_name_the_key() {
    for dispatch in [false, true] {
        let mut host = Graphs::new(move |_, key: &i64| {
            assert!(!dispatch || *key != 1, "dispatch");
            0
        });
        host.wire(
            |w, key| {
                let started = w.node::<Hooked>((), (key, key, key));
                let target = w.replay(vec![(0, i64::from(dispatch))]);
                let read = ask(w, target);
                w.node::<Pair>((), (started, read))
            },
            |_| -> i64 { panic!("circle") },
        );
        said();
        host.request(id(), 0);
        let failure = host.cycle(1).unwrap_err();
        assert_eq!(failure.code, crate::Failure::PANIC);
        assert_eq!(
            &*failure.path.steps[0].key,
            if dispatch { "1" } else { "0" }
        );
        assert_eq!(said().iter().filter(|s| s.starts_with("stop")).count(), 1);
        let work = host.cycle(2).unwrap();
        assert_eq!((work.starts, work.stops, work.pauses), (0, 0, 0));
    }
}

// ERR-8, ERR-17. Creation fails before the first walk. The host
// stops the sibling and can reuse both slots on another run.
#[test]
fn start_failure_releases_the_partly_built_run() {
    let mut host = Graphs::new(|_, key: &i64| usize::from(*key != 0));
    host.wire(|w, key| w.node::<Hooked>((), (key, key, key)), error);
    host.wire(
        |w, key| w.node::<crate::common::given::Based>((), (key,)),
        error,
    );
    for now in 1..=2 {
        said();
        host.request(id(), 0);
        host.request(id(), now);
        let failed = host.cycle(now).unwrap_err();
        assert_eq!(failed.code, "value.missing_key");
        assert_eq!(failed.phase, crate::Phase::Start);
        assert_eq!(&*failed.path.steps[0].key, now.to_string());
        assert!(host.read::<i64>(id(), &0).is_none());
        assert!(host.read::<i64>(id(), &now).is_none());
        let calls = said();
        assert_eq!(calls.len(), 2);
        assert!(calls[1].starts_with("stop 0 after 0 "));
    }
}

// MESH-5. The next requested slot has no inputs yet. Lower just
// that slot instead of visiting the entire prefix at every step.
#[test]
fn requested_chain_has_linear_rank_work() {
    let n = if cfg!(miri) { 12 } else { 2048 };
    let mut host = Graphs::new(move |_, key: &i64| usize::from(*key == n - 1));
    host.wire(
        |w, key| {
            let one = w.replay(vec![(0, 1_i64)]);
            let next = w.node::<crate::common::members::Sampled>((), (key, one));
            ask(w, next)
        },
        error,
    );
    host.wire(|_, key| key, error);
    for k in 0..n {
        host.request(id(), k);
    }
    let work = host.cycle(1).unwrap();
    assert_eq!(work.completed, n as usize);
    assert!(work.rank_visits <= n as usize);
    assert_eq!(host.read::<i64>(id(), &0), Some((1, Some(&(n - 1)))));
    host.end().unwrap();
}

// MESH-5. All entries of a map ask one member, and then another. Its tick finds the
// slots of them all in one pass over the map's blocks, once for each selection.
#[test]
fn a_shared_member_finds_the_entries_of_a_map_in_linear_work() {
    use crate::{common::keys::play, trial};
    for n in if cfg!(miri) { [4, 80] } else { [10, 4000] } {
        let all = |target| (1..=n).map(|k| (k, Some(target))).collect();
        let (first, second) = (all(1), all(2));
        let mut host = Graphs::new(number);
        host.wire(
            |w, key| {
                let entries = play(w, vec![(0, first), (2, second)]);
                let legs = w.map(MAP, Join::Inner, (entries,), |inner, (k,)| ask(inner, k));
                w.node::<Size>((), (key, legs))
            },
            error,
        );
        for _ in 0..2 {
            host.wire(|w, _| w.replay(vec![(0, 1_i64), (1, 2)]), error);
        }
        host.request(id(), 0);
        host.cycle(1).unwrap();
        let n = n as usize;
        trial::counts();
        assert!(host.cycle(2).unwrap().edge_visits >= n);
        let probes = trial::counts().probes;
        assert!((n..=n + n / 64 + 16).contains(&probes), "{probes} for {n}");
        // The selections move in 3, and keep what was found as the new one ticks.
        assert_eq!(host.cycle(3).unwrap().starts, 1);
        assert!(host.cycle(4).unwrap().edge_visits >= n);
        let counts = trial::counts();
        assert!(counts.mesh > n);
        assert_eq!(counts.probes, 0);
        host.end().unwrap();
    }
}

// MESH-5. Each entry of a map asks a member of its own, and one of these ticks in a
// turn. Only the first of these turns goes through the map's blocks.
#[test]
fn members_that_tick_one_at_a_time_find_their_entries_at_once() {
    use crate::{common::keys::play, trial};
    let (n, turns) = if cfg!(miri) { (80, 4) } else { (4_000, 40) };
    let step = n / turns;
    let mut host = Graphs::new(move |_, key: &i64| match *key {
        0 => 0,
        key if key % step == 0 => (key / step) as usize,
        _ => turns as usize + 1,
    });
    host.wire(
        |w, key| {
            let all = (1..=n).map(|k| (k, Some(k))).collect();
            let entries = play(w, vec![(0, all)]);
            let legs = w.map(MAP, Join::Inner, (entries,), |inner, (k,)| ask(inner, k));
            w.node::<Size>((), (key, legs))
        },
        error,
    );
    for turn in 1..=turns {
        host.wire(|w, _| w.replay(vec![(0, 1_i64), (turn, 2)]), error);
    }
    host.wire(|_, key| key, error);
    host.request(id(), 0);
    host.cycle(1).unwrap();
    trial::counts();
    for turn in 1..=turns {
        assert_eq!(host.cycle(1 + turn).unwrap().completed, 2);
        let probes = trial::counts().probes;
        let most = if turn == 1 { n as usize / 64 + 16 } else { 1 };
        assert!((1..=most).contains(&probes), "{probes} in turn {turn}");
    }
    host.end().unwrap();
}

// MESH-5. A `map` in a `map` starts in each turn, and the one of two turns before ends.
// All their entries ask one member, which ticks each time. What the host knows of the
// blocks of a `map` goes with that `map`.
#[test]
fn maps_that_come_and_go_leave_no_blocks_listed() {
    use crate::{common::keys::play, trial};
    let (n, turns) = if cfg!(miri) { (12, 12) } else { (200, 60) };
    let before = trial::listed();
    let mut host = Graphs::new(number);
    host.wire(
        |w, key| {
            let edits = |turn: i64| {
                let mut edits = vec![(turn, Some(turn))];
                edits.extend((turn > 1).then_some((turn - 2, None)));
                (turn, edits)
            };
            let outer = play(w, (0..=turns).map(edits).collect());
            let maps = w.map(MAP, Join::Inner, (outer,), |inner, (k,)| {
                let all = (1..=n).map(|k| (k, Some(1))).collect();
                let entries = play(inner, vec![(0, all)]);
                let legs = inner.map(MAP, Join::Inner, (entries,), |leg, (k,)| ask(leg, k));
                inner.node::<Size>((), (k, legs))
            });
            w.node::<Size>((), (key, maps))
        },
        error,
    );
    host.wire(
        |w, _| w.replay((0..=turns).map(|turn| (turn, turn)).collect()),
        error,
    );
    host.request(id(), 0);
    host.cycle(1).unwrap();
    let mut listed = Vec::new();
    for turn in 1..=turns {
        assert!(host.cycle(1 + turn).unwrap().edge_visits >= n as usize);
        listed.push(trial::listed() - before);
    }
    let (first, later) = listed.split_at(6);
    assert!(first[0] > 0);
    assert!(later.iter().max() <= first.iter().max(), "{listed:?}");
    host.end().unwrap();
    drop(host);
    assert_eq!(trial::listed(), before);
}

// MESH-5. One ticking leg, then remove it and tick the leg that
// swapped into its position. The other edges stay in their lists.
#[test]
fn basket_visits_only_changed_edges() {
    use crate::common::keys::play;
    for n in if cfg!(miri) { [4, 8] } else { [10, 2000] } {
        let mut host = Graphs::new(move |_, k: &i64| {
            if *k == 0 {
                0
            } else if *k == 1 {
                1
            } else if *k == n {
                2
            } else {
                3
            }
        });
        host.wire(
            |w, key| {
                let entries = play(
                    w,
                    vec![
                        (0, (1..=n).map(|k| (k, Some(k))).collect()),
                        (2, vec![(1, None)]),
                    ],
                );
                let legs = w.map(MAP, Join::Inner, (entries,), |inner, (k,)| ask(inner, k));
                w.node::<Size>((), (key, legs))
            },
            error,
        );
        for t in [1, 3] {
            host.wire(|w, _| w.replay(vec![(0, 1_i64), (t, 2)]), error);
        }
        host.wire(|_, key| key, error);
        host.request(id(), 0);
        assert_eq!(host.cycle(1).unwrap().pauses, 1);
        let tick = host.cycle(2).unwrap();
        assert_eq!((tick.completed, tick.edge_visits), (2, 2));
        assert_eq!(host.cycle(3).unwrap().stops, 1);
        let tick = host.cycle(4).unwrap();
        assert_eq!((tick.completed, tick.edge_visits), (2, 2));
        host.end().unwrap();
    }
}

#[derive(Default)]
struct Opaque([i64; 32]);
crate::stored::registered! { [] Opaque { Self(data) } }
struct Make;
impl Piece for Box<Make> {
    const DESC: &'static crate::NodeDesc = MAP;
    type Consts = ();
    type In = (i64,);
    type Out = Opaque;
    fn init(_: &()) -> Result<Self, Fault> {
        Ok(Box::new(Make))
    }
    fn run(
        &mut self,
        _: &(),
        (key,): (In<'_, i64>,),
        out: &mut Out<'_, Opaque>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        out.write(Opaque([*key.value().unwrap(); 32]));
        Ok(())
    }
}
fn opaque_error(_: &i64) -> Opaque {
    Opaque::default()
}

// CTRL-13, MESH-5. Both aliases move together. The reader must
// compare against the old endpoint, whether it retires or ticks.
// The second alias reverses the edge to the first in the same turn.
#[test]
fn moving_opaque_aliases_borrow_the_old_and_new_endpoint() {
    for republish in [false, true] {
        let mut host = Graphs::new(|_, key: &i64| (*key).min(4) as usize);
        host.wire(
            |w, _| {
                let key = w.replay(vec![(0, 1_i64)]);
                w.ask_moving(id(), key, |now: &Opaque, old| {
                    now.0[0] - old.map_or(0, |v| v.0[0])
                })
            },
            error,
        );
        for script in [vec![(0, 2_i64), (1, 5)], vec![(0, 3_i64), (1, 1)]] {
            host.implementation(
                Wiring::mesh_plan::<i64, _>(|w, _| {
                    let key = w.replay(script);
                    w.mesh_alias::<_, Opaque>(id(), key)
                }),
                opaque_error,
            );
        }
        host.wire(
            |w, _| {
                let value = w.replay(if republish {
                    vec![(0, 3_i64), (1, 30)]
                } else {
                    vec![(0, 3_i64)]
                });
                w.node::<Box<Make>>((), (value,))
            },
            opaque_error,
        );
        host.wire(|w, key| w.node::<Box<Make>>((), (key,)), opaque_error);
        host.request(id(), 0);
        host.request(id(), 2);
        if republish {
            host.request(id(), 3);
        }
        host.cycle(1).unwrap();
        let first = host.read::<Opaque>(id(), &1).unwrap().1.unwrap();
        assert!(std::ptr::eq(
            first,
            host.read::<Opaque>(id(), &3).unwrap().1.unwrap()
        ));
        host.cycle(2).unwrap();
        assert_eq!(host.read::<i64>(id(), &0), Some((2, Some(&2))));
        assert!(std::ptr::eq(
            host.read::<Opaque>(id(), &2).unwrap().1.unwrap(),
            host.read::<Opaque>(id(), &5).unwrap().1.unwrap()
        ));
        if republish {
            let (stamp, value) = host.read::<Opaque>(id(), &3).unwrap();
            assert_eq!((stamp, value.unwrap().0[0]), (2, 30));
        } else {
            assert!(host.read::<Opaque>(id(), &3).is_none());
        }
        host.end().unwrap();
    }
}

// CTRL-13. Member 1 publishes before the reader switches to 2.
pub(crate) fn moving_reader<V: super::Moving>(project: fn(&V, Option<&V>) -> i64) -> Graphs<i64> {
    let mut host = Graphs::new(number);
    host.wire(
        |w, _| {
            let target = w.replay(vec![(0, 1_i64), (1, 2)]);
            w.ask_moving(id(), target, project)
        },
        error,
    );
    host.request(id(), 0);
    host.request(id(), 1);
    host
}

// CTRL-13. A whole fixed output transfers ownership on replacement.
// Wiring a moving reader must not require Clone on its leaves.
#[test]
fn moving_reader_accepts_opaque_fixed_outputs() {
    use crate::composite::{InPlace, Leaf, Row};

    let _host = moving_reader::<InPlace<Row<Leaf<Opaque>, 2>>>(|_, _| 0);
}

/// CTRL-13. `member` gives `old` and then `left`, a stamp and a value, in the turn in
/// which the reader moves to a member that holds 5. It is not kept after that.
fn moves_from(
    old: i64,
    member: impl FnOnce(&mut Wiring, Wire<i64>) -> Wire<i64>,
    left: (i64, Option<i64>),
) {
    let mut host = moving_reader(|v: &i64, old| v - old.copied().unwrap_or(0));
    host.wire(member, error);
    host.wire(|w, _| w.replay(vec![(0, 5_i64)]), error);
    host.cycle(1).unwrap();
    let work = host.cycle(2).unwrap();
    assert_eq!(host.read::<i64>(id(), &0), Some((2, Some(&(5 - old)))));
    assert_eq!(work.retained, 1);
    let (stamp, value) = host.read::<i64>(id(), &1).unwrap();
    assert_eq!((stamp, value.copied()), left);
    assert_eq!(host.cycle(3).unwrap().retained, 0);
    host.end().unwrap();
}

#[test]
fn moving_from_a_resolver_uses_the_old_entry() {
    moves_from(
        3,
        |w, key| {
            let d = crate::common::keys::play(
                w,
                vec![
                    (0, vec![(1_i64, Some(3))]),
                    (1, vec![(1, Some(30))]),
                    (2, vec![(1, Some(31))]),
                ],
            );
            w.select(d, key)
        },
        (2, Some(30)),
    );
}

// CTRL-13, RED-2. The result of a `reduce` by a graph: that of its one member, and
// that of a step.
#[test]
fn moving_from_a_reduction_by_a_graph_uses_its_old_result() {
    use crate::common::keys::play;

    let reduce = |w: &mut Wiring, script| {
        let items = play::<i64>(w, script);
        w.reduce_graph(MAP, items, None, |w, left, right| {
            w.node::<Pair>((), (left, right))
        })
    };
    let one = |time, value| (time, vec![(1, Some(value))]);
    moves_from(
        3,
        |w, _| reduce(w, vec![one(0, 3), one(1, 30), one(2, 31)]),
        (2, Some(30)),
    );
    let two = (0, vec![(1, Some(3)), (2, Some(4))]);
    moves_from(
        304,
        |w, _| reduce(w, vec![two, one(1, 5), one(2, 6)]),
        (2, Some(504)),
    );
}

// CTRL-13, TYPE-5. The result is one part of a node's output, which the node edits
// by part, writes whole or takes away.
#[test]
fn moving_from_a_part_of_an_output_uses_its_old_value() {
    use crate::common::composites::{Losing, Nested, PartialQuote, Split};

    let play = |w: &mut Wiring, [a, b, c]: [i64; 3]| w.replay(vec![(0, a), (1, b), (2, c)]);
    moves_from(
        3,
        |w, _| {
            let x = play(w, [3, 30, 31]);
            let quote = w.node::<PartialQuote>((), (x,));
            w.parts(quote).first
        },
        (2, Some(30)),
    );
    moves_from(
        3,
        |w, _| {
            let x = play(w, [2, 30, 32]);
            let quote = w.node::<PartialQuote>((), (x,));
            w.parts(quote).rest.first
        },
        (2, Some(31)),
    );
    moves_from(
        3,
        |w, _| {
            let x = play(w, [4, 31, 32]);
            let quote = w.node::<Split>((), (x,));
            w.parts(quote).first
        },
        (2, Some(30)),
    );
    moves_from(
        3,
        |w, _| {
            let x = play(w, [2, 29, 30]);
            let deep = w.node::<Nested>((), (x,));
            w.parts(deep).first[1]
        },
        (2, Some(30)),
    );
    moves_from(
        3,
        |w, _| {
            let x = play(w, [2, -1, -1]);
            let quote = w.node::<PartialQuote>((), (x,));
            w.parts(quote).rest.first
        },
        (-2, None),
    );
    moves_from(
        2,
        |w, _| {
            let x = play(w, [2, 3, 4]);
            let quote = w.node::<Losing>((), (x,));
            w.parts(quote).first
        },
        (-2, None),
    );
}

// CTRL-13, ERR-7. The result is one part of a captured value, which the host
// writes in place.
#[test]
fn moving_from_a_part_of_a_capture_uses_the_old_part() {
    moves_from(
        3,
        |w, _| {
            let x = w.replay(vec![(0, 1_i64), (1, 10)]);
            let y = w.replay(vec![(0, 3_i64), (1, 30), (2, 31)]);
            let c = w.capture(MAP, |part| [part.outer(x), part.outer(y)]);
            c.value[1]
        },
        (2, Some(30)),
    );
}

// CTRL-13, ERR-8.5. The same as the captured part has ended, and the host goes on
// with the reference that it was given.
#[test]
fn moving_from_a_part_of_an_ended_capture_uses_the_old_part() {
    moves_from(
        3,
        |w, _| {
            let zero = w.replay(vec![(0, 0_i64)]);
            let on = w.replay(vec![(0, true)]);
            let y = w.replay(vec![(0, 3_i64), (1, 30), (2, 31)]);
            let y = w.if_then(MAP, on, |b| b.outer(y));
            let c = w.capture_with_restart(MAP, false, |part| {
                let zero = part.outer(zero);
                [part.node::<Div>((), (zero,)), part.outer(y)]
            });
            c.value[1]
        },
        (2, Some(30)),
    );
    said();
}

// CTRL-13, TYPE-12. A signal has no value to compare, but that it was valid is kept.
#[test]
fn moving_from_a_signal_keeps_that_it_was_there() {
    use crate::Signal;
    let mut host = moving_reader(|_: &Signal, old| i64::from(old.is_some()));
    for _ in 0..2 {
        host.wire(
            |w, _| {
                let x = w.replay(vec![(0, 3_i64), (1, 30)]);
                w.signal(&x)
            },
            |_| Signal,
        );
    }
    host.cycle(1).unwrap();
    assert_eq!(host.read::<i64>(id(), &0), Some((1, Some(&0))));
    assert_eq!(host.cycle(2).unwrap().retained, 1);
    assert_eq!(host.read::<i64>(id(), &0), Some((2, Some(&1))));
    host.end().unwrap();
}

// ERR-8. The error is written by the host but has a different
// output link and notification node from the captured value.
#[test]
fn moving_from_a_restarted_capture_keeps_the_first_failure() {
    use crate::CapturedError;
    let mut host = moving_reader(|_: &CapturedError, old| old.map_or(0, |e| e.evaluation_time));
    for _ in 0..2 {
        host.wire(
            |w, _| {
                let zero = w.replay(vec![(0, 0_i64), (1, 0)]);
                w.capture(MAP, |part| {
                    let x = part.outer(zero);
                    part.node::<Div>((), (x,))
                })
                .error
            },
            |_| CapturedError::default(),
        );
    }
    host.cycle(1).unwrap();
    host.cycle(2).unwrap();
    assert_eq!(host.read::<i64>(id(), &0), Some((2, Some(&1))));
    let (_, latest) = host.read::<CapturedError>(id(), &1).unwrap();
    assert_eq!(latest.unwrap().evaluation_time, 2);
    host.end().unwrap();
    said();
}

type Prices = crate::Dict<i64, i64>;
struct PricesOf;
impl Piece for Box<PricesOf> {
    const DESC: &'static crate::NodeDesc = MAP;
    type Consts = ();
    type In = (i64,);
    type Out = Prices;
    fn init(_: &()) -> Result<Self, Fault> {
        Ok(Box::new(PricesOf))
    }
    fn run(
        &mut self,
        _: &(),
        (price,): (In<'_, i64>,),
        out: &mut Out<'_, Prices>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        match price.value().copied().unwrap() {
            0 => out.invalidate(),
            v => {
                out.set(1, v);
                if v == 30 {
                    out.set(2, 4);
                }
            }
        }
        Ok(())
    }
}

fn price_total(d: &Prices) -> i64 {
    let slots = d.slots();
    (0..slots.count()).filter_map(|i| d.value(i)).sum()
}

// A moving alias retains the keys and values from before the edit,
// including when the endpoint loses its entire dictionary.
#[test]
fn alias_moves_while_its_dictionary_changes() {
    for (mapped, second) in [(false, 30), (true, 30), (false, 0)] {
        let mut host = Graphs::new(number);
        host.wire(
            |w, _| {
                let target = w.replay(vec![(0, 1_i64)]);
                w.ask_moving(id(), target, |now: &Prices, old| {
                    price_total(now) - old.map_or(0, price_total)
                })
            },
            error,
        );
        host.implementation(
            Wiring::mesh_plan::<i64, _>(|w, _| {
                let target = w.replay(vec![(0, 2_i64), (1, 3)]);
                w.mesh_alias::<_, Prices>(id(), target)
            }),
            |_| Prices::default(),
        );
        host.wire(
            |w, _| {
                let values = w.replay(vec![(0, 3_i64), (1, second)]);
                let dict = w.node::<Box<PricesOf>>((), (values,));
                if mapped {
                    w.map(MAP, Join::Inner, (dict,), |inner, (x,)| {
                        inner.node::<crate::common::Step>(0, (x,))
                    })
                } else {
                    dict
                }
            },
            |_| Prices::default(),
        );
        host.wire(
            |w, _| {
                let value = w.replay(vec![(0, 5_i64)]);
                w.node::<Box<PricesOf>>((), (value,))
            },
            |_| Prices::default(),
        );
        host.request(id(), 0);
        host.request(id(), 2);
        host.cycle(1).unwrap();
        assert_eq!(host.cycle(2).unwrap().retained, 1);
        assert_eq!(host.read::<i64>(id(), &0), Some((2, Some(&2))));
        let (_, current) = host.read::<Prices>(id(), &2).unwrap();
        assert_eq!(current.map(price_total), (second != 0).then_some(34));
        host.end().unwrap();
    }
}

fn prices(value: i64) -> Prices {
    let mut place = crate::memory::Stamped::never(Prices::default());
    crate::views::Evaluation::new(&mut place, 1).set(1, value);
    std::mem::take(place.inside_mut())
}

// MESH-6. A reads B's error before B resumes its forwarding ask.
// The previous dictionary lived in C, never in B's designation.
#[test]
fn moving_dictionary_reader_closes_a_circle_with_an_alias() {
    let mut host = Graphs::new(number);
    host.wire(
        |w, _| {
            let b = w.replay(vec![(0, 1_i64)]);
            w.ask_moving(id(), b, |v: &Prices, old| {
                let total = price_total(v);
                if total == -2 {
                    assert_eq!(old.map(price_total), Some(3));
                }
                prices(total)
            })
        },
        |_| prices(-1),
    );
    host.implementation(
        Wiring::mesh_plan::<i64, _>(|w, _| {
            let target = w.replay(vec![(0, 2_i64), (1, 0)]);
            w.mesh_alias::<_, Prices>(id(), target)
        }),
        |_| prices(-2),
    );
    host.wire(
        |w, _| {
            let value = w.replay(vec![(0, 3_i64)]);
            w.node::<Box<PricesOf>>((), (value,))
        },
        |_| prices(-3),
    );
    host.request(id(), 0);
    host.request(id(), 1);
    for (time, expected) in [(1, [3, 3]), (2, [-1, -2])] {
        host.cycle(time).unwrap();
        for (key, total) in expected.into_iter().enumerate() {
            let (stamp, value) = host.read::<Prices>(id(), &(key as i64)).unwrap();
            assert_eq!((stamp, price_total(value.unwrap())), (time, total));
        }
    }
    host.end().unwrap();
}

// Drive collection operations independently of whether the node writes.
struct Edit<T>(std::marker::PhantomData<T>);
impl<T: crate::Stored + Default> Piece for Box<Edit<T>> {
    const DESC: &'static crate::NodeDesc = MAP;
    type Consts = Box<fn(i64, &mut Out<'_, T>)>;
    type In = (i64,);
    type Out = T;
    fn init(_: &Self::Consts) -> Result<Self, Fault> {
        Ok(Box::new(Edit(std::marker::PhantomData)))
    }
    fn run(
        &mut self,
        edit: &Self::Consts,
        (step,): (In<'_, i64>,),
        out: &mut Out<'_, T>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        edit(*step.value().unwrap(), out);
        Ok(())
    }
}

struct CountedPrice(i64);
crate::stored::registered! { [] CountedPrice { Self(value) } }
impl Clone for CountedPrice {
    fn clone(&self) -> Self {
        crate::common::members::say("clone".into());
        Self(self.0)
    }
}

// CTRL-13. Silence, absent removal and whole replacement need no snapshot.
// The first in-place edit copies the old entries once, even with several writes.
#[test]
fn dictionary_retention_starts_at_the_first_edit() {
    type Book = crate::Dict<i64, CountedPrice>;
    const N: i64 = if cfg!(miri) { 4 } else { 1024 };
    fn edit(step: i64, out: &mut Out<'_, Book>) {
        match step {
            1 => {
                for k in 0..N {
                    out.set(k, CountedPrice(k));
                }
            }
            2 => crate::common::members::say("silent".into()),
            3 => out.remove(N),
            4 => {
                let mut place = crate::memory::Stamped::never(Book::default());
                crate::views::Evaluation::new(&mut place, 4).set(0, CountedPrice(9));
                out.write(std::mem::take(place.inside_mut()));
            }
            _ => {
                out.set(0, CountedPrice(10));
                out.set(1, CountedPrice(11));
            }
        }
    }
    let mut host = Graphs::new(number);
    host.wire(
        |w, _| {
            let key = w.replay(vec![(0, 1_i64)]);
            w.ask_moving(id(), key, |v: &Book, _| {
                v.value(v.slots().member(&0).unwrap()).unwrap().0
            })
        },
        error,
    );
    host.wire(
        |w, _| {
            let step = w.replay(vec![(0, 1_i64), (1, 2), (2, 3), (3, 4), (4, 5)]);
            w.node::<Box<Edit<Book>>>(Box::new(edit), (step,))
        },
        |_| Book::default(),
    );
    host.request(id(), 0);
    host.cycle(1).unwrap();
    said();
    assert_eq!(host.cycle(2).unwrap().retained, 0);
    assert_eq!(said(), ["silent"]);
    assert_eq!(host.cycle(3).unwrap().retained, 0);
    assert!(said().is_empty());
    assert_eq!(host.cycle(4).unwrap().retained, 1);
    assert!(said().is_empty());
    assert_eq!(host.cycle(5).unwrap().retained, 1);
    assert_eq!(said(), ["clone"]);
    host.end().unwrap();
}

// CTRL-13, TIME-7. Saving the set must preserve its earlier delta,
// including which members were present before the last publication.
#[test]
fn moving_reader_sees_the_original_set_history() {
    use crate::Set;
    use crate::table::set::KeyChange::Added;
    fn edit(step: i64, out: &mut Out<'_, Set<i64>>) {
        let time = out.now();
        let set = out.inside();
        set.begin(time);
        set.apply([step], []).unwrap();
        if set.finish() {
            out.publish();
        }
    }
    fn check(set: &Set<i64>) {
        let keys = set.keys(2);
        assert!(keys.held_before(&1));
        assert!(!keys.held_before(&2));
        assert!(!keys.contains(&3));
        assert!(keys.delta().unwrap().eq([Added(&2)]));
        assert!(keys.latest().eq([Added(&2)]));
    }
    let mut host = Graphs::new(number);
    host.wire(
        |w, _| {
            let target = w.replay(vec![(0, 1_i64), (2, 2)]);
            w.ask_moving(id(), target, |_: &Set<i64>, old| {
                if let Some(previous) = old {
                    check(previous);
                    1
                } else {
                    0
                }
            })
        },
        error,
    );
    for _ in 0..2 {
        host.wire(
            |w, _| {
                let step = w.replay(vec![(0, 1_i64), (1, 2), (2, 3)]);
                w.node::<Box<Edit<Set<i64>>>>(Box::new(edit), (step,))
            },
            |_| Set::default(),
        );
    }
    host.request(id(), 0);
    host.request(id(), 1);
    host.cycle(1).unwrap();
    host.cycle(2).unwrap();
    check(host.read::<Set<i64>>(id(), &1).unwrap().1.unwrap());
    host.cycle(3).unwrap();
    assert_eq!(host.read::<i64>(id(), &0), Some((3, Some(&1))));
    assert!(
        host.read::<Set<i64>>(id(), &1)
            .unwrap()
            .1
            .unwrap()
            .keys(3)
            .contains(&3)
    );
    host.end().unwrap();
}

// MESH-4. Two independent readers need one displaced value. A
// separately requested producer keeps ticking after both have left.
#[test]
fn only_live_moving_readers_retain_results() {
    let mut host = Graphs::new(|_, k: &i64| usize::from(*k == 2));
    host.wire(
        |w, _| {
            let target = w.replay(vec![(0, 2_i64)]);
            w.ask_moving(id(), target, |v: &i64, _| *v)
        },
        error,
    );
    host.wire(|w, _| w.replay((0..6).map(|t| (t, t)).collect()), error);
    for k in 0..3 {
        host.request(id(), k);
    }
    host.cycle(1).unwrap();
    assert_eq!(host.cycle(2).unwrap().retained, 1);
    host.release(id(), 0);
    host.cycle(3).unwrap();
    assert_eq!(host.cycle(4).unwrap().retained, 1);
    host.release(id(), 1);
    host.cycle(5).unwrap();
    assert_eq!(host.cycle(6).unwrap().retained, 0);
    assert_eq!(host.read::<i64>(id(), &2), Some((6, Some(&5))));
    host.end().unwrap();
}

// The selection can stop even while its enclosing graph stays live.
#[test]
fn losing_the_selection_key_releases_retention() {
    let mut host = Graphs::new(number);
    host.wire(
        |w, _| {
            let key = crate::common::members::maybe(w, vec![(0, Some(1)), (1, None), (3, Some(1))]);
            w.ask_moving(id(), key, |value: &i64, _| *value)
        },
        error,
    );
    host.wire(|w, _| w.replay((0..5).map(|t| (t, t)).collect()), error);
    host.request(id(), 0);
    host.request(id(), 1);
    host.cycle(1).unwrap();
    host.cycle(2).unwrap();
    assert_eq!(host.cycle(3).unwrap().retained, 0);
    assert_eq!(host.read::<i64>(id(), &0), Some((-2, None)));
    host.cycle(4).unwrap();
    assert_eq!(host.cycle(5).unwrap().retained, 1);
    assert_eq!(host.read::<i64>(id(), &0), Some((5, Some(&4))));
    host.end().unwrap();
}

// CTRL-13. The old self-read names the error outside this frame.
#[test]
fn moving_away_from_a_self_circle_keeps_the_error() {
    let mut host = Graphs::new(number);
    host.wire(
        |w, _| {
            let target = w.replay(vec![(0, 0_i64), (1, 1)]);
            w.ask_moving(id(), target, |value: &i64, prior| {
                value - prior.copied().unwrap_or(0)
            })
        },
        error,
    );
    host.wire(|_, key| key, error);
    host.request(id(), 0);
    host.cycle(1).unwrap();
    assert_eq!(host.read::<i64>(id(), &0), Some((1, Some(&-1))));
    host.cycle(2).unwrap();
    assert_eq!(host.read::<i64>(id(), &0), Some((2, Some(&2))));
    host.end().unwrap();
}

// Merely returning the same type from a projection creates no
// designation. Even another genuine alias in the plan is insufficient.
#[test]
#[should_panic(expected = "forwarding requires a direct mesh_alias result")]
fn default_alias_cannot_forward_slot_zero() {
    let mut host = Graphs::new(number);
    let plan = Wiring::mesh_plan::<i64, _>(|w, key| {
        let _other = w.mesh_alias::<_, i64>(id(), key);
        w.ask(id(), key, |_: &i64| super::Alias::<i64>::default())
    });
    host.implementation(plan, error);
}

struct FailsOnDrop;
impl Drop for FailsOnDrop {
    fn drop(&mut self) {
        crate::common::members::say("drop".into());
        panic!("frame drop");
    }
}
impl Piece for Box<FailsOnDrop> {
    const DESC: &'static crate::NodeDesc = MAP;
    const STARTS: bool = true;
    const STOPS: bool = true;
    type Consts = bool;
    type In = (i64,);
    type Out = i64;
    fn init(_: &bool) -> Result<Self, Fault> {
        Ok(Box::new(FailsOnDrop))
    }
    fn start(&mut self, fail: &bool, _: &mut Cx<'_>) -> Result<(), Fault> {
        if *fail {
            return Err(Fault::new("value.missing_key", MAP.at));
        }
        Ok(())
    }
    fn run(
        &mut self,
        _: &bool,
        (key,): (In<'_, i64>,),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        out.write(*key.value().unwrap());
        Ok(())
    }
    fn stop(
        &mut self,
        _: &bool,
        _: (In<'_, i64>,),
        _: In<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        crate::common::members::say("ending".into());
        Ok(())
    }
}

// ERR-8, ERR-17. A frame is detached even if its destructor panics.
// A start error remains primary and every started sibling stops once.
#[test]
fn drop_panic_during_retirement_shutdown_and_rollback() {
    for (rollback, retire) in [(false, true), (false, false), (true, false)] {
        said();
        let mut host = Graphs::new(number);
        host.wire(|w, key| w.node::<Box<FailsOnDrop>>(rollback, (key,)), error);
        host.wire(|w, key| w.node::<Hooked>((), (key, key, key)), error);
        if rollback {
            host.request(id(), 1);
        }
        host.request(id(), 0);
        if !rollback {
            host.request(id(), 1);
        }
        let failure = if rollback {
            host.cycle(1).unwrap_err()
        } else {
            host.cycle(1).unwrap();
            if retire {
                host.release(id(), 0);
                host.cycle(2).unwrap_err()
            } else {
                host.end().unwrap_err()
            }
        };
        assert_eq!(&*failure.path.steps[0].key, "0");
        if rollback {
            assert_eq!(failure.code, "value.missing_key");
            assert_eq!(failure.phase, crate::Phase::Start);
        } else {
            assert_eq!(failure.code, crate::Failure::PANIC);
            assert_eq!(failure.phase, crate::Phase::Stop);
        }
        host.end().unwrap();
        let calls = said();
        assert_eq!(calls.iter().filter(|s| s.as_str() == "drop").count(), 1);
        assert_eq!(
            calls.iter().filter(|s| s.as_str() == "ending").count(),
            usize::from(!rollback)
        );
        assert_eq!(calls.iter().filter(|s| s.starts_with("stop 1 ")).count(), 1);
    }
}

// MESH-6. The first circle crosses instances. Reading its error
// chooses another ask, bringing a third member into the circle.
// The outside reader receives just the visible ticks.
#[test]
fn circle_grows_after_reading_an_error() {
    let mut names = Instances::new(2);
    let (a, _) = names.intern("price", "", 0, "first").unwrap();
    let (b, _) = names.intern("price", "", 1, "other").unwrap();
    let mut host =
        Graphs::new(move |instance, key: &i64| if instance == b { 1 } else { *key as usize });
    host.wire(
        |w, key| {
            let first = w.ask(b, key, |v: &i64| *v);
            w.ask(a, first, |v: &i64| *v)
        },
        |_| -10,
    );
    host.wire(|w, key| w.ask(a, key, |v: &i64| *v), |_| 2);
    host.wire(
        |w, _| {
            let key = w.replay(vec![(0, 0_i64), (1, 0)]);
            w.ask(a, key, |v: &i64| *v)
        },
        |_| -30,
    );
    host.wire(
        |w, _| {
            let key = w.replay(vec![(0, 0_i64)]);
            let value = w.ask(a, key, |v: &i64| *v);
            w.node::<Count>((), (value,))
        },
        error,
    );
    host.request(a, 3);
    for time in 1..=2 {
        host.cycle(time).unwrap();
        for (instance, key, expected) in [(a, 0, -10), (b, 0, 2), (a, 2, -30), (a, 3, 90)] {
            assert_eq!(host.read::<i64>(instance, &key), Some((1, Some(&expected))));
        }
    }
    host.release(a, 3);
    assert_eq!(host.cycle(3).unwrap().stops, 4);
}

// MESH-6. The stateful computation continues behind the circle
// error. A reader outside sees only the initial error and repair.
#[test]
fn hidden_runs_survive_repair() {
    let mut host = Graphs::new(number);
    host.wire(
        |w, _| {
            let key = w.replay(vec![(0, 0_i64), (2, 1)]);
            let value = ask(w, key);
            let base = w.replay(vec![(0, 1_i64), (1, 2)]);
            w.node::<Cell>((), (value, base))
        },
        error,
    );
    host.wire(|_, key| key, error);
    host.wire(
        |w, _| {
            let key = w.replay(vec![(0, 0_i64)]);
            let price = ask(w, key);
            w.node::<Count>((), (price,))
        },
        error,
    );
    host.request(id(), 2);
    for now in 1..=2 {
        host.cycle(now).unwrap();
        assert_eq!(host.read::<i64>(id(), &2), Some((1, Some(&99))));
    }
    host.cycle(3).unwrap();
    assert_eq!(host.read::<i64>(id(), &0), Some((3, Some(&3012))));
    assert_eq!(host.read::<i64>(id(), &2), Some((3, Some(&3212))));
    host.end().unwrap();
}

// MESH-9. Follow recursive calls while wiring, with either a
// terminating depth or an ask that passes the declaration bound.
#[test]
fn recursive_instance_limit() {
    fn wire(
        names: &mut Instances<i64>,
        host: &mut Graphs<i64>,
        depth: i64,
        end: i64,
    ) -> Result<InstanceKey, Limit> {
        let (here, new) = names.intern("price", "x", depth, "recursive ask")?;
        if new {
            let next = if depth < end {
                Some(wire(names, host, depth + 1, end)?)
            } else {
                None
            };
            host.wire(
                |w, key| {
                    if let Some(next) = next {
                        w.ask(next, key, |v: &i64| v + 1)
                    } else {
                        key
                    }
                },
                error,
            );
        }
        Ok(here)
    }
    let mut names = Instances::new(3);
    let mut host = Graphs::new(|_, _: &i64| 0);
    assert_eq!(
        wire(&mut names, &mut host, 0, 4),
        Err(Limit {
            code: "graph.instance_limit",
            at: "recursive ask"
        })
    );
    let mut names = Instances::new(3);
    // Recursive wiring registers the deepest implementation first.
    let mut host = Graphs::new(|instance, _: &i64| 2 - instance.index());
    let first = wire(&mut names, &mut host, 0, 2).unwrap();
    host.request(first, 5);
    assert_eq!(host.cycle(1).unwrap().starts, 3);
    assert_eq!(host.read::<i64>(first, &5), Some((1, Some(&7))));
    host.end().unwrap();
}

// MESH-5. A probe records every invocation, including losses.
struct Probe;
impl Piece for Box<Probe> {
    const DESC: &'static crate::NodeDesc = MAP;
    type Consts = i64;
    type In = (i64,);
    type Out = i64;
    fn init(_: &i64) -> Result<Self, Fault> {
        Ok(Box::new(Probe))
    }
    fn run(
        &mut self,
        index: &i64,
        (input,): (In<'_, i64>,),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        crate::common::members::say(index.to_string());
        if let Some(v) = input.value() {
            out.write(*v)
        } else {
            out.invalidate()
        }
        Ok(())
    }
}

// MESH-4/5. An independent recursive model evaluates a different
// set of selections each turn. Each leaf may tick, lose or hold.
#[test]
fn changing_graph_against_recursion() {
    const N: usize = 9;
    const LEAVES: usize = 3;
    type Sample = (i64, Option<i64>);
    fn evaluate(
        i: usize,
        edges: &[usize; N],
        prior: &[usize; N],
        old: &[Sample; N],
        leaves: &[Sample; LEAVES],
        now: i64,
    ) -> Sample {
        if i < LEAVES {
            return leaves[i];
        }
        let (stamp, value) = evaluate(edges[i], edges, prior, old, leaves, now);
        if value.is_some() && (edges[i] != prior[i] || stamp == now) {
            (now, value)
        } else if value.is_none() && old[i].1.is_some() {
            (-now, None)
        } else {
            old[i]
        }
    }
    for seed in 0..if cfg!(miri) { 1 } else { 12 } {
        let mut random = Random::new(seed);
        let mut scripts: [Vec<_>; N] = std::array::from_fn(|_| Vec::new());
        let mut sources: [Vec<_>; LEAVES] = std::array::from_fn(|_| Vec::new());
        let mut edges = [usize::MAX; N];
        let mut state = [(0, None); N];
        let mut expected = Vec::new();
        for now in 1..=if cfg!(miri) { 6 } else { 60 } {
            let prior = edges;
            let mut leaves = [(0, None); LEAVES];
            for (i, source) in sources.iter_mut().enumerate() {
                leaves[i] = state[i];
                match random.below(5) {
                    0 if state[i].1.is_some() => {
                        source.push((now - 1, None));
                        leaves[i] = (-now, None);
                    }
                    1 | 2 => {
                        let v = Some(random.below(4));
                        source.push((now - 1, v));
                        leaves[i] = (now, v);
                    }
                    _ => {}
                }
            }
            for i in LEAVES..N {
                if now == 1 || random.below(3) == 0 {
                    edges[i] = random.below(i as u64) as usize;
                    scripts[i].push((now - 1, edges[i] as i64));
                }
            }
            state = std::array::from_fn(|i| evaluate(i, &edges, &prior, &state, &leaves, now));
            expected.push((now, state));
        }
        let mut host = Graphs::new(number);
        for (i, script) in scripts.into_iter().enumerate() {
            host.wire(
                |w, _| {
                    let input = if i < LEAVES {
                        crate::common::members::maybe(w, std::mem::take(&mut sources[i]))
                    } else {
                        let key = w.replay(script);
                        ask(w, key)
                    };
                    w.node::<Box<Probe>>(i as i64, (input,))
                },
                error,
            );
            host.request(id(), i as i64);
        }
        said();
        for (now, model) in expected {
            host.cycle(now).unwrap();
            let mut calls = said();
            calls.sort();
            let mut runs = Vec::new();
            for (i, (stamp, value)) in model.into_iter().enumerate() {
                assert_eq!(
                    host.read::<i64>(id(), &(i as i64)),
                    Some((stamp, value.as_ref())),
                    "seed {seed} turn {now} key {i}"
                );
                if stamp.abs() == now {
                    runs.push(i.to_string());
                }
            }
            assert_eq!(calls, runs, "seed {seed} turn {now}");
        }
        host.end().unwrap();
    }
}
