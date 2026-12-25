//! Nodes that wait, in walks that are left in the middle, and what a cycle runs
//! that only their wakes made.

use super::{counted, with_waits};
use crate::common::waits::{CASES, quiet_by_key};
use crate::common::waits_model::random_waits;
use crate::{Dict, Wiring};

#[test]
fn waits_do_not_change_the_cases() {
    let seeds = if cfg!(miri) { 1 } else { 50 };
    for seed in 0..seeds {
        for (name, runs) in CASES {
            println!("{name} with seed {seed}");
            with_waits(seed, runs);
        }
    }
}

/// How many seeds each of four tests has, and how many times each has.
const RUNS: (u64, i64) = if cfg!(miri) { (1, 15) } else { (5, 1500) };

fn random(part: u64) {
    let (seeds, steps) = RUNS;
    let seeds = 100 + part * seeds..100 + (part + 1) * seeds;
    for seed in seeds {
        with_waits(seed, || {
            random_waits(seed, steps);
        });
    }
}

#[test]
fn waits_do_not_change_random_wakes_0() {
    random(0);
}

#[test]
fn waits_do_not_change_random_wakes_1() {
    random(1);
}

#[test]
fn waits_do_not_change_random_wakes_2() {
    random(2);
}

#[test]
fn waits_do_not_change_random_wakes_3() {
    random(3);
}

/// A wake is told to its node alone: no resolver of a reference runs (TIME-10), and
/// of the members only those that are due.
#[test]
fn a_cycle_that_wakes_alone_made_runs_no_resolver() {
    let mut wiring = Wiring::new();
    let made = quiet_by_key(&mut wiring);
    wiring.result(made);
    let cycles = counted::<Dict<i64>>(wiring, |_| {});
    let made = |nth: usize| {
        let (text, counts) = &cycles[nth];
        (&**text, counts.resolved, counts.members, counts.nodes)
    };
    // The host, and the node of each of the two members.
    assert_eq!(made(5), ("{2: 0, 3: 0}", 0, 2, 1 + 2));
    assert_eq!(made(7), ("{2: -9, 3: -9}", 0, 2, 1 + 2));
    // At 10 their key ticks.
    assert_eq!(made(6).1, 2);
}
