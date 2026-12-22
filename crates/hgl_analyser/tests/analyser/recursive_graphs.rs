//! Graphs that always call themselves (FN-3, RUN-4; hgl-compiler#2439,
//! hgl_spec#551). The owner: "Reject it when compiled, at the declaration
//! (recommended). You see the error straight away, even if nothing calls
//! the graph yet." The cases are the architect's and the designer's.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common::check;

/// No lines.
const NONE: [&str; 0] = [];

/// What `items`, from the second line of a module, report.
fn found(items: &str) -> Vec<String> {
    check(&[("m.hgl", &format!("module m\n{items}\n"))]).summary()
}

/// Checks that `items` has the one report, at `place`.
#[track_caller]
fn rejects(items: &str, place: &str) {
    let expected = format!("m.hgl:{place} local:type/graph.recursive FN-3");
    assert_eq!(found(items), [expected], "{items}");
}

/// The message of the one report of `items`.
fn message(items: &str) -> String {
    let checked = check(&[("m.hgl", &format!("module m\n{items}\n"))]);
    assert_eq!(checked.findings.len(), 1, "{:?}", checked.summary());
    checked.findings[0].message.clone()
}

/// A call that no ordinary value decides rejects at the call, with
/// nothing calling the graph.
#[test]
fn a_graph_that_always_calls_itself_is_rejected() {
    rejects("fn f() -> i64 => f() + 1", "2:18");
    rejects("fn f(x: i64) -> i64 {\n    return f(x)\n}", "3:12");
    rejects(
        "fn f(x: i64) -> i64 {\n    let y = f(x)\n    y + 1\n}",
        "3:13",
    );
    // A generic graph is judged where it is declared (GEN-7).
    rejects("fn f<T>(x: T) -> T => f<T>(x)", "2:23");
    // The first of two calls, once.
    rejects("fn f(x: i64) -> i64 => f(x) + f(x + 1)", "2:24");
    // `capture` calls the graph it names (ERR-7).
    rejects(
        "fn f(x: i64) -> i64 {\n    let seen = capture(f, x)\n    x\n}",
        "3:16",
    );
}

/// Wiring evaluates each branch of a temporal `if` and each case of a
/// temporal `switch`.
#[test]
fn a_temporal_choice_does_not_end_the_calls() {
    rejects(
        "fn settle(go: bool, n: i64) -> i64 {\n    if go { settle(go, n) } else { n }\n}",
        "3:13",
    );
    rejects(
        "fn f(k: i64, x: i64) -> i64 {\n    switch k {\n        case 1: return f(k, x)\n        default: return x\n    }\n}",
        "4:24",
    );
    // A `return` in a temporal branch ends that branch alone (CTRL-14).
    rejects(
        "fn f(go: bool, const n: i64, x: i64) -> i64 {\n    let y = if go {\n        if n == 0 { return x }\n        x + 1\n    } else { x }\n    y + f(go, n, x)\n}",
        "7:9",
    );
}

/// An ordinary `if`, `switch` or loop decides a call it holds, whatever
/// its condition's value is.
#[test]
fn an_ordinary_choice_can_end_the_calls() {
    for items in [
        "fn nest(const depth: i64, x: i64) -> i64 { if depth == 0 { x } else { nest(depth - 1, x) } }",
        "fn f(const n: i64, x: i64) -> i64 {\n    if n == 0 { return x }\n    f(n - 1, x)\n}",
        "fn f(const n: i64, x: i64) -> i64 {\n    switch n {\n        case 0: return x\n        default: return f(n - 1, x)\n    }\n}",
        "fn f(x: i64) {\n    if true { f(x) }\n}",
        "fn f(x: i64) {\n    for i in 0..<3 { f(x) }\n}",
        "fn f(x: i64) -> list<i64, 2> {\n    let all = [for i in 0..<2: f(x)[i]]\n    [x, x]\n}",
        // A pack may have no key (GEN-7).
        "fn sum<...B>(xs: ...B) -> i64 => 1\nfn f<...A>(items: ...A) -> i64 => sum(...{for k in arg_keys(A): f(items[k])})",
        // In a temporal branch, an ordinary early return skips the rest
        // of that branch.
        "fn f(go: bool, const n: i64, x: i64) -> i64 {\n    if go {\n        if n == 0 { return x }\n        return f(go, n - 1, x)\n    }\n    x\n}",
    ] {
        assert_eq!(found(items), NONE, "{items}");
    }
}

