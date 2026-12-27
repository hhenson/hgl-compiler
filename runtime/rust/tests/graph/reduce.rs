//! RED-1 to RED-7 on the engine: compare a changing map with a fresh fold,
//! and check the lifetimes and publications that a value alone cannot show.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::sync::Arc;

use hgl_engine::{
    Cx, Dict, Fault, In, Join, NodeDesc, Out, Piece, ReduceStep, Reduction, Wiring, stored,
};

use crate::common::Alone;
use crate::common::members::Act::{self, Clear, Remove, Set};
use crate::common::members::{Clears, MAP, desc, dict, drive, gives, maybe, value};

/// A positive number is whole. -1 stands for a partial member (FN-12),
/// -2 makes the step invalidate its result. The map invalidates a zero.
#[derive(Default)]
struct Add;

impl ReduceStep for Add {
    type Member = i64;
    type Acc = i64;

    fn combine(&mut self, a: i64, b: &i64) -> Result<Reduction<i64>, Fault> {
        Ok(match (a, *b) {
            (-1, _) | (_, -1) => Reduction::Waits,
            (-2, _) | (_, -2) => Reduction::GaveNone,
            _ => Reduction::Value(a + b),
        })
    }
}

/// A noncommutative function makes the position order observable (RED-5).
#[derive(Default)]
struct Append;

impl ReduceStep for Append {
    type Member = i64;
    type Acc = i64;

    fn combine(&mut self, a: i64, b: &i64) -> Result<Reduction<i64>, Fault> {
        Ok(if *b == -1 {
            Reduction::Waits
        } else {
            Reduction::Value((a * 10 + b) % 1_000_000_007)
        })
    }
}

/// RED-1, RED-2, RED-4, RED-5, RED-7. No slot indices, deltas or cached
/// results in the model. Include batches, slot reuse and keys with no value.
#[test]
fn reduce_against_a_fresh_fold() {
    let (seeds, cycles) = if cfg!(miri) { (1, 20) } else { (20, 2000) };
    for seed in 1..=seeds {
        let mut bits = seed as u64;
        let mut next = || {
            bits = bits.wrapping_mul(6364136223846793005).wrapping_add(1);
            (bits >> 32) as usize
        };
        let mut script = Vec::new();
        let mut held = [0; 37];
        let mut expected = Vec::new();
        for time in 1..=cycles {
            let mut acts = Vec::new();
            for _ in 0..=next() % 4 {
                let i = next() % held.len();
                let key = i as i64;
                let v = match next() % 32 {
                    0 => {
                        held.fill(0);
                        acts.push(Clear);
                        continue;
                    }
                    1..=7 => {
                        held[i] = 0;
                        acts.push(Remove(key));
                        continue;
                    }
                    8..=13 => 0,
                    14 => -1,
                    _ => 1 + (next() % 9) as i64,
                };
                acts.push(Set(key, v));
                held[i] = v;
            }
            script.push((time, acts));
            let mut values = held.iter().copied().filter(|&v| v != 0);
            let tree = if held.contains(&-1) && values.clone().count() > 1 {
                None
            } else {
                Some(values.clone().sum::<i64>())
            };
            let ordered = values.try_fold(5, |sum, v| {
                (v != -1).then_some((sum * 10 + v) % 1_000_000_007)
            });
            expected.push([tree, ordered]);
        }
        for form in 0..2 {
            let mut w = Wiring::new();
            let d = dict(&mut w, script.clone());
            let items = w.map(MAP, Join::Inner, (d,), |inner, (v,)| {
                inner.node::<Clears>((), (v,))
            });
            let zero = value(&mut w, vec![(1, if form == 0 { 0 } else { 5 })]);
            let result = if form == 0 {
                w.reduce::<Add, _>(items, Some(zero))
            } else {
                w.reduce_ordered::<Append>(items, zero)
            };
            w.result(result);
            let mut seen = 0;
            drive(
                w,
                |_| {},
                |time, actual: In<'_, i64>| {
                    assert_eq!(
                        actual.value().copied(),
                        expected[seen][form],
                        "seed {seed}, form {form}, cycle {time}"
                    );
                    seen += 1;
                },
            )
            .unwrap();
            assert_eq!(seen, expected.len());
        }
    }
}

