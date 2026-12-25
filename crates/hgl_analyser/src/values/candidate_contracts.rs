//! GEN-6 declaration checks for a candidate's parameter modifiers, result
//! and its operator's requirements. The signature pass runs these before bodies are typed.

use super::candidates::{parameter_types, payload_fits, result_in_candidate};

use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Severity};

use crate::body::Slot;
use crate::constant::{Constants, Scope};
use crate::declared::{bind_result, result_types_differ, substitute_within};
use crate::program::{Declaration, DeclarationKind, Program};
use crate::types::{Argument, Detail, GenericKind, Parameter, Scalar, Signature, Type};
use crate::{codes, error};

use super::requirements::declared_requirement;

mod ties;

/// Report contradictions and ties that follow from the candidates' declarations.
pub(crate) fn check_candidate_contracts(
    program: &Program,
    diagnostics: &mut Diagnostics,
    tests: bool,
) {
    let constants = Constants::default();
    for (index, module) in program.modules.iter().enumerate() {
        for (candidate, detail) in module.declarations.iter().zip(&module.details) {
            let (Some((role, Some(operator))), Detail::Callable(signature)) =
                (candidate.kind.candidate(), detail)
            else {
                continue;
            };
            let declared_in = &program.modules[operator.module];
            let declared = &declared_in.declarations[operator.declaration];
            let Some(Detail::Callable(public)) = declared_in.details.get(operator.declaration)
            else {
                continue;
            };
            let shadowed = candidate.test_owner.is_some()
                && module.declarations.iter().any(|other| {
                    other.kind == DeclarationKind::Operator
                        && other.test_owner == candidate.test_owner
                        && other.name == candidate.name
                        && diagnostics.as_slice().iter().any(|diagnostic| {
                            diagnostic.primary == other.at
                                && diagnostic.code.as_str() == codes::NAME_DUPLICATE
                        })
                });
            if shadowed
                || declaration_has_error(program, candidate, diagnostics)
                || declaration_has_error(program, declared, diagnostics)
            {
                continue;
            }
            if let Some((parameter, given, mode)) = missing_modifier(public, signature) {
                // GEN-23: candidate parameter omits the operator's `const` or `var`.
                diagnostics.emit(
                    error(
                        Category::Operator,
                        codes::IMPL_PARAMETER,
                        given.at,
                        format!("parameter `{}` must keep the operator's {mode}", given.name),
                        "GEN-6",
                    )
                    .with_related(parameter.at, "the operator's parameter"),
                );
                continue;
            }
            if program.core() == Some(operator.module)
                && program.core() != Some(index)
                && let Some(rejection) = unread_member(program, candidate, declared, signature)
            {
                diagnostics.emit(rejection);
                continue;
            }
            let Some(mut parameters) = parameter_types(public, signature, role) else {
                continue;
            };
            // GEN-6: the candidate's own result can settle an otherwise
            // unbound result-only parameter.
            if signature.result.is_none()
                && let Some(Type::Parameter { at, .. }) = &public.result
                && let Some(argument) = public
                    .generics
                    .iter()
                    .zip(&mut parameters.arguments)
                    .find_map(|(generic, argument)| {
                        (generic.at == *at && generic.result_only).then_some(argument)
                    })
                && matches!(argument, Argument::Type(Type::Unknown))
            {
                *argument = Argument::NoResult;
            }
            let bindings: Vec<_> = public
                .generics
                .iter()
                .zip(&parameters.arguments)
                .map(|(parameter, argument)| (parameter.at, argument))
                .collect();
            let expected = bind_result(public.result.as_ref(), &bindings).map(|result| {
                result_in_candidate(result, public, signature, &bindings, &parameters)
            });
            if let Some(message) = result_error(&expected, &signature.result) {
                let at = candidate
                    .source_root(program, crate::body::Slot::Result)
                    .filter(|ty| ty.store.origin(ty.site()).is_written())
                    .map_or(candidate.at, |ty| ty.at());
                diagnostics.emit(
                    error(Category::Operator, codes::IMPL_RESULT, at, message, "GEN-6")
                        .with_related(declared.at, "the operator's declaration"),
                );
            }
            let parameter = |at| {
                let generic = public.generics.iter().find(|generic| generic.at == at)?;
                match &generic.kind {
                    GenericKind::Value(ty) => Some(substitute_within(ty, &bindings)),
                    _ => None,
                }
            };
            let scope = Scope {
                program,
                file: declared.at.file,
                parameter: &parameter,
                arguments: &bindings,
                type_packs: &[],
                constants: &constants,
            };
            if declared_requirement(
                &scope,
                (operator.module, operator.declaration),
                &parameters.arguments,
            ) == Some(false)
            {
                diagnostics.emit(
                    error(
                        Category::Operator,
                        codes::IMPL_REQUIRES,
                        candidate.at,
                        "the declared parameter types lie outside the operator's `requires` set"
                            .to_string(),
                        "GEN-6",
                    )
                    .with_related(declared.at, "the operator's declaration"),
                );
            }
        }
    }
    ties::check(program, diagnostics, tests);
}

