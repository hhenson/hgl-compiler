//! GEN-5 observations of lexical calls. Compare the entire diagnostic sink
//! with the ordinary analyser on both accepted and rejected inputs.

use hgl_analyser::FieldDefaultInstances;
use hgl_analyser::{analyse_with, analyse_with_selections, codes, selections::*};
use hgl_diagnostics::Diagnostics;
use hgl_source::SourceMap;

use crate::common::KEPT;

fn check(text: &str, errors: &[&str]) -> Vec<Call> {
    checked_program(text, errors).1
}

fn checked_program(text: &str, errors: &[&str]) -> (hgl_analyser::Program, Vec<Call>) {
    let mut sources = SourceMap::new();
    let mut diagnostics = Diagnostics::new();
    let mut files = crate::common::with_core(&mut sources, text, &mut diagnostics);
    for file in &mut files[1..] {
        file.compiler_supplied = true;
    }
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let (program, calls) = crate::common::beside_ordinary(
        &mut diagnostics,
        |diagnostics| analyse_with(&files, &KEPT, diagnostics),
        |diagnostics| analyse_with_selections(&files, &KEPT, diagnostics),
    );
    let codes: Vec<_> = diagnostics
        .as_slice()
        .iter()
        .filter(|d| d.severity == hgl_diagnostics::Severity::Error)
        .map(|d| d.code.as_str())
        .collect();
    assert_eq!(codes, errors, "{diagnostics:?}");
    assert!(calls.iter().all(|call| call.call.file == files[0].file));
    (program, calls)
}

fn selected(call: &Call) -> &Selected {
    let Outcome::Selected(selected) = &call.outcome else {
        panic!("{}: {:?}", call.operator.name, call.outcome)
    };
    selected
}

fn written_calls<'a>(text: &'a str, calls: &[Call]) -> Vec<&'a str> {
    calls
        .iter()
        .map(|c| &text[c.call.span.start as usize..c.call.span.end as usize])
        .collect()
}

fn first(call: &Call) -> &Argument {
    &selected(call).parameters[0].arguments[0]
}

/// GEN-5, FN-6, FN-17, TST-3 and GEN-8. A plain call and a generic
/// body contribute nothing. Each source expression retains both spans.
#[test]
fn written_calls_in_each_setting() {
    let text = r#"module m
operator pick<T>(x: T) -> T
impl const fn pick(x: i64) -> i64 => x
const fn apply(f: const fn(i64) -> i64) -> i64 => f(3)
const fn body(x: i64) -> i64 => -x + apply(pick)
const fn typed(x: i64) -> f64 => convert<f64>(x)
const fn generic<T>(x: T) -> i64 => pick(2)
fn graph(x: i64) -> i64 => pick(x)
test use_it { let n = pick(3) }
"#;
    let calls = check(text, &[]);
    let rows: Vec<_> = calls
        .iter()
        .map(|c| {
            let slice = |span: hgl_source::Span| &text[span.start as usize..span.end as usize];
            (
                slice(c.call.span),
                slice(c.operator_at.span),
                c.form,
                c.setting,
            )
        })
        .collect();
    use Form::*;
    use Setting::*;
    assert_eq!(
        rows,
        [
            ("-x", "-", Unary, ValueBody),
            ("-x + apply(pick)", "+", Binary, ValueBody),
            ("pick", "pick", Bare, ValueBody),
            ("convert<f64>(x)", "convert", Named, ValueBody),
            ("pick(x)", "pick", Named, Composition),
            ("pick(3)", "pick", Named, ValueCode),
        ]
    );
    for call in &calls {
        selected(call);
    }
    assert!(calls[3].requested.as_ref().unwrap().written);
    assert!(selected(&calls[3]).candidate.native);
    assert!(calls[3].exported);
    assert!(selected(&calls[4]).lifted && first(&calls[4]).connection);
    assert_eq!(calls[5].enclosing.kind, Kind::Test);
}

/// GEN-5 A5, R2, R3 and EXPR-9. The initial read of the sequence is
/// taken back. Its inner call belongs only to the committed reading.
#[test]
fn rolled_back_sequence_and_literal_precision() {
    let calls = check(
        r#"module m
operator choose<T>(x: T) -> i64
impl const fn choose(x: i64) -> i64 => 1
impl const fn choose(x: f64) -> i64 => 2
impl const fn choose(x: str) -> i64 => 3
operator items<T>(xs: T) -> i64
impl const fn items<T>(xs: list<T>) -> i64 => 1
impl const fn items(xs: set<i64>) -> i64 => 2
const fn read() -> i64 => items([choose(1)])
"#,
        &[],
    );
    assert_eq!(calls.len(), 2);
    assert_eq!(first(&calls[0]).reading, Some(Reading::List));
    assert_eq!(first(&calls[0]).taken, Taken::Widened(Widening::ListExtent));
    assert_eq!(selected(&calls[0]).parameters[0].through, Through::Pattern);
    assert_eq!(selected(&calls[0]).not_admitted, 0);
    assert_eq!(first(&calls[1]).taken, Taken::Exact);
    assert_eq!(selected(&calls[1]).not_admitted, 1);
}

/// GEN-5, ERR-9. No match, a tie, a call that cannot be judged, and
/// a candidate selected before TST-3 rejects its role.
#[test]
fn rejected_unjudged_and_post_selection_error() {
    let calls = check(
        r#"module m
operator pick<A, B>(x: A, y: B) -> i64
impl const fn pick<T>(x: i64, y: T) -> i64 => 1
impl const fn pick<T>(x: T, y: i64) -> i64 => 2
operator tick<T>(x: T) -> i64
impl fn tick(x: i64) -> i64 => x
const fn a() -> i64 => pick(true, true)
const fn b() -> i64 => pick(1, 2)
const fn c() -> i64 => pick(missing, 2)
test t { let x = tick(1) }
"#,
        &[
            codes::NAME_UNKNOWN,
            codes::OPERATOR_NO_CANDIDATE,
            codes::OPERATOR_AMBIGUOUS,
            codes::CALL_ROLE,
        ],
    );
    assert_eq!(calls.len(), 4);
    assert!(
        matches!(&calls[0].outcome, Outcome::Rejected { code: codes::OPERATOR_NO_CANDIDATE, tied, not_admitted: 2 } if tied.is_empty())
    );
    assert!(
        matches!(&calls[1].outcome, Outcome::Rejected { code: codes::OPERATOR_AMBIGUOUS, tied, not_admitted: 0 } if tied.len() == 2 && tied[0].identity.at != tied[1].identity.at)
    );
    assert!(matches!(calls[2].outcome, Outcome::NotJudged { .. }));
    assert_eq!(
        selected(&calls[3]).candidate.role,
        hgl_analyser::Role::Temporal
    );
}

/// GEN-5, ERR-12, ERR-15. A result with nullable success needs two
/// ordered reads. The same reads are visible on both sides of a call.
#[test]
fn result_and_argument_reads() {
    let calls = check(
        r#"module m
operator maybe<T>(x: T) -> result<i64?, error>
impl const fn maybe(x: i64) -> result<i64?, error> => ok(x)
operator one<T>(x: T) -> i64
impl const fn one(x: i64) -> i64 => x
operator deliver<T>(x: T) -> result<i64, error>
impl const fn deliver(x: i64) -> i64 => x
impl const fn deliver(x: bool) -> result<i64, error> => ok(3)
const fn double() -> i64 => one(maybe(1))
const fn optional() -> i64? => deliver(true)
const fn success() -> result<i64, error> => deliver(3)
operator plain<T>(x: T) -> i64
impl const fn plain(x: i64) -> i64 => x
fn placed(x: i64) -> result<i64, error> => plain(x)
"#,
        &[],
    );
    assert_eq!(calls.len(), 5);
    let reads = [Read::ResultValue, Read::NullableValue];
    assert_eq!(first(&calls[0]).reads, reads);
    assert_eq!(selected(&calls[1]).result.reads, reads);
    assert_eq!(selected(&calls[2]).result.reads, [Read::ResultNullable]);
    assert_eq!(selected(&calls[3]).result.reads, [Read::Success]);
    // ERR-15: the place makes the success, and the operator declares none.
    assert_eq!(selected(&calls[4]).result.reads, [Read::Success]);
}

