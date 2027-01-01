//! Inspect the flat graph runs for child reads, construction and rebinding.

use super::{At, Operand, Output, Step, Temp, Wire, Wired, lifted, program, returned, steps, wire};
use crate::wire::{Follow, Parts, Position, Selector};
use crate::work::{Work, counted};
use hgl_analyser::Type;
use hgl_analyser::hir::{ExprKind, Value};

const CHILDREN: &str = include_str!("../../fixtures/children/m.hgl");
const MADE: &str = include_str!("../../fixtures/made/m.hgl");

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

/// GEN-21e.2, IDX-7, EXPR-15: evaluate the RHS first. Each read uses
/// the previous parent and each write reuses the exact parent it read.
#[test]
fn replacement_saves_each_parent_before_writing_back() {
    let program = program(&[("m.hgl", CHILDREN)]);
    let at = At::new(&program, "move_start", 1);
    let run = at.lower(1).steps;
    let [Step::Wire(rhs), Step::Wire(update)] = run.as_slice() else {
        panic!("expected the RHS and one saved path")
    };
    assert!(matches!(rhs.what, Wired::Call { .. }));
    let Wired::Made { parts, .. } = &update.what else {
        panic!("replacement")
    };
    let Parts::Replaced {
        place: Ok(place),
        part: Ok(Operand::Temp { name: Temp(0) }),
    } = &**parts
    else {
        panic!("the RHS supplies the replacement")
    };
    let root = at.local("current");
    assert!(matches!(place.root, Operand::Local { local } if local == root));
    assert_eq!(update.gives, Some(Output::Var(root)));

    let mut reads = Vec::new();
    let mut writes = Vec::new();
    let positions = place.positions().map(|position| match position {
        Position::Member(index) => *index,
        Position::Payload | Position::At(_) | Position::Indexed { .. } => {
            panic!("a field of a struct")
        }
    });
    let result = place.rebuild(
        "drawing",
        positions.collect(),
        "rhs",
        |parent, index, _| {
            reads.push((*parent, *index));
            match *parent {
                "drawing" => Some("segment"),
                "segment" => Some("start"),
                _ => None,
            }
        },
        |parent, index, part| {
            writes.push((parent, index, part));
            match parent {
                "start" => "new start",
                "segment" => "new segment",
                "drawing" => "new drawing",
                _ => panic!("unexpected parent"),
            }
        },
    );
    assert_eq!(reads, [("drawing", 1), ("segment", 0)]);
    assert_eq!(
        writes,
        [
            ("start", 0, "rhs"),
            ("segment", 0, "new start"),
            ("drawing", 1, "new segment"),
        ]
    );
    assert_eq!(result, Some("new drawing"));
}

/// NUM-1, NUM-2, GEN-21: negating the minimum i64 must reach the
/// checked runtime operation even in a compiler with overflow checks.
#[test]
fn overflowing_negation_is_not_folded_to_a_position() {
    let program = program(&[(
        "m.hgl",
        "module m
const minimum: i64 = -9223372036854775808
fn select(xs: list<i64>) -> i64 => xs[-minimum]
fn reversed(xs: list<i64>) -> i64 => getitem_<list<i64>>(key: -minimum, container: xs)
",
    )]);
    let run = steps(&program, "select");
    // EXPR-2: the key written first is evaluated before the parent.
    let reversed = steps(&program, "reversed");
    let [Step::Block(block)] = reversed.as_slice() else {
        panic!("a checked key before its parent")
    };
    let [binding, read] = block.body.as_slice() else {
        panic!("a binding followed by a read")
    };
    assert!(matches!(binding.steps.as_slice(), [Step::Evaluate(_)]));
    for steps in [run.as_slice(), read.steps.as_slice()] {
        let [Step::Wire(key), selection] = steps else {
            panic!("offset selection")
        };
        assert!(matches!(
            key.what,
            Wired::Constant {
                value: Operand::Value { .. },
                ..
            }
        ));
        assert!(matches!(
            child(selection).1,
            Selector::Followed {
                by: Follow::Offset(_),
                key: Ok(Operand::Temp { name: Temp(0) }),
                ..
            }
        ));
    }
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
        assert!(matches!(child(&run[0]).1, Selector::At { .. }));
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
            source,
            ..
        } = child(selection).1
        else {
            panic!("expected a followed child")
        };
        assert!(matches!(
            (name, by),
            ("entry", Follow::Key(_)) | ("last" | "unknown", Follow::Offset(_))
        ));
        use crate::wire::shape::IndexSource;
        assert_eq!(
            *source,
            match name {
                "entry" => IndexSource::Fixed,
                "last" => IndexSource::Moving,
                _ => IndexSource::AtBuild,
            }
        );
    }
    let run = steps(&program, "current");
    assert_eq!(run.len(), 1);
    assert!(matches!(
        child(&run[0]).1,
        Selector::Followed {
            by: Follow::Key(_),
            key: Ok(Operand::Local { .. }),
            ..
        }
    ));
}

