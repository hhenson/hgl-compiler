//! CORE-11: which calls of a library's bodies a program could redirect.
//! Each answer is held against the compiler itself: the library is analysed
//! again beside a program that declares the rival candidate, and the call
//! selects it exactly where it is said to be open. The first fourteen are
//! the calls core's `check_core_bodies.py` answered wrongly (#3721).

use hgl_analyser::hir::{Callee, ExprKind, walk_statements};
use hgl_analyser::open_calls::{Finding, OpenCall};
use hgl_analyser::selections::{Basis, Call, Origin, Outcome};
use hgl_analyser::{analyse_every_call, analyse_open_calls, analyse_with};
use hgl_diagnostics::{Diagnostics, Severity};
use hgl_source::SourceMap;

use crate::common::{KEPT, beside_ordinary, files_with_core};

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

/// Every call written in the first of `files`, and the errors of the program.
fn every_call(files: &[(&str, &str)]) -> (Vec<Call>, Vec<String>) {
    let parsed = files_with_core(&mut SourceMap::new(), files, &mut Diagnostics::new());
    let mut diagnostics = Diagnostics::new();
    let (_, mut calls) = analyse_every_call(&parsed, &KEPT, &mut diagnostics);
    calls.retain(|call| call.call.file == parsed[0].file);
    let errors = diagnostics
        .as_slice()
        .iter()
        .filter(|found| found.severity == Severity::Error)
        .map(|found| found.code.as_str().to_string())
        .collect();
    (calls, errors)
}

/// The open and undecided calls of `files`, and their diagnostics, which are
/// those of the ordinary analysis, as the typed bodies are.
fn listed(files: &[(&str, &str)]) -> (Vec<OpenCall>, Diagnostics) {
    let mut diagnostics = Diagnostics::new();
    let files = files_with_core(&mut SourceMap::new(), files, &mut diagnostics);
    let (_, calls) = beside_ordinary(
        &mut diagnostics,
        |diagnostics| analyse_with(&files, &KEPT, diagnostics),
        |diagnostics| analyse_open_calls(&files, &KEPT, diagnostics),
    );
    (calls, diagnostics)
}

/// The open and undecided calls of the library `text`, which has no error.
fn open_calls(text: &str) -> Vec<OpenCall> {
    let (calls, diagnostics) = listed(&[("lib.hgl", text)]);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    calls
}

fn written<'t>(text: &'t str, call: &Call) -> &'t str {
    &text[call.call.span.start as usize..call.call.span.end as usize]
}

/// Each call of the library `text` that is not closed, and whether it is
/// open. The others are undecided.
fn rows(text: &str) -> Vec<(String, bool)> {
    open_calls(text)
        .iter()
        .map(|open| {
            let is_open = matches!(open.finding, Finding::Open(_));
            (written(text, &open.call).to_string(), is_open)
        })
        .collect()
}

fn is_open(call: &str) -> (String, bool) {
    (call.to_string(), true)
}

fn is_undecided(call: &str) -> (String, bool) {
    (call.to_string(), false)
}

/// The decision for a call, or for each of its cases.
fn outcomes(call: &Call) -> Vec<Outcome> {
    match call.members.as_slice() {
        [] => vec![call.outcome.clone()],
        members => members.iter().map(|case| case.outcome.clone()).collect(),
    }
}

/// Holds the answer for each of `cases`, calls of the library `text`,
/// against what the call selects beside a program with the `rivals`. That
/// program has no error, but for the one of each case that ties: cases that
/// tie are therefore given apart from the others.
fn judged(text: &str, rivals: &str, cases: &[Case<'_>]) {
    let open = open_calls(text);
    let program = format!("module app\n{rivals}\n");
    let (alone, errors) = every_call(&[("lib.hgl", text)]);
    assert_eq!(errors, [""; 0]);
    let (beside, errors) = every_call(&[("lib.hgl", text), ("app.hgl", &program)]);
    let ties = cases.iter().filter(|case| case.beside == Beside::Tie);
    let ties = vec!["operator.ambiguous"; ties.count()];
    assert!(
        ties.is_empty() || ties.len() == cases.len(),
        "give ties apart"
    );
    assert_eq!(errors, ties, "{program}");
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
        let outcomes = |calls: &[Call]| {
            let mut found = calls.iter().filter(|other| written(text, other) == call);
            let outcomes = found.next().map(outcomes);
            assert!(found.next().is_none(), "{what}: written more than once");
            outcomes.unwrap_or_else(|| panic!("{what}: no record"))
        };
        let (before, after) = (outcomes(&alone), outcomes(&beside));
        assert_eq!(before.len(), after.len(), "{what}");
        let now = before
            .iter()
            .zip(&after)
            .fold(Beside::Same, |now, pair| match pair {
                (Outcome::Selected(_), Outcome::Selected(after))
                    if after.candidate.identity.module == "app" =>
                {
                    Beside::Rival
                }
                (Outcome::Selected(before), Outcome::Selected(after)) => {
                    assert_eq!(before.candidate, after.candidate, "{what}");
                    now
                }
                (Outcome::Selected(_), Outcome::Rejected { code, .. }) => {
                    assert_eq!(*code, "operator.ambiguous", "{what}");
                    Beside::Tie
                }
                (before, after) => panic!("{what}: {before:?}, {after:?}"),
            });
        assert_eq!(now, *selects, "{what}");
    }
}

