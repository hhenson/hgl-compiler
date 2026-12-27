//! Nodes that wait, in walks that are left in the middle, and what a cycle runs
//! that only their wakes made.

use super::{counted, named_cases, random_cases};
use crate::common::waits::{CASES, quiet_by_key};
use crate::common::waits_model::random_waits;
use crate::{Dict, Wiring};

#[test]
fn waits_do_not_change_the_cases() {
    named_cases(&CASES);
}

#[test]
fn waits_do_not_change_random_wakes_0() {
    random_cases(0, random_waits);
}

#[test]
fn waits_do_not_change_random_wakes_1() {
    random_cases(1, random_waits);
}

#[test]
fn waits_do_not_change_random_wakes_2() {
    random_cases(2, random_waits);
}

#[test]
fn waits_do_not_change_random_wakes_3() {
    random_cases(3, random_waits);
}

/// A wake is told to its node alone: no resolver of a reference runs (TIME-10), and
/// of the members only those that are due.
#[test]
fn a_cycle_that_wakes_alone_made_runs_no_resolver() {
    let mut wiring = Wiring::new();
    let made = quiet_by_key(&mut wiring);
    wiring.result(made);
    let cycles = counted::<Dict<i64, i64>>(wiring, |_| {});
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
