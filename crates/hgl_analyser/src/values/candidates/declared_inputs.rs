//! Whether a candidate takes each parameter as the type its operator gives it
//! (GEN-6b). Part of [`super`]; the signature pass asks before bodies are typed.

use super::success::{captured_types, captured_weight};
use super::*;
use crate::declared::{result_types_differ, same_type, substitute_with_packs};
use crate::types::{FunctionType, Parameter};
use crate::values::unification::tuple_pack_bindings;

/// The most sets of bindings that are tried for one candidate. Only a generic
/// parameter that several inputs read differently has more than one choice.
const READINGS: usize = 64;

/// How a candidate's parameters differ from its operator's.
pub(in crate::values) enum InputMismatch<'a> {
    /// The candidate has no parameter in this one's place.
    Missing(&'a Parameter),
    /// The candidate writes another type than the operator gives.
    Type {
        parameter: &'a Parameter,
        given: &'a Parameter,
        /// Boxed, as a `Type` is much larger than the references beside it.
        expected: Box<Type>,
    },
}

/// GEN-6b.1: the first parameter that `candidate` does not take as `public`
/// gives it, the operator's generic parameters bound to what the candidate is
/// for. `equated` are the candidate's generic parameters that its `requires`
/// makes equal to something: they are no type of their own.
pub(in crate::values) fn input_mismatch<'a>(
    public: &'a Signature,
    candidate: &'a Signature,
    role: Role,
    equated: &[Location],
) -> Option<InputMismatch<'a>> {
    let mut inputs = Vec::new();
    for (parameter, slot) in public
        .parameters
        .iter()
        .zip(public.candidate_parameters(candidate))
    {
        let Some(slot) = slot else {
            // FN-18: `impl.configuration` reports a configuration left out.
            if parameter.configuration {
                continue;
            }
            return Some(InputMismatch::Missing(parameter));
        };
        let given = &candidate.parameters[slot];
        // GEN-22 reports a fixed parameter in a pack's place, and TYPE-12 a
        // `signal` that is no temporal input. A type pack is a sequence, of
        // which the candidate's own pack can be any part (GEN-10).
        if parameter.pack.is_some() && parameter.pack != given.pack
            || matches!(given.ty, Type::Signal) && (role == Role::Value || given.configuration)
            || type_pack(parameter, &public.generics).is_some()
        {
            continue;
        }
        inputs.push((parameter, given));
    }
    // A generic parameter of the candidate is a type of its own. So is a size
    // of the operator that no input decides, as a list without one leaves it.
    let own: Vec<_> = candidate
        .generics
        .iter()
        .map(|generic| generic.at)
        .filter(|at| !equated.contains(at))
        .chain(
            public
                .generics
                .iter()
                .filter(|generic| matches!(generic.kind, GenericKind::Value(_)))
                .map(|generic| generic.at),
        )
        .collect();
    let mut first = None;
    for bindings in readings(public, &inputs) {
        let problem = check(public, candidate, &inputs, bindings, &own)?;
        first.get_or_insert(problem);
    }
    first
}

/// The sets of bindings that the inputs give the operator's generic
/// parameters. Inputs can read one parameter differently and still agree:
/// a `T` and a `T?` that are both `i64?` read `i64?` and `i64` (TYPE-14).
fn readings(public: &Signature, inputs: &[(&Parameter, &Parameter)]) -> Vec<Vec<Option<Argument>>> {
    let mut choices: Vec<Vec<Argument>> = vec![Vec::new(); public.generics.len()];
    // GEN-6b.4: an `any` can stand for whatever type the other inputs bind,
    // so it is read last.
    let (boxed, typed): (Vec<_>, Vec<_>) =
        inputs.iter().partition(|(_, given)| takes_any(&given.ty));
    for (parameter, given) in typed.into_iter().chain(boxed) {
        let mut reading = vec![None; public.generics.len()];
        infer(&parameter.ty, &given.ty, &public.generics, &mut reading);
        for (known, next) in choices.iter_mut().zip(reading) {
            if let Some(next) = next
                && !known.contains(&next)
            {
                known.push(next);
            }
        }
    }
    let mut sets = vec![Vec::new()];
    for known in choices {
        let options: Vec<_> = if known.is_empty() {
            vec![None]
        } else {
            known.into_iter().map(Some).collect()
        };
        // The first set keeps the first reading of each parameter.
        sets = sets
            .iter()
            .flat_map(|set: &Vec<Option<Argument>>| {
                options.iter().map(move |option| {
                    let mut next = set.clone();
                    next.push(option.clone());
                    next
                })
            })
            .take(READINGS)
            .collect();
    }
    sets
}

