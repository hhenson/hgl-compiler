//! Tests of the plan of an eval's run (`runs`, #1950): where a target
//! finds it, what the checker holds of it, and the printed form of a
//! refused one.

use hgl_analyser::hir::{ExprKind, Stmt, walk_statements};
use hgl_diagnostics::{Diagnostics, Location};

use super::{PASSES, program};
use crate::check::{self, Rule};
use crate::instances::CallableLimits;
use crate::instances::Instances;
use crate::print::Printer;
use crate::reasons;
use crate::runs::{Given, Mode, Other, RunPlan, Runs, Side, TestStatement, TraceKind};
use crate::selection::Step;
use crate::wire::readers::Readers;
use crate::wire::{Operand, Unwritten, Wire, Wired};

const LIMITS: CallableLimits = CallableLimits {
    size: 128,
    depth: 16,
    growth: 16,
};

const FIXTURE: &str = include_str!("fixtures/runs/m.hgl");

const APPLICATION: &str = include_str!("fixtures/runs/app/m.hgl");

/// Every eval of the fixture's test `test`, by where it is written.
fn evals(program: &hgl_analyser::Program, test: usize) -> Vec<Location> {
    let unit = program.module("m").expect("module m");
    let body = unit.test_bodies[test].as_ref().expect("a test body");
    let mut found = Vec::new();
    walk_statements(&body.statements, &mut |value| {
        if matches!(value.kind, ExprKind::Eval { .. }) {
            found.push(value.at);
        }
    });
    found
}

