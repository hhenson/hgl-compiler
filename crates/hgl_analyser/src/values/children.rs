//! The read of a child of a type with children, and the endpoint a child
//! is. Part of the typing pass ([`super`]): a node's hooks read a temporal
//! input's children here.
//!
//! TIME-1: "A child of a type with children (TIME-9), an element, a field
//! or an entry, is an endpoint whether or not it is valid: `parts[1]` is
//! given to `valid` and passed on as a connection while it is invalid. In
//! a hook, a read of a child's value, or of its `delta_value`, requires
//! that child's admission: `all_valid(parts)` admits every child, but for
//! one read whole as a struct, a tuple or a fixed list (below),
//! `valid(parts[1])` or `valid(quote.bid)` that one, and `valid(parts)`
//! none (TIME-4). Where the read names its child when the program is
//! compiled, at a constant index or a field, one that is not admitted
//! rejects (`payload.unguarded`). Elsewhere, `parts[i]`, it is checked
//! when it runs: a child that is not valid fails it (`value.unset_read`),
//! or gives an `err` where its place takes a `result` and null where it
//! takes a `T?` (ERR-14)."
//!
//! A child's `delta_value` is an endpoint operation on it, and is judged
//! where the operation is read ([`Typer::child_operation`]).

use super::children;
use super::constants::INTEGER;
use super::modes::Initializer;
use super::modes::Modes;
use super::{SourceUse, Written};
use crate::body::{
    Term,
    terms::{CollectionMode, CoreName, Head, IterationKind, Literal, Operand, Policy},
    walk::Edge,
};
use crate::hir;
use crate::layout_queries::LayoutChecks;
use crate::values::operands::SourceOperands;
use crate::values::written::OperandUses;
use hgl_diagnostics::{Category, Location};

use super::fit::{field_value_type, is_atomic_field, not_null, nullable};
use super::held::{held_type, ordinary_place};
use super::member_calls::MemberName;
use super::read_state::{
    ChildOrigin, ChildPath, DeferredProof, EntryKey, Length, LengthConstraints, LengthTerm,
    LiftedChild, Step, WrittenStep, may_prefix,
};
use super::references::RefRead;
use super::{BOOL, Fact, Read, Typer};
use crate::constant::Fault;
use crate::declared::agree;
use crate::hir::{
    BinaryOperator, EndpointOperation, Expr, ExprKind, HeldEntry, Hook, LabelValue, Local, LocalId,
    PackEndpointSelection, PackKey, ValueCategory,
};

use crate::program::{LocalKind, Program};
use crate::types::{ConstantValue, Detail, NamedKind, Pack, Scalar, Type};
use crate::{codes, error};

impl ChildPath {
    /// The root of one selected input, rather than the whole pack.
    pub(super) fn pack_entry(input: LocalId, entry: EntryKey) -> Self {
        Self {
            input,
            entry: Some(entry),
            steps: Vec::new(),
        }
    }

    /// The collection the child is of: the path less its last step.
    pub(super) fn parent(&self) -> ChildPath {
        let mut steps = self.steps.clone();
        steps.pop();
        ChildPath {
            input: self.input,
            entry: self.entry.clone(),
            steps,
        }
    }
}

/// What a child of a temporal input is, as the program names it.
pub(super) enum Child {
    /// Named when the program is compiled: each step is a field or a
    /// constant.
    Named(ChildPath),
    /// Known only when the program runs: a step's index is no
    /// constant, `parts[i]`.
    Runtime,
}

/// True where the temporal form of `ty` has children valid on their own
/// (TIME-9): "a list, a tuple, a struct and a dictionary". An
/// `atomic<V>` holds whole values, and has none (TYPE-9).
pub(super) fn collection(ty: &Type) -> bool {
    matches!(
        ty,
        Type::List { .. }
            | Type::Tuple(_)
            | Type::Dict { .. }
            | Type::Named {
                kind: NamedKind::Struct,
                ..
            }
    )
}

/// The type whose children `ty` has: of a `V?` of a composite V, the V (TYPE-9:
/// it "has V's temporal form, and may hold a null in place of a V"), and of any
/// other the type itself. A child of one is an endpoint of the nullable's own
/// (TIME-9), which a null leaves invalid.
pub(super) fn of_nullable(ty: &Type) -> &Type {
    match ty {
        Type::Nullable(payload) if collection(payload) => payload,
        _ => ty,
    }
}

/// What the null read or the proof that `value` is stands on: the nullable that
/// a child of its V is named through (TIME-9), and `value` itself otherwise.
fn through_null(mut value: &Expr) -> &Expr {
    while let ExprKind::NullRead { value: inner, .. } | ExprKind::PresentChild(inner) = &value.kind
    {
        value = inner;
    }
    value
}

/// GEN-7: only the instance can tell whether this type has a child.
fn dependent_child_type(ty: &Type) -> bool {
    matches!(ty, Type::Parameter { .. } | Type::PackMember { .. })
}

/// GEN-7, GEN-19b: the receiver or the field name can await the instance,
/// including any brackets that follow that member.
pub(super) fn dependent_projection(mut value: &Expr) -> bool {
    loop {
        match &value.kind {
            ExprKind::DeferredMember {
                base,
                instance_name,
                ..
            } if instance_name.is_some() || dependent_child_type(&base.ty) => {
                return true;
            }
            ExprKind::DeferredMember { base, .. } | ExprKind::Index { base, .. } => value = base,
            _ => return false,
        }
    }
}

/// A child of an entry of a pack of one type, as the declaration knows it
/// ([`Typer::known_child`]).
struct KnownChild {
    path: ChildPath,
    /// `None` where only the instance gives it.
    ty: Option<Type>,
    /// False where a step is into a type that only the instance gives.
    shaped: bool,
}

/// TYPE-9, TIME-9: only an ordinary value read can continue through
/// the payload of an atomic child.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DeferredRead {
    Value,
    Delta,
}

/// True where a value of `ty`, a temporal input or a child of one, is
/// read whole only where its `all_valid` holds (TIME-1). A dictionary
/// or unsized list needs only `valid`. An `atomic<V>` has no child
/// (TYPE-9). A published null is all valid (TIME-9).
pub(super) fn read_whole_all_valid(ty: &Type) -> bool {
    matches!(
        of_nullable(ty),
        Type::Tuple(_)
            | Type::List { size: Some(_), .. }
            | Type::Named {
                kind: NamedKind::Struct,
                ..
            }
    )
}

impl<'a> Typer<'a> {
    /// True in a hook that reads a temporal input's payload where it is
    /// admitted: a `when`, and `stop` (TIME-4, TIME-5). `start` reads no
    /// input at all, and a `state`'s or a `cache`'s initializer none
    /// either, which is reported where the input is named.
    pub(super) fn reads_children(&self) -> bool {
        matches!(self.modes.hook(), Some(Hook::When | Hook::Stop))
            && self.modes.initializer().is_none()
    }

    /// The child of a temporal input of the node that `value` is: an
    /// element, a field or an entry, through collections alone and at
    /// any depth. `None` for anything else, the input itself among them.
    pub(super) fn child_of(&self, value: &Expr) -> Option<Child> {
        let ChildOrigin {
            input,
            entry,
            steps,
            ..
        } = self.child_origin(value)?;
        match steps {
            Some(steps) => Some(Child::Named(ChildPath {
                input,
                entry,
                steps,
            })),
            None => Some(Child::Runtime),
        }
    }

    /// The origin of an endpoint binding, if the initializer names a
    /// child. A direct input is read as usual.
    pub(super) fn child_origin(&self, value: &Expr) -> Option<ChildOrigin> {
        let (origin, _) = self.steps_of(value)?;
        if origin.steps.as_ref().is_some_and(Vec::is_empty) {
            return None;
        }
        Some(origin)
    }

    /// GEN-7q, EXPR-19: checking admission again does not turn a declared
    /// presence check of a V? input into an operator call. The instance
    /// may make the question mark mean only omission (TYPE-14).
    pub(super) fn declared_optional_input(&self, value: &Expr) -> bool {
        if self.reads_children()
            && let Some(origin) = self.whole_input_origin(value)
            && origin.entry.is_none()
            && matches!(origin.steps.as_deref(), Some([]))
            && let Some(index) = self.env.declaration_index()
            && let Some(Detail::Callable(signature)) = self.env.module.details.get(index)
            && let Some(parameter) = signature.parameters.get(origin.input)
            && self
                .env
                .signature
                .parameters
                .get(origin.input)
                .is_some_and(|input| input.at == parameter.at)
        {
            return matches!(&parameter.ty, Type::Nullable(inner) if matches!(**inner, Type::Parameter { .. }));
        }
        false
    }

    /// ERR-14, TYPE-12: a whole input has an empty path. Its aliases
    /// keep that identity even when the type has no temporal children.
    pub(super) fn whole_input_origin(&self, value: &Expr) -> Option<ChildOrigin> {
        let (input, entry) = if let Some(local) = value.named_local() {
            if let Some(origin) = self.flow.bound_children().get(&local) {
                return Some(origin.clone());
            }
            (local, None)
        } else {
            let selection = self.pack_endpoint_selection(value)?;
            let entry = selection
                .key
                .map(EntryKey::Key)
                .or_else(|| self.entry_key(selection.pack, self.selected_entry(value.at)?.view()));
            (selection.pack, entry)
        };
        self.is_temporal_input(input).then_some(ChildOrigin {
            input,
            entry,
            sliced: false,
            steps: Some(Vec::new()),
            deferred: None,
            dependent: false,
            parent: None,
            may_be_absent: false,
        })
    }

    /// ERR-14: an inferred `let` of a whole temporal input, `let x = a`,
    /// "holds the endpoint": nothing is read there and nothing fails there.
    /// An input is one endpoint for the whole evaluation, so each use of the
    /// name is a use of the input, which its guards admit and which is read,
    /// asked or designated there. No statement stands for the `let`. In
    /// `start` too: TIME-5 bars a read there and an endpoint operation, and
    /// each is reported at the use. False where `declaration` is no such `let`.
    pub(super) fn bind_let_input(&mut self, declaration: &SourceUse) -> bool {
        let Term::Bind { binder } = declaration.term() else {
            return false;
        };
        let (Policy::Let, None, Some(name), Some(value)) = (
            &binder.policy,
            &binder.annotation,
            &binder.name,
            binder.default,
        ) else {
            return false;
        };
        if self.modes.hook().is_none() || self.modes.initializer().is_some() {
            return false;
        }
        let Some(input) = self.whole_input(&declaration.to(value).ungrouped()) else {
            return false;
        };
        let held = &self.flow.locals()[input];
        let source = held.at;
        let declared = super::held::omission_removed(self.env.program, &held.ty);
        let ty = held_type(self.env.program, declared);
        let at = Location::new(self.env.file, name.span);
        let local = self.declare(name.text.as_ref(), at, LocalKind::Let, ty, true);
        self.flow.record_held_input(local, source);
        true
    }

    /// The temporal input that `node` names whole, where an inferred `let`
    /// holds its endpoint: a `ref` parameter (FN-16) and a `signal` (TYPE-12)
    /// among them, whose value no use reads. A pack is no one endpoint (FN-19).
    fn whole_input(&self, node: &SourceUse) -> Option<LocalId> {
        let local = node.is_name().then(|| self.source_local(node)).flatten()?;
        (self.is_temporal_input(local) && !self.names_pack(local)).then_some(local)
    }

    /// The temporal input `value` is rooted at, through fields and
    /// indices.
    pub(super) fn input_of(&self, value: &Expr) -> Option<LocalId> {
        self.steps_of(value).map(|(origin, _)| origin.input)
    }

    /// The input `value` is rooted at, where it is written, and the
    /// steps from it, `None` where one is known only when the program
    /// runs.
    pub(super) fn steps_of(&self, value: &Expr) -> Option<(ChildOrigin, Location)> {
        self.projection_steps(value, false)
    }

    /// GEN-7 D1: a singleton requirement supplies the shape for
    /// declaration-time checks while the HIR still awaits specialization.
    pub(super) fn declaration_child_type(&self, value: &Expr) -> Type {
        let ty = match &value.kind {
            ExprKind::DeferredMember {
                base,
                name,
                instance_name: None,
                ..
            } if dependent_projection(value) => {
                self.member_type(&self.declaration_child_type(base), name)
            }
            ExprKind::Index { base, index } if dependent_projection(base) => {
                self.indexed_type(&self.declaration_child_type(base), index)
            }
            _ => value.ty.clone(),
        };
        self.singleton_type_bound(&ty).unwrap_or(ty)
    }

    /// The type of the field `name` of `receiver`, unknown where it has none.
    pub(super) fn member_type(&self, receiver: &Type, name: &str) -> Type {
        self.field_at(receiver, name)
            .and_then(|member| self.stepped_type(receiver, &Step::Field(member)))
            .unwrap_or(Type::Unknown)
    }

    /// The type of the child of `receiver` at `index`, unknown where it has
    /// none.
    pub(super) fn indexed_type(&self, receiver: &Type, index: &Expr) -> Type {
        match receiver {
            Type::List { element, .. } | Type::Dict { value: element, .. } => {
                element.as_ref().clone()
            }
            _ => self
                .step(receiver, index)
                .and_then(|step| self.stepped_type(receiver, &step))
                .unwrap_or(Type::Unknown),
        }
    }

    /// TIME-9: a dependent dot needs a struct in at least one permitted
    /// shape. A finite bound containing only atomic values rules it out.
    fn may_have_dependent_field(&self, ty: &Type) -> bool {
        self.declared_type_bound(ty).is_none_or(|types| {
            types.iter().any(|ty| {
                matches!(
                    ty,
                    Type::Named {
                        kind: NamedKind::Struct,
                        ..
                    }
                )
            })
        })
    }

