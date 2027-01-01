//! What an ordinary statement of a graph does, for a target that reads no typed tree
//! (`Evaluate::plan`, FN-3).

use hgl_diagnostics::Diagnostics;

use super::{LIMITS, PASSES, body, declaration, program};
use crate::code::{Effect, StatementKind, Step as PartStep};
use crate::selection::Step;
use crate::services::BodyId;

/// Gives `look` each statement of the graph `name` of `source`, as its plan has it. `None` is
/// a statement with no plan.
fn plans(source: &str, name: &str, look: impl Fn(&[Option<StatementKind>])) {
    let program = program(&[("m.hgl", source)]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let module = program.module_index("m").unwrap();
    let id = (module, declaration(&program.modules[module], name));
    let graph = lowered.graphs.body(BodyId::Declared(id)).expect("a graph");
    let graph = graph.as_ref().expect("a lowered graph");
    let locals = &graph.body(body(&program, "m", name)).locals;
    let mut found = Vec::new();
    for step in graph
        .graph
        .body
        .iter()
        .flat_map(|statement| &statement.steps)
    {
        let Step::Evaluate(evaluate) = step else {
            continue;
        };
        found.push(evaluate.plan(&lowered, locals).map(|(names, block)| {
            assert_eq!(names.len(), locals.len());
            let [statement] = block.statements.as_slice() else {
                panic!("one statement: {block:?}");
            };
            let plan = statement.plan.as_deref();
            plan.unwrap_or(&statement.kind).clone()
        }));
    }
    look(&found);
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
    plans(source, "graph", |found| {
        let found: Vec<_> = found.iter().map(|kind| kind.as_ref().unwrap()).collect();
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
    });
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
    let program = program(&[("m.hgl", source)]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let module = program.module_index("m").unwrap();
    let id = (module, declaration(&program.modules[module], "graph"));
    let graph = lowered.graphs.body(BodyId::Declared(id)).expect("a graph");
    let graph = graph.as_ref().expect("a lowered graph");
    let locals = &graph.body(body(&program, "m", "graph")).locals;
    let counts: Vec<_> = graph
        .graph
        .body
        .iter()
        .flat_map(|statement| &statement.steps)
        .filter_map(|step| match step {
            Step::Evaluate(evaluate) => evaluate.plan(&lowered, locals),
            _ => None,
        })
        .map(|(_, block)| block.statements.len())
        .collect();
    assert_eq!(counts, [0, 1]);
}
