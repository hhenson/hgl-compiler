//! Writes the services a program reaches (SVC-4 to SVC-11): an adaptor,
//! a call of a service, the temporal children that hold one, and the
//! instances of a run. Part of the transpiler, the last stage. What serves
//! each instance is lowering's (`hgl_lower::services`), and the objects and
//! nodes of an instance are the runtime library's (`hglrt/services.h`).
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `adaptor desk serves scaled { scaled = f(scaled.keys) }` | a graph, `w_::desk`, given its options, the name of each instance it serves, and `keys` or `requests` as a port; `const ::hgraph::Port<S> scaled = ...;` and, at the end of its body, `::hglrt::services::serve_subscribe<K, S>(wiring_, scaled_instance, scaled)` |
//! | `limit()` (SVC-4) | `::hglrt::services::Feed<S>{"m::limit"}(wiring_)` |
//! | `scaled(key)` (SVC-5, SVC-37) | `::hglrt::services::Subscribe<K, S, selected_00_>{"m::scaled"}(wiring_, key)`, where the node `selected_00_` is that of `dictionary[key]` (`references`) |
//! | `doubled{timeout: 2s}(value)` (SVC-6, SVC-7) | `::hglrt::services::Request<R, Req, Resp>{"m::doubled"}(wiring_, timeout, value)` |
//! | An `if`, a `switch`, a `for`, a `map`, a `capture` or a `reduce` that holds a client at any depth | its node named by `::hglrt::services::holding(wiring_, port, {"m::doubled"})`; one with no result is given one that never ticks (`::hglrt::services::Sink`) and `holding_sink` reads it; one composed while the run is under way is composed by `::hglrt::services::deferred_composer` |
//! | `bind desk{level: 1}` (SVC-11) | in each run of the test or the application, before its bounds: `const T option_00_ = 1;` |
//! | A run whose plan has services | in its entry: `const ::hglrt::services::Composing services_;`, each instance opened, each adaptor's graph composed, the entry's call, and each instance closed |
//!
//! The code is the same in simulation and in real time (SVC-27, CSVC-8), and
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
//! | An adaptor that calls `wire` | a graph given the status and the error of the instance, as ports. Which instance that is, the run says as it composes the graph (SVC-12): `const ::hglrt::services::Calling calls_{{{"m::wire", "m::wire"}}};` |
//! | `wire(x)`, `burst{max_burst: 2}(wire(x))` (SVC-16) | `::hglrt::services::Channel<::hglrt::services::Form::plain, S, R>{::hglrt::services::called("m::wire")}(wiring_, x)`, and `Form::burst` with `{..., 2}` |
//! | `if open { wire(x) }` with `x` made outside the branch (SVC-25) | `::hglrt::services::send_beside<S, R>(wiring_, ::hglrt::services::called("m::wire"), x);` before the `if`, and in the branch `Channel<..., false>`, which sends nothing |
//!
//! A native adaptor is not written yet (#2001), and is reported once for a
//! program. So is a `publish` (#2010), which analysis rejects before it
//! gets here.

use std::collections::BTreeMap;

use hgl_analyser::hir::{Bind, Body, Callee, ExprKind, ReceivingForm};
use hgl_analyser::{InterfaceKind, Program, Signature};
use hgl_diagnostics::Location;
use hgl_lower::calls::{LeftOut, left_out, runtime_arguments};
use hgl_lower::instances::Instance;
use hgl_lower::reasons::{PUBLISHES, Reason};
use hgl_lower::services::{
    AdaptorBody, BodyId, ChildKind, Delivery, ServedBody, ServicePlan, ServiceTypes, Services,
    Sites, called_channels,
};
use hgl_lower::wire::Call;
use hgl_lower::wire::unwritten_interface;

use super::Emitter;
use super::graphs::WIRING;
use super::names;
use super::nodes::Placed;
use super::reasons::{self, Refusal};
use super::statements::Scope;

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
}

/// The names of the instances whose clients stand in one temporal child
/// (SVC-13), each as a C++ string. Empty for a child with none.
#[derive(Default)]
pub(super) struct Holds(Vec<String>);

