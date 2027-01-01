//! GEN-39a–d: declarations in libraries and choices at program entries.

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
    // GEN-39a.4: suggest the whole concrete type at a plain connection.
    let plain = checked
        .findings
        .iter()
        .find(|f| f.code == "type/type.mismatch")
        .unwrap();
    assert!(plain.message.contains("atomic<Share>"));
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

/// GEN-39b.7, GEN-18, GEN-36: a renamed callback may rely on the same
/// law under the same condition, including either spelling of inequality.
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
dispatch different<T>(x: atomic<Instrument>, f: const fn(i64, i64) -> i64, a: T) requires associative(f) || T != i64
impl fn different<U>(y: atomic<Share>, g: const fn(i64, i64) -> i64, b: U) requires associative(g) || !(U == i64) {}
impl fn different<U>(y: atomic<Future>, g: const fn(i64, i64) -> i64, b: U) requires associative(g) || !(i64 == U) {}
impl fn different<U>(y: atomic<Option>, g: const fn(i64, i64) -> i64, b: U) requires associative(g) || !(U == str) {} #! operator/impl.parameter GEN-39b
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

/// GEN-39b.7–8: a candidate asks for more where it drops a `?` inside a type,
/// or takes two inputs of different types as one.
#[test]
fn a_candidates_own_parameters_cannot_narrow_the_other_inputs() {
    marked(&[(
        "m.hgl",
        r#"module m
abstract struct S { id: i64 }
struct C : S {}
dispatch nested<T>(x: atomic<S>, a: T, b: list<T?>)
impl fn nested<U>(x: atomic<C>, a: U, b: list<U>) {} #! operator/impl.parameter GEN-39b
dispatch kept<T>(x: atomic<S>, a: T, b: list<T?>)
impl fn kept<U>(x: atomic<C>, a: U, b: list<U?>) {}
dispatch diff(x: atomic<S>, a: i64, b: str)
impl fn diff<W>(x: atomic<C>, a: W, b: W) {} #! operator/impl.parameter GEN-39b
dispatch apart(x: atomic<S>, a: i64, b: str)
impl fn apart<V, W>(x: atomic<C>, a: V, b: W) {}
dispatch loose(x: atomic<S>, a: list<i64?>, b: list<i64?>)
impl fn loose<U>(x: atomic<C>, a: list<U?>, b: list<U>) {}
"#,
    )]);
}

/// GEN-39b.6-8, TYPE-9, TYPE-14: each use of a candidate's own type parameter
/// counts by its own wrapper, an option's type and a pack's element included.
#[test]
fn a_candidates_own_parameter_is_one_type_at_each_use() {
    marked(&[(
        "m.hgl",
        r#"module m
abstract struct S { id: i64 }
struct C : S {}
dispatch row(x: atomic<S>, a: tuple<i64, i64?, i64?>)
impl fn row<U>(x: atomic<C>, a: tuple<U, U?, U>) {} #! operator/impl.parameter GEN-39b
dispatch row_kept(x: atomic<S>, a: tuple<i64, i64?, i64>)
impl fn row_kept<U>(x: atomic<C>, a: tuple<U, U?, U>) {}
dispatch whole(x: atomic<S>, a: atomic<C>, b: atomic<C>)
impl fn whole<U>(x: atomic<C>, a: U, b: atomic<U>) {}
dispatch keyed<const k: str>(x: atomic<S>, a: i64)
impl fn keyed<U, const k: U>(x: atomic<C>, a: U) {} #! operator/impl.parameter GEN-39b
dispatch keyed_kept<const k: i64>(x: atomic<S>, a: i64)
impl fn keyed_kept<U, const k: U>(x: atomic<C>, a: U) {}
dispatch many(x: atomic<S>, a: i64, xs: ...str)
impl fn many<U>(x: atomic<C>, a: U, xs: ...U) {} #! operator/impl.parameter GEN-39b
dispatch many_kept(x: atomic<S>, a: i64, xs: ...i64)
impl fn many_kept<U>(x: atomic<C>, a: U, xs: ...U) {}
"#,
    )]);
}

/// GEN-39b.2: parentheses around the selector's type change nothing.
#[test]
fn a_grouped_selector_type_is_bounded() {
    marked(&[(
        "m.hgl",
        r#"module m
abstract struct S { id: i64 }
struct C : S {}
struct D : S {}
dispatch label(x: atomic<S>) -> str
impl fn label<T>(x: atomic<T>) -> str requires (T) is C => "c"
impl fn label<T>(x: atomic<T>) -> str requires (T) in {D} => "d"
"#,
    )]);
}

