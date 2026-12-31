//! Proposed GEN-34. Infer omitted types in the analyser from positive
//! memberships. GEN-10b's ordered existential witnesses are separate.

use super::*;
use crate::declared::{MemberTypes, substitute_within, types_may_meet};
use crate::values::inference::mentions;
use crate::values::selection::{Specific, alternative_specificity};
use crate::values::unification::same_argument;

/// One interpretation of one membership, or of one entry of an each.
struct Choice {
    pattern: Type,
    slot: usize,
    value: Argument,
}

fn membership(term: &SourceUse) -> Option<SourceUse> {
    let body = match term.quantifier() {
        Some(CollectionMode::All) => term.iteration_body()?.condition_term(),
        None => term.clone(),
        _ => return None,
    };
    (body.predicate() == Some(Predicate::Membership)).then_some(body)
}

/// GEN-34.7–8: show the written choices when inference cannot
/// establish one interpretation for every admitted caller type.
pub(in crate::values) fn unresolved_choices(
    program: &Program,
    declaration: &Declaration,
    missing: &[Location],
) -> Vec<String> {
    let mut terms = Vec::new();
    if let Some(condition) = declaration.written_condition(program) {
        crate::values::requirements::conjoined_terms(
            &condition,
            &|term| membership(term).is_some(),
            &mut terms,
        );
    }
    terms
        .iter()
        .filter_map(|term| {
            let (_, set) = membership(term)?.predicate_pair()?;
            if !set.constraint_set()
                || !set.parts().any(|part| {
                    program
                        .written_of(part.owner, part.used)
                        .is_some_and(|written| mentions(&written.ty, missing))
                })
            {
                return None;
            }
            Some(format!(
                "the alternatives `{}` do not determine a unique type for this call",
                set.text()
            ))
        })
        .collect()
}

impl Witnesses<'_, '_> {
    /// GEN-34.3–7. A sibling can exclude the preferred choice. Try
    /// connected choices together, then revisit newly known subjects.
    pub(super) fn settle_alternatives(
        &self,
        condition: &SourceUse,
        found: &mut [Option<Argument>],
        close: &dyn Fn(&mut [Option<Argument>]),
        refutes: &Refutes<'_>,
    ) {
        if !self.generics.iter().zip(&*found).any(|(g, value)| {
            value.is_none()
                && matches!(g.kind, GenericKind::Plain | GenericKind::Type)
                && !self.held.contains(&g.at)
        }) {
            return;
        }
        let _standalone = self
            .program
            .witness_paths
            .get()
            .is_none()
            .then(|| WitnessAllowance::enter(self.program));
        for group in self.connected(condition, &|i| found[i].is_none()) {
            if group.slots.is_empty() {
                continue;
            }
            loop {
                let mut choices = Vec::new();
                for term in &group.terms {
                    let Some(body) = membership(term) else {
                        continue;
                    };
                    if let Some(name) = term.quantifier_name() {
                        let Some(view) = term.iteration_domain() else {
                            continue;
                        };
                        let packs = trial_packs(self.generics, self.packs, found);
                        let Some((entries, true)) = view_elements_with_completeness(
                            self.program,
                            view,
                            &name.text,
                            self.generics,
                            &packs,
                            found,
                        ) else {
                            continue;
                        };
                        let at = Location::new(self.declaration.at.file, name.span);
                        for entry in &entries {
                            if let Some(options) = self.choices(&body, found, &[(at, entry)]) {
                                choices.push(options);
                            }
                        }
                    } else if let Some(options) = self.choices(&body, found, &[]) {
                        choices.push(options);
                    }
                }
                if choices.is_empty() {
                    break;
                }
                let Some(best) = self.best(&choices, found, close, &|trial| {
                    group.terms.iter().any(|term| refutes(term, trial))
                }) else {
                    break;
                };
                found.clone_from_slice(&best);
            }
        }
    }

