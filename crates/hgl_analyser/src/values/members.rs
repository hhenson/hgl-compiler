//! `base.member`, `.member` and `base[index]`: a member of an enum, a
//! field of a struct, a part of a value, and an element of a list, a
//! tuple, a `str`, a `bytes`, a window or a dictionary (TYPE-7, EXPR-7,
//! ERR-6, ERR-12). Part of the typing pass ([`super`]).

use crate::declared::MemberTypes;
use crate::near_names::{among_members, among_names};
use crate::obligations::Need;
use crate::substitution::{substitute_with_members, substitute_within, weight};
use crate::values::deltas::{DeltaProperties, among_properties};
use crate::values::operands::SourceOperands;
use crate::values::written::OperandUses;
use std::collections::HashSet;

use super::Written;
use crate::body::{
    Site, Term, TermKey,
    terms::{Aggregate, CoreName, Head, NameKey, Operand, Primitive},
    walk,
};
use hgl_diagnostics::{Among, Category, Location};
use hgl_source::Span;

use super::call_terms::GivenTerms;
use super::candidates::{Given, Key};
use super::constants::INTEGER;
use super::dependent_packs::MemberFault;
use super::expressions::ExpressionFit;
use super::fit::{hook_payload_type, is_atomic_field, no_context, not_null, placed, whole};
use super::forms::{atomic_payload, index_collection, index_result, received_type};
use super::held::held_type;
use super::pack_lengths::pack_member_at;
use super::places::{missing_element, owner_shape, takes_brackets};
use super::read_state::{BoundPack, PackSlice};
use super::requirements::{HasPart, PartUse};
use super::unification::type_pack;

use super::modes::{CapturePlace, Modes};
use super::read_state::EntryKey;
use super::typer::{KnownPart, ReadOnlyType};
use super::{Read, SourceUse, Typer};
use crate::constant::Fault;
use crate::hir::{Body, Callee, Expr, ExprKind, Hook, PackKey, Value, ValueCategory};
use crate::program::{Binding, DeclarationKind, OperatorRef, Program};
use crate::program_tables::KeptBrackets;

use crate::types::{Argument, Constant, ConstantValue, Detail, NamedKind, Pack, Scalar, Type};
use crate::{codes, error};

/// GEN-19e, GEN-21h: which projection needs the connection's value.
pub(super) enum Projection {
    /// An element of a scalar or window.
    Element,
    /// A property of a scalar (TYPE-2, TYPE-24).
    Property,
    /// Tuple or fixed-list children, accessible through a nullable.
    Children,
    /// A slice lifted over the whole row.
    Slice,
}

enum PackEntryKey {
    Known(Option<PackKey>, Constant),
    Deferred,
    Rejected,
}

