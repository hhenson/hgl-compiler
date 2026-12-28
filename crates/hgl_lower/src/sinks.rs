//! Which graphs hold a sink (FN-3, hgl_spec#643, hgl-compiler#3016).
//!
//! ```text
//! lowered Graphs --> [compute] --> per-graph-instance holds_sink + Graph::holds_sink
//! ```
//!
//! Part of lowering (`hgl_lower`), between the analyser and the transpilers:
//! both targets read the same per-graph-instance fact ([`Graphs::holds_sink`])
//! and per-child-graph flag ([`Graph::holds_sink`]).
//!
//! A graph holds a sink where its body:
//! - calls a node with no result (a temporal node, native temporal node, or
//!   lifted value helper whose signature has no result),
//! - makes a call that sends to a service (`subscribe`, `request`, `publish`)
//!   or an adaptor (`channel`) — `feed` reads alone and sends nothing, or
//! - holds a child graph or calls a graph (named, instanced, or anonymous) for
//!   which `holds_sink` is true.
//!
//! Because graphs may call one another, including recursively behind an
//! ordinary or temporal branch, the set of sink-holding graph instances is
//! computed as a least fixed point over all lowered bodies, then propagated to
//! every child graph and run plan.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use hgl_analyser::hir::Callee;
use hgl_analyser::{DeclarationKind, InterfaceKind, Phase, Program, Role};

use crate::body::Lowering;
use crate::each::Over;
use crate::instances::Instances;
use crate::runs::Runs;
use crate::selection::{Graph, Step};
use crate::services::BodyId;
use crate::statement::{Inside, Statement};
use crate::wire::{Call, MapSource, Operand, Parts, Position, Selector, Unwritten, Wired};

/// Computes the fixed-point set of graph instances that hold a sink (FN-3)
/// and sets [`Graph::holds_sink`] on every graph and child graph in `bodies`.
pub(crate) fn compute(
    program: &Program,
    instances: &Instances,
    bodies: &mut BTreeMap<BodyId, Lowering>,
) -> BTreeSet<BodyId> {
    let mut sinks = BTreeSet::new();
    // Least fixed point: each round adds every body whose direct sinks or
    // graph calls reach `sinks`. Bounded by `bodies.len()`.
    let mut changed = true;
    while changed {
        changed = false;
        for (&id, lowered) in bodies.iter_mut() {
            if !sinks.contains(&id)
                && let Ok(body) = lowered
                && mark_graph(program, instances, &sinks, &mut body.graph)
            {
                sinks.insert(id);
                changed = true;
            }
        }
    }
    // Re-mark every graph against the converged set so child graphs inside a
    // body that entered `sinks` on an earlier round reflect later additions.
    for body in bodies.values_mut().flatten() {
        mark_graph(program, instances, &sinks, &mut body.graph);
    }
    sinks
}

/// Propagates `sinks` onto every child or anonymous graph held inside the
/// lowered run plans of `runs` (FN-3).
pub(crate) fn mark_runs(
    program: &Program,
    instances: &Instances,
    sinks: &BTreeSet<BodyId>,
    runs: &mut Runs,
) {
    for plan in runs.plans_mut() {
        if let Ok(plan) = plan
            && let Ok(run) = &mut plan.call
        {
            for step in &mut run.steps {
                let _ = mark_step(program, instances, sinks, step);
            }
            let _ = mark_operand(program, instances, sinks, &mut run.result);
        }
    }
}

/// Marks `graph.holds_sink` and every nested child graph inside it, returning
/// whether `graph` holds a sink (FN-3).
///
/// Uses bitwise `|=` rather than short-circuiting `||` so every nested child
/// graph is visited and marked even after an earlier sibling holds a sink.
fn mark_graph(
    program: &Program,
    instances: &Instances,
    sinks: &BTreeSet<BodyId>,
    graph: &mut Graph,
) -> bool {
    let mut found = false;
    for statement in &mut graph.body {
        found |= mark_statement(program, instances, sinks, statement);
    }
    graph.holds_sink = found;
    found
}

fn mark_statements(
    program: &Program,
    instances: &Instances,
    sinks: &BTreeSet<BodyId>,
    statements: &mut [Statement],
) -> bool {
    let mut found = false;
    for statement in statements {
        found |= mark_statement(program, instances, sinks, statement);
    }
    found
}

fn mark_statement(
    program: &Program,
    instances: &Instances,
    sinks: &BTreeSet<BodyId>,
    statement: &mut Statement,
) -> bool {
    let mut found = false;
    for step in &mut statement.steps {
        found |= mark_step(program, instances, sinks, step);
    }
    found
}

