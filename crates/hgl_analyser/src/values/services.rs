//! Services inside a body: the members an adaptor reads of what it
//! serves and the outputs it assigns (SVC-9, SVC-10), the generic
//! arguments its `serves` gives an interface (SVC-3b), and the options of
//! a call of a service and of one given as a function (SVC-3, SVC-3a,
//! SVC-7). Part of the typing pass ([`super`]). What is declared, and
//! where an output is assigned, is [`crate::services`]'s.

use crate::constant::ConstantSubstitution;
use crate::near_names::among_names;
use crate::values::operands::SourceOperands;
use easy_ext::ext;
use hgl_diagnostics::{Category, Diagnostics, Location};
use std::cell::OnceCell;
use std::collections::HashSet;

use super::lifting::reference_connection;
use super::operands::SourceUse;
use super::operands::written_default_at;
use super::{Selected, Typer, Written};
use crate::body::terms::{NameKey, Term};
use crate::body::{Site, Slot, TokenSite};
use crate::constant::Fault;
use crate::hir::{
    Expr, ExprKind, ServiceMember, ServiceOptions, Stmt, TypePackArgument, Value, ValueCategory,
};
use crate::pack_types::PackTypes;
use crate::program::{
    Binding, DeclarationKind, INTERFACE_PATH, InterfaceKind, Program, REQUEST_TIMEOUT, Served,
};
use crate::services::{self, kind_of, sent, signature_of, value_type};
use crate::types::{Argument, ConstantValue, GenericKind, NamedKind, Parameter, Signature, Type};
use crate::{codes, error, local_error};

/// An interface: its module and its declaration there.
type Id = (usize, usize);

/// The generic arguments a `serves` gives an interface: one for each of
/// its parameters, with those of its type pack apart, as a call resolves
/// them.
pub(crate) struct ServedArguments {
    /// One for each generic parameter. A pack's own place holds
    /// [`Type::Unknown`], as it does in a call.
    pub(crate) generics: Vec<Argument>,
    /// The types of its type pack.
    pub(crate) type_packs: Vec<TypePackArgument>,
}

impl ServedArguments {
    /// The arguments `served` writes for the interface `signature` is of;
    /// `None` where they do not match its parameters, which is reported
    /// where the adaptor is declared (SVC-35).
    pub(crate) fn of(program: &Program, served: &Served, signature: &Signature) -> Option<Self> {
        let given = || served.arguments.iter().map(|(_, argument)| argument);
        let pack = signature
            .generics
            .iter()
            .position(|generic| matches!(generic.kind, GenericKind::Pack { .. }));
        let fixed = pack.unwrap_or(signature.generics.len());
        if given().len() < fixed || (pack.is_none() && given().len() > fixed) {
            return None;
        }
        let mut generics: Vec<Argument> = given().take(fixed).cloned().collect();
        let mut type_packs = Vec::new();
        if let Some(pack) = pack {
            let types = given()
                .skip(fixed)
                .map(|argument| match argument {
                    Argument::Type(ty) => Some(ty.clone()),
                    _ => None,
                })
                .collect::<Option<Vec<Type>>>()?;
            generics.push(Argument::Type(Type::Unknown));
            type_packs.push(TypePackArgument::positional(pack, types));
        }
        program.normalize_service_arguments(served.interface?, &mut generics, &mut type_packs);
        (generics.len() == signature.generics.len()).then_some(Self {
            generics,
            type_packs,
        })
    }

    /// The type of the parameter of the interface, with the arguments in
    /// place: what SVC-9's table asks the value type of (SVC-42 item 1).
    fn sent(&self, signature: &Signature) -> Type {
        sent(signature).map_or(Type::Unknown, |sent| self.project(signature, &sent.ty))
    }

    /// `ty` of the interface's signature, with the arguments in place.
    fn project(&self, signature: &Signature, ty: &Type) -> Type {
        let map: Vec<(Location, &Argument)> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .zip(&self.generics)
            .collect();
        PackTypes::new(&signature.generics, &self.type_packs)
            .project(ty, &map)
            .unwrap_or(Type::Unknown)
    }
}