/// A part that a bracket or a dot reads of a value (GEN-19), or assigns
/// (GEN-20a).
enum Part<'r> {
    /// The element at the index written here, which names `source` and is read
    /// as `key`, and whether it is a place that is assigned.
    Element {
        index: Written<'r>,
        source: crate::body::Use,
        key: &'r Expr,
        writing: bool,
    },
    /// The member of this name, where it is written, and whether it is a place
    /// that is assigned.
    Member(
        &'r str,
        Option<(crate::body::OwnerId, crate::body::Use)>,
        bool,
    ),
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
            } else if matches!(shape, Type::Tuple(_)) {
                // EXPR-7: a negative index on a tuple with a variable-length
                // pack cannot fold to its concrete non-negative position until
                // the instance supplies the pack's length.
                dependent =
                    matches!(index.kind, ExprKind::Literal(Value::Int(position)) if position < 0);
            } else {
                dependent = matches!(shape, Type::Parameter { .. } | Type::PackMember { .. });
            }
        }
        ExprKind::Unread => {
            unread_locations.push(value.at);
        }
        ExprKind::Call {
            callee:
                Callee::Unread
                | Callee::UnreadWithConnection
                | Callee::UnreadWithoutResult
                | Callee::DeferredPackCall,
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
                head: Head::Identity(CoreName::GetItem | CoreName::Slice),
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

/// Unwraps transparent value wrappers (TYPE-9, TYPE-16, ERR-12, ERR-15)
/// to the underlying payload type that decides whether a member read is
/// valid.
fn member_base_shape(mut ty: &Type) -> &Type {
    while let Type::Atomic(payload)
    | Type::Nullable(payload)
    | Type::Result { value: payload, .. }
    | Type::Delta(payload) = ty
    {
        ty = payload;
    }
    ty
}

impl Typer<'_> {
    /// CTRL-15, TYPE-14: the layout and whether its fields project
    /// atomically. Input omission does not change the published fields.
    pub(super) fn iteration_layout<'b>(&self, sequence: &'b Expr) -> (&'b Type, bool) {
        if !self.modes.graph() {
            return (&sequence.ty, false);
        }
        match self.omission_removed(&sequence.ty) {
            Type::Atomic(payload) => (payload, true),
            ty => (ty, false),
        }
    }

    /// GEN-7 D1, TIME-1: require whole admission in the declaration
    /// where every type the requirement permits needs it.
    pub(super) fn requires_whole_admission(&self, ty: &Type) -> bool {
        // GEN-7q: the `T?` of a type parameter has the children of T (TYPE-9).
        let ty: &Type = match ty {
            Type::Nullable(payload)
                if matches!(**payload, Type::Parameter { .. } | Type::PackMember { .. }) =>
            {
                payload
            }
            _ => ty,
        };
        super::children::read_whole_all_valid(ty)
            || (matches!(ty, Type::Parameter { .. } | Type::PackMember { .. })
                && (self.requires_struct(ty)
                    || self.declared_type_bound(ty).is_some_and(|types| {
                        !types.is_empty() && types.iter().all(super::children::read_whole_all_valid)
                    })))
    }

    /// GEN-19b, TIME-1: a struct requirement can identify a projection
    /// while its receiver type and field name both await fitting.
    pub(super) fn continues_chain(&self, node: Written<'_>, ty: &Type) -> bool {
        self.continues_child_chain(node, ty, || self.requires_struct(ty))
    }

    /// GEN-3: structural fields are available for every admitted type.
    pub(super) fn requires_struct(&self, ty: &Type) -> bool {
        super::requirements::category_holds(
            self.env.program,
            ty,
            super::requirements::Categories::ANY_STRUCT,
        ) == Some(true)
    }

    /// CTRL-12, EXPR-17: naming fields needs only the layout, even
    /// when a generic requirement establishes it for an input child.
    pub(super) fn names_fields(&self, node: Written<'_>, ty: &Type) -> bool {
        self.names_concrete_fields(node, ty)
            || self.loop_names_only(node) && self.requires_struct(ty)
    }

    /// TIME-1: check the child when the projection ends.
    pub(super) fn child_read(&mut self, node: Written<'_>, value: Expr) -> Expr {
        if !self.reads_children() {
            return self.checked_again(value);
        }
        if self.continues_chain(node, &value.ty) {
            return value;
        }
        let names_fields = self.names_fields(node, &value.ty);
        // TIME-1, TIME-7: a forwarded child has the admission of delta_value.
        let admission: fn(&Self, &Type) -> bool = if self.modes.relays(node.at(), &value.ty) {
            |_: &Self, _: &Type| false
        } else {
            Self::requires_whole_admission
        };
        self.read_child_leaf(node, value, names_fields, admission)
    }

    /// FN-1: only a reread with substituted inputs can need the original
    /// binding of a projection base after it has become a typed aggregate.
    pub(super) fn projection_base(&mut self, base: Written<'_>) -> Expr {
        self.projection_base_with_hint(base, None)
    }

    /// GEN-2b/e, GEN-8, EXPR-5/9: the written owner supplies context
    /// for literals, constructors and calls before their types are inferred.
    pub(super) fn projection_base_with_hint(
        &mut self,
        base: Written<'_>,
        hint: Option<&Type>,
    ) -> Expr {
        let (value, source) = self.read_source_use(&base.retain(), hint, ExpressionFit::Value);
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
    /// ERR-15). Other known types can take a candidate (GEN-19).
    pub(super) fn member(
        &mut self,
        node: Written<'_>,
        expected: Option<&Type>,
    ) -> (ExprKind, Type) {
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
        // ERR-7: a capture is "read through two connections".
        let base = self.with_position(
            Modes::HOLDING_CAPTURE,
            Some(CapturePlace::Projected(base.ungrouped().at())),
            |typer| typer.projection_base(base),
        );
        if let Some(output) = self.capture_of(&base) {
            return self.captured(base, name, output);
        }
        let at = Location::new(self.env.file, name.span);
        self.member_of(
            base,
            name.text.as_ref(),
            at,
            Some((node.owner, node.used)),
            expected,
        )
    }

    /// `base.name` with `base` already read: the projection, or one left
    /// for the instance or the graph that settles its base. GEN-19: a
    /// `getattr_` call with a constant name reads through here as well.
    pub(super) fn member_of(
        &mut self,
        base: Expr,
        name: &str,
        at: Location,
        origin: Option<(crate::body::OwnerId, crate::body::Use)>,
        expected: Option<&Type>,
    ) -> (ExprKind, Type) {
        let writing = self.modes.writing_member().is_some_and(|target| {
            origin.is_some_and(|(owner, used)| {
                self.env.program.operand_use(owner, used).at() == target
            })
        });
        let variant_proven = self.payload_proven(&base, name);
        let deferred_graph = self.modes.graph()
            && !matches!(base.kind, ExprKind::Unread)
            && not_null(Some(&base.ty)).is_some_and(|ty| match ty {
                Type::Unknown | Type::Hole => true,
                // ERR-3: a lexical guard proves a variant only when the
                // result settles to an ordinary value.
                Type::Result { .. } if matches!(name, "value" | "error") => {
                    variant_proven && self.category(&base) == ValueCategory::Unsettled
                }
                // ERR-15 cannot take an implicit success until its type settles.
                Type::Result { .. } if !whole(ty) => true,
                // GEN-19e, condition 3: a property of a wrapped scalar is
                // read of an ordinary value, and rejects of a connection.
                Type::Scalar(_) | Type::Nullable(_) | Type::Result { .. } => {
                    self.wrapped_property_unsettled(&base, name)
                }
                // TYPE-4, TYPE-9, GEN-7: an `atomic<...>` struct field reads
                // as its payload on an ordinary value and keeps `atomic<...>`
                // on a connection; wait when the base's category is unsettled.
                Type::Named {
                    kind: NamedKind::Struct,
                    ..
                } if !self.env.testing()
                    && self.modes.hook().is_none()
                    && self.category(&base) == ValueCategory::Unsettled =>
                {
                    self.struct_field_is_atomic(ty, name)
                }
                _ => false,
            });
        if deferred_graph || self.deferred_pack_selection(&base).is_some() {
            if let Some((owner, used)) = origin {
                let source = self.env.program.operand_use(owner, used);
                self.retain_site(Read::Member, at, source.site());
            }
            return self.deferred_member(base, name, at, variant_proven, (expected, writing));
        }
        let checked_delta = self.rechecks_nullable_delta_member(&base.ty, name, origin, at)
            && !matches!(base.kind, ExprKind::Unread)
            && whole(&base.ty);
        let delta_type = checked_delta.then(|| base.ty.clone());
        let reported = self.results.diagnostics.len();
        let request = (expected, writing);
        let resolved = self.member_value(base, name, at, variant_proven, origin, request);
        // The ordinary member reader handles known fields and its own
        // diagnostics. Close its silent fallback for this GEN-7 I9 read.
        if let Some(ty) = delta_type
            && matches!(resolved.0, ExprKind::Unread)
            && self.results.diagnostics.len() == reported
        {
            let properties = match &ty {
                Type::Delta(of) => self.env.program.delta_properties(of),
                _ => None,
            };
            let near = properties.map(|properties| among_properties(&ty, &properties));
            self.results.diagnostics.emit(
                error(
                    Category::Name,
                    codes::MEMBER_UNKNOWN,
                    at,
                    format!("`{ty}` has no field `{name}`"),
                    "EXPR-7",
                )
                .seeking(name, near),
            );
        }
        resolved
    }

    /// GEN-7: the read `base.name`, kept until the type of `base` is known.
    fn deferred_member(
        &self,
        base: Expr,
        name: &str,
        at: Location,
        variant_proven: bool,
        (expected, writing): (Option<&Type>, bool),
    ) -> (ExprKind, Type) {
        let kind = ExprKind::DeferredMember {
            base: Box::new(base),
            name: name.to_owned(),
            instance_name: None,
            expected: expected.cloned().map(Box::new),
            lifted_call: self.modes.lifted_call(),
            writing,
            at,
            variant_proven,
        };
        (kind, Type::Unknown)
    }

    /// True where `name` is a property of a scalar (TYPE-2, TYPE-24) under
    /// the `T?` or the `result` that `base` is, in a graph that has yet to
    /// settle whether `base` is a connection.
    fn wrapped_property_unsettled(&self, base: &Expr, name: &str) -> bool {
        matches!(base.ty, Type::Nullable(_) | Type::Result { .. })
            && matches!(super::places::owner_shape(&base.ty),
                Type::Scalar(scalar) if scalar.property(name).is_some())
            && !self.env.testing()
            && self.modes.hook().is_none()
            && self.category(base) == ValueCategory::Unsettled
    }

    /// GEN-7 I9, TYPE-16a: record a hook's provisional optional delta
    /// selection, or recognize that same selection in an instance.
    fn rechecks_nullable_delta_member(
        &self,
        ty: &Type,
        name: &str,
        origin: Option<(crate::body::OwnerId, crate::body::Use)>,
        at: Location,
    ) -> bool {
        use crate::obligations::Entry::DeltaMember;
        if self.modes.hook().is_none() || name != "value" {
            return false;
        }
        let Some(origin) = origin else {
            return false;
        };
        let program = self.env.program;
        let owner = self.env.declaration.typing_owner();
        if self.env.instance().is_empty() {
            if matches!(ty, Type::Delta(of)
                if matches!(of.as_ref(), Type::Nullable(payload)
                    if crate::declared::names_parameter(payload)))
            {
                program.defer_to_instances(owner, origin, DeltaMember, at);
            }
            return false;
        }
        program
            .deferred_uses
            .borrow()
            .of(owner)
            .is_some_and(|uses| {
                uses.iter().any(|obligation| {
                    obligation.entry == DeltaMember
                        && obligation.origin == (origin.0, Some(origin.1))
                })
            })
    }

    /// GEN-7, GEN-19: the dot or the brackets `value`, read again where a
    /// graph's instance has settled what it waited for. `None` where it
    /// still waits, and for brackets that are the language's own.
    pub(super) fn settle_projection(&mut self, value: &Expr) -> Option<(ExprKind, Type)> {
        match &value.kind {
            ExprKind::DeferredMember {
                base,
                name,
                at,
                variant_proven,
                instance_name: None,
                expected,
                lifted_call,
                writing,
            } => self.settle_member(
                base,
                name,
                *at,
                *variant_proven,
                (expected.as_deref(), *writing),
                *lifted_call,
            ),
            ExprKind::Index { base, index } => self.settle_brackets(base, index, value.at),
            _ => None,
        }
    }

    /// GEN-5, GEN-7: selects the candidate of `getitem_` that brackets at
    /// `at` call, once the types and the categories of both operands are
    /// known. A key that takes its type from its place is read there.
    fn settle_brackets(
        &mut self,
        base: &Expr,
        index: &Expr,
        at: Location,
    ) -> Option<(ExprKind, Type)> {
        let kept = self.kept_brackets(at)?.clone();
        let node = self.retained_operand(Read::Member, at)?;
        let (source, key) = (
            node.operand(Operand::Base)?.retain(),
            node.operand(Operand::Key)?.retain(),
        );
        if kept.writing || !self.asks_candidate(&source, base) {
            return None;
        }
        let operator = self.bracket_operator()?;
        let given = vec![
            self.given_as_read(0, source, base.clone()),
            self.given_as_read(1, key, index.clone()),
        ];
        if given.iter().any(|given| self.operand_waits(given, true)) {
            return None;
        }
        // What takes its type from the candidate is read again there.
        self.index_instance_locals();
        let map: Vec<_> = (self.env.instance().iter())
            .map(|(at, argument)| (*at, argument))
            .collect();
        let expected = kept.expected.map(|ty| substitute_within(&ty, &map));
        let lifted = kept.lifted.then_some(at);
        let called = (operator, CoreName::GetItem.identity());
        Some(self.with_position(Modes::LIFTED_CALL, lifted, |typer| {
            typer.call_part(called, given, at, expected.as_ref())
        }))
    }

    /// Replay a projection when its input becomes concrete. A saved
    /// ERR-3 guard can prove a variant only of an ordinary result.
    fn settle_member(
        &mut self,
        base: &Expr,
        name: &str,
        at: Location,
        mut variant_proven: bool,
        request: (Option<&Type>, bool),
        lifted_call: Option<Location>,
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
        if self.modes.graph()
            && !self.env.testing()
            && self.modes.hook().is_none()
            && self.category(base) == ValueCategory::Unsettled
            && not_null(Some(&base.ty)).is_some_and(|ty| self.struct_field_is_atomic(ty, name))
        {
            return None;
        }
        if self.modes.graph() && self.wrapped_property_unsettled(base, name) {
            return None;
        }
        let origin = self
            .retained_operand(Read::Member, at)
            .map(|source| (source.owner, source.used));
        let resolved = self.with_position(Modes::LIFTED_CALL, lifted_call, |typer| {
            typer.member_value(base.clone(), name, at, variant_proven, origin, request)
        });
        // A type parameter is whole but may still need a fitted instance.
        (!matches!(resolved.0, ExprKind::DeferredMember { .. })).then_some(resolved)
    }

    /// GEN-7: a member read through a type parameter or pack member
    /// resolves in each instance, where the concrete base supplies the
    /// field and its type. Returns true when `ty` depends on a generic
    /// parameter or pack member.
    fn defer_dependent_member(
        &self,
        ty: &Type,
        origin: Option<(crate::body::OwnerId, crate::body::Use)>,
        at: Location,
    ) -> bool {
        if !matches!(
            member_base_shape(ty),
            Type::Parameter { .. } | Type::PackMember { .. }
        ) {
            return false;
        }
        self.defer_member(origin, at);
        true
    }

    /// GEN-7, TYPE-16a: a property of the delta of a `V?`, read or given to its
    /// constructor. Where a generic parameter can make V no ordinary value,
    /// the `?` marks omission and the delta has V's own properties, so each
    /// instance judges the use again.
    pub(super) fn defer_optional_delta(
        &self,
        of: &Type,
        origin: Option<(crate::body::OwnerId, crate::body::Use)>,
        at: Location,
    ) {
        let Type::Nullable(payload) = of else { return };
        if matches!(**payload, Type::Parameter { .. } | Type::PackMember { .. }) {
            // In a hook a bare T is left to the shape of the input it is read
            // from (`node_endpoint_reads`).
            if self.modes.hook().is_none() {
                self.defer_member_where(Need::Omission, origin, at);
            }
        } else if crate::declared::names_parameter(payload) {
            self.defer_member(origin, at);
        }
    }

    /// Leaves the member written at `at` to the instances of the declaration.
    fn defer_member(&self, origin: Option<(crate::body::OwnerId, crate::body::Use)>, at: Location) {
        self.defer_member_where(Need::Always, origin, at);
    }

    /// [`Typer::defer_member`], to the instances that `need` names: every one,
    /// or those where a `?` marks omission.
    fn defer_member_where(
        &self,
        need: Need,
        origin: Option<(crate::body::OwnerId, crate::body::Use)>,
        at: Location,
    ) {
        if self.env.signature.generics.is_empty()
            || !self.env.instance().is_empty()
            || self.modes.reading_default()
            || self.modes.type_query()
        {
            return;
        }
        let declaration = self.env.declaration.typing_owner();
        if self.modes.expecting() {
            if let Some(origin) = origin {
                self.env.program.defer_line_to_instances(
                    declaration,
                    origin,
                    crate::obligations::Entry::ResultUse,
                    at,
                );
            }
            return;
        }
        if need == Need::Omission {
            self.env.program.defer_omission_to_instances(
                declaration,
                origin.map_or((declaration, None), |(owner, used)| (owner, Some(used))),
                crate::obligations::Entry::ResultUse,
                at,
            );
            return;
        }
        match origin {
            Some(origin) => self.env.program.defer_to_instances(
                declaration,
                origin,
                crate::obligations::Entry::ResultUse,
                at,
            ),
            None => self.env.program.defer_body_to_instances(
                declaration,
                crate::obligations::Entry::ResultUse,
                at,
            ),
        }
    }

    /// Resolve a member against a known value, retaining its implicit reads.
    pub(super) fn member_value(
        &mut self,
        mut base: Expr,
        name: &str,
        at: Location,
        variant_proven: bool,
        origin: Option<(crate::body::OwnerId, crate::body::Use)>,
        request: (Option<&Type>, bool),
    ) -> (ExprKind, Type) {
        let writing = request.1;
        // GEN-19e unwraps built-in projections. Other names on a
        // wrapped memberless type can select a candidate on the whole.
        if matches!(base.ty, Type::Result { .. } | Type::Nullable(_))
            && !matches!(name, "value" | "error")
            && super::places::missing_member(&base.ty, name, at).is_some()
        {
            return self.candidate_member(base, name, at, origin, request);
        }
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
                    let variant_proven = variant_proven && self.proof_binding(&base).is_some();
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
                // `removed`, each a `set<K>`". Known layouts (`delta<T?>`,
                // `delta<atomic<T?>>`, collections, structs) check here;
                // unresolved layouts defer to each instance.
                Type::Delta(of) if self.env.program.delta_properties(of).is_none() => {
                    self.defer_dependent_member(of, origin, at);
                    return (ExprKind::Unread, Type::Unknown);
                }
                Type::Delta(of) => {
                    let of = of.clone();
                    self.defer_optional_delta(&of, origin, at);
                    return self.delta_property(base, name, at, &of);
                }
                _ => break,
            }
        }
        // TYPE-2, TYPE-24: a scalar with properties has no other member.
        if let Type::Scalar(scalar) = base.ty
            && !scalar.properties().is_empty()
        {
            return self.scalar_member(base, scalar, name, at, writing);
        }
        // TYPE-9: "`atomic<V>` stops expansion at a complete ordinary
        // V": an `atomic<Quote>` holds whole quotes, and its field is
        // the field of each, itself an atomic of the field's type, as
        // complete as the quote it is read from.
        // TYPE-14: omission belongs to the input, not its published atomic.
        let (whole, atomic) = match base.ty.omission_removed() {
            Type::Atomic(payload) => (&**payload, true),
            other => (other, false),
        };
        let Type::Named {
            module,
            declaration,
            widths,
            arguments,
            kind,
            ..
        } = whole
        else {
            let part = Part::Member(name, origin, writing);
            let Some(stated) = self.known_part(&base, &part, at, request.0) else {
                return (ExprKind::Unread, Type::Unknown);
            };
            if self.defer_dependent_member(whole, origin, at)
                || matches!(base.kind, ExprKind::DeferredMember { .. })
                || super::children::dependent_projection(&base)
            {
                let (kind, _) = self.deferred_member(base, name, at, variant_proven, request);
                return (kind, stated);
            }
            return self.candidate_member(base, name, at, origin, request);
        };
        if *kind == NamedKind::Enum {
            return self.candidate_member(base, name, at, origin, request);
        }
        if atomic && *kind != NamedKind::Struct {
            return (ExprKind::Unread, Type::Unknown);
        }
        // NATIVE-6: "`value.property` reads one as an ordinary value."
        if let Some(Detail::Native(native)) = program.modules[*module].details.get(*declaration) {
            return self.native_property(base, native, name, at);
        }
        let Some(Detail::Struct(read)) = program.modules[*module].details.get(*declaration) else {
            return (ExprKind::Unread, Type::Unknown);
        };
        let Some(member) = read.members.iter().position(|member| member.name == name) else {
            self.results.diagnostics.emit(
                error(
                    Category::Name,
                    codes::MEMBER_UNKNOWN,
                    at,
                    format!("`{}` has no field `{name}`", base.ty),
                    "EXPR-7",
                )
                .seeking(name, Among::Members(*module, *declaration)),
            );
            return (ExprKind::Unread, Type::Unknown);
        };
        // The field's type, with the value's generic arguments in
        // place. A pack takes the arguments its neighbours leave
        // (GEN-10); where they are not known, neither is it.
        let ty = program
            .specialized_member(read, arguments, widths.as_deref(), member)
            .unwrap_or(Type::Unknown);
        let own: Vec<Location> = read.generics.iter().map(|generic| generic.at).collect();
        let ty = placed(ty, &own);
        let ty = self.struct_field_read_type(&base, ty, atomic);
        let kind = ExprKind::Field {
            base: Box::new(base),
            member,
        };
        (kind, ty)
    }

    /// TYPE-9 and TYPE-11: the field type published or held by this base.
    fn struct_field_read_type(&self, base: &Expr, ty: Type, atomic: bool) -> Type {
        if atomic {
            // TYPE-9: an inferred field may become a scalar. Where
            // even its shape is open, wait to decide whether it is atomic.
            match &ty {
                Type::Unknown | Type::Hole => ty,
                Type::Nullable(payload) | Type::Delta(payload) if payload.is_untold() => {
                    (**payload).clone()
                }
                _ => Type::atomic(ty),
            }
        } else if self.ordinary_field_read(base) {
            // TYPE-4, TYPE-9: on an ordinary struct value, an `atomic<V>`
            // field holds the ordinary value `V` (and `atomic<V>?` holds `V?`),
            // and a window field the list of the values held (TYPE-11).
            held_type(self.env.program, &ty)
        } else {
            ty
        }
    }

    /// NATIVE-6: a property of a native type, read as an ordinary value.
    fn native_property(
        &mut self,
        base: Expr,
        native: &crate::types::NativeType,
        name: &str,
        at: Location,
    ) -> (ExprKind, Type) {
        let Some(member) = native
            .properties
            .iter()
            .position(|property| property.name == name)
        else {
            self.results.diagnostics.emit(
                error(
                    Category::Name,
                    codes::MEMBER_UNKNOWN,
                    at,
                    format!("`{}` has no property `{name}`", base.ty),
                    "NATIVE-6",
                )
                .seeking(name, among_members(&base.ty)),
            );
            return (ExprKind::Unread, Type::Unknown);
        };
        let ty = native.properties[member].ty.clone();
        let kind = ExprKind::Field {
            base: Box::new(base),
            member,
        };
        (kind, ty)
    }

    /// The member `name` of `base`, a `scalar` that has properties: a date or
    /// clock property (TYPE-2, core's IDX-8), or `is_contiguous` of a `bytes`
    /// (TYPE-24, condition 2). GEN-19, condition 6: it has no other.
    fn scalar_member(
        &mut self,
        base: Expr,
        scalar: Scalar,
        name: &str,
        at: Location,
        writing: bool,
    ) -> (ExprKind, Type) {
        let Some((member, property)) = scalar.property(name) else {
            let rule = scalar.properties()[0].rule();
            let names = scalar.properties().iter().map(|property| property.name());
            let of = format!("`{}`", scalar.as_str());
            self.results.diagnostics.emit(
                error(
                    Category::Name,
                    codes::MEMBER_UNKNOWN,
                    at,
                    format!("`{}` has no property `{name}`", scalar.as_str()),
                    rule,
                )
                .seeking(name, among_names(of, "a property", names)),
            );
            return (ExprKind::Unread, Type::Unknown);
        };
        // An assigned property is `binding.immutable` whatever holds it.
        if !writing {
            self.check_connection_read(&base, Projection::Property);
        }
        let kind = ExprKind::Field {
            base: Box::new(base),
            member,
        };
        (kind, property.ty())
    }

    /// GEN-19: ask the candidates of the call that a dot denotes.
    fn candidate_member(
        &mut self,
        base: Expr,
        name: &str,
        at: Location,
        origin: Option<(crate::body::OwnerId, crate::body::Use)>,
        (expected, writing): (Option<&Type>, bool),
    ) -> (ExprKind, Type) {
        let unread = (ExprKind::Unread, Type::Unknown);
        let Some(report) = super::places::missing_member(&base.ty, name, at) else {
            return unread;
        };
        // GEN-20e: a direct write selects no getter. Core declares no setter.
        if writing {
            self.results.diagnostics.emit(report);
            return unread;
        }
        let missing = |typer: &mut Self| {
            if let Some(report) = typer.missing_read(&base, name, at) {
                typer.results.diagnostics.emit(report);
            }
            (ExprKind::Unread, Type::Unknown)
        };
        let Some(operator) = self
            .selection
            .identity(self.env.program, CoreName::GetAttr.identity())
        else {
            return missing(self);
        };
        let operands = self.member_operands(operator, origin);
        let Some((value_source, name_source, projection_at)) = operands else {
            return missing(self);
        };
        if self.value_candidates(operator).is_empty() {
            return missing(self);
        }
        let name = written_name(name, at);
        let given = vec![
            Given::read(0, value_source.retain(), base),
            Given::read(1, name_source.retain(), name),
        ];
        // GEN-5c: lifting marks the whole projection, while selection
        // diagnoses it at the member's name.
        let lifted = self.modes.lifts_call(projection_at).then_some(at);
        self.with_position(Modes::LIFTED_CALL, lifted, |typer| {
            let called = (operator, CoreName::GetAttr.identity());
            typer.call_part(called, given, at, expected)
        })
    }

    /// GEN-19: the value and the name that a member read gives the call it is,
    /// and where the read stands, by a dot or by a written `getattr_`.
    fn member_operands(
        &self,
        operator: OperatorRef,
        origin: Option<(crate::body::OwnerId, crate::body::Use)>,
    ) -> Option<(Written<'a>, Written<'a>, Location)> {
        let (owner, used) = origin?;
        let source = self.env.program.operand_use(owner, used);
        if let (Some(base), Some(key)) =
            (source.operand(Operand::Base), source.operand(Operand::Key))
        {
            return Some((base, key, source.at()));
        }
        let named = [operator.declaration];
        let found = (operator.module, named.as_slice());
        let (_, base, key) = self.projection_operands(source, CoreName::GetAttr, found)?;
        Some((base, key, source.at()))
    }

    /// True when reading a field of `base` reads an ordinary struct value
    /// rather than a temporal connection or a hook's input/`out` endpoint.
    fn ordinary_field_read(&self, base: &Expr) -> bool {
        if self.modes.hook().is_some() {
            self.steps_of(base).is_none() && !self.rooted_at_out(base)
        } else if !self.modes.graph() || self.env.testing() {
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
            widths,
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
            .specialized_member(read, arguments, widths.as_deref(), position)
            .unwrap_or(Type::Unknown);
        let own: Vec<Location> = read.generics.iter().map(|generic| generic.at).collect();
        let placed_ty = placed(specialized, &own);
        is_atomic_field(&placed_ty) || placed_ty.is_untold()
    }

    /// `base[index]`: an element of a list, a tuple, a `str`, a `bytes` or
    /// a window, or the value a dictionary has for a key (EXPR-7; ERR-6: "Ordinary/atomic
    /// dictionary brackets ... are strict point-in-time reads"), or a
    /// pack entry under a constant key (FN-19).
    /// A program's candidate reads any other type (GEN-19), and is asked for
    /// the type `expected` of the place. `publishes_list` marks the
    /// destination of a direct publication (TIME-7).
    pub(super) fn index(
        &mut self,
        node: Written<'_>,
        expected: Option<&Type>,
        publishes_list: bool,
    ) -> (ExprKind, Type) {
        let (Some(base), Some(index)) = (node.operand(Operand::Base), node.operand(Operand::Key))
        else {
            return (ExprKind::Unread, Type::Unknown);
        };
        let root = base.ungrouped();
        if let Some(named) = self.pack_named(root) {
            self.retain_read(Read::Pack, node.at(), node);
            if root.slices() && !self.check_pack_slice(root) {
                return (ExprKind::Unread, Type::Unknown);
            }
            // FN-19d: an entry of a slice is one of the parameter pack.
            let slice = self.sliced_pack(root);
            let pack = (slice.as_ref()).map_or_else(|| self.pack_origin(named), |of| of.origin);
            if self.flow.bound_packs().contains_key(&pack) {
                return self.bound_pack_entry(pack, named, node, index);
            }
            let (kind, ty) = match &slice {
                Some(slice) => self.sliced_entry(slice, root, index),
                None => self.pack_entry(pack, named, index),
            };
            let at = node.at();
            if matches!(kind, ExprKind::DeferredPackRead) && self.connected_pack(root).is_some() {
                self.pack_connections.insert(at);
            }
            let input = self.is_temporal_input(pack);
            let child = self.reads_children()
                && (self.continues_chain(node, &ty) || self.names_fields(node, &ty));
            if !matches!(kind, ExprKind::Unread)
                && input
                && !child
                && self.modes.naming() != Some(root.at())
                // ERR-14: an inferred `let` holds the entry's endpoint and reads
                // nothing. Each use of its name is judged ([`Typer::hold_entry`]).
                && self.modes.binding_child() != Some(at)
            {
                // FN-19 selects one input. In a hook its payload has
                // the same admission and lifecycle requirements (TIME-1,
                // TIME-4, TIME-5) as a non-packed input.
                // Before fitting, a position from the pack's end stays so.
                let key = match &kind {
                    ExprKind::PackEntry { key, .. } => Some(EntryKey::Key(key.clone())),
                    _ => self.entry_key(pack, node),
                };
                // Check entry admission even when the shape is unfitted. A
                // guard on a child of that entry decides the projection's
                // here or leaves it to the instance, which sees the child.
                let guarded_projection = matches!(kind, ExprKind::DeferredPackRead)
                    && ty.is_untold()
                    && self.env.inputs.pack_inputs.is_none()
                    && self.deferred_child_read(node, pack, key.as_ref());
                // An unresolved key or shape can affect what admits the
                // read. Its instance decides it where both are known.
                if !guarded_projection
                    && (key.is_some()
                        || !matches!(self.modes.hook(), Some(Hook::When | Hook::Stop)))
                {
                    // TIME-7: passing on a fixed-list input uses its delta's
                    // admission. A whole copy still needs all_valid (TIME-1).
                    let passes_on = self.reads_children()
                        && !self.is_reference(pack)
                        && publishes_list
                        && expected == Some(&ty);
                    let needs_all_valid = !passes_on && super::children::read_whole_all_valid(&ty);
                    self.pack_input_read(pack, key, node, needs_all_valid);
                }
                self.signal_read(pack, at, Some((&ty, node.text())));
            }
            // FN-20: a node's condition reads an entry as a hook does,
            // its payload (FN-12, TYPE-11).
            let ty = if input && (self.modes.hook().is_some() || self.node_condition()) {
                hook_payload_type(super::held::omission_removed(self.env.program, &ty))
            } else {
                ty
            };
            return (kind, ty);
        }
        let base = if self.modes.writing_member() == Some(node.at()) {
            self.projection_base(base)
        } else {
            self.bracket_base(base)
        };
        if !index_collection(owner_shape(&base.ty)) {
            self.keep_brackets(node, expected);
        }
        self.index_of(base, index, None, expected)
    }

    /// What brackets read, where no assignment writes them. GEN-5, GEN-19: a
    /// container that takes its type from its place, `.buy` or
    /// `Box(value: .buy)`, takes it from the candidate, as the argument of the
    /// call by name does. It is then read with nothing expected of it. Any
    /// other is read once.
    fn bracket_base(&mut self, node: Written<'_>) -> Expr {
        let source = node.retain();
        let mark = self.mark();
        let base = self.projection_base(node);
        let clean = self.results.diagnostics.len() == mark.results.diagnostics;
        if clean && !self.typed_in_place(&source, &base)
            || index_collection(owner_shape(&base.ty))
            || written_row(&source)
            || source.projection()
            || self.bracket_operator().is_none()
            || !self.may_reread()
        {
            return base;
        }
        self.take_back(mark, false);
        let mark = self.mark();
        let read = self.read_source(&source, Some(&Type::Unknown));
        if self.results.diagnostics.len() != mark.results.diagnostics {
            return read;
        }
        if self.typed_in_place(&source, &read) {
            // The candidate's reading is the one that stands.
            self.take_back(mark, true);
            return read;
        }
        if self.asks_candidate(&source, &read) {
            return read;
        }
        // What the first reading reported is no candidate's to settle.
        self.take_back(mark, false);
        self.projection_base(node)
    }

    /// GEN-19, condition 5: whether brackets of `base`, written as `source`,
    /// ask the candidates of a program: its type is none of the language's
    /// own, or only a candidate says it.
    fn asks_candidate(&self, source: &SourceUse, base: &Expr) -> bool {
        takes_brackets(&base.ty)
            || matches!(base.ty, Type::Unknown | Type::Hole)
                && !written_row(source)
                && self.typed_in_place(source, base)
    }

    /// GEN-7, GEN-19: keeps the brackets `node`, which a program's candidate
    /// may read: their source, which tells them from a written call, and for
    /// a graph's instance the place they stand in.
    fn keep_brackets(&mut self, node: Written<'_>, expected: Option<&Type>) {
        let at = node.at();
        self.retain_read(Read::Member, at, node);
        if !self.modes.graph() {
            return;
        }
        let kept = KeptBrackets {
            expected: expected.filter(|ty| !no_context(ty)).cloned(),
            lifted: self.modes.lifts_call(at),
            writing: self.modes.writing_member() == Some(at),
        };
        let brackets = self.sources.brackets.get_or_insert_default();
        std::sync::Arc::make_mut(brackets).insert((node.site().owner, at), kept);
    }

    /// The place kept of the brackets at `at` ([`Typer::keep_brackets`]).
    fn kept_brackets(&self, at: Location) -> Option<&KeptBrackets> {
        let owner = self.env.read_root().owner;
        self.sources.brackets.as_ref()?.get(&(owner, at))
    }

    /// GEN-20a: whether the brackets at `at` are kept as an assigned place.
    pub(super) fn assigns_brackets(&self, at: Location) -> bool {
        self.kept_brackets(at).is_some_and(|kept| kept.writing)
    }

    /// Core's `getitem_`, where a program declares a candidate of it.
    fn bracket_operator(&mut self) -> Option<OperatorRef> {
        let operator = self
            .selection
            .identity(self.env.program, CoreName::GetItem.identity())?;
        (!self.value_candidates(operator).is_empty()).then_some(operator)
    }

    /// GEN-19, condition 5: the call of `getitem_` that the brackets around
    /// `index` are, of a `base` whose brackets are not the language's.
    /// `read` is the key where it has been read. `None` leaves them to
    /// [`Typer::check_index_base`]: no candidate is declared, or an
    /// assignment writes them.
    fn candidate_element(
        &mut self,
        base: &Expr,
        index: Written<'_>,
        read: Option<&Expr>,
        (expected, writing): (Option<&Type>, bool),
    ) -> Option<(ExprKind, Type)> {
        let key = index.retain();
        let place = key.parent()?;
        let source = place.operand(Operand::Base)?;
        // An assignment reads nothing (GEN-20e).
        if writing || !self.asks_candidate(&source, base) {
            return None;
        }
        let operator = self.bracket_operator()?;
        let mark = self.mark();
        let given = [
            self.given_as_read(0, source, base.clone()),
            match read {
                Some(read) => self.given_as_read(1, key, read.clone()),
                None => self.give(Key::Position(1), key),
            },
        ];
        // GEN-7: an operand can gain its type from a selection that only an
        // instance of this graph makes. The brackets wait for it.
        if self.modes.graph() && given.iter().any(|given| self.operand_waits(given, false)) {
            self.take_back(mark, false);
            let (key, source) = self.index_key(index, &base.ty);
            self.retain_read(Read::Key, key.at, index.to(source));
            let kind = ExprKind::Index {
                base: Box::new(base.clone()),
                index: Box::new(key),
            };
            return Some((kind, Type::Unknown));
        }
        let called = (operator, CoreName::GetItem.identity());
        Some(self.call_part(called, given.into(), place.at(), expected))
    }

    /// `base[index]` with `base` already read. GEN-19d: a call of
    /// `getitem_` by name reads through here as well, with the index read
    /// too, as `read`, where the call's arguments settled in a graph's
    /// instance (GEN-7). `expected` is asked of a program's candidate alone.
    pub(super) fn index_of(
        &mut self,
        base: Expr,
        index: Written<'_>,
        read: Option<Expr>,
        expected: Option<&Type>,
    ) -> (ExprKind, Type) {
        let writing = self.modes.writing_member().is_some_and(|target| {
            (index.retain().parent()).is_some_and(|place| place.at() == target)
        });
        let request = (expected, writing);
        if let Some(called) = self.candidate_element(&base, index, read.as_ref(), request) {
            return called;
        }
        // ERR-15, ERR-12: what an index is read from expects the T: a
        // result's, and a nullable's of a type that brackets read.
        let base = self.index_receiver(base);
        let readable = self.check_index_base(&base.ty, base.at, writing);
        self.check_element_read(&base);
        let (mut value, source) = match read {
            Some(value) => (value, index.used),
            None => self.index_key(index, &base.ty),
        };
        // ERR-12, ERR-15: the index is fitted first, so a nullable or
        // result index is checked as the payload it reads (FN-3).
        let fitted = self.results.diagnostics.len();
        value = self.fit_index_operand(value, &base.ty);
        if !readable {
            return (ExprKind::Unread, Type::Unknown);
        }
        let part = Part::Element {
            index,
            source,
            key: &value,
            writing,
        };
        let Some(stated) = self.known_part(&base, &part, base.at, expected) else {
            return (ExprKind::Unread, Type::Unknown);
        };
        let ty = if matches!(atomic_payload(&base.ty), Type::Tuple(_)) {
            self.tuple_index(
                &base.ty,
                &mut value,
                Some(index),
                self.results.diagnostics.len() == fitted,
            )
        } else {
            self.check_list_index(&base.ty, &mut value, Some(index));
            index_result(&base.ty, None).cloned().unwrap_or(stated)
        };
        self.retain_read(Read::Key, value.at, index.to(source));
        let kind = ExprKind::Index {
            base: Box::new(base),
            index: Box::new(value),
        };
        (kind, ty)
    }

    /// GEN-7b, GEN-19: what the `requires` makes known of the use `part` of
    /// `base`, where the type of `base` is a type parameter of the declaration
    /// or a member of one of its packs. The use calls `getitem_` or `getattr_`,
    /// and an assignment calls `setitem_` or `setattr_` alone (GEN-20a), so one
    /// that nothing states rejects here, where it is declared: `None`. Each
    /// type that the `requires` lists is judged as the body written with it,
    /// and each instance judges the one it has (GEN-7e). The answer is the type
    /// that a named requirement gives the part, unknown where none does.
    /// A candidate is asked for the type `expected` of the place (GEN-5).
    fn known_part(
        &mut self,
        base: &Expr,
        part: &Part<'_>,
        at: Location,
        expected: Option<&Type>,
    ) -> Option<Type> {
        let expected = expected.filter(|ty| !no_context(ty));
        let of = index_base_shape(&base.ty);
        let declared = match of {
            Type::Parameter { at, .. } => *at,
            Type::PackMember { pack, .. } => *pack,
            _ => return Some(Type::Unknown),
        };
        // A test of a type can select the branch in the instance, where D2
        // judges none of it (GEN-7j, condition 2). A loop's field has the
        // facts of its pass (CTRL-15).
        if !self.env.instance().is_empty()
            || !self.env.generic_locations().contains(&declared)
            || self.modes.reading_default()
            || self.modes.type_query()
            || !self.modes.judges_for_instances()
        {
            return Some(Type::Unknown);
        }
        let text = Type::Scalar(Scalar::Str);
        let (key, writing) = match part {
            Part::Element { key, writing, .. } => (&key.ty, *writing),
            Part::Member(.., writing) => (&text, *writing),
        };
        let written = part_location(part, at);
        // A type listed for `of` may be a wrapper of `of` itself, `T == T?`,
        // or of a parameter whose own types lead back: that is no evidence.
        let proving = (of.clone(), at);
        if self.proving_parts.is_empty() {
            self.known_parts.remove(&written);
        } else if let Some(found) = self.known_parts.get(&written).and_then(|found| {
            found
                .iter()
                .find(|found| found.answers(&base.ty, key, expected, writing))
        }) {
            // The key of an element is read again as the key of each listed
            // type, and several conditions can lead to one type.
            let known = found.known.clone();
            if known.is_none() {
                self.report_unknown_part(of, part, writing, at);
            }
            return known;
        } else if self.proving_parts.contains(&proving) {
            self.report_unknown_part(of, part, writing, at);
            return None;
        }
        let operator = self
            .selection
            .identity(self.env.program, part_identity(part, writing));
        let place = match part {
            Part::Element { index, .. } => index.retain().parent().map(|place| place.at()),
            Part::Member(_, origin, _) => {
                origin.map(|(owner, used)| self.env.program.operand_use(owner, used).at())
            }
        };
        let changing = self.modes.changing_member();
        let wanted = PartUse {
            of,
            operator,
            key,
            expected,
            member: matches!(part, Part::Member(..)),
            writing,
            assigned: writing || changing.is_some() && changing == place,
            value: operator
                .filter(|_| writing)
                .and_then(|operator| self.assigned_value(operator, part)),
        };
        let before = self.known_parts.get(&written).map_or(0, Vec::len);
        self.proving_parts.push(proving);
        let stated = self.states_part(&wanted, &mut |typer: &mut Self, ty| {
            typer.type_has_part((base, ty), part, &wanted, at)
        });
        let mut read_only = Vec::new();
        let known = match stated {
            HasPart::Yes => {
                // TYPE-9: a part of an atomic is an atomic of its own type.
                let atomic = matches!(not_null(Some(&base.ty)), Some(Type::Atomic(_)));
                Some(if atomic {
                    Type::Unknown
                } else {
                    let unwrapped = Expr {
                        ty: of.clone(),
                        ..base.clone()
                    };
                    self.stated_part(&unwrapped, part, &wanted, at)
                })
            }
            HasPart::ReadOnly(types) => {
                read_only = types;
                None
            }
            HasPart::No => {
                (self.candidate_takes_part(base, part, &wanted, at)).then_some(Type::Unknown)
            }
        };
        self.proving_parts.pop();
        let assigned = writing || !read_only.is_empty();
        let found = self.known_parts.entry(written).or_default();
        if known.is_some() {
            // What failed since `of` was asked for may have failed for leading
            // back to it, and is asked again.
            let later = found.split_off(before.min(found.len()));
            found.extend(later.into_iter().filter(|found| found.known.is_some()));
        }
        found.push(KnownPart {
            base: base.ty.clone(),
            key: key.clone(),
            expected: expected.cloned(),
            writing,
            known: known.clone(),
            read_only,
        });
        if known.is_none() {
            self.report_unknown_part(of, part, assigned, at);
        }
        known
    }

    /// GEN-7b: nothing states the use `part` of a value of type `of`. It is
    /// the assignment that nothing states where `writing`.
    fn report_unknown_part(&mut self, of: &Type, part: &Part<'_>, writing: bool, at: Location) {
        let called = part_identity(part, writing);
        let written = match part {
            Part::Element { .. } => "brackets".to_string(),
            Part::Member(name, ..) => format!("member `{name}`"),
        };
        let (does, rules) = if writing {
            ("take an assignment to", "GEN-7, GEN-20")
        } else {
            ("take", "GEN-7, GEN-19")
        };
        self.results.diagnostics.emit(
            error(
                Category::Operator,
                codes::OPERATOR_NO_CANDIDATE,
                at,
                format!("no candidate of `{called}` is known to {does} {written} of `{of}`"),
                rules,
            )
            .with_note(format!(
                "a generic body is checked under its stated requirements (GEN-7): write a type \
                 that has the part, or state the types `{of}` may be, each of which has it"
            )),
        );
    }

    /// GEN-7b, conditions 4 to 7: the type that the named requirements which
    /// state the call of `part` give it: the result of a read, the value that
    /// an assignment gives.
    fn stated_part(
        &mut self,
        base: &Expr,
        part: &Part<'_>,
        wanted: &PartUse<'_>,
        at: Location,
    ) -> Type {
        if wanted.writing {
            return self.stated_part_value(wanted, at).unwrap_or(Type::Unknown);
        }
        let program = self.env.program;
        let Some(operator) = wanted.operator else {
            return Type::Unknown;
        };
        let Some(Detail::Callable(public)) = program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return Type::Unknown;
        };
        self.part_operands(operator, base, part, wanted, at)
            .and_then(|given| self.stated_use((operator, public), &given, (None, None), None))
            .map_or(Type::Unknown, |stated| stated.gives)
    }

    /// The place that `part` is, and what it is a part of.
    fn part_place(&self, operator: OperatorRef, part: &Part<'_>) -> Option<(SourceUse, SourceUse)> {
        match part {
            Part::Element { index, .. } => {
                let place = index.retain().parent()?;
                let source = place.operand(Operand::Base)?;
                Some((place, source))
            }
            Part::Member(_, origin, _) => {
                let source = self.member_operands(operator, *origin)?.0.retain();
                Some((source.parent()?, source))
            }
        }
    }

    /// GEN-20a: the value that the assignment to `part` gives its call. The
    /// statement reads it as the type of the place, so this reading is taken
    /// back.
    fn assigned_value(&mut self, operator: OperatorRef, part: &Part<'_>) -> Option<Given> {
        let (place, _) = self.part_place(operator, part)?;
        let value = place.parent()?.operand(Operand::Value)?;
        let mark = self.mark();
        let read = self.expression(&value, None);
        self.take_back(mark, false);
        Some(Given::read(2, value, read))
    }

    /// The arguments of the call that `part` of `base` is (GEN-19, GEN-20a).
    fn part_operands(
        &self,
        operator: OperatorRef,
        base: &Expr,
        part: &Part<'_>,
        wanted: &PartUse<'_>,
        at: Location,
    ) -> Option<Vec<Given>> {
        let (_, source) = self.part_place(operator, part)?;
        let key = match part {
            Part::Element {
                index, source, key, ..
            } => self.given_as_read(1, index.to(*source).retain(), (*key).clone()),
            Part::Member(name, origin, _) => {
                let (_, written, _) = self.member_operands(operator, *origin)?;
                Given::read(1, written.retain(), written_name(name, at))
            }
        };
        let mut given = vec![Given::read(0, source, base.clone()), key];
        if wanted.writing {
            given.push(wanted.value.clone()?);
        }
        Some(given)
    }

    /// GEN-7b, condition 2: whether a candidate of the operator that a program
    /// declares takes the call that `part` is for every type `base` may have,
    /// as a generic one does. The selection is taken back.
    fn candidate_takes_part(
        &mut self,
        base: &Expr,
        part: &Part<'_>,
        wanted: &PartUse<'_>,
        at: Location,
    ) -> bool {
        let Some(operator) = wanted.operator else {
            return false;
        };
        if self.value_candidates(operator).is_empty() {
            return false;
        }
        let Some(given) = self.part_operands(operator, base, part, wanted, at) else {
            return false;
        };
        let mark = self.mark();
        let reported = self.results.diagnostics.len();
        self.call_part(
            (operator, part_identity(part, wanted.writing)),
            given,
            at,
            wanted.expected,
        );
        let takes = self.results.diagnostics.len() == reported;
        self.take_back(mark, false);
        takes
    }

    /// GEN-3: whether a value of `ty`, in place of `base`, has the part that
    /// `part` uses, by the language or by a candidate. The reading is taken
    /// back.
    fn type_has_part(
        &mut self,
        (base, ty): (&Expr, &Type),
        part: &Part<'_>,
        wanted: &PartUse<'_>,
        at: Location,
    ) -> HasPart {
        // GEN-20b: a hook has a window as the list it holds (TYPE-11).
        let window = matches!(ty.omission_removed(), Type::RollingWindow { .. });
        let base = Expr {
            ty: if window && self.modes.hook().is_some() {
                hook_payload_type(ty)
            } else {
                ty.clone()
            },
            ..base.clone()
        };
        let assigned = wanted.assigned;
        let only_read = || {
            HasPart::ReadOnly(vec![ReadOnlyType {
                ty: ty.clone(),
                given: Vec::new(),
            }])
        };
        // GEN-20b: an element of a `str` or a `bytes` is read and not assigned.
        if assigned
            && matches!(part, Part::Element { .. })
            && matches!(
                index_base_shape(ty),
                Type::Scalar(Scalar::Str | Scalar::Bytes)
            )
        {
            return only_read();
        }
        let mark = self.mark();
        let reported = self.results.diagnostics.len();
        let (kind, read) = match part {
            Part::Element { index, key, .. } => {
                // A key that is already what the type takes is not read again.
                // No candidate says more of one whose type is known.
                let fits = match index_operand(&base.ty) {
                    Some((expected, _)) => expected.without_key_parts() == key.ty,
                    None => takes_brackets(&base.ty) && whole(&key.ty),
                };
                let read = fits.then(|| (*key).clone());
                self.index_of(base.clone(), *index, read, wanted.expected)
            }
            Part::Member(name, origin, writing) => {
                let request = (wanted.expected, *writing);
                self.member_value(base.clone(), name, at, false, *origin, request)
            }
        };
        let has = self.results.diagnostics.len() == reported;
        self.take_back(mark, false);
        if has && assigned {
            let place = Expr {
                kind,
                ty: read,
                ..base.clone()
            };
            if self.read_only_below(&place, &base).is_some() {
                return only_read();
            }
        }
        // The type may be another parameter, whose own types only read it.
        if !has && let Some(found) = self.known_parts.get(&part_location(part, at)) {
            let through: Vec<_> = found
                .iter()
                .flat_map(|found| found.read_only_through(ty))
                .collect();
            if !through.is_empty() {
                return HasPart::ReadOnly(through);
            }
        }
        // A type that has only a setter is assigned and not read (GEN-20e).
        if has || wanted.writing && self.candidate_takes_part(&base, part, wanted, at) {
            HasPart::Yes
        } else {
            HasPart::No
        }
    }

    /// EXPR-1/2, EXPR-7: keep the source the key resolves to, even
    /// when a named key is read before the container.
    pub(super) fn index_key(
        &mut self,
        index: Written<'_>,
        collection: &Type,
    ) -> (Expr, crate::body::Use) {
        let expected = index_operand(collection).map_or(&Type::Unknown, |(ty, _)| ty);
        self.read_source_use(
            &index.retain(),
            Some(&expected.without_key_parts()),
            ExpressionFit::Value,
        )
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
        if matches!(atomic_payload(collection), Type::Dict { .. }) {
            crate::key_types::check_key_value(
                self.env.program,
                expected,
                &value,
                "TYPE-1",
                self.results.diagnostics,
            );
        }
        let expected = &expected.without_key_parts();
        let received = received_type(&value.ty, |_| false);
        if matches!(atomic_payload(collection), Type::Dict { .. })
            && self.modes.graph()
            && self.modes.hook().is_none()
            && matches!(self.omission_removed(received), Type::Atomic(payload)
                if self.admits(expected, payload))
        {
            return self.received(value, |_| false);
        }
        self.fit(value, expected, place)
    }

    /// FN-19 and GEN-17: read an entry under a compile-time key. A
    /// specialization supplies the pack's actual keys and fitted types.
    fn pack_entry(&mut self, pack: usize, named: usize, index: Written<'_>) -> (ExprKind, Type) {
        // EXPR-34, condition 5: whatever its key, the entry's type is a
        // member of the pack where the declaration names its tests.
        if self.modes.naming_tests() {
            // GEN-7c, FN-19a: xs[0] selects the same member in every
            // pass. Only xs[k] should expand with the loop's key.
            let signature = self.env.signature;
            if self.flow.symbolic_key_names().next().is_some()
                && let Some(slot) = type_pack(&signature.parameters[pack], &signature.generics)
                && let Some(member) = self.fixed_pack_member(slot, index)
            {
                return (ExprKind::DeferredPackRead, member);
            }
            return self.pack_member(pack, index);
        }
        let (wanted, key) = match self.pack_entry_key(index) {
            PackEntryKey::Known(wanted, key) => (wanted, key),
            PackEntryKey::Deferred => return self.deferred_pack_entry(pack),
            PackEntryKey::Rejected => return (ExprKind::Unread, Type::Unknown),
        };
        let unread = (ExprKind::Unread, Type::Unknown);
        let Some(inputs) = &self.env.inputs.pack_inputs else {
            // TYPE-18: an instance reread can have the type pack alone.
            // The query needs no value or runtime slot for the entry.
            if self.modes.type_query()
                && let Some(ty) = self.queried_pack_entry(pack, &key.value)
            {
                return (ExprKind::DeferredPackRead, ty);
            }
            return self.deferred_pack_entry(pack);
        };
        // GEN-17a, condition 5, FN-19, condition 1: in a pack declared by
        // position (`...T` or `...Ts`), a position below zero counts from the
        // end; in a pack declared with braces (`...{...}`), a key stays a key.
        let positional = self
            .env
            .signature
            .parameters
            .get(pack)
            .is_some_and(|parameter| parameter.pack == Some(Pack::Positional));
        let wanted = match (&wanted, &key.value) {
            (None, ConstantValue::Int(position)) if positional && *position < 0 => {
                let count = inputs
                    .values
                    .iter()
                    .filter(|input| input.parameter == pack)
                    .count();
                crate::hir::resolve_index(*position, count).map(PackKey::Position)
            }
            _ => wanted,
        };
        let entry = wanted.as_ref().and_then(|key| {
            inputs
                .values
                .iter()
                .find(|input| input.parameter == pack && input.key == *key)
        });
        let Some(entry) = entry else {
            // FN-19, GEN-8: a branch trial has no entries for a retained
            // or homogeneous pack. Defer just this read, keeping the other
            // inputs available to the surrounding expression.
            if self.env.inputs.partial_pack_entries
                && !inputs.values.iter().any(|input| input.parameter == pack)
            {
                return self.deferred_pack_entry(pack);
            }
            self.pack_member_fault(
                index.at(),
                &MemberFault::Missing {
                    pack: self.flow.locals()[named].name.clone(),
                    key,
                },
            );
            return unread;
        };
        (entry.read(pack), entry.ty.clone())
    }

    /// FN-19d, condition 1: the entry of `slice`, written `named`, at a
    /// constant position, which counts from 0 and, below zero, from its end.
    fn sliced_entry(
        &mut self,
        slice: &PackSlice,
        named: Written<'_>,
        index: Written<'_>,
    ) -> (ExprKind, Type) {
        // As `pack_entry` of the whole pack.
        if self.modes.naming_tests() {
            return self.pack_member(slice.origin, index);
        }
        let key = match self.pack_entry_key(index) {
            PackEntryKey::Known(_, key) => key,
            PackEntryKey::Deferred => return self.deferred_sliced_entry(slice.origin),
            PackEntryKey::Rejected => return (ExprKind::Unread, Type::Unknown),
        };
        let (Some(inputs), Some(taken)) = (&self.env.inputs.pack_inputs, &slice.taken) else {
            return self.deferred_sliced_entry(slice.origin);
        };
        let of = match key.value {
            ConstantValue::Int(position) => crate::hir::resolve_index(position, taken.len()),
            _ => None,
        };
        let Some(entry) = of.map(|of| &inputs.values[taken[of]]) else {
            let pack = named.text().to_owned();
            self.pack_member_fault(index.at(), &MemberFault::Missing { pack, key });
            return (ExprKind::Unread, Type::Unknown);
        };
        (entry.read(slice.origin), entry.ty.clone())
    }

    /// An entry of a slice of `pack` that only an instance selects. In a hook
    /// a child of an input is known by its entry (TIME-1), so there one that
    /// has children has no type until then.
    fn deferred_sliced_entry(&self, pack: usize) -> (ExprKind, Type) {
        let (kind, ty) = self.deferred_pack_entry(pack);
        if self.is_temporal_input(pack) && self.reads_children() && super::children::collection(&ty)
        {
            return (kind, Type::Unknown);
        }
        (kind, ty)
    }

    /// FN-19, GEN-17: the unspecialized parameter identifies the type
    /// pack even after substitution has erased the name of its slot.
    fn queried_pack_entry(&self, pack: usize, key: &ConstantValue) -> Option<Type> {
        let types = self.env.inputs.type_packs?;
        let generic = self.declared_type_pack(pack)?;
        let parameter = &self.env.signature.parameters[pack];
        let (_, entries) = types.bindings().iter().find(|(at, entries)| {
            *at == generic.at && entries.forwarded_from.is_none() && !entries.infer_from_arguments
        })?;
        entries
            .member_at(key, parameter.pack == Some(Pack::Positional))
            .cloned()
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
        let Some(BoundPack::Entries(entries)) = self.flow.bound_packs().get(&pack) else {
            return (ExprKind::DeferredPackRead, Type::Unknown);
        };
        let local = wanted.and_then(|key| {
            entries
                .iter()
                .find_map(|(entry, local, _)| (*entry == key).then_some(*local))
        });
        if let Some(local) = local {
            let value = self.read_local(local, &node.retain());
            (value.kind, value.ty)
        } else {
            self.pack_member_fault(
                index.at(),
                &MemberFault::Missing {
                    pack: self.flow.locals()[named].name.clone(),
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
        let value = self.in_this_pass(&source);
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
            // GEN-7j: each pass of the instance supplies the range's value.
            _ if value.names_one_of(&self.pending_pass_names().collect::<Vec<_>>()) => {
                return PackEntryKey::Deferred;
            }
            _ if (self.env.inputs.pack_inputs.is_none()
                || self.env.inputs.partial_pack_entries)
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
                .is_some_and(|local| self.flow.unrolled_range_bindings().contains(&local))
        }) {
            return false;
        }
        let value = self.expression_use(index, None);
        matches!(value.ty, Type::Scalar(Scalar::Str | Scalar::I64))
            && self.is_fixed(&value, self.flow.unrolled_range_bindings())
    }

    /// The entry `index` of `pack`, of the type that the declaration gives it.
    fn pack_member(&self, pack: usize, index: Written<'_>) -> (ExprKind, Type) {
        let signature = self.env.signature;
        let of = &signature.parameters[pack];
        let Some(place) = type_pack(of, &signature.generics) else {
            return self.deferred_pack_entry(pack);
        };
        // GEN-17: retain the iteration binding, so an each over
        // this pack can supply the operation for this entry.
        let pack = signature.generics[place].at;
        let key = self
            .local_use(index)
            .map(|id| &self.flow.locals()[id])
            .filter(|local| self.flow.symbolic_pack(local.at) == Some(pack))
            .map_or(ConstantValue::Unknown, |local| ConstantValue::Parameter {
                name: local.name.clone(),
                at: local.at,
            });
        let of = (pack, signature.generics[place].name.as_str());
        let member = pack_member_at(of, index.text().trim(), key);
        (ExprKind::DeferredPackRead, member)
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

    /// EXPR-7, GEN-19: brackets read a type whose elements stand in an order,
    /// a dictionary, or a type that a candidate reads. False where the
    /// shape of `ty` is known and is none of them, which is reported.
    pub(super) fn check_index_base(&mut self, ty: &Type, at: Location, writing: bool) -> bool {
        let Some(report) = missing_element(ty, at, writing) else {
            return true;
        };
        self.results.diagnostics.emit(report);
        false
    }

    /// GEN-19e, condition 3: "In composition, a read ... of an element of a
    /// `str`, a `bytes` or a window, from a connection of the `T?` or the
    /// `result<T, error>` of one of these types rejects (`type.mismatch`,
    /// ERR-15), but where a null test has proved the binding a T (ERR-12)."
    /// None of the three has a child for the graph to select instead. A
    /// proved binding is a T already, so `base` holds no such read of it.
    pub(super) fn check_element_read(&mut self, base: &Expr) {
        // TYPE-9, ERR-12: an atomic of a nullable composite publishes the
        // null itself. It has no child to select through the nullable.
        if let Type::Atomic(payload) = base.ty.omission_removed()
            && let Type::Nullable(inner) = &**payload
            && index_collection(inner)
            && self.composes(base)
        {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                base.at,
                format!(
                    "an element of `{}` needs a non-null payload: read it in a node",
                    base.ty
                ),
                "GEN-19",
            ));
            return;
        }
        if matches!(
            atomic_payload(&base.ty),
            Type::Scalar(Scalar::Str | Scalar::Bytes) | Type::RollingWindow { .. }
        ) {
            self.check_connection_read(base, Projection::Element);
        }
    }

    /// GEN-19e, GEN-21h: follow implicit reads back to the connection
    /// that supplied them. A result has no structural children (TYPE-13).
    pub(super) fn check_connection_read(&mut self, base: &Expr, projection: Projection) -> bool {
        if !matches!(
            base.kind,
            ExprKind::NullRead { .. } | ExprKind::Raised { .. }
        ) || !self.composes(base)
        {
            return true;
        }
        let mut given = base;
        let mut raised = false;
        loop {
            match &given.kind {
                ExprKind::NullRead { value, .. } => given = value,
                ExprKind::Raised { result, .. } => {
                    // ERR-5: an incompatible failure already has its report.
                    if matches!(&result.ty, Type::Result { error, .. } if **error != Type::Error) {
                        return false;
                    }
                    raised = true;
                    given = result;
                }
                _ => break,
            }
        }
        if !raised && matches!(projection, Projection::Children) {
            return true;
        }
        self.reject_connection_read(base.at, &given.ty, &base.ty, projection);
        false
    }

    /// GEN-19e, GEN-21h: say that a connection of `given` has no `read` to
    /// project in composition, and that a node can read it.
    pub(super) fn reject_connection_read(
        &mut self,
        at: Location,
        given: &Type,
        read: &Type,
        projection: Projection,
    ) {
        let (action, rule) = match projection {
            Projection::Element => ("an element is read from", "GEN-19"),
            Projection::Property => ("a property is read from", "GEN-19"),
            Projection::Slice | Projection::Children => ("a slice is taken of", "GEN-21"),
        };
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::TYPE_MISMATCH,
            at,
            format!(
                "this is a connection of `{}`, and {action} a `{}`: \
                 read it in a node, which says what a null or a failure does",
                given, read
            ),
            rule,
        ));
    }

    /// EXPR-7, GEN-21 and GEN-33: fixed list reads and writes count
    /// negative indices from the end, including through an atomic wrapper.
    pub(super) fn check_list_index(
        &mut self,
        base: &Type,
        index: &mut Expr,
        written: Option<Written<'_>>,
    ) {
        let Type::List { size, .. } = index_base_shape(base) else {
            return;
        };
        // GEN-19d, GEN-21a, IDX-6: carry the proven position through
        // either spelling so lowering can select a child directly. The
        // constant reader leaves overflowing arithmetic to NUM-2.
        let fold =
            self.in_composition() && matches!(base, Type::List { .. }) && index.ty == *INTEGER;
        if size.is_none() && !fold {
            return;
        }
        let length = match size.as_ref().map(|size| &size.value) {
            Some(ConstantValue::Int(length)) if *length >= 0 => Some(*length),
            _ => None,
        };
        let Ok(ConstantValue::Int(position)) = self.constant_index(index, written) else {
            // CTRL-16: a range's name is a constant index in each pass,
            // though one reading of the body stands for all of them.
            if let Some(length) = length
                && let Some(node) = self.index_source(index, written).map(Written::retain)
            {
                self.check_range_index(index, &node, length);
            }
            return;
        };
        if fold {
            index.kind = ExprKind::Literal(Value::Int(position));
        }
        if let Some(length) = length
            && !(-length..length).contains(&position)
        {
            self.report_list_index(index.at, position, length);
        }
    }
}

