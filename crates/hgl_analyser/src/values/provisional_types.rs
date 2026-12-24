//! GEN-7 and TYPE-18: the part of an inferred value's type that a selected
//! operator supplies. Known tuple positions, fields and independent generic
//! arguments remain known even when a sibling takes its type from the instance.

use std::collections::HashMap;

use hgl_diagnostics::Location;

use super::Typer;
use super::candidates::Selecting;
use super::forms::index_result;
use super::unification::infer;
use crate::hir::{self, Expr, ExprKind};
use crate::{Argument, Constant, ConstantValue, Detail, GenericKind, GenericParameter, Type};

/// How deep a membership trial follows calls of selected operators given
/// as arguments to one another ([`Typer::trial_values`]).
const TRIAL_NESTING: usize = 8;

impl Typer<'_> {
    /// GEN-7, I3: where a generic declaration is read, the `requires` of
    /// the struct `callee` that the construction at `at` applies with
    /// `applied`, reported as failing from `from` on in the reports, is
    /// no rejection there where it fails for the provisional type of a
    /// selected result: "In the instance the call is of the type its
    /// selected candidate gives". The reports are taken back, and the use
    /// is left to each instance, which reads it with the selected type
    /// (hgl-compiler#681). A `requires` that fails whatever the selected
    /// results are, told with each generic argument they give unknown,
    /// is the declaration's (D1, D3) and stays. True where it was left.
    pub(super) fn defer_provisional_use(
        &mut self,
        (source, at): (&super::SourceUse, Location),
        (callee, applied): ((usize, usize), &[Argument]),
        arguments: &[hir::Argument],
        from: usize,
    ) -> bool {
        if !self.env.instance().is_empty()
            || self.env.signature.generics.is_empty()
            || !self.results.diagnostics.as_slice()[from..]
                .iter()
                .any(|report| report.severity == hgl_diagnostics::Severity::Error)
        {
            return false;
        }
        let provisional: Vec<Type> = arguments
            .iter()
            .filter(|argument| self.provisional_type(&argument.value, 0).is_some())
            .map(|argument| argument.value.ty.clone())
            .collect();
        if provisional.is_empty() {
            return false;
        }
        // The generic arguments a selected result gives, unknown: what
        // fails still fails for every instance.
        let masked: Vec<Argument> = applied
            .iter()
            .map(|argument| match argument {
                Argument::Type(ty)
                    if ty.any_part(&|part| provisional.contains(part), &|_| false) =>
                {
                    Argument::Type(Type::Unknown)
                }
                other => other.clone(),
            })
            .collect();
        let before = self.results.diagnostics.len();
        let told = self.requires_told_with_packs(callee, &masked, &[], None);
        self.results.drop_diagnostics(before);
        if matches!(told, Some((_, Some(false), _))) {
            return false;
        }
        self.results.drop_diagnostics(from);
        self.leave_result_use(source, at);
        true
    }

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

    /// GEN-7, EXPR-5: the arguments of `selecting` as the instance with
    /// the generic arguments `combination` reads them, where one is the
    /// call of an operator each instance selects for: of the result the
    /// candidate selected with those arguments gives, a literal among its
    /// own arguments read as that candidate's parameter. `None` where no
    /// argument is such a call, or one selects no candidate: the trial
    /// then reads each argument's type with the combination in place.
    /// A membership trial so judges `n1(items, n1(items, 1))` under
    /// `V in {i64, f64}` with the `f64` the inner call gives for `f64`
    /// (hgl-compiler#734). `depth` bounds the nesting it follows.
    pub(super) fn trial_values(
        &mut self,
        selecting: &Selecting,
        combination: &[(Location, Argument)],
        depth: usize,
    ) -> Option<Vec<Expr>> {
        if depth > TRIAL_NESTING {
            return None;
        }
        let selections: Vec<Selecting> = self.results.selections().to_vec();
        let no_packs = super::dependent_packs::PackTypes::new(&[], &[]);
        let map: Vec<(Location, &Argument)> = combination.iter().map(|(at, a)| (*at, a)).collect();
        let own: Vec<Location> = combination.iter().map(|(at, _)| *at).collect();
        let in_place = |ty: &Type| {
            super::fit::placed(no_packs.project(ty, &map).unwrap_or(Type::Unknown), &own)
        };
        let mut selected = false;
        let mut values = Vec::with_capacity(selecting.given().len());
        for given in selecting.given() {
            let mut value = Expr {
                ty: in_place(&given.value.ty),
                ..given.value.clone()
            };
            if let Some(inner) = selections.iter().find(|call| call.at == given.value.at) {
                let nested = self.trial_values(inner, combination, depth + 1);
                if let super::candidates::AtInstance::Selected(chosen, _) =
                    self.select_at_instance(inner, combination, &no_packs, nested)
                    && let Some(result) = chosen.result()
                {
                    value.ty = result.clone();
                    selected = true;
                }
            }
            values.push(value);
        }
        selected.then_some(values)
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
                            .specialized_member(read, arguments, *member)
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
    let open =
        projected != *read || projected.any_part(&|part| matches!(part, Type::Unknown), &|_| false);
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
                ..
            },
            Type::Named {
                module: rm,
                declaration: rd,
                arguments: y,
                ..
            },
        ) if (*lm, *ld) == (rm, rd) && x.len() == y.len() => {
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
