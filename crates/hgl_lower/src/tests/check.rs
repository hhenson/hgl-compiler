//! Lowering's checker (#1949): a run lowering gives passes, and a run
//! made wrong in one way breaks the rule for it (#1042, "What holds of
//! them", rule 3; #1657).

use hgl_analyser::hir::{Body, ExprKind, Stmt, ValueCategory};
use hgl_analyser::{LocalKind, Program};

use crate::check::{self, Rule, Scope, Violation};
use crate::choice::Choice;
use crate::instances::{CallableLimits, Instances};
use crate::selection::{self, Output, Site, Step};
use crate::statement::{Evaluate, Ordinary, Statement};
use crate::wire::{self, Operand, Run, Temp, Wired, readers::Readers};

use super::{body, program, returned, signature};

const SOURCE: &str = r#"module m
fn echo(x: i64) -> i64 => x
fn nested(a: i64, flag: bool) -> i64 => echo(if flag { a } else { a })
"#;
const MAPPING: &str = include_str!("fixtures/mapping/m.hgl");
const COMPREHENSION: &str = include_str!("fixtures/comprehension/m.hgl");

/// Calls `then` with the site of graph `name`'s body in module `m`,
/// where a target's walk would lower its result, and that body.
fn at<R>(program: &Program, name: &str, then: impl FnOnce(&Site, &Body) -> R) -> R {
    let body = body(program, "m", name);
    let signature = signature(program, "m", name);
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
    then(&site, body)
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
        statements: &body.statements,
        hoisted: &[],
        bound,
        is_connection,
        readers,
        unrolled: false,
        result: None,
    }
}

/// The run of graph `name`'s result and the scope it was lowered in.
fn lowered(program: &Program, name: &str) -> (Run, Scope) {
    at(program, name, |site, body| {
        let run = wire::value(site, returned(body)).expect("the fixture lowers");
        let scope = Scope {
            locals: body.locals.len(),
            inputs: 0,
        };
        (run, scope)
    })
}

/// The argument `echo` takes in a graph's `body`.
fn argument(body: &Body) -> &hgl_analyser::hir::Expr {
    let ExprKind::Call { arguments, .. } = &returned(body).kind else {
        panic!("the graph returns a call");
    };
    &arguments[0].value
}

/// `nested`'s call of `echo`, whose one input takes the selection's `%0`.
fn input(run: &mut Run) -> &mut Result<Operand, wire::Unwritten> {
    let Step::Wire(wire) = &mut run.steps[1] else {
        panic!("the call is a wire");
    };
    let Wired::Call { call } = &mut wire.what else {
        panic!("a call of echo");
    };
    &mut call.inputs[0].from
}

/// The rules broken, each with the path and step it is reported at.
fn broken(checked: Result<(), Vec<Violation>>) -> Vec<(String, usize, Rule)> {
    checked
        .err()
        .unwrap_or_default()
        .into_iter()
        .map(|violation| (violation.path, violation.step, violation.rule))
        .collect()
}

fn run_broken(run: &Run, scope: Scope) -> Vec<(String, usize, Rule)> {
    broken(check::run(run, scope))
}

fn located(path: &str, step: usize, rule: Rule) -> (String, usize, Rule) {
    (path.to_string(), step, rule)
}

/// The run as lowering gives it breaks no rule.
#[test]
fn a_lowered_run_passes() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (run, scope) = lowered(&program, "nested");
    assert!(matches!(run.steps[..], [Step::Selection(_), Step::Wire(_)]));
    assert_eq!(check::run(&run, scope), Ok(()));
}

/// #1042 rule 3: a temp's number is its writer's position.
#[test]
fn a_temp_numbered_off_its_writer_fails() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (mut run, scope) = lowered(&program, "nested");
    let Step::Selection(selection) = &mut run.steps[0] else {
        panic!("a selection first");
    };
    let Output::Value { name, .. } = &mut selection.gives[0] else {
        panic!("the selection gives a temp");
    };
    *name = Temp(1);
    assert_eq!(
        run_broken(&run, scope),
        [
            located("run", 0, Rule::Misnumbered(1)),
            located("run", 1, Rule::NoTemp(0)),
        ]
    );
}

