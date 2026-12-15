//! Compare the list and set readings an operator's admitted candidates
//! supply to the same written sequence (EXPR-9, GEN-5, WRITE-7).

use super::{AdmissionOptions, Candidate, Given, Place, Typer, Wanted, not_null, parameter_type};
use crate::body::{
    Term,
    terms::{Aggregate, CollectionMode, Literal},
};
use crate::hir::TypePackArgument;
use crate::program::{OperatorRef, Program};
use crate::types::{Signature, Type};
use crate::values::requirements::each_member_sets;
use crate::values::results::tagged_side;
use crate::values::selection::Specific;
use crate::values::{SourceUse, Written};
use crate::{codes, warning};
use hgl_diagnostics::Category;

/// Only the argument's result and its elements take the expected reading.
/// Calls, statements and conditions establish their own operand contexts.
pub(in crate::values) fn contains_sequence(node: Written<'_>) -> bool {
    let node = node.ungrouped();
    match node.aggregate() {
        Some(Aggregate::Sequence) if !node.entries().any(Written::pair) => !node
            .entries()
            .any(|entry| matches!(entry.term(), Term::Atom(Literal::Absent))),
        Some(_) => node.entries().any(contains_sequence),
        None => {
            node.tagged_payload()
                .is_some_and(|(_, payload)| contains_sequence(payload))
                || node.contextual_values().any(contains_sequence)
        }
    }
}

/// Include a set supplied by a sibling or requested result when a candidate
/// has an unconstrained input parameter, or by the membership a candidate's
/// `requires` states for a pack's members (GEN-17).
pub(super) fn may_compete(
    program: &Program,
    candidates: &[Candidate],
    given: &[Given],
    wanted: &Wanted,
) -> bool {
    let contains_set = |ty: &Type| ty.any_part(&|part| matches!(part, Type::Set(_)), &|_| false);
    candidates.len() > 1
        && given
            .iter()
            .any(|arg| arg.by_place && arg.operand(program).is_some_and(contains_sequence))
        && (candidates.iter().any(|(_, _, signature)| {
            signature
                .parameters
                .iter()
                .any(|parameter| contains_set(&parameter.ty))
        }) || given.iter().any(|arg| contains_set(arg.ty()))
            || wanted.place.is_some_and(contains_set)
            || candidates.iter().any(|&(module, declaration, _)| {
                let candidate = &program.modules[module].declarations[declaration];
                each_member_sets(program, module, candidate)
                    .iter()
                    .any(|set| set.types.iter().any(contains_set))
            }))
}

/// The type a candidate supplies to an actual sequence at its source
/// location. Pair entries and trace holes do not have the list/set choice.
struct Reading {
    source: SourceUse,
    ty: Type,
}

impl Reading {
    fn set(&self) -> bool {
        matches!(self.ty, Type::Set(_))
    }
}

/// The declarations to try, optionally within one selected combination of
/// sequence readings. Numeric precision is settled by all type fits within it.
#[derive(Clone, Copy)]
pub(super) struct CandidateGroup<'g, 's> {
    pub(super) candidates: &'g [Candidate<'s>],
    required: &'g [Reading],
}

impl<'g, 's> CandidateGroup<'g, 's> {
    /// An ordinary call or an independent trial for one declaration.
    pub(super) fn all(candidates: &'g [Candidate<'s>]) -> Self {
        Self {
            candidates,
            required: &[],
        }
    }

    /// A reflected callback trial retains the enclosing call's reading.
    pub(super) fn for_candidate<'t>(
        &'t self,
        candidate: &'t Candidate<'s>,
    ) -> CandidateGroup<'t, 's> {
        CandidateGroup {
            candidates: std::slice::from_ref(candidate),
            required: self.required,
        }
    }

    /// Test the instantiated slots, including a generic supplied by a sibling,
    /// before this arrangement can count as a type fit (GEN-5).
    pub(super) fn fits_reading(
        &self,
        program: &Program,
        given: &[Given],
        bound: &[Place],
        signature: &Signature,
        packs: &[TypePackArgument],
    ) -> bool {
        self.required.is_empty()
            || compare(
                self.required,
                &readings(program, given, bound, signature, packs),
            ) == Specific::Same
    }
}

