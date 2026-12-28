//! EXPR-9 and EXPR-22 reject a repeated constant dictionary key or set member
//! at its second occurrence. Runtime expressions continue to use collection equality.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use super::Written;
use crate::hir::{Expr, ExprKind};
use hgl_diagnostics::{Category, Location};

use super::Typer;
use crate::types::{ConstantValue, Detail, Type};
use crate::values::operands::SourceOperands;
use crate::{codes, error};

/// A constant constructor retains its actual specialization and member
/// names until every selector has been applied. Unselected inputs must
/// also be constant for the literal duplicate rules to apply.
enum KeyValue {
    Leaf(ConstantValue),
    Record(String, Vec<(String, KeyValue)>),
    Tuple(Vec<KeyValue>),
    List(Vec<KeyValue>),
}

impl KeyValue {
    fn select(&self, path: &str) -> Option<ConstantValue> {
        if path == "type" {
            let Self::Record(name, _) = self else {
                return None;
            };
            return Some(ConstantValue::Str(name.clone()));
        }
        let mut value = self;
        for name in path.split('.').skip(1) {
            match value {
                Self::Leaf(ConstantValue::Null) => return Some(ConstantValue::Null),
                Self::Record(_, fields) => {
                    value = &fields.iter().find(|(field, _)| field == name)?.1
                }
                _ => return None,
            }
        }
        value.project(None)
    }

    fn project(&self, ty: Option<&Type>) -> Option<ConstantValue> {
        if let Some(Type::Nullable(inner)) = ty {
            return self.project(Some(inner));
        }
        if let Self::Leaf(value) = self {
            return Some(value.clone());
        }
        if let Some(Type::Keyed(_, parts)) = ty {
            return Some(ConstantValue::Tuple(
                parts
                    .iter()
                    .map(|path| self.select(path))
                    .collect::<Option<_>>()?,
            ));
        }
        match self {
            Self::Record(name, fields) => {
                let mut all = vec![ConstantValue::Str(name.clone())];
                for (_, field) in fields {
                    all.push(field.project(None)?);
                }
                Some(ConstantValue::Tuple(all))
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
                        .map(|(i, item)| item.project(parts.get(i)))
                        .collect::<Option<_>>()?,
                ))
            }
            Self::List(items) => {
                let element = match ty {
                    Some(Type::List { element, .. }) => Some(element.as_ref()),
                    _ => None,
                };
                Some(ConstantValue::List(
                    items
                        .iter()
                        .map(|item| item.project(element))
                        .collect::<Option<_>>()?,
                ))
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
    ) -> Option<KeyValue> {
        let next = depth.checked_sub(1)?;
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
                let name = crate::canonical::canonical(program, &expr.ty)?;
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
                        )?
                    } else {
                        let default = field.default?;
                        let module = &program.modules[default.module];
                        let Detail::Struct(origin) = module.details.get(default.declaration)?
                        else {
                            return None;
                        };
                        let node = super::constants::field_initializer(
                            program,
                            &module.declarations[default.declaration],
                            origin.fields.get(default.field)?,
                        )?;
                        if let Some(Some(value)) = module
                            .defaults
                            .get(default.declaration)
                            .and_then(|fields| fields.get(default.field))
                        {
                            self.key_value(&value.value, Some(node), next)?
                        } else {
                            let value = self.read_value(node, Some(&field.ty)).ok()?;
                            crate::constant::worked_out(&value).then_some(KeyValue::Leaf(value))?
                        }
                    };
                    fields.push((field.name.clone(), value));
                }
                Some(KeyValue::Record(name, fields))
            }
            ExprKind::Tuple(items) | ExprKind::Sequence(items) => {
                let mut entries = source
                    .into_iter()
                    .flat_map(|node| node.ungrouped().entries());
                let values = items
                    .iter()
                    .map(|item| self.key_value(item, entries.next(), next))
                    .collect::<Option<_>>()?;
                Some(if matches!(expr.kind, ExprKind::Tuple(_)) {
                    KeyValue::Tuple(values)
                } else {
                    KeyValue::List(values)
                })
            }
            ExprKind::NullableValue(inner) | ExprKind::ParentList(inner) => {
                self.key_value(inner, source, next)
            }
            ExprKind::Constant {
                module,
                declaration,
            } => {
                if let Some(Some(value)) = program.modules[*module].constants.get(*declaration) {
                    return self.key_value(&value.value, None, next);
                }
                let value = self.read_value(source?, Some(&expr.ty)).ok()?;
                crate::constant::worked_out(&value).then_some(KeyValue::Leaf(value))
            }
            ExprKind::Literal(value) => Some(KeyValue::Leaf(value.clone().into())),
            _ => {
                let value = self.read_value(source?, Some(&expr.ty)).ok()?;
                crate::constant::worked_out(&value).then_some(KeyValue::Leaf(value))
            }
        }
    }

    pub(super) fn constant_key(
        &self,
        node: Written<'_>,
        ty: &Type,
        expr: Option<&Expr>,
    ) -> Option<ConstantValue> {
        if !ty.any_part(&|part| matches!(part, Type::Keyed(..)), &|_| false) {
            return self.read_value(node, Some(ty)).ok();
        }
        self.key_value(expr?, Some(node), 128)?.project(Some(ty))
    }

    pub(super) fn check_collection_constants<'a, 'e>(
        &mut self,
        nodes: impl Iterator<Item = Written<'a>>,
        expressions: impl Iterator<Item = &'e Expr>,
        collection: &Type,
    ) {
        let (ty, code, message) = match collection {
            Type::Dict { key, .. } => (
                key.as_ref(),
                codes::DICT_DUPLICATE_KEY,
                "this dictionary key is the same constant as an earlier key",
            ),
            Type::Set(element) => (
                element.as_ref(),
                codes::SET_DUPLICATE_MEMBER,
                "this member of the set is the same constant as an earlier member",
            ),
            _ => return,
        };
        let mut known = HashMap::new();
        let mut symbolic: Vec<(ConstantValue, Location)> = Vec::new();
        for (node, expr) in nodes.zip(expressions) {
            let Some(value) = self.constant_key(node, ty, Some(expr)) else {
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
                self.results.diagnostics.emit(
                    error(Category::Type, code, at, message.to_string(), "EXPR-9")
                        .with_related(first, "first written here"),
                );
            }
        }
    }
}
