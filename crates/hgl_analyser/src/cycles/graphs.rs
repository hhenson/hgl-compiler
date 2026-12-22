//! Graphs that always call themselves (FN-3, RUN-4).
//!
//! Wiring composes what a graph calls, so a graph may call itself only
//! where an ordinary value ends the calls: wiring takes one branch of an
//! ordinary `if` or `switch` (CTRL-1, CTRL-15), and every branch of a
//! temporal one. A call is *always wired* where no ordinary value decides
//! whether wiring evaluates it:
//!
//! * it stands in no branch of an ordinary `if`, no case of an ordinary
//!   `switch` and no body of a loop, the expression a loop form repeats
//!   included;
//! * no earlier `return` can skip it. A `return` in a branch of a temporal
//!   `if`, or in a case of a temporal `switch`, ends that branch alone
//!   (CTRL-14);
//! * it stands in no anonymous function's body and in no operand of `type`.
//!
//! No condition's value is looked at. A round of one or more always-wired
//! calls is reported in the declaration, whether or not anything calls it.
//! Any other recursion is accepted here and is wiring's to bound.
//!
//! The typed program has the definition each call selected. A call of an
//! operator counts where the declaration fixes the candidate; one that each
//! instance selects (GEN-7) has no callee here. Giving a function as an
//! argument is no call of it, and a call of a function parameter is none of
//! a graph this check knows (FN-17).

use std::collections::{HashMap, HashSet, VecDeque};

use hgl_diagnostics::{Category, Code, Diagnostic, Diagnostics, Location};
use petgraph::algo::kosaraju_scc;
use petgraph::graph::{DiGraph, NodeIndex};

use super::Declared;
use crate::hir::{Body, Callee, Expr, ExprKind, Node, Stmt, ValueCategory, walk_block_nodes_if};
use crate::program::{Phase, Program};
use crate::types::Detail;
use crate::{InstanceInputs, TestCandidateScope, codes};

/// The always-wired calls of graphs each graph makes, in source order.
type Wired = HashMap<Declared, Vec<(Location, Declared)>>;

/// Reports each largest set of graphs that reach one another by
/// always-wired calls once: in its first graph, at that graph's first
/// always-wired call of a graph of the set.
pub(super) fn check(program: &Program, diagnostics: &mut Diagnostics) {
    let mut reported = HashSet::new();
    let ordinary: Vec<_> = program
        .modules
        .iter()
        .enumerate()
        .flat_map(|(module, unit)| {
            (0..unit.declarations.len()).map(move |position| (module, position))
        })
        .collect();
    report(
        program,
        &wired(program, ordinary, None),
        &mut reported,
        diagnostics,
    );
    // TST-1, UNIT-14: a test's or another application's own candidate can
    // close a round through a module's graph that calls the operator. Such
    // a round goes through the candidate.
    for view in TestCandidateScope::all(program) {
        let private: Vec<_> = program.modules[view.module()]
            .declarations
            .iter()
            .enumerate()
            .filter(|(_, declaration)| {
                declaration.kind.candidate().is_some()
                    && (declaration.test_owner.is_some()
                        || program.modules[view.module()].application)
                    && TestCandidateScope::sees(program, Some(view), view.module(), declaration)
            })
            .map(|(position, _)| (view.module(), position))
            .collect();
        report(
            program,
            &wired(program, private, Some(view)),
            &mut reported,
            diagnostics,
        );
    }
}

/// The calls of the graphs among `from`, and of each graph they reach,
/// read in `view`.
fn wired(program: &Program, from: Vec<Declared>, view: Option<TestCandidateScope>) -> Wired {
    let mut found = Wired::new();
    let mut waiting = from;
    while let Some(graph) = waiting.pop() {
        if found.contains_key(&graph) || !is_graph(program, graph) {
            continue;
        }
        let calls = body_in(program, graph, view, always_wired).unwrap_or_default();
        let calls: Vec<_> = calls
            .into_iter()
            .filter(|&(_, called)| is_graph(program, called))
            .collect();
        waiting.extend(calls.iter().map(|&(_, called)| called));
        found.insert(graph, calls);
    }
    found
}

fn is_graph(program: &Program, (module, declaration): Declared) -> bool {
    program.modules[module].phases.get(declaration) == Some(&Some(Phase::Graph))
}

