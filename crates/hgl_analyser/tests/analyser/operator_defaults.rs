//! Configuration of a selected operator candidate (GEN-6, FN-18, UNIT-8).

use crate::common;
use hgl_analyser::ConfigurationDefaults;
use hgl_analyser::InstanceDefaults;

use common::{body, check, module};
use hgl_analyser::Detail;
use hgl_analyser::hir::{Callee, ExprKind, Stmt};
use hgl_diagnostics::Diagnostics;

#[test]
fn an_inherited_type_query_keeps_public_reflected_keys_and_prefix() {
    // GEN-6/17, TYPE-18: public and candidate packs have independent
    // keys and fixed prefixes. A tuple of their types cannot replace them.
    let checked = module(
        r#"const WHOM: str = "second"
const fn cb(one: i64, second: str) -> bool => true
const fn other(second: i64) -> bool => false
const fn cold<T>() -> list<T> { return [] }
operator tell<...Ps>{tag: Type = type(cold<Ps[WHOM]>())}(f: const fn(...{Ps}) -> bool) -> Type
impl const fn tell<...Qs>{tag: Type}(f: const fn(...{Qs}) -> bool) -> Type => tag
operator suffix<...Ps>{tag: Type = type(cold<Ps[WHOM]>())}(f: const fn(i64, ...{Ps}) -> bool) -> Type
impl const fn suffix<...Qs>{tag: Type}(f: const fn(...{Qs}) -> bool) -> Type => tag
const fn first() -> Type => tell(cb)
const fn second() -> Type => tell(other)
const fn prefix() -> Type => suffix(cb)"#,
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    for (name, keys, text, prefix) in [
        ("first", vec!["one", "second"], "list<str>", 0),
        ("second", vec!["second"], "list<i64>", 0),
        ("prefix", vec!["second"], "list<str>", 1),
    ] {
        let [
            Stmt::Return {
                value: Some(call), ..
            },
        ] = body(&checked, name).statements.as_slice()
        else {
            panic!("expected the inherited-default call");
        };
        let ExprKind::Call {
            callee:
                callee @ Callee::Candidate {
                    operator,
                    operator_generics,
                    operator_type_packs,
                    module,
                    declaration,
                    ..
                },
            ..
        } = &call.kind
        else {
            panic!("expected a selected candidate");
        };
        let [pack] = operator_type_packs.as_slice() else {
            panic!("expected the public reflected pack");
        };
        assert_eq!(
            pack.keys,
            keys.into_iter()
                .map(|key| hgl_analyser::hir::PackKey::Name(key.to_string()))
                .collect::<Vec<_>>()
        );
        assert_eq!(pack.reflected.as_ref().unwrap().fixed, prefix);
        let default = checked
            .program
            .inherited_configuration_default(callee, 0)
            .unwrap();
        let Detail::Callable(candidate) = &checked.program.modules[*module].details[*declaration]
        else {
            panic!("expected the candidate signature");
        };
        let mut diagnostics = Diagnostics::new();
        let placed = checked.program.specialize_operator_default(
            default,
            *operator,
            hgl_analyser::DefaultInputs {
                generics: operator_generics,
                type_packs: operator_type_packs,
                ..Default::default()
            },
            &candidate.parameters[0],
            &mut diagnostics,
        );
        assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
        assert!(
            matches!(&placed.value.kind,
            ExprKind::Literal(hgl_analyser::hir::Value::Type(ty))
                if ty.canonical_spelling() == text),
            "{:#?}",
            placed.value
        );
    }
}

#[test]
fn a_generic_inherited_default_is_held_to_the_selected_parameter() {
    // GEN-6, UNIT-8: a call leaving the configuration out takes the
    // operator's default as a value of the selected parameter's type.
    let checked = module(
        "operator pick<T>{fallback: T = 1}(value: T) -> T
impl const fn pick{fallback: bool}(value: bool) -> bool => fallback
const fn bad() -> bool => pick(false)",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:27 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
}

#[test]
fn supplying_the_configuration_leaves_the_default_unused() {
    // FN-18, GEN-6: the explicit configuration wins. The unused
    // generic default need not fit the chosen bool candidate.
    let checked = module(
        "operator pick<T>{fallback: T = 1}(value: T) -> T
impl const fn pick{fallback: bool}(value: bool) -> bool => fallback
const fn given() -> bool => pick{fallback: false}(true)",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

#[test]
fn a_default_on_a_required_operator_is_checked_in_the_instance() {
    // GEN-16, UNIT-8: the candidate only becomes known in the instance.
    let checked = module(
        "operator pick<T>{fallback: T = 1}(value: T) -> T
impl const fn pick{fallback: bool}(value: bool) -> bool => fallback
impl const fn pick{fallback: i64}(value: i64) -> i64 => fallback
const fn forward<T>(value: T) -> T requires pick(T) -> T => pick(value)
const fn given<T>(value: T) -> T requires pick(T) -> T => pick{fallback: value}(value)
const fn from_integer() -> i64 => forward(5)
const fn explicit() -> bool => given(false)
const fn invalid() -> bool => forward(false)",
    );
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:8:32 constraint/requires.unmet GEN-3",
            "m.hgl:9:31 constraint/requires.unmet GEN-3"
        ],
        "{}",
        checked.report
    );
}

#[test]
fn required_configuration_is_held_to_the_selected_parameter() {
    // GEN-6g, GEN-16: the requirement omits fallback. The bool candidate
    // cannot take the inherited false at i64, so the requirement already
    // fails before the body can supply its explicit true.
    let checked = module(
        "operator pick<T>{fallback: bool = false}(value: T) -> i64
impl const fn pick{fallback: i64}(value: bool) -> i64 => fallback
impl const fn pick{fallback: bool}(value: i64) -> i64 => if fallback { 1 } else { value }
const fn forward<T>(value: T) -> i64 requires pick(T) -> i64 => pick{fallback: true}(value)
const fn accepted() -> i64 => forward(5)
const fn rejected() -> i64 => forward(false)",
    );
    assert_eq!(
        checked.judged(),
        ["m.hgl:7:31 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

#[test]
fn an_inherited_default_reports_its_required_calls_configuration_error() {
    // GEN-7b, condition 5, FN-18: the call inside the operator's default
    // selects its candidate with the configuration it gives, at each call
    // that omits the default.
    let checked = module(
        "operator make<T>{flag: bool = false}() -> T
impl const fn make{flag: i64}() -> i64 => flag
operator pick<T>{fallback: T = make<T>{flag: true}()}(input: T) -> T requires make() -> T
impl const fn pick{fallback: i64}(input: i64) -> i64 => fallback
const fn first() -> i64 => pick(1)
const fn second() -> i64 => pick(2)",
    );
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:6:28 operator/operator.no_candidate GEN-5",
            "m.hgl:7:29 operator/operator.no_candidate GEN-5"
        ],
        "{}",
        checked.report
    );
}

#[test]
fn an_inherited_default_selects_with_the_option_it_gives() {
    // GEN-7b, condition 5: `make<T, 2>()` in the operator's default is no
    // call of the candidate that answers `make() -> T`.
    let checked = module(
        "operator make<T, const n: i64 = 1>() -> T
impl const fn make<const n: i64>() -> i64 requires n == 1 => n
impl const fn make<const n: i64>() -> bool requires n in {1, 2} => true
operator pick<T>{fallback: T = make<T, 2>()}(input: T) -> T requires make() -> T
impl const fn pick{fallback: i64}(input: i64) -> i64 => fallback
impl const fn pick{fallback: bool}(input: bool) -> bool => fallback
const fn accepted() -> bool => pick(true)
const fn rejected() -> i64 => pick(1)",
    );
    assert_eq!(
        checked.judged(),
        ["m.hgl:9:31 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
}

#[test]
fn a_functions_default_selects_where_a_call_omits_it() {
    // GEN-7b, condition 5, UNIT-8: under a requirement that leaves the
    // option out, and under a membership.
    for requires in ["make() -> T", "T in {bool, str}"] {
        let checked = module(&format!(
            "operator make<T, const n: i64 = 1>() -> T
impl const fn make<const n: i64>() -> i64 requires n == 1 => n
impl const fn make<const n: i64>() -> bool requires n in {{1, 2}} => true
impl const fn make<const n: i64>() -> str => \"a\"
const fn pick<T>(input: T, fallback: T = make<T, 2>()) -> T requires {requires} => fallback
const fn accepted() -> bool => pick(true)
const fn supplied() -> str => pick(\"b\", \"c\")"
        ));
        assert!(checked.judged().is_empty(), "{}", checked.report);
    }
    let checked = module(
        "operator make<T, const n: i64 = 1>() -> T
impl const fn make<const n: i64>() -> i64 requires n == 1 => n
const fn pick<T>(input: T, fallback: T = make<T, 2>()) -> T requires make() -> T => fallback
const fn supplied() -> i64 => pick(1, 2)
const fn rejected() -> i64 => pick(1)",
    );
    assert_eq!(
        checked.judged(),
        ["m.hgl:6:31 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
}

#[test]
fn a_specialized_inherited_default_checks_nested_omitted_defaults() {
    // GEN-16, UNIT-8: the inner bool candidate cannot inherit 1,
    // so the requirement fails even for an explicit outer argument.
    let checked = module(
        "operator make<T>{fallback: T = 1}() -> T
impl const fn make{fallback: i64}() -> i64 => fallback
impl const fn make{fallback: bool}() -> bool => fallback
operator pick<T>{fallback: T = make<T>()}(input: T) -> T requires make() -> T
impl const fn pick{fallback: bool}(input: bool) -> bool => fallback
impl const fn pick{fallback: i64}(input: i64) -> i64 => fallback
const fn accepted() -> i64 => pick(5)
const fn explicit() -> bool => pick{fallback: false}(true)
const fn first_rejected() -> bool => pick(true)
const fn second_rejected() -> bool => pick(false)",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:32 operator/operator.no_candidate GEN-5",
            "m.hgl:10:38 operator/operator.no_candidate GEN-5",
            "m.hgl:11:39 operator/operator.no_candidate GEN-5"
        ],
        "{}",
        checked.report
    );
}

#[test]
fn an_unanswered_concrete_requirement_excludes_the_typed_call() {
    // GEN-16, GEN-3, GEN-4: the typed bool call violates the public
    // requirement `make() -> T`, so admission excludes it, with the
    // inherited default and with an explicit override alike.
    let checked = module(
        "operator make<T>() -> T
impl const fn make() -> i64 => 28
operator pick<T>{fallback: T = make<T>()}(input: T) -> T requires make() -> T
impl const fn pick<T>{fallback: T}(input: T) -> T => fallback
const fn forward<T>(input: T) -> T requires make() -> T => pick(input)
const fn accepted() -> i64 => forward(5)
const fn explicit() -> bool => pick{fallback: false}(true)
const fn rejected() -> bool => pick(false)",
    );
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:8:32 operator/operator.no_candidate GEN-5",
            "m.hgl:9:32 operator/operator.no_candidate GEN-5",
        ],
        "{}",
        checked.report
    );
}

#[test]
fn a_membership_selected_default_can_read_locals_of_its_own() {
    // UNIT-7 and CTRL-10: the inherited default retains its local scope
    // when membership selection reuses the cold block's argument.
    let checked = module(
        "operator make<T>(value: i64) -> T
impl const fn make(value: i64) -> i64 => value
impl const fn make(value: i64) -> bool => value > 0
operator pick<T>{fallback: T = {
    let saved = 1
    make<T>(saved)
}}(value: T) -> T requires T in {i64, bool}
impl const fn pick{fallback: bool}(value: bool) -> bool => fallback
const fn accepted() -> bool => pick(false)",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

#[test]
fn a_helper_in_an_inherited_default_checks_its_own_omitted_default() {
    // GEN-6g, GEN-16: the helper needs evidence that inner() can
    // supply bool, which its incompatible inherited default prevents.
    let checked = module(
        "operator inner<T>{fallback: T = 1}() -> T
impl const fn inner{fallback: bool}() -> bool => fallback
impl const fn inner{fallback: i64}() -> i64 => fallback
const fn helper<T>() -> T requires inner() -> T => inner<T>()
operator outer<T>{fallback: T = helper<T>()}(value: T) -> T requires inner() -> T
impl const fn outer{fallback: bool}(value: bool) -> bool => fallback
impl const fn outer{fallback: i64}(value: i64) -> i64 => fallback
const fn accepted() -> i64 => outer(6)
const fn explicit() -> bool => outer{fallback: true}(false)
const fn rejected() -> bool => outer(false)",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:32 operator/operator.no_candidate GEN-5",
            "m.hgl:11:32 operator/operator.no_candidate GEN-5"
        ],
        "{}",
        checked.report
    );
}

#[test]
fn a_helper_in_an_inherited_default_requires_concrete_evidence() {
    // A still-generic call passes the evidence on (GEN-16). A concrete
    // bool caller violates the public requirement `inner() -> T`, so
    // admission excludes the call (GEN-3, GEN-4), with the inherited
    // default and with an explicit override alike.
    let source = "operator inner<T>() -> T
impl const fn inner() -> i64 => 41
const fn helper<T>() -> T requires inner() -> T => inner<T>()
operator outer<T>{fallback: T = helper<T>()}(value: T) -> T requires inner() -> T
impl const fn outer<T>{fallback: T}(value: T) -> T => fallback
const fn accepted() -> i64 => outer(6)
const fn explicit() -> bool => outer{fallback: true}(false)";
    let checked = module(&format!(
        "{source}\nconst fn rejected() -> bool => outer(false)"
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:32 operator/operator.no_candidate GEN-5",
            "m.hgl:9:32 operator/operator.no_candidate GEN-5",
        ],
        "{}",
        checked.report
    );
}

#[test]
fn an_inherited_default_selects_a_candidate_under_membership() {
    // GEN-7 selects the call whose candidate depends on a member of T.
    let checked = module(
        "operator make<T>() -> T
impl const fn make() -> i64 => 4
impl const fn make() -> bool => true
operator pick<T>{fallback: T = make<T>()}(input: T) -> T requires T in {i64, bool}
impl const fn pick{fallback: bool}(input: bool) -> bool => fallback
const fn use_default() -> bool => pick(false)",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let [
        Stmt::Return {
            value: Some(call), ..
        },
    ] = body(&checked, "use_default").statements.as_slice()
    else {
        panic!("expected the call with an omitted default");
    };
    let ExprKind::Call { callee, .. } = &call.kind else {
        panic!("expected an operator call");
    };
    let Callee::Candidate {
        operator,
        operator_generics,
        operator_type_packs,
        module,
        declaration,
        ..
    } = callee
    else {
        panic!("expected the selected candidate");
    };
    let default = checked
        .program
        .inherited_configuration_default(callee, 0)
        .unwrap();
    let Detail::Callable(signature) = &checked.program.modules[*module].details[*declaration]
    else {
        panic!("expected a candidate signature");
    };
    let mut diagnostics = Diagnostics::new();
    let specialized = checked.program.specialize_operator_default(
        default,
        *operator,
        hgl_analyser::DefaultInputs {
            generics: operator_generics,
            type_packs: operator_type_packs,
            ..Default::default()
        },
        &signature.parameters[0],
        &mut diagnostics,
    );
    assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
    assert!(matches!(
        specialized.value.kind,
        ExprKind::Call {
            callee: Callee::Candidate { .. },
            ..
        }
    ));
}

#[test]
fn a_required_configuration_literal_can_widen_but_a_binding_cannot() {
    // FN-18, EXPR-5: the integer literal fits a float place, but an
    // integer binding is never implicitly converted to a float. GEN-7b,
    // condition 5: the instance has no candidate with that option.
    let checked = module(
        "operator choose<T>{fallback: i64 = 0}(value: T) -> f64
impl const fn choose{fallback: f64}(value: bool) -> f64 => fallback
const fn literal<T>(value: T) -> f64 requires choose(T) -> f64 => choose{fallback: 3}(value)
const fn binding<T>(value: T, fallback: i64) -> f64 requires choose(T) -> f64 => choose{fallback: fallback}(value)
const fn accepted() -> f64 => literal(false)
const fn rejected() -> f64 => binding(false, 3)",
    );
    assert_eq!(
        checked.judged(),
        ["m.hgl:7:31 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
}

#[test]
fn public_literal_widening_does_not_preempt_the_selected_parameter() {
    // EXPR-5: the same written literal fits the public float place and
    // the selected candidate's integer place.
    let checked = module(
        "operator pick<T>{fallback: f64 = 0}(value: T) -> i64
impl const fn pick{fallback: i64}(value: bool) -> i64 => fallback
const fn forward<T>(value: T) -> i64 requires pick(T) -> i64 => pick{fallback: 3}(value)
const fn accepted() -> i64 => forward(false)",
    );
    assert!(checked.judged().is_empty(), "{}", checked.report);
}

#[test]
fn a_default_is_checked_when_a_candidate_type_is_specialized() {
    // GEN-7, UNIT-8: the candidate is known in the body, and its
    // configuration type becomes concrete in each instance.
    let checked = module(
        "operator pick<T>{fallback: T = 1}(value: T) -> T
impl const fn pick<T>{fallback: T}(value: T) -> T => fallback
const fn forward<T>(value: T) -> T => pick(value)
const fn from_integer() -> i64 => forward(5)
const fn invalid() -> bool => forward(false)",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:31 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
}

#[test]
fn a_fixed_public_default_is_also_checked_against_the_candidate() {
    // UNIT-8: the public annotation accepting the default does not
    // make that value fit a different type at the selected slot.
    let checked = module(
        "operator pick{fallback: i64 = 1}(value: bool) -> bool
impl const fn pick{fallback: bool}(value: bool) -> bool => fallback
const fn bad() -> bool => pick(false)
const fn given() -> bool => pick{fallback: false}(true)",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:27 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
}

#[test]
fn inherited_literals_take_the_selected_configuration_type() {
    // UNIT-8, EXPR-5, TYPE-14: integer literals widen to f64 and a null
    // default, whose type is written `T?`, takes that of its place.
    let checked = module(
        "operator floating<T>{fallback: T = 1}(value: T) -> T
impl const fn floating{fallback: f64}(value: f64) -> f64 => fallback
const fn widened() -> f64 => floating(2.0)

operator optional<T>{fallback: T? = null}(value: T) -> T?
impl const fn optional{fallback: f64?}(value: f64) -> f64? => fallback
const fn absent() -> f64? => optional(2.0)",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// UNIT-8: "`null` is the default only of a parameter whose type is written
/// `T?` ... `any` and a generic parameter among them, whatever a call binds
/// that parameter to". It rejects where it is declared, once: not again in
/// the candidate that inherits it nor at a call that leaves it out (ERR-9).
#[test]
fn a_null_default_needs_a_type_written_nullable() {
    let checked = module(
        "operator pick<T>{fallback: T = null}(value: T) -> T
impl const fn pick{fallback: bool}(value: bool) -> bool => fallback
impl const fn pick{fallback: f64?}(value: f64?) -> f64? => fallback
const fn bad() -> bool => pick(false)
const fn first<T>(value: T = null) -> i64 => 1
const fn calls() -> i64 => first<i64>() + first<i64?>()
fn price<T>(price: T = null) -> i64 => 1
fn many<T>(values: list<T> = null) -> i64 => 1
fn window(values: rolling_window<i64, 3> = null) -> i64 => 1
fn whole(values: atomic<list<i64>> = null) -> i64 => 1
const fn grouped<T>(value: T = (null)) -> i64 => 1
const fn omits() -> i64 => grouped<i64>()
fn inner(price: f64, l: atomic<list<i64>?> = null) -> f64 => price",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:32 type/type.mismatch UNIT-8",
            "m.hgl:6:30 type/type.mismatch UNIT-8",
            "m.hgl:8:24 type/type.mismatch UNIT-8",
            "m.hgl:9:30 type/type.mismatch UNIT-8",
            "m.hgl:10:44 type/type.mismatch UNIT-8",
            "m.hgl:11:38 type/type.mismatch UNIT-8",
            "m.hgl:12:33 type/type.mismatch UNIT-8",
            "m.hgl:14:46 type/type.mismatch UNIT-8",
        ],
        "{}",
        checked.report
    );
    let checked = module(
        "const fn first<T>(value: T? = null) -> i64 => 1
const fn calls() -> i64 => first<i64>()
fn price<T>(value: T, tick: signal = null) -> i64 => 1
fn window<T>(value: T, values: rolling_window<T, 3>? = null) -> i64 => 1
fn whole(values: atomic<list<i64>?>? = null) -> i64 => 1",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

#[test]
fn an_inherited_default_keeps_the_planned_module_pattern_text() {
    // GEN-6, UNIT-7, FMT-3 (#1709): the operator's default is typed
    // before a parameterised helper's body exists, so its `format` call
    // is planned only by the later module-pattern retry. The candidate
    // inherits the planned default, not the retried expression's unread
    // copy.
    let checked = module(concat!(
        "const fn pattern(s: str) -> str => s\n",
        "const P: str = pattern(\"{:.1f}\")\n",
        "operator show{text: str = format(P, 1.5)}(value: i64) -> str\n",
        "impl const fn show{text: str}(value: i64) -> str => text\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let module = checked.program.module("m").expect("module m exists");
    let implementation = module
        .declarations
        .iter()
        .position(|declaration| declaration.kind.candidate().is_some())
        .expect("the candidate is declared");
    let default = module.defaults[implementation][0]
        .as_ref()
        .expect("the candidate inherits the operator's default");
    let ExprKind::Call {
        text: Some(text), ..
    } = &default.value.kind
    else {
        panic!(
            "the inherited default keeps its planned text: {:#?}",
            default.value
        );
    };
    assert_eq!(text.pattern, "{:.1f}");
}

#[test]
fn an_inherited_default_keeps_its_operator_scope_and_generics() {
    // UNIT-7, UNIT-8: the value comes from the operator's enclosing
    // module, even for a candidate and caller in other modules.
    let checked = check(&[
        (
            "owner.hgl",
            "module owner
const offset: i64 = 2
const fn from<const n: i64>() -> i64 => n + offset
export operator configured<const amount: i64, T>{fallback: T = from<amount>()}(value: T) -> T",
        ),
        (
            "candidate.hgl",
            "module candidate
use owner::{configured}
impl const fn configured{fallback: i64}(value: i64) -> i64 => fallback",
        ),
        (
            "caller.hgl",
            "module caller
use owner::{configured}
const fn configured_value() -> i64 => configured<8>(1)",
        ),
    ]);
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// TYPE-14, UNIT-8: `null` is no value of an `any`, so a candidate that
/// writes the option `any` does not take the `null` its operator gives an
/// `any?`, inherited or written. One that writes `any?` does.
#[test]
fn an_inherited_null_is_no_value_of_an_any() {
    let text = |ty: &str| {
        format!(
            "operator pick<T>{{cfg: any? = null}}(x: T) -> T
impl const fn pick{{cfg: {ty}}}(x: i64) -> i64 => x
const fn omitted() -> i64 => pick(1)
const fn written() -> i64 => pick{{cfg: null}}(1)"
        )
    };
    let checked = module(&text("any?"));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let checked = module(&text("any"));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:30 operator/operator.no_candidate GEN-5",
            "m.hgl:5:30 operator/operator.no_candidate GEN-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-6g, EXPR-5: an omitted argument needs an admissible default
/// before ranking. Supplying that argument bypasses the inherited value.
#[test]
fn a_narrowed_input_must_admit_the_inherited_value() {
    for default in ["1.5", "X", "\"text\""] {
        let source = format!(
            "const X: f64 = 1.5
operator f<T>(v: T, z: T = {default}) -> i64
impl const fn f(v: i64, z: i64) -> i64 => z
const fn given() -> i64 => f(2, 3)
const fn omitted() -> i64 => f(2)"
        );
        let checked = module(&source);
        assert_eq!(
            checked.summary(),
            ["m.hgl:6:30 operator/operator.no_candidate GEN-5"],
            "{}",
            checked.report
        );
        let checked = module(&format!(
            "{source}\nimpl const fn f<T>(v: T, z: T? = null) -> i64 => 2"
        ));
        assert!(!checked.rejected, "{}", checked.report);
    }
}

/// GEN-6f, GEN-6g: the omitted value must be admissible before a more
/// specific implementation can win. A written nullable can use null.
#[test]
fn an_incompatible_default_leaves_a_fallback_candidate() {
    let checked = module(
        "operator scaled<T, R>(value: T, by: T = 1.5) -> R
impl const fn scaled(value: i64, by: i64) -> i64 => by
impl const fn scaled<T>(value: T, by: T? = null) -> str => \"any\"
const fn use_it() -> str {
    let r = scaled(2)
    return r
}
operator optional<T>(x: T, y: T = 1.5) -> i64?
impl const fn optional(x: i64, y: i64?) -> i64? => y
const fn omitted() -> i64? => optional(1)",
    );
    assert!(!checked.rejected, "{}", checked.report);
}

/// GEN-6b, GEN-6g, TYPE-7: boxing retains the public enum context.
#[test]
fn an_inherited_enum_member_can_be_boxed() {
    let checked = module(
        "enum Side { buy = 1 }
operator f(x: Side = .buy) -> i64
impl const fn f(x: any) -> i64 => 1
const fn use_it() -> i64 => f()",
    );
    assert_eq!(
        checked.summary(),
        Vec::<String>::new(),
        "{}",
        checked.report
    );
}

/// GEN-6f, GEN-6g: a known call result excludes the narrow candidate before ranking.
#[test]
fn a_call_default_leaves_a_fallback_candidate() {
    let checked = module(
        "const fn half() -> f64 => 1.5
operator scaled<T, R>(value: T, by: T = half()) -> R
impl const fn scaled(value: i64, by: i64) -> i64 => by
impl const fn scaled<T>(value: T, by: T? = null) -> str => \"fallback\"
const fn use_it() -> str {
    let r = scaled(2)
    return r
}",
    );
    assert!(!checked.rejected, "{}", checked.report);
}

/// GEN-6g, TYPE-8, TYPE-14: a named null at a public any? is absent, and no value of an any.
#[test]
fn a_named_null_default_requires_a_nullable_candidate() {
    let text = "const NONE: i64? = null
operator pick<T>{cfg: any? = NONE}(x: T) -> T
impl const fn pick{cfg: any}(x: i64) -> i64 => x
const fn omitted() -> i64 => pick(1)";
    let checked = module(text);
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:30 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
    let checked = module(&text.replace("cfg: any}", "cfg: any?}"));
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-6g, TYPE-8, UNIT-8: a null of a nullable type other than `any?` is
/// boxed whole, so a candidate that takes the input as `any` inherits it,
/// whatever the operator calls the type. A literal `null` and an absent
/// `any?` have no such type.
#[test]
fn a_named_null_default_is_boxed_with_its_type() {
    let text = |generic: &str, input: &str, default: &str| {
        module(&format!(
            "const NONE: i64? = null
const EMPTY: any? = null
operator show{generic}(x: {input} = {default}) -> any
impl const fn show(x: any) -> any => x
const fn inherited() -> any => show()"
        ))
    };
    for (generic, input) in [("", "i64?"), ("", "any"), ("<T>", "T")] {
        let checked = text(generic, input, "NONE");
        assert!(checked.findings.is_empty(), "{input}: {}", checked.report);
    }
    for (input, default) in [
        ("i64?", "null"),
        ("any?", "null"),
        ("any?", "NONE"),
        ("any?", "EMPTY"),
    ] {
        let checked = text("", input, default);
        assert_eq!(
            checked.summary(),
            ["m.hgl:6:32 operator/operator.no_candidate GEN-5"],
            "{input} = {default}: {}",
            checked.report
        );
    }
}

/// UNIT-8, TYPE-11, GEN-6g: a window default can publish a null arrival.
#[test]
fn a_window_inherits_a_call_returning_an_arrival_delta() {
    let checked = module(
        "const fn empty() -> delta<i64?> => delta<i64?>()
operator seen(x: rolling_window<i64?, 5> = empty()) -> bool
impl fn seen(x: rolling_window<i64?, 5>) -> bool { when { return valid(x) } }
fn omitted() -> bool => seen()",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}
