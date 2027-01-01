//! #5722: results that a checked document's run once took for the refusal that
//! the cheat sheet expects. These tests name no item that the repair added, so
//! that they compile on the code before it too. `providers.rs` has the case of
//! a provider that does not compile.

use std::process::Command;

use super::checked::{Checked, cheat_sheet, run_sources};
use super::{scratch, text, write};

/// Tells the second process of a test what it is.
const SECOND: &str = "HGL_TEST_WITHOUT_AN_SDK";

/// Point 2: a module of an example can have `not_yet` in its name, and its tests
/// are to pass all the same. The target refuses this one before any build, so
/// that it needs no SDK.
#[test]
fn a_refused_test_of_an_example_is_a_problem() {
    let root = scratch("document-results/example");
    write(
        &root,
        "venue.hgl",
        concat!(
            "module examples.not_yet_paid\n",
            "fn pass(value: set<dict<i64, bool>>) -> set<dict<i64, bool>> {\n",
            "    when { return value }\n",
            "}\n",
            "test sets {\n",
            "    assert eval pass(value: [{{1: true},}]) == [{{1: true},}]\n",
            "}\n",
        ),
    );
    let copy = scratch("document-results/example-run");
    let problems = run_sources(&Checked::example(&root), &copy).concat();
    assert!(problems.contains("does not write"), "{problems}");
    assert!(
        problems.contains("`examples.not_yet_paid::sets`: it is to pass"),
        "{problems}"
    );
}

/// Point 3: a test that is not run because nothing could be built for it is not
/// refused. The variable names a folder that holds no SDK, in a process of its
/// own, as every test here shares the environment.
#[test]
fn a_test_that_could_not_be_built_is_not_refused() {
    if std::env::var_os(SECOND).is_none() {
        let empty = scratch("document-results/no-sdk");
        let program = std::env::current_exe().expect("the test program's path");
        let output = Command::new(program)
            .args([
                "--exact",
                "document_results::a_test_that_could_not_be_built_is_not_refused",
            ])
            .env(SECOND, "1")
            .env("HGL_HGRAPH_SDK", &empty)
            .output()
            .expect("the test program runs");
        let printed = text(&output.stdout) + &text(&output.stderr);
        assert!(output.status.success(), "{printed}");
        assert!(printed.contains("1 passed"), "{printed}");
        return;
    }
    let root = scratch("document-results/sheet");
    write(
        &root,
        "not_yet_built.hgl",
        "module sheet.not_yet_built\ntest holds { assert true }\n",
    );
    let sheet = Checked::new(cheat_sheet().document, &root);
    let problems = run_sources(&sheet, &scratch("document-results/sheet-run")).concat();
    assert!(problems.contains("HGL_HGRAPH_SDK names"), "{problems}");
    assert!(
        problems.contains("`sheet.not_yet_built::holds`: "),
        "{problems}"
    );
}
