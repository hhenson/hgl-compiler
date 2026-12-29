//! GEN-6 declaration checks for a candidate's parameter modifiers, result
//! and its operator's requirements, and the candidates of a member or an
//! index read that no read selects (GEN-19). The signature pass runs these
//! before bodies are typed.

use super::candidates::{parameter_types, payload_fits, result_in_candidate};
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;

use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Severity};

use crate::body::Slot;
use crate::constant::{Constants, Scope};
use crate::declared::{bind_result, result_types_differ, substitute_within};
use crate::program::{Declaration, OperatorRef, Program};
use crate::types::{Argument, Detail, GenericKind, NamedKind, Signature, Type};
use crate::{codes, error};

use super::forms::index_collection;
use super::forms::is_row;
use super::places::owner_shape;
use super::requirements::declared_condition;

mod dispatch;
mod ties;

/// Report contradictions and ties that follow from the candidates' declarations.
pub(crate) fn check_candidate_contracts(
    program: &Program,
    diagnostics: &mut Diagnostics,
    tests: bool,
) {
    dispatch::selectors(program, diagnostics);
    let constants = Constants::default();
    let mut key_structs = dispatch::KeyStructs::default();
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
            if shadowed(module, candidate, diagnostics)
                || declaration_has_error(program, candidate, diagnostics)
                || declaration_has_error(program, declared, diagnostics)
            {
                continue;
            }
            // GEN-39b, GEN-40: a dispatch and a mesh judge their candidates here.
            // The path of a mesh is no option of a candidate (MESH-9).
            let choice = dispatch::Choice::of(declared.kind);
            let written = public.for_candidates();
            let public = &*written;
            if choice.is_some_and(|choice| !choice.is_formed(public)) {
                continue;
            }
            let judged = choice.map_or(Ok(None), |choice| {
                dispatch::candidate(choice, program, candidate, signature, public)
            });
            let parents = match judged {
                Ok(parents) => parents,
                Err(problem) => {
                    diagnostics.emit(problem.with_related(declared.at, "the public declaration"));
                    continue;
                }
            };
            if parents.is_some() {
                key_structs.record(program, operator, candidate.at);
            }
            if let Some(problem) = missing_modifier(public, signature) {
                diagnostics.emit(problem);
                continue;
            }
            if let Some(problem) =
                core_read(program, (index, candidate, signature), operator, declared)
            {
                diagnostics.emit(problem);
                continue;
            }
            let mut parameters = match parameter_types(public, signature, role, parents.as_ref()) {
                Ok(parameters) => parameters,
                Err(at) => {
                    if let Some(choice) = choice {
                        diagnostics.emit(
                            choice.parameter_error(at, "inconsistent bindings for the parameters"),
                        );
                    }
                    continue;
                }
            };
            settle_absent_result(public, signature, &mut parameters.arguments);
            let bindings: Vec<_> = public
                .generics
                .iter()
                .zip(&parameters.arguments)
                .map(|(parameter, argument)| (parameter.at, argument))
                .collect();
            if let Some(choice) = choice
                && let Some(problem) = dispatch::bound_inputs(
                    choice,
                    program,
                    (index, candidate, signature),
                    operator,
                    public,
                    &bindings,
                    &parameters,
                )
            {
                diagnostics.emit(problem.with_related(declared.at, "the public declaration"));
                continue;
            }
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
            } else if let Some(choice) = choice
                && let Some(problem) = dispatch::replaces_block(
                    choice,
                    program,
                    (index, candidate, signature),
                    operator,
                    public,
                    &parameters,
                    &constants,
                )
            {
                diagnostics.emit(problem.with_related(declared.at, "the mesh with its block"));
            }
            if violates_requirement(program, operator, public, &parameters.arguments, &constants) {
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
    key_structs.warn(program, diagnostics);
    ties::check(program, diagnostics, tests);
}

/// GEN-19, GEN-19c to GEN-19e: a candidate of a core operator for a read
/// that is the language's own. Core's own candidates are core's to declare,
/// whatever type they are for.
fn core_read(
    program: &Program,
    (module, candidate, signature): (usize, &Declaration, &Signature),
    operator: OperatorRef,
    declared: &Declaration,
) -> Option<Diagnostic> {
    let core = program.core();
    if core != Some(operator.module) || core == Some(module) {
        return None;
    }
    let first = signature
        .parameters
        .iter()
        .find(|parameter| !parameter.configuration)?;
    let (code, rule, message) = language_read(&declared.name, &first.ty)?;
    let at = candidate
        .source_root(program, Slot::ParamType(0))
        .map_or(first.at, |ty| ty.at());
    Some(
        error(Category::Operator, code, at, message, rule)
            .with_related(declared.at, "the operator's declaration"),
    )
}

/// GEN-6: the candidate's own result can settle an otherwise unbound
/// result-only parameter.
fn settle_absent_result(public: &Signature, candidate: &Signature, arguments: &mut [Argument]) {
    if candidate.result.is_none()
        && let Some(Type::Parameter { at, .. }) = &public.result
        && let Some(argument) =
            public
                .generics
                .iter()
                .zip(arguments)
                .find_map(|(generic, argument)| {
                    (generic.at == *at && generic.result_only).then_some(argument)
                })
        && matches!(argument, Argument::Type(Type::Unknown))
    {
        *argument = Argument::NoResult;
    }
}

