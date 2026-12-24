//! A check of what holds of lowering's values (#1949; #1042, "What holds
//! of them").
//!
//! ```text
//! a place --[wire, selection]--> Run, Step --[check]--> Ok, or the rules broken
//! ```
//!
//! Lowering gives a run of steps for each place a target asks about.
//! Each run, and each child graph and pass inside one, has its own temp
//! space. This module checks, in each space:
//!
//! * **One writer** (#1042 rule 3): a temp is given by one step, and
//!   its number is that step's position ([`wire::Temp`]).
//! * **One reader** (#1042 rule 3): a temp is taken exactly once, by a
//!   later step of the same space or by the run's result.
//! * **Operands exist**: a local is one of the body's, a temp was given
//!   by an earlier step, and a held input is one of those supplied: the
//!   caller's held inputs, or a child's, one for each input its parent
//!   gives it (a capture's inputs, a map's callback slots, a
//!   reduction's accumulator, member and captures). A child's boundary
//!   numbers each of those once.
//! * **A statement whole**: [`Step::Evaluate`], [`Step::Reserve`],
//!   [`Step::Leave`] and [`Step::Refused`] are each the one step of a
//!   statement, and no connection is in what is evaluated outside its
//!   [`Inside`]s, whose places differ.
//! * **An arm gives** what its [`Choice`] does: one connection, taken in
//!   its last statement, where the choice gives one, and none otherwise. A
//!   [`Block`] too. A choice's keys are those of its form, and nothing
//!   follows a statement that ends its run (CTRL-5).
//! * **Typed tree where #1657 leaves it**: [`Step::Hir`] stands only
//!   before the lowered steps of a selection's branch or a composition
//!   pass.
//! * **A selection's value**: one [`selection::value`] gives is `%0`,
//!   taken once by the run around it.
//! * **A run's plan** ([`RunPlan`], #1950): its call takes each
//!   input the plan gives exactly once, and no two plans of a test
//!   stand at one place.
//!
//! Lowering's entries call [`debug_run`] and its siblings, which check
//! every run and child they give in a debug build and panic on a
//! broken rule; `cargo test --workspace` runs the check over every
//! fixture and golden. A release build checks nothing.

use std::fmt;

use hgl_analyser::hir::{Expr, ExprKind, LocalId, Node, Stmt, walk_block_nodes_if};

use crate::choice::{Block, Choice};
use crate::each::{Each, Over};
use crate::graphs::{returning, value_statements};
use crate::runs::RunPlan;
use crate::selection::{self, Form, Graph, Key, Output, Selection, Site, Step};
use crate::statement::{Inside, Ordinary, Statement};
use crate::wire::{
    Binding, Call, Input, KeyedMap, MapSource, Operand, Parent, Parts, Reduction, Run, Selector,
    Temp, Unwritten, Wire, Wired,
};

/// What a temp space may name, beyond the temps of its own steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scope {
    /// The number of locals of the body the value was lowered in.
    pub locals: usize,
    /// The number of inputs the caller or the child's boundary supplies
    /// ([`Operand::Input`]).
    pub inputs: usize,
}

/// One rule a lowered value breaks, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    /// The temp space: `run`, then each step and child graph on the way
    /// to it, as `run/step 2/child`.
    pub path: String,
    /// The step of that space, or its length for the run's result.
    pub step: usize,
    /// The rule broken.
    pub rule: Rule,
}

