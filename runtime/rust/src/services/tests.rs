//! SVC-4, SVC-5 and SVC-37 with simulated adaptor outputs. Time advances
//! only to the next wake. See also the hgraph comparisons in common/activity.

use super::*;
use crate::common::START;
use crate::common::keys::play;
use crate::common::members::Act::{Remove, Set as Put};
use crate::common::members::{MAP, dict, drive, gives};
use crate::common::refs::{Item, keyed, row, shows};
use crate::composite::Moved;
use crate::table::set::KeyChange;
use crate::types::Str;
use crate::{Join, trial};

/// SVC-4, CTRL-2. A late reader and a replacement sample the shared feed.
#[test]
fn feed_in_graph_and_members() {
    shows("7 _ 9 - 8", |w| Feed::post(row(w, "7 _ 9 null 8")).read());
    let mut w = Wiring::new();
    let feed = Feed::post(row(&mut w, "7 _ 9"));
    let who = keyed(
        &mut w,
        &[&[Put(1, 1)], &[Put(2, 2)], &[Remove(1)], &[Put(1, 1)]],
    );
    let made = w.map(MAP, Join::Inner, (who,), |child, _| {
        let quote = feed.in_member(child).read();
        child.node::<Item>((), (quote,))
    });
    w.result(made);
    gives::<Dict<i64, i64>>(w, &["0 {1: 7}", "1 {2: 7}", "2 {2: 9} -1", "3 {1: 9}"]);
}

/// SVC-37, CSVC-29, END-10. A missing key, a slot reused by another
/// key, a late sample, a repeated argument and an argument loss.
#[test]
fn follows_only_the_current_endpoint() {
    shows("_ 30 - _ 31 40 _ - 40 41", |w| {
        let d = keyed(
            w,
            &[
                &[],
                &[Put(3, 30)],
                &[Remove(3)],
                &[Put(4, 40)],
                &[Put(3, 31)],
                &[],
                &[],
                &[],
                &[],
                &[Put(4, 41)],
            ],
        );
        let key = row(w, "3 _ _ _ _ 4 4 null 4");
        w.subscription(d, |w, service| service.call(w, key)).0
    });
}

/// CSVC-6, CSVC-24, CSVC-29. Each publication carries the exact net delta.
fn changes(w: Wiring) -> Vec<(Time, Vec<i64>, Vec<i64>)> {
    changes_by(w, |key: &i64| *key)
}

/// The same for keys of any type, each as `show` gives it.
fn changes_by<K: Key, S: Ord>(w: Wiring, show: impl Fn(&K) -> S) -> Vec<(Time, Vec<S>, Vec<S>)> {
    let mut ticks = Vec::new();
    drive(
        w,
        |_| {},
        |time, input: In<'_, Set<K>>| {
            let keys = input.value().unwrap().keys(START + time);
            assert!(keys.valid());
            assert_eq!(keys.modified(), input.modified());
            if let Some(delta) = keys.delta() {
                let mut added = Vec::new();
                let mut removed = Vec::new();
                for change in delta {
                    match change {
                        KeyChange::Added(key) => added.push(show(key)),
                        KeyChange::Removed(key) => removed.push(show(key)),
                    }
                }
                added.sort_unstable();
                removed.sort_unstable();
                ticks.push((time, added, removed));
            }
        },
    )
    .unwrap();
    ticks
}

#[test]
fn handoffs_and_last_leave_across_graph_and_members() {
    let mut w = Wiring::new();
    // No assigned entries. Even a member whose result never becomes
    // valid has to release its key.
    let d = keyed(&mut w, &[]);
    let who = keyed(
        &mut w,
        &[
            &[],
            &[Put(1, 7), Put(2, 7)],
            &[Remove(2)],
            &[Remove(1), Put(3, 7)],
            &[Put(3, 9)],
            &[Remove(3)],
            &[Put(1, 8)],
            &[Remove(1)],
        ],
    );
    let (_, keys) = w.subscription(d, |w, service| {
        let key = row(w, "_ 7 null _ 8 8 null");
        service.call(w, key);
        w.map(MAP, Join::Inner, (who,), |child, (key,)| {
            service.in_member(child).call(child, key)
        })
    });
    w.result(keys);
    assert_eq!(
        changes(w),
        [
            (0, vec![], vec![]),
            (1, vec![7], vec![]),
            (4, vec![8, 9], vec![7]),
            (5, vec![], vec![9]),
            (7, vec![], vec![8]),
        ]
    );
}

