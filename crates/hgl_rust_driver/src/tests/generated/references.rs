//! Nodes with a `ref` input or a `ref` result, by the record that both targets give.

use super::*;

/// FN-16, TIME-10, END-4, END-10, CTRL-2, CTRL-13, MAP-2, MAP-10: two inputs to choose from,
/// a repeat, a result that is cleared, an entry that leaves and comes back, a reference that is
/// given to a `ref` parameter, in a branch and in a member, what a branch gives of one, a part
/// of an input, and a timer. The test `references_on_the_sdk` of `hgl_cli` holds hgraph to the
/// same file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn references_have_one_record_on_both_targets() {
    one_record_on_both_targets(
        include_str!("../../../tests/goldens/references/references.hgl"),
        include_str!("../../../tests/goldens/references/references.txt"),
    );
}
