//! An adaptor's body as an ordinary graph (SVC-10). Part of [`super`].
//!
//! ```text
//! adaptor desk serves scaled { scaled = tenfold(scaled.keys) }
//!   --[AdaptorBody::of]-->
//! fn desk(scaled_instance: const str, scaled_keys: set<i64>) {
//!     let scaled = tenfold(scaled_keys)
//! }
//! ```
//!
//! A run may bind one adaptor at several paths, and each binding composes
//! the same body. So what tells the graphs apart is given to the body: the
//! name of each instance it serves, and the connection of what each reads
//! of its clients (SVC-9). They stand after the adaptor's options, for each
//! interface in the order of `serves`. What the body assigns for an
//! interface is a binding of it, which a target gives to the instance once
//! the body is composed: SVC-38 has each assigned once, in the body itself.
//!
//! A channel that the body calls is given in the same way (SVC-12, SVC-17):
//!
//! ```text
//! adaptor listener serves heard { heard = wire(7) }
//!   --[AdaptorBody::of]-->
//! fn listener(heard_instance: const str, wire_called: const str, wire_wake: i64) {
//!     let heard = wire{called: wire_called, wake: wire_wake}(7)
//! }
//! ```
//!
//! `wire_wake` ticks where the call may have something to take, and its value
//! means nothing. It is a connection of the body as any other is, so a
//! temporal child that holds the call reads it from outside (SVC-40).
//!
//! An ordinary value may choose one of several calls of a channel as the
//! graph is built (CTRL-15). The members read through the channel's name
//! are those of the call composed (SVC-13 item 2), which only that building
//! shows. So the body is given the members of each, and reads a local that
//! the target binds to the right one ([`ChosenMember`]).
//!
//! A channel is served as a service is (SVC-9, SVC-49): the body is given
//! what is sent on it, and binds what it assigns to the channel and to its
//! `status`.
//!
//! A `publish` gives the body its dictionary as `requests` is given (SVC-52),
//! and is assigned nothing (SVC-50 item 3).
//!
//! No target knowledge is here.

use std::collections::HashMap;

use hgl_analyser::InterfaceReads;
use hgl_analyser::ServiceInstances;
use hgl_analyser::hir::{
    Argument as Given, Body, Expr, ExprKind, Local, LocalId, NodeMut, ServiceMember, Stmt,
    ValueCategory, remap_locals, walk_statement_nodes_mut,
};
use hgl_analyser::{
    Argument, CHANNEL_RESET, Detail, InterfaceKind, LocalKind, Parameter, Program, Scalar,
    Signature, Type, interface_signature, interface_value, response_reply,
};
use hgl_diagnostics::Location;

use super::beside;
use super::{ChannelCall, Id, Received, Sites};
use crate::wire::Call;
use crate::work::{Work, note, note_all};

/// The types of an instance of an interface (SVC-9, SVC-42): what its
/// clients and what serves it are declared with.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ServiceTypes {
    /// The kind of the interface.
    pub kind: InterfaceKind,
    /// The value type of its parameter: the key of a `subscribe` or the
    /// request. Of a channel, the type of the connection sent on it, and of a
    /// `publish` that of the one each client gives.
    /// `None` for a `feed`, and for a channel with no parameter (SVC-14).
    pub value: Option<Type>,
    /// Its result, as declared: the `response` of a `request`. `None` for
    /// a `publish`, and for a channel that has none (SVC-14).
    pub result: Option<Type>,
    /// The type of a reply to a `request`.
    pub reply: Option<Type>,
}

impl ServiceTypes {
    /// The types of `interface` with its generic arguments in place.
    /// `None` where analysis read no such interface.
    pub(super) fn of(
        program: &Program,
        interface: Id,
        generics: &[Argument],
        type_packs: &[hgl_analyser::hir::TypePackArgument],
    ) -> Option<Self> {
        let kind = program.modules[interface.0].declarations[interface.1]
            .kind
            .interface()?;
        let signature = interface_signature(program, interface, generics, type_packs)?;
        Some(Self::from_signature(program, kind, &signature))
    }

