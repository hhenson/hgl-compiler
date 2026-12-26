//! GEN-6g, UNIT-8: omitted inputs of lifted generic calls, including eval plans.

use super::Lifted;
use crate::runs::Given;
use crate::selection::Step;
use crate::wire::{Operand, Wired};
use hgl_analyser::hir::ExprKind;
use hgl_analyser::{Argument, CallableLimits, Scalar, Type};
use hgl_diagnostics::Diagnostics;

fn lower(program: &hgl_analyser::Program) -> crate::Lowered<'_> {
    let limits = CallableLimits {
        size: 128,
        depth: 16,
        growth: 16,
    };
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(program, limits, 128, &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    lowered
}

fn lifted(steps: &[Step]) -> &Lifted {
    let [Step::Wire(wire)] = steps else {
        panic!("expected one wire")
    };
    let Wired::Lifted { lifted } = &wire.what else {
        panic!("expected a lift")
    };
    lifted
}

fn list(scalar: Scalar) -> Type {
    Type::List {
        element: Box::new(Type::Scalar(scalar)),
        size: None,
    }
}

/// GEN-6g, EXPR-5: the nested call takes the candidate's element type.
fn check_pick(operand: &Operand) {
    let Operand::Default {
        parameter: 1,
        value,
    } = operand
    else {
        panic!("expected a default")
    };
    assert_eq!(value.value.ty, list(Scalar::F64));
    assert!(value.value.widened);
    let ExprKind::Sequence(entries) = &value.value.kind else {
        panic!("expected a list")
    };
    let ExprKind::Call { callee, .. } = &entries[0].kind else {
        panic!("expected wrap")
    };
    assert_eq!(
        callee.generics(),
        &[Argument::Type(Type::Scalar(Scalar::F64))]
    );
}

/// FN-6, UNIT-8: the lifted configuration and its local agree, and a
/// refused inherited default leaves no configuration input.
#[test]
fn omitted_configuration() {
    let source = r#"module m
const fn wrap<W>(x: W) -> W => x
operator pick<T, C>(value: T, by: C? = [wrap(1)]) -> i64
impl const fn pick<U>(value: U, by: list<U>?) -> i64 => if by == null { 0 } else { 10 }
operator empty<T, C>(value: T, by: C = []) -> i64
impl const fn empty<U>(value: U, const by: list<U>) -> i64 => 10
operator reject<T, C>(value: T, by: C? = [wrap(1)]) -> i64
impl const fn reject<U>(value: U, by: U?) -> i64 => if by == null { -1 } else { 10 }
fn picked(x: f64) -> i64 => pick(x)
fn cleared(x: i64) -> i64 => empty(x)
fn rejected(x: str) -> i64 => reject(x)
"#;
    let program = crate::tests::program(&[("m.hgl", source)]);
    let lowered = lower(&program);
    let module = program
        .modules
        .iter()
        .position(|unit| unit.path == "m")
        .unwrap();
    let graph = |name: &str| {
        let index = program.modules[module]
            .declarations
            .iter()
            .position(|decl| decl.name == name)
            .unwrap();
        let body = lowered
            .graphs
            .body(crate::services::BodyId::Declared((module, index)))
            .unwrap()
            .as_ref()
            .unwrap();
        lifted(&body.graph.body[0].steps)
    };
    let picked = graph("picked");
    check_pick(picked.call.inputs[1].from.as_ref().unwrap());
    assert_eq!(picked.body.locals[1].ty, list(Scalar::F64));
    let cleared = graph("cleared");
    assert_eq!(cleared.body.locals[1].ty, list(Scalar::I64));
    assert_eq!(
        cleared.call.inputs[1].constant.as_ref().unwrap().0,
        list(Scalar::I64)
    );
    assert_eq!(graph("rejected").call.inputs.len(), 1);
}

/// EXPR-2, TST-5: only an admitted fallible default is held after the argument.
#[test]
fn sequenced_eval() {
    let source = r#"module m
const fn wrap<W>(x: W) -> W => x
const fn direct<U>(value: U, by: list<U>? = [wrap(1)]) -> i64 => if by == null { 0 } else { 10 }
test defaults {
    let d = 2
    eval{length: 1us * (d + 1)} direct(value: [1.5])
    eval direct(value: [1.5], by: [[2.5]])
}
"#;
    let program = crate::tests::program(&[("m.hgl", source)]);
    let lowered = lower(&program);
    let (_, plans) = lowered.runs.tests().next().unwrap();
    let [(_, Ok(picked)), (_, Ok(written))] = plans else {
        panic!("expected two evals")
    };
    assert!(picked.sequenced);
    let [Given::Replayed(_), Given::Held { value, ty }] = picked.given.as_slice() else {
        panic!("expected a held default")
    };
    check_pick(value);
    assert_eq!(*ty, list(Scalar::F64));
    assert!(matches!(
        lifted(&picked.call.as_ref().unwrap().steps).call.inputs[1].from,
        Ok(Operand::Input { index: 1 })
    ));
    assert!(matches!(
        written.given.as_slice(),
        [Given::Replayed(_), Given::Replayed(_)]
    ));
}