/// GEN-5, TYPE-6, TYPE-8, TYPE-14, TYPE-16, EXPR-5 and EXPR-9.
#[test]
fn widening_and_aggregate_facts() {
    let calls = check(
        r#"module m
abstract struct Parent { n: i64 }
struct Child: Parent { b: bool }
operator widen<A, B, C, D, E>(a: A, b: B, c: C, d: D, e: E) -> i64
impl const fn widen(a: Parent, b: any, c: f64, d: delta<i64?>, e: i64?) -> i64 => 0
operator kinds<A, B, C>(a: A, b: B, c: C) -> i64
impl const fn kinds(a: set<i64>, b: dict<str, i64>, c: tuple<i64>) -> i64 => 0
const fn f(x: Child, d: delta<i64>) -> i64 => widen(x, true, 3, d, e: 4)
const fn g() -> i64 => kinds({1,}, {"a": 1}, (2,))
"#,
        &[],
    );
    assert_eq!(calls.len(), 2);
    let args = &selected(&calls[0]).parameters;
    use Widening::*;
    assert_eq!(
        args.iter()
            .map(|p| p.arguments[0].taken)
            .collect::<Vec<_>>(),
        [Parent, Any, LiteralF64, DeltaNullable, Nullable].map(Taken::Widened)
    );
    assert_eq!(args[4].arguments[0].name.as_deref(), Some("e"));
    assert_eq!(args[4].through, Through::Concrete);
    assert_eq!(
        selected(&calls[1])
            .parameters
            .iter()
            .map(|p| p.arguments[0].reading)
            .collect::<Vec<_>>(),
        [Reading::Set, Reading::Dict, Reading::Tuple].map(Some)
    );
}

/// GEN-2, GEN-6, GEN-10, UNIT-7 and UNIT-13. The parameter's public
/// name survives the candidate's spelling. Options follow public slots.
#[test]
fn bindings_packs_and_defaults() {
    let calls = check(
        r#"module m
operator pick<T, const on: bool = true>(value: T) -> T
impl const fn pick<T, const on: bool = true>{count: i64 = 1}(item: T) -> T requires on => item
operator many<...Ts, ...Ks>(args: ...Ts, named: ...{Ks}) -> i64
impl const fn many<...Ts, ...Ks>(args: ...Ts, named: ...{Ks}) -> i64 => 0
const N: i64 = pick(1)
struct Item { n: i64 = pick(2) }
const fn f(n: i64 = pick(3)) -> i64 => many(n, true, label: "z")
const fn g() -> i64 => many()
"#,
        &[],
    );
    assert_eq!(calls.len(), 5);
    assert_eq!(calls[0].enclosing.kind, Kind::Constant);
    assert_eq!(calls[1].enclosing.kind, Kind::Struct);
    assert_eq!(calls[1].enclosing.part, Part::Default);
    assert_eq!(calls[2].enclosing.part, Part::Default);
    let pick = selected(&calls[0]);
    assert_eq!(pick.parameters[0].name, "value");
    assert_eq!(pick.parameters[0].through, Through::Variable);
    assert!(pick.parameters[1].option);
    assert_eq!(pick.parameters[1].supplied, Supplied::Default);
    assert_eq!(pick.generics[1].bound, Binding::Value("true".into()));
    let many = selected(&calls[3]);
    assert_eq!(many.parameters[0].pack, Some((0, None)));
    assert_eq!(many.parameters[0].arguments.len(), 2);
    assert!(
        matches!(&many.generics[1].bound, Binding::Pack(entries) if entries[0].0.as_deref() == Some("label"))
    );
    assert_eq!(
        selected(&calls[4]).parameters[0].supplied,
        Supplied::EmptyPack
    );
}

/// FMT-5 and OPS-12 introduce calls in addition to the written ones.
#[test]
fn implied_calls_are_attached_to_the_trigger() {
    let calls = check(
        r#"module m
struct Word { n: i64 }
impl const fn convert(value: Word) -> str => "word"
impl const fn compare_(lhs: Word, rhs: Word) -> CmpResult => CmpResult.equivalent
const fn show(w: Word) -> str => format("{}", w)
const fn before(a: Word, b: Word) -> bool => a < b
const fn use_it(f: const fn(Word, Word) -> bool, w: Word) -> bool => f(w, w)
const fn bare(w: Word) -> bool => use_it(lt_, w)
"#,
        &[],
    );
    let rows: Vec<_> = calls
        .iter()
        .map(|call| (call.operator.name.as_str(), call.origin))
        .collect();
    assert_eq!(
        rows,
        [
            ("format", Origin::Written),
            ("convert", Origin::Implied("FMT-5")),
            ("lt_", Origin::Written),
            ("compare_", Origin::Implied("OPS-12")),
            ("lt_", Origin::Written),
            ("compare_", Origin::Implied("OPS-12")),
        ]
    );
    assert_eq!(calls[2].operator_at, calls[3].operator_at);
    assert_eq!(first(&calls[2]).at, first(&calls[3]).at);
    assert_eq!(selected(&calls[1]).candidate.identity.module, "m");
}

/// GEN-8: a provisional binding used only to explain an unresolved
/// result supplies no selection for the nullable place.
#[test]
fn unresolved_result() {
    let calls = check(
        r#"module m
operator pick_from<K, O>(key: K) -> O
impl const fn pick_from<T>(key: str) -> T {
    let empty: list<T> = []
    return empty[0]
}
const fn read() -> i64? => pick_from("a")
"#,
        &[codes::GENERIC_UNRESOLVED],
    );
    assert_eq!(calls.len(), 1);
    assert!(matches!(calls[0].outcome, Outcome::NotJudged { .. }));
}

/// FN-17 and GEN-5m: discarding a value and widening a shared input.
#[test]
fn callback_fits() {
    let calls = check(
        r#"module m
operator visit<R>(f: const fn(i64) -> R, a: i64) -> i64
impl const fn visit(f: const fn(i64), a: i64) -> i64 => 1
operator shared<R, F>(f: const fn(F) -> i64, x: R) -> i64
impl const fn shared<R>(f: const fn(R?) -> i64, x: R) -> i64 => f(x)
const fn drop_it(x: i64) -> i64 => visit(fn(v) => v, x)
const fn widen(x: i64) -> i64 => shared(fn(v) => 3, x)
"#,
        &[],
    );
    assert_eq!(calls.len(), 2);
    assert_eq!(
        first(&calls[0]).taken,
        Taken::Widened(Widening::FunctionResult)
    );
    assert_eq!(
        first(&calls[1]).taken,
        Taken::Widened(Widening::FunctionInput)
    );
}

/// GEN-5m, FN-17: the first reading can lack the result, and only
/// the possible rival needs to share its input with the other argument.
#[test]
fn concrete_callback_fits() {
    let calls = check(
        "module m
operator run_cb<F>(f: F) -> i64
impl const fn run_cb(f: const fn(i64)) -> i64 => 1
operator shared<R, F>(f: const fn(F) -> i64, x: R) -> i64
impl const fn shared(f: const fn(i64?) -> i64, x: i64) -> i64 => f(x)
const fn drop_it() -> i64 => run_cb(fn(v) => v)
const fn widen(x: i64) -> i64 => shared(fn(v) => 3, x)
",
        &[],
    );
    assert_eq!(calls.len(), 2);
    assert_eq!(
        first(&calls[0]).taken,
        Taken::Widened(Widening::FunctionResult)
    );
    assert_eq!(
        first(&calls[1]).taken,
        Taken::Widened(Widening::FunctionInput)
    );
}

/// FN-17 and GEN-5m: the winner can keep the callback from a trial
/// instead of typing it again. Its bare operator must survive with it.
#[test]
fn reflected_bare_operator_survives_its_trial() {
    let calls = check(
        r#"module m
operator id<T>(x: T) -> T
impl const fn id(x: i64) -> i64 => x
operator apply<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> i64
impl const fn apply<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires each k in arg_keys(As) { As[k] == Ps[k] } => 1
const fn use_it() -> i64 => apply(id, x: 1)
"#,
        &[],
    );
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].form, Form::Bare);
    assert_eq!(selected(&calls[1]).candidate.identity.name, "id");
    assert!(calls[1].requested.is_none());
}

/// FN-17: the template says the phase its function is selected in, not the
/// body that gives it.
#[test]
fn a_bare_operator_has_the_phase_of_its_template() {
    let calls = check(
        "module m
operator id<T>(x: T) -> T
impl const fn id(x: i64) -> i64 => x
const fn applied(f: const fn(i64) -> i64, const x: i64) -> i64 => f(x)
fn wired(f: fn(i64) -> i64, x: i64) -> i64 => f(x)
fn use_it(x: i64) -> i64 {
    let y = applied(id, 1)
    return wired(id, x)
}
",
        &[],
    );
    let bare: Vec<_> = calls.iter().map(|call| (call.form, call.setting)).collect();
    assert_eq!(
        bare,
        [
            (Form::Bare, Setting::ValueBody),
            (Form::Bare, Setting::Composition)
        ]
    );
}

/// GEN-5, GEN-19 to GEN-21 and EXPR-18. Compound updates select no
/// reportable identity yet. The operator in the subscript is still a call.
#[test]
fn assignments_and_projections_do_not_create_sites() {
    let calls = check(
        r#"module m
struct Row { x: i64 }
const fn use_it(xs: list<Row>, i: i64) -> i64 {
    var n = xs[i + 1].x
    n += 2
    n = n + 3
    return n
}
"#,
        &[],
    );
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|c| c.operator.name == "add_"));
}

