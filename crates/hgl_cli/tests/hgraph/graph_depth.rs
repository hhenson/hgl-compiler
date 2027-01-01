//! FN-3, RUN-4 on the C++ SDK (hgl-compiler#2383): wiring whose graph calls
//! nest past the bound fails with `graph.depth_limit`, and no process ends
//! on its stack. `runtime/hgraph/tests/composing_tests.cpp` checks the count.
//!
//! Each program that fails here is one `check` accepts, its recursion under an
//! ordinary `if` or through an anonymous or passed function (hgl-compiler#2439).
//! The calls on a round of a dispatch have a bound of their own (GEN-39g.6).

use super::{argument, hgl_in, scratch, sdk_named, text, write};

/// Recursions that wiring cannot end, one that ends one call past the bound,
/// and two that are within it.
const GRAPHS: &str = r#"module audit.graph_depth

fn nest(const depth: i64, x: i64) -> i64 {
    if depth == 0 { x } else { nest(depth - 1, x) }
}

fn twice(x: i64) -> i64 => nest(500, nest(500, x))

fn under_if(x: i64) -> i64 {
    if true { under_if(x) } else { x }
}

fn either(const left: bool, x: i64) -> i64 {
    if left {
        either(left, x) # left recursive call
    } else {
        either(left, x) # right recursive call
    }
}

fn ping(x: i64) -> i64 {
    if true { pong(x) } else { x }
}

fn pong(x: i64) -> i64 => ping(x)

fn each_item(xs: list<i64, 2>) -> list<i64, 2> => map(fn(x: i64) -> i64 => item(x, xs), xs)

fn item(x: i64, xs: list<i64, 2>) -> i64 => each_item(xs)[0] + x

fn each_key(xs: dict<str, i64>) -> dict<str, i64> => map(fn(x: i64) -> i64 => entry(x, xs), xs)

fn entry(x: i64, xs: dict<str, i64>) -> i64 => each_key(xs)["a"] + x

fn invoke(g: fn(i64) -> i64, x: i64) -> i64 => g(x)

fn named(x: i64) -> i64 => invoke(named, x)

fn passed(x: i64) -> i64 => invoke(fn(y) => passed(y), x)

fn f(x: i64) -> i64 => (fn(y: i64) -> i64 => f(y))(x)

fn captured(x: i64) -> i64 {
    let seen = capture(invoke, fn(y) => captured(y), x)
    return seen.value
}

fn selected(go: bool, n: i64, const d: i64) -> i64 {
    if go {
        let k = 10 / d
        if d > 0 { selected(go, n, d) } else { n }
    } else {
        n
    }
}

test within { assert eval nest(511, x: [1, 2]) == [1, 2] }
test side_by_side { assert eval twice([3]) == [3] }
test one_past { assert eval nest(512, x: [1]) == [1] }
test never_ended { assert eval nest(-1, x: [1]) == [1] }
test under_an_if { assert eval under_if([1]) == [1] }
test by_left_branch { assert eval either(true, [1]) == [1] }
test by_right_branch { assert eval either(false, [1]) == [1] }
test through_another { assert eval ping([1]) == [1] }
test over_a_list { assert eval each_item([[1, 2]]) == [[1, 2]] }
test over_a_dictionary { assert eval each_key([{"a": 1}]) == [{"a": 1}] }
test by_an_argument { assert eval named([1]) == [1] }
test by_an_anonymous_function { assert eval passed([1]) == [1] }
test by_a_direct_anonymous_call { assert eval f([1]) == [1] }
test under_a_capture { assert eval captured([1]) == [1] }
test in_a_selected_branch { assert eval selected([true], [1], 1) == [1] }
"#;

