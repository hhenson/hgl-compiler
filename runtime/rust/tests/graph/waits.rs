//! Nodes with a `scheduler` or an `alarm` (CAP-4, CAP-5, TIME-8, TIME-11).

use crate::common::waits::CASES;

#[test]
fn the_cases_give_their_rows_in_their_cycles() {
    for (name, runs) in CASES {
        println!("{name}");
        runs();
    }
}
