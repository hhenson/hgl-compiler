//! The refusals of graph wiring and of runs (`crate::reasons`): a short program
//! that each refuses, and what each says of the issue that tracks it (#4758).

use std::collections::BTreeSet;

use hgl_diagnostics::{Diagnostics, Location};
use hgl_source::{SourceMap, Span};

use super::{LIMITS, PASSES, program, program_without_core};
use crate::codes::local::COMPILER_FAULT;
use crate::print;
use crate::reasons::{EACH, MAP_KEYS, RULED_OUT, RUNS, SELECTION, WIRE, WIRE_CHILD};

/// A reason and a program of module `m` that is refused with it.
const PROGRAMS: &[(&str, &str)] = &[
    // FN-6, NATIVE-7.
    (
        "LIFT_INSTANCE",
        "native const fn applied(f: const fn(i64) -> i64, x: i64) -> i64
const fn same(x: i64) -> i64 => x
fn g(x: i64) -> i64 => applied(same, x)",
    ),
    // ERR-7, RED-5.
    (
        "CAPTURE_FORM",
        "fn sum(a: i64, b: i64) -> i64 => a + b
fn g(xs: list<i64>) -> i64 => capture(reduce, sum, xs, 0).value",
    ),
    // ERR-7, NATIVE-7.
    (
        "CAPTURE_CALL",
        "native fn doubled(x: i64) -> i64
fn g(x: i64) -> i64 => capture(doubled, x).value",
    ),
    // ERR-7, NATIVE-7, UNIT-8: the call inside is refused, and gives the cause.
    (
        "CAPTURE_CALL",
        "operator scaled(x: i64, by: i64 = 2) -> i64
native impl fn scaled(x: i64, by: i64) -> i64
fn g(x: i64) -> i64 => capture(scaled, x).value",
    ),
    // ERR-7, SVC-2.
    (
        "CAPTURE_SERVICE",
        "subscribe price(symbol: str) -> f64
fn g(symbol: str) -> f64 => capture(price, symbol).value",
    ),
    // ERR-7, NATIVE-7.
    (
        "CAPTURE_INSTANCE",
        "native const fn applied(f: const fn(i64) -> i64, x: i64) -> i64
const fn same(x: i64) -> i64 => x
fn g(x: i64) -> i64 => capture(applied, same, x).value",
    ),
    // EXPR-15, GEN-21c.
    (
        "WIRE_PLACE",
        "fn g(xs: atomic<list<i64>>, x: i64) -> atomic<list<i64>> {
    var next = xs
    next[0] = x
    return next
}",
    ),
    // EXPR-7, TYPE-9.
    (
        "WIRE_CHILD",
        "fn g(xs: atomic<list<i64>>, i: i64) -> i64 => xs[i]",
    ),
    // MAP-2, FN-17.
    (
        "MAP_FUNCTION",
        "fn same(x: i64) -> i64 => x
fn g(xs: dict<str, i64>) -> dict<str, i64> =>
    map(fn(x: i64, f: fn(i64) -> i64) => f(x), xs, same)",
    ),
    // MAP-5.
    (
        "MAP_KEYS",
        "fn same(x: i64) -> i64 => x
fn g(xs: dict<str, i64>, keys: set<str>?) -> dict<str, i64> => map{keys: keys}(same, xs)",
    ),
    // FN-3, TYPE-16.
    (
        "WIRE_CONNECTION",
        "fn g(x: i64) -> i64 {
    let change = delta<dict<str, i64>>(updated: {\"a\": x})
    return x
}",
    ),
    // TYPE-8, TYPE-14.
    ("WIRE_WIDEN", "fn g(x: i64?) -> list<any, 1> => [x]"),
    // CTRL-5.
    (
        "CHOICE_RETURN",
        "fn g(x: i64, const c: bool) -> i64 => (if c { return x } else { x }) + 1",
    ),
    // CTRL-5, CTRL-10.
    (
        "BLOCK_RETURN",
        "fn g(c: bool, x: i64) -> i64 => ({
    if c { return x }
    x
}) + 1",
    ),
    // CTRL-5, EXPR-17.
    (
        "COMPREHENSION_RETURN",
        "fn g(c: bool, xs: list<i64, 2>) -> list<i64, 2> => [for x in xs: {
    if c { return xs }
    x
}]",
    ),
    // EXPR-6, CTRL-14.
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
    // NATIVE-7.
    (
        "WIRE_NATIVE",
        "native fn doubled(x: i64) -> i64
fn g(x: i64) -> i64 => doubled(x)",
    ),
    // NATIVE-7, UNIT-8: a candidate that is not given all that it takes.
    (
        "WIRE_NATIVE",
        "operator scaled(x: i64, by: i64 = 2) -> i64
native impl fn scaled(x: i64, by: i64) -> i64
fn g(x: i64) -> i64 => scaled(x)",
    ),
    // RED-4.
    (
        "COLLECTION_CALL",
        "const fn sum(a: i64, b: i64) -> i64 => a + b
fn g(xs: dict<str, i64>) -> i64 => reduce{associative: true, commutative: true}(sum, xs)",
    ),
    // FN-6, ERR-7.
    (
        "UNREAD_CALL",
        "fn same(x: i64) -> i64 => x
fn g(x: i64) -> i64 {
    let held = capture(same, x)
    return (fn(a: i64) => a + held.value)(x)
}",
    ),
    // GEN-2, FN-17.
    (
        "WIRE_INSTANCE",
        "fn grown(f: fn(i64) -> i64, x: i64, const step: i64) -> i64 =>
    if step == 0 { f(x) } else { grown(fn(n: i64) => f(n + 1), x, step - 1) }
fn same(x: i64) -> i64 => x
fn g(x: i64) -> i64 => grown(same, x, 2)",
    ),
    // TYPE-10.
    (
        "WIRE_FIXED_LIST",
        "fn first(xs: list<i64>) -> i64 => xs[0]
fn g(xs: list<i64, 2>) -> i64 => first(xs)",
    ),
    // FN-3. ERR-10 asks for a warning, `statement.no_effect`, and no refusal.
    (
        "CONNECTION_HERE",
        "fn g(x: i64) -> i64 {
    x
    return x
}",
    ),
    // EXPR-3, GEN-21c.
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
    let mut missed = Vec::new();
    for (reason, source) in PROGRAMS {
        let program = program(&[("m.hgl", &format!("module m\n{source}\n"))]);
        let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
        let printed = print::graphs(&lowered, program.module_index("m"));
        if !printed.contains(&format!("unwritten({reason} ")) {
            let found = printed.lines().filter(|line| line.contains("unwritten("));
            missed.push(format!("{reason}: {:?}", found.collect::<Vec<_>>()));
        }
    }
    assert!(missed.is_empty(), "{missed:#?}");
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
    let program = program_without_core(&[("m.hgl", source)]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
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

/// A place for a report to stand at.
fn somewhere() -> Location {
    let mut sources = SourceMap::new();
    let file = sources.add("m.hgl", "module m\n").expect("one file");
    Location::new(file, Span::new(0, 6))
}

/// A user finds the issue of a form that has one in its report, and one that
/// has none names no issue.
#[test]
fn a_report_gives_the_issue_that_tracks_its_form() {
    let at = somewhere();
    let form = MAP_KEYS.form(None);
    let report = MAP_KEYS.report("some", "target.unsupported", at, form);
    assert_eq!(
        report.message,
        "the some target does not write a keyed map with a nullable keys connection yet"
    );
    let issue = "tracked by https://github.com/hhenson/hgl-compiler/issues/370";
    assert_eq!(report.notes, [issue]);
    let form = WIRE_CHILD.form(None);
    let report = WIRE_CHILD.report("some", "target.unsupported", at, form);
    assert_eq!(report.notes, Vec::<String>::new());
}

/// What a check was to reject is a fault of the compiler: its report has a code
/// of its own, and does not say that a target will write the form.
#[test]
fn a_form_ruled_out_is_reported_as_a_fault() {
    let at = somewhere();
    let form = RULED_OUT.form(Some("FN-7"));
    let report = RULED_OUT.report("some", "target.unsupported", at, form);
    assert_eq!(report.code.as_str(), COMPILER_FAULT);
    assert_eq!(
        report.message,
        "compiler fault: lowering met a form that FN-7 rules out, \
         which a check should have reported"
    );
    assert!(report.unsupported_form.is_none());
}