impl Holds {
    /// True where the child holds a client.
    pub(super) fn any(&self) -> bool {
        !self.0.is_empty()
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

    /// The graph `graph` of a child with no result, as one with a result.
    pub(super) fn sink_graph(&self, graph: &str) -> String {
        match self.any() {
            true => format!("{LIBRARY}::Sink<{graph}>"),
            false => graph.to_string(),
        }
    }

    fn list(&self) -> String {
        self.0.join(", ")
    }
}

impl<'a> Emitter<'a> {
    /// Writes adaptor `index` of the module, or a piece for each of its
    /// instances (SVC-3b item 5).
    pub(super) fn adaptor(&mut self, index: usize) {
        let program = self.program;
        let declared = &program.modules[self.module];
        let at = declared.declarations[index].at;
        let instances = self.instances;
        for instance in instances.declared(self.module, index) {
            if let Some(at) = instance.pack_use {
                self.unsupported(at, "a read of a pack as a whole");
            } else {
                self.adaptor_graph(index, Some(instance), &instance.signature, &instance.body);
            }
            let piece = self.close();
            self.instanced.push((index, instance.suffix.clone(), piece));
        }
        if instances.instanced(program, self.module, index) {
            return;
        }
        let (Some(hgl_analyser::Detail::Callable(signature)), Some(Some(body))) =
            (declared.details.get(index), declared.bodies.get(index))
        else {
            self.unsupported(at, "an adaptor with no body");
            return;
        };
        self.adaptor_graph(index, None, signature, body);
    }

    /// Writes adaptor `index`, or its instance `instance`, as a graph.
    fn adaptor_graph(
        &mut self,
        index: usize,
        instance: Option<&Instance>,
        signature: &Signature,
        body: &Body,
    ) {
        let program = self.program;
        let services = self.services;
        let at = program.modules[self.module].declarations[index].at;
        let id = body_id(self.module, index, instance);
        let adaptor = AdaptorBody::of(
            program,
            ((self.module, index), services.adaptor_generics(id)),
            (signature, body),
            services.sites(id).map_or(&[], |sites| &sites.channels),
            services.beside(),
        );
        let Some(adaptor) = adaptor else {
            // A program that binds it is told so where it does.
            self.piece
                .reach
                .broken
                .get_or_insert_with(|| interface_unwritten(at, &PUBLISHES));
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
            &adaptor.serves,
        );
    }

