//! When what a client sends reaches its adaptor and what comes back
//! reaches the client (SVC-21, SVC-23, SVC-24), and the order that the
//! adaptors of a run have among themselves (SVC-22, SVC-39 item 4). Part
//! of [`super`].
//!
//! ```text
//! an admitted ServicePlan and the Flows of its graphs --[settle]-->
//!     its feedbacks and its order, or a report
//! ```
//!
//! A run is reported, and has no plan, where
//!
//! * its adaptors call in a cycle with a call on it that is no call of a
//!   `request` (SVC-39 item 4): it fails admission;
//! * only the building of a graph decides whether a feedback stands or
//!   such a cycle is there. Either guess can be observed, so this one is
//!   not written yet (#2592).

use petgraph::algo::{astar, tarjan_scc};
use petgraph::graph::{DiGraph, NodeIndex};

use hgl_analyser::{InterfaceKind, Program};
use hgl_diagnostics::{Category, Code, Diagnostic, Diagnostics, Location};

use super::admission::{failure, tell};
use super::bodies::{BodyId, Table};
use super::flow::{Certainty, Children, Flows, ServiceCall, Source, Summary};
use super::{Delivery, Id, ServicePlan, Services, bind_of, options, short};
use crate::codes;
use crate::instances::Instances;

/// Gives each plan of `services` its timing. One that fails is taken out,
/// and `diagnostics` says why. The report of one that is only not written
/// yet is kept for the target too ([`Services::unwritten`]).
pub(super) fn settle(
    services: &mut Services,
    program: &Program,
    instances: &Instances,
    diagnostics: &mut Diagnostics,
) {
    let mut timing = Timing {
        program,
        instances,
        table: &services.table,
        flows: Flows::new(program, instances, Children::Followed),
    };
    let unwritten = &mut services.unwritten;
    let mut timed = |module: usize, plan: &mut ServicePlan| {
        let reports = timing.plan(module, plan);
        let passed = reports.is_empty();
        let left = reports.iter().all(|one| one.category == Category::Build);
        if let Some(report) = reports.first().filter(|_| left) {
            unwritten.push((plan.at, report.clone()));
        }
        tell(reports, diagnostics);
        passed
    };
    for (&(module, _), plans) in &mut services.evals {
        plans.retain_mut(|(_, plan)| timed(module, plan));
    }
    services
        .applications
        .retain(|&module, plan| timed(module, plan));
}

/// What the plans of one program are timed with.
struct Timing<'a, 's> {
    program: &'a Program,
    instances: &'a Instances,
    table: &'s Table,
    flows: Flows<'a>,
}

/// One call that an adaptor graph makes of a service: `from` calls
/// `instance`, which `to` serves, each graph by its place in the plan.
struct GraphStep {
    from: usize,
    to: usize,
    instance: usize,
    at: Location,
    certainty: Certainty,
}

impl Timing<'_, '_> {
    /// Times `plan`, a run of `module`. Gives what it fails on.
    fn plan(&mut self, module: usize, plan: &mut ServicePlan) -> Vec<Diagnostic> {
        let summaries: Vec<Option<Summary>> = (0..plan.graphs.len())
            .map(|graph| self.summary(module, plan, graph))
            .collect();
        let calls = self.calls(plan, &summaries);
        let mut reports = self.call_cycles(plan, &calls);
        for (graph, summary) in summaries.iter().enumerate() {
            if let Some(summary) = summary {
                reports.extend(self.feedbacks(plan, graph, summary));
            }
        }
        if reports.is_empty() {
            plan.order = order(plan.graphs.len(), &calls, |call| self.ranks(call));
        }
        reports
    }

    /// What the graph at `graph` does, with the options its `bind` gives.
    /// `None` for a native adaptor.
    fn summary(&mut self, module: usize, plan: &ServicePlan, graph: usize) -> Option<Summary> {
        let body = plan.graphs[graph].body?;
        let locals = match body {
            BodyId::Declared((module, declaration)) => {
                &self.program.modules[module].bodies[declaration]
                    .as_ref()?
                    .locals
            }
            BodyId::Instance(position) => &self.instances.at(position)?.body.locals,
        };
        let binding = plan.bindings[plan.graphs[graph].binding];
        let written = bind_of(self.program, module, binding.bind);
        let bind = plan.graphs[graph].applied.as_deref().or(written)?;
        let options = options(self.program, bind, locals);
        self.flows.graph(body, &options)
    }

    /// The instance that `call` names. A channel's is in
    /// [`ServicePlan::sends`].
    fn instance(&self, call: &ServiceCall) -> Option<usize> {
        let arguments = (&call.generics[..], &call.type_packs[..]);
        self.table
            .find(self.program, call.interface, arguments, call.path.clone())
    }

    fn kind(&self, instance: usize) -> InterfaceKind {
        self.table.all[instance].kind
    }

    /// True for a call that puts the adaptor called before its caller:
    /// one of anything but a `request` (SVC-39 item 4).
    fn ranks(&self, call: &GraphStep) -> bool {
        self.kind(call.instance) != InterfaceKind::Request
    }

