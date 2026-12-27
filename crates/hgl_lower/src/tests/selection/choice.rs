//! What a graph composes in place (CTRL-1, CTRL-10 to CTRL-15): the arms of
//! an `if` or a `switch` over an ordinary value, a block, a `while`, and
//! value code that wires (`choice`, `statement`, #1657).

use hgl_analyser::hir::{Expr, Stmt};

use super::super::{program, returned};
use super::{At, step};
use crate::choice::{Arm, Choice};
use crate::each::{Each, Over};
use crate::reasons;
use crate::selection::{Form, Key, Output, Step, bind_statement};
use crate::statement::{Evaluate, Statement};
use crate::wire::{Operand, Temp, Wire, Wired};

const SOURCE: &str = r#"module m
fn seen(x: f64) {}
fn echo(x: f64) -> f64 => x
fn chained(p: f64, const n: i64) {
    if n > 0 { seen(p) } else if n > 1 { seen(p + 1.0) } else { seen(p + 2.0) }
    if n > 0 { seen(p) } else { if n > 1 { seen(p + 1.0) } }
}
fn cases(p: f64, const n: i64) {
    switch n {
        case 1: let y = p + 1.0
            let k = n + 1
            seen(y)
        default: return
    }
    seen(y)
    switch n {
        case 1: seen(p)
    }
}
fn pick(x: i64, const key: i64) -> i64 {
    switch key {
        case 0: return x
        default: let y = x + 1
    }
    return (fn(v: i64) => v + y)(x)
}
fn looped(p: f64, const n: i64) {
    var k = n
    while k > 0 { k = k - 1
        seen(p) }
}
fn valued(p: f64, const n: i64) {
    let plain = if n > 0 { n } else { 0 }
    let counted = if n > 0 { let m = n + 1
        m } else { 0 }
    let wired = if n > 0 { seen(p)
        n } else { 0 }
}
fn given(p: f64, const n: i64) -> f64 => if n > 0 { let q = p + 1.0
    q } else { 0.0 }
fn silent(p: f64, const n: i64) -> f64? => if n > 0 { p }
fn returning(p: f64, const n: i64) -> f64 => echo(if n > 0 { return p } else { p })
fn left(p: f64, const n: i64) -> f64 {
    var y: f64
    if n > 0 { return p } else { y = p }
    return y
}
"#;

fn choice(at: &At, index: usize) -> Choice {
    match step(at.lower(index)) {
        (Step::Choice(choice), false) => choice,
        other => panic!("expected a choice, got {other:?}"),
    }
}

/// CTRL-5, CTRL-10: both guards leave one declaration in the block's
/// fallthrough, in scope for the result.
#[test]
fn wiring_time_returns_leave_the_block_tail_in_scope() {
    let program = program(&[("m.hgl", include_str!("wiring_time_block.hgl"))]);
    for name in ["guarded_if", "guarded_switch"] {
        let at = At::new(&program, name, 0);
        let lowered = at.lower(0);
        let Some(Step::Block(block)) = lowered.steps.first() else {
            panic!("{name}: expected a connection block");
        };
        let [guard, binding, tail] = block.body.as_slice() else {
            panic!("{name}: expected the guard, one binding, and the tail");
        };
        assert!(block.body.iter().all(|statement| !statement.ends), "{name}");
        assert!(matches!(guard.steps.as_slice(), [Step::Choice(_)]), "{name}");
        let local = at.local("v");
        assert!(
            matches!(
                binding.steps.last(),
                Some(Step::Wire(Wire {
                    gives: Some(Output::Var(bound)),
                    declares: Some(_),
                    ..
                })) if *bound == local
            ),
            "{name}"
        );
        assert!(tail.steps.is_empty(), "{name}");
        assert!(
            matches!(&block.from, Some(Operand::Local { local: from }) if *from == local),
            "{name}"
        );
    }
}

/// The one choice of the run that is the result of graph `name`.
fn result(at: &At) -> Choice {
    let run = crate::tests::value(&at.site(false, true), returned(at.body)).expect("it lowers");
    assert!(matches!(run.result, Operand::Temp { name: Temp(0) }));
    match <[Step; 1]>::try_from(run.steps) {
        Ok([Step::Choice(choice)]) => choice,
        other => panic!("expected a choice, got {other:?}"),
    }
}

