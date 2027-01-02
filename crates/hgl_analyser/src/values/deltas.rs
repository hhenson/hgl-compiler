//! The delta of a collection, of a nullable, of a tuple or of a struct as a
//! type of its own: its properties, and a delta constructed from them, held to the
//! bounds of its type and to naming no entry twice (TYPE-16). Part of the
//! typing pass ([`super`]).

use super::Written;
use crate::body::terms::Aggregate;
use crate::declared::MemberTypes;
use crate::near_names::{among_members, among_names};
use easy_ext::ext;
use hgl_diagnostics::{Among, Category, Location};

use super::Typer;
use super::collection_constants::KeyPool;
use super::fit::{nullable, placed};
use super::held::omission_removed;
use super::list_extent::ListConstant;
use crate::constant::CompareConstants;
use crate::hir::{Argument, Expr, ExprKind, Value};
use crate::program::Program;

use crate::types::{ConstantValue, Detail, GenericKind, NamedKind, Scalar, Type};
use crate::{codes, error};

/// What a delta literal may write.
#[ext(DeltaProperties)]
impl Program {
    /// The properties of the delta of `of`, each with its type, in
    /// the order TYPE-16 has them. `None` for a type whose delta is no
    /// type of its own, or is not known yet.
    ///
    /// "`set<K>`: ... the properties `added` and `removed`, each a
    /// `set<K>`"; "`dict<K, V>`: ... the properties `updated`, a
    /// `dict<K, delta<V>>` of each key added or changed with its delta,
    /// and `removed`, a `set<K>`"; "`V?`: ... an optional, with the
    /// property `value`, a `delta<V>?`: null for a published null"; "A
    /// struct: ... a property for each field `name: F`, of the same
    /// name and of type `delta<F>?`: null where the field did not
    /// change", and `removed`, a `set<str>`, but where a field has that
    /// name (TYPE-16i); and of a tuple with positions `updated`, a tuple of
    /// each position's delta, null where it has no update, and `removed`, a
    /// `set<i64>` of the positions that lost their value (TYPE-16c).
    pub(super) fn delta_properties(&self, of: &Type) -> Option<Vec<(String, Type)>> {
        // A wholly unknown payload does not yet say what shape its
        // delta has. A written generic parameter still has a symbolic delta.
        let property_delta = |ty: &Type| {
            if ty.is_untold() {
                ty.clone()
            } else {
                Type::delta(ty.clone())
            }
        };
        match of {
            Type::Set(_) => Some(vec![
                ("added".to_string(), of.clone()),
                ("removed".to_string(), of.clone()),
            ]),
            // "`list<V>`, `list<V, N>`: ... the properties `updated`, a
            // `dict<i64, delta<V>>` of each changed position with its
            // delta, `removed`, a `set<i64>` of the positions that lost
            // their value, and `size_modified`, an `i64?`".
            Type::List { element, .. } => {
                let position = || Box::new(Type::Scalar(Scalar::I64));
                Some(vec![
                    (
                        "updated".to_string(),
                        Type::Dict {
                            key: position(),
                            value: Box::new(property_delta(element)),
                        },
                    ),
                    ("removed".to_string(), Type::Set(position())),
                    (
                        "size_modified".to_string(),
                        nullable(Type::Scalar(Scalar::I64)),
                    ),
                ])
            }
            Type::Tuple(positions) => Some(vec![
                ("updated".to_string(), Type::updated_positions(positions)),
                (
                    "removed".to_string(),
                    Type::Set(Box::new(Type::Scalar(Scalar::I64))),
                ),
            ]),
            Type::Dict { key, value } => Some(vec![
                (
                    "updated".to_string(),
                    Type::Dict {
                        key: key.clone(),
                        value: Box::new(property_delta(value)),
                    },
                ),
                ("removed".to_string(), Type::Set(key.clone())),
            ]),
            Type::Nullable(payload) => Some(vec![(
                "value".to_string(),
                nullable(property_delta(payload)),
            )]),
            // TYPE-16: "`atomic<W?>`, W an ordinary value type: a type of
            // its own, an optional, with the property `value`, a `W?`: the
            // whole value published, null for a published null".
            Type::Atomic(inner) if matches!(&**inner, Type::Nullable(_)) => {
                Some(vec![("value".to_string(), (**inner).clone())])
            }
            Type::Named {
                module,
                declaration,
                widths,
                arguments,
                kind: NamedKind::Struct,
                ..
            } => {
                let Some(Detail::Struct(read)) = self.modules[*module].details.get(*declaration)
                else {
                    return None;
                };
                // Each field's type, with the struct's generic
                // arguments in place, as a field read has it.
                let own: Vec<Location> = read.generics.iter().map(|generic| generic.at).collect();
                let types = self
                    .specialized_members(read, arguments, widths.as_deref())
                    .unwrap_or_else(|| vec![Type::Unknown; read.members.len()]);
                let mut properties: Vec<_> = read
                    .members
                    .iter()
                    .zip(types)
                    .map(|(member, ty)| {
                        let ty = placed(ty, &own);
                        // A field whose type is not known has a
                        // delta that is not known either.
                        let delta = if ty.is_untold() {
                            ty
                        } else {
                            // TYPE-14, TYPE-16a: the `?` of an optional
                            // field of no ordinary type is not published.
                            nullable(Type::delta(omission_removed(self, &ty).clone()))
                        };
                        (member.name.clone(), delta)
                    })
                    .collect();
                if properties.iter().all(|(name, _)| name != "removed") {
                    let names = Type::Set(Box::new(Type::Scalar(Scalar::Str)));
                    properties.push(("removed".to_string(), names));
                }
                Some(properties)
            }
            _ => None,
        }
    }
}

