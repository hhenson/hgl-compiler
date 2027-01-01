//! The printed form of a program's services ([`crate::services`]): its
//! instances by number, what each body that calls one calls, and the plan
//! of each run. Part of [`super`], whose form it follows.
//!
//! A program with no service prints nothing here. A body whose calls name no
//! instance that is known is printed with what is not known of them.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use hgl_analyser::Program;
use hgl_analyser::hir::{ExprKind, ServiceMember};

use super::{at, body_name, declaration_name, numbers};
use crate::Lowered;
use crate::instances::Instances;
use crate::services::{
    AdaptorGraph, Binding, BodyId, Composed, Composition, Delivery, Id, Received, ServicePlan,
    Services, Sites,
};

/// Adds the services of `lowered` to `out`.
pub(super) fn services(out: &mut String, lowered: &Lowered) {
    let services = &lowered.services;
    let unknown = unknown(services);
    let said = |(body, sites): &(BodyId, &Sites)| unknown.contains(body) || !says_nothing(sites);
    if services.is_empty() && !services.bodies().any(|body| said(&body)) {
        return;
    }
    let names = Names {
        program: lowered.program,
        instances: &lowered.instances,
        services,
        unknown: &unknown,
    };
    let _ = writeln!(out, "=== services {}", services.instances().len());
    for number in 0..services.instances().len() {
        let kind = services.instances()[number].kind.as_str();
        let _ = writeln!(out, "#{number} {kind} {}", names.instance(number));
    }
    for (body, sites) in services.bodies().filter(said) {
        let _ = writeln!(out, "--- body {}", names.body(body));
        names.sites(out, sites);
    }
    for (module, test, plan) in services.plans() {
        let unit = &lowered.program.modules[module];
        let run = match test {
            Some(test) => format!("test `{}`", unit.tests[test].name),
            None => "run".to_string(),
        };
        let _ = writeln!(out, "--- plan {} {run} {}", unit.path, at(plan.at));
        names.plan(out, plan);
    }
}

/// The bodies in which a call that names no known instance stands at any
/// depth: one of [`Sites::unread`] or [`Sites::unmade`]. What each run
/// chooses for a mesh or a dispatch is not among what is unknown here.
fn unknown(services: &Services) -> BTreeSet<BodyId> {
    let mut waiting: Vec<BodyId> = services
        .bodies()
        .filter(|(_, sites)| !sites.unread.is_empty() || !sites.unmade.is_empty())
        .map(|(body, _)| body)
        .collect();
    let mut unknown = BTreeSet::new();
    // Nearly every program has none, and then who calls whom says nothing.
    if waiting.is_empty() {
        return unknown;
    }
    let mut callers: BTreeMap<BodyId, Vec<BodyId>> = BTreeMap::new();
    for (body, sites) in services.bodies() {
        for call in &sites.calls {
            callers.entry(call.body).or_default().push(body);
        }
    }
    while let Some(body) = waiting.pop() {
        if unknown.insert(body) {
            waiting.extend(callers.get(&body).into_iter().flatten());
        }
    }
    unknown
}

/// True for a body that has nothing known to do with a service.
fn says_nothing(sites: &Sites) -> bool {
    sites.reaches.is_empty()
        && sites.channels.is_empty()
        && sites.inputs.is_empty()
        && sites.outputs.is_empty()
}

/// Names the parts of a program's services.
struct Names<'a> {
    program: &'a Program,
    instances: &'a Instances,
    services: &'a Services,
    /// The bodies that reach a call of no known instance.
    unknown: &'a BTreeSet<BodyId>,
}

