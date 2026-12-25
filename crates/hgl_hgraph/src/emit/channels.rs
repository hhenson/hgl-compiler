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
//! member by member, by the two functions `serve` ends with. The first makes the
//! program's `delta<R>` of what the provider offers, as it offers it, and the
//! second the provider's S of a value sent. Each struct and enum has a function
//! of its own, declared before `serve`:
//! `static constexpr auto crossing_02_ = [](const auto& value_00_) { ... };`.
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

/// What crosses a part that both sides have one C++ type for.
const AS_IT_IS: &str = "::std::identity{}";

/// Which way a value crosses between a provider and the program.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Way {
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
            // The run's pools outlive what holds one.
            run.options
                .insert(usize::from(run.pools), (bind.at, declared));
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
        let options = self.bind_options(bind, None, written_in, run)?;

        let served = composed.serves.first()?;
        let instance = &services.instances()[served.instance];
        let ends = Ends::of(&signature_of(program, instance)?);
        // No call takes a delta of its own type yet (SVC-16, #2483). An
        // instance that nothing calls drops its offers.
        if let Some(ty) = ends.result.as_ref().filter(|ty| own_delta(ty))
            && plan
                .sends
                .iter()
                .any(|send| send.instance == served.instance)
        {
            let channel = &program.modules[instance.interface.0].declarations[instance.interface.1];
            self.refuse(
                bind.at,
                reasons::with(&reasons::NATIVE_ARRIVAL, &[&channel.name, adaptor, &ty]),
            );
            return None;
        }
        let types = self.channel_types(&ends, bind.at)?;
        let mut made = Converters::new(module, bind.at);
        let received = match &ends.result {
            Some(ty) => self.changed(&mut made, ty, 0)?,
            None => None,
        };
        let sent = match &ends.sent {
            Some(ty) => self.crossed(&mut made, ty, 0, Way::Out)?,
            None => None,
        };
        let mut crossings = vec![received, sent];
        while crossings.last().is_some_and(Option::is_none) {
            crossings.pop();
        }
        let crossings: String = crossings
            .into_iter()
            .map(|made| format!(", {}", made.unwrap_or_else(|| AS_IT_IS.into())))
            .collect();
        let name = services.name(program, served.instance);
        let path = composed.path.as_deref().unwrap_or_default();
        // A failure names the channel as HGL writes it, its path beside it.
        let channel =
            program.instance_text(instance.interface, &instance.generics, &instance.type_packs);
        run.opening.append(&mut made.declared);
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

    /// The function that makes the other side's value of one of type `ty`, or
    /// `Some(None)` where both sides have one C++ type for it. It stands inside
    /// `depth` others, each with a parameter `value_NN_` of its own.
    pub(super) fn crossed(
        &mut self,
        made: &mut Converters,
        ty: &Type,
        depth: usize,
        way: Way,
    ) -> Option<Option<String>> {
        let value = names::temporary("value", depth);
        let members =
            match ty {
                Type::Atomic(inner) => return self.crossed(made, inner, depth, way),
                Type::Nullable(inner)
                | Type::List { element: inner, .. }
                | Type::Set(inner)
                | Type::Result { value: inner, .. } => self.crossed(made, inner, depth + 1, way)?,
                Type::Dict { key, value: held } => {
                    let key = self.crossed(made, key, depth + 1, way)?;
                    both(key, self.crossed(made, held, depth + 1, way)?)
                }
                Type::Named {
                    module: owner,
                    declaration,
                    kind: kind @ (NamedKind::Enum | NamedKind::Struct),
                    ..
                } => {
                    let of = (*owner, *declaration);
                    if let Some(name) = made.named.get(&(Crossed::Whole(way), of)) {
                        return Some(Some(name.clone()));
                    }
                    self.note_types(ty);
                    let body = match kind {
                        NamedKind::Enum => self.crossed_enum(made.module, of, way)?,
                        _ => self.crossed_struct(made, ty, of, way)?,
                    };
                    return Some(Some(self.name(made, (Crossed::Whole(way), of), &body)));
                }
                Type::Tuple(positions) => {
                    let mut same = true;
                    let mut parts = Vec::new();
                    for (position, ty) in positions.iter().enumerate() {
                        let part = format!("::std::get<{position}>({value})");
                        let crossed = self.crossed(made, ty, depth + 1, way)?;
                        same &= crossed.is_none();
                        parts.push(applied(crossed, part));
                    }
                    return Some((!same).then(|| {
                        convert(depth, &format!("::std::make_tuple({})", parts.join(", ")))
                    }));
                }
                _ => None,
            };
        // A property or a function may call it in its own expression alone.
        self.piece.channels |= members.is_some();
        Some(members.map(|made| convert(depth, &format!("{LIBRARY}::within({value}, {made})"))))
    }

    /// What the other side has for `value_00_`, one of the enum `of`: the
    /// member of the same name.
    fn crossed_enum(&mut self, module: usize, of: (usize, usize), way: Way) -> Option<String> {
        let program = self.program;
        let Detail::Enum(read) = &program.modules[of.0].details[of.1] else {
            return None;
        };
        let theirs = declared_type(program, module, of);
        let mut sides = [theirs.clone(), enum_name(program, of.0, of.1)];
        if way == Way::Out {
            sides.reverse();
        }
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
        self.piece.channels = true;
        Some(format!(
            "{LIBRARY}::member<{}>({}, {{{}}})",
            sides.join(", "),
            names::temporary("value", 0),
            members.join(", ")
        ))
    }

    /// What the other side has for `value_00_`, one of the struct `of`, which
    /// `ty` is: each field made anew.
    fn crossed_struct(
        &mut self,
        made: &mut Converters,
        ty: &Type,
        of: (usize, usize),
        way: Way,
    ) -> Option<String> {
        let program = self.program;
        let Detail::Struct(read) = &program.modules[of.0].details[of.1] else {
            return None;
        };
        let theirs = match way {
            Way::In => self.written_type(ty, made.at)?,
            Way::Out => declared_type(program, made.module, of),
        };
        let mut fields = Vec::new();
        for member in &read.members {
            let crossed = self.crossed(made, &member.ty, 1, way)?;
            fields.push(applied(crossed, field(&member.name)));
        }
        Some(format!("{theirs}{{{}}}", fields.join(", ")))
    }

    /// The function that makes the program's `delta<R>` of what a provider
    /// offers of R, `ty` (TYPE-16, CSVC-20), or of a part of one. As
    /// [`Emitter::crossed`] otherwise.
    fn changed(
        &mut self,
        made: &mut Converters,
        ty: &Type,
        depth: usize,
    ) -> Option<Option<String>> {
        // What makes each member's delta, where the members differ.
        let members = match ty {
            Type::Atomic(whole) => match &**whole {
                // TYPE-16b: its delta is an optional of the whole payload.
                Type::Nullable(payload) => self.crossed(made, payload, depth + 1, Way::In)?,
                whole => return self.crossed(made, whole, depth, Way::In),
            },
            // The `?` marks a field that may be left out (TYPE-16).
            Type::Nullable(inner) if matches!(**inner, Type::Atomic(_)) => {
                return self.changed(made, inner, depth);
            }
            Type::Nullable(inner) | Type::List { element: inner, .. } => {
                self.changed(made, inner, depth + 1)?
            }
            Type::Set(member) => self.crossed(made, member, depth + 1, Way::In)?,
            Type::Dict { key, value: held } => {
                let key = self.crossed(made, key, depth + 1, Way::In)?;
                both(key, self.changed(made, held, depth + 1)?)
            }
            // TYPE-16c: `updated` alone holds what differs.
            Type::Tuple(positions) => {
                let updated = names::temporary("value", depth + 1);
                let mut same = true;
                let mut parts = Vec::new();
                for (position, ty) in positions.iter().enumerate() {
                    let part = format!("::std::get<{position}>({updated})");
                    parts.push(match self.changed(made, ty, depth + 2)? {
                        Some(changed) => {
                            same = false;
                            format!("{LIBRARY}::within({part}, {changed})")
                        }
                        None => part,
                    });
                }
                (!same).then(|| {
                    convert(
                        depth + 1,
                        &format!("::std::make_tuple({})", parts.join(", ")),
                    )
                })
            }
            Type::Named {
                module: owner,
                declaration,
                kind: NamedKind::Struct,
                ..
            } => {
                let of = (*owner, *declaration);
                if let Some(name) = made.named.get(&(Crossed::Change, of)) {
                    return Some(Some(name.clone()));
                }
                let body = self.changed_struct(made, ty, of)?;
                return Some(Some(self.name(made, (Crossed::Change, of), &body)));
            }
            other => return self.crossed(made, other, depth, Way::In),
        };
        let Some(members) = members else {
            return Some(None);
        };
        let delta = self.written_type(&Type::delta(ty.clone()), made.at)?;
        let value = names::temporary("value", depth);
        let body = format!("{LIBRARY}::change<{delta}>({value}, {members})");
        Some(Some(convert(depth, &body)))
    }

    /// The program's delta of the struct `of`, which `ty` is, for `value_00_`,
    /// the provider's: that of each field, where it has one.
    fn changed_struct(
        &mut self,
        made: &mut Converters,
        ty: &Type,
        of: (usize, usize),
    ) -> Option<String> {
        let declared = &self.program.modules[of.0];
        let Detail::Struct(read) = &declared.details[of.1] else {
            return None;
        };
        let delta = self.written_type(&Type::delta(ty.clone()), made.at)?;
        let mut fields = Vec::new();
        for member in &read.members {
            let field = field(&member.name);
            fields.push(match self.changed(made, &member.ty, 1)? {
                Some(made) => format!("{LIBRARY}::within({field}, {made})"),
                None => field,
            });
        }
        // TYPE-16i: the delta's last member names what lost its value.
        fields.push(format!(
            "{LIBRARY}::lost_fields<{delta}>({}.removed)",
            names::temporary("value", 0)
        ));
        Some(format!("{delta}{{{}}}", fields.join(", ")))
    }

    /// Declares the function that gives `body` of `value_00_` for `of`, and
    /// gives its name. It is `static`, so the functions declared after it name
    /// it without a capture.
    fn name(&mut self, made: &mut Converters, of: (Crossed, (usize, usize)), body: &str) -> String {
        let name = names::temporary("crossing", self.temporary());
        made.declared.push(format!(
            "static constexpr auto {name} = {};",
            convert(0, body)
        ));
        made.named.insert(of, name.clone());
        name
    }
}

