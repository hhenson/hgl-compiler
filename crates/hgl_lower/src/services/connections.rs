//! The cycles of a run's connections (SVC-39 items 1 to 3). Part of
//! [`super`].
//!
//! ```text
//! a timed ServicePlan and the Summary of its entry and of each graph
//!     --[Connections]--> the steps between its services --[cycles]--> reports
//! ```
//!
//! Every client of an instance meets every other where it sends and where
//! it reads. So an instance is two vertices ([`Vertex`]), and what a
//! [`Summary`] says of one graph is the steps between them. A feedback, an
//! arrival and a status are no steps (item 1).
//!
//! A target may rank a temporal child as one node, so the same steps are
//! read again with each outermost child as one vertex
//! ([`Children::Whole`](super::flow::Children::Whole)). A cycle that is
//! only there is no failure: it is not written yet (#2601).

use std::collections::{BTreeMap, HashMap};

use petgraph::algo::{astar, tarjan_scc};
use petgraph::graph::{DiGraph, NodeIndex};

use hgl_analyser::hir::Stmt;
use hgl_analyser::{InterfaceKind, Program};
use hgl_diagnostics::{Category, Code, Diagnostic, Location};

use super::admission::failure;
use super::bodies::{BodyId, OutputKind, Sites, Table};
use super::flow::{CallId, Certainty, Flow, Flows, Source, Summary};
use super::timing::unsettled_report;
use super::{Delivery, Id, Served, ServicePlan, short};
use crate::codes;
use crate::work::{Work, note};

/// A place where the clients of an instance, by its number, meet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Vertex {
    /// What they send: keys, requests, or what is sent on a channel.
    Sent(usize),
    /// What they read of it.
    Given(usize),
    /// A joined group is a single node (MESH-5, MESH-8, TIME-2).
    Host(usize),
}

impl Vertex {
    /// Its number among the vertices of a run.
    fn index(self, instances: usize) -> usize {
        match self {
            Vertex::Sent(instance) => instance * 2,
            Vertex::Given(instance) => instance * 2 + 1,
            Vertex::Host(host) => instances * 2 + host,
        }
    }
}

/// One step: `to` is made from what is at `from`.
#[derive(Debug, Clone, Copy)]
pub(super) struct Step {
    from: Vertex,
    to: Vertex,
    certainty: Certainty,
    /// The call that sends, or the assignment that gives.
    at: Location,
}

/// The connections of one run.
pub(super) struct Connections<'r, 'a> {
    pub(super) program: &'a Program,
    pub(super) table: &'r Table,
    pub(super) sites: &'r BTreeMap<BodyId, Sites>,
    pub(super) plan: &'r ServicePlan,
    /// What the summaries are of.
    pub(super) flows: &'r Flows<'a>,
}

impl Connections<'_, '_> {
    /// The steps of the entry, whose call does `entry`, and of each graph.
    pub(super) fn steps(&self, entry: &Summary, graphs: &[Option<Summary>]) -> Vec<Step> {
        let mut steps = Vec::new();
        self.add(&mut steps, None, entry);
        for (graph, summary) in graphs.iter().enumerate() {
            if let Some(summary) = summary {
                self.add(&mut steps, Some(graph), summary);
            }
        }
        // MESH-8: every direct read precedes the host, every direct
        // send or publication follows it, even across implementations.
        for (host, group) in self.plan.hosts.iter().enumerate() {
            for (&instance, &at) in &group.clients {
                let Some(provider) = self.plan.provider(instance) else {
                    continue;
                };
                let kind = self.kind(instance);
                if kind != InterfaceKind::Publish && provider.response != Some(Delivery::FedBack) {
                    steps.push(Step {
                        from: Vertex::Given(instance),
                        to: Vertex::Host(host),
                        certainty: Certainty::Certain,
                        at,
                    });
                }
                if kind != InterfaceKind::Feed && provider.arrives != Some(Delivery::FedBack) {
                    steps.push(Step {
                        from: Vertex::Host(host),
                        to: Vertex::Sent(instance),
                        certainty: Certainty::Certain,
                        at,
                    });
                }
            }
        }
        steps
    }