/// GEN-5 A1: a visible temporal candidate fails admission in a value body.
#[test]
fn phase_exclusions() {
    let calls = check(
        r#"module m
operator choose<T>(x: T) -> i64
impl const fn choose(x: i64) -> i64 => x
impl fn choose(x: i64) -> i64 => x
const fn take(x: i64) -> i64 => choose(x)
fn compose(x: i64) -> i64 => choose(x)
"#,
        &[],
    );
    assert_eq!(calls.len(), 2);
    assert_eq!(selected(&calls[0]).not_admitted, 1);
    assert_eq!(selected(&calls[1]).not_admitted, 0);
}

/// FN-17, GEN-5: the diagnostics tell a tie from no match, as the reports
/// of the completed decisions do.
#[test]
fn rejected_bare_callbacks() {
    let calls = check(
        r#"module m
operator pick<A, B>(x: A, y: B) -> i64
impl const fn pick<T>(x: i64, y: T) -> i64 => 1
impl const fn pick<T>(x: T, y: i64) -> i64 => 2
const fn ints(f: const fn(i64, i64) -> i64) -> i64 => f(1, 2)
const fn bools(f: const fn(bool, bool) -> i64) -> i64 => f(true, true)
const fn tie() -> i64 => ints(pick)
const fn none() -> i64 => bools(pick)
"#,
        &[codes::OPERATOR_AMBIGUOUS, codes::OPERATOR_NO_CANDIDATE],
    );
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|c| c.form == Form::Bare));
    assert!(
        matches!(&calls[0].outcome, Outcome::Rejected { code: codes::OPERATOR_AMBIGUOUS, tied, not_admitted: 0 } if tied.len() == 2 && tied[0].identity.at != tied[1].identity.at)
    );
    assert!(
        matches!(&calls[1].outcome, Outcome::Rejected { code: codes::OPERATOR_NO_CANDIDATE, tied, not_admitted: 2 } if tied.is_empty())
    );
}

/// EXPR-9 and TYPE-8: erasure at the slot preserves the aggregate's reading.
#[test]
fn any_keeps_aggregate_readings() {
    let calls = check(
        r#"module m
operator collect_one<T>(x: T) -> i64
impl const fn collect_one(x: any) -> i64 => 1
operator collect_many(xs: ...any) -> i64
impl const fn collect_many(xs: ...any) -> i64 => 1
const fn a() -> i64 => collect_one([1, 2])
const fn b() -> i64 => collect_one((1, true))
const fn c() -> i64 => collect_many([1, 2], (1, true))
"#,
        &[],
    );
    assert_eq!(calls.len(), 3);
    let pack = &selected(&calls[2]).parameters[0].arguments;
    assert_eq!(pack.len(), 2);
    for arg in [first(&calls[0]), &pack[0]] {
        assert_eq!(arg.reading, Some(Reading::List));
        assert!(matches!(arg.ty, hgl_analyser::Type::List { .. }));
        assert_eq!(arg.taken, Taken::Widened(Widening::Any));
    }
    for arg in [first(&calls[1]), &pack[1]] {
        assert_eq!(arg.reading, Some(Reading::Tuple));
        assert!(matches!(arg.ty, hgl_analyser::Type::Tuple(_)));
        assert_eq!(arg.taken, Taken::Widened(Widening::Any));
    }
}

/// FMT-5 requires a unique conversion and diagnoses even a tie as missing.
#[test]
fn tied_conversion() {
    let calls = check(
        r#"module m
struct Word { n: i64 }
impl const fn convert{a: bool = true}(value: Word) -> str => "a"
impl const fn convert{b: bool = true}(value: Word) -> str => "b"
const fn show(word: Word) -> str => format("{}", word)
"#,
        &[codes::OPERATOR_NO_CANDIDATE],
    );
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].origin, Origin::Implied("FMT-5"));
    assert!(
        matches!(&calls[1].outcome, Outcome::Rejected { code: codes::OPERATOR_NO_CANDIDATE, tied, .. } if tied.len() == 2 && tied[0].identity.at != tied[1].identity.at)
    );
}

/// OPS-12: concrete inequality defaults forward their options directly.
#[test]
fn direct_comparison_defaults() {
    let calls = check(
        r#"module m
const fn different(a: f64, b: f64) -> bool => a != b
const fn later(a: zoned_datetime, b: zoned_datetime) -> bool => a != b
const fn configured(a: i64, b: i64) -> bool => ne_{abs: 0.25}(a, b)
"#,
        &[],
    );
    assert_eq!(calls.len(), 6);
    for [written, implied] in calls.as_chunks::<2>().0 {
        assert_eq!(written.operator.name, "ne_");
        assert_eq!(implied.operator.name, "eq_");
        assert_eq!(implied.origin, Origin::Implied("OPS-12"));
        assert_eq!(written.call, implied.call);
        assert_eq!(first(written).at, first(implied).at);
        assert!(selected(implied).candidate.native);
        assert_eq!(selected(implied).parameters[2].supplied, Supplied::Argument);
    }
    assert_eq!(
        selected(&calls[4]).parameters[2].arguments[0].at,
        selected(&calls[5]).parameters[2].arguments[0].at
    );
}

/// GEN-6: a default belongs to the declaration writing it. Two candidates
/// inherit the same expression and a candidate has its own option as well.
#[test]
fn declared_defaults() {
    let calls = check(
        r#"module m
operator pick<T>{fallback: i64 = 1 + 2}(value: T) -> i64
impl const fn pick{fallback: i64, extra: i64 = 3 + 4}(value: bool) -> i64 => fallback
impl const fn pick{fallback: i64}(value: i64) -> i64 => fallback
const fn a() -> i64 => pick(true)
const fn b() -> i64 => pick(2)
"#,
        &[],
    );
    assert_eq!(calls.len(), 4);
    for c in &calls[..2] {
        assert_eq!(c.operator.name, "add_");
        assert_eq!(c.enclosing.identity.name, "pick");
        assert_eq!(c.enclosing.part, Part::Default);
        selected(c);
    }
    assert_eq!(calls[0].enclosing.kind, Kind::Operator);
    assert_eq!(calls[0].enclosing.role, None);
    assert_eq!(calls[1].enclosing.kind, Kind::Candidate);
    assert_eq!(calls[1].enclosing.role, Some(hgl_analyser::Role::Value));
    assert_eq!(
        calls[1].enclosing.identity.at,
        selected(&calls[2]).candidate.identity.at
    );
    assert_ne!(
        selected(&calls[2]).candidate.identity.at,
        selected(&calls[3]).candidate.identity.at
    );
}

/// GEN-6: the selection in this default does not depend on T.
#[test]
fn independent_operator_default() {
    let calls = check(
        r#"module m
operator seed<T>(x: T) -> i64
impl const fn seed(x: i64) -> i64 => x
operator pick<T>{fallback: i64 = seed(1)}(value: T) -> i64
impl const fn pick{fallback: i64}(value: i64) -> i64 => fallback
const fn a() -> i64 => pick(1)
const fn b() -> i64 => pick(2)
"#,
        &[],
    );
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].enclosing.kind, Kind::Operator);
    assert_eq!(calls[0].enclosing.part, Part::Default);
    assert_eq!(calls[0].enclosing.role, None);
    assert_eq!(selected(&calls[0]).candidate.identity.name, "seed");
}

/// GEN-6 and GEN-7: a neighbouring default needs an instance. Only the
/// independent selection belongs in this lexical report.
#[test]
fn dependent_operator_default() {
    let calls = check(
        r#"module m
operator seed<T>() -> list<T>
impl const fn seed() -> list<i64> => [5]
impl const fn seed() -> list<f64> => [2.5]
operator plain<T>{initial: list<T> = seed<T>(), count: i64 = 1 + 2}(item: T) -> i64
    requires seed() -> list<T>
impl const fn plain{initial: list<i64>, count: i64}(item: i64) -> i64 => initial[0]
const fn use_it() -> i64 => plain(1)
"#,
        &[],
    );
    assert_eq!(
        calls
            .iter()
            .map(|c| c.operator.name.as_str())
            .collect::<Vec<_>>(),
        ["add_", "plain"]
    );
}

/// FN-19: a spread error precedes admission, but the operator is bound.
#[test]
fn invalid_spread() {
    let calls = check(
        r#"module m
operator total<T, U>(x: T, y: U) -> i64
impl const fn total(x: i64, y: i64) -> i64 => 1
const fn use_it(xs: tuple<i64>) -> i64 => total(...xs, 3)
"#,
        &[codes::TYPE_MISMATCH],
    );
    assert_eq!(calls.len(), 1);
    assert!(matches!(calls[0].outcome, Outcome::NotJudged { .. }));
}

