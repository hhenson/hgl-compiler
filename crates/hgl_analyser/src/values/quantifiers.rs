//! Binding equalities and existential constraints over a pack or a struct's
//! fields (GEN-3, GEN-10).
//!
//! Only positive conjuncts can contribute a binding. A trial is private until
//! both sides are known equal, so a failed earlier pack entry cannot leak
//! its tentative inference into the entry that follows.

mod alternatives;
mod doubts;
pub(super) use alternatives::unresolved_choices;

use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use crate::values::requirements::RequirementSource;
use std::borrow::Cow;
use std::rc::Rc;

use super::SourceUse;
use crate::body::terms::{CollectionMode, Predicate};
use hgl_diagnostics::Location;

use super::dependent_packs::PackTypes;
use super::fit::whole;
use super::unification::{bare_parameter, infer};
use crate::declared::{
    MemberTypes, names_parameter, same_type, substitute_with_members, types_may_meet,
};
use crate::hir::{PackKey, TypePackArgument};
#[cfg(test)]
use crate::program::TEST_WITNESS_LIMIT;
use crate::program::{Binding, Declaration, Program, WitnessAllowance};
use crate::types::{
    Argument, Constant, ConstantValue, Detail, GenericKind, GenericParameter, Type,
};

/// Keep the written alternative index so ranking and inference use exactly
/// the same matching rules (GEN-10b). An equality has index zero.
pub(super) struct AnyOffer {
    element: usize,
    alternative: usize,
    // GEN-3c: one offer fills at most one open slot. Queue only
    // this change, so no sibling trial is built before it is charged.
    pub(super) binding: Option<(usize, Argument)>,
}

impl AnyOffer {
    /// GEN-10b.5: the first element, and then the first alternative, go first.
    pub(super) fn rank(&self) -> Rank {
        (self.element, self.alternative)
    }
}

/// GEN-10a: complete enumeration alone cannot refute a category
/// test. In the callback pass, each body must be known false as well.
pub(super) struct Offers {
    pub(super) matches: Vec<AnyOffer>,
    /// Earliest element and alternative that have not been ruled out.
    pub(super) first_possible: Option<Rank>,
    /// UNIT-13: a value equality can admit both signed-zero identities.
    tied_identity: bool,
    pub(super) complete: bool,
    refuted: bool,
}

/// One reading of a quantifier, for the trials of its elements (GEN-10b).
struct Visited<'a> {
    /// Where the quantifier declares its name.
    at: Location,
    body: SourceUse,
    /// The packs, with those that the state supplies.
    sequences: Cow<'a, [TypePackArgument]>,
    /// What the name stands for, in order, and whether that is all.
    elements: Vec<Argument>,
    complete: bool,
}

/// GEN-3c.3: what is solved together, open slots and the conjuncts that read them.
pub(super) struct Connected {
    pub(super) slots: Vec<usize>,
    pub(super) terms: Vec<SourceUse>,
}

/// UNIT-13, NUM-5: a zero's sign matters to constant identity,
/// including in the elementwise comparisons of lists and tuples.
pub(super) fn contains_float_zero(value: &ConstantValue) -> bool {
    match value {
        ConstantValue::Boxed(_, value, _) => contains_float_zero(value),
        ConstantValue::Float(f) => *f == 0.0,
        ConstantValue::List(items)
        | ConstantValue::Tuple(items)
        | ConstantValue::Set(items, _)
        | ConstantValue::Dict(items, _) => items.iter().any(contains_float_zero),
        _ => false,
    }
}

/// GEN-3c: keep only the new binding from a private unification.
fn offered_binding(base: &[Option<Argument>], trial: State) -> Option<(usize, Argument)> {
    trial.into_iter().enumerate().find_map(|(slot, value)| {
        if base[slot].is_none() {
            value.map(|value| (slot, value))
        } else {
            None
        }
    })
}

/// Resolve the single unknown generic of a positive equality or `any`.
/// Revisit conjuncts to a fixed point, without changing supplied bindings.
pub(super) fn bind(
    program: &Program,
    declaration: &Declaration,
    generics: &[GenericParameter],
    packs: &[TypePackArgument],
    found: &mut [Option<Argument>],
) {
    let Some(condition) = declaration.written_condition(program) else {
        return;
    };
    let close = |state: &mut [Option<Argument>]| {
        bind_type_equalities((program, None), declaration, generics, packs, &[], state)
    };
    close(found);
    let search = Witnesses {
        program,
        declaration,
        generics,
        packs,
        held: &[],
        typer: None,
    };
    let types = PackTypes::new(generics, packs);
    search.settle(&condition, found, &close, &|term, state| {
        if term.quantifier() == Some(CollectionMode::Any) {
            // The callback pass has no value evaluator. Preserve known
            // false filters, including an empty view (GEN-10a).
            !binding_any(term) && search.offers(term, state).is_some_and(|o| o.refuted)
        } else {
            term.relation()
                && first_possible_alternative(program, term, generics, &types, state, &[]).is_none()
        }
    });
}

/// GEN-3c.2, GEN-10b.1–2: only an equality or a membership in a set
/// of types can offer a binding. Other bodies still test each trial.
pub(super) fn binding_any(term: &SourceUse) -> bool {
    if term.quantifier() != Some(CollectionMode::Any) {
        return false;
    }
    let Some(body) = term.iteration_body().map(|body| body.condition_term()) else {
        return false;
    };
    match body.predicate() {
        Some(Predicate::Equal) => true,
        Some(Predicate::Membership) => body
            .predicate_pair()
            .is_some_and(|(_, set)| set.constraint_set()),
        _ => false,
    }
}

/// GEN-6f.3, GEN-10b.1: whether `generic` is an option of the candidate
/// `declaration`, which its operator does not declare, and has a default. No
/// `any` binds one: where the call leaves it out, the `any` tests the default.
pub(super) fn tests_default(
    program: &Program,
    declaration: &Declaration,
    generic: &GenericParameter,
) -> bool {
    let Some((_, Some(operator))) = declaration.kind.candidate() else {
        return false;
    };
    let details = &program.modules[operator.module].details;
    let Some(Detail::Callable(public)) = details.get(operator.declaration) else {
        return false;
    };
    matches!(generic.kind, GenericKind::Value(_))
        && public.generics.iter().all(|own| own.name != generic.name)
        && super::operands::generic_default(program, declaration, generic).is_some()
}

/// Whether a positive `any` of the `requires` of `declaration` may bind one
/// of its parameters (GEN-10b).
pub(super) fn may_bind(program: &Program, declaration: &Declaration) -> bool {
    !positive_anys(program, declaration).is_empty()
}

/// Positive `any` conjuncts that can offer a binding before defaults (GEN-10b).
pub(super) fn positive_anys(program: &Program, declaration: &Declaration) -> Vec<SourceUse> {
    let Some(condition) = declaration.written_condition(program) else {
        return Vec::new();
    };
    let mut conjuncts = Vec::new();
    positive(&condition, &mut conjuncts);
    conjuncts.into_iter().filter(binding_any).collect()
}

/// GEN-31: a private trial holds a newly inferred sequence as a tuple
/// until the call commits it to its pack table. Project through that
/// sequence when checking the trial and reading dependent conjuncts.
pub(super) fn trial_packs<'a>(
    generics: &[GenericParameter],
    packs: &'a [TypePackArgument],
    found: &[Option<Argument>],
) -> Cow<'a, [TypePackArgument]> {
    let mut known = Cow::Borrowed(packs);
    for (index, (generic, value)) in generics.iter().zip(found).enumerate() {
        if matches!(generic.kind, GenericKind::Pack { .. })
            && let Some(Argument::Type(Type::Tuple(types))) = value
            && !packs.iter().any(|pack| pack.parameter == index)
        {
            known
                .to_mut()
                .push(TypePackArgument::positional(index, types.clone()));
        }
    }
    known
}