    /// The statements that give what an adaptor's body assigned to the
    /// instances it serves, in the scope `names` of its locals.
    pub(super) fn serve_outputs(
        &mut self,
        serves: &[ServedBody],
        body: &Body,
        names: &names::LocalNames,
        at: Location,
    ) -> Option<Vec<String>> {
        let mut lines = Vec::new();
        for served in serves {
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

    /// The C++ of `types`, the types of an instance.
    fn service_types(&mut self, types: &ServiceTypes, at: Location) -> Option<Written> {
        self.piece.services = true;
        let result = match &types.result {
            Some(result) => self.temporal_schema(result, at)?,
            None => "void".to_string(),
        };
        if types.kind == InterfaceKind::Channel {
            self.piece.channels = true;
            let sent = match &types.value {
                Some(sent) => self.temporal_schema(sent, at)?,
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

    /// What `call`, of a `feed`, a `subscribe` or a `request` (SVC-2), is
    /// called as: given the wiring and the
    /// call's inputs, it makes the client and gives what it is given.
    pub(super) fn service_call(&mut self, at: Location, call: &Call) -> Option<String> {
        let program = self.program;
        let services = self.services;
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
            InterfaceKind::Subscribe | InterfaceKind::Channel | InterfaceKind::Publish => {
                // SVC-37: what the call gives is what `dictionary[key]`
                // over the adaptor's output gives.
                let instance = &services.instances()[number];
                let output = program.interface_output(
                    instance.interface,
                    (&instance.generics, &instance.type_packs),
                )?;
                let (entry, _) = self.selected_entry(at, &output, at)?;
                ("Subscribe", format!("{}, {entry}", written.called))
            }
        };
        Some(format!("{LIBRARY}::{client}<{arguments}>{{{name}}}"))
    }

    /// True where `callee` is a channel.
    pub(super) fn is_channel(&self, callee: &Callee) -> bool {
        callee.declaration().is_some_and(|(module, declaration)| {
            let kind = &self.program.modules[module].declarations[declaration].kind;
            kind.interface() == Some(InterfaceKind::Channel)
        })
    }

    /// What `call`, of a channel, is called as, given the wiring and the
    /// call's inputs: in the form it is written in (SVC-16).
    pub(super) fn channel_call(
        &mut self,
        scope: &mut Scope,
        at: Location,
        call: &Call,
    ) -> Option<String> {
        let types = self.services.types_of(self.program, &call.callee)?;
        let written = self.service_types(&types, at)?;
        let form = match call.received.as_ref().map(|received| received.form) {
            None => "plain",
            Some(ReceivingForm::Burst) => "burst",
            Some(ReceivingForm::Conflate) => "conflate",
        };
        // Its parameter is the first, before its options (SVC-14).
        let sends = types.value.is_some();
        let beside = sends && !call.inputs.iter().any(|input| input.parameter == 0);
        let beside = if beside { ", false" } else { "" };
        let most = call.received.as_ref();
        let most = match most.and_then(|received| received.max_burst.as_ref()) {
            Some(most) => format!(", {}", self.expression(scope, most)),
            None => String::new(),
        };
        let name = called(self.program, call.callee.declaration()?);
        Some(format!(
            "{LIBRARY}::Channel<{LIBRARY}::Form::{form}, {}{beside}>{{{name}{most}}}",
            written.called
        ))
    }

    /// What sends `sent`, a port, for the call of `channel` in the adaptor
    /// being written, from outside the child it stands in (SVC-25).
    pub(super) fn send_beside(
        &mut self,
        at: Location,
        channel: (usize, usize),
        sent: &str,
    ) -> Option<String> {
        let mut calls = self.sites?.channels.iter();
        let call = calls.find(|call| call.channel == channel)?;
        let types = ServiceTypes::of(self.program, channel, &call.generics, &call.type_packs)?;
        let written = self.service_types(&types, at)?;
        let name = called(self.program, channel);
        Some(format!(
            "{LIBRARY}::send_beside<{}>({WIRING}, {name}, {sent})",
            written.called
        ))
    }

    /// The instances whose clients stand in the child that the construct
    /// at `at` makes in the body being written, and the channels called in
    /// it.
    pub(super) fn holds(&mut self, at: Location, kinds: &[ChildKind]) -> Holds {
        let Some(sites) = self.sites else {
            return Holds::default();
        };
        let made = |child: usize| {
            let child = &sites.children[child];
            child.at == at && kinds.contains(&child.kind)
        };
        let reached: std::collections::BTreeSet<usize> = (0..sites.children.len())
            .filter(|&child| made(child))
            .flat_map(|child| &sites.children[child].reaches)
            .copied()
            .collect();
        // SVC-40: a channel is called in the child of an adaptor's body
        // itself, or in one inside that.
        let within = |mut child: usize| loop {
            if made(child) {
                return true;
            }
            match sites.children[child].parent {
                Some(parent) => child = parent,
                None => return false,
            }
        };
        let held = called_channels(&sites.channels)
            .filter(|call| call.child.is_some_and(within))
            .map(|call| called(self.program, call.channel));
        let names = reached.into_iter().map(|number| self.service_name(number));
        let names: Vec<String> = names.chain(held).collect();
        self.piece.services |= !names.is_empty();
        Holds(names)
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
            // One that lowering does not time yet is reported there (#2592, #2601).
            if let Some(report) = self.services.unwritten(at) {
                self.piece.reach.broken.get_or_insert(report.clone());
                return None;
            }
            return Some(RunServices::default());
        };
        let program = self.program;
        let services = self.services;
        // #2001: a native adaptor. #2010: a `publish` served.
        for (number, binding) in plan.bindings.iter().enumerate() {
            let graphs = plan.graphs.iter().enumerate();
            let mut own = graphs.filter(|(_, graph)| graph.binding == number);
            let native = binding.native.then_some(&reasons::NATIVE_ADAPTORS);
            let publish = || {
                own.find_map(|(_, graph)| {
                    let mut serves = graph.serves.iter();
                    serves.find_map(|served| {
                        unwritten_interface(services.instances()[served.instance].kind)
                    })
                })
            };
            if let Some(reason) = native.or_else(publish) {
                self.refuse_interface(binding.at, reason);
                return None;
            }
        }
        let mut run = RunServices::default();
        // SVC-11 item 4: the options of each `bind`, in the order written.
        let mut given: Vec<Vec<String>> = vec![Vec::new(); plan.graphs.len()];
        for (number, binding) in plan.bindings.iter().enumerate() {
            for (graph, composed) in plan.graphs.iter().enumerate() {
                if composed.binding != number {
                    continue;
                }
                let bind = match &composed.applied {
                    Some(applied) => applied,
                    None => services.bind(program, self.module, binding)?,
                };
                let locals = &program.modules[self.module].bind_bodies[binding.bind];
                given[graph] =
                    self.bind_options(bind, composed.body, locals.as_ref()?, &mut run.options)?;
            }
        }
        run.opening
            .push(format!("const {LIBRARY}::Composing services_;"));
        // Each instance is opened before any graph that calls one.
        let mut channels: BTreeMap<usize, String> = BTreeMap::new();
        for (graph, composed) in plan.graphs.iter().enumerate() {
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
                let open = format!("{LIBRARY}::open_{kind}<{}>", written.opened);
                given[graph].push(name.clone());
                match types.kind {
                    InterfaceKind::Subscribe | InterfaceKind::Request => {
                        let port = names::temporary("clients", self.temporary());
                        // SVC-23, SVC-24: what crosses a feedback.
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
                            "const auto {port} = {open}({WIRING}, {name}, {called});"
                        ));
                        if types.value.is_some() {
                            given[graph].push(format!("{port}.sent"));
                        }
                        if !served.displaced {
                            channels.insert(served.instance, port);
                        }
                    }
                    InterfaceKind::Feed | InterfaceKind::Publish => {
                        run.opening.push(format!("{open}({name});"));
                    }
                }
                run.closing
                    .push(format!("{LIBRARY}::close({WIRING}, {name});"));
            }
        }
        for &graph in &plan.order {
            let composed = &plan.graphs[graph];
            let binding = &plan.bindings[composed.binding];
            let Some(body) = composed.body else {
                self.unmade_adaptor(composed.applied.as_deref(), binding.at);
                return None;
            };
            let suffix = match body {
                BodyId::Declared(_) => None,
                BodyId::Instance(position) => Some(self.instances.at(position)?.suffix.clone()),
            };
            let (module, declaration) = binding.adaptor;
            self.piece
                .reach
                .uses
                .insert((module, declaration, suffix.clone()));
            let placed = Placed::of(program, module, declaration, suffix.as_deref());
            let mut arguments = vec![WIRING.to_string()];
            arguments.append(&mut given[graph]);
            let mut calls = Vec::new();
            for (channel, instance) in self.graph_calls(plan, graph, body)? {
                // SVC-17, SVC-33: what the graph reads of the instance.
                let port = channels.get(&instance)?;
                arguments.push(format!("{port}.status"));
                arguments.push(format!("{port}.failure"));
                calls.push(format!(
                    "{{{}, {}}}",
                    names::string(&Services::interface_name(program, channel)),
                    self.service_name(instance)
                ));
            }
            let mut composes = format!(
                "{}({});",
                placed.wiring_qualified(program, module),
                arguments.join(", ")
            );
            if !calls.is_empty() {
                let named = names::temporary("calls", self.temporary());
                composes = format!(
                    "{{\n    const {LIBRARY}::Calling {named}{{{{{}}}}};\n    {composes}\n}}",
                    calls.join(", ")
                );
            }
            run.opening.push(composes);
        }
        Some(run)
    }