    /// Use the same instantiated types at both ends of a channel (SVC-12, SVC-14).
    fn from_signature(program: &Program, kind: InterfaceKind, signature: &Signature) -> Self {
        let result = signature.result.clone();
        let value = match kind {
            InterfaceKind::Channel => {
                channel_send(signature).map(|place| signature.parameters[place].ty.clone())
            }
            // SVC-51, SVC-54: the parameter's type, an `atomic` one too.
            InterfaceKind::Publish => signature.parameters.first().map(|sent| sent.ty.clone()),
            _ => interface_value(signature).cloned(),
        };
        let reply = result
            .as_ref()
            .and_then(|result| response_reply(program, result));
        ServiceTypes {
            kind,
            value,
            reply: reply.cloned(),
            result,
        }
    }
}

/// SVC-14, SVC-15: only a non-configuration parameter carries a send.
fn channel_send(signature: &Signature) -> Option<usize> {
    signature.parameters.iter().position(|p| !p.configuration)
}

/// The place of a channel call in its adaptor (SVC-13 item 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelSite {
    /// No site in this body matches the call.
    Missing,
    /// The only call of this channel.
    Single,
    /// Its zero-based position among calls of this channel.
    Alternative(usize),
}

impl Sites {
    /// The position of a known call in [`Sites::channels`] among the
    /// alternatives of its channel, or none for a single call (SVC-13).
    pub fn alternative(&self, call: usize) -> Option<usize> {
        self.alternatives(call)
            .iter()
            .position(|&other| other == call)
    }

    fn channel_site(&self, at: Location) -> ChannelSite {
        let Some(place) = self.channels.iter().position(|call| call.at == at) else {
            return ChannelSite::Missing;
        };
        self.alternative(place)
            .map_or(ChannelSite::Single, ChannelSite::Alternative)
    }
}

/// A wired channel call after lowering separates a send made outside
/// a temporal child (SVC-25, SVC-40).
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ChannelWiring {
    /// The channel's declared ends, even when this call only takes arrivals.
    pub types: ServiceTypes,
    /// The original site, shared by a hoisted send and its receiving call.
    pub site: ChannelSite,
    /// True for the send beside the child, which has no wake.
    pub beside: bool,
    /// Whether this part of the call has the send input (SVC-14).
    pub sends: bool,
    /// Whether this part of the call has the reset input (SVC-47).
    pub reset: bool,
}

impl ChannelWiring {
    /// The types and inputs of the channel call at `at` in `sites`.
    /// A missing site still has types, so a target can report it separately.
    pub fn of(program: &Program, sites: Option<&Sites>, at: Location, call: &Call) -> Option<Self> {
        let callee = &call.callee;
        let channel = callee.declaration()?;
        let kind = program.modules[channel.0].declarations[channel.1]
            .kind
            .interface()?;
        if kind != InterfaceKind::Channel {
            return None;
        }
        let signature =
            interface_signature(program, channel, callee.generics(), callee.type_packs())?;
        let types = ServiceTypes::from_signature(program, kind, &signature);
        let site = sites.map_or(ChannelSite::Missing, |sites| sites.channel_site(at));
        let given = |place| call.inputs.iter().any(|input| input.parameter == place);
        let reset = signature
            .parameters
            .iter()
            .position(|p| p.configuration && p.name == CHANNEL_RESET);
        // SVC-12: name_instance appends these inputs in ChannelInput::ALL order.
        let wake = (signature.parameters.len()..)
            .zip(ChannelInput::ALL)
            .any(|(place, input)| input == ChannelInput::Wake && given(place));
        Some(Self {
            types,
            site,
            beside: !wake,
            sends: channel_send(&signature).is_some_and(given),
            reset: reset.is_some_and(given),
        })
    }
}

/// One interface as the body of its adaptor serves it.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ServedBody {
    /// Its types.
    pub types: ServiceTypes,
    /// The parameter that names the instance served: a `const` `str`.
    pub name: LocalId,
    /// The parameter that is `keys` or `requests`, what is sent on a
    /// channel, or a `publish`'s dictionary (SVC-52); `None` for a `feed`, which reads nothing of its clients,
    /// and for a channel with no parameter.
    pub input: Option<LocalId>,
    /// The binding of what the body assigns. `None` for a `publish` and for
    /// a channel with no result type, which are assigned nothing (SVC-50
    /// item 3, SVC-9 item 6).
    pub output: Option<LocalId>,
    /// The binding of what the body assigns to the status of a channel
    /// (SVC-49); `None` where it assigns none.
    pub status: Option<LocalId>,
}

