//! GEN-39 (GEN-39a, GEN-39b): the signature checks specific to dispatch. The surrounding
//! GEN-6 pass checks the shared candidate contract before bodies are read.

use crate::body::{Slot, terms::Predicate};
use crate::declared::{same_type, substitute_within};
use crate::program::{Binding, Declaration, DeclarationKind, OperatorRef, Program, Role};
use crate::types::{Argument, Detail, GenericKind, Parameter, Scalar, Signature, Type};
use crate::values::candidates::ParameterTypes;
use crate::values::dependent_packs::covers_widths;
use crate::values::fit::{known_same, parents_above};
use crate::values::inference::pack_bounds;
use crate::values::operands::{DeclarationOperands, SourceOperands};
use crate::values::requirements::{abstract_struct, conjoined_terms, matching_condition};
use crate::values::written::same_operand;
use crate::values::{SourceUse, law_calls};
use crate::{codes, error, laws};
use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location};

/// FN-18: configuration slots precede the parameters in parentheses.
fn selector(signature: &Signature) -> Option<&Parameter> {
    signature.parameters.iter().find(|p| !p.configuration)
}

/// GEN-39a, GEN-42: diagnose the declaration even without a call or candidate.
pub(super) fn selectors(program: &Program, diagnostics: &mut Diagnostics) {
    for module in &program.modules {
        for (declared, detail) in module.declarations.iter().zip(&module.details) {
            let (DeclarationKind::Dispatch, Detail::Callable(signature)) = (declared.kind, detail)
            else {
                continue;
            };
            let first = selector(signature);
            if let Some(p) = first
                && !p.constant
                && !p.var
                && !p.reference
                && p.pack.is_none()
                && let Type::Atomic(inner) = &p.ty
                && abstract_struct(program, inner) == Some(true)
            {
                continue;
            }
            let message = match first {
                Some(p) if abstract_struct(program, &p.ty) == Some(true) =>
                    format!("use `atomic<{}>` for the selector so the whole value carries its struct", p.ty),
                _ => "a dispatch needs a first parameter of type `atomic<S>` for an abstract struct S, without a modifier or pack".into(),
            };
            diagnostics.emit(error(
                Category::Operator,
                codes::DISPATCH_SELECTOR,
                first.map_or(declared.at, |p| p.at),
                message,
                "GEN-39a",
            ));
        }
    }
}

pub(super) fn parameter_error(at: Location, message: &str) -> Diagnostic {
    error(
        Category::Operator,
        codes::IMPL_PARAMETER,
        at,
        message.to_string(),
        "GEN-39b",
    )
}

/// GEN-39b: a strict descendant, through any number of generic parents.
/// A parent whose arguments depend on an instance can still match.
fn applied_parent(program: &Program, child: &Type, root: &Type) -> Option<Type> {
    let mut found = None;
    parents_above(program, child, &mut |parent| {
        found = parent
            .filter(|parent| same_type(parent, root) != Some(false))
            .cloned();
        found.is_none()
    });
    found
}

/// GEN-39b.2: only a positive conjunct can supply the bound. An equality,
/// an alternative, or the exclusion of the root does not supply one.
fn bounded(
    program: &Program,
    candidate: &Declaration,
    parameter: Location,
    root: &Type,
) -> Option<Vec<Type>> {
    let condition = candidate.written_condition(program)?;
    let mut bounds = Vec::new();
    conjoined_terms(
        &condition,
        &|term| {
            matches!(
                term.predicate(),
                Some(Predicate::Is | Predicate::Membership)
            )
        },
        &mut bounds,
    );
    let child = |node: SourceUse| {
        let node = node.ungrouped();
        program
            .written_of(node.owner, node.used)
            .and_then(|ty| applied_parent(program, &ty.ty, root))
    };
    bounds.iter().find_map(|bound| {
        let (left, right) = bound.predicate_pair()?;
        if !matches!(program.binding_of(left.owner, left.used), Some(Binding::Local { at, .. }) if *at == parameter) {
            return None;
        }
        let right = right.ungrouped();
        if bound.predicate() == Some(Predicate::Is) {
            return child(right).map(|parent| vec![parent]);
        }
        if !right.constraint_set() {
            return None;
        }
        // GEN-39b.2: all alternatives must be descendants. GEN-6 will
        // infer each binding shared by their applied parents.
        let parents = right.parts().map(child).collect::<Option<Vec<_>>>()?;
        (!parents.is_empty()).then_some(parents)
    })
}