/// #1042 rule 3: one writer of a temp.
#[test]
fn a_temp_given_twice_fails() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (mut run, scope) = lowered(&program, "nested");
    let Step::Selection(selection) = &mut run.steps[0] else {
        panic!("a selection first");
    };
    let again = selection.gives[0].clone();
    selection.gives.push(again);
    assert_eq!(
        run_broken(&run, scope),
        [located("run", 0, Rule::TwoWriters(0))]
    );
}

/// #1042 rule 3: a temp given is taken. Its writer is blamed.
#[test]
fn a_temp_nothing_takes_fails() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (mut run, scope) = lowered(&program, "nested");
    run.result = Operand::Local { local: 0 };
    assert_eq!(
        run_broken(&run, scope),
        [located("run", 1, Rule::Unread(1))]
    );
}

/// #1042 rule 3: one reader of a temp.
#[test]
fn a_temp_taken_twice_fails() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (mut run, scope) = lowered(&program, "nested");
    run.result = Operand::Temp { name: Temp(0) };
    assert_eq!(
        run_broken(&run, scope),
        [
            located("run", 2, Rule::ReadTwice(0)),
            located("run", 1, Rule::Unread(1)),
        ]
    );
}

/// An operand names a temp an earlier step of its run gives.
#[test]
fn a_temp_no_earlier_step_gives_fails() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (mut run, scope) = lowered(&program, "nested");
    *input(&mut run) = Ok(Operand::Temp { name: Temp(1) });
    assert_eq!(
        run_broken(&run, scope),
        [
            located("run", 1, Rule::NoTemp(1)),
            located("run", 0, Rule::Unread(0)),
        ]
    );
}

/// An operand names a local the body has.
#[test]
fn a_local_the_body_lacks_fails() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (mut run, scope) = lowered(&program, "nested");
    *input(&mut run) = Ok(Operand::Local {
        local: scope.locals,
    });
    assert_eq!(
        run_broken(&run, scope),
        [
            located("run", 1, Rule::NoLocal(scope.locals)),
            located("run", 0, Rule::Unread(0)),
        ]
    );
}

/// An operand names an input its caller supplies (CEVAL-1, CRUN-8).
#[test]
fn an_input_not_supplied_fails() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (mut run, scope) = lowered(&program, "nested");
    *input(&mut run) = Ok(Operand::Input { index: 0 });
    assert_eq!(
        run_broken(&run, scope),
        [
            located("run", 1, Rule::NoInput(0)),
            located("run", 0, Rule::Unread(0)),
        ]
    );
    // The same run, called with one input held, names one that exists.
    let held = Scope { inputs: 1, ..scope };
    assert_eq!(run_broken(&run, held), [located("run", 0, Rule::Unread(0))]);
}

/// MAP-9: a map's child takes one input for each callback slot its
/// parent supplies, and its boundary numbers each once. With the last
/// slot gone, the child's `in#3` names nothing.
#[test]
fn a_child_input_its_parent_does_not_supply_fails() {
    let program = program(&[("m.hgl", MAPPING)]);
    let (mut run, scope) = lowered(&program, "chosen");
    assert_eq!(check::run(&run, scope), Ok(()));
    let Step::KeyedMap(map) = &mut run.steps[0] else {
        panic!("a keyed map");
    };
    assert_eq!(map.inputs.len(), 4);
    map.inputs.pop();
    assert_eq!(
        run_broken(&run, scope),
        [
            located("run", 0, Rule::Boundary),
            located("run/step 0/child", 0, Rule::NoInput(3)),
        ]
    );
}

