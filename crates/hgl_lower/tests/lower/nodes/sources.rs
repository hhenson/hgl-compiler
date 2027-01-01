//! The stages that the body of a source is cut into (SOURCE-1 to SOURCE-4).

use hgl_analyser::hir::Publication;
use hgl_diagnostics::Diagnostics;

use crate::{LIMITS, PASSES, program};
use hgl_lower::code::Over;
use hgl_lower::nodes::{Moment, Next, Node, Stages, Work};

/// Gives `look` the source `name` of the module `m` of `text`, with its body.
fn source<T>(text: &str, name: &str, look: impl FnOnce(&Node, &Stages) -> T) -> T {
    let program = program(&[("m.hgl", text)]);
    let lowered = hgl_lower::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let module = program.module_index("m").unwrap();
    let declarations = &program.modules[module].declarations;
    let index = declarations.iter().position(|of| of.name == name).unwrap();
    let [node] = lowered.nodes.declared((module, index), None) else {
        panic!("one node");
    };
    let Work::Source(body) = &node.work else {
        panic!("a source");
    };
    look(node, body)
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
        |node, source| {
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
                .map(|&local| &*node.locals[local].name)
                .collect();
            assert_eq!(held, ["first", "k", "next"]);
            assert!(source.refusal.is_none() && node.refusal.is_none());
            let Next::Yield {
                moment,
                publication,
                ..
            } = &source.stages[0].next
            else {
                panic!("a yield");
            };
            assert_eq!((*moment, *publication), (Moment::After, Publication::Whole));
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
        |node, source| {
            assert_eq!((node.settings.len(), node.cells.len()), (1, 1));
            assert!(node.start.is_some() && node.stop.is_some());
            assert!(node.inputs.is_empty() && source.held.is_empty());
            let paths: Vec<_> = source.stages.iter().map(|at| leads(&at.next)).collect();
            let expected: [&[usize]; 4] = [&[1], &[2], &[1], &[]];
            assert_eq!(paths, expected);
        },
    );
}

/// SOURCE-2, TIME-7, CTRL-17: lowering says what a time counts from, whether a change is a
/// delta, and that a loop can read a `let` in place. A `state` can change under the loop.
#[test]
fn a_yield_and_a_loop_are_decided_once() {
    let text = "module m
fn changes(const t: datetime) -> dict<i64, i64> {
    yield t: {1: 2}
    yield 1us: delta<dict<i64, i64>>(updated: {2: 3})
}
fn kept() -> i64 {
    let xs = [1, 2]
    for x in xs { yield 1us: x }
}
fn written() -> i64 {
    state xs: list<i64> = [1, 2]
    for x in xs { yield 1us: x }
}
";
    source(text, "changes", |_, body| {
        let made: Vec<_> = body
            .stages
            .iter()
            .filter_map(|stage| match &stage.next {
                Next::Yield {
                    moment,
                    publication,
                    ..
                } => Some((*moment, *publication)),
                _ => None,
            })
            .collect();
        let expected = [
            (Moment::At, Publication::Whole),
            (Moment::After, Publication::Delta),
        ];
        assert_eq!(made, expected);
    });
    for (name, kept) in [("kept", true), ("written", false)] {
        source(text, name, |_, body| {
            let Next::Enter { in_place, .. } = &body.stages[0].next else {
                panic!("a loop");
            };
            assert_eq!(in_place.is_some(), kept, "{name}");
            assert!(in_place.is_none_or(|local| body.held.contains(&local)));
        });
    }
}