fn readings(
    program: &Program,
    given: &[Given],
    bound: &[Place],
    signature: &Signature,
    packs: &[TypePackArgument],
) -> Vec<Reading> {
    let mut result = Vec::new();
    for (arg, &place) in given.iter().zip(bound) {
        if arg.by_place
            && let Some(ty) = parameter_type(signature, packs, place)
            && let Some(node) = arg.operand(program)
        {
            collect(node, ty, &mut result);
        }
    }
    result
}

fn collect(node: Written<'_>, ty: &Type, out: &mut Vec<Reading>) {
    let node = node.ungrouped();
    let ty = not_null(Some(ty)).unwrap_or(ty);
    match (node.aggregate(), ty) {
        (Some(Aggregate::Sequence), Type::List { element, .. } | Type::Set(element)) => {
            if node
                .entries()
                .any(|entry| matches!(entry.term(), Term::Atom(Literal::Absent)))
            {
                return;
            }
            // EXPR-9: a colon entry fixes the outer choice, but its parts can compete.
            if !node.entries().any(Written::pair) {
                out.push(Reading {
                    source: node.retain(),
                    ty: ty.clone(),
                });
            }
            for entry in node.entries() {
                collect(entry, element, out);
            }
        }
        (Some(Aggregate::Braces), Type::Set(element)) if !node.keyed() => {
            for entry in node.entries() {
                collect(entry, element, out);
            }
        }
        (Some(Aggregate::Sequence | Aggregate::Braces), Type::Dict { key, value }) => {
            for pair in node.entries().filter(|e| e.pair()) {
                for (part, ty) in pair.entries().zip([key.as_ref(), value.as_ref()]) {
                    collect(part, ty, out);
                }
            }
        }
        (Some(Aggregate::Product), Type::Tuple(elements)) => {
            for (entry, ty) in node.entries().zip(elements) {
                collect(entry, ty, out);
            }
        }
        (None, _) => {
            if let Type::Result { value, error } = ty
                && let Some((success, payload)) = node.tagged_payload()
            {
                collect(payload, tagged_side(success, value, error).0, out);
            }
            let expected = if let Term::Iterate {
                collect: CollectionMode::List,
                ..
            } = node.term()
            {
                let Type::List { element, .. } = ty else {
                    return;
                };
                element.as_ref()
            } else {
                ty
            };
            for part in node.contextual_values() {
                collect(part, expected, out);
            }
        }
        _ => {}
    }
}

/// GEN-8: a public collection pattern determines the list/set reading at
/// its literal sites. The candidate can still take a more precise extent.
pub(super) fn compatible(
    program: &Program,
    given: &Given,
    public: &Type,
    candidate: &Type,
) -> bool {
    let Some(node) = given.operand(program) else {
        return true;
    };
    let mut required = Vec::new();
    let mut supplied = Vec::new();
    collect(node, public, &mut required);
    collect(node, candidate, &mut supplied);
    compare(&required, &supplied) == Specific::Same
}

/// A list reading is preferred to a set at the same site. Opposing
/// preferences at different sites give neither candidate precedence.
fn compare(left: &[Reading], right: &[Reading]) -> Specific {
    left.iter().fold(Specific::Same, |order, a| {
        if !right
            .iter()
            .any(|b| b.source.site() == a.source.site() && b.set() != a.set())
        {
            return order;
        }
        order.and(if a.set() {
            Specific::Less
        } else {
            Specific::More
        })
    })
}