/// Each failing test of `GRAPHS`, and the graphs its failure says repeat.
const FAILS: [(&str, &str); 13] = [
    ("one_past", "`audit.graph_depth::nest`"),
    ("never_ended", "`audit.graph_depth::nest`"),
    ("under_an_if", "`audit.graph_depth::under_if`"),
    ("by_left_branch", "`audit.graph_depth::either`"),
    ("by_right_branch", "`audit.graph_depth::either`"),
    (
        "through_another",
        "`audit.graph_depth::ping`, `audit.graph_depth::pong`",
    ),
    ("over_a_list", "`audit.graph_depth::item`"),
    ("over_a_dictionary", "`audit.graph_depth::entry`"),
    (
        "by_an_argument",
        "`audit.graph_depth::named`, `audit.graph_depth::invoke`",
    ),
    ("by_an_anonymous_function", "`audit.graph_depth::passed`"),
    ("by_a_direct_anonymous_call", "`audit.graph_depth::f`"),
    ("under_a_capture", "`audit.graph_depth::captured`"),
    ("in_a_selected_branch", "`audit.graph_depth::selected`"),
];

/// The reason `hgl test` gives for the failure of the test `name`, the line
/// after its own.
fn reason<'a>(stdout: &'a str, name: &str) -> &'a str {
    let row = format!("FAILED   executable  {name}\n");
    let at = stdout
        .find(&row)
        .unwrap_or_else(|| panic!("{row}\n{stdout}"));
    stdout[at + row.len()..].lines().next().unwrap_or_default()
}

/// FN-3, RUN-4, ERR-8: each recursion fails its own test in construction with
/// `graph.depth_limit` at the call that crosses the bound. Capture leaves the
/// failure to the test host, and the tests after it run.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn graph_calls_past_the_bound_fail_without_a_crash_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("graph-depth");
    let file = write(&root, "audit.graph_depth.hgl", GRAPHS);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 2 passed, 13 failed, 0 not run\n"),
        "{stdout}\n{}",
        text(&output.stderr)
    );
    for (test, repeated) in FAILS {
        let reason = reason(&stdout, &format!("audit.graph_depth::{test}"));
        assert!(
            reason.contains("graph.depth_limit: graph calls are wired one inside another past")
                && reason.contains("; the graphs that repeat: ")
                && reason.contains(repeated)
                && reason.contains(", construction, at "),
            "{test}: {stdout}"
        );
    }
    for (test, marker) in [
        ("by_left_branch", "# left recursive call"),
        ("by_right_branch", "# right recursive call"),
    ] {
        let line = GRAPHS
            .lines()
            .position(|row| row.ends_with(marker))
            .unwrap()
            + 1;
        let reason = reason(&stdout, &format!("audit.graph_depth::{test}"));
        assert!(
            reason.ends_with(&format!("raised at {file}:{line}")),
            "{test}: {stdout}"
        );
    }
}

/// Calls on a part that give another value each time (GEN-39g.6). `ended` has
/// two layouts at each of 128 depths, which is the bound, and `one_past` asks
/// for two more. `never_ended` has nothing that ends them.
const ROUNDS: &str = r#"module audit.rounds

abstract struct Instrument { id: str }

struct Share : Instrument {}

struct Option : Instrument { on: atomic<Instrument?> = null }

dispatch levels{const depth: i64}(what: atomic<Instrument>) -> i64 => 0

impl fn levels{const depth: i64}(what: atomic<Option>) -> i64 {
    if depth == 0 { return 0 }
    return levels{depth: depth - 1}(not_null(what.on)) + 1 # on a part
}

fn counted(what: atomic<Instrument>, const depth: i64) -> i64 => levels{depth: depth}(what)

test ended {
    assert eval counted([Option(id: "b", on: Share(id: "a"))], 127) == [1]
}
test one_past {
    assert eval counted([Option(id: "b", on: Share(id: "a"))], 128) == [1]
}
test never_ended {
    assert eval counted([Option(id: "b", on: Share(id: "a"))], -1) == [1]
}
"#;

/// GEN-39g.6, GEN-42: "wiring fails where they pass the bound, at the call that
/// passes it". The layouts are not wired one inside another, so none of these
/// fails for its depth.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn layouts_past_the_bound_fail_at_the_call_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("graph-depth-rounds");
    let file = write(&root, "audit.rounds.hgl", ROUNDS);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 1 passed, 2 failed, 0 not run\n"),
        "{stdout}\n{}",
        text(&output.stderr)
    );
    let line = ROUNDS
        .lines()
        .position(|row| row.ends_with("# on a part"))
        .unwrap()
        + 1;
    for test in ["one_past", "never_ended"] {
        let reason = reason(&stdout, &format!("audit.rounds::{test}"));
        assert!(
            reason.contains("graph.instance_limit: ")
                && reason.contains(", construction, at ")
                && reason.ends_with(&format!("raised at {file}:{line}")),
            "{test}: {stdout}"
        );
    }
}