/// FN-15, FN-16: a mode that a temporal candidate or a graph cannot mark has
/// its own code, at the mark. GEN-39b.4 is of the selector's type.
#[test]
fn a_mode_on_a_candidates_selector_has_the_code_of_the_mode() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct S { id: i64 }
struct C : S {}
struct D : S {}
dispatch touch(x: atomic<S>) -> i64
impl fn touch(var x: atomic<C>) -> i64 => 1 #! function-kind/parameter.var FN-15
impl fn touch(ref x: atomic<D>) -> i64 => 2 #! function-kind/ref.position FN-16
"#,
    )]);
    let marks: Vec<_> = checked
        .findings
        .iter()
        .map(|finding| finding.primary.as_str())
        .collect();
    assert_eq!(marks, ["var", "ref"]);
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

/// GEN-39c.1–4: inspect the table even for descendants never constructed.
/// A sibling test supplies the exact candidate for Future (TST-1).
#[test]
fn the_selector_alone_orders_the_choices() {
    let checked = marked(&[(
        "m.hgl",
        &format!(
            "module m\n{TYPES}{}",
            r#"
struct Bond : Instrument {}
abstract struct Contract : Derivative {}
struct Swap : Contract {}
struct Listed<A> : Instrument { price: A }
dispatch label(what: atomic<Instrument>) -> str => what.id
impl fn label(what: atomic<Derivative>) -> str => "parent"
impl fn label(what: atomic<Contract>) -> str => "near"
impl fn label<T>(what: atomic<T>) -> str requires T in {Share, Future, Option} => "list"
impl fn label<A>(what: atomic<Listed<A>>) -> str => "generic"
impl fn label(what: atomic<Listed<i64>>) -> str => "priced"
test provider {
    impl fn label(what: atomic<Future>) -> str => "exact"
    assert true
}
test consumer {
    assert eval label(what: [Share(id: "a")]) == ["list"]
}
"#
        ),
    )]);
    let [table] = checked.program.dispatch_tables.as_slice() else {
        panic!("{}", checked.report)
    };
    let chosen = |name: &str| {
        let (_, target) = table
            .choices
            .iter()
            .find(|(ty, _)| ty.to_string() == name)
            .unwrap();
        let (m, d) = target.declaration;
        let module = &checked.program.modules[m];
        let hgl_analyser::Detail::Callable(sig) = &module.details[d] else {
            unreachable!()
        };
        sig.parameters[0].ty.to_string()
    };
    assert_eq!(chosen("Future"), "atomic<Future>");
    assert_eq!(chosen("Option"), "atomic<T>");
    assert_eq!(chosen("Share"), "atomic<T>");
    assert_eq!(chosen("Bond"), "atomic<Instrument>");
    assert_eq!(chosen("Swap"), "atomic<Contract>");
    assert_eq!(chosen("Listed<i64>"), "atomic<Listed<i64>>");
}

/// GEN-39c.5–6: specializing a second input does not break a tie.
/// The default cannot resolve it either. A requirement can separate them.
#[test]
fn a_second_parameter_filters_but_does_not_rank() {
    marked(&[(
        "m.hgl",
        r#"module m
abstract struct Instrument {}
struct Share : Instrument {}
dispatch pair<T>(what: atomic<Instrument>, v: T) -> str => "other"
impl fn pair(what: atomic<Share>, v: i64) -> str => "number"
impl fn pair<T>(what: atomic<Share>, v: T) -> str => "any"
dispatch split<T>(what: atomic<Instrument>, v: T) -> str
impl fn split(what: atomic<Share>, v: i64) -> str => "number"
impl fn split<T>(what: atomic<Share>, v: T) -> str requires !(T == i64) => "other"
fn both(x: atomic<Instrument>) -> str => pair<i64>(x, 1)
fn one(x: atomic<Instrument>) -> str => split<i64>(x, 1)
test call {
    assert eval both(x: [Share()]) == ["number"] #! operator/operator.ambiguous GEN-39c
    assert eval one(x: [Share()]) == ["number"]
}
"#,
    )]);
}

/// GEN-39c.7, GEN-39d.2, GEN-42: follow the default for an unknown
/// descendant only on the abstract call. Group all gaps at the entry.
#[test]
fn a_default_with_a_nested_call() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct Item {}
struct A : Item {}
struct B : Item {}
dispatch absent(x: atomic<Item>) -> str
dispatch outer(x: atomic<Item>) -> str => absent(x)
impl fn outer<T>(x: atomic<T>) -> str requires T in {A, B} => "ok"
fn concrete(x: atomic<A>) -> str => outer(x)
fn literal() -> str => outer(A())
fn general(x: atomic<Item>) -> str => outer(x)
test calls {
    assert eval concrete(x: [A()]) == ["ok"]
    assert eval literal() == ["ok"]
    assert eval general(x: [A()]) == ["ok"] #! operator/impl.missing GEN-39d
}
"#,
    )]);
    let report = &checked.findings[0];
    assert_eq!(report.primary, "general");
    for part in ["absent", "A", "B"] {
        assert!(report.message.contains(part), "{}", report.message);
    }
}