/// The signature of `interface`, or of a mesh (MESH-9), with the generic
/// arguments of one of its instances in place (SVC-3b): what a call of that
/// instance takes and gives. `None` where it is neither, or was not read.
pub fn interface_signature(
    program: &Program,
    interface: Id,
    generics: &[Argument],
    type_packs: &[TypePackArgument],
) -> Option<Signature> {
    let kind = program.modules[interface.0].declarations[interface.1].kind;
    if kind.interface().is_none() && kind != DeclarationKind::Mesh {
        return None;
    }
    applied_signature(program, interface, generics, type_packs)
}

/// GEN-39a.3: the signature of `dispatch` with a call's generic arguments
/// in place. A dispatch with no default block has no instance to give it.
/// `None` where `dispatch` is no dispatch that was read.
pub fn dispatch_signature(
    program: &Program,
    dispatch: Id,
    generics: &[Argument],
    type_packs: &[TypePackArgument],
) -> Option<Signature> {
    let declared = &program.modules[dispatch.0].declarations[dispatch.1];
    if declared.kind != DeclarationKind::Dispatch {
        return None;
    }
    applied_signature(program, dispatch, generics, type_packs)
}

/// The signature of a declaration that no instance is made of.
fn applied_signature(
    program: &Program,
    declaration: Id,
    generics: &[Argument],
    type_packs: &[TypePackArgument],
) -> Option<Signature> {
    let mut signature = signature_of(program, declaration)?.clone();
    if signature.generics.is_empty() {
        return Some(signature);
    }
    let arguments = ServedArguments {
        generics: generics.to_vec(),
        type_packs: type_packs.to_vec(),
    };
    let written = signature.clone();
    for parameter in &mut signature.parameters {
        parameter.ty = arguments.project(&written, &parameter.ty);
    }
    signature.result = signature
        .result
        .map(|result| arguments.project(&written, &result));
    Some(signature)
}

/// The value type of the parameter that an interface writes in
/// parentheses (SVC-42 item 1): the key of a `subscribe`, or the request.
/// `signature` is an interface's, as [`interface_signature`] gives it.
/// `None` for a `feed`, which has no such parameter.
pub fn interface_value(signature: &Signature) -> Option<&Type> {
    sent(signature).map(|sent| value_type(&sent.ty))
}

/// The `Resp` of core's `response<Req, Resp>`, where `result`, a
/// `request`'s, is one (SVC-7, core's CSVC-7).
pub fn response_reply<'t>(program: &Program, result: &'t Type) -> Option<&'t Type> {
    services::response(program, result).map(|(_, reply)| reply)
}

/// What an interface declares.
#[ext(InterfaceReads)]
impl Program {
    /// The type of a member that an adaptor reads of an instance of
    /// `interface`, its generic arguments and the types of its pack given:
    /// `keys` or `requests` (SVC-9), and of a channel what is sent on it,
    /// its `status` and its `error` (SVC-17, SVC-48). `None` where the
    /// interface has no such member.
    pub fn interface_member(
        &self,
        interface: Id,
        (generics, type_packs): (&[Argument], &[TypePackArgument]),
        member: ServiceMember,
    ) -> Option<Type> {
        let kind = kind_of(self, interface)?;
        let signature = interface_signature(self, interface, generics, type_packs)?;
        if kind == InterfaceKind::Channel {
            return match member {
                ServiceMember::Sent => sent(&signature).map(|sent| sent.ty.clone()),
                ServiceMember::Status => Some(core_type(self, "channel_status")),
                ServiceMember::Error => Some(Type::Error),
                ServiceMember::Keys | ServiceMember::Requests => None,
            };
        }
        member_type(self, kind, &sent(&signature)?.ty, member)
    }

    /// The type of the output that an adaptor assigns for an instance of
    /// `interface` (SVC-9), given as [`Program::interface_member`] is.
    pub fn interface_output(
        &self,
        interface: Id,
        (generics, type_packs): (&[Argument], &[TypePackArgument]),
    ) -> Option<Type> {
        let kind = kind_of(self, interface)?;
        let signature = interface_signature(self, interface, generics, type_packs)?;
        let given = sent(&signature).map_or(Type::Unknown, |sent| sent.ty.clone());
        Some(output_type(self, kind, &given, signature.result?))
    }
}