/// The first input that does not have its operator's type under `bindings`.
fn check<'a>(
    public: &Signature,
    candidate: &Signature,
    inputs: &[(&'a Parameter, &'a Parameter)],
    mut bindings: Vec<Option<Argument>>,
    own: &[Location],
) -> Option<InputMismatch<'a>> {
    let captured = tuple_pack_bindings(&public.generics, &mut bindings, &candidate.generics);
    let bound: Vec<_> = public
        .generics
        .iter()
        .zip(&bindings)
        .filter_map(|(generic, argument)| Some((generic.at, argument.as_ref()?)))
        .collect();
    let packs: Vec<_> = public
        .generics
        .iter()
        .filter(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
        .map(|generic| generic.at)
        .collect();
    inputs.iter().find_map(|&(parameter, given)| {
        let expected = substitute_with_packs(
            &parameter.ty,
            &bound,
            // GEN-17: a member of a reflected pack is any type here.
            &|_, _: &str, _: &Constant| Some(Type::Unknown),
            &|at| captured_types(public, &captured, at),
            captured_weight(&captured),
        );
        let fits = parameter.pack == given.pack
            && (takes(&expected, &given.ty, own)
                // A pack that no tuple of the candidate captures stays open.
                || !matches!(expected, Type::Function(_)) && mentions(&expected, &packs));
        (!fits).then_some(InputMismatch::Type {
            parameter,
            given,
            expected: Box::new(expected),
        })
    })
}

/// Whether `ty` is an `any` or an `any?`.
fn takes_any(ty: &Type) -> bool {
    matches!(not_null(Some(ty)), Some(Type::Scalar(Scalar::Any)))
}

/// GEN-6b.4: a parameter declared nullable may be taken as required, and one
/// of any type as `any`. No other type is the operator's.
fn takes(expected: &Type, given: &Type, own: &[Location]) -> bool {
    match (expected, given) {
        // An `any?` takes whatever an `any` does, and a null beside.
        _ if takes_any(given) => true,
        (Type::Nullable(inner), given) if !matches!(given, Type::Nullable(_)) => {
            same(inner, given, own) || same(expected, given, own)
        }
        _ => same(expected, given, own),
    }
}

/// Whether two types are one, as far as both are known.
fn same(expected: &Type, given: &Type, own: &[Location]) -> bool {
    match (expected, given) {
        (Type::Function(expected), Type::Function(given)) => same_function(expected, given, own),
        // `same_type` compares list extents (TYPE-10), and the other tells a
        // generic parameter in `own` from every other type.
        _ => {
            same_type(expected, given) != Some(false) && !result_types_differ(expected, given, own)
        }
    }
}

/// FN-17: the inputs and the result of a function type. Its `const` is a
/// modifier, which GEN-6c compares.
fn same_function(expected: &FunctionType, given: &FunctionType, own: &[Location]) -> bool {
    let (wanted, written) = (
        expected.ordinary_parameters().count(),
        given.ordinary_parameters().count(),
    );
    // GEN-17: a reflected pack stands for the inputs after the fixed ones.
    let inputs = if expected.named_pack.is_some() {
        wanted <= written
    } else {
        wanted == written && given.named_pack.is_none()
    };
    inputs
        && expected
            .ordinary_parameters()
            .zip(given.ordinary_parameters())
            .all(|(expected, given)| same(expected.ty(), given.ty(), own))
        && match (&expected.result, &given.result) {
            (Some(expected), Some(given)) => same(expected, given, own),
            // GEN-6d.2: a result parameter that admits none.
            (Some(_), None) => expected.result_admits_none,
            (None, None) => true,
            (None, Some(_)) => false,
        }
}
