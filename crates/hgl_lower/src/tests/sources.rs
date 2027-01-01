//! The stages that the body of a source is cut into (SOURCE-1 to SOURCE-4).

use hgl_diagnostics::Diagnostics;

use super::{LIMITS, PASSES, program};
use crate::code::Over;
use crate::nodes::{Next, Source, Work};

/// Gives `look` the source `name` of the module `m` of `text`.
fn source<T>(text: &str, name: &str, look: impl FnOnce(&Source) -> T) -> T {
    let program = program(&[("m.hgl", text)]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let module = program.module_index("m").unwrap();
    let declarations = &program.modules[module].declarations;
    let index = declarations.iter().position(|of| of.name == name).unwrap();
    assert!(lowered.nodes.declared((module, index), None).is_empty());
    look(lowered.sources.get((module, index), None).unwrap())
}

/// The places that `next` leads to, in the order of its fields.
fn leads(next: &Next) -> Vec<usize> {
    match next {
        Next::End => vec![],
        Next::Go(stage) => vec![*stage],
        Next::Choose {
            then, otherwise, ..
        } => vec![*then, *otherwise],
        Next::Yield { then, .. } => vec![*then],
        Next::Enter { pass, .. } => vec![*pass],
        Next::Pass { body, after, .. } => vec![*body, *after],
    }
}

/// SOURCE-4, CTRL-10, CTRL-17: a stage ends at each `yield`, and around each loop and each
/// `if` with one in it. A local is held where another stage reads it.
#[test]
fn a_body_is_cut_where_it_can_wait() {
    source(
        "module m
fn counted(const n: i64, const every: duration) -> i64 {
    let first = n + 1
    let twice = first * 2
    yield every: twice
    for k in 0..<n {
        let next = k + first
        if next > 3 { yield every: next } else { return }
    }
}
",
        "counted",
        |source| {
            let paths: Vec<_> = source.stages.iter().map(|at| leads(&at.next)).collect();
            let expected: [&[usize]; 9] =
                [&[1], &[2], &[3, 8], &[4, 6], &[5], &[7], &[7], &[2], &[]];
            assert_eq!(paths, expected);
            assert_eq!(source.stages[0].code.statements.len(), 2);
            assert!(source.stages[6].code.leaves());
            assert!(matches!(
                &source.stages[1].next,
                Next::Enter {
                    nth: 0,
                    over: Over::Range { .. },
                    ..
                }
            ));
            let held: Vec<_> = source
                .held
                .iter()
                .map(|&local| &*source.node.locals[local].name)
                .collect();
            assert_eq!(held, ["first", "k", "next"]);
            assert!(source.refusal.is_none() && source.node.refusal.is_none());
            let Work::Handlers(handlers) = &source.node.work;
            assert!(handlers.is_empty());
        },
    );
}

/// SOURCE-1, SOURCE-4: the cells and the hooks are the node's, and a `while` with no
/// condition has no way out but a `return`.
#[test]
fn the_interface_of_a_source_is_a_nodes() {
    source(
        "module m
fn endless(const from: i64) -> i64 {
    state at: i64 = 0
    start { at = from }
    while {
        yield 1us: at
        at += 1
    }
    stop { let last = at }
}
",
        "endless",
        |source| {
            let node = &source.node;
            assert_eq!((node.settings.len(), node.cells.len()), (1, 1));
            assert!(node.start.is_some() && node.stop.is_some());
            assert!(node.inputs.is_empty() && source.held.is_empty());
            let paths: Vec<_> = source.stages.iter().map(|at| leads(&at.next)).collect();
            let expected: [&[usize]; 4] = [&[1], &[2], &[1], &[]];
            assert_eq!(paths, expected);
        },
    );
}
