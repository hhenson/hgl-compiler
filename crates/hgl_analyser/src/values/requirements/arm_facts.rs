//! Types admitted by each alternative of a requirement (GEN-3, GEN-7).
//! The analyser uses the same equalities for part reads and endpoint checks.

use super::{ArmTerm, Categories, ParameterLinks, RequirementSource, condition_arms};
use crate::body::terms::Predicate;
use crate::declared::{mentions, names_parameter, substitute_within};
use crate::types::{Argument, Type};
use crate::values::Typer;
use crate::values::equal_types::combinations;
use crate::values::fit::whole;
use crate::values::operands::{DeclarationOperands, SourceOperands};
use crate::values::unification::infer;
use hgl_diagnostics::Location;

impl Typer<'_> {
    /// What holds in each way in which the declaration's `requires` can
    /// hold, without those that leave nothing (GEN-3b.5). Nothing is known
    /// in the one way there is where it has none.
    pub(in crate::values) fn requirement_facts(&self) -> Vec<ArmFacts> {
        let Some(condition) = self.env.declaration.written_condition(self.env.program) else {
            return vec![ArmFacts::default()];
        };
        condition_arms(&condition)
            .arms
            .iter()
            .filter_map(|arm| self.arm_facts(arm))
            .collect()
    }

    /// What the relations of `arm` say of the type parameters. `None` where
    /// they leave nothing for one (GEN-3b.5).
    pub(super) fn arm_facts(&self, arm: &[ArmTerm]) -> Option<ArmFacts> {
        let mut facts = ArmFacts::default();
        for (term, holds) in arm {
            // GEN-3: a denied `!=` is an `==`.
            let predicate = match (term.predicate(), *holds) {
                (Some(predicate), true) => predicate,
                (Some(Predicate::NotEqual), false) => Predicate::Equal,
                _ => continue,
            };
            let Some((left, right)) = term.predicate_pair() else {
                continue;
            };
            if predicate == Predicate::Membership && right.category_operand() {
                if Categories::written(&right).within(Categories::ANY_STRUCT) {
                    facts.structs.extend(self.named_parameter(&left));
                }
                continue;
            }
            let read = |left, right| self.relation_members(Some(predicate), left, right);
            let equal = predicate == Predicate::Equal;
            let turned = equal.then(|| read(&right, &left)).flatten();
            for (at, members) in [read(&left, &right), turned].into_iter().flatten() {
                let types: Option<Vec<Type>> = members
                    .iter()
                    .map(|member| self.env.written_of(member.owner, member.used).cloned())
                    .collect();
                match types.as_deref() {
                    Some([Type::Parameter { at: other, .. }]) if equal => {
                        facts.same.connect([at, *other].into_iter());
                    }
                    Some([_, ..]) => {
                        let types = types.unwrap_or_default();
                        facts.relations.push((at, types, predicate));
                    }
                    _ => {}
                }
            }
        }
        self.leave_admitted(arm, &mut facts)?;
        Some(facts)
    }

    /// GEN-3b.5, GEN-7d: takes from `facts` each listed type that the rest
    /// of `arm` rules out. `None` where a relation has none left.
    fn leave_admitted(&self, arm: &[ArmTerm], facts: &mut ArmFacts) -> Option<()> {
        let own = self.env.generic_locations();
        let fixed = |ty: &Type| whole(ty) && !mentions(ty, &own);
        let mut linked = ParameterLinks::default();
        for (term, _) in arm {
            linked.connect(term.generic_reads(self.env.program));
        }
        // GEN-3b.5: a list reduced to one type settles another equation.
        // Retry all lists with it before keeping any derived receivers.
        loop {
            let mut settled = false;
            // GEN-3e: `T is Shape` leaves the structs that inherit from it too.
            let equations: Vec<_> = (facts.relations.iter())
                .filter_map(|(at, types, predicate)| match types.as_slice() {
                    [only] if *predicate != Predicate::Is => Some((*at, only.clone())),
                    _ => None,
                })
                .collect();
            // Only closed lists can rule a trial out. One list per
            // parameter suffices since admits_trial_in checks the rest.
            let mut domains = Vec::new();
            for generic in &self.env.signature.generics {
                let choices = facts
                    .relations
                    .iter()
                    .filter(|(at, types, predicate)| {
                        *at == generic.at && *predicate != Predicate::Is && types.iter().all(fixed)
                    })
                    .map(|(_, types, _)| types)
                    .min_by_key(|types| types.len());
                if let Some(types) = choices
                    && types.len() > 1
                {
                    domains.push((generic.at, types.clone()));
                }
            }
            let mut derived = Vec::new();
            for (at, types, predicate) in &mut facts.relations {
                if *predicate == Predicate::Is {
                    continue;
                }
                let related = linked.related([*at]);
                let multiple = types.len() > 1;
                let mut trials = Vec::new();
                types.retain(|ty| {
                    if !fixed(ty) {
                        return true;
                    }
                    let trial = self.completed_trial(&[(*at, ty)], &equations, &facts.same);
                    if !self.admits_trial_in(&trial, arm) {
                        return false;
                    }
                    // GEN-3b.5, GEN-7q: each receiver needs one compatible
                    // assignment of the other finite lists in this arm.
                    let remaining: Vec<_> = domains
                        .iter()
                        .filter(|(of, _)| {
                            related.contains(of) && !trial.iter().any(|(given, _)| given == of)
                        })
                        .map(|(of, choices)| (*of, choices.iter().collect::<Vec<_>>()))
                        .collect();
                    // As for ordinary_trials, an incomplete product proves
                    // no exclusion. Keep the direct trial in that case.
                    let count = remaining
                        .iter()
                        .fold(1usize, |n, (_, choices)| n.saturating_mul(choices.len()));
                    if !remaining.is_empty()
                        && count <= crate::INSTANCES
                        && !combinations(&remaining).into_iter().any(|mut choices| {
                            choices.push((*at, ty));
                            let given = self.completed_trial(&choices, &equations, &facts.same);
                            self.admits_trial_in(&given, arm)
                        })
                    {
                        return false;
                    }
                    trials.push(trial);
                    true
                });
                if types.is_empty() {
                    return None;
                }
                settled |= multiple && types.len() == 1;
                // What each type that is left gives another parameter bounds it.
                if trials.len() == types.len() {
                    for generic in &self.env.signature.generics {
                        let given = trials.iter().map(|trial| {
                            trial.iter().find_map(|(of, given)| match given {
                                Argument::Type(ty) if *of == generic.at && fixed(ty) => Some(ty),
                                _ => None,
                            })
                        });
                        if generic.at != *at
                            && let Some(given) = given.collect::<Option<Vec<_>>>()
                        {
                            let given = given.into_iter().cloned().collect();
                            derived.push((generic.at, given, Predicate::Membership));
                        }
                    }
                }
            }
            if !settled {
                facts.relations.extend(derived);
                return Some(());
            }
        }
    }

    /// The trial that gives parameters their listed types, with all that the
    /// `equations` of an arm then settle (GEN-3c): under `T == Box<U>`, the
    /// type of U gives that of T, and the type of T that of U. The
    /// parameters that are the `same` have one type.
    fn completed_trial(
        &self,
        choices: &[(Location, &Type)],
        equations: &[(Location, Type)],
        same: &ParameterLinks,
    ) -> Vec<(Location, Argument)> {
        let generics = &self.env.signature.generics;
        let own = self.env.generic_locations();
        let mut found: Vec<Option<Argument>> = vec![None; generics.len()];
        let give = |found: &mut Vec<Option<Argument>>, at: Location, given: &Argument| {
            let class = same.related([at]);
            for (generic, slot) in generics.iter().zip(found) {
                if class.contains(&generic.at) {
                    slot.get_or_insert_with(|| given.clone());
                }
            }
        };
        for &(at, ty) in choices {
            give(&mut found, at, &Argument::Type(ty.clone()));
        }
        loop {
            let before = found.iter().flatten().count();
            for (at, pattern) in equations {
                let map: Vec<_> = (generics.iter().zip(&found))
                    .filter_map(|(generic, given)| Some((generic.at, given.as_ref()?)))
                    .collect();
                let written = substitute_within(pattern, &map);
                let actual = map.iter().find_map(|(of, given)| match given {
                    Argument::Type(ty) if of == at => Some(ty.clone()),
                    _ => None,
                });
                if let Some(actual) = actual {
                    infer(pattern, &actual, generics, &mut found);
                } else if whole(&written) && !mentions(&written, &own) {
                    give(&mut found, *at, &Argument::Type(written));
                }
            }
            for (slot, generic) in generics.iter().enumerate() {
                if let Some(given) = found[slot].clone() {
                    give(&mut found, generic.at, &given);
                }
            }
            if found.iter().flatten().count() <= before {
                let settled = generics.iter().zip(found);
                return settled
                    .filter_map(|(generic, given)| Some((generic.at, given?)))
                    .collect();
            }
        }
    }
}