/// A simulated adaptor. Each key maps to ten times itself, as in the
/// late-client illustration of SVC-37.
struct Scale {
    factor: i64,
}
registered! { [] Scale { Self { factor } } }

impl Piece for Scale {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "scale",
        at: Place {
            file: file!(),
            line: line!(),
        },
    };
    type Consts = ();
    type In = (Set<i64>,);
    type Out = Dict<i64, i64>;

    fn init(_: &()) -> Result<Self, Fault> {
        Ok(Self { factor: 10 })
    }

    fn run(
        &mut self,
        _: &(),
        (input,): (In<'_, Set<i64>>,),
        out: &mut Out<'_, Self::Out>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let keys = input.value().unwrap().keys(cx.now());
        for change in keys.delta().unwrap() {
            match change {
                KeyChange::Added(&key) => out.set(key, key * self.factor),
                KeyChange::Removed(&key) => out.remove(key),
            }
        }
        Ok(())
    }
}

/// SVC-23, CSVC-5, CSVC-29. Feedback delays keys alone. Sharing, taking
/// over and repeating a key create no extra cycle.
#[test]
fn feedback_has_one_wake_per_net_change() {
    let mut w = Wiring::new();
    let result = w.feedback_subscription(
        |w, keys| w.node::<Scale>((), (keys,)),
        |w, service| {
            let first = row(w, "3 _ _ null");
            service.call(w, first);
            let late = row(w, "_ _ 3 _ _ 4 _ 4 _ null");
            service.call(w, late)
        },
    );
    w.result(result);
    let mut cycles = Vec::new();
    drive(
        w,
        |_| {},
        |time, input: In<'_, i64>| {
            cycles.push((time, input.modified(), input.value().copied()));
        },
    )
    .unwrap();
    assert_eq!(
        cycles,
        [
            (0, false, None),
            (1, false, None),
            (2, true, Some(30)),
            (3, false, Some(30)),
            (5, false, None),
            (6, true, Some(40)),
            (7, false, Some(40)),
            (9, false, None),
            (10, false, None),
        ]
    );
}

/// CSVC-6. Count actual downstream evaluations as well as delta entries.
struct CountTicks {
    ticks: i64,
}
registered! { [] CountTicks { Self { ticks } } }

impl Piece for CountTicks {
    const DESC: &'static NodeDesc = Scale::DESC;
    type Consts = i64;
    type In = (Set<i64>,);
    type Out = i64;

    fn init(_: &i64) -> Result<Self, Fault> {
        Ok(Self { ticks: 0 })
    }

    fn run(
        &mut self,
        n: &i64,
        (input,): (In<'_, Set<i64>>,),
        out: &mut Out<'_, i64>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let keys = input.value().unwrap().keys(cx.now());
        assert_eq!(keys.members().count(), *n as usize);
        assert_eq!(keys.delta().unwrap().count(), *n as usize);
        assert!((0..*n).all(|k| keys.contains(&k)));
        self.ticks += 1;
        out.write(self.ticks);
        Ok(())
    }
}

#[test]
fn ten_thousand_members_make_one_tick() {
    let n = if cfg!(miri) { 10 } else { 10_000 };
    let mut w = Wiring::new();
    let who = dict(&mut w, vec![(0, (0..n).map(|k| Put(k, k)).collect())]);
    let d = keyed(&mut w, &[&[Put(0, 1)], &[Put(0, 2)]]);
    let (_, keys) = w.subscription(d, |w, service| {
        w.map(MAP, Join::Inner, (who,), |child, (key,)| {
            service.in_member(child).call(child, key)
        })
    });
    let count = w.node::<CountTicks>(n, (keys,));
    w.result(count);
    let mut calls = Vec::new();
    drive(
        w,
        |_| {
            trial::counts();
        },
        |_, input: In<'_, i64>| {
            calls.push((
                trial::counts().resolved,
                input.modified(),
                input.value().copied(),
            ));
        },
    )
    .unwrap();
    // TIME-10. Only the one watch on key zero wakes on the next tick.
    assert_eq!(calls, [(n as usize, true, Some(1)), (1, false, Some(1))]);
}

