//! `base.member`, `.member` and `base[index]`: a member of an enum, a
//! field of a struct, a part of a value, and an element of a list, a
//! tuple or a dictionary (TYPE-7, EXPR-7, ERR-6, ERR-12). Part of the
//! typing pass ([`super`]).

use std::collections::HashSet;

use super::Written;
use crate::body::{
    Site, Term, TermKey, TokenSite,
    terms::{CoreName, Head, NameKey, Operand, Primitive},
    walk,
};
use hgl_diagnostics::{Category, Location};
use hgl_source::Span;

use super::control::ValueUse;
use super::dependent_packs::MemberFault;
use super::expressions::ExpressionFit;
use super::fit::{field_value_type, hook_payload_type, is_atomic_field, not_null, open, whole};
use super::forms::received_type;
use super::forwarded_packs::BoundPack;
use super::inference::{placed, type_pack};

use super::results::{captured_output, proof_binding};
use super::{Fact, Read, Typer};
use crate::constant::Fault;
use crate::hir::{Body, Callee, Expr, ExprKind, Hook, PackKey, Value, ValueCategory};
use crate::program::{Binding, DeclarationKind, Program};

use crate::types::{Argument, Constant, ConstantValue, Detail, NamedKind, Scalar, Type};
use crate::{codes, error};

enum PackEntryKey {
    Known(Option<PackKey>, Constant),
    Deferred,
    Rejected,
}

/// EXPR-7 and GEN-7i: the base type, list size or position may be known
/// only in the instance. Reread the bracket and any call it supplies there.
pub(crate) fn has_dependent_index(
    program: &Program,
    (module, declaration): (usize, usize),
    body: &Body,
) -> bool {
    let Some(unit) = program.modules.get(module) else {
        return false;
    };
    let own: Vec<Location> = match unit.details.get(declaration) {
        Some(Detail::Callable(signature)) => signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .collect(),
        _ => Vec::new(),
    };
    let depends =
        |ty: &Type| crate::declared::names_parameter(ty) || crate::declared::mentions(ty, &own);
    let mut dependent = false;
    let mut unread_locations = Vec::new();
    let mut unread_dependent_calls = Vec::new();
    super::forwarded_packs::walk_nested_calls(&body.statements, &mut |value| match &value.kind {
        ExprKind::Index { base, index } if !dependent => {
            let shape = index_base_shape(&base.ty);
            if let Type::List {
                size: Some(size), ..
            } = shape
            {
                dependent = size.value.names_one_of(&own) || index_uses_generic_value(index);
            } else {
                dependent = matches!(shape, Type::Parameter { .. } | Type::PackMember { .. });
            }
        }
        ExprKind::Unread => {
            unread_locations.push(value.at);
        }
        ExprKind::Call {
            callee: Callee::Unread | Callee::UnreadWithConnection | Callee::DeferredPackCall,
            arguments,
            ..
        } => {
            unread_locations.push(value.at);
            if arguments.iter().any(|arg| depends(&arg.value.ty)) {
                unread_dependent_calls.push(value.at);
            }
        }
        _ => {}
    });
    if dependent {
        return true;
    }
    if unread_locations.is_empty() {
        return false;
    }
    let Some(declared) = unit.declarations.get(declaration) else {
        return false;
    };
    let file = declared.at.file;
    let unread_spans: Vec<Span> = unread_locations
        .into_iter()
        .filter(|location| location.file == file)
        .map(|location| location.span)
        .collect();
    if unread_spans.is_empty() {
        return false;
    }
    let unread_dependent_calls: Vec<Span> = unread_dependent_calls
        .into_iter()
        .filter(|location| location.file == file)
        .map(|location| location.span)
        .collect();
    let dependent_locals: HashSet<&str> = body
        .locals
        .iter()
        .filter(|local| depends(&local.ty))
        .map(|local| local.name.as_str())
        .collect();
    // FN-7: direct anonymous calls and standalone anonymous functions are
    // checked without retaining their body HIR. Recheck only when a discarded
    // anonymous function contains a bracket syntax node and touches a generic
    // parameter via capture, written type, explicit generic call arguments in
    // the declaration's file, or direct-call argument.
    let context = AnonymousIndexContext {
        program,
        module,
        own,
        unread_spans,
        unread_dependent_calls,
        dependent_locals,
    };
    let owner = declared.typing_owner();
    let tree = program.body_tree.owner(owner);
    walk::roots(tree).any(|root| context.scan(program.operand_use(owner, root)))
}

/// GEN-7i: a position can use a generic value directly or in arithmetic.
pub(super) fn index_uses_generic_value(index: &Expr) -> bool {
    let mut found = false;
    index.walk(&mut |part| found |= matches!(part.kind, ExprKind::GenericValue { .. }));
    found
}

/// FN-7: the unread nodes are typed HIR, known by location only, so
/// this one membership test stays by span (#1649).
fn contains_span(outer: Span, inner: Span) -> bool {
    outer.start <= inner.start && inner.end <= outer.end
}

struct AnonymousIndexContext<'a> {
    program: &'a Program,
    module: usize,
    own: Vec<Location>,
    unread_spans: Vec<Span>,
    unread_dependent_calls: Vec<Span>,
    dependent_locals: HashSet<&'a str>,
}

