//! Nodes that use the clock, the log and the store, in walks that are left in the middle.

use super::with_waits;
use crate::common::given::{Based, CASES, Clocked, Drops, DropsAlarm, Logs};
use crate::common::members::{MAP, dict};
use crate::common::waiting::{Alarmed, Wait, Waiter, Waiting};
use crate::{Join, Piece, Stored, Wiring};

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

/// Gate: a member whose nodes can drop no wake and have no `stop` is not called as it
/// stops, whatever else its nodes use. Nor is its `map`.
#[test]
fn a_member_that_cannot_drop_a_wake_has_no_stop() {
    fn stops<P: Piece<Consts = C, In = (i64,), Out = i64>, C: Stored>(consts: C) -> usize {
        let mut wiring = Wiring::new();
        let d = dict(&mut wiring, vec![]);
        let mut consts = Some(consts);
        let made = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
            let consts = consts.take().expect("a member is wired once");
            inner.node::<P>(consts, (v,))
        });
        wiring.result(made);
        wiring.plan().stops.len()
    }
    let waiting = || Waiting::new(Wait::Tag, 1, 0);
    assert_eq!(stops::<Waiter, _>(waiting()), 0);
    assert_eq!(stops::<Alarmed, _>(waiting()), 0);
    assert_eq!(stops::<Clocked, _>(()), 0);
    assert_eq!(stops::<Logs, _>(()), 0);
    assert_eq!(stops::<Based, _>(()), 0);
    // These may drop one.
    assert_eq!(stops::<Drops, _>(()), 1);
    assert_eq!(stops::<DropsAlarm, _>(()), 1);
}
