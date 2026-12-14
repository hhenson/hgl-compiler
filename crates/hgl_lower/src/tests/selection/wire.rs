//! Ordered connection steps at the same graph sites as selections (#1656).

use super::{At, program};
use crate::selection::{Output, Step};
use crate::tests::returned;
use crate::wire::{self, Held, Operand, Statement, Temp, Wire, Wired};
use hgl_analyser::{LocalKind, Type};

const SOURCE: &str = r#"module m
fn echo(x: i64) -> i64 => x
fn identity<T>(x: T) -> T => x
fn generic(a: i64) -> i64 => identity<i64>(a)
fn combine(x: i64, y: i64, z: i64 = 4, trigger: signal?, const option: i64?, const n: i64 = 7) -> i64 => x
fn nested(a: i64, flag: bool) -> i64 =>
    combine(y: echo(1), x: if flag { a } else { a })
fn rebound(a: i64, b: i64) -> i64? {
    var x = a
    let y = x
    x = b
    return x
}
fn watch(a: i64, beat: bool) -> i64 => combine(a, 2, trigger: beat)
fn sequence(a: i64) -> i64 => combine(a, {
    let b = 1
    b
})
fn observe(a: i64) {}
fn unused(a: i64) {
    observe(a)
    echo(a)
}
"#;

/// FN-3, CTRL-13, EXPR-2, UNIT-8: one flat run in source order, then
/// defaults. The consumer names these producers in parameter order.
#[test]
fn nested_calls_and_selections_share_one_temp_space() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "nested", 0);
    let run = wire::value(&at.site(false, true), returned(at.body)).unwrap();
    assert!(matches!(run.result, Operand::Temp { name: Temp(5) }));
    for (index, step) in run.steps.iter().enumerate() {
        let output = match step {
            Step::Wire(wire) => wire.gives.as_ref().unwrap(),
            Step::Selection(selection) => &selection.gives[0],
            _ => panic!("unexpected producer"),
        };
        assert!(matches!(output, Output::Value { name, .. } if name.0 as usize == index));
    }
    let [
        Step::Wire(Wire {
            what:
                Wired::Constant {
                    value: Operand::Value { .. },
                    ..
                },
            ..
        }),
        Step::Wire(Wire {
            what: Wired::Call { call: echo },
            ..
        }),
        Step::Selection(_),
        Step::Wire(Wire {
            what:
                Wired::Constant {
                    value: Operand::Default { parameter: 2, .. },
                    ..
                },
            ..
        }),
        Step::Wire(Wire {
            what: Wired::Silent { .. },
            ..
        }),
        Step::Wire(Wire {
            what: Wired::Call { call },
            sequenced: true,
            ..
        }),
    ] = &run.steps[..]
    else {
        panic!("unexpected graph producers")
    };
    assert!(matches!(
        echo.inputs[0].from,
        Ok(Operand::Temp { name: Temp(0) })
    ));
    assert_eq!(
        call.inputs
            .iter()
            .map(|arg| (arg.parameter, arg.written))
            .collect::<Vec<_>>(),
        [
            (0, Some(1)),
            (1, Some(0)),
            (2, None),
            (3, None),
            (4, None),
            (5, None)
        ]
    );
    for (input, expected) in call.inputs.iter().zip([2, 1, 3, 4]) {
        assert!(matches!(input.from, Ok(Operand::Temp { name }) if name == Temp(expected)));
    }
    assert!(matches!(call.inputs[4].from, Ok(Operand::Null {})));
    assert!(matches!(
        call.inputs[5].from,
        Ok(Operand::Default { parameter: 5, .. })
    ));
}

