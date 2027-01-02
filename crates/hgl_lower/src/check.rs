//! A check of what holds of lowering's values (#1949; #1042, "What holds
//! of them").
//!
//! ```text
//! a place --[wire, statement]--> Run, Statement --[check]--> Ok, or the rules broken
//! ```
//!
//! Lowering gives a run of steps for each place a target asks about.
//! Each run, and each statement of a graph, a child or a pass inside one,
//! has its own temp space. This module checks, in each space:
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
//! * **A branch gives** a source for each output of its [`Selection`]
//!   (CTRL-4), taken in its last statement, but for the graph's own result,
//!   which its statements return, and for a branch that fails (CTRL-6).
//! * **A called child is its call**: the graph of a map, a reduction or a
//!   capture is one statement, whose last step is the call (MAP-1, RED-5,
//!   ERR-7).
//! * **A dispatch call chooses** from the arms it has, each of which takes
//!   every input of the call (GEN-39e).
//! * **An ask** of a mesh has its key as a connection, and each option fixed,
//!   in the order declared (MESH-1, MESH-9).
//! * **The meshes of a run** ([`meshes`]): each choice names an implementation,
//!   and each mesh that the run asks is in one group, with all that it asks in
//!   line (MESH-8).
//! * **A run's plan** ([`RunPlan`], #1950): its call takes each
//!   input the plan gives exactly once, and no two plans of a test
//!   stand at one place.
//!
//! Lowering's entries call [`debug_run`] and its siblings, which check
//! every run and child they give in a debug build and panic on a
//! broken rule; `cargo test --workspace` runs the check over every
//! fixture and golden. A release build checks nothing.

use hgl_analyser::{EndpointShapes, Program, Type};
use std::fmt;

use hgl_analyser::hir::{Expr, ExprKind, LocalId, Node, Stmt, walk_block_nodes_if};

use crate::choice::{Block, Choice};
use crate::each::{Each, Over};
use crate::graphs::{returning, value_statements};
use crate::runs::RunPlan;
use crate::selection::{Form, Graph, Key, Output, Selection, Site, Step};
use crate::statement::{Inside, Ordinary, Statement};
use crate::wire::{
    Binding, Call, Dispatched, Input, KeyedMap, MapSource, Operand, Parent, Parts, Position,
    Reduction, Run, Selector, Unwritten, Wire, Wired,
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
    /// The child of a map, a reduction or a capture is not one call.
    Called,
    /// A step that is a statement whole stands in a run of steps.
    Whole,
    /// What is evaluated is no ordinary statement, or holds a connection.
    Evaluated,
    /// An arm, a block or a branch does not give what its step does.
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
    /// A dispatch call names an arm that it has not, or an arm does not take
    /// each of its inputs (GEN-39e).
    Dispatched,
    /// An ask of a mesh has a fixed key, or an option that is not fixed, is
    /// out of order or is the key (MESH-1, MESH-9).
    Asked,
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
            Rule::Called => "has a called child that is not one call".to_string(),
            Rule::Whole => "is a whole statement in a run of steps".to_string(),
            Rule::Evaluated => "evaluates no ordinary statement".to_string(),
            Rule::Gives => {
                "has an arm, a block or a branch that gives other than it does".to_string()
            }
            Rule::ArmKey => "has an arm for a key its form has not".to_string(),
            Rule::Ended => "is after the statement that ends its run".to_string(),
            Rule::SharedInside => "has two places that wire at one location".to_string(),
            Rule::Taken(index) => format!("takes in#{index} other than once"),
            Rule::SharedRun => "is a run at the place of another".to_string(),
            Rule::Dispatched => "chooses other than from its arms".to_string(),
            Rule::Asked => "asks a mesh with a key or an option out of its place".to_string(),
        };
        write!(f, "{} step {}: {what}", self.path, self.step)
    }
}

/// Checks a run lowering gives.
pub fn run(run: &Run, scope: Scope) -> Result<(), Vec<Violation>> {
    let mut checker = Checker::default();
    checker.space("run", &run.steps, &[&run.result], scope);
    checker.finish()
}

/// Checks a graph's body, whole ([`GraphBody`](crate::body::GraphBody)): an
/// anonymous function's is checked where it is lowered.
pub fn graph(graph: &Graph, scope: Scope) -> Result<(), Vec<Violation>> {
    let mut checker = Checker::default();
    checker.body("graph".to_string(), &graph.body, &[], scope);
    checker.finish()
}

/// Checks one statement of a graph: a run of steps, or one step that is the
/// statement whole.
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
        let apart = match value.kind {
            ExprKind::If { .. } | ExprKind::Block { .. } => {
                inside.iter().any(|entry| entry.at == value.at)
                    || returning(Some(value))
                    || value_statements(value).is_none()
            }
            // EXPR-34.8: what it asks is a connection, which `inside` wires.
            ExprKind::StructTest { .. } | ExprKind::CastPresence { .. } => {
                inside.iter().any(|entry| entry.at == value.at)
            }
            _ => false,
        };
        connection |= value.is_connection() && !apart;
        // EXPR-34.8–9: a test of a struct asks its connection as the graph is
        // built, and takes no value from it.
        !apart
            && !matches!(
                value.kind,
                ExprKind::ListComprehension { .. }
                    | ExprKind::StructTest { .. }
                    | ExprKind::CastPresence { .. }
            )
    });
    !connection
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
        checker.space("run", &run.steps, &[&run.result], scope);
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

/// In a debug build, panics where a graph's body breaks a rule.
pub(crate) fn debug_graph(value: &Graph, site: &Site) {
    if cfg!(debug_assertions) {
        fail(graph(value, scope(site, 0)), || {
            crate::print::Printer::new(site.program)
                .with_instances(site.instances)
                .with_locals(site.locals)
                .graph(value)
        });
    }
}