/// Gives `read` the body of `graph` as `view` reads it: read again where
/// it calls an operator that a test or an application has a candidate of.
/// A test's own declarations are written in its view, and a generic body
/// is judged where it is declared (GEN-7).
fn body_in<R>(
    program: &Program,
    (module, declaration): Declared,
    view: Option<TestCandidateScope>,
    read: impl Fn(&Body) -> R,
) -> Option<R> {
    let unit = &program.modules[module];
    let written = unit.bodies.get(declaration)?.as_ref()?;
    let owner = unit.declarations[declaration].typing_owner();
    let generic = matches!(
        &unit.details[declaration],
        Detail::Callable(signature) if !signature.generics.is_empty()
    );
    if let Some(view) = view
        && !unit.declarations[declaration].test_only
        && !generic
        && program.private_operator_uses.borrow().contains(&owner)
    {
        let inputs = InstanceInputs {
            test_candidates: Some(view),
            ..InstanceInputs::default()
        };
        let made = program.make_instance((module, declaration), &[], &[], inputs)?;
        return Some(read(program.instance(made).body()));
    }
    Some(read(written))
}

/// The always-wired calls in a graph's body, in source order.
fn always_wired(body: &Body) -> Vec<(Location, Declared)> {
    let mut scan = Scan::default();
    scan.statements(&body.statements);
    scan.calls.sort_by_key(|(at, _)| at.span.start);
    scan.calls
}

/// A reading of one body in the order wiring evaluates it.
#[derive(Default)]
struct Scan {
    calls: Vec<(Location, Declared)>,
    /// How many ordinary branches, cases and loop bodies enclose what is
    /// read.
    decided: usize,
    /// True after a `return` that can skip what follows.
    skipped: bool,
}

impl Scan {
    fn statements(&mut self, statements: &[Stmt]) {
        walk_block_nodes_if(statements, None, &mut |node| self.enter(node));
    }

    fn expression(&mut self, expression: &Expr) {
        walk_block_nodes_if(&[], Some(expression), &mut |node| self.enter(node));
    }

    /// Reads `node`, and says whether the walk is to read what it holds.
    fn enter(&mut self, node: Node<'_>) -> bool {
        match node {
            Node::Statement(statement) => self.statement(statement),
            Node::Expression(expression) => self.value(expression),
        }
    }

    fn statement(&mut self, statement: &Stmt) -> bool {
        match statement {
            // What a `return` gives is evaluated before it returns.
            Stmt::Return { value, .. } => {
                if let Some(value) = value {
                    self.expression(value);
                }
                self.skipped = true;
            }
            Stmt::Switch {
                selector,
                cases,
                default,
                ..
            } => {
                self.expression(selector);
                let temporal = selector.category == ValueCategory::Connection;
                for body in cases.iter().map(|case| &case.body).chain(default) {
                    self.arm(temporal, |scan| scan.statements(body));
                }
            }
            // What a loop iterates over is evaluated without a pass.
            Stmt::For { sequence, body, .. } => {
                self.expression(sequence);
                self.arm(false, |scan| scan.statements(body));
            }
            Stmt::While {
                condition, body, ..
            } => {
                if let Some(condition) = condition {
                    self.expression(condition);
                }
                self.arm(false, |scan| scan.statements(body));
            }
            _ => return true,
        }
        false
    }

    fn value(&mut self, expression: &Expr) -> bool {
        match &expression.kind {
            ExprKind::If {
                condition,
                then,
                otherwise,
                ..
            } => {
                self.expression(condition);
                let temporal = condition.category == ValueCategory::Connection;
                for branch in std::iter::once(then).chain(otherwise) {
                    self.arm(temporal, |scan| scan.expression(branch));
                }
                false
            }
            ExprKind::ListComprehension {
                sequence, entry, ..
            } => {
                self.expression(sequence);
                self.arm(false, |scan| scan.expression(entry));
                false
            }
            ExprKind::Call { callee, .. } => {
                if self.decided == 0
                    && !self.skipped
                    && let Some(called) = Callee::declaration(callee)
                {
                    self.calls.push((expression.at, called));
                }
                true
            }
            _ => true,
        }
    }

