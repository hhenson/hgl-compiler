//! Services and adaptors: what an interface and an
//! adaptor are declared as.
//!
//! ```text
//! read types    --[services::settle]--> kinds of adaptors' parameters
//! checked types --[services::check]---> the chapter's declaration rules
//! ```
//!
//! An interface is a temporal function with no body to every pass that
//! reads calls (SVC-3, SVC-3a), and an adaptor a graph with no parameter.
//! This module holds what a function has no rule for: the shape of each
//! kind of interface (SVC-2, SVC-7), the types a key and a request may be
//! (SVC-42), those a `publish` takes (SVC-54), what a `serves` names
//! (SVC-10, SVC-35), and where an output is assigned (SVC-10, SVC-38).
//! The types of an output and of the members an adaptor reads are
//! `values::services`'s.
//!
//! What a channel and a native adaptor have of their own is
//! `channels`'s, and a `bind` is typed by `values::binds`.

use crate::key_types::UnstableFloats;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location};
use hgl_source::{FileId, Span};

use crate::body::terms::{CoreName, Head, Operand, Primitive, Role as InputRole};
use crate::body::walk::{own, written};
use crate::body::{BodyStore, OwnerBody, OwnerId, Slot, Term, TokenRole, Use};
use crate::constant::{Constants, Scope};
use crate::constant_terms::{Form, generic_forms};
use crate::declared::{agree_as_read, lone_parameter, substitute_within};
use crate::key_types;
use crate::pack_types::PackTypes;
use crate::program::{
    Binding, Declaration, DeclarationKind, INTERFACE_PATH, InterfaceKind, Module, Program,
    REQUEST_TIMEOUT, Served,
};
use crate::types::{
    Argument, ConstantValue, Detail, GenericKind, GenericParameter, NamedKind, Parameter, Scalar,
    Signature, Type,
};
use crate::{codes, error, local_error};

/// A declaration: its module and its place there.
type Id = (usize, usize);

/// The type of core's opaque `name`, `requestor_id` or `request_id`
/// (SVC-9 item 5, core's CSVC-6), or of its enum `channel_status`
/// (SVC-17, core's CSVC-4).
pub(crate) fn core_type(program: &Program, name: &str) -> Type {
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

/// The signature of the declaration `id`, when it is callable.
pub(crate) fn signature_of(program: &Program, (module, declaration): Id) -> Option<&Signature> {
    match program.modules.get(module)?.details.get(declaration)? {
        Detail::Callable(signature) => Some(signature),
        _ => None,
    }
}

/// The kind of interface the declaration `id` is, if it is one.
pub(crate) fn kind_of(program: &Program, (module, declaration): Id) -> Option<InterfaceKind> {
    program.modules[module].declarations[declaration]
        .kind
        .interface()
}

/// The parameter an interface writes in parentheses, its first.
pub(crate) fn sent(signature: &Signature) -> Option<&Parameter> {
    signature
        .parameters
        .iter()
        .find(|parameter| !parameter.configuration)
}

/// The value type of a key or a request of type `ty`: V of `atomic<V>`,
/// and a type that is its own atomic itself (SVC-42 item 1).
pub(crate) fn value_type(ty: &Type) -> &Type {
    match ty {
        Type::Atomic(value) => value,
        other => other,
    }
}

/// The `Req` and `Resp` of core's `response<Req, Resp>` (CSVC-7).
pub(crate) fn response<'t>(program: &Program, ty: &'t Type) -> Option<(&'t Type, &'t Type)> {
    let Type::Named {
        module,
        declaration,
        arguments,
        kind: NamedKind::Struct,
        ..
    } = ty
    else {
        return None;
    };
    let core = Some(*module) == program.core()
        && program.modules[*module].declarations[*declaration].name == "response";
    match arguments.as_slice() {
        [Argument::Type(request), Argument::Type(reply)] if core => Some((request, reply)),
        _ => None,
    }
}

// ---- The types of an adaptor's generic parameters (SVC-35) ----

/// The type `given`'s interface has for its value parameter `place`,
/// with the arguments `given` writes in place: the interface's `T` in
/// `const n: T` is what the `serves` gives T (SVC-35 item 1).
pub(crate) fn served_value_type(program: &Program, given: &Served, place: usize) -> Option<Type> {
    let signature = signature_of(program, given.interface?)?;
    let ty = generic_value_type(program, signature, place)?;
    let map: Vec<(Location, &Argument)> = signature
        .generics
        .iter()
        .map(|generic| generic.at)
        .zip(given.arguments.iter().map(|(_, argument)| argument))
        .collect();
    Some(substitute_within(&ty, &map))
}

/// Gives each generic parameter an adaptor writes with no type the type
/// of the interface's parameter it is written for (SVC-35 item 1). Its
/// kind was settled as its `serves` was read.
pub(crate) fn settle(program: &mut Program) {
    let mut settled: Vec<(Id, usize, Type)> = Vec::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for (index, served) in unit.served.iter().enumerate() {
            let Some(Detail::Callable(signature)) = unit.details.get(index) else {
                continue;
            };
            for (place, generic) in signature.generics.iter().enumerate() {
                if !matches!(&generic.kind, GenericKind::Value(Type::Unknown)) {
                    continue;
                }
                let given = served.iter().find_map(|served| {
                    let at = served
                        .arguments
                        .iter()
                        .position(|(_, argument)| lone_parameter(argument) == Some(generic.at))?;
                    served_value_type(program, served, at)
                });
                if let Some(ty) = given {
                    settled.push(((module, index), place, ty));
                }
            }
        }
    }
    for ((module, index), place, ty) in settled {
        program.type_generic((module, index), place, ty);
    }
}

/// The type of value parameter `place` of the callable: the one
/// it writes, or the one its places in the signature give it (GEN-13a,
/// SVC-35 item 1). `None` where a call's argument gives it (item 2), and for a
/// parameter that is no value.
fn generic_value_type(program: &Program, signature: &Signature, place: usize) -> Option<Type> {
    let generic = signature.generics.get(place)?;
    match &generic.kind {
        GenericKind::Value(Type::Unknown | Type::Hole) => {}
        GenericKind::Value(ty) => return Some(ty.clone()),
        _ => return None,
    }
    if generic.inferred_list_size {
        return Some(Type::Scalar(Scalar::I64));
    }
    signature_placed_value_types(program, signature, generic.at, true)
        .into_iter()
        .next()
}

/// GEN-13a: a callable's signature can give a bare value parameter
/// its type through a struct argument.
pub(crate) fn callable_value_pattern(
    program: &Program,
    signature: &Signature,
    index: usize,
) -> Option<Type> {
    callable_value_patterns(program, signature, index)
        .into_iter()
        .next()
}