/// What a loop iterates is evaluated even with no pass.
#[test]
fn a_loops_sequence_is_always_evaluated() {
    rejects(
        "fn f(xs: list<i64, 2>) -> list<i64, 2> {\n    for i in f(xs) { debug_print(\"{}\", i) }\n    xs\n}",
        "3:14",
    );
}

/// Giving a graph as an argument is no call of it, an anonymous
/// function's body is not followed, and `type` wires nothing.
#[test]
fn what_is_no_call_of_the_graph_is_accepted() {
    for items in [
        "fn f(xs: list<i64, 2>) -> list<i64, 2> => map(f1, xs)\nfn f1(x: i64) -> i64 {\n    let all = f([x, x])\n    all[0]\n}",
        "fn f(x: i64) -> i64 => (fn(y: i64) -> i64 => f(y))(x)",
        // `capture` calls `invoke`, and not what it is given (ERR-7).
        "fn invoke(f: fn(i64) -> i64, n: i64) -> i64 => f(n)\nfn passed(x: i64) -> i64 {\n    let seen = capture(invoke, fn(y) => passed(y), x)\n    return seen.value\n}",
        "fn f(x: i64) -> i64 {\n    let t = type(f(x))\n    x\n}",
    ] {
        assert_eq!(found(items), NONE, "{items}");
    }
}

/// Graphs that reach one another are one set with one report, in the
/// first by declaration; one that only calls into the set has none.
#[test]
fn a_set_of_graphs_is_reported_once() {
    let pair = "fn caller(x: i64) -> i64 => pong(x)\nfn ping(x: i64) -> i64 => pong(x)\nfn pong(x: i64) -> i64 => ping(x)";
    rejects(pair, "3:27");
    assert_eq!(message(pair), "`ping` always calls itself, through `pong`");
    // Two rounds through one graph.
    let two = "fn a(x: i64) -> i64 => x + c(x) + b(x)\nfn b(x: i64) -> i64 => a(x)\nfn c(x: i64) -> i64 => a(x)";
    rejects(two, "2:28");
    assert_eq!(message(two), "`a` always calls itself, through `c`");
    // A choice on the way round ends it.
    assert_eq!(
        found(
            "fn a(const n: i64, x: i64) -> i64 => b(n, x)\nfn b(const n: i64, x: i64) -> i64 { if n == 0 { x } else { a(n - 1, x) } }"
        ),
        NONE
    );
}

/// The order of places: modules by path, whatever the files' order.
#[test]
fn a_round_through_two_modules_is_reported_in_the_first_by_path() {
    let operator =
        "module a\nexport operator o(x: i64) -> i64\nexport fn w(x: i64) -> i64 => o(x)\n";
    let candidate = "module b\nuse a::{o, w}\nimpl fn o(x: i64) -> i64 => w(x)\n";
    let expected = ["a.hgl:3:31 local:type/graph.recursive FN-3"];
    let (a, b) = (("a.hgl", operator), ("b.hgl", candidate));
    assert_eq!(check(&[a, b]).summary(), expected);
    assert_eq!(check(&[b, a]).summary(), expected);
}

/// GEN-7: a call whose candidate each instance selects is none that the
/// declaration fixes.
#[test]
fn a_candidate_an_instance_selects_does_not_count() {
    assert_eq!(
        found(
            "operator o<T>(x: T) -> T\nimpl fn o(x: i64) -> i64 => g(x)\nimpl fn o<T>(x: T) -> T => x\nfn g<T>(x: T) -> T => o(x)"
        ),
        NONE
    );
}

/// TST-1, UNIT-14: a round that only a test's or another application's
/// candidate closes.
#[test]
fn a_private_candidate_can_close_the_round() {
    let lib = "module lib\nexport operator o<T>(x: T) -> T\nimpl fn o<T>(x: T) -> T => x\nexport fn w(x: i64) -> i64 => o(x)\n";
    let expected = ["lib.hgl:4:31 local:type/graph.recursive FN-3"];
    let test =
        format!("{lib}test closed {{\n    impl fn o(x: i64) -> i64 => w(x)\n    assert true\n}}\n");
    assert_eq!(check(&[("lib.hgl", &test)]).summary(), expected);
    let application = |name: &str, candidate: &str| {
        format!(
            "application {name}\nuse lib::{{o, w}}\n{candidate}\nfn g() -> i64 => 1\neval g()\n"
        )
    };
    let p = application("p", "");
    let q = application("q", "impl fn o(x: i64) -> i64 => w(x)");
    for order in [[p.as_str(), q.as_str()], [q.as_str(), p.as_str()]] {
        let files = [("lib.hgl", lib), ("1.hgl", order[0]), ("2.hgl", order[1])];
        assert_eq!(check(&files).summary(), expected);
    }
}
