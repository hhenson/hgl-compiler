//! EXPR-9 and EXPR-22 reject a repeated constant dictionary key or set member
//! at its second occurrence. Runtime expressions continue to use collection equality.

use std::cell::OnceCell;
use std::collections::HashMap;

use super::Written;
use super::constants::FieldDefaults;
use super::written::OperandUses;
use crate::body::terms::Operand;
use crate::declared::MemberTypes;
use crate::hir::{DefaultExpr, Expr, ExprKind};
use crate::types::{Argument, FieldRef};
use hgl_diagnostics::{Diagnostics, Location};
use std::rc::Rc;

use super::Typer;
use crate::constant::{CompareConstants, ConstantSubstitution, Keyed, box_value, non_null};
use crate::types::{ConstantValue, Detail, Scalar, StructWidths, Type};
use crate::values::operands::SourceOperands;

/// A constant constructor retains its actual specialization and member
/// names until every selector has been applied. Unselected inputs must
/// also be constant for the literal duplicate rules to apply.
enum KeyValue {
    Leaf(ConstantValue),
    Boxed(Type, Rc<KeyValue>, bool),
    Record(String, Vec<(String, Rc<KeyValue>)>, OnceCell<i64>),
    Tuple(Vec<Rc<KeyValue>>),
    Sequence(Type, Vec<Rc<KeyValue>>),
    Pairs(Type, Vec<(Rc<KeyValue>, Rc<KeyValue>)>),
    Tagged(bool, Rc<KeyValue>),
}

/// One comparison domain per literal, shared by both sides of a delta.
/// A record's identity contains only the IDs of its child records. Equal
/// records get the same ID even if separately constructed or visited in
/// a different order. Each read caches IDs only for this pool.
pub(super) struct KeyPool {
    /// Scoped selection supplied by the expression or node reader (GEN-7l).
    select: CompareConstants,
    records: HashMap<String, i64>,
    /// The defaults read for a key, by the struct applied (TYPE-5). A module
    /// has none of its own before its bodies are read.
    defaults: HashMap<(FieldRef, String), Option<Rc<DefaultExpr>>>,
    /// CTRL-16: what each loop name over `arg_keys(Ps)` is in the pass that
    /// the key was read in. The source names the same binding in each pass.
    pass: Vec<(Location, ConstantValue)>,
}

impl KeyPool {
    /// Start one comparison domain with the caller's equality selector.
    pub(super) fn new(select: CompareConstants) -> Self {
        Self {
            select,
            records: HashMap::new(),
            defaults: HashMap::new(),
            pass: Vec::new(),
        }
    }

    /// Read the keys that follow in the pass with these names.
    pub(super) fn enter_pass(&mut self, pass: Vec<(Location, ConstantValue)>) {
        self.pass = pass;
    }

    /// `value` in the current pass. A projection keeps no name of the source,
    /// so each of its leaves is placed before it is projected (TYPE-16).
    fn in_pass(&self, value: ConstantValue) -> Option<ConstantValue> {
        if self.pass.is_empty() {
            return Some(value);
        }
        let value = value.substituted(&|at| {
            self.pass
                .iter()
                .find(|(name, _)| *name == at)
                .map(|(_, key)| key.clone())
        });
        (!matches!(value, ConstantValue::Unevaluated)).then_some(value)
    }
}

// A declaration may be referenced twice at every level. Keep the graph
// shared, mark active declarations with None, and bound both reading
// and materializing a projected key (which may itself be a whole tree).
struct KeyRead<'a> {
    pool: &'a mut KeyPool,
    remaining: usize,
    // A composite initializer can itself contain generic scalar operands.
    initializer: Option<(FieldRef, Vec<Argument>, Option<StructWidths>)>,
    constants: HashMap<(usize, usize), Option<Rc<KeyValue>>>,
}

impl KeyRead<'_> {
    fn visit(&mut self) -> Option<()> {
        self.remaining = self.remaining.checked_sub(1)?;
        Some(())
    }
}