/// What a function that converts a struct or an enum makes.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Crossed {
    /// A whole value.
    Whole(Way),
    /// The program's delta, of the provider's.
    Change,
}

/// The functions that convert between the program and one provider. Each struct
/// and each enum has one for each [`Crossed`], however many fields are of it: a
/// type that several others share would else be written again in each.
pub(super) struct Converters {
    /// The provider's module.
    module: usize,
    /// Where the provider is bound.
    at: Location,
    /// The name of each, by what it converts.
    named: BTreeMap<(Crossed, (usize, usize)), String>,
    /// Their declarations, each after those it names.
    pub(super) declared: Vec<String>,
}

impl Converters {
    /// None yet, for the provider of `module`. What has no C++ is reported at
    /// `at`.
    pub(super) fn new(module: usize, at: Location) -> Self {
        Self {
            module,
            at,
            named: BTreeMap::new(),
            declared: Vec::new(),
        }
    }
}

/// Whether the delta of the result type `ty` is a type of its own, and no value
/// of `ty` (TYPE-16).
fn own_delta(ty: &Type) -> bool {
    match ty {
        Type::Atomic(value) => matches!(**value, Type::Nullable(_)),
        Type::Named { kind, .. } => *kind == NamedKind::Struct,
        Type::Scalar(_) | Type::Result { .. } => false,
        _ => true,
    }
}

/// The functions for the keys and the values of a dictionary, two arguments,
/// where either differs.
fn both(key: Option<String>, held: Option<String>) -> Option<String> {
    if key.is_none() && held.is_none() {
        return None;
    }
    let part = |made: Option<String>| made.unwrap_or_else(|| AS_IT_IS.to_string());
    Some(format!("{}, {}", part(key), part(held)))
}

/// The field `name` of `value_00_`.
fn field(name: &str) -> String {
    format!(
        "{}.{}",
        names::temporary("value", 0),
        names::identifier(name)
    )
}

/// `part` as the other side has it, which the function `made` gives.
pub(super) fn applied(made: Option<String>, part: String) -> String {
    match made {
        Some(made) => format!("{made}({part})"),
        None => part,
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
