//! Required evaluation and the expected type of parameter defaults (UNIT-8).

use crate::common;

use common::module;
use hgl_analyser::call_inputs::{DefaultValue, LeftOut, left_out};
use hgl_analyser::hir::{
    BinaryOperator, Callee, DefaultExpr, Expr, ExprKind, Form, Stmt, Value, walk_statements,
};

/// UNIT-8 and ERR-9: reject a required failure, with the ordinary
/// EXPR-6 evaluation order for an operand the left side skips.
#[test]
fn a_known_failure_in_a_default_is_rejected() {
    let checked = module(concat!(
        "const fn fails(value: i64 = 1 // 0) -> i64 => value\n",
        "const fn skips(value: bool = false && 1 // 0 > 0) -> bool => value\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:2:29 type/constant.failure UNIT-8"],
        "{}",
        checked.report
    );
}

/// EXPR-6: a generic condition decides whether the right operand is
/// evaluated when a concrete call uses the default.
#[test]
fn a_short_circuiting_default_is_checked_at_its_use() {
    let defaults = concat!(
        "const fn either<const Skip: bool>(value: bool = Skip || (1 // 0 == 0)) -> bool => value\n",
        "const fn both<const Run: bool>(value: bool = Run && (1 // 0 == 0)) -> bool => value\n",
        "const fn forward<const Skip: bool>() -> bool => either<Skip>()\n",
    );
    let good = module(&format!(
        "{defaults}\
         const fn skips() -> bool => either<true>() || both<false>()\n\
         const fn supplied() -> bool => either<false>(true)\n\
         const fn skips_forwarded() -> bool => forward<true>()\n",
    ));
    assert!(good.summary().is_empty(), "{}", good.report);
    let bad = module(&format!(
        "{defaults}\
         const fn fails_and() -> bool => both<true>()\n\
         const fn fails_forwarded() -> bool => forward<false>()\n",
    ));
    assert_eq!(
        bad.summary(),
        [
            "m.hgl:2:49 type/constant.failure UNIT-8",
            "m.hgl:3:46 type/constant.failure UNIT-8",
        ],
        "{}",
        bad.report
    );
}