/// GEN-19, condition 3: the name of a member, as the `str` its call is given.
fn written_name(name: &str, at: Location) -> Expr {
    Expr {
        kind: ExprKind::Literal(Value::Str(name.to_owned())),
        ty: Type::Scalar(Scalar::Str),
        at,
        category: ValueCategory::Value,
        widened: false,
    }
}

/// An FN-19 key can name a module constant that the constant reader
/// has not evaluated, directly or in arithmetic or string concatenation.
fn named_key(value: &ConstantValue) -> bool {
    match value {
        ConstantValue::Named { .. } => true,
        ConstantValue::Unary(_, operand)
        | ConstantValue::Field(operand, _, _)
        | ConstantValue::Compared(operand, _) => named_key(operand),
        ConstantValue::Binary(_, left, right) | ConstantValue::Entry(left, right, _) => {
            named_key(left) || named_key(right)
        }
        ConstantValue::Choice(parts) => parts.iter().any(named_key),
        _ => false,
    }
}

impl KnownPart {
    /// Whether this is the answer for a value of type `base`, in a place of
    /// type `expected`.
    fn answers(&self, base: &Type, key: &Type, expected: Option<&Type>, writing: bool) -> bool {
        self.base == *base
            && self.key == *key
            && self.expected.as_ref() == expected
            && self.writing == writing
    }

