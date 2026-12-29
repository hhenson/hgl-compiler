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
//! FN-3 counts a call of a graph whose declaration is known where the calling
//! graph is declared. A module does not know the graphs of a module that
//! imports it, so a round never crosses a module: one that a candidate of
//! another module or of an application closes is accepted here.
//!
//! A call of an operator counts the candidate selected where the call is
//! written: in a declaration of a module, what the module as released
//! selects (TST-1); in one of a test or an application, what that selects.
//! So a round that a test's candidate closes through a graph of its module
//! is accepted here too.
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
use crate::codes;
use crate::hir::{Body, Callee, Expr, ExprKind, Node, Stmt, ValueCategory, walk_block_nodes_if};
use crate::program::{Phase, Program};

/// The always-wired calls of graphs each graph makes, in source order.
type Wired = HashMap<Declared, Vec<(Location, Declared)>>;

/// Reports each largest set of graphs that reach one another by
/// always-wired calls once: in its first graph, at that graph's first
/// always-wired call of a graph of the set.
pub(super) fn check(program: &Program, diagnostics: &mut Diagnostics) {
    let wired = wired(program);
    report(program, &wired, diagnostics);
}

/// The calls of graphs of its own module that each graph makes. The body of
/// a declaration is read in the view of the place it is written in, so a
/// call there has the candidate that place selects.
fn wired(program: &Program) -> Wired {
    let mut found = Wired::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for (declaration, body) in unit.bodies.iter().enumerate() {
            let graph = (module, declaration);
            let Some(body) = body.as_ref().filter(|_| is_graph(program, graph)) else {
                continue;
            };
            let calls = always_wired(body)
                .into_iter()
                .filter(|&(_, called)| called.0 == module && is_graph(program, called))
                .collect();
            found.insert(graph, calls);
        }
    }
    found
}

