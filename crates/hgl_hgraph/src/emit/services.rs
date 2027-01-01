//! Writes the services a program reaches (SVC-4 to SVC-11): an adaptor,
//! a call of a service, the temporal children that hold one, and the
//! instances of a run. Part of the transpiler, the last stage. What serves
//! each instance is lowering's (`hgl_lower::services`), and the objects and
//! nodes of an instance are the runtime library's (`hglrt/services.h`).
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `adaptor desk serves scaled { scaled = f(scaled.keys) }` | a graph, `w_::desk`, given its options, the name of each instance it serves, and `keys` or `requests` as a port; `const ::hgraph::Port<S> scaled = ...;` and, at the end of its body, `::hglrt::services::serve_subscribe<K, S>(wiring_, scaled_instance, scaled)` |
//! | `audit(x)` (SVC-51) | `::hglrt::services::Publish<S>{"m::audit"}(wiring_, x)` |
//! | `limit()` (SVC-4) | `::hglrt::services::Feed<S>{"m::limit"}(wiring_)` |
//! | `scaled(key)` (SVC-5, SVC-37) | `::hglrt::services::Subscribe<K, S, ::hglrt::SelectedEntry<...>>{"m::scaled"}(wiring_, key)`, where the node is that of `dictionary[key]` (`references`) |
//! | `doubled{timeout: 2s}(value)` (SVC-6, SVC-7) | `::hglrt::services::Request<R, Req, Resp>{"m::doubled"}(wiring_, timeout, value)` |
//! | An `if`, a `switch`, a `for`, a `map`, a `capture` or a `reduce` that holds a client at any depth | its node named by `::hglrt::services::holding(wiring_, port, {"m::doubled"})`; one with no result is given one that never ticks (`::hglrt::services::Sink`) and `holding_sink` reads it |
//! | `bind desk{level: 1}` (SVC-11) | in each run of the test or the application, before its bounds: `const T option_00_ = 1;`, once for all the graphs of a generic binding, and `[[maybe_unused]]` where it has none |
//! | A run whose plan has services | in its entry: `const ::hglrt::services::Composing services_;`, each instance opened, each adaptor's graph composed, the entry's call, and each instance closed |
//!
//! The code is the same in simulation and in real time (SVC-27, SVC-28, CSVC-8), and
//! a response is delivered by the client's own node (SVC-8, CSVC-17). An
//! instance is closed after every client is made, so that its adaptor ranks
//! before them (SVC-22).
//!
//! A channel that an adaptor of HGL serves is written in the same way
//! (`hglrt/service_channels.h`):
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `adaptor echo serves wire { wire = f(wire.send) }` (SVC-9) | a graph given the name of the instance, and what is sent as a port; `serve_channel<S, R>(wiring_, wire_instance, wire)` ends its body |
//! | `wire.status = link` (SVC-49) | `const ::hgraph::Port<...> wire_set_status = ...;` and, at the end of the body, `set_status<S, R>(wiring_, wire_instance, wire_set_status)` |
//!
//! `channels` writes the calls of channels and the native adaptors a run
//! binds. A `publish` is served as a `subscribe` is, its dictionary the port,
//! and is assigned nothing (SVC-50, SVC-52).

use hgl_analyser::InterfaceReads;
use std::collections::BTreeMap;

use hgl_analyser::hir::{Bind, Body, Callee, Expr, ExprKind};
use hgl_analyser::{DeclarationKind, Detail, InterfaceKind, Parameter, Program, Type};
use hgl_diagnostics::Location;
use hgl_lower::calls::{LeftOut, default_names_generics, left_out, runtime_arguments};
use hgl_lower::instances::Instance;
use hgl_lower::services::{
    AdaptorBody, BodyId, ChildKind, Delivery, ServicePlan, ServiceTypes, Sites,
};
use hgl_lower::wire::Call;

use super::Emitter;
use super::endpoints::pool;
use super::graphs::WIRING;
use super::names;
use super::nodes::Placed;
use super::reasons;
use super::statements::Scope;

/// SVC-23, SVC-39: the entry and its adaptors share one graph check.
pub(super) fn inspect(plan: &ServicePlan) -> bool {
    if plan.check_wiring {
        return true;
    }
    plan.graphs
        .iter()
        .flat_map(|g| &g.serves)
        .any(|served| [served.arrives, served.response].contains(&Some(Delivery::Wiring)))
}