    /// A dependent field can provisionally start at a generic input.
    fn projection_steps(&self, value: &Expr, dependent: bool) -> Option<(ChildOrigin, Location)> {
        match &value.kind {
            // TIME-9: a child of a `V?` is reached through the null read of
            // the nullable, which is of a value and reads none here, or
            // through what a test against null has proved (ERR-12).
            ExprKind::NullRead { .. } | ExprKind::PresentChild(_)
                if collection(&value.ty) && !self.reads_atomic(value) =>
            {
                self.projection_steps(through_null(value), dependent)
            }
            ExprKind::Local(_) | ExprKind::Narrowed(_) => {
                // ERR-14: a whole-input alias is a plain local. Start
                // its fields and indices at the original input too.
                let mut origin = self.whole_input_origin(value)?;
                // The path from here on is one of known steps.
                origin.deferred = None;
                let ty = match &origin.entry {
                    Some(EntryKey::Key(key)) if self.env.inputs.pack_inputs.is_some() => {
                        self.packed_input_type(origin.input, Some(key))?
                    }
                    // FN-19: before fitting, a homogeneous pack already
                    // declares the endpoint type of each entry.
                    Some(_) => self.packed_input_type(origin.input, None)?,
                    None => &self.flow.locals()[origin.input].ty,
                };
                (collection(of_nullable(ty)) || (dependent && dependent_child_type(ty)))
                    .then_some((origin, value.at))
            }
            ExprKind::PackEntry { .. } | ExprKind::DeferredPackRead => {
                self.packed_child_root(value, dependent)
            }
            ExprKind::BoundChild(local) => self
                .flow
                .bound_children()
                .get(local)
                .map(|origin| (origin.clone(), value.at)),
            ExprKind::Field { base, member }
                if matches!(
                    base.ty,
                    Type::Named {
                        kind: NamedKind::Struct,
                        ..
                    }
                ) && !self.reads_atomic(base) =>
            {
                let (mut origin, at) = self.steps_of(base)?;
                origin.parent.clone_from(&origin.steps);
                origin.may_be_absent = false;
                if let Some(steps) = &mut origin.steps {
                    steps.push(Step::Field(*member));
                }
                Some((origin, at))
            }
            // GEN-7, GEN-8c: the instance gives the field's position,
            // from the base type or from a generic field name.
            ExprKind::DeferredMember {
                base,
                name,
                instance_name,
                ..
            } => {
                let dependent = dependent_projection(value);
                if !(matches!(
                    base.ty,
                    Type::Named {
                        kind: NamedKind::Struct,
                        ..
                    }
                ) || dependent)
                    || self.reads_atomic(base)
                    || !self.may_have_dependent_field(&base.ty)
                {
                    return None;
                }
                let (mut origin, at) =
                    self.projection_steps(base, dependent_child_type(&base.ty))?;
                let field = if dependent {
                    let receiver = self.declaration_child_type(base);
                    match receiver {
                        Type::Named {
                            kind: NamedKind::Struct,
                            ..
                        } if instance_name.is_none() => self.field_at(&receiver, name),
                        Type::Named {
                            kind: NamedKind::Struct,
                            ..
                        } => None,
                        Type::Unknown
                        | Type::Hole
                        | Type::Parameter { .. }
                        | Type::PackMember { .. } => None,
                        _ => return None,
                    }
                } else {
                    None
                };
                origin.dependent |= dependent;
                if origin.steps.is_some() || !dependent {
                    origin.parent.clone_from(&origin.steps);
                }
                origin.steps = origin.steps.zip(field).map(|(mut steps, member)| {
                    steps.push(Step::Field(member));
                    steps
                });
                origin.may_be_absent = false;
                Some((origin, at))
            }
            // GEN-7: the instance checks the index and whether its base
            // has temporal children. Preserve the known prefix.
            ExprKind::Index { base, index } if dependent_projection(base) => {
                let (mut origin, at) = self.steps_of(base)?;
                let ty = self.declaration_child_type(base);
                if !ty.is_untold() && !collection(&ty) {
                    return None;
                }
                if origin.steps.is_some() {
                    origin.parent.clone_from(&origin.steps);
                }
                let step = collection(&ty).then(|| self.step(&ty, index)).flatten();
                origin.steps = origin.steps.zip(step).map(|(mut steps, step)| {
                    steps.push(step);
                    steps
                });
                Some((origin, at))
            }
            // A window or atomic child is no collection (TIME-9, TYPE-9):
            // its value is read as its ordinary payload, and a position
            // of that payload is no temporal child.
            ExprKind::Index { base, index }
                if collection(&base.ty) && !self.reads_window(base) && !self.reads_atomic(base) =>
            {
                let (mut origin, at) = self.steps_of(base)?;
                let step = self.step(&base.ty, index);
                origin.parent.clone_from(&origin.steps);
                origin.may_be_absent =
                    matches!(base.ty, Type::Dict { .. } | Type::List { size: None, .. });
                origin.steps = match (origin.steps, step) {
                    (Some(mut steps), Some(step)) => {
                        steps.push(step);
                        Some(steps)
                    }
                    _ => None,
                };
                Some((origin, at))
            }
            _ => None,
        }
    }

    /// True where `value` names the node's `out`, whose type has children,
    /// or a place in it that is an endpoint of its own (TIME-9): a field, a
    /// position or an entry, and none of a value an atomic or a window
    /// holds. A nullable with children has the places of its V (TYPE-9).
    fn own_place(&self, value: &Expr) -> bool {
        match &value.kind {
            ExprKind::Local(local) => {
                Some(*local) == self.flow.out()
                    && collection(of_nullable(&self.flow.locals()[*local].ty))
            }
            ExprKind::Field { base, .. } | ExprKind::Index { base, .. } => {
                collection(&base.ty)
                    && !self.reads_window(base)
                    && !self.reads_atomic(base)
                    && self.own_place(base)
            }
            ExprKind::NullRead { value: parent, .. } => {
                collection(&value.ty)
                    && !self.reads_window(parent)
                    && !self.reads_atomic(parent)
                    && self.own_place(parent)
            }
            _ => false,
        }
    }

    /// A structural entry has children of its own (FN-19, TIME-1).
    /// Use the input's endpoint type before any hook payload projection.
    fn packed_child_root(&self, value: &Expr, dependent: bool) -> Option<(ChildOrigin, Location)> {
        let written = self.retained_operand(Read::Pack, value.at);
        let root = written
            .and_then(|written| written.operand(Operand::Base))
            .map(Written::ungrouped);
        let (input, key, ty) = match &value.kind {
            ExprKind::PackEntry { pack, key, .. } => (
                // An entry that a `let` names has no selection where it is
                // read, and is known by its pack (ERR-14).
                root.map_or(Some(*pack), |root| self.pack_entries_of(root))?,
                EntryKey::Key(key.clone()),
                self.packed_input_type(*pack, Some(key))?,
            ),
            ExprKind::DeferredPackRead => {
                let input = self.pack_entries_of(root?)?;
                // A homogeneous pack can already expose its child shape
                // where the declaration is read, before any call. Keep a
                // negative position on a positional pack relative to the end.
                let ty = self.packed_input_type(input, None)?;
                let key = self.entry_key(input, written?)?;
                (input, key, ty)
            }
            _ => return None,
        };
        (collection(of_nullable(ty)) || (dependent && dependent_child_type(ty))).then(|| {
            (
                ChildOrigin {
                    input,
                    entry: Some(key),
                    steps: Some(Vec::new()),
                    deferred: None,
                    dependent: false,
                    sliced: false,
                    parent: None,
                    may_be_absent: false,
                },
                root.map_or(value.at, |root| root.at()),
            )
        })
    }

    /// The selected temporal entry's endpoint type before a hook
    /// projects it to its payload (TYPE-9, TYPE-11).
    pub(super) fn packed_input_type(&self, pack: LocalId, key: Option<&PackKey>) -> Option<&Type> {
        if !self.is_temporal_input(pack) {
            return None;
        }
        match key {
            Some(key) => self
                .env
                .inputs
                .pack_inputs
                .as_ref()?
                .values
                .iter()
                .find(|entry| entry.parameter == pack && entry.key == *key)
                .map(|entry| &entry.ty),
            None => Some(&self.env.signature.parameters.get(pack)?.ty),
        }
    }

    fn packed_read_type(&self, value: &Expr) -> Option<&Type> {
        match &value.kind {
            ExprKind::PackEntry { pack, key, .. } => self.packed_input_type(*pack, Some(key)),
            ExprKind::DeferredPackRead => {
                let base = self
                    .retained_operand(Read::Pack, value.at)?
                    .operand(Operand::Base)?
                    .ungrouped();
                self.packed_input_type(self.pack_entries_of(base)?, None)
            }
            _ => None,
        }
    }

    /// The declared type of the temporal input that `value`, a read of an
    /// entry of an argument pack, names (FN-19): none where the pack is no
    /// temporal input, and unknown where only an instance says which it is.
    pub(super) fn packed_input(&self, value: &Expr) -> Option<Type> {
        if let ExprKind::PackEntry { pack, .. } = &value.kind
            && !self.is_temporal_input(*pack)
        {
            return None;
        }
        Some(
            self.packed_read_type(value)
                .cloned()
                .unwrap_or(Type::Unknown),
        )
    }

    /// The selected pack entry whose fitted type must supply the projection's
    /// shape (FN-19, GEN-7).
    pub(super) fn deferred_pack_selection(&self, value: &Expr) -> Option<PackEndpointSelection> {
        if self.env.inputs.pack_inputs.is_some() || !value.ty.is_untold() {
            return None;
        }
        let mut root = value;
        while let ExprKind::Index { base, .. } | ExprKind::DeferredMember { base, .. } = &root.kind
        {
            root = base;
        }
        if let ExprKind::BoundChild(local) | ExprKind::Local(local) = root.kind {
            let origin = self.flow.bound_children().get(&local)?;
            origin.deferred.as_ref()?;
            return Some(PackEndpointSelection {
                pack: origin.input,
                key: match &origin.entry {
                    Some(EntryKey::Key(key)) => Some(key.clone()),
                    _ => None,
                },
            });
        }
        if !root.ty.is_untold() || !matches!(root.kind, ExprKind::DeferredPackRead) {
            return None;
        }
        self.pack_endpoint_selection(root)
    }