/// GEN-39d.4–5, SVC-11: the bound adaptor is a root of its own.
/// The generic value option distinguishes the two tables.
#[test]
fn bound_adaptor_and_value_option() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct Item {}
struct A : Item {}
dispatch tag<const live: bool = true>(x: atomic<Item>) -> str
impl fn tag<const live: bool>(x: atomic<A>) -> str requires live => "on"
feed labels() -> str
channel items() -> atomic<Item>
adaptor stream serves labels { labels = tag{live: false}(items()) }
fn active(x: atomic<Item>) -> str => tag(x)
test reads {
    bind stream #! operator/impl.missing GEN-39d
    assert eval active(x: [A()]) == ["on"]
}
"#,
    )]);
    assert_eq!(checked.findings[0].primary, "stream");
    assert!(checked.findings[0].message.contains("false"));
}

/// GEN-39d.1,5: a private descendant through two imports counts.
/// A type test drops the call entirely in the other instance (CTRL-16).
#[test]
fn transitive_imports_and_the_checked_instance() {
    let checked = marked(&[
        (
            "base.hgl",
            r#"module base
export abstract struct Item { id: str }
struct Hidden : Item {}
export struct Visible : Item {}
export dispatch describe(x: atomic<Item>) -> str
impl fn describe(x: atomic<Visible>) -> str => x.id
"#,
        ),
        (
            "middle.hgl",
            r#"module middle
use base::{Item, Visible, describe}
struct Hidden : Item {}
fn selected<T>(x: atomic<Item>, v: T) -> str =>
    if T is i64 { describe(x) } else { x.id }
export fn number() -> str => selected(Visible(id: "a"), 1)
export fn text() -> str => selected(Visible(id: "a"), "one")
"#,
        ),
        (
            "m.hgl",
            r#"module m
use middle::{number, text}
test instances {
    assert eval text() == ["a"]
    assert eval number() == ["a"] #! operator/impl.missing GEN-39d
}
"#,
        ),
    ]);
    for name in ["base::Hidden", "middle::Hidden"] {
        assert!(
            checked.findings[0].message.contains(name),
            "{}",
            checked.report
        );
    }
}

/// GEN-39c.3,6: incomparable parents tie, even if another parent
/// above one of them also matches.
#[test]
fn unrelated_parents_remain_ambiguous() {
    marked(&[(
        "m.hgl",
        r#"module m
abstract struct Item {}
abstract struct Left : Item {}
abstract struct Near : Left {}
abstract struct Right : Item {}
struct Single : Near {}
struct Both : Near, Right {}
dispatch side(x: atomic<Item>) -> str
impl fn side(x: atomic<Left>) -> str => "left"
impl fn side(x: atomic<Near>) -> str => "near"
impl fn side(x: atomic<Right>) -> str => "right"
test tied {
    assert eval side(x: [Single()]) == ["near"] #! operator/operator.ambiguous GEN-39c
}
"#,
    )]);
}

/// GEN-39c.6–7: the call in the selected implementation reaches a
/// second dispatch. Neither partially written selector dominates.
#[test]
fn crossing_generic_selectors_in_a_chosen_body() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct Item {}
struct Entry<X, Y> : Item {
    first: X
    second: Y
}
dispatch inner(x: atomic<Item>) -> str => "other"
impl fn inner<X>(x: atomic<Entry<X, str>>) -> str => "text"
impl fn inner<Y>(x: atomic<Entry<i64, Y>>) -> str => "number"
dispatch outer(x: atomic<Item>) -> str
impl fn outer(x: atomic<Entry<i64, str>>) -> str => inner(x)
test both {
    assert eval outer(x: [Entry(first: 1, second: "a")]) == ["text"] #! operator/operator.ambiguous GEN-39c
}
"#,
    )]);
    assert!(checked.findings[0].message.contains("inner"));
}

/// GEN-39c.3,6: two paths to one implementation are one choice.
#[test]
fn a_diamond_reaches_one_parent() {
    marked(&[(
        "m.hgl",
        r#"module m
abstract struct Item {}
abstract struct Parent : Item {}
abstract struct Left : Parent {}
abstract struct Right : Parent {}
struct Both : Left, Right {}
dispatch side(x: atomic<Item>) -> str
impl fn side(x: atomic<Parent>) -> str => "parent"
test diamond {
    assert eval side(x: [Both()]) == ["parent"]
}
"#,
    )]);
}

