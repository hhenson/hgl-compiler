//! Text that a generated program makes with `format`, by the record that both
//! targets give.

use super::*;

/// FMT-2, FMT-4 to FMT-6, FN-6, EXPR-2: in a value function that a graph
/// lifts, lifted itself, in a written node and beside a `null`. The test
/// `formatted_text_on_the_sdk` of `hgl_cli` holds hgraph to the same file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn formatted_text_has_one_record_on_both_targets() {
    one_record_on_both_targets(
        include_str!("../../../tests/goldens/format.hgl"),
        include_str!("../../../tests/goldens/format.txt"),
    );
}
