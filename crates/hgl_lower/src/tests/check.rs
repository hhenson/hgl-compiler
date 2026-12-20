//! Lowering's checker (#1949): a run lowering gives passes, and a run
//! made wrong in one way breaks the rule for it (#1042, "What holds of
//! them", rule 3; #1657).

use hgl_analyser::hir::{Body, ValueCategory};
use hgl_analyser::{LocalKind, Program};

use crate::check::{self, Rule, Scope};
use crate::instances::{CallableLimits, Instances};
use crate::selection::{Output, Site, Step};
use crate::wire::{self, Operand, Run, Temp, Wired, readers::Readers};

use super::{body, program, returned, signature};

const SOURCE: &str = r#"module m
fn echo(x: i64) -> i64 => x
fn nested(a: i64, flag: bool) -> i64 => echo(if flag { a } else { a })
"#;

/// The run of `nested`'s result, its site's scope and its body: a
/// selection (`%0`) and the call that takes it (`%1`).
fn lowered(program: &Program) -> (Run, Scope, &Body) {
    let body = body(program, "m", "nested");
    let signature = signature(program, "m", "nested");
    let instances = super::typed(
        program,
        CallableLimits {
            size: 128,
            depth: 16,
            growth: 16,
        },
    );
    let readers = Readers::of(program, &instances);
    let bound: Vec<usize> = (0..body.locals.len())
        .filter(|&local| body.locals[local].kind == LocalKind::Parameter)
        .collect();
    let is_connection = |local: usize| {
        signature.parameters.get(local).is_some_and(|p| !p.constant)
            || body.locals[local].category == ValueCategory::Connection
    };
    let site = site(program, &instances, body, &bound, &is_connection, &readers);
    let run = wire::value(&site, returned(body)).expect("the fixture lowers");
    let scope = Scope {
        locals: body.locals.len(),
        inputs: 0,
    };
    (run, scope, body)
}

fn site<'a>(
    program: &'a Program,
    instances: &'a Instances,
    body: &'a Body,
    bound: &'a [usize],
    is_connection: &'a dyn Fn(usize) -> bool,
    readers: &'a Readers,
) -> Site<'a> {
    Site {
        program,
        instances,
        locals: &body.locals,
        bound,
        is_connection,
        readers,
        unrolled: false,
        result: None,
    }
}

/// The call's one input, which takes the selection's `%0`.
fn input(run: &mut Run) -> &mut Result<Operand, wire::Unwritten> {
    let Step::Wire(wire) = &mut run.steps[1] else {
        panic!("the call is a wire");
    };
    let Wired::Call { call } = &mut wire.what else {
        panic!("a call of echo");
    };
    &mut call.inputs[0].from
}

/// The rules `run` breaks.
fn broken(run: &Run, scope: Scope) -> Vec<Rule> {
    check::run(run, scope)
        .err()
        .unwrap_or_default()
        .into_iter()
        .map(|violation| violation.rule)
        .collect()
}

/// The run as lowering gives it breaks no rule.
#[test]
fn a_lowered_run_passes() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (run, scope, _) = lowered(&program);
    assert!(matches!(run.steps[..], [Step::Selection(_), Step::Wire(_)]));
    assert_eq!(check::run(&run, scope), Ok(()));
}

/// #1042 rule 3: a temp's number is its writer's position.
#[test]
fn a_temp_numbered_off_its_writer_fails() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (mut run, scope, _) = lowered(&program);
    let Step::Selection(selection) = &mut run.steps[0] else {
        panic!("a selection first");
    };
    let Output::Value { name, .. } = &mut selection.gives[0] else {
        panic!("the selection gives a temp");
    };
    *name = Temp(1);
    let rules = broken(&run, scope);
    assert!(rules.contains(&Rule::Misnumbered(1)), "{rules:?}");
    assert!(rules.contains(&Rule::NoTemp(0)), "{rules:?}");
}

/// #1042 rule 3: one writer of a temp.
#[test]
fn a_temp_given_twice_fails() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (mut run, scope, _) = lowered(&program);
    let Step::Selection(selection) = &mut run.steps[0] else {
        panic!("a selection first");
    };
    let again = selection.gives[0].clone();
    selection.gives.push(again);
    assert_eq!(broken(&run, scope), [Rule::TwoWriters(0)]);
}

/// #1042 rule 3: a temp given is taken.
#[test]
fn a_temp_nothing_takes_fails() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (mut run, scope, _) = lowered(&program);
    run.result = Operand::Local { local: 0 };
    assert_eq!(broken(&run, scope), [Rule::Unread(1)]);
}

/// #1042 rule 3: one reader of a temp.
#[test]
fn a_temp_taken_twice_fails() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (mut run, scope, _) = lowered(&program);
    run.result = Operand::Temp { name: Temp(0) };
    assert_eq!(broken(&run, scope), [Rule::ReadTwice(0), Rule::Unread(1)]);
}

/// An operand names a temp an earlier step of its run gives.
#[test]
fn a_temp_no_earlier_step_gives_fails() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (mut run, scope, _) = lowered(&program);
    *input(&mut run) = Ok(Operand::Temp { name: Temp(1) });
    assert_eq!(broken(&run, scope), [Rule::NoTemp(1), Rule::Unread(0)]);
}

/// An operand names a local the body has.
#[test]
fn a_local_the_body_lacks_fails() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (mut run, scope, _) = lowered(&program);
    *input(&mut run) = Ok(Operand::Local {
        local: scope.locals,
    });
    let rules = broken(&run, scope);
    assert_eq!(rules, [Rule::NoLocal(scope.locals), Rule::Unread(0)]);
}

/// An operand names an input its caller supplies (CEVAL-1, CRUN-8).
#[test]
fn an_input_not_supplied_fails() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (mut run, scope, _) = lowered(&program);
    *input(&mut run) = Ok(Operand::Input { index: 0 });
    assert_eq!(broken(&run, scope), [Rule::NoInput(0), Rule::Unread(0)]);
    // The same run, called with one input held, names one that exists.
    let held = Scope { inputs: 1, ..scope };
    assert_eq!(broken(&run, held), [Rule::Unread(0)]);
}

/// #1657: a typed-tree statement stands only where the walk still
/// writes it, not among a run's steps.
#[test]
fn a_typed_tree_step_in_a_run_fails() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (mut run, scope, body) = lowered(&program);
    run.steps.push(Step::Hir(body.statements[0].clone()));
    assert_eq!(broken(&run, scope), [Rule::HirStep]);
}

/// #1657, CTRL-1, CTRL-10: a typed-tree operand is only an ordinary
/// `if` or a block with statements.
#[test]
fn a_typed_tree_operand_of_another_form_fails() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (mut run, scope, body) = lowered(&program);
    let value = returned(body).clone();
    *input(&mut run) = Ok(Operand::Hir {
        value: Box::new(value),
    });
    assert_eq!(broken(&run, scope), [Rule::HirOperand, Rule::Unread(0)]);
}

/// In a debug build lowering's entries panic on a run that breaks a rule.
#[test]
#[should_panic(expected = "lowering broke a rule of its values")]
fn the_debug_check_panics_on_a_broken_run() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (mut run, _, body) = lowered(&program);
    run.result = Operand::Local { local: 0 };
    let instances = Instances::default();
    let readers = Readers::default();
    let site = site(&program, &instances, body, &[], &|_| false, &readers);
    check::debug_run(&Ok(run), &site, 0);
}
