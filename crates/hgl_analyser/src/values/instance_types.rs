//! What each instance judges of the types its body writes, beside their
//! sizes ([`super::sizes`]), their keys and their deltas (`key_types`,
//! `type_values`): a type parameter bound to `signal` (GEN-7 I11) and a
//! type pack spread in a struct application (I10). Part of the typing
//! pass ([`super`]); the instance walk (`values/requirements/instances`)
//! asks for the reports and moves each to the call that makes the
//! instance (GEN-7p).
//!
//! What a body does with a `signal` in its expressions, an entry of a
//! tuple or `delta_value` of it, is judged by reading the body again
//! ([`Need::Signal`](crate::obligations::Need::Signal)).

use hgl_diagnostics::{Category, Diagnostics, Location};

use crate::body::Slot;
use crate::program::Program;
use crate::signals::is_signal;
use crate::types::{Argument, Detail, GenericKind, NamedKind, Signature, Type};
use crate::{codes, error};

/// Declarations whose body spreads a type pack in a struct application:
/// each instance counts what the pack holds (GEN-7 I10). Fed to the
/// instance walk.
pub(crate) fn instance_declarations(program: &Program) -> Vec<(usize, usize)> {
    let mut declarations = Vec::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for declaration in 0..unit.declarations.len() {
            let Some(Detail::Callable(signature)) = unit.details.get(declaration) else {
                continue;
            };
            let packs = type_packs(signature);
            if packs.is_empty() {
                continue;
            }
            let mut found = Vec::new();
            for (_, ty) in body_types(program, (module, declaration)) {
                spread_applications(ty, &packs, &mut found);
            }
            if !found.is_empty() {
                declarations.push((module, declaration));
            }
        }
    }
    declarations
}

/// Reports the first type written in the body of `callee` that is none in
/// the instance `given` makes (ERR-9: one fault rejects the instance).
/// `project` puts the instance's types and packs in place.
pub(crate) fn instance_types(
    program: &Program,
    callee: (usize, usize),
    given: &[Argument],
    project: impl Fn(&Type) -> Option<Type>,
    diagnostics: &mut Diagnostics,
) {
    let Some(Detail::Callable(signature)) = program.modules[callee.0].details.get(callee.1) else {
        return;
    };
    let own = signature.generics.iter().map(|generic| generic.at);
    let given: Vec<_> = own.zip(given).collect();
    let packs = type_packs(signature);
    let types = body_types(program, callee);
    written_types(program, types, (&given, &packs), project, diagnostics);
}

/// [`instance_types`] of `types`, each where it is written: `given` is what
/// the instance gives each generic parameter, by where it is declared, and
/// `packs` where each type pack is. A branch that a test of a type selects has
/// its own types judged so (GEN-7j).
pub(super) fn written_types<'t>(
    program: &Program,
    types: impl Iterator<Item = (Location, &'t Type)>,
    (given, packs): (&[(Location, &Argument)], &[Location]),
    project: impl Fn(&Type) -> Option<Type>,
    diagnostics: &mut Diagnostics,
) {
    let signals: Vec<Location> = given
        .iter()
        .filter(|(_, argument)| matches!(argument, Argument::Type(ty) if is_signal(ty)))
        .map(|(at, _)| *at)
        .collect();
    for (at, ty) in types {
        // I11: "a type the body writes with the parameter that is none
        // for a `signal`, `tuple<T, f64>`, `Box<T>` or a local's `T`".
        if !signals.is_empty()
            && ty.any_part(
                &|part| matches!(part, Type::Parameter { at, .. } if signals.contains(at)),
                &|_| false,
            )
        {
            diagnostics.emit(
                error(
                    Category::Type,
                    codes::SIGNAL_POSITION,
                    at,
                    format!("this instance gives `{ty}` a `signal`, which is the whole type of an input, and nothing else"),
                    "TYPE-12",
                )
                .with_note("it is not a result, a field, or a part of another type"),
            );
            return;
        }
        // I10: "The expansion stands for as many arguments as its pack
        // holds in the instance".
        let mut applications = Vec::new();
        spread_applications(ty, packs, &mut applications);
        for application in applications {
            if let Some(projected) = project(application)
                && let Some((name, problem)) = miscounted(program, &projected)
            {
                diagnostics.emit(
                    error(
                        Category::Type,
                        codes::GENERIC_ARGUMENT_COUNT,
                        at,
                        format!("`{application}` is `{projected}` in this instance: {problem}"),
                        "GEN-10",
                    )
                    .with_related(name, "declared here"),
                );
                return;
            }
        }
    }
}