fn mark_step(
    program: &Program,
    instances: &Instances,
    sinks: &BTreeSet<BodyId>,
    step: &mut Step,
) -> bool {
    match step {
        Step::Wire(wire) => mark_wired(program, instances, sinks, &mut wire.what),
        Step::KeyedMap(map) => {
            let mut found = false;
            if let Some(keys) = &mut map.keys {
                found |= mark_result(program, instances, sinks, &mut keys.binding.from);
            }
            if let Some(join) = &mut map.join {
                found |= mark_result(program, instances, sinks, &mut join.binding.from);
            }
            for input in &mut map.inputs {
                match &mut input.source {
                    MapSource::Key => {}
                    MapSource::Split(parent)
                    | MapSource::Whole(parent)
                    | MapSource::Configured(parent) => {
                        found |= mark_result(program, instances, sinks, &mut parent.binding.from);
                    }
                    MapSource::Captured(from) => {
                        found |= mark_result(program, instances, sinks, from);
                    }
                }
            }
            found |= mark_graph(program, instances, sinks, &mut map.child);
            found
        }
        Step::Reduction(reduction) => {
            let mut found = false;
            found |= mark_result(program, instances, sinks, &mut reduction.list.binding.from);
            found |= mark_result(program, instances, sinks, &mut reduction.seed.binding.from);
            for capture in &mut reduction.captures {
                found |= mark_result(program, instances, sinks, &mut capture.from);
            }
            found |= mark_graph(program, instances, sinks, &mut reduction.child);
            found
        }
        Step::Selection(selection) => {
            let mut found = mark_operand(program, instances, sinks, &mut selection.key);
            for branch in &mut selection.branches {
                found |= mark_graph(program, instances, sinks, &mut branch.body);
                for source in &mut branch.sources {
                    found |= mark_operand(program, instances, sinks, source);
                }
            }
            found
        }
        Step::Each(each) => {
            let mut found = match &mut each.over {
                Over::Positions { list, .. } | Over::Children { list, .. } => {
                    mark_result(program, instances, sinks, list)
                }
                Over::Range { lower, upper } => {
                    let first = mark_insides(program, instances, sinks, &mut lower.inside);
                    let second = mark_insides(program, instances, sinks, &mut upper.inside);
                    first | second
                }
                Over::Values(value) | Over::While(value) => {
                    mark_insides(program, instances, sinks, &mut value.inside)
                }
            };
            found |= mark_statements(program, instances, sinks, &mut each.pass);
            if let Some(entry) = &mut each.entry {
                found |= mark_operand(program, instances, sinks, &mut entry.from);
            }
            found
        }
        Step::Evaluate(evaluate) => mark_insides(program, instances, sinks, &mut evaluate.inside),
        Step::Choice(choice) => {
            let mut found = mark_insides(program, instances, sinks, &mut choice.on.inside);
            for arm in &mut choice.arms {
                found |= mark_statements(program, instances, sinks, &mut arm.body);
                if let Some(gives) = &mut arm.gives {
                    found |= mark_operand(program, instances, sinks, gives);
                }
            }
            found
        }
        Step::Block(block) => {
            let mut found = mark_statements(program, instances, sinks, &mut block.body);
            if let Some(from) = &mut block.from {
                found |= mark_operand(program, instances, sinks, from);
            }
            found
        }
        Step::Reserve(_) | Step::Leave | Step::Refused { .. } => false,
    }
}

fn mark_wired(
    program: &Program,
    instances: &Instances,
    sinks: &BTreeSet<BodyId>,
    wired: &mut Wired,
) -> bool {
    match wired {
        Wired::Lifted { lifted } => {
            // FN-3, FN-6: a lifted value helper with no result is a sink node.
            let mut found = lifted.result.is_none();
            for input in &mut lifted.call.inputs {
                found |= mark_result(program, instances, sinks, &mut input.from);
            }
            for admits in lifted.admits.iter_mut().flatten() {
                if let Some(fallback) = &mut admits.fallback {
                    found |= mark_operand(program, instances, sinks, fallback);
                }
            }
            found
        }
        Wired::Call { call } => {
            let mut found = false;
            for input in &mut call.inputs {
                found |= mark_result(program, instances, sinks, &mut input.from);
            }
            found |= call_holds_sink(program, instances, sinks, call);
            found
        }
        Wired::Capture { capture } => {
            let mut found = false;
            for input in &mut capture.inputs {
                found |= mark_result(program, instances, sinks, &mut input.from);
            }
            // FN-3: the restart option wires into the parent graph.
            if let Some(restart) = &mut capture.restart {
                found |= mark_operand(program, instances, sinks, restart);
            }
            found |= mark_graph(program, instances, sinks, &mut capture.child);
            found
        }
        Wired::Child { of, by, .. } => {
            let mut found = mark_result(program, instances, sinks, of);
            match &mut **by {
                Selector::At { index, .. } => {
                    found |= mark_insides(program, instances, sinks, &mut index.inside);
                }
                Selector::Followed { key, .. } => {
                    found |= mark_result(program, instances, sinks, key);
                }
                Selector::Member { .. } => {}
            }
            found
        }
        Wired::Made { parts, .. } => match &mut **parts {
            Parts::Entries(entries) => {
                let mut found = false;
                for entry in entries {
                    found |= mark_result(program, instances, sinks, entry);
                }
                found
            }
            Parts::Members(members) => {
                let mut found = false;
                for member in members {
                    found |= mark_result(program, instances, sinks, &mut member.from);
                }
                found
            }
            Parts::Keyed(entries) => {
                let mut found = false;
                for (key, value) in entries {
                    found |= mark_operand(program, instances, sinks, key);
                    found |= mark_result(program, instances, sinks, value);
                }
                found
            }
            Parts::Compound { part, .. } => mark_result(program, instances, sinks, part),
            Parts::Replaced { place, part } => {
                let mut found = false;
                if let Ok(replacement) = place {
                    found |= mark_operand(program, instances, sinks, &mut replacement.root);
                    for (position, _) in &mut replacement.path {
                        found |= mark_position(program, instances, sinks, position);
                    }
                    found |= mark_position(program, instances, sinks, &mut replacement.member);
                }
                found |= mark_result(program, instances, sinks, part);
                found
            }
        },
        Wired::Read { of, other, .. } => {
            let mut found = mark_result(program, instances, sinks, of);
            if let Some(other) = other {
                found |= mark_result(program, instances, sinks, other);
            }
            found
        }
        Wired::Captured { capture, .. } => mark_operand(program, instances, sinks, capture),
        Wired::Alias { of } | Wired::Struct { of, .. } | Wired::View { of, .. } => {
            mark_result(program, instances, sinks, of)
        }
        Wired::Constant { value, .. } => mark_operand(program, instances, sinks, value),
        Wired::Silent { .. } => false,
    }
}