/// The library's namespace for services.
pub(super) const LIBRARY: &str = "::hglrt::services";

/// The C++ of the types of an instance.
struct Written {
    /// The template arguments that open and serve it.
    opened: String,
    /// The template arguments of a call, without the entry's node.
    called: String,
}

/// What a run writes for its services.
#[derive(Default)]
pub(super) struct RunServices {
    /// What it evaluates first: each a declaration that holds an option,
    /// after what it needs run before it, and where its `bind` is.
    pub(super) options: Vec<(Location, String)>,
    /// The lines at the start of its entry.
    pub(super) opening: Vec<String>,
    /// The lines at the end of its entry.
    pub(super) closing: Vec<String>,
    /// True where `options` declares what holds the run's native adaptors
    /// (`channels`).
    pub(super) adaptors: bool,
    /// True where the first of `options` opens the run's buffer pools, ahead
    /// of an option that is one (TIME-13, condition 3).
    pub(super) pools: bool,
}

/// What one `bind` has evaluated so far in a run. A generic binding has a
/// graph for each set of generic arguments in use, and its graphs share these
/// (SVC-11 item 4, SVC-3b item 5).
#[derive(Default)]
pub(super) struct HeldOptions {
    /// True for a generic binding that nothing uses: no graph is given what
    /// it holds.
    unused: bool,
    options: Vec<HeldOption>,
}

/// One option of a `bind`, held in a C++ constant.
struct HeldOption {
    /// The adaptor's parameter, by its place in the declaration.
    parameter: usize,
    /// The type it is held as.
    ty: Type,
    /// The value, typed; `None` for the null of one left out.
    value: Option<Expr>,
    /// The name of the constant.
    name: String,
}

impl HeldOptions {
    /// What begins the declaration of a constant.
    pub(super) fn constant(&self) -> &'static str {
        match self.unused {
            true => "[[maybe_unused]] const",
            false => "const",
        }
    }

    /// The constant that holds `value` for `parameter` as `ty`, where an
    /// earlier graph of the binding had it evaluated. One whose type or value
    /// names a generic argument differs between two graphs.
    fn find(&self, parameter: usize, ty: &Type, value: Option<&Expr>) -> Option<String> {
        let mut options = self.options.iter();
        let same = options.find(|held| {
            held.parameter == parameter && held.ty == *ty && held.value.as_ref() == value
        })?;
        Some(same.name.clone())
    }
}

/// The names of the instances whose clients, or whose channel calls, stand
/// in one temporal child (SVC-13, SVC-40), each as C++ that gives a string.
/// Empty for a child with none. One of several calls of a channel is named
/// with its place among them (SVC-13 item 2).
#[derive(Default)]
pub(super) struct Holds {
    names: Vec<String>,
}

impl Holds {
    /// True where the child holds a client.
    pub(super) fn any(&self) -> bool {
        !self.names.is_empty()
    }

    /// `port`, the child's result, once its node is named.
    pub(super) fn named(&self, port: String) -> String {
        match self.any() {
            true => format!("{LIBRARY}::holding({WIRING}, {port}, {{{}}})", self.list()),
            false => port,
        }
    }

    /// The statement that names the node of a child with no result of its
    /// own, whose result `port`, of `schema`, never ticks.
    pub(super) fn sink(&self, port: &str, schema: &str) -> String {
        format!(
            "{LIBRARY}::holding_sink<{schema}>({WIRING}, {port}, {{{}}})",
            self.list()
        )
    }

    /// The statement that has `branches_`, a `GivenBranches` of `schema`, name the
    /// node of its switch before the samples of its outputs hide it. `silent` is a
    /// switch with no result of its own. Empty where no branch holds a client.
    pub(super) fn on_selection(&self, silent: bool, schema: &str, indent: &str) -> String {
        if !self.any() {
            return String::new();
        }
        let hold = if silent {
            self.sink("result_", schema)
        } else {
            self.named("result_".into())
        };
        format!("{indent}branches_.on_selection = [&](const auto& result_) {{ {hold}; }};\n")
    }

    /// The graph `graph` of a child with no result, as one with a result.
    pub(super) fn sink_graph(&self, graph: &str) -> String {
        match self.any() {
            true => format!("{LIBRARY}::Sink<{graph}>"),
            false => graph.to_string(),
        }
    }

