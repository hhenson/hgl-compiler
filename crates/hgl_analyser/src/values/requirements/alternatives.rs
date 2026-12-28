//! GEN-34: infer a type from positive memberships after the ordinary
//! call bindings and existential witnesses have had their turn.

use crate::body::terms::{CollectionMode, Predicate};
use crate::declared::{names_parameter, same_type, substitute_within};
use crate::hir::TypePackArgument;
use crate::program::{Declaration, Program};
use crate::types::{Argument, GenericKind, GenericParameter, Type};
use crate::values::dependent_packs::PackTypes;
use crate::values::fit::whole;
use crate::values::inference::mentions;
use crate::values::operands::{DeclarationOperands, SourceOperands};
use crate::values::quantifiers::{read_membership, trial_packs, view_elements_with_completeness};
use crate::values::requirements::RequirementSource;
use crate::values::selection::{Specific, alternative_specificity};
use crate::values::unification::infer;
use crate::values::{SourceUse, Typer};
use hgl_diagnostics::Location;

/// Settle one slot, then let equalities use that type before looking again.
pub(super) fn bind(
    typer: &Typer<'_>,
    declaration: &Declaration,
    condition: &SourceUse,
    generics: &[GenericParameter],
    packs: &[TypePackArgument],
    held: &[Location],
    found: &mut [Option<Argument>],
) -> bool {
    let readings = memberships(
        typer.env.program,
        declaration,
        condition,
        generics,
        packs,
        found,
    );
    let fits = |trial: &mut [Option<Argument>]| {
        compatible(typer, declaration, condition, generics, packs, held, trial)
    };
    for (index, generic) in generics.iter().enumerate() {
        if !held.contains(&generic.at)
            && let Ok(ty) = best_alternative(index, &readings, generics, found, &fits)
        {
            found[index] = Some(Argument::Type(ty));
            return true;
        }
    }
    false
}

/// GEN-34 (proposed), condition 7: why the alternatives leave a generic
/// unresolved, where more than one fits and none is best: a note for the
/// report of the call.
pub(in crate::values) fn tied_alternatives(
    typer: &Typer<'_>,
    declaration: &Declaration,
    generics: &[GenericParameter],
    packs: &[TypePackArgument],
    found: &[Option<Argument>],
) -> Option<String> {
    let program = typer.env.program;
    let condition = declaration.written_condition(program)?;
    let fits = |trial: &mut [Option<Argument>]| {
        compatible(typer, declaration, &condition, generics, packs, &[], trial)
    };
    let memberships = memberships(program, declaration, &condition, generics, packs, found);
    (0..generics.len()).find_map(|index| {
        let tied = best_alternative(index, &memberships, generics, found, &fits).err()?;
        let mut names: Vec<String> = Vec::new();
        for alternative in tied {
            let name = format!("`{alternative}`");
            if !names.contains(&name) {
                names.push(name);
            }
        }
        (names.len() > 1).then(|| {
            format!(
                "the `requires` of `{}` gives alternatives for `{}`, and {} fit equally, so \
                 none supplies it (GEN-34)",
                declaration.name,
                generics[index].name,
                names.join(" and ")
            )
        })
    })
}

struct Reading {
    subject: Type,
    alternatives: Vec<Type>,
}

fn memberships(
    program: &Program,
    declaration: &Declaration,
    condition: &SourceUse,
    generics: &[GenericParameter],
    packs: &[TypePackArgument],
    found: &[Option<Argument>],
) -> Vec<Reading> {
    let mut terms = Vec::new();
    super::conjoined_terms(
        condition,
        &|part| {
            part.predicate() == Some(Predicate::Membership)
                || part.quantifier() == Some(CollectionMode::All)
        },
        &mut terms,
    );
    if terms.is_empty() {
        return Vec::new();
    }
    let types = PackTypes::new(generics, packs);
    let mut readings = Vec::new();
    let mut read = |term: &SourceUse, keys: &[(Location, &Argument)]| {
        if let Some(membership) = read_membership(program, term, generics, &types, keys, found) {
            readings.push(Reading {
                subject: membership.subject,
                alternatives: membership.alternatives.into_iter().flatten().collect(),
            });
        }
    };
    for term in terms {
        if term.relation() {
            read(&term, &[]);
        } else if let (Some(view), Some(body), Some(name)) = (
            term.iteration_domain(),
            term.iteration_body(),
            term.quantifier_name(),
        ) && let Some((elements, true)) =
            view_elements_with_completeness(program, view, &name.text, generics, packs, found)
        {
            let at = Location::new(declaration.at.file, name.span);
            for element in &elements {
                read(&body, &[(at, element)]);
            }
        }
    }
    readings
}