/// GEN-21a.2, TYPE-3: a key given as an atomic is followed in that form. An
/// atomic of a child struct is first converted to one of the key struct.
#[test]
fn an_atomic_key_is_followed_in_its_own_form() {
    let program = program(&[(
        "m.hgl",
        r#"module m
abstract struct Named { name: str }
struct Share : Named {}
struct Key { n: i64 }
fn same(d: dict<Key, i64>, k: atomic<Key>) -> i64 => d[k]
fn child(d: dict<Named, i64>, k: atomic<Share>) -> i64 => d[k]
"#,
    )]);
    let same = steps(&program, "same");
    assert_eq!(same.len(), 1);
    assert!(matches!(
        child(&same[0]).1,
        Selector::Followed {
            by: Follow::Key(Type::Atomic(_)),
            key: Ok(Operand::Local { .. }),
            ..
        }
    ));
    let widened = steps(&program, "child");
    let [
        Step::Wire(Wire {
            what: Wired::View { ty: view, .. },
            ..
        }),
        selection,
    ] = widened.as_slice()
    else {
        panic!("expected the converted key before the child")
    };
    let Selector::Followed {
        by: Follow::Key(form),
        key: Ok(Operand::Temp { name: Temp(0) }),
        ..
    } = child(selection).1
    else {
        panic!("expected a followed child")
    };
    assert!(matches!(form, Type::Atomic(_)));
    assert_eq!(form, view);
}

/// IDX-6, GEN-19d, GEN-21a, EXPR-2: a known nonnegative position,
/// including checked negation, selects one child in either argument order.
#[test]
fn written_constant_indices_select_direct_children() {
    for (zero, key, expected) in [
        ("0", "ZERO", 0),
        ("0", "-ZERO", 0),
        ("0", "-NEGATIVE", 1),
        ("1 - 1", "ZERO", 0),
        ("1 - 1", "-ZERO", 0),
        ("0", "1 - 1", 0),
    ] {
        let source = format!(
            "module m
const ZERO: i64 = {zero}
const NEGATIVE: i64 = -1
fn brackets(xs: list<i64>) -> i64 => xs[{key}]
fn first(xs: list<i64>) -> i64 => getitem_<list<i64>>(container: xs, key: {key})
fn reversed(xs: list<i64>) -> i64 => getitem_<list<i64>>(key: {key}, container: xs)
"
        );
        let program = program(&[("m.hgl", &source)]);
        for name in ["brackets", "first", "reversed"] {
            let run = steps(&program, name);
            let [step] = run.as_slice() else {
                panic!("{name} with {key} and ZERO = {zero}: {run:?}");
            };
            let Selector::At { index, .. } = child(step).1 else {
                panic!("expected direct selection for {name} with {key}: {step:?}");
            };
            assert!(
                matches!(index.value.kind, ExprKind::Literal(Value::Int(n)) if n == expected),
                "{name} with {key}: {index:?}"
            );
        }
    }
}

