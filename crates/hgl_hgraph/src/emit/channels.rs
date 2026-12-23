//! Writes the channels a program reaches (SVC-12 to SVC-20, SVC-30): what a
//! run opens for a native adaptor it binds, and the call of a channel in an
//! adaptor's body. Part of the transpiler, the last stage. The connector, its
//! queue and the nodes of a call are the runtime library's
//! (`hglrt/channel_calls.h`), and a provider's header is `provider`'s.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | A run that binds a native adaptor | before it: `::hglrt::channels::Adaptors adaptors_;` |
//! | `bind{max_pending: 5} wire{host: "a"}` (SVC-20) | before the run, its options; in its entry: `const auto channel_00_ = ::hglrt::channels::serve<::hgl_native::...::wire_hgl, R, S>(wiring_, adaptors_, "m::lines", {option_01_}, {.names = ..., .max_pending = option_00_});` |
//! | `lines(x)` in an adaptor's body (SVC-14) | `::hglrt::channels::Call<::hglrt::channels::Form::plain, R, S, true, false>{}(wiring_, x, lines_called, lines_wake)` |
//! | `burst{max_burst: 5}(lines(x))` (SVC-16) | the same with `Form::burst`, and at the start of the body `::hglrt::channels::receives(lines_called, ::hglrt::channels::Form::burst, 5);` |
//! | `if open { lines(x) }` (SVC-40) | `::hglrt::channels::Beside<R, S>{}(wiring_, x, lines_called)` before the `if`, whose child has a call that sends nothing |
//! | `if each { lines(x) } else { conflate(lines(x)) }`, `each` an ordinary value (SVC-13 item 2, CTRL-15) | at the start of the body `const ::hglrt::channels::CallSites sites_00_{{lines_called, ::hglrt::channels::Form::plain}, {lines_called_2, ::hglrt::channels::Form::conflate}};` and `const auto lines_status_3 = sites_00_.member(wiring_, {lines_status, lines_status_2});`, and the second call is `Call<...>{1}` |
//! | `lines.status`, `lines.error` (SVC-17, SVC-33) | connections the adaptor's graph is given, `channel_00_.status` and `channel_00_.error` |
//!
//! R and S are the schemas of the channel's result and parameter, `void`
//! where it has none. A provider's header declares each struct and enum
//! again, so a value of one is made anew at the boundary, field by field and
//! member by member: the two lambdas `serve` ends with.
//!
//! A call does not say what serves its instance: one body may be bound where
//! a native adaptor does and where one of HGL does, whose side is `services`'s.
//! The library's `Call` finds out as the graph is composed.

use std::collections::BTreeMap;

use hgl_analyser::hir::{Bind, Body, ReceivingForm, ServiceMember};
use hgl_analyser::{
    CHANNEL_RESET, Detail, InterfaceKind, NamedKind, Signature, Type, interface_signature,
};
use hgl_diagnostics::Location;
use hgl_lower::services::{
    AdaptorBody, BodyId, ChannelInput, Received, ServiceInstance, ServicePlan, Sites,
};
use hgl_lower::wire::Call;

use super::Emitter;
use super::graphs::WIRING;
use super::names;
use super::provider::declared_type;
use super::reasons;
use super::services::RunServices;
use super::statements::Scope;
use super::types::{enum_member, enum_name};

/// The library's namespace for channels.
const LIBRARY: &str = "::hglrt::channels";

/// Which way a value crosses between a provider and the program.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    /// What arrives.
    In,
    /// What a call sends.
    Out,
}

/// The two types of a channel: what a call of it gives, and what it sends.
struct Ends {
    result: Option<Type>,
    sent: Option<Type>,
}

impl Ends {
    /// Those of a channel whose signature is `signature`.
    fn of(signature: &Signature) -> Self {
        Ends {
            result: signature.result.clone(),
            sent: signature
                .parameters
                .iter()
                .find(|parameter| !parameter.configuration)
                .map(|parameter| parameter.ty.clone()),
        }
    }
}