/// TST-1 and OPS-12: production and a named test use the same inequality
/// default, but the test supplies a second equally good equality.
#[test]
fn comparison_default_uses_the_callers_candidates() {
    let calls = check(
        r#"module m
const fn production(a: f64, b: f64) -> bool => a != b
test scoped {
    impl const fn eq_{abs: f64 = 0.0, rel: f64 = 0.0}(lhs: f64, rhs: f64) -> bool => true
    assert 1.0 != 2.0
}
"#,
        &[codes::OPERATOR_AMBIGUOUS],
    );
    assert_eq!(calls.len(), 4);
    for [written, implied] in calls.as_chunks::<2>().0 {
        assert_eq!(written.operator.name, "ne_");
        assert_eq!(implied.operator.name, "eq_");
        assert_eq!(implied.origin, Origin::Implied("OPS-12"));
        assert_eq!(implied.operator_at, written.operator_at);
        assert_eq!(implied.enclosing, written.enclosing);
        selected(written);
    }
    let production = selected(&calls[1]);
    assert!(production.candidate.native);
    let Outcome::Rejected {
        code,
        tied,
        not_admitted,
    } = &calls[3].outcome
    else {
        panic!("test equality should be ambiguous");
    };
    assert_eq!(*code, codes::OPERATOR_AMBIGUOUS);
    assert_eq!(*not_admitted, production.not_admitted);
    assert_eq!(tied.len(), 2);
    assert!(tied.contains(&production.candidate));
    assert!(
        tied.iter()
            .any(|c| c.identity.test.as_deref() == Some("scoped"))
    );
}

/// GEN-6, GEN-7 and FN-17: the bare callback takes its input from the
/// receiving template. Only a closed template has a lexical selection.
#[test]
fn dependent_default_callback() {
    let calls = check(
        r#"module m
operator id<T>(x: T) -> i64
impl const fn id<T>(x: T) -> i64 => 1
impl const fn id(x: i64) -> i64 => 2
const fn use_callback<T>(f: const fn(T) -> i64) -> i64 => 1
operator choose<T>{fallback: i64 = use_callback<T>(id)}(value: T) -> i64
impl const fn choose{fallback: i64}(value: i64) -> i64 => fallback
impl const fn choose{fallback: i64}(value: bool) -> i64 => fallback
const fn use_it() -> i64 => choose(1)
const fn use_bool() -> i64 => choose(true)
const fn closed() -> i64 => use_callback<i64>(id)
"#,
        &[],
    );
    assert_eq!(
        calls
            .iter()
            .map(|c| c.operator.name.as_str())
            .collect::<Vec<_>>(),
        ["choose", "choose", "id"]
    );
    assert_eq!(calls[2].form, Form::Bare);
    assert_eq!(calls[2].enclosing.identity.name, "closed");
    assert!(selected(&calls[2]).generics.is_empty());
}

/// TST-1 and OPS-12: a test-only candidate can change the admission
/// count without changing the winner. Sibling tests see it too.
#[test]
fn scoped_equality_keeps_its_admission_count() {
    let calls = check(
        r#"module m
const fn production(a: i64, b: i64) -> bool => a != b
test candidates {
    impl const fn eq_{abs: f64 = 0.0, rel: f64 = 0.0}(lhs: f64, rhs: f64) -> bool => true
}
test scoped { assert 1 != 2 }
"#,
        &[],
    );
    assert_eq!(calls.len(), 4);
    let production = selected(&calls[1]);
    let scoped = selected(&calls[3]);
    assert_eq!(production.candidate, scoped.candidate);
    assert_eq!(scoped.not_admitted, production.not_admitted + 1);
}

/// GEN-6, GEN-7 and FN-17: the closed template is independent even
/// when a sibling option needs the enclosing operator's type.
#[test]
fn closed_default_callback() {
    let calls = check(
        r#"module m
operator id<T>(x: T) -> i64
impl const fn id<T>(x: T) -> i64 => 1
impl const fn id(x: i64) -> i64 => 2
const fn use_callback<T>(f: const fn(T) -> i64) -> i64 => 1
operator choose<T>{fallback: i64 = use_callback<T>(id), more: i64 = use_callback<i64>(id)}(value: T) -> i64
impl const fn choose{fallback: i64, more: i64}(value: bool) -> i64 => fallback
const fn use_bool() -> i64 => choose(true)
"#,
        &[],
    );
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].enclosing.kind, Kind::Operator);
    assert_eq!(calls[0].enclosing.part, Part::Default);
    assert_eq!(calls[0].form, Form::Bare);
    assert!(selected(&calls[0]).generics.is_empty());
    assert_eq!(calls[1].operator.name, "choose");
}

/// GEN-6, GEN-7: each closed default has one lexical owner even when
/// the surrounding declaration takes type parameters.
#[test]
fn independent_defaults_in_generic_declarations() {
    let calls = check(
        r#"module m
const fn f<T>(x: T, n: i64 = 1 + 2) -> i64 => n
struct Box<T> {
    item: T
    n: i64 = 1 + 2
}
operator pick<T>(x: T) -> T
impl const fn pick<T>{opt: i64 = 1 + 2}(x: T) -> T => x
"#,
        &[],
    );
    assert_eq!(calls.len(), 3);
    for (call, (name, kind)) in calls.iter().zip([
        ("f", Kind::Function),
        ("Box", Kind::Struct),
        ("pick", Kind::Candidate),
    ]) {
        assert_eq!(call.enclosing.identity.name, name);
        assert_eq!(call.enclosing.kind, kind);
        assert_eq!(call.enclosing.part, Part::Default);
        assert_eq!(call.operator.name, "add_");
        selected(call);
    }
}

/// GEN-6, GEN-7 and GEN-5: the element request can change the winner
/// when the sequence is checked against list<f64>.
#[test]
fn dependent_element_request() {
    let calls = check(
        r#"module m
operator seed<A, R>(x: A) -> R
impl const fn seed(x: i64) -> i64 => x
impl const fn seed(x: f64) -> f64 => x
operator choose<T>{fallback: list<T> = [seed(1)], other: i64 = 1 + 2}(value: T) -> i64
impl const fn choose{fallback: list<f64>, other: i64}(value: f64) -> i64 => other
const fn use_it() -> i64 => choose(1.0)
"#,
        &[],
    );
    assert_eq!(
        calls
            .iter()
            .map(|c| c.operator.name.as_str())
            .collect::<Vec<_>>(),
        ["add_", "choose"]
    );
    selected(&calls[0]);
}

/// GEN-7 and FN-17: a closed receiving template does not close a
/// forwarded constant. Concrete options work in both call forms.
#[test]
fn forwarded_default_arguments() {
    let text = r#"module m
operator bias<const N: i64>(x: i64) -> i64
impl const fn bias(x: i64) -> i64 => x
const fn use_callback(f: const fn(i64) -> i64) -> i64 => f(1)
operator choose<const N: i64>{
    a: i64 = use_callback(bias<N>), b: i64 = bias<N>(1),
    c: i64 = use_callback(bias<2>), d: i64 = bias<2>(1)
}(x: i64) -> i64
operator tag<T>(x: i64) -> i64
impl const fn tag<T>(x: i64) -> i64 => x
const fn tagged<T>(x: T, a: i64 = use_callback(tag<T>), b: i64 = tag<T>(1), c: i64 = use_callback(tag<i64>)) -> i64 => c
"#;
    let calls = check(text, &[]);
    assert_eq!(
        written_calls(text, &calls),
        ["bias<2>", "bias<2>(1)", "tag<i64>"]
    );
    for call in &calls {
        selected(call);
        assert!(!call.requested.as_ref().unwrap().written);
    }
}

/// FN-17 and GEN-8: an explicit option supplies no result request.
/// A type argument naming the result does.
#[test]
fn callback_result_source() {
    let calls = check(
        r#"module m
operator bias<const enabled: bool>(x: i64) -> i64
impl const fn bias<const enabled: bool>(x: i64) -> i64 => x
operator pick<R>(x: i64) -> R
impl const fn pick(x: i64) -> i64 => x
const fn apply(f: const fn(i64) -> i64) -> i64 => f(1)
const fn a() -> i64 => apply(bias<true>)
const fn b() -> i64 => apply(pick<i64>)
const fn to_float(f: const fn(i64) -> f64) -> f64 => f(1)
const fn c() -> f64 => to_float(convert<f64>)
"#,
        &[],
    );
    assert_eq!(calls.len(), 3);
    for call in &calls {
        assert_eq!(call.form, Form::Bare);
        selected(call);
    }
    assert!(!calls[0].requested.as_ref().unwrap().written);
    assert!(calls[1].requested.as_ref().unwrap().written);
    assert!(calls[2].requested.as_ref().unwrap().written);
}

