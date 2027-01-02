//! The static target and declared slots of a callback under GEN-17.

use crate::common;

use common::{Checked, module};
use hgl_analyser::hir::{Callee, ExprKind, Stmt};
use hgl_analyser::{FunctionType, Pack, Scalar, Type};

/// GEN-17, GEN-10: an unnamed fixed input still counts when forwarded.
#[test]
fn unnamed_input_counts_in_the_receiving_pack() {
    let checked = module(
        r#"const fn one_input<...Ps{1}>(f: const fn(...{Ps}) -> i64) -> i64 => 1
const fn outer(f: const fn(i64) -> i64) -> i64 => one_input(f)
test t { assert outer(fn(x) => x) == 1 }
"#,
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// ERR-9, FN-17, GEN-17: only a known callback can lack the requested key.
#[test]
fn failed_reflection_does_not_report_a_missing_member() {
    for (callback, code) in [
        ("fn(x) => 1.0", "type/generic.unresolved"),
        ("fn() => 1.0", "type/pack.name"),
        ("fn(y: str) => 1.0", "type/pack.name"),
    ] {
        let checked = module(&format!(
            r#"const kx: str = "x"
const fn ptype<...Ps>(f: const fn(...{{Ps}}) -> f64, v: Ps[kx]) -> Ps[kx] => v
test d {{ assert ptype({callback}, "s") == "s" }}
"#
        ));
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(checked.findings[0].code, code, "{}", checked.report);
    }
}

/// GEN-17, GEN-6g: the operator's inherited default asks for the instance
/// selected by the forwarded input's name, wherever the callback declares it.
#[test]
fn forwarded_operator_default_instantiates_the_named_member() {
    for (inputs, expected) in [
        ("first: i64, second: str", Scalar::Str),
        ("first: str, second: i64", Scalar::I64),
        ("second: str, first: i64", Scalar::Str),
    ] {
        let checked = module(&format!(
            r#"const key: str = "second"
const fn one({inputs}) -> bool => true
const fn marker<T>(v: T?) -> str => "ok"
operator tell<...Ps>{{tag: str = marker<Ps[key]>(null)}}(f: const fn(...{{Ps}}) -> bool) -> str
impl const fn tell<...Qs>{{tag: str}}(f: const fn(...{{Qs}}) -> bool) -> str => tag
const fn via<...Us>(f: const fn(...{{Us}}) -> bool) -> str requires key in arg_keys(Us) => tell(f)
test forwarded {{ assert via(one) == "ok" }}
"#
        ));
        assert!(checked.findings.is_empty(), "{}", checked.report);
        let mut diagnostics = hgl_diagnostics::Diagnostics::new();
        let made = common::monomorphise_with_diagnostics(&checked.program, &mut diagnostics);
        assert!(!diagnostics.has_errors(), "{:?}", diagnostics.as_slice());
        assert!(made.declined().is_empty());
        let marker_types: Vec<_> = made
            .instances()
            .iter()
            .filter_map(|instance| {
                let (unit, index) = instance.key.declaration;
                (checked.program.modules[unit].declarations[index].name == "marker")
                    .then(|| &instance.signature.parameters[0].ty)
            })
            .collect();
        assert_eq!(
            marker_types,
            [&Type::Nullable(Box::new(Type::Scalar(expected)))],
            "{inputs}"
        );
    }
}

/// FN-17, GEN-6b.3: a public type parameter leaves selection to the forwarded
/// argument. An actual box cannot supply either concrete input.
#[test]
fn forwarded_arguments_select_a_public_generic_input() {
    let declarations = r#"fn forward<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> R =>
    f(...args)
operator choose<R, T>(value: T) -> R
impl fn choose(value: i64) -> i64 => value + 1
impl fn choose(value: f64) -> i64 => 7
"#;
    for ty in ["i64", "f64", "any"] {
        let checked = module(&format!(
            "{declarations}fn call(value: {ty}) -> i64 => forward(choose<i64>, value)\n"
        ));
        assert_eq!(checked.rejected, ty == "any", "{}", checked.report);
    }
}

/// A fixed callback input in a candidate and a plain function has the
/// same FN-17 and FN-21 mode restriction, including a `const` parameter (FN-1).
#[test]
fn a_candidates_fixed_callback_rejects_a_const_input() {
    let checked = module(
        r#"operator call2<F>(f: F, x: i64) -> i64
impl fn call2(f: fn(i64, i64) -> i64, x: i64) -> i64 => f(x, x)
fn plain2(f: fn(i64, i64) -> i64, x: i64) -> i64 => f(x, x)
fn const_key(member: i64, const key: i64) -> i64 => member + key
fn plain_key(member: i64, key: i64) -> i64 => member + key
fn through_candidate(x: i64) -> i64 => call2(const_key, x)
fn through_function(x: i64) -> i64 => plain2(const_key, x)
fn through_plain_candidate(x: i64) -> i64 => call2(plain_key, x)

operator map_each<F>(f: F, items: dict<i64, i64>) -> dict<i64, i64>
impl fn map_each(f: fn(i64, i64) -> i64, items: dict<i64, i64>) -> dict<i64, i64> => map(f, items)
fn through_map(items: dict<i64, i64>) -> dict<i64, i64> => map_each(const_key, items)
"#,
    );
    assert_eq!(checked.findings.len(), 3, "{}", checked.report);
    for finding in &checked.findings {
        assert_eq!(finding.code, "type/type.mismatch", "{}", checked.report);
        assert_eq!(finding.rule, "FN-17", "{}", checked.report);
        assert!(
            finding.message.contains("takes a plain parameter"),
            "{}",
            checked.report
        );
    }
}

/// An anonymous result must fit even when only the candidate supplies
/// its function template (FN-17).
#[test]
fn an_anonymous_result_must_fit_the_candidates_template() {
    let checked = module(
        r#"operator choose<F>(cb: F, x: i64) -> i64
impl fn choose(cb: fn(i64) -> i64, x: i64) -> i64 => cb(x)
fn entry(x: i64) -> i64 => choose(fn(n: i64) => "s", x)"#,
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:49 type/type.mismatch EXPR-5"],
        "{}",
        checked.report,
    );
}

/// A reflected candidate's known result still checks the body when the
/// anonymous callback writes its input type (FN-17).
#[test]
fn an_anonymous_result_must_fit_a_reflected_candidates_template() {
    for (other, line) in [
        ("", 4),
        (
            "impl const fn choice(cb: const fn(i64) -> i64, tag: str) -> i64 => 9\n",
            5,
        ),
    ] {
        let checked = module(&format!(
            r#"operator choice<F,T>(cb: F, tag: T) -> i64
impl const fn choice<...Ps>(cb: const fn(...{{Ps}}) -> i64, tag: i64) -> i64 => tag
{other}const fn trial(x: i64) -> i64 => choice(fn(n: i64) => "bad", x)"#,
        ));
        assert_eq!(
            checked.summary(),
            [format!("m.hgl:{line}:55 type/type.mismatch EXPR-5")],
            "{}",
            checked.report,
        );
    }
}

/// Check cardinality after reading the anonymous callback, and retain
/// its own result and annotation diagnostics (FN-17, GEN-17).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_candidate_checks_the_anonymous_callbacks_reflected_bounds_after_reading_it() {
    for (count, callback, code) in [
        ("1", r#"fn(n: i64) => "bad""#, "type/type.mismatch"),
        ("1", "fn(n) => n + 3", "type/generic.unresolved"),
        ("2", "fn(n: i64) => n + 3", "operator/operator.no_candidate"),
        (
            "1",
            "fn(n: i64, k: i64) => n + k",
            "operator/operator.no_candidate",
        ),
    ] {
        let checked = module(&format!(
            "operator judge<F,M>(cb: F, mark: M) -> i64
impl const fn judge<...Ps{{{count}}}>(cb: const fn(...{{Ps}}) -> i64, mark: i64) -> i64 => 70
test t {{ assert judge({callback}, 0) == 70 }}",
        ));
        assert_eq!(
            checked
                .findings
                .iter()
                .map(|finding| finding.code.as_str())
                .collect::<Vec<_>>(),
            [code],
            "{}",
            checked.report,
        );
    }
}

/// The static argument after FN-17 matching, independently of what
/// the enclosing call resolves from the argument's reflected slots. The
/// `caller` returns the call, or first declares a local with it, which
/// expects no result type of the call.
fn callback<'a>(checked: &'a Checked, caller: &str) -> (&'a Callee, &'a FunctionType) {
    callback_at(checked, caller, 0)
}

/// [`callback`] where the call has it as its argument `position`.
fn callback_at<'a>(
    checked: &'a Checked,
    caller: &str,
    position: usize,
) -> (&'a Callee, &'a FunctionType) {
    let module = checked.program.module("m").unwrap();
    let index = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == caller)
        .unwrap();
    let body = module.bodies[index].as_ref().unwrap();
    let ([
        Stmt::Return {
            value: Some(call), ..
        },
    ]
    | [
        Stmt::Declare {
            value: Some(call), ..
        },
        ..,
    ]) = body.statements.as_slice()
    else {
        panic!(
            "expected the caller to return or declare the call: {}",
            checked.report
        );
    };
    let ExprKind::Call { arguments, .. } = &call.kind else {
        panic!("expected a call: {}", checked.report);
    };
    let value = &arguments[position].value;
    let (ExprKind::StaticCallable(target), Type::Function(actual)) = (&value.kind, &value.ty)
    else {
        panic!("expected a typed static callback: {}", checked.report);
    };
    (target, actual)
}