/// Solves deterministic positive type equalities to a fixed point without
/// choosing existential `any` witnesses (GEN-3c).
pub(super) fn bind_type_equalities(
    (program, caller): (&Program, Option<&super::Typer<'_>>),
    declaration: &Declaration,
    generics: &[GenericParameter],
    packs: &[TypePackArgument],
    held: &[Location],
    found: &mut [Option<Argument>],
) {
    let Some(condition) = declaration.written_condition(program) else {
        return;
    };
    let mut conjuncts = Vec::new();
    positive(&condition, &mut conjuncts);
    for _ in 0..=generics.len() {
        let before = found.iter().filter(|argument| argument.is_some()).count();
        let sequences = trial_packs(generics, packs, found);
        let types = PackTypes::new(generics, &sequences);
        let known = (&types, held);
        for condition in &conjuncts {
            if condition.relation() {
                equality((program, caller), condition, generics, known, &[], found);
            }
        }
        if found.iter().filter(|argument| argument.is_some()).count() == before {
            break;
        }
    }
}

/// Generics that a positive `any` over a pending generic-graph pack may bind
/// once an earlier `!whole` entry settles in the instance (GEN-2d, GEN-10b).
pub(super) fn pending_pack_generics(
    program: &Program,
    declaration: &Declaration,
    generics: &[GenericParameter],
    packs: &[TypePackArgument],
    found: &[Option<Argument>],
) -> Vec<Location> {
    let types = PackTypes::new(generics, packs);
    let mut pending = Vec::new();
    for condition in positive_anys(program, declaration) {
        let (Some(view), Some(body), Some(name)) = (
            condition.iteration_domain(),
            condition.iteration_body(),
            condition.quantifier_name(),
        ) else {
            continue;
        };
        let Some((callee, subject)) = super::requirements::pack_view(view.clone()) else {
            continue;
        };
        if program.binding_of(callee.owner, callee.used).is_some()
            || callee.bare_name() != Some("types")
        {
            continue;
        }
        let Some(Binding::Local { at: pack_at, .. }) =
            program.binding_of(subject.owner, subject.used)
        else {
            continue;
        };
        let Some(index) = generics.iter().position(|generic| generic.at == *pack_at) else {
            continue;
        };
        let Some(pack) = packs.iter().find(|pack| pack.parameter == index) else {
            continue;
        };
        if !pack.infer_from_arguments {
            continue;
        }
        let Some(first_unwhole) = pack.types.iter().position(|ty| !whole(ty)) else {
            continue;
        };
        let at = Location::new(declaration.at.file, name.span);
        let already_matched = pack.types[..first_unwhole].iter().any(|ty| {
            let elem = Argument::Type(ty.clone());
            !body_offers(
                (program, None),
                &body,
                generics,
                (&types, &[]),
                &[(at, &elem)],
                found,
            )
            .0
            .is_empty()
        });
        if already_matched {
            continue;
        }
        for (generic, current) in generics.iter().zip(found) {
            if current.is_none()
                && !matches!(generic.kind, GenericKind::Pack { .. })
                && !tests_default(program, declaration, generic)
                && body_mentions_generic(program, &body, generic.at)
                && !pending.contains(&generic.at)
            {
                pending.push(generic.at);
            }
        }
    }
    pending
}

/// A type pattern can contain a value slot even without a direct name read.
fn body_mentions_generic(program: &Program, body: &SourceUse, target: Location) -> bool {
    let body = body.condition_term();
    let Some((left, right)) = body.predicate_pair() else {
        return false;
    };
    let mentions_node = |node: &SourceUse| {
        program
            .written_of(node.owner, node.used)
            .is_some_and(|read| super::inference::mentions(&read.ty, &[target]))
    };
    if mentions_node(&left) || mentions_node(&right) {
        return true;
    }
    right.constraint_set() && right.parts().any(|part| mentions_node(&part))
}

/// GEN-3c.4, UNIT-13: a type pattern can distinguish identities
/// that compare equal in a plain or quantified value predicate.
pub(super) fn type_witness_mentions(program: &Program, term: &SourceUse, at: Location) -> bool {
    binding_any(term)
        && term
            .iteration_body()
            .is_some_and(|body| body_mentions_generic(program, &body, at))
}

/// Evidence shared by the type-only callback pass and the full GEN-3c
/// solver. Only the latter has a typing environment for constant evaluation.
pub(super) struct Witnesses<'a, 'p> {
    /// The declaration's program.
    pub(super) program: &'a Program,
    /// Where the quantifier binders are written.
    pub(super) declaration: &'a Declaration,
    /// Slots in declaration order.
    pub(super) generics: &'a [GenericParameter],
    /// Available views, including provisional literals.
    pub(super) packs: &'a [TypePackArgument],
    /// Slots reserved for a later argument.
    pub(super) held: &'a [Location],
    /// Evaluator for quantified values, if available.
    pub(super) typer: Option<&'a super::Typer<'p>>,
}

type State = Vec<Option<Argument>>;
pub(super) type Rank = (usize, usize);

/// GEN-10b.5: the first ranks and the slots those ranks determine,
/// shared by all trials in a group.
struct RankBounds {
    sole: Vec<bool>,
    first_ranks: Vec<Rank>,
    required: Vec<bool>,
    fixed: Vec<bool>,
    single_strict: bool,
    all_views_known: bool,
}

/// The evidence from one prefix. Only an open trial can have children.
enum Trial {
    Exhausted,
    Refuted,
    Pruned {
        complete: bool,
    },
    Open {
        strict: Option<(usize, Vec<AnyOffer>)>,
        other: Vec<(usize, Argument)>,
        ranks: Vec<Rank>,
        unchanged: bool,
        prepaid: bool,
        complete: bool,
    },
}

/// GEN-3c, GEN-13c: with equalities alone every rank vector is empty,
/// so only identical slots survive across the satisfying offers.
/// GEN-10b.5: retain the minima and the slots common to tied winners
/// as trials arrive. A new minimum disqualifies every previous winner.
#[derive(Default)]
struct Winners {
    minima: Vec<Rank>,
    first: Option<State>,
    common: Option<State>,
}

impl Winners {
    fn consider(&mut self, state: &[Option<Argument>], ranks: Vec<Rank>) {
        fn intersect(pool: &mut Option<State>, state: &[Option<Argument>]) {
            let Some(common) = pool else {
                *pool = Some(state.to_vec());
                return;
            };
            for (slot, value) in common.iter_mut().zip(state) {
                if slot != value {
                    *slot = None;
                }
            }
        }
        if self.common.is_none() {
            self.minima.clone_from(&ranks);
        }
        intersect(&mut self.common, state);
        for (best, rank) in self.minima.iter_mut().zip(&ranks) {
            if rank < best {
                *best = *rank;
                self.first = None;
            }
        }
        if ranks == self.minima {
            intersect(&mut self.first, state);
        }
    }
}

type Refutes<'a> = dyn Fn(&SourceUse, &[Option<Argument>]) -> bool + 'a;

impl Witnesses<'_, '_> {
    /// GEN-3c.3: only unresolved slots connect conjuncts. Two offers
    /// reading the same known pack can be ranked independently. Keep
    /// filters, dependent value types and their inputs with each group.
    fn groups(&self, condition: &SourceUse, base: &[Option<Argument>]) -> Vec<Vec<SourceUse>> {
        (self
            .connected(condition, &|slot| base[slot].is_none())
            .into_iter())
        .map(|group| group.terms)
        .filter(|terms| !terms.is_empty())
        .collect()
    }

    /// The same with the slots of each group. `unsettled` says which slots connect.
    pub(super) fn connected(
        &self,
        condition: &SourceUse,
        unsettled: &dyn Fn(usize) -> bool,
    ) -> Vec<Connected> {
        let count = self.generics.len();
        let mut terms = Vec::new();
        super::requirements::conjoined_terms(
            condition,
            &|part| part.predicate() != Some(Predicate::And),
            &mut terms,
        );
        let mut links = petgraph::unionfind::UnionFind::<usize>::new(count + terms.len());
        let open = || {
            self.generics.iter().enumerate().filter(|(i, _)| {
                unsettled(*i) && !self.packs.iter().any(|pack| pack.parameter == *i)
            })
        };
        for (i, generic) in open() {
            if let GenericKind::Value(ty) = &generic.kind {
                // GEN-2d.3: a filter on a default can also depend on
                // the witness that supplies one of its inputs.
                let default =
                    super::operands::generic_default(self.program, self.declaration, generic);
                for (j, other) in open() {
                    if super::inference::mentions(ty, &[other.at])
                        || default.as_ref().is_some_and(|value| {
                            value.generic_reads(self.program).any(|at| at == other.at)
                        })
                    {
                        links.union(i, j);
                    }
                }
            }
        }
        for (n, term) in terms.iter().enumerate() {
            for i in self.slots_of(term, unsettled) {
                links.union(i, count + n);
            }
        }
        // Each union-find representative identifies one connected group.
        let mut groups = std::collections::BTreeMap::<_, Connected>::new();
        let new = || Connected {
            slots: Vec::new(),
            terms: Vec::new(),
        };
        for (i, _) in open() {
            let group = groups.entry(links.find(i)).or_insert_with(new);
            group.slots.push(i);
        }
        for (n, term) in terms.into_iter().enumerate() {
            let group = groups.entry(links.find(count + n)).or_insert_with(new);
            group.terms.push(term);
        }
        groups.into_values().collect()
    }

    /// GEN-3c, GEN-10b: visit each independent group with its own
    /// filters. A missing answer does not prove any trial false.
    pub(super) fn settle(
        &self,
        condition: &SourceUse,
        found: &mut [Option<Argument>],
        close: &dyn Fn(&mut [Option<Argument>]),
        refutes: &Refutes<'_>,
    ) -> bool {
        let rejected = self.settle_anys(condition, found, close, refutes);
        if !rejected {
            self.settle_alternatives(condition, found, close, refutes);
        }
        rejected
    }

    fn settle_anys(
        &self,
        condition: &SourceUse,
        found: &mut [Option<Argument>],
        close: &dyn Fn(&mut [Option<Argument>]),
        refutes: &Refutes<'_>,
    ) -> bool {
        let quantified = may_bind(self.program, self.declaration);
        let groups = if quantified {
            self.groups(condition, found)
        } else if self.typer.is_none() {
            return false;
        } else {
            // GEN-3c.2–4: keep filters such as !(Z<k> == Z<-0.0>)
            // with the offers even when k occurs only in a type argument.
            let mut terms = Vec::new();
            super::requirements::conjoined_terms(
                condition,
                &|part| part.predicate() != Some(Predicate::And),
                &mut terms,
            );
            if !self.has_deferred_zero(&terms, found) {
                return false;
            }
            vec![terms]
        };
        // Evidence collected outside a call still has a bounded search.
        // During a call, retries and type-only probes share its counter.
        let _standalone = self
            .program
            .witness_paths
            .get()
            .is_none()
            .then(|| WitnessAllowance::enter(self.program));
        if self.program.witness_paths.get() == Some(0) {
            return false;
        }
        let mut chosen = found.to_vec();
        let mut offered = false;
        let mut exhaustive = true;
        let mut failed = false;
        for terms in groups {
            let anys: Vec<_> = terms.iter().filter(|t| binding_any(t)).collect();
            if quantified && anys.is_empty() && !self.has_deferred_zero(&terms, found) {
                failed |= terms.iter().any(|term| refutes(term, found));
                continue;
            }
            // GEN-3c.3: a filter can reject a whole branch once its
            // inputs are fixed. Never consult a sibling default while
            // an unread witness can still supply that input.
            let filters: Vec<_> = terms
                .iter()
                .filter(|term| !binding_any(term))
                .map(|term| (term, self.open_slots(term, found)))
                .collect();
            let prune = |slot: usize, state: &[Option<Argument>]| {
                filters.iter().any(|(term, inputs)| {
                    inputs.contains(&slot)
                        && inputs.iter().all(|&i| state[i].is_some())
                        && refutes(term, state)
                })
            };
            let mut winners = Winners::default();
            let (progress, complete) = self.explore(
                &terms,
                &anys,
                found,
                close,
                (!filters.is_empty()).then_some(&prune),
                &mut |state, ranks| {
                    if terms.iter().any(|term| refutes(term, state)) {
                        return false;
                    }
                    winners.consider(state, ranks);
                    true
                },
            );
            // Never publish a prefix winner or turn exhaustion into
            // proof that the requirement is false.
            if self.program.witness_paths.get() == Some(0) {
                return false;
            }
            offered |= progress;
            exhaustive &= complete;
            let Some(mut best) = winners.first.or(winners.common) else {
                // GEN-3c.3: an exhaustive refutation of this group
                // stands even when an independent view is incomplete.
                if progress && complete {
                    return true;
                }
                failed = true;
                continue;
            };
            // GEN-10b.1–2, GEN-7a: an element of the caller's own type may
            // come first in an instance. Nothing that the group would take
            // from a later one is known here, nor what follows from it.
            let refuted = |state: &mut [Option<Argument>]| {
                close(state);
                terms.iter().any(|term| refutes(term, state))
            };
            let siblings = doubts::Siblings {
                terms: &terms,
                refuted: &refuted,
            };
            if !self
                .doubted(&anys, (&*found, &best[..]), siblings)
                .is_empty()
            {
                best.clone_from_slice(found);
            }
            for (slot, value) in chosen.iter_mut().zip(best) {
                if slot.is_none() {
                    *slot = value;
                }
            }
        }
        if failed {
            return offered && exhaustive;
        }
        found.clone_from_slice(&chosen);
        close(found);
        false
    }

    /// GEN-2d.2, GEN-10b.2–3: a membership can mention a slot in
    /// every alternative but infer it only in alternatives that fail.
    /// A pending view or alternative still reserves the slot.
    pub(super) fn membership_rules_out_binding(
        &self,
        term: &SourceUse,
        state: &[Option<Argument>],
        slot: usize,
    ) -> bool {
        term.iteration_body()
            .is_some_and(|body| body.condition_term().predicate() == Some(Predicate::Membership))
            && self.offers(term, state).is_some_and(|offers| {
                offers.complete
                    && !offers
                        .matches
                        .iter()
                        .any(|offer| matches!(offer.binding, Some((i, _)) if i == slot))
            })
    }

    /// The slots that no `any` binds: those reserved for a later argument,
    /// and the options whose default it tests (GEN-6f.3).
    fn held_from_any(&self) -> Cow<'_, [Location]> {
        let mut held = Cow::Borrowed(self.held);
        for generic in self.generics {
            if tests_default(self.program, self.declaration, generic) {
                held.to_mut().push(generic.at);
            }
        }
        held
    }

    /// GEN-10b.1–2: keep the first element and alternative of each
    /// distinct offer, including an exact match with the current state.
    pub(super) fn offers(
        &self,
        condition: &SourceUse,
        state: &[Option<Argument>],
    ) -> Option<Offers> {
        let Visited {
            at,
            body,
            sequences,
            elements,
            mut complete,
        } = self.visited(condition, state)?;
        let types = PackTypes::new(self.generics, &sequences);
        let held = self.held_from_any();
        let mut offers = Vec::new();
        let mut refuted = self.typer.is_none() && complete;
        let mut first_possible = None;
        let mut tied_identity = false;
        for (element, argument) in elements.iter().enumerate() {
            let keys = [(at, argument)];
            let (matches, checked) = if let Some(typer) = self.typer
                && let Some((index, value, _)) =
                    typer.value_equality(self.declaration, self.generics, &body, state, &keys)
            {
                let Some(value) = value else {
                    first_possible.get_or_insert((element, 0));
                    complete = false;
                    continue;
                };
                // GEN-3c.4, UNIT-13: a written equality compares numbers.
                // Keep the original signed zero in the witness state.
                if let Some(given) = &state[index] {
                    let (Argument::Constant(left), Argument::Constant(right)) = (given, &value)
                    else {
                        continue;
                    };
                    match left.value.equals(&right.value) {
                        Some(true) => {}
                        Some(false) => continue,
                        None => {
                            complete = false;
                            continue;
                        }
                    }
                }
                // GEN-3c.4, UNIT-13: the comparison also accepts the
                // other sign, including inside an aggregate.
                if let Argument::Constant(constant) = &value {
                    tied_identity |= contains_float_zero(&constant.value);
                }
                let binding = (state[index].is_none() && !held.contains(&self.generics[index].at))
                    .then_some((index, value));
                (
                    vec![AnyOffer {
                        element,
                        alternative: 0,
                        binding,
                    }],
                    true,
                )
            } else {
                body_offers(
                    (self.program, self.typer),
                    &body,
                    self.generics,
                    (&types, &held),
                    &keys,
                    state,
                )
            };
            // GEN-10b.5: a later exact match does not settle the rank
            // if an earlier alternative still depends on another slot.
            if first_possible.is_none() {
                first_possible = first_possible_alternative(
                    self.program,
                    &body,
                    self.generics,
                    &types,
                    state,
                    &keys,
                )
                .map(|alternative| (element, alternative));
                refuted &= matches.is_empty() && first_possible.is_none();
            }
            complete &= checked;
            for mut offer in matches {
                offer.element = element;
                if !offers
                    .iter()
                    .any(|old: &AnyOffer| old.binding == offer.binding)
                {
                    offers.push(offer);
                }
            }
        }
        Some(Offers {
            matches: offers,
            first_possible,
            tied_identity,
            complete,
            refuted,
        })
    }

    /// What `condition`, a quantifier, visits with `state` in place.
    fn visited(&self, condition: &SourceUse, state: &[Option<Argument>]) -> Option<Visited<'_>> {
        let view = condition.iteration_domain()?;
        let body = condition.iteration_body()?.condition_term();
        let name = condition.quantifier_name()?;
        let sequences = trial_packs(self.generics, self.packs, state);
        let (elements, complete) = view_elements_with_completeness(
            self.program,
            view,
            &name.text,
            self.generics,
            &sequences,
            state,
        )?;
        Some(Visited {
            at: Location::new(self.declaration.at.file, name.span),
            body,
            sequences,
            elements,
            complete,
        })
    }

    /// Open slots read by a term, including type patterns that carry
    /// generic values nested inside a written type (GEN-3c).
    pub(super) fn open_slots(&self, term: &SourceUse, state: &[Option<Argument>]) -> Vec<usize> {
        self.slots_of(term, &|slot| state[slot].is_none())
    }

    fn slots_of(&self, term: &SourceUse, unsettled: &dyn Fn(usize) -> bool) -> Vec<usize> {
        let reads: Vec<_> = term.generic_reads(self.program).collect();
        let body = term.iteration_body().unwrap_or_else(|| term.clone());
        self.generics
            .iter()
            .enumerate()
            .filter(|(i, g)| {
                unsettled(*i)
                    && !self.packs.iter().any(|pack| pack.parameter == *i)
                    && (reads.contains(&g.at) || body_mentions_generic(self.program, &body, g.at))
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// GEN-10b.3: when just one list can supply a type slot, a
    /// delayed alternative in it can test a later binding, but cannot
    /// acquire one by changing the order of unrelated lists.
    fn sole_sources(&self, terms: &[SourceUse], base: &[Option<Argument>]) -> Vec<bool> {
        let mut counts = vec![0; base.len()];
        for term in terms {
            if binding_any(term) || term.predicate() == Some(Predicate::Equal) {
                for i in self.open_slots(term, base) {
                    counts[i] += 1;
                }
            }
        }
        counts
            .into_iter()
            .zip(self.generics)
            .map(|(n, g)| n == 1 && matches!(g.kind, GenericKind::Plain | GenericKind::Type))
            .collect()
    }

    /// GEN-3c.3, GEN-15a.1: even without an `any`, competing
    /// zero identities need the same conjunct filters and path limit.
    fn has_deferred_zero(&self, terms: &[SourceUse], state: &[Option<Argument>]) -> bool {
        let mut offers = Vec::new();
        self.offer_deferred_zeros(terms, state, &mut offers);
        !offers.is_empty()
    }

    /// GEN-2d.2, GEN-3c.3–4, UNIT-13: a plain zero equality waits
    /// for a type witness to choose the sign. If the pattern still has
    /// two unknowns, that same equality can supply one before defaults.
    fn offer_deferred_zeros(
        &self,
        terms: &[SourceUse],
        state: &[Option<Argument>],
        offers: &mut Vec<(usize, Argument)>,
    ) {
        let Some(typer) = self.typer else { return };
        for term in terms.iter().filter(|term| term.relation()) {
            if let Some((slot, Some(value), _)) =
                typer.value_equality(self.declaration, self.generics, term, state, &[])
                && state[slot].is_none()
                && !self.held.contains(&self.generics[slot].at)
                && matches!(&value, Argument::Constant(c) if contains_float_zero(&c.value))
                && !offers
                    .iter()
                    .any(|(i, offered)| *i == slot && *offered == value)
            {
                offers.push((slot, value));
            }
        }
    }

    pub(super) fn can_supply_slot(&self, any: &SourceUse, body: &SourceUse, i: usize) -> bool {
        if tests_default(self.program, self.declaration, &self.generics[i]) {
            return false;
        }
        // GEN-3c.2–3: reading an input to a value expression
        // does not let this quantifier supply that input.
        if let Some(typer) = self.typer
            && matches!(self.generics[i].kind, GenericKind::Value(_))
        {
            return typer.witness_can_supply_value(any, self.generics, i);
        }
        body.predicate() != Some(Predicate::Membership)
            || body.predicate_pair().is_some_and(|(_, set)| {
                every_alternative_names(self.program, &set, self.generics[i].at)
            })
    }

    /// Collect offers from each conjunct before extending the prefix.
    /// Only the initial trial establishes the group's rank bounds.
    fn trial_offers(
        &self,
        anys: &[&SourceUse],
        state: &mut [Option<Argument>],
        bounds: &mut RankBounds,
        progress: bool,
        last: bool,
        prune: Option<&impl Fn(usize, &[Option<Argument>]) -> bool>,
    ) -> Trial {
        let mut prepaid = false;
        let mut strict: Option<(usize, Vec<AnyOffer>)> = None;
        let mut other = Vec::new();
        let mut ranks = Vec::new();
        let mut unchanged = true;
        // GEN-3.3, GEN-3c.3: a delayed conjunct leaves this trial
        // open only if another conjunct does not rule it out.
        let mut trial_complete = true;
        for (position, any) in anys.iter().enumerate() {
            let Some(Offers {
                matches: mut offers,
                first_possible,
                tied_identity,
                complete,
                refuted,
            }) = self.offers(any, state)
            else {
                trial_complete = false;
                if !progress {
                    // A delayed view can still introduce a new binding.
                    bounds.all_views_known = false;
                }
                ranks.push((usize::MAX, usize::MAX));
                continue;
            };
            if refuted {
                return Trial::Refuted;
            }
            let exact = offers.iter().find(|o| o.binding.is_none());
            ranks.push(exact.map_or((usize::MAX, usize::MAX), |o| (o.element, o.alternative)));
            let body = any
                .iteration_body()
                .expect("a quantified condition has a body")
                .condition_term();
            let open = self.open_slots(&body, state);
            let can_bind = |i| self.can_supply_slot(any, &body, i);
            if !progress {
                // Even a delayed equality has a rank. A lower bound
                // suffices only if the joint first ranks fix every
                // slot that can vary across witnesses (GEN-10b.5).
                bounds.first_ranks[position] = first_possible.unwrap_or((0, 0));
                for &i in &open {
                    bounds.required[i] |= can_bind(i);
                }
            }
            if !offers.iter().any(|o| o.binding.is_some()) {
                // GEN-3c.3: a test that only reads the open slots
                // cannot offer another binding, even before it has
                // an exact match. It cannot undo a sibling's proof.
                let supplies = open.iter().copied().any(can_bind);
                if exact.is_none() && (open.is_empty() || supplies) {
                    trial_complete &= complete;
                } else if supplies {
                    trial_complete = false;
                }
                continue;
            }
            trial_complete &= complete;
            unchanged &= exact.is_some();
            if exact.is_none()
                && let [slot] = open.as_slice()
                && (complete || bounds.sole[*slot])
                // GEN-10b: a shorter list of equal numbers must not
                // displace a type witness's first fitting identity.
                && !(tied_identity && anys.iter().any(|other| {
                    type_witness_mentions(self.program, other, self.generics[*slot].at)
                }))
            {
                // GEN-10b.5: only a complete view can raise its
                // bound past an unavailable alternative. A sole
                // source with a pending alternative keeps its bound.
                if let Some(prune) = prune
                    && anys.len() > 1
                    && !(last && progress)
                {
                    // The first probe uses the current path. Charge
                    // every further complete probe before placing the
                    // value, including siblings the filter rejects.
                    let mut kept = Vec::new();
                    for offer in offers {
                        if last {
                            if prepaid && !self.program.start_witness_path() {
                                return Trial::Exhausted;
                            }
                            prepaid = true;
                        }
                        let (index, value) = offer.binding.as_ref().expect("a strict offer binds");
                        state[*index] = Some(value.clone());
                        let rejected = prune(*slot, state);
                        state[*index] = None;
                        if !rejected {
                            kept.push(offer);
                        }
                    }
                    offers = kept;
                    if offers.is_empty() {
                        return Trial::Pruned { complete };
                    }
                }
                if !progress {
                    let first = (offers[0].element, offers[0].alternative);
                    if complete {
                        bounds.first_ranks[position] = first;
                        bounds.single_strict = anys.len() == 1;
                    }
                    bounds.fixed[*slot] |= first == bounds.first_ranks[position];
                }
                if strict
                    .as_ref()
                    .is_none_or(|(i, old)| (offers.len(), slot) < (old.len(), i))
                {
                    strict = Some((*slot, offers));
                }
            } else {
                for offer in offers {
                    if let Some(binding) = offer.binding
                        && !other.contains(&binding)
                    {
                        other.push(binding);
                    }
                }
            }
        }
        Trial::Open {
            strict,
            other,
            ranks,
            unchanged,
            prepaid,
            complete: trial_complete,
        }
    }

    /// GEN-3c.3, GEN-15a.1: settle mutually dependent zero offers
    /// together before exploring permutations of their downstream uses.
    fn select_zero_sources(
        &self,
        terms: &[SourceUse],
        state: &[Option<Argument>],
        offers: &mut Vec<(usize, Argument)>,
    ) {
        let (Some(typer), Some(&(first, _))) = (self.typer, offers.first()) else {
            return;
        };
        if offers.iter().all(|(slot, _)| *slot == first) {
            return;
        }
        // Bare equalities pass either sign both ways. Computed offers
        // pass information from their inputs to their target only.
        let mut graph = petgraph::graph::DiGraph::new();
        let nodes: Vec<_> = (0..state.len()).map(|_| graph.add_node(())).collect();
        for term in terms {
            if let Some((i, j)) = typer.open_value_pair(self.generics, term, state) {
                graph.add_edge(nodes[i], nodes[j], false);
                graph.add_edge(nodes[j], nodes[i], false);
            } else if let Some((slot, None, source)) =
                typer.value_equality(self.declaration, self.generics, term, state, &[])
            {
                for input in self.open_slots(&source, state) {
                    graph.add_edge(nodes[input], nodes[slot], true);
                }
            }
        }
        let mut group = vec![0; state.len()];
        for (id, members) in petgraph::algo::kosaraju_scc(&graph).into_iter().enumerate() {
            for member in members {
                group[member.index()] = id;
            }
        }
        let mut links = petgraph::unionfind::UnionFind::<usize>::new(state.len());
        let mut waits = vec![false; state.len()];
        let mut computed = vec![false; state.len()];
        let mut needed = vec![false; state.len()];
        for edge in graph.raw_edges() {
            let from = group[edge.source().index()];
            let to = group[edge.target().index()];
            links.union(from, to);
            waits[to] |= from != to;
            if edge.weight && from == to {
                computed[to] = true;
                needed[edge.source().index()] = true;
                needed[edge.target().index()] = true;
            }
        }
        // Independent components need no permutations. Start in one
        // component that has no incoming offers.
        offers.retain(|(slot, _)| links.find(group[*slot]) == links.find(group[first]));
        let Some(&(source, _)) = offers.iter().find(|(slot, _)| !waits[group[*slot]]) else {
            return;
        };
        offers.retain(|(slot, _)| group[*slot] == group[source]);
        if offers.iter().all(|(slot, _)| *slot == source) {
            return;
        }
        if computed[group[source]] {
            // GEN-3c.3: preserve both ends of every computation. A
            // bare leaf can only copy its offer to its one neighbour.
            // If that neighbour already offers the same identity, the
            // leaf can wait until after the cycle makes its choice.
            for (slot, value) in offers.iter() {
                if needed[*slot] {
                    continue;
                }
                let mut peers = graph
                    .neighbors(nodes[*slot])
                    .filter(|peer| group[peer.index()] == group[source]);
                let redundant = peers.next().is_some_and(|peer| {
                    peers.all(|other| other == peer)
                        && offers
                            .iter()
                            .any(|(i, offered)| *i == peer.index() && offered == value)
                });
                needed[*slot] = !redundant;
            }
            offers.retain(|(slot, _)| needed[*slot]);
            return;
        }
        // GEN-3c.3: bare links only copy identities. If a
        // slot already offers every identity in the group,
        // settle it first, keeping every one of its choices.
        let mut identities = Vec::new();
        let mut counts = vec![0; state.len()];
        for (slot, value) in offers.iter() {
            if !identities.contains(&value) {
                identities.push(value);
            }
            // offer_deferred_zeros deduplicates per slot.
            counts[*slot] += 1;
        }
        if let Some(&(source, _)) = offers
            .iter()
            .find(|(slot, _)| counts[*slot] == identities.len())
        {
            offers.retain(|(slot, _)| *slot == source);
        }
    }

    /// GEN-10b.5: explore in view order and deliver each complete trial
    /// immediately. A strict branch must supply its one unresolved slot.
    fn explore(
        &self,
        terms: &[SourceUse],
        anys: &[&SourceUse],
        base: &[Option<Argument>],
        close: &dyn Fn(&mut [Option<Argument>]),
        prune: Option<&impl Fn(usize, &[Option<Argument>]) -> bool>,
        visit: &mut impl FnMut(&[Option<Argument>], Vec<Rank>) -> bool,
    ) -> (bool, bool) {
        // Reserve one path before constructing its first state. The
        // first child continues that path unless the parent itself was
        // visited. Every other child starts a new path, including those
        // eventually refuted. Keep unvisited siblings as pending offers.
        if !self.program.start_witness_path() {
            return (false, false);
        }
        let slots: Vec<_> = anys
            .iter()
            .flat_map(|any| self.open_slots(any, base))
            .collect();
        let mut work = vec![(Rc::new(base.to_vec()), None, false, false)];
        let mut exhaustive = true;
        let mut progress = false;
        let mut unranked_offers = false;
        let mut bounds = RankBounds {
            sole: self.sole_sources(terms, base),
            first_ranks: vec![(0, 0); anys.len()],
            required: vec![false; base.len()],
            fixed: vec![false; base.len()],
            single_strict: false,
            all_views_known: true,
        };
        while let Some((prefix, binding, new_path, filter)) = work.pop() {
            if new_path && !self.program.start_witness_path() {
                return (false, false);
            }
            // The last sibling can reuse the prefix's allocation.
            let mut state = Rc::unwrap_or_clone(prefix);
            if let Some((slot, value)) = binding {
                state[slot] = Some(value);
                if filter && prune.is_some_and(|test| test(slot, &state)) {
                    continue;
                }
                close(&mut state);
            }
            // GEN-10b: on the last slot a filter builds a complete
            // assignment. Only the root needs those checks in advance
            // to establish its first ranks. Deeper trials can test the
            // last slot when popped, after reserving their path.
            let last = prune.is_some() && anys.len() > 1 && {
                let mut open = slots.iter().copied().filter(|&i| state[i].is_none());
                open.next().is_some_and(|slot| open.all(|i| i == slot))
            };
            let (strict, mut other, ranks, mut unchanged, prepaid) =
                match self.trial_offers(anys, &mut state, &mut bounds, progress, last, prune) {
                    Trial::Exhausted => return (false, false),
                    Trial::Refuted => continue,
                    Trial::Pruned { complete } => {
                        // GEN-10b.1: every solution needs an offer from this
                        // list. Only its gaps matter for the current trial.
                        exhaustive &= complete;
                        progress = true;
                        continue;
                    }
                    Trial::Open {
                        strict,
                        other,
                        ranks,
                        unchanged,
                        prepaid,
                        complete,
                    } => {
                        exhaustive &= complete;
                        (strict, other, ranks, unchanged, prepaid)
                    }
                };
            // GEN-10b.1,5: a partial sibling list can omit the first
            // fitting element until a plain equality unlocks it. Search
            // these offers on the same charged paths as the siblings.
            if strict.is_none() && (anys.is_empty() || slots.iter().any(|&i| state[i].is_none())) {
                let before = other.len();
                self.offer_deferred_zeros(terms, &state, &mut other);
                if anys.is_empty() {
                    self.select_zero_sources(terms, &state, &mut other);
                }
                // GEN-3c.3, GEN-13c: a rank vector cannot distinguish
                // offers from plain equalities. Even an optimal rank
                // needs the remaining trials to establish uniqueness.
                unranked_offers |= other.len() > before;
                unchanged &= other.len() == before;
            }
            let visited = strict.is_none() && unchanged;
            if visited {
                // A single complete list is visited in order. Otherwise
                // stop only when all ranks are optimal and together they
                // determine every slot the witnesses could supply.
                let best = (bounds.single_strict && ranks[0].0 != usize::MAX)
                    || (bounds.all_views_known
                        && ranks == bounds.first_ranks
                        && bounds
                            .required
                            .iter()
                            .zip(&bounds.fixed)
                            .all(|(need, set)| !need || *set));
                if visit(&state, ranks) && best && !unranked_offers {
                    break;
                }
            }
            let filter = anys.is_empty() || (last && progress && strict.is_some());
            let next = match strict {
                Some((_, offers)) => offers.into_iter().filter_map(|o| o.binding).collect(),
                None => other,
            };
            if !next.is_empty() {
                progress = true;
                let prefix = Rc::new(state);
                for (index, binding) in next.into_iter().enumerate().rev() {
                    let new_path = !prepaid && (visited || index != 0);
                    work.push((Rc::clone(&prefix), Some(binding), new_path, filter));
                }
            }
        }
        (progress, exhaustive)
    }
}

/// What an `any` over `view` gives its `name`, in order (GEN-10b): the types
/// or the keys of a pack, or the types of a struct's fields, a parent's
/// first (CTRL-15), paired with whether every element of the domain is whole.
pub(super) fn view_elements_with_completeness(
    program: &Program,
    view: SourceUse,
    name: &str,
    generics: &[GenericParameter],
    packs: &[TypePackArgument],
    found: &[Option<Argument>],
) -> Option<(Vec<Argument>, bool)> {
    let parameter = |subject: &SourceUse| match program.binding_of(subject.owner, subject.used)? {
        Binding::Local { at, .. } => generics.iter().position(|generic| generic.at == *at),
        _ => None,
    };
    let unbound = |callee: &SourceUse| program.binding_of(callee.owner, callee.used).is_none();
    if let Some((callee, subject)) = super::requirements::field_view(view.clone()) {
        if !unbound(&callee) {
            return None;
        }
        let ty = &field_subject(program, &subject, parameter(&subject), found)?;
        let fields = super::requirements::field_types(program, ty)??;
        let complete = fields.iter().all(whole);
        return Some((fields.into_iter().map(Argument::Type).collect(), complete));
    }
    let (callee, subject) = super::requirements::pack_view(view)?;
    if !unbound(&callee) {
        return None;
    }
    let index = parameter(&subject)?;
    let pack = packs.iter().find(|pack| pack.parameter == index)?;
    if pack.forwarded_from.is_some() && !pack.holds_its_source() {
        return None;
    }
    if callee.bare_name() == Some("types") {
        let complete = !pack.infer_from_arguments && pack.types.iter().all(whole);
        let limit = if pack.infer_from_arguments {
            pack.types
                .iter()
                .position(|ty| !whole(ty))
                .unwrap_or(pack.types.len())
        } else {
            pack.types.len()
        };
        return Some((
            pack.types[..limit]
                .iter()
                .cloned()
                .map(Argument::Type)
                .collect(),
            complete,
        ));
    }
    let keys: Vec<_> = pack
        .known_keys()
        .iter()
        .filter_map(|key| {
            let value = match key {
                PackKey::Name(name) => ConstantValue::Str(name.clone()),
                PackKey::Position(position) => ConstantValue::Int(i64::try_from(*position).ok()?),
            };
            Some(Argument::Constant(Constant {
                text: name.to_string(),
                value,
            }))
        })
        .collect();
    let complete = !pack.keys_pending()
        && keys.len() == pack.keys.len()
        && !pack.infer_from_arguments
        && pack.types.iter().all(whole);
    Some((keys, complete))
}

/// GEN-3: only positive conjuncts may contribute an inferred binding.
pub(super) fn positive(node: &SourceUse, conjuncts: &mut Vec<SourceUse>) {
    super::requirements::conjoined_terms(
        node,
        &|part| part.relation() || part.quantifier() == Some(CollectionMode::Any),
        conjuncts,
    )
}

/// GEN-10b: the subject of a fixed field view, borrowed from a bound
/// argument or resolved from the name of a struct such as `Row`.
pub(super) fn field_subject<'a>(
    program: &Program,
    subject: &SourceUse,
    slot: Option<usize>,
    found: &'a [Option<Argument>],
) -> Option<Cow<'a, Type>> {
    match slot {
        Some(index) => match found[index].as_ref()? {
            Argument::Type(ty) => Some(Cow::Borrowed(ty)),
            _ => None,
        },
        None => super::requirements::named_subject(program, subject).map(Cow::Owned),
    }
}