/// Folded defaults and explicit sequences must sort by the same keys,
/// including string sets nested inside folded tuples and lists.
fn projected_leaf(of: &ConstantValue) -> ConstantValue {
    match of {
        ConstantValue::Boxed(ty, inner, lifted) => {
            box_value(ty.clone(), projected_leaf(inner), *lifted)
        }
        ConstantValue::StringSet(names) => {
            projected_set(names.iter().cloned().map(ConstantValue::Str).collect())
        }
        ConstantValue::List(values) => {
            ConstantValue::List(values.iter().map(projected_leaf).collect())
        }
        ConstantValue::Tuple(values) => {
            ConstantValue::Tuple(values.iter().map(projected_leaf).collect())
        }
        ConstantValue::Set(values, _) => projected_set(values.iter().map(projected_leaf).collect()),
        // EXPR-9: in the order of its keys, as `KeyValue::project` has it.
        ConstantValue::Dict(values, _) => {
            let mut values: Vec<_> = values.iter().map(projected_leaf).collect();
            values.sort_by_cached_key(|entry| match entry {
                ConstantValue::Tuple(entry) => entry.first().and_then(ConstantValue::key),
                _ => None,
            });
            ConstantValue::List(values)
        }
        // NUM-5: `-0.0 == 0.0`. A projected key is compared by its text, in
        // which the two constants differ (UNIT-13).
        ConstantValue::Float(0.0) => ConstantValue::Float(0.0),
        _ => of.clone(),
    }
}

/// EXPR-9: the set of `values`, each projected, as a part of a key: in one
/// order, and each of them once.
fn projected_set(mut values: Vec<ConstantValue>) -> ConstantValue {
    values.sort_by_cached_key(ConstantValue::key);
    values.dedup_by(|a, b| a.equals(b) == Some(true));
    ConstantValue::List(values)
}

impl KeyValue {
    fn select(&self, path: &str, read: &mut KeyRead<'_>) -> Option<ConstantValue> {
        if path == "type" {
            let Self::Record(name, ..) = self else {
                return None;
            };
            return Some(ConstantValue::Str(name.clone()));
        }
        let mut value = self;
        for name in path.split('.').skip(1) {
            read.visit()?;
            match value {
                Self::Leaf(ConstantValue::Null) => return Some(ConstantValue::Null),
                Self::Record(_, fields, _) => {
                    value = &fields.iter().find(|(field, _)| field == name)?.1
                }
                _ => return None,
            }
        }
        value.project(None, read)
    }

    fn project(&self, ty: Option<&Type>, read: &mut KeyRead<'_>) -> Option<ConstantValue> {
        read.visit()?;
        if let Some(Type::Nullable(inner)) = ty {
            return self.project(Some(inner), read);
        }
        if let Self::Leaf(value) = self {
            return Some(projected_leaf(value));
        }
        if let Some(Type::Keyed(_, parts)) = ty {
            return Some(ConstantValue::Tuple(
                parts
                    .iter()
                    .map(|path| self.select(path, read))
                    .collect::<Option<_>>()?,
            ));
        }
        match self {
            // TYPE-8: project the contents before boxing so folded defaults
            // and explicit constructors have the same typed key.
            Self::Boxed(payload, inner, lifted) => Some(box_value(
                Box::new(payload.clone()),
                inner.project(None, read)?,
                *lifted,
            )),
            Self::Record(name, fields, cached) => {
                let reference = |id| ConstantValue::Tuple(vec![ConstantValue::Int(id)]);
                if let Some(id) = cached.get() {
                    return Some(reference(*id));
                }
                let mut all = vec![ConstantValue::Str(name.clone())];
                for (_, field) in fields {
                    all.push(field.project(None, read)?);
                }
                let record = ConstantValue::Tuple(all);
                // Keep symbolic arguments visible to defer_value_check.
                let Some(key) = record.key() else {
                    return Some(record);
                };
                let next = i64::try_from(read.pool.records.len()).ok()?;
                let id = *read.pool.records.entry(key).or_insert(next);
                cached.set(id).ok()?;
                Some(reference(id))
            }
            Self::Tuple(items) => {
                let parts = match ty {
                    Some(Type::Tuple(types)) => types.as_slice(),
                    _ => &[],
                };
                Some(ConstantValue::Tuple(
                    items
                        .iter()
                        .enumerate()
                        .map(|(i, item)| item.project(parts.get(i), read))
                        .collect::<Option<_>>()?,
                ))
            }
            Self::Sequence(actual, items) => {
                let (element, unordered) = match ty.unwrap_or(actual) {
                    Type::List { element, .. } => (element, false),
                    Type::Set(element) => (element, true),
                    _ => return None,
                };
                let values = items
                    .iter()
                    .map(|item| item.project(Some(element), read))
                    .collect::<Option<Vec<_>>>()?;
                Some(if unordered {
                    projected_set(values)
                } else {
                    ConstantValue::List(values)
                })
            }
            Self::Pairs(actual, items) => {
                let Type::Dict { key, value } = ty.unwrap_or(actual) else {
                    return None;
                };
                let mut ordered = std::collections::BTreeMap::new();
                for (k, v) in items {
                    let k = k.project(Some(key), read)?;
                    ordered.insert(
                        k.key()?,
                        ConstantValue::Tuple(vec![k, v.project(Some(value), read)?]),
                    );
                }
                Some(ConstantValue::List(ordered.into_values().collect()))
            }
            Self::Tagged(success, payload) => {
                let arm = match ty {
                    Some(Type::Result { value, error }) => Some(if *success {
                        value.as_ref()
                    } else {
                        error.as_ref()
                    }),
                    _ => None,
                };
                Some(ConstantValue::Tuple(vec![
                    ConstantValue::Bool(*success),
                    payload.project(arm, read)?,
                ]))
            }
            Self::Leaf(_) => unreachable!(),
        }
    }
}

