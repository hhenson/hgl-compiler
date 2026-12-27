//! GEN-39a/b: the analyser checks declarations even in an uncalled library.

use crate::common::{check, expected_rejections, marked, module, spec_hgl};
use hgl_analyser::DeclarationKind;

const TYPES: &str = "abstract struct Instrument { id: str }
struct Share : Instrument {}
abstract struct Derivative : Instrument { strike: f64 }
struct Option : Derivative {}
struct Future : Derivative {}
";

/// GEN-39a.1, GEN-42: the name, even for an invalid mode, and advice for S.
#[test]
fn only_a_whole_abstract_struct_selects() {
    let checked = module(&format!(
        "{TYPES}\
dispatch a(what: Instrument) -> f64
dispatch b(what: atomic<Share>) -> f64
dispatch c(what: atomic<Instrument?>) -> f64
dispatch d<T>(what: atomic<T>) -> f64
dispatch e(what: i64)
dispatch f(what: ...atomic<Instrument>)
dispatch g(const what: atomic<Instrument>)
dispatch h(var what: atomic<Instrument>)
dispatch i(ref what: atomic<Instrument>)
dispatch empty{{rate: f64}}()
"
    ));
    assert_eq!(checked.findings.len(), 10, "{}", checked.report);
    assert!(checked.findings[0].message.contains("atomic<Instrument>"));
    for (i, finding) in checked.findings.iter().enumerate() {
        assert_eq!(finding.code, "operator/dispatch.selector");
        assert_eq!(finding.primary, if i == 9 { "empty" } else { "what" });
    }
}

/// GEN-39b, GEN-42: run the complete bounded label and quoted fragment
/// against its own annotations, including the stricter non-selector inputs.
#[test]
fn candidates_in_the_pinned_fragment() {
    let fragment = spec_hgl()
        .into_iter()
        .find(|s| s.text.trim_start().starts_with("dispatch label("))
        .unwrap();
    let source = format!("module m\n{TYPES}{}", fragment.text);
    let checked = check(&[("m.hgl", &source)]);
    let expected = expected_rejections(&source);
    let found: Vec<_> = checked
        .findings
        .iter()
        .map(|finding| {
            let line = finding.at.split(':').nth(1).unwrap().parse().unwrap();
            (line, finding.code.clone())
        })
        .collect();
    assert_eq!(found, expected, "{}", checked.report);
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|f| f.primary.as_str())
            .collect::<Vec<_>>(),
        [
            "what", "what", "what", "what", "what", "what", "label", "live", "digits", "spot",
            "floor"
        ]
    );
}

/// GEN-39b.1–4: the default is reserved even without a block. A bound on
/// a different parameter, a negation and a mixed set do not narrow T.
#[test]
fn positive_bounds_must_name_descendants_of_the_selector() {
    marked(&[(
        "m.hgl",
        &format!(
            "module m\n{TYPES}{}",
            r#"
struct Listed<A> : Instrument { price: A }
struct Unrelated {}
dispatch show(what: atomic<Instrument>) -> str
impl fn show<A>(v: atomic<Listed<A>>) -> str => "listed"
impl fn show<T>(v: atomic<T>) -> str requires T is Listed<i64> => "priced"
impl fn show<T>(v: atomic<T>) -> str requires T is Derivative && !(T == Future) => "derivative"
impl fn show(v: atomic<Option>) -> str => v.id
impl fn show(v: atomic<Instrument>) -> str => "all" #! operator/impl.default GEN-39b
impl fn show<T>(v: atomic<T>) -> str => "all" #! operator/impl.default GEN-39b
impl fn show<T>(v: atomic<T>) -> str requires !(T is Share) => "no" #! operator/impl.default GEN-39b
impl fn show<T>(v: atomic<T>) -> str requires T in {Share, Unrelated} => "mixed" #! operator/impl.default GEN-39b
impl fn show<T>(v: T) -> str requires T is Derivative => "plain" #! operator/impl.parameter GEN-39b
impl const fn show(v: atomic<Share>) -> str => "value" #! operator/impl.role GEN-39b
impl fn show(v: atomic<Option?>) -> str => "maybe" #! operator/impl.parameter GEN-39b
impl fn show(v: atomic<Unrelated>) -> str => "other" #! operator/impl.parameter GEN-39b
"#
        ),
    )]);
}

