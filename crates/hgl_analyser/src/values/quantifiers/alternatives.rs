//! Proposed GEN-34. Infer omitted types in the analyser from positive
//! memberships. GEN-10b's ordered existential witnesses are separate.

use super::*;
use crate::declared::{MemberTypes, substitute_within, types_may_meet};
use crate::values::inference::mentions;
use crate::values::selection::{Specific, alternative_specificity};
use crate::values::unification::same_argument;
use std::collections::BTreeMap;

/// GEN-34.5–7: patterns giving the same binding share a search path.
/// Keep their shapes for ranking against a different binding.
struct Choice {
    patterns: Vec<Type>,
    binding: Option<(usize, Argument)>,
}

/// A conjunct and the position in its view (zero for a plain conjunct).
type Source = (usize, usize);

#[derive(Clone)]
struct Interpretation {
    state: State,
    selected: BTreeMap<Source, Rc<Choice>>,
}

impl Interpretation {
    fn select(&mut self, source: Source, choice: Rc<Choice>) {
        if let Some((slot, value)) = &choice.binding {
            self.state[*slot].get_or_insert_with(|| value.clone());
        }
        self.selected.insert(source, choice);
    }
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
    if missing.is_empty() {
        return Vec::new();
    }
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
    /// connected choices together until no new subjects are known.
    pub(super) fn settle_alternatives(
        &self,
        condition: &SourceUse,
        found: &mut [Option<Argument>],
        close: &dyn Fn(&mut [Option<Argument>]),
        refutes: &Refutes<'_>,
    ) {
        if !self.open_type(found) {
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
            if let Some(best) = self.best(&group.terms, found, close, refutes) {
                found.clone_from_slice(&best);
            }
        }
    }

    fn open_type(&self, found: &[Option<Argument>]) -> bool {
        self.generics.iter().zip(found).any(|(g, value)| {
            value.is_none()
                && matches!(g.kind, GenericKind::Plain | GenericKind::Type)
                && !self.held.contains(&g.at)
        })
    }

    /// GEN-3c.3: after closing equalities, a previously unknown subject
    /// may now supply another type. Revisit only unselected sources.
    fn enabled(
        &self,
        terms: &[SourceUse],
        trial: &Interpretation,
    ) -> Vec<(Source, Vec<Rc<Choice>>)> {
        let found = &trial.state;
        let mut enabled = Vec::new();
        if !self.open_type(found) {
            return enabled;
        }
        for (index, term) in terms.iter().enumerate() {
            let Some(body) = membership(term) else {
                continue;
            };
            let mut add = |position, keys: &[(Location, &Argument)]| {
                let source = (index, position);
                if !trial.selected.contains_key(&source)
                    && let Some(options) = self.choices(&body, found, keys)
                {
                    enabled.push((source, options.into_iter().map(Rc::new).collect::<Vec<_>>()));
                }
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
                for (position, entry) in entries.iter().enumerate() {
                    add(position, &[(at, entry)]);
                }
            } else {
                add(0, &[]);
            }
        }
        // GEN-34.3: take forced bindings first. A pack written before
        // its sibling can then use the same fixed slots as one after it.
        enabled.sort_by_key(|(_, options)| options.len());
        enabled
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
        let read = type_reader(self.program, self.generics, &packs, keys, found);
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
        let mut choices: Vec<Choice> = Vec::new();
        let mut pending = Vec::new();
        let disjoint =
            |a: &Type, b: &Type| !types_may_meet(a, b, &|at| self.program.is_type_pack(at));
        for part in set.parts() {
            let Some(pattern) = read(&part) else { continue };
            if disjoint(&subject, &pattern) {
                continue;
            }
            let mut slots = open().filter(|(_, g)| {
                !matches!(g.kind, GenericKind::Value(_)) && mentions(&pattern, &[g.at])
            });
            let target = slots.next();
            let blocked = slots.next().is_some()
                || target.is_some_and(|(_, g)| {
                    self.held.contains(&g.at) || matches!(g.kind, GenericKind::Pack { .. })
                });
            let mut possible = false;
            let matched = match_shape(self.typer, &subject, |actual| {
                let mut trial = found.to_vec();
                infer(&pattern, actual, self.generics, &mut trial);
                // A size may verify a match but only a type is published.
                let bindings: Vec<_> = self
                    .generics
                    .iter()
                    .zip(&trial)
                    .filter_map(|(g, v)| Some((g.at, v.as_ref()?)))
                    .collect();
                let checked = substitute_within(&pattern, &bindings);
                if disjoint(actual, &checked) {
                    return None;
                }
                if !blocked && known_type(&checked) && same_type(actual, &checked) == Some(true) {
                    let Some((slot, _)) = target else {
                        // GEN-34.5: this source can hold without fixing any slot.
                        return Some(None);
                    };
                    if let Some(value @ Argument::Type(_)) = trial[slot].take() {
                        return Some(Some((slot, value)));
                    }
                }
                possible |= !self
                    .typer
                    .is_some_and(|caller| caller.holds_as_listed([actual, &checked], disjoint));
                None
            });
            if let Some(binding) = matched {
                if let Some(choice) = choices.iter_mut().find(|choice| choice.binding == binding) {
                    choice.patterns.push(pattern);
                } else {
                    choices.push(Choice {
                        patterns: vec![pattern],
                        binding,
                    });
                }
            } else if possible && target.is_some() {
                if blocked {
                    return None;
                }
                pending.push(pattern);
            }
        }
        for choice in &mut choices {
            choice.patterns.retain(|pattern| {
                pending.iter().all(|other| {
                    alternative_specificity(
                        (pattern, self.generics, found),
                        (other, self.generics, found),
                    ) == Specific::More
                })
            });
            self.keep_best_patterns(&mut choice.patterns, found);
        }
        choices.retain(|choice| !choice.patterns.is_empty());
        choices
            .iter()
            .any(|choice| choice.binding.is_some())
            .then_some(choices)
    }