    /// Adds the steps of the graph at `graph`, or of the entry.
    fn add(&self, steps: &mut Vec<Step>, graph: Option<usize>, summary: &Summary) {
        let mut lead = |flow: &Flow, to: Vertex, at: Location| {
            for source in flow.sources() {
                let from = self.vertex(source, graph);
                if let (Some(certainty), Some(from)) = (flow.step(source), from) {
                    steps.push(Step {
                        from,
                        to,
                        certainty,
                        at,
                    });
                }
            }
        };
        // What nothing reaches makes no step, wherever it ends.
        let reached = |flow: &Flow| !flow.is_empty();
        for (&call, flow) in summary.sends.iter().filter(|(_, flow)| reached(flow)) {
            // MESH-3 item 3: taking or releasing a key never ranks its host.
            if self.plan.host(self.flows.call(call).interface).is_some() {
                continue;
            }
            if let Some(instance) = self.instance(call, graph) {
                lead(flow, Vertex::Sent(instance), self.flows.call(call).at);
            }
        }
        // What is assigned for a channel is an arrival at its call.
        for (&interface, flow) in summary.outputs.iter().filter(|(_, flow)| reached(flow)) {
            let served = self.served(graph, interface);
            let served =
                served.filter(|served| self.kind(served.instance) != InterfaceKind::Channel);
            if let Some((served, at)) = served.zip(self.assigned(graph, interface)) {
                lead(flow, Vertex::Given(served.instance), at);
            }
        }
    }

    /// The vertex that `source` of the graph at `graph` reads. `None`
    /// where a feedback stands between.
    fn vertex(&self, source: Source, graph: Option<usize>) -> Option<Vertex> {
        match source {
            Source::Input(interface) => {
                let served = self.served(graph, interface)?;
                (served.arrives != Some(Delivery::FedBack)).then_some(Vertex::Sent(served.instance))
            }
            Source::Given(call) => {
                // MESH-3: a live result is read immediately. The key and
                // its release cross a feedback, so there is no reverse edge.
                if let Some(host) = self.plan.host(self.flows.call(call).interface) {
                    return Some(Vertex::Host(host));
                }
                let instance = self.instance(call, graph)?;
                let served = self.plan.provider(instance)?;
                (served.response != Some(Delivery::FedBack)).then_some(Vertex::Given(instance))
            }
            Source::Child => None,
        }
    }

    fn kind(&self, instance: usize) -> InterfaceKind {
        self.table.all[instance].kind
    }

    /// What the graph at `graph` serves as `interface`, where it has
    /// clients there.
    fn served(&self, graph: Option<usize>, interface: Id) -> Option<&Served> {
        let mut serves = self.plan.graphs[graph?].serves.iter();
        serves.find(|served| {
            note(Work::Endpoint);
            served.interface == interface && !served.displaced
        })
    }

    /// Where the graph at `graph` assigns the output of `interface`. For an
    /// unmade HGL adaptor, falls back to the declared body's output statement
    /// (SVC-38, SVC-39).
    fn assigned(&self, graph: Option<usize>, interface: Id) -> Option<Location> {
        let graph = &self.plan.graphs[graph?];
        if let Some(body) = graph.body
            && let Some(sites) = self.sites.get(&body)
        {
            let mut outputs = sites.outputs.iter();
            let output = outputs.find(|output| {
                note(Work::Endpoint);
                output.interface == interface && output.kind != OutputKind::Status
            })?;
            return Some(output.at);
        }
        let binding = self.plan.bindings[graph.binding];
        if binding.native {
            return None;
        }
        let (module, declaration) = binding.adaptor;
        let body = self.program.modules[module].bodies[declaration].as_ref()?;
        body.statements
            .iter()
            .find_map(|statement| match statement {
                Stmt::Output {
                    interface: assigned,
                    at,
                    ..
                } if *assigned == interface => Some(*at),
                _ => None,
            })
    }

