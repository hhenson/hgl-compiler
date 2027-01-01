//! Check EXPR-17 in the enclosing graph and in the run of a single pass.

use std::collections::HashSet;
use std::fmt::Write;

use super::{At, Operand, Output, Step, Temp, Wire, Wired, program, returned, steps};
use crate::each::{Entry, Over};
use crate::reasons;
use crate::work::{Work, counted, lowered_statements};
use hgl_analyser::hir::{Callee, ExprKind, Node, Stmt, walk_statement_nodes};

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
    let source = include_str!("../../../../../hgl_cli/tests/hgraph/fixtures/elements/m.hgl");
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
        let ExprKind::Block {
            statements, value, ..
        } = &entry.kind
        else {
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
                    assert!(crate::selection::case_binding_reads(&[], Some(expr))(
                        0, saved
                    ));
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

/// EXPR-17, UNIT-12, CTRL-13/15: an ordinary arm's synthetic return
/// still reads the case binding after the enclosing ordinary switch.
#[test]
fn a_synthetic_return_cannot_read_a_temporal_case_binding() {
    let source = r#"module m
fn choose(xs: list<i64, 2>, PHASEroute: i64, const outer: i64, const flag: bool) -> list<i64, 2> =>
    [for item in xs: if flag {
        switch outer {
            default: switch route { default: let saved = outer + 2 }
        }
        saved
    } else { 0 }]
"#;
    for phase in ["", "const "] {
        let source = source.replace("PHASE", phase);
        let program = program(&[("m.hgl", &source)]);
        let at = At::new(&program, "choose", 0);
        let entry = returned(at.body);
        let ExprKind::ListComprehension { entry: body, .. } = &entry.kind else {
            panic!("expected a comprehension")
        };
        let ExprKind::If { then, .. } = &body.kind else {
            panic!("expected an ordinary condition")
        };
        let [
            Stmt::Switch {
                default: Some(case),
                ..
            },
        ] = crate::graphs::parts(then).0
        else {
            panic!("expected the enclosing switch")
        };
        let [Stmt::Switch { at: switch, .. }] = case.as_slice() else {
            panic!("expected the inner switch")
        };
        let run = crate::tests::value(&at.site(false, true), entry).unwrap();
        let [Step::Each(each)] = run.steps.as_slice() else {
            panic!("expected a comprehension")
        };
        let [
            Step::Wire(Wire {
                what:
                    Wired::Constant {
                        value: Operand::Value { value },
                        ..
                    },
                ..
            }),
        ] = each.pass[0].steps.as_slice()
        else {
            panic!("expected an ordinary entry")
        };
        if phase == "const " {
            assert!(
                value.inside.is_empty(),
                "the control remains ordinary value code"
            );
            let ExprKind::If { then, .. } = &value.value.kind else {
                panic!("expected the ordinary entry expression")
            };
            assert!(matches!(crate::graphs::parts(then).1.unwrap().kind,
                ExprKind::Local(local) if local == at.local("saved")));
            continue;
        }
        let [inside] = value.inside.as_slice() else {
            panic!("expected the lowered ordinary entry")
        };
        let [step] = inside.body.as_slice() else {
            panic!("expected the lowered condition")
        };
        let [Step::Choice(condition)] = step.steps.as_slice() else {
            panic!("expected the ordinary condition")
        };
        let arm = &condition.arms[0].body;
        let [Step::Choice(outer)] = arm[0].steps.as_slice() else {
            panic!("expected the outer ordinary switch")
        };
        let inner = outer.arms[0].body[0].steps.as_slice();
        let [Step::Refused { error, .. }] = inner else {
            panic!("expected the inner switch to refuse its escaping binding")
        };
        assert_eq!(error.at, *switch);
        assert_eq!(error.reason, &reasons::CASE_BINDING);
        assert_eq!(arm.len(), 1, "the synthetic return was skipped");
    }
}

/// UNIT-12, FN-9, TIME-8, CAP-6: a temporal case's store binding cannot
/// escape to the entry. A store bound before the switch is in scope.
#[test]
fn a_store_injection_cannot_escape_a_temporal_switch() {
    let source = r#"module m
fn escaped(xs: list<i64, 2>, route: i64) -> list<bool, 2> =>
    [for item in xs: {
        switch route { default: inject global_state }
        has(global_state, "k")
    }]

fn enclosing(xs: list<i64, 2>, route: i64) -> list<bool, 2> =>
    [for item in xs: {
        inject global_state
        switch route { default: {} }
        has(global_state, "k")
    }]
"#;
    let program = program(&[("m.hgl", source)]);
    for name in ["escaped", "enclosing"] {
        let at = At::new(&program, name, 0);
        let entry = returned(at.body);
        let run = crate::tests::value(&at.site(false, true), entry).unwrap();
        let [Step::Each(each)] = run.steps.as_slice() else {
            panic!("expected a comprehension")
        };
        let from = &each.entry.as_ref().unwrap().from;
        if name == "escaped" {
            let ExprKind::ListComprehension { entry: body, .. } = &entry.kind else {
                panic!("expected a comprehension")
            };
            let [Stmt::Switch { at: switch, .. }] = crate::graphs::parts(body).0 else {
                panic!("expected the temporal switch")
            };
            let [switched, last] = each.pass.as_slice() else {
                panic!("expected the switch and entry slot")
            };
            let [Step::Refused { error, .. }] = switched.steps.as_slice() else {
                panic!("expected the switch to refuse its escaping store")
            };
            assert_eq!(error.at, *switch);
            assert_eq!(error.reason, &reasons::CASE_BINDING);
            assert!(last.silent(from));
        } else {
            let [injected, switched, last] = each.pass.as_slice() else {
                panic!("expected the injection, switch and entry")
            };
            assert!(
                matches!(injected.steps.as_slice(), [Step::Evaluate(evaluate)]
                if matches!(evaluate.statement, Stmt::Inject { .. }))
            );
            assert!(matches!(switched.steps.as_slice(), [Step::Selection(_)]));
            assert!(last.constant(from));
        }
    }
}

/// UNIT-12, CTRL-15: sibling cases share one index of later uses in
/// the pass, and a use after all siblings still escapes the first switch.
#[test]
fn sibling_switches_share_the_case_use_index() {
    use crate::selection::{CASE_READ_STATEMENT_VISITS, refuses_case_binding};

    for (siblings, later_read) in [(16, false), (32, false), (32, true)] {
        let mut source = String::from(
            "module m\nfn choose(xs: list<i64, 2>, route: i64, const outer: i64) -> list<i64, 2> =>\n    [for item in xs: {\n",
        );
        for index in 0..siblings {
            writeln!(source, "        switch outer {{ default: switch route {{ default: let saved_{index} = item }} }}").unwrap();
        }
        if later_read {
            source.push_str("        let kept = saved_0\n        kept\n");
        } else {
            source.push_str("        item\n");
        }
        source.push_str("    }]\n");
        let program = program(&[("m.hgl", &source)]);
        let at = At::new(&program, "choose", 0);
        CASE_READ_STATEMENT_VISITS.set(0);
        let run = crate::tests::value(&at.site(false, true), returned(at.body)).unwrap();
        let [Step::Each(each)] = run.steps.as_slice() else {
            panic!("expected a comprehension")
        };
        assert_eq!(
            CASE_READ_STATEMENT_VISITS.get(),
            siblings + usize::from(later_read)
        );
        if later_read {
            let [switched, last] = each.pass.as_slice() else {
                panic!("expected the first switch followed by a silent entry")
            };
            assert!(switched.steps.iter().any(refuses_case_binding));
            assert!(last.silent(&each.entry.as_ref().unwrap().from));
        } else {
            assert_eq!(each.pass.len(), siblings + 1);
            for sibling in &each.pass[..siblings] {
                let [Step::Choice(outer)] = sibling.steps.as_slice() else {
                    panic!("expected an ordinary switch")
                };
                assert!(matches!(
                    outer.arms[0].body[0].steps.as_slice(),
                    [Step::Selection(_)]
                ));
            }
        }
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

/// EXPR-17: the leading statements of a pass are lowered from the blocks they
/// are written in, one after another, at any depth.
#[test]
fn nested_blocks_are_one_pass() {
    crate::tests::on_sized_stack(|| [8, 16].into_iter().for_each(blocks_are_one_pass));
}

/// Holds `depth` nested comprehensions to one pass each, and each of their
/// declarations to one lowering.
fn blocks_are_one_pass(depth: usize) {
    let mut entry = String::from("{\n let other = item\n {\n let saved = other\n saved\n }\n}");
    for level in 0..depth - 1 {
        let item = if level == 0 {
            "item".to_string()
        } else {
            format!("item{level}")
        };
        // The block stands in the loop around it, whose item it reads.
        let around = if level + 2 == depth {
            "outer".to_string()
        } else {
            format!("item{}", level + 1)
        };
        entry = format!(
            "{{\n let other{level} = {around}\n {{\n let inner{level} = [for {item} in xs: \
             {entry}]\n inner{level}[0]\n }}\n}}"
        );
    }
    let source = format!(
        "module m\nfn nest(xs: list<i64, 1>) -> list<i64, 1> => [for outer in xs: {entry}]\n"
    );
    let program = program(&[("m.hgl", &source)]);
    let run = steps(&program, "nest");
    let mut passes = 0;
    let mut inner = run.as_slice();
    while let Some(each) = inner.iter().find_map(|step| match step {
        Step::Each(each) => Some(each),
        _ => None,
    }) {
        let [_, declared, _] = each.pass.as_slice() else {
            panic!("two declarations and the entry: {:?}", each.pass)
        };
        passes += 1;
        inner = &declared.steps;
    }
    assert_eq!(passes, depth);
    // Each declaration is lowered once, and from the body itself: a copy
    // would be at another place.
    let at = At::new(&program, "nest", 0);
    let mut written = HashSet::new();
    walk_statement_nodes(&at.body.statements, &mut |node| {
        if let Node::Statement(statement) = node {
            written.insert(std::ptr::from_ref(statement));
        }
    });
    let lowered = lowered_statements(|| {
        crate::tests::value(&at.site(false, true), returned(at.body)).unwrap();
    });
    assert_eq!(lowered.len(), 2 * depth);
    assert!(lowered.iter().all(|statement| written.contains(statement)));
}

/// UNIT-12, EXPR-17: the blocks of one entry are one run. What is bound where
/// it starts is copied once, and the later uses of each case's local are asked
/// for once, however many blocks follow.
#[test]
fn the_blocks_of_an_entry_share_their_run() {
    let source = |blocks: usize, statement: &dyn Fn(usize) -> String| {
        let mut entry = "item".to_string();
        for block in (0..blocks).rev() {
            entry = format!("{{\n {}\n {entry}\n}}", statement(block));
        }
        format!(
            "module m\nfn choose(xs: list<i64, 2>, route: i64) -> list<i64, 2> => \
             [for item in xs: {entry}]\n"
        )
    };
    let units = |work: Work, blocks: usize, statement: &dyn Fn(usize) -> String| {
        let program = program(&[("m.hgl", &source(blocks, statement))]);
        let (run, units) = counted(work, || steps(&program, "choose"));
        let [Step::Each(each)] = run.as_slice() else {
            panic!("expected a comprehension")
        };
        assert_eq!(each.pass.len(), blocks + 1);
        units
    };
    let binding = |block: usize| format!("let v{block} = item");
    let copied = units(Work::CopiedBound, 16, &binding);
    assert!(copied > 0);
    assert_eq!(units(Work::CopiedBound, 32, &binding), copied);

    let switch = |block: usize| format!("switch route {{ default: let saved{block} = item }}");
    let [once, twice] = [16, 32].map(|blocks| units(Work::CaseRead, blocks, &switch));
    assert!(once >= 16 && twice <= 2 * once, "{once} and then {twice}");
}

/// UNIT-12, EXPR-17: a binding of a temporal case escapes it into a block that
/// follows in the entry, and into the value of that block, as it does into
/// what follows in its own.
#[test]
fn a_case_binding_cannot_escape_into_a_later_block() {
    for (copied, tail) in [("saved", "copy"), ("item", "saved")] {
        for (constant, passes) in [("", false), ("const ", true)] {
            let source = format!(
                "module m
fn choose(xs: list<i64, 2>, {constant}route: i64) -> list<i64, 2> =>
    [for item in xs: {{
        switch route {{ default: let saved = item + 1 }}
        {{
            let copy = {copied}
            {tail}
        }}
    }}]
"
            );
            let program = program(&[("m.hgl", &source)]);
            let run = steps(&program, "choose");
            let [Step::Each(each)] = run.as_slice() else {
                panic!("expected a comprehension")
            };
            if passes {
                assert_eq!(each.pass.len(), 3, "{copied}, {tail}");
                continue;
            }
            let [switched, last] = each.pass.as_slice() else {
                panic!(
                    "expected the refused switch and the entry slot: {:?}",
                    each.pass
                )
            };
            let [Step::Refused { error, .. }] = switched.steps.as_slice() else {
                panic!("expected the switch to refuse an escaping case binding")
            };
            assert_eq!(error.reason, &reasons::CASE_BINDING);
            assert!(last.silent(&each.entry.as_ref().unwrap().from));
        }
    }
}
