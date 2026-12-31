//! Defaults that depend on themselves with a test's candidates (UNIT-8,
//! TST-1).
//!
//! A default is part of the function that a test calls, so its calls select
//! among the candidates of the module's tests too. Such a candidate may leave
//! out the same default:
//!
//! ```text
//! const fn taken(k: i64 = kind(7)) -> i64 => k
//! test t {
//!     impl const fn kind(value: i64) -> i64 => taken()
//!     assert taken() == 1
//! }
//! ```
//!
//! The graph of [`super`] has each default as production reads it, and no
//! cycle there. This walks what each module's tests reach instead: the
//! instances their calls make in the tests' view and the defaults those calls
//! leave out. A call that hands a function on counts for what it calls, and
//! not for what the function given would.

use std::collections::HashMap;

use hgl_diagnostics::{Category, Code, Diagnostic, Diagnostics, Location};
use petgraph::algo::kosaraju_scc;
use petgraph::graph::{DiGraph, NodeIndex};

use super::{Declared, cycle_message, cyclic};
use crate::call_inputs::{LeftOut, left_out};
use crate::expected_calls::instance_of;
use crate::hir::{Argument, Body, Callee, Expr, ExprKind, walk_statements};
use crate::instance_set::InstanceKey;
use crate::program::Program;
use crate::test_candidates::declares_test_candidates;
use crate::types::Detail;
use crate::{codes, error};

/// Reports each default that needs itself in a test's view, at its
/// expression, unless the ordinary reading has reported it.
pub(super) fn check(program: &Program, diagnostics: &mut Diagnostics) {
    for module in &program.modules {
        if !declares_test_candidates(module) {
            continue;
        }
        let mut reached = Reached::default();
        for body in module.test_bodies.iter().flatten() {
            calls_of(body, &mut |call| reached.call(program, None, call));
        }
        while let Some((from, calls)) = reached.pending.pop() {
            // GEN-13: what is past the limit is not told here.
            if reached.graph.node_count() > crate::INSTANCES {
                break;
            }
            for call in &calls {
                reached.call(program, Some(from), call);
            }
        }
        reached.report(program, &module.path, diagnostics);
    }
}

/// Visits each call that evaluating `body` may make, those of a function
/// written out and called on the spot among them.
fn calls_of(body: &Body, visit: &mut dyn FnMut(&Expr)) {
    walk_statements(&body.statements, &mut |value| {
        if let ExprKind::Call { callee, .. } = &value.kind {
            match callee {
                Callee::Anonymous(function) => calls_of(&function.body, visit),
                _ => visit(value),
            }
        }
    });
}

/// What a call evaluates: the body of an instance, or a default.
struct Evaluated {
    /// The function called.
    declaration: Declared,
    /// For a default, its place and its parameter's name.
    default: Option<(Location, String)>,
}

/// What the tests of one module reach.
#[derive(Default)]
struct Reached {
    /// Each thing evaluated, with an edge to each other it evaluates.
    graph: DiGraph<Evaluated, ()>,
    /// The nodes of the instances.
    instances: HashMap<InstanceKey, NodeIndex>,
    /// The nodes of the defaults, by place, and written out as a call takes
    /// them: each generic argument may give another.
    defaults: HashMap<(Location, String), NodeIndex>,
    /// The nodes whose calls are not followed yet.
    pending: Vec<(NodeIndex, Vec<Expr>)>,
}

impl Reached {
    /// Follows `call`, which `from` makes, or a test's own statements.
    fn call(&mut self, program: &Program, from: Option<NodeIndex>, call: &Expr) {
        let ExprKind::Call {
            callee, arguments, ..
        } = &call.kind
        else {
            return;
        };
        // A call outside the view never comes back into it.
        let Some(declaration) = callee
            .declaration()
            .filter(|_| callee.test_candidates().is_some())
        else {
            return;
        };
        if let Some((key, instance)) = instance_of(program, call) {
            let node = match self.instances.get(&key) {
                Some(&node) => node,
                None => {
                    let mut calls = Vec::new();
                    let mut add = |call: &Expr| calls.push(call.clone());
                    calls_of(instance.body(), &mut add);
                    if let Some(lines) = instance.expectations() {
                        calls_of(&lines.as_body(), &mut add);
                    }
                    let node = self.add(declaration, None, calls);
                    self.instances.insert(key, node);
                    node
                }
            };
            self.edge(from, node);
        }
        let unit = &program.modules[declaration.0];
        let Some(Detail::Callable(signature)) = unit.details.get(declaration.1) else {
            return;
        };
        for (slot, parameter) in signature.parameters.iter().enumerate() {
            let given = |argument: &Argument| argument.parameter == Some(slot);
            if parameter.pack.is_some() || arguments.iter().any(given) {
                continue;
            }
            let Some(LeftOut::Default(default)) = left_out(program, callee, slot, parameter) else {
                continue;
            };
            let mut calls = Vec::new();
            calls_of(&default.body(), &mut |call| calls.push(call.clone()));
            if calls.is_empty() {
                continue;
            }
            let key = (default.at, format!("{:?}", default.kind));
            let node = match self.defaults.get(&key) {
                Some(&node) => node,
                None => {
                    let of = Some((default.at, parameter.name.clone()));
                    let node = self.add(declaration, of, calls);
                    self.defaults.insert(key, node);
                    node
                }
            };
            self.edge(from, node);
        }
    }

    /// A new node, whose `calls` are followed later.
    fn add(
        &mut self,
        declaration: Declared,
        default: Option<(Location, String)>,
        calls: Vec<Expr>,
    ) -> NodeIndex {
        let node = self.graph.add_node(Evaluated {
            declaration,
            default,
        });
        self.pending.push((node, calls));
        node
    }

    fn edge(&mut self, from: Option<NodeIndex>, to: NodeIndex) {
        if let Some(from) = from {
            self.graph.update_edge(from, to, ());
        }
    }

    /// Reports the defaults on a cycle, in the order they are written.
    fn report(&self, program: &Program, tests: &str, diagnostics: &mut Diagnostics) {
        let mut findings = Vec::new();
        for group in kosaraju_scc(&self.graph) {
            if !cyclic(&self.graph, &group) {
                continue;
            }
            let mut declarations: Vec<_> = group
                .iter()
                .map(|&node| self.graph[node].declaration)
                .collect();
            declarations.sort_unstable();
            declarations.dedup();
            for node in group {
                let Evaluated {
                    declaration,
                    default: Some((at, name)),
                } = &self.graph[node]
                else {
                    continue;
                };
                let owner = &program.modules[declaration.0].declarations[declaration.1].name;
                let subject = format!("the default of `{name}` in `{owner}`");
                let message = cycle_message(program, subject, *declaration, &declarations);
                findings.push((*declaration, *at, message));
            }
        }
        findings.sort_by_key(|(declaration, at, _)| (*declaration, at.span.start));
        for (_, at, message) in findings {
            let told = |earlier: &Diagnostic| {
                earlier.code == Code::Catalogued(codes::DEFAULT_CYCLE) && earlier.primary == at
            };
            if !diagnostics.as_slice().iter().any(told) {
                diagnostics.emit(
                    error(Category::Name, codes::DEFAULT_CYCLE, at, message, "UNIT-8").with_note(
                        format!("with the candidates that the tests of `{tests}` see"),
                    ),
                );
            }
        }
    }
}