#[cfg(test)]
thread_local! {
    /// Visits in the outer FN-7 search and the lambda evidence walk.
    pub(crate) static INDEX_VISITS: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

/// EXPR-15: the store and its generated update share the place. Follow
/// only the first incoming edge recorded by the owner, in both FN-7 walks.
fn scan_children(node: Written<'_>) -> impl Iterator<Item = Written<'_>> {
    let parent = node.own().used.term;
    node.term()
        .edges()
        .into_iter()
        .filter_map(move |(edge, child)| {
            let (holder, first) = node.body().parents.parent(child.term)?;
            (holder.term == parent && first == edge).then(|| node.to(child))
        })
}

impl AnonymousIndexContext<'_> {
    fn scan(&self, node: Written<'_>) -> bool {
        #[cfg(test)]
        INDEX_VISITS.update(|(outer, inner)| (outer + 1, inner));
        // EXPR-1, FN-7: a discarded lambda points to its own site,
        // inside both an expression statement and any parentheses.
        let used = node.own().used;
        let node = node.to(crate::body::Use {
            at: node.body().term_site(used.term),
            ..used
        });
        match node.term() {
            Term::Apply {
                head: Head::Primitive(Primitive::TypeQuery),
                ..
            } => return false,
            Term::Lambda { .. }
                if self
                    .unread_spans
                    .iter()
                    .any(|&outer| contains_span(outer, node.span())) =>
            {
                let mut evidence = IndexEvidence::default();
                self.scan_anonymous_body(node, &mut HashSet::new(), &mut evidence);
                if evidence.index
                    && (evidence.dependent
                        || self
                            .unread_dependent_calls
                            .iter()
                            .any(|&outer| contains_span(outer, node.span()))
                        || self.dependent_annotations(node, &mut evidence.cold))
                {
                    return true;
                }
            }
            _ => {}
        }
        scan_children(node).any(|part| self.scan(part))
    }

    /// Only an indexed lambda needs lexical evidence. TYPE-18 queries
    /// were skipped as whole subtrees, so they do not overlap. The
    /// records are the lambda's own by preorder, and a cold query holds
    /// one by owner and preorder too (#1649).
    fn dependent_annotations(&self, lambda: Written<'_>, cold: &mut [Site]) -> bool {
        let store = &self.program.body_tree;
        let order = |site: Site| store.origin(site).source_order;
        cold.sort_unstable_by_key(|&site| order(site));
        let live = |key: TermKey| {
            let end = cold.partition_point(|&outer| order(outer) <= order(store.term_site(key)));
            !cold[..end]
                .last()
                .is_some_and(|&outer| store.contains_term(outer, key))
        };
        let depends = |ty: &Type| {
            crate::declared::names_parameter(ty) || crate::declared::mentions(ty, &self.own)
        };
        let (mut types, mut calls) = super::tables::lambda_sites(self.program, self.module, lambda);
        types.any(|(key, written)| live(key) && depends(&written.ty))
            || calls.any(|(key, call)| {
                live(key)
                    && call.arguments.iter().any(|(_, argument)| match argument {
                        Argument::Type(ty) => depends(ty),
                        Argument::Constant(constant) => constant.value.names_one_of(&self.own),
                        Argument::NoResult => false,
                    })
            })
    }

    /// FN-7: scan brackets and captures without probing lexical tables.
    fn scan_anonymous_body<'p>(
        &self,
        node: Written<'p>,
        shadowed: &mut HashSet<&'p str>,
        evidence: &mut IndexEvidence,
    ) {
        #[cfg(test)]
        INDEX_VISITS.update(|(outer, inner)| (outer, inner + 1));
        let mut added = Vec::new();
        match node.term() {
            Term::Apply {
                head: Head::Primitive(Primitive::TypeQuery),
                ..
            } => {
                evidence.cold.push(node.ungrouped().site());
                return;
            }
            Term::Apply {
                head: Head::Identity(CoreName::GetItem),
                ..
            } => evidence.index = true,
            Term::Ref(NameKey::Lexical(_)) => {
                // FN-7: only a name expression captures, not a type name.
                if walk::form(node.body(), node.ungrouped().used) == crate::body::WrittenForm::Name
                    && let Some(name) = node.ungrouped().name()
                    && !shadowed.contains(name.text.as_ref())
                    && (self.dependent_locals.contains(name.text.as_ref())
                        || matches!(self.program.binding_of(node.owner, node.used),
                            Some(Binding::Local { at, .. }) if self.own.contains(at)))
                {
                    evidence.dependent = true;
                }
            }
            Term::Lambda { params, .. } => {
                for name in params.iter().filter_map(|param| param.name.as_ref()) {
                    if shadowed.insert(&name.text) {
                        added.push(name.text.as_ref());
                    }
                }
            }
            _ => {}
        }
        for part in scan_children(node) {
            self.scan_anonymous_body(part, shadowed, evidence);
        }
        for name in added {
            shadowed.remove(name);
        }
    }
}

#[derive(Default)]
struct IndexEvidence {
    cold: Vec<Site>,
    index: bool,
    dependent: bool,
}

/// Unwraps transparent value wrappers (TYPE-9, ERR-12, ERR-15) to the
/// underlying payload type that decides whether a bracket read is valid.
fn index_base_shape(mut ty: &Type) -> &Type {
    while let Type::Atomic(payload)
    | Type::Nullable(payload)
    | Type::Result { value: payload, .. } = ty
    {
        ty = payload;
    }
    ty
}

impl Typer<'_> {
    /// FN-1: only a reread with substituted inputs can need the original
    /// binding of a projection base after it has become a typed aggregate.
    pub(super) fn projection_base(&mut self, base: Written<'_>) -> Expr {
        let (value, source) = self.expression_with_fit(
            &base.retain(),
            None,
            ValueUse::Required,
            ExpressionFit::Value,
        );
        if !self.env.inputs.const_inputs.is_empty() {
            self.retain_read(Read::Projection, value.at, base.to(source));
        }
        value
    }
}

impl<'a> Typer<'a> {
    // ---- Members and elements ----