    /// The instance that `call` of the graph at `graph` names. A channel's
    /// with no path is the one at the path of the graph (SVC-12).
    fn instance(&self, call: CallId, graph: Option<usize>) -> Option<usize> {
        let call = self.flows.call(call);
        let sends = self.plan.sends.iter();
        let sent = sends
            .filter(|send| Some(send.graph) == graph)
            .find(|send| {
                let body = self.plan.graphs[send.graph].body;
                let sites = body.and_then(|body| self.sites.get(&body));
                sites.is_some_and(|sites| sites.channels[send.call].at == call.at)
            })
            .map(|send| send.instance);
        sent.or_else(|| super::instance_of(self.program, self.table, call))
    }

    /// A report for each group of `steps` in a cycle: a failure of
    /// admission, or where only the building of a graph shows the cycle,
    /// that it is not written yet.
    pub(super) fn rejected(&self, steps: &[Step]) -> Vec<Diagnostic> {
        let certain: Vec<Step> = steps
            .iter()
            .filter(|step| step.certainty == Certainty::Certain)
            .copied()
            .collect();
        let found = self.cycles(&certain);
        if !found.is_empty() {
            let report = |cycle: &Vec<Step>| {
                let text = format!(
                    "the connections of this run form a cycle, and no feedback stands on it: {}",
                    self.text(cycle)
                );
                let report = failure(codes::local::CONNECTION_CYCLE, cycle[0].at, text, "SVC-39");
                self.related(report, cycle)
            };
            return found.iter().map(report).collect();
        }
        let report = |cycle: &Vec<Step>| {
            let open = cycle
                .iter()
                .find(|step| step.certainty == Certainty::Possible)
                .unwrap_or(&cycle[0]);
            let what = format!(
                "whether the connections of this run form a cycle ({})",
                self.text(cycle)
            );
            self.related(unsettled_report(open.at, what, "SVC-39"), cycle)
        };
        self.cycles(steps).iter().map(report).collect()
    }

    /// A report for each group of `steps` in a cycle, where each outermost
    /// temporal child is one vertex and the run is admitted.
    pub(super) fn unwritten(&self, steps: &[Step]) -> Vec<Diagnostic> {
        let report = |cycle: &Vec<Step>| {
            let report = Diagnostic::error(
                Category::Build,
                Code::Local(codes::local::CHILD_CYCLE),
                cycle[0].at,
                format!(
                    "a part of this run that is built while it runs, a branch of an `if` or a \
                     member of a `map` say, both sends and reads on a cycle: {}. The compiler \
                     does not write such a run yet (#2601)",
                    self.text(cycle)
                ),
            );
            self.related(report.with_rule("SVC-39"), cycle)
        };
        self.cycles(steps).iter().map(report).collect()
    }

    fn cycles(&self, steps: &[Step]) -> Vec<Vec<Step>> {
        let ends = steps.iter().map(|step| {
            (
                step.from.index(self.table.all.len()),
                step.to.index(self.table.all.len()),
            )
        });
        let ends: Vec<(usize, usize)> = ends.collect();
        let found = cycles(&ends, |_| true).into_iter();
        found
            .map(|cycle| cycle.into_iter().map(|step| steps[step]).collect())
            .collect()
    }

    /// `cycle` in words: what it leads through, from the start round to it.
    fn text(&self, cycle: &[Step]) -> String {
        let mut names: Vec<String> = cycle.iter().map(|step| self.name(step.from)).collect();
        names.push(format!("and back to {}", self.name(cycle[0].from)));
        names.join(", ")
    }