/// The type of core's opaque `name`, `requestor_id` or `request_id`
/// (SVC-9 item 5, core's CSVC-6), or of its enum `channel_status`
/// (SVC-17, core's CSVC-4).
pub(super) fn core_type(program: &Program, name: &str) -> Type {
    let found = program.core().and_then(|module| {
        let core = &program.modules[module];
        let (declaration, kind) = core.scope.get(name)?.iter().copied().find_map(|index| {
            let declaration = &core.declarations[index];
            let kind = match declaration.kind {
                DeclarationKind::NativeType => NamedKind::Native,
                DeclarationKind::Enum => NamedKind::Enum,
                _ => return None,
            };
            declaration.is_public().then_some((index, kind))
        })?;
        Some(Type::Named {
            widths: None,
            name: name.to_string(),
            module,
            declaration,
            arguments: Vec::new(),
            kind,
        })
    });
    found.unwrap_or(Type::Unknown)
}

/// `dict<tuple<requestor_id, request_id>, value>`: what holds an entry
/// for each request under its key (SVC-9 item 5).
fn by_request(program: &Program, value: Type) -> Type {
    Type::Dict {
        key: Box::new(Type::Tuple(vec![
            core_type(program, "requestor_id"),
            core_type(program, "request_id"),
        ])),
        value: Box::new(value),
    }
}

/// The type of `member` of an interface of `kind` whose parameter is of
/// type `sent`, the generic arguments in place, by SVC-9's table. `None`
/// where the kind has no such member.
fn member_type(
    program: &Program,
    kind: InterfaceKind,
    sent: &Type,
    member: ServiceMember,
) -> Option<Type> {
    match (kind, member) {
        (InterfaceKind::Subscribe, ServiceMember::Keys) => {
            Some(Type::Set(Box::new(value_type(sent).clone())))
        }
        (InterfaceKind::Request, ServiceMember::Requests) => {
            Some(by_request(program, sent.clone()))
        }
        // SVC-52: "The member is a read-only connection of
        // `dict<requestor_id, T>`".
        (InterfaceKind::Publish, ServiceMember::Sent) => Some(Type::Dict {
            key: Box::new(core_type(program, "requestor_id")),
            value: Box::new(sent.clone()),
        }),
        _ => None,
    }
}

/// The type of the output of an interface of `kind` whose parameter is
/// of type `sent` and whose result `result`, the generic arguments in
/// place, by SVC-9's table.
fn output_type(program: &Program, kind: InterfaceKind, sent: &Type, result: Type) -> Type {
    match kind {
        InterfaceKind::Feed | InterfaceKind::Channel => result,
        // SVC-50 item 3: nothing is assigned for one, which is reported.
        InterfaceKind::Publish => Type::Unknown,
        InterfaceKind::Subscribe => Type::Dict {
            key: Box::new(value_type(sent).clone()),
            value: Box::new(result),
        },
        InterfaceKind::Request => {
            let reply = services::response(program, &result)
                .map_or(Type::Unknown, |(_, reply)| reply.clone());
            let outcome = Type::Result {
                value: Box::new(reply),
                error: Box::new(Type::Error),
            };
            by_request(program, outcome)
        }
    }
}

impl<'a> Typer<'a> {
    // ---- What an adaptor serves ----