impl Names<'_> {
    fn declaration(&self, id: Id) -> String {
        declaration_name(self.program, id)
    }

    /// An instance, by its own name.
    fn instance(&self, number: usize) -> String {
        self.services.name(self.program, number)
    }

    fn body(&self, body: BodyId) -> String {
        body_name(self.program, self.instances, body)
    }

    fn sites(&self, out: &mut String, sites: &Sites) {
        for (number, child) in sites.children.iter().enumerate() {
            let _ = writeln!(
                out,
                "  child {number} {:?}{} reaches {} {}",
                child.kind,
                inside(child.parent),
                numbers(&child.reaches),
                at(child.at)
            );
        }
        for client in &sites.clients {
            let timeout = client
                .timeout
                .as_ref()
                .map_or(String::new(), |value| format!(" timeout {}", at(value.at)));
            let _ = writeln!(
                out,
                "  client of #{}{}{timeout} {}",
                client.instance,
                inside(client.child),
                at(client.at)
            );
        }
        for call in &sites.calls {
            let reached = self.services.sites(call.body);
            if self.unknown.contains(&call.body)
                || reached.is_some_and(|sites| !sites.reaches.is_empty())
            {
                let _ = writeln!(
                    out,
                    "  composes {}{} {}",
                    self.body(call.body),
                    inside(call.child),
                    at(call.at)
                );
            }
        }
        for (number, channel) in sites.channels.iter().enumerate() {
            let received = match &channel.received {
                Received::Each => "each".to_string(),
                Received::Conflate => "conflate".to_string(),
                Received::Burst(None) => "burst".to_string(),
                Received::Burst(Some(limit)) => format!("burst of {}", at(limit.at)),
            };
            let path = match &channel.path {
                Some(path) => place(Some(path)),
                None => " at its adaptor's path".to_string(),
            };
            let reset = if channel.reset.is_some() {
                " reset"
            } else {
                ""
            };
            let counted = match channel.composed {
                Composed::Once => "",
                Composed::MemberOnly => " member input only",
                Composed::CountedAtConstruction => " counted at construction",
            };
            let _ = writeln!(
                out,
                "  channel {number} {}{path} {received}{reset}{}{counted} {}",
                self.declaration(channel.channel),
                inside(channel.child),
                at(channel.at)
            );
        }
        for &path in &sites.unread {
            let _ = writeln!(out, "  path not known {}", at(path));
        }
        for unmade in &sites.unmade {
            let _ = writeln!(
                out,
                "  no instance of {} ({:?}) {}",
                self.declaration(unmade.declaration),
                unmade.why,
                at(unmade.at)
            );
        }
        for input in &sites.inputs {
            let reads: Vec<String> = input.reads.iter().map(|&read| at(read)).collect();
            let _ = writeln!(
                out,
                "  reads {}.{} {}",
                self.declaration(input.interface),
                match input.member {
                    ServiceMember::Sent => "(sent)",
                    member => member.as_str(),
                },
                reads.join(" ")
            );
        }
        for output in &sites.outputs {
            let _ = writeln!(
                out,
                "  assigns {:?} {} statement {} {}",
                output.kind,
                self.declaration(output.interface),
                output.statement,
                at(output.at)
            );
        }
        let _ = writeln!(out, "  reaches {}", numbers(&sites.reaches));
    }

    fn plan(&self, out: &mut String, plan: &ServicePlan) {
        for (number, binding) in plan.bindings.iter().enumerate() {
            let Binding {
                at: written,
                adaptor,
                native,
                generic,
                ..
            } = *binding;
            let native = if native { " native" } else { "" };
            let generic = if generic { " generic" } else { "" };
            let _ = writeln!(
                out,
                "  bind {number}{native}{generic} {} {}",
                self.declaration(adaptor),
                at(written)
            );
        }
        for (number, graph) in plan.graphs.iter().enumerate() {
            self.graph(out, number, graph);
        }
        let order: Vec<String> = plan
            .composition
            .iter()
            .map(|part| match part {
                Composition::Adaptor(graph) => graph.to_string(),
                Composition::Host(host) => format!("host{host}"),
            })
            .collect();
        let _ = writeln!(out, "  order {}", order.join(" "));
        if plan.check_wiring {
            let _ = writeln!(out, "  check cycles at wiring");
        }
        for (instance, serving) in &plan.serving {
            let called = if serving.called { "" } else { ", not called" };
            let _ = writeln!(out, "  #{instance} by graph {}{called}", serving.graph);
        }
        for send in &plan.sends {
            let compared = if send.compared_at_start {
                " max_burst compared at start"
            } else {
                ""
            };
            let _ = writeln!(
                out,
                "  graph {} channel {} to #{}{compared}",
                send.graph, send.call, send.instance
            );
        }
        let _ = writeln!(out, "  entry");
        let mut entry = String::new();
        self.sites(&mut entry, &plan.entry);
        for line in entry.lines() {
            let _ = writeln!(out, "  {line}");
        }
    }

    fn graph(&self, out: &mut String, number: usize, graph: &AdaptorGraph) {
        let body = graph.body.map_or(" no body".to_string(), |body| {
            format!(" {}", self.body(body))
        });
        let options = match graph.applied.as_deref().map(|bind| &bind.call.kind) {
            Some(ExprKind::Call { arguments, .. }) => format!(" options {}", arguments.len()),
            _ => String::new(),
        };
        let serves: Vec<String> = graph
            .serves
            .iter()
            .map(|served| {
                let displaced = if served.displaced { " displaced" } else { "" };
                let crosses = |name: &str, delivery: Option<Delivery>| match delivery {
                    Some(Delivery::FedBack) => format!(" {name} fed back"),
                    Some(Delivery::Wiring) => format!(" {name} at wiring"),
                    Some(Delivery::Direct) => format!(" {name} direct"),
                    None => String::new(),
                };
                format!(
                    "#{}{displaced}{}{}",
                    served.instance,
                    crosses("arrives", served.arrives),
                    crosses("response", served.response)
                )
            })
            .collect();
        let _ = writeln!(
            out,
            "  graph {number} of bind {}{body}{}{options} serves {}",
            graph.binding,
            place(graph.path.as_deref()),
            serves.join(", ")
        );
    }
}

/// ` at "venue.b"`, and nothing for no path.
fn place(path: Option<&str>) -> String {
    path.map_or(String::new(), |path| format!(" at {path:?}"))
}

/// ` in child 2`, and nothing for no child.
fn inside(child: Option<usize>) -> String {
    child.map_or(String::new(), |child| format!(" in child {child}"))
}
