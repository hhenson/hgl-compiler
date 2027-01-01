//! Graph control regressions on hgraph (CTRL-2, CTRL-5, CTRL-10, RUN-4).

use std::path::PathBuf;

use super::{hgl_in, scratch, sdk_named, text, write};

/// Runs a two-case fixture and gives the scratch directory for any follow-up.
pub(super) fn run_two_sdk_cases(
    scratch_name: &str,
    filename: &str,
    source: &str,
) -> Option<PathBuf> {
    if !sdk_named() {
        return None;
    }
    let root = scratch(scratch_name);
    let file = write(&root, filename, source);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 2 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
    Some(root)
}

/// CTRL-5, CTRL-10: both wiring-time guards must hold to skip the block tail.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn wiring_time_block_returns_run_on_the_sdk() {
    let _ = run_two_sdk_cases(
        "wiring-time-block-returns",
        "m.hgl",
        hgl_test_paths::fixture!("crates/hgl_lower/src/tests/selection/wiring_time_block.hgl"),
    );
}

/// FN-3, RUN-4, UNIT-7 (#2125, #2429): a temporal arm whose construction
/// leaves out a field with a fallible default (a zone not in the catalogue, a
/// `set<any>` holding an `f64`, an enum from no member's number) fails the
/// run's construction, selected or not. It raises `enum.no_member` and
/// `key.unstable`, and the zone fails with the run provider's message (LEX-12).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn omitted_fallible_field_defaults_run_in_wiring() {
    let Some(root) = run_two_sdk_cases(
        "omitted-fallible-field-default",
        "audit.omitted_fallible_field_default.hgl",
        hgl_test_paths::fixture!(
            "crates/hgl_hgraph/tests/fixtures/audit.omitted_fallible_field_default.hgl"
        ),
    ) else {
        return;
    };

    let zoned = write(
        &root,
        "audit.unselected_zone_default.hgl",
        concat!(
            "module audit.unselected_zone_default\n",
            "struct BadZone { zone: timezone = @[Nowhere/Atlantis] }\n",
            "fn zoned(value: i64, const at: BadZone) -> i64 { when { return value } }\n",
            "fn bad_zone(open: bool, n: i64) -> i64 {\n",
            "    if open { return zoned(n, BadZone()) }\n",
            "    return 0\n",
            "}\n",
            "test unselected_bad_zone {\n",
            "    assert eval bad_zone(open: [false], n: [1]) == [0]\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &zoned, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{stdout}{}",
        text(&output.stderr)
    );
    let row = format!(
        "FAILED   executable  audit.unselected_zone_default::unselected_bad_zone\n    {zoned}:"
    );
    let at = stdout
        .find(&row)
        .unwrap_or_else(|| panic!("{row}\n{stdout}"));
    let reason = stdout[at + row.len()..].lines().next().unwrap_or_default();
    assert!(
        reason.contains("the zone `Nowhere/Atlantis` is not in the run provider's zone catalogue"),
        "{stdout}"
    );
    assert!(
        stdout.ends_with("executable cases: 0 passed, 1 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// FN-3, RUN-4 (#2070, #2126, #2429): the ordinary failures of an arm that have
/// no catalogued code fail the run's construction though the arm is never
/// selected: a literal naming a zone that the provider has not (LEX-12), and `==`
/// and `!=` of boxed values with no equality (TYPE-8). Boxed values that have one
/// give each start of the arm the same. The failures with a code are the fixture
/// `audit.unselected_ordinary_failures`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn uncoded_failures_of_an_unselected_arm_run_in_wiring() {
    if !sdk_named() {
        return;
    }
    let root = scratch("unselected-uncoded-failures");
    let file = write(
        &root,
        "audit.uncoded.hgl",
        r#"module audit.uncoded
fn scaled(value: i64, const by: i64) -> i64 { when { return value * by } }
fn zoned(value: i64, const zone: timezone) -> i64 { when { return value } }
# The set of an error's contexts has no equality, as a context has no hash.
const fn none_of<T>(like: T?) -> any {
    let empty: set<T> = {,}
    return empty
}
const fn box() -> any => none_of(error(message: "m").context)
fn bad_zone(open: bool, n: i64) -> i64 {
    if open { return zoned(n, @[Nowhere/Atlantis]) }
    return n
}
fn equal(open: bool, n: i64, const x: any, const y: any) -> i64 {
    if open { return scaled(n, if x == y { 2 } else { 3 }) }
    return n
}
fn unequal(open: bool, n: i64, const x: any, const y: any) -> i64 {
    if open { return scaled(n, if x != y { 2 } else { 3 }) }
    return n
}
test comparable {
    assert eval equal([false, true], [5], 1, 1) == [5, 10]
    assert eval unequal([false, true], [5], 1, 1) == [5, 15]
}
test unselected_zone { assert eval bad_zone([false], [5]) == [5] }
test unselected_equal { assert eval equal([false], [5], box(), box()) == [5] }
test unselected_unequal { assert eval unequal([false], [5], box(), box()) == [5] }
"#,
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{stdout}{}",
        text(&output.stderr)
    );
    for (test, reason) in [
        (
            "unselected_zone",
            "the zone `Nowhere/Atlantis` is not in the run provider's zone catalogue",
        ),
        (
            "unselected_equal",
            "the value held by `any` has no equality",
        ),
        (
            "unselected_unequal",
            "the value held by `any` has no equality",
        ),
    ] {
        let row = format!("FAILED   executable  audit.uncoded::{test}");
        let said = stdout
            .lines()
            .skip_while(|line| *line != row)
            .nth(1)
            .unwrap_or_else(|| panic!("{row}\n{stdout}"));
        assert!(said.contains(reason), "{stdout}");
        assert!(said.contains("(in graph, construction, at "), "{stdout}");
    }
    assert!(
        stdout.ends_with("executable cases: 1 passed, 3 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// FN-3, CTRL-5, DBG-2 (#4096): wiring writes each line once and in the order
/// written, those of both branches before what follows them, which both hold.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn wiring_writes_each_line_once_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let (written, succeeded, said) = lines_written(
        "written-once",
        r#"fn opened(b: bool, c: bool, n: i64) -> i64 {
    if b {
        debug_print("first")
        if c { return 100 }
    } else { debug_print("second") }
    debug_print("after")
    return n
}
fn off() -> bool { yield 1us: false }
fn one() -> i64 { yield 1us: 1 }
fn entry() -> i64 => opened(off(), off(), one())
"#,
        &["first", "second", "after"],
    );
    assert!(succeeded, "{said}");
    assert_eq!(written, ["first", "second", "after"], "{said}");
}

/// The lines of `names` that a run of `source`, a graph's functions and its
/// `entry`, writes, and whether it succeeds.
fn lines_written(name: &str, source: &str, names: &[&str]) -> (Vec<String>, bool, String) {
    let root = scratch(name);
    write(
        &root,
        "audit.written_once.hgl",
        &format!("application audit.written_once\n{source}eval entry()\n"),
    );
    let output = hgl_in(
        &["run", &super::argument(&root), "--target", "hgraph"],
        &[],
        &[],
    );
    let said = text(&output.stdout) + &text(&output.stderr);
    let written = said
        .lines()
        .filter(|line| names.contains(line))
        .map(str::to_owned)
        .collect();
    (written, output.status.success(), said)
}

/// UNIT-7, UNIT-8, TYPE-5, FN-3 (#2429): the default of a parameter or a field
/// that is left out is a value of the statement, whose lines are written once.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn wiring_evaluates_an_omitted_default_once_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let (written, succeeded, said) = lines_written(
        "omitted-default",
        r#"const fn told(line: str, k: i64) -> i64 {
    debug_print("{}", line)
    return k
}
struct Scale { k: i64 = told("field", 3) }
fn times(n: i64, const k: i64 = told("parameter", 2)) -> i64 { when { return n * k } }
fn scaled(n: i64, const by: Scale) -> i64 { when { return n * by.k } }
fn opened(b: bool, c: bool, n: i64) -> i64 {
    if b { if c { return 100 } }
    return times(n) + scaled(n, Scale())
}
fn off() -> bool { yield 1us: false }
fn one() -> i64 { yield 1us: 1 }
fn entry() -> i64 => opened(off(), off(), one())
"#,
        &["parameter", "field"],
    );
    assert!(succeeded, "{said}");
    assert_eq!(written, ["parameter", "field"], "{said}");
}

