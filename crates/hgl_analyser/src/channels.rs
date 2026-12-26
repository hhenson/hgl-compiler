//! Channels and native adaptors as they are declared (hgl-compiler#1996).
//!
//! ```text
//! checked types --[services::check]--> this module: what a `channel` and a
//!                                      `native adaptor` have of their own
//! adaptor body  --[called]-----------> the channels it calls, by name
//! ```
//!
//! An adaptor serves a channel as it does a service (SVC-1): `services`
//! checks what every interface has. This module holds the rest: a
//! channel's shape (SVC-14, SVC-15, SVC-48), the types it carries
//! (SVC-41), what a native adaptor serves and what its implementation
//! lists (SVC-30), and where the status of a served channel is assigned
//! (SVC-49). A call of a channel, and what is read through its name, is
//! `values::channels`'s.

use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location};

use crate::body::terms::{Head, Hook, Primitive};
use crate::body::walk::{own, written};
use crate::body::{BodyStore, OwnerBody, OwnerId, Slot, Term, Use};
use crate::forms::native_hooks;
use crate::ordinary::{Ask, never};
use crate::program::{Binding, Declaration, InterfaceKind, Module, Program, Served};
use crate::services::{Shape, kind_of, reported, sent, signature_of};
use crate::types::{Signature, Type};
use crate::{codes, error, local_error};

/// A declaration: its module and its place there.
type Id = (usize, usize);

/// The member through which an adaptor reads the state of a channel's
/// link and assigns it (SVC-17, SVC-49). No channel's parameter has the
/// name (SVC-48).
pub(crate) const STATUS: &str = "status";

// ---- A channel's declaration ----

impl Shape<'_> {
    /// The shape of a channel: SVC-14, SVC-15, SVC-48, and the types of
    /// SVC-41.
    pub(crate) fn channel(&mut self) {
        let name = &self.declaration.name;
        // SVC-14: "at most one input".
        for more in self.sent().skip(1) {
            let message = format!(
                "a `channel` has at most one parameter, and `{}` of `{name}` is one more",
                more.name
            );
            self.reject(more.at, message, "SVC-14");
        }
        self.plain();
        // SVC-48: `name.status` is the state of the link.
        for parameter in self.sent().filter(|parameter| parameter.name == STATUS) {
            let message = format!(
                "the parameter of a `channel` is not named `{STATUS}`: `{name}.{STATUS}` is the \
                 state of its link"
            );
            self.reject(parameter.at, message, "SVC-48");
        }
        // SVC-15: "It has no configuration parameter."
        let options = self.signature.parameters.iter();
        for option in options.filter(|option| option.configuration && !option.unwritten()) {
            let message = format!(
                "a `channel` declares no configuration parameter, and `{name}` declares `{}`",
                option.name
            );
            self.reject(option.at, message, "SVC-15");
        }
        if self.signature.reference {
            let at = self.body.root(Slot::Result).map(|result| self.at(result));
            let message = "the result of a `channel` is a type, and is not marked `ref`";
            self.reject(
                at.unwrap_or(self.declaration.at),
                message.to_string(),
                "SVC-14",
            );
        }
        self.carried();
    }

    /// SVC-41: "A channel that declares one of them, in a parameter or a
    /// result, whatever its generic arguments, rejects where it is
    /// declared."
    fn carried(&mut self) {
        let carried = carried(self.signature);
        for (part, ty, why) in faults(self.program, &carried, &types(self.signature)) {
            let at = match part {
                Carried::Sent => self.sent().next().map(|sent| self.sent_type_at(sent)),
                Carried::Received => self.body.root(Slot::Result).map(|result| self.at(result)),
            };
            let at = at.unwrap_or(self.declaration.at);
            if !reported(self.diagnostics, at) {
                let name = &self.declaration.name;
                let what = format!("the {} of `{name}`", part.as_str());
                self.diagnostics.emit(carried_report(at, &what, ty, why));
            }
        }
    }
}

// ---- The types a channel carries (SVC-41) ----

/// The two types a channel declares.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Carried {
    /// Its parameter's: what a call sends.
    Sent,
    /// Its result's: what arrives.
    Received,
}