/// GEN-39d.1–2, SVC-11: three unconstructed applications of Entry come
/// from a specialized field, a binding and the entry's type argument.
#[test]
fn an_application_uses_types_in_fields_and_at_its_root() {
    let checked = marked(&[(
        "app.hgl",
        r#"application app
abstract struct Item {}
struct A : Item {}
struct Entry<T> : Item { value: T }
struct Box<T> { child: Entry<T> }
struct Holder { boxed: Box<i64> }
dispatch label(x: atomic<Item>) -> str
impl fn label(x: atomic<A>) -> str => "a"
publish sent<T>(value: T)
adaptor every<T> serves sent<T> {}
fn entry<T>() -> str requires T in struct => label(A())
bind every<Entry<bool>>
eval entry<Entry<str>>() #! operator/impl.missing GEN-39d
"#,
    )]);
    for name in ["Entry<i64>", "Entry<bool>", "Entry<str>"] {
        assert!(
            checked.findings[0].message.contains(name),
            "{}",
            checked.report
        );
    }
}

/// GEN-39d.5, TST-1: the ordinary helper chooses a different operator
/// candidate in the test, and only that candidate calls the dispatch.
#[test]
fn a_test_selects_inside_an_ordinary_helper() {
    marked(&[(
        "m.hgl",
        r#"module m
abstract struct Item {}
struct A : Item {}
dispatch missing(x: atomic<Item>) -> str
operator pick<T>(x: T) -> str
impl fn pick<T>(x: T) -> str => "production"
fn helper(x: i64) -> str => pick(x)
test scoped {
    impl fn pick(x: i64) -> str => missing(A())
    assert eval helper(x: [1]) == ["test"] #! operator/impl.missing GEN-39d
}
"#,
    )]);
}

/// GEN-10, GEN-39c.1, GEN-39d.4: packs share an unknown scalar slot.
/// Their entries decide admission and reach the selected implementation.
#[test]
fn packs_choose_and_name_separate_instances() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct Item {}
struct A : Item {}
dispatch label<...Ts>(x: atomic<Item>, values: ...Ts) -> str
impl fn label<...Us>(x: atomic<A>, values: ...Us) -> str requires each U in types(Us) { U == i64 } => "numbers"
fn numbers() -> str => label(A(), 1)
fn words() -> str => label(A(), "word")
test calls {
    assert eval numbers() == ["numbers"]
    assert eval words() == ["words"] #! operator/impl.missing GEN-39d
}
"#,
    )]);
    assert!(
        checked.findings[0].message.contains("label<[str]>"),
        "{}",
        checked.report
    );
    let tables = &checked.program.dispatch_tables;
    assert_eq!(tables.len(), 2);
    let (_, target) = tables
        .iter()
        .flat_map(|table| &table.choices)
        .next()
        .unwrap();
    assert_eq!(target.type_packs[0].types[0].to_string(), "i64");
}

/// GEN-39d.5, FN-17: passing a function counts even if the helper
/// ignores it. The selector is unknown at that reference.
#[test]
fn an_unused_function_argument_counts() {
    marked(&[(
        "m.hgl",
        r#"module m
abstract struct Item {}
struct A : Item {}
dispatch missing(x: atomic<Item>) -> str
fn ignore(f: fn(atomic<Item>) -> str) -> str => "unused"
fn entry() -> str => ignore(missing)
test callback {
    assert eval entry() == ["unused"] #! operator/impl.missing GEN-39d
}
"#,
    )]);
}

/// GEN-10c, GEN-39c.1: the selector supplies the pack. Only the
/// two-entry application meets the candidate's declared width.
#[test]
fn a_selector_capture_must_fit_its_pack() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct Item {}
struct Packed<...Ts> : Item {}
dispatch pair(x: atomic<Item>) -> str
impl fn pair<...Us{2}>(x: atomic<Packed<...Us>>) -> str => "pair"
fn single() -> str => pair(Packed<i64>())
fn double() -> str => pair(Packed<i64, str>())
test width {
    assert eval double() == ["pair"] #! operator/impl.missing GEN-39d
}
"#,
    )]);
    let message = &checked.findings[0].message;
    assert!(message.contains("Packed<i64>"), "{message}");
    assert!(!message.contains("Packed<i64, str>"), "{message}");
}

/// GEN-39c.3: expand both selectors to the same width for ranking.
/// Only the first pattern fixes the leading entry.
#[test]
fn a_written_pack_prefix_outranks_a_whole_capture() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct Item {}
struct Packed<...Ts> : Item {}
dispatch label(x: atomic<Item>) -> str
impl fn label<...Ts>(x: atomic<Packed<i64, ...Ts>>) -> str => "prefix"
impl fn label<...Us>(x: atomic<Packed<...Us>>) -> str => "whole"
fn entry() -> str => label(Packed<i64, str>())
test ranked {
    assert eval entry() == ["prefix"]
}
"#,
    )]);
    let choices = &checked.program.dispatch_tables[0].choices;
    let (_, target) = choices
        .iter()
        .find(|(ty, _)| ty.to_string() == "Packed<i64, str>")
        .unwrap();
    let suffix = &target.type_packs[0].types;
    assert_eq!(suffix.len(), 1);
    assert_eq!(suffix[0].to_string(), "str");
}