/// Whether this pattern was inferred from a struct placement.
pub(crate) fn inferred_value_place(signature: &Signature, index: usize, pattern: &Type) -> bool {
    !pattern.is_unresolved() && signature.generics[index].kind == GenericKind::Value(Type::Unknown)
}

/// GEN-13a: whether the parameter at `index` is written with no type and no
/// struct placement gives it one. Nothing was reported of it then: a
/// call's argument says what it is a value of (GEN-13b).
pub(crate) fn typed_by_argument(program: &Program, signature: &Signature, index: usize) -> bool {
    let at = signature.generics[index].at;
    let mut declarations = program.modules.iter().flat_map(|unit| {
        unit.declarations
            .iter()
            .filter(|declared| unit.files[declared.file].file == at.file)
    });
    let unmarked = declarations.any(|declared| {
        let body = (declared.owner).and_then(|owner| program.body_tree.owners.get(owner.index()));
        body.is_some_and(|body| {
            generic_forms(body)
                .iter()
                .any(|(_, name, form)| name.span == at.span && matches!(form, Form::Plain))
        })
    });
    unmarked && signature_placed_value_types(program, signature, at, true).is_empty()
}

/// GEN-13a: every struct placement of an unmarked value parameter constrains it.
pub(crate) fn callable_value_patterns(
    program: &Program,
    signature: &Signature,
    index: usize,
) -> Vec<Type> {
    let generic = &signature.generics[index];
    match &generic.kind {
        GenericKind::Value(Type::Unknown | Type::Hole) => {
            let mut types = signature_placed_value_types(program, signature, generic.at, false);
            if types.is_empty() {
                types.push(Type::Unknown);
            }
            types
        }
        GenericKind::Value(ty) => vec![ty.clone()],
        _ => Vec::new(),
    }
}

/// GEN-13a: the type a generic struct in the callable's signature gives
/// the value parameter declared at `at`.
fn signature_placed_value_types(
    program: &Program,
    signature: &Signature,
    at: Location,
    first_only: bool,
) -> Vec<Type> {
    let mut types = signature
        .parameters
        .iter()
        .map(|parameter| &parameter.ty)
        .chain(&signature.result);
    PlacementLookup {
        program,
        first_only,
        cache: RefCell::new(HashMap::new()),
        active: RefCell::new(Vec::new()),
    }
    .placed_types(&mut types, at)
}

/// Caches declaration-local results before substituting application arguments.
struct PlacementLookup<'a> {
    program: &'a Program,
    first_only: bool,
    cache: RefCell<HashMap<Location, Vec<PlacementResult>>>,
    active: RefCell<Vec<PlacementFrame>>,
}

#[derive(Default)]
struct PlacementTrace {
    visited: HashSet<Location>,
    blocked: HashSet<Location>,
}

struct PlacementFrame {
    at: Location,
    trace: PlacementTrace,
}

struct PlacementResult {
    types: Vec<Type>,
    trace: PlacementTrace,
}

impl PlacementLookup<'_> {
    /// Reuse a result if the current path blocks the same lookups.
    /// Ancestors the original search never reached cannot affect it.
    fn struct_placements(&self, types: &mut dyn Iterator<Item = &Type>, at: Location) -> Vec<Type> {
        let mut active = self.active.borrow_mut();
        if active.iter().any(|frame| frame.at == at) {
            if let Some(parent) = active.last_mut() {
                parent.trace.blocked.insert(at);
            }
            return Vec::new();
        }
        if let Some(result) = self.cache.borrow().get(&at).and_then(|results| {
            results.iter().find(|result| {
                active
                    .iter()
                    .all(|frame| !result.trace.visited.contains(&frame.at))
                    && result
                        .trace
                        .blocked
                        .iter()
                        .all(|blocked| active.iter().any(|frame| frame.at == *blocked))
            })
        }) {
            if let Some(parent) = active.last_mut() {
                parent.trace.merge(&result.trace);
            }
            return result.types.clone();
        }
        active.push(PlacementFrame {
            at,
            trace: PlacementTrace::default(),
        });
        drop(active);
        let types = self.placed_types(types, at);
        let mut active = self.active.borrow_mut();
        let mut trace = active.pop().expect("the current placement frame").trace;
        trace.visited.insert(at);
        trace.blocked.remove(&at);
        if let Some(parent) = active.last_mut() {
            parent.trace.merge(&trace);
        }
        self.cache
            .borrow_mut()
            .entry(at)
            .or_default()
            .push(PlacementResult {
                types: types.clone(),
                trace,
            });
        types
    }

    /// SVC-35 and GEN-13a: look up struct slots that receive this value,
    /// including ones nested in an input, a result or another struct.
    fn placed_types(&self, types: &mut dyn Iterator<Item = &Type>, at: Location) -> Vec<Type> {
        // The type walk takes a shared closure.
        let found = RefCell::new(Vec::new());
        let placed = |part: &Type| {
            let Type::Named {
                module,
                declaration,
                arguments,
                kind: NamedKind::Struct,
                ..
            } = part
            else {
                return false;
            };
            let Some(Detail::Struct(read)) =
                self.program.modules[*module].details.get(*declaration)
            else {
                return false;
            };
            for (generic, argument) in read.generics.iter().zip(arguments) {
                if lone_parameter(argument) != Some(at) {
                    continue;
                }
                let types = match &generic.kind {
                    _ if generic.inferred_list_size => vec![Type::Scalar(Scalar::I64)],
                    GenericKind::Value(Type::Unknown | Type::Hole) => {
                        let fields = read.fields.iter().filter_map(|field| field.ty.as_ref());
                        self.struct_placements(&mut fields.chain(&read.parents), generic.at)
                    }
                    GenericKind::Value(ty) => vec![ty.clone()],
                    _ => Vec::new(),
                };
                if types.is_empty() {
                    continue;
                }
                let map: Vec<_> = read
                    .generics
                    .iter()
                    .map(|generic| generic.at)
                    .zip(arguments)
                    .collect();
                let mut found = found.borrow_mut();
                for ty in types {
                    let ty = substitute_within(&ty, &map);
                    if !found.contains(&ty) {
                        found.push(ty);
                    }
                }
                if self.first_only {
                    return true;
                }
            }
            false
        };
        for ty in types {
            if ty.any_part(&placed, &|_| false) {
                break;
            }
        }
        found.into_inner()
    }
}

impl PlacementTrace {
    fn merge(&mut self, child: &Self) {
        self.visited.extend(&child.visited);
        self.blocked.extend(&child.blocked);
    }
}

// ---- The declarations ----

