//! GEN-7 and TYPE-18: the part of an inferred value's type that a selected
//! operator supplies. Known tuple positions, fields and independent generic
//! arguments remain known even when a sibling takes its type from the instance.

use crate::declared::MemberTypes;
use crate::substitution::Specialization;
use crate::values::call_terms::SelectingTerms;
use std::collections::HashMap;

use hgl_diagnostics::Location;

use super::Typer;
use super::candidates::Selecting;
use super::forms::index_result;
use super::unification::infer;
use crate::hir::{self, Expr, ExprKind};
use crate::{Argument, Constant, ConstantValue, Detail, GenericKind, GenericParameter, Type};

impl Typer<'_> {
    /// GEN-7, I3: leaves the use `source` makes at `at` of what an operator
    /// gives to each instance, which reads it with the type its selected
    /// candidate gives.
    pub(super) fn leave_result_use(&self, source: &super::SourceUse, at: Location) {
        self.defer_use(source, crate::program_tables::Entry::ResultUse, at);
    }

    /// GEN-7e: leaves `source` to each instance, which reads the body
    /// again with its own types.
    pub(super) fn defer_use(
        &self,
        source: &super::SourceUse,
        entry: crate::program_tables::Entry,
        at: Location,
    ) {
        self.env.program.defer_to_instances(
            self.env.declaration.typing_owner(),
            (source.owner, source.used),
            entry,
            at,
        );
    }

    /// Replace provisional call results with unknowns. None means the
    /// declaration already knows the result type of this expression.
    pub(super) fn provisional_type(&self, value: &Expr, since: usize) -> Option<Type> {
        let selections = self.results.selections();
        let selections = &selections[since..];
        if self.flow.provisional_locals().is_empty() && selections.is_empty() {
            return None;
        }
        let positions = selections.iter().map(|call| (call.at, call)).collect();
        self.project_result(value, &positions)
    }

    fn project_result(
        &self,
        value: &Expr,
        selections: &HashMap<Location, &Selecting>,
    ) -> Option<Type> {
        if let Some(call) = selections.get(&value.at) {
            // A different candidate can only change a part of the public
            // result left open by the operator signature and its inputs.
            let operator = call.operator;
            let Detail::Callable(public) =
                &self.env.program.modules[operator.module].details[operator.declaration]
            else {
                return Some(Type::Unknown);
            };
            let result = public.result.as_ref()?;
            if result.identity().is_some() {
                return (result != &value.ty).then(|| result.clone());
            }
            let mut found = vec![None; public.generics.len()];
            if let Some(written) = self
                .retained_operand(super::Read::Generics, value.at)
                .and_then(|call| self.env.call_of(call.owner, call.used))
            {
                for (slot, (_, arg)) in found.iter_mut().zip(&written.arguments) {
                    *slot = Some(arg.clone());
                }
            }
            for (slot, param) in public.parameters.iter().enumerate() {
                if let Some(arg) = call.argument_for(public, slot) {
                    let projected = if arg.at == value.at {
                        Some(Type::Unknown)
                    } else {
                        self.project_result(arg, selections)
                    };
                    infer(
                        &param.ty,
                        projected.as_ref().unwrap_or(&arg.ty),
                        &public.generics,
                        &mut found,
                    );
                }
            }
            let bindings: Vec<_> = public
                .generics
                .iter()
                .zip(found)
                .map(|(generic, bound)| bound.unwrap_or_else(|| unknown_arg(generic)))
                .collect();
            let map: Vec<_> = public
                .generics
                .iter()
                .map(|g| g.at)
                .zip(&bindings)
                .collect();
            let projected = self.env.program.specialize_type(result, &map);
            return still_open(projected, &value.ty);
        }
        let project = |part: &Expr| self.project_result(part, selections);
        if let Some(branches) = value.kind.branch_values() {
            return common_projection(branches.into_iter().filter_map(project));
        }
        let partial = match &value.kind {
            ExprKind::Local(id) | ExprKind::Narrowed(id) | ExprKind::DeferredPresent(id) => {
                self.flow.provisional_locals().get(id)?.clone()
            }
            ExprKind::Tuple(entries) => {
                let mut types = Vec::with_capacity(entries.len());
                let mut changed = false;
                for entry in entries {
                    let part = project(entry);
                    changed |= part.is_some();
                    types.push(part.unwrap_or_else(|| entry.ty.clone()));
                }
                if !changed {
                    return None;
                }
                Type::Tuple(types)
            }
            ExprKind::Sequence(entries) => {
                let element = common_projection(entries.iter().filter_map(project))?;
                match &value.ty {
                    Type::List { size, .. } => Type::List {
                        element: Box::new(element),
                        size: size.clone(),
                    },
                    Type::Set(_) => Type::Set(Box::new(element)),
                    _ => Type::Unknown,
                }
            }
            ExprKind::Pairs(entries) => {
                let key = common_projection(entries.iter().filter_map(|(key, _)| project(key)));
                let item = common_projection(entries.iter().filter_map(|(_, item)| project(item)));
                if key.is_none() && item.is_none() {
                    return None;
                }
                match &value.ty {
                    Type::Dict {
                        key: original_key,
                        value: original_value,
                    } => Type::Dict {
                        key: key.map_or_else(|| original_key.clone(), Box::new),
                        value: item.map_or_else(|| original_value.clone(), Box::new),
                    },
                    _ => Type::Unknown,
                }
            }
            ExprKind::Index { base, index } => {
                let base = project(base)?;
                let position = match &index.kind {
                    ExprKind::Literal(hir::Value::Int(index)) => Some(*index),
                    _ => None,
                };
                index_result(&base, position)
                    .cloned()
                    .unwrap_or(Type::Unknown)
            }
            ExprKind::Field { base, member } => {
                let base = project(base)?;
                if let Type::Named {
                    module,
                    declaration,
                    widths,
                    arguments,
                    ..
                } = &base
                    && let Detail::Struct(read) =
                        &self.env.program.modules[*module].details[*declaration]
                    && let Some(field) = read.members.get(*member)
                {
                    if read
                        .generics
                        .iter()
                        .any(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
                    {
                        self.env
                            .program
                            .specialized_member(read, arguments, widths.as_deref(), *member)
                            .unwrap_or(Type::Unknown)
                    } else {
                        let map = read.single_arguments(arguments);
                        self.env.program.specialize_type(&field.ty, &map)
                    }
                } else {
                    Type::Unknown
                }
            }
            ExprKind::Call {
                callee, arguments, ..
            } if callee.declaration().is_some() => {
                let (module, declaration) = callee.declaration()?;
                let Detail::Callable(sig) = &self.env.program.modules[module].details[declaration]
                else {
                    return None;
                };
                let result = sig.result.as_ref()?;
                if result.identity().is_some() {
                    return None;
                }
                let mut projected = self.provisional_arguments(
                    arguments,
                    &sig.generics,
                    callee.generics(),
                    |slot| sig.parameters.get(slot).map(|p| &p.ty),
                    selections,
                )?;
                // Explicit function type arguments take precedence over inference.
                if matches!(callee, hir::Callee::Function { .. })
                    && let Some(written) = self
                        .retained_operand(super::Read::Generics, value.at)
                        .and_then(|call| self.env.call_of(call.owner, call.used))
                {
                    for (slot, binding) in projected
                        .iter_mut()
                        .zip(callee.generics())
                        .take(written.arguments.len())
                    {
                        *slot = binding.clone();
                    }
                }
                let map: Vec<_> = sig.generics.iter().map(|g| g.at).zip(&projected).collect();
                self.env.program.specialize_type(result, &map)
            }
            ExprKind::Construct {
                module,
                declaration,
                arguments,
                infer_types,
                ..
            } => {
                if crate::constant::type_has_instance_query(&value.ty) {
                    return Some(value.ty.clone());
                }
                if !infer_types {
                    return None;
                }
                let Detail::Struct(read) = &self.env.program.modules[*module].details[*declaration]
                else {
                    return None;
                };
                let mut ty = value.ty.clone();
                let Type::Named {
                    arguments: given, ..
                } = &mut ty
                else {
                    return None;
                };
                *given = self.provisional_arguments(
                    arguments,
                    &read.generics,
                    given,
                    |slot| read.members.get(slot).map(|m| &m.ty),
                    selections,
                )?;
                ty
            }
            _ => {
                let mut found = false;
                value.walk(&mut |part| {
                    found |= selections.contains_key(&part.at) || matches!(part.kind,
                        ExprKind::Local(id) | ExprKind::Narrowed(id) | ExprKind::DeferredPresent(id) if self.flow.provisional_locals().contains_key(&id));
                });
                if !found {
                    return None;
                }
                Type::Unknown
            }
        };
        still_open(partial, &value.ty)
    }

    /// Reuse ordinary GEN-2 inference with the partially known operands.
    /// Preserve any binding which does not depend on such an operand.
    fn provisional_arguments<'t>(
        &self,
        args: &[hir::Argument],
        generics: &[GenericParameter],
        given: &[Argument],
        formal: impl Fn(usize) -> Option<&'t Type>,
        selections: &HashMap<Location, &Selecting>,
    ) -> Option<Vec<Argument>> {
        let mut found = vec![None; generics.len()];
        let mut dependent = vec![false; generics.len()];
        for arg in args {
            let Some(pattern) = arg.parameter.and_then(&formal) else {
                continue;
            };
            let projected = self.project_result(&arg.value, selections);
            if projected.is_some() {
                for (flag, generic) in dependent.iter_mut().zip(generics) {
                    *flag |= crate::declared::mentions(pattern, &[generic.at]);
                }
            }
            infer(
                pattern,
                projected.as_ref().unwrap_or(&arg.value.ty),
                generics,
                &mut found,
            );
        }
        if !dependent.iter().any(|flag| *flag) {
            return None;
        }
        Some(
            given
                .iter()
                .zip(generics)
                .zip(found.into_iter().zip(dependent))
                .map(|((original, generic), (inferred, affected))| {
                    if !affected {
                        return original.clone();
                    }
                    inferred.unwrap_or_else(|| unknown_arg(generic))
                })
                .collect(),
        )
    }
}