/// CORE-11, GEN-5m.1, FN-17: the callback's first reading need not
/// have a type, even though its body gives a value.
#[test]
fn a_rival_keeps_the_anonymous_result() {
    judged(
        "module lib
export operator visit<T, R>(f: const fn(T) -> R, a: T) -> i64
impl const fn visit(f: const fn(i64), a: i64) -> i64 => 1
export const fn drop_it() -> i64 => visit(fn(v) => v + 1, 10)
export operator run_cb<F>(f: F) -> i64
impl const fn run_cb(f: const fn(i64)) -> i64 => 1
export const fn drop_open() -> i64 => run_cb(fn(v) => v + 1)
export const fn no_result() -> i64 => run_cb(fn(v) { let x = v })
",
        "use lib::{visit, run_cb}
impl const fn visit(f: const fn(i64) -> i64, a: i64) -> i64 => f(a)
impl const fn run_cb(f: const fn(i64) -> i64) -> i64 => f(10)",
        &[
            case("visit(fn(v) => v + 1, 10)", true, Beside::Rival, "literal"),
            case("run_cb(fn(v) => v + 1)", true, Beside::Rival, "open slot"),
            case(
                "run_cb(fn(v) { let x = v })",
                false,
                Beside::Same,
                "no result",
            ),
        ],
    );
}

/// CORE-11, GEN-5m.2: only the rival declares the shared variable.
#[test]
fn a_rival_takes_the_supplied_callback_input() {
    judged(
        "module lib
export operator shared<R, F>(f: const fn(F) -> i64, x: R) -> i64
impl const fn shared(f: const fn(i64?) -> i64, x: i64) -> i64 => f(x)
export const fn widen(x: i64) -> i64 => shared(fn(v) => 3, x)
const fn generic<T>(v: T) -> i64 => 3
export const fn infer(x: i64) -> i64 => shared(generic, x)
operator answer<T>(v: T) -> i64
impl const fn answer<T>(v: T) -> i64 => 3
export const fn choose(x: i64) -> i64 => shared(answer, x)
const fn fixed(v: i64?) -> i64 => 3
export const fn keep(x: i64) -> i64 => shared(fixed, x)
",
        "use lib::{shared}
impl const fn shared<R>(f: const fn(R) -> i64, x: R) -> i64 => 0",
        &[
            case("shared(fn(v) => 3, x)", true, Beside::Rival, "inferred"),
            case(
                "shared(generic, x)",
                true,
                Beside::Rival,
                "generic function",
            ),
            case("shared(answer, x)", true, Beside::Rival, "bare operator"),
            case("shared(fixed, x)", false, Beside::Same, "fixed input"),
        ],
    );
}

/// CORE-11, GEN-5m.2: a rival can bind the callback input inside a
/// collection, repeat it in two slots or use it as the result.
#[test]
fn a_rival_shares_callback_types() {
    judged(
        "module lib
export operator map_list<R, F>(f: const fn(F) -> i64, xs: list<R>) -> i64
impl const fn map_list(f: const fn(i64?) -> i64, xs: list<i64>) -> i64 => 1
export const fn mapped(xs: list<i64>) -> i64 => map_list(fn(v) => 3, xs)
export operator pair<R, F>(f: const fn(F, F) -> i64, x: R) -> i64
impl const fn pair(f: const fn(i64?, i64?) -> i64, x: i64) -> i64 => 1
const fn same<T>(a: T, b: T) -> i64 => 3
export const fn paired(x: i64) -> i64 => pair(same, x)
export operator shared<R, F>(f: const fn(F) -> F, x: R) -> i64
impl const fn shared(f: const fn(i64?) -> i64?, x: i64) -> i64 => 1
const fn id<T>(v: T) -> T => v
export const fn identity(x: i64) -> i64 => shared(id, x)
export operator wrap<R, F>(f: const fn(F) -> list<F, 1>, x: R) -> i64
impl const fn wrap(f: const fn(i64?) -> list<i64?, 1>, x: i64) -> i64 => 1
export const fn wrapped(x: i64) -> i64 => wrap(fn(v) => [v], x)
",
        "use lib::{map_list, pair, shared, wrap}
impl const fn map_list<R>(f: const fn(R) -> i64, xs: list<R>) -> i64 => 0
impl const fn pair<R>(f: const fn(R, R) -> i64, x: R) -> i64 => 0
impl const fn shared<R>(f: const fn(R) -> R, x: R) -> i64 => 0
impl const fn wrap<R>(f: const fn(R) -> list<R, 1>, x: R) -> i64 => 0",
        &[
            case("map_list(fn(v) => 3, xs)", true, Beside::Rival, "element"),
            case("pair(same, x)", true, Beside::Rival, "two inputs"),
            case("shared(id, x)", true, Beside::Rival, "inferred result"),
            case("wrap(fn(v) => [v], x)", true, Beside::Rival, "list result"),
        ],
    );
}