    /// The declared type of the child `value` reads, of an input or of
    /// `out`: a field, a position or an entry, whatever its read is
    /// typed as (TYPE-9, TYPE-11).
    pub(super) fn child_type(&self, value: &Expr) -> Option<Type> {
        match &value.kind {
            ExprKind::BoundChild(local) => match &self.flow.locals()[*local].ty {
                Type::Endpoint(payload) => Some(payload.as_ref().clone()),
                _ => None,
            },
            ExprKind::Field { base, member } => self
                .env
                .program
                .field_types(&base.ty)
                .and_then(|fields| fields.get(*member).cloned()),
            ExprKind::Index { base, index } => match &base.ty {
                Type::List { element: child, .. } | Type::Dict { value: child, .. } => {
                    Some(child.as_ref().clone())
                }
                Type::Tuple(elements) => match self.step(&base.ty, index) {
                    Some(Step::Position(position) | Step::DependentPosition(position)) => {
                        super::pack_lengths::tuple_element(self.env.program, elements, position)
                    }
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        }
    }

    /// True where `value` reads a child that is an atomic, bare or
    /// optional (TYPE-9, TIME-9).
    fn reads_atomic(&self, value: &Expr) -> bool {
        self.child_type(through_null(value))
            .is_some_and(|ty| is_atomic_field(&ty))
    }

    /// True where `value` reads a child that is a window, whose read is
    /// typed as a list (TYPE-11).
    fn reads_window(&self, value: &Expr) -> bool {
        self.child_type(through_null(value))
            .is_some_and(|ty| matches!(ty, Type::RollingWindow { .. }))
    }

    /// `value`, where it is the read of a whole endpoint that holds a
    /// window and is given to a place of that same type, which is told
    /// what the endpoint publishes: `return books`. Only a publication to
    /// the result asks (TIME-7). A place that holds a window takes no list
    /// for it (TYPE-11), so any other value, and one given to a local or a
    /// field, is held to the place as it is read.
    pub(super) fn relayed(&self, value: Expr, expected: &Type) -> Expr {
        let window = |ty: &Type| matches!(ty, Type::RollingWindow { .. });
        if !self.reads_children() || window(expected) || !expected.any_part(&window, &|_| false) {
            return value;
        }
        let endpoint = match &value.kind {
            ExprKind::CheckedChild { read, .. } => read,
            _ => &value,
        };
        if !self.rooted_at_out(endpoint) && self.input_of(endpoint).is_none() {
            return value;
        }
        let declared = match &endpoint.kind {
            ExprKind::Local(local) | ExprKind::Narrowed(local) => {
                Some(self.flow.locals()[*local].ty.omission_removed().clone())
            }
            _ => self.child_type(endpoint),
        };
        if !declared
            .is_some_and(|declared| agree(expected, &ordinary_place(self.env.program, &declared)))
        {
            return value;
        }
        Expr {
            ty: expected.clone(),
            ..value
        }
    }

    /// TIME-7, TYPE-11: whether `value`, read in a hook as the list a window
    /// holds, names an input, or a child of one, that is declared as `window`.
    /// It is then passed on to a place of that type. `out` is no input. The read
    /// of a `ref` input has reported itself (FN-16), and needs no second report.
    pub(super) fn names_window(&self, value: &Expr, window: &Type) -> bool {
        if !self.reads_children() {
            return false;
        }
        let endpoint = match &value.kind {
            ExprKind::CheckedChild {
                read,
                result: false,
                ..
            } => read,
            _ => value,
        };
        let declared = match &endpoint.kind {
            ExprKind::Local(local) | ExprKind::Narrowed(local) => self
                .is_temporal_input(*local)
                .then(|| self.flow.locals()[*local].ty.clone()),
            ExprKind::PackEntry { .. } | ExprKind::DeferredPackRead => {
                self.packed_read_type(endpoint).cloned()
            }
            ExprKind::Field { .. } | ExprKind::Index { .. } | ExprKind::BoundChild(_) => self
                .input_of(endpoint)
                .and_then(|_| self.child_type(endpoint)),
            _ => None,
        };
        declared.is_some_and(|declared| {
            let declared = declared.omission_removed();
            matches!(declared, Type::RollingWindow { .. }) && agree(window, declared)
        })
    }

    /// True when `local` is a temporal input of the node, or its `out`.
    fn input_or_out(&self, local: LocalId) -> bool {
        self.is_temporal_input(local) || Some(local) == self.flow.out()
    }

    /// True where `value` is the read, in a hook, of a window's value:
    /// a temporal input or `out` whose type is a window, or a child of
    /// either named when the program is compiled that is one, each read
    /// as the `list<V>` it holds (TYPE-11). One known only when it runs
    /// is a [`ExprKind::CheckedChild`].
    pub(super) fn window_read(&self, value: &Expr) -> bool {
        if !self.reads_children() {
            return false;
        }
        match &value.kind {
            ExprKind::Local(local) | ExprKind::Narrowed(local) => {
                self.input_or_out(*local)
                    && matches!(
                        self.flow.locals()[*local].ty.omission_removed(),
                        Type::RollingWindow { .. }
                    )
            }
            ExprKind::PackEntry { .. } | ExprKind::DeferredPackRead => self
                .packed_read_type(value)
                .is_some_and(|ty| matches!(ty.omission_removed(), Type::RollingWindow { .. })),
            ExprKind::Field { .. } | ExprKind::Index { .. } | ExprKind::BoundChild(_) => {
                self.reads_window(value)
                    && (self.rooted_at_out(value)
                        || matches!(self.child_of(value), Some(Child::Named(_))))
            }
            _ => false,
        }
    }

    /// A whole read admitted by TIME-1 whose contents can still have a
    /// gap or a partial dictionary entry (ERR-14).
    pub(super) fn checked_whole_read(&self, value: &Expr) -> bool {
        let can_be_partial =
            |ty: &Type| matches!(ty, Type::Dict { .. } | Type::List { size: None, .. });
        if !self.reads_children() || !can_be_partial(&value.ty) {
            return false;
        }
        match &value.kind {
            ExprKind::Local(local) | ExprKind::Narrowed(local) => {
                self.input_or_out(*local)
                    && can_be_partial(self.flow.locals()[*local].ty.omission_removed())
            }
            ExprKind::PackEntry { .. } | ExprKind::DeferredPackRead => self
                .packed_read_type(value)
                .is_some_and(|ty| can_be_partial(ty.omission_removed())),
            ExprKind::Field { .. } | ExprKind::Index { .. } | ExprKind::BoundChild(_) => {
                self.rooted_at_out(value) || matches!(self.child_of(value), Some(Child::Named(_)))
            }
            _ => false,
        }
    }

    /// TIME-1, FN-14: true where an anonymous function that reads `value`
    /// needs the endpoint of the input it is of: the hook admits that child
    /// alone, and its parent can hold others that are not valid.
    pub(super) fn reads_child_alone(&self, value: &Expr) -> bool {
        self.takes_nullable_form(value)
            || self.reads_children() && matches!(self.child_of(value), Some(Child::Named(_)))
    }

    /// True where `value` is `out` or a child of it, through fields and
    /// indices (TIME-7).
    pub(super) fn rooted_at_out(&self, value: &Expr) -> bool {
        match &value.kind {
            ExprKind::Local(local) | ExprKind::Narrowed(local) => Some(*local) == self.flow.out(),
            ExprKind::Field { base, .. }
            | ExprKind::Index { base, .. }
            | ExprKind::NullRead { value: base, .. } => self.rooted_at_out(base),
            _ => false,
        }
    }

    /// EXPR-7, GEN-7: read an index from its retained operand, with the
    /// key type where known. A missing operand gives no evidence about
    /// the step, unlike a present but nonconstant index checked at runtime.
    fn child_index(
        &self,
        index: &Expr,
        expected: Option<&Type>,
    ) -> Option<Result<ConstantValue, Fault>> {
        let written = self.retained_operand(Read::Key, index.at)?;
        Some(self.read_value(written, expected))
    }

    /// The step `index` of a collection of type `of` names, where it is
    /// a constant: a literal, a module's constant (UNIT-13), or literals
    /// under a minus or joined by arithmetic, as a tuple's index may be
    /// (EXPR-7). `None` where it is known only when the program runs:
    /// one that reads a local, a parameter, a `const` parameter among
    /// them, or a call.
    pub(super) fn step(&self, of: &Type, index: &Expr) -> Option<Step> {
        // The value the index comes to, read as every constant is
        // (`crate::constant`), as a value of the key's type.
        let key = match of {
            Type::Dict { key, .. } => (**key).clone(),
            _ => Type::Scalar(Scalar::I64),
        };
        let value = self.child_index(index, Some(&key))?.ok()?;
        self.step_named(of, &value)
    }

    /// The step the constant `value` names in a collection of type `of`.
    fn step_named(&self, of: &Type, value: &ConstantValue) -> Option<Step> {
        let key = match of {
            Type::Dict { key, .. } => key,
            _ => INTEGER,
        };
        match label(self.env.program, value, key)? {
            LabelValue::Int(value) => {
                // TIME-4, GEN-7a: a position below zero counts from the end
                // where the type fixes the size (a tuple or a fixed-length
                // list). When that size depends on a generic parameter (`N`
                // or a variable-length tuple pack), keep the step marked as
                // dependent so opposite-sign guards defer to the instance;
                // an unsized list and a dictionary keep exact integer keys.
                let step = match of {
                    Type::Tuple(elements) => {
                        match super::pack_lengths::exact_tuple_length(self.env.program, elements)
                            .and_then(|len| usize::try_from(len).ok())
                        {
                            Some(len) => {
                                let normalized = if value < 0 {
                                    crate::hir::resolve_index(value, len)
                                        .and_then(|pos| i64::try_from(pos).ok())
                                        .unwrap_or(value)
                                } else {
                                    value
                                };
                                Step::Position(normalized)
                            }
                            None => Step::DependentPosition(value),
                        }
                    }
                    Type::List {
                        size: Some(size), ..
                    } => match size.value {
                        ConstantValue::Int(len) if len >= 0 => {
                            let normalized = if value < 0 {
                                usize::try_from(len)
                                    .ok()
                                    .and_then(|len| crate::hir::resolve_index(value, len))
                                    .and_then(|pos| i64::try_from(pos).ok())
                                    .unwrap_or(value)
                            } else {
                                value
                            };
                            Step::Position(normalized)
                        }
                        _ => Step::DependentPosition(value),
                    },
                    _ => Step::Position(value),
                };
                Some(step)
            }
            key if matches!(of, Type::Dict { .. }) => Some(Step::Key(key)),
            _ => None,
        }
    }

    /// True where `node`, of type `ty`, is the collection a child is
    /// read from: `parts` of `parts[1]`, `quote` of `quote.bid`. What is
    /// read is then the child, and that read is judged where the child
    /// is (`child_read`): the collection is not read whole.
    pub(super) fn continues_child_chain(
        &self,
        node: Written<'_>,
        ty: &Type,
        is_struct_parameter: impl FnOnce() -> bool,
    ) -> bool {
        let Some(parent) = self.following_read(node) else {
            return false;
        };
        let ty = of_nullable(ty);
        match parent
            .projection()
            .or_else(|| self.index_call(parent).map(|_| CoreName::GetItem))
        {
            Some(CoreName::GetItem) => {
                matches!(ty, Type::List { .. } | Type::Tuple(_) | Type::Dict { .. })
            }
            Some(CoreName::GetAttr) => {
                (dependent_child_type(ty) && self.may_have_dependent_field(ty))
                    || parent
                        .projection_member()
                        .is_some_and(|name| self.struct_member(ty, &MemberName::Field(name.into())))
            }
            _ => self.member_call(parent).is_some_and(|(_, name)| {
                self.struct_member(ty, &name)
                    || (dependent_child_type(ty)
                        && match name {
                            MemberName::Field(_) => self.may_have_dependent_field(ty),
                            // GEN-19b: the name can wait if every permitted
                            // receiver has structural fields.
                            MemberName::Instance(_) => {
                                is_struct_parameter()
                                    || self.declared_type_bound(ty).is_some_and(|types| {
                                        !types.is_empty()
                                            && types.iter().all(|ty| self.struct_member(ty, &name))
                                    })
                            }
                        })
            }),
        }
    }

    /// CTRL-12, CTRL-15: `node`, of type `ty`, is what a `for` with one
    /// name runs over the fields of, `quote` of `for name in quote`: "the
    /// names come from the type". None of its payload is read, so nothing
    /// is admitted there, and each field the body reads is judged where
    /// the body reads it (TIME-1). A second name binds each field's value.
    pub(super) fn names_concrete_fields(&self, node: Written<'_>, ty: &Type) -> bool {
        // TYPE-9: an `atomic<S>` has the fields of its S.
        let ty = match ty {
            Type::Atomic(payload) => payload,
            ty => ty,
        };
        let of_struct = matches!(
            ty,
            Type::Named {
                kind: NamedKind::Struct,
                ..
            }
        );
        of_struct && self.loop_names_only(node)
    }

    /// CTRL-12, EXPR-17: a one-name loop or comprehension over this operand.
    pub(super) fn loop_names_only(&self, node: Written<'_>) -> bool {
        node.body()
            .parents
            .parent(node.used.term)
            .filter(|(_, edge)| *edge == Edge::Domain)
            .is_some_and(|(parent, _)| {
                matches!(node.to(parent).term(), Term::Iterate {
                        kind: IterationKind::Each,
                        collect: CollectionMode::Nothing | CollectionMode::List,
                        binders,
                        ..
                    } if binders.len() == 1)
            })
    }

    /// CTRL-17: what a `for` over the fields of `sequence`, written at
    /// `node`, holds from before its first pass. Where it only names the
    /// fields of a child it holds the endpoint, as an inferred `let` does
    /// (ERR-14), so an index in it is evaluated once. `None` where it only
    /// names those of an input, which leaves nothing to evaluate.
    pub(super) fn held_sequence(&self, node: Written<'_>, sequence: Expr) -> Option<Expr> {
        let of_input = self.input_of(&sequence).is_some()
            || matches!(sequence.kind, ExprKind::Local(local) if self.is_temporal_input(local));
        if !of_input || !self.reads_children() || !self.names_concrete_fields(node, &sequence.ty) {
            return Some(sequence);
        }
        self.child_origin(&sequence)?;
        Some(Expr {
            ty: Type::Endpoint(Box::new(sequence.ty.clone())),
            at: sequence.at,
            kind: ExprKind::ChildEndpointOf(Box::new(sequence)),
            category: ValueCategory::Unsettled,
            widened: false,
        })
    }

    /// ERR-12: whether `node` is an operand of `==` or `!=` with a written null
    /// for the other. The comparison asks whether a null is held, and reads no
    /// part of a V, so a partly valid `V?` is compared too (TIME-9).
    pub(super) fn tested_for_null(&self, node: Written<'_>) -> bool {
        let Some((parent, _)) = node.body().parents.parent(node.used.term) else {
            return false;
        };
        let parent = node.to(parent);
        let equality = matches!(
            parent.term(),
            Term::Apply {
                head: Head::Identity(CoreName::Binary(
                    BinaryOperator::Equal | BinaryOperator::NotEqual
                )),
                ..
            }
        );
        equality
            && [Operand::Left, Operand::Right]
                .into_iter()
                .filter_map(|side| parent.operand(side))
                .any(Written::null)
    }

    /// The value `node` reads a part of: the base of a dot or of brackets,
    /// or the base of a written call (GEN-19b, GEN-19d).
    fn read_base(&self, node: Written<'a>) -> Option<Written<'a>> {
        if node.projection().is_some() {
            return node.operand(Operand::Base);
        }
        self.member_call(node)
            .map(|(value, _)| value)
            .or_else(|| self.index_call(node).map(|(value, _)| value))
    }

    /// The name a place is written from, `book` of `book.orders[0]`, or
    /// the name it is, or the slice of a pack (FN-19d); none where it is written from anything else.
    pub(super) fn named_root(&self, node: Written<'_>) -> Option<Written<'a>> {
        let mut root = self.env.program.operand_use(node.owner, node.used);
        root = root.ungrouped();
        while let Some(base) = self.read_base(root) {
            root = base.ungrouped();
        }
        (matches!(root.term(), Term::Ref(_)) || self.slices_a_pack(root)).then_some(root)
    }

    /// The next field or index read of `node`, through grouping, without
    /// the parentheses it stands in itself (EXPR-1).
    pub(super) fn following_read<'b>(&self, mut node: Written<'b>) -> Option<Written<'b>> {
        // GEN-14, GEN-19b: a constructor arm and its static choice are
        // one read. Continue past the choice to the guarded leaf (TIME-4).
        let parent = loop {
            let (parent, _) = node.body().parents.parent(node.used.term)?;
            let parent = node.to(parent);
            if !matches!(parent.term(), Term::Select { .. })
                || parent.retain().construction().used.term != node.used.term
            {
                break parent;
            }
            node = parent;
        };
        let base = self.read_base(self.env.program.operand_use(parent.owner, parent.used))?;
        (base.used.term == node.used.term).then(|| parent.ungrouped())
    }

    /// TIME-9, ERR-14: a name or binding denotes the endpoint itself.
    /// The naming mode records the root, the binding mode the whole read.
    pub(super) fn names_child(&self, value: &Expr) -> bool {
        self.steps_of(value)
            .is_some_and(|(_, at)| self.modes.naming() == Some(at))
            || (self.modes.binding_child() == Some(value.at) && self.child_origin(value).is_some())
    }

    /// `value`, written at `node`, as a read in a hook: where it reads a
    /// child of a temporal input, the child's admission is judged.
    ///
    /// TIME-1: "Where the read names its child when the program is
    /// compiled, at a constant index or a field, one that is not
    /// admitted rejects (`payload.unguarded`). Elsewhere, `parts[i]`, it
    /// is checked when it runs", which is what
    /// [`ExprKind::CheckedChild`] records. TIME-4: "A child's guard is a
    /// test of `all_valid` of its input, or of `valid` of the child as
    /// the read names it, `valid(parts[1])` for `parts[1]`".
    pub(super) fn read_child_leaf(
        &mut self,
        node: Written<'_>,
        value: Expr,
        names_fields: bool,
        requires_whole_admission: fn(&Self, &Type) -> bool,
    ) -> Expr {
        // ERR-14: the alias selects the same entry and child as its
        // initializer. Judge the full projection once, at its use.
        if let ExprKind::BoundChild(local) = value.kind
            && let Some(origin) = self.flow.bound_children().get(&local)
            && let Some(mut path) = origin.deferred.clone()
        {
            let (pack, key, sliced) = (origin.input, origin.entry.clone(), origin.sliced);
            let (suffix, read) = self.projected_path(node);
            path.extend(suffix);
            if self.modes.naming() != Some(node.at())
                && self.modes.binding_child() != Some(read.at())
                && !(sliced && self.admit_sliced_path(pack, &path, read, DeferredRead::Value))
                && !self.admit_deferred_path(pack, key.as_ref(), path, read, DeferredRead::Value)
            {
                self.pack_input_read(pack, key, read, false);
            }
            return value;
        }
        if names_fields && self.input_of(&value).is_some() {
            return Expr {
                ty: held_type(self.env.program, &value.ty),
                ..value
            };
        }
        // A child named as an endpoint, `parts[1]` of `valid(parts[1])`,
        // is not read.
        if self.names_child(&value) {
            return value;
        }
        if dependent_projection(&value) && self.following_read(node).is_some() {
            // GEN-7 D1, TIME-1, FN-16: a projection into an atomic
            // payload or window reads the child here. Only another
            // temporal step can take over its admission check.
            let ty = self.declaration_child_type(&value);
            if collection(&ty) || dependent_child_type(&ty) || ty.is_untold() {
                return value;
            }
        }
        // FN-16: "A `ref` parameter and its children, `xs[i]` and
        // `quote.bid`, are endpoints, not values ... A read of the value
        // ... of one rejects". EXPR-7: "A structural projection of a
        // `ref` parameter selects its child and reads no payload": what
        // is read here is the child's value.
        if let Some(input) = self
            .input_of(&value)
            .filter(|&input| self.is_reference(input))
            && self.child_of(&value).is_some()
        {
            let written = node.text().to_string();
            self.ref_read(input, Some(&written), RefRead::Value, value.at);
            return value;
        }
        // GEN-7 D1: a known field path is checked here. The instance
        // still supplies the actual HIR projection and checks open paths.
        if dependent_projection(&value) {
            if let Some(Child::Named(path)) = self.child_of(&value) {
                let whole = requires_whole_admission(self, &self.declaration_child_type(&value))
                    && !self.tested_for_null(node);
                self.admit_child(path, node, value.at, whole);
            }
            return value;
        }
        // TYPE-11: a window's value, "read in a hook ... is a `list<V>` of
        // the values held, oldest first", a child's among them. TYPE-9: an
        // atomic child's value is its complete ordinary payload. TIME-7:
        // "`inject out` exposes that same result for reads": a window or
        // atomic child of `out` is read as its payload too.
        // The place an assignment names is not read, and a window there is
        // the window, which takes an arrival.
        let read = self.modes.naming() != Some(value.at);
        if (read || is_atomic_field(&value.ty)) && self.rooted_at_out(&value) {
            let ty = if read {
                held_type(self.env.program, &value.ty)
            } else {
                field_value_type(&value.ty)
            };
            return Expr { ty, ..value };
        }
        match self.child_of(&value) {
            None => value,
            Some(Child::Runtime) => {
                // TIME-1: a nullable read whole is asked `all_valid` of its own,
                // which its parent's does not give, a null of its own aside.
                let whole = matches!(value.ty, Type::Nullable(_))
                    && requires_whole_admission(self, &value.ty)
                    && !self.tested_for_null(node);
                let admitted = !whole && self.admitted_by_parent(&value);
                self.checked_child(value, admitted)
            }
            Some(Child::Named(path)) => {
                let whole =
                    requires_whole_admission(self, &value.ty) && !self.tested_for_null(node);
                // FN-14: asked before a direct call is given the child,
                // which reads it whether or not the body does.
                if !whole && self.may_be_absent(&path, &value) {
                    return self.checked_child(value, true);
                }
                let read = Expr {
                    ty: held_type(self.env.program, &value.ty),
                    ..value
                };
                if let Some(input) = self.lift_child(&path, whole, &read) {
                    return Expr {
                        kind: ExprKind::Local(input),
                        ..read
                    };
                }
                self.admit_child(path, node, read.at, whole);
                read
            }
        }
    }

    /// The read of the child `value` that is checked when it runs (TIME-1).
    /// `admitted` is true where `all_valid` of its parent holds (TIME-9).
    fn checked_child(&self, value: Expr, admitted: bool) -> Expr {
        let (ty, at) = (held_type(self.env.program, &value.ty), value.at);
        Expr {
            kind: ExprKind::CheckedChild {
                read: Box::new(value),
                result: false,
                admitted,
            },
            ty,
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        }
    }

    /// Keeps what the guards of the generic body say of the child reads in
    /// `value`, an operand as it is read there: which are checked when they
    /// run ([`Typer::checked_again`]), and which a test proves are not null
    /// ([`Typer::proved_again`]).
    pub(super) fn keep_guarded_reads(&mut self, value: &Expr) {
        value.walk(&mut |part| match part.kind {
            ExprKind::CheckedChild { admitted, .. } => {
                self.checked_reads.insert(part.at, admitted);
            }
            ExprKind::PresentChild(_) => {
                self.proved_reads.insert(part.at, part.ty.clone());
            }
            _ => {}
        });
    }

    /// The child read `value` of an operand that an instance reads again
    /// (GEN-7), checked when it runs where the generic body's is (TIME-1).
    pub(super) fn checked_again(&self, value: Expr) -> Expr {
        match self.checked_reads.get(&value.at) {
            Some(&admitted)
                if matches!(
                    value.kind,
                    ExprKind::Index { .. } | ExprKind::Field { .. } | ExprKind::BoundChild(_)
                ) =>
            {
                self.checked_child(value, admitted)
            }
            _ => value,
        }
    }

    /// The type of `value`, a read of a held child that an instance reads
    /// again (GEN-7), where a test of the generic body proves it is not null
    /// (ERR-12). `None` where none does, and where the instance's types make
    /// the two one: the `T?` of a `T` that is `i64?` was narrowed to that `T`.
    pub(super) fn proved_again(&self, value: &Expr) -> Option<Type> {
        if self.modes.hook().is_some() {
            return None;
        }
        let ty = self.env.instance_type(self.proved_reads.get(&value.at)?);
        let ty = held_type(self.env.program, &ty);
        (ty != value.ty).then_some(ty)
    }

    /// TIME-9: true where `all_valid` of the collection the child `read` is
    /// of holds here. It admits every child, one at an index known only
    /// when the program runs among them. The collection itself is named
    /// when the program is compiled: no guard proves another.
    fn admitted_by_parent(&self, read: &Expr) -> bool {
        self.child_origin(read).is_some_and(|origin| {
            origin.parent.is_some_and(|steps| {
                self.flow.present().contains(&Fact::AllValid(ChildPath {
                    input: origin.input,
                    entry: origin.entry,
                    steps,
                }))
            })
        })
    }

    /// ERR-14: true where `read`, the child `path`, is admitted only by
    /// `all_valid` of a dictionary or an unsized list. That covers the
    /// children it holds, and does not show that it holds this one: the
    /// read is checked when it runs, as `d[k]` is.
    fn may_be_absent(&self, path: &ChildPath, read: &Expr) -> bool {
        self.child_origin(read)
            .is_some_and(|origin| origin.may_be_absent)
            && (self.admitted_by_parent(read)
                || self
                    .flow
                    .present()
                    .contains(&Fact::ChildAdmitted(path.clone())))
            && !self
                .flow
                .present()
                .contains(&Fact::ChildValid(path.clone()))
    }

    /// The input of a direct call's body that gives it the child `path`
    /// of an enclosing hook's input, `read` where the call is (TIME-1).
    /// The call then reads the child, and not the whole input, which a
    /// closed body is given as a value and `all_valid` admits alone: a
    /// quote whose `ask` has not ticked is no value, and its `bid`
    /// is. `None` where the read is not a direct call's, is of a child
    /// the hook has not admitted before the call (a test in the body
    /// admits it there, not at the call), or is a pack's.
    pub(super) fn lift_child(
        &mut self,
        path: &ChildPath,
        whole: bool,
        read: &Expr,
    ) -> Option<LocalId> {
        let first = self.env.anonymous.as_ref()?.first_local;
        // ERR-14, FN-14: an admitted collection can still have a gap or
        // a window too few values. Keep its endpoint so the body decides
        // whether to read it and which form (value, null or result) to take.
        if self.takes_nullable_form(read) {
            return None;
        }
        let lift = self.anonymous_flow.as_mut()?.lift.as_mut()?;
        if path.input >= first || path.entry.is_some() {
            return None;
        }
        // ERR-14: a read through an alias of the body, `let x = q.bid`, is
        // the body's to make, with its endpoint of the input.
        let mut outer = true;
        read.walk(&mut |part| {
            if let ExprKind::Local(local)
            | ExprKind::Narrowed(local)
            | ExprKind::BoundChild(local)
            | ExprKind::EndpointOf(local) = part.kind
            {
                outer &= local < first;
            }
        });
        if !outer {
            return None;
        }
        let admitted = if whole {
            lift.facts.contains(&Fact::AllValid(path.clone()))
        } else {
            lift.facts.contains(&Fact::ChildValid(path.clone()))
                || lift.facts.contains(&Fact::ChildAdmitted(path.clone()))
                || lift.facts.contains(&Fact::AllValid(path.parent()))
        };
        if !admitted {
            return None;
        }
        if let Some(known) = lift.reads.iter().find(|known| known.path == *path) {
            return Some(known.input);
        }
        let mut name = format!("child_{}", lift.reads.len());
        while self.flow.locals().iter().any(|local| local.name == name) {
            name.push('_');
        }
        let input = self.flow.declare_unnamed(Local {
            name,
            at: read.at,
            kind: LocalKind::Parameter,
            ty: read.ty.clone(),
            category: ValueCategory::Value,
            holds: None,
        });
        self.anonymous_flow
            .as_mut()?
            .lift
            .as_mut()?
            .reads
            .push(LiftedChild {
                path: path.clone(),
                whole,
                input,
                read: read.clone(),
            });
        Some(input)
    }

    /// True where a guard at `guarded` can admit `target`, taking into account
    /// relative pack entries before fitting and dependent fixed-list/tuple
    /// positions whose sizes await an instance (FN-19, GEN-7a, TIME-4).
    pub(super) fn path_may_admit(&self, guarded: &ChildPath, target: &ChildPath) -> bool {
        if guarded.input != target.input || guarded.steps.len() != target.steps.len() {
            return false;
        }
        let entry_matches = match (&guarded.entry, &target.entry) {
            (None, None) => true,
            (Some(a), Some(b)) => a.may_match(b, self.pack_cardinality(target.input)),
            _ => false,
        };
        entry_matches && (guarded.steps == target.steps || self.lengths_can_meet(guarded, target))
    }

    /// GEN-7a: true where one instance can give every collection along the
    /// path the length at which `guarded` and `target` name one child. On
    /// `xs: list<list<i64, N>, N>`, `xs[1][2]` and `xs[-2][-2]` would need an
    /// N that is both 3 and 4.
    fn lengths_can_meet(&self, guarded: &ChildPath, target: &ChildPath) -> bool {
        let key = match &target.entry {
            Some(EntryKey::Key(key)) if self.env.inputs.pack_inputs.is_some() => Some(key),
            _ => None,
        };
        let mut of = self.packed_input_type(target.input, key).cloned();
        let mut constraints = LengthConstraints::default();
        for (guard, read) in guarded.steps.iter().zip(&target.steps) {
            let Some(step) = guard.intersection(read) else {
                return false;
            };
            // Where a shape is not known here, compare the remaining steps
            // but leave their lengths to the instance.
            let Some(ty) = of else { continue };
            let positions = match step {
                Step::DependentPosition(i) => Some((i, i)),
                Step::BothEnds(front, back) => Some((front, back)),
                _ => None,
            };
            if let Some((front, back)) = positions
                && let Some(length) = self.dependent_length(&ty)
            {
                constraints.same_element(&length, front, back);
            }
            of = self.stepped_type(&ty, &step);
        }
        constraints.can_hold(&|term| {
            let (minimum, maximum) = match term {
                LengthTerm::Pack(at) => {
                    super::pack_lengths::pack_lengths(self.env.program, *at).unwrap_or((0, None))
                }
                LengthTerm::Constant(_) => return (i64::MIN.into(), i64::MAX.into()),
            };
            (minimum.into(), maximum.map_or(i64::MAX.into(), i128::from))
        })
    }

    /// The length of the fixed list or tuple `ty`, as a sum of what the
    /// instance gives it.
    fn dependent_length(&self, ty: &Type) -> Option<Length> {
        match of_nullable(ty) {
            Type::List {
                size: Some(size), ..
            } => Length::of(&size.value),
            Type::Tuple(elements) => {
                let mut length = Length::default();
                for element in elements {
                    let pack = match element {
                        Type::Parameter { at, .. } => Some(*at),
                        Type::Expansion { pack, .. } => Some(*pack),
                        _ => None,
                    }
                    .filter(|&at| {
                        super::pack_lengths::pack_lengths(self.env.program, at).is_some()
                    });
                    match pack {
                        Some(pack) => length.add_pack(pack),
                        None => length.add_one(),
                    }
                }
                Some(length)
            }
            _ => None,
        }
    }

    /// The type of the child that `step` names in a collection of type `ty`.
    fn stepped_type(&self, ty: &Type, step: &Step) -> Option<Type> {
        match (of_nullable(ty), step) {
            (Type::Tuple(elements), Step::Position(at) | Step::DependentPosition(at)) => {
                super::pack_lengths::tuple_element(self.env.program, elements, *at)
            }
            (Type::Tuple(elements), Step::BothEnds(front, back)) => {
                // GEN-7a, TIME-4: the length constraint makes these one
                // element. A leading pack can hide its shape from the
                // front while the fixed suffix still gives it from the end.
                let element =
                    |at| super::pack_lengths::tuple_element(self.env.program, elements, at);
                let front = element(*front);
                match front {
                    None
                    | Some(
                        Type::Parameter { .. }
                        | Type::PackMember { .. }
                        | Type::Unknown
                        | Type::Hole,
                    ) => element(*back).or(front),
                    _ => front,
                }
            }
            (Type::List { element: child, .. } | Type::Dict { value: child, .. }, _) => {
                Some(child.as_ref().clone())
            }
            (of, Step::Field(member)) => self
                .env
                .program
                .field_types(of)
                .and_then(|fields| fields.get(*member).cloned()),
            _ => None,
        }
    }

    /// GEN-7a: the child that the written `path` names of an entry of `pack`,
    /// where the pack is of one type and so the declaration knows its shape:
    /// a field, a position told by the size of its collection, a key. `entry`
    /// is `None` for one of a slice, which waits for the instance (FN-19d).
    /// The path of a read can go on into the payload of the child (TYPE-9).
    /// `None` where the shape is not known, or it names no such child.
    fn known_child(
        &self,
        pack: LocalId,
        entry: Option<&EntryKey>,
        path: &[WrittenStep],
    ) -> Option<KnownChild> {
        let open = |ty: &Type| matches!(ty, Type::Parameter { .. } | Type::Unknown | Type::Hole);
        let mut of = Some(self.packed_input_type(pack, None)?.clone()).filter(|ty| !open(ty));
        of.as_ref()?;
        let mut steps = Vec::new();
        let mut shaped = true;
        for written in path {
            let step = match (of.as_ref().map(of_nullable), written) {
                (Some(ty), _) if !collection(ty) => {
                    if matches!(ty, Type::Nullable(_)) {
                        return None;
                    }
                    break;
                }
                (_, WrittenStep::Runtime) => return None,
                (None, _) => {
                    shaped = false;
                    Step::Awaited
                }
                (_, WrittenStep::InstanceMember(_)) => Step::Awaited,
                (Some(ty), WrittenStep::Member(name)) => Step::Field(self.field_at(ty, name)?),
                (Some(ty), WrittenStep::Constant(value)) => match value {
                    ConstantValue::Unknown
                    | ConstantValue::Parameter { .. }
                    | ConstantValue::Unary(..)
                    | ConstantValue::Binary(..)
                    | ConstantValue::Choice(..)
                    | ConstantValue::Field(..)
                    | ConstantValue::Entry(..) => Step::Awaited,
                    value => self.step_named(ty, value)?,
                },
            };
            of = (of.and_then(|ty| self.stepped_type(&ty, &step))).filter(|ty| !open(ty));
            steps.push(step);
        }
        Some(KnownChild {
            path: ChildPath {
                input: pack,
                entry: Some(entry.cloned().unwrap_or(EntryKey::Sliced)),
                steps,
            },
            ty: of,
            shaped,
        })
    }

    /// The position of the field `name` among the members of the struct `ty`.
    fn field_at(&self, ty: &Type, name: &str) -> Option<usize> {
        let Type::Named {
            module,
            declaration,
            kind: NamedKind::Struct,
            ..
        } = ty
        else {
            return None;
        };
        match self.env.program.modules[*module]
            .details
            .get(*declaration)?
        {
            Detail::Struct(read) => read.members.iter().position(|member| member.name == name),
            _ => None,
        }
    }

    /// True where a guard that holds here can admit the child `path`: one of
    /// `all_valid` of it, where `all_valid`, or else of `valid` of it.
    fn guard_may_admit(&self, path: &ChildPath, all_valid: bool) -> bool {
        self.flow.present().iter().any(|fact| match fact {
            Fact::AllValid(guarded) if all_valid => self.path_may_admit(guarded, path),
            Fact::ChildValid(guarded) | Fact::ChildAdmitted(guarded) if !all_valid => {
                self.path_may_admit(guarded, path)
            }
            _ => false,
        })
    }

    /// Reports the read of the child `path`, written at `node` and
    /// standing at `at`, where nothing admits it (TIME-1: "one that is
    /// not admitted rejects (`payload.unguarded`)"). Where `whole`, the
    /// child is a struct, a tuple or a fixed list read whole, which only
    /// its own `all_valid` admits (TIME-1: "`var first = rows[0]`, for `rows:
    /// list<Quote, 2>`, requires `all_valid(rows[0])`, which
    /// `all_valid(rows)`, one level deep, does not give").
    fn admit_child(&mut self, path: ChildPath, node: Written<'_>, at: Location, whole: bool) {
        if whole {
            if self.guard_may_admit(&path, true) {
                return;
            }
            self.unadmitted_whole(node, at);
            // One report for one child on a path.
            self.flow
                .prove([Fact::ChildValid(path.clone()), Fact::AllValid(path)]);
            return;
        }
        if self.guard_may_admit(&path, false) || self.guard_may_admit(&path.parent(), true) {
            return;
        }
        // GEN-7: all_valid of an entry whose key needs the instance can
        // admit its immediate child. Recheck the actual key in the instance.
        if self.env.inputs.pack_inputs.is_none()
            && path.entry.is_some()
            && path.steps.len() == 1
            && self.flow.present().contains(&Fact::DeferredPackGuard {
                pack: path.input,
                all_valid: true,
            })
        {
            return;
        }
        self.unadmitted_child(node, at);
        // One report for one child on a path.
        self.flow.prove([Fact::ChildValid(path)]);
    }

    /// Reports the whole read of the child written at `node`, standing at
    /// `at`, whose own `all_valid` does not hold (TIME-1).
    fn unadmitted_whole(&mut self, node: Written<'_>, at: Location) {
        let written = node.text().to_string();
        let all_valid_parent = all_valid_parent(
            self.read_base(self.env.program.operand_use(node.owner, node.used))
                .as_ref(),
        );
        self.results.diagnostics.emit(
            error(
                Category::Phase,
                codes::PAYLOAD_UNGUARDED,
                at,
                format!(
                    "`{written}` is read whole here, and may not be all valid: a struct, a \
                     tuple or a fixed list is read whole where its `all_valid` holds"
                ),
                "TIME-1",
            )
            .with_note(format!(
                "`all_valid({written})` admits it; {all_valid_parent} is one level deep, \
                 and `valid({written})` is true once any of its children is"
            )),
        );
    }

    /// Reports the read of the child written at `node`, standing at `at`,
    /// which nothing admits (TIME-1).
    fn unadmitted_child(&mut self, node: Written<'_>, at: Location) {
        let written = node.text().to_string();
        let parent = self.read_base(self.env.program.operand_use(node.owner, node.used));
        let all_valid_parent = all_valid_parent(parent.as_ref());
        self.results.diagnostics.emit(
            error(
                Category::Phase,
                codes::PAYLOAD_UNGUARDED,
                at,
                format!(
                    "`{written}` may not be valid here: a child is read where it is admitted, \
                     and nothing admits this one"
                ),
                "TIME-1",
            )
            .with_note(parent.map_or_else(
                || {
                    format!(
                        "{all_valid_parent} admits every child, and `valid({written})` this one"
                    )
                },
                |base| {
                    format!(
                        "{all_valid_parent} admits every child, and `valid({written})` this one; \
                         `valid({})` is true once any child is, and admits none",
                        base.text()
                    )
                },
            )),
        );
    }

    /// The child an endpoint operation, or an `endpoint<T>` parameter,
    /// is given at `node`, where it is written as one: an element, a
    /// field or an entry of a temporal input of the node, `parts[1]`,
    /// `quote.bid` or `parts[i]` (TIME-9). `None` where it is not so
    /// written, and nothing has been read. `Some(None)` where it is so
    /// written and is no child, `quote.bid` of an `atomic<Quote>`: what
    /// it reads has been read and reported, and the caller reports that
    /// it is no endpoint where nothing else has been.
    ///
    /// The child is named and not read: an index in it is read, as any
    /// value is.
    pub(super) fn child_endpoint(&mut self, node: Written<'_>) -> Option<Option<Expr>> {
        self.input_child_endpoint(node, false, false)
    }

    /// The child that an endpoint operation or an `endpoint<T>` parameter is
    /// given: of an input, as [`Typer::child_endpoint`] reads it, or of the
    /// node's own `out` (TIME-9). With deferral for projections whose
    /// selected entry's shape is unknown (GEN-7).
    pub(super) fn read_child_endpoint(
        &mut self,
        node: Written<'_>,
        defer_child: bool,
        borrow_pack_entry: bool,
    ) -> Option<Option<Expr>> {
        self.own_child_endpoint(node)
            .or_else(|| self.input_child_endpoint(node, defer_child, borrow_pack_entry))
    }

    /// The child of the node's own `out` that `node` names, `out.bid` or
    /// `out[key]`, with the results of [`Typer::child_endpoint`]. TIME-9: "or
    /// a child of `out`, `out.bid`, so that `valid(out.bid)` guards a write of
    /// that place (EXPR-18)". The place is named and not read. A read of
    /// `out` is checked as it runs, so a test of the place proves nothing here.
    fn own_child_endpoint(&mut self, node: Written<'_>) -> Option<Option<Expr>> {
        let named = node.ungrouped();
        let (_, root) = self.own_root(named)?;
        // It is no place, or no hook reads `out` here.
        let Some(place) = self
            .own_projection(named, root?)
            .filter(|place| self.own_place(place))
        else {
            return Some(None);
        };
        // An atomic or a window is typed as what it holds: its declared type
        // says what the endpoint is.
        let ty = self.child_type(&place).unwrap_or_else(|| place.ty.clone());
        Some(Some(Expr { ty, ..place }))
    }

    /// The node's own `out`, where `named` is it or is written as a part of it,
    /// and for a part where that `out` stands.
    fn own_root(&self, named: Written<'_>) -> Option<(LocalId, Option<Location>)> {
        let root = self.named_root(named)?;
        let out = self
            .local_use(root)
            .filter(|&local| Some(local) == self.flow.out())?;
        Some((out, (root.at() != named.at()).then(|| root.at())))
    }

    /// The part of `out` written at `named`, where `root` is its `out`: named
    /// and not read, though an index in it is read, as any value is. `None`
    /// where reading it reported anything.
    fn own_projection(&mut self, named: Written<'_>, root: Location) -> Option<Expr> {
        let reported = self.results.diagnostics.len();
        let place = self.with_position(Modes::NAMING, Some(root), |typer| {
            typer.expression_use(named, None)
        });
        (self.results.diagnostics.len() == reported).then_some(place)
    }

    /// The child of a temporal input that `node` names, with the results of
    /// [`Typer::child_endpoint`].
    fn input_child_endpoint(
        &mut self,
        node: Written<'_>,
        defer_child: bool,
        borrow_pack_entry: bool,
    ) -> Option<Option<Expr>> {
        let named = self
            .env
            .program
            .operand_use(node.owner, node.used)
            .ungrouped();
        let root = self.named_root(named)?;
        let local = self.pack_entries_of(root)?;
        let projection = self.read_base(named).is_some();
        // ERR-14, FN-19: a `let` that holds a pack entry names an input, and a
        // part of it a child.
        if !projection && self.entry_pack(local).is_some() {
            return None;
        }
        if !self.flow.bound_children().contains_key(&local)
            && !(projection && self.is_temporal_input(local))
        {
            return None;
        }
        let naming = Some(root.at());
        let child = self.with_position(Modes::NAMING, naming, |typer| {
            typer.expression_use(named, None)
        });
        let has_child = self.child_of(&child).is_some()
            || (borrow_pack_entry
                && matches!(
                    child.kind,
                    ExprKind::PackEntry { .. } | ExprKind::DeferredPackRead
                ))
            || (defer_child
                && !matches!(child.kind, ExprKind::DeferredPackRead)
                && self.deferred_pack_selection(&child).is_some());
        Some(has_child.then_some(child))
    }

    /// FN-15, END-11: `invalidate` writes its `var` endpoint parameter, and a
    /// temporal input is read-only, including a child of one.
    pub(super) fn invalidate_input(&mut self, at: Location) {
        self.results.diagnostics.emit(
            error(
                Category::Name,
                codes::BINDING_IMMUTABLE,
                at,
                "the `var` parameter `input` of `invalidate` is written, and a temporal input is \
                 read-only"
                    .to_string(),
                "FN-15",
            )
            .with_note("it takes the node's own `out`, or a place in it"),
        );
    }

    /// The operation `operation`, written at `at`, on the child `given`
    /// names (TIME-9, END-8): "A child of a collection is an endpoint
    /// whether or not it is valid: `valid`, `modified`, `delta_value`
    /// and `last_modified` take it, and `all_valid` where it is a
    /// collection". `found` is what [`Typer::child_endpoint`] found, and
    /// `published` its type without a `?` that marks omission (TYPE-14).
    pub(super) fn child_operation(
        &mut self,
        operation: EndpointOperation,
        at: Location,
        given: Written<'_>,
        (found, published): (Option<Expr>, Option<Type>),
        reported: usize,
    ) -> (ExprKind, Type) {
        let ty = match operation {
            EndpointOperation::LastModified => nullable(Type::Scalar(Scalar::Datetime)),
            EndpointOperation::DeltaValue | EndpointOperation::Invalidate => Type::Unknown,
            _ => BOOL,
        };
        let Some(child) = found else {
            // What it reads has been reported, where it is wrong.
            if self.results.diagnostics.len() == reported {
                self.results.diagnostics.emit(
                    error(
                        Category::Phase,
                        codes::ENDPOINT_ARGUMENT,
                        given.at(),
                        format!(
                            "`{}` takes a temporal input of `{}` or `out`, or a child of one: an \
                             element, a field or an entry of a list, a tuple, a struct or a \
                             dictionary",
                            operation.name(),
                            self.env.declaration.name
                        ),
                        "TIME-9",
                    )
                    .with_note("an `atomic<V>` holds whole values, and has no child"),
                );
            }
            return (ExprKind::Unread, ty);
        };
        // FN-15, END-11: invalidation writes the endpoint it is given. A
        // child of an input is as read-only as the input itself, in any hook.
        if operation == EndpointOperation::Invalidate {
            self.invalidate_input(given.at());
            return (ExprKind::Unread, Type::Unknown);
        }
        self.child_in_start(at, &child);
        // TIME-5: a rejected read has no delta for TYPE-11 to check.
        if operation == EndpointOperation::DeltaValue && self.modes.hook() == Some(Hook::Start) {
            return (ExprKind::Unread, Type::Unknown);
        }
        // FN-16: a child of a `ref` parameter is an endpoint, and "the
        // endpoint operations take them (TIME-9), `delta_value` aside".
        let reference = self
            .input_of(&child)
            .filter(|&input| self.is_reference(input));
        if operation == EndpointOperation::DeltaValue
            && let Some(input) = reference
        {
            let written = given.ungrouped().text().to_string();
            self.ref_read(input, Some(&written), RefRead::Delta, child.at);
            return (ExprKind::Unread, Type::Unknown);
        }
        // TIME-1: "a read of a child's value, or of its `delta_value`,
        // requires that child's admission". One known only when it runs
        // is checked then.
        if operation == EndpointOperation::DeltaValue {
            let named = given.ungrouped();
            if let Some(path) = self.tested_child(&child) {
                self.admit_child(path, named, child.at, false);
            } else if let Some(ChildOrigin {
                input,
                entry,
                sliced,
                deferred: Some(path),
                ..
            }) = self.deferred_child_origin(&child)
                && !(sliced && self.admit_sliced_path(input, &path, named, DeferredRead::Delta))
            {
                self.admit_deferred_path(input, entry.as_ref(), path, named, DeferredRead::Delta);
            }
        }
        let ty = match (operation, published) {
            (EndpointOperation::DeltaValue, Some(of)) if !of.is_untold() => {
                self.endpoint_delta_type(&of, at).unwrap_or(Type::Unknown)
            }
            _ => ty,
        };
        (
            ExprKind::ChildEndpoint {
                operation,
                child: Box::new(child),
            },
            ty,
        )
    }

    /// `invalidate` of `argument`, where that is written as a place in the
    /// node's own `out`, `out.bid` or `out[1]` (END-11: "`out`, or a place in
    /// `out` that is an endpoint of its own (END-8) and that the node may
    /// write"); none where it is not so written. The place is named and not
    /// read; an index in it is read, as any value is.
    pub(super) fn invalidated_place(&mut self, argument: &SourceUse) -> Option<(ExprKind, Type)> {
        let named = argument.view().ungrouped();
        let (out, root) = self.own_root(named)?;
        let root = root?;
        let rejected = Some((ExprKind::Unread, Type::Unknown));
        let hook = self.modes.hook();
        if hook == Some(Hook::Stop) {
            self.out_lifecycle(
                named.at(),
                "`out` is written only in a `when`, and this is `stop`".to_string(),
            );
            return rejected;
        }
        // It is no place, or no hook writes `out` here.
        let Some(place) = self
            .own_projection(named, root)
            .filter(|_| hook == Some(Hook::When))
        else {
            return rejected;
        };
        // FN-16: a `ref` result designates one endpoint whole, which the node
        // does not write.
        if self.designates(out) {
            self.results.diagnostics.emit(
                error(
                    Category::Name,
                    codes::BINDING_IMMUTABLE,
                    named.at(),
                    "`out` of a `ref` result designates one endpoint whole, and no part of it \
                     is invalidated"
                        .to_string(),
                    "END-11",
                )
                .with_note("`invalidate(out)` leaves the result designating nothing"),
            );
            return rejected;
        }
        if !self.own_place(&place) {
            self.results.diagnostics.emit(
                error(
                    Category::Phase,
                    codes::ENDPOINT_ARGUMENT,
                    named.at(),
                    format!(
                        "`invalidate` takes `out` or a writable endpoint in it, and `{}` \
                         cannot be used as one here",
                        named.text()
                    ),
                    "END-11",
                )
                .with_note("an `atomic<V>` and a window have no writable child"),
            );
            return rejected;
        }
        Some((
            ExprKind::ChildEndpoint {
                operation: EndpointOperation::Invalidate,
                child: Box::new(place),
            },
            Type::Unknown,
        ))
    }

    /// Reports `child`, given to an endpoint at `at`, where that is in
    /// `start` (TIME-5: `start` "gives none to an endpoint operation":
    /// it runs before any input has a value).
    pub(super) fn child_in_start(&mut self, at: Location, child: &Expr) {
        if self.modes.hook() == Some(Hook::Start)
            && let Some(input) = self
                .input_of(child)
                .or_else(|| self.deferred_pack_selection(child).map(|entry| entry.pack))
        {
            let name = self.flow.locals()[input].name.clone();
            self.input_lifecycle(at, &name);
        }
    }

    /// The child a test of `child`, an endpoint operation's argument,
    /// proves valid, where it is named when the program is compiled.
    fn tested_child(&self, child: &Expr) -> Option<ChildPath> {
        match self.child_of(child)? {
            Child::Named(path) => Some(path),
            Child::Runtime => None,
        }
    }

    /// A guard on a known child admits that child. A guard before fitting
    /// defers checking reads projected from the same entry (TIME-4, GEN-7).
    pub(super) fn child_guard_facts(
        &self,
        operation: EndpointOperation,
        child: &Expr,
    ) -> Vec<Fact> {
        if let Some(path) = self.tested_child(child) {
            return child_facts(operation, path);
        }
        // TIME-9, GEN-7, ERR-14: a guard on a dependent leaf or its
        // inferred alias already proves its known ancestors valid.
        // The leaf's all_valid fact must wait for specialization.
        if let Some((origin, _)) = self.steps_of(child)
            && origin.dependent
            && let Some(steps) = origin.parent
        {
            let (input, entry) = (origin.input, origin.entry);
            if entry.is_none() && steps.is_empty() {
                return vec![Fact::Valid(input)];
            }
            return child_facts(
                EndpointOperation::Valid,
                ChildPath {
                    input,
                    entry,
                    steps,
                },
            );
        }
        let Some(ChildOrigin {
            input: pack,
            entry: key,
            deferred: Some(path),
            ..
        }) = self.deferred_child_origin(child)
        else {
            return Vec::new();
        };
        // TIME-9: keep a separate proof for each ancestor, including
        // the entry. A join of sibling guards retains just their shared
        // prefixes, none of which grants a read of either sibling.
        let mut facts = vec![match &key {
            Some(entry) => Fact::ChildValid(ChildPath::pack_entry(pack, entry.clone())),
            None => Fact::DeferredPackGuard {
                pack,
                all_valid: false,
            },
        }];
        let at = |depth, proof| Fact::DeferredChildGuard {
            pack,
            key: key.clone(),
            path: path[..depth].to_vec(),
            proof,
        };
        for depth in 0..path.len() {
            facts.push(at(depth, DeferredProof::Collection));
            facts.push(at(depth + 1, DeferredProof::Valid));
        }
        if operation == EndpointOperation::AllValid {
            facts.push(at(path.len(), DeferredProof::Collection));
            facts.push(at(path.len(), DeferredProof::AllValid));
        }
        // FN-19d, TIME-4: a slice of a pack of one type says which child, and
        // a guard on the pack's own entry, or a read of it, is compared with
        // that. The entry itself is the guard above.
        if !path.is_empty()
            && self.env.inputs.pack_inputs.is_none()
            && let Some(child) = self.known_child(pack, key.as_ref(), &path)
            && child.path.steps.len() == path.len()
        {
            facts.extend(
                child_facts(operation, child.path).into_iter().filter(
                    |fact| !matches!(fact, Fact::ChildValid(path) if path.steps.is_empty()),
                ),
            );
        }
        facts
    }

    /// GEN-19b, ERR-14: a written `getattr_` can still be an unresolved
    /// call. Recover the same projection the entry reader saw when it
    /// deferred the binding's payload read.
    pub(super) fn deferred_binding_origin(
        &self,
        value: &Expr,
        node: Written<'_>,
    ) -> Option<ChildOrigin> {
        if !value.ty.is_untold() || self.env.inputs.pack_inputs.is_some() {
            return None;
        }
        let root = self.named_root(node)?;
        if let Some(origin) = self.flow.bound_children().get(&self.local_use(root)?) {
            let mut origin = origin.clone();
            origin.steps = None;
            origin
                .deferred
                .as_mut()?
                .extend(self.projected_path(root).0);
            return Some(origin);
        }
        let entry = self.following_read(root)?;
        let (pack, _) = self.pack_endpoint_base(&entry.retain())?;
        super::unification::type_pack(
            &self.env.signature.parameters[pack],
            &self.env.signature.generics,
        )?;
        let (path, read) = self.projected_path(entry);
        if path.is_empty() || read.at() != node.ungrouped().at() {
            return None;
        }
        Some(ChildOrigin {
            input: pack,
            entry: self.entry_key(pack, entry),
            steps: None,
            sliced: self.selects_in_slice(entry),
            deferred: Some(path),
            dependent: false,
            parent: None,
            may_be_absent: false,
        })
    }

    /// GEN-7, ERR-14: keep a projection's written path while its entry
    /// has no fitted type. A projection from an alias extends its path.
    pub(super) fn deferred_child_origin(&self, child: &Expr) -> Option<ChildOrigin> {
        let entry = self.deferred_pack_selection(child)?;
        let mut root = child;
        let mut suffix = Vec::new();
        loop {
            match &root.kind {
                ExprKind::BoundChild(local) | ExprKind::Local(local) => {
                    let mut origin = self.flow.bound_children().get(local)?.clone();
                    // Only the instance says which steps the path takes.
                    origin.steps = None;
                    origin.deferred.as_mut()?.extend(suffix.into_iter().rev());
                    return Some(origin);
                }
                ExprKind::DeferredMember {
                    base,
                    name,
                    instance_name,
                    ..
                } => {
                    suffix.push(match instance_name {
                        Some(selector) => WrittenStep::InstanceMember(selector.value.clone()),
                        None => WrittenStep::Member(name.clone()),
                    });
                    root = base;
                }
                ExprKind::Index { base, index } => {
                    let key = self
                        .child_index(index, None)
                        .map_or(WrittenStep::Constant(ConstantValue::Unknown), written_index);
                    suffix.push(key);
                    root = base;
                }
                ExprKind::DeferredPackRead if !suffix.is_empty() => {
                    let selected = self.selected_entry(root.at);
                    let key = (entry.key.map(EntryKey::Key))
                        .or_else(|| self.entry_key(entry.pack, selected.as_ref()?.view()));
                    // The walk from the leaf collected the steps in reverse.
                    suffix.reverse();
                    return Some(ChildOrigin {
                        input: entry.pack,
                        entry: key,
                        steps: None,
                        sliced: selected.is_some_and(|of| self.selects_in_slice(of.view())),
                        deferred: Some(suffix),
                        dependent: false,
                        parent: None,
                        may_be_absent: false,
                    });
                }
                _ => return None,
            }
        }
    }

    /// The steps written from `node` on, outermost first, and the whole
    /// projection they end at: `[0].bid` of `items[0]` in `items[0][0].bid`.
    fn projected_path<'t>(&self, node: Written<'t>) -> (Vec<WrittenStep>, Written<'t>) {
        let mut steps = Vec::new();
        let mut last = node;
        while let Some(next) = self.following_read(last) {
            // GEN-19b: the call written for a member read names its member.
            let called = self.member_call(next).map(|(_, name)| match name {
                MemberName::Field(name) => WrittenStep::Member(name),
                MemberName::Instance(name) => WrittenStep::InstanceMember(name),
            });
            steps.push(match next.projection() {
                None if let Some(member) = called => member,
                Some(CoreName::GetAttr) => {
                    WrittenStep::Member(next.projection_member().unwrap_or_default().to_string())
                }
                _ => next
                    .operand(Operand::Key)
                    .or_else(|| self.index_call(next).map(|(_, key)| key))
                    .map(|key| self.read_value(key, None))
                    .map_or(WrittenStep::Constant(ConstantValue::Unknown), written_index),
            });
            last = next;
        }
        (steps, last)
    }

    /// GEN-7: the read projected from `node`, the entry `key` of `pack`,
    /// whose shape the instance gives. True where a guard on a child of that
    /// entry settles it here. A read on the same path waits for the
    /// instance, one of a sibling is reported here (TIME-1, TIME-9).
    pub(super) fn deferred_child_read(
        &mut self,
        node: Written<'_>,
        pack: LocalId,
        key: Option<&EntryKey>,
    ) -> bool {
        if !self.reads_children() || self.following_read(node).is_none() {
            return false;
        }
        let (path, read) = self.projected_path(node);
        // ERR-14: even without an earlier guard the binding reads nothing.
        if self.modes.binding_child() == Some(read.at())
            || (self.selects_in_slice(node)
                && self.admit_sliced_path(pack, &path, read, DeferredRead::Value))
            || self.admit_deferred_path(pack, key, path, read, DeferredRead::Value)
        {
            return true;
        }
        // GEN-7a: even an unresolved selector needs a possible guard.
        // The entry reader leaves such selectors to the instance.
        if key.is_none() {
            self.pack_input_read(pack, None, read, false);
            return true;
        }
        false
    }

    /// FN-19d, TIME-1: judges the read of the child `path` of a slice's entry
    /// by the child alone: a guard on it, on its parent, or its own
    /// `all_valid` where it is read whole. That its entry is valid admits
    /// none. The instance compares the entries. False where only the instance
    /// knows the child, and the entry's guards are asked.
    fn admit_sliced_path(
        &mut self,
        pack: LocalId,
        path: &[WrittenStep],
        read: Written<'_>,
        kind: DeferredRead,
    ) -> bool {
        // A `ref` parameter is given no payload (FN-16).
        if self.env.inputs.pack_inputs.is_some() || self.is_reference(pack) {
            return false;
        }
        let Some(known) = self.known_child(pack, None, path) else {
            return false;
        };
        let child = known.path;
        let ends = child.steps.len() == path.len();
        // TIME-9: a delta is of the endpoint named, and an entry's own guards
        // admit the entry.
        if child.steps.is_empty() || (kind == DeferredRead::Delta && !ends) {
            return false;
        }
        let named = (known.ty.as_ref()).filter(|_| ends && kind == DeferredRead::Value);
        // CTRL-12: a `for` over the names of its fields reads none.
        if named.is_some_and(|ty| self.names_concrete_fields(read, ty)) {
            return true;
        }
        let whole = named.is_some_and(read_whole_all_valid);
        let admitted = if whole {
            self.sliced_child_admitted(&child, true)
        } else {
            self.sliced_child_admitted(&child, false)
                || self.sliced_child_admitted(&child.parent(), true)
        };
        if admitted || !known.shaped {
            return admitted;
        }
        if whole {
            self.unadmitted_whole(read, read.at());
        } else {
            self.unadmitted_child(read, read.at());
        }
        // One report for one child on a path.
        self.flow.prove([Fact::ChildValid(child.clone())]);
        if whole {
            self.flow.prove([Fact::AllValid(child)]);
        }
        true
    }

    /// Whether a guard that holds here can be one of `all_valid` of `child`,
    /// where `all_valid`, or else of `valid` of it (GEN-7a). `child` is of an
    /// entry of a slice, or is that entry.
    fn sliced_child_admitted(&self, child: &ChildPath, all_valid: bool) -> bool {
        // TIME-4: use only typed facts for a known child. Rebuilding
        // individual written paths here would undo their join.
        if self.guard_may_admit(child, all_valid) {
            return true;
        }
        // An entry may also be covered by a pack guard before fitting.
        all_valid
            && child.steps.is_empty()
            && self.flow.present().iter().any(|fact| match fact {
                Fact::DeferredPackGuard {
                    pack,
                    all_valid: true,
                } => *pack == child.input,
                Fact::AllValid(parent) => {
                    parent.entry.is_none() && parent.steps.is_empty() && parent.input == child.input
                }
                _ => false,
            })
    }

    /// TIME-4, GEN-7: apply the same guards to a direct use and an alias.
    /// False leaves admission of the entry itself to the caller.
    fn admit_deferred_path(
        &mut self,
        pack: LocalId,
        key: Option<&EntryKey>,
        path: Vec<WrittenStep>,
        read: Written<'_>,
        kind: DeferredRead,
    ) -> bool {
        let bounds = self.pack_cardinality(pack);
        // GEN-7: a missing key means the instance selects the entry.
        let matches_entry = |entry: &Option<EntryKey>| {
            entry
                .as_ref()
                .zip(key)
                .is_none_or(|(entry, key)| entry.may_match(key, bounds))
        };
        // TYPE-9: a collection proof at the read's own selector rules
        // out an atomic there. A proof at a possible selector match
        // also rules out an atomic for admission from that same selector.
        let facts = self.flow.present();
        let collection_depth = |wanted: &EntryKey| {
            facts
                .iter()
                .filter_map(|fact| match fact {
                    Fact::DeferredChildGuard {
                        pack: input,
                        key: entry,
                        path: prefix,
                        proof: DeferredProof::Collection,
                    } if *input == pack
                        && entry.as_ref() == Some(wanted)
                        && path.starts_with(prefix) =>
                    {
                        Some(prefix.len())
                    }
                    _ => None,
                })
                .max()
        };
        let definite_collection = key.and_then(collection_depth);
        let mut guarded_entry = kind == DeferredRead::Delta;
        for fact in facts {
            let (depth, entry) = match fact {
                Fact::DeferredChildGuard {
                    pack: guarded,
                    key: entry,
                    path: guard,
                    proof,
                } if *guarded == pack && matches_entry(entry) => {
                    guarded_entry = true;
                    if !may_prefix(guard, &path) {
                        continue;
                    }
                    let depth = match proof {
                        DeferredProof::Valid => guard.len(),
                        DeferredProof::AllValid => guard.len() + 1,
                        DeferredProof::Collection => continue,
                    };
                    (depth, entry.as_ref())
                }
                Fact::AllValid(parent)
                    if parent.input == pack
                        && parent.steps.is_empty()
                        && matches_entry(&parent.entry) =>
                {
                    (1, parent.entry.as_ref())
                }
                Fact::DeferredPackGuard {
                    pack: guarded,
                    all_valid: true,
                } if *guarded == pack => (1, key),
                Fact::ChildValid(parent)
                    if parent.input == pack
                        && parent.steps.is_empty()
                        && (parent.entry.as_ref() == key
                            || kind == DeferredRead::Delta && matches_entry(&parent.entry)) =>
                {
                    (0, parent.entry.as_ref())
                }
                Fact::Valid(input) if *input == pack => (0, key),
                _ => continue,
            };
            guarded_entry = true;
            if depth >= path.len()
                || kind == DeferredRead::Value
                    && Some(depth) > definite_collection.max(entry.and_then(collection_depth))
            {
                return true;
            }
        }
        // TIME-1: a runtime child index is checked when it runs, and the
        // instance tells what the entry is.
        if path.contains(&WrittenStep::Runtime) {
            return true;
        }
        if !guarded_entry {
            return false;
        }
        self.unadmitted_child(read, read.at());
        // One report for one child on a path.
        self.flow.prove([Fact::DeferredChildGuard {
            pack,
            key: key.cloned(),
            path,
            proof: DeferredProof::Valid,
        }]);
        true
    }
}

/// TIME-1: a constant key may name a child before its type is known.
fn written_index(key: Result<ConstantValue, Fault>) -> WrittenStep {
    match key {
        // One of another type names no child when the program
        // is compiled ([`label`]).
        Ok(value)
            if value.key().is_none()
                || matches!(
                    value,
                    ConstantValue::Int(_)
                        | ConstantValue::Bool(_)
                        | ConstantValue::Str(_)
                        | ConstantValue::Float(_)
                        | ConstantValue::Member(_)
                ) =>
        {
            WrittenStep::Constant(value)
        }
        Ok(_) | Err(Fault::NotConstant) => WrittenStep::Runtime,
        _ => WrittenStep::Constant(ConstantValue::Unknown),
    }
}

/// The guard that admits every child of `parent`, as a report names it.
fn all_valid_parent(parent: Option<&Written<'_>>) -> String {
    parent.map_or_else(
        || "`all_valid` of its parent".to_string(),
        |base| format!("`all_valid({})`", base.text()),
    )
}

/// A read of what an endpoint publishes in the cycle, which a node does not
/// make of its own result (TIME-9).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum OwnTick {
    /// `modified`.
    Modified,
    /// `delta_value`.
    Delta,
    /// Core's `removed_value`, of a window (TYPE-11).
    Removed,
}