    /// `base.member`: a member of an enum, or a field of a struct
    /// value. A result and a `T?` are read for the T they hold (ERR-12,
    /// ERR-15). Any other base is for a later part.
    pub(super) fn member(&mut self, node: Written<'_>) -> (ExprKind, Type) {
        // The member's name is the last token: any word (LEX-9).
        let (Some(base), Some(name)) = (
            node.operand(Operand::Base),
            walk::tokens(node.body(), node.used).last(),
        ) else {
            return (ExprKind::Unread, Type::Unknown);
        };
        let program = self.env.program;
        // `Side.buy`: the base names an enum.
        if matches!(base.term(), Term::Ref(NameKey::Lexical(_)))
            && base.name().is_some()
            && let Some(Binding::Declarations {
                module,
                declarations,
            }) = program.binding_of(base.owner, base.used)
            && let Some(&declaration) = declarations.iter().find(|&&declaration| {
                program.modules[*module].declarations[declaration].kind == DeclarationKind::Enum
            })
        {
            return self.enum_member(name, *module, declaration);
        }
        // `quotes.keys`: the base names a service (SVC-10). GEN-19c: no
        // candidate of `getattr_` is asked.
        if let Some(read) = self.service_member(base, name) {
            return read;
        }
        let base = self.projection_base(base);
        // ERR-7: a capture is "read through two connections".
        let captured = match &base.kind {
            ExprKind::Local(local)
            | ExprKind::Narrowed(local)
            | ExprKind::DeferredPresent(local) => self.flow.captures.get(local).cloned(),
            ExprKind::Capture(call) => Some(captured_output(program, call)),
            _ => None,
        };
        if let Some(output) = captured {
            return self.captured(base, name, output);
        }
        let at = Location::new(self.env.file, name.span);
        self.member_of(base, name.text.as_ref(), at)
    }

    /// `base.name` with `base` already read: the projection, or one left
    /// for the instance or the graph that settles its base. GEN-19: a
    /// `getattr_` call with a constant name reads through here as well.
    pub(super) fn member_of(&mut self, base: Expr, name: &str, at: Location) -> (ExprKind, Type) {
        let variant_proven = self.payload_proven(&base, name);
        let deferred_graph = self.modes.graph
            && !matches!(base.kind, ExprKind::Unread)
            && not_null(Some(&base.ty)).is_some_and(|ty| match ty {
                Type::Unknown => true,
                // ERR-3: a lexical guard proves a variant only when the
                // result settles to an ordinary value.
                Type::Result { .. } if matches!(name, "value" | "error") => {
                    variant_proven && self.category(&base) == ValueCategory::Unsettled
                }
                // ERR-15 cannot take an implicit success until its type settles.
                Type::Result { .. } => !whole(ty),
                // TYPE-4, TYPE-9, GEN-7: an `atomic<...>` struct field reads
                // as its payload on an ordinary value and keeps `atomic<...>`
                // on a connection; wait when the base's category is unsettled.
                Type::Named {
                    kind: NamedKind::Struct,
                    ..
                } if !self.env.testing()
                    && self.modes.hook.is_none()
                    && self.category(&base) == ValueCategory::Unsettled =>
                {
                    self.struct_field_is_atomic(ty, name)
                }
                _ => false,
            });
        if deferred_graph || self.deferred_pack_selection(&base).is_some() {
            return (
                ExprKind::DeferredMember {
                    base: Box::new(base),
                    name: name.to_owned(),
                    at,
                    variant_proven,
                },
                Type::Unknown,
            );
        }
        self.member_value(base, name, at, variant_proven)
    }

    /// Replay a projection when its input becomes concrete. A saved
    /// ERR-3 guard can prove a variant only of an ordinary result.
    pub(super) fn settle_member(
        &mut self,
        base: &Expr,
        name: &str,
        at: Location,
        mut variant_proven: bool,
    ) -> Option<(ExprKind, Type)> {
        if !whole(&base.ty) {
            return None;
        }
        if variant_proven && matches!(base.ty, Type::Result { .. }) {
            match self.category(base) {
                ValueCategory::Unsettled => return None,
                ValueCategory::Connection => variant_proven = false,
                ValueCategory::Value => {}
            }
        }
        if self.modes.graph
            && !self.env.testing()
            && self.modes.hook.is_none()
            && self.category(base) == ValueCategory::Unsettled
            && not_null(Some(&base.ty)).is_some_and(|ty| self.struct_field_is_atomic(ty, name))
        {
            return None;
        }
        Some(self.member_value(base.clone(), name, at, variant_proven))
    }