/// GEN-2b, GEN-3c.1: caller parameters are data. A missing part,
/// including a size lost while folding an open expression, is not.
pub(super) fn known_type(ty: &Type) -> bool {
    !ty.any_part(
        &|part| matches!(part, Type::Unknown | Type::Hole),
        &|constant| crate::constant::contains_unknown(&constant.value),
    )
}

/// GEN-3c, GEN-34: read written types with non-pack arguments and
/// iteration keys in place. An unresolved strip_null supplies no type.
fn type_reader<'a>(
    program: &'a Program,
    generics: &'a [GenericParameter],
    packs: &'a PackTypes<'_>,
    keys: &[(Location, &'a Argument)],
    values: &'a [Option<Argument>],
) -> impl Fn(&SourceUse) -> Option<Type> + 'a {
    let mut map: Vec<_> = generics
        .iter()
        .zip(values)
        .filter(|(g, _)| !matches!(g.kind, GenericKind::Pack { .. }))
        .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
        .collect();
    map.extend_from_slice(keys);
    move |node| {
        let ty = &program.written_of(node.owner, node.used)?.ty;
        // GEN-3c, GEN-13: a bare value name can be recorded as Type::Parameter.
        // Leave it to value_equality even after its constant is known. A size
        // inside a type pattern such as list<T, N> still participates in inference.
        if let Some(slot) = bare_parameter(ty, generics)
            && matches!(generics[slot].kind, GenericKind::Value(_))
        {
            return None;
        }
        super::requirements::strip_null(packs.project(ty, &map).ok()?)
    }
}

