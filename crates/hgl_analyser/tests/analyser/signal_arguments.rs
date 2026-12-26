//! What is given to a `signal` input, and a `null` that leaves an input out:
//! a call's argument (TYPE-12, UNIT-8) and an eval's trace (TST-5).
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::module;

/// The functions each test calls: lines 2 to 26 of `m.hgl`.
const TARGETS: &str = "fn on_tick(tick: signal) -> bool { when modified(tick) { return true } }
fn on_opt(tick: signal?) -> bool { when modified(tick) { return true } }
fn on_def(tick: signal = null) -> bool { when modified(tick) { return true } }
fn on_pack(ticks: ...signal) -> bool { when { return true } }
fn opt_set{tick: signal?}(x: i64) -> bool { when valid(x) { return modified(tick) } }
fn def_set{tick: signal = null}(x: i64) -> bool { when valid(x) { return modified(tick) } }
fn serve<T>(x: T, tick: signal = null) -> bool { when valid(x) { return modified(tick) } }
fn sample(x: i64, tick: signal?, y: bool?) -> bool { when valid([]) { return valid(y) } }
fn window(x: i64, w: rolling_window<i64, 2>?, y: i64?) -> bool { when valid([]) { return valid(y) } }
fn atom(x: i64, a: atomic<list<i64>?>?, y: i64?) -> bool { when valid([]) { return valid(y) } }
operator watch(x: i64, tick: signal = null, y: i64 = 1) -> bool
impl fn watch(x: i64, tick: signal = null, y: i64 = 1) -> bool { when valid(x) { return modified(tick) } }
operator look(x: i64, tick: signal) -> bool
impl fn look(x: i64, tick: signal) -> bool { when valid(x) { return modified(tick) } }
fn apply<T>(f: fn(T) -> bool, x: T) -> bool => f(x)
fn on_bool(x: bool) -> bool { when modified(x) { return x } }
fn from_beat(beat: bool) -> bool => on_tick(beat)
const YES: bool = true
";

/// The line of `m.hgl` that the text after [`TARGETS`] begins on.
fn first() -> usize {
    TARGETS.lines().count() + 2
}