impl OwnTick {
    /// The read that `operation` is, where it is one.
    pub(super) fn of(operation: EndpointOperation) -> Option<Self> {
        match operation {
            EndpointOperation::Modified => Some(Self::Modified),
            EndpointOperation::DeltaValue => Some(Self::Delta),
            _ => None,
        }
    }

    /// Its name as it is written.
    fn name(self) -> &'static str {
        match self {
            Self::Modified => "modified",
            Self::Delta => "delta_value",
            Self::Removed => "removed_value",
        }
    }
}

impl Typer<'_> {
    /// Whether the call of `removed_value` with the argument list `list` is
    /// one of the node's own window, which is then reported.
    pub(super) fn removes_own(&mut self, list: &SourceUse) -> bool {
        matches!(self.call_entries(list).as_slice(), [(false, _, argument)]
            if self.own_tick(OwnTick::Removed, argument.at(), argument))
    }

    /// Reports `argument`, given to the operation `read` written at `at`,
    /// where it is the node's own `out` or a place in it, and says whether it
    /// was. TIME-9: "Whether the cycle has a delta, and what it is, is
    /// settled when the evaluation ends (TIME-7), so `delta_value` and
    /// `modified` reject for `out` and for a place in it (`out.tick_read`),
    /// in a handler's condition, in its body and in `stop`, and
    /// `removed_value` of a window that is `out` or a place in it rejects
    /// with them. A read rejected with `out.tick_read` has that code alone,
    /// whatever its guard or place." Of a `ref` result only `modified` does:
    /// the others are `ref.read` (FN-16). In `start` the read is
    /// `out.lifecycle`, as any of `out` is.
    ///
    /// The place is named and not read; an index in it is read, as any
    /// value is.
    pub(super) fn own_tick(&mut self, read: OwnTick, at: Location, argument: &SourceUse) -> bool {
        let named = argument.view().ungrouped();
        let Some((out, part)) = self.own_root(named) else {
            return false;
        };
        let hook = self.modes.hook();
        let window =
            |ty: &Type| matches!(ty, Type::RollingWindow { .. } | Type::Unknown | Type::Hole);
        let child = part.map(|_| named.text().to_string());
        let designation = match read {
            OwnTick::Modified => None,
            OwnTick::Delta => Some(RefRead::Delta),
            OwnTick::Removed => Some(RefRead::Removed),
        };
        let reference = designation
            .filter(|_| matches!(hook, Some(Hook::When | Hook::Stop)) && self.designates(out));
        if let Some(root) = part {
            // It is no place, or no hook reads `out` here.
            let Some(place) = self.own_projection(named, root) else {
                return true;
            };
            // A window is typed as the list it holds: its declared type says.
            let removes =
                read != OwnTick::Removed || self.child_type(&place).is_none_or(|ty| window(&ty));
            // FN-16: a typed projection rooted at a ref designation is
            // rejected before ordinary endpoint admission.
            if let Some(read) = reference
                && self.rooted_at_out(&place)
                && removes
            {
                self.ref_read(out, child.as_deref(), read, named.at());
                return true;
            }
            if !self.own_place(&place) || !removes {
                self.results.diagnostics.emit(error(
                    Category::Phase,
                    codes::ENDPOINT_ARGUMENT,
                    named.at(),
                    format!(
                        "`{}` takes a temporal input of `{}` by its name, or `out`",
                        read.name(),
                        self.env.declaration.name
                    ),
                    "TIME-9",
                ));
                return true;
            }
        } else if read == OwnTick::Removed && !window(&self.flow.locals()[out].ty) {
            return false;
        } else if read == OwnTick::Removed && hook == Some(Hook::Start) {
            self.out_lifecycle(
                named.at(),
                "`out` is neither read nor written in `start`".to_string(),
            );
            return true;
        }
        if !matches!(hook, Some(Hook::When | Hook::Stop)) {
            return child.is_some();
        }
        if let Some(read) = reference {
            self.ref_read(out, None, read, at);
            return true;
        }
        self.results.diagnostics.emit(
            error(
                Category::Phase,
                codes::OUT_TICK_READ,
                named.at(),
                format!(
                    "`{}` asks what `{}` publishes in this cycle, which is settled when the \
                     evaluation ends",
                    read.name(),
                    named.text()
                ),
                "TIME-9",
            )
            .with_note(
                "`out`, `valid(out)` and `all_valid(out)` read what the writes so far have made, \
                 and a node keeps in a `let` or a `state` what it needs of a write",
            ),
        );
        true
    }
}