#[test]
fn reflected_slots_keep_names_modes_defaults_and_the_positional_pack() {
    // FN-17 and GEN-17: only the written prefix must be plain. The
    // remaining slots keep their modes, and FN-8 reads their defaults
    // and positional-pack shape when matching a dependent call.
    let checked = module(
        "const fn inspect<...Ps>(f: const fn(scale: f64, ...{Ps}) -> f64) -> i64 => 1
const fn total(scale: f64, var index: i64, weight: f64 = 1.0, values: ...f64{1:3}) -> f64 => scale
const fn other(scale: f64, var index: i64, weight: f64 = 1.0, values: ...f64{1:3}) -> f64 => weight
const fn use_total() -> i64 => inspect(total)
const fn use_other() -> i64 => inspect(other)",
    );
    let (target, actual) = callback(&checked, "use_total");
    let (other, _) = callback(&checked, "use_other");
    let (module, declaration) = target.declaration().unwrap();
    assert_eq!(
        checked.program.modules[module].declarations[declaration].name,
        "total"
    );
    assert_ne!(target.declaration(), other.declaration());
    let inputs: Vec<_> = actual
        .parameters
        .iter()
        .map(|input| input.declared().unwrap())
        .collect();
    assert_eq!(
        inputs
            .iter()
            .map(|parameter| parameter.name.as_str())
            .collect::<Vec<_>>(),
        ["scale", "index", "weight", "values"]
    );
    assert!(inputs[1].var);
    assert!(!inputs[1].has_default);
    assert!(inputs[2].has_default);
    assert_eq!(inputs[3].pack, Some(Pack::Positional));
    assert_eq!(inputs[3].pack_bounds, (1, Some(3)));
    assert_eq!(inputs[3].ty, Type::Scalar(Scalar::F64));
}