    /// The names, as the elements of a C++ list.
    pub(super) fn list(&self) -> String {
        self.names.join(", ")
    }
}

impl<'a> Emitter<'a> {
    /// Writes adaptor `index` of the module, or a piece for each of its
    /// instances (SVC-3b item 5).
    pub(super) fn adaptor(&mut self, index: usize) {
        let instances = self.instances;
        for instance in instances.declared(self.module, index) {
            if let Some(at) = instance.pack_use {
                self.unsupported(at, "a read of a pack as a whole");
            } else {
                let scope = std::mem::replace(&mut self.candidate_scope, instance.key().scope);
                self.adaptor_graph(index, Some(instance));
                self.candidate_scope = scope;
            }
            let piece = self.close();
            self.instanced.push((index, instance.suffix.clone(), piece));
        }
        if instances.instanced(self.program, self.module, index) {
            return;
        }
        self.adaptor_graph(index, None);
    }

    /// Writes adaptor `index`, or its instance `instance`, as a graph.
    fn adaptor_graph(&mut self, index: usize, instance: Option<&Instance>) {
        let program = self.program;
        let at = program.modules[self.module].declarations[index].at;
        let id = body_id(self.module, index, instance);
        let Some(adaptor) = self.graphs.adaptor(id) else {
            self.unsupported(at, "an adaptor with no body");
            return;
        };
        let suffix = instance.map(|instance| instance.suffix.as_str());
        let name = &program.modules[self.module].declarations[index].name;
        let shown = match suffix {
            Some(suffix) => format!("adaptor {name}, the instance `{suffix}`"),
            None => format!("adaptor {name}"),
        };
        let shown = format!("{shown}, {}", self.place_of(index));
        self.graph_serving(
            index,
            suffix,
            &adaptor.signature,
            &adaptor.body,
            &shown,
            Some(adaptor),
        );
    }

    /// The statements that give what an adaptor's body assigned to the
    /// instances it serves, in the scope `names` of its locals.
    pub(super) fn serve_outputs(
        &mut self,
        adaptor: &AdaptorBody,
        body: &Body,
        names: &names::LocalNames,
        at: Location,
    ) -> Option<Vec<String>> {
        let mut lines = Vec::new();
        for served in &adaptor.serves {
            let written = self.service_types(&served.types, at)?;
            let kind = served.types.kind.as_str();
            let given = [
                (format!("serve_{kind}"), served.output),
                ("set_status".to_string(), served.status),
            ];
            for (gives, bound) in given {
                let Some(bound) = bound else { continue };
                lines.push(format!(
                    "{LIBRARY}::{gives}<{}>({WIRING}, {}, {});",
                    written.opened,
                    names.local(&body.locals, served.name),
                    names.local(&body.locals, bound)
                ));
            }
        }
        Some(lines)
    }

    /// The schema of what crosses between a caller and an interface (SVC-2,
    /// SVC-13). The library takes a bundle there for a struct or a tuple, so a
    /// nullable collection, whose bundle is neither, is reported.
    pub(super) fn crossing_schema(&mut self, ty: &Type, at: Location) -> Option<String> {
        if matches!(ty.omission_removed(), Type::Nullable(inner) if matches!(**inner, Type::List { .. } | Type::Dict { .. } | Type::Set(_)))
        {
            self.refuse(at, reasons::with(&reasons::TEMPORAL_SCHEMA, &[&ty]));
            return None;
        }
        self.temporal_schema(ty, at)
    }