    /// GEN-34.5,8. Discard impossible shapes before counting open types.
    /// Keep a caller's V symbolic even when its finite domain rules out a list.
    fn choices(
        &self,
        body: &SourceUse,
        found: &[Option<Argument>],
        keys: &[(Location, &Argument)],
    ) -> Option<Vec<Choice>> {
        let (subject, set) = body.predicate_pair()?;
        if !set.constraint_set() {
            return None;
        }
        let sequences = trial_packs(self.generics, self.packs, found);
        let packs = PackTypes::new(self.generics, &sequences);
        let mut map: Vec<_> = self
            .generics
            .iter()
            .zip(found)
            .filter(|(g, _)| !matches!(g.kind, GenericKind::Pack { .. }))
            .filter_map(|(g, v)| Some((g.at, v.as_ref()?)))
            .collect();
        map.extend_from_slice(keys);
        let read = |node: &SourceUse| {
            let ty = &self.program.written_of(node.owner, node.used)?.ty;
            crate::values::requirements::strip_null(packs.project(ty, &map).ok()?)
        };
        let subject = read(&subject)?;
        let open = || {
            self.generics
                .iter()
                .enumerate()
                .filter(|(i, _)| found[*i].is_none())
        };
        if !known_type(&subject) || open().any(|(_, g)| mentions(&subject, &[g.at])) {
            return None;
        }
        let shape = stated_shape(self.typer, &subject);
        let mut choices = Vec::new();
        let mut pending = Vec::new();
        for part in set.parts() {
            let Some(pattern) = read(&part) else { continue };
            let actual = if matches!(pattern, Type::Parameter { .. }) {
                &subject
            } else {
                shape.as_ref().unwrap_or(&subject)
            };
            let disjoint =
                |a: &Type, b: &Type| !types_may_meet(a, b, &|at| self.program.is_type_pack(at));
            if disjoint(actual, &pattern) {
                continue;
            }
            let mut slots = open().filter(|(_, g)| {
                !matches!(g.kind, GenericKind::Value(_)) && mentions(&pattern, &[g.at])
            });
            let Some((slot, generic)) = slots.next() else {
                continue;
            };
            let blocked = slots.next().is_some()
                || self.held.contains(&generic.at)
                || matches!(generic.kind, GenericKind::Pack { .. });
            let mut trial = found.to_vec();
            infer(&pattern, actual, self.generics, &mut trial);
            // A size may be inferred privately to check the match, but
            // only an equality or another source can publish that size.
            let bindings: Vec<_> = self
                .generics
                .iter()
                .zip(&trial)
                .filter_map(|(g, v)| Some((g.at, v.as_ref()?)))
                .collect();
            let checked = substitute_within(&pattern, &bindings);
            if disjoint(actual, &checked) {
                continue;
            }
            if !blocked
                && known_type(&checked)
                && same_type(actual, &checked) == Some(true)
                && let Some(value @ Argument::Type(_)) = trial[slot].take()
            {
                choices.push(Choice {
                    pattern,
                    slot,
                    value,
                });
            } else if !self
                .typer
                .is_some_and(|caller| caller.holds_as_listed([actual, &checked], disjoint))
            {
                if blocked {
                    return None;
                }
                pending.push(pattern);
            }
        }
        choices.retain(|choice| {
            pending.iter().all(|other| {
                alternative_specificity(
                    (&choice.pattern, self.generics, found),
                    (other, self.generics, found),
                ) == Specific::More
            })
        });
        (!choices.is_empty()).then_some(choices)
    }

    /// GEN-34.6–7. Keep the undominated interpretations. Compare a
    /// pattern only to the pattern for the same argument or pack entry.
    fn best(
        &self,
        choices: &[Vec<Choice>],
        found: &[Option<Argument>],
        close: &dyn Fn(&mut [Option<Argument>]),
        rejected: &dyn Fn(&[Option<Argument>]) -> bool,
    ) -> Option<State> {
        let compare = |a: &[usize], b: &[usize]| {
            choices.iter().zip(a.iter().zip(b)).fold(
                Specific::Same,
                |order, (options, (&i, &j))| {
                    order.and(alternative_specificity(
                        (&options[i].pattern, self.generics, found),
                        (&options[j].pattern, self.generics, found),
                    ))
                },
            )
        };
        let mut winners: Vec<(Vec<usize>, State)> = Vec::new();
        // Walk prefixes iteratively so a long pack cannot exhaust the stack.
        let mut path = vec![0];
        // Track the first occurrence of each shared slot so a long
        // homogeneous pack takes linear work to check.
        let mut first: Vec<Option<usize>> = vec![None; found.len()];
        while let Some(&index) = path.last() {
            let depth = path.len() - 1;
            if index == choices[depth].len() {
                path.pop();
            } else {
                let choice = &choices[depth][index];
                let compatible = first[choice.slot].is_none_or(|at| {
                    let earlier = &choices[at][path[at]];
                    same_argument(&earlier.value, &choice.value) == Some(true)
                });
                if compatible {
                    // Charge before branching, including paths which a
                    // later shared slot rules out before the final trial.
                    if (depth == 0 || index != 0) && !self.program.start_witness_path() {
                        return None;
                    }
                    first[choice.slot].get_or_insert(depth);
                    if path.len() < choices.len() {
                        path.push(0);
                        continue;
                    }
                    let mut trial = found.to_vec();
                    for (options, &i) in choices.iter().zip(&path) {
                        let choice = &options[i];
                        trial[choice.slot] = Some(choice.value.clone());
                    }
                    close(&mut trial);
                    if !rejected(&trial)
                        && !winners
                            .iter()
                            .any(|(other, _)| compare(other, &path) == Specific::More)
                    {
                        winners.retain(|(other, _)| compare(&path, other) != Specific::More);
                        winners.push((path.clone(), trial));
                    }
                }
            }
            let depth = path.len();
            if let Some(index) = path.last_mut() {
                let slot = choices[depth - 1][*index].slot;
                if first[slot] == Some(depth - 1) {
                    first[slot] = None;
                }
                *index += 1;
            }
        }
        let (_, best) = winners.pop()?;
        winners
            .iter()
            .all(|(_, trial)| trial == &best)
            .then_some(best)
    }
}