/// Holds that `lines`, one declaration each, are accepted.
fn accepted(lines: &[&str]) {
    let checked = module(&format!("{TARGETS}{}\n", lines.join("\n")));
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// Holds that each line is reported as its case says, at each `^` of the
/// line of marks beside it, and nowhere else.
fn rejected(cases: &[(&str, &str, &str)]) -> String {
    let text: Vec<&str> = cases.iter().map(|(line, ..)| *line).collect();
    let checked = module(&format!("{TARGETS}{}\n", text.join("\n")));
    let expected: Vec<String> = cases
        .iter()
        .enumerate()
        .flat_map(|(index, (_, marks, finding))| {
            marks.match_indices('^').map(move |(column, _)| {
                format!("m.hgl:{}:{} {finding}", first() + index, column + 1)
            })
        })
        .collect();
    assert_eq!(checked.summary(), expected, "{}", checked.report);
    checked.report
}

/// UNIT-8: "For an optional signal input, writing `null` is equivalent to
/// omission (TYPE-14), and so it is for any temporal parameter whose type is
/// a `V?` of a V that is no ordinary value type". The `null` takes its place
/// first, so an argument after it keeps its own (EXPR-2).
#[test]
fn a_null_leaves_an_optional_input_out() {
    accepted(&[
        "fn a() -> bool => on_opt(null)",
        "fn b() -> bool => on_opt(tick: (null))",
        "fn c() -> bool => on_def(null)",
        "fn d() -> bool => on_def(tick: null)",
        "fn e(x: i64) -> bool => opt_set{tick: null}(x)",
        "fn f1(x: i64) -> bool => def_set{tick: null}(x)",
        "fn g(x: i64) -> bool => serve(tick: null, x: x)",
        "fn h<T>(x: T) -> bool => serve(x, null)",
        "fn i(x: i64, y: bool?) -> bool => sample(x, null, y)",
        "fn j(x: i64, y: i64?) -> bool => window(x, null, y)",
        "fn k(x: i64, y: i64?) -> bool => atom(y: y, a: null, x: x)",
        "fn l(x: i64, y: i64) -> bool => watch(x, null, y)",
        "fn m(x: i64) -> bool => watch(x, tick: null)",
    ]);
}

/// UNIT-8: a `null` is no argument at all: the call holds what it does with
/// the input left out, and the argument after it is the third parameter's.
#[test]
fn an_omitting_null_is_no_argument_of_the_call() {
    use hgl_analyser::hir::{ExprKind, walk_statements};
    let checked = module(&format!(
        "{TARGETS}fn given(x: i64, y: bool?) -> bool => sample(x, null, y)\n\
         fn left(x: i64, y: bool?) -> bool => sample(x, y: y)\n"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let module = checked.program.module("m").expect("module m exists");
    let parameters = |name: &str| {
        let index = module
            .declarations
            .iter()
            .position(|declared| declared.name == name)
            .expect("the function is declared");
        let mut found = Vec::new();
        let body = module.bodies[index].as_ref().expect("it has a body");
        walk_statements(&body.statements, &mut |part| {
            if let ExprKind::Call { arguments, .. } = &part.kind {
                found.extend(arguments.iter().map(|argument| argument.parameter));
            }
        });
        found
    };
    assert_eq!(parameters("given"), [Some(0), Some(2)]);
    assert_eq!(parameters("given"), parameters("left"));
}

/// TYPE-14, EXPR-2: a `null` for a signal that may not be left out rejects,
/// and one that leaves an input out still counts as given.
#[test]
fn a_null_of_a_required_signal_or_given_twice_rejects() {
    rejected(&[
        (
            "fn a() -> bool => on_tick(null)",
            "                          ^",
            "type/type.mismatch TYPE-14",
        ),
        (
            "fn b() -> bool => on_opt(null, tick: null)",
            "                               ^",
            "name/argument.duplicate EXPR-2",
        ),
        (
            "fn c(x: i64) -> bool => watch(x, null, tick: null)",
            "                                       ^",
            "name/argument.duplicate EXPR-2",
        ),
        (
            "fn d(x: i64) -> bool => look(x, null)",
            "                        ^",
            "operator/operator.no_candidate GEN-5",
        ),
    ]);
}

/// TYPE-12: "`signal` is a complete temporal input constraint with no
/// readable payload", so it asks nothing of the connection it is given, and
/// an operator there is selected as where nothing is expected (#725).
#[test]
fn a_signal_takes_whatever_connection_an_expression_makes() {
    accepted(&[
        "fn a(x: i64) -> bool => on_tick(x + 1)",
        "fn b(x: i64) -> bool => on_opt(tick: x + 1)",
        "fn c(x: i64) -> bool => opt_set{tick: x + 1}(x)",
        "fn d(x: i64) -> bool => look(x, x + 1)",
        "fn e(x: i64, y: i64) -> bool => on_tick([x, y])",
        "fn f1(x: i64, y: i64) -> bool => on_tick(if x > y { x } else { y })",
        "fn g(p: signal, q: signal, c: bool) -> bool => on_tick(if c { p } else { q })",
        "fn h(p: signal, c: bool) -> bool => on_tick(if c { p })",
        "fn i(x: i64) -> bool => apply(on_tick, x + 1)",
    ]);
}

/// CTRL-10, EXPR-9: the arms of an `if` given to a signal take their type
/// from each other in an operator call too, where the argument is read again
/// for the candidate selected, also with generics written out.
#[test]
fn an_operators_signal_says_nothing_of_the_arms_of_an_if() {
    accepted(&[
        "operator mark<T>(x: T, tick: signal) -> bool",
        "impl fn mark(x: i64, tick: signal) -> bool { when valid(x) { return modified(tick) } }",
        "fn a(x: i64, c: bool) -> bool => look(x, if c { x + 1 } else { null })",
        "fn b(x: i64, c: bool) -> bool => look(x, if c { x } else { null })",
        "fn d(x: i64, y: i64, c: bool) -> bool => look(x, if c { [x] } else { [y] })",
        "fn e(x: i64, c: bool) -> bool => mark<i64>(x, if c { x + 1 } else { null })",
        "fn g(x: i64, y: i64, c: bool) -> bool => mark<i64>(x, if c { [x] } else { [y] })",
    ]);
}

/// EXPR-9, CTRL-13: so a list or an `if` given to a signal is judged by its
/// own parts, and a constant is no connection (EXPR-5).
#[test]
fn a_signals_argument_is_judged_as_written() {
    rejected(&[
        (
            "fn a(x: i64, s: str) -> bool => on_tick([x, s])",
            "                                            ^",
            "type/type.mismatch EXPR-5",
        ),
        (
            "fn b(p: signal, x: i64) -> bool => on_tick([p, x])",
            "                                            ^",
            "type/signal.position EXPR-9",
        ),
        (
            "fn c(x: i64, p: signal?) -> bool => on_opt([x, p])",
            "                                               ^",
            "type/signal.position EXPR-9",
        ),
        (
            "fn d(p: signal, x: i64) -> bool => opt_set{tick: [p, x]}(x)",
            "                                                  ^",
            "type/signal.position EXPR-9",
        ),
        (
            "fn e(p: signal, x: i64) -> bool => look(x, [x, p])",
            "                                               ^",
            "type/signal.position EXPR-9",
        ),
        (
            "fn f1(c: bool, x: i64, s: str) -> bool => on_tick(if c { x } else { s })",
            "                                                                  ^",
            "type/type.mismatch CTRL-13",
        ),
        (
            "fn g() -> bool => on_tick(1)",
            "                          ^",
            "type/type.mismatch EXPR-5",
        ),
        (
            "fn h() -> bool => on_tick(YES)",
            "                          ^",
            "type/type.mismatch EXPR-5",
        ),
    ]);
}

/// GEN-17b, UNIT-8, TST-5: a reflected window's input type decides
/// omission before the trace takes its arrival type. An ordinary
/// nullable input still needs a trace.
#[test]
fn reflected_eval_inputs_decide_omission_before_taking_trace_cells() {
    let checked = module(concat!(
        "const FIRST: i64 = 0\n",
        "fn probe<...Ts>(w: rolling_window<Ts[FIRST], 2>?, xs: ...Ts) -> bool {\n",
        "    when valid(xs[0]) { return valid(w) }\n",
        "}\n",
        "fn nullable<...Ts>(w: Ts[FIRST]?, xs: ...Ts) -> bool {\n",
        "    when valid(xs[0]) { return valid(w) }\n",
        "}\n",
        "test omitted { assert eval probe<i64>(null, [1]) == [false] }\n",
        "test ordinary_null { assert eval nullable<i64>(null, [1]) == [false] }\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:48 type/type.mismatch TYPE-14"],
        "{}",
        checked.report
    );
}

/// TST-5: a `signal` parameter, "and each entry of a pack of `signal`,
/// whether the type is written or a generic argument binds it (GEN-2) ...
/// takes a trace of ticks, written out where it is given: each cell is the
/// literal `true` ... or `_`". An optional one "takes the same trace, or is
/// left out, or is written `null`".
#[test]
fn an_eval_gives_a_signal_a_trace_of_ticks() {
    accepted(&[
        "test a { assert eval on_tick(tick: [true, _, true]) == [true, _, true] }",
        "test b { assert eval on_tick([0s: true, 2s: (true)]) == [0s: true, 2s: true] }",
        "test c { assert eval on_tick([]) == [] }",
        "test d { assert eval on_tick([_, _]) == [] }",
        "test e { assert eval on_opt([true]) == [true] }",
        "test f { assert eval on_def([true]) == [true] }",
        "test g { assert eval on_pack([true], [_, true]) == [true, true] }",
        "test h { assert eval apply(on_tick, x: [true, _, true]) == [true, _, true] }",
        "test i { assert eval apply(x: [_, true], f: on_tick) == [_, true] }",
        "test j { assert eval apply(on_bool, x: [false, true]) == [false, true] }",
        "test k { assert eval opt_set{tick: [true]}([1]) == [true] }",
        "test l { assert eval on_opt(null) == eval on_opt() }",
        "test m { assert eval on_def(tick: null) == eval on_def() }",
        "test n { assert eval sample([1], null, [true]) == [true] }",
        "test o { assert eval window([1], null, [1]) == [true] }",
        "test p { assert eval atom(x: [1], a: null, y: [1]) == [true] }",
        "test q { assert eval serve(tick: null, x: [1]) == [false] }",
    ]);
}

/// TST-5: "Any other cell rejects, `null`, a constant that is `true`, and
/// `false` among them ... and so does a trace that is bound and not written
/// out (`type.mismatch`)". One report for each, none of which writes the
/// type `delta<signal>`, which there is not (TYPE-16).
#[test]
fn a_signals_trace_holds_ticks_and_is_written_out() {
    let cell = "type/type.mismatch TST-5";
    let report = rejected(&[
        (
            "test a { assert eval on_tick([false, true, false]) == [] }",
            "                              ^            ^",
            cell,
        ),
        (
            "test b { assert eval on_opt([null]) == [] }",
            "                             ^",
            cell,
        ),
        (
            "test c { assert eval on_tick([YES]) == [] }",
            "                              ^",
            cell,
        ),
        (
            "test d { assert eval on_pack([true], [_, 1]) == [] }",
            "                                         ^",
            cell,
        ),
        (
            "test e { assert eval apply(on_tick, x: [_, false]) == [] }",
            "                                           ^",
            cell,
        ),
        (
            "test f { assert eval on_tick([0s: true, 1s: false]) == [0s: true] }",
            "                                            ^",
            cell,
        ),
        ("test g { let t = eval from_beat([true])", "", cell),
        (
            "    assert eval on_tick(t) == [] }",
            "                        ^",
            cell,
        ),
        ("test h { let t = eval from_beat([true])", "", cell),
        (
            "    assert eval apply(on_tick, t) == [] }",
            "                               ^",
            cell,
        ),
        (
            "test i { assert eval on_tick(true) == [] }",
            "                             ^",
            cell,
        ),
        (
            "test j { assert eval on_tick([1s: true, 0s: true]) == [] }",
            "                                        ^",
            "type/trace.key_order TST-7",
        ),
        (
            "test k { assert eval on_tick([missing]) == [] }",
            "                              ^",
            "name/name.unknown UNIT-10",
        ),
    ]);
    assert!(!report.contains("delta<signal>"), "{report}");
    assert!(!report.contains("trace of"), "{report}");
}

/// TYPE-14, TST-5: a `null` that leaves nothing out is no trace. The report
/// says what may be written, and not a type `trace of ...?`, which nobody can
/// write (TST-3).
#[test]
fn a_null_is_no_trace_of_an_eval() {
    let finding = "type/type.mismatch TYPE-14";
    let report = rejected(&[
        (
            "test a { assert eval on_tick(null) == [] }",
            "                             ^",
            finding,
        ),
        (
            "test b { assert eval on_bool(x: null) == [] }",
            "                                ^",
            finding,
        ),
        (
            "test c { assert eval sample([1], y: null) == [] }",
            "                                    ^",
            finding,
        ),
        (
            "test d { assert eval apply(on_tick, x: null) == [] }",
            "                                       ^",
            finding,
        ),
    ]);
    for note in [
        "each cell is `true`, a tick, or `_`",
        "leave `y` out for an input that is never valid",
        "a published null is a cell: `[null]`",
    ] {
        assert!(report.contains(note), "{note}\n{report}");
    }
    assert!(!report.contains("trace of"), "{report}");
    assert!(!report.contains("delta<signal>"), "{report}");
}
