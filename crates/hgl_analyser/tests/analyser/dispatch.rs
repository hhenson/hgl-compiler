//! GEN-39a/b: the analyser checks declarations even in an uncalled library.

use crate::common::{as_annotated, body, marked, module, spec_hgl};
use hgl_analyser::DeclarationKind;
use hgl_analyser::hir::{ExprKind, walk_statements};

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
    let checked = as_annotated("m.hgl", &source);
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

/// GEN-39a, GEN-4a, NATIVE-1, UNIT-2/3, FN-17, LEX-10: a callback and a direct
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
native impl fn label(x: atomic<Share>) -> str #! operator/impl.unknown_operator GEN-4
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
    let checked = marked(&[(
        "m.hgl",
        &format!(
            "module m\n{TYPES}{}",
            r#"
dispatch sink(x: atomic<Instrument>)
native impl fn sink(x: atomic<Share>) #! operator/impl.unknown_operator GEN-4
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
    let mut calls = Vec::new();
    walk_statements(&body(&checked, "use_cost").statements, &mut |expr| {
        if matches!(expr.kind, ExprKind::Call { .. }) {
            calls.push(expr.ty.to_string());
        }
    });
    assert_eq!(calls, ["f64?"]);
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
dispatch either(x: atomic<Instrument>, f: const fn(i64, i64) -> i64) -> i64 requires associative(f) || commutative(f)
impl fn either(y: atomic<Share>, g: const fn(i64, i64) -> i64) -> i64 requires associative(g) || commutative(g) => 1
impl fn either(y: atomic<Option>, g: const fn(i64, i64) -> i64) -> i64 requires associative(g) => 2 #! operator/impl.parameter GEN-39b
dispatch mixed<T>(x: atomic<Instrument>, f: const fn(i64, i64) -> i64, a: T) requires associative(f) || T == i64
impl fn mixed<U>(y: atomic<Share>, g: const fn(i64, i64) -> i64, b: U) requires associative(g) || U == i64 {}
impl fn mixed<U>(y: atomic<Option>, g: const fn(i64, i64) -> i64, b: U) requires associative(g) || U == str {} #! operator/impl.parameter GEN-39b
impl fn fold(y: atomic<Option>, g: const fn(i64, i64) -> i64) -> i64 requires commutative(g) => 2 #! operator/impl.parameter GEN-39b
"#
        ),
    )]);
}

/// GEN-39b, GEN-6b/d: infer through the applied parent of the selector.
#[test]
fn a_candidate_binds_the_dispatch_from_its_parent() {
    marked(&[(
        "m.hgl",
        r#"module m
abstract struct Base<T> { value: T }
struct Child : Base<i64> {}
dispatch read<T>(x: atomic<Base<T>>) -> T
impl fn read(x: atomic<Child>) -> str => "s" #! operator/impl.result GEN-6
impl fn read(x: atomic<Base<i64>>) -> i64 => 1 #! operator/impl.default GEN-39b
dispatch restricted<T>(x: atomic<Base<T>>) requires T in {str}
impl fn restricted(x: atomic<Child>) {} #! operator/impl.requires GEN-6
"#,
    )]);
}

/// GEN-39b.2, GEN-6b: each member of the set fixes A, even where B varies.
#[test]
fn a_selector_set_keeps_each_common_binding() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct Base<A, B> {
    first: A
    second: B
}
struct C : Base<i64, str> {}
struct D : Base<i64, bool> {}
dispatch d<A, B>(x: atomic<Base<A, B>>, a: A)
impl fn d<U>(x: atomic<U>, a: i64) requires U in {C, D} {}
impl fn d<U>(x: atomic<U>, a: bool) requires U in {C, D} {} #! operator/impl.parameter GEN-39b
dispatch law<A, B, V>(x: atomic<Base<A, B>>, f: const fn(i64, i64) -> i64, a: V) requires associative(f) || B == str
impl fn law<U, W>(x: atomic<U>, g: const fn(i64, i64) -> i64, a: W) requires U in {C, D} && (associative(g) || W == str) {} #! operator/impl.parameter GEN-39b
"#,
    )]);
    assert_eq!(checked.findings[0].primary, "a");
    // GEN-18, GEN-39b.7: B varies with the selector. W is independent.
    assert_eq!(checked.findings[1].primary, "g");
}

/// GEN-6b, GEN-39b.2: check a repeated type within each parent even
/// when another binding differs between the alternatives.
#[test]
fn a_repeated_selector_argument_is_checked_in_each_parent() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct Base<A, B, T> {
    first: A
    second: B
    third: T
}
struct C : Base<i64, i64, str> {}
struct D : Base<i64, i64, bool> {}
struct E : Base<i64, bool, str> {}
dispatch d<A, B>(x: atomic<Base<A, A, B>>, a: A)
impl fn d<U>(x: atomic<U>, a: i64) requires U in {C, D} {}
impl fn d<U>(x: atomic<U>, a: i64) requires U in {C, E} {} #! operator/impl.parameter GEN-39b
"#,
    )]);
    assert_eq!(checked.findings[0].primary, "x");
}

