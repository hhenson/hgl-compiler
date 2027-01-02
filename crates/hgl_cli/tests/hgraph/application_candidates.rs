//! UNIT-14, FN-18 on the C++ SDK: two applications of one program each pass a
//! setting to the module's entry, and none changes a value of the module
//! (hgl-compiler#5575).

use super::{hgl_in, scratch, sdk_named, text, write};

/// A module whose constant calls an operator, whose own test declares a
/// candidate of it, and whose entry has a setting.
const MODULE: &str = "module lib

operator o<T>(x: T) -> i64

impl const fn o(x: i64?) -> i64 => 3

const base: i64 = o(1)
const parts: tuple<i64, i64> = (o(1), 0)
const fn sized(xs: list<i64, base>, ys: list<i64, parts[0]>) -> i64 => len(xs) + len(ys)

export fn scaled{const by: i64 = 1}(const x: i64) -> i64 {
    yield 1s: x * by + base
}

test alone {
    assert base == 3
}

test own {
    impl const fn o(x: i64) -> i64 => 1
    assert o(1) == 1
    assert base == 3
    assert parts[0] == 3
    assert sized([1, 2, 3], [1, 2, 3]) == 6
}
";

/// UNIT-14: each application's run has its own setting, and one that gives none
/// has the default.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn each_application_passes_its_own_setting_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("application-settings");
    let lib = write(&root, "lib.hgl", MODULE);
    let application = |name: &str, call: &str| {
        write(
            &root,
            &format!("{name}.hgl"),
            &format!("application {name}\n\nuse lib::{{scaled}}\n\neval {call}\n"),
        )
    };
    let p = application("p", "scaled(2)");
    let q = application("q", "scaled{by: 7}(2)");
    for (name, value) in [("p", 5), ("q", 17)] {
        let run = hgl_in(
            &[
                "run",
                &lib,
                &p,
                &q,
                "--application",
                name,
                "--target",
                "hgraph",
            ],
            &[],
            &[],
        );
        let stdout = text(&run.stdout);
        assert!(run.status.success(), "{stdout}{}", text(&run.stderr));
        assert!(stdout.contains(&format!("  {value}\n")), "{stdout}");
    }
}

/// UNIT-13, TST-1: a constant of a module has one value, in the test that
/// declares a candidate of the operator it calls too.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_tests_candidate_changes_no_constant_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("application-module-tests");
    let lib = write(&root, "lib.hgl", MODULE);
    let output = hgl_in(&["test", &lib, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    let counts = "executable cases: 2 passed, 0 failed, 0 not run";
    assert!(stdout.contains(counts), "{stdout}");
}