/// Checks every interface and adaptor the program declares, and each
/// assignment to an interface's name.
pub(crate) fn check(program: &Program, store: &BodyStore, diagnostics: &mut Diagnostics) {
    for (module, unit) in program.modules.iter().enumerate() {
        for (index, declaration) in unit.declarations.iter().enumerate() {
            match declaration.kind {
                // MESH-1 borrows the subscribe key rules, without becoming bindable.
                DeclarationKind::Mesh => {
                    interface(
                        program,
                        store,
                        (module, index),
                        InterfaceKind::Subscribe,
                        diagnostics,
                    );
                }
                DeclarationKind::Interface(kind) => {
                    interface(program, store, (module, index), kind, diagnostics);
                }
                DeclarationKind::Adaptor | DeclarationKind::NativeAdaptor => {
                    adaptor(program, store, (module, index), diagnostics);
                    continue;
                }
                DeclarationKind::NativeAdaptorImplementation => {
                    crate::channels::implementation(program, store, (module, index), diagnostics);
                    continue;
                }
                _ => {}
            }
            if let Some(owner) = declaration.owner {
                stray_outputs(program, store, unit, (owner, declaration.file), diagnostics);
            }
        }
        for (owner, file) in unit
            .tests
            .iter()
            .map(|test| (test.owner, test.file))
            .chain(unit.store.iter().map(|store| (store.owner, store.file)))
        {
            stray_outputs(program, store, unit, (owner, file), diagnostics);
        }
    }
}

/// The shape of an interface (SVC-2 items 1 to 5 and 8, SVC-7 item 4,
/// SVC-3 item 1) and the type of its parameter (SVC-42, SVC-54).
fn interface(
    program: &Program,
    store: &BodyStore,
    id: Id,
    kind: InterfaceKind,
    diagnostics: &mut Diagnostics,
) {
    let declaration = &program.modules[id.0].declarations[id.1];
    let (Some(signature), Some(owner)) = (signature_of(program, id), declaration.owner) else {
        return;
    };
    let body = store.owner(owner);
    if body.declaration.unread_shape {
        return;
    }
    let mut shape = Shape {
        program,
        body,
        owner,
        declaration,
        signature,
        kind,
        diagnostics,
    };
    if kind == InterfaceKind::Channel {
        shape.channel();
        return;
    }
    shape.parameters();
    if declaration.kind == DeclarationKind::Mesh {
        shape.mesh();
        shape.parameter_type();
        return;
    }
    shape.options();
    shape.result();
    shape.timeout_default();
    shape.parameter_type();
}

/// One interface whose shape is being checked.
pub(crate) struct Shape<'a> {
    pub(crate) program: &'a Program,
    pub(crate) body: &'a OwnerBody,
    owner: OwnerId,
    pub(crate) declaration: &'a Declaration,
    pub(crate) signature: &'a Signature,
    kind: InterfaceKind,
    pub(crate) diagnostics: &'a mut Diagnostics,
}

impl<'a> Shape<'a> {
    /// Reports a form the kind does not have, at `at`.
    pub(crate) fn reject(&mut self, at: Location, message: String, rule: &'static str) {
        if !self.diagnostics.rejected_within(at) {
            self.diagnostics.emit(local_error(
                Category::Type,
                codes::local::INTERFACE_FORM,
                at,
                message,
                rule,
            ));
        }
    }

    /// The parameters written in parentheses.
    pub(crate) fn sent(&self) -> impl Iterator<Item = &'a Parameter> + use<'a> {
        self.signature
            .parameters
            .iter()
            .filter(|parameter| !parameter.configuration)
    }

    /// Where `written` is, in the interface's file.
    pub(crate) fn at(&self, written: Use) -> Location {
        Location::new(self.declaration.at.file, self.body.origin(written.at).span)
    }

    /// MESH-1, MESH-9: only the key has the shape of a subscription.
    fn mesh(&mut self) {
        for option in &self.signature.parameters {
            if option.configuration && option.name == INTERFACE_PATH && !option.unwritten() {
                self.reject(
                    option.at,
                    "a mesh already has the option `path`".to_string(),
                    "MESH-9",
                );
            }
        }
        let result = self.signature.result.as_ref();
        if matches!(result, Some(Type::Result { error, .. }) if **error == Type::Error)
            && !self.signature.reference
        {
            return;
        }
        let at = self
            .body
            .root(Slot::Result)
            .map_or(self.declaration.at, |ty| self.at(ty));
        if !self.diagnostics.rejected_within(at) {
            self.diagnostics.emit(error(
                Category::Type,
                codes::MESH_RESULT,
                at,
                format!(
                    "mesh `{}` must give `result<T, error>` with the standard error type",
                    self.declaration.name
                ),
                "MESH-1",
            ));
        }
    }

    /// MESH-1 borrows the form of a subscribe key, including its diagnostics.
    fn parameter_form(&self) -> (&'static str, &'static str) {
        if self.declaration.kind == DeclarationKind::Mesh {
            ("mesh", "MESH-1")
        } else {
            (self.kind.as_str(), "SVC-2")
        }
    }

    /// SVC-2 items 1 to 3 and 8: how many parameters the kind has, each a
    /// plain one.
    fn parameters(&mut self) {
        let name = &self.declaration.name;
        let (word, rule) = self.parameter_form();
        let mut sent = self.sent();
        let (first, second) = (sent.next(), sent.next());
        if self.kind == InterfaceKind::Feed {
            if let Some(first) = first {
                let message = format!(
                    "a `feed` has no parameter, and `{name}` declares `{}`",
                    first.name
                );
                self.reject(first.at, message, rule);
            }
            return;
        }
        if first.is_none() {
            let message = format!("a `{word}` has one parameter, and `{name}` declares none");
            self.reject(self.declaration.at, message, rule);
        }
        if let Some(second) = second {
            let message = format!(
                "a `{word}` has one parameter, and `{}` is one more",
                second.name
            );
            self.reject(second.at, message, rule);
        }
        self.plain();
    }

    /// SVC-2 item 5: "The parameter in parentheses is a plain one".
    pub(crate) fn plain(&mut self) {
        let (word, rule) = self.parameter_form();
        for parameter in self.sent() {
            let marked = if parameter.constant {
                "is marked `const`"
            } else if parameter.var {
                "is marked `var`"
            } else if parameter.reference {
                "is marked `ref`"
            } else if parameter.pack.is_some() {
                "is a pack"
            } else if parameter.has_default {
                "has a default"
            } else if matches!(parameter.ty, Type::Function(_)) {
                "takes a function"
            } else {
                continue;
            };
            let message = format!(
                "the parameter of a `{word}` is a plain one, and `{}` {marked}",
                parameter.name
            );
            self.reject(parameter.at, message, rule);
        }
    }

