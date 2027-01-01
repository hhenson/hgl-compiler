//! The cycles of a run's connections (SVC-39 items 1 to 3 and 6). Part of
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
//! A temporal child is one node (item 6): a summary has all it takes lead to
//! all it gives and sends. A step that only such a child makes names it
//! ([`Step::through`]), and the report of a cycle through one says what to
//! write instead.

use std::collections::{BTreeMap, HashMap, HashSet};

use petgraph::algo::{astar, tarjan_scc};
use petgraph::graph::{DiGraph, NodeIndex};

use hgl_analyser::hir::Stmt;
use hgl_analyser::{InterfaceKind, Program};
use hgl_diagnostics::{Diagnostic, Location};

use super::admission::failure;
use super::bodies::{BodyId, OutputKind, Sites, Table};
use super::flow::{CallId, Certainty, Child, Construct, Flow, Flows, Source, Summary};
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
    /// The temporal child that makes the step, where no path of connections
    /// does without it (item 6).
    through: Option<Child>,
}

/// How a report names a child that `construct` makes, and what it says to
/// write instead.
fn words(construct: Construct) -> (&'static str, &'static str) {
    match construct {
        Construct::Return => (
            "what follows a `return` in a branch",
            "Sending in one `if` and reading in another, with no such `return` before them, is \
             accepted",
        ),
        Construct::If => (
            "an `if`",
            "Sending in one `if` and reading in another is accepted",
        ),
        Construct::Switch => (
            "a `switch`",
            "Sending in one `switch` and reading in another is accepted",
        ),
        Construct::Map => (
            "a `map`",
            "Sending in one `map` and reading in another is accepted",
        ),
        Construct::Reduce => (
            "a `reduce`",
            "Sending in one `reduce` and reading in another is accepted",
        ),
        Construct::Capture => (
            "a `capture`",
            "Sending in one `capture` and reading in another is accepted",
        ),
        Construct::Dispatch => (
            "a call of a `dispatch` that selects while the graph runs",
            "Sending in one such call and reading in another is accepted",
        ),
        Construct::Given => (
            "a call that is given a function",
            "Sending in one such call and reading in another is accepted",
        ),
    }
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

/// SVC-23, SVC-39, MESH-8: a feedback chosen at construction can
/// break an otherwise certain cycle, including one through a host.
fn direct(delivery: Option<Delivery>) -> Option<Certainty> {
    match delivery {
        Some(Delivery::FedBack) => None,
        Some(Delivery::Wiring) => Some(Certainty::Possible),
        _ => Some(Certainty::Certain),
    }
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
                if kind != InterfaceKind::Publish
                    && let Some(certainty) = direct(provider.response)
                {
                    steps.push(Step {
                        from: Vertex::Given(instance),
                        to: Vertex::Host(host),
                        certainty,
                        at,
                        through: None,
                    });
                }
                if kind != InterfaceKind::Feed
                    && let Some(certainty) = direct(provider.arrives)
                {
                    steps.push(Step {
                        from: Vertex::Host(host),
                        to: Vertex::Sent(instance),
                        certainty,
                        at,
                        through: None,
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
                if let (Some(certainty), Some((from, direct))) = (flow.step(source), from) {
                    steps.push(Step {
                        from,
                        to,
                        certainty: certainty.min(direct),
                        at,
                        through: flow.through(source),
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
    fn vertex(&self, source: Source, graph: Option<usize>) -> Option<(Vertex, Certainty)> {
        match source {
            Source::Input(interface) => {
                let served = self.served(graph, interface)?;
                Some((Vertex::Sent(served.instance), direct(served.arrives)?))
            }
            Source::Given(call) => {
                // MESH-3: a live result is read immediately. The key and
                // its release cross a feedback, so there is no reverse edge.
                if let Some(host) = self.plan.host(self.flows.call(call).interface) {
                    return Some((Vertex::Host(host), Certainty::Certain));
                }
                let instance = self.instance(call, graph)?;
                let served = self.plan.provider(instance)?;
                Some((Vertex::Given(instance), direct(served.response)?))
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

    /// SVC-39: check possible cycles again at construction.
    pub(super) fn has_cycle(&self, steps: &[Step]) -> bool {
        !cycles(&self.ends(steps), |_| true).is_empty()
    }

    /// Only cycles that are already certain fail admission: one report for
    /// each group of vertices in a cycle. Where a group has a cycle that no
    /// child makes, that is the one told, as writing something else for a
    /// child would leave it.
    pub(super) fn rejected(&self, steps: &[Step]) -> Vec<Diagnostic> {
        let certain = steps.iter().copied();
        let certain = certain.filter(|step| step.certainty == Certainty::Certain);
        let certain: Vec<Step> = certain.collect();
        let ends = self.ends(&certain);
        let plain = (0..certain.len()).filter(|&place| certain[place].through.is_none());
        let plain: Vec<usize> = plain.collect();
        let plain_ends: Vec<_> = plain.iter().map(|&place| ends[place]).collect();
        let mut found = cycles(&plain_ends, |_| true);
        for place in found.iter_mut().flatten() {
            *place = plain[*place];
        }
        if plain.len() < certain.len() {
            let (all, groups) = grouped_cycles(&ends, |_| true);
            let told: HashSet<usize> = found.iter().map(|cycle| groups[cycle[0]]).collect();
            let untold = all.into_iter();
            found.extend(untold.filter(|cycle| !told.contains(&groups[cycle[0]])));
            found.sort();
        }
        let report = |cycle: &Vec<usize>| {
            let steps: Vec<Step> = cycle.iter().map(|&place| certain[place]).collect();
            self.report(&steps)
        };
        found.iter().map(report).collect()
    }

    /// The failure of the run on `cycle`. Where a temporal child makes one of
    /// its steps, it names that child (item 6).
    fn report(&self, cycle: &[Step]) -> Diagnostic {
        let mut text = format!(
            "the connections of this run form a cycle, and no feedback stands on it: {}",
            self.text(cycle)
        );
        let child = cycle.iter().find_map(|step| step.through);
        let named = child.map(|child| (child.at, words(child.construct)));
        if let Some((_, (name, instead))) = named {
            text += &format!(
                ". All that {name} reads comes before all that it sends, as it is one node of \
                 the graph. {instead}, where no such node holds both and no other cycle is left"
            );
        }
        let report = failure(codes::local::CONNECTION_CYCLE, cycle[0].at, text, "SVC-39");
        let report = match named {
            Some((at, (name, _))) => {
                report.with_related(at, format!("{name} is one node of the graph"))
            }
            None => report,
        };
        self.related(report, cycle)
    }

    /// The numbers of the vertices that each of `steps` leads between.
    fn ends(&self, steps: &[Step]) -> Vec<(usize, usize)> {
        let count = self.table.all.len();
        let ends = steps.iter();
        ends.map(|step| (step.from.index(count), step.to.index(count)))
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
    grouped_cycles(edges, through).0
}

/// [`cycles`], and by the place of each edge the group that its tail is in.
fn grouped_cycles(
    edges: &[(usize, usize)],
    through: impl Fn(usize) -> bool,
) -> (Vec<Vec<usize>>, Vec<usize>) {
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
    let tails = ends.iter().map(|(from, _)| group[from.index()]).collect();
    (found, tails)
}

#[cfg(test)]
mod tests {
    use super::{cycles, grouped_cycles};
    use crate::work::{Work, counted};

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

    /// SVC-39: the group of each edge is told from the vertices that the
    /// edges meet, however high their numbers are.
    #[test]
    fn sparse_vertices_are_grouped_by_the_edges_that_meet_them() {
        let far = usize::MAX;
        let edges = [(far, 7), (7, far), (7, 2), (2, 9), (9, 2)];
        let ((found, groups), met) =
            counted(Work::CycleVertex, || grouped_cycles(&edges, |_| true));
        assert_eq!(found, [[0, 1], [3, 4]]);
        assert_eq!(met, 4);
        assert!(groups[0] == groups[1] && groups[1] == groups[2]);
        assert!(groups[3] == groups[4] && groups[3] != groups[0]);
    }
}