/// GEN-6a/b, GEN-39c.1: a homogeneous pack checks each public entry.
#[test]
fn a_fixed_homogeneous_candidate_checks_the_entire_pack() {
    marked(&[(
        "m.hgl",
        r#"module m
abstract struct Item {}
struct A : Item {}
dispatch pair<...Ts{2}>(x: atomic<Item>, values: ...Ts) -> str
impl fn pair(x: atomic<A>, values: ...i64{2}) -> str => "numbers"
fn numbers() -> str => pair(A(), 1, 2)
fn mixed() -> str => pair(A(), 1, "word")
test pairs {
    assert eval numbers() == ["numbers"]
    assert eval mixed() == ["mixed"] #! operator/impl.missing GEN-39d
}
"#,
    )]);
}

/// GEN-17, GEN-39d.2: equal types with different keys name different
/// instances, even within the same program.
#[test]
fn missing_named_packs_identify_their_keys() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct Item {}
struct A : Item {}
dispatch label<...Ts>(x: atomic<Item>, values: ...{Ts}) -> str
fn first() -> str => label(A(), a: 1)
fn second() -> str => label(A(), b: 1)
test names {
    assert eval first() == ["a"] #! operator/impl.missing GEN-39d
    assert eval second() == ["b"] #! operator/impl.missing GEN-39d
}
"#,
    )]);
    for (entry, name) in [("first", "label<[a: i64]>"), ("second", "label<[b: i64]>")] {
        let report = checked
            .findings
            .iter()
            .find(|report| report.primary == entry)
            .unwrap();
        assert!(report.message.contains(name), "{}", report.message);
    }
}

/// GEN-39g.1–3, GEN-42: a helper taking Share reaches only the terminating
/// block. The helper taking Instrument can get back to its caller.
#[test]
fn rounds_in_the_pinned_fragments() {
    let samples = spec_hgl();
    let sample = |start: &str| {
        samples
            .iter()
            .find(|s| s.text.trim_start().starts_with(start))
            .unwrap()
            .text
            .as_str()
    };
    // The key comes from map, the indexed leg from the captured selector.
    let basket = sample("module examples.dispatch_basket");
    let checked = as_annotated("basket.hgl", basket);
    assert_eq!(checked.program.dispatch_tables[0].rounds.len(), 2);

    let parts = sample("module examples.dispatch_parts");
    let helper = sample("test by_helper {");
    let checked = as_annotated("parts.hgl", &format!("{parts}\n{helper}"));
    assert_eq!(checked.findings[0].primary, "worth");

    // GEN-39g.2,5: the unknown struct reaches the block even though every
    // known struct has a candidate. FN-3 must not report a second error.
    let block = sample("test by_block {");
    let source = format!(
        "module m\nabstract struct Instrument {{ id: str }}\nstruct Share : Instrument {{}}\n{block}"
    );
    let checked = as_annotated("m.hgl", &source);
    assert_eq!(checked.findings[0].primary, "named");
}

/// GEN-39g.1,4: even a concrete selector requires a switch on a round.
/// Both the let and the null test preserve the projected field.
#[test]
fn a_concrete_part_still_switches() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct Item {}
struct Link : Item { next: atomic<Link?> = null }
dispatch size_of(x: atomic<Item>) -> i64
impl fn size_of(x: atomic<Link>) -> i64 {
    let tail = x.next
    return if tail != null { size_of(tail) + 1 } else { 1 }
}
fn count_links(x: atomic<Link>) -> i64 => size_of(x)
test links {
    assert eval count_links(x: [Link()]) == [1]
}
"#,
    )]);
    assert_eq!(checked.program.dispatch_tables[0].rounds.len(), 1);
}

/// GEN-39g.2–3: a terminating ordinary condition cannot justify giving the
/// whole selector back. A function argument counts even when ignored.
#[test]
fn an_alias_and_a_bare_function_do_not_show_parts() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct Item {}
struct A : Item {}
struct B : Item {}
dispatch label(x: atomic<Item>) -> str
fn ignore(f: fn(atomic<Item>) -> str) -> str => "unused"
impl fn label(x: atomic<A>) -> str {
    let same = x
    return if false { label(same) } else { "a" } #! operator/dispatch.recursive GEN-39g
}
impl fn label(x: atomic<B>) -> str => ignore(label) #! operator/dispatch.recursive GEN-39g
fn show(x: atomic<Item>) -> str => label(x)
test calls {
    assert eval show(x: [A()]) == ["a"]
    assert eval show(x: [B()]) == ["unused"]
}
"#,
    )]);
    assert!(checked.findings.iter().all(|f| f.primary == "label"));
}