/// RED-2, RED-3, RED-6. At the root neither waits nor gave-none may
/// choose zero. One level higher only gave-none lets the other side through.
#[test]
fn waits_and_gave_none_differ_below_the_root() {
    let mut w = Wiring::new();
    let d = dict(
        &mut w,
        vec![
            (1, vec![Set(5, -1)]),
            (2, vec![Set(6, 2)]),
            (3, vec![Set(7, 3)]),
            (4, vec![Set(5, -2)]),
            (5, vec![Remove(7)]),
            (6, vec![Set(5, 1)]),
            (7, vec![Set(6, -1)]),
            (8, vec![Clear]),
        ],
    );
    let zero = value(&mut w, vec![(1, 0), (3, 0)]);
    let result = w.reduce::<Add, _>(d, Some(zero));
    w.result(result);
    gives::<i64>(
        w,
        &[
            "1 -1", "2 lost -", "4 3", "5 lost -", "6 3", "7 lost -", "8 0",
        ],
    );
}

thread_local! {
    static STARTS: Cell<usize> = const { Cell::new(0) };
    static STOPS: Cell<usize> = const { Cell::new(0) };
    static CALLS: Cell<usize> = const { Cell::new(0) };
}

#[derive(Default)]
struct Count(i64);

impl ReduceStep for Count {
    type Member = i64;
    type Acc = i64;

    fn start(&mut self) {
        assert_eq!(self.0, 0);
        STARTS.set(STARTS.get() + 1);
    }

    fn stop(&mut self) {
        STOPS.set(STOPS.get() + 1);
    }

    fn combine(&mut self, a: i64, b: &i64) -> Result<Reduction<i64>, Fault> {
        CALLS.set(CALLS.get() + 1);
        self.0 += 1;
        Ok(match a {
            -2 => Reduction::GaveNone,
            -1 => Reduction::Waits,
            _ => Reduction::Value(a + b + self.0),
        })
    }
}

fn counts() -> (usize, usize, usize) {
    (STARTS.take(), STOPS.take(), CALLS.take())
}

const WIDTH: usize = if cfg!(miri) { 32 } else { 10_000 };

/// Both inputs and this step's previous sum. Keeping the count outside
/// the result lets a fresh sum check the value independently of the work.
type Call = (i64, i64, Option<i64>);

thread_local! {
    static SUM_CALLS: RefCell<Vec<Call>> = const { RefCell::new(Vec::new()) };
}

#[derive(Default)]
struct CountedSum(Option<i64>);

impl ReduceStep for CountedSum {
    type Member = i64;
    type Acc = i64;

    fn start(&mut self) {
        assert_eq!(self.0, None);
        STARTS.set(STARTS.get() + 1);
    }

    fn stop(&mut self) {
        assert!(self.0.is_some());
        STOPS.set(STOPS.get() + 1);
    }

    fn combine(&mut self, a: i64, b: &i64) -> Result<Reduction<i64>, Fault> {
        SUM_CALLS.with_borrow_mut(|calls| calls.push((a, *b, self.0)));
        self.0 = Some(a + b);
        Ok(Reduction::Value(a + b))
    }
}

/// RED-2, RED-3. Take the union of the paths as aligned ranges of leaves.
/// Sum each half afresh. All members are positive, so zero means a gap.
fn tree_calls(before: &[i64], after: &[i64], changed: &[usize]) -> Vec<Call> {
    let mut ranges = BTreeSet::new();
    for &i in changed {
        for level in 1..=WIDTH.next_power_of_two().ilog2() {
            let size = 1 << level;
            ranges.insert((i / size * size, size));
        }
    }
    let mut calls = Vec::new();
    for (start, size) in ranges {
        let mid = (start + size / 2).min(WIDTH);
        let end = (start + size).min(WIDTH);
        let left = after[start..mid].iter().sum();
        let right = after[mid..end].iter().sum();
        if left != 0 && right != 0 {
            let live = before[start..mid].iter().any(|&v| v != 0)
                && before[mid..end].iter().any(|&v| v != 0);
            calls.push((left, right, live.then(|| before[start..end].iter().sum())));
        }
    }
    calls.sort_unstable();
    calls
}