    /// The types that only read the part (GEN-20b) of those that `ty` can be,
    /// where it is the parameter that this is the answer for, or wraps it.
    fn read_only_through(&self, ty: &Type) -> Vec<ReadOnlyType> {
        let of = index_base_shape(&self.base);
        if of != index_base_shape(ty) {
            return Vec::new();
        }
        let through = |found: &ReadOnlyType| {
            // A wrapper of it is no other type: each would double the list.
            if found.is_unlisted() {
                return ReadOnlyType::unlisted();
            }
            let mut given = found.given.clone();
            let ty = match of {
                Type::Parameter { at, .. } => {
                    let argument = Argument::Type(found.ty.clone());
                    let ty = substitute_within(ty, &[(*at, &argument)]);
                    given.push((*at, argument));
                    ty
                }
                Type::PackMember { pack, key, .. } => {
                    let member = |of, _: &str, index: &Constant| {
                        (of == *pack && index == key).then(|| found.ty.clone())
                    };
                    substitute_with_members(ty, &[], &member, weight(&found.ty))
                }
                _ => ty.clone(),
            };
            ReadOnlyType { ty, given }
        };
        self.read_only.iter().map(through).collect()
    }
}

/// Whether `node` writes a list or a tuple out, whose brackets are the
/// language's own whatever its entries are (GEN-19, condition 7).
fn written_row(node: &SourceUse) -> bool {
    matches!(
        node.ungrouped().view().aggregate(),
        Some(Aggregate::Sequence | Aggregate::Product)
    )
}

