//! RED-2, RED-3, RED-5, RED-9 on the engine, where each step is a graph: the lifetimes,
//! the work of a change and the wakes of the steps, and the folds over a list of a fixed
//! size.

use std::cell::Cell;

use hgl_engine::{Cx, Fault, In, NodeDesc, Out, Piece, Wakes, Wiring, stored};

use crate::common::members::Act::{Remove, Set};
use crate::common::members::{desc, dict, drive, gives, maybe, value};
use crate::common::reduce::{Joined, REDUCE, counts, random_graphs};

/// RED-2, RED-3: against a fresh sum, with a connection that every step reads.
#[test]
fn graph_steps_against_a_fresh_sum() {
    let (seeds, cycles) = if cfg!(miri) { (1, 20) } else { (20, 2000) };
    for seed in 0..seeds {
        random_graphs(seed, cycles);
    }
}

/// RED-2, RED-3: one change runs one step a level at most. A member that leaves stops
/// one step, and one that comes back starts one, with fresh state. What the steps share
/// runs each of them once.
#[test]
fn a_change_runs_one_step_a_level() {
    const KEYS: i64 = 64;
    let mut wiring = Wiring::new();
    let items = dict(
        &mut wiring,
        vec![
            (1, (0..KEYS).map(|key| Set(key, 1)).collect()),
            (2, vec![Set(5, 2)]),
            (3, vec![Set(5, 3), Set(40, 3)]),
            (4, vec![Remove(5)]),
            (5, vec![Set(5, 1)]),
        ],
    );
    let more = value(&mut wiring, vec![(1, 0), (6, 0)]);
    let result = wiring.reduce_graph(REDUCE, items, None, |wiring, left, right| {
        let more = wiring.outer(more);
        wiring.node::<Joined>((), (left, right, more))
    });
    wiring.result(result);
    counts();
    let mut got = Vec::new();
    drive(
        wiring,
        |_| {},
        |_, result: In<'_, i64>| got.push((*result.value().unwrap(), counts())),
    )
    .unwrap();
    let all = KEYS as usize - 1;
    assert_eq!(
        got,
        [
            (KEYS, (all, 0, all)),
            (KEYS + 1, (0, 0, 6)),
            // Two paths that meet at the top.
            (KEYS + 4, (0, 0, 11)),
            (KEYS + 1, (0, 1, 5)),
            (KEYS + 2, (1, 0, 6)),
            (KEYS + 2, (0, 0, all)),
        ]
    );
    assert_eq!(counts(), (0, all, 0));
}

node! {
    /// `a + b`, and 100 more two microseconds later.
    Later, 30, { wakes: Wakes = Wakes::new() },
    (a: i64, b: i64) -> i64,
    |own, out, cx| {
        let sum = a.value().unwrap() + b.value().unwrap();
        if own.wakes.delivered() {
            out.write(sum + 100);
        } else {
            out.write(sum);
            own.wakes.at(cx.now() + 2);
        }
    }
    fn wakes(&mut self) -> Option<&mut Wakes> {
        Some(&mut self.wakes)
    }
}

/// CAP-4, RED-2: a step wakes by itself, and none of its wakes outlives it.
#[test]
fn a_step_wakes_by_itself() {
    let mut wiring = Wiring::new();
    let items = dict(
        &mut wiring,
        vec![
            (1, vec![Set(1, 1), Set(2, 2)]),
            (4, vec![Remove(2)]),
            (5, vec![Set(2, 5)]),
            (6, vec![Remove(2)]),
        ],
    );
    let result = wiring.reduce_graph(REDUCE, items, None, |wiring, left, right| {
        wiring.node::<Later>((), (left, right))
    });
    wiring.result(result);
    gives::<i64>(wiring, &["1 3", "3 103", "4 1", "5 6", "6 1"]);
}

/// FN-3, RED-2: a function that gives one of its sides as it is.
#[test]
fn a_step_can_give_a_side() {
    let mut wiring = Wiring::new();
    let script = vec![
        (1, vec![Set(1, 1), Set(2, 2)]),
        (2, vec![Set(2, 3)]),
        (3, vec![Remove(1)]),
    ];
    let items = dict(&mut wiring, script);
    let result = wiring.reduce_graph(REDUCE, items, None, |_, _, right| right);
    wiring.result(result);
    gives::<i64>(wiring, &["1 2", "2 3", "3 3"]);
}