    fn adaptor(&self, plan: &ServicePlan, graph: usize) -> &str {
        let (module, declaration) = plan.bindings[plan.graphs[graph].binding].adaptor;
        &self.program.modules[module].declarations[declaration].name
    }

    /// Each call of a service that an adaptor graph of `plan` makes. "An
    /// adaptor's body may call services": a channel is none.
    fn calls(&self, plan: &ServicePlan, summaries: &[Option<Summary>]) -> Vec<GraphStep> {
        let mut found = Vec::new();
        for (from, summary) in summaries.iter().enumerate() {
            for (&call, &certainty) in summary.iter().flat_map(|summary| &summary.calls) {
                let call = self.flows.call(call);
                let Some(instance) = self.instance(call) else {
                    continue;
                };
                let serving = plan.serving.get(&instance);
                if let Some(serving) = serving.filter(|_| self.is_service(instance)) {
                    found.push(GraphStep {
                        from,
                        to: serving.graph,
                        instance,
                        at: call.at,
                        certainty,
                    });
                }
            }
        }
        found
    }

    fn is_service(&self, instance: usize) -> bool {
        self.kind(instance) != InterfaceKind::Channel
    }

    /// SVC-39 item 4: "Only `request`s are called in a cycle: every call
    /// on one is a call of a `request`."
    fn call_cycles(&self, plan: &ServicePlan, calls: &[GraphStep]) -> Vec<Diagnostic> {
        let certain: Vec<&GraphStep> = calls
            .iter()
            .filter(|call| call.certainty == Certainty::Certain)
            .collect();
        let found = self.rejected(plan, &certain);
        if !found.is_empty() {
            let report = |cycle: &Vec<&GraphStep>| {
                let (message, others) = self.cycle_text(plan, cycle);
                let report = failure(
                    codes::local::CALL_CYCLE,
                    cycle[0].at,
                    format!(
                        "the adaptors of this run call each other in a cycle, and not every call \
                         on it is of a `request`: {message}"
                    ),
                    "SVC-39",
                );
                let report = others
                    .into_iter()
                    .fold(report, |report, (at, text)| report.with_related(at, text));
                report.with_related(plan.at, "the run")
            };
            return found.iter().map(report).collect();
        }
        let all: Vec<&GraphStep> = calls.iter().collect();
        let report = |cycle: &Vec<&GraphStep>| {
            let unsettled = cycle
                .iter()
                .find(|call| call.certainty == Certainty::Possible)
                .unwrap_or(&cycle[0]);
            let (message, _) = self.cycle_text(plan, cycle);
            unsettled_report(
                unsettled.at,
                format!("whether the adaptors of this run call each other in a cycle ({message})"),
                "SVC-39",
            )
            .with_related(plan.at, "the run")
        };
        self.rejected(plan, &all).iter().map(report).collect()
    }

    /// Each group of `calls` in a cycle with one on it that is of no
    /// `request`: a short cycle through that one, which is first.
    fn rejected<'c>(&self, plan: &ServicePlan, calls: &[&'c GraphStep]) -> Vec<Vec<&'c GraphStep>> {
        let ends: Vec<(usize, usize)> = calls.iter().map(|call| (call.from, call.to)).collect();
        let cycles = cycles(plan.graphs.len(), &ends, |call| self.ranks(calls[call]));
        cycles
            .into_iter()
            .map(|cycle| cycle.into_iter().map(|call| calls[call]).collect())
            .collect()
    }

    /// The calls of `cycle` in words, and each but the first with its
    /// place.
    fn cycle_text(
        &self,
        plan: &ServicePlan,
        cycle: &[&GraphStep],
    ) -> (String, Vec<(Location, String)>) {
        let name = |call: &GraphStep| short(self.program, &self.table.all[call.instance]);
        if let [own] = cycle {
            let adaptor = self.adaptor(plan, own.from);
            let text = format!("`{adaptor}` calls {}, which it serves itself", name(own));
            return (text, Vec::new());
        }
        let calls = cycle.iter().map(|call| {
            format!(
                "`{}` calls {}, which `{}` serves",
                self.adaptor(plan, call.from),
                name(call),
                self.adaptor(plan, call.to)
            )
        });
        let calls: Vec<String> = calls.collect();
        let others = cycle.iter().zip(&calls).skip(1);
        let others = others.map(|(call, text)| (call.at, text.clone())).collect();
        (calls.join("; "), others)
    }

    /// Says where the feedbacks of the graph at `graph` stand, whose body
    /// does `summary` (SVC-23, SVC-24).
    fn feedbacks(
        &self,
        plan: &mut ServicePlan,
        graph: usize,
        summary: &Summary,
    ) -> Vec<Diagnostic> {
        let mut reports = Vec::new();
        for place in 0..plan.graphs[graph].serves.len() {
            let interface = plan.graphs[graph].serves[place].interface;
            let kind = self.program.modules[interface.0].declarations[interface.1]
                .kind
                .interface();
            // A `feed` takes nothing, and what is sent on a channel is
            // never fed back (SVC-25).
            let Some(kind @ (InterfaceKind::Subscribe | InterfaceKind::Request)) = kind else {
                continue;
            };
            // SVC-23 item 2: "of the same service as the input and of
            // every other it serves", and of no channel.
            let depends = |output: Id| {
                let flow = summary.outputs.get(&output)?;
                flow.depends(Source::Input(interface))
            };
            let judged = self.service_outputs(plan, graph);
            let arrives = judged.into_iter().filter_map(depends).max();
            let response = (kind == InterfaceKind::Request).then(|| depends(interface));
            let unsettled = [arrives, response.flatten()].contains(&Some(Certainty::Possible));
            if unsettled {
                reports.push(self.unsettled(plan, graph, interface));
                continue;
            }
            let delivery = |depends: Option<Certainty>| match depends {
                Some(_) => Delivery::FedBack,
                None => Delivery::Direct,
            };
            let served = &mut plan.graphs[graph].serves[place];
            served.arrives = Some(delivery(arrives));
            served.response = response.map(delivery);
        }
        reports
    }

    /// The services whose outputs the graph at `graph` assigns.
    fn service_outputs(&self, plan: &ServicePlan, graph: usize) -> Vec<Id> {
        let serves = plan.graphs[graph].serves.iter();
        serves
            .filter(|served| self.is_service(served.instance))
            .map(|served| served.interface)
            .collect()
    }

    /// The report that only the building of the graph at `graph` decides
    /// what depends on its input of `interface`.
    fn unsettled(&self, plan: &ServicePlan, graph: usize, interface: Id) -> Diagnostic {
        let (module, declaration) = interface;
        let interface = &self.program.modules[module].declarations[declaration];
        let member = match interface.kind.interface() {
            Some(InterfaceKind::Request) => "requests",
            _ => "keys",
        };
        let binding = plan.bindings[plan.graphs[graph].binding];
        unsettled_report(
            binding.at,
            format!(
                "whether an output of `{}` depends on `{}.{member}`",
                self.adaptor(plan, graph),
                interface.name
            ),
            "SVC-23",
        )
        .with_related(plan.at, "the run")
    }
}