/// TST-1: a local declaration that collides with a visible name has
/// already been rejected. Do not check its candidate against the other name.
fn shadowed(
    module: &crate::program::Module,
    candidate: &Declaration,
    diagnostics: &Diagnostics,
) -> bool {
    candidate.test_owner.is_some()
        && module.declarations.iter().any(|other| {
            other.kind.takes_candidate(candidate.kind)
                && other.test_owner == candidate.test_owner
                && other.name == candidate.name
                && diagnostics.as_slice().iter().any(|diagnostic| {
                    diagnostic.primary == other.at
                        && diagnostic.code.as_str() == codes::NAME_DUPLICATE
                })
        })
}

/// GEN-6b.5: a candidate must satisfy the public requirement wherever
/// its declared parameters already decide the answer.
fn violates_requirement(
    program: &Program,
    operator: OperatorRef,
    public: &Signature,
    arguments: &[Argument],
    constants: &Constants,
) -> bool {
    let owner = (operator.module, operator.declaration);
    let declared = &program.modules[owner.0].declarations[owner.1];
    declared
        .written_condition(program)
        .is_some_and(|condition| {
            in_scope(program, owner, public, arguments, constants, |scope| {
                declared_condition(scope, owner, arguments, &condition)
            }) == Some(false)
        })
}

/// Read in the scope of the declaration `owner`, `arguments` given to its
/// generic parameters.
fn in_scope<T>(
    program: &Program,
    owner: (usize, usize),
    signature: &Signature,
    arguments: &[Argument],
    constants: &Constants,
    read: impl FnOnce(&Scope<'_>) -> T,
) -> T {
    let bindings: Vec<_> = signature
        .generics
        .iter()
        .map(|generic| generic.at)
        .zip(arguments)
        .collect();
    let parameter = |at| {
        let generic = signature.generics.iter().find(|generic| generic.at == at)?;
        match &generic.kind {
            GenericKind::Value(ty) => Some(substitute_within(ty, &bindings)),
            _ => None,
        }
    };
    read(&Scope {
        program,
        file: program.modules[owner.0].declarations[owner.1].at.file,
        parameter: &parameter,
        arguments: &bindings,
        type_packs: &[],
        constants,
    })
}

/// GEN-37, GEN-38: why no read selects a candidate of the core operator
/// `name` whose first parameter is a `first`, with the code and the rule
/// that reject it: the type's members or its brackets are the language's
/// own, or those of the T of a `T?` or a `result<T, E>` are, any number of
/// them deep (GEN-19e). An `atomic<T>` is read as its T is (GEN-19,
/// condition 6; GEN-19d, condition 1). `None` for any other type, a type
/// parameter alone among them, and for any other operator.
fn language_read(name: &str, first: &Type) -> Option<(&'static str, &'static str, String)> {
    let mut read = owner_shape(first);
    if name == "slice" {
        // A slice reads an atomic only directly around its row, which
        // `is_row` sees through.
        read = first;
        while let Type::Nullable(inner) | Type::Result { value: inner, .. } = read {
            read = inner;
        }
    }
    match name {
        "getattr_" | "setattr_" if language_members(read) => Some((
            codes::IMPL_MEMBER,
            "GEN-37",
            format!(
                "no read selects a member candidate for `{first}`: the members of \
                 `{read}` are the language's own"
            ),
        )),
        "getitem_" | "setitem_" if index_collection(read) => Some((
            codes::IMPL_INDEX,
            "GEN-38",
            format!(
                "no read selects an index candidate for `{first}`: the brackets of \
                 `{read}` are the language's own"
            ),
        )),
        // GEN-19f, condition 2.
        "slice" if is_row(read) => Some((
            codes::IMPL_INDEX,
            "GEN-38",
            format!(
                "no slice selects a candidate for `{first}`: the slices of `{read}` are \
                 core's own"
            ),
        )),
        _ => None,
    }
}

/// GEN-19 condition 6, GEN-19c condition 5: a struct, an `error`, a native
/// type, a `bytes` (TYPE-24) and the six types with date or clock properties
/// (TYPE-2) have the members the language gives them and no other.
fn language_members(ty: &Type) -> bool {
    match ty {
        Type::Error
        | Type::Named {
            kind: NamedKind::Struct | NamedKind::Native,
            ..
        } => true,
        Type::Scalar(scalar) => super::places::scalar_has_members(*scalar),
        _ => false,
    }
}

/// GEN-6 and FN-15: a candidate preserves const. Only the candidate
/// can mark a parameter var, so a public var has its own declaration error.
fn missing_modifier(public: &Signature, candidate: &Signature) -> Option<Diagnostic> {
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
            // GEN-23: point to the candidate and relate the public parameter.
            Some(
                error(
                    Category::Operator,
                    codes::IMPL_PARAMETER,
                    given.at,
                    format!("parameter `{}` must keep the operator's {mode}", given.name),
                    "GEN-6",
                )
                .with_related(parameter.at, "the operator's parameter"),
            )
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
