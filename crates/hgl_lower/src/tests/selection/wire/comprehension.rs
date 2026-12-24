//! Check EXPR-17 in the enclosing graph and in the run of a single pass.

use super::{At, Operand, Output, Step, Temp, Wire, Wired, program, returned, steps};
use crate::each::{Entry, Over};

const COMPREHENSION: &str = include_str!("../../fixtures/comprehension/m.hgl");

/// EXPR-17, CTRL-7, CTRL-10: the list and its source have outer names.
/// A pass has its own names, and its tail can capture its declarations.
#[test]
fn comprehension_has_separate_source_and_entry_runs() {
    let program = program(&[("m.hgl", COMPREHENSION)]);
    let at = At::new(&program, "nested", 0);
    let run = crate::tests::value(&at.site(false, true), returned(at.body)).unwrap();
    let [
        source,
        Step::Each(each),
        Step::Wire(Wire {
            what: Wired::Call { call },
            ..
        }),
    ] = run.steps.as_slice()
    else {
        panic!("expected a source, comprehension and consumer")
    };
    assert_eq!(source.temp(), Some(Temp(0)));
    assert!(matches!(
        each.over,
        Over::Children {
            list: Ok(Operand::Temp { name: Temp(0) }),
            count: 2
        }
    ));
    assert_eq!(each.names, at.locals(&["item"]));
    let [declared, last] = each.pass.as_slice() else {
        panic!("expected the declaration and the entry")
    };
    assert!(matches!(
        declared.steps.last(),
        Some(Step::Wire(Wire { gives: Some(Output::Var(local)), .. })) if *local == at.local("saved")
    ));
    let [Step::Selection(selection)] = last.steps.as_slice() else {
        panic!("expected the temporal choice")
    };
    assert_eq!(selection.captures.inputs, at.locals(&["item", "saved"]));
    assert_eq!(last.steps[0].temp(), Some(Temp(0)));
    assert!(matches!(
        each.entry,
        Some(Entry {
            from: Operand::Temp { name: Temp(0) },
            gives: Output::Value { name: Temp(1), .. },
            count: 2,
        })
    ));
    assert!(matches!(
        call.inputs[0].from,
        Ok(Operand::Temp { name: Temp(1) })
    ));
    assert!(matches!(run.result, Operand::Temp { name: Temp(2) }));
}

/// UNIT-12, CTRL-15, EXPR-17: an ordinary switch case binds in the
/// enclosing pass, even through a second ordinary switch.
#[test]
fn tail_selection_captures_the_case_binding() {
    let source = include_str!("../../fixtures/comprehension/switch/m.hgl");
    let program = program(&[("m.hgl", source)]);
    for name in ["selected", "nested_selected"] {
        let at = At::new(&program, name, 0);
        let run = steps(&program, name);
        let [Step::Each(each)] = run.as_slice() else {
            panic!("expected a comprehension")
        };
        let [switched, last] = each.pass.as_slice() else {
            panic!("expected the ordinary switch and the entry")
        };
        assert!(matches!(switched.steps.as_slice(), [Step::Choice(_)]));
        let [Step::Selection(selection)] = last.steps.as_slice() else {
            panic!("expected the temporal choice")
        };
        assert_eq!(
            selection.captures.inputs,
            at.locals(&["item", "saved"]),
            "{name}"
        );
    }
}

/// EXPR-17, FN-3, TIME-7: a pass can wire a constant or bind a range
/// position. Zero passes still have a source and a list result.
#[test]
fn comprehension_preserves_binding_category_and_zero_extent() {
    let program = program(&[("m.hgl", COMPREHENSION)]);
    let each = |name| {
        let at = At::new(&program, name, 0);
        let mut run = crate::tests::value(&at.site(false, true), returned(at.body)).unwrap();
        let Step::Each(each) = run.steps.pop().unwrap() else {
            panic!("expected a comprehension")
        };
        each
    };
    let constants = each("constants");
    assert!(matches!(
        constants.pass[0].steps.as_slice(),
        [Step::Wire(Wire {
            what: Wired::Constant { .. },
            ..
        })]
    ));
    assert!(matches!(each("configured").over, Over::Range { .. }));
    let empty = each("none");
    assert!(matches!(
        empty.over,
        Over::Children {
            list: Ok(Operand::Temp { name: Temp(0) }),
            count: 0
        }
    ));
    assert_eq!(empty.entry.unwrap().count, 0);
}

/// EXPR-17, CTRL-1, CTRL-10: an unsized comprehension has a named
/// refusal. A choice over an ordinary condition and a block with statements
/// are steps of the run that takes what they give.
#[test]
fn a_choice_and_a_block_are_steps_of_a_run() {
    let source = include_str!("../../fixtures/comprehension/refusals/m.hgl");
    let program = program(&[("m.hgl", source)]);
    assert!(matches!(steps(&program, "entries").as_slice(),
        [Step::Wire(Wire {what: Wired::Alias {of: Err(error)}, ..})]
            if error.reason == &crate::reasons::UNSIZED_COMPOSED_LIST));
    let at = At::new(&program, "choose", 0);
    let run = crate::tests::value(&at.site(false, true), returned(at.body)).unwrap();
    assert!(matches!(run.steps.as_slice(), [Step::Choice(_)]));
    assert!(matches!(run.result, Operand::Temp { name: Temp(0) }));
    assert!(matches!(steps(&program, "wrapped").as_slice(),
        [Step::Block(_), Step::Wire(Wire {what: Wired::Call {call}, ..})]
            if matches!(call.inputs[0].from, Ok(Operand::Temp { name: Temp(0) }))));
}