/// RED-5. Fold both lists from scratch, recording only the live suffix.
fn ordered_calls(before: &[i64], after: &[i64], changed: &[usize]) -> Vec<Call> {
    let first = changed.iter().min().copied().unwrap_or(WIDTH);
    let mut calls = Vec::new();
    let (mut old, mut sum) = (0, 0);
    for i in 0..WIDTH {
        old += before[i];
        if i >= first && after[i] != 0 {
            calls.push((sum, after[i], (before[i] != 0).then_some(old)));
        }
        sum += after[i];
    }
    calls
}

/// RED-2, RED-3, RED-5. Start with keys in slot order. Each subsequent
/// walk gives its edits, expected starts and expected stops. Return the
/// call counts after checking the inputs and state of every affected step.
fn check_work(ordered: bool, walks: &[(Vec<Act>, usize, usize)]) -> Vec<usize> {
    let mut w = Wiring::new();
    let mut held: Vec<_> = (1..=WIDTH as i64).collect();
    let initial = (0..WIDTH as i64).map(|i| Set(i, i + 1)).collect();
    let edits = std::iter::once(initial).chain(walks.iter().map(|(acts, _, _)| acts.clone()));
    let entries = dict(&mut w, (1..).zip(edits).collect());
    let result = if ordered {
        let seed = value(&mut w, vec![(1, 0)]);
        w.reduce_ordered::<CountedSum>(entries, seed)
    } else {
        w.reduce::<CountedSum, _>(entries, None)
    };
    w.result(result);
    let mut work = Vec::new();
    let full = if ordered { WIDTH } else { WIDTH - 1 };
    drive(
        w,
        |_| {},
        |time, result: In<'_, i64>| {
            let mut calls = SUM_CALLS.take();
            if time == 1 {
                assert_eq!((STARTS.take(), STOPS.take(), calls.len()), (full, 0, full));
                assert!(result.modified());
            } else {
                let (acts, starts, stops) = &walks[work.len()];
                assert_eq!(
                    (STARTS.take(), STOPS.take()),
                    (*starts, *stops),
                    "cycle {time}"
                );
                assert_eq!(result.modified(), !acts.is_empty(), "cycle {time}");
                let before = held.clone();
                let mut changed = Vec::new();
                for &act in acts {
                    let (key, v) = match act {
                        Set(k, v) => (k, v),
                        Remove(k) => (k, 0),
                        Clear => unreachable!(),
                    };
                    held[key as usize] = v;
                    changed.push(key as usize);
                }
                let expected = if ordered {
                    ordered_calls(&before, &held, &changed)
                } else {
                    calls.sort_unstable();
                    tree_calls(&before, &held, &changed)
                };
                assert_eq!(calls.len(), expected.len(), "cycle {time}");
                for (actual, wanted) in calls.iter().zip(expected) {
                    assert_eq!(*actual, wanted, "cycle {time}, ordered {ordered}");
                }
                work.push(calls.len());
            }
            assert_eq!(
                result.value().copied(),
                Some(held.iter().sum()),
                "cycle {time}"
            );
        },
    )
    .unwrap();
    assert_eq!(work.len(), walks.len());
    assert_eq!(
        (STARTS.take(), STOPS.take(), SUM_CALLS.take().len()),
        (0, full, 0)
    );
    work
}

/// RED-3. A full-depth control, then paths meeting only at the root.
#[test]
fn two_distant_leaves_share_one_root_call() {
    let depth = WIDTH.next_power_of_two().ilog2() as usize;
    let right = 1 << (depth - 1);
    let walks = [
        (vec![Set(0, 7)], 0, 0),
        (vec![Set(0, 8), Set(right, 9)], 0, 0),
    ];
    let work = check_work(false, &walks);
    // The right subtree can be shorter, with empty siblings passed through.
    let right_depth = (WIDTH - right as usize).next_power_of_two().ilog2() as usize;
    assert_eq!(work, [depth, depth + right_depth]);
}

