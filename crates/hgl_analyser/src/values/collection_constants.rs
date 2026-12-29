//! EXPR-9 and EXPR-22 reject a repeated constant dictionary key or set member
//! at its second occurrence. Runtime expressions continue to use collection equality.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::collections::hash_map::Entry;

use super::Written;
use super::constants::FieldDefaults;
use super::written::OperandUses;
use crate::declared::MemberTypes;
use crate::hir::{Expr, ExprKind};
use crate::types::{Argument, FieldRef};
use hgl_diagnostics::{Category, Location};
use std::rc::Rc;

use super::Typer;
use crate::types::{ConstantValue, Detail, Type};
use crate::values::operands::SourceOperands;
use crate::{codes, error};

/// A constant constructor retains its actual specialization and member
/// names until every selector has been applied. Unselected inputs must
/// also be constant for the literal duplicate rules to apply.
enum KeyValue {
    Leaf(ConstantValue),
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
#[derive(Default)]
pub(super) struct KeyPool {
    records: HashMap<String, i64>,
}

// A declaration may be referenced twice at every level. Keep the graph
// shared, mark active declarations with None, and bound both reading
// and materializing a projected key (which may itself be a whole tree).
struct KeyRead<'a> {
    pool: &'a mut KeyPool,
    remaining: usize,
    // A composite initializer can itself contain generic scalar operands.
    initializer: Option<(FieldRef, Vec<Argument>)>,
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
fn projected_leaf(value: &ConstantValue) -> ConstantValue {
    match value {
        ConstantValue::StringSet(names) => {
            let mut values: Vec<_> = names.iter().cloned().map(ConstantValue::Str).collect();
            values.sort_by_cached_key(ConstantValue::key);
            ConstantValue::List(values)
        }
        ConstantValue::List(values) => {
            ConstantValue::List(values.iter().map(projected_leaf).collect())
        }
        ConstantValue::Tuple(values) => {
            ConstantValue::Tuple(values.iter().map(projected_leaf).collect())
        }
        _ => value.clone(),
    }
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
                let mut values = items
                    .iter()
                    .map(|item| item.project(Some(element), read))
                    .collect::<Option<Vec<_>>>()?;
                if unordered {
                    values.sort_by_cached_key(ConstantValue::key);
                    values.dedup_by(|a, b| a.equals(b) == Some(true));
                }
                Some(ConstantValue::List(values))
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
            } => {
                let Detail::Struct(read) = program.modules[*module].details.get(*declaration)?
                else {
                    return None;
                };
                let applied = self.key_operand_type(&expr.ty, state)?;
                let name = crate::canonical::canonical(program, &applied)?;
                let operands = source
                    .map(|node| super::operands::arguments_of(&node.ungrouped().retain()))
                    .unwrap_or_default();
                let mut fields = Vec::new();
                for (index, field) in read.members.iter().enumerate() {
                    let value = if let Some((i, arg)) = arguments
                        .iter()
                        .enumerate()
                        .find(|(_, arg)| arg.parameter == Some(index))
                    {
                        self.key_value(
                            &arg.value,
                            operands.get(i).map(|(_, node)| node.view()),
                            next,
                            state,
                        )?
                    } else {
                        let Type::Named { arguments, .. } = &applied else {
                            return None;
                        };
                        let expected = program.specialized_member(read, arguments, index)?;
                        if let Some(default) = field.default {
                            self.key_default(default, &applied, &expected, next, state)?
                        } else if matches!(expected, Type::Nullable(_)) {
                            Rc::new(KeyValue::Leaf(ConstantValue::Null))
                        } else {
                            return None;
                        }
                    };
                    fields.push((field.name.clone(), value));
                }
                Some(Rc::new(KeyValue::Record(name, fields, OnceCell::new())))
            }
            ExprKind::Tuple(items) | ExprKind::Sequence(items) => {
                let mut entries = source
                    .into_iter()
                    .flat_map(|node| node.ungrouped().entries());
                let values = items
                    .iter()
                    .map(|item| self.key_value(item, entries.next(), next, state))
                    .collect::<Option<_>>()?;
                Some(Rc::new(if matches!(expr.kind, ExprKind::Tuple(_)) {
                    KeyValue::Tuple(values)
                } else {
                    KeyValue::Sequence(self.key_operand_type(&expr.ty, state)?, values)
                }))
            }
            ExprKind::Pairs(items) => {
                let mut entries = source
                    .into_iter()
                    .flat_map(|node| node.ungrouped().entries());
                let mut values = Vec::new();
                for (key, value) in items {
                    let mut pair = entries.next().into_iter().flat_map(|entry| entry.entries());
                    values.push((
                        self.key_value(key, pair.next(), next, state)?,
                        self.key_value(value, pair.next(), next, state)?,
                    ));
                }
                Some(Rc::new(KeyValue::Pairs(
                    self.key_operand_type(&expr.ty, state)?,
                    values,
                )))
            }
            ExprKind::Tagged { success, payload } => {
                let args = source
                    .map(|node| super::operands::arguments_of(&node.ungrouped().retain()))
                    .unwrap_or_default();
                let value = self.key_value(
                    payload,
                    args.first().map(|(_, node)| node.view()),
                    next,
                    state,
                )?;
                Some(Rc::new(KeyValue::Tagged(*success, value)))
            }
            ExprKind::NullableValue(inner) | ExprKind::ParentList(inner) => {
                self.key_value(inner, source, next, state)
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
                let value = self.key_value(
                    &value.value,
                    Some(program.operand_use(owner, used)),
                    next,
                    state,
                );
                state.initializer = previous;
                state.constants.insert(id, value.clone());
                value
            }
            ExprKind::Literal(value) => Some(Rc::new(KeyValue::Leaf(value.clone().into()))),
            _ => {
                let value = self.key_scalar(source?, &expr.ty, state)?;
                crate::constant::worked_out(&value).then(|| Rc::new(KeyValue::Leaf(value)))
            }
        }
    }

    fn key_operand_type(&self, ty: &Type, state: &KeyRead<'_>) -> Option<Type> {
        let Some((field, applied)) = &state.initializer else {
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
            &origin.single_arguments(applied),
        ))
    }

    fn key_scalar(
        &self,
        source: Written<'_>,
        ty: &Type,
        state: &KeyRead<'_>,
    ) -> Option<ConstantValue> {
        let Some((field, applied)) = &state.initializer else {
            return self.read_value(source, Some(ty)).ok();
        };
        let program = self.env.program;
        let Detail::Struct(origin) = program.modules[field.module]
            .details
            .get(field.declaration)?
        else {
            return None;
        };
        let map = origin.single_arguments(applied);
        let expected = crate::declared::substitute_within(ty, &map);
        let typed = self
            .typed_field_initializer(source, &expected, &origin.generics, &map)
            .ok()?;
        crate::constant::fit(typed, Some(&expected), program).ok()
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
        let applied = program.field_arguments(default, structure)?;
        let module = &program.modules[default.module];
        let Detail::Struct(origin) = module.details.get(default.declaration)? else {
            return None;
        };
        let node = super::constants::field_initializer(
            program,
            &module.declarations[default.declaration],
            origin.fields.get(default.field)?,
        )?;
        let map = origin.single_arguments(&applied);
        if let Ok(typed) = self.typed_field_initializer(node, expected, &origin.generics, &map)
            && let Ok(value) = crate::constant::fit(typed, Some(expected), program)
            && crate::constant::worked_out(&value)
        {
            return Some(Rc::new(KeyValue::Leaf(value)));
        }
        let value = program.declared_field_default(default)?;
        let previous = state.initializer.replace((default, applied));
        let result = self.key_value(&value.value, Some(node), depth, state);
        state.initializer = previous;
        result
    }

    pub(super) fn constant_key(
        &self,
        node: Written<'_>,
        ty: &Type,
        expr: Option<&Expr>,
        pool: &mut KeyPool,
    ) -> Option<ConstantValue> {
        if !ty.any_part(&|part| matches!(part, Type::Keyed(..)), &|_| false) {
            return self.read_value(node, Some(ty)).ok();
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
            return Some(ConstantValue::Str(format!("{module}:{declaration}")));
        }
        projected
    }

    pub(super) fn check_collection_constants<'a, 'e>(
        &mut self,
        nodes: impl Iterator<Item = Written<'a>>,
        expressions: impl Iterator<Item = &'e Expr>,
        collection: &Type,
    ) {
        let (ty, set) = match collection {
            Type::Dict { key, .. } => (key.as_ref(), false),
            Type::Set(element) => (element.as_ref(), true),
            _ => return,
        };
        let mut pool = KeyPool::default();
        let mut known = HashMap::new();
        let mut symbolic: Vec<(ConstantValue, Location)> = Vec::new();
        for (node, expr) in nodes.zip(expressions) {
            let Some(value) = self.constant_key(node, ty, Some(expr), &mut pool) else {
                continue;
            };
            // EXPR-9, GEN-7l: a key or a member that a generic argument
            // decides may repeat another in the instance.
            self.defer_value_check(&value, node);
            let at = node.at();
            let first = if let Some(key) = value.key() {
                match known.entry(key) {
                    Entry::Occupied(entry) => Some(*entry.get()),
                    Entry::Vacant(entry) => {
                        entry.insert(at);
                        None
                    }
                }
            } else if let Some((_, first)) = symbolic
                .iter()
                .find(|(old, _)| old.same(&value) == Some(true))
            {
                Some(*first)
            } else {
                if value.same(&value) == Some(true) {
                    symbolic.push((value, at));
                }
                None
            };
            if let Some(first) = first {
                let report = if set {
                    crate::constant::duplicate_set_member(first, at)
                } else {
                    error(
                        Category::Type,
                        codes::DICT_DUPLICATE_KEY,
                        at,
                        "this dictionary key is the same constant as an earlier key".to_string(),
                        "EXPR-9",
                    )
                    .with_related(first, "first written here")
                };
                // ERR-9: a required constant may already have reported
                // this pair of occurrences before the expression read.
                if !self.results.diagnostics.as_slice().contains(&report) {
                    self.results.diagnostics.emit(report);
                }
            }
        }
    }
}