impl<'a> Written<'a> {
    /// EXPR-1, EXPR-7: the projection's key names the field even when
    /// the written origin includes a group or a block.
    fn projection_member(self) -> Option<&'a str> {
        match self.operand(Operand::Key)?.term() {
            Term::Atom(Literal::Member(name)) => Some(name.as_ref()),
            _ => None,
        }
    }

    /// EXPR-7, GEN-19: a direct projection keeps its own reader.
    fn projection(self) -> Option<CoreName> {
        match self.term() {
            Term::Apply {
                head: Head::Identity(identity @ (CoreName::GetItem | CoreName::GetAttr)),
                ..
            } => Some(*identity),
            _ => None,
        }
    }
}

/// What a test of `valid` or `all_valid` of a child proves where it
/// holds: the child is valid, which admits its read (TIME-1), and so is
/// the input it is of, a collection valid "where any element, field or
/// entry is valid" (TIME-9). `all_valid` also admits each of the child's
/// own children.
pub(super) fn child_facts(operation: EndpointOperation, path: ChildPath) -> Vec<Fact> {
    let mut facts = Vec::new();
    // A guard on one pack entry proves nothing about the other inputs.
    if path.entry.is_none() {
        facts.push(Fact::Valid(path.input));
    }
    // TIME-9: every containing collection is valid. Stop at this
    // entry, and keep all_valid confined to the child tested.
    let mut ancestor = path.clone();
    while ancestor.steps.pop().is_some() {
        if ancestor.entry.is_some() || !ancestor.steps.is_empty() {
            facts.push(Fact::ChildValid(ancestor.clone()));
        }
    }
    facts.push(Fact::ChildValid(path.clone()));
    if operation == EndpointOperation::AllValid {
        facts.push(Fact::AllValid(path));
    }
    facts
}