fn is_graph(program: &Program, (module, declaration): Declared) -> bool {
    // GEN-39g.5: dispatch edges have their own termination check.
    // FN-3, MESH-1: an ask depends on a key, even in an always-wired branch.
    let unit = &program.modules[module];
    unit.phases.get(declaration) == Some(&Some(Phase::Graph))
        && !matches!(
            unit.declarations[declaration].kind,
            crate::DeclarationKind::Dispatch | crate::DeclarationKind::Mesh
        )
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

/// Reports each set of `wired`.
fn report(program: &Program, wired: &Wired, diagnostics: &mut Diagnostics) {
    // The order of two places (the errors chapter): modules by path, and a
    // test's declarations after the others of their module.
    let order = |&(module, declaration): &Declared| {
        let unit = &program.modules[module];
        let test_only = unit.declarations[declaration].test_only;
        (unit.path.as_str(), module, test_only, declaration)
    };
    let mut findings = Vec::new();
    let groups = groups(wired);
    // The group each graph is in, for one look at each call.
    let group_of: HashMap<Declared, usize> = groups
        .iter()
        .enumerate()
        .flat_map(|(group, members)| members.iter().map(move |&member| (member, group)))
        .collect();
    for (group, mut members) in groups.into_iter().enumerate() {
        let inside = |called: Declared| group_of.get(&called) == Some(&group);
        members.sort_by(|left, right| order(left).cmp(&order(right)));
        let first = members[0];
        // One graph is a round only where it calls itself.
        let Some(&(at, called)) = wired[&first].iter().find(|&&(_, called)| inside(called)) else {
            continue;
        };
        findings.push((first, at, round(wired, first, called, inside)));
    }
    findings.sort_by(|left, right| order(&left.0).cmp(&order(&right.0)));
    for (_, at, round) in findings {
        diagnostics.emit(recursive(program, at, &round));
    }
}

/// The largest sets of graphs that reach one another by the calls of `wired`.
fn groups(wired: &Wired) -> Vec<Vec<Declared>> {
    let graph = graph_of(wired);
    kosaraju_scc(&graph)
        .into_iter()
        .map(|group| group.into_iter().map(|node| graph[node]).collect())
        .collect()
}

/// A node for each graph of `wired`, and one edge to each graph it calls, in
/// the order first called.
fn graph_of(wired: &Wired) -> DiGraph<Declared, ()> {
    let mut graph: DiGraph<Declared, ()> = DiGraph::new();
    let mut nodes: HashMap<Declared, NodeIndex> = HashMap::new();
    let mut graphs: Vec<_> = wired.keys().copied().collect();
    graphs.sort_unstable();
    for &declared in &graphs {
        nodes.insert(declared, graph.add_node(declared));
    }
    for declared in &graphs {
        // `update_edge` would look through the edges before it for each call.
        let mut met: HashSet<NodeIndex> = HashSet::new();
        for (_, called) in &wired[declared] {
            // A graph whose body was not read makes no call.
            let Some(&called) = nodes.get(called) else {
                continue;
            };
            if met.insert(called) {
                graph.add_edge(nodes[declared], called, ());
            }
        }
    }
    graph
}

/// The graphs on the shortest round that `first`'s call of `called` begins.
/// `inside` tells the graphs of their set: a call that leaves it comes back
/// to none of them, so it is not followed.
fn round(
    wired: &Wired,
    first: Declared,
    called: Declared,
    inside: impl Fn(Declared) -> bool,
) -> Vec<Declared> {
    let mut from: HashMap<Declared, Declared> = HashMap::from([(called, first)]);
    let mut waiting = VecDeque::from([called]);
    while let Some(graph) = waiting.pop_front() {
        if graph == first {
            break;
        }
        for &(_, next) in wired.get(&graph).into_iter().flatten() {
            if inside(next)
                && let std::collections::hash_map::Entry::Vacant(entry) = from.entry(next)
            {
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

/// `graph.recursive` at the call that begins `round` (FN-3).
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
        Code::Catalogued(codes::GRAPH_RECURSIVE),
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

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use hgl_diagnostics::Location;
    use hgl_source::{SourceMap, Span};

    use super::{Declared, Wired, graph_of, groups, round};

    /// The calls of the graphs of one module, each graph by its position.
    fn wired(calls: &[Vec<usize>]) -> Wired {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "module m\n").expect("a small source");
        let at = Location::new(file, Span::empty(0));
        calls
            .iter()
            .enumerate()
            .map(|(graph, calls)| {
                let calls = calls.iter().map(|&called| (at, (0, called))).collect();
                ((0, graph), calls)
            })
            .collect()
    }

    /// FN-3: a graph that a graph calls often is one edge of it.
    #[test]
    fn a_graph_called_twice_is_one_edge() {
        let graph = graph_of(&wired(&[vec![0, 1, 0, 2, 1], vec![], vec![1, 1]]));
        assert_eq!(graph.edge_count(), 4);
    }

    /// FN-3: finding a round reads the calls of the graphs that can be on it,
    /// and not those of a graph that they all call.
    #[test]
    fn a_round_reads_no_graph_outside_its_set() {
        for pairs in [16, 32] {
            // `A` is `2 * i` and `B` the one after it. Each `B` calls the hub
            // before its `A`, and the hub calls as many leaves.
            let hub = 2 * pairs;
            let mut calls = Vec::new();
            for pair in 0..pairs {
                calls.push(vec![2 * pair + 1]);
                calls.push(vec![hub, 2 * pair]);
            }
            calls.push((hub + 1..=hub + pairs).collect());
            calls.resize(hub + 1 + pairs, Vec::new());
            let wired = wired(&calls);
            let groups = groups(&wired);
            let read = Cell::new(0);
            for pair in 0..pairs {
                let (first, second): (Declared, Declared) = ((0, 2 * pair), (0, 2 * pair + 1));
                let group = groups
                    .iter()
                    .find(|group| group.contains(&first))
                    .expect("its set");
                assert_eq!(group.len(), 2);
                let found = round(&wired, first, second, |called| {
                    read.set(read.get() + 1);
                    group.contains(&called)
                });
                assert_eq!(found, [first, second]);
            }
            // The two calls of each `B`.
            assert_eq!(read.get(), 2 * pairs);
        }
    }
}
