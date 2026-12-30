//! When what a client sends reaches its adaptor and what comes back
//! reaches the client (SVC-21, SVC-23, SVC-24), and the order that the
//! adaptors of a run have among themselves (SVC-22, SVC-39 item 4). Part
//! of [`super`]. The cycles of its connections are in
//! [`connections`](super::connections).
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
//! * its connections form a cycle that no feedback breaks (SVC-39): so
//!   does it;
//! * only the building of a graph decides whether a feedback stands or
//!   such a cycle is there. Either guess can be observed, so this one is
//!   not written yet (#2592).

use std::collections::{BTreeMap, HashMap};

use hgl_analyser::hir::Expr;
use hgl_analyser::{Detail, InterfaceKind, Program};
use hgl_diagnostics::{Category, Code, Diagnostic, Diagnostics, Location};

use super::admission::{Told, failure};
use super::bodies::{BodyId, Sites, Table};
use super::connections::{Connections, cycles};
use super::flow::{Certainty, Children, Flow, Flows, Source, Summary};
use super::{
    Composition, Delivery, Id, ServicePlan, Services, bind_of, instance_of, options, runs, short,
};
use crate::codes;
use crate::instances::Instances;
use crate::work::{Work, note};

/// Gives each plan of `services` its timing. One that fails is taken out,
/// and `diagnostics` says why. The first report of it is kept for the
/// target too ([`Services::refused`]): one of admission, where it has one.
pub(super) fn settle(
    services: &mut Services,
    program: &Program,
    instances: &Instances,
    meshes: &crate::meshes::Meshes,
    diagnostics: &mut Diagnostics,
) {
    let mut timing = Timing {
        program,
        instances,
        table: &services.table,
        sites: &services.bodies,
        flows: Flows::new(program, instances, Children::Followed),
        whole: Flows::new(program, instances, Children::Whole),
    };
    let refused = &mut services.refused;
    let mut told = Told::of(diagnostics);
    let runs: HashMap<_, _> = runs(program)
        .into_iter()
        .map(|run| ((run.module, run.test, run.at), run.call))
        .collect();
    let mut timed = |module: usize, test: Option<usize>, plan: &mut ServicePlan| {
        timing.flows.set_view((module, test));
        timing.whole.set_view((module, test));
        if let Some(run) = meshes.run((module, test), plan.at) {
            plan.hosts.clone_from(&run.groups);
        }
        note(Work::RunLookup);
        let call = runs.get(&(module, test, plan.at));
        let reports = call.map_or_else(Vec::new, |call| timing.plan(module, call, plan));
        let passed = reports.is_empty();
        // What is only not written yet is a report of the build.
        let mut failures = reports.iter();
        let failure = failures.find(|one| one.category != Category::Build);
        if let Some(report) = failure.or(reports.first()) {
            refused.push((plan.at, report.clone()));
        }
        told.tell(reports);
        passed
    };
    for (&(module, test), plans) in &mut services.evals {
        plans.retain_mut(|(_, plan)| timed(module, Some(test), plan));
    }
    services
        .applications
        .retain(|&module, plan| timed(module, None, plan));
}

/// What the plans of one program are timed with.
struct Timing<'a, 's> {
    program: &'a Program,
    instances: &'a Instances,
    table: &'s Table,
    sites: &'s BTreeMap<BodyId, Sites>,
    flows: Flows<'a>,
    /// The same with each outermost temporal child as one vertex.
    whole: Flows<'a>,
}

/// MESH-8: hosts follow the adaptor graphs in the vertex numbering.
enum Target {
    Service(usize),
    Mesh(Id),
}

/// One call between adaptors or hosts in this run.
struct GraphStep {
    from: usize,
    to: usize,
    target: Target,
    at: Location,
    certainty: Certainty,
}