/// EXPR-7, TYPE-9 (#1404): a position of an atomic tuple and an ordinary index
/// into an atomic list, whose list has no children to follow, are each a child
/// of the one endpoint. A live index into such a list is not lowered.
#[test]
fn a_position_of_an_atomic_is_a_child_of_its_one_endpoint() {
    let program = program(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Book { sizes: atomic<list<i64, 2>>? }\n",
            "fn size(book: Book) -> i64 => book.sizes[1]\n",
            "fn price(pair: atomic<tuple<i64, str>>) -> i64 => pair[0]\n",
            "fn first(xs: atomic<list<i64, 2>>) -> i64 => xs[0]\n",
            "fn last(xs: atomic<list<i64>>) -> i64 => xs[-1]\n",
            "fn live(xs: atomic<list<i64>>, i: i64) -> i64 => xs[i]\n",
        ),
    )]);
    let run = steps(&program, "price");
    assert_eq!(run.len(), 1);
    assert!(matches!(
        child(&run[0]).1,
        Selector::Member { index: 0, .. }
    ));
    for name in ["first", "last"] {
        let run = steps(&program, name);
        assert_eq!(run.len(), 1, "{name}");
        assert!(matches!(child(&run[0]).1, Selector::At { .. }), "{name}");
    }
    // TYPE-14: the field may be omitted. Its published type is atomic.
    let run = steps(&program, "size");
    assert!(matches!(
        run.as_slice(),
        [_, Step::Wire(Wire {
            what: Wired::Child { parent: hgl_analyser::Type::Atomic(_), by, .. }, ..
        })] if matches!(**by, Selector::At { .. })
    ));
    let at = At::new(&program, "live", 0);
    let lowered = crate::tests::value(&at.site(false, true), returned(at.body));
    assert!(lowered.is_err());
}

/// EXPR-7, TYPE-9, GEN-21b.2 (#4514): an entry of an atomic dictionary and a
/// plain part of one are each one read of the whole. The read ends at a part
/// that is an atomic, whose own field is read of its connection.
#[test]
fn an_entry_of_an_atomic_dictionary_is_read_with_its_path() {
    let program = program(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Tag { id: str }\n",
            "struct Inner { sizes: tuple<i64, str> }\n",
            "struct Leg { qty: f64\n inner: Inner\n of: atomic<Tag> }\n",
            "fn entry(book: atomic<dict<str, i64>>) -> i64 => book[\"a\"]\n",
            "fn live(book: atomic<dict<str, i64>>, key: str) -> i64 => book[key]\n",
            "fn qty(legs: atomic<dict<str, Leg>>, key: str) -> f64 => legs[key].qty\n",
            "fn deep(legs: atomic<dict<str, Leg>>, key: str) -> str => legs[key].inner.sizes[1]\n",
            "fn tag(legs: atomic<dict<str, Leg>>, key: str) -> str => legs[key].of.id\n",
        ),
    )]);
    let path = |step: &Step| match child(step).1 {
        Selector::Entry {
            key: Ok(_), path, ..
        } => path.clone(),
        other => panic!("expected an entry: {other:?}"),
    };
    // FN-3: a constant key is a connection that a step of its own makes.
    let run = steps(&program, "entry");
    assert_eq!(run.len(), 2);
    assert!(path(&run[1]).is_empty());
    for (name, expected) in [
        ("live", &[] as &[usize]),
        ("qty", &[0]),
        ("deep", &[1, 0, 1]),
    ] {
        let run = steps(&program, name);
        assert_eq!(run.len(), 1, "{name}");
        assert_eq!(path(&run[0]), expected, "{name}");
    }
    let run = steps(&program, "tag");
    assert_eq!(run.len(), 2);
    assert_eq!(path(&run[0]), [2]);
    assert!(matches!(
        child(&run[1]).1,
        Selector::Member { index: 0, .. }
    ));
}

