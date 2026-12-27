//! CORE-11: which calls of a library's bodies a program could redirect.
//! Each answer is held against the compiler itself: the library is analysed
//! again beside a program that declares the rival candidate, and the call
//! selects it exactly where it is said to be open. The first fourteen are
//! the calls core's `check_core_bodies.py` answered wrongly (#3721).

use hgl_analyser::hir::{Callee, ExprKind, walk_statements};
use hgl_analyser::open_calls::{Finding, OpenCall};
use hgl_analyser::selections::{Basis, Call, Outcome};
use hgl_analyser::{analyse, analyse_every_call, analyse_open_calls};
use hgl_diagnostics::Diagnostics;
use hgl_source::SourceMap;

use crate::common::files_with_core;

/// What the call selects once the program declares its rival.
#[derive(Debug, PartialEq)]
enum Beside {
    /// The rival.
    Rival,
    /// What it selected before.
    Same,
    /// Neither: the two tie (`operator.ambiguous`).
    Tie,
}

/// A call of the library, and what is expected of it.
struct Case<'a> {
    call: String,
    /// Whether a program can redirect it.
    open: bool,
    /// What it selects beside the rivals.
    beside: Beside,
    /// What the case is of, for a failure's message.
    of: &'a str,
}

fn case(call: impl Into<String>, open: bool, beside: Beside, of: &str) -> Case<'_> {
    let call = call.into();
    Case {
        call,
        open,
        beside,
        of,
    }
}

/// Every call written in the first of `files`.
fn every_call(files: &[(&str, &str)]) -> Vec<Call> {
    let parsed = files_with_core(&mut SourceMap::new(), files, &mut Diagnostics::new());
    let (_, mut calls) = analyse_every_call(&parsed, &mut Diagnostics::new());
    calls.retain(|call| call.call.file == parsed[0].file);
    calls
}

/// The open and undecided calls of the library `text`, which has no error.
fn open_calls(text: &str) -> Vec<OpenCall> {
    let mut diagnostics = Diagnostics::new();
    let library = [("lib.hgl", text)];
    let files = files_with_core(&mut SourceMap::new(), &library, &mut diagnostics);
    let (_, calls) = analyse_open_calls(&files, &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    calls
}

fn written<'t>(text: &'t str, call: &Call) -> &'t str {
    &text[call.call.span.start as usize..call.call.span.end as usize]
}