/// TYPE-3: whether a struct `of` may stand where a `wanted` is expected: it is
/// one, or inherits from it. Any other pair of types is for the checker of the
/// converted value, which has no program to ask for the parents.
pub(crate) fn widens(program: &Program, of: &Type, wanted: &Type) -> bool {
    use hgl_analyser::NamedKind;
    let is_struct = |ty: &Type| {
        matches!(
            ty,
            Type::Named {
                kind: NamedKind::Struct,
                ..
            }
        )
    };
    !is_struct(of)
        || !is_struct(wanted)
        || of == wanted
        || crate::types::inherits(program, of, wanted)
}

/// In a debug build, panics where a struct is converted to one that is not its
/// parent.
pub(crate) fn debug_widening(program: &Program, of: &Type, wanted: &Type) {
    debug_assert!(
        widens(program, of, wanted),
        "{of:?} does not inherit from {wanted:?}"
    );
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
            self.space("statement", &statement.steps, tail, scope);
        } else if !tail.is_empty() {
            // Such a step gives no temp, and what is taken after it is held to
            // the same as after any other.
            self.space("statement", &[], tail, scope);
        }
    }

    /// Checks `body`, a run of statements, in the last of which `from` are
    /// taken.
    fn body(&mut self, label: String, body: &[Statement], from: &[&Operand], scope: Scope) {
        self.path.push(label);
        for (index, statement) in body.iter().enumerate() {
            let last = index + 1 == body.len();
            if statement.ends && !last {
                self.report(index + 1, Rule::Ended);
            }
            self.path.push(index.to_string());
            self.statement(statement, if last { from } else { &[] }, scope);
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
            self.body(format!("inside {index}"), &entry.body, &[], scope);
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
                (Form::Switch, Key::Label(..)) => true,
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
                &Vec::from_iter(&arm.gives),
            );
        }
    }

    fn block(&mut self, space: &mut Space, block: &Block) {
        if block.from.is_some() != block.gives.is_some() {
            self.report(space.step, Rule::Gives);
        }
        let from = Vec::from_iter(&block.from);
        self.within(space, "body".to_string(), &block.body, &from);
    }

    /// The statements `body` of the step at `space.step`. They share its
    /// graph's locals, and none of its inputs or temps.
    fn within(&mut self, space: &Space, label: String, body: &[Statement], from: &[&Operand]) {
        if !from.is_empty() && body.is_empty() {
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
    /// they give after the last step.
    fn space(&mut self, label: &str, steps: &[Step], tail: &[&Operand], scope: Scope) {
        self.path.push(label.to_string());
        let mut space = Space {
            scope,
            written: vec![false; steps.len()],
            reads: vec![0; steps.len()],
            inputs: vec![0; scope.inputs],
            step: 0,
        };
        for (index, step) in steps.iter().enumerate() {
            space.step = index;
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
            Step::Selection(selection) => self.selection(space, selection),
            Step::Each(each) => self.each(space, each),
            Step::Choice(choice) => self.choice(space, choice),
            Step::Block(block) => self.block(space, block),
            Step::Evaluate(_) | Step::Reserve(_) | Step::Leave | Step::Refused { .. } => {
                self.report(at, Rule::Whole);
            }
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
                    Selector::Followed { key, .. } | Selector::Entry { key, .. } => {
                        self.result(space, key);
                    }
                    Selector::At { index, .. } => self.value(space, index),
                    Selector::Member { .. } | Selector::Payload { .. } => {}
                }
            }
            Wired::Made { parts, .. } => match &**parts {
                Parts::Entries(entries) => {
                    for entry in entries {
                        self.result(space, entry);
                    }
                }
                Parts::Members(members) => {
                    for member in members {
                        self.result(space, &member.from);
                    }
                }
                Parts::Keyed(entries) => {
                    for (key, entry) in entries {
                        self.operand(space, key);
                        self.result(space, entry);
                    }
                }
                Parts::Compound { part, .. } => self.result(space, part),
                Parts::Replaced { place, part } => {
                    if let Ok(replacement) = place {
                        for position in replacement.positions() {
                            if let Position::Indexed { key, .. } = position {
                                self.result(space, key);
                            }
                            if let Position::At(index) = position {
                                self.value(space, index);
                            }
                        }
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
                // ERR-7, ERR-8. Restart is evaluated in the parent before the inputs.
                if let Some(restart) = &capture.restart {
                    self.operand(space, restart);
                }
                for input in &capture.inputs {
                    self.result(space, &input.from);
                }
                // ERR-7: the child takes each input that crosses the boundary.
                self.child(space, "child", &capture.child, capture.inputs.len());
            }
            Wired::Captured { capture, .. } => self.operand(space, capture),
            Wired::Alias { of }
            | Wired::Struct { of, .. }
            | Wired::View { of, .. }
            | Wired::Unsized { of, .. } => self.result(space, of),
            Wired::Call { call } => self.call(space, call),
            Wired::Ask { ask } => {
                // MESH-9, condition 2: each option is fixed as the graph is
                // built, and is one of its own. The key is a connection.
                let options = || ask.options.iter();
                let fixed = options().all(|option| option.constant.is_some());
                let ordered = options().is_sorted_by(|a, b| a.parameter < b.parameter);
                let own = options().all(|option| option.parameter != ask.key.parameter);
                if ask.key.constant.is_some() || !fixed || !ordered || !own {
                    self.report(space.step, Rule::Asked);
                }
                for input in ask.inputs() {
                    self.result(space, &input.from);
                }
            }
            Wired::Constant { value, .. } => self.operand(space, value),
            Wired::Silent { .. } => {}
        }
    }

    fn call(&mut self, space: &mut Space, call: &Call) {
        // EXPR-2: the target takes them in written order; each is taken once.
        for Input { from, .. } in &call.inputs {
            self.result(space, from);
        }
        if let Some(dispatched) = &call.dispatch
            && !chooses(dispatched, call.inputs.len())
        {
            self.report(space.step, Rule::Dispatched);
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
        if let Some(seed) = &reduction.seed {
            self.parent(space, seed);
        }
        for binding in &reduction.captures {
            self.binding(space, binding);
        }
        // RED-5, FN-14: the accumulator, the member, then each capture.
        let inputs = 2 + reduction.captures.len();
        self.child(space, "child", &reduction.child, inputs);
    }

    fn selection(&mut self, space: &mut Space, selection: &Selection) {
        self.operand(space, &selection.key);
        let given = selection
            .gives
            .iter()
            .filter(|output| !matches!(output, Output::Returned(_)))
            .count();
        for (number, branch) in selection.branches.iter().enumerate() {
            // CTRL-6: an unmatched selector fails, and gives nothing.
            let sources = match branch.key {
                Key::Unmatched => 0,
                _ => given,
            };
            if branch.sources.len() != sources {
                self.report(space.step, Rule::Gives);
            }
            let from = Vec::from_iter(&branch.sources);
            self.within(space, format!("branch {number}"), &branch.body.body, &from);
        }
    }

    fn each(&mut self, space: &mut Space, each: &Each) {
        match &each.over {
            Over::Positions { list, .. } | Over::Children { list, .. } => self.result(space, list),
            Over::Range { lower, upper } => {
                self.value(space, lower);
                self.value(space, upper);
            }
            Over::Values(value) | Over::While(value) => self.value(space, value),
        }
        let from: Vec<_> = each.entry.iter().map(|entry| &entry.from).collect();
        self.within(space, "pass".to_string(), &each.pass, &from);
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
        let [Statement { steps, .. }] = graph.body.as_slice() else {
            return self.report(space.step, Rule::Called);
        };
        if !matches!(steps.last(), Some(Step::Wire(_))) {
            self.report(space.step, Rule::Called);
        }
        self.path.push(format!("step {}", space.step));
        let scope = Scope {
            inputs,
            ..space.scope
        };
        // A graph's outputs are its parent's names; its steps give them.
        self.space(label, steps, &[], scope);
        self.path.pop();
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

/// GEN-39e: whether a dispatch call with `inputs` inputs names arms it has,
/// and each arm takes every input.
fn chooses(dispatched: &Dispatched, inputs: usize) -> bool {
    dispatched.selector < inputs
        && dispatched.plans.iter().all(|plan| {
            let mut numbers = plan.structs.iter().map(|(_, arm)| *arm);
            numbers.all(|arm| arm < plan.arms.len())
                && plan.otherwise.is_none_or(|arm| arm < plan.arms.len())
                && (plan.chooses || plan.arms.len() == 1)
                && plan.arms.iter().all(|arm| arm.inputs.len() == inputs)
        })
}

/// What a step gives in its space and its parent's.
fn outputs(step: &Step) -> &[Output] {
    match step {
        Step::Wire(wire) => wire.gives.as_slice(),
        Step::KeyedMap(map) => map.gives.as_slice(),
        Step::Reduction(reduction) => std::slice::from_ref(&reduction.gives),
        Step::Selection(selection) => &selection.gives,
        Step::Each(each) => each
            .entry
            .as_ref()
            .map_or(&[], |entry| std::slice::from_ref(&entry.gives)),
        Step::Choice(choice) => choice.gives.as_slice(),
        Step::Block(block) => block.gives.as_slice(),
        Step::Evaluate(_) | Step::Reserve(_) | Step::Leave | Step::Refused { .. } => &[],
    }
}

/// Checks the meshes of a program and what each run lays out of them (GEN-40,
/// MESH-8). The index is that of the mesh or the run.
pub fn meshes(meshes: &crate::meshes::Meshes) -> Result<(), (usize, &'static str)> {
    let all = meshes.all();
    for (index, mesh) in all.iter().enumerate() {
        let chosen = mesh.choices.iter().map(|(_, chosen)| chosen);
        let mut chosen = chosen.chain(&mesh.default);
        if chosen.any(|&chosen| chosen >= mesh.implementations.len()) {
            return Err((index, "a choice names no implementation"));
        }
        let implementations = mesh.implementations.iter().enumerate();
        for (place, implementation) in implementations {
            let named = |&(_, chosen): &(_, usize)| chosen == place;
            if mesh.default != Some(place) && !mesh.choices.iter().any(named) {
                return Err((index, "nothing chooses an implementation"));
            }
            if implementation.body.is_some() && implementation.key.is_none() {
                return Err((index, "an implementation takes no key"));
            }
        }
    }
    for (index, run) in meshes.runs().iter().enumerate() {
        let group = |number: usize| {
            let groups = run.groups.iter().enumerate();
            let mut found = groups.filter(|(_, group)| group.asked.contains(&number));
            let (place, _) = found.next()?;
            found.next().is_none().then_some(place)
        };
        if run
            .outside
            .iter()
            .any(|number| !run.in_line.contains_key(number))
        {
            return Err((index, "a mesh asked from outside is not laid out"));
        }
        for (&number, asked) in &run.in_line {
            let own = group(number);
            if own.is_none() {
                return Err((index, "a mesh is not in one group"));
            }
            if asked.iter().any(|&other| group(other) != own) {
                return Err((index, "a mesh asks one of another group in line"));
            }
        }
    }
    Ok(())
}

/// Check the identities, local roles and admission of written nodes
/// (FN-2, TIME-3, TIME-4, FN-20). The index identifies the offending node.
pub fn nodes(nodes: &[crate::nodes::Node]) -> Result<(), (usize, &'static str)> {
    use crate::nodes::{Demand, Guard, Role, Selects, Wake, Work};
    let mut seen = std::collections::BTreeSet::new();
    for (index, node) in nodes.iter().enumerate() {
        if !seen.insert(&node.of) {
            return Err((index, "duplicate node id"));
        }
        let mut assigned = vec![false; node.locals.len()];
        let mut assign = |local: usize, role| {
            let Some(binding) = node.locals.get(local) else {
                return Err((index, "missing local"));
            };
            if binding.role != role || assigned[local] {
                return Err((index, "conflicting roles"));
            }
            assigned[local] = true;
            Ok(())
        };
        for &local in &node.settings {
            assign(local, Role::Setting)?;
        }
        for input in &node.inputs {
            assign(input.local, Role::Input)?;
        }
        for cell in &node.cells {
            assign(cell.local, Role::Cell)?;
        }
        for injection in &node.injected {
            assign(injection.local, Role::Injected)?;
        }
        for (local, binding) in node.locals.iter().enumerate() {
            if !assigned[local] && !matches!(binding.role, Role::Plain | Role::Out | Role::Held) {
                return Err((index, "unassigned role"));
            }
        }
        if let Some((timer, local)) = node.timer
            && !node.injected.iter().any(|injection| {
                injection.local == local && crate::nodes::Timer::of(injection.kind) == Some(timer)
            })
        {
            return Err((index, "missing timer injection"));
        }
        let input = |local: &usize| node.inputs.iter().any(|item| item.local == *local);
        for hook in node.start.iter().chain(&node.stop) {
            block(Code::of(node), &hook.code, false).map_err(|reason| (index, reason))?;
        }
        let handlers: &[crate::nodes::Handler] = match &node.work {
            Work::Handlers(handlers) => handlers.as_slice(),
            Work::Source(body) => {
                if !node.inputs.is_empty() || node.output.is_none() {
                    return Err((index, "a source with an input or no result"));
                }
                stages(Code::of(node), body).map_err(|reason| (index, reason))?;
                &[]
            }
        };
        for handler in handlers {
            if let Selects::Named(named) = &handler.selects
                && !named.iter().all(input)
            {
                return Err((index, "selector names a non-input"));
            }
            // valid(out) is a condition on the result (TIME-7).
            if handler.required().any(|local| {
                !input(&local)
                    && node
                        .locals
                        .get(local)
                        .is_none_or(|binding| binding.role != Role::Out)
            }) {
                return Err((index, "invalid validity requirement"));
            }
            let timer = handler.needs_timer(!node.inputs.is_empty());
            if node.timer.is_none() && timer {
                return Err((index, "handler cannot run"));
            }
            let mut wake = node
                .timer
                .map(|_| if timer { Wake::Timer } else { Wake::Input });
            let mut conditions = 0;
            for (position, guard) in handler.guards.iter().enumerate() {
                match guard {
                    Guard::Woken(cause) if position == 0 && wake.take() == Some(*cause) => {}
                    Guard::Woken(_) => return Err((index, "wrong wake guard")),
                    Guard::Valid(_) if conditions == 0 => {}
                    Guard::Valid(_) => return Err((index, "late validity guard")),
                    Guard::Modified(named) if !named.iter().all(input) => {
                        return Err((index, "modification names a non-input"));
                    }
                    Guard::Holds(value) if !is_condition(value) => {
                        return Err((index, "non-boolean guard"));
                    }
                    Guard::Holds(value) => {
                        expression(Code::of(node), value, true)
                            .map_err(|reason| (index, reason))?;
                        conditions += 1;
                    }
                    Guard::Modified(_) => conditions += 1,
                }
            }
            if wake.is_some() {
                return Err((index, "missing wake guard"));
            }
            if conditions != handler.conditions.len() {
                return Err((index, "wrong condition count"));
            }
            block(Code::of(node), &handler.body.code, true).map_err(|reason| (index, reason))?;
        }
        for check in &node.checks {
            if !check.reads.iter().all(input) {
                return Err((index, "check names a non-input"));
            }
            if !is_condition(&check.holds) {
                return Err((index, "non-boolean check"));
            }
        }
        for input in &node.inputs {
            if input.active
                != handlers
                    .iter()
                    .any(|handler| handler.subscribes(input.local))
            {
                return Err((index, "wrong activity"));
            }
            let required = !handlers.is_empty()
                && handlers
                    .iter()
                    .all(|handler| handler.required().any(|required| required == input.local))
                && node
                    .checks
                    .iter()
                    .filter(|check| !check.reads.is_empty())
                    .all(|check| check.reads.contains(&input.local));
            if required != (input.required == Demand::Valid) {
                return Err((index, "wrong admission"));
            }
        }
    }
    Ok(())
}

/// SOURCE-1 to SOURCE-4. Each stage leads to one that is there, and a local is held
/// only where the body binds it.
fn stages(code: Code, body: &crate::nodes::Stages) -> Result<(), &'static str> {
    use crate::code::Over;
    use crate::nodes::{Next, Role};
    let plain = |local: &usize| {
        let binding = code.locals.get(*local);
        binding.is_some_and(|binding| binding.role == Role::Plain)
    };
    if !body.held.iter().all(plain) {
        return Err("a source holds what its body does not bind");
    }
    for stage in &body.stages {
        block(code, &stage.code, true)?;
        let leads = match &stage.next {
            Next::End => vec![],
            Next::Go(next) => vec![*next],
            Next::Choose {
                cond,
                then,
                otherwise,
            } => {
                if !is_condition(cond) {
                    return Err("non-boolean choice of a stage");
                }
                expression(code, cond, true)?;
                vec![*then, *otherwise]
            }
            Next::Yield {
                time, change, then, ..
            } => {
                expression(code, time, true)?;
                expression(code, change, true)?;
                vec![*then]
            }
            Next::Enter { over, pass, .. } => {
                match over {
                    Over::Range { from, to } => {
                        expression(code, from, true)?;
                        expression(code, to, true)?;
                    }
                    Over::Values { value, .. } => {
                        expression(code, value, true)?;
                    }
                }
                vec![*pass]
            }
            Next::Pass {
                binds, body, after, ..
            } => {
                if !binds.iter().all(plain) {
                    return Err("invalid loop binding of a stage");
                }
                vec![*body, *after]
            }
        };
        if leads.iter().any(|next| *next >= body.stages.len()) {
            return Err("a stage leads nowhere");
        }
    }
    Ok(())
}

// TYPE-8, CTRL-10, TIME-3. Only an unresolved condition can still be open.
fn is_condition(value: &crate::code::Value) -> bool {
    use hgl_analyser::{Scalar, Type};
    matches!(
        value.ty,
        Type::Unknown | Type::Hole | Type::Scalar(Scalar::Bool)
    )
}

/// What the code of a hook or of a default reads by index: each has locals
/// of its own (UNIT-7).
#[derive(Clone, Copy)]
struct Code<'a> {
    locals: &'a [crate::nodes::Local],
    /// The output that it can publish to.
    output: Option<&'a crate::nodes::Output>,
    /// A `return` gives a value function's result (FN-7).
    gives: bool,
}

impl<'a> Code<'a> {
    fn of(node: &'a crate::nodes::Node) -> Self {
        Code {
            locals: &node.locals,
            output: node.output.as_ref(),
            gives: false,
        }
    }
}

// EXPR-3, CTRL-10, TIME-7, FN-7. Check every nested branch and the
// adjacency of the two actions contributed by a publishing return.
// Both block and expression return whether a path exits the owner.
// Use |= so each child is checked even after an earlier exit.
fn block(
    code: Code,
    block_code: &crate::code::Block,
    evaluating: bool,
) -> Result<bool, &'static str> {
    use crate::code::{Append, Bind, Effect, Otherwise, Over, StatementKind};
    use crate::nodes::Role;
    let mut exits = false;
    for (index, statement) in block_code.statements.iter().enumerate() {
        match &statement.kind {
            StatementKind::Let { local, value, .. } => {
                exits |= expression(code, value, evaluating)?;
                if code
                    .locals
                    .get(*local)
                    .is_none_or(|binding| binding.role != Role::Plain)
                {
                    return Err("invalid let local");
                }
            }
            StatementKind::If(choice) => {
                if !is_condition(&choice.cond) {
                    return Err("non-boolean if");
                }
                exits |= expression(code, &choice.cond, evaluating)?;
                if choice.chained
                    && !choice.otherwise.as_ref().is_some_and(|arm| {
                        arm.statements.len() == 1
                            && matches!(arm.statements[0].kind, StatementKind::If(_))
                    })
                {
                    return Err("invalid else if");
                }
                exits |= block(code, &choice.then, evaluating)?;
                if let Some(arm) = &choice.otherwise {
                    exits |= block(code, arm, evaluating)?;
                }
            }
            StatementKind::Publish {
                to,
                change: crate::code::Change::Whole(value),
            } => {
                exits |= expression(code, value, evaluating)?;
                if !evaluating
                    || code.output.is_none_or(|out| out.reference)
                    || to.root.is_some_and(|id| {
                        code.locals
                            .get(id)
                            .is_none_or(|local| local.role != Role::Out)
                    })
                {
                    return Err("invalid publication");
                }
                if to.root.is_none()
                    && !block_code.statements.get(index + 1).is_some_and(|next| {
                        next.at == statement.at && matches!(next.kind, StatementKind::Leave)
                    })
                {
                    return Err("return missing leave");
                }
            }
            StatementKind::Leave if code.gives => return Err("a function leaves a hook"),
            StatementKind::Leave => exits = true,
            StatementKind::Give(value) => {
                if !code.gives {
                    return Err("a hook gives a value");
                }
                if let Some(value) = value {
                    expression(code, value, evaluating)?;
                }
                exits = true;
            }
            StatementKind::Var { local, value } => {
                if !code.gives || *local >= code.locals.len() {
                    return Err("invalid variable");
                }
                if let Some(value) = value {
                    exits |= expression(code, value, evaluating)?;
                }
            }
            StatementKind::Set { local, value }
            | StatementKind::Do {
                effect: Effect::Store(local),
                value,
            } => {
                if !code.gives || *local >= code.locals.len() {
                    return Err("invalid assignment");
                }
                exits |= expression(code, value, evaluating)?;
            }
            StatementKind::Do { value, .. } => {
                if !code.gives {
                    return Err("unexpected call for effect");
                }
                exits |= expression(code, value, evaluating)?;
            }
            StatementKind::Append { local, kind, parts } => {
                if !code.gives
                    || *local >= code.locals.len()
                    || parts.is_empty()
                    || (matches!(kind, Append::Bytes(_)) && parts.len() != 1)
                {
                    return Err("invalid append");
                }
                for part in parts {
                    exits |= expression(code, part, evaluating)?;
                }
            }
            StatementKind::While { cond, body, .. } => {
                if !code.gives || !is_condition(cond) {
                    return Err("invalid while condition");
                }
                exits |= expression(code, cond, evaluating)?;
                exits |= block(code, body, evaluating)?;
            }
            StatementKind::For { binds, over, body } => {
                if !code.gives
                    || binds.is_empty()
                    || binds.iter().any(|(id, _)| *id >= code.locals.len())
                {
                    return Err("invalid loop binding");
                }
                match over {
                    Over::Range { from, to } => {
                        if !matches!(binds.as_slice(), [(_, Bind::Own)]) {
                            return Err("invalid range binding");
                        }
                        exits |= expression(code, from, evaluating)?;
                        exits |= expression(code, to, evaluating)?;
                    }
                    Over::Values { value, .. } => exits |= expression(code, value, evaluating)?,
                }
                exits |= block(code, body, evaluating)?;
            }
            StatementKind::Switch {
                reserve,
                on,
                cases,
                otherwise,
            } => {
                if !code.gives {
                    return Err("unexpected switch");
                }
                exits |= block(code, reserve, evaluating)?;
                exits |= expression(code, on, evaluating)?;
                for (label, arm) in cases {
                    exits |= expression(code, label, evaluating)?;
                    exits |= block(code, arm, evaluating)?;
                }
                if let Otherwise::Default(arm) = otherwise {
                    exits |= block(code, arm, evaluating)?;
                }
            }
            StatementKind::SetPart { .. } => return Err("an assignment to a part has no plan"),
            StatementKind::Designate { .. } => return Err("a designation has no plan"),
            StatementKind::Typed(stmt) => {
                hgl_analyser::hir::walk_statement_nodes(
                    std::slice::from_ref(stmt.as_ref()),
                    &mut |node| {
                        exits |= matches!(node, Node::Statement(Stmt::Return { .. }));
                    },
                );
            }
        }
    }
    Ok(exits)
}

// CTRL-10. A nested choice without an else cannot supply a plain arm.
// Child flows have already been checked against their own exits.
fn plain_arm(value: &crate::code::Value) -> bool {
    use crate::code::{Flow, ValueKind as K};
    match &value.kind {
        K::If(arms, flow) => matches!(flow, Flow::Plain) && arms.otherwise.is_some(),
        K::Do(body, tail, _) => {
            body.statements.is_empty() && tail.as_deref().is_some_and(plain_arm)
        }
        _ => true,
    }
}

fn valid_flow(flow: crate::code::Flow, exits: bool, simple: bool) -> bool {
    use crate::code::Flow;
    match flow {
        Flow::Returning(_) => exits,
        Flow::Plain => !exits && simple,
        Flow::Statements => !exits && !simple,
    }
}

// TYPE-8, GEN-7. Unresolved operands cannot disprove a payload type.
fn open_type(ty: &hgl_analyser::Type) -> bool {
    use hgl_analyser::{Scalar, Type};
    matches!(
        ty,
        Type::Unknown
            | Type::Hole
            | Type::Parameter { .. }
            | Type::PackMember { .. }
            | Type::Scalar(Scalar::Any)
    )
}

fn agrees(actual: &hgl_analyser::Type, expected: &hgl_analyser::Type) -> bool {
    actual == expected || open_type(actual) || open_type(expected)
}

// TIME-9, END-5, END-7. Only valid and modified accept a selector list.
// A held child is an endpoint but has no subscription of its own.
fn question(
    code: Code,
    op: hgl_analyser::hir::EndpointOperation,
    inputs: Option<&[LocalId]>,
    ty: &hgl_analyser::Type,
) -> bool {
    use crate::nodes::Role;
    use hgl_analyser::{Scalar, Type, hir::EndpointOperation as Op};
    if !crate::code::question(op)
        || (!matches!(op, Op::Valid | Op::Modified) && !matches!(inputs, Some([_])))
    {
        return false;
    }
    let result = if op == Op::LastModified {
        matches!(ty, Type::Nullable(inner) if agrees(inner, &Type::Scalar(Scalar::Datetime)))
            || open_type(ty)
    } else {
        agrees(ty, &Type::Scalar(Scalar::Bool))
    };
    result
        && inputs.into_iter().flatten().all(|&id| {
            let Some(local) = code.locals.get(id) else {
                return false;
            };
            let allowed = match local.role {
                Role::Input => true,
                Role::Out => !matches!(op, Op::IsActive | Op::Modified),
                Role::Held => op != Op::IsActive && matches!(inputs, Some([_])),
                _ => false,
            };
            let ty = match &local.ty {
                Type::Endpoint(inner) => inner.as_ref(),
                ty => ty,
            };
            allowed && (op != Op::AllValid || ty.all_valid_shape() || open_type(ty))
        })
}

// EXPR-2, EXPR-13, EXPR-18, FN-15, UNIT-8. The arguments written come first
// and the defaults follow in parameter order, each for a parameter of its own.
fn arguments(call: &crate::code::Call) -> Result<(), &'static str> {
    use crate::code::{Pass, Source};
    let given = &call.arguments;
    let written = given
        .iter()
        .take_while(|argument| matches!(argument.source, Source::Written))
        .count();
    let (written, left_out) = given.split_at(written);
    if left_out
        .iter()
        .any(|argument| matches!(argument.source, Source::Written))
        || !left_out.is_sorted_by_key(|argument| argument.parameter)
    {
        return Err("default before an argument");
    }
    if call.target.is_err() && !given.is_empty() {
        return Err("arguments of an open call");
    }
    let mut order = call.order.clone();
    order.sort_unstable();
    let taken = |index: usize| {
        let parameter = given[index].parameter;
        given[..index]
            .iter()
            .any(|other| other.parameter == parameter)
    };
    if call.stop.is_none() && (!order.into_iter().eq(0..given.len()) || (0..given.len()).any(taken))
    {
        return Err("argument given twice or to nothing");
    }
    let changed = |argument: &&crate::code::Argument| argument.pass.assigns();
    if given.iter().any(|argument| {
        changed(&argument)
            && (!call.assigns
                || !matches!(argument.source, Source::Written)
                || argument.value.expression().is_none())
    }) {
        return Err("invalid place argument");
    }
    let copies = |pass| {
        given
            .iter()
            .filter(move |argument| argument.pass == pass)
            .count()
    };
    if copies(Pass::CopyBack) == 1
        || (copies(Pass::Copy) > 0 && !given.iter().any(|argument| changed(&argument)))
    {
        return Err("copy without a shared place");
    }
    // EXPR-2: a later argument that runs statements can change an index.
    if call.changing
        && given
            .iter()
            .any(|argument| matches!(argument.pass, Pass::Place { indexed: false, .. }))
    {
        return Err("place index not held");
    }
    if given.iter().skip(1).any(|argument| argument.last)
        || written
            .first()
            .is_some_and(|first| first.last && changed(&first))
    {
        return Err("invalid compound operand");
    }
    if given.iter().filter(|argument| argument.key).count() > 1 {
        return Err("two store keys");
    }
    Ok(())
}