    /// The C++ of `types`, the types of an instance.
    fn service_types(&mut self, types: &ServiceTypes, at: Location) -> Option<Written> {
        self.piece.services = true;
        if types.kind == InterfaceKind::Publish {
            let published = self.crossing_schema(types.value.as_ref()?, at)?;
            return Some(Written {
                opened: published.clone(),
                called: published,
            });
        }
        let result = match &types.result {
            Some(result) => self.crossing_schema(result, at)?,
            None => "void".to_string(),
        };
        if types.kind == InterfaceKind::Channel {
            self.piece.channels = true;
            let sent = match &types.value {
                Some(sent) => self.crossing_schema(sent, at)?,
                None => "void".to_string(),
            };
            let both = format!("{sent}, {result}");
            return Some(Written {
                opened: both.clone(),
                called: both,
            });
        }
        let value = match &types.value {
            Some(value) => Some(self.written_type(value, at)?),
            None => None,
        };
        let reply = match &types.reply {
            Some(reply) => Some(self.written_type(reply, at)?),
            None => None,
        };
        Some(match (types.kind, value, reply) {
            (InterfaceKind::Subscribe, Some(key), _) => {
                let both = format!("{key}, {result}");
                Written {
                    opened: both.clone(),
                    called: both,
                }
            }
            (InterfaceKind::Request, Some(request), Some(reply)) => Written {
                opened: format!("{request}, {reply}"),
                called: format!("{result}, {request}, {reply}"),
            },
            _ => Written {
                opened: result.clone(),
                called: result,
            },
        })
    }

    /// The name of the instance `number`, as a C++ string.
    fn service_name(&self, number: usize) -> String {
        names::string(&self.services.name(self.program, number))
    }

    /// What `call`, of an interface (SVC-2), is called as: given the wiring
    /// and the call's inputs, it makes the client, or the nodes of a
    /// channel's call, and gives what it is given.
    pub(super) fn service_call(&mut self, at: Location, call: &Call) -> Option<String> {
        let program = self.program;
        let services = self.services;
        let kind = call.callee.declaration().and_then(|(module, declaration)| {
            let declared = &program.modules[module].declarations[declaration];
            declared.kind.interface()
        });
        if kind == Some(InterfaceKind::Channel) {
            return self.channel_call(at, call);
        }
        let Some((number, types)) = services
            .called(program, call)
            .and_then(|number| Some((number, services.types(program, number)?)))
        else {
            self.refuse(at, &reasons::UNWIRED_CALL);
            return None;
        };
        let written = self.service_types(&types, at)?;
        let name = self.service_name(number);
        let (client, arguments) = match types.kind {
            InterfaceKind::Feed => ("Feed", written.called),
            InterfaceKind::Request => ("Request", written.called),
            InterfaceKind::Publish => ("Publish", written.called),
            InterfaceKind::Subscribe | InterfaceKind::Channel => {
                // SVC-37: what the call gives is what `dictionary[key]`
                // over the adaptor's output gives.
                let instance = &services.instances()[number];
                let output = program.interface_output(
                    instance.interface,
                    (&instance.generics, &instance.type_packs),
                )?;
                // SVC-42: a key with parts is given as an atomic.
                let key = super::keyed::key_connection(program, &output)?;
                let (entry, _) = self.selected_entry(at, &output, (&key, at))?;
                ("Subscribe", format!("{}, {entry}", written.called))
            }
        };
        Some(format!("{LIBRARY}::{client}<{arguments}>{{{name}}}"))
    }

    /// The instances whose clients, or whose channel calls, stand in the
    /// child that the construct at `at` makes in the body being written.
    pub(super) fn holds(&mut self, at: Location, kinds: &[ChildKind]) -> Holds {
        let Some(sites) = self.sites else {
            return Holds::default();
        };
        let made = |child: usize| {
            let child = &sites.children[child];
            child.at == at && kinds.contains(&child.kind)
        };
        let mut reached: std::collections::BTreeSet<usize> = (0..sites.children.len())
            .filter(|&child| made(child))
            .flat_map(|child| &sites.children[child].reaches)
            .copied()
            .collect();
        // GEN-39e.7: a program chooses what a dispatch in the child holds.
        if let Some(view) = self.view {
            reached.extend(self.services.child_clients(self.program, view, sites, made));
        }
        let mut names: Vec<String> = reached
            .into_iter()
            .map(|number| self.service_name(number))
            .collect();
        // SVC-40: an adaptor's graph is given the name of what it calls.
        for (place, (call, name)) in sites.channels.iter().zip(&self.called).enumerate() {
            let within = std::iter::successors(call.child, |&child| sites.children[child].parent);
            if !within.into_iter().any(made) {
                continue;
            }
            match super::channels::site(sites, place) {
                Some(site) => names.push(format!("{{{name}, {site}}}")),
                None => names.push(name.clone()),
            }
        }
        self.piece.services |= !names.is_empty();
        Holds { names }
    }