    /// Each channel that the graph `graph` of `plan`, of `body`, calls, and
    /// the instance it calls, in the order its graph is given their status
    /// (SVC-12, SVC-17). `None`, reported, where one graph's calls of a
    /// channel name two instances: its body is given the status of one.
    fn graph_calls(
        &mut self,
        plan: &ServicePlan,
        graph: usize,
        body: BodyId,
    ) -> Option<Vec<((usize, usize), usize)>> {
        let services = self.services;
        let Some(sites) = services.sites(body) else {
            return Some(Vec::new());
        };
        let mut calls = Vec::new();
        for call in called_channels(&sites.channels) {
            let mut sends = plan.sends.iter().filter(|send| {
                send.graph == graph && sites.channels[send.call].channel == call.channel
            });
            let instance = sends.next()?.instance;
            if let Some(other) = sends.find(|send| send.instance != instance) {
                self.unsupported(
                    sites.channels[other.call].at,
                    "an adaptor whose calls of one channel name two instances",
                );
                return None;
            }
            calls.push((call.channel, instance));
        }
        Some(calls)
    }

    /// Reports the adaptor instance that the target's limits declined.
    fn unmade_adaptor(&mut self, applied: Option<&Bind>, at: Location) {
        let otherwise = "an adaptor with these generic arguments";
        match applied.map(|bind| &bind.call.kind) {
            Some(ExprKind::Call {
                callee, arguments, ..
            }) => {
                self.missing_instance(at, callee, arguments, otherwise);
            }
            _ => self.unsupported(at, otherwise),
        }
    }

