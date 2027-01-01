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

/// DBG-8, FMT-8: `debug_print` writes at each tick of its trigger and at no other, with the
/// argument as it stands. The test `signals_on_the_sdk` holds hgraph to the same bytes.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_trigger_writes_its_lines() {
    let source = include_str!("../../../tests/goldens/signals/signals.hgl");
    let output = streams(source, "demo.signals::texts_of_a_trigger");
    assert_eq!(output.stdout, b"at *2\nat 2\n", "{output:?}");
}

/// IDX-8, FN-3, FN-6: two equal reads of a property are one connection, so two equal calls
/// of a sink on them are one sink, with one state, and it writes once in a cycle. The owner
/// ruled this the right result (#5311). hgraph writes twice, which is a fault of that target
/// (hgl-compiler#5530), so `signals_on_the_sdk` holds it to the record and not to these
/// lines. `OPEN.md` of hgl-rust lists the difference in its part D.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn equal_reads_of_a_property_feed_one_sink() {
    let source = include_str!("../../../tests/goldens/signals/signals.hgl");
    let output = streams(source, "demo.signals::equal_reads_feed_one_sink");
    assert_eq!(output.stdout, b"1 2\n2 2\n", "{output:?}");
}

/// What the test `name` of `source` writes to its process's streams.
fn streams(source: &str, name: &str) -> std::process::Output {
    let directory = scratch();
    let workspace = directory.path().join("w");
    shared_runtime::write_to(&workspace);
    let made = Checked::from_source(directory.path(), source);
    streams_of(&made, &workspace, name)
}