/// CORE-11, GEN-5l.2, GEN-5l.6, TYPE-7: compare the contextual
/// member in the entry where the candidate places it.
#[test]
fn a_rival_takes_a_member_without_nullable_widening() {
    for (ty, value) in [
        ("list<Color, 1>", "[.red]"),
        ("tuple<Color, i64>", "(.red, 1)"),
        // TYPE-14: the tuple can contain a nullable member, but the
        // set element itself must be non-nullable.
        ("set<tuple<Color, i64>>", "{(.red, 1),}"),
        ("dict<str, Color>", r#"{"k": .red}"#),
        ("list<Color, 1>", "[if flag { .red } else { .green }]"),
    ] {
        let nullable = ty.replace("Color", "Color?");
        let call = format!("shade({value})");
        judged(
            &format!(
                "module lib
export enum Color {{ red, green }}
export operator shade<T>(value: T) -> i64
impl const fn shade(value: {nullable}) -> i64 => 1
export const fn paint(flag: bool) -> i64 => {call}
"
            ),
            &format!("use lib::{{Color, shade}}\nimpl const fn shade(value: {ty}) -> i64 => 2"),
            &[case(call, true, Beside::Rival, ty)],
        );
    }
}

/// TYPE-7, GEN-5l.6: either enum gives the member an exact type.
#[test]
fn different_enums_tie_for_an_exact_member() {
    judged(
        "module lib
export enum Color { red, green }
export operator shade<T>(value: T) -> i64
impl const fn shade(value: list<Color, 1>) -> i64 => 1
impl const fn shade(value: set<Color>) -> i64 => 1
export const fn paint() -> i64 => shade([.red])
export const fn paint_set() -> i64 => shade({.red,})
",
        "use lib::{shade}
export enum Light { red, amber }
impl const fn shade(value: list<Light, 1>) -> i64 => 2
impl const fn shade(value: set<Light>) -> i64 => 2",
        &[
            case("shade([.red])", false, Beside::Tie, "two exact enums"),
            case("shade({.red,})", false, Beside::Tie, "two exact sets"),
        ],
    );
}

/// CTRL-10, TYPE-7, GEN-5l.6: the conditional already supplies the
/// nullable type. Either enum can supply the member without widening.
#[test]
fn nullable_member_conditionals_are_exact() {
    judged(
        "module lib
export enum Color { red, green }
export operator shade<T>(value: T) -> i64
impl const fn shade(value: list<Color?, 1>) -> i64 => 1
export const fn explicit(flag: bool) -> i64 => shade([if flag { .red } else { null }])
export const fn first(flag: bool) -> i64 => shade([if flag { null } else { .green }])
export const fn implicit(flag: bool) -> i64 => shade([if flag { .red }])
",
        "use lib::{shade}
export enum Light { red, amber, green }
impl const fn shade(value: list<Light?, 1>) -> i64 => 2",
        &[
            case(
                "shade([if flag { .red } else { null }])",
                false,
                Beside::Tie,
                "null branch",
            ),
            case(
                "shade([if flag { null } else { .green }])",
                false,
                Beside::Tie,
                "null first",
            ),
            case("shade([if flag { .red }])", false, Beside::Tie, "no else"),
        ],
    );
}

/// CTRL-10, GEN-5l: a conditional of lists compares the outer list
/// at R5. It does not compare the entries inside the branches.
#[test]
fn conditional_lists_tie_at_the_same_extent() {
    judged(
        "module lib
export enum Color { red, green }
export operator shade<T>(value: T) -> i64
impl const fn shade(value: list<Color?, 1>) -> i64 => 1
export const fn paint(flag: bool) -> i64 => shade(if flag { [.red] } else { [.green] })
",
        "use lib::{Color, shade}
impl const fn shade(value: list<Color, 1>) -> i64 => 2",
        &[case(
            "shade(if flag { [.red] } else { [.green] })",
            false,
            Beside::Tie,
            "conditional of aggregates",
        )],
    );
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
    let (_, diagnostics) = listed(&[("lib.hgl", text)]);
    assert!(diagnostics.has_errors(), "`wrong` is rejected");
}

/// EXPR-34, GEN-7: the test `x is Square` waits for the spread's instance,
/// which rejects it. A case tried for the list reads the test too, and
/// leaves the declaration's judgement of it as it was.
#[test]
fn a_case_leaves_the_program_as_it_was() {
    let text = "module lib
abstract struct Shape { name: str }
struct Round : Shape { radius: f64 }
struct Square : Shape { side: f64 }
export operator place<...As>(held: bool, parts: ...As) -> i64
impl const fn place(held: bool, parts: ...i64) -> i64 => 1
const fn wrapped<T>(value: T, x: Round, rest: ...i64{1}) -> i64 =>
    place(x is Square, ...rest)
export const fn use_it(x: Round) -> i64 => wrapped(true, x, 1)
";
    let (_, diagnostics) = listed(&[("lib.hgl", text)]);
    let errors: Vec<_> = (diagnostics.as_slice().iter())
        .map(|found| (found.code.as_str(), found.rule))
        .collect();
    assert_eq!(errors, [("type.mismatch", Some("EXPR-34"))]);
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
        "use lib::{snk}\nimpl const fn snk(x: i64) -> i64 => 0",
        &[
            open("snk(b)"),
            open("snk(xs[0])"),
            open("snk(t[0])"),
            open("snk(same(src(1)))"),
            open("snk(x)"),
            open("snk(one(a))"),
            open("snk(1)"),
        ],
    );
    judged(
        text,
        "use lib::{live, told}
impl fn live(x: i64) -> i64 { when { return 0 } }
impl const fn told(o: CmpResult) -> str => \"\"",
        &[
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
    // Those that select, and those that tie.
    let mut programs = [(Vec::new(), Vec::new()), (Vec::new(), Vec::new())];
    for (index, (public, parameter, given, rival, beside)) in [
        (
            "T",
            "list<tuple<str, i64>>",
            "[k: x]",
            "list<tuple<str, i64>, 1>",
            Beside::Rival,
        ),
        (
            "T",
            "dict<str, tuple<list<i64>, i64>>",
            "[\"k\": ([x], 1)]",
            "dict<str, tuple<list<i64, 1>, i64>>",
            Beside::Rival,
        ),
        (
            "dict<str, i64>",
            "",
            "[k: x]",
            // GEN-6b: no other type is allowed here.
            "any",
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
        let (rivals, cases) = &mut programs[usize::from(beside == Beside::Tie)];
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
    for (rivals, cases) in &programs {
        // Imports come first in a module (UNIT-5).
        let (uses, impls): (Vec<_>, Vec<_>) = rivals
            .iter()
            .flat_map(|rival| rival.lines())
            .partition(|line| line.starts_with("use"));
        judged(&text, &[uses, impls].concat().join("\n"), cases);
    }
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

/// FN-6, FN-19: an entry of a graph's pack is a connection, as one a pass
/// reads from it is. One whose category only an instance settles is not
/// taken for a value.
#[test]
fn a_spread_entry_keeps_its_category() {
    let library = |body: &str| {
        format!(
            "module lib
export operator lifted<T>(value: T) -> i64
impl const fn lifted(value: i64) -> i64 => 1
operator either<T>(const x: T) -> i64
impl const fn either<T>(const x: T) -> i64 requires T != i64 => 5
impl fn either<T>(const x: T) -> i64 requires T == i64 {{ yield 0us: 10 }}
export {body}
"
        )
    };
    let two = library("fn two(xs: ...i64{1}) -> i64 => lifted(...xs)");
    let open = open_calls(&two);
    assert_eq!(rows(&two), [is_open("lifted(...xs)")]);
    assert!(
        matches!(open[0].finding, Finding::Open(reason) if reason.contains("GEN-5o")),
        "{open:?}"
    );
    let value = library("const fn two(xs: ...i64{1}) -> i64 => lifted(...xs)");
    assert_eq!(rows(&value), []);
    let computed = library(
        "fn two<...Ts>(const y: tuple<...Ts>) -> i64 =>
    lifted(...{for i in arg_keys(Ts): either(y[i])})",
    );
    assert_eq!(
        rows(&computed),
        [is_undecided(
            "lifted(...{for i in arg_keys(Ts): either(y[i])})"
        )]
    );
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
    let open = open_calls(text);
    let rows: Vec<_> = open
        .iter()
        .map(|open| (written(text, &open.call), open.finding, open.selected()))
        .collect();
    let [(call, Finding::Open(_), Some(selected))] = rows.as_slice() else {
        panic!("{rows:?}");
    };
    assert_eq!(*call, "wide(c)");
    // The case that is not closed is the one shown.
    assert_eq!(selected.parameters[0].arguments[0].ty.to_string(), "f64");
    let (calls, _) = every_call(&[("lib.hgl", text)]);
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
    assert_eq!(rows(&library("str", "")), []);
    // Two entries select a candidate that widens them.
    let pair = "impl const fn place(parts: ...any{2}) -> i64 => 2";
    assert_eq!(rows(&library("str", pair)), []);
    assert_eq!(rows(&library("i64", pair)), [is_open("place(...rest)")]);
    // One entry is all an instance has, and `any` takes two.
    let one = "impl const fn place(parts: ...i64{1}) -> i64 => 3\n";
    let bounded = library("i64{1}", &format!("{one}{pair}"));
    assert_eq!(rows(&bounded), []);
    // An argument written before the spread is an entry too.
    let after = bounded.replace("place(...rest)", "place(1, ...rest)");
    assert_eq!(rows(&after), [is_open("place(1, ...rest)")]);
    // A length is tried because a candidate starts at it, however long.
    let twenty = "impl const fn place(parts: ...any{20}) -> i64 => 2";
    let unbounded = library("i64{1:*}", &format!("{one}{twenty}"));
    assert_eq!(rows(&unbounded), [is_open("place(...rest)")]);
}

/// A library whose `place` takes numbers as they are in packs of `exact`
/// bounds, and widened in others, with the function `body`.
fn placing(configuration: [&str; 2], exact: &[&str], widened: &str, body: &str) -> String {
    let [public, own] = configuration;
    let pack = |ty: &str, bounds: &str| {
        format!("impl const fn place{own}(parts: ...{ty}{{{bounds}}}) -> i64 => 1\n")
    };
    let exact: String = exact.iter().map(|bounds| pack("i64", bounds)).collect();
    let widened = pack("any", widened);
    format!(
        "module lib
export operator place{public}<...As>(parts: ...As) -> i64
{exact}{widened}export const fn on{body}
"
    )
}

/// FN-18, EXPR-10: configuration takes no position, so three entries reach
/// the pack of three.
#[test]
fn a_spread_fills_no_configuration() {
    let text = "module lib
export operator place<...As>{tag: i64 = 0}(parts: ...As) -> i64
impl const fn place{tag: i64}(parts: ...i64{1:2}) -> i64 => 1
impl const fn place{tag: i64}(parts: ...any{3}) -> i64 => 1
export const fn on(rest: ...i64{2:3}) -> i64 => place(...rest)
";
    assert_eq!(rows(text), [is_open("place(...rest)")]);
    // Two entries at most: no instance has the third.
    let two = text.replace("i64{2:3}", "i64{1:2}");
    assert_eq!(rows(&two), []);
}

/// FN-19: a pack spread twice has one length, so its entries are an even
/// number; two packs have each their own.
#[test]
fn a_pack_spread_twice_has_one_length() {
    let library = |body: &str| placing(["", ""], &["2", "4"], "3", body);
    let twice = "(rest: ...i64{1:2}) -> i64 => place(...rest, ...rest)";
    assert_eq!(rows(&library(twice)), []);
    let after = "(rest: ...i64{1:2}) -> i64 => place(1, ...rest, ...rest)";
    assert_eq!(
        rows(&library(&after.replace("1:2", "1"))),
        [is_open("place(1, ...rest, ...rest)")]
    );
}

/// GEN-10: a candidate's bound near the largest number is past every length
/// of a short pack. An unbounded one may reach it, which is left undecided.
#[test]
fn a_bound_past_every_length_is_no_case() {
    let library = |bounds: &str| {
        format!(
            "module lib
export operator place<...As>(first: i64, parts: ...As) -> i64
impl const fn place(first: i64, parts: ...i64{{0:9223372036854775806}}) -> i64 => 1
export const fn on(rest: ...i64{{{bounds}}}) -> i64 => place(...rest)
"
        )
    };
    assert_eq!(rows(&library("1:3")), []);
    assert_eq!(rows(&library("1:*")), [is_undecided("place(...rest)")]);
}

/// CORE-11: a range of lengths that is not tried leaves the ones that are.
/// One entry is widened, so the call is open whatever the largest pack is.
#[test]
fn an_untried_length_hides_no_open_one() {
    let library = |one: &str| {
        format!(
            "module lib
export operator place<...As>(parts: ...As) -> i64
impl const fn place(parts: ...{one}{{1}}) -> i64 => 1
impl const fn place(parts: ...i64{{2:9223372036854775806}}) -> i64 => 1
export const fn on(rest: ...i64{{1:*}}) -> i64 => place(...rest)
"
        )
    };
    assert_eq!(rows(&library("any")), [is_open("place(...rest)")]);
    assert_eq!(rows(&library("i64")), [is_undecided("place(...rest)")]);
}

/// GEN-6, GEN-10a: a candidate's pack can be bounded by its operator, and a
/// type pack by a `requires`. A length that these may exclude shows no open
/// call, but a closed one where every length is closed.
#[test]
fn a_length_that_may_not_occur_is_undecided() {
    let library = |requires: &str| {
        format!(
            "module lib
export operator place<...As>(parts: ...As) -> i64
impl const fn place(parts: ...i64{{1}}) -> i64 => 1
impl const fn place(parts: ...any{{2}}) -> i64 => 1
export const fn on<...Ts>(values: tuple<...Ts>) -> i64
    requires {requires} => place(...{{for i in arg_keys(Ts): 1}})
"
        )
    };
    let call = "place(...{for i in arg_keys(Ts): 1})";
    assert_eq!(
        rows(&library("any k in arg_keys(Ts) { Ts[k] == i64 }")),
        [is_undecided(call)]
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
    let (calls, _) = every_call(&[("lib.hgl", &branch)]);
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

/// CTRL-16, GEN-17: each pass has the kinds of key of its own pack. A number
/// and a name are never equal, so two numbers alone are compared here.
#[test]
fn keys_of_two_passes_are_compared() {
    let library = |second: &str| {
        format!(
            "module lib
const fn each_of<...Ps>(rest: ...Ps) -> i64 => 1
const fn told<T>(value: T) -> i64 => 1
export const fn use_it<...Ts, ...Ps>(values: tuple<...Ts>, args: ...{second}) -> i64 {{
    var out = 0
    for i in arg_keys(Ts) {{ for j in arg_keys(Ps) {{ out = told(i == j) }} }}
    return out
}}
"
        )
    };
    assert_eq!(rows(&library("{Ps}")), []);
    assert_eq!(rows(&library("Ps")), []);
    let names = library("{Ps}").replace("i in arg_keys(Ts)", "i in arg_keys(Ps)");
    assert_eq!(rows(&names), [is_open("i == j")]);
}

/// GEN-7b, GEN-17: a case asks for the member's type that it is tried with.
#[test]
fn a_reflected_member_is_named_in_the_request() {
    let text = "module lib
const KEY: str = \"item\"
export operator wide<T>(value: T) -> T
impl const fn wide(value: i64) -> i64 => value
impl const fn wide(value: f64?) -> f64 => 1.0
export const fn use_it<...Ps>(f: const fn(...{Ps}) -> i64, a: Ps[KEY]) -> Ps[KEY]
    requires Ps[KEY] in {i64, f64} => wide(a)
";
    let open = open_calls(text);
    assert_eq!(rows(text), [is_open("wide(a)")]);
    let requested = open[0].case.requested.as_ref();
    assert_eq!(
        requested.map(|asked| asked.ty.to_string()),
        Some("f64".to_string())
    );
    let selected = open[0].selected().unwrap();
    assert_eq!(selected.parameters[0].arguments[0].ty.to_string(), "f64");
}

/// GEN-5o, FN-6: the entries of each spread keep their own category. One
/// connection prefers the temporal role, whatever the other spread gives;
/// where its pack can be empty, that is a case apart.
#[test]
fn spreads_of_two_categories_are_not_mixed() {
    let library = |bounds: &str, entry: &str| {
        format!(
            "module lib
export operator lifted<...As>(parts: ...As) -> i64
impl const fn lifted(parts: ...i64) -> i64 => 1
export operator live<...As>(parts: ...As) -> i64
impl fn live(parts: ...i64) -> i64 {{ when {{ return 1 }} }}
operator either<T>(const x: T) -> i64
impl const fn either<T>(const x: T) -> i64 requires T != i64 => 5
impl fn either<T>(const x: T) -> i64 requires T == i64 {{ yield 0us: 10 }}
export fn two<...Ts>(const y: tuple<...Ts>, const c: i64, xs: ...i64{{{bounds}}}) -> i64 {{
    let a = lifted(...xs, ...{{for i in arg_keys(Ts): {entry}}})
    return live(...xs, ...{{for i in arg_keys(Ts): {entry}}})
}}
"
        )
    };
    let call = |name: &str, entry: &str| {
        is_open(&format!(
            "{name}(...xs, ...{{for i in arg_keys(Ts): {entry}}})"
        ))
    };
    // Every length has the connection, so the temporal candidate is closed.
    for entry in ["c", "either(y[i])"] {
        assert_eq!(rows(&library("1", entry)), [call("lifted", entry)]);
    }
    // With no entry of `xs`, no operand is a connection.
    assert_eq!(
        rows(&library("0:1", "c")),
        [call("lifted", "c"), call("live", "c")]
    );
}

/// GEN-5o, FN-6: which spreads are empty matters only where it changes the
/// role. Sixteen passes, each of at most one entry, change nothing beside a
/// known connection, and one thing beside a pack of them that can be empty.
#[test]
fn many_optional_spreads_are_still_tried() {
    let library = |bounds: &str| {
        let each = |write: &dyn Fn(usize) -> String| (0..16).map(write).collect::<String>();
        let generics = each(&|i| format!("...T{i}{{0:1}}, "));
        let parameters = each(&|i| format!("const y{i}: tuple<...T{i}>, "));
        let spreads = each(&|i| format!(", ...{{for k in arg_keys(T{i}): c}}"));
        format!(
            "module lib
export operator lifted<...As>(parts: ...As) -> i64
impl const fn lifted(parts: ...i64) -> i64 => 1
export operator live<...As>(parts: ...As) -> i64
impl fn live(parts: ...i64) -> i64 {{ when {{ return 1 }} }}
export fn two<{generics}>({parameters}const c: i64, xs: ...i64{{{bounds}}}) -> i64 {{
    let a = lifted(...xs{spreads})
    return live(...xs{spreads})
}}
"
        )
    };
    // The operator of each open call, and how many entries its case has.
    let open = |bounds: &str| {
        let calls = open_calls(&library(bounds));
        let rows = calls.iter().map(|open| {
            assert!(matches!(open.finding, Finding::Open(_)), "{open:?}");
            let entries = open.selected().unwrap().parameters[0].arguments.len();
            (open.call.operator.name.clone(), entries)
        });
        rows.collect::<Vec<_>>()
    };
    assert_eq!(open("1"), [("lifted".to_string(), 1)]);
    // `live` is open with no connection, first with no entry at all.
    assert_eq!(
        open("0:1"),
        [("lifted".to_string(), 1), ("live".to_string(), 0)]
    );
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

/// EXPR-6, EXPR-33, COLL-7, FN-17, FN-20, TYPE-7, UNIT-8: the calls that no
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
    let (calls, _) = every_call(&[("lib.hgl", text)]);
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
    let (program, calls) = analyse_every_call(&files, &KEPT, &mut diagnostics);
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

/// GEN-5e, GEN-5l, GEN-8: a value option is ranked as an operand is.
#[test]
fn a_generic_option_is_judged_as_an_operand() {
    let text = "module lib
export operator paced(v: i64) -> i64
impl const fn paced<const step: i64?>(v: i64) -> i64 => v
export operator even(v: i64) -> i64
impl const fn even<const step: i64>(v: i64) -> i64 => v
export operator widened(v: i64) -> i64
impl const fn widened<const step: f64>(v: i64) -> i64 => v
export const fn one() -> i64 => paced{step: 1}(1)
export const fn two() -> i64 => even{step: 1}(1)
export const fn three() -> i64 => widened{step: 1}(1)
";
    judged(
        text,
        "use lib::{paced, widened}
impl const fn paced<const step: i64>(v: i64) -> i64 => 0
impl const fn widened<const step: i64>(v: i64) -> i64 => 0",
        &[
            case("paced{step: 1}(1)", true, Beside::Rival, "GEN-5l"),
            case("widened{step: 1}(1)", true, Beside::Rival, "GEN-5h"),
        ],
    );
    judged(
        text,
        "use lib::{even}\nimpl const fn even<const step: i64>(v: i64) -> i64 => 0",
        &[case("even{step: 1}(1)", false, Beside::Tie, "GEN-5c")],
    );
}

/// CTRL-12, GEN-7j: each pass over a struct's fields has its own call.
#[test]
fn each_field_pass_is_a_case() {
    let text = "module lib
export operator take<T>(value: T) -> i64
impl const fn take<T>(value: T) -> i64 => 1
impl const fn take(value: i64) -> i64 => 2
struct Row {
    a: str
    b: i64
}
export const fn total(row: Row) -> i64 {
    var out = 0
    for name, item in row { out = take(item) }
    return out
}
";
    judged(
        text,
        "use lib::{take}\nimpl const fn take(value: str) -> i64 => 0",
        &[case("take(item)", true, Beside::Rival, "the first pass")],
    );
    let guarded = "module lib
export operator take<T>(value: T) -> i64
impl const fn take<T>(value: T) -> i64 => 1
const FIRST: i64 = 0
struct Row {
    a: str
    b: i64
}
export const fn total<...Ps>(row: Row, rest: tuple<...Ps>) -> i64 {
    for name, item in row { if FIRST in arg_keys(Ps) { let y = take(\"x\") } }
    return 1
}
";
    assert_eq!(rows(guarded), [is_open("take(\"x\")")]);
}

/// EXPR-33: a literal's call is asked whether or not a program's candidate
/// is there to be selected.
#[test]
fn a_literal_is_asked_beside_another_candidate() {
    let text = "module lib
impl const fn make_set_(entries: ...str) -> set<str> => {\"a\",}
impl const fn make_dict_(entries: ...tuple<str, str>) -> dict<str, str> => {\"a\": \"b\"}
export fn members(a: i64, b: i64) -> set<i64> => {a, b}
export fn entries(k: i64, v: i64) -> dict<i64, i64> => {k: v}
";
    assert_eq!(rows(text), [is_open("{a, b}"), is_open("{k: v}")]);
}

/// FMT-5: a placeholder converts its argument by a call of `convert`.
#[test]
fn a_format_conversion_is_asked() {
    let text = "module lib
export const fn listed(xs: list<i64>) -> str => format(\"{}\", xs)
export const fn plain(count: i64) -> str => format(\"{}\", count)
";
    let open = open_calls(text);
    // Core's `format` is generic itself; its `convert` of an `i64` is not.
    let expected = [
        is_open("format(\"{}\", xs)"),
        is_open("xs"),
        is_open("format(\"{}\", count)"),
    ];
    assert_eq!(rows(text), expected);
    assert_eq!(open[1].call.origin, Origin::Implied("FMT-5"));
    judged(
        text,
        "impl const fn convert(value: list<i64>) -> str => \"\"",
        &[case("xs", true, Beside::Rival, "FMT-5")],
    );
}

/// GEN-17: the keys of a pack of positions are numbers. Compared with a
/// `str` constant one is never equal, and no candidate is called.
#[test]
fn a_position_is_compared_with_a_number_alone() {
    let library = |entry: &str| {
        format!(
            "module lib
const fn each_of<...Ps>(rest: ...Ps) -> i64 => 1
const fn told<T>(value: T) -> i64 => 1
export const fn use_it<...Ts>(values: tuple<...Ts>, k: str) -> i64 =>
    each_of(...{{for i in arg_keys(Ts): told({entry})}})
"
        )
    };
    assert_eq!(rows(&library("i == \"x\"")), []);
    assert_eq!(rows(&library("i == 1")), []);
    // No candidate takes a number and a `str` that is no constant.
    assert_eq!(rows(&library("i == k")), [is_undecided("i == k")]);
}

/// TYPE-5: the operator's struct is what the braces construct for every
/// candidate, so an equal one ties.
#[test]
fn a_struct_written_out_is_of_the_operators_type() {
    let text = "module lib
export struct Point { x: i64 }
export operator read_x(p: Point) -> i64
impl const fn read_x(p: Point) -> i64 => p.x
export const fn use_it() -> i64 => read_x({x: 10})
";
    judged(
        text,
        "use lib::{Point, read_x}\nimpl const fn read_x(p: Point) -> i64 => 0",
        &[case("read_x({x: 10})", false, Beside::Tie, "GEN-5c")],
    );
}

/// GEN-5o, FN-6: one operand that is a connection fixes the preferred role,
/// whatever an instance makes of another. With none it is undecided.
#[test]
fn a_known_connection_settles_the_role() {
    let text = "module lib
export operator both<T>(a: T, b: T) -> i64
impl fn both(a: i64, b: i64) -> i64 { when { return 1 } }
operator either<T>(const x: T) -> i64
impl const fn either<T>(const x: T) -> i64 requires T != i64 => 5
impl fn either<T>(const x: T) -> i64 requires T == i64 { yield 0us: 10 }
export fn known<X>(x: i64, const y: X) -> i64 requires X in {i64, str} => both(x, either(y))
";
    assert_eq!(rows(text), []);
    let neither = text.replace("both(x, either(y))", "both(either(y), either(y))");
    assert_eq!(rows(&neither), [is_undecided("both(either(y), either(y))")]);
}

/// UNIT-14: an application selects for itself, in its functions too.
#[test]
fn an_applications_functions_are_not_asked() {
    let library = "module lib
export operator take<T>(value: T) -> i64
impl const fn take<T>(value: T) -> i64 => 1
";
    let application = "application app
use lib::{take}
const fn inner(x: i64) -> i64 => take(x)
fn main() { debug_print(format(\"{}\", inner(1))) }
run main()
";
    let (open, diagnostics) = listed(&[("app.hgl", application), ("lib.hgl", library)]);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    assert_eq!(open, []);
}