/// What one way in which a `requires` can hold says of the type parameters
/// (GEN-7 D1 and D2).
#[derive(Default)]
pub(in crate::values) struct ArmFacts {
    /// Those that a category makes structs.
    structs: Vec<Location>,
    /// The types that a relation leaves for a parameter.
    relations: Vec<(Location, Vec<Type>, Predicate)>,
    /// Those that are one type.
    same: ParameterLinks,
}

impl ArmFacts {
    /// Whether every choice is known to be a struct or meets `accepts`.
    /// TIME-9 accepts any struct and other types with children.
    pub(in crate::values) fn all_structs_or(
        &self,
        parameter: Location,
        accepts: fn(&Type) -> bool,
    ) -> bool {
        let mut taken = self.same.related(self.structs.iter().copied());
        // A parameter can be proved by another, so go on while one is.
        loop {
            let before = taken.len();
            for (at, types, _) in &self.relations {
                let takes = |ty: &Type| match ty {
                    Type::Parameter { at, .. } => taken.contains(at),
                    _ => accepts(ty),
                };
                if !taken.contains(at) && types.iter().all(takes) {
                    taken.extend(self.same.related([*at]));
                }
            }
            if taken.len() == before {
                return taken.contains(&parameter);
            }
        }
    }

    /// The types listed for the parameter `at`, which is `ty`, and `ty`
    /// itself where none are. `asked` ends `T in {U} && U in {T}`.
    pub(in crate::values) fn listed(
        &self,
        ty: &Type,
        at: Location,
        asked: &mut Vec<Location>,
    ) -> Vec<Type> {
        let class = self.same.related([at]);
        // Every relation bounds it. The one that says most is read: `T is
        // Shape` leaves structs unnamed, and a type that names a parameter
        // may be open.
        let bound = (self.relations.iter())
            .filter(|(of, ..)| class.contains(of))
            .min_by_key(|(_, types, predicate)| {
                let open = |ty: &&Type| names_parameter(ty);
                (
                    types.iter().filter(open).count(),
                    *predicate == Predicate::Is,
                )
            });
        let Some((_, types, _)) = bound.filter(|_| !asked.contains(&at)) else {
            return vec![ty.clone()];
        };
        asked.push(at);
        let listed = (types.iter())
            .flat_map(|ty| match ty {
                Type::Parameter { at, .. } => self.listed(ty, *at, asked),
                _ => vec![ty.clone()],
            })
            .collect();
        asked.pop();
        listed
    }
}