/// The report that `what` is known only once the graph is built.
fn unsettled_report(at: Location, what: String, rule: &'static str) -> Diagnostic {
    Diagnostic::error(
        Category::Build,
        Code::Local(codes::local::WIRED_TIMING),
        at,
        format!(
            "{what} is known only as the graph is built, and the compiler does not write such a \
             run yet (#2592)"
        ),
    )
    .with_rule(rule)
}

/// The graphs `0..count`, each after those it has a call to that `ranks`,
/// and otherwise in their own order. SVC-39 item 4 leaves no cycle of
/// these calls.
fn order(count: usize, calls: &[GraphStep], ranks: impl Fn(&GraphStep) -> bool) -> Vec<usize> {
    let before: Vec<&GraphStep> = calls.iter().filter(|call| ranks(call)).collect();
    let mut order: Vec<usize> = Vec::with_capacity(count);
    while let Some(next) = (0..count).find(|graph| {
        let mut waits = before.iter().filter(|call| call.from == *graph);
        !order.contains(graph) && waits.all(|call| order.contains(&call.to))
    }) {
        order.push(next);
    }
    order
}

/// Of each group of the vertices `0..count` that `edges` join in a cycle,
/// a short cycle, as places in `edges` in order round it. Its first edge is
/// one that `through` holds of; a group with none has no entry.
fn cycles(
    count: usize,
    edges: &[(usize, usize)],
    through: impl Fn(usize) -> bool,
) -> Vec<Vec<usize>> {
    let mut graph = DiGraph::<(), usize>::new();
    let nodes: Vec<NodeIndex> = (0..count).map(|_| graph.add_node(())).collect();
    for (place, &(from, to)) in edges.iter().enumerate() {
        graph.add_edge(nodes[from], nodes[to], place);
    }
    let mut group = vec![0; count];
    let groups = tarjan_scc(&graph);
    for (number, members) in groups.iter().enumerate() {
        for member in members {
            group[member.index()] = number;
        }
    }
    // The edges from the head of `place` back to its tail, by the way with
    // the fewest.
    let back = |place: usize| {
        let (from, to) = edges[place];
        let goal = |node| node == nodes[from];
        let (_, path) = astar(&graph, nodes[to], goal, |_| 1, |_| 0)?;
        let steps = path.windows(2).filter_map(|pair| {
            let between = graph.edges_connecting(pair[0], pair[1]);
            between.map(|edge| *edge.weight()).min()
        });
        Some(std::iter::once(place).chain(steps).collect::<Vec<_>>())
    };
    let mut shortest: Vec<Option<Vec<usize>>> = vec![None; groups.len()];
    for (place, &(from, to)) in edges.iter().enumerate() {
        if group[from] != group[to] || !through(place) {
            continue;
        }
        let Some(cycle) = back(place) else { continue };
        let known = &mut shortest[group[from]];
        if known.as_ref().is_none_or(|known| cycle.len() < known.len()) {
            *known = Some(cycle);
        }
    }
    let mut found: Vec<Vec<usize>> = shortest.into_iter().flatten().collect();
    found.sort();
    found
}