    /// Resolve a member against a known value, retaining its implicit reads.
    pub(super) fn member_value(
        &mut self,
        mut base: Expr,
        name: &str,
        at: Location,
        variant_proven: bool,
    ) -> (ExprKind, Type) {
        let program = self.env.program;
        // What the member is read from, in the form that place takes it:
        // each form taken is read again for its member.
        loop {
            match &base.ty {
                // ERR-3: `.value` and `.error` "read from a result ...
                // are the result's own".
                Type::Result { value, error } if matches!(name, "value" | "error") => {
                    let sides = ((**value).clone(), (**error).clone());
                    // An implicit read cannot transfer a binding's fact.
                    let variant_proven = variant_proven && proof_binding(&base).is_some();
                    return self.payload(base, name, at, sides, variant_proven);
                }
                // ERR-15: "What a member or an index is read from ...
                // expect[s] the T too": `checked(quote).bid` is the bid of
                // the success, or raises the failure.
                Type::Result { .. } => {
                    let read = self.received(base, |_| false);
                    if matches!(read.ty, Type::Result { .. }) {
                        return (ExprKind::Unread, Type::Unknown);
                    }
                    base = read;
                }
                // ERR-4: a part of an error, and of its context.
                Type::Error => return self.error_part(base, name, at),
                Type::ErrorContext => return self.context_part(base, name, at),
                // ERR-12: "A `T?` value given where a T is expected is
                // read as its value": a member of a nullable's payload
                // reads it, where no test against null has proved it a
                // T. ERR-4: "A nullable code or context read where a
                // value is expected is read as ERR-12 says."
                Type::Nullable(inner) if has_members(inner) => {
                    base = self.received(base, has_members);
                }
                // TYPE-16: a set's delta has "the properties `added` and
                // `removed`, each a `set<K>`".
                Type::Delta(of) => {
                    let of = of.clone();
                    return self.delta_property(base, name, at, &of);
                }
                _ => break,
            }
        }
        // TYPE-9: "`atomic<V>` stops expansion at a complete ordinary
        // V": an `atomic<Quote>` holds whole quotes, and its field is
        // the field of each, itself an atomic of the field's type, as
        // complete as the quote it is read from.
        let (whole, atomic) = match &base.ty {
            Type::Atomic(payload) => (&**payload, true),
            other => (other, false),
        };
        let Type::Named {
            module,
            declaration,
            arguments,
            kind,
            ..
        } = whole
        else {
            return (ExprKind::Unread, Type::Unknown);
        };
        if atomic && *kind != NamedKind::Struct {
            return (ExprKind::Unread, Type::Unknown);
        }
        // NATIVE-6: "`value.property` reads one as an ordinary value."
        if let Some(Detail::Native(native)) = program.modules[*module].details.get(*declaration) {
            let Some(member) = native
                .properties
                .iter()
                .position(|property| property.name == name)
            else {
                self.results.diagnostics.emit(error(
                    Category::Name,
                    codes::MEMBER_UNKNOWN,
                    at,
                    format!("`{}` has no property `{name}`", base.ty),
                    "NATIVE-6",
                ));
                return (ExprKind::Unread, Type::Unknown);
            };
            let ty = native.properties[member].ty.clone();
            let kind = ExprKind::Field {
                base: Box::new(base),
                member,
            };
            return (kind, ty);
        }
        let Some(Detail::Struct(read)) = program.modules[*module].details.get(*declaration) else {
            return (ExprKind::Unread, Type::Unknown);
        };
        let Some(member) = read.members.iter().position(|member| member.name == name) else {
            self.results.diagnostics.emit(error(
                Category::Name,
                codes::MEMBER_UNKNOWN,
                at,
                format!("`{}` has no field `{name}`", base.ty),
                "EXPR-7",
            ));
            return (ExprKind::Unread, Type::Unknown);
        };
        // The field's type, with the value's generic arguments in
        // place. A pack takes the arguments its neighbours leave
        // (GEN-10); where they are not known, neither is it.
        let ty = program
            .specialized_member(read, arguments, member)
            .unwrap_or(Type::Unknown);
        let own: Vec<Location> = read.generics.iter().map(|generic| generic.at).collect();
        let ty = placed(ty, &own);
        let ty = if atomic {
            // TYPE-9: an inferred field may become a scalar. Where
            // even its shape is open, wait to decide whether it is atomic.
            match &ty {
                Type::Unknown => Type::Unknown,
                Type::Nullable(payload) | Type::Delta(payload) if **payload == Type::Unknown => {
                    Type::Unknown
                }
                _ => Type::atomic(ty),
            }
        } else if self.ordinary_field_read(&base) {
            // TYPE-4, TYPE-9: on an ordinary struct value, an `atomic<V>`
            // field holds the ordinary value `V` (and `atomic<V>?` holds `V?`).
            field_value_type(&ty)
        } else {
            ty
        };
        let kind = ExprKind::Field {
            base: Box::new(base),
            member,
        };
        (kind, ty)
    }

    /// True when reading a field of `base` reads an ordinary struct value
    /// rather than a temporal connection or a hook's input/`out` endpoint.
    fn ordinary_field_read(&self, base: &Expr) -> bool {
        if self.modes.hook.is_some() {
            self.steps_of(base).is_none() && !self.rooted_at_out(base)
        } else if !self.modes.graph || self.env.testing() {
            true
        } else {
            self.category(base) == ValueCategory::Value
        }
    }

    /// True when `ty` is a struct whose field `name` has an `atomic<...>`
    /// type (bare or optional), or may specialize to one while open.
    fn struct_field_is_atomic(&self, ty: &Type, name: &str) -> bool {
        let Type::Named {
            module,
            declaration,
            arguments,
            kind: NamedKind::Struct,
            ..
        } = ty
        else {
            return false;
        };
        let Some(Detail::Struct(read)) =
            self.env.program.modules[*module].details.get(*declaration)
        else {
            return false;
        };
        let Some(position) = read.members.iter().position(|member| member.name == name) else {
            return false;
        };
        let specialized = self
            .env
            .program
            .specialized_member(read, arguments, position)
            .unwrap_or(Type::Unknown);
        let own: Vec<Location> = read.generics.iter().map(|generic| generic.at).collect();
        let placed_ty = placed(specialized, &own);
        is_atomic_field(&placed_ty) || placed_ty == Type::Unknown
    }

    /// The member `name` of the enum `declaration` of `module`.
    fn enum_member(
        &mut self,
        name: &TokenSite,
        module: usize,
        declaration: usize,
    ) -> (ExprKind, Type) {
        let program = self.env.program;
        let declared = &program.modules[module].declarations[declaration];
        let ty = Type::Named {
            name: declared.name.clone(),
            module,
            declaration,
            arguments: Vec::new(),
            kind: NamedKind::Enum,
        };
        let member = match program.modules[module].details.get(declaration) {
            Some(Detail::Enum(read)) => read
                .members
                .iter()
                .position(|member| member.name == name.text.as_ref()),
            _ => None,
        };
        match member {
            Some(member) => {
                let kind = ExprKind::EnumMember {
                    module,
                    declaration,
                    member,
                };
                (kind, ty)
            }
            None => {
                self.results.diagnostics.emit(
                    error(
                        Category::Name,
                        codes::MEMBER_UNKNOWN,
                        Location::new(self.env.file, name.span),
                        format!("`{}` has no member `{}`", declared.name, name.text.as_ref()),
                        "TYPE-7",
                    )
                    .with_related(declared.at, "declared here"),
                );
                // It is of the enum still: one report.
                (ExprKind::Unread, ty)
            }
        }
    }