    /// Holds each option that `bind` gives the graph of `body`, or leaves
    /// to its default, in `options`: the arguments written, then the
    /// defaults (EXPR-2, EXPR-10). Gives the name of each, in the order of
    /// the adaptor's parameters.
    fn bind_options(
        &mut self,
        bind: &Bind,
        body: Option<BodyId>,
        written_in: &Body,
        options: &mut Vec<(Location, String)>,
    ) -> Option<Vec<String>> {
        let program = self.program;
        let ExprKind::Call {
            callee, arguments, ..
        } = &bind.call.kind
        else {
            return None;
        };
        let instance = match body {
            Some(BodyId::Instance(position)) => self.instances.at(position),
            _ => None,
        };
        let (module, declaration) = bind.adaptor;
        let signature = match (instance, program.modules[module].details.get(declaration)) {
            (Some(instance), _) => &instance.signature,
            (None, Some(hgl_analyser::Detail::Callable(signature))) => signature,
            _ => return None,
        };
        let mut scope = Scope::cold(program, written_in);
        let mut held: Vec<Option<String>> = vec![None; signature.parameters.len()];
        for (_, argument) in runtime_arguments(arguments) {
            let index = match instance {
                Some(instance) => instance.parameter(argument),
                None => argument.parameter,
            }?;
            let written = self.expression(&mut scope, &argument.value);
            held[index] = Some(self.held_option(
                &mut scope,
                &signature.parameters[index],
                written,
                bind.at,
                options,
            )?);
        }
        for (index, parameter) in signature.parameters.iter().enumerate() {
            if held[index].is_some() {
                continue;
            }
            let declared = instance.map_or(index, |instance| instance.original_parameter(index));
            let written = match left_out(program, callee, declared, parameter)? {
                LeftOut::Default(default) => self.write_default(&default)?,
                LeftOut::Null => "::std::nullopt".to_string(),
            };
            held[index] = Some(self.held_option(&mut scope, parameter, written, bind.at, options)?);
        }
        held.into_iter().collect()
    }

    /// Holds the option `parameter`, written as `written`, in `options`.
    fn held_option(
        &mut self,
        scope: &mut Scope,
        parameter: &hgl_analyser::Parameter,
        written: String,
        at: Location,
        options: &mut Vec<(Location, String)>,
    ) -> Option<String> {
        let ty = self.written_type(&parameter.ty, parameter.at)?;
        let name = names::temporary("option", self.temporary());
        let mut lines = std::mem::take(&mut scope.before);
        lines.push(format!("const {ty} {name} = {written};"));
        options.push((at, lines.join("\n")));
        Some(name)
    }

    /// Refuses the piece being written, which at `at` reaches an interface
    /// that `reason` says is not written: a channel (SVC-12) or a `publish`
    /// (SVC-50). The program is told so once for each, at the first place
    /// found: every other piece that reaches one is left out with that
    /// report.
    pub(super) fn refuse_interface(&mut self, at: Location, reason: &'static Reason) {
        let report = interface_unwritten(at, reason);
        let first = self
            .diagnostics
            .as_slice()
            .iter()
            .find(|told| told.message == report.message)
            .cloned();
        if first.is_none() {
            self.diagnostics.emit(report.clone());
        }
        self.piece
            .reach
            .broken
            .get_or_insert(first.unwrap_or(report));
    }
}

/// The body of declaration `index` of `module`, or of its `instance`.
pub(super) fn body_id(module: usize, index: usize, instance: Option<&Instance>) -> BodyId {
    match instance {
        Some(instance) => BodyId::Instance(instance.position()),
        None => BodyId::Declared((module, index)),
    }
}

/// The report that a program reaches, at `at`, an interface that is not
/// written, for `reason`.
fn interface_unwritten(at: Location, reason: &'static Reason) -> hgl_diagnostics::Diagnostic {
    super::unsupported(at, Refusal::from(reason))
}

/// The C++ of the name of the instance of `channel` that the adaptor's graph
/// being composed calls (SVC-12).
fn called(program: &Program, channel: (usize, usize)) -> String {
    let name = names::string(&Services::interface_name(program, channel));
    format!("{LIBRARY}::called({name})")
}