/// What `all_valid` of a temporal input proves where it holds: each of
/// its children is valid, "`all_valid(parts)` admits every child"
/// (TIME-1).
pub(super) fn all_valid_fact(input: LocalId) -> Fact {
    Fact::AllValid(ChildPath {
        input,
        entry: None,
        steps: Vec::new(),
    })
}

/// A constant as the stages after the analyser hold a `switch` label's
/// value (`hir::Case::value`) and a key a child is read by: of the
/// types a label may be (CTRL-12), and a float. A member of an enum is
/// by its position among the members of `ty`, the selector's enum.
/// `None` for one of another type, or not valued.
pub(super) fn label(program: &Program, value: &ConstantValue, ty: &Type) -> Option<LabelValue> {
    Some(match value {
        ConstantValue::Int(value) => LabelValue::Int(*value),
        ConstantValue::Bool(value) => LabelValue::Bool(*value),
        ConstantValue::Str(value) => LabelValue::Str(value.clone()),
        ConstantValue::Float(value) => return LabelValue::float(*value),
        ConstantValue::Member(named) => {
            let Some(Type::Named {
                module,
                declaration,
                ..
            }) = not_null(Some(ty))
            else {
                return None;
            };
            let Some(Detail::Enum(read)) = program.modules[*module].details.get(*declaration)
            else {
                return None;
            };
            LabelValue::Member(
                read.members
                    .iter()
                    .position(|member| member.name == named.name)?,
            )
        }
        _ => return None,
    })
}

