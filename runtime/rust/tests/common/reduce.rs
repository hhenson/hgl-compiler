//! The two reductions of `keyed.hgl` by hand (RED-1 to RED-7), and random ones whose
//! steps are graphs (RED-9). The engine's own tests run those too, with walks that are
//! left in the middle.

use std::cell::Cell;

use hgl_engine::{
    Cx, Fault, In, NodeDesc, Out, Piece, ReduceStep, Reduction, Time, Wiring, stored,
};

use super::members::{
    Act::{Clear, Remove, Set},
    Random, desc, dict, drive, value,
};
use super::{Ticking, checked, every};

/// The `i64` addition of both `add_` (RED-7) and `plus` over these small inputs.
#[derive(Default)]
pub struct Plus;

impl ReduceStep for Plus {
    type Member = i64;
    type Acc = i64;

    fn combine(&mut self, a: i64, b: &i64) -> Result<Reduction<i64>, Fault> {
        Ok(Reduction::Value(a + b))
    }
}

/// `reduced_8` (RED-3) or `folded` (RED-5). The two lists are represented
/// by their positions. The tick schedules and checksum match `keyed.hgl`.
pub fn baseline(wiring: &mut Wiring, ordered: bool) {
    let (size, stride) = if ordered { (5, 7919) } else { (8, 1) };
    let n = 12;
    let mut script = vec![(1, (0..size).map(|i| Set(i, i)).collect())];
    for at in 2..=n {
        script.push((at, vec![Set((at * stride) % size, at)]));
    }
    let entries = dict(wiring, script);
    let tick = wiring.node::<Ticking>(every(1, n), ());
    let result = if ordered {
        let zero = value(wiring, vec![(1, 0)]);
        wiring.reduce_ordered::<Plus>(entries, zero)
    } else {
        wiring.reduce::<Plus, _>(entries, None)
    };
    checked(wiring, result, tick, n);
}

/// The `reduce` of these programs, for reports.
pub const REDUCE: &NodeDesc = &desc("reduce", 20);

thread_local! {
    static STARTS: Cell<usize> = const { Cell::new(0) };
    static STOPS: Cell<usize> = const { Cell::new(0) };
    static RUNS: Cell<usize> = const { Cell::new(0) };
}

/// How many steps started, stopped and ran since the last call.
pub fn counts() -> (usize, usize, usize) {
    (STARTS.take(), STOPS.take(), RUNS.take())
}

node! {
    /// `a + b + more`, which is associative and commutative in `a` and `b`. It counts
    /// its own evaluations, which a fresh step starts anew.
    Joined, 21, { runs: i64 = 0 },
    (a: i64, b: i64, more: i64) -> i64,
    |own, out, _cx| {
        own.runs += 1;
        RUNS.set(RUNS.get() + 1);
        if let (Some(a), Some(b), Some(more)) = (a.value(), b.value(), more.value()) {
            out.write(a + b + more);
        }
    }
    const STARTS: bool = true;
    const STOPS: bool = true;
    fn start(&mut self, (): &(), _: &mut Cx<'_>) -> Result<(), Fault> {
        assert_eq!(self.runs, 0);
        STARTS.set(STARTS.get() + 1);
        Ok(())
    }
    fn stop(
        &mut self,
        (): &(),
        _: <Self::In as ::hgl_engine::Inputs>::Views<'_>,
        _: In<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        STOPS.set(STOPS.get() + 1);
        Ok(())
    }
}

/// RED-2, RED-3, RED-9: members that come, go and lose their value, several in one
/// cycle, and a connection around that every step reads. The model adds them anew in
/// each cycle. At the end as many steps have stopped as started.
pub fn random_graphs(seed: u64, cycles: Time) {
    const KEYS: u64 = 21;
    let mut random = Random::new(seed);
    let mut script = Vec::new();
    let (mut held, mut more) = (vec![None; KEYS as usize], 0);
    let mut mores = vec![(1, 0)];
    let mut expected = Vec::new();
    for time in 1..=cycles {
        let mut acts = Vec::new();
        for _ in 0..random.below(4) {
            let key = random.below(KEYS);
            let value = random.below(9);
            match random.below(40) {
                0 => {
                    held.fill(None);
                    acts.push(Clear);
                }
                1..=12 => {
                    held[key as usize] = None;
                    acts.push(Remove(key));
                }
                _ => {
                    held[key as usize] = Some(value);
                    acts.push(Set(key, value));
                }
            }
        }
        script.push((time, acts));
        if random.below(5) == 0 && time > 1 {
            more = random.below(100);
            mores.push((time, more));
        }
        let values: Vec<i64> = held.iter().flatten().copied().collect();
        let steps = values.len() as i64 - 1;
        expected.push(if steps < 0 {
            -1
        } else {
            values.iter().sum::<i64>() + steps * more
        });
    }
    counts();
    let mut wiring = Wiring::new();
    let items = dict(&mut wiring, script);
    let zero = value(&mut wiring, vec![(1, -1)]);
    let more = value(&mut wiring, mores);
    let result = wiring.reduce_graph(REDUCE, items, Some(zero), |wiring, left, right| {
        let more = wiring.outer(more);
        wiring.node::<Joined>((), (left, right, more))
    });
    wiring.result(result);
    let mut seen = 0;
    drive(
        wiring,
        |_| {},
        |time, result: In<'_, i64>| {
            let wanted = expected[time as usize - 1];
            assert_eq!(result.value(), Some(&wanted), "seed {seed}, cycle {time}");
            seen += 1;
        },
    )
    .unwrap();
    assert_eq!(seen, expected.len());
    let (starts, stops, _) = counts();
    assert_eq!(starts, stops, "seed {seed}");
}