/// Holds the answer for each of `cases`, calls of the library `text`,
/// against what the call selects beside a program with the `rivals`.
fn judged(text: &str, rivals: &str, cases: &[Case<'_>]) {
    let open = open_calls(text);
    let program = format!("module app\n{rivals}\n");
    let alone = every_call(&[("lib.hgl", text)]);
    let beside = every_call(&[("lib.hgl", text), ("app.hgl", &program)]);
    for Case {
        call,
        open: expected,
        beside: selects,
        of,
    } in cases
    {
        let what = format!("`{call}`, {of}");
        let finding = open.iter().find(|open| written(text, &open.call) == call);
        assert_eq!(finding.is_some(), *expected, "{what}: {finding:?}");
        if let Some(open) = finding {
            assert!(matches!(open.finding, Finding::Open(_)), "{what}: {open:?}");
        }
        let outcome = |calls: &[Call]| {
            let mut found = calls.iter().filter(|other| written(text, other) == call);
            let outcome = found.next().map(|call| call.outcome.clone());
            assert!(found.next().is_none(), "{what}: written more than once");
            outcome.unwrap_or_else(|| panic!("{what}: no record"))
        };
        let now = match (outcome(&alone), outcome(&beside)) {
            (Outcome::Selected(_), Outcome::Selected(after))
                if after.candidate.identity.module == "app" =>
            {
                Beside::Rival
            }
            (Outcome::Selected(before), Outcome::Selected(after)) => {
                assert_eq!(before.candidate, after.candidate, "{what}");
                Beside::Same
            }
            (Outcome::Selected(_), Outcome::Rejected { code, .. }) => {
                assert_eq!(code, "operator.ambiguous", "{what}");
                Beside::Tie
            }
            (before, after) => panic!("{what}: {before:?}, {after:?}"),
        };
        assert_eq!(now, *selects, "{what}");
    }
}

/// The list is an answer alone: with it no diagnostic and no typed body is
/// another than without it.
#[test]
fn the_ordinary_analysis_is_unchanged() {
    let text = "module lib
export operator take<T>(value: T) -> i64
impl const fn take(value: i64) -> i64 => 1
impl const fn take(value: f64) -> i64 => 2
export const fn listed<T>(b: T) -> i64 requires T in {i64, f64} => take(b)
export enum Side { buy = take(1), sell = 7 }
const fn each_of<...Ps>(rest: ...{Ps}) -> i64 => 1
export const fn use_it<...Ps, const key: str = \"key\">(args: ...{Ps}) -> i64 =>
    each_of(...{for arg in arg_keys(Ps): if arg == key { true } else { arg == key }})
export fn members(a: i64) -> set<i64> => {a, take(a)}
export const fn wrong(a: str) -> i64 => take(a)
export fn grow(x: i64) -> i64 {
    var total = 1
    total += take(2)
    return x + total
}
";
    let library = [("lib.hgl", text)];
    let files = files_with_core(&mut SourceMap::new(), &library, &mut Diagnostics::new());
    let (mut plain, mut asked) = (Diagnostics::new(), Diagnostics::new());
    let ordinary = analyse(&files, &mut plain);
    let (program, _) = analyse_open_calls(&files, &mut asked);
    assert!(plain.has_errors(), "`wrong` is rejected");
    assert_eq!(asked, plain);
    for (before, after) in ordinary.modules.iter().zip(&program.modules) {
        assert_eq!(before.bodies, after.bodies);
        assert_eq!(before.constants, after.constants);
        assert_eq!(before.test_bodies, after.test_bodies);
        assert_eq!(before.defaults, after.defaults);
        assert_eq!(before.expectations, after.expectations);
    }
}

/// GEN-5, FN-6: an operand that is an ordinary value in every selection
/// leaves the sum of two to core's value candidate. A temporal candidate a
/// program adds is not preferred: an all-scalar call (GEN-5o).
#[test]
fn a_sum_of_values_is_closed() {
    let text = "module lib
operator pref<X>(const x: X) -> i64
impl const fn pref(const x: i64) -> i64 => 20
impl fn pref(const x: f64) -> i64 { yield 0us: 10 }
export fn one() -> i64 => pref(2) + 1

operator src<X>(const x: X) -> i64
impl fn src<T>(const x: list<T>) -> i64 { yield 0us: 10 }
impl const fn src(const x: set<i64>) -> i64 => 40
export fn two() -> i64 => src([]) + 1

operator rank<T>(const x: T) -> i64
impl const fn rank<T>(const x: T) -> i64 => 5
impl fn rank(const x: i64?) -> i64 { yield 0us: 10 }
export fn three() -> i64 => rank(1) + 1

operator rank_gen<T>(const x: T) -> i64
impl const fn rank_gen<T>(const x: T) -> i64 => 5
impl fn rank_gen<T>(const x: T?) -> i64 { yield 0us: 10 }
export fn four() -> i64 => rank_gen(1) + 1

operator dlist<T>(const x: T) -> i64
impl const fn dlist<T>(const x: T) -> i64 => 5
impl fn dlist<T>(const x: T) -> i64 requires T != atomic<delta<list<i64>>> { yield 0us: 10 }
export fn five() -> i64 {
    let d: delta<list<i64>> = delta<list<i64>>()
    return dlist(d) + 1
}
";
    let same = |call, of| case(call, false, Beside::Same, of);
    judged(
        text,
        "impl fn add_(lhs: i64, rhs: i64) -> i64 { when { return 0 } }",
        &[
            same("pref(2) + 1", "GEN-5h: the literal stays an `i64`"),
            same("src([]) + 1", "EXPR-9: only the set takes these brackets"),
            same("rank(1) + 1", "GEN-5l: exact before widened"),
            same("rank_gen(1) + 1", "GEN-5l: exact before widened"),
            same("dlist(d) + 1", "TYPE-16b: the condition fails"),
        ],
    );
}

/// GEN-5o, GEN-5c: composition prefers a value candidate where no operand
/// is a connection, so a temporal one leaves the call open. A candidate
/// equal to the one selected ties with it.
#[test]
fn a_temporal_candidate_of_values_is_open() {
    let text = "module lib
operator src<T>(const x: T) -> i64
impl const fn src(const x: i64) -> i64 => 1
impl fn src<T>(const x: T) -> i64 { yield 0us: 1 }
export operator snk<I>(x: I) -> i64
impl fn snk(x: i64) -> i64 { when valid(x) { return 20 } }
const fn same(const x: i64) -> i64 => x
const fn one<X>(const x: X) -> i64 => 1
export fn alias() -> i64 {
    let inner: i64 = src(1)
    let b: i64 = inner
    return snk(b)
}
export fn of_list() -> i64 {
    let xs: list<i64> = [src(1)]
    return snk(xs[0])
}
export fn of_tuple() -> i64 {
    let t: tuple<i64, i64> = (src(1), 2)
    return snk(t[0])
}
export fn of_call() -> i64 => snk(same(src(1)))
export fn of_loop() -> i64 {
    let xs: list<i64> = [src(1)]
    for x in xs { let y: i64 = snk(x) }
    return 1
}
export fn generic<X>(const x: X) -> i64 {
    var a: X = x
    a = x
    return snk(one(a))
}
export fn literal() -> i64 => snk(1)

export operator live<I>(x: I) -> i64
impl fn live(x: i64) -> i64 { when valid(x) { return 20 } }
export fn connected(x: i64) -> i64 => live(x)

export operator told<O>(o: CmpResult) -> O
impl const fn told(o: CmpResult) -> str => \"text\"
const TEXT: str = told(CmpResult.greater)
";
    let open = |call| case(call, true, Beside::Rival, "GEN-5o: no connection");
    judged(
        text,
        "use lib::{snk, live, told}
impl const fn snk(x: i64) -> i64 => 0
impl fn live(x: i64) -> i64 { when { return 0 } }
impl const fn told(o: CmpResult) -> str => \"\"",
        &[
            open("snk(b)"),
            open("snk(xs[0])"),
            open("snk(t[0])"),
            open("snk(same(src(1)))"),
            open("snk(x)"),
            open("snk(one(a))"),
            open("snk(1)"),
            case("live(x)", false, Beside::Tie, "GEN-5o: a connection"),
            case("told(CmpResult.greater)", false, Beside::Tie, "GEN-5c"),
        ],
    );
}

/// GEN-5g, GEN-5h, GEN-5k, GEN-5l, GEN-5n: a candidate for the type an
/// operand has outranks one that takes it as another. A literal written out
/// has a type of its own (EXPR-9), but where the operator itself declares
/// which collection it is.
#[test]
fn an_operand_taken_as_another_type_is_open() {
    let mut text = "module lib\n".to_string();
    let mut rivals = Vec::new();
    let mut cases = Vec::new();
    for (index, (public, parameter, given, rival, beside)) in [
        (
            "list<tuple<str, i64>>",
            "",
            "[k: x]",
            "list<tuple<str, i64>, 1>",
            Beside::Rival,
        ),
        (
            "dict<str, tuple<list<i64>, i64>>",
            "",
            "[\"k\": ([x], 1)]",
            "dict<str, tuple<list<i64, 1>, i64>>",
            Beside::Rival,
        ),
        (
            "dict<str, i64>",
            "",
            "[k: x]",
            "list<tuple<str, i64>, 1>",
            Beside::Same,
        ),
        (
            "T",
            "dict<str, i64>",
            "[k: x]",
            "list<tuple<str, i64>>",
            Beside::Rival,
        ),
        ("T", "set<i64>", "[x, 2]", "list<i64>", Beside::Rival),
        ("T", "set<i64>", "{x, 2}", "list<i64>", Beside::Same),
        ("T", "list<i64, 2>", "[x, 2]", "list<i64>", Beside::Same),
        ("T", "list<i64>", "[x, 2]", "list<i64, 2>", Beside::Rival),
        ("T", "list<f64, 2>", "[1, 2]", "list<i64>", Beside::Rival),
        (
            "T",
            "tuple<f64, i64>",
            "(1, x)",
            "tuple<i64, i64>",
            Beside::Rival,
        ),
        ("T", "f64", "1", "i64", Beside::Rival),
        ("T", "i64", "x", "i64", Beside::Tie),
        ("T", "i64?", "x", "i64", Beside::Rival),
        ("T", "i64", "maybe", "i64?", Beside::Rival),
        ("T", "any", "x", "i64", Beside::Rival),
        ("T", "list<i64>", "pair", "list<i64, 2>", Beside::Rival),
        ("T", "list<i64, 2>", "pair", "list<i64, 2>", Beside::Tie),
    ]
    .into_iter()
    .enumerate()
    {
        let generic = if public == "T" { "<T>" } else { "" };
        let parameter = if parameter.is_empty() {
            public
        } else {
            parameter
        };
        text += &format!(
            "export operator take{index}{generic}(value: {public}) -> i64
impl const fn take{index}(value: {parameter}) -> i64 => 1
export const fn use{index}(k: str, x: i64, pair: list<i64, 2>, maybe: i64?) -> i64 =>
    take{index}({given})
"
        );
        rivals.push(format!(
            "use lib::{{take{index}}}\nimpl const fn take{index}(value: {rival}) -> i64 => 0"
        ));
        let open = beside == Beside::Rival;
        cases.push(case(
            format!("take{index}({given})"),
            open,
            beside,
            parameter,
        ));
    }
    // Imports come first in a module (UNIT-5).
    let (uses, impls): (Vec<_>, Vec<_>) = rivals
        .iter()
        .flat_map(|rival| rival.lines())
        .partition(|line| line.starts_with("use"));
    judged(&text, &[uses, impls].concat().join("\n"), &cases);
}

/// CORE-11: a generic candidate and a lifted one are outranked. A private
/// operator, a test's call and a documentation example's are not asked.
#[test]
fn candidates_and_owners() {
    let text = "module lib
export operator any_of<T>(value: T) -> i64
impl const fn any_of<T>(value: T) -> i64 => 1
export operator lifted<T>(value: T) -> i64
impl const fn lifted(value: i64) -> i64 => 1
operator hidden<T>(value: T) -> i64
impl const fn hidden<T>(value: T) -> i64 => 1
export const fn one(x: i64) -> i64 => any_of(x)
export fn two(x: i64) -> i64 => lifted(x)
export const fn three(x: i64) -> i64 => hidden(x)
test not_asked { assert any_of(\"a\") == 1 }
";
    let rows: Vec<_> = open_calls(text)
        .iter()
        .map(|open| (written(text, &open.call), open.finding))
        .collect();
    let [(one, Finding::Open(generic)), (two, Finding::Open(phase))] = rows.as_slice() else {
        panic!("{rows:?}");
    };
    assert_eq!((*one, *two), ("any_of(x)", "lifted(x)"));
    assert!(generic.contains("GEN-5n"), "{generic}");
    assert!(phase.contains("GEN-5o"), "{phase}");
}

/// GEN-7, GEN-16, GEN-7b: a generic body. A call its `requires` states is
/// closed (way 4), one a membership admits is judged for each type, and one
/// that leans on neither as in any other body.
#[test]
fn generic_bodies() {
    let text = "module lib
export operator take<T>(value: T) -> i64
impl const fn take(value: i64) -> i64 => 1
impl const fn take(value: f64) -> i64 => 2
export operator wide<T>(value: T) -> i64
impl const fn wide(value: i64) -> i64 => 1
impl const fn wide(value: f64?) -> i64 => 2
export const fn stated<T>(a: T) -> i64 requires take(T) -> i64 => take(a)
export const fn listed<T>(b: T) -> i64 requires T in {i64, f64} => take(b)
export const fn widened<T>(c: T) -> i64 requires T in {i64, f64} => wide(c)
export const fn plain<T>(value: T, d: i64) -> i64 => take(d)
";
    let rows: Vec<_> = open_calls(text)
        .into_iter()
        .map(|open| (written(text, &open.call), open.finding, open.selected))
        .collect();
    let [(call, Finding::Open(_), Some(selected))] = rows.as_slice() else {
        panic!("{rows:?}");
    };
    assert_eq!(*call, "wide(c)");
    // The case that is not closed is the one shown.
    assert_eq!(selected.parameters[0].arguments[0].ty.to_string(), "f64");
    let calls = every_call(&[("lib.hgl", text)]);
    let bases: Vec<_> = calls
        .iter()
        .map(|call| (call.basis, call.members.len()))
        .collect();
    assert_eq!(
        bases,
        [
            (Some(Basis::Stated), 0),
            (Some(Basis::Listed), 2),
            (Some(Basis::Listed), 2),
            (None, 0)
        ]
    );
}

/// FN-19, GEN-10: a spread's entries are of one type in every instance, and
/// only their number differs. A candidate for one number is another case.
#[test]
fn a_spread_of_one_type_is_judged_for_each_length() {
    let library = |parameter: &str, second: &str| {
        format!(
            "module lib
export operator place<...As>(parts: ...As) -> i64
impl const fn place(parts: ...str) -> i64 => 1
{second}
operator text_of<T>(value: T) -> str
impl const fn text_of<T>(value: T) -> str => \"\"
export const fn use_it<...Ts>(values: tuple<...Ts>, rest: ...{parameter}) -> i64 =>
    place(...{{for i in arg_keys(Ts): text_of(values[i])}})
export const fn on(rest: ...{parameter}) -> i64 => place(...rest)
"
        )
    };
    let rows = |text: &str| -> Vec<(String, bool)> {
        open_calls(text)
            .iter()
            .map(|open| {
                (
                    written(text, &open.call).to_string(),
                    matches!(open.finding, Finding::Open(_)),
                )
            })
            .collect()
    };
    assert_eq!(rows(&library("str", "")), []);
    // Two entries select a candidate that widens them.
    let pair = "impl const fn place(parts: ...any{2}) -> i64 => 2";
    assert_eq!(rows(&library("str", pair)), []);
    assert_eq!(
        rows(&library("i64", pair)),
        [("place(...rest)".to_string(), true)]
    );
}

/// CTRL-16, GEN-17: `arg == key` that selects the branch of a pass is a
/// constant expression, and no candidate. As a value it is a call, whose key
/// is an `i64` or a `str`.
#[test]
fn a_pack_key_compared() {
    let library = |entry: &str| {
        format!(
            "module lib
const fn each_of<...Ps, const key: str = \"key\">(rest: ...{{Ps}}) -> i64 => 1
const fn told<T>(value: T) -> i64 => 1
export const fn use_it<...Ps, const key: str = \"key\">(args: ...{{Ps}}) -> i64 =>
    each_of(...{{for arg in arg_keys(Ps): {entry}}})
"
        )
    };
    let branch = library("if arg == key { 1 } else { told(args[arg]) }");
    assert_eq!(open_calls(&branch), []);
    let calls = every_call(&[("lib.hgl", &branch)]);
    let compared = calls
        .iter()
        .find(|call| call.operator.name == "eq_")
        .unwrap();
    assert_eq!(compared.basis, Some(Basis::Constant));
    // A rival changes nothing: the instance has the same branches.
    let value = library("told(arg == key)");
    let open = open_calls(&value);
    assert_eq!(open.len(), 1, "{open:?}");
    assert_eq!(written(&value, &open[0].call), "arg == key");
    assert!(matches!(open[0].finding, Finding::Open(_)), "{open:?}");
}

/// GEN-9: an identity is read for each domain of its clause, so its call is
/// judged for each: closed for `i64`, and open for `f64`, whose candidate
/// widens the operand.
#[test]
fn an_identity_is_judged_for_each_domain() {
    let library = |domains: &str| {
        format!(
            "module lib
export operator unit_of<T>(by: str) -> T
impl const fn unit_of(by: str) -> i64 => 0
impl const fn unit_of(by: any) -> f64 => 0.0
export operator merged<T>(x: T, y: T) -> T
    properties<{domains}> {{ identity = unit_of(\"0\") }}
"
        )
    };
    assert_eq!(open_calls(&library("i64")), []);
    for domains in ["f64", "f64, i64", "i64, f64"] {
        let open = open_calls(&library(domains));
        assert_eq!(open.len(), 1, "{open:?}");
        assert!(matches!(open[0].finding, Finding::Open(_)), "{open:?}");
        assert_eq!(open[0].call.operator.name, "unit_of");
    }
}

/// EXPR-6, EXPR-33, FN-17, FN-20, TYPE-7, UNIT-8: the calls that no
/// operator's name or no body shows.
#[test]
fn calls_with_no_name_or_no_body() {
    let text = "module lib
export operator plus_one<T>(value: T) -> i64
impl const fn plus_one<T>(value: T) -> i64 => 1
export struct Money { amount: i64 }
export operator add_money<T>(value: T) -> i64
export const fn grow<T>(a: T, b: T) -> T requires add_(T, T) -> T {
    var total = a
    total += b
    return total
}
export enum Side { buy = plus_one(1), sell = 7 }
export const fn scaled<const n: i64 = plus_one(2)>(x: i64) -> i64 => x
export fn checked(const n: i64, x: i64) -> i64
    expect plus_one(n) > 0 raises \"numeric.out_of_range\"
{
    when { return x }
}
const fn apply(f: const fn(i64) -> i64) -> i64 => f(3)
export const fn given() -> i64 => apply(plus_one)
export fn members(a: i64, b: i64) -> set<i64> => {a, b}
export fn entries(k: str, v: i64) -> dict<str, i64> => {k: v}
export const fn plain_members(a: i64, b: i64) -> set<i64> => {a, b}
";
    let open = open_calls(text);
    let rows: Vec<_> = open
        .iter()
        .map(|open| {
            assert!(matches!(open.finding, Finding::Open(_)), "{open:?}");
            (written(text, &open.call), open.call.operator.name.as_str())
        })
        .collect();
    let expected = [
        ("plus_one(1)", "plus_one"),
        ("plus_one(2)", "plus_one"),
        ("plus_one(n)", "plus_one"),
        ("plus_one(n) > 0", "gt_"),
        ("plus_one", "plus_one"),
        ("{a, b}", "make_set_"),
        ("{k: v}", "make_dict_"),
    ];
    assert_eq!(rows, expected);
    let calls = every_call(&[("lib.hgl", text)]);
    let compound = calls
        .iter()
        .find(|call| written(text, call) == "total += b");
    assert_eq!(compound.map(|call| call.basis), Some(Some(Basis::Stated)));
}

/// Core itself: each call its typed bodies make of a candidate, or of a
/// requirement, has a record, so no form of call is missed.
#[test]
fn every_call_of_core_has_a_record() {
    let mut sources = SourceMap::new();
    let mut diagnostics = Diagnostics::new();
    let mut files = crate::common::with_core(&mut sources, "module m\n", &mut diagnostics);
    for file in &mut files {
        file.compiler_supplied = false;
    }
    let (program, calls) = analyse_every_call(&files, &mut diagnostics);
    let known: std::collections::HashSet<_> = calls
        .iter()
        .map(|call| (call.call.file, call.call.span.start, call.call.span.end))
        .collect();
    let mut seen = 0;
    for module in &program.modules {
        for (declaration, body) in module.declarations.iter().zip(&module.bodies) {
            let Some(body) = body.as_ref().filter(|_| declaration.test_owner.is_none()) else {
                continue;
            };
            walk_statements(&body.statements, &mut |value| {
                if let ExprKind::Call { callee, .. } = &value.kind
                    && matches!(callee, Callee::Candidate { .. } | Callee::Required { .. })
                {
                    seen += 1;
                    let place = (value.at.file, value.at.span.start, value.at.span.end);
                    let file = sources.file(value.at.file);
                    assert!(
                        known.contains(&place),
                        "{}:{}: no record",
                        file.name(),
                        file.line_col(value.at.span.start)
                    );
                }
            });
        }
    }
    assert!(seen > 200, "{seen}");
}