    /// SVC-13: name the clients of the selected implementations.
    pub(super) fn dispatch_holds(&mut self, bodies: Vec<BodyId>) -> Holds {
        let clients =
            self.services
                .dispatch_clients(self.program, self.view.expect("dispatch plan"), bodies);
        self.piece.services |= !clients.is_empty();
        Holds {
            names: clients
                .into_iter()
                .map(|number| self.service_name(number))
                .collect(),
        }
    }

    /// Writes with `write` what composes `sites`.
    pub(super) fn with_sites<T>(
        &mut self,
        sites: Option<&'a Sites>,
        write: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let before = std::mem::replace(&mut self.sites, sites);
        let written = write(self);
        self.sites = before;
        written
    }

    /// What the run at `at`, whose plan is `plan`, writes for its services
    /// (SVC-11). `None` where the target does not write one of them yet,
    /// which is reported.
    pub(super) fn run_services(
        &mut self,
        at: Location,
        plan: Option<&ServicePlan>,
    ) -> Option<RunServices> {
        let Some(plan) = plan else {
            // RUN-2, SVC-11: one that fails admission is not run. Lowering
            // reports it, and one that it does not time yet (#2601).
            if let Some(report) = self.services.refused(at) {
                self.piece.reach.broken.get_or_insert(report.clone());
                return None;
            }
            return Some(RunServices::default());
        };
        let program = self.program;
        let services = self.services;
        let mut run = RunServices::default();
        // SVC-11 item 4: the options of each `bind`, in the order written.
        let mut given: Vec<Vec<String>> = vec![Vec::new(); plan.graphs.len()];
        if !plan.graphs.is_empty() {
            run.opening
                .push(format!("const {LIBRARY}::Composing services_;"));
        }
        // What was opened for each instance of a channel, by its number.
        // SVC-30: the native adaptors start in the order bound (core's
        // CSVC-18).
        let mut channels = BTreeMap::new();
        // Generic graphs may come after later bindings (SVC-3b). Keep
        // their plan order within each binding and visit each graph once.
        let mut by_binding = vec![Vec::new(); plan.bindings.len()];
        for (graph, composed) in plan.graphs.iter().enumerate() {
            #[cfg(test)]
            tests::BINDING_VISITS.update(|count| count + 1);
            by_binding[composed.binding].push(graph);
        }
        for (binding, graphs) in plan.bindings.iter().zip(by_binding) {
            let mut held = HeldOptions {
                unused: graphs.is_empty(),
                ..HeldOptions::default()
            };
            let written = services.bind(program, self.module, binding)?;
            let locals = program.modules[self.module].bind_bodies[binding.bind].as_ref()?;
            // SVC-20, SVC-44: the bounds of a native adaptor's queues come
            // before its own options, and are the same for each graph.
            let bounds = match binding.native {
                true => self.native_bounds(written, locals, held.constant(), &mut run),
                false => String::new(),
            };
            if held.unused {
                self.bind_options(written, None, locals, &mut held, &mut run)?;
            }
            for graph in graphs {
                let composed = &plan.graphs[graph];
                let bind = composed.applied.as_deref().unwrap_or(written);
                if binding.native {
                    let opened = self.serve_native(
                        plan,
                        graph,
                        (bind, locals),
                        &bounds,
                        &mut held,
                        &mut run,
                    )?;
                    channels.insert(composed.serves.first()?.instance, opened);
                    continue;
                }
                given[graph] =
                    self.bind_options(bind, composed.body, locals, &mut held, &mut run)?;
            }
        }
        // SVC-3b item 5: a generic binding that nothing uses makes no graph,
        // and a run with none has no services to compose.
        if plan.graphs.is_empty() {
            return Some(run);
        }
        // SVC-23, SVC-39: keep the identity of each composed graph when
        // the plan needs to inspect the calls or paths actually chosen.
        let mut groups = vec![Vec::new(); plan.graphs.len()];
        let inspect = inspect(plan);
        // Each instance is opened before any graph that calls one.
        for (graph, composed) in plan.graphs.iter().enumerate() {
            if plan.bindings[composed.binding].native {
                continue;
            }
            for served in &composed.serves {
                let types = services.types(program, served.instance)?;
                let at = plan.bindings[composed.binding].at;
                let written = self.service_types(&types, at)?;
                let mut name = services.name(program, served.instance);
                if served.displaced {
                    // SVC-3b item 6: built with no client. What it assigns
                    // goes nowhere.
                    name.push_str(&format!(" displaced {graph}"));
                }
                let name = names::string(&name);
                let kind = types.kind.as_str();
                groups[graph].push(name.clone());
                let wired = [served.arrives, served.response].contains(&Some(Delivery::Wiring));
                let prefix = if wired { "open_wired" } else { "open" };
                let open = format!("{LIBRARY}::{prefix}_{kind}<{}>", written.opened);
                given[graph].push(name.clone());
                match types.kind {
                    InterfaceKind::Subscribe | InterfaceKind::Request | InterfaceKind::Publish => {
                        let port = names::temporary("clients", self.temporary());
                        // SVC-23, SVC-24, SVC-53: what crosses a feedback.
                        let arrives = served.arrives == Some(Delivery::FedBack);
                        let back = match served.response {
                            None => arrives.to_string(),
                            Some(response) => format!(
                                "{{.request = {arrives}, .response = {}}}",
                                response == Delivery::FedBack
                            ),
                        };
                        run.opening.push(format!(
                            "const auto {port} = {open}({WIRING}, {name}, {back});"
                        ));
                        given[graph].push(port);
                    }
                    InterfaceKind::Channel => {
                        let port = names::temporary("channel", self.temporary());
                        // CSVC-39: with no call, nothing takes what is offered.
                        let serving = plan.serving.get(&served.instance);
                        let called = !served.displaced && serving.is_some_and(|s| s.called);
                        run.opening.push(format!(
                            "[[maybe_unused]] const auto {port} = {open}({WIRING}, {name}, {called});"
                        ));
                        if types.value.is_some() {
                            given[graph].push(format!("{port}.sent"));
                        }
                        if !served.displaced {
                            channels.insert(served.instance, port);
                        }
                    }
                    InterfaceKind::Feed => {
                        run.opening.push(format!("{open}({name});"));
                    }
                }
                run.closing
                    .push(format!("{LIBRARY}::close({WIRING}, {name});"));
            }
        }
        if inspect {
            run.closing.insert(0, format!("{LIBRARY}::check_cycles();"));
        }
        for &graph in &plan.order {
            let composed = &plan.graphs[graph];
            let binding = &plan.bindings[composed.binding];
            if binding.native {
                continue;
            }
            let Some(body) = composed.body else {
                self.unmade_adaptor(composed.applied.as_deref(), binding.at);
                return None;
            };
            let suffix = match body {
                BodyId::Declared(_) => None,
                BodyId::Instance(position) => Some(self.instances.at(position)?.suffix.clone()),
            };
            let suffix = self.call_suffix(body, suffix);
            let (module, declaration) = binding.adaptor;
            self.piece
                .reach
                .uses
                .insert((module, declaration, suffix.clone()));
            let placed = Placed::of(program, module, declaration, suffix.as_deref());
            let mut arguments = vec![WIRING.to_string()];
            arguments.append(&mut given[graph]);
            arguments.extend(self.channel_arguments(plan, (graph, body), &channels)?);
            if self.position.is_some() {
                let bind = services.bind(program, self.module, binding)?;
                arguments.push(self.source_location(bind.call.at));
            }
            if inspect {
                let names = groups[graph].join(", ");
                run.opening
                    .push(format!("{LIBRARY}::begin_adaptor({{{names}}});"));
            }
            run.opening.push(format!(
                "{}({});",
                placed.wiring_qualified(program, module),
                arguments.join(", ")
            ));
            if inspect {
                run.opening
                    .push(format!("{LIBRARY}::end_adaptor({WIRING});"));
            }
        }
        Some(run)
    }