/// EXPR-2, CTRL-14: a later list entry can capture the connection bound
/// on both paths of an earlier entry.
#[test]
fn list_entries_share_definite_bindings() {
    let program = program(&[("m.hgl", CHILDREN)]);
    let at = At::new(&program, "bind", 1);
    let run = at.lower(1).steps;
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

/// GEN-21e.3, EXPR-18, Core IDX-7: the leaf and the writeback use the
/// same parents even when a temporal selection rebinds the tuple.
#[test]
fn compound_assignment_keeps_the_left_parents_across_a_rebinding() {
    let program = program(&[("m.hgl", CHILDREN)]);
    let at = At::new(&program, "shift", 1);
    let run = at.lower(1).steps;
    let root = at.local("next");
    let [
        tuple,
        line,
        point,
        Step::Selection(rhs),
        Step::Wire(add),
        Step::Wire(update),
    ] = run.as_slice()
    else {
        panic!("only three reads in the entire compound assignment")
    };
    let mut saved = wire::SavedParents::default();
    for (step, parent, index) in [
        (tuple, "original", 1),
        (line, "line", 0),
        (point, "point", 1),
    ] {
        let (
            of,
            Selector::Member {
                index: member,
                save_parent: true,
                ..
            },
        ) = child(step)
        else {
            panic!("each left-side read must save its parent")
        };
        match parent {
            "original" => assert!(matches!(of, Operand::Local { local } if *local == root)),
            "line" => assert!(matches!(of, Operand::Temp { name: Temp(0) })),
            _ => assert!(matches!(of, Operand::Temp { name: Temp(1) })),
        }
        assert_eq!(*member, index);
        saved.save(parent, *member);
    }
    assert!(rhs.gives.contains(&Output::Var(root)));
    let Wired::Lifted { lifted } = &add.what else {
        panic!("the binary operation")
    };
    assert!(matches!(
        lifted.call.inputs[0].from,
        Ok(Operand::Temp { name: Temp(2) })
    ));
    assert!(matches!(
        lifted.call.inputs[1].from,
        Ok(Operand::Temp { name: Temp(3) })
    ));
    let Wired::Made { parts, .. } = &update.what else {
        panic!("writeback")
    };
    let Parts::Compound {
        parents,
        part: Ok(Operand::Temp { name: Temp(4) }),
    } = &**parts
    else {
        panic!("only the binary result and saved parents supply the writeback")
    };
    let mut writes = Vec::new();
    let result = saved.write_back(parents.len(), "sum", |parent, index, part| {
        writes.push((parent, index, part));
        parent
    });
    assert_eq!(
        writes,
        [
            ("point", 1, "sum"),
            ("line", 0, "point"),
            ("original", 1, "line")
        ]
    );
    assert_eq!(result, Some("original"));
    assert_eq!(update.gives, Some(Output::Var(root)));
}

/// The members of the connection that `step` makes: the position of each
/// with the temporary it is.
fn members(step: &Step) -> Vec<(usize, Option<u32>)> {
    let Step::Wire(Wire {
        what: Wired::Made { parts, .. },
        ..
    }) = step
    else {
        panic!("a made connection")
    };
    let Parts::Members(members) = &**parts else {
        panic!("members")
    };
    members
        .iter()
        .map(|member| match &member.from {
            Ok(Operand::Temp { name }) => (member.index, Some(name.0)),
            Ok(Operand::Local { .. }) => (member.index, None),
            _ => panic!("the member's connection"),
        })
        .collect()
}

/// TYPE-5, EXPR-2, UNIT-8: fields are taken in written order, then what is
/// left out: the constant of a default, or a child that is never valid. A
/// `null` written for a `T?` is a constant.
#[test]
fn a_constructor_is_a_connection_of_its_fields() {
    let program = program(&[("m.hgl", MADE)]);
    let run = steps(&program, "swapped");
    let [
        Step::Wire(Wire {
            what: Wired::Constant { .. },
            ..
        }),
        Step::Wire(Wire {
            what: Wired::Constant { .. },
            ..
        }),
        Step::Wire(Wire {
            what: Wired::Silent { .. },
            ..
        }),
        quote,
    ] = run.as_slice()
    else {
        panic!("the constant written, the default and the silent child: {run:#?}")
    };
    assert_eq!(
        members(quote),
        [(1, None), (0, Some(0)), (2, Some(1)), (3, Some(2))]
    );
    let run = steps(&program, "nulled");
    assert!(matches!(
        &run[0],
        Step::Wire(Wire {
            what: Wired::Constant { .. },
            ..
        })
    ));
    // `note` is written, and `venue` left out.
    let made = members(run.last().unwrap());
    assert_eq!(made, [(0, None), (1, None), (3, Some(0)), (2, Some(1))]);
    let run = steps(&program, "pair");
    assert_eq!(members(&run[0]), [(0, None), (1, None)]);
}

/// EXPR-9: a dictionary with ordinary keys holds the connection written for
/// each of them, a constant among them.
#[test]
fn a_dictionary_with_ordinary_keys_is_a_connection_of_its_values() {
    let program = program(&[("m.hgl", MADE)]);
    let run = steps(&program, "keyed");
    let [Step::Wire(_), Step::Wire(made)] = run.as_slice() else {
        panic!("the constant and the dictionary")
    };
    let Wired::Made { parts, .. } = &made.what else {
        panic!("a made connection")
    };
    assert!(matches!(
        &**parts,
        Parts::Keyed(entries) if matches!(entries.as_slice(), [
            (_, Ok(Operand::Local { .. })),
            (_, Ok(Operand::Temp { name: Temp(0) })),
        ])
    ));
}

/// EXPR-15, GEN-21e: an ordinary index into a fixed list is a place, kept by
/// the assignment for its write. A compound one saves the list it reads.
#[test]
fn an_element_of_a_fixed_list_is_a_place() {
    let program = program(&[("m.hgl", MADE)]);
    let at = At::new(&program, "element", 1);
    let run = at.lower(1).steps;
    let Some(Step::Wire(update)) = run.last() else {
        panic!("the replacement")
    };
    let Wired::Made { parts, .. } = &update.what else {
        panic!("a made connection")
    };
    let Parts::Replaced {
        place: Ok(place), ..
    } = &**parts
    else {
        panic!("a replaced element")
    };
    assert!(place.path.is_empty() && matches!(place.member, Position::At(_)));
    let at = At::new(&program, "added", 1);
    let run = at.lower(1).steps;
    assert!(run.iter().any(|step| matches!(
        step,
        Step::Wire(Wire { what: Wired::Child { by, .. }, .. })
            if matches!(**by, Selector::At { save_parent: true, .. })
    )));
}

/// TYPE-7, EXPR-33, FN-11: an enum's constructor, a set with a connection and
/// a dictionary with a connected key are each a lifted call of its parts. A
/// value known when the graph is built configures the node, and a literal is
/// written in it. A pair is two parts, and a nullable one falls back to null.
#[test]
fn a_form_of_a_connection_is_a_lifted_call_of_its_parts() {
    let program = program(&[("m.hgl", MADE)]);
    let admits = |name: &str| {
        let run = steps(&program, name);
        let lifted = lifted(&run);
        lifted
            .admits
            .iter()
            .map(|part| part.as_ref().map(|part| part.fallback.is_some()))
            .collect::<Vec<_>>()
    };
    assert_eq!(admits("side"), [Some(false)]);
    assert_eq!(admits("members"), [Some(false), None]);
    assert_eq!(admits("named"), [Some(false), Some(true)]);
}

/// EXPR-7: lowering consumes the position the analyser resolved.
#[test]
fn a_negative_tuple_index_selects_the_canonical_member() {
    let program = program(&[(
        "m.hgl",
        "module m\nfn tail(pair: tuple<str, i64>) -> i64 => pair[-1]\n",
    )]);
    let run = steps(&program, "tail");
    assert!(matches!(
        child(&run[0]).1,
        Selector::Member { index: 1, .. }
    ));
}

/// TYPE-5: whether a field is left out is asked of each field once, and those
/// written stay in the order written.
#[test]
fn a_constructor_looks_at_each_field_once() {
    for count in [32, 64] {
        let fields: String = (0..count)
            .map(|index| format!("    f{index}: f64\n"))
            .collect();
        let written: Vec<String> = (0..count)
            .rev()
            .map(|index| format!("f{index}: x"))
            .collect();
        let source = format!(
            "module m\nstruct Wide {{\n{fields}}}\nfn made(x: f64) -> Wide => Wide({})\n",
            written.join(", ")
        );
        let program = program(&[("m.hgl", &source)]);
        let (run, looked) = counted(Work::FieldLookup, || steps(&program, "made"));
        assert_eq!(looked, count);
        let expected: Vec<_> = (0..count).rev().map(|index| (index, None)).collect();
        assert_eq!(members(run.last().unwrap()), expected);
    }
}

/// GEN-21a, FN-6: an element of an element of a `str` is a lifted call of a
/// lifted call. The base of each is wired where it stands, and not copied for
/// each call around it.
#[test]
fn nested_elements_are_not_copied() {
    let copies = [8, 16].map(|depth| {
        let source = format!(
            "module m\nfn letter(word: str) -> str => word{}\n",
            "[0]".repeat(depth)
        );
        let program = program(&[("m.hgl", &source)]);
        let word = At::new(&program, "letter", 0).local("word");
        let (run, copies) = counted(Work::CopiedArgument, || steps(&program, "letter"));
        assert_eq!(run.len(), depth);
        for (index, step) in run.iter().enumerate() {
            let Step::Wire(Wire {
                what: Wired::Lifted { lifted },
                ..
            }) = step
            else {
                panic!("a lifted call: {step:?}")
            };
            let [input] = lifted.call.inputs.as_slice() else {
                panic!("the base alone is connected: {lifted:?}")
            };
            match (index, &input.from) {
                (0, Ok(Operand::Local { local })) => assert_eq!(*local, word),
                (_, Ok(Operand::Temp { name })) => assert_eq!(name.0 as usize + 1, index),
                (_, other) => panic!("{index}: {other:?}"),
            }
        }
        copies
    });
    assert!(copies[1] <= 2 * copies[0], "{copies:?}");
}

/// EXPR-7, GEN-21: a chain of constants that every index names is read once.
/// Analysis writes an index as its number, so the chain is put back in the
/// typed tree. Each entry selects from its own parent, in written order.
#[test]
fn a_constant_that_many_indices_name_is_read_once() {
    use crate::tests::declaration;
    use hgl_analyser::Scalar;
    use hgl_analyser::hir::{NodeMut, walk_statement_nodes_mut};

    for (first, count) in [("0", 32), ("0", 64), ("-1", 32), ("-1", 64)] {
        let constants: String = (0..count)
            .map(|index| format!("const K{index}: i64 = {first}\n"))
            .collect();
        let entries: Vec<String> = (0..count)
            .map(|index| format!("p[{}][0]", index % 2))
            .collect();
        let source = format!(
            "module m\n{constants}fn read(p: tuple<list<i64>, list<i64>>) -> list<i64, {count}> => \
             [{}]\n",
            entries.join(", ")
        );
        let mut program = program(&[("m.hgl", &source)]);
        let module = program.module_index("m").expect("module m");
        let unit = &mut program.modules[module];
        let places: Vec<usize> = (0..count)
            .map(|index| declaration(unit, &format!("K{index}")))
            .collect();
        let named = |index: usize| ExprKind::Constant {
            module,
            declaration: places[index],
        };
        for index in 1..count {
            let constant = unit.constants[places[index]].as_mut().expect("a constant");
            constant.value.kind = named(index - 1);
        }
        let read = declaration(unit, "read");
        let body = unit.bodies[read].as_mut().expect("the body of read");
        let mut indices = 0;
        walk_statement_nodes_mut(&mut body.statements, &mut |node| {
            if let NodeMut::Expression(value) = node
                && value.ty == Type::Scalar(Scalar::I64)
                && let ExprKind::Index { index, .. } = &mut value.kind
            {
                index.kind = named(count - 1);
                indices += 1;
            }
        });
        assert_eq!(indices, count);

        let (run, constants) = counted(Work::IndexConstant, || steps(&program, "read"));
        assert_eq!(constants, count);
        let children: Vec<(usize, &Operand, &Selector)> = run
            .iter()
            .enumerate()
            .filter(|(_, step)| {
                matches!(
                    step,
                    Step::Wire(Wire {
                        what: Wired::Child { .. },
                        ..
                    })
                )
            })
            .map(|(at, step)| {
                let (of, by) = child(step);
                (at, of, by)
            })
            .collect();
        assert_eq!(children.len(), 2 * count);
        let mut selected = Vec::new();
        for (entry, pair) in children.chunks(2).enumerate() {
            let [(parent, _, member), (at, of, by)] = pair else {
                panic!("a parent and its element")
            };
            assert!(
                matches!(member, Selector::Member { index, .. } if *index == entry % 2),
                "{entry}: {member:?}"
            );
            assert!(
                matches!(of, Operand::Temp { name } if name.0 as usize == *parent),
                "{entry}: {of:?}"
            );
            assert!(
                match by {
                    Selector::At { .. } => first == "0",
                    Selector::Followed {
                        by: Follow::Offset(_),
                        ..
                    } => first == "-1",
                    _ => false,
                },
                "{entry} at {first}: {by:?}"
            );
            selected.push(*at);
        }
        let Some(Step::Wire(Wire {
            what: Wired::Made { parts, .. },
            ..
        })) = run.last()
        else {
            panic!("the list last")
        };
        let Parts::Entries(entries) = &**parts else {
            panic!("the entries of a list")
        };
        let taken: Vec<usize> = entries
            .iter()
            .map(|entry| match entry {
                Ok(Operand::Temp { name }) => name.0 as usize,
                other => panic!("an element: {other:?}"),
            })
            .collect();
        assert_eq!(taken, selected);
    }
}