/// What [`Typer::hold_entry`] finds of the entry a `let` holds.
pub(super) struct EntryBinding {
    /// What the local keeps of it.
    pub(super) held: HeldEntry,
    /// Its identity, which a guard and a read of it share.
    pub(super) origin: ChildOrigin,
    /// The type it is declared with.
    pub(super) ty: Type,
}

impl Typer<'_> {
    /// What a `let` given `value` holds, where that is an entry of a pack of
    /// temporal inputs. `None` for every other value.
    pub(super) fn hold_entry(&self, value: &Expr) -> Option<EntryBinding> {
        let known = match &value.kind {
            ExprKind::PackEntry { key, .. } => Some(key),
            ExprKind::DeferredPackRead => None,
            _ => return None,
        };
        let mut origin = self.whole_input_origin(value)?;
        let pack = origin.input;
        if known.is_none()
            && let Some(written) = self.selected_entry(value.at)
        {
            origin.sliced = self.selects_in_slice(written.view());
            // A child read through the name keeps the selector it waits for.
            origin.entry = self.constant_entry_key(pack, written.view());
        }
        let ty = if known.is_none() && value.ty.is_untold() {
            // GEN-7: the instance gives the entry's shape, so a path through
            // the name is kept as it is written.
            origin.deferred = Some(Vec::new());
            Type::Unknown
        } else {
            self.packed_input_type(pack, known)
                .unwrap_or(&value.ty)
                .clone()
        };
        Some(EntryBinding {
            held: HeldEntry {
                pack: self.flow.locals()[pack].at,
                key: known.cloned(),
                at: value.at,
            },
            origin,
            ty,
        })
    }

    /// GEN-7: whether the name `local`, written at `node`, is the base of a
    /// child whose shape the instance gives, and that child settles the read,
    /// as it does in `d[0].bid`.
    pub(super) fn defers_entry_child(&mut self, local: LocalId, node: Written<'_>) -> bool {
        if self.env.inputs.pack_inputs.is_some() || !self.flow.locals()[local].ty.is_untold() {
            return false;
        }
        let Some(pack) = self.entry_pack(local) else {
            return false;
        };
        let key = (self.flow.bound_children().get(&local)).and_then(|origin| origin.entry.clone());
        self.deferred_child_read(node, pack, key.as_ref())
    }
}

impl<'a> Typer<'a> {
    /// FN-19: a direct selection of one of this node's temporal inputs.
    /// A subsequent field or index is handled by the child endpoint reader.
    pub(super) fn pack_endpoint_base(&self, node: &SourceUse) -> Option<(LocalId, SourceUse)> {
        if !node.direct()
            || !matches!(
                node.term(),
                Term::Apply {
                    head: Head::Identity(CoreName::GetItem),
                    ..
                }
            )
        {
            return None;
        }
        let base = node.operand(crate::body::terms::Operand::Base)?.ungrouped();
        let pack = self.pack_entries_of(base.view())?;
        (self.is_temporal_input(pack) && self.env.signature.parameters.get(pack)?.pack.is_some())
            .then_some((pack, base))
    }

    /// The selection of a pack entry read at `at`, as it is written.
    fn selected_entry(&self, at: Location) -> Option<SourceUse> {
        // A positional argument wrapper can have the same span as the
        // selection it holds.
        let written = self
            .retained_operand(Read::Selection, at)?
            .retain()
            .condition_term();
        (written.span() == at.span).then_some(written)
    }