    /// `.member` (TYPE-7): "names a member of the enum type its
    /// position expects and rejects where none is."
    pub(super) fn implied_member(
        &mut self,
        node: Written<'_>,
        expected: Option<&Type>,
    ) -> (ExprKind, Type) {
        let Some(name) = walk::tokens(node.body(), node.used).last() else {
            return (ExprKind::Unread, Type::Unknown);
        };
        match not_null(expected) {
            Some(Type::Named {
                module,
                declaration,
                ..
            }) if self.env.program.modules[*module].declarations[*declaration].kind
                == DeclarationKind::Enum =>
            {
                self.enum_member(name, *module, *declaration)
            }
            // What the place expects is not known.
            Some(expected) if open(expected) => (ExprKind::Unread, Type::Unknown),
            expected => {
                let place = match expected {
                    Some(expected) => format!("a `{expected}` is expected here"),
                    None => "nothing here says which".to_string(),
                };
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::ENUM_CONTEXT,
                    node.at(),
                    format!(
                        "`.{}` is a member of the enum its place expects, and {place}",
                        name.text.as_ref()
                    ),
                    "TYPE-7",
                ));
                (ExprKind::Unread, Type::Unknown)
            }
        }
    }

    /// `base[index]`: an element of a list or a tuple, or the value a
    /// dictionary has for a key (EXPR-7; ERR-6: "Ordinary/atomic
    /// dictionary brackets ... are strict point-in-time reads"), or a
    /// pack entry under a constant key (FN-19).
    pub(super) fn index(&mut self, node: Written<'_>) -> (ExprKind, Type) {
        let (Some(base), Some(index)) = (node.operand(Operand::Base), node.operand(Operand::Key))
        else {
            return (ExprKind::Unread, Type::Unknown);
        };
        let root = base.ungrouped();
        if let Some(named) = self.local_use(root).filter(|&local| self.names_pack(local)) {
            self.retain_read(Read::Pack, node.at(), node);
            let pack = self.pack_origin(named);
            if self.flow.bound_packs.contains_key(&pack) {
                return self.bound_pack_entry(pack, named, node, index);
            }
            let (kind, ty) = self.pack_entry(pack, named, index);
            let at = node.at();
            let input = self.is_temporal_input(pack);
            let child = self.reads_children() && self.continues_chain(node, &ty);
            if !matches!(kind, ExprKind::Unread)
                && input
                && !child
                && self.modes.naming != Some(root.at())
            {
                // FN-19 selects one input. In a hook its payload has
                // the same admission and lifecycle requirements (TIME-1,
                // TIME-4, TIME-5) as a non-packed input.
                let key = match &kind {
                    ExprKind::PackEntry { key, .. } => Some(key.clone()),
                    _ => self.endpoint_key(node),
                };
                // Check entry admission even when the shape is unfitted. A
                // dominating child guard on that entry leaves the projection's
                // admission to the instance, which can see the actual child.
                let guarded_projection = matches!(kind, ExprKind::DeferredPackRead)
                    && ty == Type::Unknown
                    && self.env.inputs.pack_inputs.is_none()
                    && self.reads_children()
                    && super::children::following_projection(node).is_some()
                    && self.flow.present.iter().any(|fact| {
                        matches!(fact, Fact::DeferredChildGuard { pack: guarded, key: entry }
                            if *guarded == pack && key.as_ref() == Some(entry))
                    });
                // An unresolved key or shape can affect what admits the
                // read. Its instance decides it where both are known.
                if !guarded_projection
                    && (key.is_some() || !matches!(self.modes.hook, Some(Hook::When | Hook::Stop)))
                {
                    self.pack_input_read(
                        pack,
                        key,
                        node,
                        super::children::read_whole_all_valid(&ty),
                    );
                }
                self.signal_read(pack, at, Some((&ty, node.text())));
            }
            // FN-20: a node's condition reads an entry as a hook does,
            // its payload (FN-12, TYPE-11).
            let ty = if input && (self.modes.hook.is_some() || self.node_condition()) {
                hook_payload_type(&ty)
            } else {
                ty
            };
            return (kind, ty);
        }
        let base = self.projection_base(base);
        // ERR-15, ERR-12: what an index is read from expects the T: a
        // result's, and a nullable list's, tuple's or dictionary's.
        let base = self.received(base, index_collection);
        self.check_index_base(&base.ty, base.at);
        let expected = index_operand(&base.ty).map_or(&Type::Unknown, |(ty, _)| ty);
        let (mut value, source) = self.expression_with_fit(
            &index.retain(),
            Some(expected),
            ValueUse::Required,
            ExpressionFit::Value,
        );
        // ERR-12, ERR-15: the index is fitted first, so a nullable or
        // result index is checked as the payload it reads (FN-3).
        value = self.fit_index_operand(value, &base.ty);
        let ty = if matches!(base.ty, Type::Tuple(_)) {
            self.tuple_index(&base.ty, &mut value, Some(index), true)
        } else {
            self.check_list_index(&base.ty, &value, Some(index));
            index_result(&base.ty, None)
                .cloned()
                .unwrap_or(Type::Unknown)
        };
        self.retain_read(Read::Key, value.at, index.to(source));
        let kind = ExprKind::Index {
            base: Box::new(base),
            index: Box::new(value),
        };
        (kind, ty)
    }

    /// EXPR-7: the index `value` as `collection` takes it.
    ///
    /// GEN-21a: "A key or an index may itself be a connection". A
    /// dictionary's key is one whole value, which is what a connection of
    /// `atomic<K>` carries: in composition it is a key of a
    /// `dict<K, V>`, and stays the connection it is. The `?` of an input
    /// that may be left out is no part of it (TYPE-14), and a result is
    /// read as its value first (ERR-15).
    pub(super) fn fit_index_operand(&mut self, value: Expr, collection: &Type) -> Expr {
        let Some((expected, place)) = index_operand(collection) else {
            return value;
        };
        let received = received_type(&value.ty, |_| false);
        if matches!(collection, Type::Dict { .. })
            && self.modes.graph
            && self.modes.hook.is_none()
            && matches!(received.omission_removed(), Type::Atomic(payload)
                if self.admits(expected, payload))
        {
            return self.received(value, |_| false);
        }
        self.fit(value, expected, place)
    }

    /// FN-19 and GEN-17: read an entry under a compile-time key. A
    /// specialization supplies the pack's actual keys and fitted types.
    fn pack_entry(&mut self, pack: usize, named: usize, index: Written<'_>) -> (ExprKind, Type) {
        let (wanted, key) = match self.pack_entry_key(index) {
            PackEntryKey::Known(wanted, key) => (wanted, key),
            PackEntryKey::Deferred => return self.deferred_pack_entry(pack),
            PackEntryKey::Rejected => return (ExprKind::Unread, Type::Unknown),
        };
        let unread = (ExprKind::Unread, Type::Unknown);
        let Some(inputs) = &self.env.inputs.pack_inputs else {
            return self.deferred_pack_entry(pack);
        };
        let entry = wanted.as_ref().and_then(|key| {
            inputs
                .values
                .iter()
                .find(|input| input.parameter == pack && input.key == *key)
        });
        let Some(entry) = entry else {
            self.pack_member_fault(
                index.at(),
                &MemberFault::Missing {
                    pack: self.flow.locals[named].name.clone(),
                    key,
                },
            );
            return unread;
        };
        (
            ExprKind::PackEntry {
                pack,
                key: entry.key.clone(),
            },
            entry.ty.clone(),
        )
    }

    /// A computed binding reads the local initialized by the selected pass.
    fn bound_pack_entry(
        &mut self,
        pack: usize,
        named: usize,
        node: Written<'_>,
        index: Written<'_>,
    ) -> (ExprKind, Type) {
        let (wanted, key) = match self.pack_entry_key(index) {
            PackEntryKey::Known(wanted, key) => (wanted, key),
            PackEntryKey::Deferred => return (ExprKind::DeferredPackRead, Type::Unknown),
            PackEntryKey::Rejected => return (ExprKind::Unread, Type::Unknown),
        };
        let Some(BoundPack::Entries(entries)) = self.flow.bound_packs.get(&pack) else {
            return (ExprKind::DeferredPackRead, Type::Unknown);
        };
        let local = wanted.and_then(|key| {
            entries
                .iter()
                .find_map(|(entry, local)| (*entry == key).then_some(*local))
        });
        if let Some(local) = local {
            let value = self.read_local(local, &node.retain());
            (value.kind, value.ty)
        } else {
            self.pack_member_fault(
                index.at(),
                &MemberFault::Missing {
                    pack: self.flow.locals[named].name.clone(),
                    key,
                },
            );
            (ExprKind::Unread, Type::Unknown)
        }
    }

    fn pack_entry_key(&mut self, index: Written<'_>) -> PackEntryKey {
        let at = index.at();
        let text = index.text().trim().to_owned();
        let source = match self.typed_written_value(index, None) {
            Ok(read)
                if read.ty().is_none_or(|ty| {
                    !whole(ty) || matches!(ty, Type::Scalar(Scalar::Str | Scalar::I64))
                }) =>
            {
                read.value
            }
            // CTRL-16: the analyser sees a range body before the
            // target can supply the constant of each unrolled pass.
            Err(Fault::NotConstant) if self.range_pack_key(index) => {
                return PackEntryKey::Deferred;
            }
            Err(Fault::Reported | Fault::Failed) => return PackEntryKey::Rejected,
            _ => {
                let key = Constant {
                    text,
                    value: ConstantValue::Unknown,
                };
                self.pack_member_fault(at, &MemberFault::KeyKind { key });
                return PackEntryKey::Rejected;
            }
        };
        let value = source.substituted(&|at| {
            self.env
                .instance()
                .iter()
                .chain(&self.flow.bound)
                .find_map(|(declared, given)| match given {
                    Argument::Constant(given) if *declared == at => Some(given.value.clone()),
                    _ => None,
                })
        });
        // GEN-17 reports the written key. A generic parameter used as
        // the key instead names the value this instance supplies.
        let text = if matches!(source, ConstantValue::Parameter { .. }) {
            value.key().unwrap_or(text)
        } else {
            text
        };
        let wanted = match &value {
            ConstantValue::Str(name) => Some(PackKey::Name(name.clone())),
            ConstantValue::Int(position) => usize::try_from(*position).ok().map(PackKey::Position),
            ConstantValue::Unknown => return PackEntryKey::Rejected,
            // UNIT-13: a call can compute a module constant. The
            // constant reader holds that value by its declaration even
            // when it cannot work it out for this lookup.
            _ if named_key(&value) => return PackEntryKey::Deferred,
            _ if self.env.inputs.pack_inputs.is_none()
                && self
                    .env
                    .signature
                    .generics
                    .iter()
                    .any(|generic| value.names_one_of(&[generic.at])) =>
            {
                return PackEntryKey::Deferred;
            }
            _ => {
                self.pack_member_fault(
                    at,
                    &MemberFault::KeyKind {
                        key: Constant { text, value },
                    },
                );
                return PackEntryKey::Rejected;
            }
        };
        PackEntryKey::Known(wanted, Constant { text, value })
    }

    /// A graph range's constant binding can be part of an FN-19 key
    /// (CTRL-16). The ordinary expression reader still checks its type.
    fn range_pack_key(&mut self, index: Written<'_>) -> bool {
        if !walk::references(index.body(), index.used).any(|part| {
            self.local_use(index.to(part))
                .is_some_and(|local| self.flow.unrolled_range_bindings.contains(&local))
        }) {
            return false;
        }
        let value = self.expression_use(index, None);
        matches!(value.ty, Type::Scalar(Scalar::Str | Scalar::I64))
            && self.is_fixed(&value, &self.flow.unrolled_range_bindings)
    }

    /// The entry awaits either its concrete pack or its constant key.
    fn deferred_pack_entry(&self, pack: usize) -> (ExprKind, Type) {
        let parameter = &self.env.signature.parameters[pack];
        let ty = if type_pack(parameter, &self.env.signature.generics).is_some() {
            Type::Unknown
        } else {
            parameter.ty.clone()
        };
        (ExprKind::DeferredPackRead, ty)
    }

    /// EXPR-7: brackets read a list, tuple or dictionary. A base whose
    /// payload shape is known must be one of those collections.
    pub(super) fn check_index_base(&mut self, ty: &Type, at: Location) {
        let shape = index_base_shape(ty);
        if open(shape)
            || matches!(shape, Type::Parameter { .. } | Type::PackMember { .. })
            || index_collection(shape)
        {
            return;
        }
        let message = if matches!(shape, Type::Set(_)) {
            format!(
                "this is `{shape}`, and a set has no element at an index: brackets read a \
                 list, a tuple, or a dictionary"
            )
        } else {
            format!("this is `{shape}`. Brackets read a list, a tuple, or a dictionary")
        };
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::TYPE_MISMATCH,
            at,
            message,
            "EXPR-7",
        ));
    }

    /// EXPR-7, UNIT-13: use the same integer constants for lists and tuples.
    fn constant_index(
        &self,
        index: &Expr,
        written: Option<Written<'_>>,
    ) -> Result<ConstantValue, Fault> {
        // A wrong index type is reported by the normal fit.
        if !self.admits(INTEGER, &index.ty) {
            return Err(Fault::Reported);
        }
        match index.kind {
            ExprKind::Literal(Value::Int(position)) => Ok(ConstantValue::Int(position)),
            _ => self
                .index_source(index, written)
                .map_or(Err(Fault::Reported), |node| {
                    self.read_value(node, Some(INTEGER))
                }),
        }
    }

    /// The written index: given with a lexical read, kept for a later one.
    fn index_source<'w>(&self, index: &Expr, written: Option<Written<'w>>) -> Option<Written<'w>>
    where
        'a: 'w,
    {
        written.or_else(|| self.retained_operand(Read::Key, index.at))
    }

    /// EXPR-7, GEN-21 and GEN-33: fixed list reads and writes count
    /// negative indices from the end, including through an atomic wrapper.
    pub(super) fn check_list_index(
        &mut self,
        base: &Type,
        index: &Expr,
        written: Option<Written<'_>>,
    ) {
        if let Type::List {
            size: Some(size), ..
        } = index_base_shape(base)
            && let ConstantValue::Int(length) = size.value
            && length >= 0
            && let Ok(ConstantValue::Int(position)) = self.constant_index(index, written)
            && !(-length..length).contains(&position)
        {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::LIST_INDEX,
                index.at,
                format!("the index {position} is outside a list of length {length}"),
                "EXPR-7",
            ));
        }
    }

    /// EXPR-7: a tuple index is a constant within its length. Read it
    /// as UNIT-13 reads other constants and retain the folded position.
    /// Type settlement can recover the type without reporting until
    /// the instance checks its destinations.
    pub(super) fn tuple_index(
        &mut self,
        base: &Type,
        index: &mut Expr,
        written: Option<Written<'_>>,
        report: bool,
    ) -> Type {
        let Type::Tuple(elements) = base else {
            return Type::Unknown;
        };
        match self.constant_index(index, written) {
            Ok(ConstantValue::Int(position)) => {
                if let Some(ty) = tuple_element(self.env.program, elements, position) {
                    index.kind = ExprKind::Literal(Value::Int(position));
                    index.ty = INTEGER.clone();
                    return ty;
                }
            }
            Err(Fault::NotConstant) => {}
            // GEN-7l: an index a generic argument decides selects its
            // element in the instance, where the place that takes it is
            // checked.
            Ok(value) => {
                if let Some(node) = self.index_source(index, written)
                    && !self.defer_value_check(&value, node)
                    && report
                    && self
                        .typed_value(node, Some(INTEGER))
                        .is_ok_and(|read| read.evaluation_failed())
                {
                    // ERR-9: the index is a required constant, and this
                    // one has no value to be within the length or not.
                    self.results.diagnostics.emit(error(
                        Category::Type,
                        codes::CONSTANT_FAILURE,
                        index.at,
                        "evaluating the index of a tuple fails: an operation in it is out of \
                         its type's range, or divides by zero"
                            .to_string(),
                        "ERR-9",
                    ));
                }
                return Type::Unknown;
            }
            // A module's failed constant is reported where it is
            // declared, and like any reported fault does not establish
            // the type of the element.
            Err(_) => return Type::Unknown,
        }
        // FN-3: a connection where a constant is required rejects as
        // `connection.as_constant`; the `tuple.index` row (EXPR-7)
        // leaves that case to it. An index whose category awaits the
        // instance's selection is checked there (GEN-7).
        let category = if self.modes.graph {
            self.category(index)
        } else {
            ValueCategory::Value
        };
        if category == ValueCategory::Unsettled {
            return Type::Unknown;
        }
        if report && category == ValueCategory::Connection {
            self.results.diagnostics.emit(error(
                Category::Phase,
                codes::CONNECTION_AS_CONSTANT,
                index.at,
                "a tuple's index is a constant that selects the element's type, and this is a \
                 connection"
                    .to_string(),
                "FN-3",
            ));
        } else if report {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TUPLE_INDEX,
                index.at,
                if elements.iter().any(|ty| matches!(ty, Type::Parameter { at, .. }
                    if super::requirements::type_pack_bounds(self.env.program, *at).is_some())) {
                    "the index must select an element for every admitted tuple-pack length; its element is not determined here".to_string()
                } else if elements.is_empty() {
                    // EXPR-8: no index selects an element of the empty
                    // tuple; the range `0 to 0` would misdescribe it.
                    "the empty tuple has no elements; no index selects one".to_string()
                } else {
                    format!(
                        "a tuple's index is a constant, here one of 0 to {}: it selects the element's type",
                        elements.len() - 1
                    )
                },
                "EXPR-7",
            ));
        }
        Type::Unknown
    }
}