    /// What the adaptor being read serves; `None` in any other body.
    pub(super) fn serving(&self) -> Option<&'a [Served]> {
        (self.env.declaration.kind == DeclarationKind::Adaptor).then(|| self.serves())
    }

    /// Holds the generic arguments of each `serves` to what a call that
    /// writes them is held to (SVC-3b item 7): the sizes, the keys and
    /// the parameter they make (GEN-1a, SVC-42 item 5), the operands of
    /// `delta` (TYPE-16) and the members of its pack that they select
    /// (GEN-17b item 5), and the interface's `requires`, which the
    /// adaptor's own makes known to hold where it gives its own
    /// parameters (GEN-7c). An interface with no generic parameter may
    /// state a `requires` too.
    pub(super) fn check_served(&mut self) {
        self.check_instances(self.serves(), None);
    }

    /// What the adaptor being read serves, a native one too: `check_served`
    /// asks the same of both (SVC-30).
    fn serves(&self) -> &'a [Served] {
        let module = self.env.module;
        module
            .declarations
            .iter()
            .position(|declaration| std::ptr::eq(declaration, self.env.declaration))
            .and_then(|position| module.served.get(position))
            .map_or(&[], Vec::as_slice)
    }

    /// Tests each instance `served` names (SVC-41, SVC-42 item 5): at its
    /// `serves`, or at `bound`, the `bind` that gives its arguments.
    pub(super) fn check_instances(&mut self, served: &[Served], bound: Option<Location>) {
        let program = self.env.program;
        for served in served {
            let Some(interface) = served.interface else {
                continue;
            };
            let Some(signature) = signature_of(program, interface) else {
                continue;
            };
            let Some(given) = ServedArguments::of(program, served, signature) else {
                continue;
            };
            let at = bound.unwrap_or(served.at);
            let reported = self.results.diagnostics.len();
            let own: Vec<Location> = signature
                .generics
                .iter()
                .map(|generic| generic.at)
                .collect();
            self.instance_parts(
                (at, &served.name),
                interface,
                (&own, &given.generics, &given.type_packs),
                &[],
            );
            // ERR-9: one report for one `serves`.
            if self.results.diagnostics.len() != reported {
                continue;
            }
            let map: Vec<(Location, &Argument)> =
                own.iter().copied().zip(&given.generics).collect();
            let packs = PackTypes::new(&signature.generics, &given.type_packs);
            self.served_deltas((at, interface), |ty| packs.project(ty, &map).ok());
            if self.results.diagnostics.len() != reported {
                continue;
            }
            if let Some(missing) = packs.written_member_fault(
                program,
                &program.modules[interface.0],
                interface.1,
                &map,
            ) {
                self.pack_member_fault(at, &missing);
                continue;
            }
            if given.type_packs.is_empty() {
                self.requires_met(at, interface, &given.generics);
            } else {
                self.pack_requires_met(at, interface, &given.generics, &given.type_packs);
            }
        }
    }

    /// Tests the operand of each `delta` the interface `id` writes, as
    /// `project` gives it for the `serves` or the `bind` at `at`: a value that holds a
    /// `Type` has no delta (TYPE-16, TYPE-18, Proposed). The interface's
    /// types are normalized, and an operand is read as it was written.
    fn served_deltas(&mut self, (at, id): (Location, Id), project: impl Fn(&Type) -> Option<Type>) {
        let mut found = Diagnostics::new();
        crate::type_values::instance_deltas(self.env.program, id, |_| true, project, &mut found);
        for report in found.as_slice() {
            let mut told = report.clone();
            told.primary = at;
            self.results
                .diagnostics
                .emit(told.with_related(report.primary, "the interface's type rejects here"));
        }
    }

    /// Tests what the generic arguments `given` of the callable `id`,
    /// used as `name` at `at`, make of its signature: the sizes
    /// (TYPE-10, TYPE-11), the keys (GEN-1a), and the parameter of an
    /// interface (SVC-42 item 5). `own` is where each of its generic
    /// parameters is declared.
    pub(super) fn instance_parts(
        &mut self,
        (at, name): (Location, &str),
        id: Id,
        (own, given, type_packs): (&[Location], &[Argument], &[TypePackArgument]),
        arguments: &[crate::hir::Argument],
    ) {
        let program = self.env.program;
        let Some(signature) = signature_of(program, id) else {
            return;
        };
        super::sizes::call_sizes(
            program,
            (at, name),
            signature,
            (own, given, type_packs),
            self.results.diagnostics,
        );
        crate::key_types::call_keys(
            program,
            (at, name, self.modes.graph()),
            signature,
            (own, given, type_packs),
            arguments,
            self.results.diagnostics,
        );
        services::instance_parameter(
            program,
            (at, id),
            (own, given),
            type_packs,
            self.results.diagnostics,
        );
    }

    /// The interface a name denotes where it is read, if it is one's.
    pub(super) fn interface_named(&self, node: Written<'_>) -> Option<Id> {
        if !matches!(node.term(), Term::Ref(NameKey::Lexical(_))) {
            return None;
        }
        let Some(Binding::Declarations {
            module,
            declarations,
        }) = self.env.program.binding_of(node.owner, node.used)
        else {
            return None;
        };
        declarations
            .iter()
            .map(|&declaration| (*module, declaration))
            .find(|&id| kind_of(self.env.program, id).is_some())
    }

    /// `quotes.keys`: a member read through an interface's name (SVC-10
    /// item 3). `None` where `base` names none.
    pub(super) fn service_member(
        &mut self,
        base: Written<'_>,
        name: &TokenSite,
    ) -> Option<(ExprKind, Type)> {
        let interface = self.interface_named(base)?;
        let program = self.env.program;
        let kind = kind_of(program, interface)?;
        let at = Location::new(self.env.file, name.span);
        let word = name.text.as_ref();
        let declared = &program.modules[interface.0].declarations[interface.1].name;
        let unread = Some((ExprKind::Unread, Type::Unknown));
        let serving = self.serving();
        let reader = &self.env.declaration.name;
        let reject = |diagnostics: &mut Diagnostics, message: String| {
            diagnostics.emit(local_error(
                Category::Name,
                codes::local::ADAPTOR_MEMBER,
                at,
                message,
                "SVC-10",
            ));
        };
        let Some(serving) = serving else {
            reject(
                self.results.diagnostics,
                format!(
                    "`{declared}` is a `{}`, whose members only an adaptor that serves it{} reads",
                    kind.as_str(),
                    if kind == InterfaceKind::Channel {
                        " or calls it"
                    } else {
                        ""
                    }
                ),
            );
            return unread;
        };
        let served = serving
            .iter()
            .find(|served| served.interface == Some(interface));
        // A channel gives members to an adaptor that calls it too.
        if served.is_none() && kind != InterfaceKind::Channel {
            reject(
                self.results.diagnostics,
                format!("`{reader}` does not serve `{declared}`, and reads no member of it"),
            );
            return unread;
        }
        // A default and a `requires` are cold: no connection is read there
        // (UNIT-8).
        if base.body().parents.root(base.used.term) != Some(Slot::Body) {
            reject(
                self.results.diagnostics,
                format!(
                    "`{declared}.{word}` is a connection, and only the body of `{reader}` reads it"
                ),
            );
            return unread;
        }
        let signature = signature_of(program, interface)?;
        // What does not match is reported where it is declared (SVC-35).
        let sent = served.map(|served| {
            ServedArguments::of(program, served, signature)
                .map_or(Type::Unknown, |given| given.sent(signature))
        });
        let read = if kind == InterfaceKind::Channel {
            self.channel_member(interface, word, sent)
        } else {
            let sent = sent.unwrap_or(Type::Unknown);
            // Each member with its name, and SVC-52: "No member name is
            // fixed: the declaration gives it".
            let mut members = vec![
                (ServiceMember::Keys, ServiceMember::Keys.as_str()),
                (ServiceMember::Requests, ServiceMember::Requests.as_str()),
            ];
            if kind == InterfaceKind::Publish {
                let Some(parameter) = services::sent(signature) else {
                    // Reported where it is declared (SVC-51, ERR-9).
                    return unread;
                };
                members = vec![(ServiceMember::Sent, parameter.name.as_str())];
            }
            let read = members
                .iter()
                .filter(|(_, name)| *name == word)
                .find_map(|&(member, _)| {
                    Some((member, member_type(program, kind, &sent, member)?))
                });
            read.map(|(member, ty)| {
                // Of a type that is not read, neither is the member.
                let ty = if sent == Type::Unknown { sent } else { ty };
                (member, ty)
            })
            .ok_or_else(|| {
                let has = match kind {
                    InterfaceKind::Subscribe => "gives an adaptor `keys`".to_string(),
                    InterfaceKind::Request => "gives an adaptor `requests`".to_string(),
                    InterfaceKind::Publish => format!(
                        "gives an adaptor `{}`, as its parameter is named",
                        members[0].1
                    ),
                    _ => "gives an adaptor nothing to read".to_string(),
                };
                format!(
                    "`{declared}` has no member `{word}`: a `{}` {has}",
                    kind.as_str()
                )
            })
        };
        let (member, ty) = match read {
            Ok(read) => read,
            Err(message) => {
                reject(self.results.diagnostics, message);
                return unread;
            }
        };
        if ty == Type::Unknown {
            return unread;
        }
        // `status` and `error` are of the instance the adaptor calls, and
        // the generic arguments of its `serves` are not that one's.
        let arguments = served
            .filter(|_| !matches!(member, ServiceMember::Status | ServiceMember::Error))
            .map(|served| {
                let written = served.arguments.iter();
                written.map(|(_, argument)| argument.clone()).collect()
            });
        Some((
            ExprKind::ServiceMember {
                interface,
                arguments: arguments.unwrap_or_default(),
                member,
            },
            ty,
        ))
    }

    /// `quotes = prices`: the output of a served interface (SVC-10 items
    /// 4 and 5), which is no assignment of EXPR-3. `None` where `place`
    /// names no interface this adaptor serves; where it stands and how
    /// often is [`services::check`]'s.
    pub(super) fn output_assignment(
        &mut self,
        node: &SourceUse,
        place: &SourceUse,
        value: &SourceUse,
    ) -> Option<Stmt> {
        let interface = self.interface_named(place.view())?;
        let program = self.env.program;
        let served = self
            .serving()?
            .iter()
            .find(|served| served.interface == Some(interface))?;
        let signature = signature_of(program, interface)?;
        let kind = kind_of(program, interface)?;
        let ty = match ServedArguments::of(program, served, signature) {
            Some(given) => {
                let result = signature.result.as_ref();
                let result = result.map_or(Type::Unknown, |ty| given.project(signature, ty));
                output_type(program, kind, &given.sent(signature), result)
            }
            None => Type::Unknown,
        };
        let value = self.read_source(value, Some(&ty));
        let value = self.fit_result(value, &ty, &format!("the output of `{}`", served.name));
        Some(Stmt::Output {
            interface,
            value,
            at: node.at(),
        })
    }

    // ---- The options of a call and of a reference ----

    /// Holds the options of a call of a service to SVC-3 item 2 and
    /// SVC-7 item 4.
    pub(super) fn service_options(&mut self, selected: &Selected, sites: &[Option<Site>]) {
        let id = (selected.module, selected.declaration);
        let Some(signature) = selected.signature else {
            return;
        };
        let mesh = self.env.program.modules[id.0].declarations[id.1].kind == DeclarationKind::Mesh;
        if !mesh && kind_of(self.env.program, id).is_none() {
            return;
        }
        for (index, argument) in selected.arguments.iter().enumerate() {
            let Some(parameter) = argument
                .parameter
                .and_then(|slot| signature.parameters.get(slot))
                .filter(|parameter| parameter.configuration)
            else {
                continue;
            };
            if (!mesh || parameter.name == INTERFACE_PATH)
                && let Some(node) = self.checked_operand(sites, index)
            {
                self.service_option(parameter, &argument.value, &node);
            }
        }
    }

    /// Reports the path written at `node`, of a call or of a `bind`, which
    /// is no compile-time constant (SVC-3 item 2).
    pub(super) fn path_not_constant(&mut self, node: &SourceUse) {
        self.results.diagnostics.emit(
            local_error(
                Category::Phase,
                codes::local::SERVICE_PATH,
                node.at(),
                "a `path` is a compile-time constant, and this is none".to_string(),
                "SVC-3",
            )
            .with_note("write a literal, or a module's constant"),
        );
    }

    /// Holds one option of a service, given `value` at `node`, to its
    /// rule: a `path` is a compile-time constant (SVC-3 item 2), and a
    /// `timeout` more than zero (SVC-7 item 4). A connection is reported
    /// by the caller, for either.
    fn service_option(&mut self, parameter: &Parameter, value: &Expr, node: &SourceUse) {
        if matches!(value.kind, ExprKind::Unread)
            || self.category(value) == ValueCategory::Connection
        {
            return;
        }
        let read = self.source_constant(node, Some(&parameter.ty));
        if parameter.name == INTERFACE_PATH {
            if matches!(read, Err(Fault::NotConstant)) {
                self.path_not_constant(node);
            }
        } else if parameter.name == REQUEST_TIMEOUT
            && let Ok(value) = read
        {
            if let Some(report) = services::short_timeout(&value, node.at()) {
                self.results.diagnostics.emit(report);
            } else {
                // GEN-7l: a time-out a generic argument decides is judged
                // in the instance.
                self.defer_value_check(&value, node.view());
            }
        }
    }

    /// SVC-42: check a subscription argument's own type against its key place.
    pub(super) fn check_subscription_key(
        &mut self,
        id: Id,
        arguments: &[crate::hir::Argument],
        generics: &[Argument],
    ) {
        let program = self.env.program;
        if kind_of(program, id) != Some(InterfaceKind::Subscribe) {
            return;
        }
        let Some(signature) = signature_of(program, id) else {
            return;
        };
        let Some((argument, parameter)) = arguments.iter().find_map(|argument| {
            let parameter = signature.parameters.get(argument.parameter?)?;
            (!parameter.configuration).then_some((argument, parameter))
        }) else {
            return;
        };
        let map: Vec<_> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .zip(generics)
            .collect();
        let expected = crate::declared::substitute_within(&parameter.ty, &map);
        crate::key_types::check_key_value(
            program,
            &expected,
            &argument.value,
            "SVC-42",
            self.results.diagnostics,
        );
    }

    /// [`Typer::omitted_timeout`] for a call given `arguments`.
    pub(super) fn call_timeout(
        &mut self,
        (at, id): (Location, Id),
        arguments: &[crate::hir::Argument],
        generics: &[Argument],
    ) {
        let written = signature_of(self.env.program, id).is_some_and(|signature| {
            arguments
                .iter()
                .filter_map(|argument| signature.parameters.get(argument.parameter?))
                .any(|parameter| parameter.configuration && parameter.name == REQUEST_TIMEOUT)
        });
        if !written {
            self.omitted_timeout(at, id, generics);
        }
    }

    /// Holds the `timeout` the request `id` declares to more than zero
    /// where a call or a reference at `at` leaves it out, and `generics`
    /// are its generic arguments (SVC-7 item 4). One that is not, whatever
    /// they are, is reported where it is declared.
    pub(super) fn omitted_timeout(&mut self, at: Location, id: Id, generics: &[Argument]) {
        let program = self.env.program;
        if generics.is_empty() || kind_of(program, id) != Some(InterfaceKind::Request) {
            return;
        }
        let declaration = &program.modules[id.0].declarations[id.1];
        let Some(signature) = signature_of(program, id) else {
            return;
        };
        let Some((timeout, default)) = signature
            .parameters
            .iter()
            .find(|parameter| parameter.configuration && parameter.name == REQUEST_TIMEOUT)
            .and_then(|timeout| {
                Some((timeout, written_default_at(program, declaration, timeout)?))
            })
        else {
            return;
        };
        let read = |generics: &[Argument]| {
            self.instance_default_value(
                crate::values::part_equalities::compare_constants,
                default,
                &timeout.ty,
                (&signature.generics, generics),
            )
            .ok()
        };
        if read(&[]).is_some_and(|value| services::short_timeout(&value, at).is_some()) {
            return;
        }
        let Some(value) = read(generics) else {
            return;
        };
        let given = self.env.instance();
        let value = value.substituted(&|at| {
            given
                .iter()
                .find_map(|(declared, argument)| match argument {
                    Argument::Constant(given) if *declared == at => Some(given.value.clone()),
                    _ => None,
                })
        });
        if let Some(report) = services::short_timeout(&value, at) {
            self.results.diagnostics.emit(report);
        } else if self.left_to_instances(&value) {
            // GEN-7l: judged in each instance of this declaration.
            program.defer_body_to_instances(
                self.env.declaration.typing_owner(),
                crate::obligations::Entry::ValueCheck,
                at,
            );
        }
    }

    /// Reads the options of a function given with some in braces,
    /// `quotes{path: "venue.b"}`, an `interface_reference` (SVC-3a item
    /// 3): `Some(None)` where it writes none, and `None` where they
    /// reject, which is reported.
    pub(super) fn reference_options(
        &mut self,
        node: &SourceUse,
        name: &TokenSite,
        signature: &Signature,
        mesh: bool,
    ) -> Option<Option<Box<ServiceOptions>>> {
        let reported = self.results.diagnostics.len();
        let mut given: Vec<(String, Location)> = Vec::new();
        let mut options = ServiceOptions::default();
        // The options not given, listed once for the reports of this reference.
        let names = OnceCell::new();
        let names_of = || {
            let written: HashSet<String> = node
                .configuration()
                .map(|(option, _)| option.text.to_string())
                .collect();
            let options = signature
                .parameters
                .iter()
                .filter(|parameter| parameter.configuration && !written.contains(&parameter.name));
            among_names(
                format!("`{}`", name.text),
                "an option",
                options.map(|parameter| &parameter.name),
            )
        };
        for (option, value) in node.configuration() {
            let at = Location::new(self.env.file, option.span);
            let word = option.text.as_ref();
            let Some(parameter) = signature
                .parameters
                .iter()
                .find(|parameter| parameter.configuration && parameter.name == word)
            else {
                self.results.diagnostics.emit(
                    error(
                        Category::Name,
                        codes::ARGUMENT_UNKNOWN,
                        at,
                        format!("`{}` has no option `{word}`", name.text),
                        "EXPR-2",
                    )
                    .seeking(word, names.get_or_init(names_of).clone()),
                );
                continue;
            };
            if let Some((_, first)) = given.iter().find(|(earlier, _)| earlier == word) {
                self.results.diagnostics.emit(
                    error(
                        Category::Name,
                        codes::ARGUMENT_DUPLICATE,
                        at,
                        format!("the option `{word}` is given twice"),
                        "EXPR-2",
                    )
                    .with_related(*first, "first given here"),
                );
                continue;
            }
            given.push((word.to_string(), at));
            let read = self.read_source(&value, Some(&parameter.ty));
            let read = self.fit(read, &parameter.ty, &format!("the option `{word}`"));
            if self.category(&read) == ValueCategory::Connection {
                let report = reference_connection(&name.text, mesh, word, value.at());
                self.results.diagnostics.emit(report);
                continue;
            }
            if mesh && word != INTERFACE_PATH {
                options.mesh.push((word.to_string(), read));
                continue;
            }
            self.service_option(parameter, &read, &value);
            if word == INTERFACE_PATH {
                options.path = Some(self.settled_path(read, parameter, &value));
            } else {
                options.timeout = Some(read);
            }
        }
        (self.results.diagnostics.len() == reported)
            .then(|| (!given.is_empty()).then(|| Box::new(options)))
    }

    /// The `path` `read` from `node`, written out where it is known here.
    /// It is part of what the function is (SVC-3a item 3), so what tells
    /// two functions apart reads it with no evaluation. One that names a
    /// generic parameter is written out in each instance.
    fn settled_path(&mut self, mut read: Expr, parameter: &Parameter, node: &SourceUse) -> Expr {
        if let Ok(ConstantValue::Str(text)) = self.source_constant(node, Some(&parameter.ty)) {
            read.kind = ExprKind::Literal(Value::Str(text));
        }
        read
    }

    /// Reports `node`, given to a parameter that takes a function, where
    /// it names a channel or an adaptor (SVC-3a item 5, SVC-10 item 8),
    /// or writes options for what is no service (SVC-3a item 3). True
    /// where it does.
    pub(super) fn no_service_reference(&mut self, node: &SourceUse, name: &TokenSite) -> bool {
        let program = self.env.program;
        let Some((module, declarations)) = self.named_declarations(node) else {
            return false;
        };
        let kind_at = |index: usize| program.modules[module].declarations[index].kind;
        let mut kinds = declarations.iter().map(|&index| kind_at(index));
        if kinds.clone().any(|kind| kind == DeclarationKind::Mesh) {
            return false;
        }
        let (code, message, rule) = if kinds.clone().any(DeclarationKind::is_adaptor) {
            (
                codes::local::ADAPTOR_USE,
                format!(
                    "`{}` is an adaptor, and is given to no parameter",
                    name.text
                ),
                "SVC-10",
            )
        } else {
            match kinds.find_map(|kind| kind.interface()) {
                Some(InterfaceKind::Channel) => (
                    codes::local::SERVICE_REFERENCE,
                    format!("`{}` is a channel, and is given to no parameter", name.text),
                    "SVC-3a",
                ),
                None if node.configuration().next().is_some() => {
                    self.options_of_no_service(node, name);
                    return true;
                }
                _ => return false,
            }
        };
        self.results
            .diagnostics
            .emit(local_error(Category::Type, code, node.at(), message, rule));
        true
    }

    /// Reports the options `node` writes for `name`, a function that is no
    /// service (SVC-3a item 3).
    pub(super) fn options_of_no_service(&mut self, node: &SourceUse, name: &TokenSite) {
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::FUNCTION_ARGUMENT,
            node.at(),
            format!(
                "`{}` is neither a service nor a mesh, so it takes no options here",
                name.text
            ),
            "FN-17",
        ));
    }

    /// SVC-10 item 8: "An adaptor is no function. It is not called and is
    /// given to no parameter: only a `bind` names it." Reports a use of
    /// one at `at`; `how` says which.
    pub(super) fn adaptor_use(&mut self, name: &str, at: Location, declared: Location, how: &str) {
        self.results.diagnostics.emit(
            local_error(
                Category::Type,
                codes::local::ADAPTOR_USE,
                at,
                format!("`{name}` is an adaptor, and {how}: only a `bind` names it"),
                "SVC-10",
            )
            .with_related(declared, "adaptor declared here"),
        );
    }
}