/// GEN-37 (proposed): the rejection of `candidate`, declared outside core,
/// where `declared`, core's operator, is one of the two for members and no
/// read selects the candidate, the type it reads having all the members that
/// the language gives it (GEN-19, condition 6).
fn unread_member(
    program: &Program,
    candidate: &Declaration,
    declared: &Declaration,
    signature: &Signature,
) -> Option<Diagnostic> {
    if !["getattr_", "setattr_"].contains(&declared.name.as_str()) {
        return None;
    }
    // The configuration comes first in `parameters`, and is none of what is read.
    let first = signature
        .parameters
        .iter()
        .find(|parameter| !parameter.configuration)?;
    let read = language_members(&first.ty)?;
    let at = candidate
        .source_root(program, Slot::ParamType(0))
        .map_or(first.at, |ty| ty.at());
    let message = format!(
        "no read selects a member candidate for `{}`: the members of `{read}` are the \
         language's own",
        first.ty,
    );
    let rejection = error(
        Category::Operator,
        codes::IMPL_MEMBER,
        at,
        message,
        "GEN-37",
    );
    Some(rejection.with_related(declared.at, "the operator's declaration"))
}

/// The type a member read of a value of `ty` reads, where the language gives
/// it all the members it has: a `bytes` (TYPE-24), through a `T?` and a
/// `result<T, E>` (GEN-19e). The other types of GEN-19, condition 6, are left
/// (hgl-compiler#1582, #1620).
fn language_members(ty: &Type) -> Option<&Type> {
    match ty {
        Type::Nullable(inner) | Type::Result { value: inner, .. } => language_members(inner),
        Type::Scalar(Scalar::Bytes) => Some(ty),
        _ => None,
    }
}

/// GEN-6 and FN-15: a candidate preserves const. Only the candidate
/// can mark a parameter var, so a public var has its own declaration error.
fn missing_modifier<'a>(
    public: &'a Signature,
    candidate: &'a Signature,
) -> Option<(&'a Parameter, &'a Parameter, &'static str)> {
    public
        .parameters
        .iter()
        .zip(public.candidate_parameters(candidate))
        .find_map(|(parameter, slot)| {
            let given = &candidate.parameters[slot?];
            let mode = if parameter.constant && !given.constant {
                "`const` modifier"
            } else if matches!(
                (&parameter.ty, &given.ty),
                (Type::Function(expected), Type::Function(given)) if expected.value && !given.value
            ) {
                "`const fn` parameter mode"
            } else {
                return None;
            };
            Some((parameter, given, mode))
        })
}

/// GEN-6: a candidate declares the operator's result, when this
/// declaration determines it, and declares one only if the operator does.
fn result_error(expected: &Option<Type>, actual: &Option<Type>) -> Option<String> {
    match (expected, actual) {
        (Some(expected), Some(actual)) => mismatched_result(expected, actual).then(|| {
            format!(
                "this candidate declares result `{actual}` where the operator gives these parameters result `{expected}`"
            )
        }),
        (Some(expected), None) => Some(format!(
            "this candidate declares no result where the operator gives these parameters result `{expected}`"
        )),
        (None, Some(actual)) => Some(format!(
            "this candidate declares result `{actual}` where the operator declares no result"
        )),
        _ => None,
    }
}

/// An earlier error in either declaration can invalidate the comparison.
fn declaration_has_error(
    program: &Program,
    declaration: &Declaration,
    diagnostics: &Diagnostics,
) -> bool {
    let span = declaration.extent(program);
    diagnostics.as_slice().iter().any(|diagnostic| {
        diagnostic.severity == Severity::Error
            && diagnostic.primary.file == declaration.at.file
            && (span.start..span.end).contains(&diagnostic.primary.span.start)
    })
}

/// GEN-6: a candidate may guarantee the value of a nullable or fallible
/// operator result. A fixed plain result admits neither possible failure.
fn mismatched_result(expected: &Type, actual: &Type) -> bool {
    // A repeated candidate variable is a known relationship even before its
    // type is chosen: `X` and a wrapper around that same `X` cannot agree.
    if let Type::Parameter { .. } = expected
        && wrapper_payload(actual) == Some(expected)
    {
        return true;
    }
    let fits = |left: &Type, right: &Type| !result_types_differ(left, right);
    if payload_fits(expected, actual, fits) {
        return false;
    }
    let result = match expected {
        Type::Nullable(inner) => inner.as_ref(),
        expected => expected,
    };
    !matches!(result, Type::Result { value, error }
        if **error == Type::Error && payload_fits(value, actual, fits))
}

fn wrapper_payload(ty: &Type) -> Option<&Type> {
    match ty {
        Type::Nullable(value) => Some(value),
        Type::Result { value, error } if **error == Type::Error => Some(value),
        _ => None,
    }
}