/// Where `part` is written: its index, or its name at `at`.
fn part_location(part: &Part<'_>, at: Location) -> Location {
    match part {
        Part::Element { index, .. } => index.at(),
        Part::Member(..) => at,
    }
}

/// The identity that a use of `part` calls (GEN-19), or an assignment to it
/// (GEN-20a).
fn part_identity(part: &Part<'_>, writing: bool) -> &'static str {
    match (part, writing) {
        (Part::Element { .. }, false) => CoreName::GetItem.identity(),
        (Part::Element { .. }, true) => "setitem_",
        (Part::Member(..), false) => CoreName::GetAttr.identity(),
        (Part::Member(..), true) => "setattr_",
    }
}

/// EXPR-7: what type a bracket index must have for each collection.
pub(super) fn index_operand(ty: &Type) -> Option<(&Type, &'static str)> {
    match atomic_payload(ty) {
        Type::List { .. } => Some((INTEGER, "the index of a list")),
        Type::Tuple(_) => Some((INTEGER, "the index of a tuple")),
        Type::Dict { key, .. } => Some((key, "the key of the dictionary")),
        Type::RollingWindow { .. } => Some((INTEGER, "the index of a window")),
        Type::Scalar(Scalar::Str) => Some((INTEGER, "the index of a `str`")),
        Type::Scalar(Scalar::Bytes) => Some((INTEGER, "the index of a `bytes`")),
        _ => None,
    }
}

/// True when a value of `ty` has members that `value.member` reads: a
/// struct's fields, a native type's or a scalar's properties, a result's
/// payloads, an error's and its context's parts, and a delta's properties. An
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
    ) || !ty.scalar_properties().is_empty()
}