impl Emitter<'_> {
    /// The template arguments `R, S` of a channel.
    fn channel_types(&mut self, ends: &Ends, at: Location) -> Option<String> {
        self.piece.channels = true;
        let mut schema = |ty: &Option<Type>| match ty {
            Some(ty) => self.temporal_schema(ty, at),
            None => Some("void".to_string()),
        };
        Some(format!(
            "{}, {}",
            schema(&ends.result)?,
            schema(&ends.sent)?
        ))
    }

    /// What `call`, of a channel, is called as (SVC-13), as
    /// [`Emitter::service_call`] gives it for a service.
    pub(super) fn channel_call(&mut self, at: Location, call: &Call) -> Option<String> {
        let callee = &call.callee;
        let signature = interface_signature(
            self.program,
            callee.declaration()?,
            callee.generics(),
            callee.type_packs(),
        )?;
        let types = self.channel_types(&Ends::of(&signature), at)?;
        let given = |wanted: usize| call.inputs.iter().any(|input| input.parameter == wanted);
        let mut declared = signature.parameters.iter();
        let reset = declared.position(|it| it.configuration && it.name == CHANNEL_RESET);
        let wake = signature.parameters.len() + ChannelInput::ALL.len() - 1;
        let written = self.sites.and_then(|sites| {
            let mut calls = sites.channels.iter();
            Some((sites, calls.position(|call| call.at == at)?))
        });
        let Some((sites, place)) = written else {
            self.refuse(at, &reasons::UNWIRED_CALL);
            return None;
        };
        let site = site(sites, place);
        let site = site.map(|site| site.to_string()).unwrap_or_default();
        if !given(wake) {
            // SVC-25: it sends beside the child that the call stands in.
            return Some(format!("{LIBRARY}::Beside<{types}>{{{site}}}"));
        }
        let mut declared = signature.parameters.iter();
        let sent = declared.position(|it| !it.configuration);
        let form = form(call.received);
        Some(format!(
            "{LIBRARY}::Call<{form}, {types}, {}, {}>{{{site}}}",
            sent.is_some_and(given),
            reset.is_some_and(given)
        ))
    }

    /// The statements at the start of an adaptor's body that say how each of
    /// its channel calls receives (SVC-16): the call may stand in a child
    /// composed later, or never. Those of one channel are said together,
    /// as at most one of them is composed (SVC-13 item 2), and the members
    /// the body reads are that one's.
    pub(super) fn received(
        &mut self,
        adaptor: &AdaptorBody,
        names: &names::LocalNames,
    ) -> Vec<String> {
        let mut lines = Vec::new();
        let mut scope = Scope::with_names(self.program, &adaptor.body, names.clone());
        // What is said of the calls of one channel, by the first of them.
        let mut groups: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        for called in &adaptor.calls {
            self.piece.channels = true;
            let name = names.local(&adaptor.body.locals, called.name);
            let (form, most) = match &called.received {
                Received::Each => (form(None), None),
                Received::Conflate => (form(Some(ReceivingForm::Conflate)), None),
                Received::Burst(most) => (form(Some(ReceivingForm::Burst)), most.as_deref()),
            };
            let most = most.map(|most| self.expression(&mut scope, most));
            lines.append(&mut scope.before);
            let most = most.map(|most| format!(", {most}")).unwrap_or_default();
            let alternatives = self.sites.map(|sites| sites.alternatives(called.call));
            match alternatives.unwrap_or_default().first() {
                Some(&first) => {
                    let said = format!("{{{name}, {form}{most}}}");
                    groups.entry(first).or_default().push(said);
                }
                None => lines.push(format!("{LIBRARY}::receives({name}, {form}{most});")),
            }
        }
        for (first, said) in groups {
            let sites = names::temporary("sites", self.temporary());
            lines.push(format!(
                "[[maybe_unused]] const {LIBRARY}::CallSites {sites}{{{}}};",
                said.join(", ")
            ));
            for member in &adaptor.chosen {
                if member.of.first().map(|(call, _)| *call) != Some(first) {
                    continue;
                }
                let local = |local: usize| names.local(&adaptor.body.locals, local);
                let of: Vec<String> = member.of.iter().map(|(_, one)| local(*one)).collect();
                lines.push(format!(
                    "[[maybe_unused]] const auto {} = {sites}.member({WIRING}, {{{}}});",
                    local(member.local),
                    of.join(", ")
                ));
            }
        }
        lines
    }

    /// Has `run` open the instance of the channel that `bind`, of a native
    /// adaptor, serves in the graph `graph` of `plan` (SVC-30), and gives
    /// the name of what the graph that calls it is given.
    pub(super) fn serve_native(
        &mut self,
        plan: &ServicePlan,
        graph: usize,
        (bind, written_in): (&Bind, &Body),
        run: &mut RunServices,
    ) -> Option<String> {
        let program = self.program;
        let services = self.services;
        let composed = &plan.graphs[graph];
        let (module, declaration) = bind.adaptor;
        let adaptor = &program.modules[module].declarations[declaration].name;
        let provider = match self.natives.function(program, module, declaration) {
            Ok(provider) => provider,
            Err(why) => {
                self.refuse(
                    bind.at,
                    reasons::with(&reasons::NATIVE_PROVIDER, &[&"adaptor", adaptor, &why]),
                );
                return None;
            }
        };
        self.piece.natives.insert(module);
        if !std::mem::replace(&mut run.adaptors, true) {
            let declared = format!("{LIBRARY}::Adaptors adaptors_;");
            run.options.insert(0, (bind.at, declared));
        }
        // SVC-20, SVC-44: the bounds, and then the adaptor's own options.
        let mut bounds = vec![
            ("max_pending", &bind.max_pending),
            ("max_status_pending", &bind.max_status_pending),
        ];
        bounds.sort_by_key(|(_, value)| value.as_ref().map(|value| value.at.span.start));
        let mut settings = BTreeMap::new();
        let mut scope = Scope::cold(program, written_in);
        for (name, value) in bounds {
            let Some(value) = value else { continue };
            let written = self.expression(&mut scope, value);
            let held = names::temporary("option", self.temporary());
            let mut lines = std::mem::take(&mut scope.before);
            lines.push(format!("const ::hgraph::Int {held} = {written};"));
            run.options.push((bind.at, lines.join("\n")));
            settings.insert(name, format!(", .{name} = {held}"));
        }
        let options = self.bind_options(bind, None, written_in, &mut run.options)?;

        let served = composed.serves.first()?;
        let instance = &services.instances()[served.instance];
        let ends = Ends::of(&signature_of(program, instance)?);
        let types = self.channel_types(&ends, bind.at)?;
        let mut crossings = Vec::new();
        for (ty, way) in [(&ends.result, Way::In), (&ends.sent, Way::Out)] {
            let crossed = match ty {
                Some(ty) => self.crossed((module, bind.at), ty, 0, way)?,
                None => None,
            };
            crossings.push(crossed.map(|made| convert(0, &made)));
        }
        while crossings.last().is_some_and(Option::is_none) {
            crossings.pop();
        }
        let crossings: String = crossings
            .into_iter()
            .map(|made| format!(", {}", made.unwrap_or_else(|| "::std::identity{}".into())))
            .collect();
        let name = services.name(program, served.instance);
        let path = composed.path.as_deref().unwrap_or_default();
        // A failure names the channel as HGL writes it, its path beside it.
        let channel =
            program.instance_text(instance.interface, &instance.generics, &instance.type_packs);
        let opened = names::temporary("channel", self.temporary());
        run.opening.push(format!(
            "[[maybe_unused]] const auto {opened} = {LIBRARY}::serve<{provider}, {types}>({WIRING}, adaptors_, {}, \
             {provider}::options{{{}}}, {{.names = {{{}, {}, {}}}{}}}{crossings});",
            names::string(&name),
            options.join(", "),
            names::string(adaptor),
            names::string(&channel),
            names::string(path),
            settings.into_values().collect::<String>(),
        ));
        Some(opened)
    }

    /// What the graph `graph` of `plan` is given of each channel that its
    /// body `body` calls, in the order of [`AdaptorBody::calls`]. `opened`
    /// has the name of each instance opened.
    pub(super) fn channel_arguments(
        &self,
        plan: &ServicePlan,
        (graph, body): (usize, BodyId),
        opened: &BTreeMap<usize, String>,
    ) -> Option<Vec<String>> {
        let services = self.services;
        let mut given = Vec::new();
        let Some(sites) = services.sites(body) else {
            return Some(given);
        };
        for (place, call) in sites.channels.iter().enumerate() {
            let mut sends = plan.sends.iter();
            let send = sends.find(|send| send.graph == graph && send.call == place)?;
            let channel = opened.get(&send.instance)?;
            given.push(names::string(&services.name(self.program, send.instance)));
            given.push(format!("{channel}.wake"));
            for member in [ServiceMember::Status, ServiceMember::Error] {
                if sites.reads(call.channel, member) {
                    given.push(format!("{channel}.{}", member.as_str()));
                }
            }
        }
        Some(given)
    }

    /// The value the other side has for `value_NN_`, NN being `depth`, of
    /// type `ty`: the provider is that of `module`, whose `bind` is at `at`.
    /// `Some(None)` where both sides have one C++ type for it.
    fn crossed(
        &mut self,
        (module, at): (usize, Location),
        ty: &Type,
        depth: usize,
        way: Way,
    ) -> Option<Option<String>> {
        let program = self.program;
        let value = names::temporary("value", depth);
        match ty {
            Type::Atomic(inner) => self.crossed((module, at), inner, depth, way),
            Type::Nullable(inner)
            | Type::List { element: inner, .. }
            | Type::Result { value: inner, .. } => {
                let made = self.crossed((module, at), inner, depth + 1, way)?;
                Some(made.map(|made| {
                    format!("{LIBRARY}::within({value}, {})", convert(depth + 1, &made))
                }))
            }
            Type::Named {
                module: owner,
                declaration,
                kind: NamedKind::Enum,
                ..
            } => {
                let of = (*owner, *declaration);
                let Detail::Enum(read) = &program.modules[of.0].details[of.1] else {
                    return None;
                };
                self.note_types(ty);
                let theirs = declared_type(program, module, of);
                let mut sides = [theirs.clone(), enum_name(program, of.0, of.1)];
                let members: Vec<String> = read
                    .members
                    .iter()
                    .map(|member| {
                        let mut pair = [
                            format!("{theirs}::{}", names::identifier(&member.name)),
                            enum_member(program, of.0, of.1, &member.name),
                        ];
                        if way == Way::Out {
                            pair.reverse();
                        }
                        format!("{{{}}}", pair.join(", "))
                    })
                    .collect();
                if way == Way::Out {
                    sides.reverse();
                }
                Some(Some(format!(
                    "{LIBRARY}::member<{}>({value}, {{{}}})",
                    sides.join(", "),
                    members.join(", ")
                )))
            }
            Type::Named {
                module: owner,
                declaration,
                kind: NamedKind::Struct,
                ..
            } => {
                let of = (*owner, *declaration);
                let Detail::Struct(read) = &program.modules[of.0].details[of.1] else {
                    return None;
                };
                let made = match way {
                    Way::In => self.written_type(ty, at)?,
                    Way::Out => declared_type(program, module, of),
                };
                let mut fields = Vec::new();
                for member in &read.members {
                    let field = format!("{value}.{}", names::identifier(&member.name));
                    fields.push(
                        match self.crossed((module, at), &member.ty, depth + 1, way)? {
                            Some(made) => format!("{}({field})", convert(depth + 1, &made)),
                            None => field,
                        },
                    );
                }
                Some(Some(format!("{made}{{{}}}", fields.join(", "))))
            }
            _ => Some(None),
        }
    }
}

/// The function that gives `made` of `value_NN_`, NN being `depth`.
fn convert(depth: usize, made: &str) -> String {
    let value = names::temporary("value", depth);
    format!("[]([[maybe_unused]] const auto& {value}) {{ return {made}; }}")
}

/// The place of the channel call `call` of `sites` among the calls of its
/// channel, where the graph has several (SVC-13 item 2).
pub(super) fn site(sites: &Sites, call: usize) -> Option<usize> {
    let alternatives = sites.alternatives(call);
    alternatives.iter().position(|&other| other == call)
}

/// The library's name of the form a call receives in (SVC-16).
fn form(received: Option<ReceivingForm>) -> String {
    let word = match received {
        None => "plain",
        Some(ReceivingForm::Burst) => "burst",
        Some(ReceivingForm::Conflate) => "conflate",
    };
    format!("{LIBRARY}::Form::{word}")
}

/// The signature of the interface that `instance` is of.
fn signature_of(program: &hgl_analyser::Program, instance: &ServiceInstance) -> Option<Signature> {
    debug_assert_eq!(instance.kind, InterfaceKind::Channel);
    interface_signature(
        program,
        instance.interface,
        &instance.generics,
        &instance.type_packs,
    )
}
