//! GEN-5 observations of lexical calls. Compare the entire diagnostic sink
//! with the ordinary analyser on both accepted and rejected inputs.

use hgl_analyser::{analyse, analyse_with_selections, codes, selections::*};
use hgl_diagnostics::Diagnostics;
use hgl_source::SourceMap;

fn check(text: &str, errors: &[&str]) -> Vec<Call> {
    let mut sources = SourceMap::new();
    let mut diagnostics = Diagnostics::new();
    let mut files = crate::common::with_core(&mut sources, text, &mut diagnostics);
    for file in &mut files[1..] {
        file.compiler_supplied = true;
    }
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let mut plain = diagnostics.clone();
    analyse(&files, &mut plain);
    let (_, calls) = analyse_with_selections(&files, &mut diagnostics);
    assert_eq!(diagnostics, plain);
    let codes: Vec<_> = diagnostics
        .as_slice()
        .iter()
        .filter(|d| d.severity == hgl_diagnostics::Severity::Error)
        .map(|d| d.code.as_str())
        .collect();
    assert_eq!(codes, errors, "{diagnostics:?}");
    assert!(calls.iter().all(|call| call.call.file == files[0].file));
    calls
}

fn selected(call: &Call) -> &Selected {
    let Outcome::Selected(selected) = &call.outcome else {
        panic!("{}: {:?}", call.operator.name, call.outcome)
    };
    selected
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
"#,
        &[],
    );
    assert_eq!(calls.len(), 4);
    let reads = [Read::ResultValue, Read::NullableValue];
    assert_eq!(first(&calls[0]).reads, reads);
    assert_eq!(selected(&calls[1]).result.reads, reads);
    assert_eq!(selected(&calls[2]).result.reads, [Read::ResultNullable]);
    assert_eq!(selected(&calls[3]).result.reads, [Read::Success]);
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
const fn g() -> i64 => kinds([1], ["a": 1], (2,))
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