/// RED-3, RED-5. Adjacent changes share their entire path. Deliver the
/// earliest pair last so a chain starting at the first edit misses work.
#[test]
fn one_percent_burst_runs_each_affected_step_once() {
    let pairs = if cfg!(miri) { 2 } else { WIDTH / 200 };
    let first = WIDTH / 4;
    let stride = (WIDTH - first) / pairs;
    let mut burst = Vec::new();
    for i in (0..pairs).rev() {
        let key = (first + i * stride) as i64;
        burst.extend([Set(key, key + 2), Set(key + 1, key + 4)]);
    }
    let walks = [(burst, 0, 0), (vec![], 0, 0)];
    assert_eq!(check_work(false, &walks)[1], 0);
    assert_eq!(check_work(true, &walks), [WIDTH - first, 0]);
}

/// END-5, RED-2, RED-3, RED-5. A remove and set together keep the step.
/// Across cycles each missing member stops one step and gets a fresh one.
#[test]
fn remove_and_restore_preserve_unaffected_steps() {
    let keys = [3, 5, WIDTH as i64 / 2 + 1, WIDTH as i64 - 1];
    // Equal replacements make the sum independent of free slot reuse order.
    let together = keys.iter().flat_map(|&k| [Remove(k), Set(k, 1)]).collect();
    let remove = keys.iter().copied().map(Remove).collect();
    let restore = keys.iter().map(|&k| Set(k, 1)).collect();
    // Visit even the untouched branches and prefix to observe their saved state.
    let all = (0..WIDTH as i64).map(|k| Set(k, 1)).collect();
    let walks = [
        (together, 0, 0),
        (remove, 0, keys.len()),
        (restore, keys.len(), 0),
        (all, 0, 0),
    ];
    for ordered in [false, true] {
        check_work(ordered, &walks);
    }
}

/// RED-2, RED-3. Growth, a hole and its reuse. Starts and stops count
/// even if they cancel. No more than one call per level on a single change.
#[test]
fn tree_steps_survive_growth() {
    let mut w = Wiring::new();
    let mut script = vec![(1, vec![Clear])];
    for i in 0..65 {
        script.push((i + 2, vec![Set(1000 - i, 1)]));
    }
    script.extend([
        (67, vec![Set(1000, 1)]),
        (68, vec![Remove(1000)]),
        (69, vec![Set(1001, 1)]),
        (70, vec![Clear]),
        (71, vec![Set(4, 1), Set(3, 1)]),
    ]);
    let d = dict(&mut w, script);
    let result = w.reduce::<Count, _>(d, None);
    w.result(result);
    drive(
        w,
        |_| {},
        |time, result: In<'_, i64>| {
            let (starts, stops, calls) = counts();
            let expected = match time {
                1 | 2 | 67 => (0, 0),
                68 => (0, 1),
                70 => (0, 64),
                _ => (1, 0),
            };
            assert_eq!((starts, stops), expected, "cycle {time}");
            let width = (time - 1).clamp(1, 65) as u32;
            assert!(calls <= width.next_power_of_two().ilog2() as usize);
            if time == 67 {
                assert_eq!(calls, 7);
            }
            match time {
                1 | 70 => assert!(!result.valid()),
                3 | 71 => assert_eq!(result.value(), Some(&3)),
                4 => assert_eq!(result.value(), Some(&5)),
                5 => assert_eq!(result.value(), Some(&8)),
                _ => (),
            }
        },
    )
    .unwrap();
    assert_eq!(counts(), (0, 1, 0));
}

