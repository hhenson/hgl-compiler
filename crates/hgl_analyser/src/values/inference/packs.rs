//! Which generic parameters a type pack with evidence can bind through the
//! `requires` (GEN-3, GEN-10b). Part of generic inference ([`super`]).

use super::mentions;
use crate::body::terms::{CollectionMode, Predicate, Term};
use crate::program::{Binding, Declaration, Program};
use crate::values::SourceUse;
use crate::values::operands::{DeclarationOperands, SourceOperands};
use hgl_diagnostics::Location;

/// GEN-3, GEN-10b: follow only positive bindings from a pack with
/// evidence. Each equality can supply a single missing parameter.
/// The actual witness is still chosen by `quantifiers::bind`.
pub(super) fn pack_bindings(
    program: &Program,
    declaration: &Declaration,
    unfound: &[Location],
    evidence: &[Location],
) -> Vec<Location> {
    if evidence.is_empty() {
        return Vec::new();
    }
    let Some(condition) = declaration.written_condition(program) else {
        return evidence.to_vec();
    };
    let mut conjuncts = Vec::new();
    super::super::quantifiers::positive(&condition, &mut conjuncts);
    let mut reachable = evidence.to_vec();
    loop {
        let before = reachable.len();
        for term in &conjuncts {
            let any = term.quantifier() == Some(CollectionMode::Any);
            let relation = if any {
                let Some((callee, pack)) = term
                    .iteration_domain()
                    .and_then(super::super::requirements::pack_view)
                else {
                    continue;
                };
                if program.binding_of(callee.owner, callee.used).is_some()
                    || !matches!(program.binding_of(pack.owner, pack.used),
                    Some(Binding::Local { at, .. }) if evidence.contains(at))
                {
                    continue;
                }
                let Some(body) = term.iteration_body() else {
                    continue;
                };
                body.condition_term()
            } else {
                term.condition_term()
            };
            let Some((left, right)) = relation.predicate_pair() else {
                continue;
            };
            // GEN-3c.3: value operands have no written type. A value
            // equality can connect two existential patterns, and one of
            // its sides can be computed: `M == N + 1`.
            let value = |operand: &SourceUse| {
                !any && program.written_of(operand.owner, operand.used).is_none()
            };
            let names_value = |operand: &SourceUse| {
                value(operand) && matches!(operand.ungrouped().term(), Term::Ref(_))
            };
            let computed = |operand: &SourceUse, other: &SourceUse| {
                value(operand) && !names_value(operand) && names_value(other)
            };
            let left_computed = computed(&left, &right);
            let right_computed = computed(&right, &left);
            // The computed side is evaluated, and never solved for a
            // parameter it reads: `M == N + 1` does not supply N.
            let computed_from: Vec<Location> = [(&left, left_computed), (&right, right_computed)]
                .into_iter()
                .filter(|(_, computed)| *computed)
                .flat_map(|(operand, _)| operand.generic_reads(program))
                .collect();
            let reads_operand = |operand: &SourceUse, computed: bool, locations: &[Location]| {
                if let Some(written) = program.written_of(operand.owner, operand.used) {
                    mentions(&written.ty, locations)
                } else {
                    (computed || names_value(operand))
                        && operand
                            .generic_reads(program)
                            .any(|at| locations.contains(&at))
                }
            };
            let alternatives = match relation.predicate() {
                Some(Predicate::Equal) => vec![right],
                // GEN-10b: only the alternatives can bind. The subject
                // has to be known before membership can be tested.
                Some(Predicate::Membership)
                    if any
                        && right.constraint_set()
                        && !unfound.iter().any(|at| {
                            !reachable.contains(at) && reads_operand(&left, false, &[*at])
                        }) =>
                {
                    right.parts().collect()
                }
                _ => continue,
            };
            for right in alternatives {
                let reads = |locations: &[Location]| {
                    reads_operand(&left, left_computed, locations)
                        || reads_operand(&right, right_computed, locations)
                };
                if !any && !reads(&reachable) {
                    continue;
                }
                let mut missing = unfound
                    .iter()
                    .copied()
                    .filter(|at| !reachable.contains(at) && reads(&[*at]));
                if let Some(at) = missing.next()
                    && missing.next().is_none()
                    && !computed_from.contains(&at)
                {
                    reachable.push(at);
                }
            }
        }
        if reachable.len() == before {
            return reachable;
        }
    }
}