// EXPR-5, EXPR-6, TIME-9, ERR-12, CTRL-10. Check the closed forms
// recursively without assuming a typed leaf has a fully resolved type.
fn expression(
    code: Code,
    value: &crate::code::Value,
    evaluating: bool,
) -> Result<bool, &'static str> {
    use crate::code::{self, Constant, Taken, ValueKind as K};
    use hgl_analyser::{NamedKind, Scalar, Type, hir::Value as Literal};
    let mut exits = false;
    let child = |part: &code::Value| expression(code, part, evaluating);
    let boolean = Type::Scalar(Scalar::Bool);
    match &value.kind {
        K::Read(id) | K::Proved(id) => {
            let Some(local) = code.locals.get(*id) else {
                return Err("missing read local");
            };
            let declared = code::declared_read(&local.ty);
            if matches!(value.kind, K::Proved(_)) {
                // ERR-12. A proof reads the payload of the binding as declared.
                if !open_type(declared)
                    && !matches!(declared, Type::Nullable(payload) if agrees(&value.ty, payload))
                {
                    return Err("invalid proved read");
                }
            } else {
                // ERR-5, ERR-12. Retargeting a read must not change the
                // container under a take. Atomic inputs expose their payload.
                let wrong = match value.ty {
                    Type::Nullable(_) => !matches!(declared, Type::Nullable(_)),
                    Type::Result { .. } => !matches!(declared, Type::Result { .. }),
                    _ => false,
                };
                if wrong && !open_type(declared) {
                    return Err("wrong read container");
                }
            }
        }
        K::Literal(Constant::Written(literal)) => {
            let expected = match literal {
                Literal::Bool(_) => Some(Scalar::Bool),
                Literal::Int(_) => Some(Scalar::I64),
                Literal::Float(_) => Some(Scalar::F64),
                _ => None,
            };
            // GEN-13a.2, TYPE-14. A placed non-null constant may keep
            // its parameter's optional type around the literal.
            let payload = crate::types::unwidened(&value.ty);
            if expected.is_some_and(|scalar| !agrees(payload, &Type::Scalar(scalar))) {
                return Err("wrong literal type");
            }
        }
        K::Literal(_) => {}
        K::Ask(op, named) => {
            if !question(code, *op, named.as_deref(), &value.ty) {
                return Err("invalid endpoint question");
            }
        }
        K::Convert(of) => {
            let numeric = matches!(
                (&of.ty, &value.ty),
                (Type::Scalar(Scalar::I64), Type::Scalar(Scalar::F64))
            );
            // TYPE-8, GEN-5k, GEN-8: a placed constant boxes its concrete
            // payload explicitly. Only a whole nullable can hold null,
            // and an optional box requires a checked read instead.
            let boxed = value.ty == Type::Scalar(Scalar::Any)
                && match &of.ty {
                    Type::Nullable(inner) => **inner != value.ty,
                    ty => !open_type(ty) && !of.null_only,
                };
            // GEN-6d, TYPE-14: each step wraps exactly its own payload.
            let wrapped = match &value.ty {
                Type::Nullable(inner) => **inner == of.ty,
                Type::Result { value, error } => **error == Type::Error && **value == of.ty,
                _ => false,
            };
            // TYPE-3: a struct given where its parent is expected. Whether it
            // is its parent is asked as it is lowered ([`debug_widening`]).
            let inherited = of.ty != value.ty
                && [&of.ty, &value.ty].into_iter().all(|ty| {
                    matches!(
                        ty,
                        Type::Named {
                            kind: NamedKind::Struct,
                            ..
                        }
                    )
                });
            if !numeric && !boxed && !wrapped && !inherited {
                return Err("invalid widening");
            }
            exits |= child(of)?;
        }
        K::OrNull(of) => {
            let valid = match &of.ty {
                Type::Result { value: success, .. } => match &value.ty {
                    Type::Nullable(inner) if !matches!(**success, Type::Nullable(_)) => {
                        agrees(inner, success)
                    }
                    ty => agrees(ty, success) && (matches!(ty, Type::Nullable(_)) || open_type(ty)),
                },
                ty => open_type(ty),
            };
            if !valid {
                return Err("invalid result conversion");
            }
            exits |= child(of)?;
        }
        K::Take(how, of) => {
            if !matches!(how, Taken::Success | Taken::Error) && !value.fails {
                return Err("unchecked take");
            }
            let payload = match (how, &of.ty) {
                (Taken::Nullable | Taken::PresentChild, Type::Nullable(inner)) => Some(inner),
                (Taken::Result | Taken::Success, Type::Result { value, .. }) => Some(value),
                (Taken::Error, Type::Result { error, .. }) => Some(error),
                _ => None,
            };
            if !open_type(&of.ty) && payload.is_none_or(|ty| !agrees(&value.ty, ty)) {
                return Err(if matches!(how, Taken::Nullable | Taken::PresentChild) {
                    "invalid nullable take"
                } else {
                    "invalid result take"
                });
            }
            exits |= child(of)?;
        }
        K::TestNull(of, _, test) => {
            exits |= child(of)?;
            if value.ty != boolean || *test != of.tested_as(|id| code.locals[id].published()) {
                return Err("invalid null test");
            }
        }
        K::Not(of) => {
            if value.ty != boolean || !is_condition(of) {
                return Err("invalid negation");
            }
            exits |= child(of)?;
        }
        K::And(a, b) | K::Or(a, b) => {
            if value.ty != boolean || !is_condition(a) || !is_condition(b) {
                return Err("invalid logical operands");
            }
            exits |= child(a)?;
            exits |= child(b)?;
        }
        K::If(arms, flow) => {
            if !is_condition(&arms.cond) {
                return Err("non-boolean value if");
            }
            exits |= child(&arms.cond)?;
            exits |= child(&arms.then)?;
            if let Some(arm) = &arms.otherwise {
                exits |= child(arm)?;
            }
            let simple = plain_arm(&arms.then) && arms.otherwise.as_ref().is_none_or(plain_arm);
            if !valid_flow(*flow, exits, simple) {
                return Err("invalid choice flow");
            }
        }
        K::Do(body, tail, flow) => {
            if !body.statements.is_empty() && !value.changes {
                return Err("unrecorded statements");
            }
            exits |= block(code, body, evaluating)?;
            if let Some(tail) = tail {
                exits |= child(tail)?;
            }
            if !valid_flow(*flow, exits, body.statements.is_empty()) {
                return Err("invalid block flow");
            }
        }
        K::Call(call) => {
            for argument in &call.arguments {
                let code::Source::Default(scoped) = &argument.source else {
                    exits |= child(&argument.value)?;
                    continue;
                };
                // UNIT-7. A default reads the locals of its own expression.
                let scope = Code {
                    locals: &scoped.locals,
                    output: None,
                    // A block of a default may end its own evaluation.
                    gives: code.gives,
                };
                // A return kept in it leaves the default and not the caller.
                expression(scope, &argument.value, false)?;
            }
            // FN-17: a call that was not bound keeps only this of its arguments.
            exits |= call.exits;
            arguments(call)?;
        }
        K::Element(of) => {
            // EXPR-7, TYPE-11. A window supplies its held list.
            if !matches!(of.list.ty, Type::List { .. }) {
                return Err("invalid element container");
            }
            exits |= child(&of.list)?;
            exits |= child(&of.index)?;
        }
        K::Format(Err(failure)) => exits = failure.exits,
        K::Format(Ok(plan)) => {
            // FMT-2, FMT-9. Every reference is to a held argument. The
            // pattern and omitted options take no positions in this list.
            let missing = |index: usize| index >= plan.arguments.len();
            if plan.clock.is_some_and(missing) {
                return Err("missing format clock");
            }
            for option in [&plan.not_valid, &plan.ticked] {
                if matches!(option, code::FormatOption::Given(index) if missing(*index)) {
                    return Err("missing format option");
                }
            }
            for part in &plan.parts {
                if matches!(part, code::FormatPart::Field { argument, .. } if missing(*argument)) {
                    return Err("missing format argument");
                }
            }
            for argument in &plan.arguments {
                exits |= child(&argument.value)?;
            }
        }
        K::Typed(expr) => {
            exits = returning(Some(expr));
            if expr.at != value.at || expr.ty != value.ty {
                return Err("inconsistent typed value");
            }
        }
    }
    Ok(exits)
}