#[test]
fn a_callback_keeps_its_explicit_positional_type_pack() {
    // FN-17 and GEN-8: an explicit type sequence belongs to the concrete
    // callback identity. Its signature still names the positional pack.
    let checked = module(
        "const fn inspect<...Ps>(f: const fn(...{Ps}) -> f64) -> i64 => 1
const fn total<...Ts>(scale: f64, values: ...Ts) -> f64 => scale
const fn with_types() -> i64 => inspect(total<i64, f64>)",
    );
    let (target, actual) = callback(&checked, "with_types");
    let [pack] = target.type_packs() else {
        panic!("expected one explicitly supplied callback pack");
    };
    assert_eq!(pack.parameter, 0);
    assert_eq!(
        pack.types,
        [Type::Scalar(Scalar::I64), Type::Scalar(Scalar::F64)]
    );
    let positional = actual.parameters[1].declared().unwrap();
    assert_eq!(positional.pack, Some(Pack::Positional));
    assert!(matches!(&positional.ty, Type::Parameter { name, .. } if name == "Ts"));
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn written_operator_callbacks_respect_finite_result_memberships() {
    // GEN-3 and FN-17: admit any member of each stated set. The receiver
    // still checks its requirement if none of the callback's results fit.
    let read = |restriction| {
        module(&format!(
            r#"operator fee<const N: i64, A, O>(x: A) -> O
impl const fn fee(x: i64) -> i64 => x + 1
impl const fn fee(x: list<i64, 2>) -> list<i64, 2> => x
const fn receive<R, ...Ps, ...As>(f: const fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> i64
    requires {restriction} && each k in arg_keys(As) {{ As[k] in {{Ps[k], list<Ps[k], 2>}} }}
    => 7
const fn entry(items: list<i64, 2>) -> i64 => receive(fee<4>, items)
"#,
        ))
    };
    for (restriction, expected) in [
        ("R in {list<i64, 2>, i64}", "i64"),
        ("R in {i64, list<i64, 2>}", "i64"),
        (
            "R in {i64, list<i64, 2>} && R in {list<i64, 3>, list<i64, 2>}",
            "list<i64, 2>",
        ),
    ] {
        let checked = read(restriction);
        assert!(!checked.rejected, "{}", checked.report);
        let (_, actual) = callback(&checked, "entry");
        assert_eq!(actual.result.as_ref().unwrap().to_string(), expected);
    }
    let rejected = read("R in {str, bool}");
    assert_eq!(
        rejected
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect::<Vec<_>>(),
        ["constraint/requires.unmet"],
        "{}",
        rejected.report,
    );
}

#[test]
fn written_callback_result_membership_uses_types_from_the_reading() {
    // GEN-3: splitting flags determines K. The selected result must
    // then fit dict<K, i64>, which leaves prices whole.
    let checked = module(
        r#"operator price<const N: i64, L, A, O>(flag: L, value: A) -> O
impl const fn price(flag: bool, value: i64) -> i64 => value + 1
impl const fn price(flag: bool, value: dict<str, i64>) -> dict<str, i64> => value
const fn receive<K, R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires any k in arg_keys(As) { As[k] == dict<K, Ps[k]> }
        && each k in arg_keys(As) { As[k] in {Ps[k], dict<K, Ps[k]>} }
        && R in {dict<K, i64>}
    => 23
const fn entry(flags: dict<str, bool>, prices: dict<str, i64>) -> i64 =>
    receive(price<4>, flags, prices)
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    let (_, actual) = callback(&checked, "entry");
    assert_eq!(
        actual.result.as_ref().unwrap().to_string(),
        "dict<str, i64>"
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn written_callback_result_requirements_use_the_known_nested_type() {
    // GEN-3: the candidate gives a known result member type even where
    // a disjunction or inequality cannot supply a type on its own.
    let source = r#"operator price<const N: i64, A, O>(value: A) -> O
impl const fn price(value: i64) -> list<f64, 2> => [1.0, 2.0]
impl const fn price(value: list<i64, 2>) -> list<i64, 2> => value
const fn receive<R, ...Ps, ...As>(f: const fn(...{Ps}) -> list<R, 2>, args: ...{As for f}) -> i64
    requires each k in arg_keys(As) { As[k] in {Ps[k], list<Ps[k], 2>} }
        && RESULT_REQUIREMENT
    => 23
const fn entry(values: list<i64, 2>) -> i64 => receive(price<4>, values)
"#;
    for requirement in ["R in {i64}", "(R in {i64} || R == bool)", "R != f64"] {
        let checked = module(&source.replace("RESULT_REQUIREMENT", requirement));
        assert!(!checked.rejected, "{}", checked.report);
        let (_, actual) = callback(&checked, "entry");
        assert_eq!(actual.result.as_ref().unwrap().to_string(), "list<i64, 2>");
    }
}

#[test]
fn a_written_callback_leaves_an_unbound_receiver_type_unknown() {
    // GEN-3: the callback's result does not decide the unrelated U.
    let checked = module(
        r#"operator fee<const N: i64, A, O>(value: A) -> O
impl const fn fee(value: i64) -> i64 => value + 1
impl const fn fee(value: list<i64, 2>) -> list<i64, 2> => value
const fn receive<R, U, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires (R == str || U == str)
        && each k in arg_keys(As) { As[k] in {Ps[k], list<Ps[k], 2>} }
    => 23
const fn entry(values: list<i64, 2>) -> i64 => receive(fee<4>, values)
"#,
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    let unresolved = &checked.findings[0];
    assert_eq!(
        unresolved.code, "type/generic.unresolved",
        "{}",
        checked.report
    );
    assert!(unresolved.message.contains("`U`"), "{}", checked.report);
}

#[test]
fn an_open_reflected_suffix_does_not_choose_a_callbacks_generic_type() {
    // FN-17: a bare generic callback needs enough evidence to resolve
    // its generic arguments. A pack in the template supplies no type
    // for a parameter it will reflect.
    let checked = module(
        "const fn inspect<...Ps>(f: const fn(...{Ps}) -> f64) -> i64 => 1
const fn generic<T>(extra: T) -> f64 => 1.0
const fn unresolved() -> i64 => inspect(generic)",
    );
    let findings: Vec<_> = checked
        .findings
        .iter()
        .map(|finding| (finding.code.as_str(), finding.rule))
        .collect();
    assert_eq!(
        findings,
        [("type/generic.unresolved", "FN-17")],
        "{}",
        checked.report
    );
}

#[test]
fn fixed_reflection_prefix_checks_names_types_and_modes() {
    // FN-17: reflection still requires the named, plain fixed prefix.
    let checked = module(
        "const fn inspect<...Ps>(f: const fn(scale: f64, ...{Ps}) -> f64) -> i64 => 1
const fn wrong_name(value: f64, more: i64) -> f64 => value
const fn wrong_type(scale: i64, more: f64) -> f64 => more
const fn wrong_mode(var scale: f64, more: f64) -> f64 => scale
const fn wrong_length() -> f64 => 1.0
const fn by_name() -> i64 => inspect(wrong_name)
const fn by_type() -> i64 => inspect(wrong_type)
const fn by_mode() -> i64 => inspect(wrong_mode)
const fn by_count() -> i64 => inspect(wrong_length)",
    );
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect::<Vec<_>>(),
        ["type/type.mismatch"; 4],
        "{}",
        checked.report,
    );
}

#[test]
fn an_anonymous_callback_keeps_the_annotated_reflected_input() {
    // FN-7, FN-17: the fixed part supplies scale's type. The extra
    // anonymous parameter writes its own type and is reflected.
    let checked = module(
        "const fn inspect<...Ps>(f: const fn(scale: f64, ...{Ps}) -> f64) -> i64 => 1
const fn anonymous() -> i64 => inspect(fn(scale, label: str) => scale)",
    );
    let (target, actual) = callback(&checked, "anonymous");
    assert!(matches!(target, Callee::Anonymous(_)));
    assert_eq!(actual.parameters.len(), 2);
    assert_eq!(actual.parameters[0].ty(), &Type::Scalar(Scalar::F64));
    assert_eq!(actual.parameters[1].name(), Some("label"));
    assert_eq!(actual.parameters[1].ty(), &Type::Scalar(Scalar::Str));
}

#[test]
fn reflected_templates_keep_the_exact_candidate_when_fixed_types_select_it() {
    // FN-17 and GEN-5: a reflected suffix does not alter selection by
    // the complete fixed prefix or the selected candidate's identity.
    let checked = module(
        "operator choose<T>(item: T) -> T
impl const fn choose(value: i64) -> i64 => value
impl const fn choose(value: f64) -> f64 => value
const fn inspect<...Ps>(f: const fn(item: i64, ...{Ps}) -> i64) -> i64 => 1
const fn chosen() -> i64 => inspect(choose)",
    );
    let (target, actual) = callback(&checked, "chosen");
    let Callee::Candidate {
        operator,
        module,
        declaration,
        ..
    } = target
    else {
        panic!("expected a selected operator candidate");
    };
    assert_eq!(*operator, (*module, 0));
    assert_eq!(*declaration, 1);
    assert_eq!(actual.parameters[0].name(), Some("item"));
    assert_eq!(actual.parameters[0].ty(), &Type::Scalar(Scalar::I64));
}

#[test]
fn dependent_arguments_resolve_a_bare_generic_callback() {
    let checked = module(
        r#"const fn inspect<R, ...Ps, ...As>(
    f: const fn(...{Ps}) -> R,
    args: ...{As for f},
) -> i64
    requires R == f64 && each arg in arg_keys(As) { As[arg] == Ps[arg] }
    => 1
const fn generic<T, ...Ts>(item: T, rest: ...Ts) -> f64
    requires T == str && each item_type in types(Ts) { item_type == i64 }
    => 1.0
const fn chosen() -> i64 => inspect(generic, "item", 4)
const fn empty() -> i64 => inspect(generic, item: "item")"#,
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let (target, actual) = callback(&checked, "chosen");
    assert_eq!(actual.parameters[0].ty(), &Type::Scalar(Scalar::Str));
    let [pack] = target.type_packs() else {
        panic!("expected one inferred callback pack");
    };
    assert_eq!(pack.types, [Type::Scalar(Scalar::I64)]);
    let (empty, _) = callback(&checked, "empty");
    assert!(empty.type_packs()[0].types.is_empty());
}

/// FN-17, GEN-3: a zero-argument operator leaves the reflected pack
/// empty, so the receiver's requirement on the result selects the
/// candidate, as it does for a callback with parameters.
#[test]
fn a_zero_argument_callback_takes_the_result_the_receiver_requires() {
    for declarations in [
        "impl const fn choose_value()->bool=>false\nimpl const fn choose_value()->str=>\"result-only\"\nimpl const fn choose_value()->i64=>37",
        "impl const fn choose_value()->i64=>37\nimpl const fn choose_value()->str=>\"result-only\"\nimpl const fn choose_value()->bool=>false",
    ] {
        let checked = module(&format!(
            r#"operator choose_value<const N:i64,O>()->O
{declarations}
const fn plain(a:i64,b:i64)->i64=>a
const fn take<R,...Ps,...As>(other:const fn(i64,i64)->i64,f:const fn(...{{Ps}})->R,args:...{{As for f}})->str
 requires ((R==bool && commutative(other)) || R==str) && each k in arg_keys(As){{As[k] in {{Ps[k],list<Ps[k],2>}}}}
 =>format("{{}}",f(...args))
const fn relay(other:const fn(i64,i64)->i64)->str=>take(other,choose_value<9>)
test result_value {{assert relay(plain)=="result-only"}}"#
        ));
        assert!(!checked.rejected, "{}", checked.report);
        let module = checked.program.module("m").unwrap();
        let index = module
            .declarations
            .iter()
            .position(|declaration| declaration.name == "relay")
            .unwrap();
        let body = module.bodies[index].as_ref().unwrap();
        let [
            Stmt::Return {
                value: Some(call), ..
            },
        ] = body.statements.as_slice()
        else {
            panic!("expected the caller to return the call: {}", checked.report);
        };
        let ExprKind::Call { arguments, .. } = &call.kind else {
            panic!("expected a call: {}", checked.report);
        };
        let (_, Type::Function(actual)) = (&arguments[1].value.kind, &arguments[1].value.ty) else {
            panic!("expected a typed static callback: {}", checked.report);
        };
        assert_eq!(actual.parameters.len(), 0);
        assert_eq!(
            actual.result.as_ref().unwrap().to_string(),
            "str",
            "{}",
            checked.report
        );
    }
}

/// FN-17: with the pack empty the result selects alone, so two results
/// that satisfy the requirement keep the callback ambiguous.
#[test]
fn two_satisfying_results_keep_a_zero_argument_callback_ambiguous() {
    let checked = module(
        r#"operator choose_value<const N:i64,O>()->O
impl const fn choose_value()->str=>"result-only"
impl const fn choose_value()->i64=>37
const fn take<R,...Ps,...As>(f:const fn(...{Ps})->R,args:...{As for f})->str
 requires (R==str || R==i64) && each k in arg_keys(As){As[k] in {Ps[k],list<Ps[k],2>}}
 =>"x"
const fn relay()->str=>take(choose_value<9>)
"#,
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    let finding = &checked.findings[0];
    assert_eq!(
        finding.code, "operator/operator.ambiguous",
        "{}",
        checked.report
    );
    assert_eq!(finding.rule, "FN-17", "{}", checked.report);
}

/// FN-17: a requirement that no result satisfies rejects the callback
/// as its sibling with parameters does.
#[test]
fn a_zero_argument_callback_rejected_by_the_receivers_result() {
    let checked = module(
        r#"operator choose_value<const N:i64,O>()->O
impl const fn choose_value()->str=>"result-only"
impl const fn choose_value()->i64=>37
const fn take<R,...Ps,...As>(f:const fn(...{Ps})->R,args:...{As for f})->str
 requires (R==bool) && each k in arg_keys(As){As[k] in {Ps[k],list<Ps[k],2>}}
 =>"x"
const fn relay()->str=>take(choose_value<9>)
"#,
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    let finding = &checked.findings[0];
    assert_eq!(
        finding.code, "operator/operator.no_candidate",
        "{}",
        checked.report
    );
    assert_eq!(finding.rule, "FN-17", "{}", checked.report);
}

/// FN-17: a pack the function still declares keeps its element types
/// when the call gives no entries, so nothing selects a candidate.
#[test]
fn a_pack_only_operator_still_needs_a_selecting_type() {
    let checked = module(
        r#"operator gather<T>(items: ...T) -> str
impl const fn gather(items: ...i64) -> str => "ints"
impl const fn gather(items: ...str) -> str => "strs"
const fn take<R,...Ps,...As>(f:const fn(...{Ps})->R,args:...{As for f})->str
 requires each k in arg_keys(As){As[k] in {Ps[k],list<Ps[k],2>}}
 =>"x"
const fn relay()->str=>take(gather)
"#,
    );
    assert_eq!(
        checked
            .findings
            .iter()
            .filter(|finding| !finding.code.starts_with("warning/"))
            .map(|finding| finding.code.as_str())
            .collect::<Vec<_>>(),
        ["type/generic.unresolved"],
        "{}",
        checked.report
    );
}

/// GEN-3, FN-17 (#1782): a callback's `requires` is tested once its own
/// bindings settle, though the receiver's result `R` is still open:
/// `bounded` takes `U` as `str` from the arguments and gives `bool`.
#[test]
fn an_open_reflected_result_still_tests_the_callbacks_requires() {
    let read = |receiver: &str, argument: &str| {
        module(&format!(
            "const fn bounded<U>(a: U, b: U) -> bool requires U == i64 => true\n{receiver}export const fn selected(x: {argument}) -> bool => open_reflect(bounded, x, x)\n"
        ))
    };
    let requires = "requires each k in arg_keys(As) { As[k] in {Ps[k]} }";
    let header =
        "open_reflect<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> bool";
    let function = format!("const fn {header}\n    {requires} => true\n");
    let operator =
        format!("operator {header}\nimpl const fn {header}\n    {requires} => f(...args)\n");
    for receiver in [&function, &operator] {
        let rejected = read(receiver, "str");
        assert_eq!(
            rejected
                .findings
                .iter()
                .map(|finding| (finding.code.as_str(), finding.primary.as_str()))
                .collect::<Vec<_>>(),
            [("constraint/requires.unmet", "bounded")],
            "{}",
            rejected.report,
        );
        let accepted = read(receiver, "i64");
        assert!(!accepted.rejected, "{}", accepted.report);
    }
}

/// FN-17a (#2714): an anonymous function given to an operator whose function
/// type reflects a pack has the kind its candidates take. The operator
/// declares `fn(...{Ps})`, and `candidates` say how each one takes it.
fn applied(candidates: &[&str], calls: &str) -> Checked {
    let mut source =
        "operator ap<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> R\n".to_string();
    for candidate in candidates {
        let kind = candidate.trim_start_matches("impl ");
        source.push_str(&format!(
            "{candidate} ap<R, ...Ps, ...As>(f: {kind}(...{{Ps}}) -> R, args: ...{{As for f}}) -> R\n    requires each a in arg_keys(As) {{ As[a] == Ps[a] }} => f(...args)\n"
        ));
    }
    source.push_str("fn step(x: i64) -> i64 => x + 2\n");
    source.push_str(calls);
    module(&source)
}

const VALUE: &str = "impl const fn";
const TEMPORAL: &str = "impl fn";

/// FN-17a, condition 2: the body is value code, in a value function, a
/// generic one and a hook, and in a graph that lifts the candidate.
#[test]
fn a_value_candidate_takes_a_reflected_anonymous_function() {
    for candidates in [&[VALUE][..], &[VALUE, TEMPORAL]] {
        let checked = applied(
            candidates,
            "const fn plain(n: i64) -> i64 => ap(fn(x: i64) => x + 1, n)
const fn written(n: i64) -> i64 => ap(fn(x: i64) -> i64 => x + 1, n)
const fn captured(n: i64, m: i64) -> i64 => ap(fn(x: i64) => x + m, n)
const fn nested(n: i64) -> i64 => ap(fn(x: i64) => ap(fn(y: i64) => y + x, 1), n)
const fn generic<T>(n: T) -> T => ap(fn(x: T) => x, n)
const fn instance(n: i64) -> i64 => generic(n)
fn hook(n: i64) -> i64 { when { return ap(fn(x: i64) => x + n, 2) } }
fn connected(n: i64) -> i64 => ap(fn(x: i64) => x + 1, n)
",
        );
        assert!(!checked.rejected, "{candidates:?}: {}", checked.report);
        let (_, taken) = callback(&checked, "plain");
        assert!(taken.value, "{candidates:?}: {taken:?}");
    }
}

/// A function no candidate can take is reported, whether the candidates
/// take one kind or both: the reading for the pack is not dropped (GEN-5).
#[test]
fn a_reflected_anonymous_function_no_candidate_takes_is_reported() {
    for candidates in [&[VALUE][..], &[VALUE, TEMPORAL]] {
        for (call, code) in [
            (
                "const fn b(n: i64) -> i64 => ap(fn(x: i64) => x + \"s\", n)",
                "operator/operator.no_candidate",
            ),
            (
                "fn b(n: i64) -> i64 => ap(fn(x: i64) => x + \"s\", n)",
                "operator/operator.no_candidate",
            ),
            (
                "const fn b(n: i64) -> i64 => ap(fn(x, y) => x, n)",
                "type/generic.unresolved",
            ),
            (
                "fn b(n: i64) -> i64 => ap(fn(x, y) => x, n)",
                "type/generic.unresolved",
            ),
            (
                "const fn b(n: i64) -> i64 => ap(fn(x: str) => 1, n)",
                "operator/operator.no_candidate",
            ),
            (
                "const fn b(n: i64) -> i64 => ap(fn(x: i64) => step(x), n)",
                "function-kind/call.role",
            ),
        ] {
            let checked = applied(candidates, call);
            assert_eq!(
                checked
                    .findings
                    .iter()
                    .map(|finding| finding.code.as_str())
                    .collect::<Vec<_>>(),
                [code],
                "{candidates:?}: {call}: {}",
                checked.report,
            );
        }
    }
}

/// The input types of the callback that `caller` gives.
fn inputs(checked: &Checked, caller: &str) -> Vec<String> {
    let (_, actual) = callback(checked, caller);
    actual
        .parameters
        .iter()
        .map(|input| input.ty().to_string())
        .collect()
}

/// FN-17, GEN-34, MAP-2 (#1466): the arguments of a `map` give an anonymous
/// function the input types it does not write, through the alternatives of
/// each candidate's `requires`: an entry of what is split, and the whole of
/// what is not. A written type keeps its choice, and a result is not needed.
#[test]
fn map_gives_an_anonymous_function_its_input_types() {
    let cases: [(&str, &[&str]); 10] = [
        (
            "fn g(a: list<i64, 2>) -> list<i64, 2> => map(fn(x) => x + 1, a)",
            &["i64"],
        ),
        (
            "const fn g(a: list<i64, 2>) -> list<i64, 2> => map(fn(x) => x + 1, a)",
            &["i64"],
        ),
        (
            "fn g(a: list<i64>) -> list<i64> => map(fn(x) => x + 1, a)",
            &["i64"],
        ),
        (
            "fn g(a: dict<str, f64>) -> dict<str, f64> => map(fn(x) => x + 1.0, a)",
            &["f64"],
        ),
        (
            "fn g(a: list<i64, 2>) -> list<str, 2> => map(fn(x) => \"a\", a)",
            &["i64"],
        ),
        (
            "fn g(a: list<i64, 2>, b: list<f64, 2>) -> list<f64, 2> => map(fn(x, y) => y, a, b)",
            &["i64", "f64"],
        ),
        (
            "fn g(a: list<i64, 2>, n: i64) -> list<i64, 2> => map(fn(x, y) => x + y, a, n)",
            &["i64", "i64"],
        ),
        (
            "fn g(a: list<i64, 2>, n: f64) -> list<f64, 2> => map(fn(x, y) => y, y: n, x: a)",
            &["i64", "f64"],
        ),
        (
            "fn g(a: list<i64, 2>, b: list<i64, 2>) -> list<i64, 2> => map(fn(x, row: list<i64, 2>) => x + row[0], a, b)",
            &["i64", "list<i64, 2>"],
        ),
        (
            "fn g(a: list<i64, 2>, n: i64) -> list<i64, 2> => map(fn(x) => x + n, a)",
            &["i64"],
        ),
    ];
    for (call, expected) in cases {
        let checked = module(&format!("{call}\n"));
        assert!(checked.findings.is_empty(), "{call}: {}", checked.report);
        assert_eq!(inputs(&checked, "g"), expected, "{call}");
    }
    let checked = module(
        "fn record(x: i64) { when { debug_print(\"{}\", x) } }
fn g(a: list<i64, 2>) { map(fn(x) => record(x), a) }
",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-34.3-7, MAP-4: the written key has the key type of the map, so only the
/// dictionary with that key type is split and the other goes whole. Neither
/// the order of the arguments nor a result type is needed to tell.
#[test]
fn a_written_key_type_decides_which_dictionary_a_map_splits() {
    for (call, expected) in [
        (
            "map(fn(key: str, x, y) => 1, a, b)",
            ["str", "i64", "dict<i64, i64>"],
        ),
        (
            "map(fn(key: str, x, y) => 1, b, a)",
            ["str", "dict<i64, i64>", "i64"],
        ),
        (
            "map(fn(key: i64, x, y) => 1, a, b)",
            ["i64", "dict<str, i64>", "i64"],
        ),
    ] {
        let checked = module(&format!(
            "fn g(a: dict<str, i64>, b: dict<i64, i64>) -> i64 {{ let out = {call}\nreturn 1 }}\n"
        ));
        assert!(checked.findings.is_empty(), "{call}: {}", checked.report);
        assert_eq!(inputs(&checked, "g"), expected, "{call}");
    }
}

/// GEN-34.5: `dict<K, Ps[a]>` names two types, so it waits until something
/// other than the callback's own body resolves K.
#[test]
fn an_alternative_with_two_open_types_waits_for_one_of_them() {
    let each = "each a in arg_keys(As) { As[a] in {Ps[a], dict<K, Ps[a]>} }";
    let receiver = |condition: &str| {
        format!(
            "const fn ap<K, ...Ps, ...As>(f: const fn(...{{Ps}}) -> K, args: ...{{As for f}}) -> i64\n    \
             requires {condition} => 1\n"
        )
    };
    let open = module(&format!(
        "{}const fn g(x: dict<str, str>) -> i64 => ap(fn(v) => v, x)\n",
        receiver(each)
    ));
    let codes: Vec<_> = open.findings.iter().map(|found| &found.code).collect();
    assert_eq!(codes, ["type/generic.unresolved"], "{}", open.report);

    // GEN-10b.2: an `any` with an alternative that does not name K binds no K.
    let any = each.replacen("each", "any", 1);
    let open = module(&format!(
        "{}const fn g(x: dict<str, str>) -> i64 => ap(fn(v) => v, x)\n",
        receiver(&format!("{each} && {any}"))
    ));
    let codes: Vec<_> = open.findings.iter().map(|found| &found.code).collect();
    assert_eq!(codes, ["type/generic.unresolved"], "{}", open.report);

    // GEN-10b.3: nor does one that leaves two generics of the receiver open.
    let open = module(
        r#"const fn ap<K, J, ...Ps, ...As>(f: const fn(...{Ps}) -> tuple<K, J>, args: ...{As for f}) -> i64
    requires each a in arg_keys(As) { As[a] in {Ps[a], dict<K, dict<J, Ps[a]>>} }
          && any a in arg_keys(As) { As[a] == dict<K, dict<J, Ps[a]>> } => 1
const fn g(x: dict<str, dict<str, str>>) -> i64 => ap(fn(v) => (v, v), x)
"#,
    );
    let codes: Vec<_> = open.findings.iter().map(|found| &found.code).collect();
    assert_eq!(codes, ["type/generic.unresolved"], "{}", open.report);

    // GEN-34.3: a result that the function writes gives K without its body.
    for (argument, expected) in [
        ("dict<str, str>", "str"),
        ("dict<str, dict<i64, str>>", "dict<i64, str>"),
    ] {
        let checked = module(&format!(
            "{}const fn g(x: {argument}) -> i64 => ap(fn(v) -> str => \"a\", x)\n",
            receiver(each)
        ));
        assert!(
            checked.findings.is_empty(),
            "{argument}: {}",
            checked.report
        );
        assert_eq!(inputs(&checked, "g"), [expected], "{argument}");
    }
    let checked = module(&format!(
        "{}const fn g(x: dict<str, str>) -> i64 => ap(fn(v) -> str => v, x)\n",
        receiver(each)
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(inputs(&checked, "g"), ["str"]);

    for condition in [format!("{each} && K == str"), format!("K == str && {each}")] {
        let checked = module(&format!(
            "{}const fn g(x: dict<str, str>) -> i64 => ap(fn(v) => v, x)\n",
            receiver(&condition)
        ));
        assert!(
            checked.findings.is_empty(),
            "{condition}: {}",
            checked.report
        );
        assert_eq!(inputs(&checked, "g"), ["str"], "{condition}");
    }

    // The input with its type written leaves K alone to resolve there.
    let checked = module(&format!(
        "{}const fn g(x: dict<str, i64>, y: dict<str, f64>) -> i64 => ap(fn(u: i64, v) => \"a\", x, y)\n",
        receiver(each)
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(inputs(&checked, "g"), ["i64", "f64"]);

    // Another conjunct reads K from the arguments alone.
    let checked = module(&format!(
        "{}const fn g(x: dict<str, f64>, y: set<str>) -> i64 => ap(fn(v, w: set<str>) => \"a\", x, y)\n",
        receiver(&format!("{each} && any T in types(As) {{ T == set<K> }}"))
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(inputs(&checked, "g"), ["f64", "set<str>"]);

    // GEN-3c.3: what such a conjunct resolves lets a written input or an
    // `any` resolve the next generic, and the other way round.
    let each = "each a in arg_keys(As) { As[a] in {Ps[a], dict<K, dict<J, Ps[a]>>} }";
    let any = "any a in arg_keys(As) { As[a] == dict<K, dict<J, Ps[a]>> }";
    let inner = "any T in types(As) { T == set<J> }";
    let outer = "any T in types(As) { T == dict<K, set<J>> }";
    for (condition, first, last, parameters, expected) in [
        (
            format!("{each} && {inner}"),
            "dict<str, dict<str, i64>>",
            "set<str>",
            "u: i64, v, w: set<str>",
            ["i64", "f64", "set<str>"],
        ),
        (
            format!("{each} && {any} && {inner}"),
            "dict<str, dict<str, f64>>",
            "set<str>",
            "u, v, w: set<str>",
            ["f64", "f64", "set<str>"],
        ),
        // K comes from `x`, and then J from `z`.
        (
            format!(
                "{} && {outer}",
                each.replace("{Ps[a],", "{Ps[a], dict<K, list<Ps[a]>>,")
            ),
            "dict<str, list<i64>>",
            "dict<str, set<str>>",
            "u: i64, v, w: dict<str, set<str>>",
            ["i64", "f64", "dict<str, set<str>>"],
        ),
    ] {
        let checked = module(&format!(
            "const fn ap<K, J, ...Ps, ...As>(f: const fn(...{{Ps}}) -> tuple<K, J>, args: ...{{As for f}}) -> i64\n    \
             requires {condition} => 1\n\
             const fn g(x: {first}, y: dict<str, dict<str, f64>>, z: {last}) -> i64 =>\n    \
             ap(fn({parameters}) => (\"a\", \"b\"), x, y, z)\n"
        ));
        assert!(
            checked.findings.is_empty(),
            "{condition}: {}",
            checked.report
        );
        assert_eq!(inputs(&checked, "g"), expected, "{condition}");
    }

    // GEN-3c.3: in either order, `narrow` gives the K that `broad` leaves
    // between two values, and `outer` then reads J.
    let each = each.replace("{Ps[a],", "{Ps[a], dict<K, list<Ps[a]>>,");
    let broad = "any a in arg_keys(As) { As[a] in {dict<K, list<Ps[a]>>, dict<K, Ps[a]>} }";
    let narrow = "any a in arg_keys(As) { As[a] == dict<K, list<Ps[a]>> }";
    for condition in [
        format!("{each} && {broad} && {narrow} && {outer}"),
        format!("{each} && {narrow} && {broad} && {outer}"),
        format!("{outer} && {broad} && {narrow} && {each}"),
    ] {
        let checked = module(&format!(
            "const fn ap<K, J, ...Ps, ...As>(f: const fn(...{{Ps}}) -> tuple<K, J>, args: ...{{As for f}}) -> i64\n    \
             requires {condition} => 1\n\
             const fn g(x: dict<str, list<i64>>, y: dict<str, dict<str, f64>>, z: dict<str, set<str>>, \
             last: dict<i64, i64>) -> i64 =>\n    \
             ap(fn(u, v, w: dict<str, set<str>>, t) => (\"a\", \"b\"), x, y, z, last)\n"
        ));
        assert!(
            checked.findings.is_empty(),
            "{condition}: {}",
            checked.report
        );
        assert_eq!(
            inputs(&checked, "g"),
            ["i64", "f64", "dict<str, set<str>>", "dict<i64, i64>"],
            "{condition}"
        );
    }
}

/// GEN-34.5, GEN-35.1: a function given by its name takes no type from
/// `dict<K, Ps[a]>` either, until something else resolves K.
#[test]
fn a_bare_function_waits_for_an_alternative_with_two_open_types() {
    const EACH: &str = "each a in arg_keys(As) { As[a] in {Ps[a], dict<K, Ps[a]>} }";
    let program = |generics: &str, result: &str, condition: &str, call: &str| {
        module(&format!(
            "const left: str = \"u\"\n\
             const fn same<T>(v: T) -> T => v\n\
             const fn text<T>(v: T) -> str => \"a\"\n\
             const fn last<T>(u: i64, v: T) -> T => v\n\
             const fn both<S, T>(u: S, v: T) -> T => v\n\
             operator pick<T>(v: T) -> T\n\
             impl const fn pick(v: str) -> str => v\n\
             const fn ap<{generics}, ...Ps, ...As>(f: const fn(...{{Ps}}) -> {result}, args: ...{{As for f}}) -> i64\n    \
             requires {condition} => 1\n\
             const fn g(x: dict<str, str>, y: dict<str, i64>, z: dict<str, f64>, w: set<str>) -> i64 => {call}\n"
        ))
    };
    // GEN-10b.2: an `any` with an alternative that does not name K binds no K.
    let unnamed = format!("{EACH} && {}", EACH.replacen("each", "any", 1));
    for (condition, call) in [
        (EACH, "ap(same, x)"),
        (EACH, "ap(pick, x)"),
        (&*unnamed, "ap(same, x)"),
    ] {
        let open = program("K", "K", condition, call);
        let codes: Vec<_> = open.findings.iter().map(|found| &found.code).collect();
        assert_eq!(
            codes,
            ["type/generic.unresolved"],
            "{condition}: {call}: {}",
            open.report
        );
    }

    let any = format!("{EACH} && any a in arg_keys(As) {{ As[a] == dict<K, Ps[a]> }}");
    let equal = format!("K == str && {EACH}");
    // GEN-3c.1: an equality gives no alternatives, and states K for `v`.
    let stated = format!("As[left] == dict<K, Ps[left]> && {EACH}");
    // GEN-3c: another conjunct reads K from the arguments alone.
    let sibling_set = format!("{EACH} && any T in types(As) {{ T == set<K> }}");
    for (generics, result, condition, call, expected) in [
        ("K", "K", &*any, "ap(same, x)", &["str"][..]),
        ("K", "K", &*equal, "ap(same, x)", &["str"]),
        ("K", "K", &*equal, "ap(pick, x)", &["str"]),
        // GEN-34.3: the result that the function declares gives K.
        ("K", "K", EACH, "ap(text, y)", &["i64"]),
        // The declared type of `u` leaves K alone to resolve there.
        ("K, R", "R", EACH, "ap(last, y, z)", &["i64", "f64"]),
        ("K, R", "R", &*stated, "ap(both, y, z)", &["i64", "f64"]),
        (
            "K, R",
            "R",
            &*sibling_set,
            "ap(both, z, w)",
            &["f64", "set<str>"],
        ),
    ] {
        let checked = program(generics, result, condition, call);
        assert!(
            checked.findings.is_empty(),
            "{condition}: {call}: {}",
            checked.report
        );
        assert_eq!(inputs(&checked, "g"), expected, "{condition}: {call}");
    }

    // GEN-34.5: a bare operator with a waiting argument beside a non-waiting
    // input, a template-fixed input, or a multi-reading sibling must not leak
    // the waiting argument's raw type into candidate selection.
    let operator_cases = concat!(
        "const left: str = \"u\"\n",
        "const right: str = \"v\"\n",
        "operator pick_both<T>(u: i64, v: T) -> T\n",
        "impl const fn pick_both(u: i64, v: dict<str, str>) -> dict<str, str> => v\n",
        "impl const fn pick_both(u: i64, v: str) -> str => v\n",
        "operator pick_one<T>(u: i64, v: T) -> T\n",
        "impl const fn pick_one(u: i64, v: str) -> str => v\n",
        "operator pick_generic<T>(u: i64, v: T) -> T\n",
        "impl const fn pick_generic<T>(u: i64, v: T) -> T => v\n",
        "operator pick_pair<A, B>(u: A, v: B) -> B\n",
        "impl const fn pick_pair(u: i64, v: dict<str, str>) -> dict<str, str> => v\n",
        "impl const fn pick_pair(u: i64, v: str) -> str => v\n",
        "const fn ap<K, ...Ps, ...As>(f: const fn(...{Ps}) -> K, args: ...{As for f}) -> i64\n",
        "    requires each a in arg_keys(As) { As[a] in {Ps[a], dict<K, Ps[a]>} } => 1\n",
        "const fn ap_fixed<K, ...Ps, ...As, const skip: str = \"u\">(f: const fn(u: i64, ...{Ps}) -> K, args: ...{As for f without skip}) -> i64\n",
        "    requires each a in arg_keys(As) { As[a] in {Ps[a], dict<K, Ps[a]>} } => 1\n",
        "const fn ap_pair<K, ...Ps, ...As>(f: const fn(...{Ps}) -> K, args: ...{As for f}) -> i64\n",
        "    requires As[left] in {Ps[left], list<Ps[left], 2>}\n",
        "          && As[right] in {Ps[right], dict<K, Ps[right]>} => 1\n",
        "const fn ap_known<K, ...Ps, ...As>(f: const fn(...{Ps}) -> K, args: ...{As for f}) -> i64\n",
        "    requires K == str && each a in arg_keys(As) { As[a] in {Ps[a], dict<K, Ps[a]>} } => 1\n",
    );
    for call in [
        "ap(pick_both, n, x)",
        "ap(pick_one, n, x)",
        "ap(pick_generic, n, x)",
        "ap_fixed(pick_both, x)",
        "ap_pair(pick_pair, pair, x)",
    ] {
        let open = module(&format!(
            "{operator_cases}const fn g(n: i64, pair: list<i64, 2>, x: dict<str, str>) -> i64 => {call}\n"
        ));
        let codes: Vec<_> = open.findings.iter().map(|found| &found.code).collect();
        assert_eq!(
            codes,
            ["type/generic.unresolved"],
            "{call}: {}",
            open.report
        );
    }
    let resolved = module(&format!(
        "{operator_cases}const fn g(n: i64, x: dict<str, str>) -> i64 => ap_known(pick_both, n, x)\n"
    ));
    assert!(resolved.findings.is_empty(), "{}", resolved.report);
    assert_eq!(inputs(&resolved, "g"), ["i64", "str"]);
}

/// EXPR-5, GEN-34.3: a `map` of many arguments does not try each way to split
/// them. The candidate for nullable inputs refuses all of them, and so does
/// every keyed candidate where the written `key` is of another type: 2^24
/// trials here, which would end in `reading.limit`.
#[test]
fn a_wide_map_does_not_try_every_split() {
    let wide = |collection: &str, key: &str| {
        let list =
            |item: &dyn Fn(usize) -> String| (0..24).map(item).collect::<Vec<_>>().join(", ");
        module(&format!(
            "fn g({}) -> i64 {{ let out = map(fn({key}{}) => 1, {})\nreturn 1 }}\n",
            list(&|i| format!("a{i}: {collection}")),
            list(&|i| format!("x{i}")),
            list(&|i| format!("a{i}")),
        ))
    };
    let checked = wide("list<i64, 2>", "");
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(inputs(&checked, "g"), ["i64"; 24]);

    let refused = wide("dict<str, i64>", "key: bool, ");
    let codes: Vec<_> = refused.findings.iter().map(|found| &found.code).collect();
    assert_eq!(
        codes,
        ["operator/operator.no_candidate"],
        "{}",
        refused.report
    );
}

/// A call of `pick` with `count` lists of three pairs and then one of four,
/// so that N has two values, whichever way each list is split. `callback` has
/// the inputs `x0` to the last, and `declared` stands before the caller.
fn pick_of_two_sizes(count: usize, callback: &str, declared: &str) -> Checked {
    module(&format!(
        "const fn pick<R, const N: i64, ...Ps, ...As>(f: const fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> i64
    requires each a in arg_keys(As) {{ As[a] in {{list<Ps[a], N>, list<list<Ps[a], 2>, N>}} }} => 1
{declared}const fn g(a: list<list<i64, 2>, 3>, b: list<list<i64, 2>, 4>) -> i64 => pick({callback}, {}b)
",
        "a, ".repeat(count)
    ))
}

/// The names `x0, x1, ..` of `count` inputs, each followed by what `ty` gives.
fn numbered(count: usize, ty: impl Fn(usize) -> String) -> String {
    let inputs: Vec<_> = (0..count).map(|i| format!("x{i}{}", ty(i))).collect();
    inputs.join(", ")
}

/// EXPR-5, GEN-34.3 (#5902): each trial fails at the last argument, so each
/// argument before it doubles them. The steps after the first failure spend
/// the statement's allowance, and the search ends with it.
fn an_untyped_callback_of_two_sizes_ends(count: usize) {
    let inputs = numbered(count + 1, |_| String::new());
    let checked = pick_of_two_sizes(count, &format!("fn({inputs}) => 1"), "");
    let codes: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
    assert_eq!(codes, ["type/reading.limit"], "{count}: {}", checked.report);
}

#[test]
fn a_callback_search_over_20_arguments_ends() {
    an_untyped_callback_of_two_sizes_ends(19);
}

#[test]
fn a_wide_callback_search_over_40_arguments_ends() {
    an_untyped_callback_of_two_sizes_ends(39);
}

/// EXPR-5, GEN-3 (#5902): the same for a named function whose inputs are open.
#[test]
fn a_named_callback_search_over_20_arguments_ends() {
    let generics: Vec<_> = (0..20).map(|i| format!("T{i}")).collect();
    let declared = format!(
        "const fn open<{}>({}) -> i64 => 1\n",
        generics.join(", "),
        numbered(20, |i| format!(": T{i}"))
    );
    let checked = pick_of_two_sizes(19, "open", &declared);
    let codes: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
    assert_eq!(codes, ["type/reading.limit"], "{}", checked.report);
}

/// EXPR-5, GEN-34.3 (#6020): joining many independent size alternatives on one
/// argument spends the construct's allowance instead of building every
/// combination before the cross-argument search starts.
#[test]
fn a_single_callback_argument_with_many_size_choices_ends() {
    let sizes: Vec<_> = (0..20).map(|i| format!("const N{i}: i64")).collect();
    let conditions: Vec<_> = (0..20)
        .map(|i| format!("As[a] in {{list<list<Ps[a], N{i}>, 3>, list<list<Ps[a], 2>, N{i}>}}"))
        .collect();
    for (declared, callback) in [
        ("", "fn(x) => 1"),
        ("const fn open<T>(x: T) -> i64 => 1\n", "open"),
    ] {
        let checked = module(&format!(
            "const fn pick<R, {}, ...Ps, ...As>(f: const fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> i64
    requires each a in arg_keys(As) {{ {} }} => 1
{declared}const fn g(a: list<list<i64, 2>, 3>) -> i64 => pick({callback}, a)
",
            sizes.join(", "),
            conditions.join(" && "),
        ));
        let codes: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
        assert_eq!(
            codes,
            ["type/reading.limit"],
            "{callback}: {}",
            checked.report
        );
    }
}

/// EXPR-5, FN-17 (#6020): an operator callback search whose allowance runs out
/// stops with `reading.limit` and does not retry using types alone to emit a
/// false `operator.no_candidate`.
#[test]
fn an_exhausted_operator_callback_search_reports_only_the_limit() {
    let generics: Vec<_> = (0..20).map(|i| format!("T{i}")).collect();
    let pairs = vec!["pair"; 20].join(", ");
    let checked = module(&format!(
        "const fn pick<R, ...Ps, ...As>(f: const fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> i64
    requires each a in arg_keys(As) {{ As[a] in {{Ps[a], list<Ps[a], 2>}} }} => 1
operator whole<{}>({}) -> i64
impl const fn whole({}) -> i64 => 1
const fn g(pair: list<i64, 2>) -> i64 => pick(whole, {pairs})
",
        generics.join(", "),
        numbered(20, |i| format!(": T{i}")),
        numbered(20, |_| ": list<i64, 2>".to_string()),
    ));
    let codes: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
    assert_eq!(codes, ["type/reading.limit"], "{}", checked.report);
}

/// GEN-34.3 (#5902): a short search that fails reports only the open types.
#[test]
fn a_short_callback_search_that_fails_has_one_report() {
    let checked = pick_of_two_sizes(2, "fn(x0, x1, x2) => 1", "");
    let codes: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
    assert_eq!(codes, ["type/generic.unresolved"], "{}", checked.report);
}

/// GEN-34.3 (#5902): what the operator itself requires takes part in the
/// choice as the candidate's `requires` does. A wide call does not try each
/// split to find what each argument shows by itself.
#[test]
fn an_operators_own_requires_takes_part_in_the_choice() {
    for count in [1, 20] {
        let names = numbered(count, |_| String::new());
        let pairs = vec!["pair"; count].join(", ");
        let checked = module(&format!(
            "operator pick<R, ...Ps, ...As>(f: const fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> i64
    requires each T in types(Ps) {{ T == list<i64, 2> }}
impl const fn pick<R, ...Ps, ...As>(f: const fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> i64
    requires each a in arg_keys(As) {{ As[a] in {{Ps[a], list<Ps[a], 2>}} }} => 1
const fn g(pair: list<i64, 2>) -> i64 => pick(fn({names}) => 1, {pairs})
"
        ));
        assert!(checked.findings.is_empty(), "{count}: {}", checked.report);
        assert_eq!(inputs(&checked, "g"), vec!["list<i64, 2>"; count]);
    }
}

/// GEN-10, GEN-34.3 (#5902): a condition that expands the pack within an
/// `each` is tried with the whole pack.
#[test]
fn a_condition_over_the_whole_pack_sees_each_entry() {
    let checked = module(
        "const fn pick<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires each a in arg_keys(As) { As[a] in {Ps[a], list<Ps[a], 2>} && tuple<...Ps> == tuple<list<i64, 2>, i64> } => 1
const fn g(pair: list<i64, 2>, n: i64) -> i64 => pick(fn(x, y) => 1, pair, n)
",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(inputs(&checked, "g"), ["list<i64, 2>", "i64"]);
}

/// GEN-18, GEN-34.3 (#5902): the trial knows the laws of the call's other
/// functions, so a split that only a commutative one allows is refused for
/// `plain`, in a function and in a candidate.
#[test]
fn the_laws_of_another_callback_take_part_in_the_choice() {
    let parameters = "<R, ...Ps, ...As>(other: const fn(i64, i64) -> i64, f: const fn(...{Ps}) -> R, args: ...{As for f}) -> i64";
    let condition = "requires each a in arg_keys(As) { As[a] in {Ps[a], list<Ps[a], 2>} }
          && (commutative(other) || each T in types(Ps) { T == list<i64, 2> }) => 1";
    for receiver in [
        format!("const fn pick{parameters}\n    {condition}\n"),
        format!("operator pick{parameters}\nimpl const fn pick{parameters}\n    {condition}\n"),
    ] {
        for (other, expected) in [("plain", "list<i64, 2>"), ("add_", "i64")] {
            let checked = module(&format!(
                "const fn plain(a: i64, b: i64) -> i64 => a
{receiver}const fn g(pair: list<i64, 2>) -> i64 => pick({other}, fn(x) => 1, pair)
"
            ));
            assert!(
                checked.findings.is_empty(),
                "{receiver}{other}: {}",
                checked.report
            );
            let (_, actual) = callback_at(&checked, "g", 1);
            assert_eq!(
                actual.parameters[0].ty().to_string(),
                expected,
                "{receiver}{other}"
            );
        }
    }
}

/// FN-17, GEN-34: what the arguments leave open, or no candidate takes, is
/// reported once. A fault in the body is the body's, though several
/// candidates read it (ERR-9).
#[test]
fn a_map_reports_an_anonymous_function_it_cannot_type() {
    for (call, code, at) in [
        // No argument reaches `y`, and nothing relates the key to one.
        (
            "fn g(a: list<i64, 2>) -> list<i64, 2> => map(fn(x, y) => x, a)",
            "type/generic.unresolved",
            "x",
        ),
        (
            "fn g(a: list<i64, 2>) -> list<i64, 2> => map(fn(key, x) => x, a)",
            "type/generic.unresolved",
            "key",
        ),
        // GEN-34.7: the lists split together have one size, so either may be
        // the one that is split.
        (
            "fn g(a: list<i64, 2>, b: list<i64, 3>) -> i64 { let out = map(fn(x, y) => 1, a, b)\nreturn 1 }",
            "operator/operator.no_candidate",
            "map",
        ),
        // MAP-3: nothing is split.
        (
            "fn g(n: i64) -> i64 { let out = map(fn(x) => x, n)\nreturn n }",
            "operator/operator.no_candidate",
            "map",
        ),
    ] {
        let checked = module(&format!("{call}\n"));
        let found: Vec<_> = checked
            .findings
            .iter()
            .map(|finding| (finding.code.as_str(), finding.primary.as_str()))
            .collect();
        assert_eq!(found, [(code, at)], "{call}: {}", checked.report);
    }
    let body = module("fn g(a: list<i64, 2>) -> list<i64, 2> => map(fn(x) => x + \"s\", a)\n");
    assert_eq!(body.findings.len(), 1, "{}", body.report);
    assert_eq!(body.findings[0].code, "operator/operator.no_candidate");
    assert_ne!(body.findings[0].primary, "map", "{}", body.report);
}

/// GEN-34.8, GEN-7: a generic body gives the callback a type only where no
/// instance could split what the body takes whole. An instance reads the
/// call with its own types.
#[test]
fn a_generic_body_types_a_reflected_anonymous_function() {
    let pick =
        "const fn pick<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires each a in arg_keys(As) { As[a] in {Ps[a], list<Ps[a], 2>} } => 1\n";
    for (caller, expected) in [
        ("const fn g<V>(x: V) -> i64 => pick(fn(v) => 1, x)", None),
        (
            "const fn g<V>(x: V) -> i64 requires V in {i64, f64} => pick(fn(v) => 1, x)",
            Some("V"),
        ),
        (
            "const fn g<V>(x: list<V, 2>) -> i64 => pick(fn(v) => 1, x)",
            Some("V"),
        ),
    ] {
        let checked = module(&format!("{pick}{caller}\n"));
        if let Some(expected) = expected {
            assert!(checked.findings.is_empty(), "{caller}: {}", checked.report);
            assert_eq!(inputs(&checked, "g"), [expected], "{caller}");
        } else {
            let codes: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
            assert_eq!(codes, ["type/generic.unresolved"], "{}", checked.report);
        }
    }
    let checked = module(
        "fn same<V>(xs: list<V, 2>) -> list<V, 2> => map(fn(x) => x, xs)
fn numbers(xs: list<i64, 2>) -> list<i64, 2> => same(xs)
fn rows(xs: list<list<i64, 2>, 2>) -> list<list<i64, 2>, 2> => same(xs)
",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    let made = common::monomorphise_with_diagnostics(&checked.program, &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{:?}", diagnostics.as_slice());
    assert!(made.declined().is_empty());
}

/// FN-17a, condition 1: the temporal candidate alone takes a function whose
/// body composes a temporal call.
#[test]
fn a_reflected_anonymous_function_may_still_compose() {
    let checked = applied(
        &[VALUE, TEMPORAL],
        "fn g(n: i64) -> i64 => ap(fn(x: i64) => step(x), n)\n",
    );
    assert!(!checked.rejected, "{}", checked.report);
    let (_, taken) = callback(&checked, "g");
    assert!(!taken.value, "{taken:?}");
}

/// ERR-9: a call whose callback is refused is not also reported for the
/// pack its arguments were to fill (#713).
#[test]
fn a_refused_callback_has_one_report() {
    let checked = module(
        r#"const fn identity<T>(value: T) -> T => value
const fn invoke<...Ps, ...As>(f: const fn(...{Ps}) -> i64, args: ...{As for f}) -> i64
    requires each k in arg_keys(As) { As[k] == Ps[k] } => f(...args)
test bad { assert invoke(identity<f64>, value: 1) == 1 }
"#,
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:26 type/type.mismatch FN-17"],
        "{}",
        checked.report
    );
}

/// FN-8, ERR-9: nor is one whose callback is left without an argument it
/// needs (#835).
#[test]
fn a_callback_left_without_an_argument_has_one_report() {
    let checked = module(
        r#"const fn relay_callback<...Ps, ...As>(
    f: const fn(...{Ps}) -> i64, args: ...{As for f},
) -> i64 => f(...args)
const fn target(first: i64, last: i64) -> i64 => first + last
test missing { assert relay_callback(target, 1) == 3 }
"#,
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/argument.missing");
}

/// FN-17, GEN-3a, GEN-10b: the category test offers no binding.
/// The other field view supplies the callback's otherwise open result.
#[test]
fn a_struct_category_keeps_callback_result_evidence() {
    let checked = module(
        "struct Tag { id: i64 }
         struct Row {
             names: list<str>
             tag: Tag
         }
         const fn empty<T>() -> list<T> => []
         const fn take<K, ...Ps, ...As>(cb: const fn(...{Ps}) -> list<K>, args: ...{As for cb}) -> i64
            requires any T in field_types(Row) { T == list<K> }
                  && any U in field_types(Row) { U in struct } => 1
         const fn chosen() -> i64 => take(empty)",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let (_, actual) = callback(&checked, "chosen");
    assert_eq!(actual.result.as_ref().unwrap().to_string(), "list<str>");
}
