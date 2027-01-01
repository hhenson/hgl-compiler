//! GEN-6g, UNIT-8: omitted inputs of lifted generic calls, including eval plans.

use super::{LIMITS, PASSES, graph, program};
use crate::runs::Given;
use crate::selection::Step;
use crate::services::BodyId;
use crate::tests::lifted;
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
        ..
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
        ..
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
        Some(Operand::Default { parameter: 0, value, .. }) if value.value.ty == expected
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

/// UNIT-8, TYPE-9, TYPE-12: a null written for a type the caller still
/// decides is judged in the instance: a constant where that is an ordinary
/// `V?`, and an input that never ticks where the `?` marks omission, which
/// the fields of a struct may say (#2064).
#[test]
fn a_null_waits_for_the_callers_instance() {
    for (shape, argument, default, left_out) in [
        ("atomic<T>?", "i64", "", false),
        ("atomic<T>?", "list<i64>?", "", true),
        ("list<T>?", "Saved", "", false),
        ("list<T>?", "Live", "", true),
        // UNIT-8: an omitted input takes its explicit default.
        ("list<T>?", "Live", " = []", false),
    ] {
        let source = format!(
            r#"module m
struct Live {{ w: rolling_window<i64, 2> }}
struct Saved {{ w: delta<list<rolling_window<i64, 2>>> }}
fn seen<T>(p: i64, a: {shape}{default}) -> bool {{ when valid([]) {{ return valid(a) }} }}
fn pass<U>(p: i64) -> bool => seen<U>(p, null)
fn root(p: i64) -> bool => pass<{argument}>(p)
"#
        );
        let program = program(&[("m.hgl", &source)]);
        let lowered = lower(&program);
        // Of the instances, `pass` is the one graph: it wires the null and
        // calls `seen`.
        let bodies = lowered.graphs.bodies();
        let nulls: Vec<bool> = bodies
            .filter(|(id, _)| matches!(id, BodyId::Instance(_)))
            .filter_map(|(_, body)| body.as_ref().ok())
            .flat_map(|body| &body.graph.body)
            .flat_map(|statement| &statement.steps)
            .filter_map(|step| match step {
                Step::Wire(wire) => match &wire.what {
                    Wired::Silent { .. } => Some(true),
                    Wired::Constant { .. } => Some(false),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(nulls, [left_out], "{shape} of {argument}{default}");
    }
}

/// TYPE-12, TYPE-14, ERR-12: a connection whose `?` marks omission publishes
/// no null. It is given on as it is, in either direction, whether a window or
/// a struct that has one makes its type non-ordinary. An ordinary `V?` is read
/// where a V is taken, and a V is viewed as a `V?` (#2064).
#[test]
fn a_mark_of_omission_adds_no_step_to_a_connection() {
    for (ty, ordinary) in [
        ("list<rolling_window<i64, 2>>", false),
        ("list<Live>", false),
        ("list<Box<Live>>", false),
        ("list<Saved>", true),
    ] {
        let source = format!(
            r#"module m
struct Live {{ w: rolling_window<i64, 2> }}
struct Saved {{ w: delta<list<rolling_window<i64, 2>>> }}
struct Box<T> {{ member: T }}
fn need(xs: {ty}) -> bool {{ when {{ return true }} }}
fn may(xs: {ty}?) -> bool {{ when {{ return true }} }}
fn open_need<T>(xs: list<T>) -> bool {{ when {{ return true }} }}
fn open_may<T>(xs: list<T>?) -> bool {{ when {{ return true }} }}
operator chosen<T>(xs: T) -> bool
impl fn chosen(xs: {ty}) -> bool {{ when {{ return true }} }}
fn read_need(xs: {ty}?) -> bool => need(xs)
fn read_open(xs: {ty}?) -> bool => open_need(xs)
fn read_chosen(xs: {ty}?) -> bool => chosen(xs)
fn read_result(xs: {ty}?) -> {ty} => xs
fn read_let(xs: {ty}?) -> bool {{
    let ys: {ty} = xs
    return need(ys)
}}
fn read_branch(ys: {ty}, const p: bool, xs: {ty}?) -> bool => need(if p {{ xs }} else {{ ys }})
fn view_may(xs: {ty}) -> bool => may(xs)
fn view_open(xs: {ty}) -> bool => open_may(xs)
fn view_branch(ys: {ty}, const p: bool, xs: {ty}?) -> bool => may(if p {{ xs }} else {{ ys }})
fn kept(xs: {ty}?) -> bool => may(xs)
"#
        );
        let program = program(&[("m.hgl", &source)]);
        let lowered = lower(&program);
        for name in [
            "read_need",
            "read_open",
            "read_chosen",
            "read_result",
            "read_let",
            "read_branch",
            "view_may",
            "view_open",
            "view_branch",
            "kept",
        ] {
            // The steps of the branches of a choice are inside its own.
            let body = graph(&lowered, name).unwrap().as_ref().unwrap();
            let steps = format!("{:?}", body.graph.body);
            let read = steps.contains("NullRead");
            let view = steps.contains("View {");
            assert_eq!(read, ordinary && name.starts_with("read"), "{name}: {ty}");
            assert_eq!(view, ordinary && name.starts_with("view"), "{name}: {ty}");
        }
    }
}

/// TYPE-14, ERR-12, GEN-7: a generic graph gives its connection on before it
/// knows T. Its instance reads or views one just where the `?` of a
/// `list<T>?` is that of an ordinary type (#2064).
#[test]
fn an_instance_says_whether_a_generic_caller_reads_a_connection() {
    for (ty, ordinary) in [
        ("rolling_window<i64, 2>", false),
        ("Live", false),
        ("Box<Live>", false),
        ("Saved", true),
    ] {
        let source = format!(
            r#"module m
struct Live {{ w: rolling_window<i64, 2> }}
struct Saved {{ w: delta<list<rolling_window<i64, 2>>> }}
struct Box<T> {{ member: T }}
fn need<T>(xs: list<T>) -> bool {{ when {{ return true }} }}
fn may<T>(xs: list<T>?) -> bool {{ when {{ return true }} }}
fn read_result<T>(xs: list<T>?) -> list<T> => xs
fn read_need<T>(xs: list<T>?) -> bool => need(xs)
fn read_let<T>(xs: list<T>?) -> bool {{
    let ys: list<T> = xs
    return need(ys)
}}
fn read_branch<T>(ys: list<T>, const p: bool, xs: list<T>?) -> bool => need(if p {{ xs }} else {{ ys }})
fn view_may<T>(xs: list<T>) -> bool => may(xs)
fn view_branch<T>(ys: list<T>, const p: bool, xs: list<T>?) -> bool => may(if p {{ xs }} else {{ ys }})
fn kept<T>(xs: list<T>?) -> bool => may(xs)
fn given(xs: list<{ty}>?) -> list<{ty}> => read_result(xs)
fn all(ys: list<{ty}>, xs: list<{ty}>?) {{
    let a = read_need(xs)
    let b = read_let(xs)
    let c = read_branch(ys, true, xs)
    let d = view_may(ys)
    let e = view_branch(ys, true, xs)
    let f = kept(xs)
}}
"#
        );
        let program = program(&[("m.hgl", &source)]);
        let lowered = lower(&program);
        let steps: Vec<String> = (lowered.graphs.bodies())
            .filter(|(id, _)| matches!(id, BodyId::Instance(_)))
            .filter_map(|(_, body)| body.as_ref().ok())
            .map(|body| format!("{:?}", body.graph.body))
            .collect();
        assert_eq!(steps.len(), 7, "{ty}");
        let with = |step: &str| steps.iter().filter(|steps| steps.contains(step)).count();
        assert_eq!(with("NullRead"), if ordinary { 4 } else { 0 }, "{ty}");
        assert_eq!(with("View {"), if ordinary { 2 } else { 0 }, "{ty}");
    }
}

/// UNIT-8, TYPE-14: a default that may be null leaves out only an input whose
/// type is written `T?`. That of an `atomic<V?>` is published. A `?` that marks omission is no part of
/// what the constant publishes.
#[test]
fn a_default_that_may_be_null_leaves_out_an_optional_input_alone() {
    let source = r#"module m
struct Order { lots: i64 }
const fn none<T>() -> T? => null
const fn no_levels() -> list<i64>? => null
fn whole(p: i64, a: atomic<list<i64>?> = no_levels()) -> bool { when { return true } }
fn marked(p: i64, a: atomic<list<i64>?>? = no_levels()) -> bool { when { return true } }
fn plain(p: i64, a: i64? = none<i64>()) -> bool { when { return true } }
fn valued(p: i64, a: atomic<Order>? = Order(lots: 3)) -> bool { when { return true } }
fn of_whole(p: i64) -> bool => whole(p)
fn of_marked(p: i64) -> bool => marked(p)
fn of_plain(p: i64) -> bool => plain(p)
fn of_valued(p: i64) -> bool => valued(p)
"#;
    let program = program(&[("m.hgl", source)]);
    let lowered = lower(&program);
    for (name, published, leaves_out) in [
        ("of_whole", "atomic<list<i64>?>", false),
        ("of_marked", "atomic<list<i64>?>", true),
        ("of_plain", "i64?", true),
        ("of_valued", "atomic<Order>", false),
    ] {
        let body = graph(&lowered, name).unwrap().as_ref().unwrap();
        let constants: Vec<_> = (body.graph.body.iter())
            .flat_map(|statement| &statement.steps)
            .filter_map(|step| match step {
                Step::Wire(wire) => match &wire.what {
                    Wired::Constant {
                        ty, silent_null, ..
                    } => Some((ty.to_string(), *silent_null)),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(constants, [(published.to_string(), leaves_out)], "{name}");
    }
}
