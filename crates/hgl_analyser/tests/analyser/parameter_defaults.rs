//! Required evaluation and the expected type of parameter defaults (UNIT-8).

use crate::common;
use hgl_analyser::ConstInputs;
use hgl_analyser::InstanceDefaults;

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

/// UNIT-8, TYPE-9, TYPE-14: normalize the generic input before a written
/// null can omit it. A later positional argument keeps its own slot.
#[test]
fn a_generic_composite_decides_whether_null_omits_an_input() {
    let checked = module(concat!(
        "fn seen<T>(p: T, a: tuple<atomic<T>, i64>?, marker: i64 = 0) -> bool {\n",
        "    when valid(p) { return valid(a) }\n",
        "}\n",
        "fn scalar(p: i64) -> bool => seen<i64>(p, null, 1)\n",
        "fn atomic_input(p: list<i64>) -> bool => seen<list<i64>>(p, null, 1)\n",
        "fn inferred(p: list<i64>) -> bool => seen(p, null, 1)\n",
        "fn windows(p: i64, ws: list<rolling_window<i64, 2>>?) -> bool {\n",
        "    when valid(p) { return valid(ws) }\n",
        "}\n",
        "fn omitted_windows(p: i64) -> bool => windows(p, null)\n",
        "test bare_null_omits_windows { assert eval windows(p: [1], ws: null) == [false] }\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    let (_, scalar) = sole_call(&checked, "scalar");
    assert_eq!(scalar.len(), 3);
    assert!(matches!(
        scalar[1].value.kind,
        ExprKind::Literal(Value::Null)
    ));
    assert_eq!(scalar[1].value.ty.to_string(), "tuple<i64, i64>?");
    for caller in ["atomic_input", "inferred"] {
        let (_, arguments) = sole_call(&checked, caller);
        assert_eq!(arguments.len(), 2, "{caller}");
        assert_eq!(arguments[1].parameter, Some(2), "{caller}");
        assert!(matches!(
            arguments[1].value.kind,
            ExprKind::Literal(Value::Int(1))
        ));
    }
    let (_, windows) = sole_call(&checked, "omitted_windows");
    assert_eq!(windows.len(), 1);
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

/// GEN-7p, condition 3, ERR-9: two calls in one default need the same default.
/// Its fault is one error, which names each of them, also where another default
/// stands between.
#[test]
fn two_calls_in_one_default_are_both_named() {
    let choose = "const fn choose<T>(fallback: T = 1) -> T => fallback\n";
    let through = "const fn through<T>(fallback: T = choose<T>()) -> T => fallback\n";
    for (called, ways) in [("choose", 2), ("through", 1)] {
        let checked = module(&format!(
            "{choose}{through}\
             const fn with_default<T>(v: tuple<T, T> = ({called}<T>(), {called}<T>())) -> tuple<T, T> => v\n\
             const fn wrong() -> tuple<str, str> => with_default<str>()\n\
             const fn okay() -> tuple<i64, i64> => with_default<i64>()\n",
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:5:40 type/type.mismatch EXPR-5"],
            "{}",
            checked.report
        );
        let named = |instance: &str| {
            let label = format!("this call makes the instance `{instance}<str>`");
            checked.report.matches(&label).count()
        };
        assert_eq!(named("choose"), ways, "{}", checked.report);
        assert_eq!(named(called), 2, "{}", checked.report);
        assert_eq!(named("with_default"), 1, "{}", checked.report);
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
        ["m.hgl:4:28 type/constant.failure GEN-8"],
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

const PACK_FORMAT: &str = concat!(
    "const First: i64 = 0\n",
    "const fn show<...Ps>{const p: str = if First in arg_keys(Ps) { \"{:x}\" } else { \"{:.1f}\" }}(items: ...Ps) -> str => format(p, 1.5)\n",
    "const fn good() -> str => show()\n",
    "const fn explicit() -> str => show{p: \"{:.1f}\"}(true)\n",
);

/// UNIT-8, CTRL-16, FMT-3/4: only the omitted pattern with key 0
/// requests hexadecimal formatting of a float.
#[test]
fn a_pack_selected_format_rejects_hex_at_the_omitting_call() {
    let checked = module(&format!(
        "{PACK_FORMAT}const fn bad() -> str => show(true)\n"
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:26 type/format.specifier FMT-4"],
        "{}",
        checked.report
    );
    assert_pattern_input(&checked, "bad", "fixed-store:str:4:{:x}");
}

/// FN-1, FMT-3: check the sole pattern input and return its call for instance lookup.
fn assert_pattern_input(
    checked: &common::Checked,
    caller: &str,
    expected: &str,
) -> (Callee, Vec<hgl_analyser::hir::Argument>) {
    let (callee, arguments) = sole_call(checked, caller);
    let inputs = checked
        .program
        .call_const_inputs(&callee, &arguments)
        .expect(caller);
    assert_eq!(inputs.len(), 1, "{caller}");
    assert_eq!(
        (inputs[0].slot, inputs[0].key.as_str()),
        (0, expected),
        "{caller}"
    );
    (callee, arguments)
}

/// FN-1, FMT-3 and CTRL-16: both the selected default and an explicit
/// override supply the exact pattern to the requested instance.
#[test]
fn a_pack_selected_format_keeps_the_valid_requests() {
    // GEN-17: two named packs of the same width can select different arms.
    let named = concat!(
        "const Key: str = \"alpha\"\n",
        "const fn named<...Ps>{const p: str = if Key in arg_keys(Ps) { \"{:.2f}\" } else { \"{}\" }}(items: ...{Ps}) -> str => format(p, 1.5)\n",
        "const fn present() -> str => named(alpha: true)\n",
        "const fn absent() -> str => named(beta: true)\n",
    );
    let checked = module(&format!("{PACK_FORMAT}{named}"));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    let made = hgl_analyser::monomorphise(
        &checked.program,
        hgl_analyser::CallableLimits::default(),
        &mut diagnostics,
    );
    assert!(!diagnostics.has_errors(), "{:?}", diagnostics.as_slice());
    for (caller, expected) in [
        ("good", "fixed-store:str:6:{:.1f}"),
        ("explicit", "fixed-store:str:6:{:.1f}"),
        ("present", "fixed-store:str:6:{:.2f}"),
        ("absent", "fixed-store:str:2:{}"),
    ] {
        let (callee, arguments) = assert_pattern_input(&checked, caller, expected);
        let index = made
            .find_call(&checked.program, &callee, &arguments)
            .expect(caller);
        let constants = &made.instances()[index].key.constants;
        assert_eq!(constants.len(), 1);
        assert_eq!(
            (constants[0].slot, constants[0].key.as_str()),
            (0, expected),
            "{caller}"
        );
    }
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
            ExprKind::Block {
                statements, value, ..
            } => {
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
                let ExprKind::Block {
                    statements, value, ..
                } = &expr.kind
                else {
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
        "    var passes = 0\n",
        "    for key in arg_keys(Ps) { passes += 1 }\n",
        "    passes\n",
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
            hgl_analyser::DefaultInputs {
                generics: callee.generics(),
                type_packs: callee.type_packs(),
                ..Default::default()
            },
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

/// UNIT-8, TYPE-10 and GEN-5d: a default fits its parameter as an
/// argument does, so a list of a fixed size is one for a `list<T>` and a
/// `list<T>?`: of a value function, a graph, a configuration parameter
/// and an operator, whose candidate inherits it.
#[test]
fn a_fixed_list_is_the_default_of_an_unsized_parameter() {
    let checked = module(
        "const L: list<i64, 2> = [1, 2]
const fn plain(xs: list<i64> = L) -> i64 => xs[0]
const fn maybe(xs: list<i64>? = L) -> i64 => 1
const fn generic<T>(other: T, xs: list<i64> = L) -> T => other
const fn braced{xs: list<i64> = L}(a: i64) -> i64 => a + xs[0]
fn graph(a: i64, xs: list<i64>? = L) -> i64 => a
operator inherited(a: i64, xs: list<i64> = L) -> i64
impl const fn inherited(a: i64, xs: list<i64>) -> i64 => a + xs[0]
const fn uses() -> i64 => plain() + maybe() + generic(1) + braced(1) + inherited(1)
fn wires(a: i64) -> i64 => graph(a)",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// EXPR-5 and TYPE-10: a default of another element type or another size,
/// and a field's default, which is no parameter's, are still refused.
#[test]
fn a_fixed_list_default_is_held_to_the_rest_of_its_type() {
    let checked = module(
        "const L: list<i64, 2> = [1, 2]
const fn element(xs: list<str> = L) -> i64 => 1
const fn sized(xs: list<i64, 3> = L) -> i64 => 1
struct S { xs: list<i64> = L }",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:34 type/type.mismatch EXPR-5",
            "m.hgl:4:35 type/type.mismatch EXPR-5",
            "m.hgl:5:28 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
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

/// GEN-2d, GEN-8c: a generic value parameter's default is of what the
/// parameters before it take. One that divides by zero or overflows for
/// what a call gives is no constant, in a function, a graph, a struct
/// constructed and a struct named bare.
#[test]
fn a_generic_default_that_fails_for_the_call_is_rejected() {
    let checked = module(concat!(
        "const fn share<const parts: i64, const each_part: i64 = 100 // parts>() -> i64 => each_part\n",
        "const fn twice<const a: i64, const b: i64 = a * 2>() -> i64 => b\n",
        "struct Box<const a: i64 = 0, const b: i64 = 10 // a> { v: i64 = b }\n",
        "fn wired<const a: i64, const b: i64 = 10 % a>(x: i64) -> i64 => x + b\n",
        "const fn written() -> i64 => share<0>()\n",
        "const fn named() -> i64 => share(parts: 0)\n",
        "const fn over() -> i64 => twice<9223372036854775807>()\n",
        "const fn made() -> i64 => Box().v\n",
        "const fn bare(box: Box) -> i64 => 1\n",
        "fn composed(x: i64) -> i64 => wired<0>(x)\n",
        "const fn whole() -> i64 => share<5>()\n",
        "const fn given() -> i64 => share<0, 3>()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:30 type/generic.argument_constant GEN-8",
            "m.hgl:7:28 type/generic.argument_constant GEN-8",
            "m.hgl:8:27 type/generic.argument_constant GEN-8",
            "m.hgl:9:27 type/generic.argument_constant GEN-8",
            "m.hgl:10:20 type/generic.argument_constant GEN-8",
            "m.hgl:11:31 type/generic.argument_constant GEN-8",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-8, ERR-9: a generic value parameter's default that fails whatever
/// a call gives is reported where it is declared, and not again at a call.
#[test]
fn a_generic_default_that_always_fails_is_rejected_where_it_is_declared() {
    let checked = module(concat!(
        "const fn alone<const b: i64 = 10 // 0>() -> i64 => b\n",
        "const fn used() -> i64 => alone()\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:2:31 type/constant.failure UNIT-8"],
        "{}",
        checked.report
    );
}

/// EXPR-6: an operand that `||` skips for what the call gives does not
/// fail its default. Where the enclosing function's parameter decides
/// whether it is skipped, each instance judges it (GEN-7l).
#[test]
fn a_generic_default_may_skip_an_operand_that_fails() {
    let checked = module(concat!(
        "const fn guarded<const a: i64, const safe: bool = a == 0 || (10 // a) == 5>() -> i64 => a\n",
        "const fn used() -> i64 => guarded<0>()\n",
        "const fn inner<const s: bool, const a: i64, const b: bool = s || (10 // a) == 5>() -> bool => b\n",
        "const fn outer<const s: bool>() -> bool => inner<s, 0>()\n",
        "const fn skips() -> bool => outer<true>()\n",
        "const fn fails() -> bool => outer<false>()\n",
        "operator op<const s: bool, const a: i64>(x: i64) -> i64\n",
        "impl const fn op<const s: bool, const a: i64, const b: bool = !s && (10 // a) == 5>(x: i64) -> i64 => x\n",
        "const fn on<const s: bool>() -> i64 => op(1, s: s, a: 0)\n",
        "const fn skips_too() -> i64 => on<true>()\n",
        "const fn fails_too() -> i64 => on<false>()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:29 type/generic.argument_constant GEN-8",
            "m.hgl:12:32 type/generic.argument_constant GEN-8",
        ],
        "{}",
        checked.report
    );
}

/// TYPE-7, GEN-2d: a default that constructs an enum from what the call
/// gives fails where that names no member.
#[test]
fn a_generic_default_that_names_no_member_is_rejected() {
    let checked = module(concat!(
        "enum Side { buy = 1 }\n",
        "const fn pick<const n: i64, const s: Side = Side(n)>() -> Side => s\n",
        "const fn named<const n: str, const s: Side = Side(n)>() -> Side => s\n",
        "const fn u1() -> Side => pick<7>()\n",
        "const fn u2() -> Side => named<\"sell\">()\n",
        "const fn good() -> tuple<Side, Side> => (pick<1>(), named<\"buy\">())\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:26 type/generic.argument_constant GEN-8",
            "m.hgl:6:26 type/generic.argument_constant GEN-8",
        ],
        "{}",
        checked.report
    );
}

/// TYPE-7, ERR-12, GEN-2d: the enum default reads its ordinal
/// when the call supplies it. A substituted null fails the default.
#[test]
fn an_enum_default_reads_a_substituted_nullable_ordinal() {
    let checked = module(concat!(
        "enum Side { buy = 1 }\n",
        "const fn pick<const n: i64?, const s: Side = Side(n)>() -> Side => s\n",
        "const fn p1() -> Side => pick<1>()\n",
        "const fn u1() -> Side => pick<null>()\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:26 type/generic.argument_constant GEN-8"],
        "{}",
        checked.report
    );
}

/// EXPR-5, UNIT-8: the arithmetic of a default whose type the call decides
/// is that type's: `9223372036854775807 + 1` is an `f64` and no `i64`. So
/// the call that takes it judges it.
#[test]
fn a_default_of_a_dependent_type_is_judged_in_that_type() {
    let checked = module(concat!(
        "const fn f<T, const b: T = 9223372036854775807 + 1>() -> T => b\n",
        "operator own<T>(x: T) -> T\n",
        "impl const fn own<T, const b: T = 9223372036854775807 + 1>(x: T) -> T => b\n",
        "operator theirs<T, const b: T = 9223372036854775807 + 1>(x: T) -> T\n",
        "impl const fn theirs<T, const b: T>(x: T) -> T => b\n",
        "const fn good() -> f64 => f<f64>() + own(1.0) + theirs(1.0)\n",
        "const fn u1() -> i64 => f<i64>()\n",
        "const fn u2() -> i64 => own(1)\n",
        "const fn u3() -> i64 => theirs(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:25 type/generic.argument_constant GEN-8",
            "m.hgl:9:25 type/generic.argument_constant GEN-8",
            "m.hgl:10:25 type/generic.argument_constant GEN-8",
        ],
        "{}",
        checked.report
    );
}

/// GEN-2d, GEN-8c: a default that fails for the call rejects the call of
/// an operator where the candidate that takes it is selected, or its
/// `requires` reads it, and no candidate is passed over for it: one the
/// candidate writes, or one it takes from the operator (GEN-6g), and once
/// for a call (ERR-9).
#[test]
fn a_candidates_default_that_fails_for_the_call_is_rejected() {
    let checked = module(concat!(
        "operator own<const a: i64>(x: i64) -> i64\n",
        "impl const fn own<const a: i64, const b: i64 = 10 // a>(x: i64) -> i64 => x + b\n",
        "operator theirs<const a: i64, const b: i64 = 10 // a>(x: i64) -> i64\n",
        "impl const fn theirs<const a: i64, const b: i64>(x: i64) -> i64 => x + b\n",
        "operator both<T, const a: i64>(x: T) -> i64\n",
        "impl const fn both<T, const a: i64, const b: i64 = 10 // a>(x: T) -> i64 => b\n",
        "impl const fn both<const a: i64, const b: i64 = 20 // a>(x: i64) -> i64 => b\n",
        "operator wide<T, const a: i64>(x: T) -> i64\n",
        "impl const fn wide<T, const a: i64, const b: i64 = 10 // a>(x: T) -> i64 requires b != 1 => b\n",
        "impl const fn wide<const a: i64>(x: i64) -> i64 => x + a\n",
        "operator reads<const a: i64>(x: i64) -> i64\n",
        "impl const fn reads<const a: i64, const b: i64 = 10 // a>(x: i64) -> i64 requires b != 1 => x\n",
        "const fn u1() -> i64 => own(1, a: 0)\n",
        "const fn u2() -> i64 => theirs(1, a: 0)\n",
        "const fn u3() -> i64 => both(1, a: 0)\n",
        "const fn u4() -> i64 => wide(1, a: 0)\n",
        "const fn u5() -> i64 => reads(1, a: 0)\n",
        "fn u6(x: i64) -> i64 => own(x, a: 0)\n",
        "const fn whole() -> i64 => own(1, a: 5) + theirs(1, a: 5) + wide(1, a: 5)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:25 type/generic.argument_constant GEN-8",
            "m.hgl:15:25 type/generic.argument_constant GEN-8",
            "m.hgl:16:25 type/generic.argument_constant GEN-8",
            "m.hgl:17:25 type/generic.argument_constant GEN-8",
            "m.hgl:18:25 type/generic.argument_constant GEN-8",
            "m.hgl:19:25 type/generic.argument_constant GEN-8",
        ],
        "{}",
        checked.report
    );
}

/// GEN-2d, ERR-9: a default that fails is required only of the candidate
/// selected. One that loses does not reject the call, and a tie is one as
/// where no default fails (GEN-5).
#[test]
fn a_failing_default_of_a_losing_candidate_does_not_reject() {
    let wide = concat!(
        "operator wide<T, const a: i64>(x: T) -> i64\n",
        "impl const fn wide<T, const a: i64, const b: i64 = 10 // a>(x: T) -> i64 => b\n",
        "impl const fn wide<const a: i64>(x: i64) -> i64 => x + a\n",
        "operator tie<T, U, const a: i64>(x: T, y: U) -> i64\n",
        "impl const fn tie<T, const a: i64, const b: i64 = 10 // a>(x: T, y: i64) -> i64 => b\n",
        "impl const fn tie<U, const a: i64, const b: i64 = 20 // a>(x: i64, y: U) -> i64 => b\n",
    );
    for (uses, expected) in [
        ("const fn u() -> i64 => wide(1, a: 0)\n", None),
        ("fn u(x: i64) -> i64 => wide(x, a: 0)\n", None),
        (
            "const fn u() -> i64 => wide(\"s\", a: 0)\n",
            Some("m.hgl:8:24 type/generic.argument_constant GEN-8"),
        ),
        (
            "const fn u() -> i64 => tie(1, 2, a: 0)\n",
            Some("m.hgl:8:24 operator/operator.ambiguous GEN-5"),
        ),
        (
            "const fn u() -> i64 => tie(1, 2, a: 1)\n",
            Some("m.hgl:8:24 operator/operator.ambiguous GEN-5"),
        ),
    ] {
        let checked = module(&format!("{wide}{uses}"));
        // GEN-6h: both declarations match tie(1, 2, a: 1) equally,
        // even in modules whose only call is to wide.
        let mut findings = vec![
            "m.hgl:6:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:7:15 warning/operator.candidates_tie GEN-6",
        ];
        findings.extend(expected);
        assert_eq!(checked.summary(), findings, "{uses}{}", checked.report);
    }
}

/// GEN-2d, EXPR-6: a candidate that loses rejects the call for a default
/// its admission reads, or one that such a default needs, and for no other:
/// a side that `||` skips reads nothing.
#[test]
fn a_losing_candidate_rejects_for_what_its_admission_reads() {
    let rejects = Some("m.hgl:5:24 type/generic.argument_constant GEN-8");
    let plain = "operator wide<T, const a: i64>(x: T) -> i64\n";
    let public = |requires: &str| {
        format!(
            "operator wide<T, const a: i64, const b: i64 = 10 // a>(x: T) -> i64 requires {requires}\n"
        )
    };
    let candidate = |more: &str, requires: &str| {
        format!(
            "impl const fn wide<T, const a: i64, const b: i64 = 10 // a{more}>(x: T) -> i64 requires {requires} => 1\n"
        )
    };
    let simple = "impl const fn wide<T, const a: i64>(x: T) -> i64 => 1\n".to_string();
    for (operator, candidate, expected) in [
        (
            plain.to_string(),
            candidate(", const c: i64 = b", "c != 1"),
            rejects,
        ),
        // GEN-2d: the same read through a forward reference.
        (
            plain.to_string(),
            "impl const fn wide<T, const a: i64, const c: i64 = b, const b: i64 = 10 // a>(x: T) -> i64 requires c != 1 => 1\n".to_string(),
            rejects,
        ),
        (
            plain.to_string(),
            candidate(", const c: bool = a == 0 || b == 1", "c"),
            None,
        ),
        (
            plain.to_string(),
            candidate("", "b != 1 || a == 0"),
            rejects,
        ),
        (plain.to_string(), candidate("", "a == 0 || b != 1"), None),
        // EXPR-6: a false right operand cannot undo a left read.
        (plain.to_string(), candidate("", "b != 1 && a != 0"), rejects),
        (plain.to_string(), candidate("", "a != 0 && b != 1"), None),
        (
            plain.to_string(),
            candidate("", "!(a != 0 && b == 1)"),
            None,
        ),
        (plain.to_string(), candidate("", "a == 0"), None),
        (public("b != 1 || a == 0"), simple.clone(), rejects),
        (public("a == 0 || b != 1"), simple, None),
        // GEN-6g: the public-only default is read before the
        // candidate's own guard refuses it.
        (
            public("b != 1 || a == 0"),
            "impl const fn wide<T, const a: i64>(x: T) -> i64 requires a != 0 => 1\n".to_string(),
            rejects,
        ),
        // GEN-5 A6: a public refusal still needs its left operand.
        (
            public("b != 1 && a != 0"),
            "impl const fn wide<T, const a: i64, const b: i64>(x: T) -> i64 => b\n".to_string(),
            rejects,
        ),
        // EXPR-6: the public guard skips both the right operand
        // and the candidate guard, even though both mention b.
        (
            public("a != 0 && b != 1"),
            candidate("", "b != 1"),
            Some("m.hgl:5:24 operator/operator.no_candidate GEN-5"),
        ),
    ] {
        let checked = module(&format!(
            "{operator}{candidate}{}{}",
            "impl const fn wide<const a: i64, const b: i64 = 3>(x: i64) -> i64 => x + a\n",
            "const fn u() -> i64 => wide(1, a: 0)\n",
        ));
        assert_eq!(
            checked.summary(),
            Vec::from_iter(expected),
            "{operator}{candidate}{}",
            checked.report
        );
    }
}

/// GEN-2d, GEN-5, EXPR-6: the public type guard refuses the call.
/// Only a default read before that refusal can fail. Keep the candidate
/// generic so its declaration admits the operator's str input (GEN-6).
#[test]
fn a_public_type_refusal_preserves_only_earlier_reads() {
    for (guard, expected) in [
        (
            "b != 1 && T in {str}",
            "type/generic.argument_constant GEN-8",
        ),
        (
            "T in {str} && b != 1",
            "operator/operator.no_candidate GEN-5",
        ),
    ] {
        let checked = module(&format!(
            "operator wide<T, const a: i64, const b: i64 = 10 // a>(x: T) -> i64 requires {guard}\n\
             impl const fn wide<T, const a: i64>(x: T) -> i64 => 1\n\
             const fn u() -> i64 => wide(1, a: 0)\n",
        ));
        assert_eq!(
            checked.summary(),
            [format!("m.hgl:4:24 {expected}")],
            "{guard}: {}",
            checked.report
        );
    }
}

/// EXPR-6, GEN-7l, GEN-2d: where the enclosing function's parameter decides
/// whether admission reads a failing default, each instance judges it: in
/// the `requires`, and in a default the `requires` reads.
#[test]
fn a_losing_candidates_default_waits_for_what_skips_it() {
    for (more, requires) in [
        ("", "s || (b != 1 || a == 0)"),
        ("", "s || b != 1"),
        ("", "!(!s && b == 1)"),
        (", const c: bool = s || b == 1", "c || a == 0"),
        (", const c: i64 = b", "s || c != 1"),
        (", const c: bool = !(!s && b == 1)", "c || a == 0"),
        ("", "s == (s || b == 1) || a == 0"),
        (
            ", const d: bool = (20 // a) == 1, const c: bool = (true || d) && (s || b == 1)",
            "c || a == 0",
        ),
    ] {
        for (skips, expected) in [
            ("true", None),
            (
                "false",
                Some("m.hgl:6:27 type/generic.argument_constant GEN-8"),
            ),
        ] {
            let checked = module(&format!(
                "operator wide<T, const s: bool, const a: i64>(x: T) -> i64\n\
                 impl const fn wide<T, const s: bool, const a: i64, const b: i64 = 10 // a{more}>(x: T) -> i64 requires {requires} => b\n\
                 impl const fn wide<const s: bool, const a: i64>(x: i64) -> i64 => x\n\
                 const fn outer<const S: bool>() -> i64 => wide(1, s: S, a: 0)\n\
                 const fn used() -> i64 => outer<{skips}>()\n",
            ));
            assert_eq!(
                checked.summary(),
                Vec::from_iter(expected),
                "{more} {requires} {skips}: {}",
                checked.report
            );
        }
    }
}

/// EXPR-6, GEN-10: a side that `||` skips in the body of a quantifier
/// waits for the instance too.
#[test]
fn a_losing_candidates_default_waits_for_what_skips_it_in_a_quantifier() {
    for quantifier in ["each", "any"] {
        for (skips, expected) in [
            ("true", None),
            (
                "false",
                Some("m.hgl:6:27 type/generic.argument_constant GEN-8"),
            ),
        ] {
            let checked = module(&format!(
                "operator wide<T, const s: bool, const a: i64, ...Us>(x: T, r: ...Us) -> i64\n\
                 impl const fn wide<T, const s: bool, const a: i64, ...Us, const b: i64 = 10 // a>(x: T, r: ...Us) -> i64 requires {quantifier} U in types(Us) {{ s || b == 1 }} || a == 0 => b\n\
                 impl const fn wide<const s: bool, const a: i64, ...Us>(x: i64, r: ...Us) -> i64 => x\n\
                 const fn outer<const S: bool>() -> i64 => wide(1, 2, s: S, a: 0)\n\
                 const fn used() -> i64 => outer<{skips}>()\n",
            ));
            assert_eq!(
                checked.summary(),
                Vec::from_iter(expected),
                "{quantifier} {skips}: {}",
                checked.report
            );
        }
    }
}

/// GEN-10a, GEN-10f: a quantifier over no element reads nothing its body
/// names, so a default only that body names does not reject the call. One
/// over the caller's own pack waits for the instance.
#[test]
fn a_quantifier_over_no_element_reads_no_default() {
    let fails = |at: &str| Some(format!("m.hgl:{at} type/generic.argument_constant GEN-8"));
    for quantifier in ["each", "any"] {
        for (view, call, expected) in [
            ("types(Us)", "wide(1, a: 0)", None),
            ("types(Us)", "wide(1, 2, a: 0)", fails("10:27")),
            ("arg_keys(Us)", "wide(1, a: 0)", None),
            ("arg_keys(Us)", "wide(1, 2, a: 0)", fails("10:27")),
            ("types(Us)", "outer()", None),
            ("types(Us)", "outer(2)", fails("10:27")),
            ("field_types(T)", "wide(1, a: 0)", None),
            ("field_types(T)", "wide(Empty(), a: 0)", None),
            ("field_types(T)", "wide(Row(id: 1), a: 0)", fails("10:27")),
            ("field_types(Empty)", "wide(1, a: 0)", None),
            ("field_types(Row)", "wide(1, a: 0)", fails("10:27")),
        ] {
            let checked = module(&format!(
                "struct Empty {{ }}\n\
                 struct Row {{ id: i64 }}\n\
                 operator wide<T, const a: i64, ...Us>(x: T, r: ...Us) -> i64\n\
                 impl const fn wide<T, const a: i64, ...Us, const b: i64 = 10 // a>(x: T, r: ...Us) -> i64 requires ({quantifier} U in {view} {{ b == 1 }}) || a == 0 => b\n\
                 impl const fn wide<const a: i64, ...Us>(x: i64, r: ...Us) -> i64 => x\n\
                 impl const fn wide<const a: i64, ...Us>(x: Empty, r: ...Us) -> i64 => 1\n\
                 impl const fn wide<const a: i64, ...Us>(x: Row, r: ...Us) -> i64 => 1\n\
                 const fn outer<...Vs>(v: ...Vs) -> i64 => wide(1, ...v, a: 0)\n\
                 const fn used() -> i64 => {call}\n",
            ));
            assert_eq!(
                checked.summary(),
                Vec::from_iter(expected),
                "{quantifier} {view} {call}: {}",
                checked.report
            );
        }
    }
}

/// GEN-10a: the same guard on a variadic input or a tuple of its types.
fn quantified_overloads(condition: &str, rest: &str) -> String {
    format!(
        "operator wide<T, const a: i64, ...Us>(x: T, r: {rest}) -> i64\n\
         impl const fn wide<T, const a: i64, ...Us, const b: i64 = 10 // a>(x: T, r: {rest}) -> i64 requires ({condition}) || a == 0 => b\n\
         impl const fn wide<const a: i64, ...Us>(x: i64, r: {rest}) -> i64 => x\n"
    )
}

/// GEN-2d, GEN-10a: check whether the losing overload's quantified
/// condition requires its failing default for the supplied pack.
fn check_quantified_default(
    prelude: &str,
    condition: &str,
    arguments: &str,
    expected: Option<&str>,
) {
    let overloads = quantified_overloads(condition, "...Us");
    let checked = module(&format!(
        "{prelude}{overloads}const fn used() -> i64 => wide(1, {arguments}, a: 0)\n",
    ));
    assert_eq!(
        checked.summary(),
        Vec::from_iter(expected),
        "{condition} {arguments}: {}",
        checked.report
    );
}

/// GEN-2d.7, GEN-10a, EXPR-6: the fixed prefix skips the default.
/// Only an instance that supplies key 2 needs it, whether the solver
/// stops at an unknown verdict or settles every length.
#[test]
fn a_default_read_by_a_tuple_suffix_waits_for_its_length() {
    for body in ["k != 2 || b == 1", "k != 2 || b == 1 || a == 0"] {
        let guard = format!("each k in arg_keys(Us) {{ {body} }}");
        let overloads = quantified_overloads(&guard, "tuple<...Us>");
        for (tuple, expected) in [
            ("(2, 3)", None),
            (
                "(2, 3, 4)",
                Some("m.hgl:6:27 type/generic.argument_constant GEN-8"),
            ),
        ] {
            let checked = module(&format!(
                "{overloads}const fn outer<...Vs>(v: tuple<i64, i64, ...Vs>) -> i64 => wide(1, v, a: 0)\n\
                 const fn used() -> i64 => outer({tuple})\n"
            ));
            assert_eq!(
                checked.summary(),
                Vec::from_iter(expected),
                "{body} {tuple}: {}",
                checked.report
            );
        }
    }
}

/// GEN-10a, GEN-2d, EXPR-6: test each bound type before deciding
/// whether the right operand reads a default. A decisive earlier
/// element can skip a later one.
#[test]
fn a_quantified_guard_reads_defaults_with_the_bound_type() {
    let fails = Some("m.hgl:5:27 type/generic.argument_constant GEN-8");
    for (quantifier, arguments, expected) in [
        ("each", "2", fails),
        ("each", "true", None),
        ("each", "true, 2", None),
        ("any", "2", fails),
        ("any", "true", None),
        ("any", "true, 2", fails),
    ] {
        let condition = format!("{quantifier} U in types(Us) {{ U in {{i64}} && b == 1 }}");
        check_quantified_default("", &condition, arguments, expected);
    }
}

/// GEN-2d, GEN-10a, EXPR-6: value expressions use the pass's key.
/// GEN-3: merged category alternatives still read the shared type.
#[test]
fn quantified_defaults_follow_value_and_category_operands() {
    let fails = Some("m.hgl:6:27 type/generic.argument_constant GEN-8");
    for (condition, expected) in [
        (
            "each k in arg_keys(Us) { true == (k != 0 || b == 1) }",
            fails,
        ),
        (
            "each k in arg_keys(Us) { true == (k == 0 || b == 1) }",
            None,
        ),
        (
            "each U in types(Us) { Box<b> in struct || Box<b> in abstract struct }",
            fails,
        ),
    ] {
        check_quantified_default(
            "struct Box<const n: i64> { value: i64 }\n",
            condition,
            "2",
            expected,
        );
    }
}

/// GEN-10a, GEN-2d: the operator's own requirement reads the
/// candidate's default only where the public pack has an element.
#[test]
fn an_operators_quantifier_reads_defaults_for_supplied_elements() {
    let fails = Some("m.hgl:5:27 type/generic.argument_constant GEN-8");
    for quantifier in ["each", "any"] {
        for (arguments, expected) in [("", None), ("2, ", fails)] {
            let checked = module(&format!(
                "operator wide<T, const a: i64, ...Us, const b: i64>(x: T, r: ...Us) -> i64 requires ({quantifier} U in types(Us) {{ b == 1 }}) || a == 0\n\
                 impl const fn wide<T, const a: i64, ...Us, const b: i64 = 10 // a>(x: T, r: ...Us) -> i64 => b\n\
                 impl const fn wide<const a: i64, ...Us, const b: i64 = 2>(x: i64, r: ...Us) -> i64 => x\n\
                 const fn used() -> i64 => wide(1, {arguments}a: 0)\n",
            ));
            assert_eq!(
                checked.summary(),
                Vec::from_iter(expected),
                "{quantifier} {arguments}: {}",
                checked.report
            );
        }
    }
}

/// GEN-2d: an equality of the `requires` binds from what the call gives
/// before any default is taken, so it does not hand one default on in place
/// of another that fails, in whichever order they are declared.
#[test]
fn an_equality_does_not_replace_a_failing_default_with_another_default() {
    let first = "const a: i64 = 0, const b: i64 = 10 // z";
    let last = "const b: i64 = 10 // z, const a: i64 = 0";
    let rejects = ["generic.argument_constant"].as_slice();
    for (defaults, used, expected) in [
        (first, "instantiate op<0>", rejects),
        (last, "instantiate op<0>", rejects),
        (first, "const fn u() -> i64 => op(1, z: 0)", rejects),
        (last, "const fn u() -> i64 => op(1, z: 0)", rejects),
        (first, "const fn u() -> i64 => op(1, z: 0, a: 0)", &[]),
        (last, "const fn u() -> i64 => op(1, z: 0, a: 0)", &[]),
    ] {
        let checked = module(&format!(
            "operator op<const z: i64>(x: i64) -> i64\n\
             impl const fn op<const z: i64, {defaults}>(x: i64) -> i64 requires b == a => b\n\
             {used}\n",
        ));
        let summary = checked.summary();
        assert_eq!(
            summary.len(),
            expected.len(),
            "{defaults} {used}: {}",
            checked.report
        );
        assert!(
            (summary.iter().zip(expected)).all(|(told, code)| told.contains(code)),
            "{defaults} {used}: {}",
            checked.report
        );
    }
}

/// FN-17, GEN-16, GEN-2d: a candidate whose default fails is no instance,
/// so an operator given as a function rejects there, and a requirement of
/// the operator is not met by it.
#[test]
fn a_candidate_whose_default_fails_is_no_callback_or_witness() {
    let checked = module(concat!(
        "operator op(x: i64) -> i64\n",
        "impl const fn op<const a: i64 = 0, const b: i64 = 10 // a>(x: i64) -> i64 => b\n",
        "operator fine(x: i64) -> i64\n",
        "impl const fn fine<const a: i64 = 5, const b: i64 = 10 // a>(x: i64) -> i64 => b\n",
        "const fn apply(f: const fn(i64) -> i64) -> i64 => f(1)\n",
        "const fn asks_op<T>(x: T) -> i64 requires op(T) -> i64 => 1\n",
        "const fn asks_fine<T>(x: T) -> i64 requires fine(T) -> i64 => 1\n",
        "const fn u1() -> i64 => apply(op)\n",
        "const fn u2() -> i64 => asks_op(1)\n",
        "const fn good() -> i64 => apply(fine) + asks_fine(1)\n",
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:9:31 type/generic.argument_constant GEN-8",
            "m.hgl:10:25 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
}

/// GEN-2d: what an equality of the candidate's `requires` gives a parameter
/// comes before a default, so one that fails is not taken.
#[test]
fn an_equality_comes_before_a_default_that_fails() {
    let checked = module(concat!(
        "operator op<const a: i64>(x: i64) -> i64\n",
        "impl const fn op<const a: i64, const b: i64 = 10 // a>(x: i64) -> i64 requires b == a => x + b\n",
        "const fn used() -> i64 => op(1, a: 0)\n",
    ));
    assert_eq!(
        checked.summary(),
        Vec::<String>::new(),
        "{}",
        checked.report
    );
}

/// GEN-2d, GEN-5: a type the call is fitted against reads the default it
/// names, so one that fails there rejects the call, whichever candidate
/// would be selected: of an argument, of the output requested, and of the
/// output the operator's own default requests (GEN-8d).
#[test]
fn a_failing_default_a_fitted_type_names_rejects() {
    let checked = module(concat!(
        "operator made<T, R, const a: i64>(x: T) -> R\n",
        "impl const fn made<T, const a: i64, const b: i64 = 10 // a>(x: T) -> list<i64, b * 2> => [for i in 0..<(b * 2): i]\n",
        "impl const fn made<const a: i64>(x: i64) -> list<i64, 4> => [for i in 0..<4: x]\n",
        "operator takes<T, const a: i64>(x: T) -> i64\n",
        "impl const fn takes<T, const a: i64, const b: i64 = 10 // a>(x: list<T, b * 2>) -> i64 => b\n",
        "impl const fn takes<const a: i64>(x: list<i64, 4>) -> i64 => a\n",
        "operator asks<T, const a: i64, const b: i64 = 10 // a>(x: T) -> list<T, b>\n",
        "impl const fn asks<T, const a: i64, const b: i64>(x: T) -> list<T, b> => [for i in 0..<b: x]\n",
        "const fn u1() -> list<i64, 4> => made(1, a: 0)\n",
        "const fn u2(x: list<i64, 4>) -> i64 => takes(x, a: 0)\n",
        "const fn u3() -> list<i64> => asks(1, a: 0)\n",
        "const fn good(x: list<i64, 4>) -> i64 => takes(x, a: 5) + takes(x, a: 1)\n",
        "const fn sized() -> list<i64, 4> => made(\"s\", a: 5)\n",
        "const fn given() -> list<i64, 3> => asks(1, a: 0)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:34 type/generic.argument_constant GEN-8",
            "m.hgl:11:40 type/generic.argument_constant GEN-8",
            "m.hgl:12:31 type/generic.argument_constant GEN-8",
        ],
        "{}",
        checked.report
    );
}

/// GEN-2d: the rejection names the candidate whose default fails, which
/// may not be the one that would be selected.
#[test]
fn a_failing_default_names_its_candidate() {
    let checked = module(concat!(
        "operator wide<T, const a: i64>(x: T) -> i64\n",
        "impl const fn wide<const a: i64>(x: i64) -> i64 => x + a\n",
        "impl const fn wide<T, const a: i64, const b: i64 = 10 // a>(x: T) -> i64 requires b != 1 => b\n",
        "const fn used() -> i64 => wide(1, a: 0)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:27 type/generic.argument_constant GEN-8"],
        "{}",
        checked.report
    );
    let named = checked
        .report
        .lines()
        .skip_while(|line| !line.contains("impl const fn wide<T,"))
        .nth(1);
    assert!(
        named.is_some_and(|line| line.contains("this candidate of `wide` takes the default")),
        "{}",
        checked.report
    );
}

/// GEN-7 (I8), GEN-2d: where the enclosing function hands a generic value
/// on, each instance judges the default of the candidate it selects, and
/// one a `requires` reads, as a call that writes the value does. That of a
/// candidate that loses there rejects nothing.
#[test]
fn a_candidates_default_is_judged_in_each_instance() {
    let checked = module(concat!(
        "operator wide<T, const a: i64>(x: T) -> i64\n",
        "impl const fn wide<T, const a: i64, const b: i64 = 10 // a>(x: T) -> i64 => b\n",
        "impl const fn wide<const a: i64>(x: i64) -> i64 => x + a\n",
        "operator piece<const a: i64, const b: i64 = 10 // a>(x: i64) -> i64\n",
        "impl const fn piece<const a: i64>(x: i64) -> i64 => x + a\n",
        "operator reads<T, const a: i64>(x: T) -> i64\n",
        "impl const fn reads<T, const a: i64, const b: i64 = 10 // a>(x: T) -> i64 requires b != 1 => b\n",
        "impl const fn reads<const a: i64>(x: i64) -> i64 => x + a\n",
        "const fn on<const c: i64>() -> i64 => wide(\"s\", a: c)\n",
        "fn wired<const c: i64>(x: str) -> i64 => wide(x, a: c)\n",
        "const fn less<const c: i64>() -> i64 => piece(1, a: c - 1)\n",
        "const fn read<const c: i64>() -> i64 => reads(1, a: c)\n",
        "const fn loses<const c: i64>() -> i64 => wide(1, a: c)\n",
        "const fn u1() -> i64 => on<0>()\n",
        "fn u2(x: str) -> i64 => wired<0>(x)\n",
        "const fn u3() -> i64 => less<1>()\n",
        "const fn u4() -> i64 => read<0>()\n",
        "const fn good() -> i64 => on<5>() + less<0>() + read<5>() + loses<0>()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:15:25 type/generic.argument_constant GEN-8",
            "m.hgl:16:25 type/generic.argument_constant GEN-8",
            "m.hgl:17:25 type/generic.argument_constant GEN-8",
            "m.hgl:18:25 type/generic.argument_constant GEN-8",
        ],
        "{}",
        checked.report
    );
}

/// GEN-2d, GEN-6g: a candidate that writes no default for a generic value
/// parameter takes the operator's, worked out from what the call gives.
#[test]
fn a_candidate_takes_the_operators_generic_default() {
    let checked = module(concat!(
        "operator os<const a: i64, const b: i64 = 10>(x: i64) -> i64\n",
        "impl const fn os<const a: i64, const b: i64>(x: i64) -> i64 => x + b\n",
        "operator oq<const a: i64, const b: i64 = 10 // a>(x: i64) -> i64\n",
        "impl const fn oq<const a: i64, const b: i64>(x: i64) -> i64 => x + b\n",
        "const fn plain() -> i64 => os(1, a: 5)\n",
        "const fn worked() -> i64 => oq(1, a: 5)\n",
        "const fn given() -> i64 => oq(1, a: 0, b: 2)\n",
        // One that names a parameter the candidate does not declare is of
        // what the call gives the operator for it.
        "operator left<T, const a: i64 = 2, const b: i64 = 10 // a>(x: T) -> i64\n",
        "impl const fn left<T, const b: i64>(x: T) -> i64 => b\n",
        "const fn omitted() -> i64 => left(1)\n",
        "const fn named() -> i64 => left(1, a: 5)\n",
        "const fn fails() -> i64 => left(1, a: 0)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:13:28 type/generic.argument_constant GEN-8"],
        "{}",
        checked.report
    );
}

/// GEN-5, GEN-2d: a candidate that the arguments or its `requires` drop
/// takes no default, and one that writes its own default, or is given the
/// parameter, does not take the operator's (GEN-6g).
#[test]
fn a_failing_default_no_admitted_candidate_takes_is_not_judged() {
    let checked = module(concat!(
        "operator typed<T, const a: i64>(x: T) -> i64\n",
        "impl const fn typed<const a: i64, const b: i64 = 10 // a>(x: str) -> i64 => b\n",
        "impl const fn typed<const a: i64>(x: i64) -> i64 => x + a\n",
        "operator guarded<const a: i64>(x: i64) -> i64\n",
        "impl const fn guarded<const a: i64, const b: i64 = 10 // a>(x: i64) -> i64 requires a != 0 => x + b\n",
        "impl const fn guarded<const a: i64>(x: i64) -> i64 requires a == 0 => x\n",
        "operator own<const a: i64, const b: i64 = 10 // a>(x: i64) -> i64\n",
        "impl const fn own<const a: i64, const b: i64 = 3>(x: i64) -> i64 => x + b\n",
        "const fn u1() -> i64 => typed(1, a: 0)\n",
        "const fn u2() -> i64 => guarded(1, a: 0)\n",
        "const fn u3() -> i64 => own(1, a: 0)\n",
        "const fn u4() -> i64 => own(1, a: 0, b: 2)\n",
    ));
    assert_eq!(
        checked.summary(),
        Vec::<String>::new(),
        "{}",
        checked.report
    );
}

/// Find the sole candidate call in `caller`'s body and return its callee.
fn sole_candidate_call(checked: &common::Checked, caller: &str) -> Callee {
    let mut called = None;
    walk_statements(&common::body(checked, caller).statements, &mut |value| {
        if let ExprKind::Call {
            callee: callee @ Callee::Candidate { .. },
            ..
        } = &value.kind
        {
            assert!(
                called.is_none(),
                "{caller} made more than one candidate call"
            );
            called = Some(callee.clone());
        }
    });
    called.unwrap_or_else(|| panic!("{caller} did not call an operator candidate"))
}

/// GEN-6g, UNIT-8, EXPR-5: an inherited operator aggregate-literal default is
/// reread against the selected candidate's concrete parameter type, even when
/// the operator has an unbound type parameter in the omitted slot or no
/// generic parameters at all. A nullable candidate that genuinely does not
/// admit the default still falls back to `null`, and an incompatible
/// non-nullable candidate stays unadmitted (#3058).
#[test]
fn inherited_operator_aggregate_defaults_specialize_against_candidate_parameter() {
    let checked = module(concat!(
        "operator pick_list<T, C>(value: T, by: C? = [1]) -> i64\n",
        "impl const fn pick_list(value: i64, by: list<f64>?) -> i64 => if by == null { -1 } else { 10 }\n",
        "impl const fn pick_list(value: str, by: str?) -> i64 => if by == null { -1 } else { 10 }\n",
        "operator empty_list<T, C>(value: T, by: C? = []) -> i64\n",
        "impl const fn empty_list(value: i64, by: list<i64>?) -> i64 => if by == null { -1 } else { 10 }\n",
        "impl const fn empty_list(value: str, by: str?) -> i64 => if by == null { -1 } else { 10 }\n",
        "operator pick_required<T, C>(value: T, by: C = [1]) -> i64\n",
        "impl const fn pick_required(value: i64, by: list<f64>) -> i64 => 10\n",
        "impl const fn pick_required(value: str, by: str) -> i64 => 10\n",
        // Only the parameter with the default is generic (GEN-6b.3).
        "operator pick_any<C>(value: i64, by: C? = [1]) -> i64\n",
        "impl const fn pick_any(value: i64, by: list<f64>?) -> i64 => if by == null { -1 } else { 10 }\n",
        "const fn generic_float_list() -> i64 => pick_list(7)\n",
        "const fn generic_empty_list() -> i64 => empty_list(7)\n",
        "const fn non_nullable_float_list() -> i64 => pick_required(7)\n",
        "const fn non_generic_float_list() -> i64 => pick_any(7)\n",
        "const fn nullable_rejects_list() -> i64 => pick_list(\"hi\")\n",
        "const fn nullable_rejects_empty() -> i64 => empty_list(\"hi\")\n",
        "const fn non_nullable_rejects_list() -> i64 => pick_required(\"hi\")\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:19:48 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );

    let parameter_of = |callee: &Callee| {
        let (module, declaration) = callee.declaration().unwrap();
        let hgl_analyser::Detail::Callable(signature) =
            &checked.program.modules[module].details[declaration]
        else {
            unreachable!()
        };
        signature.parameters[1].clone()
    };

    let list_of = |scalar| hgl_analyser::Type::List {
        element: Box::new(hgl_analyser::Type::Scalar(scalar)),
        size: None,
    };
    let f64_list = list_of(hgl_analyser::Scalar::F64);
    let i64_list = list_of(hgl_analyser::Scalar::I64);

    for (caller, expected_ty, expected_widened, expect_widen_entry) in [
        ("generic_float_list", &f64_list, true, true),
        ("generic_empty_list", &i64_list, true, false),
        ("non_nullable_float_list", &f64_list, false, true),
        ("non_generic_float_list", &f64_list, true, true),
    ] {
        let callee = sole_candidate_call(&checked, caller);
        let parameter = parameter_of(&callee);
        assert!(
            checked
                .program
                .inherited_default(&callee, 1, &parameter)
                .is_some(),
            "{caller}: expected inherited default to be admitted"
        );
        let Some(LeftOut::Default(DefaultValue::Specialized(default))) =
            left_out(&checked.program, &callee, 1, &parameter)
        else {
            panic!("{caller}: expected specialized inherited default, not null/none");
        };
        assert_eq!(default.value.ty, *expected_ty, "{caller}: {default:?}");
        assert_eq!(
            default.value.widened, expected_widened,
            "{caller}: {default:?}"
        );
        let ExprKind::Sequence(entries) = &default.value.kind else {
            panic!(
                "{caller}: expected sequence literal, got {:?}",
                default.value
            );
        };
        if expect_widen_entry {
            assert_eq!(entries.len(), 1, "{caller}: {entries:?}");
            assert!(
                matches!(entries[0].kind, ExprKind::Widen(_))
                    && entries[0].ty == hgl_analyser::Type::Scalar(hgl_analyser::Scalar::F64),
                "{caller}: expected widened f64 element, got {:?}",
                entries[0]
            );
        } else {
            assert!(entries.is_empty(), "{caller}: {entries:?}");
        }
    }

    for caller in ["nullable_rejects_list", "nullable_rejects_empty"] {
        let callee = sole_candidate_call(&checked, caller);
        let parameter = parameter_of(&callee);
        assert!(
            checked
                .program
                .inherited_default(&callee, 1, &parameter)
                .is_none(),
            "{caller}: incompatible default must fall back to null"
        );
        assert!(
            matches!(
                left_out(&checked.program, &callee, 1, &parameter),
                Some(LeftOut::Null)
            ),
            "{caller}: expected LeftOut::Null"
        );
    }
}

/// GEN-6b.4, TYPE-8, EXPR-5: a candidate that widens a concrete operator
/// aggregate parameter, nullable or not, to `any` keeps the operator's concrete
/// aggregate context when specializing an inherited default, rather than
/// rereading under `any` (which would erase `[]` to `Unknown` or re-infer
/// `[1]` as `list<i64>`) (#3058).
#[test]
fn boxing_candidate_keeps_concrete_operator_aggregate_default() {
    let checked = module(concat!(
        "operator box_empty(value: i64, by: list<i64> = []) -> i64\n",
        "impl const fn box_empty(value: i64, by: any) -> i64 => value\n",
        "operator box_empty_opt(value: i64, by: list<i64>? = []) -> i64\n",
        "impl const fn box_empty_opt(value: i64, by: any) -> i64 => value\n",
        "operator box_floats(value: i64, by: list<f64> = [1]) -> i64\n",
        "impl const fn box_floats(value: i64, by: any) -> i64 => value\n",
        "operator box_floats_opt(value: i64, by: list<f64>? = [1]) -> i64\n",
        "impl const fn box_floats_opt(value: i64, by: any) -> i64 => value\n",
        "operator box_gen_empty<T>(value: T, by: list<T> = []) -> i64\n",
        "impl const fn box_gen_empty(value: i64, by: any) -> i64 => value\n",
        "operator box_gen_floats<T>(value: T, by: list<T> = [1]) -> i64\n",
        "impl const fn box_gen_floats(value: f64, by: any) -> i64 => 10\n",
        "const fn c_empty() -> i64 => box_empty(7)\n",
        "const fn c_empty_opt() -> i64 => box_empty_opt(7)\n",
        "const fn c_floats() -> i64 => box_floats(7)\n",
        "const fn c_floats_opt() -> i64 => box_floats_opt(7)\n",
        "const fn c_gen_empty() -> i64 => box_gen_empty(7)\n",
        "const fn c_gen_floats() -> i64 => box_gen_floats(1.5)\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);

    let list_of = |scalar| hgl_analyser::Type::List {
        element: Box::new(hgl_analyser::Type::Scalar(scalar)),
        size: None,
    };
    let i64_list = list_of(hgl_analyser::Scalar::I64);
    let f64_list = list_of(hgl_analyser::Scalar::F64);

    for (caller, expected_ty, expect_widen_entry) in [
        ("c_empty", &i64_list, false),
        ("c_empty_opt", &i64_list, false),
        ("c_floats", &f64_list, true),
        ("c_floats_opt", &f64_list, true),
        ("c_gen_empty", &i64_list, false),
        ("c_gen_floats", &f64_list, true),
    ] {
        let callee = sole_candidate_call(&checked, caller);
        let (module, declaration) = callee.declaration().unwrap();
        let hgl_analyser::Detail::Callable(signature) =
            &checked.program.modules[module].details[declaration]
        else {
            unreachable!()
        };
        let parameter = &signature.parameters[1];
        assert!(
            checked
                .program
                .inherited_default(&callee, 1, parameter)
                .is_some(),
            "{caller}: expected boxing candidate to admit operator default"
        );
        let Some(LeftOut::Default(DefaultValue::Specialized(default))) =
            left_out(&checked.program, &callee, 1, parameter)
        else {
            panic!("{caller}: expected specialized inherited default, not null/none");
        };
        assert_eq!(default.value.ty, *expected_ty, "{caller}: {default:?}");
        let ExprKind::Sequence(entries) = &default.value.kind else {
            panic!(
                "{caller}: expected sequence literal, got {:?}",
                default.value
            );
        };
        if expect_widen_entry {
            assert_eq!(entries.len(), 1, "{caller}: {entries:?}");
            assert!(
                matches!(entries[0].kind, ExprKind::Widen(_))
                    && entries[0].ty == hgl_analyser::Type::Scalar(hgl_analyser::Scalar::F64),
                "{caller}: expected widened f64 element, got {:?}",
                entries[0]
            );
        } else {
            assert!(entries.is_empty(), "{caller}: {entries:?}");
        }
    }
}

/// GEN-6g, UNIT-8, EXPR-5: monomorphisation substitutes a generic candidate's
/// parameter type before specializing an inherited operator default, so nested
/// generic calls inside the specialized default are instantiated at the
/// candidate's concrete type and rejected defaults are not instantiated (#3058).
#[test]
fn monomorphise_substitutes_generic_candidate_parameter_for_inherited_default() {
    let checked = module(concat!(
        "const fn wrap<W>(x: W) -> W => x\n",
        "const fn tag<W>(x: W) -> W => x\n",
        "operator pick_generic<T, C>(value: T, by: C? = [wrap(1)]) -> i64\n",
        "impl const fn pick_generic<U>(value: U, by: list<U>?) -> i64 => if by == null { -1 } else { 10 }\n",
        "operator reject_generic<T, C>(value: T, by: C? = [wrap(1)]) -> i64\n",
        "impl const fn reject_generic<U>(value: U, by: U?) -> i64 => if by == null { -1 } else { 10 }\n",
        // Only the parameter with the default is generic (GEN-6b.3).
        "operator pick_any<C>(value: i64, by: C? = [tag(1)]) -> i64\n",
        "impl const fn pick_any(value: i64, by: list<f64>?) -> i64 => if by == null { -1 } else { 10 }\n",
        "const fn picks() -> i64 => pick_generic(1.5) + pick_any(7)\n",
        "const fn falls_back() -> i64 => reject_generic(\"hi\")\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);

    let mut emitted = hgl_diagnostics::Diagnostics::new();
    let made = hgl_analyser::monomorphise(
        &checked.program,
        hgl_analyser::CallableLimits::default(),
        &mut emitted,
    );
    assert!(!emitted.has_errors(), "{:?}", emitted.as_slice());

    let instances_of = |name: &str| -> Vec<&hgl_analyser::Type> {
        made.instances()
            .iter()
            .filter_map(|instance| {
                let (module, declaration) = instance.key.declaration;
                (checked.program.modules[module].declarations[declaration].name == name)
                    .then(|| &instance.signature.parameters[0].ty)
            })
            .collect()
    };
    let wrap_instances = instances_of("wrap");
    assert!(
        wrap_instances.contains(&&hgl_analyser::Type::Scalar(hgl_analyser::Scalar::F64)),
        "expected wrap<f64> from pick_generic(1.5), got {wrap_instances:?}"
    );
    assert!(
        !wrap_instances.contains(&&hgl_analyser::Type::Scalar(hgl_analyser::Scalar::Str)),
        "rejected default must not instantiate wrap<str>, got {wrap_instances:?}"
    );
    let tag_instances = instances_of("tag");
    assert!(
        tag_instances.contains(&&hgl_analyser::Type::Scalar(hgl_analyser::Scalar::F64)),
        "expected tag<f64> from pick_any(7), got {tag_instances:?}"
    );
}

/// An operator whose test candidate gives 1, where production gives 0.
const KIND: &str = concat!(
    "operator kind<T>(value: T) -> i64\n",
    "impl const fn kind<T>(value: T) -> i64 => 0\n",
);

/// A test that declares the candidate and asserts `call`.
fn declaring(call: &str) -> String {
    format!(
        "test declares {{\n    impl const fn kind(value: i64) -> i64 => 1\n    assert {call} == 0\n}}\n"
    )
}

/// Whether the default that `call` leaves its first parameter to calls a
/// candidate that a test declares, or a function in the tests' view.
fn takes_a_test_candidate(program: &hgl_analyser::Program, call: &Expr) -> bool {
    let mut selects = false;
    first_default(program, call).walk(&mut |value| {
        if let ExprKind::Call { callee, .. } = &value.kind {
            selects |= selects_a_test_candidate(program, callee);
        }
    });
    selects
}

/// The default that `call` leaves its first parameter to.
fn first_default<'a>(program: &'a hgl_analyser::Program, call: &'a Expr) -> DefaultValue<'a> {
    let ExprKind::Call { callee, .. } = &call.kind else {
        panic!("{call:?}");
    };
    let (module, declaration) = callee.declaration().unwrap();
    let Some(hgl_analyser::Detail::Callable(signature)) =
        program.modules[module].details.get(declaration)
    else {
        panic!("{callee:?}");
    };
    let Some(LeftOut::Default(default)) = left_out(program, callee, 0, &signature.parameters[0])
    else {
        panic!("no default: {callee:?}");
    };
    default
}

/// Whether `callee` is a test's candidate, or a function in the tests' view.
fn selects_a_test_candidate(program: &hgl_analyser::Program, callee: &Callee) -> bool {
    let (module, declaration) = callee.declaration().unwrap();
    let declared = &program.modules[module].declarations[declaration];
    match callee {
        Callee::Candidate { .. } => declared.test_owner.is_some(),
        _ => callee.test_candidates().is_some(),
    }
}

/// The first call of a function or an operator named `name` in `body`.
fn call_of(program: &hgl_analyser::Program, body: &hgl_analyser::hir::Body, name: &str) -> Expr {
    let mut found = None;
    walk_statements(&body.statements, &mut |value| {
        if let ExprKind::Call { callee, .. } = &value.kind
            && let Some((module, declaration)) = callee.declaration()
            && program.modules[module].declarations[declaration].name == name
        {
            found.get_or_insert_with(|| value.clone());
        }
    });
    found.unwrap_or_else(|| panic!("no call of `{name}`"))
}

/// TST-26: a default that a module declares has the value it has without the
/// candidates of tests, also where a test's call leaves the argument out
/// (#5706).
#[test]
fn a_default_keeps_the_production_candidate_in_a_test() {
    for (declared, name) in [
        ("const fn taken(k: i64 = kind(7)) -> i64 => k\n", "taken"),
        ("const fn taken{k: i64 = kind(7)}() -> i64 => k\n", "taken"),
        ("const fn taken<T>(k: T = kind(7)) -> T => k\n", "taken"),
        (
            "const fn inner(value: i64) -> i64 => kind(value)\n\
             const fn taken(k: i64 = inner(7)) -> i64 => k\n",
            "taken",
        ),
        ("const fn taken(k: any = kind(7)) -> i64 => 1\n", "taken"),
        (
            "operator taken(k: i64 = kind(7)) -> i64\nimpl const fn taken(k: i64) -> i64 => k\n",
            "taken",
        ),
        (
            "operator taken{k: i64 = kind(7)}() -> i64\nimpl const fn taken{k: i64}() -> i64 => k\n",
            "taken",
        ),
    ] {
        let call = if declared.contains("<T>(k") {
            "taken<i64>()"
        } else {
            "taken()"
        };
        let source = format!(
            "{KIND}{declared}const fn ordinary() -> i64 => {call}\n{}",
            declaring(call)
        );
        let checked = module(&source);
        assert!(checked.summary().is_empty(), "{source}\n{}", checked.report);
        let program = &checked.program;
        let unit = checked.modules()[0];
        let tested = call_of(program, unit.test_bodies[0].as_ref().unwrap(), name);
        assert!(!takes_a_test_candidate(program, &tested), "{source}");
        let ordinary = unit
            .declarations
            .iter()
            .position(|item| item.name == "ordinary")
            .unwrap();
        let ordinary = call_of(program, unit.bodies[ordinary].as_ref().unwrap(), name);
        assert!(!takes_a_test_candidate(program, &ordinary), "{source}");
    }
}

/// TST-1: what a test declares is worked out with the candidates of tests, a
/// default among it, and so is an argument that a test writes.
#[test]
fn a_default_of_a_test_selects_among_the_candidates_of_the_tests() {
    for declared in [
        "const fn own(k: i64 = kind(7)) -> i64 => k",
        "const fn own{k: i64 = kind(7)}() -> i64 => k",
        "const fn own(k: i64 = inner(7)) -> i64 => k",
    ] {
        let source = format!(
            "{KIND}const fn inner(value: i64) -> i64 => kind(value)\n\
             const fn taken(k: i64 = kind(7)) -> i64 => k\n\
             test declares {{\n    impl const fn kind(value: i64) -> i64 => 1\n    \
             {declared}\n    assert own() == 1\n    assert taken(kind(7)) == 1\n}}\n"
        );
        let checked = module(&source);
        assert!(checked.summary().is_empty(), "{source}\n{}", checked.report);
        let program = &checked.program;
        let body = checked.modules()[0].test_bodies[0].as_ref().unwrap();
        let own = call_of(program, body, "own");
        assert!(takes_a_test_candidate(program, &own), "{source}");
        let ExprKind::Call { arguments, .. } = call_of(program, body, "taken").kind else {
            panic!("a call");
        };
        let ExprKind::Call { callee, .. } = &arguments[0].value.kind else {
            panic!("the argument calls the operator");
        };
        assert!(selects_a_test_candidate(program, callee), "{source}");
    }
}

/// TST-1, UNIT-13: a module constant's initialiser is no call inside what a
/// test calls, so a default that names the constant has its one value.
#[test]
fn a_module_constant_keeps_the_production_candidate() {
    let source = format!(
        "{KIND}const K: i64 = kind(7)\nconst fn taken(k: i64 = K) -> i64 => k\n{}",
        declaring("taken()")
    );
    let checked = module(&source);
    assert!(checked.summary().is_empty(), "{}", checked.report);
    let program = &checked.program;
    let unit = checked.modules()[0];
    let ExprKind::Call { callee, .. } = &unit
        .constants
        .iter()
        .flatten()
        .next()
        .expect("the constant")
        .value
        .kind
    else {
        panic!("the constant calls the operator");
    };
    assert!(!selects_a_test_candidate(program, callee));
    let taken = call_of(program, unit.test_bodies[0].as_ref().unwrap(), "taken");
    assert!(matches!(
        first_default(program, &taken),
        DefaultValue::Declared(default)
            if matches!(default.value.kind, ExprKind::Constant { .. })
    ));
}

/// TST-26, GEN-6: two candidates of a test that tie for the call in a default of
/// a module take nothing from it, wherever the test's calls leave it out (GEN-7,
/// FN-20). A test's own default that they tie for is reported.
#[test]
fn a_default_ambiguous_among_the_tests_candidates_is_reported_for_a_test_alone() {
    let errors = |helpers: &str, own: &str, call: &str| {
        let checked = module(&format!(
            "operator pair<A, B>(a: A, b: B) -> i64\n\
             impl const fn pair<A, B>(a: A, b: B) -> i64 => 0\n\
             const fn taken(k: i64 = pair(1, 2)) -> i64 => k\n\
             {helpers}test ties {{\n    \
             impl const fn pair<A>(a: A, b: i64) -> i64 => 1\n    \
             impl const fn pair<B>(a: i64, b: B) -> i64 => 2\n{own}    \
             assert {call} == 0\n}}\n"
        ));
        let mut errors = checked.summary();
        errors.retain(|line| !line.contains("warning/"));
        errors
    };
    let outer = "const fn outer() -> i64 => taken()\n";
    let farther = format!("{outer}const fn farther() -> i64 => outer()\n");
    let lines =
        "const fn lined() -> i64\n    expect taken() == 0 raises \"numeric.out_of_range\"\n=> 0\n";
    for (helpers, call) in [
        (outer, "taken()"),
        (outer, "outer()"),
        (&farther, "farther()"),
        (lines, "lined()"),
    ] {
        assert_eq!(errors(helpers, "", call), [""; 0], "{helpers}{call}");
    }
    let own = "    const fn own(k: i64 = pair(1, 2)) -> i64 => k\n";
    let found = errors("", own, "own()");
    assert!(
        !found.is_empty()
            && (found.iter()).all(|line| line.ends_with("operator/operator.ambiguous GEN-5")),
        "{found:?}"
    );
}

/// UNIT-8, TST-26: a default of a module never reaches a test's candidate, so
/// that candidate may leave it out. TST-1: one that the test declares itself
/// needs itself through it, and is reported where it is written.
#[test]
fn a_default_that_needs_itself_through_a_tests_candidate_is_reported() {
    let relays = "const fn relay(f: const fn(i64) -> i64) -> i64 => f(1)\n\
                  const fn farther(f: const fn(i64) -> i64) -> i64 => relay(f)\n\
                  const fn unused(f: const fn(i64) -> i64) -> i64 => 1\n";
    let defaults = [
        "const fn taken(k: i64 = kind(7)) -> i64 => k\n",
        "const fn whole{k: i64 = kind(7)}(x: i64) -> i64 => x + k\n",
    ];
    let of_module = |body: &str| {
        module(&format!(
            "{KIND}{relays}{}test t {{\n    \
             impl const fn kind(value: i64) -> i64 => {body}\n    assert taken() == 0\n}}\n",
            defaults.concat()
        ))
    };
    let of_test = |body: &str| {
        module(&format!(
            "{KIND}{relays}test t {{\n    \
             impl const fn kind(value: i64) -> i64 => {body}\n    {}    {}    \
             assert taken() == 1\n}}\n",
            defaults[0], defaults[1]
        ))
    };
    // FN-17: a function given counts where the body called invokes it.
    for (body, at) in [
        ("taken()", "9:29"),
        ("relay(fn(x) => taken())", "9:29"),
        ("farther(fn(x) => taken())", "9:29"),
        ("relay(fn(x) => relay(fn(y) => taken()))", "9:29"),
        ("(fn(x: i64) -> i64 => taken())(1)", "9:29"),
        // A named function given leaves out its own configuration.
        ("relay(whole)", "10:29"),
    ] {
        let checked = of_test(body);
        assert_eq!(
            checked.summary(),
            [format!("m.hgl:{at} name/default.cycle UNIT-8")],
            "{body}\n{}",
            checked.report
        );
        let checked = of_module(body);
        assert!(checked.summary().is_empty(), "{body}\n{}", checked.report);
    }
    for body in [
        "taken(1)",
        "relay(fn(x) => taken(x))",
        "unused(fn(x) => taken())",
    ] {
        for checked in [of_test(body), of_module(body)] {
            assert!(checked.summary().is_empty(), "{body}\n{}", checked.report);
        }
    }
}

/// UNIT-8, FN-17, TST-1: whether a body invokes the function it is given is
/// read with the candidates that the tests see, not the production ones. Each
/// instance of a generic relay selects its own (GEN-7), so one that invokes the
/// function says nothing of another.
#[test]
fn a_tests_candidate_decides_whether_a_function_given_is_invoked() {
    // What the production candidate and the test's `i64` one give, the argument
    // that chooses between them for the recursive function, and another call.
    for (production, tests, chosen, other, cycles) in [
        ("f(1)", "1", "1", None, false),
        ("1", "f(1)", "1", None, true),
        ("1", "f(1)", "true", Some("1"), false),
        ("1", "f(1)", "1", Some("true"), true),
    ] {
        let other = other.map_or(String::new(), |other| {
            format!("    assert relay(fn(x) => x, {other}) == 1\n")
        });
        let source = format!(
            "{KIND}operator apply<T>(f: const fn(i64) -> i64, x: T) -> i64\n\
             impl const fn apply<T>(f: const fn(i64) -> i64, x: T) -> i64 => {production}\n\
             const fn relay<T>(f: const fn(i64) -> i64, x: T) -> i64 => apply(f, x)\n\
             test t {{\n    \
             impl const fn apply(f: const fn(i64) -> i64, x: i64) -> i64 => {tests}\n    \
             impl const fn kind(value: i64) -> i64 => relay(fn(x) => taken(), {chosen})\n    \
             const fn taken(k: i64 = kind(7)) -> i64 => k\n    \
             assert taken() == 1\n{other}}}\n"
        );
        let checked = module(&source);
        let expected: &[&str] = if cycles {
            &["m.hgl:10:29 name/default.cycle UNIT-8"]
        } else {
            &[]
        };
        assert_eq!(checked.summary(), expected, "{source}\n{}", checked.report);
    }
}

/// UNIT-8, TYPE-5, FN-17, TST-1: a field or helper default declared in a named
/// or unnamed test context that closes a cycle through a module callback is
/// still reported, whether a test declares a candidate (called or uncalled) or
/// only a type, and respects a test candidate that changes whether the callback
/// is invoked.
#[test]
fn a_field_default_callback_cycle_in_a_test_is_reported() {
    for use_point in ["assert true", "assert Point().x == 1"] {
        let source = format!(
            "{KIND}const fn apply(f: const fn(i64) -> i64) -> i64 => f(1)\n\
             test t {{\n    \
             impl const fn kind(value: i64) -> i64 => 1\n    \
             struct Point {{ x: i64 = apply(fn(n) => Point().x) }}\n    \
             {use_point}\n}}\n"
        );
        let checked = module(&source);
        assert_eq!(
            checked.summary(),
            ["m.hgl:7:29 name/default.cycle UNIT-8"],
            "{source}\n{}",
            checked.report
        );
    }
    // Unnamed test context (`test_only` with `test_owner: None`): both a
    // shared struct field default and a shared helper parameter default.
    for (shared, at, use_it) in [
        (
            "struct Point { x: i64 = apply(fn(n) => Point().x) }",
            "6:29",
            "assert Point().x == 1",
        ),
        (
            "const fn shared(k: i64 = apply(fn(n) => shared())) -> i64 => k",
            "6:30",
            "assert shared() == 1",
        ),
    ] {
        for body in ["assert true", use_it] {
            let source = format!(
                "{KIND}const fn apply(f: const fn(i64) -> i64) -> i64 => f(1)\n\
                 test {{\n    {shared}\n}}\n\
                 test t {{\n    impl const fn kind(value: i64) -> i64 => 1\n    {body}\n}}\n"
            );
            let checked = module(&source);
            assert_eq!(
                checked.summary(),
                [format!("m.hgl:{at} name/default.cycle UNIT-8")],
                "{source}\n{}",
                checked.report
            );
        }
    }
    for (production, tests, cycles) in [("f(1)", "1", false), ("1", "f(1)", true)] {
        let source = format!(
            "operator drive<T>(f: const fn(i64) -> i64, x: T) -> i64\n\
             impl const fn drive<T>(f: const fn(i64) -> i64, x: T) -> i64 => {production}\n\
             const fn apply<T>(f: const fn(i64) -> i64, x: T) -> i64 => drive(f, x)\n\
             test t {{\n    \
             impl const fn drive(f: const fn(i64) -> i64, x: i64) -> i64 => {tests}\n    \
             struct Point {{ x: i64 = apply(fn(n) => Point().x, 1) }}\n    \
             assert Point().x == 1\n}}\n"
        );
        let checked = module(&source);
        let expected: &[&str] = if cycles {
            &["m.hgl:7:29 name/default.cycle UNIT-8"]
        } else {
            &[]
        };
        assert_eq!(checked.summary(), expected, "{source}\n{}", checked.report);
    }
    // A test declaring a type alone (with an abstract comparison in scope)
    // still checks its field default through the ordinary cycle graph.
    let type_only = concat!(
        "abstract struct Base { id: i64 }\n",
        "const fn same(a: Base, b: Base) -> bool => a == b\n",
        "const fn apply(f: const fn(i64) -> i64) -> i64 => f(1)\n",
        "test t {\n",
        "    struct Child : Base {}\n",
        "    struct Point { x: i64 = apply(fn(n) => Point().x) }\n",
        "    assert true\n",
        "}\n",
    );
    let checked = module(type_only);
    assert_eq!(
        checked.summary(),
        ["m.hgl:7:29 name/default.cycle UNIT-8"],
        "{type_only}\n{}",
        checked.report
    );
}

/// UNIT-8, TYPE-5, FN-17, TST-1, GEN-13: more than `INSTANCES` distinct test
/// helpers with defaults in the same module do not exhaust the tests-view
/// cycle scan before following an unused struct's field default through a
/// callback (#6063).
#[test]
fn a_field_default_callback_cycle_in_a_test_survives_many_test_defaults() {
    use std::fmt::Write;

    let count = hgl_analyser::INSTANCES + 1;
    let mut source = format!(
        "{KIND}const fn apply(f: const fn(i64) -> i64) -> i64 => f(1)\n\
         test t {{\n    \
         impl const fn kind(value: i64) -> i64 => 1\n"
    );
    for n in 1..=count {
        writeln!(
            source,
            "    const fn extra{n}(k: i64 = kind(7)) -> i64 => k"
        )
        .unwrap();
    }
    source
        .push_str("    struct Point { x: i64 = apply(fn(n) => Point().x) }\n    assert true\n}\n");
    let checked = module(&source);
    let line = 7 + count;
    assert_eq!(
        checked.summary(),
        [format!("m.hgl:{line}:29 name/default.cycle UNIT-8")],
        "{}",
        checked.report
    );
}

/// GEN-16, TST-26: a call of a default that the `requires` answers has the
/// answer that the module's own candidates give for the types of the call. One
/// in a test's own default has the tests' (TST-1).
#[test]
fn a_required_call_of_a_default_has_the_answer_of_its_declaration() {
    let checked = module(concat!(
        "operator mk<T>(value: T?) -> i64\n",
        "impl const fn mk<T>(value: T?) -> i64 => 0\n",
        "const fn taken<T>(k: i64 = mk<T>(null)) -> i64 requires mk(T?) -> i64 => k\n",
        "test t {\n",
        "    impl const fn mk(value: i64?) -> i64 => 1\n",
        "    const fn own<T>(k: i64 = mk<T>(null)) -> i64 requires mk(T?) -> i64 => k\n",
        "    assert taken<i64>() == 0\n",
        "    assert taken<str>() == 0\n",
        "    assert own<i64>() == 1\n",
        "    assert own<str>() == 0\n",
        "}\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    let mut taken = Vec::new();
    walk_statements(
        &checked.modules()[0].test_bodies[0]
            .as_ref()
            .unwrap()
            .statements,
        &mut |value| {
            if let ExprKind::Call {
                callee: Callee::Function { .. },
                ..
            } = &value.kind
            {
                taken.push(takes_a_test_candidate(&checked.program, value));
            }
        },
    );
    assert_eq!(taken, [false, false, true, false]);
}

/// UNIT-8, GEN-2d, TST-1 (#5324): a generic default that a test declares and that
/// needs itself through the test's candidate is reported as a parameter's is: of
/// a function, of an operator's candidate and one that the operator declares. One
/// that the call in the candidate gives ends. TST-26: a module's never reaches it.
#[test]
fn a_generic_default_that_needs_itself_through_a_tests_candidate_is_reported() {
    for (declared, call, given, at) in [
        (
            &["const fn taken<const k: i64 = kind(7)>() -> i64 => k\n"][..],
            "taken()",
            "taken<1>()",
            "6:35",
        ),
        (
            &[
                "operator taken(x: i64) -> i64\n",
                "impl const fn taken<const k: i64 = kind(7)>(x: i64) -> i64 => k\n",
            ],
            "taken(1)",
            "taken(1, k: 2)",
            "7:40",
        ),
        (
            &[
                "operator taken<const k: i64 = kind(7)>(x: i64) -> i64\n",
                "impl const fn taken<const k: i64>(x: i64) -> i64 => k\n",
            ],
            "taken(1)",
            "taken<2>(1)",
            "6:35",
        ),
    ] {
        let of_test = |body: &str| {
            let own: String = (declared.iter())
                .map(|line| format!("    {line}"))
                .collect();
            module(&format!(
                "{KIND}test t {{\n    impl const fn kind(value: i64) -> i64 => {body}\n{own}    \
                 assert {call} == 1\n}}\n"
            ))
        };
        let of_module = |body: &str| {
            module(&format!(
                "{KIND}{}test t {{\n    impl const fn kind(value: i64) -> i64 => {body}\n    \
                 assert {call} == 0\n}}\n",
                declared.concat()
            ))
        };
        let cycle = of_test(call);
        assert_eq!(
            cycle.summary(),
            [format!("m.hgl:{at} name/default.cycle UNIT-8")],
            "{declared:?}\n{}",
            cycle.report
        );
        for ends in [of_test(given), of_module(call), of_module(given)] {
            assert!(ends.summary().is_empty(), "{declared:?}\n{}", ends.report);
        }
    }
}

/// GEN-2d, GEN-7, TST-26: a generic default of a module that reads what the call
/// gives selects without the candidates of tests too, whatever the types are.
#[test]
fn a_generic_default_of_a_module_reaches_no_tests_candidate() {
    let checked = module(&format!(
        "{KIND}const fn taken<T, const x: T, const k: i64 = kind(x)>() -> i64 => k\n\
         test t {{\n    \
         impl const fn kind(value: i64) -> i64 => taken<i64, 1>()\n    \
         assert taken<i64, 1>() == 0\n    \
         assert taken<bool, true>() == 0\n}}\n"
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// UNIT-8, GEN-10c, CTRL-16: the arm of a default that a test of a type
/// selects is judged for the call that takes the default, at that call, and
/// for no call that gives the argument.
#[test]
fn a_type_test_in_a_default_is_judged_only_where_it_is_left_out() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Pair<A, B> {
    a: A
    b: B
}
const fn unit<T>() -> i64 => 1
const fn pick<T, ...Ts>(x: T, xs: tuple<...Ts>, n: i64 = if T is i64 { unit<Pair<...Ts>>() } else { 0 }) -> i64 => n
const fn given() -> i64 => pick(1, (1,), 7)
const fn fitting() -> i64 => pick(1, (1, 2))
const fn other_arm() -> i64 => pick("a", (1,))
const fn taken() -> i64 => pick(1, (1,)) #! type/generic.argument_count GEN-10
const fn gives_on<...Us>(xs: tuple<...Us>) -> i64 => pick(1, xs, 7)
const fn leaves_out<...Us>(xs: tuple<...Us>) -> i64 => pick(1, xs)
const fn given_on() -> i64 => gives_on((1,))
const fn fitting_on() -> i64 => leaves_out((1, 2))
const fn taken_on() -> i64 => leaves_out((1,)) #! type/generic.argument_count GEN-10
const fn option<T, ...Ts>{n: i64 = if T is i64 { unit<Pair<...Ts>>() } else { 0 }}(x: T, xs: tuple<...Ts>) -> i64 => n
const fn set_given() -> i64 => option{n: 7}(1, (1,))
const fn set_taken() -> i64 => option(1, (1,)) #! type/generic.argument_count GEN-10
"#,
    )]);
}

/// UNIT-8, GEN-3: so are the `requires` of the structs that the arm applies,
/// in their fields too.
#[test]
fn a_type_test_in_a_default_holds_its_structs_only_where_it_is_left_out() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Text<T> requires T == str { v: T }
struct Holds<T> { text: Text<T>? }
const fn unit<T>() -> i64 => 1
const fn direct<T>(x: T, n: i64 = if T is i64 { unit<Text<T>>() } else { 0 }) -> i64 => n
const fn inner<T>(x: T, n: i64 = if T is i64 { unit<Holds<T>>() } else { 0 }) -> i64 => n
const fn given() -> i64 => direct(1, 7) + inner(1, 7)
const fn other_arm() -> i64 => direct(true) + inner(true)
const fn direct_taken() -> i64 => direct(1) #! constraint/requires.unmet GEN-3
const fn inner_taken() -> i64 => inner(1) #! constraint/requires.unmet GEN-3
"#,
    )]);
}

/// UNIT-8, TYPE-10: a list's size in such an arm is part of a type, so one that
/// fails with the call's arguments is told at each call that takes the default,
/// and not where the default is written.
#[test]
fn a_failing_size_in_a_default_is_told_at_each_call_that_leaves_it_out() {
    common::marked(&[(
        "m.hgl",
        r#"module m
const fn slots<T, const N: i64>(x: T, n: i64 = if T is i64 {
    let xs: list<i64, 10 // N>? = null
    1
} else {
    0
}) -> i64 => n
const fn given() -> i64 => slots<i64, 0>(1, 7)
const fn fitting() -> i64 => slots<i64, 5>(1)
const fn other_arm() -> i64 => slots<str, 0>("a")
const fn first() -> i64 => slots<i64, 0>(1) #! type/constant.failure TYPE-10
const fn second() -> i64 => slots<i64, 0>(2) #! type/constant.failure TYPE-10
"#,
    )]);
}

/// UNIT-8, GEN-7p, condition 3, ERR-9: one call outside every generic body that
/// leads twice to one failing default is told once, with both ways: two calls in
/// one body, and one call in each of two.
#[test]
fn a_default_that_fails_by_two_ways_is_told_once_at_the_outside_call() {
    let slots = "\
const fn slots<T, const N: i64>(x: T, n: i64 = if T is i64 {
    let xs: list<i64, 10 // N>? = null
    1
} else {
    0
}) -> i64 => n
";
    for (bodies, line) in [
        (
            "const fn both<T, const N: i64>(x: T) -> i64 => slots<T, N>(x) + slots<T, N>(x)\n",
            9,
        ),
        (
            "const fn one<T, const N: i64>(x: T) -> i64 => slots<T, N>(x)\n\
             const fn two<T, const N: i64>(x: T) -> i64 => slots<T, N>(x)\n\
             const fn both<T, const N: i64>(x: T) -> i64 => one<T, N>(x) + two<T, N>(x)\n",
            11,
        ),
    ] {
        let checked = module(&format!(
            "{slots}{bodies}const fn bad() -> i64 => both<i64, 0>(1)\n\
             const fn good() -> i64 => both<i64, 5>(1)\n"
        ));
        assert_eq!(
            checked.summary(),
            [format!("m.hgl:{line}:26 type/constant.failure TYPE-10")],
            "{}",
            checked.report
        );
        let label = "this call makes the instance `slots<i64, 0>`";
        assert_eq!(
            checked.report.matches(label).count(),
            2,
            "{}",
            checked.report
        );
    }
}

/// UNIT-8, FN-19, GEN-7p: a default on a pack's keys is read where a forwarded
/// pack gives them. What the struct in its arm applies is told at the call
/// outside every generic body.
#[test]
fn a_forwarded_pack_tells_a_defaults_struct_at_the_outside_call() {
    common::marked(&[(
        "m.hgl",
        r#"module m
const First: i64 = 0
struct Text<T> requires T == str { v: T }
struct Holds<T> { text: Text<T>? }
const fn unit<T>() -> i64 => 1
const fn config<T, ...Ps>{n: i64 = if First in arg_keys(Ps) { if T is i64 { unit<Holds<T>>() } else { 0 } } else { 0 }}(x: T, items: ...Ps) -> i64 => n
const fn gives_on<T, ...Ps>(x: T, items: ...Ps) -> i64 => config{n: 7}(x, ...items)
const fn leaves_out<T, ...Ps>(x: T, items: ...Ps) -> i64 => config(x, ...items)
const fn given() -> i64 => gives_on(1, true)
const fn no_key() -> i64 => leaves_out(1)
const fn other_arm() -> i64 => leaves_out("a", true)
const fn taken() -> i64 => leaves_out(1, true) #! constraint/requires.unmet GEN-3
"#,
    )]);
}

/// UNIT-8, GEN-7j, TYPE-1: an `instantiate` makes no call and takes no default,
/// so a key in an arm of one does not reject it. A key in the body does.
#[test]
fn an_instantiate_is_not_judged_for_a_type_test_in_a_default() {
    common::marked(&[(
        "m.hgl",
        r#"module m
const fn unit<T>() -> i64 => 1
const fn in_default<T>(x: T, n: i64 = if T is f64 { unit<set<T>>() } else { 0 }) -> i64 => n
const fn in_body<T>(x: T) -> i64 => if T is f64 { unit<set<T>>() } else { 0 }
instantiate in_default<f64>
instantiate in_body<i64>
instantiate in_body<f64> #! type/key.unstable TYPE-1
const fn given() -> i64 => in_default(1.5, 7)
const fn taken() -> i64 => in_default(1.5) #! type/key.unstable TYPE-1
"#,
    )]);
}

/// GEN-6g, UNIT-8: a candidate takes its operator's default only where the call
/// leaves the argument out, so the arm is judged only there.
#[test]
fn a_type_test_in_an_inherited_default_is_judged_only_where_it_is_left_out() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Pair<A, B> {
    a: A
    b: B
}
const fn unit<T>() -> i64 => 1
operator pick<T, ...Ts>(x: T, xs: tuple<...Ts>, n: i64 = if T is i64 { unit<Pair<...Ts>>() } else { 0 }) -> i64
impl const fn pick<T, ...Ts>(x: T, xs: tuple<...Ts>, n: i64) -> i64 => n
const fn given() -> i64 => pick(1, (1,), 7)
const fn fitting() -> i64 => pick(1, (1, 2))
const fn other_arm() -> i64 => pick("a", (1,))
const fn taken() -> i64 => pick(1, (1,)) #! type/generic.argument_count GEN-10
"#,
    )]);
}

/// ERR-9, GEN-3, TYPE-10: a size that fails in one arm hides no `requires` that
/// does not hold in another. That the `null` beside it does not fit the type at
/// fault only follows from it, and is not told.
#[test]
fn a_failing_size_in_a_default_leaves_an_unmet_requirement_told() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Text<T> requires T == str { v: T }
const fn unit<T>() -> i64 => 1
const fn both<T, const N: i64>(x: T, n: i64 = (if T is i64 { unit<Text<T>>() } else { 0 }) + (if T is i64 {
    let xs: list<i64, 10 // N>? = null
    1
} else {
    0
})) -> i64 => n
const fn given() -> i64 => both<i64, 0>(1, 7)
const fn other_arm() -> i64 => both<str, 0>("a")
const fn size_fits() -> i64 => both<i64, 5>(1) #! constraint/requires.unmet GEN-3
const fn taken() -> i64 => both<i64, 0>(1) #! constraint/requires.unmet GEN-3; type/constant.failure TYPE-10
"#,
    )]);
}

/// ERR-9, EXPR-5, TYPE-10: in the arm of a failing size, a value that does not
/// fit another type is told, as it has a cause of its own. One that does not
/// fit the type at fault is not, nor is a later use of the name of that type.
#[test]
fn a_failing_size_in_a_default_leaves_another_mismatch_in_its_arm_told() {
    common::marked(&[(
        "m.hgl",
        r#"module m
const fn both<T, const N: i64, const M: i64>(x: T, n: i64 = if T is i64 {
    let xs: list<i64, 10 // N>? = null
    let again: list<i64, M>? = xs
    let ys: list<i64, M> = [1]
    1
} else {
    0
}) -> i64 => n
const fn given() -> i64 => both<i64, 0, 2>(1, 7)
const fn other_arm() -> i64 => both<str, 0, 2>("a")
const fn fitting() -> i64 => both<i64, 10, 1>(1)
const fn size_fails() -> i64 => both<i64, 0, 1>(1) #! type/constant.failure TYPE-10
const fn misfits() -> i64 => both<i64, 5, 2>(1) #! type/type.mismatch TYPE-10
const fn taken() -> i64 => both<i64, 0, 2>(1) #! type/constant.failure TYPE-10; type/type.mismatch TYPE-10
"#,
    )]);
}

/// ERR-9, GEN-3, TYPE-10: a failing size hides no `requires` that does not hold
/// of a struct in the same written type.
#[test]
fn a_failing_size_in_a_default_leaves_a_requirement_in_its_type_told() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Text<T> requires T == str { v: T }
const fn both<T, const N: i64>(x: T, n: i64 = if !(T is f64) {
    let xs: tuple<Text<T>, list<i64, 10 // N>>? = null
    1
} else {
    0
}) -> i64 => n
const fn given() -> i64 => both<i64, 0>(1, 7)
const fn other_arm() -> i64 => both<f64, 0>(1.0)
const fn fitting() -> i64 => both<str, 5>("a")
const fn size_fails() -> i64 => both<str, 0>("a") #! type/constant.failure TYPE-10
const fn unmet() -> i64 => both<i64, 5>(1) #! constraint/requires.unmet GEN-3
const fn taken() -> i64 => both<i64, 0>(1) #! constraint/requires.unmet GEN-3; type/constant.failure TYPE-10
"#,
    )]);
}

/// ERR-9, GEN-7j, TYPE-10 (#5925): in a loop pass of a selected default arm, a
/// failing size (`10 // k` at `k = 0`) is read as unknown so no follow-on
/// `type.mismatch` is told beside it, while an independent mismatch stays
/// visible and the `k = 1` pass still checks normally.
#[test]
fn a_failing_size_in_a_default_loop_pass_adds_no_follow_on_mismatch() {
    common::marked(&[(
        "m.hgl",
        r#"module m
const fn both<T, const S: i64, const M: i64, ...Ts>(
    x: T,
    xs: tuple<...Ts>,
    n: i64 = if T is i64 {
        for k in arg_keys(Ts) {
            if k == S {
                let empty: list<i64, 10 // k>? = null
                let ys: list<i64, 10 // k>? = if k == 0 { [1] } else { empty }
                let again: list<i64, 10>? = ys
                let zs: list<i64, M> = [1]
            }
        }
        1
    } else {
        0
    },
) -> i64 => n
const fn given() -> i64 => both<i64, 0, 2, i64, i64>(1, (1, 2), 7)
const fn other_arm() -> i64 => both<str, 0, 2, i64, i64>("a", (1, 2))
const fn k_one_fits() -> i64 => both<i64, 1, 1, i64, i64>(1, (1, 2))
const fn k_one_misfits() -> i64 => both<i64, 1, 2, i64, i64>(1, (1, 2)) #! type/type.mismatch TYPE-10
const fn k_zero_size_fails() -> i64 => both<i64, 0, 1, i64, i64>(1, (1, 2)) #! type/constant.failure TYPE-10
const fn k_zero_and_mismatch() -> i64 => both<i64, 0, 2, i64, i64>(1, (1, 2)) #! type/constant.failure TYPE-10; type/type.mismatch TYPE-10
"#,
    )]);
}