node! {
    /// Shows the order of its inputs.
    Append, 31, {},
    (a: i64, b: i64) -> i64,
    |_own, out, _cx| {
        out.write(a.value().unwrap() * 10 + b.value().unwrap());
    }
}

/// RED-2, RED-3, RED-6: in the order of the positions, from the first valid one, and the
/// `zero` only without any.
#[test]
fn a_fixed_tree_folds_from_the_first_valid_position() {
    let mut wiring = Wiring::new();
    let items = [
        maybe(&mut wiring, vec![(3, Some(1)), (5, None)]),
        maybe(&mut wiring, vec![(2, Some(2)), (6, None)]),
        maybe(&mut wiring, vec![(4, Some(4)), (7, None)]),
    ];
    let zero = value(&mut wiring, vec![(1, 0), (4, 9)]);
    let result = wiring.reduce_fixed(REDUCE, &items, zero, |wiring, left, right| {
        wiring.node::<Append>((), (left, right))
    });
    wiring.result(result);
    gives::<i64>(
        wiring,
        &["1 0", "2 2", "3 12", "4 124", "5 24", "6 4", "7 9"],
    );
}

/// RED-5: from the `zero`, which it waits for, past each position without a value.
#[test]
fn a_fixed_ordered_fold_starts_at_its_zero() {
    let mut wiring = Wiring::new();
    let items = [
        value(&mut wiring, vec![(1, 1)]),
        maybe(&mut wiring, vec![(3, Some(2)), (4, None)]),
    ];
    let zero = value(&mut wiring, vec![(2, 9)]);
    let result = wiring.reduce_fixed_ordered(REDUCE, &items, zero, |wiring, left, right| {
        wiring.node::<Append>((), (left, right))
    });
    wiring.result(result);
    gives::<i64>(wiring, &["2 91", "3 912", "4 91"]);
}

thread_local! {
    /// Which phase fails, and after how many more calls in it.
    static TRIP: Cell<Option<(&'static str, usize)>> = const { Cell::new(None) };
}

/// Fails where [`TRIP`] says so, once.
fn trip(phase: &'static str) -> Result<(), Fault> {
    match TRIP.get() {
        Some((wanted, 0)) if wanted == phase => {
            TRIP.set(None);
            Err(Fault::new("test.tripped", desc("Trips", 32).at))
        }
        Some((wanted, left)) if wanted == phase => {
            TRIP.set(Some((wanted, left - 1)));
            Ok(())
        }
        _ => Ok(()),
    }
}

node! {
    /// `a + b`, where each phase can fail. The box has each step run its own `init`.
    Trips, 32, { _own: Box<i64> = { trip("init")?; Box::new(0) } },
    (a: i64, b: i64) -> i64,
    |_own, out, _cx| {
        trip("run")?;
        out.write(a.value().unwrap() + b.value().unwrap());
    }
    const STARTS: bool = true;
    const STOPS: bool = true;
    fn start(&mut self, (): &(), _: &mut Cx<'_>) -> Result<(), Fault> {
        trip("start")
    }
    fn stop(
        &mut self,
        (): &(),
        _: <Self::In as ::hgl_engine::Inputs>::Views<'_>,
        _: In<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        trip("stop")
    }
}

/// ERR-4: the path of a failure names the step, in whichever phase it failed.
#[test]
fn a_failure_names_its_step() {
    for phase in ["init", "start", "run", "stop"] {
        let steps = ["level 0 pair 0", "level 0 pair 1", "level 1 pair 0"];
        for (nth, step) in steps.into_iter().enumerate() {
            let mut wiring = Wiring::new();
            let items = dict(
                &mut wiring,
                vec![(1, (0..4).map(|key| Set(key, 1)).collect())],
            );
            let result = wiring.reduce_graph(REDUCE, items, None, |wiring, left, right| {
                wiring.node::<Trips>((), (left, right))
            });
            wiring.result(result);
            TRIP.set(Some((phase, nth)));
            let failed = drive(wiring, |_| {}, |_, _: In<'_, i64>| {}).unwrap_err();
            let path = &failed.first.path.steps;
            assert_eq!(path.len(), 1, "{phase} {nth}");
            assert_eq!((path[0].node, &*path[0].key), (REDUCE, step), "{phase}");
        }
    }
}
