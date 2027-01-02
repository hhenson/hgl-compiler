//! The hooks of an ordinary node and its `expect` lines, by the record that both targets
//! give.

use super::*;

/// TIME-5, TIME-7, FN-3, FN-20, ERR-17.3: hooks in a member and in a branch, which start
/// again in a new state, a hook that fails, one of a node that nothing reads, and checks
/// of a setting, of inputs and of a source. The test `hooks_on_the_sdk` of `hgl_cli` holds
/// hgraph to the same file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn hooks_have_one_record_on_both_targets() {
    ends_uncaught(
        "hooks.hgl",
        "test uncaught { eval bounded_by(x: [7], limit: [5], n: 1) }",
        (
            9,
            "hooks.hgl:73: hooks.high, in run of `bounded`: expect x < limit, at hooks.hgl:69",
        ),
        "hooks/hooks.txt",
    );
}

/// FN-20, ERR-17.3: the part of the order validation example that caps a count of lots. Its
/// README says that a release build runs it too, with the same record: two of its checks
/// unwind.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn the_order_validation_example_checks_its_desk_cap() {
    let source = include_str!("../../../../../examples/order-validation/desk_cap.hgl");
    let directory = scratch();
    let plain = record(directory.path(), &[("desk_cap.hgl", source)]);

    let keep = directory.path().join("w");
    let mut arguments = arguments(&directory.path().join("hgl"), &keep);
    arguments.optimisation = Optimisation::Full;
    // The results of the run before this one stay beside the workspace.
    let full = directory.path().join("full");
    fs::create_dir(&full).unwrap();
    arguments.results_json = Some(full.join(RESULTS));
    let path = full.join("record.txt");
    let file = RecordFile::create(&path, TARGET).unwrap();
    let status = test(&arguments, &Selection::default(), None, Some(file)).unwrap();
    let optimised = passed(&full, (status, fs::read_to_string(&path).unwrap()));
    assert_eq!(optimised, plain);
}