/// GEN-7, EXPR-8, EXPR-9, CTRL-10: only open entries take a request
/// from specialization. A written destination takes precedence (GEN-8).
#[test]
fn mixed_element_requests() {
    let text = r#"module m
operator seed<A, R>(x: A) -> R
impl const fn seed(x: i64) -> i64 => x
impl const fn seed(x: f64) -> f64 => x
const fn wrap<T>(x:T) -> T => x
struct Box<T> {
    item: T
    pair: tuple<i64, list<T>> = (seed(1), [seed(2)])
    more: list<T>? = [seed(3)]
    fixed: list<T> = [seed<i64, i64>(4)]
    entries: dict<i64, T> = {seed(5): seed(6)}
    unknown: T = [seed(7)]
    wrapped: T = [wrap(seed(10))]
    fixed_input: T = wrap<f64>(seed(11))
    branches: list<T> = [if true { seed(8) } else { seed(9) }]
}
"#;
    let calls = check(text, &[]);
    assert_eq!(
        written_calls(text, &calls),
        ["seed(1)", "seed<i64, i64>(4)", "seed(5)", "seed(11)"]
    );
}

/// GEN-7: check the default calls for a concrete Box and return the sites
/// of the calls and the candidates chosen in the specialized HIR.
fn specialized_box_calls(
    program: &hgl_analyser::Program,
    argument: hgl_analyser::Scalar,
    expected_outputs: &[hgl_analyser::Scalar],
) -> Vec<(hgl_diagnostics::Location, hgl_diagnostics::Location)> {
    let types = expected_outputs
        .iter()
        .copied()
        .map(hgl_analyser::Type::Scalar)
        .collect::<Vec<_>>();
    specialized_box_results(program, argument, &types)
}

/// GEN-7: include the outer operator when its result is an aggregate.
fn specialized_box_results(
    program: &hgl_analyser::Program,
    argument: hgl_analyser::Scalar,
    expected_outputs: &[hgl_analyser::Type],
) -> Vec<(hgl_diagnostics::Location, hgl_diagnostics::Location)> {
    use hgl_analyser::hir::{Callee, ExprKind};
    use hgl_analyser::{Argument, Detail, FieldRef, Type, substitute_within};
    let module = program.module_index("m").unwrap();
    let unit = &program.modules[module];
    let declaration = unit
        .declarations
        .iter()
        .position(|d| d.name == "Box")
        .unwrap();
    let Detail::Struct(boxed) = &unit.details[declaration] else {
        panic!()
    };
    let args = [Argument::Type(Type::Scalar(argument))];
    let map = [(boxed.generics[0].at, &args[0])];
    let mut specialized = Vec::new();
    for (field, member) in boxed.fields.iter().enumerate().skip(1) {
        let expected = substitute_within(member.ty.as_ref().unwrap(), &map);
        let default = program
            .specialize_field_default(
                FieldRef {
                    module,
                    declaration,
                    field,
                },
                &args,
                &expected,
            )
            .unwrap();
        default.value.walk(&mut |expr| {
            if let ExprKind::Call {
                callee:
                    Callee::Candidate {
                        module,
                        declaration,
                        ..
                    },
                ..
            } = &expr.kind
            {
                assert_eq!(expr.ty, expected_outputs[specialized.len()]);
                specialized.push((
                    expr.at,
                    program.modules[*module].declarations[*declaration].at,
                ));
            }
        });
    }
    assert_eq!(specialized.len(), expected_outputs.len());
    specialized
}

/// GEN-5, GEN-7, EXPR-8, EXPR-17: the lexical request for a closed
/// position must agree with the selected call in the specialized HIR.
#[test]
fn specialized_field_requests() {
    use hgl_analyser::{Scalar, Type};

    let text = r#"module m
operator seed<A, R>(x: A) -> R
impl const fn seed(x: i64) -> i64 => x
impl const fn seed(x: f64) -> f64 => x
operator pick<A, B, R>(x: B) -> R requires R in {i64, f64}
impl const fn pick<A>(x: i64) -> i64 => x
impl const fn pick<A>(x: f64) -> f64 => x
struct Box<T> {
    marker: T
    pair: tuple<f64, list<T>> = (seed(1), [seed(1)])
    entries: list<T> = [for x in [1]: seed(1)]
    values: list<T> = [pick<i64>(1)]
}
"#;
    let (program, calls) = checked_program(text, &[]);
    let specialized = specialized_box_calls(&program, Scalar::F64, &[Scalar::F64; 4]);
    let float = Type::Scalar(Scalar::F64);
    assert_eq!(specialized[0].1, specialized[1].1);
    assert_eq!(specialized[0].1, specialized[2].1);
    assert_ne!(specialized[0].1, specialized[3].1);
    assert_eq!(written_calls(text, &calls), ["seed(1)"]);
    assert_eq!(calls[0].call, specialized[0].0);
    assert_eq!(selected(&calls[0]).candidate.identity.at, specialized[0].1);
    assert_eq!(
        calls[0].requested,
        Some(Requested {
            ty: float,
            written: false
        })
    );
}

/// FN-17, GEN-8: a written input can equal a permitted result without
/// determining the output. The receiver supplies that request.
#[test]
fn callback_input_is_not_a_destination() {
    use hgl_analyser::{Scalar, Type};
    let calls = check(
        r#"module m
operator pick<A, R>(x: A) -> R requires R in {i64, f64}
impl const fn pick(x: i64) -> i64 => x
impl const fn pick(x: i64) -> f64 => 2.5
const fn apply(f: const fn(i64) -> f64) -> f64 => f(1)
const fn a() -> f64 => apply(pick<i64>)
const fn b() -> f64 => apply(pick<i64, f64>)
operator choose<A, R>(x: A) -> R requires R in {A, f64}
impl const fn choose(x: i64) -> i64 => x
impl const fn choose(x: i64) -> f64 => 2.5
const fn c() -> f64 => apply(choose<i64>)
"#,
        &[],
    );
    assert_eq!(calls.len(), 3);
    for (call, written) in calls.iter().zip([false, true, false]) {
        selected(call);
        assert_eq!(
            call.requested,
            Some(Requested {
                ty: Type::Scalar(Scalar::F64),
                written
            })
        );
    }
}

/// GEN-7, EXPR-17: only the collected expression takes the element
/// request. Domains and explicitly requested outputs stay closed.
#[test]
fn comprehension_request_positions() {
    use hgl_analyser::{Scalar, Type};
    let text = r#"module m
operator seed<A, R>(x: A) -> R
impl const fn seed(x: i64) -> i64 => x
impl const fn seed(x: f64) -> f64 => x
const fn collect<T>(x: T, data: list<T> = [for i in [seed(1)]: seed(2)]) -> T => x
struct Box<T> {
    marker: T
    pair: tuple<list<f64>, list<T>> = ([for i in [1]: seed(3)], [seed<i64, i64>(4)])
    converted: tuple<i64, list<T>> = (1, [convert<f64>(5)])
}
"#;
    let calls = check(text, &[]);
    assert_eq!(
        written_calls(text, &calls),
        ["seed(1)", "seed(3)", "seed<i64, i64>(4)", "convert<f64>(5)"]
    );
    for (call, result) in calls
        .iter()
        .zip([Scalar::I64, Scalar::F64, Scalar::I64, Scalar::F64])
    {
        assert_eq!(selected(call).result.given, Some(Type::Scalar(result)));
    }
    assert!(calls[2].requested.as_ref().unwrap().written);
    assert!(calls[3].requested.as_ref().unwrap().written);
}

/// GEN-8: equality with a literal in the allowed set does not supply
/// an output. A written result parameter takes priority.
#[test]
fn named_input_is_not_a_destination() {
    use hgl_analyser::{Scalar, Type};
    let calls = check(
        r#"module m
operator pick<A, B, R>(x: B) -> R requires R in {i64, f64}
impl const fn pick<A>(x: i64) -> i64 => x
impl const fn pick<A>(x: f64) -> f64 => x
const fn a() -> f64 => pick<i64>(1)
const fn b() -> f64 => pick<i64, f64, f64>(1)
"#,
        &[],
    );
    assert_eq!(calls.len(), 2);
    for (call, written) in calls.iter().zip([false, true]) {
        selected(call);
        assert_eq!(
            call.requested,
            Some(Requested {
                ty: Type::Scalar(Scalar::F64),
                written
            })
        );
    }
}