/// FN-3: whether a single temporal call is a sink or reaches one.
fn call_holds_sink(
    program: &Program,
    instances: &Instances,
    sinks: &BTreeSet<BodyId>,
    call: &mut Call,
) -> bool {
    if let Callee::Anonymous(_) = &call.callee {
        // `Rc::make_mut` mutates in place here because each anonymous graph
        // hangs on its single call with refcount 1 during lowering.
        return call
            .graph
            .as_mut()
            .and_then(|graph| Rc::make_mut(graph).as_mut().ok())
            .is_some_and(|body| mark_graph(program, instances, sinks, &mut body.graph));
    }
    let Some((module, declaration)) = call.callee.declaration() else {
        return false;
    };
    let unit = &program.modules[module];
    match unit.declarations[declaration].kind {
        // FN-3: a call that sends to a service or an adaptor counts as a sink;
        // `feed` only reads and sends nothing.
        DeclarationKind::Interface(kind) => matches!(
            kind,
            InterfaceKind::Subscribe
                | InterfaceKind::Request
                | InterfaceKind::Publish
                | InterfaceKind::Channel
        ),
        DeclarationKind::Function(Role::Temporal)
        | DeclarationKind::Implementation(Role::Temporal, _) => {
            match unit.phases.get(declaration).copied().flatten() {
                Some(Phase::Graph) => {
                    let id = match call.instance {
                        Some(position) => BodyId::Instance(position),
                        None => BodyId::Declared((module, declaration)),
                    };
                    sinks.contains(&id)
                }
                Some(Phase::Node) => match call.instance.and_then(|pos| instances.at(pos)) {
                    Some(instance) => instance.signature.result.is_none(),
                    None => call.callee.has_result(program) == Some(false),
                },
                None => false,
            }
        }
        DeclarationKind::NativeFunction(Role::Temporal)
        | DeclarationKind::NativeCandidate(Role::Temporal, _) => {
            call.callee.has_result(program) == Some(false)
        }
        _ => false,
    }
}

fn mark_position(
    program: &Program,
    instances: &Instances,
    sinks: &BTreeSet<BodyId>,
    position: &mut Position,
) -> bool {
    match position {
        Position::At(index) => mark_insides(program, instances, sinks, &mut index.inside),
        Position::Member(_) => false,
        Position::Indexed { key, .. } => mark_result(program, instances, sinks, key),
    }
}

fn mark_result(
    program: &Program,
    instances: &Instances,
    sinks: &BTreeSet<BodyId>,
    from: &mut Result<Operand, Unwritten>,
) -> bool {
    match from {
        Ok(operand) => mark_operand(program, instances, sinks, operand),
        Err(_) => false,
    }
}

fn mark_operand(
    program: &Program,
    instances: &Instances,
    sinks: &BTreeSet<BodyId>,
    operand: &mut Operand,
) -> bool {
    match operand {
        Operand::Value { value } => mark_insides(program, instances, sinks, &mut value.inside),
        Operand::Local { .. }
        | Operand::Temp { .. }
        | Operand::Input { .. }
        | Operand::Default { .. }
        | Operand::Null {} => false,
    }
}

fn mark_insides(
    program: &Program,
    instances: &Instances,
    sinks: &BTreeSet<BodyId>,
    insides: &mut [Inside],
) -> bool {
    let mut found = false;
    for inside in insides {
        found |= mark_statements(program, instances, sinks, &mut inside.body);
    }
    found
}
