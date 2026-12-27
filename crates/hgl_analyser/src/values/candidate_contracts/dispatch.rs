//! GEN-39 (GEN-39a, GEN-39b): the signature checks specific to dispatch. The surrounding
//! GEN-6 pass checks the shared candidate contract before bodies are read.

use crate::body::{Slot, terms::Predicate};
use crate::declared::{same_type, substitute_within};
use crate::program::{Binding, Declaration, DeclarationKind, OperatorRef, Program, Role};
use crate::types::{Argument, Detail, GenericKind, Parameter, Scalar, Signature, Type};
use crate::values::fit::parents_above;
use crate::values::operands::{DeclarationOperands, SourceOperands};
use crate::values::requirements::{abstract_struct, conjoined_terms};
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
fn descendant(program: &Program, child: &Type, root: &Type) -> bool {
    let mut found = false;
    parents_above(program, child, &mut |parent| {
        found = parent.is_some_and(|parent| same_type(parent, root) != Some(false));
        !found
    });
    found
}

/// GEN-39b.2: only a positive conjunct can supply the bound. An equality,
/// an alternative, or the exclusion of the root does not supply one.
fn bounded(program: &Program, candidate: &Declaration, parameter: Location, root: &Type) -> bool {
    let Some(condition) = candidate.written_condition(program) else {
        return false;
    };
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
            .is_some_and(|ty| descendant(program, &ty.ty, root))
    };
    bounds.iter().any(|bound| {
        let Some((left, right)) = bound.predicate_pair() else { return false };
        if !matches!(program.binding_of(left.owner, left.used), Some(Binding::Local { at, .. }) if *at == parameter) {
            return false;
        }
        let right = right.ungrouped();
        if bound.predicate() == Some(Predicate::Is) {
            child(right)
        } else {
            right.constraint_set() && right.parts().next().is_some() && right.parts().all(child)
        }
    })
}

/// GEN-39b.1–5: the selector can narrow the root, but never replace the default.
fn selector_error(
    program: &Program,
    candidate: &Declaration,
    given: &Parameter,
    root: &Type,
) -> Option<Diagnostic> {
    let invalid = || {
        parameter_error(
            given.at,
            &format!("the selector must be the atomic of a struct inheriting from `{root}`"),
        )
    };
    let Type::Atomic(inner) = &given.ty else {
        return Some(invalid());
    };
    if given.pack.is_some() || given.constant || given.reference || given.var {
        return Some(invalid());
    }
    match inner.as_ref() {
        Type::Parameter { at, .. } if bounded(program, candidate, *at, root) => return None,
        Type::Parameter { .. } => {}
        ty if descendant(program, ty, root) => return None,
        ty if same_type(ty, root) != Some(true) => return Some(invalid()),
        _ => {}
    }
    Some(error(
        Category::Operator,
        codes::IMPL_DEFAULT,
        given.at,
        format!(
            "only the dispatch block can take all of `{root}`; use a descendant or bound the selector type with `is` or `in`"
        ),
        "GEN-39b",
    ))
}

/// GEN-39b.6–7: a call only knows the public signature. Compare parameters
/// by slot, since a candidate may rename them (GEN-4c).
pub(super) fn candidate(
    program: &Program,
    module: usize,
    declared: &Declaration,
    signature: &Signature,
    dispatch: OperatorRef,
    public: &Signature,
) -> Option<Diagnostic> {
    if declared.kind.role() == Some(Role::Value) {
        return Some(error(
            Category::Operator,
            codes::IMPL_ROLE,
            declared.at,
            "a dispatch candidate must be an `impl fn`".into(),
            "GEN-39b",
        ));
    }
    let Type::Atomic(root) = &selector(public)?.ty else {
        return None;
    };
    let Some(first) = selector(signature) else {
        return Some(parameter_error(
            declared.at,
            "a dispatch candidate needs a selector",
        ));
    };
    if let Some(problem) = selector_error(program, declared, first, root) {
        return Some(problem);
    }
    for (index, option) in signature.generics.iter().enumerate() {
        let GenericKind::Value(ty) = &option.kind else {
            continue;
        };
        if !public.generics.iter().any(|p| p.name == option.name && matches!(&p.kind, GenericKind::Value(expected) if same_type(expected, ty) != Some(false))) {
            return Some(parameter_error(option.at, "the dispatch must declare this generic option with the same type"));
        }
        if declared
            .source_root(program, Slot::GenericDefault(index as u32))
            .is_some()
        {
            return Some(parameter_error(
                option.at,
                "only the dispatch can give a generic option its default",
            ));
        }
    }
    let slots: Vec<_> = public.candidate_parameters(signature).collect();
    if let Some((_, extra)) = signature
        .parameters
        .iter()
        .enumerate()
        .find(|(i, _)| !slots.contains(&Some(*i)))
    {
        return Some(parameter_error(
            extra.at,
            "a candidate cannot declare an extra dispatch option",
        ));
    }
    if slots.contains(&None) {
        return Some(parameter_error(
            declared.at,
            "a candidate must take every dispatch parameter",
        ));
    }
    let condition = declared.written_condition(program)?;
    let owner = &program.modules[dispatch.module];
    let id = owner.declarations[dispatch.declaration].typing_owner();
    for (call, wanted) in law_calls::wanted(&condition) {
        let Some((law, name)) = laws::requirement(
            &program.modules[module],
            (call.owner, call.body()),
            call.used,
        ) else {
            continue;
        };
        let slot = laws::parameter(signature, &name)?;
        let position = slots.iter().position(|s| *s == Some(slot))?;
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
    None
}

/// GEN-6b, GEN-39b.7: use the same generic bindings as the result check.
pub(super) fn parameter_types(
    public: &Signature,
    signature: &Signature,
    bindings: &[(Location, &Argument)],
) -> Option<Diagnostic> {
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
        let expected = substitute_within(&parameter.ty, bindings);
        if given.constant && !parameter.constant
            || matches!((&expected, &given.ty), (Type::Function(a), Type::Function(b)) if !a.value && b.value)
            || (!matches!(given.ty, Type::Scalar(Scalar::Any))
                && same_type(&expected, &given.ty) == Some(false))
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