/// FN-3: a graph with a large body needs more stack for each call, so its
/// recursion fails while there is stack left, before the count is reached.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_large_graph_that_never_ends_fails_without_a_crash_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("graph-depth-large");
    let mut source = String::from("module audit.large_graph\n\nfn f(x: i64) -> i64 {\n");
    source.push_str("    let a0 = x + 1\n");
    for index in 1..300 {
        source.push_str(&format!("    let a{index} = a{} + 1\n", index - 1));
    }
    source.push_str("    if true { f(a299) } else { x }\n}\n\n");
    source.push_str("test never_ended { assert eval f([1]) == [1] }\n");
    let file = write(&root, "audit.large_graph.hgl", &source);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{stdout}{}",
        text(&output.stderr)
    );
    let call_line = source
        .lines()
        .position(|row| row.contains("f(a299)"))
        .unwrap()
        + 1;
    let reason = reason(&stdout, "audit.large_graph::never_ended");
    assert!(
        reason.contains(
            "graph.depth_limit: graph calls are wired one inside another past what half of the stack holds"
        ) && reason.ends_with(&format!("raised at {file}:{call_line}")),
        "{stdout}"
    );
}

/// TST-17: an integration test is held to a time limit, so it runs on a
/// thread of its own, where wiring nests as deep as anywhere.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_timed_test_wires_as_deep_as_any_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("graph-depth-timed");
    let file = write(
        &root,
        "audit.timed_depth.hgl",
        concat!(
            "module audit.timed_depth\n",
            "\n",
            "fn nest(const depth: i64, x: i64) -> i64 {\n",
            "    if depth == 0 { x } else { nest(depth - 1, x) }\n",
            "}\n",
            "\n",
            "integration_test within { assert eval nest(511, x: [1]) == [1] }\n",
            "integration_test never_ended { assert eval nest(-1, x: [1]) == [1] }\n",
        ),
    );
    let output = hgl_in(
        &["test", &file, "--target", "hgraph", "--integration"],
        &[],
        &[],
    );
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        reason(&stdout, "audit.timed_depth::never_ended")
            .contains("graph.depth_limit: graph calls are wired one inside another past"),
        "{stdout}"
    );
    assert!(
        stdout.ends_with("executable cases: 1 passed, 1 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// RUN-4, CRUN-6: an application fails at its start and has no output.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_application_whose_wiring_never_ends_has_no_output_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("graph-depth-application");
    let source = root.join("src");
    write(
        &source,
        "entries.hgl",
        concat!(
            "module probe.depth\n",
            "\n",
            "fn pulse() -> i64 {\n",
            "    yield 1us: 4\n",
            "}\n",
            "\n",
            "fn nest(const depth: i64, x: i64) -> i64 {\n",
            "    if depth == 0 { x } else { nest(depth - 1, x) }\n",
            "}\n",
            "\n",
            "export fn endless() -> i64 => nest(-1, pulse())\n",
        ),
    );
    write(
        &source,
        "endless_app.hgl",
        "application probe.depth.endless_app\n\
         use probe.depth::{endless}\n\
         eval endless()\n",
    );
    let output = hgl_in(
        &[
            "run",
            &argument(&source),
            "--target",
            "hgraph",
            "--application",
            "probe.depth.endless_app",
        ],
        &[],
        &[],
    );
    let (stdout, stderr) = (text(&output.stdout), text(&output.stderr));
    assert_ne!(output.status.code(), Some(0), "{stdout}{stderr}");
    assert!(
        format!("{stdout}{stderr}").contains("graph.depth_limit: "),
        "{stdout}{stderr}"
    );
    assert!(!stdout.contains("1970-01-01T"), "{stdout}{stderr}");
}