    /// The `timeout` a `request` declares (SVC-7 item 4).
    fn timeout(&self) -> Option<&'a Parameter> {
        self.signature.parameters.iter().find(|parameter| {
            self.kind == InterfaceKind::Request
                && parameter.configuration
                && parameter.name == REQUEST_TIMEOUT
        })
    }

    /// SVC-2 item 5, SVC-3 item 1 and SVC-7 item 4: a `request` declares
    /// its `timeout`, and no kind another option.
    fn options(&mut self) {
        let name = &self.declaration.name;
        let word = self.kind.as_str();
        let timeout = self.timeout();
        let written = self
            .signature
            .parameters
            .iter()
            .filter(|parameter| parameter.configuration && !parameter.unwritten());
        for option in written {
            if option.name == INTERFACE_PATH {
                let message = "every interface has the option `path`, and none declares it";
                self.reject(option.at, message.to_string(), "SVC-3");
            } else if timeout.is_none_or(|timeout| timeout.at != option.at) {
                let but = if self.kind == InterfaceKind::Request {
                    " but `timeout`"
                } else {
                    ""
                };
                let message = format!(
                    "a `{word}` declares no configuration parameter{but}, and `{name}` declares \
                     `{}`",
                    option.name
                );
                self.reject(option.at, message, "SVC-2");
            }
        }
        if self.kind != InterfaceKind::Request {
            return;
        }
        let (at, message) = match timeout {
            None => (
                self.declaration.at,
                format!(
                    "a `request` declares the configuration parameter `timeout: duration`, and \
                     `{name}` declares none"
                ),
            ),
            Some(timeout)
                if !matches!(
                    timeout.ty,
                    Type::Scalar(Scalar::Duration) | Type::Unknown | Type::Hole
                ) =>
            {
                (
                    timeout.at,
                    format!(
                        "the `timeout` of a `request` is a `duration`, and this is `{}`",
                        timeout.ty
                    ),
                )
            }
            Some(timeout) if !timeout.has_default => (
                timeout.at,
                format!(
                    "the `timeout` of a `request` has a default, and that of `{name}` has none"
                ),
            ),
            Some(_) => return,
        };
        self.reject(at, message, "SVC-7");
    }

    /// SVC-2 items 1 to 3: each kind has a result type, and a `request`
    /// the type `response<Req, Resp>` with Req its parameter's. Item 8: a
    /// `publish` has none.
    fn result(&mut self) {
        let name = &self.declaration.name;
        let word = self.kind.as_str();
        let written = self.body.root(Slot::Result).map(|result| self.at(result));
        if self.kind == InterfaceKind::Publish {
            if let Some(at) = written {
                let message = format!("a `publish` has no result type, and `{name}` writes one");
                self.reject(at, message, "SVC-2");
            }
            return;
        }
        let (Some(result), Some(at)) = (&self.signature.result, written) else {
            let message = format!("a `{word}` has a result type, and `{name}` writes none");
            self.reject(self.declaration.at, message, "SVC-2");
            return;
        };
        if self.signature.reference {
            let message = format!("the result of a `{word}` is a type, and is not marked `ref`");
            self.reject(at, message, "SVC-2");
            return;
        }
        if self.kind != InterfaceKind::Request {
            return;
        }
        let sent = self.sent().next().map(|parameter| &parameter.ty);
        // A part that is not read is reported where it is written, and
        // may be any; the rest is compared.
        let fits = match response(self.program, result) {
            Some((request, _)) => sent.is_none_or(|sent| agree_as_read(request, sent)),
            None => *result == Type::Unknown,
        };
        if !fits {
            let wanted = sent.map_or("Req".to_string(), ToString::to_string);
            let message = format!(
                "the result of `{name}` is `{result}`, and a `request` gives \
                 `response<{wanted}, Resp>`"
            );
            self.reject(at, message, "SVC-2");
        }
    }

    /// SVC-7 item 4: "A `timeout` of zero or less rejects: a declared
    /// default where it is declared".
    fn timeout_default(&mut self) {
        let Some(timeout) = self.timeout() else {
            return;
        };
        let binders = &self.body.declaration.configuration;
        let written = binders.iter().find(|binder| {
            let name = binder.name.as_ref();
            name.is_some_and(|name| name.span == timeout.at.span)
        });
        let Some(default) = written.and_then(|binder| binder.default) else {
            return;
        };
        let constants = Constants::default();
        let scope = Scope {
            program: self.program,
            file: self.declaration.at.file,
            parameter: &|_| None,
            arguments: &[],
            type_packs: &[],
            present: &[],
            constants: &constants,
        };
        let at = self.at(default);
        let duration = Type::Scalar(Scalar::Duration);
        // UNIT-8, SVC-7: follow value functions even when no client
        // ever uses this default.
        if let Ok(read) = crate::constant::computed((self.owner, default), Some(&duration), &scope)
            && let Ok(value) = crate::constant::fit(read, Some(&duration), self.program)
            && !self.diagnostics.rejected_within(at)
            && let Some(report) = short_timeout(&value, at)
        {
            self.diagnostics.emit(report);
        }
    }

    /// Where the type of `parameter`, the one in parentheses, is written.
    pub(crate) fn sent_type_at(&self, parameter: &Parameter) -> Location {
        let binder = self.body.declaration.parameters.first();
        binder
            .and_then(|binder| binder.annotation)
            .map_or(parameter.at, |ty| self.at(ty))
    }

    /// SVC-42 item 4, SVC-54 item 4. A type that is written with a generic
    /// parameter is tested again for each instantiation.
    fn parameter_type(&mut self) {
        let mut sent = self.sent();
        let (Some(parameter), None) = (sent.next(), sent.next()) else {
            return;
        };
        if self.kind == InterfaceKind::Feed || parameter.pack.is_some() {
            return;
        }
        let at = self.sent_type_at(parameter);
        let Some(fault) = parameter_fault(self.program, self.kind, &parameter.ty) else {
            return;
        };
        if !self.diagnostics.rejected_within(at) {
            let at = if self.kind == InterfaceKind::Subscribe
                && matches!(
                    fault.code,
                    Some(codes::KEY_FORM | codes::KEY_UNSTABLE | codes::MEMBER_UNKNOWN)
                )
                && let Some(annotation) = self
                    .body
                    .declaration
                    .parameters
                    .first()
                    .and_then(|binder| binder.annotation)
            {
                key_types::subscription_location(
                    self.program,
                    crate::body::TermKey::new(self.owner, annotation.term),
                    at,
                    value_type(&parameter.ty),
                )
            } else {
                at
            };
            let what = format!("the parameter of `{}`", self.declaration.name);
            self.diagnostics.emit(fault.report(at, &what));
        }
    }
}