/// GEN-6b, GEN-39b.2: a sibling supplies N for each parent's N + 1.
#[test]
fn selector_parents_use_a_sibling_length() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct Base<A, B, T> {
    first: A
    second: B
    third: T
}
struct C : Base<i64, i64, list<i64, 3>> {}
struct D : Base<i64, i64, list<i64, 3>> {}
struct E : Base<i64, i64, list<i64, 4>> {}
struct F : Base<i64, i64, list<i64, 4>> {}
dispatch d<A, const N: i64>(x: atomic<Base<A, A, list<i64, N + 1>>>, a: list<i64, N>)
impl fn d<U>(x: atomic<U>, a: list<i64, 2>) requires U in {C, D} {}
impl fn d<U>(x: atomic<U>, a: list<i64, 2>) requires U in {E, F} {} #! operator/impl.parameter GEN-39b
"#,
    )]);
    assert_eq!(checked.findings[0].primary, "x");
}

/// GEN-39b.6–7, GEN-17, GEN-23: compare options, packs and ordinary
/// inputs after binding, keeping the location of a conflicting input.
#[test]
fn the_other_inputs_accept_every_public_call() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct S { id: str }
struct C : S {}
dispatch paired<T>(x: atomic<S>, a: T, b: T?)
impl fn paired<U>(x: atomic<C>, a: U, b: U) {} #! operator/impl.parameter GEN-39b
dispatch same<T>(x: atomic<S>, a: T, b: T)
impl fn same(x: atomic<C>, a: i64, b: str) {} #! operator/impl.parameter GEN-39b
dispatch keyed<T, const k: T>(x: atomic<S>, a: T)
impl fn keyed<const k: bool>(x: atomic<C>, a: i64) {} #! operator/impl.parameter GEN-39b
dispatch optional<T, const k: T?>(x: atomic<S>, a: T)
impl fn optional<U, const k: U>(x: atomic<C>, a: U) {} #! operator/impl.parameter GEN-39b
dispatch many(x: atomic<S>, xs: ...i64)
impl fn many(x: atomic<C>, xs: ...i64{1}) {} #! operator/impl.parameter GEN-39b
"#,
    )]);
    let names: Vec<_> = checked
        .findings
        .iter()
        .map(|finding| finding.primary.as_str())
        .collect();
    assert_eq!(names, ["b", "b", "k", "k", "xs"]);
}

/// GEN-10c, GEN-17b, GEN-39b.7: compare effective reflected widths and
/// read the key of a sibling input in the candidate's own pack.
#[test]
fn reflected_packs_share_bounds_and_members() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct S { id: str }
struct C : S {}
dispatch callback<...Ps>(x: atomic<S>, f: const fn(...{Ps}) -> i64)
impl fn callback<...Qs>(x: atomic<C>, g: const fn(...{Qs}) -> i64) {}
impl fn callback<...Qs{1}>(x: atomic<C>, g: const fn(...{Qs}) -> i64) {} #! operator/impl.parameter GEN-39b
dispatch one<...Ps{1}>(x: atomic<S>, f: const fn(...{Ps}) -> i64)
impl fn one<...Qs>(x: atomic<C>, g: const fn(...{Qs}{1}) -> i64) {}
dispatch fixed<...Ps>(x: atomic<S>, f: const fn(...{Ps}{1}) -> i64, h: const fn(...{Ps}) -> i64)
impl fn fixed<...Qs{1}>(x: atomic<C>, g: const fn(...{Qs}) -> i64, h: const fn(...{Qs}) -> i64) {}
impl fn fixed<...Qs>(x: atomic<C>, g: const fn(...{Qs}) -> i64, h: const fn(...{Qs}) -> i64) {}
dispatch member<...Ps, const key: str = "item">(x: atomic<S>, f: const fn(...{Ps}) -> i64, a: Ps[key])
impl fn member<...Qs, const key: str>(x: atomic<C>, g: const fn(...{Qs}) -> i64, a: Qs[key]) {}
"#,
    )]);
    assert_eq!(checked.findings[0].primary, "g");
}

/// GEN-17b, GEN-18, GEN-39b.7: a member in a law alternative refers to
/// the same reflected input and key as the sibling parameter.
#[test]
fn law_alternatives_share_the_candidates_pack_scope() {
    marked(&[(
        "m.hgl",
        r#"module m
abstract struct S { id: str }
struct C : S {}
dispatch member<...Ps, const key: str = "item">(x: atomic<S>, f: const fn(...{Ps}) -> i64, a: Ps[key], op: const fn(i64, i64) -> i64) requires associative(op) || Ps[key] == i64
impl fn member<...Qs, const key: str>(x: atomic<C>, g: const fn(...{Qs}) -> i64, a: Qs[key], op: const fn(i64, i64) -> i64) requires associative(op) || Qs[key] == i64 {}
"#,
    )]);
}