/// An FN-19 key can name a module constant that the constant reader
/// has not evaluated, directly or in arithmetic or string concatenation.
fn named_key(value: &ConstantValue) -> bool {
    match value {
        ConstantValue::Named { .. } => true,
        ConstantValue::Unary(_, operand) => named_key(operand),
        ConstantValue::Binary(_, left, right) => named_key(left) || named_key(right),
        _ => false,
    }
}

/// EXPR-7: the collection kinds read by brackets, including through a `T?`.
pub(super) fn index_collection(ty: &Type) -> bool {
    matches!(ty, Type::List { .. } | Type::Tuple(_) | Type::Dict { .. })
}

/// ERR-12 and ERR-15: the type an index sees after the same implicit
/// reads as `Typer::received`. Settlement uses it before inserting reads.
pub(super) fn indexed_payload(ty: &Type) -> &Type {
    received_type(ty, index_collection)
}

/// EXPR-7: lists and tuples both take an `i64` index.
const INTEGER: &Type = &Type::Scalar(Scalar::I64);

/// EXPR-7: what type a bracket index must have for each collection.
pub(super) fn index_operand(ty: &Type) -> Option<(&Type, &'static str)> {
    match ty {
        Type::List { .. } => Some((INTEGER, "the index of a list")),
        Type::Tuple(_) => Some((INTEGER, "the index of a tuple")),
        Type::Dict { key, .. } => Some((key, "the key of the dictionary")),
        _ => None,
    }
}