/// The report of a time-out `value` that is not more than zero (SVC-7
/// item 4); `None` for any other value.
pub(crate) fn short_timeout(value: &ConstantValue, at: Location) -> Option<Diagnostic> {
    matches!(value, ConstantValue::Duration(length) if *length <= 0).then(|| {
        local_error(
            Category::Type,
            codes::local::SERVICE_TIMEOUT,
            at,
            "a `timeout` is more than zero".to_string(),
            "SVC-7",
        )
    })
}

// ---- The type of a key, a request and what is published (SVC-42, SVC-54) ----

/// Why a type is no key's, no request's or no `publish`'s.
pub(crate) struct ParameterFault {
    /// The catalogued code a set of the key has; `None` for the local one.
    code: Option<&'static str>,
    ty: Type,
    /// What is wrong; `None` where the type is too large to say (GEN-13).
    why: Option<&'static str>,
    /// The rule that gives the types the parameter may be.
    rule: &'static str,
}

impl ParameterFault {
    /// The fault reported at `at`; `what` is what has the type.
    pub(crate) fn report(&self, at: Location, what: &str) -> Diagnostic {
        let Some(why) = self.why else {
            return key_types::storage_limit(at);
        };
        let message = format!("{what} is `{}`: {why}", self.ty);
        match self.code {
            Some(codes::MEMBER_UNKNOWN) => error(
                Category::Name,
                codes::MEMBER_UNKNOWN,
                at,
                message,
                "TYPE-25",
            ),
            Some(code) => error(Category::Type, code, at, message, self.rule),
            None => local_error(
                Category::Type,
                codes::local::INTERFACE_PARAMETER,
                at,
                message,
                self.rule,
            ),
        }
    }
}

/// What is wrong with `ty` as what a client publishes: "any type that is
/// written with no `signal` at any depth, the argument of a `delta` aside
/// (TYPE-12), and it has no `?`" (SVC-54). `None` where nothing is, and
/// where only a generic argument says (item 4).
fn published_fault(ty: &Type) -> Option<ParameterFault> {
    let why = match ty {
        // A function is the declaration's to report (SVC-2 item 5).
        Type::Function(_) => return None,
        Type::Nullable(_) => "a client always gives a stream, and it takes no `?`",
        _ if ty.any_part_within(&|part| matches!(part, Type::Signal), &|_| false, &|part| {
            !matches!(part, Type::Delta(_))
        }) =>
        {
            "a `signal` holds nothing to publish"
        }
        _ => return None,
    };
    Some(ParameterFault {
        code: None,
        ty: ty.clone(),
        why: Some(why),
        rule: "SVC-54",
    })
}

/// What is wrong with `ty` as the key of a `subscribe`, the parameter of
/// a `request` (SVC-42 items 1 to 4) or that of a `publish` (SVC-54).
/// `None` where nothing is, and where only a generic argument says (SVC-42
/// item 5).
pub(crate) fn parameter_fault(
    program: &Program,
    kind: InterfaceKind,
    ty: &Type,
) -> Option<ParameterFault> {
    if kind == InterfaceKind::Publish {
        return published_fault(ty);
    }
    let key = kind == InterfaceKind::Subscribe;
    let fault = |code: Option<&'static str>, why: &'static str| {
        Some(ParameterFault {
            code: code.filter(|_| key),
            ty: ty.clone(),
            why: Some(why),
            rule: "SVC-42",
        })
    };
    let value = value_type(ty);
    // TYPE-12: "the argument of `delta` [is] any type".
    let not_ordinary = value.any_part_within(
        &|part| {
            matches!(
                part,
                Type::RollingWindow { .. } | Type::Atomic(_) | Type::Signal | Type::Endpoint(_)
            )
        },
        &|_| false,
        &|part| !matches!(part, Type::Delta(_)),
    );
    // A type with no children is its own atomic (TYPE-9).
    let composite = !matches!(ty, Type::Atomic(_))
        && matches!(Type::atomic(ty.without_key_parts()), Type::Atomic(_));
    match ty {
        // A function is the declaration's to report (SVC-2 item 5).
        Type::Unknown
        | Type::Hole
        | Type::Parameter { .. }
        | Type::PackMember { .. }
        | Type::Function(_) => {
            return None;
        }
        // `atomic<Pair>?`: the `?` is on no value type.
        Type::Nullable(inner) if matches!(**inner, Type::Atomic(_)) => {
            return fault(None, "it takes no `?`");
        }
        _ if not_ordinary => {
            return fault(
                Some(codes::TYPE_NOT_ORDINARY),
                "it is one atomic argument, of an ordinary value type",
            );
        }
        _ => {}
    }
    if matches!(value, Type::Nullable(_)) {
        return fault(
            Some(codes::NULLABLE_KEY),
            "it is never null and takes no `?`",
        );
    }
    if composite {
        // TYPE-16: a delta "stays as written until T is known", and only
        // then is it atomic or not.
        if matches!(ty, Type::Delta(_)) {
            return None;
        }
        return fault(None, "it is one atomic argument: write `atomic<...>`");
    }
    if !key {
        return None;
    }
    if let Some(code) = key_types::subscription_form(program, value) {
        return fault(
            Some(code),
            "select distinct fields of the subscription key's struct",
        );
    }
    match program.holds_unstable_float(value) {
        Ok(false) => None,
        Ok(true) => fault(
            Some(codes::KEY_UNSTABLE),
            "a key holds no `f64`, whose equality is no key's",
        ),
        Err(_) => Some(ParameterFault {
            code: None,
            ty: ty.clone(),
            why: None,
            rule: "SVC-42",
        }),
    }
}

/// Tests the parameter of the interface `callee` with the generic
/// arguments a call or a `serves` at `at` gives it (SVC-42 item 5, SVC-54
/// item 4).
pub(crate) fn instance_parameter(
    program: &Program,
    (at, callee): (Location, Id),
    (own, given): (&[Location], &[Argument]),
    type_packs: &[crate::hir::TypePackArgument],
    diagnostics: &mut Diagnostics,
) {
    let Some(signature) = signature_of(program, callee) else {
        return;
    };
    if signature.generics.is_empty() {
        return;
    }
    let map: Vec<(Location, &Argument)> = own.iter().copied().zip(given).collect();
    let packs = PackTypes::new(&signature.generics, type_packs);
    if let Some(report) = projected_fault(program, callee, at, |ty| packs.project(ty, &map).ok()) {
        diagnostics.emit(report);
    }
}