impl Typer<'_> {
    /// Read the checked fields in declaration order, including inherited
    /// defaults. The source reader folds scalar constant expressions.
    fn key_value(
        &self,
        expr: &Expr,
        source: Option<Written<'_>>,
        depth: usize,
        state: &mut KeyRead<'_>,
    ) -> Option<Rc<KeyValue>> {
        state.visit()?;
        let Some(next) = depth.checked_sub(1) else {
            state.remaining = 0;
            return None;
        };
        let program = self.env.program;
        match &expr.kind {
            ExprKind::Construct {
                module,
                declaration,
                arguments,
                ..
            } => self.key_record(
                (*module, *declaration),
                (arguments, source),
                &expr.ty,
                next,
                state,
            ),
            ExprKind::Tuple(items) | ExprKind::Sequence(items) => {
                let mut entries = source
                    .into_iter()
                    .flat_map(|node| node.ungrouped().entries());
                let ty = self.key_operand_type(&expr.ty, state)?;
                let place = |index: usize| match &ty {
                    Type::Tuple(types) => types.get(index),
                    Type::List { element, .. } | Type::Set(element) => Some(element.as_ref()),
                    _ => None,
                };
                let values = items
                    .iter()
                    .enumerate()
                    .map(|(i, item)| self.key_at(item, entries.next(), place(i)?, next, state))
                    .collect::<Option<_>>()?;
                Some(Rc::new(if matches!(expr.kind, ExprKind::Tuple(_)) {
                    KeyValue::Tuple(values)
                } else {
                    KeyValue::Sequence(ty, values)
                }))
            }
            ExprKind::Pairs(items) => {
                let mut entries = source
                    .into_iter()
                    .flat_map(|node| node.ungrouped().entries());
                let ty = self.key_operand_type(&expr.ty, state)?;
                let Type::Dict {
                    key: key_type,
                    value: value_type,
                } = &ty
                else {
                    return None;
                };
                let mut values = Vec::new();
                for (key, value) in items {
                    let mut pair = entries.next().into_iter().flat_map(|entry| entry.entries());
                    values.push((
                        self.key_at(key, pair.next(), key_type, next, state)?,
                        self.key_at(value, pair.next(), value_type, next, state)?,
                    ));
                }
                Some(Rc::new(KeyValue::Pairs(ty, values)))
            }
            ExprKind::Tagged { success, payload } => {
                let args = source
                    .map(|node| super::operands::arguments_of(&node.ungrouped().retain()))
                    .unwrap_or_default();
                let Type::Result { value, error } = self.key_operand_type(&expr.ty, state)? else {
                    return None;
                };
                let value = self.key_at(
                    payload,
                    args.first().map(|(_, node)| node.view()),
                    if *success { &value } else { &error },
                    next,
                    state,
                )?;
                Some(Rc::new(KeyValue::Tagged(*success, value)))
            }
            ExprKind::ParentList(inner) => self.key_value(inner, source, next, state),
            ExprKind::NullableValue(inner) => self.key_at(inner, source, &expr.ty, next, state),
            // TYPE-8, GEN-5k: a whole nullable in a box.
            ExprKind::Widen(inner) if expr.ty == Type::Scalar(Scalar::Any) => {
                self.key_at(inner, source, &expr.ty, next, state)
            }
            ExprKind::Constant {
                module,
                declaration,
            } if let Some(Some(value)) = program.modules[*module].constants.get(*declaration) => {
                let id = (*module, *declaration);
                if let Some(cached) = state.constants.get(&id) {
                    return cached.clone();
                }
                state.constants.insert(id, None);
                let owner = program.modules[*module].declarations[*declaration].owner?;
                let used = program
                    .body_tree
                    .owner(owner)
                    .root(crate::body::Slot::Value)?;
                let previous = state.initializer.take();
                let value = self.key_at(
                    &value.value,
                    Some(program.operand_use(owner, used)),
                    &expr.ty,
                    next,
                    state,
                );
                state.initializer = previous;
                state.constants.insert(id, value.clone());
                value
            }
            ExprKind::Literal(value) => Some(Rc::new(KeyValue::Leaf(value.clone().into()))),
            _ => {
                let Some(value) = self.key_scalar(source?, &expr.ty, state) else {
                    return self.key_member(expr, source, next, state);
                };
                if !crate::constant::worked_out(&value) {
                    return self.key_member(expr, source, next, state);
                }
                // TYPE-8: prefer the actual box when available. A deferred
                // projection still identifies repeated reads of one source.
                if value.is_box_projection()
                    && let Some(member) = self.key_member(expr, source, next, state)
                {
                    return Some(member);
                }
                Some(Rc::new(KeyValue::Leaf(value)))
            }
        }
    }

    /// TYPE-8: a field or an entry of a constant, taken from the constant
    /// itself, which has the type that an `any` in it contains.
    fn key_member(
        &self,
        expr: &Expr,
        source: Option<Written<'_>>,
        depth: usize,
        state: &mut KeyRead<'_>,
    ) -> Option<Rc<KeyValue>> {
        let (ExprKind::Field { base, .. } | ExprKind::Index { base, .. }) = &expr.kind else {
            return None;
        };
        let source = source?.ungrouped();
        let base = self.key_value(base, source.operand(Operand::Base), depth, state)?;
        match (&expr.kind, base.as_ref()) {
            (ExprKind::Field { member, .. }, KeyValue::Record(_, fields, _)) => {
                fields.get(*member).map(|(_, value)| value.clone())
            }
            // EXPR-7: a position below zero counts from the end.
            (
                ExprKind::Index { index, .. },
                KeyValue::Tuple(items) | KeyValue::Sequence(Type::List { .. }, items),
            ) => {
                let index = self.key_scalar(source.operand(Operand::Key)?, &index.ty, state)?;
                let ConstantValue::Int(index) = index else {
                    return None;
                };
                items
                    .get(crate::hir::resolve_index(index, items.len())?)
                    .cloned()
            }
            // EXPR-9, TYPE-25: an index names the entry whose key equals it,
            // by the parts that the dictionary's own key type has.
            (
                ExprKind::Index { index, .. },
                KeyValue::Pairs(Type::Dict { key: ty, .. }, entries),
            ) => {
                let index = self
                    .key_at(index, source.operand(Operand::Key), ty, depth, state)?
                    .project(Some(ty), state)?;
                for (key, value) in entries {
                    let key = key.project(Some(ty), state)?;
                    let same = match (key.key(), index.key()) {
                        (Some(key), Some(index)) => key == index,
                        _ => key.same(&index) == Some(true),
                    };
                    if same {
                        return Some(value.clone());
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// A constructed struct, with each of its fields in declaration order.
    fn key_record(
        &self,
        (module, declaration): (usize, usize),
        (arguments, source): (&[crate::hir::Argument], Option<Written<'_>>),
        ty: &Type,
        depth: usize,
        state: &mut KeyRead<'_>,
    ) -> Option<Rc<KeyValue>> {
        let program = self.env.program;
        let Detail::Struct(read) = program.modules[module].details.get(declaration)? else {
            return None;
        };
        let applied = self.key_operand_type(ty, state)?;
        let name = crate::canonical::canonical(program, &applied)?;
        let operands = source
            .map(|node| super::operands::arguments_of(&node.ungrouped().retain()))
            .unwrap_or_default();
        let mut fields = Vec::new();
        for (index, field) in read.members.iter().enumerate() {
            let Type::Named {
                arguments: given,
                widths,
                ..
            } = &applied
            else {
                return None;
            };
            let expected = program.specialized_member(read, given, widths.as_deref(), index)?;
            let value = if let Some((i, arg)) = arguments
                .iter()
                .enumerate()
                .find(|(_, arg)| arg.parameter == Some(index))
            {
                self.key_at(
                    &arg.value,
                    operands.get(i).map(|(_, node)| node.view()),
                    &expected,
                    depth,
                    state,
                )?
            } else if let Some(default) = field.default {
                self.key_default(default, &applied, &expected, depth, state)?
            } else if matches!(expected, Type::Nullable(_)) {
                Rc::new(KeyValue::Leaf(ConstantValue::Null))
            } else {
                return None;
            };
            fields.push((field.name.clone(), value));
        }
        Some(Rc::new(KeyValue::Record(name, fields, OnceCell::new())))
    }

    /// [`Self::key_value`] of what is given to a `place`. TYPE-8: an `any`
    /// keeps the type that it was given, so that the nulls of an `i64?` and
    /// of a `str?` are two keys. A value that is an `any` has it already.
    fn key_at(
        &self,
        expr: &Expr,
        source: Option<Written<'_>>,
        place: &Type,
        depth: usize,
        state: &mut KeyRead<'_>,
    ) -> Option<Rc<KeyValue>> {
        let value = self.key_value(expr, source, depth, state)?;
        let any = Type::Scalar(Scalar::Any);
        let ty = self.key_operand_type(&expr.ty, state)?;
        if *non_null(place) != any || *non_null(&ty) == any {
            return Some(value);
        }
        let lifted = matches!(place, Type::Nullable(_)) && matches!(ty, Type::Nullable(_));
        let payload = if lifted { non_null(&ty).clone() } else { ty };
        Some(Rc::new(KeyValue::Boxed(payload, value, lifted)))
    }

    /// TYPE-8: fitting records the contained type in the constant itself.
    fn plain_key(
        &self,
        node: Written<'_>,
        ty: &Type,
        select: CompareConstants,
    ) -> Option<ConstantValue> {
        // EXPR-9, UNIT-13: a value call on constants can repeat a literal.
        let value = match self.checked_value(node, Some(ty)) {
            Err(crate::constant::Fault::NotConstant) => self.computed_instance_key(node, ty)?,
            read => read.ok()?,
        };
        // GEN-7l: on replay a named struct can now decide a key's
        // conditional. Use the instance's candidates before checking repeats.
        Some(crate::constant::fold_instance_operation(
            value,
            self.env.program,
            &self.constants,
            Some(select),
        ))
    }

    fn key_operand_type(&self, ty: &Type, state: &KeyRead<'_>) -> Option<Type> {
        let Some((field, applied, widths)) = &state.initializer else {
            return Some(ty.clone());
        };
        let Detail::Struct(origin) = self.env.program.modules[field.module]
            .details
            .get(field.declaration)?
        else {
            return None;
        };
        Some(crate::declared::substitute_within(
            ty,
            &origin.single_arguments_in(applied, widths.as_deref()),
        ))
    }

    fn key_scalar(
        &self,
        source: Written<'_>,
        ty: &Type,
        state: &KeyRead<'_>,
    ) -> Option<ConstantValue> {
        let Some((field, applied, widths)) = &state.initializer else {
            let value = self.plain_key(source, ty, state.pool.select)?;
            return state.pool.in_pass(value);
        };
        let program = self.env.program;
        let Detail::Struct(origin) = program.modules[field.module]
            .details
            .get(field.declaration)?
        else {
            return None;
        };
        let map = origin.single_arguments_in(applied, widths.as_deref());
        let expected = crate::declared::substitute_within(ty, &map);
        let read = self
            .typed_field_initializer(source, &expected, &origin.generics, &map)
            .ok()?;
        crate::constant::fit(read, Some(&expected), program).ok()
    }

    /// TYPE-5, UNIT-8: evaluate the initializer in the declaring parent's
    /// scope with its applied arguments, as for a field default read.
    fn key_default(
        &self,
        default: FieldRef,
        structure: &Type,
        expected: &Type,
        depth: usize,
        state: &mut KeyRead<'_>,
    ) -> Option<Rc<KeyValue>> {
        let program = self.env.program;
        let (applied, widths) = program.field_arguments(default, structure)?;
        let module = &program.modules[default.module];
        let Detail::Struct(origin) = module.details.get(default.declaration)? else {
            return None;
        };
        let node = super::constants::field_initializer(
            program,
            &module.declarations[default.declaration],
            origin.fields.get(default.field)?,
        )?;
        let map = origin.single_arguments_in(&applied, widths.as_deref());
        if let Ok(read) = self.typed_field_initializer(node, expected, &origin.generics, &map)
            && let Ok(value) = crate::constant::fit(read, Some(expected), program)
            && crate::constant::worked_out(&value)
            // TYPE-25: nested constructors must use the same record
            // identities as their explicitly supplied counterparts.
            && !crate::constant::contains_record(&value)
            && !value.is_box_projection()
        {
            return Some(Rc::new(KeyValue::Leaf(value)));
        }
        let read;
        let value = match program.declared_field_default(default) {
            Some(value) if applied.is_empty() => value,
            _ if self.env.inputs.key_default => return None,
            _ => {
                let key = (default, crate::canonical::canonical(program, structure)?);
                read = (state.pool.defaults.entry(key))
                    .or_insert_with(|| {
                        // The declaration's own read records and reports.
                        let _apart = program.read_apart();
                        let mut silent = Diagnostics::new();
                        program
                            .applied_field_default(
                                default,
                                (&applied, widths.as_deref()),
                                expected,
                                true,
                                &mut silent,
                            )
                            .filter(|_| !silent.has_errors())
                            .map(Rc::new)
                    })
                    .clone()?;
                &read
            }
        };
        let previous = state.initializer.replace((default, applied, widths));
        let result = self.key_at(&value.value, Some(node), expected, depth, state);
        state.initializer = previous;
        result
    }

    /// What the entry `node` is as a member or a key of type `ty`, where it is
    /// a constant, with the type that an `any` contains there (TYPE-8).
    pub(super) fn constant_key(
        &self,
        node: Written<'_>,
        ty: &Type,
        expr: Option<&Expr>,
        pool: &mut KeyPool,
    ) -> Option<ConstantValue> {
        if !ty.any_part(&|part| matches!(part, Type::Keyed(..)), &|_| false) {
            let value = self.plain_key(node, ty, pool.select)?;
            return pool.in_pass(value);
        }
        let expr = expr?;
        let mut state = KeyRead {
            pool,
            remaining: crate::substitution::WEIGHT,
            initializer: None,
            constants: HashMap::new(),
        };
        let projected = self
            .key_value(expr, Some(node), 128, &mut state)
            .and_then(|value| value.project(Some(ty), &mut state));
        // Even past the work limit two uses of the same named constant
        // denote one stable key. A projected composite never has a bare
        // string as its root, so this fallback cannot alias a projection.
        if projected.is_none()
            && state.remaining == 0
            && let ExprKind::Constant {
                module,
                declaration,
            } = &expr.kind
        {
            let name = format!("{module}:{declaration}");
            return Some(ConstantValue::Str(name));
        }
        projected
    }

    /// Report repeated constant keys and members in a literal (EXPR-9).
    pub(super) fn check_collection_constants<'a, 'e>(
        &mut self,
        nodes: impl Iterator<Item = Written<'a>>,
        expressions: impl Iterator<Item = &'e Expr>,
        collection: &Type,
        select: CompareConstants,
    ) {
        let (ty, kind) = match collection {
            Type::Dict { key, .. } => (key.as_ref(), Keyed::Key),
            Type::Set(element) => (element.as_ref(), Keyed::Member),
            _ => return,
        };
        let mut pool = KeyPool::new(select);
        let mut written = crate::constant::Written::default();
        for (node, expr) in nodes.zip(expressions) {
            let Some(value) = self.constant_key(node, ty, Some(expr), &mut pool) else {
                continue;
            };
            // EXPR-9, GEN-7l: a key or a member that a generic argument
            // decides may repeat another in the instance.
            self.defer_value_check(&value, node);
            let at = node.at();
            if let Some(first) = written.repeats(None, &value, at)
                && !self.modes.skipped(at)
            {
                let report = kind.report(first, at);
                // ERR-9: a required constant may already have reported
                // this pair of occurrences before the expression read.
                if !self.results.diagnostics.as_slice().contains(&report) {
                    self.results.diagnostics.emit(report);
                }
            }
        }
    }
}