impl<'a> Typer<'a> {
    /// A property of a delta that is a type of its own (TYPE-16):
    /// `change.added`, of a set's delta; `change.updated`, of a
    /// dictionary's; `change.value`, of a nullable's; `change.bid`, of
    /// a struct's.
    pub(super) fn delta_property(
        &mut self,
        base: Expr,
        name: &str,
        at: Location,
        of: &Type,
    ) -> (ExprKind, Type) {
        let Some(properties) = self.env.program.delta_properties(of) else {
            return (ExprKind::Unread, Type::Unknown);
        };
        let member = properties.iter().position(|(property, _)| property == name);
        let Some(member) = member else {
            self.results.diagnostics.emit(
                error(
                    Category::Name,
                    codes::MEMBER_UNKNOWN,
                    at,
                    format!("`{}` has no property `{}`", base.ty, name),
                    "TYPE-16",
                )
                .with_note(format!("it has {}", listed(&properties)))
                .seeking(name, among_properties(&base.ty, &properties)),
            );
            return (ExprKind::Unread, Type::Unknown);
        };
        let ty = properties[member].1.clone();
        let kind = ExprKind::Field {
            base: Box::new(base),
            member,
        };
        (kind, ty)
    }

    /// Reports the constructor at `node`, of
    /// a delta that is `ty`, another type the language has: at each
    /// property it names, or at the constructor where it names none
    /// (TYPE-16, `delta.argument_name`).
    pub(super) fn no_delta_constructor(&mut self, node: Written<'_>, ty: &Type) {
        let names: Vec<_> = self.supplied(node).filter_map(|(name, _)| name).collect();
        let places = if names.is_empty() {
            vec![(Location::new(self.env.file, node.span()), None)]
        } else {
            names
                .iter()
                .map(|name| {
                    (
                        Location::new(self.env.file, name.span),
                        Some(name.text.as_ref().to_string()),
                    )
                })
                .collect()
        };
        for (at, property) in places {
            let message = match property {
                Some(property) => format!(
                    "this delta is `{ty}`, another type the language has, which has no \
                     constructor and no property `{property}`"
                ),
                None => format!(
                    "this delta is `{ty}`, another type the language has, which has no \
                     constructor"
                ),
            };
            self.results.diagnostics.emit(
                error(
                    Category::Name,
                    codes::DELTA_ARGUMENT_NAME,
                    at,
                    message,
                    "TYPE-16",
                )
                .with_note(format!("a `{ty}` is written as its type writes it")),
            );
        }
    }