/// GEN-39g.7: an atomic collection leaves its entries and positions plain.
#[test]
fn advise_atomic_elements_at_collection_reads() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct Item {}
struct A : Item {}
dispatch label(x: atomic<Item>) -> str => "item"
fn entry(xs: atomic<dict<str, A>>, key: str) -> str =>
    label(xs[key]) #! type/type.mismatch EXPR-5
fn position(xs: atomic<list<A>>, i: i64) -> str =>
    label(xs[i]) #! type/type.mismatch EXPR-5
"#,
    )]);
    for finding in checked.findings {
        assert!(finding.message.contains("atomic<A>"), "{}", finding.message);
    }
}

/// GEN-39g.2–3: the block's invocation of f closes the round through
/// either a named function or the call inside an anonymous function.
#[test]
fn callbacks_close_rounds_through_the_default() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct Item {}
struct Leaf : Item {}
dispatch d(x: atomic<Item>, f: fn(atomic<Item>) -> str) -> str => f(x)
fn bounce(x: atomic<Item>) -> str => d(x, bounce) #! operator/dispatch.recursive GEN-39g
fn indirect(x: atomic<Item>) -> str =>
    d(x, fn(y: atomic<Item>) => indirect(y)) #! operator/dispatch.recursive GEN-39g
test loop_back {
    assert eval bounce(x: [Leaf()]) == ["leaf"]
    assert eval indirect(x: [Leaf()]) == ["leaf"]
}
"#,
    )]);
    assert!(checked.findings.iter().all(|f| f.primary == "d"));
}

/// GEN-39g.2–3, GEN-42, FN-19: the spread binds the target during the
/// instance read. Only the argument supplying label should be reported.
#[test]
fn a_reflected_spread_keeps_the_supplied_dispatch_site() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct Item {}
struct Leaf : Item {}
fn relay<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> R => f(...args)
dispatch label(x: atomic<Item>) -> str
impl fn label(x: atomic<Leaf>) -> str =>
    relay(label, x) #! operator/dispatch.recursive GEN-39g
fn show(x: atomic<Item>) -> str => label(x)
test spread {
    assert eval show(x: [Leaf()]) == ["leaf"]
}
"#,
    )]);
    assert_eq!(checked.findings[0].primary, "label");
}

/// GEN-39g.2–3, GEN-42: the invoked closure keeps its lexical selector.
/// Even when CTRL-16 introduces f(x) only on rereading the chosen branch,
/// the bare dispatch has just one offending site, where it is supplied.
#[test]
fn invoking_a_callback_does_not_add_another_dispatch_site() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct Item {}
struct Link : Item { next: atomic<Item?> = null }
struct Leaf : Item {}
dispatch worth(x: atomic<Item>, n: i64) -> i64 => n
fn invoke(f: fn(i64) -> i64, n: i64) -> i64 => f(n)
impl fn worth(x: atomic<Link>, n: i64) -> i64 =>
    invoke(fn(i: i64) => worth(not_null(x.next), i), n)
fn value(x: atomic<Item>, n: i64) -> i64 => worth(x, n)
dispatch label(x: atomic<Item>) -> str => "item"
fn apply<T>(f: fn(atomic<Item>) -> str, x: atomic<Item>, v: T) -> str =>
    if T is i64 { f(x) } else { "unused" }
impl fn label(x: atomic<Link>) -> str =>
    apply(label, not_null(x.next), 1) #! operator/dispatch.recursive GEN-39g
fn show(x: atomic<Item>) -> str => label(x)
test calls {
    let link = Link(next: Leaf())
    assert eval value(x: [link], n: [1]) == [1]
    assert eval show(x: [link]) == ["item"]
}
"#,
    )]);
    assert_eq!(checked.findings[0].primary, "label");
    let tables = &checked.program.dispatch_tables;
    assert_eq!(tables.iter().map(|t| t.rounds.len()).sum::<usize>(), 1);
}

/// GEN-39g.1, MAP-2, MAP-7: the list is a dictionary entry. Its child
/// contributes a part, while the second argument reaches the callback whole.
#[test]
fn a_fixed_map_splits_only_the_list_input() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct Item {}
struct Leaf : Item {}
struct Leg { on: atomic<Item?> = null }
struct Basket : Item { groups: atomic<dict<str, list<Leg, 2>>> }
fn quiet<T>(x: i64) -> T { when valid(x) { } }
dispatch worth(x: atomic<Item>) -> i64 => 1
impl fn worth(x: atomic<Basket>) -> i64 {
    let legs = x.groups["pair"]
    let values = map(fn(leg: Leg) => worth(not_null(leg.on)), legs)
    let bad = map(fn(leg: Leg, root: atomic<Basket>) => worth(root), legs, x) #! operator/dispatch.recursive GEN-39g
    let parts = map(fn(leg: Leg, child: atomic<Item>) => worth(child), legs, not_null(legs[0].on))
    let keyed = map(fn(n: i64, child: atomic<Item>) => worth(child), quiet<dict<str, i64>>(1), not_null(legs[0].on))
    return values[0] + bad[1] + parts[0] + keyed["pair"]
}
fn value(x: atomic<Item>) -> i64 => worth(x)
test groups {
    assert eval value(x: [Leaf()]) == [1]
}
"#,
    )]);
    assert_eq!(checked.findings[0].primary, "worth");
    assert_eq!(checked.program.dispatch_tables[0].rounds.len(), 3);
}