/// RED-5. A late seed, a suffix, a gap, an append and fresh states on return.
#[test]
fn ordered_steps_run_only_from_the_change() {
    let mut w = Wiring::new();
    let script: Vec<(i64, Vec<Act>)> = vec![
        (1, vec![Set(2, 1), Set(0, 1), Set(1, 1)]),
        (3, vec![Set(1, 1)]),
        (4, vec![Remove(1)]),
        (5, vec![Set(3, 1)]),
        (6, vec![Set(1, 1)]),
        (9, vec![Clear]),
    ];
    let d = dict(&mut w, script);
    let seed = maybe(&mut w, vec![(2, Some(10)), (7, None), (8, Some(10))]);
    let result = w.reduce_ordered::<Count>(d, seed);
    w.result(result);
    let expected = [
        (None, (0, 0, 0)),
        (Some(16), (3, 0, 3)),
        (Some(18), (0, 0, 2)),
        (Some(16), (0, 1, 1)),
        (Some(18), (1, 0, 1)),
        (Some(22), (1, 0, 3)),
        (None, (0, 4, 0)),
        (Some(18), (4, 0, 4)),
        (Some(10), (0, 4, 0)),
    ];
    drive(
        w,
        |_| {},
        |time, result: In<'_, i64>| {
            assert_eq!(
                (result.value().copied(), counts()),
                expected[time as usize - 1],
                "cycle {time}"
            );
        },
    )
    .unwrap();
}

/// RED-1, RED-5. A boolean accumulator over integers. Zero invalidates
/// the step. Later members must not resume from the prefix before that step.
#[derive(Default)]
struct Parity;

impl ReduceStep for Parity {
    type Member = i64;
    type Acc = bool;

    fn combine(&mut self, odd: bool, item: &i64) -> Result<Reduction<bool>, Fault> {
        Ok(if *item == 0 {
            Reduction::GaveNone
        } else {
            Reduction::Value(odd ^ (item % 2 != 0))
        })
    }
}

#[test]
fn ordered_accumulator_can_have_another_type_and_lose_its_value() {
    let mut w = Wiring::new();
    let positions = dict(
        &mut w,
        vec![
            (1, vec![Set(0, 3), Set(1, 2), Set(2, 1)]),
            (2, vec![Set(1, 0)]),
            (3, vec![Set(2, 2)]),
            (4, vec![Remove(1)]),
        ],
    );
    let seed = w.replay(vec![(1, false), (5, true)]);
    let result = w.reduce_ordered::<Parity>(positions, seed);
    w.result(result);
    let mut got = Vec::new();
    drive(
        w,
        |_| {},
        |_, result: In<'_, bool>| got.push(result.value().copied()),
    )
    .unwrap();
    assert_eq!(got, [Some(false), None, None, Some(true), Some(false)]);
}

/// RED-2, RED-3, RED-6. Several changes in both halves meet at the root.
/// Each affected pair samples the completed lower level exactly once. An
/// identity tick by itself must not evaluate a step or publish a new result.
#[test]
fn a_batch_reaches_each_pair_once() {
    let mut w = Wiring::new();
    let entries = dict(
        &mut w,
        vec![
            (1, (0..8).map(|i| Set(i, 1)).collect()),
            (2, vec![Set(7, 1), Set(0, 1), Set(6, 1), Set(1, 1)]),
        ],
    );
    let zero = value(&mut w, vec![(1, 0), (3, 0)]);
    let result = w.reduce::<Count, _>(entries, Some(zero));
    w.result(result);
    drive(
        w,
        |_| {},
        |time, result: In<'_, i64>| {
            let expected = match time {
                1 => (15, true, (7, 0, 7)),
                2 => (20, true, (0, 0, 5)),
                3 => (20, false, (0, 0, 0)),
                _ => unreachable!(),
            };
            assert_eq!(
                (*result.value().unwrap(), result.modified(), counts()),
                expected
            );
        },
    )
    .unwrap();
    assert_eq!(counts(), (0, 7, 0));
}

