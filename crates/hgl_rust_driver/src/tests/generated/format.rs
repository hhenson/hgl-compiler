//! Text that a generated program makes with `format`, by the record that both
//! targets give.

use super::*;

/// FMT-2, FMT-4 to FMT-6, FN-6, EXPR-2: in a value function that a graph
/// lifts, lifted itself, in a written node and beside a `null`. The test
/// `formatted_text_on_the_sdk` of `hgl_cli` holds hgraph to the same file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn formatted_text_has_one_record_on_both_targets() {
    let source = include_str!("../../../tests/goldens/format.hgl");
    let directory = scratch();
    let made = record(directory.path(), &[("format.hgl", source)]);
    let expected = include_str!("../../../tests/goldens/format.txt").replacen(
        "target hgraph\n",
        "target hgl-rust\n",
        1,
    );
    assert_eq!(made, expected);
    // Nor does Cargo or the compiler warn of anything.
    assert_eq!(built_by_hand(&directory.path().join("w")), "");
}