/// EXPR-2, CTRL-14: a write on just one path does not make an unbound
/// connection available for the next argument's children to capture.
#[test]
fn a_partial_first_binding_stays_in_its_arm() {
    let program = program(&[(
        "m.hgl",
        "module m
fn pair(a: i64, b: i64) -> i64 => a + b
fn choose(flag: bool, n: i64, k: i64) -> i64 {
    var x: i64
    let y = pair(if flag { x = n
        n } else { k }, if flag { x = n
        n } else { x = k
        k })
    return x + y
}
",
    )]);
    let at = At::new(&program, "choose", 1);
    let statement = &at.body.statements[1];
    let Some(Statement::Steps(steps)) =
        wire::statement(&at.site(false, true), statement, false).unwrap()
    else {
        panic!("expected a graph call")
    };
    let [
        Step::Selection(first),
        Step::Selection(second),
        Step::Wire(_),
    ] = steps.as_slice()
    else {
        panic!("expected both arguments before the call")
    };
    let x = at.local("x");
    assert!(!first.gives.contains(&Output::Var(x)));
    assert!(!second.captures.inputs.contains(&x));
    assert!(second.gives.contains(&Output::Var(x)));
}

fn last(at: &At, index: usize) -> Wire {
    let statement =
        wire::statement(&at.site(false, true), &at.body.statements[index], false).unwrap();
    let Some(Statement::Steps(mut steps)) = statement else {
        panic!("expected steps")
    };
    let Some(Step::Wire(wire)) = steps.pop() else {
        panic!("expected a wire")
    };
    wire
}

/// CTRL-14, EXPR-15, TYPE-14: retain the local across rebindings and
/// widen the returned connection at its use.
#[test]
fn declarations_rebindings_and_return_use_the_same_local() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "rebound", 0);
    let x = at.local("x");
    for (index, source, target, declares) in [
        (0, "a", x, Some(LocalKind::Var)),
        (1, "x", at.local("y"), Some(LocalKind::Let)),
        (2, "b", x, None),
    ] {
        let wire = last(&at, index);
        assert_eq!(wire.gives, Some(Output::Var(target)));
        assert_eq!(wire.declares, declares);
        assert!(
            matches!(wire.what, Wired::Alias { of: Operand::Local { local } } if local == at.local(source))
        );
    }
    let wire = last(&at, 3);
    assert!(matches!(wire.gives, Some(Output::Returned(_))));
    assert!(
        matches!(wire.what, Wired::View { of: Operand::Local { local }, ty: Type::Nullable(_) } if local == x)
    );
}

/// TYPE-12, CEVAL-1: a replay still supplies a signal view. A held
/// default is a separate input even when argument positions are sparse.
#[test]
fn held_inputs_are_named_without_rewiring() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "watch", 0);
    let run = wire::held_call(
        &at.site(false, true),
        returned(at.body),
        Held {
            given: &[2, 0],
            defaults: &[5],
            raw: &[],
        },
    )
    .unwrap();
    assert!(matches!(
        run.steps[1],
        Step::Wire(Wire {
            what: Wired::View {
                of: Operand::Input { index: 0 },
                ty: Type::Signal
            },
            ..
        })
    ));
    let Some(Step::Wire(Wire {
        what: Wired::Call { call },
        ..
    })) = run.steps.last()
    else {
        panic!("call")
    };
    assert!(matches!(
        call.inputs[0].from,
        Ok(Operand::Input { index: 1 })
    ));
    assert!(matches!(
        call.inputs[5].from,
        Ok(Operand::Input { index: 2 })
    ));
}

/// EXPR-2, FN-7: an argument block forces sequencing. Only a call
/// with a result discards a connection.
#[test]
fn sequencing_and_discard_are_decided_before_printing() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "sequence", 0);
    assert!(last(&at, 0).sequenced);
    let at = At::new(&program, "unused", 0);
    for index in 0..2 {
        let wire = last(&at, index);
        assert!(wire.gives.is_none());
        assert_eq!(wire.discarded, index == 1);
    }
}

/// GEN-2: a lowered call names the exact instance selected for its arguments.
#[test]
fn a_call_names_its_lowered_specialization() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "generic", 0);
    let expr = returned(at.body);
    let hgl_analyser::hir::ExprKind::Call {
        callee, arguments, ..
    } = &expr.kind
    else {
        panic!("generic call")
    };
    let expected = at.instances.find_call(&program, callee, arguments).unwrap();
    let Wired::Call { call } = last(&at, 0).what else {
        panic!("call")
    };
    assert!(std::ptr::eq(
        at.instances.at(call.instance.unwrap()).unwrap(),
        expected
    ));
}