/// GEN-8, GEN-7, FN-17: after intersecting both requirements, only
/// the explicitly supplied destination remains. It also closes a default.
#[test]
fn intersected_destinations() {
    use hgl_analyser::{Scalar, Type};
    let text = r#"module m
operator select<A, R>(x: i64) -> R requires R in {A, i64} && R in {A, bool}
impl const fn select(x: i64) -> i64 => x
impl const fn select(x: i64) -> f64 => 2.5
const fn apply(f: const fn(i64) -> f64) -> f64 => f(1)
const fn named() -> i64 {
    let value = select<f64>(1)
    return 1
}
const fn bare() -> f64 => apply(select<f64>)
struct Box<T> {
    marker: T
    entries: list<T> = [select<f64>(1)]
}
"#;
    let (program, calls) = checked_program(text, &[]);
    assert_eq!(
        written_calls(text, &calls),
        ["select<f64>(1)", "select<f64>", "select<f64>(1)"]
    );
    assert_eq!(calls[2].enclosing.part, Part::Default);
    assert_eq!(
        specialized_box_calls(&program, Scalar::F64, &[Scalar::F64]),
        [(calls[2].call, selected(&calls[2]).candidate.identity.at)]
    );
    for call in &calls {
        assert_eq!(selected(call).result.given, Some(Type::Scalar(Scalar::F64)));
        assert_eq!(
            call.requested,
            Some(Requested {
                ty: Type::Scalar(Scalar::F64),
                written: true
            })
        );
    }
}

/// GEN-8 and FN-17: two slots can explicitly name one destination.
/// A coincidentally equal input supplies no destination of its own.
#[test]
fn multiple_destination_bindings() {
    use hgl_analyser::{Scalar, Type};
    let calls = check(
        r#"module m
operator select<A, B, R>(x: i64) -> R requires R in {A, B}
impl const fn select(x: i64) -> i64 => x
impl const fn select(x: i64) -> f64 => 2.5
operator other<A, B, R>(x: i64) -> R requires R in {i64, f64} && R in {f64, bool}
impl const fn other<A, B>(x: i64) -> f64 => 2.5
const fn apply(f: const fn(i64) -> f64) -> f64 => f(1)
const fn named() -> f64 => select<f64, f64>(1)
const fn bare() -> f64 => apply(select<f64, f64>)
const fn distinct() -> f64 => select<i64, f64>(1)
const fn unrelated() -> f64 => apply(other<f64, f64>)
operator same<A, B, R>(x: B) -> R requires R in {A, B}
impl const fn same(x: f64) -> f64 => x
const fn via_input() -> f64 => same<f64>(1.5)
const fn receive(f: const fn(f64) -> f64) -> f64 => f(1.5)
const fn via_template() -> f64 => receive(same<f64>)
"#,
        &[],
    );
    assert_eq!(calls.len(), 6);
    for (call, written) in calls.iter().zip([true, true, false, false, false, false]) {
        assert_eq!(selected(call).result.given, Some(Type::Scalar(Scalar::F64)));
        assert_eq!(
            call.requested,
            Some(Requested {
                ty: Type::Scalar(Scalar::F64),
                written
            })
        );
    }
}

/// GEN-8, FN-17: a rejected reference keeps the destination forced by
/// its written arguments even when the receiver asks for another type.
#[test]
fn rejected_callback_keeps_written_destination() {
    use hgl_analyser::{Scalar, Type};
    let calls = check(
        r#"module m
operator choose<A, R>(x: i64) -> R requires R in {A, i64} && R in {A, bool}
impl const fn choose(x: i64) -> i64 => x
impl const fn choose(x: i64) -> f64 => 2.5
const fn use_callback(f: const fn(i64) -> f64) -> f64 => f(1)
const fn wrong_output() -> f64 => choose<bool>(1)
const fn wrong_callback() -> f64 => use_callback(choose<bool>)
"#,
        &[codes::OPERATOR_NO_CANDIDATE, codes::OPERATOR_NO_CANDIDATE],
    );
    assert_eq!(calls.len(), 2);
    for (call, form) in calls.iter().zip([Form::Named, Form::Bare]) {
        assert_eq!(call.form, form);
        assert!(
            matches!(&call.outcome, Outcome::Rejected { code: codes::OPERATOR_NO_CANDIDATE, tied, not_admitted: 2 } if tied.is_empty())
        );
        assert_eq!(
            call.requested,
            Some(Requested {
                ty: Type::Scalar(Scalar::Bool),
                written: true
            })
        );
    }
}

/// GEN-8, FN-17 (#1854): a reference whose written result does not fit the
/// receiver is rejected before a candidate is judged. The report has the
/// result it writes, and not the `f64` that the receiver asks for, also where
/// the count of its inputs rejects it first.
#[test]
fn mismatched_reference_keeps_written_destination() {
    use hgl_analyser::{Scalar, Type};
    let calls = check(
        r#"module m
operator choose<A, R>(x: i64) -> R requires R in {A, result<A, error>}
impl const fn choose(x: i64) -> result<bool, error> => ok(true)
operator listed<A, R>(x: i64) -> list<R>
impl const fn listed<A>(x: i64) -> list<bool> => [true]
const fn apply(f: const fn(i64) -> f64) -> f64 => f(1)
const fn direct() -> f64 => apply(choose<bool, result<bool, error>>)
const fn nested() -> f64 => apply(listed<i64, bool>)
const fn empty(f: const fn() -> f64) -> f64 => f()
const fn counted() -> f64 => empty(choose<bool, result<bool, error>>)
const fn counted_nested() -> f64 => empty(listed<i64, bool>)
"#,
        &[codes::TYPE_MISMATCH; 4],
    );
    assert_eq!(calls.len(), 4);
    let truth = || Box::new(Type::Scalar(Scalar::Bool));
    let results = [
        Type::Result {
            value: truth(),
            error: Box::new(Type::Error),
        },
        Type::List {
            element: truth(),
            size: None,
        },
    ];
    for (call, ty) in calls.iter().zip(results.iter().chain(&results)) {
        let ty = ty.clone();
        assert_eq!(call.form, Form::Bare);
        assert!(matches!(call.outcome, Outcome::NotJudged { .. }));
        assert_eq!(call.requested, Some(Requested { ty, written: true }));
    }
}

/// GEN-8, GEN-10, FN-17: the types a reference writes for a positional pack
/// are part of the result it writes, where the count of its inputs rejects it
/// and where its result does.
#[test]
fn mismatched_reference_keeps_a_written_pack() {
    use hgl_analyser::{Scalar, Type};
    let calls = check(
        r#"module m
operator e<...Ts>() -> list<tuple<...Ts>>
impl const fn e<...Ts>() -> list<tuple<...Ts>> => []
const fn one(f: const fn(i64) -> f64) -> f64 => f(1)
const fn none(f: const fn() -> f64) -> f64 => f()
const fn counted() -> f64 => one(e<i64, str>)
const fn given() -> f64 => none(e<i64, str>)
"#,
        &[codes::TYPE_MISMATCH; 2],
    );
    assert_eq!(calls.len(), 2);
    let element = Type::Tuple([Scalar::I64, Scalar::Str].map(Type::Scalar).to_vec());
    for call in &calls {
        assert!(matches!(call.outcome, Outcome::NotJudged { .. }));
        assert_eq!(
            call.requested,
            Some(Requested {
                ty: Type::List {
                    element: Box::new(element.clone()),
                    size: None
                },
                written: true
            })
        );
    }
}

/// GEN-8, FN-17: a fallible candidate can satisfy a written destination
/// through its success type. Both forms report the same destination.
#[test]
fn fallible_callback_destination() {
    use hgl_analyser::{Scalar, Type};
    let calls = check(
        r#"module m
operator choose<A, R>(x: i64) -> R requires R in {A, result<A, error>}
impl const fn choose(x: i64) -> result<f64, error> => ok(2.5)
const fn apply(f: const fn(i64) -> result<f64, error>) -> result<f64, error> => f(1)
const fn named() -> result<f64, error> => choose<f64>(1)
const fn bare() -> result<f64, error> => apply(choose<f64>)
"#,
        &[],
    );
    assert_eq!(calls.len(), 2);
    for (call, form) in calls.iter().zip([Form::Named, Form::Bare]) {
        assert_eq!(call.form, form);
        assert!(matches!(
            selected(call).result.given,
            Some(Type::Result { .. })
        ));
        assert_eq!(
            call.requested,
            Some(Requested {
                ty: Type::Scalar(Scalar::F64),
                written: true
            })
        );
    }
}