    /// Reports the adaptor instance that the target's limits declined.
    fn unmade_adaptor(&mut self, applied: Option<&Bind>, at: Location) {
        let otherwise = &reasons::ADAPTOR_INSTANCE;
        match applied.map(|bind| &bind.call.kind) {
            Some(ExprKind::Call {
                callee, arguments, ..
            }) => {
                self.missing_instance(at, callee, arguments, otherwise);
            }
            _ => self.refuse(at, otherwise),
        }
    }

    /// Holds each option that `bind` gives the graph of `body`, or leaves
    /// to its default, in the options of `run`: the arguments written, then the
    /// defaults (EXPR-2, EXPR-10). One that `held` has from an earlier graph
    /// of the binding is not evaluated again. Gives the name of each, in the
    /// order of the adaptor's parameters.
    ///
    /// Of a binding that nothing uses it gives none, and leaves out an option
    /// whose type or default names a generic parameter. Such an option has a
    /// value only in an instantiation, and there is none (SVC-11 item 10).
    pub(super) fn bind_options(
        &mut self,
        bind: &Bind,
        body: Option<BodyId>,
        written_in: &Body,
        held: &mut HeldOptions,
        run: &mut RunServices,
    ) -> Option<Vec<String>> {
        let program = self.program;
        let ExprKind::Call {
            callee, arguments, ..
        } = &bind.call.kind
        else {
            return None;
        };
        // The callee of a `bind` that no use applied is not read
        // (`Bind::call`), and its adaptor owns the defaults.
        let unapplied = held.unused.then(|| self.unapplied(bind.adaptor));
        let callee = unapplied.as_ref().unwrap_or(callee);
        let instance = match body {
            Some(BodyId::Instance(position)) => self.instances.at(position),
            _ => None,
        };
        let (module, declaration) = bind.adaptor;
        let signature = match (instance, program.modules[module].details.get(declaration)) {
            (Some(instance), _) => &instance.signature,
            (None, Some(Detail::Callable(signature))) => signature,
            _ => return None,
        };
        // TIME-13, condition 3: a pool given here is the run's, which joins
        // the pools that this opens.
        if !run.pools
            && signature
                .parameters
                .iter()
                .any(|option| pool_option(program, &option.ty))
        {
            run.pools = true;
            let opened = format!("const ::{}::run_pools pools_;", crate::runtime::NAMESPACE);
            run.options.insert(0, (bind.at, opened));
        }
        let native = matches!(
            program.modules[module].declarations[declaration].kind,
            DeclarationKind::NativeAdaptor | DeclarationKind::NativeAdaptorImplementation
        );
        let mut scope = Scope::cold(program, written_in);
        let mut given: Vec<Option<String>> = vec![None; signature.parameters.len()];
        for (_, argument) in runtime_arguments(arguments) {
            let declared = argument.parameter?;
            let index = match instance {
                Some(instance) => instance.parameter(argument)?,
                None => declared,
            };
            let parameter = &signature.parameters[index];
            if held.unused && !known_alone(&parameter.ty) {
                continue;
            }
            let value = Some(&argument.value);
            if let Some(name) = held.find(declared, &parameter.ty, value) {
                given[index] = Some(name);
                continue;
            }
            if !self.check_any_conversion(&parameter.ty, &argument.value) {
                return None;
            }
            let written = self.expression(&mut scope, &argument.value);
            given[index] = Some(self.held_option(
                &mut scope,
                (declared, parameter, native),
                (value, written),
                bind.at,
                held,
                &mut run.options,
            )?);
        }
        for (index, parameter) in signature.parameters.iter().enumerate() {
            if given[index].is_some() {
                continue;
            }
            let declared = instance.map_or(index, |instance| instance.original_parameter(index));
            if held.unused
                && (!known_alone(&parameter.ty)
                    || default_names_generics(program, bind.adaptor, declared))
            {
                continue;
            }
            let default = match left_out(program, callee, declared, parameter)? {
                LeftOut::Default(default) => Some(default),
                LeftOut::Null => None,
            };
            let value = default.as_deref();
            if let Some(name) = held.find(declared, &parameter.ty, value) {
                given[index] = Some(name);
                continue;
            }
            let written = match &default {
                Some(default) => {
                    if !self.check_any_conversion(&parameter.ty, default) {
                        return None;
                    }
                    self.write_default(default)?
                }
                None => "::std::nullopt".to_string(),
            };
            given[index] = Some(self.held_option(
                &mut scope,
                (declared, parameter, native),
                (value, written),
                bind.at,
                held,
                &mut run.options,
            )?);
        }
        if held.unused {
            return Some(Vec::new());
        }
        given.into_iter().collect()
    }

