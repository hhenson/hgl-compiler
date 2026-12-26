//! Nodes that switch their inputs, in walks that are left in the middle, and how many
//! bodies a tick runs.

use super::{counted, with_waits};
use crate::common::activity::{CASES, Once};
use crate::common::activity_model::random_activity;
use crate::common::members::Act::Set;
use crate::common::members::{MAP, dict, value};
use crate::{Dict, Join, Wiring};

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
            random_activity(seed, steps);
        });
    }
}

#[test]
fn waits_do_not_change_random_activity_0() {
    random(0);
}

#[test]
fn waits_do_not_change_random_activity_1() {
    random(1);
}

#[test]
fn waits_do_not_change_random_activity_2() {
    random(2);
}

#[test]
fn waits_do_not_change_random_activity_3() {
    random(3);
}

/// The reader filters: a tick from around makes the node of every member due, also where
/// all have passivated it, and no body runs. A list that a reader leaves would spare the
/// host that.
#[test]
fn members_that_are_passive_are_due_and_do_not_run() {
    let members = if cfg!(miri) { 5 } else { 1000 };
    let mut wiring = Wiring::new();
    let who = (0..members).map(|member| Set(member, member)).collect();
    let who = dict(&mut wiring, vec![(0, who)]);
    let x = value(&mut wiring, vec![(0, 1), (1, 2), (2, 3)]);
    let made = wiring.map(MAP, Join::Inner, (who,), |inner, _| {
        let x = inner.outer(x);
        inner.node::<Once>((), (x,))
    });
    wiring.result(made);
    let cycles = counted::<Dict<i64>>(wiring, |_| {});
    let made = cycles
        .iter()
        .map(|(_, counts)| (counts.members, counts.filtered));
    let members = members as usize;
    assert_eq!(
        made.collect::<Vec<_>>(),
        [(members, 0), (members, members), (members, members)]
    );
    assert_eq!((&*cycles[1].0, &*cycles[2].0), ("", ""));
}