/// RED-5, FN-14: a reduction's child takes the accumulator, the member
/// and each capture; its boundary numbers exactly those.
#[test]
fn a_child_boundary_off_its_inputs_fails() {
    let program = program(&[("m.hgl", MAPPING)]);
    let (mut run, scope) = lowered(&program, "folded");
    assert_eq!(check::run(&run, scope), Ok(()));
    let reduction = run
        .steps
        .iter_mut()
        .find_map(|step| match step {
            Step::Reduction(reduction) => Some(reduction),
            _ => None,
        })
        .expect("a reduction");
    let mut captures = (*reduction.child.captures).clone();
    captures.configured.push(captures.inputs[0]);
    reduction.child.captures = std::rc::Rc::new(captures);
    let rules: Vec<_> = run_broken(&run, scope).into_iter().map(|v| v.2).collect();
    assert_eq!(rules, [Rule::Boundary]);
}

/// A selection [`selection::value`] gives is `%0`, given once, and the
/// run around it takes it.
#[test]
fn a_selection_value_not_its_runs_one_temp_fails() {
    let program = program(&[("m.hgl", SOURCE)]);
    at(&program, "nested", |site, body| {
        let given = selection::value(site, argument(body))
            .expect("an if over a connection")
            .expect("it lowers");
        let scope = Scope {
            locals: body.locals.len(),
            inputs: 0,
        };
        assert_eq!(check::selection(&given, scope), Ok(()));
        let mut twice = given.clone();
        twice.gives.push(twice.gives[0].clone());
        assert_eq!(
            broken(check::selection(&twice, scope)),
            [located("selection", 0, Rule::TwoWriters(0))]
        );
        let mut renamed = given;
        renamed.gives[0] = Output::Value {
            name: Temp(1),
            ty: renamed.gives[0].ty(&body.locals).clone(),
        };
        assert_eq!(
            broken(check::selection(&renamed, scope)),
            [
                located("selection", 0, Rule::Misnumbered(1)),
                located("selection", 1, Rule::NoTemp(0)),
            ]
        );
    });
}

/// #1657: a typed-tree statement stands only where the walk still
/// writes it, not among a run's steps.
#[test]
fn a_typed_tree_step_in_a_run_fails() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (mut run, scope) = lowered(&program, "nested");
    let statement = body(&program, "m", "nested").statements[0].clone();
    run.steps.push(Step::Hir(statement));
    assert_eq!(run_broken(&run, scope), [located("run", 2, Rule::HirStep)]);
}

/// #1657, EXPR-17: the walk writes a pass's typed-tree statements
/// before its lowered steps, so one after them is lost.
#[test]
fn a_typed_tree_step_after_a_lowered_one_fails() {
    let program = program(&[("m.hgl", COMPREHENSION)]);
    let (mut run, scope) = lowered(&program, "constants");
    assert_eq!(check::run(&run, scope), Ok(()));
    let statement = body(&program, "m", "nested").statements[0].clone();
    let Step::Each(each) = &mut run.steps[0] else {
        panic!("the comprehension's passes");
    };
    assert!(!each.pass.is_empty());
    each.pass.push(Step::Hir(statement));
    let after = each.pass.len() - 1;
    assert_eq!(
        run_broken(&run, scope),
        [located("run/step 0/pass", after, Rule::HirStep)]
    );
}

/// #1657: a statement of a graph is lowered; none is left whole.
#[test]
fn a_whole_typed_tree_statement_fails() {
    let program = program(&[("m.hgl", SOURCE)]);
    let body = body(&program, "m", "nested");
    let statement = body.statements[0].clone();
    assert_eq!(
        statement_broken(body, vec![Step::Hir(statement)]),
        [located("statement", 0, Rule::HirStep)]
    );
}

