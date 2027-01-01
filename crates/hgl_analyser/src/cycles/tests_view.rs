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
//! leave out, of generic value parameters too (GEN-2d). A function that a call
//! hands on counts where the body called invokes it (FN-17), as
//! [`super::callbacks`] finds it.

use std::collections::HashMap;
use std::sync::Arc;

use hgl_diagnostics::{Code, Diagnostic, Diagnostics, Location};
use petgraph::algo::kosaraju_scc;
use petgraph::graph::{DiGraph, NodeIndex};

use super::callbacks::{CallbackUses, supplied_slots};
use super::{Declared, callback_slots, cycles_in, default_cycle};
use crate::call_inputs::{LeftOut, left_out};
use crate::codes;
use crate::expected_calls::instance_of;
use crate::hir::{Callee, Expr, ExprKind, Stmt, walk_statements};
use crate::instance_set::{Instance, InstanceKey};
use crate::program::{Module, Program};
use crate::test_candidates::declares_test_candidates;
use crate::types::Detail;
use crate::values::reread_generic_default;

/// Reports each default that needs itself in a test's view, at its
/// expression, unless the ordinary reading has reported it.
pub(super) fn check(program: &Program, callbacks: &CallbackUses, diagnostics: &mut Diagnostics) {
    for module in &program.modules {
        if !declares_test_candidates(module) {
            continue;
        }
        // Most tests reach no cycle, even where every function given counts.
        // Where one does, only those that a body invokes count (FN-17), and
        // the bodies are the ones that the tests reach.
        let every = Reached::of(
            module,
            Walk {
                program,
                invoked: None,
            },
        );
        if every.cycles().next().is_none() {
            continue;
        }
        let invoked = callbacks.in_instances(program, &every.made);
        let walk = Walk {
            program,
            invoked: Some(&invoked),
        };
        Reached::of(module, walk).report(&module.path, diagnostics);
    }
}

/// A call that evaluating a body makes: itself, or the function given that
/// it stands for.
struct Made {
    /// The call, or the function given.
    value: Expr,
    /// The parameters it gives a value.
    supplied: Vec<usize>,
}

/// Finds the calls that a body makes.
#[derive(Clone, Copy)]
struct Walk<'a> {
    program: &'a Program,
    /// The functions given that each body invokes. With none, each counts as
    /// invoked, with no argument.
    invoked: Option<&'a CallbackUses>,
}

impl Walk<'_> {
    /// Each call in the tests' view that evaluating `statements` may make.
    fn calls_of(self, statements: &[Stmt]) -> Vec<Made> {
        let mut found = Vec::new();
        self.gather(statements, &mut found);
        found
    }

    fn gather(self, statements: &[Stmt], found: &mut Vec<Made>) {
        walk_statements(statements, &mut |value| {
            let ExprKind::Call {
                callee, arguments, ..
            } = &value.kind
            else {
                return;
            };
            // A function written out and called on the spot.
            if let Callee::Anonymous(function) = callee {
                self.gather(&function.body.statements, found);
            }
            // A call outside the view never comes back into it, except by a
            // function that it is given.
            let Some(called) = callee.declaration() else {
                return;
            };
            if callee.test_candidates().is_some() {
                found.push(Made {
                    value: value.clone(),
                    supplied: supplied_slots(arguments),
                });
            }
            if let Some(invoked) = self.invoked {
                for (target, value, supplied) in
                    invoked.of_made_call(self.program, value, called, arguments)
                {
                    self.given(target, value, supplied, found);
                }
            } else {
                for argument in arguments {
                    if let ExprKind::StaticCallable(target) = &argument.value.kind {
                        self.given(target, &argument.value, &[], found);
                    }
                }
            }
        });
    }

    /// FN-17: the calls that invoking `target`, written as `value`, makes
    /// where it is given the arguments `supplied`.
    fn given(self, target: &Callee, value: &Expr, supplied: &[usize], found: &mut Vec<Made>) {
        if let Callee::Anonymous(function) = target {
            self.gather(&function.body.statements, found);
        } else if let Some(declared) = target.declaration()
            && target.test_candidates().is_some()
        {
            found.push(Made {
                value: value.clone(),
                supplied: callback_slots(self.program, declared, supplied),
            });
        }
    }
}

