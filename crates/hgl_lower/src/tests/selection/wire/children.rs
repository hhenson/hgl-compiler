//! Inspect the flat graph runs for child reads, construction and rebinding.

use super::{At, Operand, Output, Statement, Step, Temp, Wire, Wired, program, steps, wire};
use crate::wire::{Follow, Parts, Selector};

const CHILDREN: &str = include_str!("../../fixtures/children/m.hgl");

fn child(step: &Step) -> (&Operand, &Selector) {
    let Step::Wire(Wire {
        what: Wired::Child { of: Ok(of), by, .. },
        ..
    }) = step
    else {
        panic!("expected a child")
    };
    (of, by)
}

/// EXPR-7, EXPR-9, FN-3: each occurrence has its own producer. The list
/// takes the selected members and the constant in written order.
#[test]
fn list_entries_consume_their_producers_once() {
    let program = program(&[("m.hgl", CHILDREN)]);
    let run = steps(&program, "parts");
    let [
        start,
        field,
        constant,
        position,
        Step::Wire(Wire {
            what: Wired::Made { parts, .. },
            ..
        }),
    ] = run.as_slice()
    else {
        panic!("expected the list after its four producers")
    };
    assert!(matches!(
        child(start),
        (Operand::Local { .. }, Selector::Member { index: 0, .. })
    ));
    assert!(matches!(
        child(field),
        (
            Operand::Temp { name: Temp(0) },
            Selector::Member { index: 1, .. }
        )
    ));
    assert!(matches!(
        constant,
        Step::Wire(Wire {
            what: Wired::Constant { .. },
            ..
        })
    ));
    assert!(matches!(
        child(position),
        (Operand::Local { .. }, Selector::Member { index: 1, .. })
    ));
    let Parts::Entries(entries) = &**parts else {
        panic!("list entries")
    };
    assert!(matches!(
        entries.as_slice(),
        [
            Ok(Operand::Temp { name: Temp(1) }),
            Ok(Operand::Temp { name: Temp(2) }),
            Ok(Operand::Temp { name: Temp(3) }),
        ]
    ));
}

/// EXPR-15, CTRL-14: replace the inner member, then the outer member.
/// Only the root is rebound, after all reads of its old connection.
#[test]
fn replacement_builds_from_the_inside_out() {
    let program = program(&[("m.hgl", CHILDREN)]);
    let at = At::new(&program, "move_y", 1);
    let statement = wire::statement(&at.site(false, true), &at.body.statements[1], false).unwrap();
    let Some(Statement::Steps(run)) = statement else {
        panic!("assignment")
    };
    let [start, Step::Wire(inner), Step::Wire(outer)] = run.as_slice() else {
        panic!("replacement steps")
    };
    let root = at.local("moved");
    assert!(
        matches!(child(start), (Operand::Local { local }, Selector::Member { index: 0, .. }) if *local == root)
    );
    let Wired::Made { parts, .. } = &inner.what else {
        panic!("inner")
    };
    assert!(matches!(&**parts, Parts::Replaced {
        member: Ok((Operand::Temp { name: Temp(0) }, 1)), part: Ok(Operand::Local { local }),
    } if *local == at.local("y")));
    let Wired::Made { parts, .. } = &outer.what else {
        panic!("outer")
    };
    assert!(matches!(&**parts, Parts::Replaced {
        member: Ok((Operand::Local { local }, 0)), part: Ok(Operand::Temp { name: Temp(1) }),
    } if *local == root));
    assert_eq!(outer.gives, Some(Output::Var(root)));
}

/// EXPR-2, TIME-9, TIME-10: a live index follows the parent and the
/// index calls. Their evaluation order is fixed before emission.
#[test]
fn a_live_index_takes_two_connections_in_order() {
    let program = program(&[("m.hgl", CHILDREN)]);
    let run = steps(&program, "live");
    let [Step::Wire(parent), Step::Wire(index), selection] = run.as_slice() else {
        panic!("parent, index and child")
    };
    assert!(matches!(parent.what, Wired::Call { .. }));
    assert!(matches!(index.what, Wired::Call { .. }));
    assert!(matches!(
        selection,
        Step::Wire(Wire {
            sequenced: true,
            ..
        })
    ));
    assert!(matches!(
        child(selection),
        (
            Operand::Temp { name: Temp(0) },
            Selector::Followed {
                by: Follow::Position,
                key: Ok(Operand::Temp { name: Temp(1) }),
                ..
            }
        )
    ));
}

/// EXPR-7, GEN-21, TIME-10, FN-16: only positions settled at composition
/// are direct. A dictionary key always follows the entry's designation.
#[test]
fn positions_and_keys_have_distinct_selection_rules() {
    let program = program(&[("m.hgl", CHILDREN)]);
    for name in ["fixed", "direct"] {
        let run = steps(&program, name);
        assert_eq!(run.len(), 1);
        assert!(matches!(child(&run[0]).1, Selector::At(_)));
    }
    for name in ["last", "unknown", "entry"] {
        let run = steps(&program, name);
        let [
            Step::Wire(Wire {
                what: Wired::Constant { .. },
                ..
            }),
            selection,
        ] = run.as_slice()
        else {
            panic!("{name} needs a constant first")
        };
        let Selector::Followed {
            by,
            key: Ok(Operand::Temp { name: Temp(0) }),
            ..
        } = child(selection).1
        else {
            panic!("expected a followed child")
        };
        assert!(matches!(
            (name, by),
            ("entry", Follow::Key) | ("last" | "unknown", Follow::Offset(_))
        ));
    }
    let run = steps(&program, "current");
    assert_eq!(run.len(), 1);
    assert!(matches!(
        child(&run[0]).1,
        Selector::Followed {
            by: Follow::Key,
            key: Ok(Operand::Local { .. }),
            ..
        }
    ));
}

/// EXPR-2, CTRL-14: a later list entry can capture the connection bound
/// on both paths of an earlier entry.
#[test]
fn list_entries_share_definite_bindings() {
    let program = program(&[("m.hgl", CHILDREN)]);
    let at = At::new(&program, "bind", 1);
    let statement = wire::statement(&at.site(false, true), &at.body.statements[1], false).unwrap();
    let Some(Statement::Steps(run)) = statement else {
        panic!("return")
    };
    let [
        Step::Selection(first),
        Step::Selection(second),
        Step::Wire(list),
    ] = run.as_slice()
    else {
        panic!("expected two selections and a list")
    };
    let x = at.local("x");
    assert!(first.gives.contains(&Output::Var(x)));
    assert!(second.captures.inputs.contains(&x));
    assert!(list.sequenced);
}