/// GEN-7a: preserve caller parameters wherever the written shape fits.
/// Only a failed match needs projections of the caller's exact equalities,
/// and the types of the parameters that its `requires` leaves one type each.
fn match_shape<T>(
    caller: Option<&super::Typer<'_>>,
    actual: &Type,
    mut try_shape: impl FnMut(&Type) -> Option<T>,
) -> Option<T> {
    try_shape(actual).or_else(|| {
        if !names_parameter(actual) {
            return None;
        }
        let flow = &caller?.flow;
        let mut with_only_types = |shape: &Type| {
            let only: Vec<_> = (flow.trial_parameters())
                .filter(|at| crate::type_facts::mentions(shape, &[*at]))
                .filter_map(|at| Some((at, Argument::Type(flow.only_type_left(at)?))))
                .collect();
            let map: Vec<_> = only.iter().map(|(at, ty)| (*at, ty)).collect();
            let placed = (!map.is_empty()).then(|| crate::declared::substitute_within(shape, &map));
            [Some(shape), placed.as_ref()]
                .into_iter()
                .flatten()
                .filter(|shape| *shape != actual && known_type(shape))
                .find_map(&mut try_shape)
        };
        with_only_types(actual).or_else(|| {
            (flow.equal_types()?.projections([actual])).find_map(|[shape]| with_only_types(&shape))
        })
    })
}