impl Carried {
    fn as_str(self) -> &'static str {
        match self {
            Carried::Sent => "parameter",
            Carried::Received => "result",
        }
    }

    /// The type `signature` declares here, if it declares one.
    fn of(self, signature: &Signature) -> Option<&Type> {
        match self {
            Carried::Sent => sent(signature).map(|parameter| &parameter.ty),
            Carried::Received => signature.result.as_ref(),
        }
    }
}

/// What a channel carries: each type, and where.
type Carries<'t> = Vec<(Carried, &'t Type)>;

/// The types that the channel of `signature` carries.
fn carried(signature: &Signature) -> Carries<'_> {
    [Carried::Sent, Carried::Received]
        .into_iter()
        .filter_map(|part| Some((part, part.of(signature)?)))
        .collect()
}

/// The types among `carried` that a channel does not carry, and why:
/// "written with no `rolling_window` and no `signal` at any depth, the
/// argument of a `delta` aside (TYPE-12), and the parameter's is no `T?` of a
/// T that is no ordinary value type (TYPE-14)". None where only a generic
/// argument says.
///
/// A pack has one length in the whole channel (GEN-10), which has the types
/// `beside` too. So each type is asked for lengths that also suit those
/// before it, and is the one reported where none are left.
fn faults<'t>(
    program: &Program,
    carried: &[(Carried, &'t Type)],
    beside: &[&Type],
) -> Vec<(Carried, &'t Type, &'static str)> {
    let window = |part: &Type| matches!(part, Type::RollingWindow { .. });
    let signal = |part: &Type| matches!(part, Type::Signal);
    let mut held: Vec<(&Type, Ask<'_>)> = Vec::new();
    let mut faults = Vec::new();
    for &(part, ty) in carried {
        let mut asks = vec![
            (
                (ty, Ask::Without(&window)),
                "a `rolling_window` is published one value at a time, and is not sent",
            ),
            (
                (ty, Ask::Without(&signal)),
                "a `signal` holds nothing to send",
            ),
        ];
        if let (Carried::Sent, Type::Nullable(of)) = (part, ty) {
            asks.push((
                (of, Ask::Ordinary),
                "this `?` marks an argument that may be left out, and is part of no value",
            ));
        }
        let before = held.len();
        for (ask, why) in asks {
            held.push(ask);
            // Where those before it leave no lengths, it is judged alone. That
            // adds no other report: lengths that suit all of them suit it.
            if never(program, &held, beside) || (before > 0 && never(program, &held[before..], &[]))
            {
                // What no lengths give is not asked together with the rest.
                held.truncate(before);
                faults.push((part, ty, why));
                break;
            }
        }
    }
    faults
}

/// The types that the channel of `signature` declares.
fn types(signature: &Signature) -> Vec<&Type> {
    let parameters = signature.parameters.iter().map(|parameter| &parameter.ty);
    parameters.chain(&signature.result).collect()
}

/// The report of a type a channel does not carry, at `at`; `what` has it.
fn carried_report(at: Location, what: &str, ty: &Type, why: &str) -> Diagnostic {
    local_error(
        Category::Type,
        codes::local::CHANNEL_TYPE,
        at,
        format!("{what} is `{ty}`: {why}"),
        "SVC-41",
    )
}

/// The report at `at` of the types of the channel `id` as `project`
/// gives them, for the generic arguments of one instantiation: "this
/// rule asks the same of the type with the generic arguments in place".
/// `None` where nothing is wrong, or where the declaration rejects.
pub(crate) fn instance_fault(
    program: &Program,
    id: Id,
    at: Location,
    project: impl Fn(&Type) -> Option<Type>,
) -> Option<Diagnostic> {
    let signature = signature_of(program, id)?;
    let written = carried(signature);
    if !faults(program, &written, &types(signature)).is_empty() {
        return None;
    }
    let given: Vec<(Carried, Type)> = written
        .into_iter()
        .filter_map(|(part, ty)| Some((part, project(ty)?)))
        .collect();
    let types: Vec<&Type> = given.iter().map(|(_, ty)| ty).collect();
    let given: Carries<'_> = given.iter().map(|(part, ty)| (*part, ty)).collect();
    let (part, ty, why) = faults(program, &given, &types).into_iter().next()?;
    let name = &program.modules[id.0].declarations[id.1].name;
    let what = format!("the {} of this `{name}`", part.as_str());
    Some(carried_report(at, &what, ty, why))
}

// ---- The channels an adaptor calls ----

/// Each channel the body of an adaptor is written to call, with the name
/// it is called by, in the order of the body's terms. One called inside
/// an anonymous function, where no channel is called, is among them.
pub(crate) fn called(
    program: &Program,
    module: &Module,
    (owner, body): (OwnerId, &OwnerBody),
) -> Vec<(Id, Use)> {
    let roots = body
        .roots
        .iter()
        .filter(|(slot, _)| *slot == Slot::Body)
        .map(|(_, root)| *root);
    written(body, roots)
        .into_iter()
        .filter_map(|node| {
            let Term::Apply {
                head: Head::Callable(callee),
                ..
            } = body.term(node.term)
            else {
                return None;
            };
            let callee = own(body, *callee);
            let Some(Binding::Declarations {
                module: of,
                declarations,
            }) = module.binding_of(owner, callee)
            else {
                return None;
            };
            let channel = declarations
                .iter()
                .map(|&index| (*of, index))
                .find(|&id| kind_of(program, id) == Some(InterfaceKind::Channel))?;
            Some((channel, callee))
        })
        .collect()
}

// ---- Native adaptors (SVC-30) ----

/// SVC-30 item 1: "A native adaptor serves exactly one interface, a
/// channel."
pub(crate) fn native(
    program: &Program,
    declaration: &Declaration,
    served: &[Served],
    diagnostics: &mut Diagnostics,
) {
    let name = &declaration.name;
    let mut reject = |at: Location, message: String| {
        diagnostics.emit(local_error(
            Category::Type,
            codes::local::ADAPTOR_SERVES,
            at,
            message,
            "SVC-30",
        ));
    };
    for each in served {
        // One that names no interface is reported as an adaptor's is.
        if let Some(kind) = each.interface.and_then(|id| kind_of(program, id))
            && kind != InterfaceKind::Channel
        {
            reject(
                each.at,
                format!(
                    "`{}` is a `{}`, and a native adaptor serves a channel",
                    each.name,
                    kind.as_str()
                ),
            );
        }
    }
    if let Some(second) = served.get(1) {
        reject(
            second.at,
            format!(
                "a native adaptor serves one channel, and `{name}` serves `{}` too",
                second.name
            ),
        );
    }
}

/// SVC-30 item 3: what the implementation of a native adaptor lists.
pub(crate) fn implementation(
    program: &Program,
    store: &BodyStore,
    id: Id,
    diagnostics: &mut Diagnostics,
) {
    let unit = &program.modules[id.0];
    let part = &unit.declarations[id.1];
    let Some(owner) = part.owner else {
        return;
    };
    let file = part.at.file;
    let body = store.owner(owner);
    let name = &part.name;
    let own_report = |at: Location, message: String| {
        local_error(
            Category::Phase,
            codes::local::ADAPTOR_IMPLEMENTATION,
            at,
            message,
            "SVC-30",
        )
    };
    for at in injections(body, file) {
        diagnostics.emit(own_report(
            at,
            format!("the implementation of the native adaptor `{name}` injects nothing"),
        ));
    }
    let hooks = native_hooks(body);
    if hooks.is_empty() {
        diagnostics.emit(own_report(
            part.at,
            format!(
                "a body that lists no hook is a graph's, and is no implementation of the native \
                 adaptor `{name}`"
            ),
        ));
        return;
    }
    // Whether the channel has a parameter; `None` where what is served is
    // no channel, which is reported where the adaptor is declared or as a
    // head that repeats none (item 4).
    let sends = unit
        .served
        .get(id.1)
        .and_then(|served| served.first()?.interface)
        .filter(|&channel| kind_of(program, channel) == Some(InterfaceKind::Channel))
        .and_then(|channel| signature_of(program, channel))
        .map(|signature| sent(signature).is_some());
    for kind in [Hook::Start, Hook::When, Hook::Stop] {
        let mut listed = hooks
            .iter()
            .filter(|(hook, _)| *hook == kind)
            .map(|(_, word)| Location::new(file, word.span));
        let word = match kind {
            Hook::Start => "start",
            Hook::When => "when",
            Hook::Stop => "stop",
        };
        match (listed.next(), kind, sends) {
            (Some(first), Hook::When, Some(false)) => {
                diagnostics.emit(own_report(
                    first,
                    format!(
                        "`{name}` serves a channel with no parameter: nothing is sent on it, and \
                         it has no `when`"
                    ),
                ));
            }
            (Some(first), ..) => {
                for again in listed {
                    diagnostics.emit(
                        error(
                            Category::Phase,
                            codes::NATIVE_DUPLICATE_HOOK,
                            again,
                            format!("a second `{word}` hook"),
                            "SVC-30",
                        )
                        .with_related(first, "the first is here"),
                    );
                }
            }
            (None, Hook::When, Some(false) | None) => {}
            (None, ..) => {
                diagnostics.emit(own_report(
                    part.at,
                    format!("the implementation of the native adaptor `{name}` lists no `{word}`"),
                ));
            }
        }
    }
}

/// Where the contract body of an implementation injects.
fn injections(body: &OwnerBody, file: hgl_source::FileId) -> Vec<Location> {
    let Some(contract) = body.root(Slot::Contract) else {
        return Vec::new();
    };
    let Term::Region { steps, tail } = body.term(contract.term) else {
        return Vec::new();
    };
    steps
        .iter()
        .chain(tail)
        .map(|step| own(body, *step))
        .filter(|step| {
            matches!(
                body.term(step.term),
                Term::Apply {
                    head: Head::Primitive(Primitive::Capability),
                    ..
                }
            )
        })
        .map(|step| Location::new(file, body.origin(step.at).span))
        .collect()
}

// ---- The status of a served channel (SVC-49) ----

/// A statement `name.member = value` whose name is a channel's, in the
/// body of an adaptor.
pub(crate) struct StatusAssignment<'a> {
    /// The adaptor's name.
    pub(crate) adaptor: &'a str,
    /// The channel's name, as written.
    pub(crate) channel: &'a str,
    /// Where that name is written.
    pub(crate) at: Location,
    /// The member's name, and where it is written.
    pub(crate) member: (&'a str, Location),
    /// True where the adaptor serves the channel.
    pub(crate) served: bool,
    /// True for a compound assignment, `wire.status += x`.
    pub(crate) compound: bool,
    /// True where it is a statement of the adaptor's body itself.
    pub(crate) stands: bool,
    /// Where the same channel's status is assigned before it.
    pub(crate) first: Option<Location>,
}

impl StatusAssignment<'_> {
    /// What is wrong with it (SVC-49 items 2 and 5).
    pub(crate) fn fault(&self) -> Option<Diagnostic> {
        let Self {
            adaptor, channel, ..
        } = self;
        let (member, member_at) = self.member;
        let (at, message) = if !self.served {
            (
                self.at,
                format!("`{adaptor}` does not serve `{channel}`, and sets no `{member}` of it"),
            )
        } else if member != STATUS {
            (
                member_at,
                format!(
                    "an adaptor assigns the `{STATUS}` of a channel it serves, and `{member}` of \
                     `{channel}` is not assigned"
                ),
            )
        } else if self.compound {
            (
                self.at,
                format!(
                    "the status of `{channel}` is assigned whole, `{channel}.{STATUS} = ...`, and \
                     this is a compound assignment"
                ),
            )
        } else if !self.stands {
            (
                self.at,
                format!(
                    "the status of `{channel}` is assigned in the adaptor's body itself, and this \
                     is in a block inside it"
                ),
            )
        } else if self.first.is_some() {
            (
                self.at,
                format!("the status of `{channel}` is assigned twice"),
            )
        } else {
            return None;
        };
        let report = local_error(
            Category::Type,
            codes::local::ADAPTOR_STATUS,
            at,
            message,
            "SVC-49",
        );
        Some(match self.first.filter(|_| self.stands && self.served) {
            Some(first) => report.with_related(first, "first assigned here"),
            None => report,
        })
    }
}