/// The projection of a part that reads a provisional result, where the
/// instance can change it: one the declaration does not know already,
/// or one with a part left open. A tuple that holds an open result reads
/// as it is projected, so `(1, f(x))[1]` is still open (TYPE-18, GEN-7).
fn still_open(projected: Type, read: &Type) -> Option<Type> {
    let open = projected != *read
        || projected.any_part(&|part| matches!(part, Type::Unknown | Type::Hole), &|_| {
            false
        });
    open.then_some(projected)
}

/// A branch or homogeneous collection may receive any of its projected
/// result types. Agreeing projections preserve the common partially known type.
fn common_projection(types: impl Iterator<Item = Type>) -> Option<Type> {
    types.reduce(common_type)
}

/// Keep the shape and slots on which two possible result types agree.
fn common_type(mut left: Type, right: Type) -> Type {
    if left == right {
        return left;
    }
    let merge = |a: &mut Type, b| *a = common_type(std::mem::replace(a, Type::Unknown), b);
    match (&mut left, right) {
        (Type::Tuple(left), Type::Tuple(right)) if left.len() == right.len() => {
            for (a, b) in left.iter_mut().zip(right) {
                merge(a, b);
            }
        }
        (
            Type::List {
                element: a,
                size: x,
            },
            Type::List {
                element: b,
                size: y,
            },
        ) if *x == y => merge(a, *b),
        (Type::Set(a), Type::Set(b))
        | (Type::Nullable(a), Type::Nullable(b))
        | (Type::Atomic(a), Type::Atomic(b))
        | (Type::Endpoint(a), Type::Endpoint(b))
        | (Type::Delta(a), Type::Delta(b)) => merge(a, *b),
        (Type::Dict { key: a, value: x }, Type::Dict { key: b, value: y })
        | (Type::Result { value: a, error: x }, Type::Result { value: b, error: y }) => {
            merge(a, *b);
            merge(x, *y);
        }
        (
            Type::Named {
                module: lm,
                declaration: ld,
                arguments: x,
                widths: left_widths,
                ..
            },
            Type::Named {
                module: rm,
                declaration: rd,
                arguments: y,
                widths: right_widths,
                ..
            },
        ) if (*lm, *ld) == (rm, rd) && *left_widths == right_widths && x.len() == y.len() => {
            for (a, b) in x.iter_mut().zip(y) {
                match (a, b) {
                    (Argument::Type(a), Argument::Type(b)) => merge(a, b),
                    (Argument::Constant(a), Argument::Constant(b)) if *a != b => {
                        *a = Constant {
                            text: "_".into(),
                            value: ConstantValue::Unknown,
                        };
                    }
                    (a, b) if *a == b => {}
                    _ => return Type::Unknown,
                }
            }
        }
        _ => return Type::Unknown,
    }
    left
}