/// GEN-7a: whether two types are known to be one, as they are written or
/// by an equality that the caller states of either.
fn same_as_stated(caller: Option<&super::Typer<'_>>, left: &Type, right: &Type) -> bool {
    let same = |one: &Type, other: &Type| (same_type(one, other) == Some(true)).then_some(());
    match_shape(caller, left, |left| same(left, right))
        .or_else(|| match_shape(caller, right, |right| same(left, right)))
        .is_some()
}

fn equality(
    (program, caller): (&Program, Option<&super::Typer<'_>>),
    relation: &SourceUse,
    generics: &[GenericParameter],
    (packs, held): (&PackTypes<'_>, &[Location]),
    keys: &[(Location, &Argument)],
    found: &mut [Option<Argument>],
) -> bool {
    let relation = &relation.condition_term();
    if !relation.relation() || relation.predicate() != Some(Predicate::Equal) {
        return false;
    }
    let Some((ref left, ref right)) = relation.predicate_pair() else {
        return false;
    };
    let (left, right) = {
        let read = type_reader(program, generics, packs, keys, found);
        let (Some(left), Some(right)) = (read(left), read(right)) else {
            return false;
        };
        (left, right)
    };

    // GEN-3 permits one unresolved generic, with one side known. It
    // does not solve two simultaneous unknowns or bind a foreign generic.
    let unresolved: Vec<_> = generics
        .iter()
        .zip(found.iter())
        .filter(|(_, value)| value.is_none())
        .map(|(generic, _)| generic.at)
        .filter(|at| {
            super::inference::mentions(&left, &[*at]) || super::inference::mentions(&right, &[*at])
        })
        .collect();
    if unresolved.is_empty() {
        return known_type(&left) && known_type(&right) && same_as_stated(caller, &left, &right);
    }
    if unresolved.len() != 1 {
        return false;
    }
    // GEN-3c.1, GEN-7a: a caller parameter is known. Keep its
    // identity unless the pattern needs the structure the caller states.
    let known = |ty: &Type| known_type(ty) && !super::inference::mentions(ty, &unresolved);
    let (actual, pattern) = if known(&left) {
        (left, right)
    } else if known(&right) {
        (right, left)
    } else {
        return false;
    };
    let Some(trial) = match_shape(caller, &actual, |left| {
        let mut trial = found.to_vec();
        infer(&pattern, left, generics, &mut trial);
        let sequences = trial_packs(generics, &[], &trial);
        if sequences.iter().any(|pack| {
            !super::unification::tuple_pack_fits(pack, &generics[pack.parameter], &[], program)
        }) {
            return None;
        }
        let map: Vec<_> = generics
            .iter()
            .zip(&trial)
            .filter(|(g, _)| !matches!(g.kind, GenericKind::Pack { .. }))
            .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
            .collect();
        let projected = PackTypes::new(generics, &sequences);
        let (Ok(left), Ok(right)) = (
            projected.project(left, &map),
            projected.project(&pattern, &map),
        ) else {
            return None;
        };
        if !known(&left) || !known(&right) || same_type(&left, &right) != Some(true) {
            return None;
        }
        Some(trial)
    }) else {
        return false;
    };
    // One that is held is decided here by no element, a later one included.
    if !held.contains(&unresolved[0]) {
        found.clone_from_slice(&trial);
    }
    true
}

/// Offers in written order and whether every alternative could be
/// checked. A skipped alternative cannot prove rejection (GEN-3c).
fn body_offers(
    (program, caller): (&Program, Option<&super::Typer<'_>>),
    body: &SourceUse,
    generics: &[GenericParameter],
    (packs, held): (&PackTypes<'_>, &[Location]),
    keys: &[(Location, &Argument)],
    found: &[Option<Argument>],
) -> (Vec<AnyOffer>, bool) {
    let relation = body.condition_term();
    if !relation.relation() {
        return (Vec::new(), false);
    }
    if relation.predicate() == Some(Predicate::Equal) {
        let mut trial = found.to_vec();
        if equality(
            (program, caller),
            &relation,
            generics,
            (packs, held),
            keys,
            &mut trial,
        ) {
            return (
                vec![AnyOffer {
                    element: 0,
                    alternative: 0,
                    binding: offered_binding(found, trial),
                }],
                true,
            );
        }
        return (Vec::new(), true);
    }
    membership_offers(
        (program, caller),
        &relation,
        generics,
        (packs, held),
        keys,
        found,
    )
}

/// GEN-3c, GEN-10b.5: return the first written alternative that
/// could hold. Only a known mismatch can skip a rank. None means
/// the relation is refuted, even with any remaining slots filled.
fn first_possible_alternative(
    program: &Program,
    relation: &SourceUse,
    generics: &[GenericParameter],
    packs: &PackTypes<'_>,
    found: &[Option<Argument>],
    keys: &[(Location, &Argument)],
) -> Option<usize> {
    let relation = relation.condition_term();
    let Some((left, right)) = relation.predicate_pair() else {
        return Some(0);
    };
    let own: Vec<_> = generics
        .iter()
        .zip(found)
        .filter_map(|(generic, value)| value.is_none().then_some(generic.at))
        .collect();
    let projected = |node: &SourceUse| -> Option<Type> {
        let ty = &program.written_of(node.owner, node.used)?.ty;
        let mut map: Vec<_> = generics
            .iter()
            .zip(found)
            .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
            .collect();
        map.extend_from_slice(keys);
        super::requirements::strip_null(packs.project(ty, &map).ok()?)
    };
    let written = |node: &SourceUse| {
        let projected = projected(node)?;
        (!names_parameter(&projected)
            && !super::inference::mentions(&projected, &own)
            && whole(&projected))
        .then_some(projected)
    };
    match relation.predicate() {
        Some(predicate @ (Predicate::Equal | Predicate::NotEqual)) => {
            let (Some(l), Some(r)) = (written(&left), written(&right)) else {
                return Some(0);
            };
            let expected = predicate == Predicate::Equal;
            same_type(&l, &r)
                .is_none_or(|equal| equal == expected)
                .then_some(0)
        }
        Some(Predicate::Membership) if right.constraint_set() => {
            let Some(l) = written(&left) else {
                return Some(0);
            };
            right.parts().position(|part| {
                // GEN-10b.5: same_type opens type parameters, so a
                // list<K> can still be ruled out for an integer. It opens
                // no member of a pack, and one of a pack that is still to be
                // found may be any type: the `Ps[a]` of a callback not read.
                projected(&part).is_none_or(|alt| {
                    let alt = substitute_with_members(
                        &alt,
                        &[],
                        &|pack, _, _| own.contains(&pack).then_some(Type::Unknown),
                        1,
                    );
                    same_type(&l, &alt) != Some(false)
                })
            })
        }
        _ => Some(0),
    }
}

/// GEN-3, GEN-8d: the alternatives of the membership `relation` that admit
/// its subject, with the arguments in `found` of the operator's or function's
/// `generics` in place. `None` where that is not told: the subject is open, or
/// more than one alternative is left and one of them only may be its type.
pub(super) fn admitting_alternatives(
    program: &Program,
    relation: &SourceUse,
    generics: &[GenericParameter],
    found: &[Option<Argument>],
) -> Option<Vec<SourceUse>> {
    let (subject, set) = relation.predicate_pair()?;
    if relation.predicate() != Some(Predicate::Membership) || !set.constraint_set() {
        return None;
    }
    let sequences = trial_packs(generics, &[], found);
    let packs = PackTypes::new(generics, &sequences);
    let read = type_reader(program, generics, &packs, &[], found);
    let subject = read(&subject)?;
    let own: Vec<_> = generics.iter().map(|generic| generic.at).collect();
    if !known_type(&subject) || super::inference::mentions(&subject, &own) {
        return None;
    }
    let mut admitting = Vec::new();
    let mut all_told = true;
    for part in set.parts() {
        let ty = read(&part)?;
        let same = same_type(&subject, &ty);
        // TYPE-9, TYPE-16: a type that is still open can take another form.
        let apart = if names_parameter(&subject) || names_parameter(&ty) {
            !types_may_meet(&subject, &ty, &|at| program.is_type_pack(at))
        } else {
            same == Some(false)
        };
        if !apart {
            all_told &= same == Some(true);
            admitting.push(part);
        }
    }
    (all_told || admitting.len() == 1).then_some(admitting)
}

/// GEN-10b.2: a set of types can offer a binding only for a
/// parameter named by every alternative, in the written condition.
pub(super) fn every_alternative_names(program: &Program, set: &SourceUse, at: Location) -> bool {
    set.parts().all(|part| {
        program
            .written_of(part.owner, part.used)
            .is_some_and(|written| super::inference::mentions(&written.ty, &[at]))
    })
}

/// GEN-10: a membership in a set of types, as the body of an `any`,
/// offers a binding for each alternative that can hold, in the order
/// written (GEN-10b, condition 2). An alternative binds only where every
/// other part of it is resolved, the T of a `strip_null(T)` it names
/// included, and the unresolved generic stands inside no `strip_null`
/// (GEN-3).
fn membership_offers(
    (program, caller): (&Program, Option<&super::Typer<'_>>),
    relation: &SourceUse,
    generics: &[GenericParameter],
    (packs, held): (&PackTypes<'_>, &[Location]),
    keys: &[(Location, &Argument)],
    found: &[Option<Argument>],
) -> (Vec<AnyOffer>, bool) {
    let mut offers = Vec::new();
    let relation = &relation.condition_term();
    if !relation.relation() {
        return (offers, false);
    }
    let Some((ref left, ref right)) = relation.predicate_pair() else {
        return (offers, false);
    };
    if !right.constraint_set() || relation.predicate() != Some(Predicate::Membership) {
        return (offers, false);
    }
    let written = |node: &SourceUse, values: &[Option<Argument>]| -> Option<Type> {
        let ty = &program.written_of(node.owner, node.used)?.ty;
        let mut map: Vec<_> = generics
            .iter()
            .zip(values)
            .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
            .collect();
        map.extend_from_slice(keys);
        // GEN-3: a `strip_null(T)` where T is not resolved supplies no
        // type, and the alternatives that remain are the set.
        super::requirements::strip_null(packs.project(ty, &map).ok()?)
    };
    let Some(left) = written(left, found) else {
        return (offers, false);
    };
    let mut complete = true;
    for (index, alternative) in right.parts().enumerate() {
        let Some(alternative) = written(&alternative, found) else {
            // strip_null(K) may supply a type once K is resolved.
            complete = false;
            continue;
        };
        // GEN-3 permits one unresolved generic, with the left known. It
        // does not solve two simultaneous unknowns or bind a foreign
        // generic.
        let unresolved: Vec<_> = generics
            .iter()
            .zip(found.iter())
            .filter(|(_, value)| value.is_none())
            .map(|(generic, _)| generic.at)
            .filter(|at| {
                super::inference::mentions(&alternative, &[*at])
                    || super::inference::mentions(&left, &[*at])
            })
            .collect();
        // GEN-3c: only the callee's open slots are missing, including sizes.
        let known = |ty: &Type| known_type(ty) && !super::inference::mentions(ty, &unresolved);
        if !known(&left) {
            return (offers, false);
        }
        match unresolved.len() {
            // The alternative is fully resolved: it tests, and binds
            // nothing.
            0 => {
                if known(&alternative) && same_as_stated(caller, &left, &alternative) {
                    offers.push(AnyOffer {
                        element: 0,
                        alternative: index,
                        binding: None,
                    });
                }
            }
            1 => {
                if !every_alternative_names(program, right, unresolved[0]) {
                    continue;
                }
                let Some(trial) = match_shape(caller, &left, |left| {
                    let mut trial = found.to_vec();
                    infer(&alternative, left, generics, &mut trial);
                    let map: Vec<_> = generics
                        .iter()
                        .zip(&trial)
                        .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
                        .collect();
                    let checked_left = crate::declared::substitute_within(left, &map);
                    let checked = crate::declared::substitute_within(&alternative, &map);
                    (known(&checked_left)
                        && known(&checked)
                        && same_type(&checked_left, &checked) == Some(true))
                    .then_some(trial)
                }) else {
                    continue;
                };
                let binding = if held.contains(&unresolved[0]) {
                    None
                } else {
                    offered_binding(found, trial)
                };
                offers.push(AnyOffer {
                    element: 0,
                    alternative: index,
                    binding,
                });
            }
            // Another conjunct could resolve one of these parameters.
            _ => complete = false,
        }
    }
    (offers, complete)
}

/// Start a type-only search for the test function `pick` with empty slots.
#[cfg(test)]
fn pick_witnesses<'a>(
    program: &'a Program,
    pack: &'a TypePackArgument,
) -> (Witnesses<'a, 'a>, SourceUse, State) {
    let module = program.module("m").unwrap();
    let index = module.scope["pick"][0];
    let declaration = &module.declarations[index];
    let crate::types::Detail::Callable(signature) = &module.details[index] else {
        panic!("expected a function");
    };
    let search = Witnesses {
        program,
        declaration,
        generics: &signature.generics,
        packs: std::slice::from_ref(pack),
        held: &[],
        typer: None,
    };
    let condition = declaration.written_condition(program).unwrap();
    (search, condition, vec![None; signature.generics.len()])
}

/// GEN-3c.2, GEN-3d, GEN-10b.2–5: count complete tuples in a small
/// connected search. A genuine rank conflict must stay unresolved.
#[test]
fn only_one_complete_joint_witness_is_tested() {
    use crate::Scalar;
    use std::cell::Cell;

    for (extra, first) in [
        (
            " && any Y in types(Ts) { Y == A || Y == B }",
            Some(Scalar::I64),
        ),
        (
            " && any Y in types(Ts) { Y in {A, B, C, D, i64} }",
            Some(Scalar::I64),
        ),
        // The first element is i64, so the best written rank is (0, 1).
        (
            " && any Y in types(Ts) { Y in {bool, A, B, C, D, i64} }",
            Some(Scalar::I64),
        ),
        (
            " && any Y in types(Ts) { Y == strip_null(A) }",
            Some(Scalar::I64),
        ),
        (" && !(A == i64)", Some(Scalar::Str)),
        // A=str gives the field rank (0, 1), beating (0, 2) for
        // A=i64. The first pack witness prefers i64, so neither wins.
        (
            " && any Y in field_types(Row) { Y in {bool, A, str} }",
            None,
        ),
        // One element and four delayed alternatives give 4! orders.
        ("", Some(Scalar::I64)),
    ] {
        let conditions = ('A'..='D')
            .map(|slot| {
                let name = if slot == 'A' { "W" } else { "X" };
                let body = if extra.is_empty() {
                    format!("{name} in {{{slot}, list<strip_null({slot})>}}")
                } else {
                    format!("{name} == {slot}")
                };
                format!("any {name} in types(Ts) {{ {body} }}")
            })
            .collect::<Vec<_>>()
            .join(" && ");
        let program = crate::tests::analyse_callback(&format!(
            "module m
             struct Row {{ name: str }}
             const fn pick<A, B, C, D, ...Ts>(xs: ...Ts) -> i64
                 requires {conditions} && (A == B || C == D){extra} => 1",
        ));
        let mut types = vec![Type::Scalar(Scalar::I64)];
        if !extra.is_empty() {
            types.extend([Scalar::Str, Scalar::Bool].map(Type::Scalar));
        }
        let pack = TypePackArgument::positional(4, types);
        let (search, condition, mut found) = pick_witnesses(&program, &pack);
        let trials = Cell::new(0);
        let int = Some(Argument::Type(Type::Scalar(Scalar::I64)));
        search.settle(&condition, &mut found, &|_| {}, &|term, state| {
            // Count the first binding quantifier once per complete tuple.
            if term
                .quantifier_name()
                .is_some_and(|name| name.text.as_ref() == "W")
            {
                trials.set(trials.get() + 1);
            }
            term.predicate() == Some(Predicate::Not) && state[0] == int
        });
        let Some(first) = first else {
            assert_eq!(found[0], None);

            // GEN-10b.5: stop before closing the third complete trial,
            // even when the first two have already supplied winners.
            let built = Cell::new(0);
            let mut limited = vec![None; found.len()];
            let previous = TEST_WITNESS_LIMIT.replace(2);
            let call = WitnessAllowance::enter(&program);
            TEST_WITNESS_LIMIT.set(previous);
            let rejected = search.settle(
                &condition,
                &mut limited,
                &|trial| {
                    if trial[..4].iter().all(Option::is_some) {
                        built.set(built.get() + 1);
                    }
                },
                &|_, _| false,
            );
            assert!(!rejected);
            assert_eq!(built.get(), 2);
            assert_eq!(program.witness_paths.get(), Some(0));
            assert!(limited.iter().all(Option::is_none));
            drop(call);
            continue;
        };
        assert_eq!(trials.get(), 1, "{extra}");
        assert_eq!(found[0], Some(Argument::Type(Type::Scalar(first))));
        assert_eq!(found[1..4], vec![int; 3]);
    }
}

/// GEN-10b, ERR-9: check the single call diagnostic under a small limit.
#[cfg(test)]
fn at_two_paths(source: &str, call: &str) -> Program {
    at_two_paths_with_core(source, call, None)
}

#[cfg(test)]
fn at_two_paths_with_core(source: &str, call: &str, core: Option<&str>) -> Program {
    let (program, diagnostics, _) = read_at_two_paths(source, core, false);
    assert_limit_error(source, call, &diagnostics);
    program
}

#[cfg(test)]
fn read_at_two_paths(
    source: &str,
    core: Option<&str>,
    observe: bool,
) -> (
    Program,
    hgl_diagnostics::Diagnostics,
    Vec<crate::selections::Call>,
) {
    let mut sources = hgl_source::SourceMap::new();
    let file = sources.add("m.hgl", source).unwrap();
    let mut files = vec![file];
    if let Some(core) = core {
        files.push(sources.add("<core>/core.hgl", core).unwrap());
    }
    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    let old = TEST_WITNESS_LIMIT.replace(2);
    let (program, calls) = if observe {
        crate::tests::analyse_files_with_selections(&sources, &files, &mut diagnostics)
    } else {
        (
            crate::tests::analyse_files(&sources, &files, &mut diagnostics),
            Vec::new(),
        )
    };
    TEST_WITNESS_LIMIT.set(old);
    assert_eq!(program.witness_paths.get(), None);
    (program, diagnostics, calls)
}

#[cfg(test)]
fn assert_limit_error(source: &str, call: &str, diagnostics: &hgl_diagnostics::Diagnostics) {
    let [error] = diagnostics.as_slice() else {
        panic!("{diagnostics:?}")
    };
    assert_eq!(
        error.code.as_str(),
        crate::codes::GENERIC_UNRESOLVED,
        "{diagnostics:?}"
    );
    assert_eq!(
        error.message,
        "too many combinations of types to decide this call; write the type arguments out"
    );
    assert_eq!(
        error.primary.span.start as usize,
        source.find(call).unwrap()
    );
}

/// GEN-10b, ERR-9: three independent groups share the allowance.
/// The next call gets its own two paths. Explicit arguments still work.
#[test]
fn witness_limit_reports_one_call_error() {
    let source = "module m
        const fn pick<A, B, C, ...Ts>(xs: ...Ts) -> i64
            requires any X in types(Ts) { X == A }
                  && any Y in types(Ts) { Y == B }
                  && any Z in types(Ts) { Z == C } => 1
        const fn key() -> i64 => pick(7, true)
        const fn single<A, ...Ts>(xs: ...Ts) -> i64
            requires any X in types(Ts) { X == A } => 1
        const fn next() -> i64 => single(7, true)
        const fn explicit() -> i64 => pick<i64, i64, i64>(7, true)";
    let program = at_two_paths(source, "pick(7");
    assert_unread_return(&program);
}

#[cfg(test)]
fn assert_unread_return(program: &Program) {
    let module = program.module("m").unwrap();
    let body = module.bodies[module.scope["key"][0]].as_ref().unwrap();
    let [
        crate::hir::Stmt::Return {
            value: Some(value), ..
        },
    ] = body.statements.as_slice()
    else {
        panic!("expected a returned call")
    };
    assert_eq!(value.ty, Type::Unknown);
    assert!(matches!(value.kind, crate::hir::ExprKind::Unread));
}

/// GEN-10b: three groups exceed the test allowance even though
/// the omitted parameters could all take satisfying defaults.
#[cfg(test)]
const FIELD_TRIALS: &str = "requires any X in field_types(Row) { X == Size<a> }
                                 && any Y in field_types(Row) { Y == Size<b> }
                                 && any Z in field_types(Row) { Z == Size<c> }";
#[cfg(test)]
const ROW: &str = "module m
        struct Size<const n: i64> { v: i64 }
        struct Row {
            x: Size<0>
            y: Size<1>
        }";

/// EXPR-20: the public operator of the symbol under test.
#[cfg(test)]
const ADD: &str = "module core\nexport operator add_<L, R, O>(lhs: L, rhs: R) -> O\n";

/// EXPR-20, GEN-10b: braced operand probes belong to the addition.
/// Each addition has room for its own schema probe and selection.
#[test]
fn braced_symbols_do_not_spend_the_enclosing_allowance() {
    for links in [
        "r + ({v: 1}), r + ({v: 2}), r + ({v: 3})",
        "({v: 1}) + r, ({v: 2}) + r, ({v: 3}) + r",
    ] {
        let source = format!(
            "module m
            struct Row {{ v: i64 }}
            impl const fn add_<A>(lhs: Row, rhs: Row) -> Row
                requires any X in field_types(Row) {{ X == A }} => lhs
            const fn take(a: Row, b: Row, c: Row) -> Row => a
            const fn key(r: Row) -> Row => take({links})"
        );
        let (_, diagnostics, calls) = read_at_two_paths(&source, Some(ADD), true);
        assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
        assert_eq!(calls.len(), 3);
        assert!(
            calls
                .iter()
                .all(|call| matches!(call.outcome, crate::selections::Outcome::Selected(_)))
        );
    }
}

/// GEN-10b: the schema probe uses the two paths. Selection cannot
/// get a fresh allowance at the same symbol.
#[test]
fn braced_probe_and_selection_share_the_symbol_allowance() {
    let source = "module m
        struct Row { v: i64 }
        impl const fn add_<A, B>(lhs: Row, rhs: Row) -> Row
            requires any X in field_types(Row) { X == A }
                  && any Y in field_types(Row) { Y == B } => lhs
        const fn key(r: Row) -> Row => r + ({v: 1})";
    let program = at_two_paths_with_core(source, "+", Some(ADD));
    assert_unread_return(&program);
}

/// GEN-5, GEN-10b: counting skipped alternatives for the report must
/// not change diagnostics or the typed body of an admitted call.
#[test]
fn selection_reporting_has_a_private_allowance() {
    let source = "module m
        struct Row { v: i64 }
        operator pick<T>(x: T) -> i64
        impl const fn pick(x: i64) -> i64 => x
        impl const fn pick<A, B>(x: str) -> i64
            requires any X in field_types(Row) { X == A }
                  && any Y in field_types(Row) { Y == B } => 2
        const fn key() -> i64 => pick(1)";
    let (plain, before, _) = read_at_two_paths(source, None, false);
    let (observed, after, calls) = read_at_two_paths(source, None, true);
    assert!(before.as_slice().is_empty(), "{before:?}");
    assert_eq!(before, after);
    assert_eq!(
        plain.module("m").unwrap().bodies,
        observed.module("m").unwrap().bodies
    );
    assert!(matches!(
        calls.as_slice(),
        [crate::selections::Call {
            outcome: crate::selections::Outcome::Selected(_),
            ..
        }]
    ));
}

/// GEN-5, GEN-10b: an exhausted call has no selected instance to publish.
#[test]
fn an_exhausted_symbol_reports_no_winner() {
    use crate::selections::Outcome;
    for (call, site) in [
        ("r + r", "+"),
        ("add_(r, r)", "add_(r, r)"),
        ("keep(r) + r", "+"),
    ] {
        let source = with_row_addition(&format!(
            "operator keep<T>(x: T) -> T
             impl const fn keep(x: Row) -> Row => x
             const fn key(r: Row) -> Row => {call}"
        ));
        let (program, diagnostics, calls) = read_at_two_paths(&source, Some(ADD), true);
        assert_limit_error(&source, site, &diagnostics);
        assert_unread_return(&program);
        let addition = calls
            .iter()
            .find(|call| call.operator.name == "add_")
            .unwrap();
        assert!(matches!(addition.outcome, Outcome::NotJudged { .. }));
        if call.starts_with("keep") {
            let operand = calls
                .iter()
                .find(|call| call.operator.name == "keep")
                .unwrap();
            assert!(matches!(operand.outcome, Outcome::Selected(_)));
        }
    }
}

#[cfg(test)]
fn with_row_addition(body: &str) -> String {
    format!("{ROW}
        impl const fn add_<const a: i64 = 1, const b: i64 = 1, const c: i64 = 1>(lhs: Row, rhs: Row) -> Row
            {FIELD_TRIALS} => lhs
        {body}")
}

/// EXPR-20, GEN-10b, ERR-9: a symbol has the same allowance as a
/// named call, with or without satisfying defaults.
#[test]
fn a_symbol_cannot_select_defaults_on_exhaustion() {
    for (call, location) in [("r + r", "+"), ("add_(r, r)", "add_(r, r)")] {
        let source = with_row_addition(&format!("const fn key(r: Row) -> Row => {call}"));
        for program in [&source, &source.replace(" = 1", "")] {
            let checked = at_two_paths_with_core(program, location, Some(ADD));
            assert_unread_return(&checked);
        }
    }
}

/// GEN-7, GEN-10b: graph replay selects the symbol only after the
/// category of the condition settles in the instance.
#[test]
fn a_replayed_symbol_cannot_select_defaults_on_exhaustion() {
    let source = with_row_addition(
        "operator predicate<T>(input: T) -> bool
         impl const fn predicate<T>(input: T) -> bool => true
         impl fn predicate(input: i64) -> bool { when { return true } }
         fn wrapper<T>(const input: T, const r: Row) -> Row {
             let chosen = if predicate(input) { r }
             return chosen + chosen
         }
         fn outer(const r: Row) -> Row => wrapper(1, r)",
    );
    // GEN-7: a replay error points at the call that made the instance.
    let program = at_two_paths_with_core(&source, "wrapper(1, r)", Some(ADD));
    let module = program.module("m").unwrap();
    let wrapper = module.bodies[module.scope["wrapper"][0]].as_ref().unwrap();
    let Some(crate::hir::Stmt::Return {
        value: Some(value), ..
    }) = wrapper.statements.last()
    else {
        panic!("expected the deferred addition");
    };
    assert!(
        matches!(value.kind, crate::hir::ExprKind::DeferredBinary { .. }),
        "{:?}",
        value.kind
    );
}

/// GEN-8, GEN-10b, ERR-9: discard an exhausted request. A later
/// explicit request still materializes.
#[test]
fn instantiate_cannot_select_defaults_on_exhaustion() {
    for prefix in [
        "",
        "operator pick<T>(x: T) -> T\nimpl ",
        "fn pick<T>(x: T) -> T => x\n",
    ] {
        let source = format!("{ROW}
            {prefix}const fn pick<T, const a: i64 = 1, const b: i64 = 1, const c: i64 = 1>(x: T) -> T
                {FIELD_TRIALS} => x
            const fn later<T>(x: T) -> T => x
            instantiate pick<i64>
            instantiate later<str>");
        let program = at_two_paths(&source, "pick<i64>");
        let requests = &program.module("m").unwrap().instantiation_requests;
        assert_eq!(requests.len(), 1);
        assert_eq!(
            requests[0].generics[0],
            Argument::Type(Type::Scalar(crate::Scalar::Str))
        );
    }
}

/// TST-5, GEN-2d, ERR-9: defaults would satisfy all three tests,
/// but cannot rescue the target after its witness search stopped.
#[test]
fn eval_exhaustion_cannot_select_defaults() {
    let source = "module m
        fn pick<const a: i64 = 1, const b: i64 = 1, const c: i64 = 1, ...Ts>(xs: ...Ts) -> i64
            requires any p in arg_keys(Ts) { a == p }
                  && any q in arg_keys(Ts) { b == q }
                  && any r in arg_keys(Ts) { c == r }
            { when { return a } }
        fn single<const a: i64, ...Ts>(xs: ...Ts) -> i64
            requires any p in arg_keys(Ts) { a == p } { when { return a } }
        test t {
            let seen = eval pick([7], [true])
            let later = eval single([7])
        }";
    let program = at_two_paths(source, "pick([7]");
    let module = program.module("m").unwrap();
    let body = module.test_bodies[0].as_ref().unwrap();
    let [
        crate::hir::Stmt::Declare {
            value: Some(seen), ..
        },
        crate::hir::Stmt::Declare {
            value: Some(later), ..
        },
    ] = body.statements.as_slice()
    else {
        panic!("expected two test bindings")
    };
    assert_eq!(seen.ty, Type::Unknown);
    assert!(matches!(seen.kind, crate::hir::ExprKind::Unread));
    assert!(matches!(later.kind, crate::hir::ExprKind::Eval { .. }));
}

/// GEN-5, GEN-10b (#2902): the note on a missing setting judges each candidate
/// with an allowance of its own, so the order they are declared in, and what
/// an earlier one costs, do not decide which are named.
#[test]
fn a_costly_candidate_hides_no_missing_setting() {
    let costly = "impl const fn op<T>{costly: i64}(x: T) -> i64 requires helper(T) -> i64 => 1";
    let cheap = "impl const fn op<A, ...Ts>{size: i64}(x: tuple<...Ts>) -> i64
            requires any X in types(Ts) { X == A } => 1";
    for (first, second) in [(costly, cheap), (cheap, costly)] {
        let source = format!(
            "module m
        operator helper<T>(x: T) -> i64
        impl const fn helper<A, B, ...Ts>(x: tuple<...Ts>) -> i64
            requires any X in types(Ts) {{ X == A }} && any Y in types(Ts) {{ Y == B }} => 1
        operator op<T>(x: T) -> i64
        {first}
        {second}
        const fn lacks(x: tuple<i64, bool>) -> i64 => op(x)"
        );
        let (_, diagnostics, _) = read_at_two_paths(&source, None, false);
        let missing: Vec<_> = (diagnostics.as_slice().iter())
            .filter(|report| report.code.as_str() == crate::codes::OPERATOR_NO_CANDIDATE)
            .collect();
        let [report] = missing.as_slice() else {
            panic!("{diagnostics:?}")
        };
        assert!(
            (report.related.iter()).any(|place| place.message.contains("`size`")),
            "{first}: {diagnostics:?}"
        );
    }
}

/// GEN-10b: charge before a complete trial can reach a sibling filter.
#[test]
fn last_slot_filters_spend_the_witness_allowance() {
    use crate::Scalar;

    let program = crate::tests::analyse_callback(
        "module m
        const fn pick<A, ...Ts>(xs: ...Ts) -> i64
            requires any X in types(Ts) { X == A }
                  && any Y in types(Ts) { Y in {i64, A} }
                  && !(A == i64) && !(A == str) => 1",
    );
    let types = [Scalar::I64, Scalar::Str, Scalar::Bool].map(Type::Scalar);
    let pack = TypePackArgument::positional(1, types.to_vec());
    let (search, condition, mut found) = pick_witnesses(&program, &pack);
    let first_filter = search
        .groups(&condition, &found)
        .into_iter()
        .flatten()
        .find(|term| term.predicate() == Some(Predicate::Not))
        .expect("the i64 filter")
        .at();
    let inputs = std::cell::RefCell::new(Vec::new());
    let previous = TEST_WITNESS_LIMIT.replace(2);
    let _call = WitnessAllowance::enter(&program);
    TEST_WITNESS_LIMIT.set(previous);
    let rejected = search.settle(&condition, &mut found, &|_| {}, &|term, state| {
        if term.predicate() != Some(Predicate::Not) {
            return false;
        }
        let Some(Argument::Type(Type::Scalar(ty))) = state[0] else {
            panic!("expected a complete trial")
        };
        // Count each assignment on entry to the first filter.
        if term.at() == first_filter {
            inputs.borrow_mut().push(ty);
            ty == Scalar::I64
        } else {
            ty == Scalar::Str
        }
    });
    assert_eq!(inputs.into_inner(), [Scalar::I64, Scalar::Str]);
    assert!(!rejected);
    assert!(found.iter().all(Option::is_none));
    assert_eq!(program.witness_paths.get(), Some(0));
}

/// GEN-10b, ERR-9: even a valid third offer is beyond the limit.
/// A later call can still take the first offer.
#[test]
fn rejected_last_slots_report_one_call_error() {
    use crate::hir::{ExprKind, Stmt};
    let source = r#"module m
        const fn pick<A, ...Ts>(xs: ...Ts) -> i64
            requires any X in types(Ts) { X == A }
                  && any Y in types(Ts) { Y in {i64, A} }
                  && !(A == i64) && !(A == str) => 1
        const fn key() -> i64 => pick(7, "s", true)
        const fn next() -> i64 => pick(true)"#;
    let program = at_two_paths(source, "pick(7");
    let module = program.module("m").unwrap();
    for name in ["key", "next"] {
        let body = module.bodies[module.scope[name][0]].as_ref().unwrap();
        let [
            Stmt::Return {
                value: Some(value), ..
            },
        ] = body.statements.as_slice()
        else {
            panic!("expected a returned call")
        };
        if name == "key" {
            assert_eq!(value.ty, Type::Unknown);
            assert!(matches!(value.kind, ExprKind::Unread));
        } else {
            assert!(matches!(value.kind, ExprKind::Call { .. }));
        }
    }
}

/// RUN-1, GEN-10b: a direct entry trial cannot outlive its allowance.
#[test]
fn run_target_shares_the_witness_limit() {
    let source = "application m
        struct Row { x: i64 }
        fn pick<A, B, C>() -> i64
            requires any X in field_types(Row) { X == A }
                  && any Y in field_types(Row) { Y == B }
                  && any Z in field_types(Row) { Z == C }
            { when { return 1 } }
        run pick()";
    let program = at_two_paths(source, "pick()");
    assert!(program.module("m").unwrap().run_body.is_none());
}

/// SVC-11, GEN-10b: a bind goes straight to the adaptor target.
#[test]
fn bind_target_shares_the_witness_limit() {
    let source = "module m
        struct Row { x: i64 }
        publish sent<T, A, B, C>(value: tuple<T, A, B, C>)
        adaptor every<T, A, B, C> serves sent<T, A, B, C>
            requires any X in field_types(Row) { X == A }
                  && any Y in field_types(Row) { Y == B }
                  && any Z in field_types(Row) { Z == C } { }
        test bound {
            bind every<i64>
        }";
    let program = at_two_paths(source, "every<i64>");
    assert!(
        program
            .module("m")
            .unwrap()
            .bind_bodies
            .iter()
            .all(Option::is_none)
    );
}