/// GEN-7, ERR-2: only the selected side of the result supplies the
/// payload request, including through nullable and list contexts.
#[test]
fn tagged_default_requests() {
    use hgl_analyser::{
        Scalar::{F64, I64},
        Type,
    };
    let text = r#"module m
operator seed<A, R>(x: A) -> R
impl const fn seed(x: i64) -> i64 => x
impl const fn seed(x: f64) -> f64 => x
struct Box<T> {
    marker: T
    wrapped: result<T, error> = ok(seed(1))
    closed: result<f64, T> = ok(seed(2))
    nullable: result<T, error>? = ok(seed(3))
    nested: list<result<T, error>> = [ok(seed(4))]
    known: list<result<f64, T>?> = [ok(seed(5))]
    payload: result<list<T>, error> = ok([seed(6)])
    failure: result<f64, T> = err(seed(7))
    fixed_failure: result<T, f64> = err(seed(8))
    mixed: result<tuple<T, f64>, error> = ok((seed(9), seed(10)))
}
"#;
    let (program, calls) = checked_program(text, &[]);
    let ints = specialized_box_calls(
        &program,
        I64,
        &[I64, F64, I64, I64, F64, I64, I64, F64, I64, F64],
    );
    let floats = specialized_box_calls(&program, F64, &[F64; 10]);
    assert_eq!(
        written_calls(text, &calls),
        ["seed(2)", "seed(5)", "seed(8)", "seed(10)"]
    );
    for (call, index) in calls.iter().zip([1, 4, 7, 9]) {
        assert_eq!(
            call.requested,
            Some(Requested {
                ty: Type::Scalar(F64),
                written: false
            })
        );
        let selection = (call.call, selected(call).candidate.identity.at);
        assert_eq!(selection, ints[index]);
        assert_eq!(selection, floats[index]);
    }
}

/// GEN-8, FN-17: a direct result argument gives the whole result
/// request even where membership also determines its success type.
#[test]
fn directly_written_fallible_result() {
    use hgl_analyser::{Scalar, Type};
    let calls = check(
        r#"module m
operator choose<A, R>(x: i64) -> R requires R in {result<A, error>}
impl const fn choose(x: i64) -> result<f64, error> => ok(2.5)
const fn apply(f: const fn(i64) -> result<f64, error>) -> result<f64, error> => f(1)
const fn named() -> result<f64, error> => choose<f64, result<f64, error>>(1)
const fn bare() -> result<f64, error> => apply(choose<f64, result<f64, error>>)
const fn inferred() -> result<f64, error> => choose<f64>(1)
const fn callback() -> result<f64, error> => apply(choose<f64>)
"#,
        &[],
    );
    assert_eq!(calls.len(), 4);
    let payload = Type::Scalar(Scalar::F64);
    let result = Type::Result {
        value: Box::new(payload.clone()),
        error: Box::new(Type::Error),
    };
    for (pair, ty) in calls.as_chunks::<2>().0.iter().zip([&result, &payload]) {
        for (call, form) in pair.iter().zip([Form::Named, Form::Bare]) {
            assert_eq!(call.form, form);
            assert_eq!(selected(call).result.given.as_ref(), Some(&result));
            assert_eq!(
                call.requested,
                Some(Requested {
                    ty: ty.clone(),
                    written: true
                })
            );
        }
    }
}

/// GEN-5, GEN-7 and UNIT-8: exercise dependent and independent
/// call sites in the same lexical module.
const NESTED_REQUESTS: &str = r#"module m
operator seed<A, R>(x: A) -> R
impl const fn seed(x: i64) -> i64 => x
impl const fn seed(x: f64) -> f64 => x
const fn wrap<T>(x:T) -> T => x
struct Holder<T> { x:T }
struct Box<T> {
 marker: T
 a: T = wrap(seed(1))
 b: result<Holder<T>,error> = ok(Holder(x:seed(2)))
 c: tuple<f64,T> = (wrap(seed(3)),wrap(seed(4)))
}
operator items<T>(x:i64) -> list<T>
impl const fn items(x:i64) -> list<i64> => [x]
impl const fn items(x:i64) -> list<f64> => [2.5]
const fn apply(f:const fn(i64) -> list<f64>) -> list<f64> => f(1)
const fn a() -> list<f64> => items<f64>(1)
const fn b() -> list<f64> => apply(items<f64>)
const fn alone() -> i64 {
 let v = items<f64>(1)
 return 1
}
abstract struct Parent { n: i64 }
struct Child: Parent { b: bool }
operator take<T>(a: T) -> i64
impl const fn take(a: Parent) -> i64 => 1
operator deliver<T>(x: T) -> result<Child,error>
impl const fn deliver(x: Child) -> result<Child,error> => ok(x)
const fn from_result(x: Child) -> i64 => take(deliver(x))
const fn g(x: Child?) -> i64 => take(x)
operator pick<T>(x:T) -> i64
impl const fn pick(x: i64?) -> i64 => 1
const fn n() -> i64 => pick(null)
operator held<T>(value:T) -> str
impl const fn held<T>(value: delta<atomic<T?>>) -> str => "delta"
const fn probe() -> str => held((1,true))
const fn l() -> str => held([1,2])
"#;

/// GEN-2, GEN-7: a result request can determine the generic input of
/// a function and the field of an inferred construction.
#[test]
fn default_argument_requests() {
    use hgl_analyser::Scalar::{F64, I64};
    let (program, calls) = checked_program(NESTED_REQUESTS, &[]);
    let ints = specialized_box_calls(&program, I64, &[I64, I64, F64, I64]);
    let floats = specialized_box_calls(&program, F64, &[F64; 4]);
    let seeds: Vec<_> = calls
        .into_iter()
        .filter(|call| call.operator.name == "seed")
        .collect();
    assert_eq!(written_calls(NESTED_REQUESTS, &seeds), ["seed(3)"]);
    assert_eq!(
        seeds[0].requested,
        Some(Requested {
            ty: hgl_analyser::Type::Scalar(F64),
            written: false
        })
    );
    let site = (seeds[0].call, selected(&seeds[0]).candidate.identity.at);
    assert_eq!(site, ints[2]);
    assert_eq!(site, floats[2]);
    for index in [0, 1, 3] {
        assert_eq!(ints[index].0, floats[index].0);
        assert_ne!(ints[index].1, floats[index].1);
    }
}

/// GEN-8, FN-17: a written element fixes the list output even without
/// a receiving template or in an otherwise open default.
#[test]
fn written_list_result() {
    use hgl_analyser::{Scalar, Type};
    let text =
        format!("{NESTED_REQUESTS}struct Lists<T> {{ marker: T\n c: list<T> = items<f64>(1) }}\n");
    let calls: Vec<_> = check(&text, &[])
        .into_iter()
        .filter(|call| call.operator.name == "items")
        .collect();
    let list = Type::List {
        element: Box::new(Type::Scalar(Scalar::F64)),
        size: None,
    };
    for call in &calls {
        assert_eq!(
            call.requested,
            Some(Requested {
                ty: list.clone(),
                written: true
            })
        );
        assert_eq!(selected(call).result.given.as_ref(), Some(&list));
    }
    assert_eq!(
        calls.iter().map(|call| call.form).collect::<Vec<_>>(),
        [Form::Named, Form::Bare, Form::Named, Form::Named]
    );
    assert_eq!(calls[3].enclosing.part, Part::Default);
}

/// TYPE-14: null has its nullable place's type before any widening.
#[test]
fn nullable_literal_type() {
    use hgl_analyser::{Scalar, Type};
    let calls = check(NESTED_REQUESTS, &[]);
    let call = calls
        .iter()
        .find(|call| call.operator.name == "pick")
        .unwrap();
    assert_eq!(
        first(call).ty,
        Type::Nullable(Box::new(Type::Scalar(Scalar::I64)))
    );
    assert_eq!(first(call).taken, Taken::Exact);
}

/// ERR-12, ERR-15, GEN-5d: reading a payload precedes widening it.
#[test]
fn parent_after_read() {
    let calls = check(NESTED_REQUESTS, &[]);
    let args: Vec<_> = calls
        .iter()
        .filter(|call| call.operator.name == "take")
        .map(first)
        .collect();
    assert_eq!(args.len(), 2);
    for (arg, read) in args.iter().zip([Read::ResultValue, Read::NullableValue]) {
        assert_eq!(arg.reads, [read]);
        assert_eq!(arg.taken, Taken::Widened(Widening::Parent));
    }
}

/// TYPE-16, EXPR-8, EXPR-9: a delta widening keeps the operand reading.
#[test]
fn delta_literal_readings() {
    let calls = check(NESTED_REQUESTS, &[]);
    let args: Vec<_> = calls
        .iter()
        .filter(|call| call.operator.name == "held")
        .map(first)
        .collect();
    assert_eq!(args.len(), 2);
    for (arg, reading) in args.iter().zip([Reading::Tuple, Reading::List]) {
        assert_eq!(arg.taken, Taken::Widened(Widening::DeltaNullable));
        assert_eq!(arg.reading, Some(reading));
        assert!(matches!(
            (&arg.ty, reading),
            (hgl_analyser::Type::Tuple(_), Reading::Tuple)
                | (hgl_analyser::Type::List { .. }, Reading::List)
        ));
    }
}

