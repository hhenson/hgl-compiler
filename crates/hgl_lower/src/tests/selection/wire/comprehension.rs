//! Check EXPR-17 in the enclosing graph and in the run of a single pass.

use super::{At, Operand, Output, Step, Temp, Wire, Wired, program, returned, steps};
use crate::each::{Entry, Over};
use crate::reasons;
use hgl_analyser::hir::{Callee, ExprKind, Stmt};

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
            count: Some(2),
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

/// UNIT-12, CTRL-15, EXPR-17: a read in the entry escapes a temporal
/// switch's child just like a read in a leading statement of the pass.
#[test]
fn temporal_switch_binding_cannot_escape_into_the_entry() {
    let source = r#"module m
fn tail(xs: list<i64, 2>, flag: bool, route: i64) -> list<i64, 2> =>
    [for item in xs: {
        switch route { default: let saved = item + 1 }
        if flag { saved } else { item }
    }]

fn leading(xs: list<i64, 2>, flag: bool, route: i64) -> list<i64, 2> =>
    [for item in xs: {
        switch route { default: let saved = item + 1 }
        let copy = saved
        if flag { copy } else { item }
    }]

fn nested(xs: list<i64, 2>, flag: bool, route: i64) -> list<i64, 2> =>
    [for item in xs: {
        switch route {
            default: switch route { default: let saved = item + 2 }
        }
        if flag { saved } else { item }
    }]

fn ordinary_child(xs: list<i64, 2>, flag: bool, route: i64, const inner: i64) -> list<i64, 2> =>
    [for item in xs: {
        switch route {
            default: switch inner { default: let saved = item + 2 }
        }
        if flag { saved } else { item }
    }]

fn ordinary_parent(xs: list<i64, 2>, flag: bool, route: i64, const outer: i64) -> list<i64, 2> =>
    [for item in xs: {
        switch outer {
            default: switch route { default: let saved = item + 2 }
        }
        if flag { saved } else { item }
    }]

# FN-14, RED-5: the tail reads saved only through the static combiner.
fn callback(xs: list<i64, 2>, ys: list<i64>, route: i64, const outer: i64) -> list<i64, 2> =>
    [for item in xs: {
        switch outer {
            default: switch route { default: let saved = item + 2 }
        }
        reduce(fn(acc: i64, m: i64) => acc + m + saved, ys, 0)
    }]
"#;
    let program = program(&[("m.hgl", source)]);
    for name in [
        "tail",
        "leading",
        "nested",
        "ordinary_child",
        "ordinary_parent",
        "callback",
    ] {
        let at = At::new(&program, name, 0);
        let ExprKind::ListComprehension { entry, .. } = &returned(at.body).kind else {
            panic!("expected a comprehension")
        };
        let ExprKind::Block { statements, value } = &entry.kind else {
            panic!("expected a block entry")
        };
        if name == "callback" {
            let saved = at.local("saved");
            let mut checked = false;
            value.as_ref().unwrap().walk(&mut |expr| {
                if let ExprKind::StaticCallable(callee) = &expr.kind
                    && let Callee::Anonymous(function) = callee.as_ref()
                {
                    assert!(function.captures.contains(&saved));
                    assert!(crate::selection::case_binding_reads(&[], Some(expr))(saved));
                    checked = true;
                }
            });
            assert!(checked, "the combiner must be a static anonymous callable");
        }
        let Stmt::Switch {
            at: switch,
            default,
            ..
        } = &statements[0]
        else {
            panic!("expected a switch")
        };
        let run = crate::tests::value(&at.site(false, true), returned(at.body)).unwrap();
        let [Step::Each(each)] = run.steps.as_slice() else {
            panic!("expected a comprehension")
        };
        let [switched, last] = each.pass.as_slice() else {
            panic!("expected only the switch and the entry slot")
        };
        let (switched, switch) = if matches!(name, "ordinary_parent" | "callback") {
            let Stmt::Switch { at, .. } = &default.as_ref().unwrap()[0] else {
                panic!("expected the inner switch")
            };
            let [Step::Choice(choice)] = switched.steps.as_slice() else {
                panic!("expected the outer ordinary switch")
            };
            (&choice.arms[0].body[0], at)
        } else {
            (switched, switch)
        };
        let [Step::Refused { error, .. }] = switched.steps.as_slice() else {
            panic!("expected the switch to refuse an escaping case binding in {name}")
        };
        assert_eq!(error.at, *switch);
        assert_eq!(error.reason, &reasons::CASE_BINDING);
        assert!(matches!(
            last.steps.as_slice(),
            [Step::Wire(Wire {
                what: Wired::Silent { .. },
                ..
            })]
        ));
    }
}

/// EXPR-17, CTRL-13, CTRL-15, UNIT-12: an ordinary or temporal arm that
/// refuses an escaping case binding keeps its result slot and skips its tail.
#[test]
fn a_refused_switch_leaves_a_result_slot_in_either_kind_of_arm() {
    let source = r#"module m
fn choose(xs: list<i64, 2>, PHASEflag: bool, route: i64) -> list<i64, 2> =>
    [for item in xs: if flag {
        switch route {
            default: switch route { default: let saved = item + 2 }
        }
        let copy = saved
        copy
    } else { item }]
"#;
    for phase in ["", "const "] {
        let source = source.replace("PHASE", phase);
        let program = program(&[("m.hgl", &source)]);
        let at = At::new(&program, "choose", 0);
        let run = crate::tests::value(&at.site(false, true), returned(at.body)).unwrap();
        let [Step::Each(each)] = run.steps.as_slice() else {
            panic!("expected a comprehension")
        };
        let (body, from) = match each.pass.last().unwrap().steps.as_slice() {
            [Step::Selection(selection)] => {
                let arm = &selection.branches[0];
                (&arm.body.body, &arm.sources[0])
            }
            [Step::Choice(choice)] => {
                let arm = &choice.arms[0];
                (&arm.body, arm.gives.as_ref().unwrap())
            }
            _ => panic!("expected an entry choice"),
        };
        let [switched, last] = body.as_slice() else {
            panic!("expected the refused switch and a result slot")
        };
        let [Step::Refused { error, .. }] = switched.steps.as_slice() else {
            panic!("expected the nested case binding to be refused")
        };
        assert_eq!(error.reason, &reasons::CASE_BINDING);
        assert!(!switched.ends);
        assert!(last.silent(from));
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
    assert_eq!(empty.entry.unwrap().count, Some(0));
}

/// EXPR-17, CTRL-1, CTRL-10: an unsized comprehension has the count it is
/// built with. A choice over an ordinary condition and a block with statements
/// are steps of the run that takes what they give.
#[test]
fn a_choice_and_a_block_are_steps_of_a_run() {
    let source = include_str!("../../fixtures/comprehension/refusals/m.hgl");
    let program = program(&[("m.hgl", source)]);
    assert!(matches!(steps(&program, "entries").as_slice(),
        [Step::Each(each)] if matches!(each.entry, Some(Entry { count: None, .. }))));
    let at = At::new(&program, "choose", 0);
    let run = crate::tests::value(&at.site(false, true), returned(at.body)).unwrap();
    assert!(matches!(run.steps.as_slice(), [Step::Choice(_)]));
    assert!(matches!(run.result, Operand::Temp { name: Temp(0) }));
    assert!(matches!(steps(&program, "wrapped").as_slice(),
        [Step::Block(_), Step::Wire(Wire {what: Wired::Call {call}, ..})]
            if matches!(call.inputs[0].from, Ok(Operand::Temp { name: Temp(0) }))));
}