/// SVC-9, SVC-23. The hgraph case demo.services::clients_of_each_entry
/// (each_key), with a = 1 and b = 2. Pause even between individual sends.
#[test]
fn desk_serves_each_entry_after_one_step() {
    for seed in 1..=if cfg!(miri) { 1 } else { 12 } {
        let _waits = trial::wait_one_in(Some(3), seed);
        let mut w = Wiring::new();
        let who = keyed(&mut w, &[&[Put(1, 1), Put(2, 2)]]);
        let result = w.feedback_subscription(
            |w, keys| w.node::<Scale>((), (keys,)),
            |w, service| {
                w.map(MAP, Join::Inner, (who,), |child, (key,)| {
                    service.in_member(child).call(child, key)
                })
            },
        );
        w.result(result);
        gives::<Dict<i64, i64>>(w, &["1 {1: 10, 2: 20}"]);
    }
}

/// CSVC-6, SVC-9. Two services use the same key in the same graph. The
/// second holding it cannot mask the first losing its only client.
#[test]
fn books_are_separate_even_with_one_assigned_dictionary() {
    let mut w = Wiring::new();
    let d = keyed(&mut w, &[&[Put(3, 30)]]);
    let (_, keys) = w.subscription(d, |w, first| {
        w.subscription(d, |w, second| {
            let a = row(w, "3 null");
            let b = row(w, "3");
            first.call(w, a);
            second.call(w, b);
        })
    });
    w.result(keys);
    assert_eq!(changes(w), [(0, vec![3], vec![]), (1, vec![], vec![3])]);
}

/// A key that is longer than a `Str` keeps in its own bytes.
const LONG: &str = "a name too long for the inline text of a key";

/// What the adaptor gives for two keys of text.
fn by_text(w: &mut Wiring) -> Wire<Dict<Str, i64>> {
    let [short, long] = ["a", LONG].map(Str::from);
    play(
        w,
        vec![
            (0, vec![(short.clone(), Some(1)), (long.clone(), Some(2))]),
            (3, vec![(long, Some(3)), (short, Some(4))]),
        ],
    )
}

/// A client in the graph, whose result it gives, and one in each member of a `map`.
fn text_clients(w: &mut Wiring, service: Subscription<'_, Str, i64>) -> Wire<i64> {
    let [short, long] = ["a", LONG].map(Str::from);
    let key = w.replay_moves(vec![
        (0, Moved::Given(short.clone())),
        (1, Moved::Given(long.clone())),
        (4, Moved::Lost),
        (5, Moved::Given(short.clone())),
    ]);
    let who = play(
        w,
        vec![
            (1, vec![(short.clone(), Some(1))]),
            (2, vec![(short, None), (long.clone(), Some(1))]),
            (6, vec![(long, None)]),
        ],
    );
    w.map(MAP, Join::Inner, (who,), |child, _| {
        let key = child.key();
        service.in_member(child).call(child, key)
    });
    service.call(w, key)
}

/// SVC-9, SVC-37, CSVC-6. A key may be a text, short or long. Each client follows its
/// own key, a handover between the graph and a member tells of nothing, and the last
/// leave of a key does.
#[test]
fn text_keys_are_counted_and_followed() {
    shows("1 2 _ 3 - 4 _", |w| {
        let d = by_text(w);
        w.subscription(d, text_clients).0
    });

    let mut w = Wiring::new();
    let d = by_text(&mut w);
    let (_, keys) = w.subscription(d, text_clients);
    w.result(keys);
    let text = |text: &str| vec![text.to_owned()];
    assert_eq!(
        changes_by(w, |key: &Str| key.as_str().to_owned()),
        [
            (0, text("a"), vec![]),
            (1, text(LONG), vec![]),
            (2, vec![], text("a")),
            (5, text("a"), vec![]),
            (6, vec![], text(LONG)),
        ]
    );
}