/// A channel as the body of an adaptor calls it (SVC-13).
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct CalledBody {
    /// The call, by its place in [`Sites::channels`].
    pub call: usize,
    /// The parameter that names the instance called: a `const` `str`.
    pub name: LocalId,
    /// The members of the instance that the body reads, `status` before
    /// `error` (SVC-17, SVC-33): each is a parameter after those of the
    /// name and the wake.
    pub members: Vec<ServiceMember>,
    /// How the arrivals are received (SVC-16). A `max_burst` reads the
    /// adaptor's options alone, wherever the call stands.
    pub received: Received,
}

/// A member that the body reads of a channel it calls at several places,
/// of which one call is composed (SVC-13 item 2, CTRL-15).
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ChosenMember {
    /// The local that the body reads. It has its value where the body
    /// begins, as a parameter has, and is none of the signature's.
    pub local: LocalId,
    /// The channel's calls, each by its place in [`Sites::channels`], with
    /// the parameter that is the member of the instance it names.
    pub of: Vec<(usize, LocalId)>,
}

/// What the call of a channel in the body of an [`AdaptorBody`] is given
/// after the parameters of the channel's own signature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelInput {
    /// The name of the instance.
    Called,
    /// Its wake. A call with none takes nothing and is not the call
    /// itself: it sends beside the temporal child that the call stands in.
    Wake,
}

impl ChannelInput {
    /// Both, in order.
    pub const ALL: [ChannelInput; 2] = [ChannelInput::Called, ChannelInput::Wake];

    /// The type of its connection, or of its `const` value.
    pub fn ty(self) -> Type {
        Type::Scalar(match self {
            ChannelInput::Called => Scalar::Str,
            ChannelInput::Wake => Scalar::I64,
        })
    }

    /// The name of its parameter.
    fn word(self) -> &'static str {
        match self {
            ChannelInput::Called => "called",
            ChannelInput::Wake => "wake",
        }
    }

    /// True where it is a `const` value.
    fn constant(self) -> bool {
        self == ChannelInput::Called
    }

    /// Its parameter, of a call at `at`.
    pub(crate) fn parameter(self, at: Location) -> Parameter {
        parameter(self.word().to_string(), self.ty(), self.constant(), at)
    }
}

/// The body of an adaptor as a graph with no result.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct AdaptorBody {
    /// The adaptor's options, and then what each graph of it is given:
    /// for each of `serves` and then for each of `calls`.
    pub signature: Signature,
    /// The body, which assigns no output and reads no member.
    pub body: Body,
    /// Each interface it serves, in the order of its `serves`.
    pub serves: Vec<ServedBody>,
    /// Each channel it calls, in the order of [`Sites::channels`].
    pub calls: Vec<CalledBody>,
    /// SVC-16: the instance name parameter and limit of each skipped
    /// burst, in the order of the graph's burst checks.
    pub burst_checks: Vec<(LocalId, Expr)>,
    /// Each member it reads of a channel that it calls at several places.
    pub chosen: Vec<ChosenMember>,
}

/// A member an adaptor reads, and the parameter that is it.
type Member = ((Id, ServiceMember), LocalId);

/// A member of a channel that is called at several places: its type, and
/// the parameter that is it for each call.
struct Choice {
    member: (Id, ServiceMember),
    ty: Type,
    of: Vec<(usize, LocalId)>,
}