/// GEN-39b.1–5: the selector can narrow the root, but never replace the default.
fn selector_parents(
    program: &Program,
    candidate: &Declaration,
    given: &Parameter,
    root: &Type,
) -> Result<Vec<Type>, Box<Diagnostic>> {
    let invalid = || {
        Box::new(parameter_error(
            given.at,
            &format!("the selector must be the atomic of a struct inheriting from `{root}`"),
        ))
    };
    let Type::Atomic(inner) = &given.ty else {
        return Err(invalid());
    };
    if given.pack.is_some() || given.constant || given.reference || given.var {
        return Err(invalid());
    }
    match inner.as_ref() {
        Type::Parameter { at, .. } => {
            if let Some(parent) = bounded(program, candidate, *at, root) {
                return Ok(parent);
            }
        }
        ty => {
            if let Some(parent) = applied_parent(program, ty, root) {
                return Ok(vec![parent]);
            }
            if same_type(ty, root) == Some(false) {
                return Err(invalid());
            }
        }
    }
    Err(Box::new(error(
        Category::Operator,
        codes::IMPL_DEFAULT,
        given.at,
        format!(
            "only the dispatch block can take all of `{root}`; use a descendant or bound the selector type with `is` or `in`"
        ),
        "GEN-39b",
    )))
}

/// GEN-39b.6–7: a call only knows the public signature. Compare parameters
/// by slot, since a candidate may rename them (GEN-4c).
pub(super) fn candidate(
    program: &Program,
    declared: &Declaration,
    signature: &Signature,
    public: &Signature,
) -> Result<(Location, Vec<Type>), Box<Diagnostic>> {
    if declared.kind.role() == Some(Role::Value) {
        return Err(Box::new(error(
            Category::Operator,
            codes::IMPL_ROLE,
            declared.at,
            "a dispatch candidate must be an `impl fn`".into(),
            "GEN-39b",
        )));
    }
    // The caller skips dispatches with a selector diagnostic.
    let Some(Type::Atomic(root)) = selector(public).map(|p| &p.ty) else {
        unreachable!("GEN-39a checked before candidate contracts")
    };
    let first = selector(signature)
        .ok_or_else(|| parameter_error(declared.at, "a dispatch candidate needs a selector"))?;
    let parents = selector_parents(program, declared, first, root)?;
    for (index, option) in signature.generics.iter().enumerate() {
        if matches!(option.kind, GenericKind::Value(_))
            && declared
                .source_root(program, Slot::GenericDefault(index as u32))
                .is_some()
        {
            return Err(Box::new(parameter_error(
                option.at,
                "only the dispatch can give a generic option its default",
            )));
        }
    }
    let slots: Vec<_> = public.candidate_parameters(signature).collect();
    if let Some((_, extra)) = signature
        .parameters
        .iter()
        .enumerate()
        .find(|(i, _)| !slots.contains(&Some(*i)))
    {
        return Err(Box::new(parameter_error(
            extra.at,
            "a candidate cannot declare an extra dispatch option",
        )));
    }
    if slots.contains(&None) {
        return Err(Box::new(parameter_error(
            declared.at,
            "a candidate must take every dispatch parameter",
        )));
    }
    let parents = parents
        .into_iter()
        .map(|ty| Type::Atomic(Box::new(ty)))
        .collect();
    Ok((first.at, parents))
}