    fn name(&self, vertex: Vertex) -> String {
        let of = |instance: usize| short(self.program, &self.table.all[instance]);
        match vertex {
            Vertex::Sent(instance) => match self.kind(instance) {
                InterfaceKind::Channel => format!("what is sent on {}", of(instance)),
                InterfaceKind::Request => format!("the requests of {}", of(instance)),
                InterfaceKind::Publish => format!("what is published to {}", of(instance)),
                _ => format!("the keys of {}", of(instance)),
            },
            Vertex::Host(host) => self.plan.hosts[host].description(self.program),
            Vertex::Given(instance) => format!("what {} gives", of(instance)),
        }
    }

    /// `report` with the place of each other step of `cycle`, and the run.
    fn related(&self, mut report: Diagnostic, cycle: &[Step]) -> Diagnostic {
        let first = report.primary;
        for step in cycle.iter().filter(|step| step.at != first) {
            let text = format!("{} leads to {}", self.name(step.from), self.name(step.to));
            report = report.with_related(step.at, text);
        }
        report.with_related(self.plan.at, "the run")
    }
}

/// Of each group of vertices that `edges` join in a cycle, a short cycle,
/// as places in `edges` in order round it. Its first edge is one that
/// `through` holds of; a group with none has no entry.
pub(super) fn cycles(edges: &[(usize, usize)], through: impl Fn(usize) -> bool) -> Vec<Vec<usize>> {
    let mut graph = DiGraph::<(), usize>::new();
    // A vertex that no edge meets is on no cycle, and has no node.
    let mut nodes: HashMap<usize, NodeIndex> = HashMap::new();
    let mut ends = Vec::with_capacity(edges.len());
    for (place, &(from, to)) in edges.iter().enumerate() {
        let [from, to] = [from, to].map(|vertex| {
            *nodes.entry(vertex).or_insert_with(|| {
                note(Work::CycleVertex);
                graph.add_node(())
            })
        });
        graph.add_edge(from, to, place);
        ends.push((from, to));
    }
    let mut group = vec![0; graph.node_count()];
    let groups = tarjan_scc(&graph);
    for (number, members) in groups.iter().enumerate() {
        for member in members {
            group[member.index()] = number;
        }
    }
    // The edges from the head of `place` back to its tail, by the way with
    // the fewest.
    let back = |place: usize| {
        let (from, to) = ends[place];
        let (_, path) = astar(&graph, to, |node| node == from, |_| 1, |_| 0)?;
        let steps = path.windows(2).filter_map(|pair| {
            let between = graph.edges_connecting(pair[0], pair[1]);
            between.map(|edge| *edge.weight()).min()
        });
        Some(std::iter::once(place).chain(steps).collect::<Vec<_>>())
    };
    let mut shortest: Vec<Option<Vec<usize>>> = vec![None; groups.len()];
    for (place, &(from, to)) in ends.iter().enumerate() {
        let (from, to) = (group[from.index()], group[to.index()]);
        if from != to || !through(place) {
            continue;
        }
        let Some(cycle) = back(place) else { continue };
        let known = &mut shortest[from];
        if known.as_ref().is_none_or(|known| cycle.len() < known.len()) {
            *known = Some(cycle);
        }
    }
    let mut found: Vec<Vec<usize>> = shortest.into_iter().flatten().collect();
    found.sort();
    found
}

#[cfg(test)]
mod tests {
    use super::cycles;

    /// SVC-39: independent cycles are given in the order of their first edges,
    /// whatever the numbers of their vertices are.
    #[test]
    fn independent_cycles_keep_the_order_of_their_edges() {
        let apart = [(2, 3), (3, 2), (0, 1), (1, 0)];
        assert_eq!(cycles(&apart, |_| true), [[0, 1], [2, 3]]);
        // Sparse vertices, and a step before either that is on no cycle.
        let sparse = [(40, 9), (9, 7), (7, 9), (90, 2), (2, 90)];
        assert_eq!(cycles(&sparse, |_| true), [[1, 2], [3, 4]]);
    }
}
