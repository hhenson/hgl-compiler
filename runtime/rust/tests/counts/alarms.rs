//! TIME-11, MAP-10. Count the first simultaneous tick after staggered
//! publications, without a branch change (#3596). Separate first growth
//! of deltas and hint queues (DESIGN §8) from the allocation-free ticks
//! that follow (DESIGN §2, #3037).

use std::cell::Cell;

use super::{Counts, NOTHING, counts};
use crate::common::branches::Total;
use crate::common::keyed::Counted;
use crate::common::members::{Act::Set, MAP, dict, drive};
use crate::common::timed::Sum;
use crate::common::waits::PastAlarm;
use hgl_engine::{Dict, Join, Time, Wire, Wiring};

// Each alarm has fired by the time the next input arrives.
const STAGGERED: [Time; 5] = [1, 6, 11, 16, 21];
const HELD: &[(Time, i64)] = &[(26, -5), (27, -5), (31, -5)];
const REPUBLISHED: &[(Time, i64)] = &[(26, -5), (27, 5), (31, -5), (36, 5), (40, -5)];

fn inputs(w: &mut Wiring, bursts: &[Time]) -> Wire<Dict<i64, i64>> {
    let mut script: Vec<_> = STAGGERED
        .into_iter()
        .zip(1..)
        .map(|(at, key)| (at, vec![Set(key, 1)]))
        .collect();
    for &at in bursts {
        script.push((at, (1..=5).map(|key| Set(key, 1)).collect()));
    }
    dict(w, script)
}

fn mapped(bursts: &[Time]) -> Wiring {
    let mut w = Wiring::new();
    let d = inputs(&mut w, bursts);
    let alarms = w.map(MAP, Join::Inner, (d,), |m, (x,)| {
        m.node::<PastAlarm>((), (x,))
    });
    let total = w.node::<Total>((), (alarms,));
    observed(w, total)
}

fn flat(bursts: &[Time]) -> Wiring {
    let mut w = Wiring::new();
    let alarms = STAGGERED.map(|at| {
        let mut script = vec![(at, 1)];
        script.extend(bursts.iter().map(|&t| (t, 1)));
        let x = w.replay(script);
        w.node::<PastAlarm>((), (x,))
    });
    let total = alarms
        .into_iter()
        .reduce(|x, y| w.node::<Sum>((), (x, y)))
        .unwrap();
    observed(w, total)
}

/// Make the held sums observable at the same times as the first burst.
fn observed(mut w: Wiring, total: Wire<i64>) -> Wiring {
    let zero = w.replay(vec![(0, 0), (26, 0), (27, 0), (31, 0)]);
    let result = w.node::<Sum>((), (total, zero));
    w.result(result);
    w
}

/// Only the first burst may grow storage. Bound that growth so a smaller
/// queue or delta still passes. Report the actual retained bytes.
#[track_caller]
fn check(w: Wiring, expected: &[(Time, i64)], limit: Counts) {
    let before = Cell::new(NOTHING);
    let mut observed = Vec::with_capacity(expected.len());
    let mut first = NOTHING;
    drive::<i64>(
        w,
        |_| before.set(counts()),
        |time, result| {
            let made = counts() - before.get();
            if time < 26 {
                return;
            }
            assert!(result.modified(), "no publication at {time}");
            observed.push((time, *result.value().unwrap()));
            if time == 27 {
                first = made;
            } else {
                assert_eq!(made, NOTHING, "at {time}");
            }
        },
    )
    .unwrap();
    assert_eq!(observed, expected);
    println!("{observed:?}, 27 us {first:?}");
    if limit == NOTHING {
        assert_eq!(first, NOTHING);
    } else {
        assert!(
            first.allocations <= limit.allocations && first.bytes <= limit.bytes,
            "{first:?} exceeds {limit:?}"
        );
    }
}

#[test]
fn held_inputs_need_no_growth() {
    check(mapped(&[]), HELD, NOTHING);
    check(flat(&[]), HELD, NOTHING);
}

/// MAP-10. Five updates grow each touched-slot list from four to eight
/// u32 slots. Count the input alone, then add the result without timers.
#[test]
fn input_and_result_deltas_grow_once() {
    let mut w = Wiring::new();
    let d = inputs(&mut w, &[27, 36]);
    let total = w.node::<Total>((), (d,));
    check(
        observed(w, total),
        &[(26, 5), (27, 5), (31, 5), (36, 5)],
        Counts {
            allocations: 1,
            bytes: 16,
        },
    );

    let mut w = Wiring::new();
    let d = inputs(&mut w, &[27, 36]);
    let counters = w.map(MAP, Join::Inner, (d,), |m, (x,)| {
        m.node::<Counted>((), (x,))
    });
    let total = w.node::<Total>((), (counters,));
    check(
        observed(w, total),
        &[(26, 5), (27, 10), (31, 10), (36, 15)],
        Counts {
            allocations: 2,
            bytes: 32,
        },
    );
}

/// TIME-11. Besides the two deltas, five hints for 31 grow the member
/// queue by four 32-byte entries and grow the owner index. The root sees
/// one map hint with or without the next input burst.
#[test]
fn member_hints_grow_once() {
    let limit = Counts {
        allocations: 4,
        bytes: 228,
    };
    check(mapped(&[27]), &REPUBLISHED[..3], limit);
    check(mapped(&[27, 36]), REPUBLISHED, limit);
}

/// TIME-11. Five alarms fit the root queue. Five more replay hints for
/// 36 alongside them grow it from eight to sixteen entries.
#[test]
fn root_hints_grow_only_with_the_next_replay() {
    check(flat(&[27]), &REPUBLISHED[..3], NOTHING);
    check(
        flat(&[27, 36]),
        REPUBLISHED,
        Counts {
            allocations: 1,
            bytes: 256,
        },
    );
}