/// CTRL-1, CTRL-11: each arm is lowered in the graph itself. An `else if`
/// is told from an `else` that holds an `if`, as each is written.
#[test]
fn an_ordinary_if_is_its_arms() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "chained", 0);
    for (index, written) in [(0, true), (1, false)] {
        let chosen = choice(&at, index);
        assert_eq!(chosen.form, Form::If);
        assert!(!chosen.else_if && chosen.gives.is_none() && chosen.binds.is_empty());
        let [then, other] = chosen.arms.as_slice() else {
            panic!("two arms")
        };
        assert!(matches!(then.key, Key::Condition(true)));
        assert!(matches!(other.key, Key::Condition(false)));
        assert!(matches!(then.body[0].steps.last(), Some(Step::Wire(_))));
        let [
            Statement {
                steps, ends: false, ..
            },
        ] = other.body.as_slice()
        else {
            panic!("one statement")
        };
        let [Step::Choice(next)] = steps.as_slice() else {
            panic!("the next `if`")
        };
        assert_eq!(next.else_if, written);
        assert_eq!(next.arms.len(), if written { 2 } else { 1 });
    }
}

/// CTRL-6, UNIT-12: what the cases bind and a later statement reads is
/// declared around the `switch`, and each case assigns it. The rest stays
/// the case's. A value no case names has an arm of its own.
#[test]
fn an_ordinary_switch_binds_in_the_block_around_it() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "cases", 0);
    let chosen = choice(&at, 0);
    assert_eq!(chosen.form, Form::Switch);
    let [y] = chosen.binds.as_slice() else {
        panic!("one local outlives the cases: {:?}", chosen.binds)
    };
    assert_eq!(at.body.locals[*y].name, "y");
    let [labelled, default] = chosen.arms.as_slice() else {
        panic!("two arms")
    };
    assert!(matches!(labelled.key, Key::Label(_)));
    assert!(matches!(default.key, Key::Default));
    assert!(matches!(
        labelled.body[1].steps.as_slice(),
        [Step::Evaluate(Evaluate { statement: Stmt::Declare { local, .. }, .. })]
            if at.body.locals[*local].name == "k"
    ));
    assert!(matches!(default.body[0].steps.as_slice(), [Step::Leave]));
    let Some(Step::Wire(assigned)) = labelled.body[0].steps.last() else {
        panic!("the first statement wires `y`")
    };
    assert_eq!(assigned.gives, Some(Output::Var(*y)));

    let unmatched = choice(&At::new(&program, "cases", 2), 2);
    assert!(matches!(
        unmatched.arms.as_slice(),
        [_, Arm { key: Key::Unmatched, body, gives: None }] if body.is_empty()
    ));
}

/// CTRL-6, CTRL-11, UNIT-12, FN-14: the default binds the slot captured
/// after the switch. The matching case returns before that capture.
#[test]
fn a_default_binding_outlives_the_switch_when_only_captured() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "pick", 0);
    let y = at.local("y");
    let chosen = choice(&at, 0);
    assert_eq!(chosen.binds, [y]);
    let [labelled, default] = chosen.arms.as_slice() else {
        panic!("two arms")
    };
    assert!(matches!(labelled.key, Key::Label(_)));
    assert!(matches!(default.key, Key::Default));
    let [binding] = default.body.as_slice() else {
        panic!("one statement in the default")
    };
    assert!(matches!(
        binding.steps.as_slice(),
        [Step::Wire(Wire { gives: Some(Output::Var(local)), declares: None, .. })] if *local == y
    ));
}

/// CTRL-11: an arm that returns leaves nothing bound after the `if`, so
/// what the other binds is bound there.
#[test]
fn an_arm_that_returns_binds_nothing_after_it() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "left", 1);
    let mut bound = at.bound.clone();
    assert!(!bound.contains(&at.local("y")));
    bind_statement(&program, &mut bound, &at.body.statements[1]);
    assert!(bound.contains(&at.local("y")));
}