    /// The generic adaptor `adaptor`, called with no generic argument: what
    /// the defaults of an unused binding are read with. In a test they select
    /// among the candidates of the module's tests too (TST-1).
    fn unapplied(&self, (module, declaration): (usize, usize)) -> Callee {
        Callee::Function {
            module,
            declaration,
            generics: Vec::new(),
            type_packs: Vec::new(),
            defaulted: Vec::new(),
            requirements: Vec::new(),
            defer_pack_members: false,
            contextual: Vec::new(),
            test_candidates: self.candidate_scope,
            options: None,
        }
    }

    /// Holds `value`, written as `written`, for the option `parameter` of an
    /// adaptor, `native` or not, in `options`, and records it in `held` under
    /// `declared`, the option's place in the declaration.
    fn held_option(
        &mut self,
        scope: &mut Scope,
        (declared, parameter, native): (usize, &Parameter, bool),
        (value, written): (Option<&Expr>, String),
        at: Location,
        held: &mut HeldOptions,
        options: &mut Vec<(Location, String)>,
    ) -> Option<String> {
        // A native adaptor is given a pool where its option has none, the run's
        // own. One of HGL has the option as it is written, a null too.
        let (ty, written) = match &parameter.ty {
            Type::Nullable(pool) if native && pool_option(self.program, pool) => (
                self.written_type(pool, parameter.at)?,
                format!("::{}::given_pool({written})", crate::runtime::NAMESPACE),
            ),
            ty => (self.written_type(ty, parameter.at)?, written),
        };
        let name = names::temporary("option", self.temporary());
        let mut lines = std::mem::take(&mut scope.before);
        lines.push(format!("{} {ty} {name} = {written};", held.constant()));
        options.push((at, lines.join("\n")));
        held.options.push(HeldOption {
            parameter: declared,
            ty: parameter.ty.clone(),
            value: value.cloned(),
            name: name.clone(),
        });
        Some(name)
    }
}