/// Check the identities, locals, checks and statements of value functions
/// (FN-1, FN-20, GEN-2). The index identifies the offending function.
pub fn functions(functions: &[crate::code::Function]) -> Result<(), (usize, &'static str)> {
    let mut seen = std::collections::BTreeSet::new();
    for (index, function) in functions.iter().enumerate() {
        let wrong = |reason| (index, reason);
        if !seen.insert(&function.of) {
            return Err(wrong("duplicate function id"));
        }
        if function.parameters > function.locals.len() {
            return Err(wrong("missing parameter"));
        }
        if function.raises != crate::code::Raises::of(function.result.as_ref()) {
            return Err(wrong("wrong failure of a check"));
        }
        for check in &function.checks {
            if !is_condition(&check.holds) {
                return Err(wrong("non-boolean check"));
            }
            let scope = Code {
                locals: &function.checked,
                output: None,
                gives: true,
            };
            expression(scope, &check.holds, false).map_err(wrong)?;
        }
        let scope = Code {
            locals: &function.locals,
            output: None,
            gives: true,
        };
        block(scope, &function.body, false).map_err(wrong)?;
    }
    Ok(())
}

/// Lowering verifies each program's functions only in debug builds.
pub(crate) fn debug_functions(values: &[crate::code::Function]) {
    if cfg!(debug_assertions)
        && let Err((index, rule)) = functions(values)
    {
        panic!("function {:?}: {rule}", values[index].of);
    }
}

/// Lowering verifies each program's node table only in debug builds.
pub(crate) fn debug_nodes(values: &[crate::nodes::Node]) {
    if cfg!(debug_assertions)
        && let Err((index, rule)) = nodes(values)
    {
        panic!("node {:?}: {rule}", values[index].of);
    }
}
