//! A connection as a `signal` and what a graph asks of one value, by the record that both
//! targets give.

use super::*;

/// TYPE-12, TYPE-14, CTRL-2, CTRL-13, END-2, END-4, ERR-12, IDX-8, OPS-2, FMT-6, FMT-8: a
/// signal of a text, a struct, a tuple, a selection, in a branch, left out and in a pack,
/// one whose connection lost its value, a `trigger`, null questions, a payload that a test
/// proved, and properties. The test `signals_on_the_sdk` of `hgl_cli` holds hgraph to the
/// same file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn signals_have_one_record_on_both_targets() {
    one_record_on_both_targets(
        include_str!("../../../tests/goldens/signals/signals.hgl"),
        include_str!("../../../tests/goldens/signals/signals.txt"),
    );
}
