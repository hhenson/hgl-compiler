//! Functions given as arguments: their targets, templates and the candidate
//! they select.

use super::{NONE, call_of};
use crate::common::{body, check, module};
use hgl_analyser::hir::{Callee, ExprKind, Form, Stmt};
use hgl_analyser::{Argument, Detail, Scalar, Type};

/// FN-17: a function template admits declared, generic and operator
/// targets. A function passed on is never a runtime value.
#[test]
fn function_arguments_select_static_targets() {
    let checked = module(concat!(
        "const fn apply_callback(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
        "const fn apply_typed<V>(f: const fn(V) -> V, x: V) -> V => f(x)\n",
        "const fn inc_callback(x: i64) -> i64 => x + 1\n",
        "const fn callback_identity<T>(x: T) -> T => x\n",
        "const fn plain_callback(x: i64) -> i64 => apply_callback(inc_callback, x)\n",
        "const fn explicit_callback(x: i64) -> i64 => apply_callback(callback_identity<i64>, x)\n",
        "const fn inferred_callback(x: f64) -> f64 => apply_typed(callback_identity, x)\n",
        "const fn forward_callback(g: const fn(i64) -> i64, x: i64) -> i64 => apply_callback(g, x)\n",
        "operator twice_callback<T>(value: T) -> T\n",
        "impl const fn twice_callback(value: i64) -> i64 => value + value\n",
        "const fn operator_callback(x: i64) -> i64 => apply_callback(twice_callback, x)\n",
        "const fn lambda_callback(x: i64) -> i64 {\n",
        "    let offset = x + 1\n",
        "    return apply_callback(fn(n) => n + offset, x)\n",
        "}\n",
        "fn graph_callback(f: fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
        "fn node_callback(x: i64) -> i64 { when { return x } }\n",
        "fn graph_lambda(x: i64) -> i64 => graph_callback(fn(n) => node_callback(n + x), x)\n",
        "fn lifted_callback(x: i64) -> i64 => graph_callback(inc_callback, x)\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    let outer = body(&checked, "lambda_callback");
    let Stmt::Return {
        value: Some(call), ..
    } = outer.statements.last().unwrap()
    else {
        panic!("the caller returns the result of applying the anonymous argument");
    };
    let ExprKind::Call {
        callee, arguments, ..
    } = &call.kind
    else {
        panic!("expected a call taking a static function");
    };
    let ExprKind::StaticCallable(target) = &arguments[0].value.kind else {
        panic!("the first argument carries a compile-time target");
    };
    assert_eq!(
        arguments[1].parameter,
        Some(2),
        "the captured value has its own slot"
    );
    assert!(matches!(arguments[1].value.kind, ExprKind::Local(1)));
    let (module, declaration) = callee.declaration().unwrap();
    let (_, invoked) = crate::common::instance(
        &checked.program,
        (module, declaration),
        &[],
        &[],
        hgl_analyser::InstanceInputs {
            functions: &[(0, target.as_ref().clone())],
            ..hgl_analyser::InstanceInputs::default()
        },
    )
    .unwrap();
    let [
        Stmt::Return {
            value: Some(inlined),
            ..
        },
    ] = invoked.statements.as_slice()
    else {
        panic!("the specialized body returns the invocation");
    };
    assert!(
        matches!(&inlined.kind, ExprKind::Call { callee: Callee::Anonymous(definition), .. }
        if definition.captures == [2]),
        "the invocation reads its specialized capture"
    );
}

/// FN-17 with EXPR-10: a braced argument of a named operator takes an
/// explicit generic function reference, and the candidate whose
/// parameter that entry names is the one selected.
#[test]
fn a_braced_callback_takes_an_explicit_generic_function_reference() {
    let checked = module(concat!(
        "const fn same<T>(v: T) -> T => v\n",
        "operator route<T>(item: T) -> i64\n",
        "impl const fn route(item: i64, action: const fn(i64) -> i64) -> i64 => action(item)\n",
        "impl const fn route{action: i64}(item: str) -> i64 => action + 100\n",
        "const fn written() -> i64 => route{action: same<i64>}(13)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let [
        Stmt::Return {
            value: Some(call), ..
        },
    ] = body(&checked, "written").statements.as_slice()
    else {
        panic!("`written` returns the operator's call");
    };
    assert_eq!(
        call_of(&checked, call),
        (
            "route(item: i64, action: const fn(i64) -> i64) -> i64".to_string(),
            Form::Named,
        )
    );
    let ExprKind::Call { arguments, .. } = &call.kind else {
        panic!("`written` returns the operator's call");
    };
    let ExprKind::StaticCallable(target) = &arguments[0].value.kind else {
        panic!("the braced argument carries a compile-time target");
    };
    let Callee::Function { generics, .. } = target.as_ref() else {
        panic!("`same<i64>` is a declared function");
    };
    assert_eq!(generics, &[Argument::Type(Type::Scalar(Scalar::I64))]);
}

/// FN-8/17/19: the written callback is checked in its slot; pack bounds
/// and candidate admission use the entries supplied by the making call.
#[test]
fn a_deferred_operator_spread_uses_the_concrete_pack() {
    let declarations = concat!(
        "const fn inc(x: i64) -> i64 => x + 1\n",
        "operator apply<...Ps{1}>(cb: const fn(i64) -> i64, values: ...Ps) -> i64\n",
        "impl const fn apply<...Ps{1}>(cb: const fn(i64) -> i64, values: ...Ps) -> i64 => cb(1)\n",
        "const fn relay<...Xs>(cb: const fn(i64) -> i64, xs: ...Xs) -> i64 =>\n",
        "    apply(cb, ...{for k in arg_keys(Xs): xs[k]})\n",
    );
    let valid = module(&format!(
        "{declarations}test one {{ assert relay(inc, 1) == 2 }}"
    ));
    assert!(valid.findings.is_empty(), "{}", valid.report);
    let invalid = module(&format!(
        "{declarations}test none {{ let value = relay(inc) }}"
    ));
    assert_eq!(invalid.findings.len(), 1, "{}", invalid.report);
    assert_eq!(
        invalid.findings[0].code, "type/pack.cardinality",
        "{}",
        invalid.report
    );
}

/// FN-19: an ordinary function reads its written arguments against the
/// declared slots before the computed spread supplies its entries.
#[test]
fn a_computed_spread_preserves_the_written_function_argument_types() {
    let checked = module(concat!(
        "const fn h<...Qs>{bias: f64}(cb: const fn(i64) -> i64, weight: f64, n: i64?, rest: ...{Qs}) -> f64 => weight + bias\n",
        "const fn forwarded<...Ps>(f: const fn(...{Ps}) -> i64, cb: const fn(i64) -> i64) -> f64 =>\n",
        "    h{bias: 2}(cb, 3, n: null, ...{for key in arg_keys(Ps): 1})\n",
        "const fn anonymous<...Ps>(f: const fn(...{Ps}) -> i64) -> f64 =>\n",
        "    h{bias: 2}(fn(v) => v + 1, weight: 3, n: null, ...{for key in arg_keys(Ps): 1})\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    for name in ["forwarded", "anonymous"] {
        let [
            Stmt::Return {
                value: Some(value), ..
            },
        ] = body(&checked, name).statements.as_slice()
        else {
            panic!("expected the function to return the call");
        };
        let ExprKind::Call {
            callee: Callee::DeferredPackCall,
            arguments,
            ..
        } = &value.kind
        else {
            panic!("expected the call to retain its deferred spread");
        };
        let [bias, callback, weight, nullable] = arguments.as_slice() else {
            panic!("expected the four written arguments");
        };
        assert!(matches!(bias.value.kind, ExprKind::Widen(_)));
        assert!(matches!(callback.value.kind, ExprKind::StaticCallable(_)));
        assert!(matches!(weight.value.kind, ExprKind::Widen(_)));
        assert_eq!(nullable.value.ty.to_string(), "i64?");
        assert!(
            arguments
                .iter()
                .all(|argument| argument.parameter.is_some())
        );
    }
}

/// FN-17 and GEN-8: the operator's written arguments and the complete
/// function template together select a static candidate.
#[test]
fn explicit_operator_references_resolve_the_public_signature() {
    let checked = module(concat!(
        "const fn use_with<V>(f: const fn(V) -> str, x: V) -> str => f(x)\n",
        "operator label<R, V>(value: V) -> R\n",
        "impl const fn label(value: i64) -> str => \"integer\"\n",
        "impl const fn label(value: f64) -> str => \"float\"\n",
        "const fn call_it() -> str => use_with(label<str>, 8)\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    let outer = body(&checked, "call_it");
    let [
        Stmt::Return {
            value: Some(call), ..
        },
    ] = outer.statements.as_slice()
    else {
        panic!("expected the outer call");
    };
    let ExprKind::Call { arguments, .. } = &call.kind else {
        panic!("expected the outer call");
    };
    let ExprKind::StaticCallable(target) = &arguments[0].value.kind else {
        panic!("expected a static callback");
    };
    let Callee::Candidate {
        operator_generics,
        module,
        declaration,
        ..
    } = target.as_ref()
    else {
        panic!("expected an operator candidate");
    };
    assert_eq!(
        operator_generics
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["str", "i64"]
    );
    let hgl_analyser::Detail::Callable(signature) =
        &checked.program.modules[*module].details[*declaration]
    else {
        panic!("expected a candidate signature");
    };
    assert_eq!(signature.parameters[0].ty.to_string(), "i64");
}

/// FN-17 distinguishes an unresolved public generic argument from a
/// candidate or public signature whose result disagrees with the template.
#[test]
fn explicit_operator_references_diagnose_unresolved_and_mismatched_templates() {
    let checked = module(concat!(
        "const fn take_integer(f: const fn(i64) -> i64) -> i64 => f(1)\n",
        "operator unresolved<T, Unused>(value: T) -> T\n",
        "impl const fn unresolved<Unused>(value: i64) -> i64 => value\n",
        "operator changed<R, V>(value: V) -> R\n",
        "impl const fn changed(value: i64) -> f64 => 1.0\n",
        "const fn missing() -> i64 => take_integer(unresolved<i64>)\n",
        "const fn wrong_public_result() -> i64 => take_integer(changed<f64>)\n",
        "const fn wrong_candidate_result() -> i64 => take_integer(changed<i64>)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:43 type/generic.unresolved FN-17",
            "m.hgl:8:55 type/type.mismatch FN-17",
            "m.hgl:9:58 operator/operator.no_candidate FN-17",
        ],
        "{}",
        checked.report
    );
}

/// FN-17 and GEN-8: an explicit callback option must fit the candidate's
/// value parameter after resolving any types it names. The declaration rejects
/// too, as the operator writes another type (GEN-6b.1).
#[test]
fn explicit_operator_references_check_candidate_option_types() {
    let checked = module(concat!(
        "const fn use_it(f: const fn(i64) -> i64) -> i64 => f(1)\n",
        "operator select<const mode: bool>(value: i64) -> i64\n",
        "impl const fn select<const mode: str>(value: i64) -> i64 => value\n",
        "const fn bad() -> i64 => use_it(select<true>)\n",
        "const fn wrong_public_type() -> i64 => use_it(select<\"slow\">)\n",
    ));
    let faults = checked.summary();
    assert_eq!(faults.len(), 3, "{}", checked.report);
    assert_eq!(faults[0], "m.hgl:4:28 operator/impl.parameter GEN-6");
    assert!(
        faults[1].contains("operator/operator.no_candidate FN-17"),
        "{}",
        checked.report
    );
    assert!(
        faults[2].contains("type/type.mismatch"),
        "{}",
        checked.report
    );
}

/// EXPR-5 widens integer literals, while a constant of declared type i64
/// remains i64 when given directly or through a default (FN-17, GEN-8).
#[test]
fn explicit_operator_reference_defaults_preserve_typed_constants() {
    let checked = module(concat!(
        "const fn apply(f: const fn(i64) -> f64) -> f64 => f(0)\n",
        "const Three: i64 = 3\n",
        "operator bias<const enabled: bool, const amount: i64 = Three>(x: i64) -> f64\n",
        "impl const fn bias<T, const enabled: T, const amount: f64 = 3.0>(x: i64) -> f64 => amount\n",
        "const fn omitted() -> f64 => apply(bias<true>)\n",
        "const fn written() -> f64 => apply(bias<true, Three>)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:29 operator/impl.parameter GEN-6",
            "m.hgl:6:36 operator/operator.no_candidate FN-17",
            "m.hgl:7:36 operator/operator.no_candidate FN-17",
        ],
        "{}",
        checked.report
    );
}

/// EXPR-5 contextualizes collection literals and preserves the type
/// of a named constant and the identity of a resolved enum (FN-17, GEN-8).
#[test]
fn explicit_operator_reference_defaults_preserve_collection_types() {
    let checked = module(concat!(
        "const fn apply(f: const fn(i64) -> f64) -> f64 => f(0)\n",
        "const Amounts: list<i64> = [3]\n",
        "operator named_amounts<const enabled: bool, const amounts: list<i64> = Amounts>(x: i64) -> f64\n",
        "impl const fn named_amounts<T, const enabled: T, const amounts: list<f64> = [3.0]>(x: i64) -> f64 => amounts[0]\n",
        "enum PublicMode { ready }\n",
        "enum OtherMode { ready }\n",
        "operator typed_mode<const enabled: bool, const option: tuple<PublicMode, i64> = (.ready, 3)>(x: i64) -> f64\n",
        "impl const fn typed_mode<T, const enabled: T, const option: tuple<OtherMode, f64> = (.ready, 3.0)>(x: i64) -> f64 => 3.0\n",
        "operator same_mode<const enabled: bool, const option: tuple<PublicMode, i64> = (.ready, 3)>(x: i64) -> f64\n",
        "impl const fn same_mode<T, const enabled: T, const option: tuple<PublicMode, f64> = (.ready, 3.0)>(x: i64) -> f64 => 3.0\n",
        "const fn named() -> f64 => apply(named_amounts<true>)\n",
        "const fn written() -> f64 => apply(named_amounts<true, Amounts>)\n",
        "const fn wrong() -> f64 => apply(typed_mode<true>)\n",
        "const fn same() -> f64 => apply(same_mode<true>)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:38 operator/impl.parameter GEN-6",
            "m.hgl:9:35 operator/impl.parameter GEN-6",
            "m.hgl:11:34 operator/impl.parameter GEN-6",
            "m.hgl:12:34 operator/operator.no_candidate FN-17",
            "m.hgl:13:36 operator/operator.no_candidate FN-17",
            "m.hgl:14:34 operator/operator.no_candidate FN-17",
        ],
        "{}",
        checked.report
    );
}

/// A generic value used by a default keeps its resolved type and
/// value while sibling literals take their candidate's types (GEN-8, EXPR-5).
#[test]
fn explicit_operator_reference_defaults_preserve_prior_generic_values() {
    let checked = module(concat!(
        "const fn apply(f: const fn(i64) -> f64) -> f64 => f(0)\n",
        "operator pair<A, const First: i64, const Pair: tuple<i64, A> = (First, 3)>(x: i64) -> f64\n",
        "impl const fn pair<const First: i64, const Pair: tuple<i64, f64> = (First, 3.0)>(x: i64) -> f64 => Pair[1]\n",
        "operator floats<const First: i64, const Pair: tuple<i64, i64> = (First, 3)>(x: i64) -> f64\n",
        "impl const fn floats<const First: i64, const Pair: tuple<f64, f64> = (3.0, 3.0)>(x: i64) -> f64 => Pair[1]\n",
        "const fn accepted_pair() -> f64 => apply(pair<f64, 5>)\n",
        "const fn rejected() -> f64 => apply(floats<5>)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:46 operator/impl.parameter GEN-6",
            "m.hgl:8:37 operator/operator.no_candidate FN-17",
        ],
        "{}",
        checked.report
    );
}

/// GEN-13: a supplied callback option can resolve a type parameter
/// mentioned only in the option's candidate type.
#[test]
fn explicit_operator_references_infer_types_from_candidate_options() {
    let checked = module(concat!(
        "const fn use_it(f: const fn(i64) -> i64) -> i64 => f(1)\n",
        "operator select<E, const mode: E>(value: i64) -> i64\n",
        "impl const fn select<T, const mode: T>(value: i64) -> i64 => value\n",
        "const fn picked() -> i64 => use_it(select<bool, true>)\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-8 and GEN-13: a public option may name a type parameter inside
/// a collection, even when the selected candidate has no option itself.
#[test]
fn explicit_operator_references_check_resolved_public_option_types() {
    let checked = module(concat!(
        "const fn use_it(f: const fn(i64) -> i64) -> i64 => f(1)\n",
        "operator select<T, const modes: list<T>>(value: i64) -> i64\n",
        "impl const fn select(value: i64) -> i64 => value\n",
        "const fn accepted() -> i64 => use_it(select<str, [\"slow\"]>)\n",
        "const fn rejected() -> i64 => use_it(select<str, [true]>)\n",
        "const fn wrong_shape() -> i64 => use_it(select<str, true>)\n",
    ));
    let faults = checked.summary();
    assert_eq!(faults.len(), 2, "{}", checked.report);
    for (line, fault) in (6..=7).zip(faults) {
        assert!(
            fault.starts_with(&format!("m.hgl:{line}:")),
            "{}",
            checked.report
        );
        assert!(fault.contains("type/type.mismatch"), "{}", checked.report);
    }
}

/// FN-17 and GEN-6: an omitted operator default leaves the candidate's
/// list type to resolve both types in the callback template.
#[test]
fn operator_arguments_use_the_candidate_function_type_with_an_omitted_default() {
    let checked = module(
        r#"operator vr2<L, R, C>(f: const fn(L, R) -> L, items: C, zero: L? = null) -> L
impl const fn vr2<V>(f: const fn(V, V) -> V, items: list<V>, zero: V? = null) -> V =>
    f(items[0], items[1])
operator vr3<L, R>(f: const fn(L, R) -> L, items: list<R>, zero: L? = null) -> L
impl const fn vr3<V>(f: const fn(V, V) -> V, items: list<V>, zero: V? = null) -> V =>
    f(items[0], items[1])
const fn diff(a: i64, b: i64) -> i64 => a - b
test named_function { assert vr2(diff, [5, 2]) == 3 }
test operator_function { assert vr2(add_, [5, 2]) == 7 }
test no_zero { assert vr3(add_, [5, 2]) == 7 }
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
}

/// GEN-5 and FN-17: prefer a shared inferred type over its nullable
/// widening before comparing the declared types for specificity.
#[test]
fn inferred_callback_inputs_prefer_the_shared_type_before_specificity() {
    let checked = module(
        r#"operator shared<R, F>(f: const fn(F) -> i64, x: R) -> i64
impl const fn shared<R>(f: const fn(R) -> i64, x: R) -> i64 => f(x)
impl const fn shared<R>(f: const fn(R?) -> i64, x: R) -> i64 => f(x) + 100
operator pick<R, F>(f: const fn(F) -> i64, x: R) -> i64
impl const fn pick<R>(f: const fn(R) -> i64, x: R) -> i64 => f(x)
impl const fn pick<R>(f: const fn(R?) -> i64, x: R) -> i64 => f(x) + 100
impl const fn pick(f: const fn(i64?) -> i64, x: i64) -> i64 => f(x) + 300
const fn generic<T>(value: T) -> i64 => 3

const fn choose_shared(x: i64) -> i64 => shared(fn(v) => 3, x)
const fn choose_concrete(x: i64) -> i64 => pick(fn(v) => 3, x)
const fn choose_with_generic(x: i64) -> i64 => pick(generic, x)
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    for (name, expected) in [
        ("choose_shared", "R"),
        ("choose_concrete", "R"),
        ("choose_with_generic", "R"),
    ] {
        let [
            Stmt::Return {
                value: Some(value), ..
            },
        ] = body(&checked, name).statements.as_slice()
        else {
            panic!("{name} returns a candidate call");
        };
        let ExprKind::Call { callee, .. } = &value.kind else {
            panic!("{name} returns a candidate call");
        };
        let (module, declaration) = callee.declaration().expect("the selected candidate");
        let Detail::Callable(signature) = &checked.program.modules[module].details[declaration]
        else {
            panic!("the selected candidate has a signature");
        };
        let Type::Function(callback) = &signature.parameters[0].ty else {
            panic!("the candidate has a callback parameter");
        };
        assert_eq!(callback.parameters[0].ty().to_string(), expected, "{name}");
    }
}

/// GEN-5 and FN-17: the issue #879 example. Both candidates take the
/// ordinary argument into a nullable slot, so its plain `i64` no longer
/// equals the slot's type: the callback of the first candidate takes the
/// argument as supplied, and outranks the second one's `i64?`.
#[test]
fn inferred_callback_input_wins_where_the_supplying_argument_widens() {
    let checked = check(&[(
        "ranking.callback_return.hgl",
        concat!(
            "module ranking.callback_return\n",
            "operator en<R, F>(f: fn(F) -> i64, x: R?) -> i64\n",
            "impl fn en<R>(f: fn(R) -> i64, x: R?) -> i64 => 3\n",
            "impl fn en<R>(f: fn(R?) -> i64, x: R?) -> i64 => f(x) + 100\n",
            "fn plain(x: i64) -> i64 => en(fn(v) => 3, x)\n",
        ),
    )]);
    assert!(!checked.rejected, "{}", checked.report);
    let module = checked
        .program
        .module("ranking.callback_return")
        .expect("the module");
    let index = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == "plain")
        .expect("the function");
    let body = module.bodies[index].as_ref().expect("a body");
    let [
        Stmt::Return {
            value: Some(value), ..
        },
    ] = body.statements.as_slice()
    else {
        panic!("plain returns a value");
    };
    let ExprKind::Call { callee, .. } = &value.kind else {
        panic!("plain returns a call");
    };
    let (module, declaration) = callee.declaration().expect("the selected candidate");
    let Detail::Callable(signature) = &checked.program.modules[module].details[declaration] else {
        panic!("the selected candidate has a signature");
    };
    let Type::Function(callback) = &signature.parameters[0].ty else {
        panic!("the candidate has a callback parameter");
    };
    assert_eq!(
        callback.parameters[0].ty().to_string(),
        "R",
        "the first candidate takes the callback input as supplied:\n{}",
        checked.report
    );
}

/// GEN-5: candidates that widen different arguments are incomparable,
/// including when one widening promotes a delta under TYPE-16.
#[test]
fn opposite_widenings_leave_a_call_ambiguous() {
    let checked = module(
        r#"abstract struct Shape { id: i64 }
struct Round: Shape { radius: f64 }
operator pick<A, B>(a: A, b: B) -> i64
impl const fn pick(a: Round, b: Shape) -> i64 => 1
impl const fn pick(a: Shape, b: Round) -> i64 => 2
const fn choose(a: Round, b: Round) -> i64 => pick(a, b)

operator visit<T, R>(f: fn(i64) -> R, value: T) -> R
impl fn visit<R>(f: fn(i64) -> R, value: i64?) -> R => f(1)
impl fn visit(f: fn(i64), value: i64) => f(value)
fn call(value: i64) { visit(fn(x) => x + 1, value) }

operator select_delta<A, B>(a: A, b: B) -> i64
impl const fn select_delta(a: delta<set<i64>>, b: i64?) -> i64 => 1
impl const fn select_delta(a: delta<set<i64>?>, b: i64) -> i64 => 2
const fn opposed(a: delta<set<i64>>, b: i64) -> i64 => select_delta(a, b)
"#,
    );
    let codes: Vec<_> = checked
        .findings
        .iter()
        .map(|finding| finding.code.as_str())
        .collect();
    assert_eq!(
        codes,
        [
            "operator/operator.ambiguous",
            "operator/operator.ambiguous",
            "operator/operator.ambiguous",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7: an admitted fallback proves the generic call while an exact
/// candidate's requirements are resolved in each concrete instance.
#[test]
fn generic_exact_candidates_keep_an_admitted_fallback() {
    let checked = module(
        r#"operator ps2<T>(value: T) -> i64
impl const fn ps2<U>(value: U?) -> i64 => 1
impl const fn ps2<U>(value: U) -> i64 requires U == i64 => 2
const fn g6<T>(x: T) -> i64 => ps2(x)

operator ps3<T>(value: T) -> i64
impl const fn ps3(value: any) -> i64 => 1
impl const fn ps3<U>(value: U) -> i64 requires U in {i64, f64} => 2
const fn g7<T>(x: T) -> i64 => ps3(x)
fn h3<T>(x: T) -> i64 => ps3(x)

test makes_instances {
    assert g6(5) == 2
    assert g6("s") == 1
    assert g7(5) == 2
    assert g7("s") == 1
    assert eval h3(x: [5]) == [2]
    assert eval h3(x: ["s"]) == [1]
}
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
}

/// EXPR-5 and GEN-5: the floating-point pass compares a widened integer
/// literal as an `f64`, including against a further nullable widening.
#[test]
fn a_literal_taken_as_f64_compares_as_f64() {
    let checked = module(
        r#"abstract struct Shape { id: i64 }
struct Round: Shape { radius: f64 }
operator k4<A, B>(a: A, b: B) -> i64
impl const fn k4(a: Shape, b: f64) -> i64 => 1
impl const fn k4(a: Round, b: f64?) -> i64 => 2
const fn integer_literal(r: Round) -> i64 => k4(r, 1)
const fn float_literal(r: Round) -> i64 => k4(r, 1.0)

operator k5<T>(x: T) -> i64
impl const fn k5(x: f64) -> i64 => 1
impl const fn k5(x: f64?) -> i64 => 2
const fn use_integer() -> i64 => k5(1)
const fn use_float() -> i64 => k5(1.0)
"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:46 operator/operator.ambiguous GEN-5",
            "m.hgl:8:44 operator/operator.ambiguous GEN-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-5 and FN-17: an ordinary argument cannot give a type to a
/// callback input written concrete by both candidates.
#[test]
fn unrelated_arguments_do_not_rank_concrete_callback_inputs() {
    let checked = module(
        r#"operator pick<F>(f: fn(F) -> i64, x: str, n: i64) -> i64
impl fn pick(f: fn(i64) -> i64, x: str, n: i64) -> i64 => f(n)
impl fn pick(f: fn(i64?) -> i64, x: str, n: i64) -> i64 => f(n) + 100

fn choose(x: str, n: i64) -> i64 => pick(fn(v) => 3, x, n)
"#,
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "operator/operator.ambiguous");
}

/// GEN-5 and FN-17: a selected callback's body reports its own error.
/// If the call ties, the diagnostic identifies the written callback.
#[test]
fn operator_callback_diagnostics_follow_the_candidate() {
    let checked = module(
        r#"operator select<L, R, C>(f: const fn(L, R) -> L, items: C) -> L
impl const fn select(f: const fn(i64, i64) -> i64, items: list<i64>) -> i64 => f(items[0], items[1])
impl const fn select(f: const fn(str, str) -> str, items: list<str>) -> str => f(items[0], items[1])
test bad_body { assert select(fn(a, b) => a - b, ["x", "y"]) == "x" }

operator pick<L, R>(f: const fn(L, R) -> L) -> str
impl const fn pick(f: const fn(i64, i64) -> i64) -> str => "integer"
impl const fn pick(f: const fn(f64, f64) -> f64) -> str => "floating point"
test ambiguous { assert pick(add_) == "integer" }
"#,
    );
    assert_eq!(checked.findings.len(), 2, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "operator/operator.no_candidate");
    assert!(
        checked.findings[0]
            .message
            .contains("`-` takes no `str` and `str`")
    );
    assert_eq!(checked.findings[1].code, "operator/operator.ambiguous");
    assert!(checked.findings[1].message.contains("`add_`"));
}

/// FN-17: a template checks role, written names and plain parameter
/// modes, and does not take an ordinary runtime value.
#[test]
fn function_arguments_check_their_template() {
    let checked = module(concat!(
        "const fn by_name(f: const fn(item: i64) -> i64, x: i64) -> i64 => f(item: x)\n",
        "const fn unnamed(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
        "const fn different_name(value: i64) -> i64 => value\n",
        "const fn modify_callback(var item: i64) -> i64 => item\n",
        "fn temporal_callback(item: i64) -> i64 { when { return item } }\n",
        "const fn wrong_name(x: i64) -> i64 => by_name(different_name, x)\n",
        "const fn wrong_mode(x: i64) -> i64 => unnamed(modify_callback, x)\n",
        "const fn wrong_role(x: i64) -> i64 => unnamed(temporal_callback, x)\n",
        "const fn wrong_value(x: i64) -> i64 => unnamed(x, x)\n",
        "const fn wrong_lambda(x: i64) -> i64 => unnamed(fn(n) => temporal_callback(n), x)\n",
        "const fn plus_generic<const N: i64>(x: i64) -> i64 => x + N\n",
        "const fn unresolved_callback(x: i64) -> i64 => unnamed(plus_generic, x)\n",
        "operator pick<T>(value: T) -> T\n",
        "impl const fn pick(value: i64) -> i64 => value\n",
        "impl const fn pick(value: str) -> str => value\n",
        "const fn explicit_operator(x: i64) -> i64 => unnamed(pick<str>, x)\n",
        "const fn missing_name(f: const fn(i64) -> i64) -> i64 => f(value: 4)\n",
    ));
    let codes: Vec<_> = checked
        .findings
        .iter()
        .map(|finding| finding.code.as_str())
        .collect();
    assert_eq!(
        codes,
        [
            "type/type.mismatch",
            "type/type.mismatch",
            "type/type.mismatch",
            "type/function.argument",
            "function-kind/call.role",
            "type/generic.unresolved",
            "type/type.mismatch",
            "type/argument.missing",
            "name/argument.unknown",
        ],
        "{}",
        checked.report,
    );
}

/// FN-14 and TIME-4: a value callback reads the enclosing hook's
/// input under the admission in effect where the callback is written.
#[test]
fn function_arguments_obey_node_admission() {
    let checked = module(concat!(
        "const fn one(f: const fn(i64) -> i64, n: i64) -> i64 => f(n)\n",
        "fn unguarded(value: i64, probe: i64) -> i64 {\n",
        "    when modified(probe) && valid([]) { return one(fn(n) => n + value, 0) }\n",
        "}\n",
        "fn guarded(value: i64) -> i64 {\n",
        "    when valid([]) {\n",
        "        if valid(value) { return one(fn(n) => n + value, 0) }\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:65 phase/payload.unguarded TIME-4"],
        "{}",
        checked.report,
    );
}

/// UNIT-8: a direct anonymous call may omit an input written as nullable.
#[test]
fn a_direct_anonymous_call_may_omit_a_nullable_argument() {
    let checked = module(concat!(
        "const fn omitted() -> i64 => (fn(x: i64?) -> i64 => 1)()\n",
        "const fn supplied() -> i64 => (fn(x: i64?) -> i64 => 1)(2)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}