    /// The entries of the properties `written` gives at `position` that
    /// are written out in brackets or braces: each member, or each key,
    /// with what it is as a constant of the property's element or key
    /// type (`crate::constant`). One that is no constant is known only
    /// as the program runs, and is left out.
    fn delta_entries<'w>(
        &self,
        written: &[(usize, Written<'w>, Type)],
        position: usize,
        arguments: &[Argument],
        pool: &mut KeyPool,
    ) -> Vec<(Written<'w>, ConstantValue)> {
        let mut entries = Vec::new();
        for (_, value, ty) in written.iter().filter(|(at, _, _)| *at == position) {
            let element = match ty {
                Type::Set(element) | Type::List { element, .. } => element.as_ref(),
                Type::Dict { key, .. } => key.as_ref(),
                _ => continue,
            };
            let value = value.ungrouped();
            if !matches!(
                value.aggregate(),
                Some(Aggregate::Sequence | Aggregate::Braces)
            ) {
                continue;
            }
            let property = arguments.iter().find(|arg| arg.parameter == Some(position));
            for (index, entry) in value.entries().enumerate() {
                // `key: value`: the key is the first child.
                let entry = if entry.pair() {
                    let Some(key) = entry.entries().next() else {
                        continue;
                    };
                    key
                } else {
                    entry
                };
                let expr = property.and_then(|arg| match &arg.value.kind {
                    ExprKind::Sequence(items) => items.get(index),
                    ExprKind::Pairs(items) => items.get(index).map(|(key, _)| key),
                    _ => None,
                });
                if let Some(constant) = self.constant_key(entry, element, expr, pool) {
                    entries.push((entry, constant));
                }
            }
        }
        entries
    }

    /// TYPE-16: "A `list<V, N>` keeps its bounds: a constant entry past
    /// them rejects (`delta.index_bounds`)". The catalogue's row is "A
    /// position below zero, in `updated` or `removed`, or one outside a
    /// fixed list, or an `updated` index at or past the size a
    /// `size_modified` of the same delta gives": a constant position of
    /// any list's delta, `updated` or `removed`, that is negative rejects
    /// too. TYPE-16f.7: "An `updated` entry at or past the size that a
    /// `size_modified` written in the same delta gives contradicts it:
    /// where the compiler sees both ... it rejects (`delta.index_bounds`
    /// ...)". A negative `size_modified` is a count the size reduces
    /// by. TYPE-16f.7 checks positions against reductions at publication.
    ///
    /// TYPE-16f.1, GEN-7: a bound that names a generic value parameter
    /// is held in each instance, which reads this body again with the
    /// parameter's argument in place.
    pub(super) fn delta_bounds(
        &mut self,
        node: Written<'_>,
        ty: &Type,
        written: &[(usize, Written<'_>, Type)],
        select: CompareConstants,
    ) {
        let Type::Delta(of) = ty else {
            return;
        };
        let Type::List { size, .. } = &**of else {
            return;
        };
        let own = self.value_parameters();
        let mut symbolic = None;
        let mut note_symbolic = |value: &ConstantValue, at: Location| {
            if symbolic.is_none() && value.names_one_of(&own) {
                symbolic = Some(at);
            }
        };
        if let Some(size) = size.as_ref() {
            note_symbolic(&size.value, node.at());
        }
        let fixed = match size.as_ref().map(|size| &size.value) {
            Some(ConstantValue::Int(size)) => Some(*size),
            _ => None,
        };
        let mut constants = Vec::new();
        // TYPE-16e.2–3: a reduction stops at zero. Only a fixed
        // list has a known size before the write.
        let resize = written
            .iter()
            .find(|(position, _, _)| *position == 2)
            .and_then(|(_, value, expected)| {
                let constant = self.read_value(*value, Some(expected)).ok()?;
                note_symbolic(&constant, value.at());
                constants.push((*value, constant.clone()));
                let ConstantValue::Int(size) = constant else {
                    return None;
                };
                Some((value.at(), size))
            });
        // TYPE-16f.7 checks only nonreductions against constant positions.
        let given = resize.map(|(_, size)| size).filter(|size| *size >= 0);
        // A list's `updated` is keyed by position, and its `removed`
        // holds positions.
        let mut outside = Vec::new();
        for position in [0, 1] {
            for (entry, value) in
                self.delta_entries(written, position, &[], &mut KeyPool::new(select))
            {
                let at = entry.at();
                constants.push((entry, value.clone()));
                let ConstantValue::Int(value) = value else {
                    continue;
                };
                let bound = if value < 0 {
                    // TYPE-16f.4: below zero is outside any list.
                    Outside::BelowZero
                } else if let Some(size) = fixed.filter(|size| value >= *size) {
                    Outside::Fixed(size)
                } else if position == 0
                    && let Some(size) = given.filter(|size| value >= *size)
                {
                    // TYPE-16f.7: only an `updated` position contradicts
                    // `size_modified`; a `removed` one names a position
                    // that no longer holds a value.
                    Outside::Given(size)
                } else {
                    continue;
                };
                outside.push((at, value, bound));
            }
        }
        // UNIT-13: an `updated` or a `removed` that names a null constant.
        for (_, value, expected) in written.iter().filter(|(position, _, _)| *position < 2) {
            if value.ungrouped().aggregate().is_none()
                && let Ok(constant @ ConstantValue::Null) = self.read_value(*value, Some(expected))
            {
                constants.push((*value, constant));
            }
        }
        for (written, value) in constants {
            let value = match value {
                ConstantValue::Int(value) => ListConstant::Int(value),
                ConstantValue::Null => ListConstant::Null,
                _ => continue,
            };
            // EXPR-1: the typed value has the place of what a group holds,
            // or the group's.
            for at in [written.at(), written.ungrouped().at()] {
                let known = self.delta_constants.entry(at).or_insert(Some(value));
                *known = known.filter(|known| *known == value);
            }
        }
        let rejected = !outside.is_empty();
        for (at, value, bound) in outside {
            let bounds = match bound {
                Outside::BelowZero => fixed_bounds(fixed),
                Outside::Fixed(size) => fixed_bounds(Some(size)),
                Outside::Given(size) => format!("the delta gives size {size}"),
            };
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::DELTA_INDEX_BOUNDS,
                at,
                format!("`{of}` has no position {value}: {bounds}"),
                "TYPE-16",
            ));
        }
        // TYPE-10, TYPE-16e.2, ERR-18: a position failure wins in this phase.
        if !rejected && let (Some(size), Some((at, written))) = (fixed, resize) {
            let after = if written < 0 {
                (size + written).max(0)
            } else {
                written
            };
            if size != after {
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::DELTA_SIZE_MISMATCH,
                    at,
                    format!("`{of}` has fixed size {size}, but the delta gives size {after}"),
                    "TYPE-16e",
                ));
                return;
            }
        }
        // GEN-7: what a generic value parameter decides is no rejection
        // here. The declaration leaves the check to its instances, and
        // each reads this body again with the parameter's argument in
        // place. One that already rejects lexically needs no reading.
        if !rejected && let Some(at) = symbolic {
            self.leave_to_instances(node, at);
        }
    }

    /// The declaration's generic value parameters: a constant that names one
    /// is decided in the instance (GEN-7).
    fn value_parameters(&self) -> Vec<Location> {
        self.env
            .signature
            .generics
            .iter()
            .filter(|generic| matches!(generic.kind, GenericKind::Value(_)))
            .map(|generic| generic.at)
            .collect()
    }

    /// Leaves a check of the delta at `node`, for what is written at `at`, to
    /// each instance of the declaration, which reads this body again with the
    /// arguments of its parameters in place (GEN-7).
    pub(super) fn leave_to_instances(&self, node: Written<'_>, at: Location) {
        self.env.program.defer_to_instances(
            self.env.declaration.typing_owner(),
            (node.owner, node.used),
            crate::obligations::Entry::ValueCheck,
            at,
        );
    }

    /// TYPE-16: "A delta that names one member, key or position both as
    /// added or updated and as removed is malformed. A constant one is
    /// rejected (`delta.overlap`)." A set's `added`, a dictionary's and
    /// a list's `updated`, are the first property, and `removed` the
    /// second. What is compared is each entry written as a literal; one
    /// that is not is known only as the graph runs, which "makes no
    /// check". The later of the two entries is reported.
    pub(super) fn delta_overlap(
        &mut self,
        node: Written<'_>,
        ty: &Type,
        written: &[(usize, Written<'_>, Type)],
        arguments: &[Argument],
        select: CompareConstants,
    ) {
        let Type::Delta(of) = ty else {
            return;
        };
        if !matches!(**of, Type::Set(_) | Type::Dict { .. } | Type::List { .. }) {
            return;
        }
        // The constant a member, a key or a position is, compared as the
        // language's `==` compares it (`ConstantValue::equals`), as the
        // collection does when the graph runs: `-1`, an enum's member
        // however it is written, a module's constant, `60s` and `1m`
        // alike.
        let mut pool = KeyPool::new(select);
        let removed = self.delta_entries(written, 1, arguments, &mut pool);
        let changed = self.delta_entries(written, 0, arguments, &mut pool);
        // END-11, TIME-7: let the handler compare an explicit update
        // with a bracket index, including a key in parentheses (EXPR-1).
        if matches!(**of, Type::Dict { .. }) && self.flow.out().is_some() {
            for (entry, _) in &changed {
                for key in [*entry, entry.ungrouped()] {
                    self.retain_read(super::Read::Key, key.at(), key);
                }
            }
        }
        let own = self.value_parameters();
        if let Some((entry, _)) = changed
            .iter()
            .chain(&removed)
            .find(|(_, value)| value.names_one_of(&own))
        {
            // GEN-7l: the instance checks overlap and any list index bounds.
            self.leave_to_instances(node, entry.at());
        }
        for (changed, value) in changed {
            let clash = removed
                .iter()
                .find(|(_, other)| other.equals(&value) == Some(true))
                .map(|(gone, _)| gone.at());
            let changed = changed.at();
            if let Some(gone) = clash {
                self.names_both_ways(of, changed, gone);
            }
        }
    }
}

impl Typer<'_> {
    /// TYPE-16i.4: a constant name in the `removed` of a struct's delta `ty`
    /// that is no field of the struct rejects (`member.unknown`). TYPE-16h.2:
    /// so does one of a field that the delta gives a value that cannot be
    /// null (`delta.overlap`), the later of the two reported. `written` are
    /// the properties as they are written, and `arguments` as they are typed.
    ///
    /// GEN-7: a name that a generic value parameter gives is judged in each
    /// instance.
    pub(super) fn delta_lost_fields(
        &mut self,
        node: Written<'_>,
        ty: &Type,
        written: &[(usize, Written<'_>, Type)],
        arguments: &[Argument],
        select: CompareConstants,
    ) {
        let Type::Delta(of) = ty else {
            return;
        };
        let Type::Named {
            kind: NamedKind::Struct,
            ..
        } = &**of
        else {
            return;
        };
        let properties = self.env.program.delta_properties(of).unwrap_or_default();
        // The struct's own `removed`, where it has one, is a field.
        let Some((removed, fields)) = properties
            .split_last()
            .filter(|((name, ty), _)| name == "removed" && matches!(ty, Type::Set(_)))
            .map(|(_, fields)| (fields.len(), fields))
        else {
            return;
        };
        let own = self.value_parameters();
        let mut symbolic = None;
        for (entry, name) in self.delta_entries(written, removed, &[], &mut KeyPool::new(select)) {
            let gone = entry.at();
            let ConstantValue::Str(name) = name else {
                if name.names_one_of(&own) {
                    symbolic.get_or_insert(gone);
                }
                continue;
            };
            let Some(field) = fields.iter().position(|(field, _)| *field == name) else {
                self.results.diagnostics.emit(
                    error(
                        Category::Name,
                        codes::MEMBER_UNKNOWN,
                        gone,
                        format!("`{of}` has no field `{name}`"),
                        "TYPE-16",
                    )
                    .seeking(&name, among_members(of)),
                );
                continue;
            };
            let given = arguments
                .iter()
                .find(|argument| argument.parameter == Some(field))
                .filter(|argument| has_a_value(&argument.value));
            let place = written.iter().find(|(position, _, _)| *position == field);
            if let (Some(_), Some((_, place, _))) = (given, place) {
                self.names_both_ways(of, place.at(), gone);
            }
        }
        if let Some(at) = symbolic {
            self.leave_to_instances(node, at);
        }
    }

    /// TYPE-16i.5: a constant position in the `removed` of a tuple's delta
    /// `ty` that the tuple does not have rejects (`delta.index_bounds`).
    /// TYPE-16h.2: so does one of a position that `updated`, written out,
    /// gives a value that cannot be null (`delta.overlap`). `written` are
    /// the properties as they are written, and `arguments` as they are typed.
    ///
    /// GEN-7, GEN-10: how many positions a tuple that holds a pack has is
    /// decided in each instance, which reads this body again with its types.
    /// So is a position that a generic value parameter gives.
    pub(super) fn delta_lost_positions(
        &mut self,
        node: Written<'_>,
        ty: &Type,
        written: &[(usize, Written<'_>, Type)],
        arguments: &[Argument],
        select: CompareConstants,
    ) {
        let Type::Delta(of) = ty else {
            return;
        };
        let Type::Tuple(positions) = &**of else {
            return;
        };
        let removed = self.delta_entries(written, 1, &[], &mut KeyPool::new(select));
        let packed = positions.iter().any(|position| {
            matches!(position, Type::Expansion { .. }) || self.is_pack_marker(position)
        });
        if packed {
            if let Some((entry, _)) = removed.first() {
                self.leave_to_instances(node, entry.at());
            }
            return;
        }
        let updated = arguments
            .iter()
            .find(|argument| argument.parameter == Some(0))
            .and_then(|argument| match &argument.value.kind {
                ExprKind::Tuple(entries) => Some(entries),
                _ => None,
            });
        let count = i64::try_from(positions.len()).unwrap_or(i64::MAX);
        let own = self.value_parameters();
        let mut symbolic = None;
        for (entry, position) in removed {
            let gone = entry.at();
            let ConstantValue::Int(position) = position else {
                if position.names_one_of(&own) {
                    symbolic.get_or_insert(gone);
                }
                continue;
            };
            if !(0..count).contains(&position) {
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::DELTA_INDEX_BOUNDS,
                    gone,
                    format!(
                        "`{of}` has no position {position}: {}",
                        fixed_bounds(Some(count))
                    ),
                    "TYPE-16",
                ));
                continue;
            }
            let given = usize::try_from(position)
                .ok()
                .and_then(|position| updated?.get(position))
                .filter(|value| has_a_value(value));
            if let Some(given) = given {
                self.names_both_ways(of, given.at, gone);
            }
        }
        if let Some(at) = symbolic {
            self.leave_to_instances(node, at);
        }
    }

    /// Reports `delta.overlap` for the delta of `of`, at the later of
    /// `changed` and `gone`, which name one entry.
    fn names_both_ways(&mut self, of: &Type, changed: Location, gone: Location) {
        let later = if gone.span.start > changed.span.start {
            gone
        } else {
            changed
        };
        self.results.diagnostics.emit(
            error(
                Category::Type,
                codes::DELTA_OVERLAP,
                later,
                format!("`{of}`'s delta names this both as changed and as removed"),
                "TYPE-16",
            )
            .with_note("a delta that names one entry both ways is malformed"),
        );
    }
}

/// Whether `value`, given to a field or a position of a delta, is known to be
/// no null (TYPE-16g, TYPE-16h.2). One of a generic parameter's type may be.
fn has_a_value(value: &Expr) -> bool {
    !matches!(value.kind, ExprKind::Literal(Value::Null))
        && !matches!(
            value.ty,
            Type::Nullable(_)
                | Type::Parameter { .. }
                | Type::PackMember { .. }
                | Type::Unknown
                | Type::Hole
        )
}

/// Why a constant position of a list's delta is outside the list
/// (TYPE-16f).
enum Outside {
    /// Below zero, which counts from no end (TYPE-16f.4).
    BelowZero,
    /// At or past a fixed list's size (TYPE-16f.2).
    Fixed(i64),
    /// At or past the size a nonnegative `size_modified` of the same
    /// delta gives (TYPE-16f.7).
    Given(i64),
}

/// The bounds of a fixed list of `size`, for a rejection's message.
fn fixed_bounds(size: Option<i64>) -> String {
    match size {
        Some(0) => "it has none".to_string(),
        Some(size) => format!("its positions are 0 to {}", size - 1),
        None => "a position is 0 or more".to_string(),
    }
}

/// What an unknown property of a delta, `ty`, may be: one of `properties`.
pub(super) fn among_properties(ty: &Type, properties: &[(String, Type)]) -> Among {
    let names = properties.iter().map(|(name, _)| name);
    among_names(format!("`{ty}`"), "a property", names)
}

/// The names of a delta's properties, for a message: `` `added` and
/// `removed` ``.
pub(super) fn listed(properties: &[(String, Type)]) -> String {
    let names: Vec<String> = properties
        .iter()
        .map(|(name, _)| format!("`{name}`"))
        .collect();
    match names.as_slice() {
        [] => "no property".to_string(),
        [only] => only.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// TYPE-16, ERR-9: a delta's property keeps a hole apart from a type that was
/// reported, and so does a delta whose form is still open.
#[test]
fn a_delta_of_a_hole_is_a_hole() {
    let program = Program::default();
    for open in [Type::Hole, Type::Unknown] {
        let list = Type::list(open.clone(), None);
        let properties = program.delta_properties(&list).unwrap();
        let Type::Dict { value, .. } = &properties[0].1 else {
            panic!("`updated` is a dictionary")
        };
        assert_eq!(**value, open);
        let delta = Type::Delta(Box::new(open.clone()));
        assert_eq!(crate::declared::with_open_deltas(delta), open);
    }
}