/// True where an option of the type `ty` has a value to evaluate though
/// nothing uses its binding: the type names no generic parameter, as the
/// analyser asks before it holds the value to that type. A function is part
/// of the instance that is given it (FN-17), and is no value.
fn known_alone(ty: &Type) -> bool {
    let open = ty.any_part(
        &|part| matches!(part, Type::Parameter { .. } | Type::PackMember { .. }),
        &|constant| constant.value.key().is_none(),
    );
    !open && !matches!(ty.omission_removed(), Type::Function(_))
}

/// True where an option of the type `ty` is a buffer pool, `BufferPool` or
/// `BufferPool?` (TIME-13, condition 2).
fn pool_option(program: &Program, ty: &Type) -> bool {
    match ty {
        Type::Nullable(inner) => pool(program, inner),
        ty => pool(program, ty),
    }
}

/// The body of declaration `index` of `module`, or of its `instance`.
pub(super) fn body_id(module: usize, index: usize, instance: Option<&Instance>) -> BodyId {
    match instance {
        Some(instance) => BodyId::Instance(instance.position()),
        None => BodyId::Declared((module, index)),
    }
}

#[cfg(test)]
mod tests {
    use hgl_diagnostics::Diagnostics;

    thread_local! {
        /// Graphs inspected to find the options of each binding.
        pub(super) static BINDING_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    /// SVC-11 items 4 and 10: emit every path, including uncalled ones,
    /// with one visit per graph to select its binding.
    #[test]
    fn binding_selection_visits_each_feed_graph_once() {
        for paths in [100, 200] {
            let binds: String = (0..paths)
                .map(|i| format!("    bind source at \"p{i}\"\n"))
                .collect();
            let program = crate::emit::analysed(&format!(
                "module m\nfeed price() -> i64\nadaptor source serves price {{ price = 1 }}\n\
                 fn one() -> i64 {{ when {{ return 1 }} }}\ntest t {{\n{binds}    assert eval one() == [1]\n}}\n"
            ));
            let mut diagnostics = Diagnostics::new();
            let lowered = hgl_lower::lower(
                &program,
                crate::CALLABLE_LIMITS,
                crate::RETURNING_PASSES,
                &mut diagnostics,
            );
            BINDING_VISITS.set(0);
            let output = crate::transpile_for(&lowered, &|_| true, None, &mut diagnostics);
            assert!(diagnostics.is_empty(), "{diagnostics:?}");
            let opened: usize = output
                .files
                .iter()
                .map(|file| file.text.matches("::hglrt::services::open_feed<").count())
                .sum();
            assert_eq!(opened, paths);
            assert_eq!(BINDING_VISITS.get(), paths);
        }
    }
}