/// MESH-1, SVC-42: projected keys use the same test as written keys.
pub(crate) fn parameter_kind(program: &Program, id: Id) -> Option<InterfaceKind> {
    match program.modules[id.0].declarations[id.1].kind {
        DeclarationKind::Mesh => Some(InterfaceKind::Subscribe),
        kind => kind.interface(),
    }
}

/// The report at `at` of the interface `id`'s parameter as `project`
/// gives its type; `None` where nothing is wrong with it, or where the
/// declaration itself rejects.
pub(crate) fn projected_fault(
    program: &Program,
    id: Id,
    at: Location,
    project: impl Fn(&Type) -> Option<Type>,
) -> Option<Diagnostic> {
    let kind = parameter_kind(program, id)?;
    if kind == InterfaceKind::Channel {
        return crate::channels::instance_fault(program, id, at, project);
    }
    if kind == InterfaceKind::Feed {
        return None;
    }
    let parameter = sent(signature_of(program, id)?)?;
    if parameter_fault(program, kind, &parameter.ty).is_some() {
        return None;
    }
    let fault = parameter_fault(program, kind, &project(&parameter.ty)?)?;
    let name = &program.modules[id.0].declarations[id.1].name;
    Some(fault.report(at, &format!("the parameter of this `{name}`")))
}

/// True for an interface whose instances are tested (SVC-41, SVC-42
/// item 5, SVC-54 item 4): each that has a parameter.
pub(crate) fn tests_instances(program: &Program, id: Id) -> bool {
    parameter_kind(program, id).is_some_and(|kind| kind != InterfaceKind::Feed)
        && signature_of(program, id).is_some_and(|signature| !signature.generics.is_empty())
}

// ---- Adaptors (SVC-10) ----

/// What an adaptor serves (SVC-10 item 7, SVC-35) and what it assigns.
fn adaptor(program: &Program, store: &BodyStore, id: Id, diagnostics: &mut Diagnostics) {
    let unit = &program.modules[id.0];
    let declaration = &unit.declarations[id.1];
    let Some(served) = unit.served.get(id.1) else {
        return;
    };
    let mut named: Vec<(Id, Location)> = Vec::new();
    for each in served {
        let Some(interface) = each.interface else {
            if each.bound {
                diagnostics.emit(local_error(
                    Category::Type,
                    codes::local::ADAPTOR_SERVES,
                    each.at,
                    format!("`{}` is no interface, and an adaptor serves one", each.name),
                    "SVC-10",
                ));
            }
            continue;
        };
        if let Some((_, first)) = named.iter().find(|(id, _)| *id == interface) {
            diagnostics.emit(
                local_error(
                    Category::Type,
                    codes::local::ADAPTOR_SERVES,
                    each.at,
                    format!("`{}` is served twice by `{}`", each.name, declaration.name),
                    "SVC-10",
                )
                .with_related(*first, "first served here"),
            );
            continue;
        }
        named.push((interface, each.at));
    }
    served_generics(program, id, served, diagnostics);
    if declaration.kind == DeclarationKind::NativeAdaptor {
        crate::channels::native(program, declaration, served, diagnostics);
        return;
    }
    outputs(program, store, id, (served, &named), diagnostics);
}