/// GEN-39g.1, EXPR-34.9, FN-7, ERR-9. A cast keeps a part. A direct
/// call on the selector still closes a round, reported once across tests.
#[test]
fn a_direct_call_preserves_the_selector_across_views() {
    marked(&[(
        "m.hgl",
        r#"module m
abstract struct Item {}
struct Leaf : Item {}
struct Link : Item { next: atomic<Item?> = null }
dispatch worth(x: atomic<Item>) -> i64 => 1
impl fn worth(x: atomic<Link>) -> i64 {
    let child = not_null(x.next) as Leaf
    let a = worth(not_null(child))
    return a + (fn(y: atomic<Item>) => worth(y))(x) #! operator/dispatch.recursive GEN-39g
}
fn value(x: atomic<Item>) -> i64 => worth(x)
test first { assert eval value(x: [Leaf()]) == [1] }
test second { assert eval value(x: [Leaf()]) == [1] }
"#,
    )]);
}

/// GEN-39e.5, GEN-39g.4: the same written call enters A from B but is
/// on a round only in A. Only A needs the switch.
#[test]
fn a_round_belongs_to_one_caller_instance() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct Item {}
struct A : Item { next: atomic<A?> = null }
struct B : Item { next: atomic<A?> = null }
dispatch depth(x: atomic<Item>) -> i64
impl fn depth<T>(x: atomic<T>) -> i64 requires T in {A, B} {
    let tail = x.next
    return if tail != null { depth(tail) + 1 } else { 1 }
}
fn measure(x: atomic<Item>) -> i64 => depth(x)
test both {
    assert eval measure(x: [B(next: A()), A()]) == [2, 1]
}
"#,
    )]);
    let table = &checked.program.dispatch_tables[0];
    assert_eq!(table.choices.len(), 2);
    let [(caller, _)] = table.rounds.as_slice() else {
        panic!("{:?}", table.rounds)
    };
    let (a, target) = table
        .choices
        .iter()
        .find(|(ty, _)| ty.to_string() == "A")
        .unwrap();
    assert_eq!(caller.declaration, target.declaration);
    let expected = hgl_analyser::instance_set::TypeKey::of(&checked.program, a);
    assert_eq!(
        caller.generics,
        [hgl_analyser::instance_set::GenericArg::Type(expected)]
    );
}

/// GEN-13, GEN-39g: an option past the text budget has no value. The call that
/// gives it is still told from one whose option is not known, in either order.
#[test]
fn an_option_past_the_budget_is_not_an_unknown_one() {
    let long = format!("quote{{first: \"{}\"}}(x)", "a".repeat((1 << 16) + 1));
    let unknown = "relay(\"a\", x)";
    for (left, right) in [(long.as_str(), unknown), (unknown, long.as_str())] {
        let checked = module(&format!(
            "abstract struct Item {{}}
struct Leaf : Item {{}}
const fn shown(const pattern: str) -> i64 {{
    let text = format(pattern)
    if text == \"none\" {{ return 0 }}
    return 1
}}
dispatch quote{{const first: str = \"first\"}}(x: atomic<Item>) -> i64
impl fn quote{{const first: str}}(x: atomic<Leaf>) -> i64 => shown(first)
fn relay(const pattern: str, x: atomic<Item>) -> i64 => quote{{first: pattern}}(x)
fn both(x: atomic<Item>) -> i64 => {left} + {right}
test sum {{ assert eval both(x: [Leaf()]) == [2] }}
"
        ));
        let codes: Vec<_> = checked.findings.iter().map(|found| &*found.code).collect();
        assert_eq!(codes, ["type/generic.instance_limit"]);
        assert_eq!(checked.findings[0].primary, "both");
    }
}

/// GEN-39d.1, TST-1: a specialization belongs to the test that uses it.
#[test]
fn hidden_application() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct Base { id: str }
struct Plain : Base {}
struct Boxed<T> : Base { item: T }
dispatch label(what: atomic<Base>) -> str
impl fn label(what: atomic<Plain>) -> str => "plain"
const fn wrap<T>(id: str, item: T) -> Base => Boxed(id: id, item: item)
fn show(what: atomic<Base>) -> str => label(what)
test plain_only {
    assert eval show(what: [Plain(id: "x")]) == ["plain"]
}
test misses_boxed {
    let hidden: Base = wrap("x", 42)
    assert eval show(what: [hidden]) == ["plain"] #! operator/impl.missing GEN-39d
}
"#,
    )]);
    let message = &checked.findings[0].message;
    assert!(message.contains("Boxed<i64>"), "{message}");
}