/// A rule of lowering's values (#1042, "What holds of them"; #1657).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// A step gives a temp whose number is not the step's position.
    Misnumbered(u32),
    /// A temp is given by two steps, or twice by one.
    TwoWriters(u32),
    /// A temp is given and never taken.
    Unread(u32),
    /// A temp is taken more than once.
    ReadTwice(u32),
    /// An operand names a temp no earlier step of its space gives.
    NoTemp(u32),
    /// An operand names a local the body does not have.
    NoLocal(usize),
    /// An operand names an input the caller does not supply.
    NoInput(usize),
    /// A child graph's boundary does not number each input its parent
    /// supplies exactly once ([`Captures`](crate::selection::Captures)).
    Boundary,
    /// A typed-tree statement stands where a step is drawn (#1657).
    HirStep,
    /// A step that is a statement whole stands in a run of steps.
    Whole,
    /// What is evaluated is no ordinary statement, or holds a connection.
    Evaluated,
    /// An arm or a block gives a connection where its step does not, or none
    /// where it does.
    Gives,
    /// An arm's key is none its choice's form has, or follows the last one.
    ArmKey,
    /// A statement follows one that holds what follows it.
    Ended,
    /// Two entries of one place's value code that wire are at one location.
    SharedInside,
    /// A run's call does not take the input its plan gives exactly once.
    Taken(usize),
    /// Two plans of one test stand at the same place (#1950).
    SharedRun,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.rule {
            Rule::Misnumbered(temp) => format!("gives %{temp}, which is not its position"),
            Rule::TwoWriters(temp) => format!("gives %{temp}, given already"),
            Rule::Unread(temp) => format!("gives %{temp}, which nothing takes"),
            Rule::ReadTwice(temp) => format!("takes %{temp}, taken already"),
            Rule::NoTemp(temp) => format!("takes %{temp}, which no earlier step gives"),
            Rule::NoLocal(local) => format!("names local #{local}, which the body lacks"),
            Rule::NoInput(index) => format!("takes in#{index}, which is not supplied"),
            Rule::Boundary => "has a child whose boundary is not its parent's inputs".to_string(),
            Rule::HirStep => "is a typed-tree statement where a step is drawn".to_string(),
            Rule::Whole => "is a whole statement in a run of steps".to_string(),
            Rule::Evaluated => "evaluates no ordinary statement".to_string(),
            Rule::Gives => "has an arm or a block that gives other than it does".to_string(),
            Rule::ArmKey => "has an arm for a key its form has not".to_string(),
            Rule::Ended => "is after the statement that ends its run".to_string(),
            Rule::SharedInside => "has two places that wire at one location".to_string(),
            Rule::Taken(index) => format!("takes in#{index} other than once"),
            Rule::SharedRun => "is a run at the place of another".to_string(),
        };
        write!(f, "{} step {}: {what}", self.path, self.step)
    }
}

/// Checks a run lowering gives.
pub fn run(run: &Run, scope: Scope) -> Result<(), Vec<Violation>> {
    let mut checker = Checker::default();
    checker.space("run", &run.steps, &[&run.result], scope, false);
    checker.finish()
}

/// Checks a statement [`statement::lower`](crate::statement::lower)
/// gives: a run of steps, or one step that is the statement whole.
pub fn statement(statement: &Statement, scope: Scope) -> Result<(), Vec<Violation>> {
    let mut checker = Checker::default();
    checker.statement(statement, &[], scope);
    checker.finish()
}

/// True for a statement of value code that gives and takes no connection
/// outside `inside`, what of it wires (#1042).
fn evaluated(statement: &Stmt, inside: &[Inside]) -> bool {
    let form = matches!(
        statement,
        Stmt::Declare { .. }
            | Stmt::Assign { .. }
            | Stmt::AssignPlace { .. }
            | Stmt::Expr(_)
            | Stmt::Inject { .. }
            | Stmt::Return { value: Some(_), .. }
    );
    form && ordinary(std::slice::from_ref(statement), None, inside)
}

/// True where value code holds no connection outside `inside`. A list's
/// entries are not looked at: they have names of their own.
fn ordinary(statements: &[Stmt], value: Option<&Expr>, inside: &[Inside]) -> bool {
    let mut connection = false;
    walk_block_nodes_if(statements, value, &mut |node| {
        let Node::Expression(value) = node else {
            return true;
        };
        // One that returns from the graph, or has a path with no value, is
        // the target's to refuse.
        let apart = matches!(value.kind, ExprKind::If { .. } | ExprKind::Block { .. })
            && (inside.iter().any(|entry| entry.at == value.at)
                || returning(Some(value))
                || value_statements(value).is_none());
        connection |= value.is_connection() && !apart;
        !apart && !matches!(value.kind, ExprKind::ListComprehension { .. })
    });
    !connection
}