impl AdaptorBody {
    /// The body `body` of `adaptor`, whose signature is `signature` and
    /// whose calls are `sites`: those of an instance of it where it is
    /// generic, and `generics` are its arguments then. `None` where
    /// analysis read no such body.
    pub fn of(
        program: &Program,
        adaptor: Id,
        generics: &[Argument],
        (signature, body): (&Signature, &Body),
        sites: &Sites,
    ) -> Option<Self> {
        let at = program.modules[adaptor.0].declarations[adaptor.1].at;
        let options = signature.parameters.len();
        let mut given: Vec<(String, Type, bool)> = Vec::new();
        let mut members: Vec<Member> = Vec::new();
        let mut serves = Vec::new();
        for served in program.served_instances(adaptor, generics) {
            let types = ServiceTypes::of(
                program,
                served.interface,
                &served.generics,
                &served.type_packs,
            )?;
            let named = &program.modules[served.interface.0].declarations[served.interface.1].name;
            let name = options + given.len();
            given.push((format!("{named}_instance"), Type::Scalar(Scalar::Str), true));
            let member = match types.kind {
                InterfaceKind::Subscribe => Some(ServiceMember::Keys),
                InterfaceKind::Request => Some(ServiceMember::Requests),
                InterfaceKind::Channel | InterfaceKind::Publish => Some(ServiceMember::Sent),
                InterfaceKind::Feed => None,
            };
            let input = member.and_then(|member| {
                let ty = program.interface_member(
                    served.interface,
                    (&served.generics, &served.type_packs),
                    member,
                )?;
                let local = options + given.len();
                let word = match member {
                    ServiceMember::Sent => "sent",
                    _ => member.as_str(),
                };
                given.push((format!("{named}_{word}"), ty.clone(), false));
                members.push(((served.interface, member), local));
                Some(local)
            });
            serves.push((served, types, name, input));
        }
        let mut calls = Vec::new();
        let mut chosen: Vec<Choice> = Vec::new();
        // How many of the calls are of each channel (SVC-13 item 2).
        let mut counts: HashMap<Id, usize> = HashMap::new();
        for call in &sites.channels {
            *counts.entry(call.channel).or_default() += 1;
        }
        for (place, call) in sites.channels.iter().enumerate() {
            let several = counts[&call.channel] > 1;
            let channel = &program.modules[call.channel.0].declarations[call.channel.1].name;
            let name = options + given.len();
            for input in ChannelInput::ALL {
                let named = format!("{channel}_{}", input.word());
                given.push((named, input.ty(), input.constant()));
            }
            let mut read = Vec::new();
            for member in [ServiceMember::Status, ServiceMember::Error] {
                if !sites.reads(call.channel, member) {
                    continue;
                }
                let ty = member_type(&body.statements, (call.channel, member))?;
                let local = options + given.len();
                given.push((format!("{channel}_{}", member.as_str()), ty.clone(), false));
                read.push(member);
                let member = (call.channel, member);
                if !several {
                    members.push((member, local));
                } else if let Some(choice) = chosen.iter_mut().find(|one| one.member == member) {
                    choice.of.push((place, local));
                } else {
                    let of = vec![(place, local)];
                    chosen.push(Choice { member, ty, of });
                }
            }
            calls.push(CalledBody {
                call: place,
                name,
                members: read,
                received: call.received.clone(),
            });
        }
        // SVC-16: a skipped call needs only a name for the bound check.
        // No wake, status or receiving form is attached to it.
        let mut burst_checks = Vec::new();
        for call in &sites.skipped_bursts {
            if let Received::Burst(Some(limit)) = &call.received {
                burst_checks.push((options + given.len(), (**limit).clone()));
                given.push(("burst_instance".into(), Type::Scalar(Scalar::Str), true));
            }
        }
        let mut signature = signature.clone();
        let mut body = body.clone();
        super::ordinary::select(program, &mut body);
        // What is given stands after the options, so each other local moves.
        let slots: Vec<LocalId> = (0..body.locals.len())
            .map(|local| match local < options {
                true => local,
                false => local + given.len(),
            })
            .collect();
        remap_locals(&mut body.statements, &slots);
        let mut added = Vec::with_capacity(given.len());
        for (name, ty, constant) in given {
            signature
                .parameters
                .push(parameter(name.clone(), ty.clone(), constant, at));
            let category = match constant {
                true => ValueCategory::Value,
                false => ValueCategory::Connection,
            };
            added.push(Local {
                name,
                at,
                kind: LocalKind::Parameter,
                ty,
                category,
                holds: None,
            });
        }
        // In one go, so that each local after them moves once.
        note_all(Work::MovedLocal, body.locals.len() - options);
        body.locals.splice(options..options, added);
        let chosen = chosen
            .into_iter()
            .map(|Choice { member, ty, of }| {
                let local = body.locals.len();
                let (channel, read) = member;
                let channel = &program.modules[channel.0].declarations[channel.1].name;
                body.locals.push(Local {
                    name: format!("{channel}_{}", read.as_str()),
                    at,
                    kind: LocalKind::Parameter,
                    ty: ty.clone(),
                    category: ValueCategory::Connection,
                    holds: None,
                });
                members.push((member, local));
                ChosenMember { local, of }
            })
            .collect();
        bind_channel_captures(&mut body, &members);
        read_parameters(&mut body.statements, &members);
        let mut named = HashMap::new();
        let mut sending = Vec::new();
        for called in &calls {
            let call = &sites.channels[called.call];
            let (module, declaration) = call.channel;
            let Detail::Callable(signature) = program.modules[module].details.get(declaration)?
            else {
                return None;
            };
            let inputs = signature.parameters.len();
            let name = called.name;
            named.insert(call.at, Instance { call, name, inputs });
            let sends = signature.parameters.first();
            if sends.is_some_and(|sent| !sent.configuration) {
                sending.push((call, inputs));
            }
        }
        name_instances(&mut body.statements, &named);
        for (call, inputs) in sending {
            beside::hoist(&mut body.statements, call, sites, inputs);
        }
        let assigned = Assigned::of(&body.statements);
        let serves = serves
            .into_iter()
            .map(|(served, types, name, input)| {
                let interface = served.interface;
                let output = match types.result {
                    Some(_) => {
                        let given = (&served.generics[..], &served.type_packs[..]);
                        let ty = program.interface_output(interface, given)?;
                        let named = &program.modules[interface.0].declarations[interface.1].name;
                        let statement = assigned.outputs.get(&interface).copied();
                        Some(bind(&mut body, named.clone(), ty, statement?)?)
                    }
                    None => None,
                };
                let statement = assigned.statuses.get(&interface).copied();
                let status = statement
                    .and_then(|statement| bind_status(program, &mut body, &served, statement));
                Some(ServedBody {
                    types,
                    name,
                    input,
                    output,
                    status,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(AdaptorBody {
            signature,
            body,
            serves,
            calls,
            burst_checks,
            chosen,
        })
    }
}

/// A parameter that a graph of an adaptor is given beside its options.
fn parameter(name: String, ty: Type, constant: bool, at: Location) -> Parameter {
    Parameter {
        name,
        at,
        configuration: false,
        constant,
        var: false,
        reference: false,
        ty,
        pack: None,
        pack_bounds: (0, None),
        has_default: false,
    }
}

/// The statements of an adaptor's body that assign something for an
/// interface, each by its place: SVC-38 has each in the body itself.
#[derive(Default)]
struct Assigned {
    /// What is assigned to the interface.
    outputs: HashMap<Id, usize>,
    /// What is assigned to the status of a channel.
    statuses: HashMap<Id, usize>,
}

impl Assigned {
    fn of(statements: &[Stmt]) -> Self {
        let mut assigned = Self::default();
        for (place, statement) in statements.iter().enumerate() {
            note(Work::AssignmentRead);
            let (places, interface) = match statement {
                Stmt::Output { interface, .. } => (&mut assigned.outputs, interface),
                Stmt::ChannelStatus { interface, .. } => (&mut assigned.statuses, interface),
                _ => continue,
            };
            places.entry(*interface).or_insert(place);
        }
        assigned
    }
}

/// Makes the assignment at `statement` of `body` a binding `name` of type
/// `ty`, which it gives.
fn bind(body: &mut Body, name: String, ty: Type, statement: usize) -> Option<LocalId> {
    let bound = body.locals.len();
    let assigned = &mut body.statements[statement];
    let (Stmt::Output { value, at, .. } | Stmt::ChannelStatus { value, at, .. }) = assigned else {
        return None;
    };
    let at = *at;
    let value = value.clone();
    *assigned = Stmt::Declare {
        local: bound,
        value: Some(value),
    };
    body.locals.push(Local {
        name,
        at,
        kind: LocalKind::Let,
        ty,
        category: ValueCategory::Connection,
        holds: None,
    });
    Some(bound)
}

/// Makes the assignment at `statement` of `body`, that of the status of the
/// channel `served`, a binding: of a `result<channel_status, error>` (SVC-49
/// item 3).
fn bind_status(
    program: &Program,
    body: &mut Body,
    served: &hgl_analyser::ServedInstance,
    statement: usize,
) -> Option<LocalId> {
    let interface = served.interface;
    let status = program.interface_member(
        interface,
        (&served.generics, &served.type_packs),
        ServiceMember::Status,
    )?;
    let ty = Type::Result {
        value: Box::new(status),
        error: Box::new(Type::Error),
    };
    let named = &program.modules[interface.0].declarations[interface.1].name;
    bind(body, format!("{named}_set_status"), ty, statement)
}

/// SVC-13, FN-17: capture the member port directly. Evaluating the
/// synthetic declaration would read it even on a path without the callback.
fn bind_channel_captures(body: &mut Body, members: &[Member]) {
    let mut slots = None;
    body.statements.retain(|statement| {
        if let Some((local, value)) = statement.channel_capture(&body.locals)
            && let ExprKind::ServiceMember {
                interface, member, ..
            } = value.kind
            && let Some((_, port)) = members
                .iter()
                .find(|(read, _)| *read == (interface, member))
        {
            let map = slots.get_or_insert_with(|| (0..body.locals.len()).collect::<Vec<_>>());
            map[local] = *port;
            return false;
        }
        true
    });
    if let Some(slots) = slots {
        remap_locals(&mut body.statements, &slots);
    }
}

/// Has each read of one of `members` in `statements` read its parameter. An
/// anonymous function has none: it captures the binding of what it reads
/// (`values::member_captures` of the analyser).
fn read_parameters(statements: &mut [Stmt], members: &[Member]) {
    walk_statement_nodes_mut(statements, &mut |node| {
        let NodeMut::Expression(expression) = node else {
            return;
        };
        if let ExprKind::ServiceMember {
            interface, member, ..
        } = &expression.kind
        {
            let read = (*interface, *member);
            if let Some((_, local)) = members.iter().find(|(known, _)| *known == read) {
                expression.kind = ExprKind::Local(*local);
                expression.category = ValueCategory::Connection;
            }
        }
    });
}

/// What a channel call of the body is given for its instance.
struct Instance<'s> {
    call: &'s ChannelCall,
    /// The parameter that is the instance's name. Its wake is the one after.
    name: LocalId,
    /// The first of the channel's parameters that take the two.
    inputs: usize,
}

/// Gives each channel call in `statements` the name of its instance and its
/// wake, as `named` has them by the place of the call. How it receives is the
/// body's to say ([`CalledBody::received`]).
fn name_instances(statements: &mut [Stmt], named: &HashMap<Location, Instance<'_>>) {
    walk_statement_nodes_mut(statements, &mut |node| {
        let NodeMut::Expression(expression) = node else {
            return;
        };
        match &mut expression.kind {
            ExprKind::Receive {
                max_burst,
                call: received,
                ..
            } if named.contains_key(&received.at) => *max_burst = None,
            ExprKind::Call {
                callee, arguments, ..
            } => {
                note(Work::NamedCall);
                let Some(&Instance { call, name, inputs }) = named.get(&expression.at) else {
                    return;
                };
                if callee.declaration() != Some(call.channel) {
                    return;
                }
                for (place, input) in ChannelInput::ALL.into_iter().enumerate() {
                    let category = match input.constant() {
                        true => ValueCategory::Value,
                        false => ValueCategory::Connection,
                    };
                    arguments.push(Given {
                        parameter: Some(inputs + place),
                        pack: None,
                        value: Expr {
                            kind: ExprKind::Local(name + place),
                            ty: input.ty(),
                            at: call.at,
                            category,
                            widened: false,
                        },
                    });
                }
            }
            _ => {}
        }
    });
}

/// The type of the member `read`, where `statements` read it.
fn member_type(statements: &[Stmt], read: (Id, ServiceMember)) -> Option<Type> {
    let mut found = None;
    hgl_analyser::hir::walk_statements(statements, &mut |value: &Expr| {
        if found.is_some() {
            return;
        }
        found = match &value.kind {
            ExprKind::ServiceMember {
                interface, member, ..
            } => ((*interface, *member) == read).then(|| value.ty.clone()),
            _ => None,
        };
    });
    found
}
