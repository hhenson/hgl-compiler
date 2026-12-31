//! Which ordinary values are simple (`simple`).

use hgl_analyser::hir::Stmt;
use hgl_diagnostics::Diagnostics;

use super::{LIMITS, PASSES, declaration, each_cell, program};
use crate::selection::Step;
use crate::services::BodyId;
use crate::simple::{Leaf, Simple, label, literal, micros};
use crate::wire::Wired;

/// What each argument after the first of the one call in `f` is, `call` being
/// that call's arguments.
fn arguments(call: &str) -> Vec<Option<Simple>> {
    let source = format!(
        "module m
fn taken(value: i64, const n: i64 = 1 + 1, const x: f64 = -0.5, const on: bool = true) -> i64 => value
fn f(value: i64, const by: i64) -> i64 => taken({call})
"
    );
    let program = program(&[("m.hgl", &source)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    let module = program.module_index("m").unwrap();
    let f = declaration(&program.modules[module], "f");
    let graph = lowered.graphs.body(BodyId::Declared((module, f)));
    let graph = &graph.unwrap().as_ref().unwrap().graph;
    let Step::Wire(wire) = &graph.body[0].steps[0] else {
        panic!("a call")
    };
    let Wired::Call { call } = &wire.what else {
        panic!("a call")
    };
    let inputs = call.inputs[1..].iter();
    inputs
        .map(|input| input.from.as_ref().unwrap().simple())
        .collect()
}

/// A literal with a minus or without, the least `i64` too (LEX-7), and a local.
/// Not an operation, nor an `i64` taken as an `f64` (EXPR-5). A default is read
/// as an argument is (UNIT-7).
#[test]
fn a_literal_and_a_local_are_simple() {
    let half = Some(Simple::Float(-0.5));
    let on = Some(Simple::Bool(true));
    assert_eq!(arguments("value, 3"), [Some(Simple::Int(3)), half, on]);
    assert_eq!(
        arguments("value, -9223372036854775808"),
        [Some(Simple::Int(i64::MIN)), half, on]
    );
    assert_eq!(arguments("value, by"), [Some(Simple::Local(1)), half, on]);
    assert_eq!(arguments("value"), [None, half, on]);
    assert_eq!(arguments("value, by + 1, 3"), [None, None, on]);
    assert_eq!(
        arguments("value, -by, 2.5, false"),
        [None, Some(Simple::Float(2.5)), Some(Simple::Bool(false))]
    );
}

/// CTRL-6, UNIT-13: a label is a literal, or a constant that names one. One that is
/// computed is no literal.
#[test]
fn a_label_is_a_literal_or_names_one() {
    let source = "module m
const low: i64 = -3
const sum: i64 = 1 + 1
fn numbers(n: i64, x: i64) -> i64 {
    switch n {
        case 7: { return x }
        case low: { return x }
        case sum: { return x }
        default: { return x }
    }
}
fn texts(side: str, x: i64) -> i64 {
    switch side {
        case \"a\\n\": { return x }
        default: { return x }
    }
}
";
    let program = program(&[("m.hgl", source)]);
    let labels = |name| {
        let body = super::body(&program, "m", name);
        let Stmt::Switch { cases, .. } = &body.statements[0] else {
            panic!("a switch")
        };
        let labels = cases.iter().map(|case| label(&program, &case.label));
        labels.collect::<Vec<_>>()
    };
    let int = |value| Some(Leaf::Simple(Simple::Int(value)));
    assert_eq!(labels("numbers"), [int(7), int(-3), None]);
    assert_eq!(labels("texts"), [Some(Leaf::Text("a\n"))]);
}

/// The time and the value of each cell of the trace in `eval f(trace)`.
fn cells(trace: &str) -> Vec<(Option<i64>, Option<Simple>)> {
    let source = format!("module m\nfn f(x: i64) -> i64 => x\ntest t {{ eval f({trace}) }}\n");
    each_cell(&source, |_, _, cell| {
        let time = cell.time.as_ref().and_then(|value| micros(value, 1));
        (time, cell.value.as_ref().and_then(literal))
    })
}

/// A cell of a trace is read as any value is, and its time where that is a
/// duration or datetime literal (TST-7). A sum is not.
#[test]
fn a_cell_of_a_trace_is_simple() {
    let int = |value| Some(Simple::Int(value));
    assert_eq!(
        cells("[-1, _, 1 + 1]"),
        [(None, int(-1)), (None, None), (None, None)]
    );
    assert_eq!(
        cells("[0us: 1, 2us: 2, 1ms + 1us: 3]"),
        [(Some(0), int(1)), (Some(2), int(2)), (None, int(3))]
    );
    assert_eq!(
        cells("[@1970-01-01T01:00:00.000003+01:00: 1]"),
        [(Some(2), int(1))]
    );
}