/// CTRL-12: a `while` is composed a pass at a time and binds no name.
#[test]
fn a_while_is_passes_over_its_condition() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "looped", 1);
    let (Step::Each(each), false) = step(at.lower(1)) else {
        panic!("a loop")
    };
    let Each {
        over: Over::While(condition),
        names,
        pass,
        entry: None,
        ..
    } = each
    else {
        panic!("a `while`")
    };
    assert_eq!(
        condition.value.ty,
        hgl_analyser::Type::Scalar(hgl_analyser::Scalar::Bool)
    );
    assert!(condition.inside.is_empty() && names.is_empty());
    assert_eq!(pass.len(), 2);
}

/// EXPR-2, FN-3: value code keeps the analysed form. Only an `if` or a
/// block of it whose statements wire is lowered beside it.
#[test]
fn value_code_lowers_what_of_it_wires() {
    let program = program(&[("m.hgl", SOURCE)]);
    for (index, wires) in [(0, false), (1, false), (2, true)] {
        let at = At::new(&program, "valued", index);
        let (Step::Evaluate(evaluate), false) = step(at.lower(index)) else {
            panic!("value code")
        };
        let Stmt::Declare {
            value: Some(value), ..
        } = &evaluate.statement
        else {
            panic!("a declaration")
        };
        if !wires {
            assert!(evaluate.inside.is_empty(), "statement {index}");
            continue;
        }
        let [inside] = evaluate.inside.as_slice() else {
            panic!("one place wires")
        };
        assert_eq!(inside.at, value.at);
        // The `if` gives its value by a `return` on each path.
        let [Statement { steps, .. }] = inside.body.as_slice() else {
            panic!("one statement")
        };
        let [Step::Choice(chosen)] = steps.as_slice() else {
            panic!("the `if`")
        };
        assert!(matches!(
            chosen.arms[0].body[1].steps.as_slice(),
            [Step::Evaluate(Evaluate {
                statement: Stmt::Return { value: Some(_), .. },
                ..
            })]
        ));
    }
}

/// CTRL-1, CTRL-13, FN-3: an arm gives its connection from a last statement
/// of its own: an ordinary value as a constant, and where there is no
/// `else` a connection that never ticks.
#[test]
fn a_choice_gives_what_each_arm_does() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "given", 0);
    let chosen = result(&at);
    let [then, other] = chosen.arms.as_slice() else {
        panic!("two arms")
    };
    let (before, last, from) = then.given().expect("it gives");
    assert_eq!(before.len(), 1);
    assert!(last.steps.is_empty());
    assert!(matches!(from, Operand::Local { local } if *local == at.local("q")));
    assert!(!then.silent() && !then.constant());
    assert!(other.constant() && !other.silent());

    let chosen = result(&At::new(&program, "silent", 0));
    let [_, none] = chosen.arms.as_slice() else {
        panic!("two arms")
    };
    assert!(none.silent() && !none.constant());
}

/// CTRL-5: an arm of a choice given as an argument cannot return from the
/// graph around it.
#[test]
fn a_choice_in_a_value_that_returns_is_refused() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "returning", 0);
    let result: &Expr = returned(at.body);
    let run = crate::tests::value(&at.site(false, true), result).expect("a run");
    let refused = run.steps.iter().find_map(|step| match step {
        Step::Wire(Wire {
            what: Wired::Alias { of: Err(error) },
            ..
        }) => Some(error.reason),
        _ => None,
    });
    assert_eq!(refused, Some(&reasons::CHOICE_RETURN));
}

/// EXPR-18: the value of a compound assignment reads its place again. What of
/// the place wires is lowered once, and `check` finds no two at one place.
#[test]
fn the_place_of_a_compound_assignment_is_lowered_once() {
    let program = program(&[(
        "m.hgl",
        "module m
fn seen(x: f64) {}
fn placed(p: f64, const n: i64) {
    var row = [1, 2]
    row[if n > 0 { seen(p)
        0 } else { 1 }] += 2
    row[[for i in 0..<2: if n > i { seen(p)
        0 } else { 1 }][0]] += 2
}
",
    )]);
    let at = At::new(&program, "placed", 1);
    for index in [1, 2] {
        let (Step::Evaluate(Evaluate { inside, .. }), false) = step(at.lower(index)) else {
            panic!("value code")
        };
        assert_eq!(inside.len(), 1);
    }
}