/// What a call evaluates: the body of an instance, or a default.
struct Evaluated {
    /// The function called.
    declaration: Declared,
    /// For a default, its place and its parameter's name.
    default: Option<(Location, String)>,
}

/// What the tests of one module reach.
struct Reached<'a> {
    walk: Walk<'a>,
    /// Each thing evaluated, with an edge to each other it evaluates.
    graph: DiGraph<Evaluated, ()>,
    /// The nodes of the instances.
    instances: HashMap<InstanceKey, NodeIndex>,
    /// The instances, in the order they are met.
    made: Vec<Arc<Instance>>,
    /// The nodes of the defaults, by place, and written out as a call takes
    /// them: each generic argument may give another.
    defaults: HashMap<(Location, String), NodeIndex>,
    /// The nodes of the generic defaults, by function and parameter. `None`
    /// for one that makes no call in the tests' view.
    generic_defaults: HashMap<(Declared, usize), Option<NodeIndex>>,
    /// The nodes whose calls are not followed yet.
    pending: Vec<(NodeIndex, Vec<Made>)>,
}

impl<'a> Reached<'a> {
    /// What the tests of `module` reach.
    fn of(module: &Module, walk: Walk<'a>) -> Self {
        let mut reached = Self {
            walk,
            graph: DiGraph::new(),
            instances: HashMap::new(),
            made: Vec::new(),
            defaults: HashMap::new(),
            generic_defaults: HashMap::new(),
            pending: Vec::new(),
        };
        for body in module.test_bodies.iter().flatten() {
            for call in walk.calls_of(&body.statements) {
                reached.call(None, &call);
            }
        }
        while let Some((from, calls)) = reached.pending.pop() {
            // GEN-13: what is past the limit is not told here.
            if reached.graph.node_count() > crate::INSTANCES {
                break;
            }
            for call in &calls {
                reached.call(Some(from), call);
            }
        }
        reached
    }

