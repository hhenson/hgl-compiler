//! The parts of a captured composite on the engine (#5375). The build of a single change runs
//! the changed tests of `crates/` and not those of `runtime/rust` (#5418), so the checks of
//! `graph/capture.rs` there run here too.

use crate::common::captures;

/// ERR-7, ERR-8.5, TYPE-5.
#[test]
fn every_part_of_a_captured_value_ticks() {
    captures::every_part_ticks();
}

/// ERR-7, TIME-3.
#[test]
fn a_part_of_a_captured_value_ticks_alone() {
    captures::a_part_ticks_alone();
}

/// ERR-7, ERR-8.
#[test]
fn a_part_of_a_captured_value_ticks_beside_a_failure() {
    captures::a_part_ticks_beside_a_failure();
}

/// ERR-7.
#[test]
fn a_captured_composite_feeds_another() {
    captures::one_feeds_another();
}