    /// GEN-34.6–7: a weaker pattern for the same binding cannot
    /// decide a tie between that binding and another one's best pattern.
    fn keep_best_patterns(&self, patterns: &mut Vec<Type>, base: &[Option<Argument>]) {
        if patterns.len() < 2 {
            return;
        }
        let stronger = |a: &Type, b: &Type| {
            alternative_specificity((a, self.generics, base), (b, self.generics, base))
                == Specific::More
        };
        for pattern in std::mem::take(patterns) {
            if !patterns.iter().any(|other| stronger(other, &pattern)) {
                patterns.retain(|other| !stronger(&pattern, other));
                patterns.push(pattern);
            }
        }
    }

    /// GEN-34.3–5: once a sibling has fixed a slot, confirming that
    /// binding has the same effect as matching a concrete alternative.
    /// Rank their patterns together before spending another witness path.
    fn compatible_choices(
        &self,
        options: &[Rc<Choice>],
        state: &[Option<Argument>],
        base: &[Option<Argument>],
    ) -> Vec<Rc<Choice>> {
        let mut fits = Vec::new();
        let mut unchanged = Vec::new();
        for choice in options {
            if let Some((slot, value)) = &choice.binding {
                let Some(known) = &state[*slot] else {
                    fits.push(Rc::clone(choice));
                    continue;
                };
                if same_argument(known, value) != Some(true) {
                    continue;
                }
            }
            unchanged.push(choice);
        }
        match unchanged.as_slice() {
            [] => {}
            [only] => fits.push(Rc::clone(only)),
            _ => {
                let mut patterns = unchanged
                    .into_iter()
                    .flat_map(|choice| choice.patterns.iter().cloned())
                    .collect();
                self.keep_best_patterns(&mut patterns, base);
                fits.push(Rc::new(Choice {
                    patterns,
                    binding: None,
                }));
            }
        }
        fits
    }

    /// GEN-34.6–7: every competing pattern must have an equally good
    /// or better counterpart for the same entry, with a strict improvement
    /// somewhere. A shared prefix needs no further comparison.
    fn dominates(&self, a: &Interpretation, b: &Interpretation, base: &[Option<Argument>]) -> bool {
        let mut strict = false;
        for (source, right) in &b.selected {
            let Some(left) = a.selected.get(source) else {
                return false;
            };
            if Rc::ptr_eq(left, right) {
                continue;
            }
            for other in &right.patterns {
                let mut same = false;
                let better = left.patterns.iter().any(|pattern| {
                    let order = alternative_specificity(
                        (pattern, self.generics, base),
                        (other, self.generics, base),
                    );
                    same |= order == Specific::Same;
                    order == Specific::More
                });
                if !better && !same {
                    return false;
                }
                strict |= better;
            }
        }
        strict
    }

    /// GEN-3c.3, GEN-34.3–7. Only rank completed trials. A branch
    /// that cannot satisfy a newly enabled membership has no winner.
    fn best(
        &self,
        terms: &[SourceUse],
        found: &[Option<Argument>],
        close: &dyn Fn(&mut [Option<Argument>]),
        refutes: &Refutes<'_>,
    ) -> Option<State> {
        let initial = Interpretation {
            state: found.to_vec(),
            selected: BTreeMap::new(),
        };
        let sources = self.enabled(terms, &initial);
        if sources.is_empty() || !self.program.start_witness_path() {
            return None;
        }
        let mut winners = Vec::new();
        // Share the remaining sources between siblings. A deterministic
        // pack, even with several patterns per binding, takes one path.
        let mut work = vec![(initial, Rc::new(sources), 0)];
        'trial: while let Some((mut trial, sources, start)) = work.pop() {
            for (index, (source, options)) in sources.iter().enumerate().skip(start) {
                let mut fits = self
                    .compatible_choices(options, &trial.state, found)
                    .into_iter();
                let Some(first) = fits.next() else {
                    continue 'trial;
                };
                for other in fits {
                    if !self.program.start_witness_path() {
                        return None;
                    }
                    let mut sibling = trial.clone();
                    sibling.select(*source, other);
                    work.push((sibling, Rc::clone(&sources), index + 1));
                }
                trial.select(*source, first);
            }
            close(&mut trial.state);
            let next = self.enabled(terms, &trial);
            if !next.is_empty() {
                work.push((trial, Rc::new(next), 0));
                continue;
            }
            if terms.iter().any(|term| refutes(term, &trial.state)) {
                continue;
            }
            if winners
                .iter()
                .any(|other| self.dominates(other, &trial, found))
            {
                continue;
            }
            winners.retain(|other| !self.dominates(&trial, other, found));
            winners.push(trial);
        }
        let best = winners.pop()?.state;
        winners
            .iter()
            .all(|trial| trial.state == best)
            .then_some(best)
    }
}