/// The types written in the body of a declaration, each where it is
/// written: its annotations, then the generic arguments of its calls.
fn body_types(
    program: &Program,
    (module, declaration): (usize, usize),
) -> impl Iterator<Item = (Location, &Type)> {
    let owner = program.modules[module].declarations[declaration].typing_owner();
    program
        .body_tree
        .owner(owner)
        .root(Slot::Body)
        .into_iter()
        .flat_map(move |root| program.types_in(owner, root))
}

/// Where each type pack of `signature` is declared.
fn type_packs(signature: &Signature) -> Vec<Location> {
    signature
        .generics
        .iter()
        .filter(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
        .map(|generic| generic.at)
        .collect()
}

/// Every struct application in `ty` with an expansion of a type pack
/// among its own arguments, at any depth. `...Ts` is held as the pack's
/// parameter itself ([`Type::Expansion`]).
fn spread_applications<'t>(ty: &'t Type, packs: &[Location], found: &mut Vec<&'t Type>) {
    if let Type::Named {
        arguments,
        kind: NamedKind::Struct,
        ..
    } = ty
        && arguments.iter().any(|argument| spreads(argument, packs))
    {
        found.push(ty);
    }
    for part in super::sizes::parts(ty) {
        spread_applications(part, packs, found);
    }
}

/// Whether an argument stands for as many as a type pack holds (GEN-10).
fn spreads(argument: &Argument, packs: &[Location]) -> bool {
    match argument {
        Argument::Type(Type::Expansion { .. }) => true,
        Argument::Type(Type::Parameter { at, .. }) => packs.contains(at),
        _ => false,
    }
}

/// Where the struct `application` names is declared and what is wrong
/// with how many arguments it gives, if it is wrong (GEN-2, GEN-10).
fn miscounted(program: &Program, application: &Type) -> Option<(Location, String)> {
    let Type::Named {
        module,
        declaration,
        arguments,
        ..
    } = application
    else {
        return None;
    };
    // A sequence a caller has still to supply is counted in its instance.
    if arguments.iter().any(|argument| {
        matches!(
            argument,
            Argument::Type(Type::Expansion { .. } | Type::Unknown)
        )
    }) {
        return None;
    }
    let Detail::Struct(read) = program.modules[*module].details.get(*declaration)? else {
        return None;
    };
    let given = arguments.len() as u64;
    let (mut fewest, mut most) = (0_u64, Some(0_u64));
    for generic in &read.generics {
        let (minimum, maximum) = match generic.kind {
            GenericKind::Pack { minimum, maximum } => (minimum, maximum),
            _ => (1, Some(1)),
        };
        fewest = fewest.saturating_add(minimum);
        most = most
            .zip(maximum)
            .and_then(|(most, more)| most.checked_add(more));
    }
    if given >= fewest && most.is_none_or(|most| given <= most) {
        return None;
    }
    let count = |count: u64| match count {
        1 => "1 argument".to_string(),
        count => format!("{count} arguments"),
    };
    let takes = match most {
        Some(most) if most == fewest => count(fewest),
        Some(most) => format!("from {fewest} to {most} arguments"),
        None => format!("at least {}", count(fewest)),
    };
    let declared = &program.modules[*module].declarations[*declaration];
    let verb = if given == 1 { "is" } else { "are" };
    Some((
        declared.at,
        format!(
            "`{}` takes {takes}, and {given} {verb} given",
            declared.name
        ),
    ))
}