/// EXPR-7: the result of indexing an already selected collection type.
pub(super) fn index_result(ty: &Type, position: Option<i64>) -> Option<&Type> {
    match ty {
        Type::List { element, .. } => Some(element),
        Type::Dict { value, .. } => Some(value),
        Type::Tuple(elements) => elements.get(usize::try_from(position?).ok()?),
        _ => None,
    }
}

/// The name of the pack declared at `at` as `pattern`, a pattern of its
/// expansion, writes it (GEN-30).
fn pack_name(pattern: &Type, at: Location) -> Option<String> {
    // `any_part` only answers yes or no; the cell keeps the name it saw.
    let name = std::cell::RefCell::new(None);
    pattern.any_part(
        &|part| match part {
            Type::Parameter {
                at: declared,
                name: written,
            } if *declared == at => {
                *name.borrow_mut() = Some(written.clone());
                true
            }
            _ => false,
        },
        &|_| false,
    );
    name.into_inner()
}

/// GEN-7, GEN-10 and EXPR-7: a pack marker denotes a sequence, never
/// one tuple element. A guaranteed member retains its source and key for
/// specialization; a position that can cross a variable boundary is unknown.
pub(super) fn tuple_element(
    program: &crate::Program,
    elements: &[Type],
    position: i64,
) -> Option<Type> {
    let mut remaining = u64::try_from(position).ok()?;
    for ty in elements {
        // GEN-30: `...list<Ts>` stands for as many elements as `...Ts`,
        // each the pattern with one of the pack's types in it.
        let spread = match ty {
            Type::Parameter { at, name } => Some((*at, name.clone(), None)),
            Type::Expansion { pack, pattern } => {
                pack_name(pattern, *pack).map(|name| (*pack, name, Some(pattern.as_ref())))
            }
            _ => None,
        };
        if let Some((at, name, pattern)) = spread
            && let Some((minimum, maximum)) = super::requirements::type_pack_bounds(program, at)
        {
            if remaining < minimum {
                let position = i64::try_from(remaining).ok()?;
                let member = Type::PackMember {
                    pack: at,
                    name,
                    key: Constant {
                        text: position.to_string(),
                        value: ConstantValue::Int(position),
                    },
                };
                return Some(match pattern {
                    Some(pattern) => crate::declared::expand_pattern(pattern, at, &member),
                    None => member,
                });
            }
            if maximum != Some(minimum) {
                return None;
            }
            remaining -= minimum;
        } else if remaining == 0 {
            return Some(ty.clone());
        } else {
            remaining -= 1;
        }
    }
    None
}

/// True when a value of `ty` has members that `value.member` reads: a
/// struct's fields, a native type's properties, a result's payloads, an
/// error's and its context's parts, and a delta's properties. An
/// `atomic<S>` under a `?` is an input that may be omitted, and is not
/// one (TYPE-14).
pub(super) fn has_members(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Named {
            kind: NamedKind::Struct | NamedKind::Native,
            ..
        } | Type::Result { .. }
            | Type::Error
            | Type::ErrorContext
            | Type::Delta(_)
    )
}