/// #1042: what is evaluated is an ordinary statement that takes and gives
/// no connection; a step that is a statement whole stands alone; and a
/// reserved local is the body's.
#[test]
fn a_whole_statement_out_of_its_place_fails() {
    let program = program(&[("m.hgl", SOURCE)]);
    let body = body(&program, "m", "nested");
    let evaluate = |statement: Stmt| {
        Step::Evaluate(Evaluate {
            statement,
            inside: Vec::new(),
        })
    };
    // A graph's `return` wires its value.
    assert_eq!(
        statement_broken(body, vec![evaluate(body.statements[0].clone())]),
        [located("statement", 0, Rule::Evaluated)]
    );
    let at = returned(body).at;
    assert_eq!(
        statement_broken(body, vec![evaluate(Stmt::Return { value: None, at })]),
        [located("statement", 0, Rule::Evaluated)]
    );
    assert_eq!(
        statement_broken(body, vec![Step::Leave, Step::Reserve(0)]),
        [
            located("statement", 0, Rule::Whole),
            located("statement", 1, Rule::Whole),
        ]
    );
    let missing = body.locals.len();
    assert_eq!(
        statement_broken(body, vec![Step::Reserve(missing)]),
        [located("statement", 0, Rule::NoLocal(missing))]
    );
}

/// What a statement of `body` made of `steps` breaks.
fn statement_broken(body: &Body, steps: Vec<Step>) -> Vec<(String, usize, Rule)> {
    let scope = Scope {
        locals: body.locals.len(),
        inputs: 0,
    };
    let at = returned(body).at;
    let statement = Statement {
        at,
        steps,
        ends: false,
    };
    broken(check::statement(&statement, scope))
}

/// The first statement of graph `name`, a choice or a block.
fn first(program: &Program, name: &str) -> (Statement, Scope) {
    at(program, name, |site, body| {
        let (statement, rest) = body.statements.split_first().expect("a statement");
        let scope = Scope {
            locals: body.locals.len(),
            inputs: 0,
        };
        let lowered = crate::statement::lower(site, statement, rest, false);
        assert_eq!(check::statement(&lowered, scope), Ok(()));
        (lowered, scope)
    })
}

fn choice(steps: &mut [Step]) -> &mut Choice {
    let [Step::Choice(choice), ..] = steps else {
        panic!("a choice first")
    };
    choice
}

const CHOICES: &str = r#"module m
fn seen(x: i64) {}
fn echo(x: i64) -> i64 => x
fn given(a: i64, const n: i64) -> i64 => echo(if n > 0 { a } else { n })
fn tested(a: i64, const n: i64) {
    if n > 0 { seen(a) } else { seen(a + 1) }
}
fn cases(a: i64, const n: i64) {
    switch n {
        case 1: seen(a)
        default: seen(a + 1)
    }
}
fn within(a: i64, const n: i64) {
    let k = (if n > 0 { seen(a)
        n } else { 0 }) + (if n > 1 { seen(a)
        n } else { 0 })
}
fn blocked(a: i64) {
    { seen(a)
      seen(a + 1) }
}
"#;

/// CTRL-1, CTRL-13: each arm gives a connection exactly where its choice
/// does, in a statement of its own.
#[test]
fn an_arm_that_gives_other_than_its_choice_fails() {
    let program = program(&[("m.hgl", CHOICES)]);
    let (run, scope) = lowered(&program, "given");
    assert_eq!(check::run(&run, scope), Ok(()));
    // The first arm names a local, so nothing it gives is left untaken.
    let mut none = run.clone();
    choice(&mut none.steps).arms[0].gives = None;
    assert_eq!(run_broken(&none, scope), [located("run", 0, Rule::Gives)]);
    let mut empty = run.clone();
    choice(&mut empty.steps).arms[0].body.clear();
    assert_eq!(run_broken(&empty, scope), [located("run", 0, Rule::Gives)]);
    // The other wires a constant, which its arm then does not take.
    let mut untaken = run;
    choice(&mut untaken.steps).arms[1].gives = Some(Operand::Local { local: 0 });
    assert_eq!(
        run_broken(&untaken, scope),
        [located("run/step 0/arm 1/0/statement", 0, Rule::Unread(0))]
    );
}