/// GEN-39c.3, GEN-5n, GEN-12b: sharing breaks a component tie.
#[test]
fn repeated_variable_selector() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct Instrument {}
struct Pair<A, B> : Instrument {
    first: A
    second: B
}
dispatch same_legs(what: atomic<Instrument>) -> bool
impl fn same_legs<T>(what: atomic<Pair<T, T>>) -> bool => true
impl fn same_legs<A, B>(what: atomic<Pair<A, B>>) -> bool => false
fn check_pair(what: atomic<Pair<i64, i64>>) -> bool => same_legs(what)
test repeated {
    assert eval check_pair(what: [Pair(first: 1, second: 2)]) == [true]
}
"#,
    )]);
    let choices = &checked.program.dispatch_tables[0].choices;
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0].1.generics.len(), 1);
}

/// GEN-39d.1, GEN-8: uses in a module count even outside the entry graph.
#[test]
fn module_specializations() {
    for site in [
        "instantiate wrap<i64>",
        // GEN-8: only the request names the descendant, even in a pack.
        "const fn tag<T>() -> i64 => 1\ninstantiate tag<Boxed<i64>>",
        // GEN-8a: a callback keeps this request out of standalone materialization.
        "const fn tag<T>(x: T, f: const fn(i64) -> i64) -> i64 => f(0)\ninstantiate tag<Boxed<i64>>",
        "const fn tag<...Ts>() -> i64 => 1\ninstantiate tag<str, Boxed<i64>>",
        "operator pack<T>(x: T) -> Base\nimpl const fn pack<T>(x: T) -> Base => Boxed(item: x)\nconst fn unused() -> Base => pack(42)",
        "const hidden: Base = wrap(42)",
        // FN-14, UNIT-13: an anonymous body has its own expression tree.
        "const hidden: Base = (fn() -> Base => wrap(42))()",
        "const fn unused(x: Base = wrap(42)) -> Base => x",
        // UNIT-8: only specialization of the omitted default closes wrap<T?>.
        "const fn take<T>(x: Base = wrap<T?>(null)) -> Base => x\nconst fn unused() -> Base => take<i64>()",
        // FN-20: one condition is concrete at declaration, one only in an instance.
        r#"const fn unused(x: i64) -> i64
    expect accepted(wrap(x)) raises "numeric.out_of_range"
=> x"#,
        r#"const fn unused<T>(x: T) -> T
    expect accepted(wrap(x)) raises "numeric.out_of_range"
=> x
instantiate unused<i64>"#,
        "const fn unused() -> Base => wrap(42)",
        "const fn relay<T>(x: T) -> Base => wrap(x)\nconst fn unused() -> Base => relay(42)",
    ] {
        marked(&[(
            "m.hgl",
            &format!(
                r#"module m
abstract struct Base {{}}
struct Plain : Base {{}}
struct Boxed<T> : Base {{ item: T }}
dispatch label(what: atomic<Base>) -> str
impl fn label(what: atomic<Plain>) -> str => "plain"
const fn wrap<T>(item: T) -> Base => Boxed(item: item)
const fn accepted(x: Base) -> bool => true
{site}
test uncovered {{
    assert eval label(what: [Plain()]) == ["plain"] #! operator/impl.missing GEN-39d
}}
"#
            ),
        )]);
    }
}

/// GEN-39d.1, UNIT-8, TST-1: the same body instance is used in both
/// programs. Only a call that omits x uses the specialized default.
#[test]
fn only_an_omission_adds_the_specialized_descendant() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct Base {}
struct Plain : Base {}
struct Boxed<T> : Base { item: T }
dispatch label(what: atomic<Base>) -> str
impl fn label(what: atomic<Plain>) -> str => "plain"
const fn wrap<T>(item: T) -> Base => Boxed(item: item)
const fn take<T>(x: Base = wrap<T?>(null)) -> Base => x
test supplied {
    let plain = take<i64>(Plain())
    assert eval label(what: [plain]) == ["plain"]
}
test omitted {
    let plain = take<i64>(Plain())
    let hidden = take<i64>()
    assert eval label(what: [plain, hidden]) == ["plain", "plain"] #! operator/impl.missing GEN-39d
}
"#,
    )]);
    let message = &checked.findings[0].message;
    assert!(message.contains("Boxed<i64?>"), "{message}");
}