impl<'a> Typer<'a> {
    /// Obtain the independently admitted interpretations before the ordinary
    /// precision and specificity rules choose among candidates of one reading.
    pub(super) fn sequence_candidates(
        &mut self,
        operator: OperatorRef,
        candidates: &[Candidate<'a>],
        given: &[Given],
        wanted: &Wanted,
        options: AdmissionOptions<'_>,
    ) -> Option<super::Selection<'a>> {
        let mut viable = Vec::new();
        let mut unknown = false;
        for candidate in candidates {
            let ((choices, pending), _) = self.admit_reading(
                operator,
                CandidateGroup::all(std::slice::from_ref(candidate)),
                given,
                wanted,
                options,
            );
            unknown |= pending;
            for chosen in choices {
                let interpretation = readings(
                    self.env.program,
                    given,
                    &chosen.bound,
                    &chosen.taken,
                    &chosen.type_packs,
                );
                viable.push((chosen, interpretation));
            }
        }
        let differs = viable.iter().enumerate().any(|(i, (_, reading))| {
            viable[..i]
                .iter()
                .any(|(_, other)| compare(reading, other) != Specific::Same)
        });
        if !differs && (unknown || viable.len() == candidates.len()) {
            return None;
        }
        // ERR-15: candidates taking fewer result payloads rank before any
        // GEN-5 preference. Count the actual reads of each admitted trial.
        let fewest = viable.iter().map(|(chosen, _)| chosen.result_reads).min()?;
        let mut excluded = Vec::new();
        viable.retain(|(chosen, _)| {
            if !differs || chosen.result_reads == fewest {
                return true;
            }
            excluded.push((chosen.module, chosen.declaration));
            false
        });
        let dominated = viable
            .iter()
            .filter(|(_, lower)| {
                viable
                    .iter()
                    .any(|(_, higher)| compare(higher, lower) == Specific::More)
            })
            .map(|(chosen, _)| (chosen.module, chosen.declaration));
        excluded.extend(dominated);
        let admitted_sets: Vec<_> = viable
            .iter()
            .flat_map(|(_, literal)| literal.iter())
            .filter(|r| r.set())
            .map(|r| (r.source.site(), r.ty.clone()))
            .collect();
        viable.retain(|(chosen, _)| !excluded.contains(&(chosen.module, chosen.declaration)));
        // Distinct surviving combinations are ambiguous even if ordinary
        // numeric precision or signature specificity would break the tie.
        let crossed = viable.iter().enumerate().any(|(i, (_, reading))| {
            viable[..i]
                .iter()
                .any(|(_, other)| compare(reading, other) == Specific::Neither)
        });
        if crossed {
            let choices = viable.into_iter().map(|(chosen, _)| chosen).collect();
            return Some(((choices, unknown), Default::default()));
        }
        // A declaration whose condition failed still settles numeric precision
        // when its parameter and result types fit the preferred reading.
        let required: Vec<_> = viable
            .into_iter()
            .flat_map(|(_, readings)| readings)
            .collect();
        if required.is_empty() {
            return None;
        }
        let candidates: Vec<_> = candidates
            .iter()
            .copied()
            .filter(|(m, d, _)| !excluded.contains(&(*m, *d)))
            .collect();
        let group = CandidateGroup {
            candidates: &candidates,
            required: &required,
        };
        let ((mut selected, pending), diagnostics) =
            self.admit_reading(operator, group, given, wanted, options);
        if let [chosen] = selected.as_mut_slice()
            && !pending
            && !crate::resolve::suppresses_warning(
                // TYPE-18: the query's owner can be a test without a declaration.
                self.env.tree().owner(self.env.read_root().owner),
                codes::OPERATOR_SEQUENCE_READING,
            )
        {
            for reading in readings(
                self.env.program,
                given,
                &chosen.bound,
                &chosen.taken,
                &chosen.type_packs,
            )
            .into_iter()
            .filter(|r| !r.set())
            {
                let site = reading.source.site();
                if let Some((_, set)) = admitted_sets.iter().find(|(other, _)| *other == site) {
                    let at = reading.source.at();
                    let literal = self
                        .carried_site(Some(site))
                        .and_then(|outer| self.env.program.at_site(outer))
                        .map(Written::text)
                        .unwrap_or_default();
                    chosen.sequence_warnings.push(warning(
                        Category::Operator, codes::OPERATOR_SEQUENCE_READING, at,
                        format!("this sequence is read as a list (`{}`) and a set reading also fits", reading.ty),
                        "GEN-5",
                    ).with_note(format!("to select the set, bind `let members: {set} = {literal}` and pass `members`")));
                }
            }
        }
        Some(((selected, pending), diagnostics))
    }
}
