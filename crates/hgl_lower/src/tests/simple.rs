//! Which ordinary values are simple (`simple`).

use hgl_diagnostics::Diagnostics;

use super::{PASSES, declaration, program};
use crate::instances::CallableLimits;
use crate::runs::{Given, Trace};
use crate::selection::Step;
use crate::services::BodyId;
use crate::simple::{Simple, literal, micros};
use crate::wire::Wired;

const LIMITS: CallableLimits = CallableLimits {
    size: 128,
    depth: 16,
    growth: 16,
};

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

/// The time and the value of each cell of the trace in `eval f(trace)`.
fn cells(trace: &str) -> Vec<(Option<i64>, Option<Simple>)> {
    let source = format!("module m\nfn f(x: i64) -> i64 => x\ntest t {{ eval f({trace}) }}\n");
    let program = program(&[("m.hgl", &source)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    let module = program.module_index("m").unwrap();
    let test = lowered.runs.test(module, 0).unwrap();
    let planned = lowered.runs.eval(module, 0, test.statements[0]).unwrap();
    let Given::Replayed(replayed) = &planned.as_ref().unwrap().given[0] else {
        panic!("a trace")
    };
    let Trace::Cells(cells) = &replayed.trace else {
        panic!("a trace written out")
    };
    let cell = |cell: &hgl_analyser::hir::Cell| {
        let time = cell.time.as_ref().and_then(|value| micros(value, 1));
        (time, cell.value.as_ref().and_then(literal))
    };
    cells.iter().map(cell).collect()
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