    /// Reads a branch, a case or a loop's body. Wiring evaluates each arm
    /// of a temporal choice, and a `return` there ends that arm alone.
    fn arm(&mut self, temporal: bool, read: impl FnOnce(&mut Self)) {
        if temporal {
            let skipped = self.skipped;
            read(self);
            self.skipped = skipped;
        } else {
            self.decided += 1;
            read(self);
            self.decided -= 1;
        }
    }
}

/// Reports each set of `wired` that has no graph `reported` holds.
fn report(
    program: &Program,
    wired: &Wired,
    reported: &mut HashSet<Declared>,
    diagnostics: &mut Diagnostics,
) {
    // The order of two places (the errors chapter): modules by path, and a
    // test's declarations after the others of their module.
    let order = |&(module, declaration): &Declared| {
        let unit = &program.modules[module];
        let test_only = unit.declarations[declaration].test_only;
        (unit.path.as_str(), module, test_only, declaration)
    };
    let mut graph: DiGraph<Declared, ()> = DiGraph::new();
    let mut nodes: HashMap<Declared, NodeIndex> = HashMap::new();
    let mut graphs: Vec<_> = wired.keys().copied().collect();
    graphs.sort_unstable();
    for &declared in &graphs {
        nodes.insert(declared, graph.add_node(declared));
    }
    for declared in &graphs {
        for (_, called) in &wired[declared] {
            graph.update_edge(nodes[declared], nodes[called], ());
        }
    }
    let mut findings = Vec::new();
    for group in kosaraju_scc(&graph) {
        let mut members: Vec<Declared> = group.iter().map(|&node| graph[node]).collect();
        members.sort_by(|left, right| order(left).cmp(&order(right)));
        let first = members[0];
        // One graph is a round only where it calls itself.
        let Some(&(at, called)) = wired[&first]
            .iter()
            .find(|(_, called)| members.contains(called))
        else {
            continue;
        };
        if members.iter().any(|member| reported.contains(member)) {
            continue;
        }
        reported.extend(members.iter().copied());
        findings.push((first, at, round(wired, first, called)));
    }
    findings.sort_by(|left, right| order(&left.0).cmp(&order(&right.0)));
    for (_, at, round) in findings {
        diagnostics.emit(recursive(program, at, &round));
    }
}

/// The graphs on the shortest round that `first`'s call of `called` begins.
fn round(wired: &Wired, first: Declared, called: Declared) -> Vec<Declared> {
    let mut from: HashMap<Declared, Declared> = HashMap::from([(called, first)]);
    let mut waiting = VecDeque::from([called]);
    while let Some(graph) = waiting.pop_front() {
        if graph == first {
            break;
        }
        for &(_, next) in &wired[&graph] {
            if let std::collections::hash_map::Entry::Vacant(entry) = from.entry(next) {
                entry.insert(graph);
                waiting.push_back(next);
            }
        }
    }
    let mut round = Vec::new();
    let mut graph = from[&first];
    while graph != first {
        round.push(graph);
        graph = from[&graph];
    }
    round.push(first);
    round.reverse();
    round
}

/// `graph.recursive` at the call that begins `round`. The pinned catalogue
/// has no row for it yet, so the code is this compiler's own until it does.
fn recursive(program: &Program, at: Location, round: &[Declared]) -> Diagnostic {
    let names: Vec<String> = round
        .iter()
        .map(|&(module, declaration)| {
            format!(
                "`{}`",
                program.modules[module].declarations[declaration].name
            )
        })
        .collect();
    let message = match names.as_slice() {
        [name] => format!("{name} always calls itself"),
        [name, through @ ..] => {
            format!(
                "{name} always calls itself, through {}",
                through.join(", then ")
            )
        }
        [] => unreachable!("a round has the graph it begins in"),
    };
    let mut report = Diagnostic::error(
        Category::Type,
        Code::Local(codes::local::GRAPH_RECURSIVE),
        at,
        message,
    )
    .with_rule("FN-3")
    .with_note("no ordinary `if`, `switch` or loop decides a call on the way round");
    for &(module, declaration) in &round[1..] {
        report = report.with_related(
            program.modules[module].declarations[declaration].at,
            "a graph on the way round",
        );
    }
    report
}