    /// What a direct pack-entry guard (`valid(items[k])`, `all_valid(items[k])`,
    /// or single-input `modified(items[k])`) proves at declaration or in an
    /// instance (FN-19, GEN-7, TIME-1, TIME-4).
    ///
    /// A negative integer on a positional pack stays relative to the end
    /// (`EntryKey::FromEnd`) rather than degrading to a wildcard
    /// `Fact::DeferredPackGuard`; an impossible concrete key (such as a
    /// negative integer on a named pack or a string key on a positional pack)
    /// proves nothing. A dependent key or a position in a slice waits
    /// for the instance (FN-19d). A parameter also records the selector
    /// so a value projection can recognize the same root.
    pub(super) fn direct_pack_guard_facts(
        &self,
        operation: EndpointOperation,
        value: &Expr,
    ) -> Vec<Fact> {
        match &value.kind {
            ExprKind::PackEntry { pack, key, .. } => child_facts(
                operation,
                ChildPath::pack_entry(*pack, EntryKey::Key(key.clone())),
            ),
            ExprKind::DeferredPackRead => {
                let Some(written) = self.selected_entry(value.at) else {
                    return Vec::new();
                };
                let Some((pack, _)) = self.pack_endpoint_base(&written) else {
                    return Vec::new();
                };
                let Some(key_operand) = written.view().operand(crate::body::terms::Operand::Key)
                else {
                    return Vec::new();
                };
                let deferred = || {
                    vec![Fact::DeferredPackGuard {
                        pack,
                        all_valid: operation == EndpointOperation::AllValid,
                    }]
                };
                // FN-19d, TIME-4: a slice numbers entries from zero again.
                // Its position becomes an input key only in the instance.
                if self.selects_in_slice(written.view()) {
                    return deferred();
                }
                match self.read_value(key_operand, None) {
                    Ok(ConstantValue::Int(position)) if position >= 0 => {
                        match usize::try_from(position).ok() {
                            Some(pos) => child_facts(
                                operation,
                                ChildPath::pack_entry(pack, EntryKey::Key(PackKey::Position(pos))),
                            ),
                            None => Vec::new(),
                        }
                    }
                    Ok(ConstantValue::Int(position)) => {
                        if self.is_positional_pack(pack) {
                            child_facts(
                                operation,
                                ChildPath::pack_entry(
                                    pack,
                                    EntryKey::FromEnd(position.unsigned_abs()),
                                ),
                            )
                        } else {
                            Vec::new()
                        }
                    }
                    Ok(ConstantValue::Str(name)) => {
                        if !self.is_positional_pack(pack) {
                            child_facts(
                                operation,
                                ChildPath::pack_entry(pack, EntryKey::Key(PackKey::Name(name))),
                            )
                        } else {
                            Vec::new()
                        }
                    }
                    Ok(ConstantValue::Parameter { at, .. }) => {
                        let mut facts = child_facts(
                            operation,
                            ChildPath::pack_entry(pack, EntryKey::Parameter(at)),
                        );
                        facts.push(Fact::DeferredPackGuard {
                            pack,
                            all_valid: operation == EndpointOperation::AllValid,
                        });
                        facts
                    }
                    Ok(
                        ConstantValue::Unknown
                        | ConstantValue::Unevaluated
                        | ConstantValue::Named { .. }
                        | ConstantValue::Constructed { .. }
                        | ConstantValue::Field(..)
                        | ConstantValue::Entry(..)
                        | ConstantValue::Unary(..)
                        | ConstantValue::Binary(..)
                        | ConstantValue::Choice(..),
                    )
                    | Err(_) => deferred(),
                    Ok(_) => Vec::new(),
                }
            }
            _ => Vec::new(),
        }
    }

    /// The identity of a selected input. A declaration can know a written
    /// key before it knows the shape of that entry (FN-19, GEN-7).
    pub(super) fn pack_endpoint_selection(&self, value: &Expr) -> Option<PackEndpointSelection> {
        match &value.kind {
            ExprKind::PackEntry { pack, key, .. } => Some(PackEndpointSelection {
                pack: *pack,
                key: Some(key.clone()),
            }),
            ExprKind::DeferredPackRead => {
                let written = self.selected_entry(value.at)?;
                let (pack, _) = self.pack_endpoint_base(&written)?;
                Some(PackEndpointSelection {
                    pack,
                    key: self.endpoint_key(written.view()),
                })
            }
            _ => None,
        }
    }

    /// True when `pack` is a parameter pack declared by position (`...T` or `...Ts`).
    pub(super) fn is_positional_pack(&self, pack: LocalId) -> bool {
        self.env
            .signature
            .parameters
            .get(pack)
            .is_some_and(|parameter| parameter.pack == Some(Pack::Positional))
    }

    /// The admitted `(minimum, maximum)` entry count of pack parameter `pack`.
    pub(super) fn pack_cardinality(&self, pack: LocalId) -> (u64, Option<u64>) {
        let Some(parameter) = self.env.signature.parameters.get(pack) else {
            return (0, None);
        };
        let (mut minimum, mut maximum) = parameter.pack_bounds;
        if let Type::Parameter { at, .. } = &parameter.ty
            && let Some((type_min, type_max)) =
                super::pack_lengths::pack_lengths(self.env.program, *at)
        {
            minimum = minimum.max(type_min);
            maximum = match (maximum, type_max) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
        }
        (minimum, maximum)
    }

    /// The constant key in a direct pack selection, keeping a negative integer
    /// on a positional pack relative to the end until fitting (FN-19, TIME-4).
    /// Only an instance says which entry a position in a slice is (FN-19d).
    pub(super) fn entry_key(&self, pack: LocalId, written: super::Written<'_>) -> Option<EntryKey> {
        let key = match self.held_entry_origin(written) {
            Some(held) => held.entry.clone(),
            None => self.constant_entry_key(pack, written),
        };
        // GEN-7a: keep the identity of an unresolved selector on a
        // child path. A bare entry still awaits its fitted key.
        key.filter(|key| {
            !matches!(key, EntryKey::Parameter(_)) || self.following_read(written).is_some()
        })
    }

    /// [`Typer::entry_key`] of a written selection, a selector that waits for
    /// the instance among them.
    fn constant_entry_key(&self, pack: LocalId, written: super::Written<'_>) -> Option<EntryKey> {
        if self.selects_in_slice(written) {
            return None;
        }
        match self
            .read_value(written.operand(crate::body::terms::Operand::Key)?, None)
            .ok()?
        {
            ConstantValue::Int(position) if position >= 0 => Some(EntryKey::Key(
                PackKey::Position(usize::try_from(position).ok()?),
            )),
            ConstantValue::Int(position) if self.is_positional_pack(pack) => {
                Some(EntryKey::FromEnd(position.unsigned_abs()))
            }
            ConstantValue::Str(name) => Some(EntryKey::Key(PackKey::Name(name))),
            ConstantValue::Parameter { at, .. } => Some(EntryKey::Parameter(at)),
            _ => None,
        }
    }

    /// Whether the pack selection `written`, or the one that the `let` it names
    /// holds, is one of a slice (FN-19d).
    fn selects_in_slice(&self, written: super::Written<'_>) -> bool {
        if let Some(held) = self.held_entry_origin(written) {
            return held.sliced;
        }
        (written.operand(crate::body::terms::Operand::Base))
            .is_some_and(|base| self.sliced_pack(base).is_some())
    }

    /// The constant key in a direct pack selection that awaits its instance.
    pub(super) fn endpoint_key(&self, written: super::Written<'_>) -> Option<PackKey> {
        if self.selects_in_slice(written) {
            return None;
        }
        match self
            .read_value(written.operand(crate::body::terms::Operand::Key)?, None)
            .ok()?
        {
            ConstantValue::Int(position) => {
                Some(PackKey::Position(usize::try_from(position).ok()?))
            }
            ConstantValue::Str(name) => Some(PackKey::Name(name)),
            _ => None,
        }
    }
}

impl<'a> Typer<'a> {
    /// FN-19: the selected entry has the same lifecycle and admission
    /// checks as a direct input, with the entry's own guards.
    pub(super) fn pack_input_read(
        &mut self,
        pack: LocalId,
        key: Option<EntryKey>,
        written: super::Written<'_>,
        needs_all_valid: bool,
    ) {
        self.admitted_payload_read(
            pack,
            written.at(),
            needs_all_valid,
            Some((key, written.text().to_string())),
        );
    }

    /// Shared input lifecycle and admission checks. Only a whole
    /// payload read needs all_valid of a struct, tuple or fixed list.
    pub(super) fn input_read(&mut self, local: LocalId, at: Location, needs_all_valid: bool) {
        self.input_payload_read(local, at, needs_all_valid, None);
    }

    /// Checks a hook's read of a temporal input, or of an entry of an input pack
    /// (`packed`: its key and its text), against its admission (TIME-5).
    pub(super) fn input_payload_read(
        &mut self,
        local: LocalId,
        at: Location,
        needs_all_valid: bool,
        packed: Option<(Option<hir::PackKey>, String)>,
    ) {
        let packed = packed.map(|(key, name)| (key.map(EntryKey::Key), name));
        self.admitted_payload_read(local, at, needs_all_valid, packed);
    }

    /// [`Typer::input_payload_read`] of an entry that can still be named from
    /// the pack's end (FN-19).
    pub(super) fn admitted_payload_read(
        &mut self,
        local: LocalId,
        at: Location,
        needs_all_valid: bool,
        packed: Option<(Option<EntryKey>, String)>,
    ) {
        // ERR-14: a read by the name of a `let` is one of the entry it holds.
        if packed.is_none()
            && let Some(read) = self.entry_read(local)
        {
            // The instance knows the key, and judges the read.
            if read.key.is_some() || !matches!(self.modes.hook(), Some(Hook::When | Hook::Stop)) {
                let packed = Some((read.key, read.name));
                self.admitted_payload_read(read.pack, at, needs_all_valid, packed);
            }
            return;
        }
        let is_packed = packed.is_some();
        let (key, name) = packed.unwrap_or_else(|| (None, self.flow.locals()[local].name.clone()));
        if self.modes.initializer() == Some(Initializer::State) {
            self.results.diagnostics.emit(error(
                Category::Phase,
                codes::STATE_INPUT_READ,
                at,
                format!(
                    "`{name}` is a temporal input, and a `state` is given its first value \
                     before any input has one"
                ),
                "TIME-5",
            ));
            return;
        }
        // A cache is "initialized on every start" (TIME-6), which is
        // "before any [input] has a value" (TIME-5).
        if self.modes.initializer() == Some(Initializer::Cache) {
            self.results.diagnostics.emit(
                error(
                    Category::Phase,
                    codes::CACHE_INPUT_READ,
                    at,
                    format!(
                        "`{name}` is a temporal input, and a `cache` is given its first value \
                         on every start, before any input has one"
                    ),
                    "TIME-5",
                )
                .with_note("a `when` reads it, and may assign the cache"),
            );
            return;
        }
        let (unproved, rule) = match self.modes.hook() {
            Some(Hook::Start) => {
                self.input_lifecycle(at, &name);
                return;
            }
            Some(Hook::When) => ("this `when` does not require it to be", "TIME-4"),
            Some(Hook::Stop) => ("`stop` requires no input to be", "TIME-5"),
            None => return,
        };
        // TIME-1, TIME-4: a whole read needs all_valid. Passing on the
        // endpoint's delta only needs the input's admission (TIME-7).
        if is_packed
            && self.flow.present().iter().any(|fact| match fact {
                Fact::DeferredPackGuard { pack, all_valid } => {
                    *pack == local && (!needs_all_valid || *all_valid)
                }
                Fact::ChildValid(path) => {
                    key.is_none()
                        && !needs_all_valid
                        && path.input == local
                        && path.entry.is_some()
                        && path.steps.is_empty()
                }
                _ => false,
            })
        {
            // The instance resolves its selector before it checks this read.
            return;
        }
        // An entry named from the pack's end can be one a guard names from
        // its start (FN-19, TIME-4).
        let pack_path = key.map(|key| ChildPath::pack_entry(local, key));
        let guarded = |all_valid| {
            pack_path
                .as_ref()
                .is_some_and(|path| self.guard_may_admit(path, all_valid))
        };
        let valid = pack_path
            .as_ref()
            .map_or(Fact::Valid(local), |path| Fact::ChildValid(path.clone()));
        let is_valid = guarded(false)
            || self.flow.present().contains(&valid)
            || self.flow.present().contains(&Fact::Valid(local));
        if needs_all_valid {
            let direct = children::all_valid_fact(local);
            let is_all_valid = guarded(true);
            let all_valid = pack_path.map_or_else(|| direct.clone(), Fact::AllValid);
            if is_all_valid || self.flow.present().contains(&direct) {
                return;
            }
            let given = if is_valid {
                format!("`valid({name})` is true once any child is, and admits no whole read")
            } else {
                unproved.to_string()
            };
            self.results.diagnostics.emit(
                error(
                    Category::Phase,
                    codes::PAYLOAD_UNGUARDED,
                    at,
                    format!(
                        "`{name}` is read whole here, and may not be all valid: {given}, and \
                         no `all_valid({name})` guards the read"
                    ),
                    "TIME-1",
                )
                .with_note(format!(
                    "a struct, a tuple or a fixed list is read whole where its `all_valid` \
                     holds: `when all_valid({name}) {{ ... }}`"
                )),
            );
            // One report for one input on a path.
            self.flow.prove([valid, all_valid]);
            return;
        }
        if is_valid {
            return;
        }
        self.results.diagnostics.emit(
            error(
                Category::Phase,
                codes::PAYLOAD_UNGUARDED,
                at,
                format!(
                    "`{name}` may not be valid here: {unproved}, and no `valid({name})` \
                     guards the read"
                ),
                rule,
            )
            .with_note(format!(
                "a guard proves it where the read stands: `if valid({name}) {{ ... }}`"
            )),
        );
        // A failed read of an unresolved entry proves nothing about
        // the other entries (GEN-7).
        if !is_packed || pack_path.is_some() {
            self.flow.prove([valid]);
        }
    }

    /// True while a node's `expect` condition is read (FN-20): it is no
    /// hook, and reads each input's value as a hook does. A graph's reads
    /// a connection, which it rejects.
    pub(super) fn node_condition(&self) -> bool {
        self.modes.expecting()
            && !self.modes.graph()
            && self.env.declaration.kind.role() == Some(crate::program::Role::Temporal)
    }

    /// Reports a read of a `signal` input's payload in a hook. TYPE-12:
    /// "`signal` is a complete temporal input constraint with no
    /// readable payload": it is given to an endpoint operation, as
    /// `modified(tick)`, and read nowhere. A read in `start` is
    /// `input.lifecycle`, reported once.
    /// For a pack, `entry` supplies the selected type and expression.
    pub(super) fn signal_read(
        &mut self,
        local: LocalId,
        at: Location,
        entry: Option<(&Type, &str)>,
    ) {
        let ty = entry.map_or(&self.flow.locals()[local].ty, |(ty, _)| ty);
        // FN-20: a node's condition reads its inputs' values, as a hook does.
        let hook = matches!(self.modes.hook(), Some(Hook::When | Hook::Stop))
            || self.node_condition() && !self.modes.type_query();
        // A `ref` one is reported as a `ref` parameter (`ref_read`).
        if !matches!(ty.omission_removed(), Type::Signal)
            || !self.is_temporal_input(local)
            || !hook
            || self.is_reference(local)
        {
            return;
        }
        let name = match entry {
            Some((_, written)) => written.to_string(),
            None => self.flow.locals()[local].name.clone(),
        };
        let diagnostic = error(
            Category::Type,
            codes::TYPE_NOT_ORDINARY,
            at,
            format!("`{name}` is a `signal`, which has no payload to read"),
            "TYPE-12",
        );
        // The ordinary note names an input that can be given directly
        // to an endpoint operation.
        self.results.diagnostics.emit(match entry {
            Some(_) => diagnostic,
            None => diagnostic.with_note(format!(
                "a signal is given to an endpoint operation: `modified({name})`"
            )),
        });
    }
}