/// CTRL-10: a block gives a connection where its step does.
#[test]
fn a_block_that_gives_other_than_its_step_fails() {
    let program = program(&[("m.hgl", CHOICES)]);
    let (mut statement, scope) = first(&program, "blocked");
    let [Step::Block(block)] = statement.steps.as_mut_slice() else {
        panic!("a block")
    };
    block.from = Some(Operand::Local { local: 0 });
    assert_eq!(
        broken(check::statement(&statement, scope)),
        [located("statement", 0, Rule::Gives)]
    );
}

/// CTRL-1, CTRL-6: an `if` has an arm for true and then one for false; a
/// `switch` has its labels, and then what any other value takes.
#[test]
fn an_arm_for_a_key_its_form_has_not_fails() {
    let program = program(&[("m.hgl", CHOICES)]);
    for name in ["tested", "cases"] {
        let (mut statement, scope) = first(&program, name);
        choice(&mut statement.steps).arms.reverse();
        let rules: Vec<_> = broken(check::statement(&statement, scope))
            .into_iter()
            .map(|found| found.2)
            .collect();
        let expected = if name == "tested" {
            vec![Rule::ArmKey; 2]
        } else {
            vec![Rule::ArmKey]
        };
        assert_eq!(rules, expected, "{name}");
    }
}

/// CTRL-5: nothing follows a statement that holds what follows it.
#[test]
fn a_statement_after_the_one_that_ends_its_run_fails() {
    let program = program(&[("m.hgl", CHOICES)]);
    let (mut statement, scope) = first(&program, "blocked");
    let [Step::Block(block)] = statement.steps.as_mut_slice() else {
        panic!("a block")
    };
    block.body[0].ends = true;
    assert_eq!(
        broken(check::statement(&statement, scope)),
        [located("statement/step 0/body", 1, Rule::Ended)]
    );
}

/// EXPR-2: what wires inside value code is named by where it is, each
/// once, and value code holds no other connection.
#[test]
fn value_code_that_wires_outside_its_places_fails() {
    let program = program(&[("m.hgl", CHOICES)]);
    let (statement, scope) = first(&program, "within");
    let evaluated = |change: &dyn Fn(&mut Evaluate)| {
        let mut statement = statement.clone();
        let [Step::Evaluate(evaluate)] = statement.steps.as_mut_slice() else {
            panic!("value code")
        };
        assert_eq!(evaluate.inside.len(), 2);
        change(evaluate);
        broken(check::statement(&statement, scope))
    };
    assert_eq!(
        evaluated(&|evaluate| {
            evaluate.inside.pop();
        }),
        [located("statement", 0, Rule::Evaluated)]
    );
    assert_eq!(
        evaluated(&|evaluate| {
            let again = evaluate.inside[0].clone();
            evaluate.inside.push(again);
        }),
        [located("statement", 0, Rule::SharedInside)]
    );
}

/// FN-3: an ordinary operand holds no connection.
#[test]
fn an_ordinary_operand_that_holds_a_connection_fails() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (mut run, scope) = lowered(&program, "nested");
    *input(&mut run) = Ok(Operand::Value {
        value: Box::new(Ordinary {
            value: returned(body(&program, "m", "nested")).clone(),
            inside: Vec::new(),
        }),
    });
    assert_eq!(
        run_broken(&run, scope),
        [
            located("run", 1, Rule::Evaluated),
            located("run", 0, Rule::Unread(0)),
        ]
    );
}

/// In a debug build lowering's entries panic on a run that breaks a
/// rule. A release build checks nothing, so the call returns.
#[test]
#[cfg_attr(
    debug_assertions,
    should_panic(expected = "lowering broke a rule of its values")
)]
fn the_debug_check_panics_on_a_broken_run() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (mut run, _) = lowered(&program, "nested");
    run.result = Operand::Local { local: 0 };
    let body = body(&program, "m", "nested");
    let instances = Instances::default();
    let readers = Readers::default();
    let site = site(&program, &instances, body, &[], &|_| false, &readers);
    check::debug_run(&Ok(run), &site, 0);
}