/// RED-2. Losing a child result ends its parent's step. Only the child
/// keeps counting through the loss, including when it waits for a whole input.
#[test]
fn only_the_parent_restarts_after_a_child_loses_its_value() {
    for missing in [-2, -1] {
        let mut w = Wiring::new();
        let entries = dict(
            &mut w,
            vec![
                (1, vec![Set(0, 1), Set(1, 1), Set(2, 3)]),
                (2, vec![Set(0, missing)]),
                (3, vec![Set(0, 1)]),
            ],
        );
        let result = w.reduce::<Count, _>(entries, None);
        w.result(result);
        let mut got = Vec::new();
        drive(
            w,
            |_| {},
            |_, result: In<'_, i64>| {
                got.push((result.value().copied(), counts()));
            },
        )
        .unwrap();
        assert_eq!(
            got,
            [
                (Some(7), (2, 0, 2)),
                ((missing == -2).then_some(3), (0, 1, 1)),
                (Some(9), (1, 0, 2)),
            ]
        );
        assert_eq!(counts(), (0, 2, 0));
    }
}

/// END-4, RED-2. Repeated invalidation is quiet, including above a
/// pass-through. An equal publication of the passing side still ticks.
#[test]
fn an_invalid_pair_does_not_tick_the_other_side() {
    for extra in [false, true] {
        let mut w = Wiring::new();
        let mut initial = vec![Set(0, -2), Set(1, 1), Set(2, 3)];
        if extra {
            initial.extend([Set(3, 0), Set(4, 1), Remove(3)]);
        }
        let entries = dict(
            &mut w,
            vec![
                (1, initial),
                (2, vec![Set(1, 2)]),
                (3, vec![Set(2, 3)]),
                (4, vec![Remove(0), Remove(1)]),
            ],
        );
        let result = w.reduce::<Count, _>(entries, None);
        w.result(result);
        let mut got = Vec::new();
        drive(
            w,
            |_| {},
            |_, result: In<'_, i64>| {
                got.push((*result.value().unwrap(), result.modified(), counts()));
            },
        )
        .unwrap();
        let more = usize::from(extra);
        let first = if extra { 5 } else { 3 };
        let last = if extra { 6 } else { 3 };
        assert_eq!(
            got,
            [
                (first, true, (1 + more, 0, 1 + more)),
                (first, false, (0, 0, 1)),
                (last, true, (0, 0, more)),
                (last, false, (0, 1, 0)),
            ]
        );
        assert_eq!(counts(), (0, more, 0));
    }
}

/// TIME-2, TIME-3, RED-5. An append on the second walk sees the held
/// seed. Its repeated publication on the third walk really does run the prefix.
#[test]
fn seed_notifications_belong_to_one_walk() {
    let mut w = Wiring::new();
    let entries = dict(
        &mut w,
        vec![(1, vec![Set(0, 1), Set(1, 1)]), (2, vec![Set(2, 1)])],
    );
    let seed = value(&mut w, vec![(1, 10), (2, 10)]);
    let result = w.reduce_ordered::<Count>(entries, seed);
    w.result(result);
    let mut run = Alone::start(&Arc::new(w.plan()), 9).unwrap();
    run.wake(seed.node());
    for (node, expected, work) in [
        (entries.node(), 14, (2, 0, 2)),
        (entries.node(), 16, (1, 0, 1)),
        (seed.node(), 19, (0, 0, 3)),
    ] {
        run.wake(node);
        run.cycle(10).unwrap();
        assert_eq!(
            (run.result::<i64>().unwrap().value().copied(), counts()),
            (Some(expected), work)
        );
    }
    run.stop().unwrap();
    assert_eq!(counts(), (0, 3, 0));
}

node! {
    /// A fresh dictionary with a given number of unit entries (TYPE-16).
    Replaced, 1, {},
    (width: i64) -> Dict<i64, i64>,
    |_own, out, _cx| {
        out.write(Dict::default());
        for key in 0..*width.value().unwrap() {
            out.set(key, 1);
        }
    }
}

/// TIME-7, RED-2. Replacing both entries republishes them to the live
/// pair. Removing one ends the step and restoring it starts a fresh one.
#[test]
fn replacing_the_dictionary_keeps_the_tree_step_until_an_input_leaves() {
    let mut w = Wiring::new();
    let width = value(&mut w, vec![(1, 2), (2, 2), (3, 1), (4, 2)]);
    let entries = w.node::<Replaced>((), (width,));
    let result = w.reduce::<Count, _>(entries, None);
    w.result(result);
    let mut got = Vec::new();
    drive(
        w,
        |_| {},
        |_, result: In<'_, i64>| {
            got.push((*result.value().unwrap(), counts()));
        },
    )
    .unwrap();
    assert_eq!(
        got,
        [
            (3, (1, 0, 1)),
            (4, (0, 0, 1)),
            (1, (0, 1, 0)),
            (3, (1, 0, 1))
        ]
    );
    assert_eq!(counts(), (0, 1, 0));
}