/// GEN-39b.6–7: once the selector and inputs have fixed the bindings,
/// check the types and the callback laws in the same scope.
pub(super) fn bound_inputs(
    program: &Program,
    (module, declared, signature): (usize, &Declaration, &Signature),
    dispatch: OperatorRef,
    public: &Signature,
    bindings: &[(Location, &Argument)],
    parameters: &ParameterTypes<'_>,
) -> Option<Diagnostic> {
    if let Some(problem) = parameter_types(public, signature, bindings, parameters) {
        return Some(problem);
    }
    let condition = declared.written_condition(program)?;
    let slots: Vec<_> = public.candidate_parameters(signature).collect();
    let owner = &program.modules[dispatch.module];
    let target = &owner.declarations[dispatch.declaration];
    let id = target.typing_owner();
    let mut stated = Vec::new();
    let conjunct = |node: &SourceUse| node.predicate() != Some(Predicate::And);
    if let Some(public_condition) = target.written_condition(program) {
        conjoined_terms(&public_condition, &conjunct, &mut stated);
    }
    let mut asked = Vec::new();
    conjoined_terms(&condition, &conjunct, &mut asked);
    let law_at = |call: &SourceUse, module: usize, signature: &Signature| {
        let (law, name) = laws::requirement(
            &program.modules[module],
            (call.owner, call.body()),
            call.used,
        )?;
        Some((law, laws::parameter(signature, &name)?))
    };
    let same_term = |a: &SourceUse, b: &SourceUse| {
        let a = a.ungrouped();
        let b = b.ungrouped();
        if let (Some(given), Some(expected)) = (
            program.written_of(a.owner, a.used),
            program.written_of(b.owner, b.used),
        ) {
            // GEN-39b.7: a law alternative must be the same in both
            // scopes. An undecided selector binding proves no equality.
            return parameters
                .dispatch_input(public, signature, bindings, &expected.ty, &given.ty)
                .is_some_and(|bound| known_same(&given.ty, &bound) == Some(true));
        }
        if let (Some(Binding::Local { at, .. }), Some(Binding::Local { at: other, .. })) = (
            program.binding_of(a.owner, a.used),
            program.binding_of(b.owner, b.used),
        ) {
            // GEN-39b.6: value options are shared by name, even when they
            // have no value yet from which to infer a binding.
            return signature.generics.iter().any(|p| {
                p.at == *at
                    && matches!(p.kind, GenericKind::Value(_))
                    && public.generics.iter().any(|q| {
                        q.at == *other
                            && q.name == p.name
                            && matches!(q.kind, GenericKind::Value(_))
                    })
            });
        }
        a.literal() && b.literal() && same_operand(a.view(), b.view())
    };
    let corresponding = |a: &SourceUse, b: &SourceUse| {
        if a.predicate() != Some(Predicate::Call) {
            return same_term(a, b);
        }
        let (Some((law, slot)), Some((other, position))) = (
            law_at(a, module, signature),
            law_at(b, dispatch.module, public),
        ) else {
            return false;
        };
        law == other && slots[position] == Some(slot)
    };
    // A disjunction may be repeated as a whole. Neither disjunct is
    // a guarantee on its own (GEN-18).
    for part in asked {
        if stated
            .iter()
            .any(|other| matching_condition(&part, other, &corresponding, &same_term))
        {
            continue;
        }
        for (call, wanted) in law_calls::wanted(&part) {
            let Some((law, slot)) = law_at(&call, module, signature) else {
                continue;
            };
            let position = slots
                .iter()
                .position(|s| *s == Some(slot))
                .expect("all slots matched");
            if laws::stated(
                owner,
                (id, program.body_tree.owner(id)),
                public,
                position,
                law,
            ) != Some(wanted)
            {
                return Some(parameter_error(
                    signature.parameters[slot].at,
                    "a candidate may only require a function law stated by the dispatch",
                ));
            }
        }
    }
    None
}

/// GEN-39b.6–7: even an open type cannot lose its nullable wrapper.
fn accepts(expected: &Type, given: &Type) -> bool {
    same_type(expected, given) != Some(false)
        && (!matches!(expected, Type::Nullable(_)) || matches!(given, Type::Nullable(_)))
}

/// GEN-6b, GEN-39b.7: use the same generic bindings as the result check.
fn parameter_types(
    public: &Signature,
    signature: &Signature,
    bindings: &[(Location, &Argument)],
    parameters: &ParameterTypes<'_>,
) -> Option<Diagnostic> {
    for option in &signature.generics {
        let GenericKind::Value(ty) = &option.kind else {
            continue;
        };
        let matches = public.generics.iter().any(|parameter| {
            let GenericKind::Value(expected) = &parameter.kind else {
                return false;
            };
            parameter.name == option.name && accepts(&substitute_within(expected, bindings), ty)
        });
        if !matches {
            return Some(parameter_error(
                option.at,
                "the dispatch must declare this generic option with the same type",
            ));
        }
    }
    let first = selector(public)?;
    for (parameter, slot) in public
        .parameters
        .iter()
        .zip(public.candidate_parameters(signature))
    {
        if parameter.at == first.at {
            continue;
        }
        let given = &signature.parameters[slot?];
        let expected =
            parameters.dispatch_input(public, signature, bindings, &parameter.ty, &given.ty);
        let Some(expected) = expected.filter(|_| {
            parameter.pack.is_none()
                || covers_widths(
                    pack_bounds(given, &signature.generics, None),
                    pack_bounds(parameter, &public.generics, None),
                )
        }) else {
            return Some(parameter_error(
                given.at,
                "a candidate must accept every dispatch pack length",
            ));
        };
        if given.constant && !parameter.constant
            || matches!((&expected, &given.ty), (Type::Function(a), Type::Function(b)) if !a.value && b.value)
            || (!matches!(given.ty, Type::Scalar(Scalar::Any)) && !accepts(&expected, &given.ty))
        {
            return Some(parameter_error(
                given.at,
                &format!(
                    "this candidate must accept the dispatch parameter `{}: {expected}`",
                    parameter.name
                ),
            ));
        }
    }
    None
}