// GEN-34.5: infer sizes privately to check a match. Only the type escapes.
// A subsequent equality can then resolve a size independently.
fn matching(
    pattern: &Type,
    subject: &Type,
    generics: &[GenericParameter],
    mut trial: Vec<Option<Argument>>,
) -> Option<Vec<Option<Argument>>> {
    infer(pattern, subject, generics, &mut trial);
    let map: Vec<_> = generics
        .iter()
        .zip(&trial)
        .filter_map(|(g, a)| Some((g.at, a.as_ref()?)))
        .collect();
    let checked = substitute_within(pattern, &map);
    (same_type(&checked, subject) == Some(true)).then_some(trial)
}

/// GEN-34.3–4: a tentative type can unlock an equality or conflict
/// with a sibling that only tests the type. Reject only known failures.
fn compatible(
    typer: &Typer<'_>,
    declaration: &Declaration,
    condition: &SourceUse,
    generics: &[GenericParameter],
    packs: &[TypePackArgument],
    held: &[Location],
    trial: &mut [Option<Argument>],
) -> bool {
    typer.close_equalities(declaration, generics, packs, held, trial);
    let Some(target) = super::declaration_index(typer.env.program, declaration) else {
        return true;
    };
    let sequences = trial_packs(generics, packs, trial);
    typer.condition_holds_for_binding(target, condition, generics, &sequences, trial) != Some(false)
}

fn best_alternative<'m>(
    index: usize,
    memberships: &'m [Reading],
    generics: &[GenericParameter],
    found: &[Option<Argument>],
    fits: &impl Fn(&mut [Option<Argument>]) -> bool,
) -> Result<Type, Vec<&'m Type>> {
    if found[index].is_some()
        || !matches!(generics[index].kind, GenericKind::Plain | GenericKind::Type)
    {
        return Err(Vec::new());
    }
    let names = |ty: &Type| mentions(ty, &[generics[index].at]);
    let naming: Vec<_> = memberships
        .iter()
        .filter(|m| m.alternatives.iter().any(names))
        .collect();
    let mut solutions = Vec::new();
    for m in &naming {
        if !whole(&m.subject)
            || names_parameter(&m.subject)
            || generics
                .iter()
                .zip(found)
                .any(|(g, a)| a.is_none() && mentions(&m.subject, &[g.at]))
        {
            return Err(Vec::new());
        }
        for pattern in &m.alternatives {
            // Wait for a sibling type even when the bare alternative fits.
            if generics.iter().enumerate().any(|(i, g)| {
                i != index
                    && found[i].is_none()
                    && !matches!(g.kind, GenericKind::Value(_))
                    && mentions(pattern, &[g.at])
            }) {
                return Err(Vec::new());
            }
            if names(pattern)
                && let Some(trial) = matching(pattern, &m.subject, generics, found.to_vec())
                && let Some(Argument::Type(ty)) = &trial[index]
                && !solutions
                    .iter()
                    .any(|other| same_type(other, ty) == Some(true))
            {
                solutions.push(ty.clone());
            }
        }
    }
    let mut compatible = Vec::new();
    'solutions: for solution in solutions {
        let mut trial = found.to_vec();
        trial[index] = Some(Argument::Type(solution.clone()));
        if !fits(&mut trial) {
            continue;
        }
        let mut chosen = Vec::new();
        for m in &naming {
            let mut best: Option<&Type> = None;
            for pattern in &m.alternatives {
                if matching(pattern, &m.subject, generics, trial.clone()).is_some()
                    && best.is_none_or(|other| {
                        alternative_specificity(
                            (pattern, generics, &trial),
                            (other, generics, &trial),
                        ) == Specific::More
                    })
                {
                    best = Some(pattern);
                }
            }
            let Some(best) = best else {
                continue 'solutions;
            };
            chosen.push(best);
        }
        // GEN-34.5: a concrete winner can displace the alternative
        // that seeded this trial. Another winner must still supply it.
        let supplied = chosen.iter().zip(&naming).any(|(pattern, reading)| {
            if !names(pattern) {
                return false;
            }
            let mut evidence = trial.clone();
            evidence[index] = None;
            infer(pattern, &reading.subject, generics, &mut evidence);
            matches!(&evidence[index], Some(Argument::Type(ty)) if same_type(ty, &solution) == Some(true))
        });
        if supplied {
            compatible.push((solution, trial, chosen));
        }
    }
    let better = |(_, one, chosen): &(Type, Vec<_>, Vec<&Type>),
                  (_, two, others): &(Type, Vec<_>, Vec<&Type>)| {
        chosen
            .iter()
            .zip(others)
            .fold(Specific::Same, |order, (a, b)| {
                order.and(alternative_specificity(
                    (a, generics, one),
                    (b, generics, two),
                ))
            })
            == Specific::More
    };
    let best = (0..compatible.len()).find(|&one| {
        (0..compatible.len()).all(|two| one == two || better(&compatible[one], &compatible[two]))
    });
    if let Some(best) = best {
        return Ok(compatible.swap_remove(best).0);
    }
    let unbeaten = compatible
        .iter()
        .filter(|one| !compatible.iter().any(|two| better(two, one)));
    Err(unbeaten
        .flat_map(|(_, _, chosen)| chosen.iter().copied())
        .collect())
}