/// RED-2, RED-5. A position that remains valid keeps its own callback.
#[test]
fn replacing_the_backing_dictionary_keeps_the_ordered_step() {
    let mut w = Wiring::new();
    let v = value(&mut w, vec![(1, 1), (2, 1)]);
    let positions = w.node::<Replaced>((), (v,));
    let seed = value(&mut w, vec![(1, 10)]);
    let result = w.reduce_ordered::<Count>(positions, seed);
    w.result(result);
    gives::<i64>(w, &["1 12", "2 13"]);
    assert_eq!(counts(), (1, 1, 2));
}

/// A native panic payload whose destructor also panics.
struct BadDrop;

impl Drop for BadDrop {
    fn drop(&mut self) {
        panic!("discarded payload");
    }
}

/// CRUN-6. Each start gets its own number so missing stops are observable.
#[derive(Default)]
struct PanickingStop<const BAD_DROP: bool>(usize);

thread_local! {
    static STOPPED: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}

impl<const BAD_DROP: bool> ReduceStep for PanickingStop<BAD_DROP> {
    type Member = i64;
    type Acc = i64;

    fn start(&mut self) {
        self.0 = STARTS.get() + 1;
        STARTS.set(self.0);
    }

    fn stop(&mut self) {
        let count = STOPPED.with_borrow_mut(|seen| {
            seen.push(self.0);
            seen.len()
        });
        if BAD_DROP {
            match count {
                1 => panic!("first"),
                2 => std::panic::panic_any(BadDrop),
                _ => return,
            }
        }
        panic!("stop {}", self.0);
    }

    fn combine(&mut self, a: i64, b: &i64) -> Result<Reduction<i64>, Fault> {
        Ok(Reduction::Value(a + b))
    }
}

/// CRUN-6, RED-9. No order assumed between steps.
fn check_stop_panic<const BAD_DROP: bool>(ordered: bool) {
    use hgl_engine::{Failure, Phase};

    STARTS.set(0);
    let mut w = Wiring::new();
    let entries = dict(&mut w, vec![(1, (0..4).map(|i| Set(i, i + 1)).collect())]);
    let result = if ordered {
        let seed = value(&mut w, vec![(1, 0)]);
        w.reduce_ordered::<PanickingStop<BAD_DROP>>(entries, seed)
    } else {
        w.reduce::<PanickingStop<BAD_DROP>, _>(entries, None)
    };
    w.result(result);
    let failed = drive(
        w,
        |_| {},
        |_, result: In<'_, i64>| {
            assert_eq!(result.value(), Some(&10));
        },
    )
    .unwrap_err();
    let mut stopped = STOPPED.take();
    let expected = if ordered { 4 } else { 3 };
    assert_eq!(STARTS.take(), expected);
    assert_eq!(failed.first.code, Failure::PANIC);
    assert_eq!(failed.first.phase, Phase::Stop);
    let message = if BAD_DROP {
        "first".to_owned()
    } else {
        format!("stop {}", stopped[0])
    };
    assert_eq!(failed.first.panic, Some(message));
    stopped.sort_unstable();
    assert_eq!(stopped, (1..=expected).collect::<Vec<_>>());
}

#[test]
fn a_panicking_step_still_stops_the_rest_of_the_tree() {
    check_stop_panic::<false>(false);
}

#[test]
fn a_panicking_step_still_stops_the_rest_of_the_chain() {
    check_stop_panic::<false>(true);
}

/// CRUN-6. Discarding the second panic cannot prevent the third stop.
#[test]
fn a_panicking_payload_keeps_the_first_failure_and_stops_the_rest() {
    check_stop_panic::<true>(false);
}