/// UNIT-8: a constant of a window publishes an arrival (TYPE-11),
/// and one of an atomic input publishes its whole payload (TYPE-9).
#[test]
fn a_temporal_default_is_checked_against_what_it_publishes() {
    let checked = module(concat!(
        "fn window_default(value: rolling_window<i64, 5> = \"wrong\") {}\n",
        "fn atomic_default(value: atomic<list<i64>> = \"wrong\") {}\n",
        "fn window_arrival(value: rolling_window<i64, 5> = 1) {}\n",
        "fn atomic_payload(value: atomic<list<i64>> = []) {}\n",
        "fn silent_window(value: rolling_window<i64, 5>? = null) {}\n",
        "fn null_arrival(value: rolling_window<i64?, 5> = delta<i64?>()) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:51 type/type.mismatch EXPR-5",
            "m.hgl:3:46 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-7 and UNIT-8: the omitted value is read in its own scope.
/// GEN-7: each making call reports a default that fails for its instance.
#[test]
fn an_omitted_default_fits_the_concrete_parameter_type() {
    let default = "const fn choose<T>(value: T, fallback: T = 1) -> T => fallback\n";
    let direct = module(&format!(
        "{default}\
         const fn wrong() -> str => choose(\"text\")\n\
         const fn another() -> str => choose(\"more\")\n\
         const fn different() -> bool => choose(false)\n\
         const fn good() -> i64 => choose(2)\n\
         const fn supplied() -> str => choose(\"text\", \"given\")\n",
    ));
    assert_eq!(
        direct.summary(),
        [
            "m.hgl:3:28 type/type.mismatch EXPR-5",
            "m.hgl:4:30 type/type.mismatch EXPR-5",
            "m.hgl:5:33 type/type.mismatch EXPR-5",
        ],
        "{}",
        direct.report
    );
    for label in [
        "the omitted default is checked here",
        "this call makes the instance `choose<str>`",
        "this call makes the instance `choose<bool>`",
    ] {
        assert!(direct.report.contains(label), "{}", direct.report);
    }

    let nested = module(&format!(
        "{default}\
         const fn forwards<T>(value: T) -> T => choose(value)\n\
         const fn outer<T>(value: T) -> T => forwards(value)\n\
         const fn wrong() -> str => outer(\"text\")\n\
         const fn another() -> str => outer(\"more\")\n\
         const fn different() -> bool => outer(false)\n\
         const fn good() -> i64 => outer(2)\n",
    ));
    assert_eq!(
        nested.summary(),
        [
            "m.hgl:5:28 type/type.mismatch EXPR-5",
            "m.hgl:6:30 type/type.mismatch EXPR-5",
            "m.hgl:7:33 type/type.mismatch EXPR-5",
        ],
        "{}",
        nested.report
    );
    for label in [
        "the omitted default is checked here",
        "this call makes the instance `choose<str>`",
        "this call makes the instance `forwards<str>`",
        "this call makes the instance `outer<str>`",
    ] {
        assert!(nested.report.contains(label), "{}", nested.report);
    }
}

/// GEN-7 and UNIT-8: a call in a default carries the path from its caller.
#[test]
fn an_omitted_default_keeps_the_path_through_another_default() {
    let checked = module(concat!(
        "const fn choose<T>(fallback: T = 1) -> T => fallback\n",
        "const fn with_default<T>(fallback: T = choose<T>()) -> T => fallback\n",
        "const fn wrong() -> str => with_default<str>()\n",
        "const fn okay() -> i64 => with_default<i64>()\n",
        "const fn supplied() -> str => with_default<str>(\"given\")\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:28 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
    for label in [
        "the omitted default is checked here",
        "this call makes the instance `choose<str>`",
        "this call makes the instance `with_default<str>`",
    ] {
        assert!(checked.report.contains(label), "{}", checked.report);
    }
}

/// UNIT-8 and GEN-7: only an actual omission makes a default's helper.
#[test]
fn a_default_helper_uses_the_call_that_omits_the_default() {
    let definitions = concat!(
        "const fn choose<T>(fallback: T = 1) -> T => fallback\n",
        "const fn helper<T>() -> T => choose<T>()\n",
        "const fn with_default<T>(fallback: T = helper<T>()) -> T => fallback\n",
        "const fn wraps<T>() -> T => with_default<T>()\n",
        "const fn good() -> i64 => wraps<i64>()\n",
        "const fn supplied() -> str => with_default<str>(\"given\")\n",
    );
    let accepted = module(definitions);
    assert!(accepted.findings.is_empty(), "{}", accepted.report);
    let checked = module(&format!(
        "{definitions}\n\
         const fn direct() -> str => with_default<str>()\n\
         const fn forwarded() -> str => wraps<str>()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:29 type/type.mismatch EXPR-5",
            "m.hgl:10:32 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
    for label in [
        "the omitted default is checked here",
        "this call makes the instance `choose<str>`",
        "this call makes the instance `helper<str>`",
        "this call makes the instance `with_default<str>`",
        "this call makes the instance `wraps<str>`",
    ] {
        assert!(checked.report.contains(label), "{}", checked.report);
    }
}

/// The helper can depend on a generic even if the default's type is fixed.
#[test]
fn a_fixed_default_type_still_checks_the_generic_helper_at_omission() {
    let definitions = concat!(
        "const fn choose<T>(fallback: T = 1) -> T => fallback\n",
        "const fn helper<T>() -> i64 {\n",
        "    let selected = choose<T>()\n",
        "    return 7\n",
        "}\n",
        "const fn with_default<T>(fallback: i64 = helper<T>()) -> i64 => fallback\n",
        "const fn good() -> i64 => with_default<i64>()\n",
        "const fn supplied() -> i64 => with_default<str>(8)\n",
    );
    let accepted = module(definitions);
    assert!(accepted.findings.is_empty(), "{}", accepted.report);
    let checked = module(&format!(
        "{definitions}\nconst fn wrong() -> i64 => with_default<str>()\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:28 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
}

/// The argument evaluator still reports a live computed generic failure.
#[test]
fn an_omitted_default_keeps_the_helper_constant_failure() {
    let checked = module(concat!(
        "const fn one<const N: i64>() -> i64 => N\n",
        "const fn read<const N: i64>(fallback: i64 = one<(1 // N)>()) -> i64 => fallback\n",
        "const fn wrong() -> i64 => read<0>()\n",
        "const fn good() -> i64 => read<1>()\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:28 type/generic.argument_constant GEN-8"],
        "{}",
        checked.report
    );
}

/// CTRL-16 and UNIT-8: only an omitted default reads the selected pack arm.
/// Report a rejected arm at the call that supplies its keys (GEN-7).
#[test]
fn an_omitted_default_checks_the_pack_arm_at_the_making_call() {
    let defaults = concat!(
        "const First: i64 = 0\n",
        "const fn price<...Ps>(value: i64 = if First in arg_keys(Ps) { 11 } else { \"wrong\" }, items: ...Ps) -> i64 => value\n",
        "const fn config<...Ps>{value: i64 = if First in arg_keys(Ps) { 11 } else { \"wrong\" }}(items: ...Ps) -> i64 => value\n",
        "const fn forward<...Ps>(items: ...Ps) -> i64 => config(...items)\n",
    );
    let accepted = module(&format!(
        "{defaults}\
         const fn explicit() -> i64 => price(23)\n\
         const fn selected() -> i64 => config(true) + forward(true)\n"
    ));
    assert!(accepted.summary().is_empty(), "{}", accepted.report);
    let rejected = module(&format!(
        "{defaults}\
         const fn direct() -> i64 => price()\n\
         const fn nested() -> i64 => forward()\n"
    ));
    assert_eq!(
        rejected.summary(),
        [
            "m.hgl:6:29 type/type.mismatch EXPR-5",
            "m.hgl:7:29 type/type.mismatch EXPR-5",
        ],
        "{}",
        rejected.report
    );
    assert!(
        rejected
            .report
            .contains("in the selected arm of the default")
    );
}

/// Scalar value produced by the tiny HIR evaluator for pack-key default tests.
#[derive(Debug, Clone, PartialEq, Eq)]
enum EvalValue {
    Int(i64),
    Str(String),
}

/// Find the sole function call in `caller`'s body and return its callee and arguments.
fn sole_call(
    checked: &common::Checked,
    caller: &str,
) -> (Callee, Vec<hgl_analyser::hir::Argument>) {
    let mut called = None;
    walk_statements(&common::body(checked, caller).statements, &mut |value| {
        if let ExprKind::Call {
            callee: callee @ Callee::Function { .. },
            arguments,
            ..
        } = &value.kind
        {
            assert!(called.is_none(), "{caller} made more than one call");
            called = Some((callee.clone(), arguments.clone()));
        }
    });
    called.unwrap_or_else(|| panic!("{caller} did not call a function"))
}

/// Evaluate the small subset of HIR emitted by the pack-key loop defaults below.
/// Panics on any unexpected node (including an unexpanded `DeferredPackKeyLoop`).
fn eval_default(default: &DefaultExpr) -> EvalValue {
    fn eval_expr(expr: &Expr, env: &mut [Option<EvalValue>]) -> EvalValue {
        match &expr.kind {
            ExprKind::Literal(Value::Int(n)) => EvalValue::Int(*n),
            ExprKind::Literal(Value::Str(s)) => EvalValue::Str(s.clone()),
            ExprKind::Local(id) => env[*id]
                .clone()
                .unwrap_or_else(|| panic!("local {id} read before initialization")),
            ExprKind::Block { statements, value } => {
                for stmt in statements {
                    eval_stmt(stmt, env);
                }
                let result = value.as_ref().expect("block must produce a value");
                eval_expr(result, env)
            }
            ExprKind::Call {
                callee: Callee::Candidate { .. },
                arguments,
                form: Form::Binary(operator),
                ..
            } => {
                let [left, right] = arguments.as_slice() else {
                    panic!("expected two operands for {operator:?}, got {arguments:?}");
                };
                assert_eq!(left.parameter, Some(0));
                assert_eq!(right.parameter, Some(1));
                match (
                    operator,
                    eval_expr(&left.value, env),
                    eval_expr(&right.value, env),
                ) {
                    (BinaryOperator::Add, EvalValue::Int(a), EvalValue::Int(b)) => {
                        EvalValue::Int(a + b)
                    }
                    (BinaryOperator::Multiply, EvalValue::Int(a), EvalValue::Int(b)) => {
                        EvalValue::Int(a * b)
                    }
                    (BinaryOperator::Add, EvalValue::Str(a), EvalValue::Str(b)) => {
                        EvalValue::Str(format!("{a}{b}"))
                    }
                    (op, left, right) => {
                        panic!("unsupported binary op {op:?} on {left:?}, {right:?}")
                    }
                }
            }
            other => panic!("unexpected expression in pack-key loop default: {other:?}"),
        }
    }

    fn eval_stmt(stmt: &Stmt, env: &mut [Option<EvalValue>]) {
        match stmt {
            Stmt::Declare { local, value } => {
                env[*local] = value.as_ref().map(|expr| eval_expr(expr, env));
            }
            Stmt::Assign {
                local,
                operator,
                value,
                ..
            } => {
                // HIR stores compound assignments (`+=`) as `name = name + rhs`.
                if let Some(expected_op) = operator {
                    assert!(
                        matches!(
                            &value.kind,
                            ExprKind::Call {
                                callee: Callee::Candidate { .. },
                                form: Form::Binary(op),
                                ..
                            } if op == expected_op
                        ),
                        "compound assignment operator {expected_op:?} did not match {value:?}"
                    );
                }
                env[*local] = Some(eval_expr(value, env));
            }
            Stmt::Expr(expr) => {
                let ExprKind::Block { statements, value } = &expr.kind else {
                    panic!("unexpected statement expression: {expr:?}");
                };
                for inner in statements {
                    eval_stmt(inner, env);
                }
                assert!(
                    value.is_none(),
                    "statement block unexpectedly produced a value"
                );
            }
            other => panic!("unexpected statement in pack-key loop default: {other:?}"),
        }
    }

    let mut env = vec![None; default.locals.len()];
    eval_expr(&default.value, &mut env)
}

/// UNIT-8 and GEN-7/17: an omitted default rereads its standalone pack-key
/// loop with no keys and with the two keys supplied by the call, both via
/// direct specialization and through `call_inputs::left_out`.
#[test]
fn an_omitted_default_rereads_a_pack_key_loop() {
    let checked = module(concat!(
        "const fn count<...Ps>{value: i64 = {\n",
        "    var count = 0\n",
        "    for key in arg_keys(Ps) { count += 1 }\n",
        "    count\n",
        "}}(items: ...Ps) -> i64 => value\n",
        "const fn zero() -> i64 => count()\n",
        "const fn two() -> i64 => count(10, 20)\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    for (caller, expected) in [("zero", 0_usize), ("two", 2)] {
        let (callee, arguments) = sole_call(&checked, caller);
        assert_eq!(
            arguments.len(),
            expected,
            "{caller} supplied unexpected arguments: {arguments:?}"
        );
        assert!(
            arguments
                .iter()
                .all(|argument| argument.parameter == Some(1)),
            "{caller} did not pass its arguments solely to `items`: {arguments:?}"
        );
        let owner = callee.declaration().unwrap();
        let hgl_analyser::Detail::Callable(signature) =
            &checked.program.modules[owner.0].details[owner.1]
        else {
            unreachable!()
        };
        assert_eq!(signature.parameters[0].name, "value");
        assert_eq!(signature.parameters[1].name, "items");
        let mut diagnostics = hgl_diagnostics::Diagnostics::new();
        let specialized = checked.program.specialize_parameter_default(
            checked.program.modules[owner.0].defaults[owner.1][0]
                .as_ref()
                .unwrap(),
            owner,
            callee.generics(),
            callee.type_packs(),
            &signature.parameters[0],
            &mut diagnostics,
        );
        assert!(!diagnostics.has_errors(), "{:?}", diagnostics.as_slice());
        let mut increments = 0;
        specialized.value.walk(&mut |value| {
            increments += usize::from(matches!(value.kind, ExprKind::Literal(Value::Int(1))));
        });
        assert_eq!(
            increments, expected,
            "{caller}: {callee:?}\n{specialized:?}"
        );
        let expected_value = EvalValue::Int(i64::try_from(expected).unwrap());
        assert_eq!(
            eval_default(&specialized),
            expected_value,
            "{caller}: direct specialization evaluated unexpectedly\n{specialized:?}"
        );
        let Some(LeftOut::Default(DefaultValue::Specialized(consumed))) =
            left_out(&checked.program, &callee, 0, &signature.parameters[0])
        else {
            panic!("{caller}: `left_out` did not return a specialized default for {callee:?}");
        };
        assert_eq!(
            eval_default(&consumed),
            expected_value,
            "{caller}: consumed default evaluated unexpectedly\n{consumed:?}"
        );
    }
}

/// UNIT-8, GEN-7 and GEN-17: the specialized default consumed through
/// `call_inputs::left_out` observes pack keys in pack order, both for
/// positional keys (`0`, `1`) and for named keys in written call order.
#[test]
fn an_omitted_default_keeps_pack_key_order() {
    let checked = module(concat!(
        "const fn positional<...Ps>{value: i64 = {\n",
        "    var acc = 0\n",
        "    for key in arg_keys(Ps) { acc = acc * 10 + key + 1 }\n",
        "    acc\n",
        "}}(items: ...Ps) -> i64 => value\n",
        "const fn pos_zero() -> i64 => positional()\n",
        "const fn pos_two() -> i64 => positional(10, 20)\n",
        "const fn named<...Ps>{value: str = {\n",
        "    var seen = \"\"\n",
        "    for key in arg_keys(Ps) { seen += key }\n",
        "    seen\n",
        "}}(items: ...{Ps}) -> str => value\n",
        "const fn named_zero() -> str => named()\n",
        "const fn named_ab() -> str => named(alpha: 10, beta: 20)\n",
        "const fn named_ba() -> str => named(beta: 20, alpha: 10)\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    for (caller, supplied, expected) in [
        ("pos_zero", 0, EvalValue::Int(0)),
        ("pos_two", 2, EvalValue::Int(12)),
        ("named_zero", 0, EvalValue::Str(String::new())),
        ("named_ab", 2, EvalValue::Str("alphabeta".to_string())),
        ("named_ba", 2, EvalValue::Str("betaalpha".to_string())),
    ] {
        let (callee, arguments) = sole_call(&checked, caller);
        assert_eq!(
            arguments.len(),
            supplied,
            "{caller} supplied unexpected arguments: {arguments:?}"
        );
        assert!(
            arguments
                .iter()
                .all(|argument| argument.parameter == Some(1)),
            "{caller} did not pass its arguments solely to `items`: {arguments:?}"
        );
        let owner = callee.declaration().unwrap();
        let hgl_analyser::Detail::Callable(signature) =
            &checked.program.modules[owner.0].details[owner.1]
        else {
            unreachable!()
        };
        assert_eq!(signature.parameters[0].name, "value");
        assert_eq!(signature.parameters[1].name, "items");
        let Some(LeftOut::Default(DefaultValue::Specialized(consumed))) =
            left_out(&checked.program, &callee, 0, &signature.parameters[0])
        else {
            panic!("{caller}: `left_out` did not return a specialized default for {callee:?}");
        };
        assert_eq!(
            eval_default(&consumed),
            expected,
            "{caller}: {callee:?}\n{consumed:?}"
        );
    }
}

/// CTRL-16 and UNIT-8: a directly invoked anonymous function waits for
/// the omitted default's concrete pack keys, even when another call wraps it.
#[test]
fn an_omitted_default_checks_pack_guards_inside_direct_calls() {
    let defaults = concat!(
        "const Key: i64 = 0\n",
        "const fn good<...Ps>(value: i64 = (fn() -> i64 => if Key in arg_keys(Ps) { \"wrong\" } else { 7 })(), items: ...Ps) -> i64 => value\n",
        "const fn bad<...Ps>(value: i64 = (fn() -> i64 => (fn() -> i64 => if Key in arg_keys(Ps) { 7 } else { \"wrong\" })())(), items: ...Ps) -> i64 => value\n",
    );
    let accepted = module(&format!(
        "{defaults}\
         const fn chosen() -> i64 => good()\n\
         const fn supplied() -> i64 => bad(23)\n"
    ));
    assert!(accepted.summary().is_empty(), "{}", accepted.report);
    let rejected = module(&format!("{defaults}const fn rejected() -> i64 => bad()\n"));
    assert_eq!(
        rejected.summary(),
        ["m.hgl:5:31 type/type.mismatch EXPR-5"],
        "{}",
        rejected.report
    );
    assert!(
        rejected
            .report
            .contains("in the selected arm of the default")
    );
}

/// UNIT-8: the omitted default's dependency cycle reads even an arm
/// absent in every making instance. A call giving the argument is safe.
#[test]
fn a_pack_guarded_default_keeps_its_written_dependencies() {
    let checked = module(concat!(
        "const First: i64 = 0\n",
        "const fn price<...Ps>(value: i64 = if First in arg_keys(Ps) { relay() } else { 7 }, items: ...Ps) -> i64 => value\n",
        "const fn relay() -> i64 => price()\n",
        "const fn safe<...Ps>(value: i64 = if First in arg_keys(Ps) { safe(3) } else { 7 }, items: ...Ps) -> i64 => value\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:36 name/default.cycle UNIT-8"],
        "{}",
        checked.report
    );
    assert!(checked.report.contains("through `relay`"));
}

/// UNIT-7 excludes formals from every written default arm.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_pack_guarded_default_excludes_its_own_formals() {
    let defaults = concat!(
        "const First: i64 = 0\n",
        "const formal: i64 = 17\n",
        "const fn price<...Ps>{value: i64 = if First in arg_keys(Ps) { formal } else { 7 }}(formal: i64, items: ...Ps) -> i64 => value\n",
    );
    for use_default in [
        "",
        "const fn selected() -> i64 => price(23, true)\n",
        "const fn untaken() -> i64 => price(23)\n",
        "const fn override() -> i64 => price{value: 11}(23, true)\n",
    ] {
        let checked = module(&format!("{defaults}{use_default}"));
        assert_eq!(
            checked.summary(),
            ["m.hgl:4:63 name/default.formal_argument UNIT-7"],
            "{}",
            checked.report
        );
    }
    let lexical = module(concat!(
        "const First: i64 = 0\n",
        "const formal: i64 = 17\n",
        "const fn price<...Ps>{value: i64 = if First in arg_keys(Ps) { formal } else { 7 }}(items: ...Ps) -> i64 => value\n",
        "const fn caller(formal: i64) -> i64 => price(true)\n",
    ));
    assert!(lexical.summary().is_empty(), "{}", lexical.report);
}

/// UNIT-8 and EXPR-5: an aggregate literal takes the omitted parameter's
/// instantiated element types, rather than keeping its declaration-time i64s.
#[test]
fn generic_literal_defaults_use_the_concrete_context() {
    let checked = module(concat!(
        "const fn listed<T>(fallback: T = [1]) -> T => fallback\n",
        "const fn paired<T>(fallback: T = (1, 2)) -> T => fallback\n",
        "const fn optional<T>(fallback: T? = [1]) -> T? => fallback\n",
        "struct Holder<T> { value: T = [1] }\n",
        "const fn floats() -> list<f64> => listed<list<f64>>()\n",
        "const fn tupled() -> tuple<f64, f64> => paired<tuple<f64, f64>>()\n",
        "const fn nullable() -> list<f64>? => optional<list<f64>>()\n",
        "const fn field() -> Holder<list<f64>> => Holder<list<f64>>()\n",
        "const fn supplied() -> str => listed<str>(\"given\")\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// EXPR-5: rereading a named constant does not turn it into an aggregate
/// literal, so its already established integer element type cannot widen.
#[test]
fn a_named_default_keeps_its_established_element_type() {
    let checked = module(concat!(
        "const ints: list<i64> = [1]\n",
        "const fn listed<T>(fallback: T = ints) -> T => fallback\n",
        "const fn wrong() -> list<f64> => listed<list<f64>>()\n",
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(
        checked.findings[0].code, "type/type.mismatch",
        "{}",
        checked.report
    );
}

/// UNIT-8, ERR-9: the catalogued constant.failure code also
/// covers field defaults; an operand skipped by EXPR-6 does not fail.
#[test]
fn field_defaults_use_the_catalogued_constant_failure_code() {
    let checked = module(concat!(
        "struct Bad { value: i64 = 1 // 0 }\n",
        "struct Skipped { value: bool = false && (1 // 0 == 0) }\n",
        "const fn supplied() -> Bad => Bad(value: 1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:2:27 type/constant.failure UNIT-8"],
        "{}",
        checked.report
    );
}

/// ERR-9: an earlier type error prevents another diagnostic about the
/// same field default's required evaluation.
#[test]
fn an_invalid_field_default_type_does_not_cascade_to_constant_failure() {
    let checked = module("struct Bad { value: bool = 1 // 0 }\n");
    assert_eq!(
        checked.summary(),
        ["m.hgl:2:30 operator/operator.no_candidate OPS-1"],
        "{}",
        checked.report
    );
}

/// EXPR-7, GEN-7l: the default a call takes has the position its generic
/// argument works out, not the arithmetic that gives it.
#[test]
fn an_omitted_default_keeps_the_position_an_argument_decides() {
    let checked = module(concat!(
        "const fn pick<const N: i64>(x: i64 = (3, 4)[N + 1]) -> i64 => x\n",
        "const fn second() -> i64 => pick<0>()\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    let (callee, _) = sole_call(&checked, "second");
    let owner = callee.declaration().unwrap();
    let hgl_analyser::Detail::Callable(signature) =
        &checked.program.modules[owner.0].details[owner.1]
    else {
        unreachable!()
    };
    let Some(LeftOut::Default(default)) =
        left_out(&checked.program, &callee, 0, &signature.parameters[0])
    else {
        panic!("`pick<0>()` takes its default");
    };
    let mut positions = Vec::new();
    default.walk(&mut |value| {
        assert!(
            !matches!(
                value.kind,
                ExprKind::Binary { .. } | ExprKind::GenericValue { .. }
            ),
            "{value:?}"
        );
        if let ExprKind::Literal(Value::Int(literal)) = value.kind {
            positions.push(literal);
        }
    });
    assert_eq!(positions, [3, 4, 1]);
}
