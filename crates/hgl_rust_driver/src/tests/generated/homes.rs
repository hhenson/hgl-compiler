//! Instances of generic functions that stand in the crate of another module, built and run.

use super::*;

/// GEN-2, GEN-16, FN-14, FN-17: three modules. Core and `base` are given functions and
/// types of the two that import them, and Cargo builds the crates without a circle.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn instances_call_the_functions_of_three_modules() {
    let directory = scratch();
    let files = [
        (
            "base.hgl",
            include_str!("../../../tests/goldens/homes/base.hgl"),
        ),
        (
            "money.hgl",
            include_str!("../../../tests/goldens/homes/money.hgl"),
        ),
        (
            "desk.hgl",
            include_str!("../../../tests/goldens/homes/desk.hgl"),
        ),
    ];
    let made = record(directory.path(), &files);
    for test in [
        "money::ordered",
        "desk::folded",
        "desk::ordered",
        "desk::given",
        "desk::wires",
        "desk::fails",
    ] {
        assert!(made.contains(&format!("test {test}\n")), "{test}\n{made}");
    }
}