/// GEN-39a, GEN-4a, UNIT-2/3, FN-17, LEX-10: a callback and a direct
/// call both use the public name and signature. An alias binds no candidate.
#[test]
fn imported_dispatch_is_a_graph_function_with_candidates() {
    let checked = marked(&[
        (
            "prices.hgl",
            r#"module prices
export abstract struct Instrument { id: str }
export struct Share : Instrument {}
export dispatch label(what: atomic<Instrument>) -> str
dispatch private_label(what: atomic<Instrument>)
"#,
        ),
        (
            "m.hgl",
            r#"module m
use prices::{Instrument, Share, label}
impl fn label(held: atomic<Share>) -> str => held.id
fn dispatch(f: fn(atomic<Instrument>) -> str, x: atomic<Instrument>) -> str => f(x)
fn apply(x: atomic<Instrument>) -> str => dispatch(label, x)
fn direct(x: atomic<Share>) -> str => label(what: x)
fn literal() -> str => label(Share(id: "a"))
fn fields(x: Share) -> str => label(x) #! type/type.mismatch EXPR-5
const fn value(x: Share) -> str => label(x) #! function-kind/call.role FN-3
fn runtime(x: atomic<Share>) -> str {
    when valid(x) { return label(x) } #! function-kind/call.role FN-3
}
"#,
        ),
        (
            "other.hgl",
            r#"module other
use prices as label
use prices::{private_label} #! module/import.private UNIT-2
impl fn label(held: atomic<label::Share>) -> str => held.id #! operator/impl.unknown_operator GEN-4
"#,
        ),
    ]);
    let candidate = checked.program.module("m").unwrap().declarations[0].kind;
    let (_, Some(target)) = candidate.candidate().unwrap() else {
        panic!("unbound candidate")
    };
    assert_eq!(
        checked.program.modules[target.module].declarations[target.declaration].kind,
        DeclarationKind::Dispatch
    );
}

/// GEN-39a.3–5, TST-1: test-local declarations, no result, and no FN-4 pair.
#[test]
fn local_dispatch_and_the_public_result() {
    marked(&[(
        "m.hgl",
        &format!(
            "module m\n{TYPES}{}",
            r#"
dispatch sink(x: atomic<Instrument>)
impl fn sink(x: atomic<Share>) {}
const fn sink() -> i64 => 1 #! name/name.duplicate UNIT-5
test first {
    dispatch named(x: atomic<Instrument>) -> str => x.id
    impl fn named(x: atomic<Share>) -> str => "share"
    assert eval named(x: [Share(id: "a")]) == ["share"]
}
test second {
    dispatch named(x: atomic<Instrument>) -> str
    impl fn named(x: atomic<Option>) -> str => "option"
}
dispatch cost<const live: bool = true>{scale: f64 = 1.0}(x: atomic<Instrument>) -> f64?
impl fn cost{scale: f64}(y: atomic<Share>) -> f64 => scale
fn use_cost(x: atomic<Share>) -> f64? => cost(x)
impl fn cost<const other: bool>{scale: f64}(x: atomic<Option>) -> f64 => scale #! operator/impl.parameter GEN-39b
impl fn cost{scale: f64, width: i64}(x: atomic<Future>) -> f64 => scale #! operator/impl.parameter GEN-39b
impl fn cost{scale: f64}(x: atomic<Future>) -> str => "wrong" #! operator/impl.result GEN-6
"#
        ),
    )]);
}

/// GEN-39b.7, GEN-18: a renamed callback may rely on the same law alone.
#[test]
fn a_candidate_cannot_add_a_function_law() {
    marked(&[(
        "m.hgl",
        &format!(
            "module m\n{TYPES}{}",
            r#"
dispatch fold(x: atomic<Instrument>, f: const fn(i64, i64) -> i64) -> i64 requires associative(f)
impl fn fold(y: atomic<Share>, g: const fn(i64, i64) -> i64) -> i64 requires associative(g) => 1
impl fn fold(y: atomic<Option>, g: const fn(i64, i64) -> i64) -> i64 requires commutative(g) => 2 #! operator/impl.parameter GEN-39b
"#
        ),
    )]);
}