/// The generic arguments each served interface is written with (SVC-35).
fn served_generics(program: &Program, id: Id, served: &[Served], diagnostics: &mut Diagnostics) {
    let Some(signature) = signature_of(program, id) else {
        return;
    };
    let own = signature.generics.as_slice();
    // Item 3: "declares no type pack of its own".
    if let Some(pack) = own
        .iter()
        .find(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
    {
        diagnostics.emit(generics_report(
            pack.at,
            format!(
                "`{}` is a type pack, and an adaptor declares none",
                pack.name
            ),
        ));
        return;
    }
    for each in served {
        let Some(interface) = each.interface else {
            continue;
        };
        let Some(public) = signature_of(program, interface) else {
            continue;
        };
        let problem = if own.is_empty() {
            written_arguments(each, public)
        } else {
            paired_arguments(each, public, own)
                .or_else(|| untyped_arguments(program, served, each, own))
        };
        let Some((at, message)) = problem else {
            continue;
        };
        // An argument whose kind or type is reported is not told again.
        let end = each.arguments.last().map_or(each.at, |(last, _)| *last);
        let whole = Span::new(each.at.span.start, end.span.end);
        if !diagnostics.rejected_within(Location::new(each.at.file, whole)) {
            diagnostics.emit(generics_report(at, message));
        }
    }
}

/// A report of SVC-35.
fn generics_report(at: Location, message: String) -> Diagnostic {
    local_error(
        Category::Type,
        codes::local::ADAPTOR_GENERICS,
        at,
        message,
        "SVC-35",
    )
}

/// What is wrong with a `serves`, and where.
type Problem = Option<(Location, String)>;

/// SVC-35: "An adaptor with no generic parameter writes every generic
/// argument of a served interface ... and none is left to a default".
fn written_arguments(served: &Served, public: &Signature) -> Problem {
    let given = served.arguments.len();
    let fixed = public
        .generics
        .iter()
        .take_while(|generic| !matches!(generic.kind, GenericKind::Pack { .. }))
        .count();
    if let Some(left) = public.generics[..fixed].get(given) {
        return Some((
            served.at,
            format!(
                "`serves {}` writes no argument for `{}`, and leaves none to a default",
                served.name, left.name
            ),
        ));
    }
    match public.generics.get(fixed).map(|generic| &generic.kind) {
        // GEN-8b: "The types a call writes for a type pack are the pack,
        // whole", so none is written for a parameter after it.
        Some(GenericKind::Pack { .. }) if public.generics.len() > fixed + 1 => Some((
            served.at,
            format!(
                "`serves {}` writes no argument for `{}`, which follows the pack `{}`, and leaves \
                 none to a default",
                served.name,
                public.generics[fixed + 1].name,
                public.generics[fixed].name
            ),
        )),
        Some(GenericKind::Pack { minimum, maximum }) => {
            let held = (given - fixed) as u64;
            (held < *minimum || maximum.is_some_and(|most| held > most)).then(|| {
                (
                    served.at,
                    format!(
                        "the pack `{}` of `{}` does not hold {held}",
                        public.generics[fixed].name, served.name
                    ),
                )
            })
        }
        _ => served.arguments.get(fixed).map(|(at, _)| {
            (
                *at,
                format!(
                    "`{}` has {fixed} generic parameters, and this is one more",
                    served.name
                ),
            )
        }),
    }
}

/// SVC-35: each parameter of the adaptor once, alone as one argument,
/// and each parameter of the interface given one.
fn paired_arguments(served: &Served, public: &Signature, own: &[GenericParameter]) -> Problem {
    let name = &served.name;
    // Item 3: a pack, and a parameter whose kind only a call says.
    if let Some(open) = public
        .generics
        .iter()
        .find(|generic| matches!(generic.kind, GenericKind::Pack { .. } | GenericKind::Plain))
    {
        let why = if open.kind == GenericKind::Plain {
            "is a type or a value as each call supplies it"
        } else {
            "is a type pack"
        };
        return Some((
            served.at,
            format!(
                "`{}` of `{name}` {why}, and no parameter of an adaptor is written for it",
                open.name
            ),
        ));
    }
    let mut written: Vec<Location> = Vec::new();
    for (at, argument) in &served.arguments {
        let Some(parameter) = lone_parameter(argument)
            .and_then(|given| own.iter().find(|generic| generic.at == given))
        else {
            return Some((
                *at,
                format!(
                    "an adaptor with generic parameters serves `{name}` with each of them \
                     alone, and this argument is none"
                ),
            ));
        };
        if written.contains(&parameter.at) {
            return Some((
                *at,
                format!("`{}` is written twice for `{name}`", parameter.name),
            ));
        }
        written.push(parameter.at);
    }
    if let Some(left) = own.iter().find(|generic| !written.contains(&generic.at)) {
        return Some((
            served.at,
            format!("`serves {name}` leaves out the adaptor's `{}`", left.name),
        ));
    }
    if let Some(left) = public.generics.get(written.len()) {
        return Some((
            served.at,
            format!(
                "`serves {name}` writes no argument for `{}`, and leaves none to a default",
                left.name
            ),
        ));
    }
    served.arguments.get(public.generics.len()).map(|(at, _)| {
        (
            *at,
            format!("`{name}` has no generic parameter for this argument"),
        )
    })
}

/// SVC-35 items 1 and 2: a value parameter has the type of the
/// interface's parameter it is written for, `?` included, and none where
/// the interface leaves the type to each call.
fn untyped_arguments(
    program: &Program,
    served: &[Served],
    each: &Served,
    own: &[GenericParameter],
) -> Problem {
    let interface = each.interface?;
    let public = signature_of(program, interface)?;
    for (place, (at, argument)) in each.arguments.iter().enumerate() {
        let parameter = lone_parameter(argument)
            .and_then(|given| own.iter().find(|generic| generic.at == given))?;
        // One given a type by the interface it is written for, or by
        // another this adaptor serves (`settle`), has that type here.
        let GenericKind::Value(ty) = &parameter.kind else {
            continue;
        };
        let theirs = &public.generics[place];
        if !matches!(theirs.kind, GenericKind::Value(_)) || *ty == Type::Unknown {
            continue;
        }
        match served_value_type(program, each, place) {
            Some(wanted) if wanted == *ty || wanted == Type::Unknown => {}
            Some(wanted) => {
                return Some((
                    *at,
                    format!(
                        "`{}` is of type `{ty}`, and `{}` of `{}` is of type `{wanted}`",
                        parameter.name, theirs.name, each.name
                    ),
                ));
            }
            None => {
                let other = served.iter().find(|other| {
                    other.interface != each.interface
                        && other
                            .arguments
                            .iter()
                            .position(|(_, given)| lone_parameter(given) == Some(parameter.at))
                            .and_then(|place| served_value_type(program, other, place))
                            .is_some()
                });
                let why = other.map_or(String::new(), |other| {
                    format!(", which `{}` gives it", other.name)
                });
                return Some((
                    *at,
                    format!(
                        "`{}` has the type `{ty}`{why}, and `{}` leaves the type of `{}` to each \
                         call",
                        parameter.name, each.name, theirs.name
                    ),
                ));
            }
        }
    }
    None
}

// ---- Outputs (SVC-10 items 4 to 6, SVC-38) ----

/// One assignment whose place begins with the name of a declaration.
struct Output {
    /// The interface or other declaration the name is bound to.
    binding: Id,
    /// The name, as written.
    name: String,
    /// Where the name is written.
    at: Location,
    /// True where the place is a member or an element, `ticks.keys = x`.
    projected: bool,
    /// The member's name and where it is written, where the place is one
    /// member of the name and no more, `wire.status = x`.
    member: Option<(String, Location)>,
    /// True for a compound assignment, `ticks += x`.
    compound: bool,
    /// The assignment's own term.
    statement: crate::body::TermId,
}

/// The assignments of `body` whose place begins with the name of an
/// interface, or with a qualified name (SVC-10 item 4).
fn assignments(
    module: &Module,
    (owner, body): (OwnerId, &OwnerBody),
    program: &Program,
    file: FileId,
) -> Vec<Output> {
    let roots = body
        .roots
        .iter()
        .filter(|(slot, _)| *slot == Slot::Body)
        .map(|(_, root)| *root);
    let mut found = Vec::new();
    for node in written(body, roots) {
        let Term::Apply {
            head: Head::Primitive(Primitive::Store),
            inputs,
        } = body.term(node.term)
        else {
            continue;
        };
        let operand = |slot: Operand| {
            inputs
                .iter()
                .find(|input| input.role == InputRole::Operand(slot))
                .map(|input| input.value)
        };
        let (Some(place), Some(value)) = (operand(Operand::Place), operand(Operand::Value)) else {
            continue;
        };
        let mut root = own(body, place);
        // Each step from the name to the place, with its member's name.
        let mut steps: Vec<Option<(String, Location)>> = Vec::new();
        while let Term::Apply {
            head: Head::Identity(CoreName::GetAttr | CoreName::GetItem),
            inputs,
        } = body.term(root.term)
        {
            let Some(base) = inputs
                .iter()
                .find(|input| input.role == InputRole::Operand(Operand::Base))
            else {
                break;
            };
            let origin = body.origin(root.at);
            let named = origin
                .tokens
                .iter()
                .find(|(role, _)| *role == TokenRole::Name);
            steps.push(
                named.map(|(_, name)| (name.text.to_string(), Location::new(file, name.span))),
            );
            root = own(body, base.value);
        }
        let Some(Binding::Declarations {
            module: of,
            declarations,
        }) = module.binding_of(owner, root)
        else {
            continue;
        };
        let Some(path) = crate::body::walk::written_path(body, root) else {
            continue;
        };
        let qualified = path.iter().any(crate::body::TokenSite::is_qualifier);
        let interface = declarations.iter().copied().find(|&index| {
            program.modules[*of].declarations[index]
                .kind
                .interface()
                .is_some()
        });
        let constant = declarations.iter().any(|&index| {
            program.modules[*of].declarations[index].kind == DeclarationKind::Constant
        });
        // A constant is EXPR-3's to report.
        let Some(index) = interface.or(declarations
            .first()
            .copied()
            .filter(|_| qualified && !constant))
        else {
            continue;
        };
        found.push(Output {
            binding: (*of, index),
            name: path.iter().map(|token| &*token.text).collect(),
            at: Location::new(file, body.origin(root.at).span),
            projected: !steps.is_empty(),
            member: match steps.as_slice() {
                [Some(member)] => Some(member.clone()),
                _ => None,
            },
            compound: body.term_site(value.term) == node.site,
            statement: node.term,
        });
    }
    found
}

/// True where an adaptor that serves the interface `id` assigns an
/// output for it: a channel with no result type has none (SVC-9 item 6),
/// and neither has a `publish` (SVC-50 item 3).
fn has_output(program: &Program, id: Id) -> bool {
    match kind_of(program, id) {
        Some(InterfaceKind::Channel) => {
            signature_of(program, id).is_some_and(|signature| signature.result.is_some())
        }
        Some(InterfaceKind::Publish) => false,
        _ => true,
    }
}

/// A report of an output's assignment.
fn output_report(at: Location, message: String, rule: &'static str) -> Diagnostic {
    local_error(
        Category::Type,
        codes::local::ADAPTOR_OUTPUT,
        at,
        message,
        rule,
    )
}

/// SVC-10 item 4: only an adaptor assigns an interface's output.
fn stray_outputs(
    program: &Program,
    store: &BodyStore,
    module: &Module,
    (owner, file): (OwnerId, usize),
    diagnostics: &mut Diagnostics,
) {
    let body = store.owner(owner);
    for output in assignments(module, (owner, body), program, module.files[file].file) {
        let (of, index) = output.binding;
        let kind = program.modules[of].declarations[index].kind;
        // EXPR-3 checks assignments to qualified non-interface declarations.
        if kind.interface().is_none() {
            continue;
        }
        diagnostics.emit(output_report(
            output.at,
            format!(
                "`{}` is a `{}`, which only an adaptor that serves it assigns",
                output.name,
                kind.describe()
            ),
            "SVC-10",
        ));
    }
}

/// SVC-10 items 4 to 6 and SVC-38: each output is assigned once, by a
/// statement of the adaptor's body itself.
fn outputs(
    program: &Program,
    store: &BodyStore,
    id: Id,
    (written, served): (&[Served], &[(Id, Location)]),
    diagnostics: &mut Diagnostics,
) {
    let module = &program.modules[id.0];
    let declaration = &module.declarations[id.1];
    let Some(owner) = declaration.owner else {
        return;
    };
    let body = store.owner(owner);
    let file = module.files[declaration.file].file;
    let steps: Vec<Use> = match body.root(Slot::Body).map(|root| body.term(root.term)) {
        Some(Term::Region { steps, tail }) => steps
            .iter()
            .chain(tail)
            .map(|step| own(body, *step))
            .collect(),
        _ => Vec::new(),
    };
    // Where each output is first assigned.
    let mut assigned: Vec<(Id, Location)> = Vec::new();
    // Where the status of each channel is first assigned (SVC-49).
    let mut set: Vec<(Id, Location)> = Vec::new();
    for output in assignments(module, (owner, body), program, file) {
        let name = &output.name;
        let is_served = served.iter().any(|(id, _)| *id == output.binding);
        let stands = steps.iter().any(|step| step.term == output.statement);
        let channel = kind_of(program, output.binding) == Some(InterfaceKind::Channel);
        if channel && let Some((member, member_at)) = &output.member {
            let first = set.iter().find(|(id, _)| *id == output.binding);
            let report = crate::channels::StatusAssignment {
                adaptor: &declaration.name,
                channel: name,
                at: output.at,
                member: (member, *member_at),
                served: is_served,
                compound: output.compound,
                stands,
                first: first.map(|(_, at)| *at),
            }
            .fault();
            if let Some(report) = report {
                diagnostics.emit(report);
            }
            if first.is_none() {
                set.push((output.binding, output.at));
            }
            continue;
        }
        if !is_served {
            diagnostics.emit(output_report(
                output.at,
                format!(
                    "`{}` does not serve `{name}`, and assigns no output of it",
                    declaration.name
                ),
                "SVC-10",
            ));
            continue;
        }
        if !has_output(program, output.binding) {
            diagnostics.emit(output_report(
                output.at,
                format!(
                    "`{name}` has no result type, and an adaptor that serves it assigns nothing \
                     for it"
                ),
                if kind_of(program, output.binding) == Some(InterfaceKind::Publish) {
                    "SVC-50"
                } else {
                    "SVC-9"
                },
            ));
            continue;
        }
        // The name `serves` writes the interface with, where this is
        // another.
        let named = |each: &&Served| each.interface == Some(output.binding);
        let renamed = written
            .iter()
            .find(named)
            .filter(|_| !written.iter().filter(named).any(|each| each.name == *name));
        if let Some(each) = renamed {
            diagnostics.emit(output_report(
                output.at,
                format!(
                    "an output is named as `serves` writes it, and this is `{name}` for `{}`",
                    each.name
                ),
                "SVC-10",
            ));
        } else if output.projected || output.compound {
            let what = if output.projected {
                "a member or an element of it"
            } else {
                "a compound assignment"
            };
            diagnostics.emit(output_report(
                output.at,
                format!(
                    "the output of `{name}` is assigned whole, `{name} = ...`, and this is {what}"
                ),
                "SVC-10",
            ));
        } else if !stands {
            diagnostics.emit(output_report(
                output.at,
                format!("the output of `{name}` is assigned in the adaptor's body itself, and this is in a block inside it"),
                "SVC-38",
            ));
        } else if let Some((_, first)) = assigned.iter().find(|(id, _)| *id == output.binding) {
            diagnostics.emit(
                output_report(
                    output.at,
                    format!("the output of `{name}` is assigned twice"),
                    "SVC-10",
                )
                .with_related(*first, "first assigned here"),
            );
            continue;
        }
        // One that rejects is not reported as missing too (ERR-9).
        assigned.push((output.binding, output.at));
    }
    for (interface, at) in served {
        if has_output(program, *interface) && !assigned.iter().any(|(id, _)| id == interface) {
            let name = &program.modules[interface.0].declarations[interface.1].name;
            diagnostics.emit(output_report(
                *at,
                format!(
                    "`{}` serves `{name}` and never assigns its output",
                    declaration.name
                ),
                "SVC-10",
            ));
        }
    }
}
