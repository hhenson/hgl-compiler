//! Nodes that use the clock, the log and the store, in walks that are left in the middle.

use super::with_waits;
use crate::common::given::CASES;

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