/// Checks a selection [`selection::value`] gives: the one step of a
/// run whose result is its `%0`, beside any locals it rebinds (CTRL-4),
/// and each branch's graph.
pub fn selection(selection: &Selection, scope: Scope) -> Result<(), Vec<Violation>> {
    let mut checker = Checker::default();
    checker.path.push("selection".to_string());
    let mut space = Space {
        scope,
        written: vec![false],
        reads: vec![0],
        inputs: vec![0; scope.inputs],
        step: 0,
    };
    checker.selection(selection, scope);
    checker.give(&mut space, &selection.gives);
    space.step = 1;
    checker.operand(&mut space, &Operand::Temp { name: Temp(0) });
    checker.unread(&space);
    checker.path.pop();
    checker.finish()
}

/// Checks a run's plan, read in a body with `locals` locals: its call,
/// whose inputs are the plan's `given`, each taken exactly once. A
/// call lowering refuses, a native one with no provider's body
/// (NATIVE-7), is a refusal in its place that takes nothing: there an
/// input may go untaken, though none is taken twice.
pub fn plan(plan: &RunPlan, locals: usize) -> Result<(), Vec<Violation>> {
    let mut checker = Checker::default();
    // The plan states its inputs once, in `given`: the call's scope is
    // counted from it, not supplied beside it.
    let scope = Scope {
        locals,
        inputs: plan.given.len(),
    };
    if let Ok(run) = &plan.call {
        checker.space("run", &run.steps, &[&run.result], scope, false);
        let refused = run.steps.iter().any(|step| {
            matches!(
                step,
                Step::Wire(Wire {
                    what: Wired::Alias { of: Err(_), .. },
                    ..
                })
            )
        });
        for (index, taken) in std::mem::take(&mut checker.taken).into_iter().enumerate() {
            if taken > 1 || (taken == 0 && !refused) {
                checker.violations.push(Violation {
                    path: "run".to_string(),
                    step: run.steps.len(),
                    rule: Rule::Taken(index),
                });
            }
        }
    }
    checker.finish()
}

