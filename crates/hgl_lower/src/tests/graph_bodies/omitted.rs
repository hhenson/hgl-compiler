//! GEN-6g, UNIT-8: omitted inputs of lifted generic calls, including eval plans.

use super::{LIMITS, PASSES, graph, program};
use crate::runs::Given;
use crate::selection::Step;
use crate::wire::{Lifted, Operand, Wired};
use hgl_analyser::hir::ExprKind;
use hgl_analyser::{Argument, Scalar, Type};
use hgl_diagnostics::Diagnostics;

fn lower(program: &hgl_analyser::Program) -> crate::Lowered<'_> {
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(program, LIMITS, PASSES, &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    lowered
}

fn lifted_graph<'a>(lowered: &'a crate::Lowered, name: &str) -> &'a Lifted {
    let body = graph(lowered, name).unwrap().as_ref().unwrap();
    lifted(&body.graph.body[0].steps)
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

/// FN-3, FN-6, UNIT-8: the default expression retains its payload type,
/// while the lift binds the same nullable type as an explicit argument.
/// A refused inherited default leaves the candidate's implicit null.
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
fn supplied(x: f64, const by: list<f64>?) -> i64 => pick(x, by)
fn cleared(x: i64) -> i64 => empty(x)
fn rejected(x: str) -> i64 => reject(x)
"#;
    let program = program(&[("m.hgl", source)]);
    let lowered = lower(&program);
    let picked = lifted_graph(&lowered, "picked");
    check_pick(picked.call.inputs[1].from.as_ref().unwrap());
    let expected = Type::Nullable(Box::new(list(Scalar::F64)));
    assert_eq!(picked.body.locals[1].ty, expected);
    let supplied = lifted_graph(&lowered, "supplied");
    assert_eq!(supplied.body.locals[1].ty, expected);
    let cleared = lifted_graph(&lowered, "cleared");
    assert_eq!(cleared.body.locals[1].ty, list(Scalar::I64));
    assert_eq!(
        cleared.call.inputs[1].constant.as_ref().unwrap().0,
        list(Scalar::I64)
    );
    let rejected = lifted_graph(&lowered, "rejected");
    assert_eq!(rejected.call.inputs.len(), 2);
    assert!(matches!(rejected.call.inputs[1].from, Ok(Operand::Null {})));
    assert_eq!(
        rejected.body.locals[1].ty,
        Type::Nullable(Box::new(Type::Scalar(Scalar::Str)))
    );
}

/// GEN-10d, EXPR-5, UNIT-8, FN-6: the bound pack gives the tuple's
/// literals and the lifted const slot their concrete types.
#[test]
fn tuple_pack_default() {
    let source = r#"module m
const fn f<...Ts>(x: tuple<...Ts>, const by: tuple<...Ts> = (1, 2)) -> i64 => 0
fn g(x: tuple<f64, f64>) -> i64 => f(x)
const fn supplied<...Ts>(x: tuple<...Ts> = (1, 2)) -> i64 => 0
fn connected(x: tuple<f64, f64>) -> i64 => supplied(x)
"#;
    let program = program(&[("m.hgl", source)]);
    let lowered = lower(&program);
    let input = &lifted_graph(&lowered, "g").call.inputs[1];
    let Ok(Operand::Default {
        parameter: 1,
        value,
    }) = &input.from
    else {
        panic!("expected a tuple default")
    };
    let expected = Type::Tuple(vec![Type::Scalar(Scalar::F64); 2]);
    assert_eq!(
        (&value.value.ty, &input.constant.as_ref().unwrap().0),
        (&expected, &expected)
    );
    let ExprKind::Tuple(entries) = &value.value.kind else {
        panic!("expected a tuple")
    };
    assert_eq!(entries.len(), 2);
    assert!(
        entries
            .iter()
            .all(|entry| entry.ty == Type::Scalar(Scalar::F64))
    );
    // FN-11: a written connection takes the same typed fallback when invalid.
    let connected = lifted_graph(&lowered, "connected");
    let admission = connected.admits[0].as_ref().unwrap();
    assert!(matches!(
        &admission.fallback,
        Some(Operand::Default { parameter: 0, value }) if value.value.ty == expected
    ));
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
    let program = program(&[("m.hgl", source)]);
    let lowered = lower(&program);
    let (_, plans) = lowered.runs.tests().next().unwrap();
    let [(_, Ok(picked)), (_, Ok(written))] = plans else {
        panic!("expected two evals")
    };
    assert!(picked.sequenced);
    let [Given::Replayed(_), Given::Held { value, ty, .. }] = picked.given.as_slice() else {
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

/// GEN-21h, conditions 4 and 5: brackets wait for an end and a step whose type
/// has no `?`, and the call by name takes the parameter's default or null
/// (FN-11). So the two are two calls.
#[test]
fn brackets_wait_for_their_parts() {
    let source = r#"module m
fn brackets(xs: list<i64>, n: i64, k: i64) -> list<i64> => xs[:n:k]
fn named(xs: list<i64>, n: i64, k: i64) -> list<i64> => slice(xs, end: n, step: k)
fn nullable(xs: list<i64>, n: i64? = null) -> list<i64> => xs[:n]
struct Mark { at: i64 }
impl const fn slice{closed: ClosedEnds = .begin}(sequence: Mark = Mark(at: 7), begin: i64? = null, end: i64? = null, step: i64 = 1) -> i64 => sequence.at
fn defaulted(mark: Mark, k: i64) -> i64 => mark[::k]
"#;
    let program = program(&[("m.hgl", source)]);
    let lowered = lower(&program);
    let left_out = |name: &str| -> Vec<bool> {
        let lifted = lifted_graph(&lowered, name);
        let admits = lifted.admits.iter().flatten();
        admits.map(|admits| admits.fallback.is_some()).collect()
    };
    // Of the row, and of each part written.
    assert_eq!(left_out("brackets"), [false, false, false]);
    assert_eq!(left_out("named"), [false, true, true]);
    assert_eq!(left_out("nullable"), [false, true]);
    // What is sliced has its candidate's default (FN-11).
    assert_eq!(left_out("defaulted"), [true, false]);
}