/// FN-3, RUN-4, EXPR-2 (#2429): what is written after a statement that fails in
/// wiring does not show, what is written before it does, and the first failure
/// written is the one reported, whichever branch has it. Each program's failure is
/// of another kind: a value's, `==` of boxed values (TYPE-8), one graph too many
/// inside another, and one of an argument before another's.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_failure_in_wiring_comes_in_the_order_written_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let around = |second: &str, after: &str| {
        format!(
            r#"const d: i64 = 0
const fn none_of<T>(like: T?) -> any {{
    let empty: set<T> = {{,}}
    return empty
}}
const fn box() -> any => none_of(error(message: "m").context)
fn under_if(x: i64) -> i64 {{
    if true {{ under_if(x) }} else {{ x }}
}}
fn times(n: i64, const k: i64) -> i64 {{ when {{ return n * k }} }}
fn opened(b: bool, n: i64, const x: any, const y: any, const opt: i64?) -> i64 {{
    if b {{ debug_print("first") }} else {{
        {second}
    }}
    {after}
}}
fn off() -> bool {{ yield 1us: false }}
fn one() -> i64 {{ yield 1us: 1 }}
fn entry() -> i64 => opened(off(), one(), box(), box(), null)
"#
        )
    };
    let divided = "let q = 6 // d\n        return n + q";
    let prints = "debug_print(\"after\")\n    return n";
    let division = "numeric.division_by_zero";
    for (name, source, reason, wanted) in [
        (
            "branch-fails",
            around(divided, prints),
            division,
            vec!["first"],
        ),
        (
            "tail-fails",
            around("debug_print(\"second\")\n        return n", divided),
            division,
            vec!["first", "second"],
        ),
        (
            "boxed-equality",
            around(
                "let k = if x == y { 2 } else { 3 }\n        return n + k",
                prints,
            ),
            "the value held by `any` has no equality",
            vec!["first"],
        ),
        (
            "failure-in-wiring",
            around("return under_if(n)", prints),
            "graph.depth_limit",
            vec!["first"],
        ),
        (
            "two-failures",
            around(
                "return n",
                "return times(if b { n } else { return times(n, 6 // d) }, opt)",
            ),
            division,
            vec!["first"],
        ),
    ] {
        let (written, succeeded, said) =
            lines_written(name, &source, &["first", "second", "after"]);
        assert!(!succeeded, "{name}: {said}");
        assert!(said.contains(reason), "{name}: {said}");
        assert_eq!(written, wanted, "{name}: {said}");
    }
}