/// CEVAL-1: each eval of a test, one given as another's trace among
/// them, has a plan at the place it is written; a place with none gives
/// none (TST-5).
#[test]
fn each_eval_has_a_plan_where_it_is_written() {
    let program = program(&[("runs/m.hgl", FIXTURE)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    let module = program
        .modules
        .iter()
        .position(|unit| unit.path == "m")
        .expect("module m");
    let unit = &program.modules[module];
    let recorded = unit
        .tests
        .iter()
        .position(|test| test.name == "recorded")
        .expect("test recorded");
    let places = evals(&program, recorded);
    // The eval given as the trace of another is an eval of its own.
    assert_eq!(places.len(), 4);
    for at in &places {
        let plan = lowered.runs.eval(module, recorded, *at);
        assert!(matches!(plan, Some(Ok(plan)) if plan.at == *at), "{at:?}");
    }
    assert!(
        lowered
            .runs
            .eval(module, recorded, unit.tests[recorded].at)
            .is_none()
    );
    // The outer eval of the nested pair replays the inner one's value,
    // which may fail, so the run holds it and the default after it (EXPR-2).
    let outer = lowered
        .runs
        .eval(module, recorded, places[2])
        .and_then(|plan| plan.as_ref().ok())
        .expect("the outer plan");
    assert!(outer.sequenced);
    assert!(matches!(
        outer.given.as_slice(),
        [Given::Replayed(replayed), Given::Held { .. }]
            if matches!(replayed.trace, crate::runs::Trace::Value(_))
    ));
}

/// The index of module `m` and of its test `name`.
fn test_of(program: &hgl_analyser::Program, name: &str) -> (usize, usize) {
    let module = program
        .modules
        .iter()
        .position(|unit| unit.path == "m")
        .expect("module m");
    let test = program.modules[module]
        .tests
        .iter()
        .position(|test| test.name == name)
        .expect("the test");
    (module, test)
}

/// EXPR-3, CEVAL-1: a compound assignment keeps its place and a copy of
/// it in the call it makes, so a walk of the test meets the eval in the
/// place twice; it is one eval, with one plan.
#[test]
fn an_eval_in_a_compound_assignment_has_one_plan() {
    let program = program(&[("runs/m.hgl", FIXTURE)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    let (module, compound) = test_of(&program, "compound");
    let places = evals(&program, compound);
    assert_eq!(places.len(), 2);
    assert_eq!(places[0], places[1]);
    let (_, plans) = lowered
        .runs
        .tests()
        .find(|(key, _)| *key == (module, compound))
        .expect("the plans of compound");
    assert_eq!(plans.len(), 1);
    assert!(matches!(&plans[0].1, Ok(plan) if plan.at == places[0]));
}

/// CEVAL-2: with no instance of core's `replay`, the run is planned and
/// its replay refused; the refusal prints inside the plan.
#[test]
fn a_replay_with_no_instance_is_refused_in_its_plan() {
    let program = program(&[("runs/m.hgl", FIXTURE)]);
    let (module, written) = test_of(&program, "written");
    let runs = Runs::of(&program, &Instances::default(), &Readers::default(), PASSES);
    let plan = runs
        .eval(module, written, evals(&program, written)[0])
        .expect("a plan")
        .as_ref()
        .expect("a run");
    let [Given::Replayed(replayed), ..] = plan.given.as_slice() else {
        panic!("a replay first: {:?}", plan.given);
    };
    assert!(
        matches!(
            &replayed.replay,
            Err(refused) if refused.reason.name == reasons::REPLAY_INSTANCE.name
        ),
        "{:?}",
        replayed.replay
    );
    let printed = Printer::new(&program).plan(&Ok(plan.clone()));
    assert!(
        printed.contains(" unwritten(REPLAY_INSTANCE @"),
        "{printed}"
    );
}

/// UNIT-14, RUN-1, RUN-6: an application's run statement has a plan:
/// its argument and the default left out held, in that order, where
/// each may fail (EXPR-2); every field of its bounds the injected
/// `run_config`'s; its result recorded and compared with nothing.
#[test]
fn an_application_has_the_plan_of_its_run_statement() {
    let program = program(&[("runs/app/m.hgl", APPLICATION)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    let (module, unit) = program
        .modules
        .iter()
        .enumerate()
        .find(|(_, unit)| unit.path == "m")
        .expect("module m");
    let run = unit.run_body.as_ref().expect("a run statement");
    let plan = lowered
        .runs
        .application(module)
        .expect("a plan")
        .as_ref()
        .expect("a run");
    assert_eq!(plan.at, run.at);
    assert!(plan.sequenced);
    assert!(matches!(plan.mode, Mode::Simulation));
    assert!(matches!(
        plan.given.as_slice(),
        [
            Given::Held {
                value: Operand::Value { .. },
                ..
            },
            Given::Held {
                value: Operand::Default { parameter: 1, .. },
                ..
            }
        ]
    ));
    let inherited = plan.bounds.inherited.expect("an inherited configuration");
    assert_eq!(run.locals[inherited].name, "run_config");
    assert!(plan.bounds.given.is_empty());
    assert!(matches!(&plan.record, Some(record) if !record.whole && record.record.is_ok()));
    assert!(check::plan(plan, run.locals.len()).is_ok());
    // A module with no run statement has no application's plan.
    let core = program.core().expect("core");
    assert!(lowered.runs.application(core).is_none());
}

/// RUN-1, NATIVE-1, NATIVE-7: an application's native entry is wired as
/// a temporal call, never lifted: with no provider's body it is refused
/// in its place (`WIRE_NATIVE`), after its arguments are held, each of
/// which may fail (EXPR-2). Its inputs go untaken, which the checker
/// allows of a refused call.
#[test]
fn an_applications_native_entry_is_a_held_call() {
    let source = concat!(
        "application m\n",
        "const divisor: i64 = 2\n",
        "native fn source(const a: i64, const b: i64) -> i64\n",
        "eval source(a: 6 // divisor, b: 7 // divisor)\n",
    );
    let program = program(&[("m.hgl", source)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    let (module, unit) = program
        .modules
        .iter()
        .enumerate()
        .find(|(_, unit)| unit.path == "m")
        .expect("module m");
    let run = unit.run_body.as_ref().expect("a run statement");
    let plan = lowered
        .runs
        .application(module)
        .expect("a plan")
        .as_ref()
        .expect("a run");
    assert!(plan.sequenced);
    assert_eq!(plan.given.len(), 2);
    let call = plan.call.as_ref().expect("a run");
    assert!(
        matches!(
            call.steps.as_slice(),
            [Step::Wire(Wire {
                what: Wired::Alias { of: Err(refused), .. },
                ..
            })] if refused.reason.name == reasons::WIRE_NATIVE.name
        ),
        "{}",
        Printer::new(&program).plan(&Ok(plan.clone()))
    );
    assert!(check::plan(plan, run.locals.len()).is_ok());
}

/// The plan of the first eval of the fixture's test `written`.
fn first_plan() -> (hgl_analyser::Program, RunPlan) {
    let program = program(&[("runs/m.hgl", FIXTURE)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    let module = program
        .modules
        .iter()
        .position(|unit| unit.path == "m")
        .expect("module m");
    let (_, plans) = lowered
        .runs
        .tests()
        .find(|((owner, _), _)| *owner == module)
        .expect("a test of m with evals");
    let plan = plans[0].1.clone().expect("a plan");
    drop(lowered);
    (program, plan)
}

/// #1950: a run's call takes each input its plan gives exactly once.
#[test]
fn the_checker_finds_an_input_the_call_does_not_take() {
    let (_, mut plan) = first_plan();
    let extra = plan.given[0].clone();
    plan.given.push(extra);
    let violations = check::plan(&plan, 0).expect_err("an input not taken");
    let last = plan.given.len() - 1;
    assert!(
        violations
            .iter()
            .any(|violation| violation.rule == Rule::Taken(last))
    );
}

/// #1950: no two plans of a test stand at one place.
#[test]
fn the_checker_finds_two_plans_at_one_place() {
    let (_, plan) = first_plan();
    let plans = vec![(plan.at, Ok(plan.clone())), (plan.at, Ok(plan))];
    let violations = check::plans::<Unwritten>(&plans, 0).expect_err("a shared place");
    assert!(
        violations
            .iter()
            .any(|violation| violation.rule == Rule::SharedRun)
    );
}

/// A refused run prints as its reason and place. No program the analyser
/// accepts reaches one with the instances lowering finds, so the refusal
/// is made here.
#[test]
fn a_refused_run_prints_its_reason() {
    let (program, plan) = first_plan();
    let refused: Result<RunPlan, Unwritten> = Err(Unwritten {
        at: plan.at,
        reason: &reasons::EVAL_TARGET,
        parameter: None,
        instance: None,
    });
    let printed = Printer::new(&program).plan(&refused);
    let at = format!(
        "@{}:{}..{}",
        plan.at.file, plan.at.span.start, plan.at.span.end
    );
    assert_eq!(printed, format!("run unwritten(EVAL_TARGET {at})\n"));
}

/// TST-3, TST-8: a test that is `eval`s and nothing else gives their plans in
/// the order it runs them, one written as another's trace not among them. Any
/// other statement is named by its place, and so is a `bind`, which the
/// test's body does not hold (SVC-11).
#[test]
fn a_test_of_bare_evals_gives_their_plans_in_order() {
    let source = "module m
fn kept(value: i64) -> i64 => value
test none { }
test two {
    eval kept([1])
    eval kept(eval kept([2]))
}
test asserts {
    eval kept([1])
    assert eval kept([1]) == [1]
}
test names {
    let seen = eval kept([1])
}
feed prices() -> i64
adaptor still serves prices { prices = 0 }
test binds {
    bind still
    eval kept([1])
    assert true
}
test only {
    bind still
}
";
    let program = program(&[("m.hgl", source)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    let lines = |name: &str| {
        let (module, test) = test_of(&program, name);
        let line = |at| program.line_of(at).unwrap();
        let plans = lowered.runs.bare(&program, module, test).map_err(line)?;
        assert!(plans.iter().all(|(_, plan)| plan.is_ok()));
        Ok(plans.iter().map(|(at, _)| line(*at)).collect())
    };
    assert_eq!(lines("none"), Ok(vec![]));
    assert_eq!(lines("two"), Ok(vec![5, 6]));
    assert_eq!(lines("asserts"), Err(10));
    assert_eq!(lines("names"), Err(13));
    assert_eq!(lines("binds"), Err(18));
    assert_eq!(lines("only"), Err(23));
}

/// TST-3, TST-4, TST-10, TST-16, SVC-11: bindings precede the body,
/// runs within `raises` stay there, and value assertions keep their evals.
#[test]
fn golden_of_test_statements() {
    let source = r#"module m
feed prices() -> i64
adaptor still serves prices { prices = 0 }
fn divide(x: i64) -> i64 => 12 // x
const fn first(seen: list<tuple<datetime, i64>>) -> i64 => seen[0][1]
test mixed {
    bind still
    let seen = eval divide([0s: 2])
    let saved = seen
    assert saved != [0s: 7]
    assert eval divide([3]) == eval divide([3])
    assert raises("numeric.division_by_zero") {
        eval divide([4])
        eval divide([0])
    }
    assert first(eval divide([6])) == 2
}
test values {
    let n = 1
    assert n == 1
}
"#;
    let program = program(&[("m.hgl", source)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let printed = crate::print::lowered(&lowered);
    let start = printed.find("=== runs").unwrap();
    let end = printed.find("=== services").unwrap_or(printed.len());
    let runs = &printed[start..end];
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/tests/goldens/test_statements.lowered");
    if std::env::var_os("HGL_UPDATE_GOLDENS").is_some() {
        std::fs::write(file, runs).unwrap();
    } else {
        assert_eq!(runs, std::fs::read_to_string(file).unwrap());
    }
}

/// TST-3, TST-4, TST-17: a branch's statements are reachable by place
/// without promoting them to statements of the enclosing test.
#[test]
fn nested_comparisons_stay_in_their_branch() {
    let source = "module m
fn pass(x: i64) -> i64 => x
integration_test nested {
    run pass([1])
    if true {
        let seen = eval pass([2])
        assert seen == [2]
    }
}
";
    let program = program(&[("m.hgl", source)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    let (module, test) = test_of(&program, "nested");
    let plan = lowered.runs.test(module, test).unwrap();
    let &[run, branch] = plan.statements.as_slice() else {
        panic!("only the run and the branch");
    };
    assert!(matches!(plan.statement(run), Some(TestStatement::Bare)));
    assert!(
        matches!(lowered.runs.eval(module, test, run), Some(Ok(run)) if run.mode == Mode::RealTime)
    );
    assert!(matches!(
        plan.statement(branch),
        Some(TestStatement::Other(Other::Value))
    ));
    let body = program.modules[module].test_bodies[test].as_ref().unwrap();
    let mut found = Vec::new();
    hgl_analyser::hir::walk_statement_nodes(&body.statements, &mut |node| {
        if let hgl_analyser::hir::Node::Statement(statement) = node {
            let at = crate::statement::statement_at(statement, &body.locals);
            found.push(plan.statement(at).unwrap());
        }
    });
    assert!(matches!(found.as_slice(), [
        _, _,
        TestStatement::Let { local, value: Some(Side::Eval(_)) },
        TestStatement::Compare { left: Side::Local(read), right: Side::Cells { .. }, negated: false }
    ] if local == read));
}

/// CTRL-10, TST-16: the conditional supplies a trace through value code.
/// Its evals are expressions inside a single trace binding.
#[test]
fn a_conditional_trace_keeps_its_binding() {
    let source = "module m
fn pass(x: i64) -> i64 => x
test conditional {
    let seen = if true { eval pass([1]) } else { eval pass([2]) }
    assert seen == [1]
}
";
    let program = program(&[("m.hgl", source)]);
    let (module, test) = test_of(&program, "conditional");
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    let plan = lowered.runs.test(module, test).unwrap();
    let &[binding, comparison] = plan.statements.as_slice() else {
        panic!("expected just a binding and a comparison");
    };
    assert!(matches!(
        (plan.statement(binding), plan.statement(comparison)),
        (Some(TestStatement::Let { local, value: None }),
         Some(TestStatement::Compare { left: Side::Local(read), .. })) if local == read
    ));
    assert!(crate::print::lowered(&lowered).contains("let seen#0 = value expression"));
}

/// TST-14, TST-16: an alias needs the recording's result and diagnostic
/// place. As in a_refused_run_prints_its_reason, simulate a refused eval
/// and check that neither binding asks the target to write a trace type.
#[test]
fn trace_aliases_follow_the_run_even_when_refused() {
    let source = "module m
fn pass(x: i64) -> i64 => x
test copied {
    let seen = eval pass([1])
    let saved = seen
    assert saved == seen
}
";
    let program = program(&[("m.hgl", source)]);
    let (module, test) = test_of(&program, "copied");
    let body = program.modules[module].test_bodies[test].as_ref().unwrap();
    let mut diagnostics = Diagnostics::new();
    let mut lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    let runs = &mut lowered.runs;
    let plan = runs.test(module, test).unwrap();
    let at = evals(&program, test)[0];
    let run = runs.eval(module, test, at).unwrap().as_ref().unwrap();
    let [
        Stmt::Declare { local: seen, .. },
        Stmt::Declare { local: saved, .. },
        ..,
    ] = body.statements.as_slice()
    else {
        panic!("expected a binding and its alias");
    };
    for &local in [seen, saved] {
        let origin = plan.trace_origin(local, &body.locals).unwrap();
        assert_eq!(origin.kind, TraceKind::Recording);
        assert_eq!(origin.at, run.call_at);
        assert_eq!(origin.ty, &run.record.as_ref().unwrap().ty);
    }
    *runs.plans_mut().next().unwrap() = Err(Unwritten {
        at,
        reason: &reasons::EVAL_TARGET,
        parameter: None,
        instance: None,
    });
    let plan = runs.test(module, test).unwrap();
    for &local in [seen, saved] {
        assert!(plan.trace_origin(local, &body.locals).is_none());
    }
}

/// CTRL-10, TST-3, TST-8, TST-17: a discarded block tail becomes a
/// statement when its enclosing branch or block is emitted. An expression
/// used to initialise a binding is not a discarded tail.
#[test]
fn discarded_tails_have_actions_without_becoming_top_level_runs() {
    let source = "module m
fn pass(x: i64) -> i64 => x
integration_test tails {
    if true { run pass([1]) } else if false { eval pass([2]) } else { eval pass([0]) }
    { eval pass([3]) }
    let seen = { eval pass([4]) }
    assert { seen } == eval pass([4])
}
";
    let program = program(&[("m.hgl", source)]);
    let (module, test) = test_of(&program, "tails");
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    let plan = lowered.runs.test(module, test).unwrap();
    let body = program.modules[module].test_bodies[test].as_ref().unwrap();
    let Stmt::Expr(branch) = &body.statements[0] else {
        panic!("expected the outer if");
    };
    let ExprKind::If { otherwise, .. } = &branch.kind else {
        panic!("expected the outer if");
    };
    let alternative = crate::graphs::alternative_statements(otherwise.as_deref());
    assert!(matches!(
        plan.statement_for(&alternative[0], &body.locals),
        Some(TestStatement::Other(Other::Value))
    ));
    let places = evals(&program, test);
    assert_eq!(places.len(), 6);
    for &at in &places[..4] {
        assert!(matches!(plan.statement(at), Some(TestStatement::Bare)));
    }
    assert!(plan.statement(places[4]).is_none());
    let &[_, _, binding, comparison] = plan.statements.as_slice() else {
        panic!("only the four outer statements");
    };
    // TST-4, TST-16: the empty blocks keep the trace and comparison.
    assert!(
        matches!(plan.statement(binding), Some(TestStatement::Let { value: Some(Side::Eval(at)), .. }) if *at == places[4])
    );
    assert!(
        matches!(plan.statement(comparison), Some(TestStatement::Compare { left: Side::Local(_), right: Side::Eval(at), .. }) if *at == places[5])
    );
}
