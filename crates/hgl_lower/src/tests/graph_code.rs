//! What an ordinary statement of a graph does, for a target that reads no typed tree
//! (`Evaluate::plan`, FN-3).

use hgl_diagnostics::Diagnostics;

use super::{LIMITS, PASSES, body, declaration, program};
use crate::code::{Block, Effect, StatementKind, Step as PartStep};
use crate::selection::Step;
use crate::services::BodyId;
use crate::wire::Wired;

/// The plan of each ordinary statement of the graph `name` of `source`. `None` is one with no
/// plan.
fn plans(source: &str, name: &str) -> Vec<Option<Block>> {
    let program = program(&[("m.hgl", source)]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let module = program.module_index("m").unwrap();
    let id = (module, declaration(&program.modules[module], name));
    let graph = lowered.graphs.body(BodyId::Declared(id)).expect("a graph");
    let graph = graph.as_ref().expect("a lowered graph");
    let locals = &graph.body(body(&program, "m", name)).locals;
    let statements = graph.graph.body.iter();
    let steps = statements.flat_map(|statement| &statement.steps);
    steps
        .filter_map(|step| match step {
            Step::Evaluate(evaluate) => Some(evaluate.plan(&lowered, locals)),
            _ => None,
        })
        .map(|plan| plan.map(|(_, block)| block))
        .collect()
}

/// EXPR-3, EXPR-18, GEN-20, FN-7: a declaration, an assignment to a `var` or to a part of one,
/// and a call for its effect have the form of a value function's.
#[test]
fn a_graphs_ordinary_statements_have_a_plan() {
    let source = "module m
const fn noted(n: i64) { }
fn graph(x: i64, const n: i64) -> i64 {
    let first = n + 1
    var sizes = [first, 2]
    var later: i64
    later = first
    later += 1
    var text = \"a\"
    text += \"b\"
    sizes[0] = later
    noted(later)
    return x
}
";
    let found = plans(source, "graph");
    let found: Vec<_> = found
        .iter()
        .map(|block| {
            let [statement] = block.as_ref().unwrap().statements.as_slice() else {
                panic!("one statement: {block:?}");
            };
            statement.plan.as_deref().unwrap_or(&statement.kind)
        })
        .collect();
    let [first, sizes, later, set, add, text, append, part, call] = found.as_slice() else {
        panic!("nine statements: {found:?}");
    };
    assert!(matches!(first, StatementKind::Let { .. }));
    assert!(matches!(sizes, StatementKind::Var { value: Some(_), .. }));
    let StatementKind::Var { local, value: None } = later else {
        panic!("a `var` with no value: {later:?}");
    };
    assert!(matches!(set, StatementKind::Set { local: to, .. } if to == local));
    assert!(matches!(
        add,
        StatementKind::Do { effect: Effect::Store(to), .. } if to == local
    ));
    let StatementKind::Var { local: text, .. } = text else {
        panic!("a `var` of text: {text:?}");
    };
    // The statement stands alone, so it is the call and not an append in place.
    assert!(matches!(
        append,
        StatementKind::Do { effect: Effect::Store(to), .. } if to == text
    ));
    let StatementKind::SetPart { path, .. } = part else {
        panic!("an assignment to a part: {part:?}");
    };
    assert!(matches!(path.as_slice(), [PartStep::Position(_)]));
    assert!(matches!(
        call,
        StatementKind::Do {
            effect: Effect::Void,
            ..
        }
    ));
}

/// FN-9: `inject` of the run's store does nothing by itself, and what uses the store is
/// planned as any other statement is.
#[test]
fn an_injection_is_an_empty_plan() {
    let source = "module m
fn graph(x: i64) -> i64 {
    inject global_state
    put(global_state, \"a\", 1)
    return x
}
";
    let counts = plans(source, "graph").into_iter();
    let counts: Vec<_> = counts
        .map(|block| block.unwrap().statements.len())
        .collect();
    assert_eq!(counts, [0, 1]);
}

/// EXPR-2: an ordinary argument says how many producers come before it, and an argument after
/// it has its own in between.
#[test]
fn an_ordinary_argument_keeps_its_place_among_the_producers() {
    let source = "module m
fn taken(a: i64, const n: i64, b: i64, const last: i64 = 1 + 1) -> i64 => a
fn graph(x: i64, const n: i64) -> i64 => taken(x + 1, n + 1, x + 2)
";
    let program = program(&[("m.hgl", source)]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let module = program.module_index("m").unwrap();
    let id = (module, declaration(&program.modules[module], "graph"));
    let graph = lowered.graphs.body(BodyId::Declared(id)).expect("a graph");
    let graph = graph.as_ref().expect("a lowered graph");
    let steps = &graph.graph.body[0].steps;
    let Some(Step::Wire(wire)) = steps.last() else {
        panic!("a call: {steps:?}");
    };
    let Wired::Call { call, .. } = &wire.what else {
        panic!("a call: {wire:?}");
    };
    let after: Vec<_> = call
        .inputs
        .iter()
        .map(|input| input.from.as_ref().unwrap().after())
        .collect();
    assert_eq!(after, [None, Some(1), None, Some(2)]);
    assert_eq!(steps.len(), 3);
}
