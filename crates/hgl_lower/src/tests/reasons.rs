//! The refusals of graph wiring and of runs (`crate::reasons`): a short program
//! that each refuses, and what each says of the issue that tracks it (#4758).

use std::collections::BTreeSet;

use hgl_analyser::{ParsedFile, analyse};
use hgl_diagnostics::Diagnostics;
use hgl_lexer::lex;
use hgl_parser::{Entry, Limits, parse};
use hgl_source::SourceMap;

use super::{LIMITS, PASSES, program};
use crate::print;
use crate::reasons::{EACH, RUNS, SELECTION, WIRE};

/// A reason and a program of module `m` that is refused with it.
const PROGRAMS: [(&str, &str); 19] = [
    (
        "LIFT_INSTANCE",
        "native const fn applied(f: const fn(i64) -> i64, x: i64) -> i64
const fn same(x: i64) -> i64 => x
fn g(x: i64) -> i64 => applied(same, x)",
    ),
    (
        "CAPTURE_FORM",
        "fn applied(x: i64, f: fn(i64) -> i64) -> i64 => f(x)
fn same(x: i64) -> i64 => x
fn g(xs: dict<str, i64>) -> dict<str, i64> => capture(map, applied, xs, same).value",
    ),
    (
        "CAPTURE_CALL",
        "subscribe price(symbol: str) -> f64
fn g(symbol: str) -> f64 => capture(price, symbol).value",
    ),
    (
        "CAPTURE_INSTANCE",
        "fn sum(a: i64, b: i64) -> i64 => a + b
fn g(xs: list<i64>) -> i64 => capture(reduce, sum, xs, 0).value",
    ),
    (
        "WIRE_PLACE",
        "fn g(xs: atomic<list<i64>>, x: i64) -> atomic<list<i64>> {
    var next = xs
    next[0] = x
    return next
}",
    ),
    (
        "WIRE_CHILD",
        "fn g(xs: atomic<list<i64>>, i: i64) -> i64 => xs[i]",
    ),
    (
        "MAP_FUNCTION",
        "fn applied(x: i64, f: fn(i64) -> i64) -> i64 => f(x)
fn same(x: i64) -> i64 => x
fn g(xs: dict<str, i64>) -> dict<str, i64> => map(applied, xs, same)",
    ),
    (
        "MAP_KEYS",
        "fn same(x: i64) -> i64 => x
fn g(xs: dict<str, i64>, keys: set<str>?) -> dict<str, i64> => map{keys: keys}(same, xs)",
    ),
    (
        "WIRE_CONNECTION",
        "fn g(x: i64) -> i64 {
    let change = delta<dict<str, i64>>(updated: {\"a\": x})
    return x
}",
    ),
    ("WIRE_WIDEN", "fn g(x: i64?) -> list<any, 1> => [x]"),
    (
        "CHOICE_RETURN",
        "fn g(x: i64, const c: bool) -> i64 => (if c { return x } else { x }) + 1",
    ),
    (
        "BLOCK_RETURN",
        "fn g(c: bool, x: i64) -> i64 => ({
    if c { return x }
    x
}) + 1",
    ),
    (
        "COMPREHENSION_RETURN",
        "fn g(c: bool, xs: list<i64, 2>) -> list<i64, 2> => [for x in xs: {
    if c { return xs }
    x
}]",
    ),
    (
        "GUARDED_ASSIGNMENT",
        "fn g(c: i64, x: i64?) -> bool {
    var y = c
    return x != null && ({
        y = x + 1
        y > 3
    })
}",
    ),
    (
        "WIRE_NATIVE",
        "native fn doubled(x: i64) -> i64
fn g(x: i64) -> i64 => doubled(x)",
    ),
    (
        "WIRE_INSTANCE",
        "fn grown(f: fn(i64) -> i64, x: i64, const step: i64) -> i64 =>
    if step == 0 { f(x) } else { grown(fn(n: i64) => f(n + 1), x, step - 1) }
fn same(x: i64) -> i64 => x
fn g(x: i64) -> i64 => grown(same, x, 2)",
    ),
    (
        "WIRE_FIXED_LIST",
        "fn first(xs: list<i64>) -> i64 => xs[0]
fn g(xs: list<i64, 2>) -> i64 => first(xs)",
    ),
    (
        "CONNECTION_HERE",
        "fn g(x: i64) -> i64 {
    x
    return x
}",
    ),
    (
        "PLACE_ASSIGNMENT",
        "struct Pair { a: i64 }
fn g(x: i64) -> i64 {
    var pair: Pair? = Pair(a: x)
    pair.a = x
    return x
}",
    ),
];

/// Reasons of `WIRE` and `RUNS` that [`PROGRAMS`] has no program for.
const APART: [&str; 3] = [
    // No checked program reaches it.
    "RULED_OUT",
    // Its program has no core: `an_eval_with_no_core_is_refused`.
    "EVAL_CORE",
    // Tracked by its issue. No program of it is known here.
    "WIRE_FIELD_DEFAULT",
];

/// A reason that no program reaches is dead, and is no form to write later.
/// The analyser accepts each program, and lowering refuses it by its name.
#[test]
fn each_reason_has_a_program_it_refuses() {
    for (reason, source) in PROGRAMS {
        let program = program(&[("m.hgl", &format!("module m\n{source}\n"))]);
        let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
        let printed = print::graphs(&lowered, program.module_index("m"));
        assert!(
            printed.contains(&format!("unwritten({reason} ")),
            "{reason}: {printed}"
        );
    }
    let tried = PROGRAMS.iter().map(|(name, _)| *name).chain(APART);
    let listed = WIRE.iter().chain(RUNS).map(|reason| reason.name);
    assert_eq!(tried.collect::<BTreeSet<_>>(), listed.collect());
}

/// CEVAL-1: a program that is given without core has no `replay` to wire.
#[test]
fn an_eval_with_no_core_is_refused() {
    let source = "module m
fn same(x: i64) -> i64 => x
test t { let seen = eval same([1]) }
";
    let mut sources = SourceMap::new();
    let mut diagnostics = Diagnostics::new();
    let file = sources.add("m.hgl", source).expect("one file");
    let tokens = lex(&sources, file, &mut diagnostics);
    let (entry, limits) = (Entry::SourceFile, Limits::default());
    let tree = parse(&sources, file, &tokens, entry, limits, &mut diagnostics);
    let parsed = ParsedFile::new(file, &tree).with_source(sources.file(file).clone());
    let program = analyse(&[parsed], &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    let printed = print::lowered(&lowered);
    assert!(printed.contains("unwritten(EVAL_CORE "), "{printed}");
}

/// A reason names the issue that tracks its form, or says in words why it has
/// none, so that the list of forms with no issue does not grow unseen.
#[test]
fn every_reason_names_its_issue_or_says_why_not() {
    for reason in [EACH, SELECTION, WIRE, RUNS].into_iter().flatten() {
        let said = reason.untracked.is_some_and(|why| !why.trim().is_empty());
        assert!(
            reason.issue.is_some() != said && reason.untracked.is_some() == said,
            "{}: give `issue`, or say in `untracked` why there is none",
            reason.name
        );
    }
}