fn unknown_arg(generic: &GenericParameter) -> Argument {
    match generic.kind {
        GenericKind::Value(_) => Argument::Constant(Constant {
            text: "_".into(),
            value: ConstantValue::Unknown,
        }),
        _ => Argument::Type(Type::Unknown),
    }
}

/// GEN-2b, GEN-10d: equal argument counts do not establish equal splits.
#[test]
fn provisional_structs_take_the_whole_split_or_keep_their_own() {
    use crate::types::{NamedKind, Scalar, StructWidths};
    let named = |widths, types: Vec<Type>| Type::Named {
        name: "S".into(),
        module: 0,
        declaration: 0,
        kind: NamedKind::Struct,
        arguments: types.into_iter().map(Argument::Type).collect(),
        widths,
    };
    let split = || Some(StructWidths::inferred(0, Box::new([0, 2])));
    let types = vec![Type::Scalar(Scalar::I64), Type::Scalar(Scalar::F64)];
    let settled = named(split(), types.clone());
    let ordinary = named(None, types);
    let mut open = named(None, vec![Type::Unknown; 2]);
    assert!(super::lifting::fill_type(&mut open, settled.clone()));
    assert_eq!(open, settled);
    assert_eq!(common_type(ordinary, settled), Type::Unknown);
    let mut partial = named(None, vec![Type::Unknown; 2]);
    let other = named(split(), vec![Type::Scalar(Scalar::I64), Type::Unknown]);
    assert!(!super::lifting::fill_type(&mut partial, other));
}