    /// Each cycle that has a default on it, with its declarations.
    fn cycles(&self) -> impl Iterator<Item = (Vec<NodeIndex>, Vec<Declared>)> + '_ {
        let groups = kosaraju_scc(&self.graph);
        cycles_in(&self.graph, groups, |node| node.declaration)
            .filter(|(group, _)| group.iter().any(|&node| self.graph[node].default.is_some()))
    }

    /// Follows `call`, which `from` makes, or a test's own statements.
    fn call(&mut self, from: Option<NodeIndex>, call: &Made) {
        let program = self.walk.program;
        let callee = match &call.value.kind {
            ExprKind::Call { callee, .. } => callee,
            ExprKind::StaticCallable(callee) => callee.as_ref(),
            _ => return,
        };
        let Some(declaration) = callee.declaration() else {
            return;
        };
        if let Some((key, instance)) = instance_of(program, &call.value) {
            let node = match self.instances.get(&key) {
                Some(&node) => node,
                None => {
                    let mut calls = self.walk.calls_of(&instance.body().statements);
                    if let Some(lines) = instance.expectations() {
                        calls.extend(self.walk.calls_of(&lines.as_body().statements));
                    }
                    let node = self.add(declaration, None, calls);
                    self.instances.insert(key, node);
                    self.made.push(instance);
                    node
                }
            };
            self.edge(from, node);
        }
        self.generic_defaults_of(from, callee);
        let unit = &program.modules[declaration.0];
        let Some(Detail::Callable(signature)) = unit.details.get(declaration.1) else {
            return;
        };
        for (slot, parameter) in signature.parameters.iter().enumerate() {
            if parameter.pack.is_some() || call.supplied.contains(&slot) {
                continue;
            }
            let Some(LeftOut::Default(default)) = left_out(program, callee, slot, parameter) else {
                continue;
            };
            let calls = self.walk.calls_of(&default.body().statements);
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

    /// GEN-2d: the generic defaults that `callee` leaves its parameters to are
    /// evaluated by the call that `from` makes.
    fn generic_defaults_of(&mut self, from: Option<NodeIndex>, callee: &Callee) {
        let (own, inherited): (_, Option<(Declared, &[usize])>) = match callee {
            Callee::Function {
                module,
                declaration,
                defaulted,
                ..
            } => (((*module, *declaration), defaulted), None),
            Callee::Candidate {
                operator,
                operator_defaulted,
                module,
                declaration,
                defaulted,
                ..
            } => (
                ((*module, *declaration), defaulted),
                Some((*operator, &operator_defaulted[..])),
            ),
            _ => return,
        };
        let slots = (own.1.iter().map(|&slot| (own.0, slot))).chain(
            inherited
                .into_iter()
                .flat_map(|(owner, slots)| slots.iter().map(move |&slot| (owner, slot))),
        );
        for (owner, slot) in slots {
            let node = match self.generic_defaults.get(&(owner, slot)) {
                Some(&node) => node,
                None => {
                    let node = self.generic_default(owner, slot, callee);
                    self.generic_defaults.insert((owner, slot), node);
                    node
                }
            };
            if let Some(node) = node {
                self.edge(from, node);
            }
        }
    }

    /// The node of the default of the generic parameter at `slot` of `owner`,
    /// read as a call of `callee` in the tests' view takes it.
    fn generic_default(
        &mut self,
        owner: Declared,
        slot: usize,
        callee: &Callee,
    ) -> Option<NodeIndex> {
        let program = self.walk.program;
        let default = reread_generic_default(program, owner, slot, callee.test_candidates())?;
        let Some(Detail::Callable(signature)) = program.modules[owner.0].details.get(owner.1)
        else {
            return None;
        };
        let of = (default.value.at, signature.generics[slot].name.clone());
        let calls = self.walk.calls_of(&default.into_body().statements);
        (!calls.is_empty()).then(|| self.add(owner, Some(of), calls))
    }

    /// A new node, whose `calls` are followed later.
    fn add(
        &mut self,
        declaration: Declared,
        default: Option<(Location, String)>,
        calls: Vec<Made>,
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
    fn report(&self, tests: &str, diagnostics: &mut Diagnostics) {
        let program = self.walk.program;
        let mut findings = Vec::new();
        for (group, declarations) in self.cycles() {
            for node in group {
                let evaluated = &self.graph[node];
                if let Some((at, name)) = &evaluated.default {
                    let owner = evaluated.declaration;
                    let report = default_cycle(program, owner, name, *at, &declarations);
                    findings.push((owner, report));
                }
            }
        }
        findings.sort_by_key(|(owner, report)| (*owner, report.primary.span.start));
        for (_, report) in findings {
            let told = |earlier: &Diagnostic| {
                earlier.code == Code::Catalogued(codes::DEFAULT_CYCLE)
                    && earlier.primary == report.primary
            };
            if !diagnostics.as_slice().iter().any(told) {
                diagnostics.emit(report.with_note(format!(
                    "with the candidates that the tests of `{tests}` see"
                )));
            }
        }
    }
}

/// UNIT-8, FN-17: along a chain of relays that the tests reach caller first, an
/// instance is walked again only where a summary it reads has grown.
#[test]
fn a_chain_of_relays_in_a_test_is_walked_a_fixed_number_of_times() {
    use std::fmt::Write;

    let walks = |relays: usize| {
        let mut text = String::from(
            "module m\noperator kind<T>(value: T) -> i64\n\
             impl const fn kind<T>(value: T) -> i64 => 0\n",
        );
        for relay in 0..relays {
            let next = relay + 1;
            writeln!(
                text,
                "const fn r{relay}(f: const fn(i64) -> i64) -> i64 => r{next}(f)"
            )
            .unwrap();
        }
        writeln!(
            text,
            "const fn r{relays}(f: const fn(i64) -> i64) -> i64 => f(kind(1))\n\
             test t {{\n    impl const fn kind(value: i64) -> i64 => 1\n    \
             assert r0(fn(x) => kind(x)) == 1\n}}"
        )
        .unwrap();
        let (program, module) = super::callbacks::typed(&text);
        let every = Walk {
            program: &program,
            invoked: None,
        };
        let reached = Reached::of(&program.modules[module], every);
        assert!(reached.made.len() > relays, "{}", reached.made.len());
        let invoked = CallbackUses::of(&program).in_instances(&program, &reached.made);
        invoked.walks
    };
    let (fewer, more) = (walks(8), walks(16));
    assert!(more - fewer <= 2 * 8, "{fewer} and {more} walks");
}