/// Checks the plans of one test: each plan, and that no two stand at
/// one place.
pub fn plans<E>(
    plans: &[(hgl_diagnostics::Location, Result<RunPlan, E>)],
    locals: usize,
) -> Result<(), Vec<Violation>> {
    let mut violations = Vec::new();
    for (index, (at, plan)) in plans.iter().enumerate() {
        if plans[..index].iter().any(|(other, _)| other == at) {
            violations.push(Violation {
                path: format!("runs/{index}"),
                step: 0,
                rule: Rule::SharedRun,
            });
        }
        if let Ok(plan) = plan
            && let Err(found) = self::plan(plan, locals)
        {
            violations.extend(found);
        }
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

/// In a debug build, panics where the plans of a test break a rule.
pub(crate) fn debug_runs(plans: &[crate::runs::Planned], site: &Site) {
    if cfg!(debug_assertions) {
        fail(self::plans(plans, site.locals.len()), || {
            let printer = crate::print::Printer::new(site.program)
                .with_instances(site.instances)
                .with_locals(site.locals);
            plans.iter().map(|(_, plan)| printer.plan(plan)).collect()
        });
    }
}

/// The scope of a value lowered at `site` with `inputs` held inputs.
fn scope(site: &Site, inputs: usize) -> Scope {
    Scope {
        locals: site.locals.len(),
        inputs,
    }
}

/// In a debug build, panics where `result` breaks a rule.
pub(crate) fn debug_run(result: &Result<Run, Unwritten>, site: &Site, inputs: usize) {
    if cfg!(debug_assertions)
        && let Ok(value) = result
    {
        fail(run(value, scope(site, inputs)), || {
            crate::print::Printer::new(site.program)
                .with_instances(site.instances)
                .with_locals(site.locals)
                .run(value)
        });
    }
}

/// In a debug build, panics where a statement breaks a rule.
pub(crate) fn debug_statement(value: &Statement, site: &Site) {
    if cfg!(debug_assertions) {
        fail(statement(value, scope(site, 0)), || {
            crate::print::Printer::new(site.program)
                .with_locals(site.locals)
                .statement(value)
        });
    }
}

/// In a debug build, panics where a selection breaks a rule.
pub(crate) fn debug_selection(
    result: &Option<Result<Selection, selection::Unwritten>>,
    site: &Site,
) {
    if cfg!(debug_assertions)
        && let Some(Ok(value)) = result
    {
        fail(selection(value, scope(site, 0)), || {
            crate::print::Printer::new(site.program)
                .with_locals(site.locals)
                .selection(value)
        });
    }
}

fn fail(checked: Result<(), Vec<Violation>>, printed: impl FnOnce() -> String) {
    if let Err(violations) = checked {
        let lines: Vec<_> = violations.iter().map(ToString::to_string).collect();
        panic!(
            "lowering broke a rule of its values (#1042):\n{}\n{}",
            lines.join("\n"),
            printed()
        );
    }
}

/// The violations found so far, and the path to the space being read.
#[derive(Default)]
struct Checker {
    violations: Vec<Violation>,
    path: Vec<String>,
    /// How often the outermost space took each of its inputs.
    taken: Vec<usize>,
}

/// One temp space: who gives each temp and how often it is taken.
struct Space {
    scope: Scope,
    written: Vec<bool>,
    reads: Vec<usize>,
    /// How often each input is taken.
    inputs: Vec<usize>,
    step: usize,
}

impl Checker {
    fn finish(self) -> Result<(), Vec<Violation>> {
        if self.violations.is_empty() {
            Ok(())
        } else {
            Err(self.violations)
        }
    }

    fn report(&mut self, step: usize, rule: Rule) {
        self.violations.push(Violation {
            path: self.path.join("/"),
            step,
            rule,
        });
    }

    /// Checks one statement, whose `tail` operands take what it gives.
    fn statement(&mut self, statement: &Statement, tail: &[&Operand], scope: Scope) {
        self.path.push("statement".to_string());
        let whole = match statement.steps.as_slice() {
            [Step::Evaluate(evaluate)] => {
                if !evaluated(&evaluate.statement, &evaluate.inside) {
                    self.report(0, Rule::Evaluated);
                }
                self.inside(&evaluate.inside, 0, scope);
                true
            }
            [Step::Reserve(local)] => {
                if *local >= scope.locals {
                    self.report(0, Rule::NoLocal(*local));
                }
                true
            }
            [Step::Leave | Step::Refused { .. }] => true,
            _ => false,
        };
        self.path.pop();
        if !whole {
            self.space("statement", &statement.steps, tail, scope, false);
        }
    }

    /// Checks `body`, a run of statements, of which the last gives `from`.
    fn body(&mut self, label: String, body: &[Statement], from: Option<&Operand>, scope: Scope) {
        self.path.push(label);
        for (index, statement) in body.iter().enumerate() {
            let last = index + 1 == body.len();
            if statement.ends && !last {
                self.report(index + 1, Rule::Ended);
            }
            self.path.push(index.to_string());
            let tail: Vec<_> = from.filter(|_| last).into_iter().collect();
            self.statement(statement, &tail, scope);
            self.path.pop();
        }
        self.path.pop();
    }

    /// Checks what of the value code of the step at `step` wires.
    fn inside(&mut self, inside: &[Inside], step: usize, scope: Scope) {
        for (index, entry) in inside.iter().enumerate() {
            if inside[..index].iter().any(|other| other.at == entry.at) {
                self.report(step, Rule::SharedInside);
            }
            self.body(format!("inside {index}"), &entry.body, None, scope);
        }
    }

    /// Value code a step or an operand holds.
    fn value(&mut self, space: &Space, value: &Ordinary) {
        if !ordinary(&[], Some(&value.value), &value.inside) {
            self.report(space.step, Rule::Evaluated);
        }
        self.path.push(format!("step {}", space.step));
        let scope = Scope {
            inputs: 0,
            ..space.scope
        };
        self.inside(&value.inside, space.step, scope);
        self.path.pop();
    }

    fn local(&mut self, space: &Space, local: LocalId) {
        if local >= space.scope.locals {
            self.report(space.step, Rule::NoLocal(local));
        }
    }

    fn choice(&mut self, space: &mut Space, choice: &Choice) {
        self.value(space, &choice.on);
        for &local in &choice.binds {
            self.local(space, local);
        }
        for (number, arm) in choice.arms.iter().enumerate() {
            let last = number + 1 == choice.arms.len();
            let known = match (choice.form, &arm.key) {
                (Form::If, Key::Condition(value)) => *value == (number == 0) && number < 2,
                (Form::Switch, Key::Label(_)) => true,
                (Form::Switch, Key::Default | Key::Unmatched) => last,
                _ => false,
            };
            if !known {
                self.report(space.step, Rule::ArmKey);
            }
            if arm.gives.is_some() != choice.gives.is_some() {
                self.report(space.step, Rule::Gives);
            }
            self.within(
                space,
                format!("arm {number}"),
                &arm.body,
                arm.gives.as_ref(),
            );
        }
    }

    fn block(&mut self, space: &mut Space, block: &Block) {
        if block.from.is_some() != block.gives.is_some() {
            self.report(space.step, Rule::Gives);
        }
        self.within(space, "body".to_string(), &block.body, block.from.as_ref());
    }

    /// The statements `body` of the step at `space.step`. They share its
    /// graph's locals, and none of its inputs or temps.
    fn within(&mut self, space: &Space, label: String, body: &[Statement], from: Option<&Operand>) {
        if from.is_some() && body.is_empty() {
            self.report(space.step, Rule::Gives);
        }
        self.path.push(format!("step {}", space.step));
        let scope = Scope {
            inputs: 0,
            ..space.scope
        };
        self.body(label, body, from, scope);
        self.path.pop();
    }

    /// Checks `steps` as one temp space whose `tail` operands take what
    /// they give after the last step. `hir` allows [`Step::Hir`] before
    /// the first lowered step, where the walk writes it first.
    fn space(&mut self, label: &str, steps: &[Step], tail: &[&Operand], scope: Scope, hir: bool) {
        self.path.push(label.to_string());
        let mut space = Space {
            scope,
            written: vec![false; steps.len()],
            reads: vec![0; steps.len()],
            inputs: vec![0; scope.inputs],
            step: 0,
        };
        // The walk writes only the typed-tree statements that lead a
        // pass or a branch (`emit/graphs.rs`), so none may follow a step.
        let mut leading = hir;
        for (index, step) in steps.iter().enumerate() {
            space.step = index;
            if matches!(step, Step::Hir(_)) {
                if !leading {
                    self.report(index, Rule::HirStep);
                }
            } else {
                leading = false;
            }
            self.step(&mut space, step);
            self.give(&mut space, outputs(step));
        }
        space.step = steps.len();
        for operand in tail {
            self.operand(&mut space, operand);
        }
        self.unread(&space);
        if self.path.len() == 1 {
            self.taken = space.inputs;
        }
        self.path.pop();
    }

    /// The temps the step at `space.step` gives (#1042 rule 3).
    fn give(&mut self, space: &mut Space, outputs: &[Output]) {
        let index = space.step;
        for output in outputs {
            let Output::Value { name, .. } = output else {
                continue;
            };
            let temp = name.0;
            if temp as usize != index {
                self.report(index, Rule::Misnumbered(temp));
            } else if space.written[index] {
                self.report(index, Rule::TwoWriters(temp));
            } else {
                space.written[index] = true;
            }
        }
    }

    /// Each temp of `space` given and never taken, blamed on its writer.
    fn unread(&mut self, space: &Space) {
        for (temp, written) in space.written.iter().enumerate() {
            if *written && space.reads[temp] == 0 {
                let name = u32::try_from(temp).expect("a run fits in a source file");
                self.report(temp, Rule::Unread(name));
            }
        }
    }

    fn step(&mut self, space: &mut Space, step: &Step) {
        let at = space.step;
        match step {
            Step::Wire(wire) => self.wire(space, wire),
            Step::KeyedMap(map) => self.keyed_map(space, map),
            Step::Reduction(reduction) => self.reduction(space, reduction),
            Step::Selection(selection) => {
                self.path.push(format!("step {at}"));
                self.selection(selection, space.scope);
                self.path.pop();
            }
            Step::Each(each) => self.each(space, each),
            Step::Choice(choice) => self.choice(space, choice),
            Step::Block(block) => self.block(space, block),
            Step::Evaluate(_) | Step::Reserve(_) | Step::Leave | Step::Refused { .. } => {
                self.report(at, Rule::Whole);
            }
            Step::Hir(_) => {}
        }
    }

    fn wire(&mut self, space: &mut Space, wire: &Wire) {
        match &wire.what {
            Wired::Lifted { lifted } => {
                self.call(space, &lifted.call);
                for fallback in lifted.admits.iter().flatten().flat_map(|a| &a.fallback) {
                    self.operand(space, fallback);
                }
            }
            Wired::Child { of, by, .. } => {
                self.result(space, of);
                match &**by {
                    Selector::Followed { key, .. } => self.result(space, key),
                    Selector::At(index) => self.value(space, index),
                    Selector::Member { .. } => {}
                }
            }
            Wired::Made { parts, .. } => match &**parts {
                Parts::Entries(entries) => {
                    for entry in entries {
                        self.result(space, entry);
                    }
                }
                Parts::Compound { part, .. } => self.result(space, part),
                Parts::Replaced { place, part } => {
                    if let Ok(replacement) = place {
                        self.operand(space, &replacement.root);
                    }
                    self.result(space, part);
                }
            },
            Wired::Read { of, other, .. } => {
                self.result(space, of);
                if let Some(other) = other {
                    self.result(space, other);
                }
            }
            Wired::Capture { capture } => {
                for input in &capture.inputs {
                    self.result(space, &input.from);
                }
                // ERR-7: the child takes each input that crosses the boundary.
                self.child(space, "child", &capture.child, capture.inputs.len());
            }
            Wired::Captured { capture, .. } => self.operand(space, capture),
            Wired::Alias { of } | Wired::View { of, .. } => self.result(space, of),
            Wired::Call { call } => self.call(space, call),
            Wired::Constant { value, .. } => self.operand(space, value),
            Wired::Silent { .. } => {}
        }
    }

    fn call(&mut self, space: &mut Space, call: &Call) {
        // EXPR-2: the target takes them in written order; each is taken once.
        for Input { from, .. } in &call.inputs {
            self.result(space, from);
        }
    }

    fn keyed_map(&mut self, space: &mut Space, map: &KeyedMap) {
        for parent in map.keys.iter().chain(&map.join) {
            self.parent(space, parent);
        }
        for input in &map.inputs {
            match &input.source {
                MapSource::Key => {}
                MapSource::Split(parent)
                | MapSource::Whole(parent)
                | MapSource::Configured(parent) => self.parent(space, parent),
                MapSource::Captured(from) => self.result(space, from),
            }
        }
        // MAP-9: the child takes one input for each callback slot.
        self.child(space, "child", &map.child, map.inputs.len());
    }

    fn reduction(&mut self, space: &mut Space, reduction: &Reduction) {
        self.parent(space, &reduction.list);
        self.parent(space, &reduction.seed);
        for binding in &reduction.captures {
            self.binding(space, binding);
        }
        // RED-5, FN-14: the accumulator, the member, then each capture.
        let inputs = 2 + reduction.captures.len();
        self.child(space, "child", &reduction.child, inputs);
    }

    fn selection(&mut self, selection: &Selection, scope: Scope) {
        for (number, branch) in selection.branches.iter().enumerate() {
            self.path.push(format!("branch {number}"));
            self.graph("body", &branch.body, Scope { inputs: 0, ..scope }, true);
            self.path.pop();
        }
    }

    fn each(&mut self, space: &mut Space, each: &Each) {
        match &each.over {
            Over::Children { list, .. } => self.result(space, list),
            Over::Range { lower, upper } => {
                self.value(space, lower);
                self.value(space, upper);
            }
            Over::Values(value) | Over::While(value) => self.value(space, value),
            Over::Positions { .. } => {}
        }
        let tail: Vec<_> = each.entry.iter().map(|entry| &entry.from).collect();
        self.path.push(format!("step {}", space.step));
        let scope = Scope {
            inputs: 0,
            ..space.scope
        };
        self.space("pass", &each.pass, &tail, scope, true);
        self.path.pop();
    }

    /// A child graph of the step at `space.step`, with its own temps,
    /// given the `inputs` its parent supplies. Its boundary numbers each
    /// of them once, as a connection or as configuration.
    fn child(&mut self, space: &Space, label: &str, graph: &Graph, inputs: usize) {
        let mut numbered: Vec<usize> = graph
            .captures
            .inputs
            .iter()
            .chain(&graph.captures.configured)
            .copied()
            .collect();
        numbered.sort_unstable();
        if !numbered.iter().copied().eq(0..inputs) {
            self.report(space.step, Rule::Boundary);
        }
        self.path.push(format!("step {}", space.step));
        let scope = Scope {
            inputs,
            ..space.scope
        };
        self.graph(label, graph, scope, false);
        self.path.pop();
    }

    fn graph(&mut self, label: &str, graph: &Graph, scope: Scope, hir: bool) {
        // A graph's outputs are its parent's names; its steps give them.
        self.space(label, &graph.steps, &[], scope, hir);
    }

    fn parent(&mut self, space: &mut Space, parent: &Parent) {
        self.binding(space, &parent.binding);
    }

    fn binding(&mut self, space: &mut Space, binding: &Binding) {
        self.result(space, &binding.from);
    }

    fn result(&mut self, space: &mut Space, result: &Result<Operand, Unwritten>) {
        if let Ok(operand) = result {
            self.operand(space, operand);
        }
    }

    fn operand(&mut self, space: &mut Space, operand: &Operand) {
        let at = space.step;
        match operand {
            Operand::Local { local } if *local >= space.scope.locals => {
                self.report(at, Rule::NoLocal(*local));
            }
            Operand::Temp { name } => {
                let temp = name.0 as usize;
                if temp >= at || !space.written[temp] {
                    self.report(at, Rule::NoTemp(name.0));
                } else if space.reads[temp] > 0 {
                    space.reads[temp] += 1;
                    self.report(at, Rule::ReadTwice(name.0));
                } else {
                    space.reads[temp] = 1;
                }
            }
            Operand::Input { index } if *index >= space.scope.inputs => {
                self.report(at, Rule::NoInput(*index));
            }
            Operand::Input { index } => space.inputs[*index] += 1,
            Operand::Value { value } => self.value(space, value),
            _ => {}
        }
    }
}

/// What a step gives in its space and its parent's.
fn outputs(step: &Step) -> &[Output] {
    match step {
        Step::Wire(wire) => wire.gives.as_slice(),
        Step::KeyedMap(map) => std::slice::from_ref(&map.gives),
        Step::Reduction(reduction) => std::slice::from_ref(&reduction.gives),
        Step::Selection(selection) => &selection.gives,
        Step::Each(each) => each
            .entry
            .as_ref()
            .map_or(&[], |entry| std::slice::from_ref(&entry.gives)),
        Step::Choice(choice) => choice.gives.as_slice(),
        Step::Block(block) => block.gives.as_slice(),
        Step::Evaluate(_)
        | Step::Reserve(_)
        | Step::Leave
        | Step::Refused { .. }
        | Step::Hir(_) => &[],
    }
}
