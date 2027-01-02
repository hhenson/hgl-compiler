//! Lowering's checker (#1949): a run lowering gives passes, and a run
//! made wrong in one way breaks the rule for it (#1042, "What holds of
//! them", rule 3; #1657).

use hgl_analyser::hir::{Body, Stmt, ValueCategory};
use hgl_analyser::{LocalKind, Program};

use crate::check::{self, Rule, Scope, Violation};
use crate::choice::{Block, Choice};
use crate::instances::{CallableLimits, Instances};
use crate::selection::{Output, Selection, Site, Step};
use crate::statement::{Evaluate, Ordinary, Statement};
use crate::wire::{self, Operand, Run, Temp, Wired, readers::Collector};

use super::{body, program, returned, signature};

const SOURCE: &str = r#"module m
fn echo(x: i64) -> i64 => x
fn nested(a: i64, flag: bool) -> i64 => echo(if flag { a } else { a })
"#;
const MAPPING: &str = include_str!("fixtures/mapping/m.hgl");
const COMPREHENSION: &str = include_str!("fixtures/comprehension/m.hgl");

/// Calls `then` with the site of graph `name`'s body in module `m`,
/// where its result is lowered, and that body.
fn at<R>(program: &Program, name: &str, then: impl FnOnce(&Site, &Body) -> R) -> R {
    let body = body(program, "m", name);
    let signature = signature(program, "m", name);
    let instances = super::typed(
        program,
        CallableLimits {
            size: 128,
            total: usize::MAX,
            depth: 16,
            growth: 16,
        },
    );
    let readers = Collector::default();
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
    readers: &'a Collector,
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
        passes: crate::tests::PASSES,
    }
}

