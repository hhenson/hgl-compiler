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
//! No target knowledge is here. An adaptor that calls or serves a channel,
//! or serves a `publish`, has no such form yet.

use hgl_analyser::hir::{
    Body, Callee, Expr, ExprKind, Local, LocalId, NodeMut, ServiceMember, Stmt, ValueCategory,
    remap_locals, walk_statement_nodes_mut,
};
use hgl_analyser::{
    Argument, InterfaceKind, LocalKind, Parameter, Program, Scalar, Signature, Type,
    interface_signature, interface_value, response_reply,
};
use hgl_diagnostics::Location;

use super::Id;
use crate::wire::unwritten_interface;

/// The types of an instance of an interface (SVC-9, SVC-42): what its
/// clients and what serves it are declared with.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ServiceTypes {
    /// The kind of the interface.
    pub kind: InterfaceKind,
    /// The value type of its parameter: the key of a `subscribe` or the
    /// request. `None` for a `feed`.
    pub value: Option<Type>,
    /// Its result, as declared: the `response` of a `request`.
    pub result: Type,
    /// The type of a reply to a `request`.
    pub reply: Option<Type>,
}

impl ServiceTypes {
    /// The types of `interface` with its generic arguments in place.
    /// `None` for a channel and a `publish`, and where analysis read no such
    /// interface.
    pub(super) fn of(
        program: &Program,
        interface: Id,
        generics: &[Argument],
        type_packs: &[hgl_analyser::hir::TypePackArgument],
    ) -> Option<Self> {
        let kind = program.modules[interface.0].declarations[interface.1]
            .kind
            .interface()
            .filter(|&kind| unwritten_interface(kind).is_none())?;
        let signature = interface_signature(program, interface, generics, type_packs)?;
        let result = signature.result.clone()?;
        Some(ServiceTypes {
            kind,
            value: interface_value(&signature).cloned(),
            reply: response_reply(program, &result).cloned(),
            result,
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
    /// The parameter that is `keys` or `requests`; `None` for a `feed`,
    /// which reads nothing of its clients.
    pub input: Option<LocalId>,
    /// The binding of what the body assigns.
    pub output: LocalId,
}

/// The body of an adaptor as a graph with no result.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct AdaptorBody {
    /// The adaptor's options, and then what each graph of it is given.
    pub signature: Signature,
    /// The body, which assigns no output and reads no member.
    pub body: Body,
    /// Each interface it serves, in the order of its `serves`.
    pub serves: Vec<ServedBody>,
}

/// A member an adaptor reads, and the parameter that is it.
type Member = ((Id, ServiceMember), LocalId, Type);

impl AdaptorBody {
    /// The body `body` of `adaptor`, whose signature is `signature`: those
    /// of an instance of it where it is generic, and `generics` are its
    /// arguments then. `None` where it serves a channel or a `publish`.
    pub fn of(
        program: &Program,
        adaptor: Id,
        generics: &[Argument],
        signature: &Signature,
        body: &Body,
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
                // `ServiceTypes::of` gives none for the last two.
                InterfaceKind::Feed | InterfaceKind::Channel | InterfaceKind::Publish => None,
            };
            let input = member.and_then(|member| {
                let ty = program.interface_member(
                    served.interface,
                    (&served.generics, &served.type_packs),
                    member,
                )?;
                let local = options + given.len();
                given.push((format!("{named}_{}", member.as_str()), ty.clone(), false));
                members.push(((served.interface, member), local, ty));
                Some(local)
            });
            serves.push((served, types, name, input));
        }
        let mut signature = signature.clone();
        let mut body = body.clone();
        // What is given stands after the options, so each other local moves.
        let slots: Vec<LocalId> = (0..body.locals.len())
            .map(|local| match local < options {
                true => local,
                false => local + given.len(),
            })
            .collect();
        remap_locals(&mut body.statements, &slots);
        for (position, (name, ty, constant)) in given.into_iter().enumerate() {
            signature
                .parameters
                .push(parameter(name.clone(), ty.clone(), constant, at));
            let category = match constant {
                true => ValueCategory::Value,
                false => ValueCategory::Connection,
            };
            body.locals.insert(
                options + position,
                Local {
                    name,
                    at,
                    kind: LocalKind::Parameter,
                    ty,
                    category,
                },
            );
        }
        read_parameters(&mut body.statements, &members);
        let serves = serves
            .into_iter()
            .map(|(served, types, name, input)| {
                let output = bind_output(program, &mut body, served.interface, &served)?;
                Some(ServedBody {
                    types,
                    name,
                    input,
                    output,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(AdaptorBody {
            signature,
            body,
            serves,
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

/// Makes the assignment of the output of `interface` a binding of `body`,
/// which it gives.
fn bind_output(
    program: &Program,
    body: &mut Body,
    interface: Id,
    served: &hgl_analyser::ServedInstance,
) -> Option<LocalId> {
    let ty = program.interface_output(interface, (&served.generics, &served.type_packs))?;
    let bound = body.locals.len();
    let assigned = body.statements.iter_mut().find(|statement| {
        matches!(statement, Stmt::Output { interface: assigned, .. } if *assigned == interface)
    })?;
    let Stmt::Output { value, at, .. } = assigned else {
        return None;
    };
    let at = *at;
    let value = value.clone();
    *assigned = Stmt::Declare {
        local: bound,
        value: Some(value),
    };
    body.locals.push(Local {
        name: program.modules[interface.0].declarations[interface.1]
            .name
            .clone(),
        at,
        kind: LocalKind::Let,
        ty,
        category: ValueCategory::Connection,
    });
    Some(bound)
}

/// Has each read of one of `members` in `statements` read its parameter.
fn read_parameters(statements: &mut [Stmt], members: &[Member]) {
    walk_statement_nodes_mut(statements, &mut |node| {
        let NodeMut::Expression(expression) = node else {
            return;
        };
        match &mut expression.kind {
            ExprKind::ServiceMember {
                interface, member, ..
            } => {
                let read = (*interface, *member);
                if let Some((_, local, _)) = members.iter().find(|(known, ..)| *known == read) {
                    expression.kind = ExprKind::Local(*local);
                    expression.category = ValueCategory::Connection;
                }
            }
            ExprKind::Call { callee, .. } => capture_members(callee, members),
            ExprKind::StaticCallable(callee) => capture_members(callee, members),
            _ => {}
        }
    });
}

/// Has the body of `callee`, where it is an anonymous function (FN-17),
/// capture each of `members` it reads: its table holds its inputs, then
/// its captures, and then its own locals.
fn capture_members(callee: &mut Callee, members: &[Member]) {
    let Callee::Anonymous(function) = callee else {
        return;
    };
    let mut captured = Vec::new();
    for (read, outer, ty) in members {
        if !reads_member(&function.body.statements, *read) {
            continue;
        }
        let place = function.template.parameters.len() + function.captures.len();
        let slots: Vec<LocalId> = (0..function.body.locals.len())
            .map(|local| local + usize::from(local >= place))
            .collect();
        remap_locals(&mut function.body.statements, &slots);
        function.body.locals.insert(
            place,
            Local {
                name: read.1.as_str().to_string(),
                at: function.at,
                kind: LocalKind::Parameter,
                ty: ty.clone(),
                category: ValueCategory::Connection,
            },
        );
        function.captures.push(*outer);
        captured.push((*read, place, ty.clone()));
    }
    if !captured.is_empty() {
        read_parameters(&mut function.body.statements, &captured);
    }
}

/// True where `statements` read the member `read`, at any depth.
fn reads_member(statements: &[Stmt], read: (Id, ServiceMember)) -> bool {
    let mut found = false;
    let inner = |callee: &Callee| match callee {
        Callee::Anonymous(function) => reads_member(&function.body.statements, read),
        _ => false,
    };
    hgl_analyser::hir::walk_statements(statements, &mut |value: &Expr| {
        found |= match &value.kind {
            ExprKind::ServiceMember {
                interface, member, ..
            } => (*interface, *member) == read,
            ExprKind::Call { callee, .. } => inner(callee),
            ExprKind::StaticCallable(callee) => inner(callee),
            _ => false,
        };
    });
    found
}