impl<'a> Timing<'a, '_> {
    /// Times `plan`, a run of `module` whose entry's call is `entry`.
    /// Gives what it fails on: the first kind of thing alone, as the next
    /// is judged on what that one leaves.
    fn plan(&mut self, module: usize, entry: &Expr, plan: &mut ServicePlan) -> Vec<Diagnostic> {
        let summaries = self.summaries(module, plan, Children::Followed);
        let calls = self.calls(plan, &summaries);
        let mut reports = self.call_cycles(plan, &calls);
        for (graph, summary) in summaries.iter().enumerate() {
            if let Some(summary) = summary {
                reports.extend(self.feedbacks(plan, graph, summary));
            }
        }
        if !reports.is_empty() {
            return reports;
        }
        let called = self.flows.entry(entry);
        let connections = self.connections(plan, &self.flows);
        let reports = connections.rejected(&connections.steps(&called, &summaries));
        if !reports.is_empty() {
            return reports;
        }
        let summaries = self.summaries(module, plan, Children::Whole);
        let called = self.whole.entry(entry);
        let connections = self.connections(plan, &self.whole);
        let reports = connections.unwritten(&connections.steps(&called, &summaries));
        if reports.is_empty() {
            let count = plan.graphs.len() + plan.hosts.len();
            for graph in order(count, &calls, |call| self.ranks(call)) {
                if graph < plan.graphs.len() {
                    plan.order.push(graph);
                    plan.composition.push(Composition::Adaptor(graph));
                } else {
                    plan.composition
                        .push(Composition::Host(graph - plan.graphs.len()));
                }
            }
        }
        reports
    }

    /// The connections of `plan`, whose summaries are of `flows`.
    fn connections<'r>(
        &'r self,
        plan: &'r ServicePlan,
        flows: &'r Flows<'a>,
    ) -> Connections<'r, 'a> {
        Connections {
            program: self.program,
            table: self.table,
            sites: self.sites,
            plan,
            flows,
        }
    }

    /// [`Timing::summary`] of each graph of `plan`.
    fn summaries(
        &mut self,
        module: usize,
        plan: &ServicePlan,
        children: Children,
    ) -> Vec<Option<Summary>> {
        (0..plan.graphs.len())
            .map(|graph| self.summary(module, plan, graph, children))
            .collect()
    }

    /// What the graph at `graph` does, with the options its `bind` gives.
    /// `None` for a native adaptor. An unmade HGL adaptor has no monomorphised
    /// body, so its declared body supplies its input-to-output flow (SVC-23,
    /// SVC-39).
    fn summary(
        &mut self,
        module: usize,
        plan: &ServicePlan,
        graph: usize,
        children: Children,
    ) -> Option<Summary> {
        let binding = plan.bindings[plan.graphs[graph].binding];
        if binding.native {
            return None;
        }
        let (body, generics) = match plan.graphs[graph].body {
            Some(body) => (body, &[][..]),
            None => (
                BodyId::Declared(binding.adaptor),
                plan.graphs[graph].generics.as_slice(),
            ),
        };
        let locals = match body {
            BodyId::Declared((module, declaration)) => {
                &self.program.modules[module].bodies[declaration]
                    .as_ref()?
                    .locals
            }
            BodyId::Instance(position) => &self.instances.at(position)?.body.locals,
        };
        let written = bind_of(self.program, module, binding.bind);
        let bind = plan.graphs[graph].applied.as_deref().or(written)?;
        let options = options(self.program, bind, locals);
        let flows = match children {
            Children::Followed => &mut self.flows,
            Children::Whole => &mut self.whole,
        };
        flows.graph_with_generics(body, &options, generics)
    }

    fn kind(&self, instance: usize) -> InterfaceKind {
        self.table.all[instance].kind
    }

    /// True for a call that puts the adaptor called before its caller:
    /// one of anything but a `request` (SVC-39 item 4).
    fn ranks(&self, call: &GraphStep) -> bool {
        match call.target {
            Target::Service(instance) => self.kind(instance) != InterfaceKind::Request,
            Target::Mesh(_) => true,
        }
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
                // MESH-8: only outside asks call the host. No edge of
                // this kind is added between two members.
                if let Some(host) = plan.host(call.interface) {
                    found.push(GraphStep {
                        from,
                        to: plan.graphs.len() + host,
                        target: Target::Mesh(call.interface),
                        at: call.at,
                        certainty,
                    });
                    continue;
                }
                let Some(instance) = instance_of(self.program, self.table, call) else {
                    continue;
                };
                let serving = plan.serving.get(&instance);
                if let Some(serving) = serving.filter(|_| self.is_service(instance)) {
                    found.push(GraphStep {
                        from,
                        to: serving.graph,
                        target: Target::Service(instance),
                        at: call.at,
                        certainty,
                    });
                }
            }
        }
        for (host, group) in plan.hosts.iter().enumerate() {
            for (&instance, &at) in &group.clients {
                if let Some(serving) = plan
                    .serving
                    .get(&instance)
                    .filter(|_| self.is_service(instance))
                {
                    found.push(GraphStep {
                        from: plan.graphs.len() + host,
                        to: serving.graph,
                        target: Target::Service(instance),
                        at,
                        certainty: Certainty::Certain,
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
        let found = self.rejected(&certain);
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
        self.rejected(&all).iter().map(report).collect()
    }

    /// Each group of `calls` in a cycle with one on it that is of no
    /// `request`: a short cycle through that one, which is first.
    fn rejected<'c>(&self, calls: &[&'c GraphStep]) -> Vec<Vec<&'c GraphStep>> {
        let ends: Vec<(usize, usize)> = calls.iter().map(|call| (call.from, call.to)).collect();
        let cycles = cycles(&ends, |call| self.ranks(calls[call]));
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
        let name = |call: &GraphStep| match call.target {
            Target::Service(instance) => short(self.program, &self.table.all[instance]),
            Target::Mesh((module, declaration)) => format!(
                "mesh `{}`",
                self.program.modules[module].declarations[declaration].name
            ),
        };
        if let [own] = cycle {
            let adaptor = self.adaptor(plan, own.from);
            let text = format!("`{adaptor}` calls {}, which it serves itself", name(own));
            return (text, Vec::new());
        }
        let graph_name = |graph: usize| {
            if graph < plan.graphs.len() {
                format!("`{}`", self.adaptor(plan, graph))
            } else {
                plan.hosts[graph - plan.graphs.len()].description(self.program)
            }
        };
        let calls = cycle.iter().map(|call| {
            format!(
                "{} calls {}, which {} serves",
                graph_name(call.from),
                name(call),
                graph_name(call.to)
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
        // SVC-23 item 2: "of the same service as the input and of every
        // other it serves", and of no channel. A `publish` has none.
        let judged: Vec<&Flow> = self
            .service_outputs(plan, graph)
            .iter()
            .filter_map(|output| summary.outputs.get(output))
            .collect();
        for place in 0..plan.graphs[graph].serves.len() {
            let interface = plan.graphs[graph].serves[place].interface;
            let kind = self.program.modules[interface.0].declarations[interface.1]
                .kind
                .interface();
            // A `feed` takes nothing, and what is sent on a channel is
            // never fed back (SVC-25). A `publish`'s dictionary is an
            // input as `keys` and `requests` are (SVC-53).
            let Some(
                kind @ (InterfaceKind::Subscribe | InterfaceKind::Request | InterfaceKind::Publish),
            ) = kind
            else {
                continue;
            };
            let depends = |flow: &Flow| {
                note(Work::OutputProbe);
                flow.depends(Source::Input(interface))
            };
            let arrives = judged.iter().filter_map(|flow| depends(flow)).max();
            let response = (kind == InterfaceKind::Request)
                .then(|| summary.outputs.get(&interface).and_then(depends));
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
            // SVC-52: the member has the name of the parameter.
            Some(InterfaceKind::Publish) => {
                match &self.program.modules[module].details[declaration] {
                    Detail::Callable(signature) => signature
                        .parameters
                        .iter()
                        .find(|parameter| !parameter.configuration)
                        .map_or("", |parameter| &parameter.name),
                    _ => "",
                }
            }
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
pub(super) fn unsettled_report(at: Location, what: String, rule: &'static str) -> Diagnostic {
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
    let mut placed = vec![false; count];
    while let Some(next) = (0..count).find(|&graph| {
        note(Work::OrderCandidate);
        let mut waits = before.iter().filter(|call| call.from == graph);
        !placed[graph] && waits.all(|call| placed[call.to])
    }) {
        placed[next] = true;
        order.push(next);
    }
    order
}
