//! Tests of the plan of an eval's run (`runs`, #1950): where a target
//! finds it, what the checker holds of it, and the printed form of a
//! refused one.

use hgl_analyser::hir::{ExprKind, walk_statements};
use hgl_diagnostics::{Diagnostics, Location};

use super::program;
use crate::check::{self, Rule};
use crate::instances::CallableLimits;
use crate::print::Printer;
use crate::reasons;
use crate::runs::{Given, RunPlan};
use crate::wire::Unwritten;

const LIMITS: CallableLimits = CallableLimits {
    size: 128,
    depth: 16,
    growth: 16,
};

const FIXTURE: &str = include_str!("fixtures/runs/m.hgl");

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
    let lowered = crate::lower(&program, LIMITS, &mut diagnostics);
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

/// The plan of the first eval of the fixture's test `written`.
fn first_plan() -> (hgl_analyser::Program, RunPlan) {
    let program = program(&[("runs/m.hgl", FIXTURE)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, &mut diagnostics);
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
    let scope = check::Scope {
        locals: 0,
        inputs: plan.given.len() + 1,
    };
    let extra = plan.given[0].clone();
    plan.given.push(extra);
    let violations = check::plan(&plan, scope).expect_err("an input not taken");
    assert!(
        violations
            .iter()
            .any(|violation| violation.rule == Rule::Taken(1))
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

/// A refused run prints as its reason and place: no program the analyser
/// accepts reaches one today, since each refusal of `runs` guards a form
/// the analyser rejects first.
#[test]
fn a_refused_run_prints_its_reason() {
    let (program, plan) = first_plan();
    let refused: Result<RunPlan, Unwritten> = Err(Unwritten {
        at: plan.at,
        reason: &reasons::REPLAY_INSTANCE,
        parameter: Some("i64".to_string()),
        instance: None,
    });
    let printed = Printer::new(&program).plan(&refused);
    let at = format!(
        "@{}:{}..{}",
        plan.at.file.index(),
        plan.at.span.start,
        plan.at.span.end
    );
    assert_eq!(
        printed,
        format!("run unwritten(REPLAY_INSTANCE {at} parameter i64)\n")
    );
}