/// The run of graph `name`'s result and the scope it was lowered in.
fn lowered(program: &Program, name: &str) -> (Run, Scope) {
    at(program, name, |site, body| {
        let run = crate::tests::value(site, returned(body)).expect("the fixture lowers");
        let scope = Scope {
            locals: body.locals.len(),
            inputs: 0,
        };
        (run, scope)
    })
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
    // Each branch gives it a source, so only the writers are wrong.
    for branch in &mut selection.branches {
        branch.sources.push(Operand::Local { local: 0 });
    }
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

/// ERR-7, ERR-8. A restart operand must name a local in the enclosing graph.
#[test]
fn a_capture_checks_the_restart_operand() {
    let source = "module m
fn price(x: i64) -> i64 { when { return x } }
fn watch(x: i64, const again: bool) -> i64 => capture{restart: again}(price, x).value
";
    let program = program(&[("m.hgl", source)]);
    let (mut run, scope) = lowered(&program, "watch");
    for step in &mut run.steps {
        if let Step::Wire(wire) = step
            && let Wired::Capture { capture } = &mut wire.what
        {
            capture.restart = Some(Operand::Local {
                local: scope.locals,
            });
        }
    }
    assert!(
        run_broken(&run, scope)
            .iter()
            .any(|(_, _, rule)| *rule == Rule::NoLocal(scope.locals))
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

/// The selection `nested` gives `echo`, the first step of its run.
fn chosen(run: &mut Run) -> &mut Selection {
    let Step::Selection(selection) = &mut run.steps[0] else {
        panic!("a selection first")
    };
    selection
}

/// CTRL-2: a selection takes its key from an earlier step.
#[test]
fn a_key_no_earlier_step_gives_fails() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (run, scope) = lowered(&program, "nested");
    let mut early = run;
    chosen(&mut early).key = Operand::Temp { name: Temp(0) };
    assert_eq!(
        run_broken(&early, scope),
        [located("run", 0, Rule::NoTemp(0))]
    );
}

/// CTRL-3, CTRL-4: a branch has a source for each output, taken in its last
/// statement.
#[test]
fn a_branch_that_gives_other_than_its_selection_fails() {
    let program = program(&[("m.hgl", SOURCE)]);
    let (run, scope) = lowered(&program, "nested");
    // The branch names a local, so nothing it gives is left untaken.
    let mut none = run.clone();
    chosen(&mut none).branches[0].sources.clear();
    assert_eq!(run_broken(&none, scope), [located("run", 0, Rule::Gives)]);
    let mut empty = run.clone();
    chosen(&mut empty).branches[1].body.body.clear();
    assert_eq!(run_broken(&empty, scope), [located("run", 0, Rule::Gives)]);
    let mut untold = run;
    chosen(&mut untold).branches[1].sources[0] = Operand::Temp { name: Temp(0) };
    assert_eq!(
        run_broken(&untold, scope),
        [located(
            "run/step 0/branch 1/0/statement",
            0,
            Rule::NoTemp(0)
        )]
    );
}

/// EXPR-17: a pass is statements, in the last of which its entry is taken. One
/// that is a step alone gives no temp for it, and the one before is not read.
#[test]
fn a_pass_that_gives_no_entry_fails() {
    let program = program(&[("m.hgl", COMPREHENSION)]);
    let (mut run, scope) = lowered(&program, "constants");
    assert_eq!(check::run(&run, scope), Ok(()));
    let Step::Each(each) = &mut run.steps[0] else {
        panic!("the comprehension's passes");
    };
    let after = Statement {
        at: each.at,
        steps: vec![Step::Leave],
        ends: false,
        discarded_call: false,
    };
    let last = each.pass.len() - 1;
    each.pass.push(after);
    assert_eq!(
        run_broken(&run, scope),
        [
            located(
                &format!("run/step 0/pass/{last}/statement"),
                0,
                Rule::Unread(0)
            ),
            located(
                &format!("run/step 0/pass/{}/statement", last + 1),
                0,
                Rule::NoTemp(0)
            ),
        ]
    );
    let Step::Each(each) = &mut run.steps[0] else {
        panic!("the comprehension's passes");
    };
    each.pass.clear();
    assert_eq!(run_broken(&run, scope), [located("run", 0, Rule::Gives)]);
}

/// MAP-1, RED-5, ERR-7: the child of a map, a reduction or a capture is one
/// statement that ends in its call.
#[test]
fn a_called_child_that_is_no_call_fails() {
    let program = program(&[("m.hgl", MAPPING)]);
    let (run, scope) = lowered(&program, "folded");
    let with = |change: &dyn Fn(&mut Vec<Statement>)| {
        let mut run = run.clone();
        for step in &mut run.steps {
            if let Step::Reduction(reduction) = step {
                change(&mut reduction.child.body);
            }
        }
        let broken = run_broken(&run, scope);
        broken.into_iter().map(|found| found.2).collect::<Vec<_>>()
    };
    assert_eq!(with(&|_| {}), []);
    assert_eq!(with(&|body| body.clear()), [Rule::Called]);
    assert_eq!(with(&|body| body.push(body[0].clone())), [Rule::Called]);
    assert!(with(&|body| body[0].steps.push(Step::Leave)).contains(&Rule::Called));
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
        discarded_call: false,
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
        let lowered = crate::statement::lower_with_rest(site, statement, rest, false);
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
            after: 0,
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
    let readers = Collector::default();
    let site = site(&program, &instances, body, &[], &|_| false, &readers);
    check::debug_run(&Ok(run), &site, 0);
}

/// Lower a fixture under the limits chosen for its instances.
fn lower_nodes(program: &Program, limits: CallableLimits) -> crate::nodes::Nodes {
    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    let lowered = crate::lower(program, limits, super::PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    lowered.nodes
}

fn checked_node(source: &str, name: &str) -> crate::nodes::Node {
    checked_node_of(&program(&[("m.hgl", source)]), name)
}

/// [`checked_node`], of a program that is analysed already.
fn checked_node_of(program: &Program, name: &str) -> crate::nodes::Node {
    let nodes = lower_nodes(
        program,
        CallableLimits {
            size: 128,
            total: usize::MAX,
            depth: 16,
            growth: 16,
        },
    );
    let node = nodes
        .iter()
        .find(|node| {
            let (module, index) = node.of.declaration;
            program.modules[module].declarations[index].name == name
        })
        .unwrap();
    assert_eq!(check::nodes(std::slice::from_ref(node)), Ok(()));
    node.clone()
}

/// Break each node invariant separately, starting from the same checked
/// node (FN-3, TIME-3, TIME-4, FN-20, GEN-2, ERR-15).
#[test]
fn a_broken_node_fails_at_the_changed_fact() {
    use crate::nodes::{Demand, Node, Selects, Work};

    let node = checked_node(include_str!("fixtures/nodes/m.hgl"), "total");
    let breaks = |reason, change: fn(&mut Node)| {
        let mut copy = node.clone();
        change(&mut copy);
        assert_eq!(check::nodes(&[copy]), Err((0, reason)));
    };
    breaks("missing local", |node| {
        node.settings.push(node.locals.len())
    });
    breaks("conflicting roles", |node| node.settings.push(0));
    breaks("unassigned role", |node| node.settings.clear());
    breaks("wrong activity", |node| node.inputs[0].active = false);
    breaks("wrong admission", |node| {
        node.inputs[1].required = Demand::Valid
    });
    breaks("wrong admission", |node| {
        let Work::Handlers(handlers) = &mut node.work else {
            panic!("a node with handlers")
        };
        handlers[0].guards.clear();
    });
    breaks("selector names a non-input", |node| {
        let Work::Handlers(handlers) = &mut node.work else {
            panic!("a node with handlers")
        };
        handlers[0].selects = Selects::Named(vec![node.settings[0]]);
    });
    breaks("invalid validity requirement", |node| {
        let Work::Handlers(handlers) = &mut node.work else {
            panic!("a node with handlers")
        };
        handlers[0]
            .guards
            .push(crate::nodes::Guard::Valid(node.settings[0]));
    });
    breaks("check names a non-input", |node| {
        node.checks[0].reads.push(node.settings[0])
    });
    breaks("non-boolean check", |node| {
        node.checks[0].holds.ty = hgl_analyser::Type::Error
    });
    breaks("missing timer injection", |node| {
        node.timer = Some((crate::nodes::Timer::Alarm, 0));
    });
    breaks("handler cannot run", |node| {
        let Work::Handlers(handlers) = &mut node.work else {
            panic!("a node with handlers")
        };
        handlers[0].scheduled = true;
    });
    assert_eq!(
        check::nodes(&[node.clone(), node.clone()]),
        Err((1, "duplicate node id"))
    );
}

/// TYPE-8, TIME-3, CTRL-10. A box is no Boolean guard or condition.
#[test]
fn handler_checks_reject_boxed_conditions() {
    use crate::code::StatementKind;
    use crate::nodes::{Guard, Work};
    use hgl_analyser::{Scalar, Type};

    let mut node = checked_node(
        "module m
fn choose(x: i64, const enabled: bool, const take: bool) -> i64 {
    when enabled {
        if take { return x }
        return 0
    }
}
",
        "choose",
    );
    let mut copy = node.clone();
    let Work::Handlers(handlers) = &mut copy.work else {
        panic!("a node with handlers")
    };
    let Some(Guard::Holds(guard)) = handlers[0].guards.last_mut() else {
        panic!("missing when condition")
    };
    guard.ty = Type::Scalar(Scalar::Any);
    assert_eq!(check::nodes(&[copy]), Err((0, "non-boolean guard")));

    let Work::Handlers(handlers) = &mut node.work else {
        panic!("a node with handlers")
    };
    let StatementKind::If(choice) = &mut handlers[0].body.code.statements[0].kind else {
        panic!("missing hook if")
    };
    choice.cond.ty = Type::Scalar(Scalar::Any);
    assert_eq!(check::nodes(&[node]), Err((0, "non-boolean if")));
}

/// TIME-3, TIME-4, EXPR-3, CTRL-10, FN-7. Corrupt one lowered fact
/// at a time, including actions in a nested branch.
#[test]
fn a_broken_handler_fails_at_the_changed_action() {
    use crate::code::StatementKind;
    use crate::nodes::{Guard, Handler, Wake, Work};
    use hgl_analyser::{Scalar, Type};

    let node = checked_node(include_str!("fixtures/nodes/code/m.hgl"), "describe");
    let breaks = |reason, change: fn(&mut Handler)| {
        let mut copy = node.clone();
        let Work::Handlers(handlers) = &mut copy.work else {
            panic!("a node with handlers")
        };
        change(&mut handlers[0]);
        assert_eq!(check::nodes(&[copy]), Err((0, reason)));
    };
    breaks("missing wake guard", |h| {
        h.guards.remove(0);
    });
    breaks("wrong wake guard", |h| {
        h.guards[0] = Guard::Woken(Wake::Timer)
    });
    breaks("late validity guard", |h| h.guards.swap(1, 4));
    breaks("modification names a non-input", |h| {
        h.guards[4] = Guard::Modified(vec![3])
    });
    breaks("non-boolean guard", |h| {
        let Guard::Holds(value) = &mut h.guards[5] else {
            panic!()
        };
        value.ty = Type::Scalar(Scalar::I64);
    });
    breaks("wrong condition count", |h| {
        h.guards.pop();
    });
    breaks("invalid let local", |h| {
        let StatementKind::Let { local, .. } = &mut h.body.code.statements[0].kind else {
            panic!()
        };
        *local = 0;
    });
    fn choice(h: &mut Handler) -> &mut crate::code::Choice {
        let StatementKind::If(choice) = &mut h.body.code.statements[2].kind else {
            panic!()
        };
        choice
    }
    breaks("non-boolean if", |h| {
        let cond = &mut choice(h).cond;
        cond.ty = Type::Scalar(Scalar::I64);
    });
    breaks("invalid else if", |h| {
        choice(h).otherwise = None;
    });
    breaks("invalid publication", |h| {
        let StatementKind::Publish { to, .. } = &mut choice(h).then.statements[0].kind else {
            panic!()
        };
        to.root = Some(0);
    });
    breaks("return missing leave", |h| {
        choice(h).then.statements.pop();
    });
}

fn hook_value(node: &mut crate::nodes::Node, index: usize) -> &mut crate::code::Value {
    use crate::code::{Change, StatementKind};
    let crate::nodes::Work::Handlers(handlers) = &mut node.work else {
        panic!("a node with handlers")
    };
    match &mut handlers[0].body.code.statements[index].kind {
        StatementKind::Let { value, .. }
        | StatementKind::Publish {
            change: Change::Whole(value),
            ..
        } => value,
        _ => panic!("expected a value site"),
    }
}

fn breaks(
    node: &crate::nodes::Node,
    index: usize,
    reason: &str,
    change: impl FnOnce(&mut crate::code::Value),
) {
    let mut copy = node.clone();
    change(hook_value(&mut copy, index));
    assert_eq!(check::nodes(&[copy]), Err((0, reason)));
}

const VALUES: &str = include_str!("fixtures/nodes/values/m.hgl");

/// FN-15, EXPR-2. A call can assign a place without a block.
#[test]
fn hook_value_tracks_var_arguments() {
    use crate::code::ValueKind as K;
    let mut node = checked_node(
        r#"module m
const fn set_flag_valued(var v: bool) -> bool {
    v = true
    return v
}
fn observed(x: bool) -> bool {
    when {
        var v = x
        let b = !set_flag_valued(v)
        return b
    }
}
"#,
        "observed",
    );
    let value = hook_value(&mut node, 1);
    let K::Not(call) = &value.kind else { panic!() };
    assert!(matches!(&call.kind, K::Call(call) if call.assigns));
    assert!(call.changes && value.changes);
}

const CALLS: &str = include_str!("fixtures/nodes/calls/m.hgl");

/// The call that a value site holds.
fn call_of(value: &mut crate::code::Value) -> &mut crate::code::Call {
    let crate::code::ValueKind::Call(call) = &mut value.kind else {
        panic!("expected a call")
    };
    call
}

/// EXPR-2, FN-15. A call that assigns a place changes what an earlier
/// argument read, as a block with statements does.
#[test]
fn hook_call_holds_what_a_later_argument_changes() {
    use crate::code::{Hold, Pass};
    for (name, index) in [("lent", 1), ("element", 1), ("placed", 2)] {
        let mut node = checked_node(CALLS, name);
        let call = call_of(hook_value(&mut node, index));
        assert!(call.changing, "{name}");
        assert_eq!(call.hold(false), Hold::AsValue, "{name}");
    }
    let mut node = checked_node(CALLS, "placed");
    let call = call_of(hook_value(&mut node, 1));
    assert_eq!(call.arguments[1].pass, Pass::Copy);
    assert_eq!(call.hold(false), Hold::InTurn);
}

/// FN-15, GEN-2. A copy that a generic native takes has the type of the call, and not the
/// parameter `V` of its declaration.
#[test]
fn a_copy_for_a_generic_native_has_the_type_of_the_call() {
    use crate::code::{Pass, StatementKind, ValueKind};
    let node = checked_node(
        "module m
fn grown(x: i64) -> i64 {
    when {
        var items = [x]
        append(items, len(items))
        return len(items)
    }
}
",
        "grown",
    );
    let crate::nodes::Work::Handlers(handlers) = &node.work else {
        panic!("a node with handlers")
    };
    let statement = &handlers[0].body.code.statements[1];
    let plan = statement.plan.as_deref().unwrap_or(&statement.kind);
    let StatementKind::Do { value, .. } = plan else {
        panic!("{plan:?}")
    };
    let ValueKind::Call(call) = &value.kind else {
        panic!("{value:?}")
    };
    assert_eq!(call.arguments[1].pass, Pass::Copy);
    let whole = hgl_analyser::Type::Scalar(hgl_analyser::Scalar::I64);
    assert_eq!(call.arguments[1].held, whole);
}

/// FN-15, GEN-6, TIME-9. A native candidate borrows the output it is given, as a
/// native function does, and captures nothing. No call of an operator gives `out` as its
/// endpoint yet, so the test makes the function that is called a candidate.
#[test]
fn a_native_candidate_borrows_the_output_it_is_given() {
    use crate::code::{Endpoint, Pass, StatementKind, ValueKind};
    use hgl_analyser::{DeclarationKind, Role};
    let mut program = program(&[(
        "m.hgl",
        "module m
native const fn set_price(var target: endpoint<i64>, v: i64)
fn priced(x: i64) -> i64 {
    inject out
    when { set_price(out, x) }
}
",
    )]);
    let module = program.module_index("m").unwrap();
    for candidate in [false, true] {
        if candidate {
            let declarations = &mut program.modules[module].declarations;
            let native = declarations.iter_mut().find(|one| one.name == "set_price");
            native.expect("the native").kind = DeclarationKind::NativeCandidate(Role::Value, None);
        }
        let node = checked_node_of(&program, "priced");
        let crate::nodes::Work::Handlers(handlers) = &node.work else {
            panic!("a node with handlers")
        };
        let statement = &handlers[0].body.code.statements[0];
        let plan = statement.plan.as_deref().unwrap_or(&statement.kind);
        let StatementKind::Do { value, .. } = plan else {
            panic!("{plan:?}")
        };
        let ValueKind::Call(call) = &value.kind else {
            panic!("{value:?}")
        };
        let Pass::Endpoint(lent) = call.arguments[0].pass else {
            panic!("{call:?}")
        };
        assert!(lent.native && lent.writes, "{candidate}: {lent:?}");
        assert!(matches!(lent.of, Endpoint::Whole(_)), "{lent:?}");
    }
}

/// EXPR-13, UNIT-8, FN-15. Arguments keep the order written, then the
/// defaults follow by parameter. The callee takes them in its own order.
#[test]
fn hook_call_orders_arguments_and_defaults() {
    use crate::code::{Hold, Pass, Source};
    let mut node = checked_node(CALLS, "named");
    let call = call_of(hook_value(&mut node, 0));
    let given = |call: &crate::code::Call| -> Vec<usize> {
        call.arguments.iter().map(|one| one.parameter).collect()
    };
    assert_eq!(
        (given(call), &call.order[..]),
        (vec![2, 1, 0], &[2, 1, 0][..])
    );
    let call = call_of(hook_value(&mut node, 1));
    assert_eq!(given(call), [0, 1, 2]);
    assert!(matches!(call.arguments[1].source, Source::Default(_)));
    assert!(matches!(call.arguments[2].source, Source::Default(_)));
    let mut node = checked_node(CALLS, "shared");
    let call = call_of(hook_value(&mut node, 1));
    assert!(call.arguments.iter().all(|one| one.pass == Pass::CopyBack));
    assert_eq!(
        (&call.order[..], call.hold(false)),
        (&[1, 0][..], Hold::InTurn)
    );
}

/// EXPR-2, EXPR-13. Two arguments that can fail are evaluated in the order
/// written, and given in the order of the parameters.
#[test]
fn hook_call_evaluates_before_it_reorders() {
    use crate::code::Hold;
    for (name, parameters, order) in [
        ("first_failure", &[1, 0][..], &[1, 0][..]),
        ("turned", &[2, 0, 1][..], &[1, 2, 0][..]),
    ] {
        let mut node = checked_node(CALLS, name);
        let call = call_of(hook_value(&mut node, 0));
        let given: Vec<_> = call.arguments.iter().map(|one| one.parameter).collect();
        assert_eq!((&given[..], &call.order[..]), (parameters, order), "{name}");
        assert!(call.arguments.iter().all(|one| one.value.fails), "{name}");
        // The index stands before the division.
        assert!(
            call.arguments
                .is_sorted_by_key(|one| one.value.at.span.start),
            "{name}"
        );
        assert_eq!(call.hold(false), Hold::InTurn, "{name}");
    }
}

/// UNIT-7. A default reads its own locals and none of its caller.
#[test]
fn hook_call_checks_a_default_in_its_scope() {
    use crate::code::{Source, ValueKind as K};
    let mut node = checked_node(CALLS, "defaulted");
    assert_eq!(node.locals.len(), 1);
    let default = &mut call_of(hook_value(&mut node, 0)).arguments[1];
    let K::Do(_, Some(tail), _) = &default.value.kind else {
        panic!("expected a block")
    };
    assert!(matches!(tail.kind, K::Read(1)));
    breaks(&node, 0, "missing read local", |value| {
        let Source::Default(scoped) = &mut call_of(value).arguments[1].source else {
            panic!("expected a default")
        };
        scoped.locals.truncate(1);
    });
}

/// UNIT-7, CTRL-16. A `return` in an arm of a default that never runs is kept
/// as it is written. It leaves no caller, and a target reports the default.
#[test]
fn hook_call_keeps_a_return_in_a_default() {
    use crate::code::{Flow, ValueKind as K};
    let mut node = checked_node(
        r#"module m
const fn add(x: i64, by: i64 = if false { return 1 } else { 2 }) -> i64 => x + by
fn returning(x: i64) -> i64 {
    when {
        let sum = if x > 0 { add(x) } else { x }
        return sum
    }
}
"#,
        "returning",
    );
    let K::If(arms, Flow::Plain) = &mut hook_value(&mut node, 0).kind else {
        panic!("the choice leaves nothing")
    };
    let K::Do(_, Some(sum), _) = &mut arms.then.kind else {
        panic!("the arm gives the call")
    };
    let default = &call_of(sum).arguments[1];
    assert!(matches!(&default.value.kind, K::If(_, Flow::Returning(_))));
}

/// EXPR-2, FN-14. A function written in place has no `var` parameter, so its
/// call changes no place, and one argument that can fail stays nested.
#[test]
fn hook_call_of_a_function_in_place_changes_nothing() {
    use crate::code::Hold;
    let mut node = checked_node(CALLS, "in_place");
    let call = call_of(hook_value(&mut node, 1));
    assert!(!call.changing);
    assert_eq!(call.hold(false), Hold::No);
}

/// EXPR-2, EXPR-13, EXPR-18, FN-15, TIME-8, UNIT-8. Each rule of a bound
/// call is checked.
#[test]
fn hook_call_rules_are_checked() {
    use crate::code::{Open, Pass};
    let node = |name| checked_node(CALLS, name);
    let named = node("named");
    breaks(&named, 1, "default before an argument", |value| {
        call_of(value).arguments.swap(1, 2);
    });
    breaks(&named, 1, "default before an argument", |value| {
        call_of(value).arguments.swap(0, 1);
    });
    breaks(&named, 0, "arguments of an open call", |value| {
        call_of(value).target = Err(Open::Unread);
    });
    let twice = "argument given twice or to nothing";
    breaks(&named, 0, twice, |value| {
        call_of(value).arguments[0].parameter = 1;
    });
    breaks(&named, 0, twice, |value| {
        call_of(value).order.pop();
    });
    let shared = node("shared");
    breaks(&shared, 1, "invalid place argument", |value| {
        call_of(value).assigns = false;
    });
    breaks(&shared, 1, "copy without a shared place", |value| {
        call_of(value).arguments[0].pass = Pass::Value;
    });
    let placed = node("placed");
    breaks(&placed, 1, "copy without a shared place", |value| {
        call_of(value).arguments[0].pass = Pass::Value;
    });
    breaks(&placed, 2, "place index not held", |value| {
        call_of(value).arguments[0].pass = Pass::Place {
            indexed: false,
            beside: false,
        };
    });
    let compound = "invalid compound operand";
    breaks(&named, 0, compound, |value| {
        call_of(value).arguments[1].last = true;
    });
    breaks(&placed, 1, compound, |value| {
        call_of(value).arguments[0].last = true;
    });
    breaks(&named, 0, "two store keys", |value| {
        for argument in &mut call_of(value).arguments {
            argument.key = true;
        }
    });
}

/// EXPR-2. Ordering uses the same conservative rule as typed call arguments.
#[test]
fn hook_value_orders_fallible_operands() {
    use crate::code::ValueKind as K;
    let mut node = checked_node(VALUES, "checked");
    let choice = hook_value(&mut node, 3);
    let K::If(arms, _) = &choice.kind else {
        panic!()
    };
    assert!(choice.fails && arms.cond.fails);
    let mut choose = checked_node(VALUES, "choose");
    assert!(hook_value(&mut choose, 3).fails);
    let K::TestNull(input, ..) = &hook_value(&mut choose, 1).kind else {
        panic!()
    };
    assert!(!input.fails);
}

/// CTRL-10, FN-7. A nested exit leaves its owner, including inside a choice.
#[test]
fn hook_value_checks_choice_flow() {
    use crate::code::{Flow, ValueKind as K};
    let node = checked_node(VALUES, "branches");
    for index in [1, 0] {
        breaks(&node, index, "invalid choice flow", |value| {
            let K::If(_, flow) = &mut value.kind else {
                panic!()
            };
            *flow = Flow::Plain;
        });
    }
    breaks(&node, 1, "invalid block flow", |value| {
        let K::If(arms, _) = &mut value.kind else {
            panic!()
        };
        let K::Do(_, _, flow) = &mut arms.then.kind else {
            panic!()
        };
        *flow = Flow::Statements;
    });
}

/// TIME-9, END-7. A question needs the right endpoints and result.
#[test]
fn hook_value_checks_question_operands() {
    use crate::code::ValueKind as K;
    use hgl_analyser::hir::EndpointOperation::*;
    let node = checked_node(VALUES, "choose");
    for (op, inputs) in [
        (Modified, Some(vec![2])),
        (IsActive, None),
        (IsActive, Some(vec![0, 1])),
        (AllValid, Some(vec![0])),
        (LastModified, Some(vec![0])),
    ] {
        breaks(&node, 0, "invalid endpoint question", |value| {
            let K::And(left, _) = &mut value.kind else {
                panic!()
            };
            left.kind = K::Ask(op, inputs);
        });
    }
}

/// ERR-3, ERR-5, ERR-12. Both the container and its payload must agree.
#[test]
fn hook_value_checks_take_types() {
    use crate::code::ValueKind as K;
    use hgl_analyser::{Scalar, Type};
    let node = checked_node(VALUES, "checked");
    breaks(&node, 0, "invalid nullable take", |value| {
        let K::Take(_, of) = &mut value.kind else {
            panic!()
        };
        of.kind = K::Read(0);
        of.ty = node.locals[0].ty.clone();
    });
    breaks(&node, 0, "wrong read container", |value| {
        let K::Take(_, of) = &mut value.kind else {
            panic!()
        };
        of.kind = K::Read(0);
    });
    breaks(&node, 2, "invalid result take", |value| {
        let K::Take(how, _) = &mut value.kind else {
            panic!()
        };
        *how = crate::code::Taken::Error;
    });
    for (index, reason) in [
        (0, "invalid nullable take"),
        (1, "invalid result conversion"),
        (2, "invalid result take"),
    ] {
        breaks(&node, index, reason, |value| {
            value.ty = Type::Scalar(Scalar::Bool)
        });
    }
}

/// GEN-7, ERR-12. Preserve unresolved operand types until instantiation.
#[test]
fn hook_value_allows_open_takes() {
    use crate::code::ValueKind as K;
    let mut node = checked_node(VALUES, "checked");
    for index in [0, 2] {
        let K::Take(_, of) = &mut hook_value(&mut node, index).kind else {
            panic!()
        };
        of.ty = hgl_analyser::Type::Unknown;
    }
    assert_eq!(check::nodes(&[node]), Ok(()));
}

/// GEN-13a.2, TYPE-14. Placement keeps the declared optional type
/// even when the supplied constant is its non-null payload.
#[test]
fn hook_value_accepts_a_placed_nullable_constant() {
    use crate::code::{Constant, ValueKind as K};
    use hgl_analyser::{Scalar, Type, hir::Value as Literal};

    let mut node = checked_node(
        "module m
fn pick<const n: i64?>(x: i64) -> i64? { when { return n } }
fn use_pick(x: i64) -> i64? => pick<1>(x)
",
        "pick",
    );
    assert!(node.of.instance.is_some());
    let value = hook_value(&mut node, 0);
    assert_eq!(
        value.ty,
        Type::Nullable(Box::new(Type::Scalar(Scalar::I64)))
    );
    assert!(matches!(
        value.kind,
        K::Literal(Constant::Written(Literal::Int(1)))
    ));
    breaks(&node, 0, "wrong literal type", |value| {
        value.kind = K::Literal(Constant::Written(Literal::Bool(true)));
    });
}

/// TYPE-8, GEN-8, ERR-12. A placed constant can box an f64 directly.
/// An existing box needs no conversion and an optional box needs a read.
#[test]
fn hook_value_checks_boxed_generic_constants() {
    use crate::code::ValueKind as K;
    use hgl_analyser::{Scalar, Type};

    let mut node = checked_node(
        "module m
fn pick<const n: any>(x: f64) -> bool {
    when {
        let held = n
        return held == x
    }
}
fn use_pick(x: f64) -> bool => pick<1.0>(x)
",
        "pick",
    );
    let value = hook_value(&mut node, 0);
    let K::Convert(payload) = &value.kind else {
        panic!("expected a boxed constant");
    };
    let any = Type::Scalar(Scalar::Any);
    assert_eq!(value.ty, any);
    assert_eq!(payload.ty, Type::Scalar(Scalar::F64));
    for ty in [any.clone(), Type::nullable(any)] {
        breaks(&node, 0, "invalid widening", |value| {
            let K::Convert(payload) = &mut value.kind else {
                panic!()
            };
            payload.ty = ty;
        });
    }
}

/// GEN-8, ERR-12. A null instance supplies either a test or a typed null.
#[test]
fn hook_value_recognises_a_placed_null() {
    use crate::code::{Constant, ValueKind as K};

    let source = "module m
fn differs<const k: i64?>(x: i64?) -> bool { when { return x != k } }
fn limit<const k: i64?>(x: i64) -> i64? { when { return k } }
fn test_x(x: i64?) -> bool => differs<null>(x)
fn get_limit(x: i64) -> i64? => limit<null>(x)
";
    let mut differs = checked_node(source, "differs");
    assert!(matches!(
        hook_value(&mut differs, 0).kind,
        K::TestNull(_, false, _)
    ));
    let mut limit = checked_node(source, "limit");
    assert!(matches!(
        hook_value(&mut limit, 0).kind,
        K::Literal(Constant::PlacedNull)
    ));
}

/// ERR-12. Only the payload of a declared optional can be read by proof.
#[test]
fn hook_value_checks_proved_bindings() {
    use crate::code::{Value, ValueKind as K};
    use hgl_analyser::{Scalar, Type};

    fn proved(value: &mut Value) -> &mut Value {
        let K::If(arms, _) = &mut value.kind else {
            panic!()
        };
        let K::Do(_, Some(tail), _) = &mut arms.then.kind else {
            panic!()
        };
        assert!(matches!(tail.kind, K::Proved(1)));
        tail
    }

    let choose = checked_node(VALUES, "choose");
    breaks(&choose, 5, "invalid proved read", |value| {
        proved(value).kind = K::Proved(6);
    });
    breaks(&choose, 5, "invalid proved read", |value| {
        proved(value).ty = Type::Scalar(Scalar::I64);
    });
    breaks(&choose, 5, "missing read local", |value| {
        proved(value).kind = K::Proved(usize::MAX);
    });
}

/// EXPR-5, EXPR-6, TIME-9, ERR-12, ERR-15, CTRL-10. Break individual
/// operations, including the right of a short circuit and an arm's tail.
#[test]
fn a_broken_hook_value_fails_at_the_changed_operand() {
    use crate::code::{Tested, ValueKind as K};
    use hgl_analyser::{Scalar, Type, hir::EndpointOperation};

    let choose = checked_node(VALUES, "choose");
    breaks(&choose, 0, "invalid endpoint question", |value| {
        let K::And(left, _) = &mut value.kind else {
            panic!()
        };
        let K::Ask(op, _) = &mut left.kind else {
            panic!()
        };
        *op = EndpointOperation::Invalidate;
    });
    breaks(&choose, 0, "invalid logical operands", |value| {
        let K::And(_, right) = &mut value.kind else {
            panic!()
        };
        right.ty = Type::Scalar(Scalar::I64);
    });
    breaks(&choose, 0, "invalid negation", |value| {
        let K::And(_, right) = &mut value.kind else {
            panic!()
        };
        let K::Or(_, last) = &mut right.kind else {
            panic!()
        };
        let K::Not(operand) = &mut last.kind else {
            panic!()
        };
        operand.ty = Type::Scalar(Scalar::Str);
    });
    breaks(&choose, 1, "invalid null test", |value| {
        let K::TestNull(_, _, test) = &mut value.kind else {
            panic!()
        };
        *test = Tested::Present;
    });
    breaks(&choose, 4, "invalid widening", |value| {
        value.ty = Type::Scalar(Scalar::Bool);
    });
    breaks(&choose, 4, "wrong literal type", |value| {
        let K::Convert(operand) = &mut value.kind else {
            panic!()
        };
        operand.kind = K::Literal(crate::code::Constant::Written(
            hgl_analyser::hir::Value::Bool(true),
        ));
    });
    breaks(&choose, 5, "non-boolean value if", |value| {
        let K::If(arms, _) = &mut value.kind else {
            panic!()
        };
        arms.cond.ty = Type::Scalar(Scalar::I64);
    });
    let checked = checked_node(VALUES, "checked");
    breaks(&checked, 0, "unchecked take", |value| value.fails = false);
    breaks(&checked, 1, "invalid result conversion", |value| {
        let K::OrNull(result) = &mut value.kind else {
            panic!()
        };
        result.ty = Type::Scalar(Scalar::Bool);
    });
    breaks(&checked, 2, "invalid result take", |value| {
        let K::Take(_, result) = &mut value.kind else {
            panic!()
        };
        result.ty = Type::Scalar(Scalar::Bool);
    });
    let branches = checked_node(VALUES, "branches");
    breaks(&branches, 0, "unrecorded statements", |value| {
        let K::If(arms, _) = &mut value.kind else {
            panic!()
        };
        arms.then.changes = false;
    });
    breaks(&branches, 1, "return missing leave", |value| {
        let K::If(arms, _) = &mut value.kind else {
            panic!()
        };
        let K::Do(block, _, _) = &mut arms.then.kind else {
            panic!()
        };
        block.statements.pop();
    });
}

/// FMT-3, CTRL-10. An unresolved pattern drops the arguments, but a return
/// in one still determines the flow of the enclosing initializer.
#[test]
fn unresolved_format_keeps_argument_returns() {
    use std::fmt::Write;

    // Double the literal past the pattern reader's 64 KiB limit.
    let mut source = String::from("module m\nconst p0: str = \"x\"\n");
    for level in 1..=17 {
        let prev = level - 1;
        writeln!(source, "const p{level}: str = p{prev} + p{prev}").unwrap();
    }
    source.push_str(
        r#"const fn show(a: bool, b: bool) -> str {
    # LEX-9: result is reserved.
    let shown = if a { format(p17 + "{}", if b { return "early" } else { 1 }) } else { "" }
    return shown
}
"#,
    );
    let program = program(&[("m.hgl", &source)]);
    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    let lowered = crate::lower(&program, super::LIMITS, super::PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let module = program.module_index("m").unwrap();
    let id = (module, super::declaration(&program.modules[module], "show"));
    let function = lowered.functions.get(id, None).unwrap();
    assert_eq!(check::functions(std::slice::from_ref(function)), Ok(()));
    let dump = crate::print::functions(&lowered, Some(module));
    assert!(
        dump.lines()
            .any(|line| line.contains("format Unknown(") && line.ends_with(" exits")),
        "{dump}"
    );
}

/// Break each invariant of a value function separately (FN-1, FN-7, FN-20,
/// GEN-2).
#[test]
fn a_broken_function_fails_at_the_changed_fact() {
    use crate::code::{Function, Raises, StatementKind, ValueKind as K};

    let program = program(&[("m.hgl", include_str!("fixtures/functions/m.hgl"))]);
    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    let limits = CallableLimits {
        size: 128,
        total: usize::MAX,
        depth: 16,
        growth: 16,
    };
    let lowered = crate::lower(&program, limits, super::PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty());
    let module = program.modules.iter().position(|unit| unit.path == "m");
    let module = module.expect("the fixture module");
    let find = |name: &str| {
        let index = super::declaration(&program.modules[module], name);
        lowered.functions.get((module, index), None)
    };
    // GEN-2. A generic declaration is lowered by instance alone.
    assert!(find("first_of").is_none());
    let priced = find("priced").expect("a function");
    let breaks = |function: &Function, reason, change: fn(&mut Function)| {
        assert_eq!(check::functions(std::slice::from_ref(function)), Ok(()));
        let mut copy = function.clone();
        change(&mut copy);
        assert_eq!(check::functions(&[copy]), Err((0, reason)));
    };
    breaks(priced, "missing parameter", |f| f.locals.clear());
    breaks(priced, "wrong failure of a check", |f| {
        f.raises = Raises::GivesErr;
    });
    breaks(priced, "non-boolean check", |f| {
        f.checks[0].holds.ty = hgl_analyser::Type::Error;
    });
    // FN-20. A check reads the locals of the checks, not of the body.
    breaks(priced, "invalid let local", |f| f.checked.truncate(1));
    breaks(priced, "a function leaves a hook", |f| {
        f.body.statements[0].kind = StatementKind::Leave;
    });
    // CTRL-12, EXPR-3. Check the write inside the loop as well as its header.
    let visit = find("visit").expect("a function");
    breaks(visit, "invalid while condition", |f| {
        let StatementKind::While { cond, .. } = &mut f.body.statements[1].kind else {
            panic!("a while loop")
        };
        cond.ty = hgl_analyser::Type::Error;
    });
    breaks(visit, "invalid assignment", |f| {
        let StatementKind::While { body, .. } = &mut f.body.statements[1].kind else {
            panic!("a while loop")
        };
        let StatementKind::Set { local, .. } = &mut body.statements[0].kind else {
            panic!("a local assignment")
        };
        *local = usize::MAX;
    });
    let twice = find("twice").expect("a function");
    breaks(twice, "missing read local", |f| {
        let StatementKind::Give(Some(value)) = &mut f.body.statements[0].kind else {
            panic!("a value given")
        };
        value.kind = K::Read(9);
    });
    assert_eq!(
        check::functions(&[twice.clone(), twice.clone()]),
        Err((1, "duplicate function id"))
    );
}

/// FN-7. A hook publishes and leaves. It gives no value.
#[test]
fn a_hook_that_gives_a_value_fails() {
    let mut node = checked_node(
        "module m\nfn seen(x: i64) {\n    when { return }\n}\n",
        "seen",
    );
    let crate::nodes::Work::Handlers(handlers) = &mut node.work else {
        panic!("a node with handlers")
    };
    let statements = &mut handlers[0].body.code.statements;
    statements[0].kind = crate::code::StatementKind::Give(None);
    assert_eq!(check::nodes(&[node]), Err((0, "a hook gives a value")));
}

/// ERR-12, TYPE-9, TYPE-14: both comparisons test the input, even
/// when the second operand has already been proved present.
#[test]
fn repeated_null_tests_keep_the_binding() {
    use crate::code::{Tested, ValueKind as K};

    // TIME-1: a struct is read whole where it is all valid.
    for (ty, guard) in [
        ("Leg?", "all_valid(leg)"),
        ("atomic<Leg?>", ""),
        ("atomic<Leg?>?", ""),
    ] {
        let mut node = checked_node(
            &format!(
                "module m
struct Leg {{ id: str }}
fn seen(leg: {ty}) -> bool {{
    when {guard} {{ return leg != null && leg == null }}
}}
"
            ),
            "seen",
        );
        let K::And(left, right) = &hook_value(&mut node, 0).kind else {
            panic!("expected two tests for {ty}")
        };
        assert!(matches!(
            left.kind,
            K::TestNull(_, false, Tested::Binding(0))
        ));
        let K::TestNull(read, true, Tested::Binding(0)) = &right.kind else {
            panic!("expected a repeated binding test for {ty}")
        };
        assert!(matches!(read.kind, K::Proved(0)));
        assert_eq!(read.ty.to_string(), "Leg");
        breaks(&node, 0, "invalid proved read", |value| {
            let K::And(_, right) = &mut value.kind else {
                unreachable!()
            };
            let K::TestNull(read, ..) = &mut right.kind else {
                unreachable!()
            };
            read.ty = hgl_analyser::Type::Scalar(hgl_analyser::Scalar::Bool);
        });
        // The proved read has the type `Leg`, as that of an omission would.
        breaks(&node, 0, "invalid null test", |value| {
            let K::And(_, right) = &mut value.kind else {
                unreachable!()
            };
            let K::TestNull(_, _, test) = &mut right.kind else {
                unreachable!()
            };
            *test = Tested::Present;
        });
    }
}

/// GEN-7, TYPE-14, ERR-12: a generic hook tests the value held by
/// the input. A nullable payload is tested through its binding.
#[test]
fn a_generic_null_test_distinguishes_omission_from_a_nullable_value() {
    use crate::code::{Tested, ValueKind as K};

    for (ty, expected) in [
        ("rolling_window<i64, 3, 2>", Tested::Optional),
        ("tuple<rolling_window<i64, 3, 2>, i64>", Tested::Present),
        ("atomic<list<i64>>", Tested::Present),
        ("tuple<atomic<list<i64>>, i64>", Tested::Present),
        // TYPE-12: a struct is an ordinary value type by its fields (#4168).
        ("Box<atomic<list<i64>>>", Tested::Present),
        ("Recent", Tested::Present),
        ("Box<i64>", Tested::Binding(0)),
        ("atomic<list<i64>?>", Tested::Binding(0)),
        ("list<i64>", Tested::Binding(0)),
    ] {
        let source = format!(
            "module m
struct Box<T> {{ value: T }}
struct Recent {{ prices: rolling_window<i64, 3, 2> }}
fn present<V>(x: V?) -> bool {{
    when valid([]) {{ return valid(x) && x != null }}
}}
fn seen(x: {ty}) -> bool => present<{ty}>(x)
"
        );
        let mut node = checked_node(&source, "present");
        let K::And(_, right) = &hook_value(&mut node, 0).kind else {
            panic!("expected a short circuit for {ty}")
        };
        let K::TestNull(_, false, test) = &right.kind else {
            panic!("expected a null test for {ty}")
        };
        assert_eq!(*test, expected, "{ty}");
        breaks(&node, 0, "invalid null test", |value| {
            let K::And(_, right) = &mut value.kind else {
                unreachable!()
            };
            let K::TestNull(_, _, test) = &mut right.kind else {
                unreachable!()
            };
            *test = match expected {
                Tested::Binding(_) => Tested::Present,
                _ => Tested::Binding(0),
            };
        });
    }
}

/// TYPE-12, TYPE-14, ERR-12: validity does not refine a nullable value. When
/// V? marks omission, the hook needs no implicit nullable read of V, also
/// where a field of V is what is no ordinary value (#4168).
#[test]
fn an_unrefined_atomic_input_has_no_nullable_take() {
    use crate::code::ValueKind as K;
    // TIME-1, GEN-7q: a struct is read whole where it is all valid.
    for (ty, held, bound, guard) in [
        ("atomic<list<i64>>", "list<i64>", "", "valid(x)"),
        (
            "Box<atomic<list<i64>>>",
            "Box<list<i64>>",
            "requires V in struct",
            "all_valid(x)",
        ),
    ] {
        let source = format!(
            "module m
struct Box<T> {{ value: T }}
fn unwrap<V>(x: V?) -> V {bound} {{ when {guard} {{ return x }} }}
fn seen(x: {ty}) -> {ty} => unwrap<{ty}>(x)
"
        );
        let mut node = checked_node(&source, "unwrap");
        let read = hook_value(&mut node, 0);
        assert!(matches!(read.kind, K::Read(0)), "{ty}: {:?}", read.kind);
        assert_eq!(read.ty.to_string(), held);
    }
}

/// TYPE-12, TYPE-14, ERR-12: nor has the read that a null test proves (#4168).
#[test]
fn a_proved_read_of_an_omission_has_no_nullable_to_take() {
    use crate::code::{Tested, ValueKind as K};
    // TIME-1, GEN-7q: a struct is read whole where it is all valid.
    for (ty, held, bound, guard) in [
        ("atomic<list<i64>>", "list<i64>", "", ""),
        (
            "Box<atomic<list<i64>>>",
            "Box<list<i64>>",
            "requires V in struct",
            "all_valid(other) && all_valid(x)",
        ),
    ] {
        let source = format!(
            "module m
struct Box<T> {{ value: T }}
fn keep<V>(other: V, x: V?) -> V {bound} {{ when {guard} {{ return if x != null {{ x }} else {{ other }} }} }}
fn seen(x: {ty}) -> {ty} => keep<{ty}>(x, x)
"
        );
        let mut node = checked_node(&source, "keep");
        let K::If(arms, _) = &hook_value(&mut node, 0).kind else {
            panic!("expected a choice for {ty}");
        };
        assert!(
            matches!(arms.cond.kind, K::TestNull(_, false, Tested::Present)),
            "{ty}: {:?}",
            arms.cond.kind
        );
        let mut read = &arms.then;
        while let K::Do(_, Some(tail), _) = &read.kind {
            read = tail;
        }
        assert!(matches!(read.kind, K::Read(1)), "{ty}: {:?}", read.kind);
        assert_eq!(read.ty.to_string(), held);
    }
}

/// RED-2, TYPE-14, ERR-12: the tree's optional zero is tested and then
/// read under the proof, even for a tree with no positions.
#[test]
fn tree_reductions_lower_with_an_atomic_member_or_field() {
    let program = program(&[(
        "m.hgl",
        r#"module m
struct Box<T> { value: T }
fn take_last<T>(left: T, right: T) -> T => right
fn boxes(items: list<Box<atomic<list<i64>>>, 3>) -> Box<atomic<list<i64>>> =>
    reduce{associative: true}(take_last, items)
fn full(items: list<atomic<list<i64>>, 3>) -> atomic<list<i64>> =>
    reduce{associative: true}(take_last, items)
fn empty_tree(items: list<tuple<atomic<list<i64>>, i64>, 0>, zero: tuple<atomic<list<i64>>, i64>) -> tuple<atomic<list<i64>>, i64> =>
    reduce{associative: true}(take_last, items, zero)
"#,
    )]);
    let limits = CallableLimits {
        size: 200_000,
        total: 2_000_000,
        depth: 512,
        growth: 64,
    };
    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    let lowered = crate::lower(&program, limits, super::PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert!(lowered.nodes.iter().next().is_some());
    for node in lowered.nodes.iter() {
        assert_eq!(check::nodes(std::slice::from_ref(node)), Ok(()));
    }
    // GEN-16b: a Box of an atomic is no value, so core selects the zero in a
    // graph, `if zero != null { zero }`, and no hook tests it. The branch gives
    // the connection itself, with no step that takes a payload from it.
    let zeros: Vec<_> = (lowered.graphs.bodies())
        .filter_map(|(id, body)| {
            let typed = lowered.graphs.typed(&program, &lowered.instances, id);
            let ((module, index), signature, _) = typed?;
            let name = &program.modules[module].declarations[index].name;
            let zero = signature.parameters.first()?.ty.to_string();
            (name == "tree_reduction_zero" && zero == "Box<atomic<list<i64>>>?").then_some(body)
        })
        .collect();
    let [Ok(zero)] = zeros.as_slice() else {
        panic!("expected one zero of a Box, found {}", zeros.len())
    };
    let steps = zero
        .graph
        .body
        .iter()
        .flat_map(|statement| &statement.steps);
    let branches: Vec<_> = steps
        .filter_map(|step| match step {
            Step::Selection(selection) => Some(&selection.branches),
            _ => None,
        })
        .flatten()
        .collect();
    assert!(
        (branches.iter())
            .any(|branch| matches!(branch.sources.as_slice(), [Operand::Local { local: 0 }])),
        "{branches:?}"
    );
}

/// #1042 rule 3, CTRL-10: a block that ends in a statement that is one step
/// alone takes nothing the block has not, as any other does.
#[test]
fn a_whole_statement_does_not_hide_what_its_block_gives() {
    use hgl_analyser::{Scalar, Type};

    let program = program(&[("m.hgl", SOURCE)]);
    let module = program.module_index("m").expect("module m");
    let at = program.modules[module].declarations[0].at;
    let run = |from: Operand| Run {
        steps: vec![Step::Block(Block {
            at,
            body: vec![Statement {
                at,
                steps: vec![Step::Reserve(0)],
                ends: false,
                discarded_call: false,
            }],
            from: Some(from),
            gives: Some(Output::Value {
                name: Temp(0),
                ty: Type::Scalar(Scalar::I64),
            }),
            shared: None,
        })],
        result: Operand::Temp { name: Temp(0) },
    };
    let scope = Scope {
        locals: 1,
        inputs: 0,
    };
    assert_eq!(
        run_broken(&run(Operand::Input { index: 0 }), scope),
        [located("run/step 0/body/0/statement", 0, Rule::NoInput(0))]
    );
    let control = run_broken(&run(Operand::Local { local: 0 }), scope);
    assert!(control.is_empty(), "{control:?}");
}

/// TYPE-3. A struct converts to a parent at any depth, and neither to a child
/// of its own, nor to a sibling, nor to a struct of another family.
#[test]
fn a_struct_widens_to_its_parents_alone() {
    let program = program(&[(
        "m.hgl",
        "module m
abstract struct Shape { area: f64 }
abstract struct Flat : Shape {}
struct Square : Flat { side: f64 }
struct Round : Shape { radius: f64 }
struct Other { area: f64 }
const fn of(shape: Shape, flat: Flat, square: Square, round: Round, other: Other) -> f64 => 1.0
",
    )]);
    let of = signature(&program, "m", "of");
    let [shape, flat, square, round, other] = [0, 1, 2, 3, 4].map(|at| &of.parameters[at].ty);
    for (child, parent) in [
        (square, flat),
        (square, shape),
        (flat, shape),
        (round, shape),
    ] {
        assert!(check::widens(&program, child, parent), "{child:?}");
        assert!(!check::widens(&program, parent, child), "{child:?}");
    }
    for (one, another) in [(square, round), (round, flat), (other, shape)] {
        assert!(!check::widens(&program, one, another), "{one:?}");
        assert!(!check::widens(&program, another, one), "{one:?}");
    }
}