/// GEN-8, FN-17: writing only one element of a composite destination
/// leaves the other element to the receiving context.
#[test]
fn partially_written_result() {
    let calls = check(
        r#"module m
operator pair<A, B>(x: i64) -> tuple<A, B>
impl const fn pair(x: i64) -> tuple<f64, bool> => (1.5, true)
const fn apply(f: const fn(i64) -> tuple<f64, bool>) -> tuple<f64, bool> => f(1)
const fn named() -> tuple<f64, bool> => pair<f64>(1)
const fn bare() -> tuple<f64, bool> => apply(pair<f64>)
const fn both() -> tuple<f64, bool> => pair<f64, bool>(1)
"#,
        &[],
    );
    assert_eq!(calls.len(), 3);
    for (call, written) in calls.iter().zip([false, false, true]) {
        let request = call.requested.as_ref().unwrap();
        assert_eq!(request.written, written);
        assert_eq!(Some(&request.ty), selected(call).result.given.as_ref());
    }
}

/// GEN-2, GEN-7, CTRL-10, UNIT-8: the first tuple position has a closed
/// destination even though the enclosing operator awaits specialization.
/// A helper's result can keep its shape around the open type, so that no
/// candidate takes the symbolic operand (#1855).
#[test]
fn mixed_operator_default() {
    use hgl_analyser::{
        Scalar::{F64, I64},
        Type,
    };
    type Shape = fn(Type) -> Type;
    let float = Type::Scalar(F64);
    let plain: Shape = |value| value;
    let nullable: Shape = |value| Type::Nullable(Box::new(value));
    let fallible: Shape = |value| Type::Result {
        value: Box::new(value),
        error: Box::new(Type::Error),
    };
    let listed: Shape = |value| Type::List {
        element: Box::new(value),
        size: None,
    };
    let wrap = "const fn wrap<T>(x: T) -> T => x\n";
    let tagged = "const fn tagged<T>(x: T) -> result<T, error> => ok(x)\n";
    let one = "const fn one<T>(x: T) -> list<T> => [x]\n";
    let identity = "operator relay<A, B>(x: tuple<A, B>) -> tuple<A, B>
impl const fn relay<A, B>(x: tuple<A, B>) -> tuple<A, B> => x
";
    let counted = "operator relay<T, const N: i64>(x: tuple<f64, list<T, N>>) -> tuple<f64, T>
impl const fn relay<T, const N: i64>(x: tuple<f64, list<T, N>>) -> tuple<f64, T> => (x[0], x[1][0])
";
    for (relay, helper, second, nested, slot, shape) in [
        (counted, "", "[seed(2)]", 1, "T", plain),
        (identity, "", "2", 0, "T", plain),
        (identity, "", "seed(2)", 1, "T", plain),
        (identity, "", "2", 0, "T?", nullable),
        (identity, "", "if true { 2 } else { 3 }", 0, "T", plain),
        (
            identity,
            "",
            "if true { seed(2) } else { seed(3) }",
            2,
            "T",
            plain,
        ),
        (identity, wrap, "wrap(2)", 0, "T", plain),
        (identity, wrap, "wrap(seed(2))", 1, "T", plain),
        (
            identity,
            tagged,
            "tagged(seed(2))",
            1,
            "result<T, error>",
            fallible,
        ),
        (identity, one, "one(seed(2))", 1, "list<T>", listed),
    ] {
        let field = format!("value: tuple<f64, {slot}> = relay((seed(1), {second}))");
        let text = format!(
            r#"module m
operator seed<A, R>(x: A) -> R
impl const fn seed(x: i64) -> i64 => x
impl const fn seed(x: f64) -> f64 => x
{relay}{helper}struct Box<T> {{
 marker: T
 {field}
}}
"#
        );
        let (program, calls) = checked_program(&text, &[]);
        assert_eq!(written_calls(&text, &calls), ["seed(1)"], "{field}");
        let seed = &calls[0];
        assert_eq!(
            seed.requested,
            Some(Requested {
                ty: float.clone(),
                written: false
            }),
            "{field}"
        );
        assert_eq!(selected(seed).result.given.as_ref(), Some(&float));
        let [ints, floats] = [I64, F64].map(|argument| {
            let open = Type::Scalar(argument);
            let outer = Type::Tuple(vec![float.clone(), shape(open.clone())]);
            let mut outputs = vec![outer, float.clone()];
            outputs.extend(std::iter::repeat_n(open, nested));
            let sites = specialized_box_results(&program, argument, &outputs);
            assert_eq!(
                (seed.call, selected(seed).candidate.identity.at),
                sites[1],
                "{field}"
            );
            sites
        });
        // Each omitted site is one whose candidate the instances decide.
        for (int, float) in ints[2..].iter().zip(&floats[2..]) {
            assert_eq!(int.0, float.0, "{field}");
            assert_ne!(int.1, float.1, "{field}");
        }
    }
}

/// GEN-8: a membership fixes the entire list before the open place
/// can supply its own element type to the public result parameter.
#[test]
fn structured_membership_default() {
    use hgl_analyser::{Scalar, Type};
    let text = r#"module m
operator select<A, R>(x: i64) -> R requires R in {A, i64} && R in {A, bool}
impl const fn select(x: i64) -> list<f64> => [2.5]
struct Box<T> {
    marker: T
    values: list<T> = select<list<f64>>(1)
}
"#;
    let (program, calls) = checked_program(text, &[]);
    assert_eq!(written_calls(text, &calls), ["select<list<f64>>(1)"]);
    let list = Type::List {
        element: Box::new(Type::Scalar(Scalar::F64)),
        size: None,
    };
    assert_eq!(
        calls[0].requested,
        Some(Requested {
            ty: list.clone(),
            written: true
        })
    );
    assert_eq!(
        specialized_box_results(&program, Scalar::F64, &[list]),
        [(calls[0].call, selected(&calls[0]).candidate.identity.at)]
    );
}

/// EXPR-10, EXPR-13: a configured Boolean symbol is a call of its operator,
/// and is recorded as one, in a graph and in value code (#1280).
#[test]
fn configured_boolean_symbols_are_recorded() {
    let text = r#"module m
impl const fn and_{strict: bool}(lhs: bool, rhs: bool) -> bool => lhs && rhs
impl const fn or_{strict: bool}(lhs: bool, rhs: bool) -> bool => lhs || rhs
impl const fn not_{strict: bool}(value: bool) -> bool => value
fn both(a: bool, b: bool) -> bool => a &&{strict: true} b
fn either(a: bool, b: bool) -> bool => a ||{strict: true} b
fn negated(a: bool) -> bool => !{strict: true} a
const fn value(a: bool, b: bool) -> bool => a &&{strict: true} b
"#;
    let calls = check(text, &[]);
    let rows: Vec<_> = calls
        .iter()
        .filter(|call| call.form != Form::Named)
        .map(|call| (call.operator.name.as_str(), call.form))
        .collect();
    assert_eq!(
        rows,
        [
            ("and_", Form::Binary),
            ("or_", Form::Binary),
            ("not_", Form::Unary),
            ("and_", Form::Binary),
        ]
    );
    for call in &calls {
        selected(call);
    }
}

/// EXPR-20, EXPR-6, ERR-12, GEN-5: a configured link evaluates both operands,
/// so the null test on its left narrows no read on its right, whether the
/// candidate that the right operand selects gives a value or a connection.
/// The read selects the candidate of the whole `T?` (#2669).
#[test]
fn a_configured_link_narrows_no_selection_in_its_right_operand() {
    let program = |body: &str| {
        format!(
            "module m\n\
             impl const fn and_{{strict: bool}}(lhs: bool, rhs: bool) -> bool => lhs && rhs\n\
             impl const fn or_{{strict: bool}}(lhs: bool, rhs: bool) -> bool => lhs || rhs\n\
             operator chosen<T>(input: T) -> bool\n\
             impl const fn chosen<T>(input: T) -> bool => true\n\
             impl fn chosen(input: i64) -> bool {{ when {{ return input > 0 }} }}\n\
             fn link(const y: bool, const x: i64?) -> bool => {body}\n"
        )
    };
    let picked = |body: &str| {
        let text = program(body);
        let calls = check(&text, &[]);
        let picked: Vec<_> = calls
            .iter()
            .filter(|call| call.operator.name == "chosen")
            .map(|call| selected(call).candidate.clone())
            .collect();
        assert_eq!(picked.len(), 1, "{body}: read once in the end");
        picked[0].clone()
    };
    // The candidates of a `T?` and of an `i64`, each with no guard about.
    let whole = picked("chosen(x)");
    let narrowed = picked("chosen(1)");
    assert_ne!(whole, narrowed);
    for body in [
        "x != null &&{strict: true} chosen(x)",
        "x == null ||{strict: true} chosen(x)",
        "x != null &&{strict: true} (y &&{strict: true} chosen(x))",
        "y &&{strict: true} (x != null &&{strict: true} chosen(x))",
        "x != null &&{strict: true} (y && chosen(x))",
    ] {
        assert_eq!(picked(body), whole, "{body}");
    }
}
