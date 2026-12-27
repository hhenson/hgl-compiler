//! Nodes that switch their inputs, in walks that are left in the middle, and how many
//! bodies a tick runs.

use super::{counted, named_cases, random_cases};
use crate::common::activity::{CASES, Once};
use crate::common::activity_model::random_activity;
use crate::common::members::Act::Set;
use crate::common::members::{MAP, dict, value};
use crate::{Dict, Join, Wiring};

#[test]
fn waits_do_not_change_the_cases() {
    named_cases(&CASES);
}

#[test]
fn waits_do_not_change_random_activity_0() {
    random_cases(0, random_activity);
}

#[test]
fn waits_do_not_change_random_activity_1() {
    random_cases(1, random_activity);
}

#[test]
fn waits_do_not_change_random_activity_2() {
    random_cases(2, random_activity);
}

#[test]
fn waits_do_not_change_random_activity_3() {
    random_cases(3, random_activity);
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
    let cycles = counted::<Dict<i64, i64>>(wiring, |_| {});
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
