//! Binding equalities and existential constraints over a pack or a struct's
//! fields (GEN-3, GEN-10).
//!
//! Only positive conjuncts can contribute a binding. A trial is private until
//! both sides are known equal, so a failed earlier pack entry cannot leak
//! its tentative inference into the entry that follows.

use std::borrow::Cow;

use super::SourceUse;
use crate::body::terms::{CollectionMode, Predicate};
use hgl_diagnostics::Location;

use super::dependent_packs::PackTypes;
use super::fit::whole;
use super::unification::infer;
use crate::declared::{names_parameter, same_type};
use crate::hir::{PackKey, TypePackArgument};
use crate::program::{Binding, Declaration, Program};
use crate::types::{Argument, Constant, ConstantValue, GenericKind, GenericParameter, Type};

/// Keep the written alternative index so ranking and inference use exactly
/// the same matching rules (GEN-10b). An equality has index zero.
struct AnyOffer {
    element: usize,
    alternative: usize,
    state: Vec<Option<Argument>>,
}

/// GEN-10a: complete enumeration alone cannot refute a category
/// test. In the callback pass, each body must be known false as well.
struct Offers {
    matches: Vec<AnyOffer>,
    complete: bool,
    refuted: bool,
}

/// Inference only fills empty slots. Compare those slots because an
/// unknown constant already present in both states is unequal to itself.
fn extends(base: &[Option<Argument>], trial: &[Option<Argument>]) -> bool {
    base.iter()
        .zip(trial)
        .any(|(old, new)| old.is_none() && new.is_some())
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
        bind_type_equalities(program, declaration, generics, packs, &[], state)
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
            term.relation() && type_relation_refuted(program, term, generics, &types, state, &[])
        }
    });
}

/// GEN-3c.2, GEN-10b.1–2: only an equality or a membership in a set
/// of types can offer a binding. Other bodies still test each trial.
fn binding_any(term: &SourceUse) -> bool {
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

/// Solves deterministic positive type equalities to a fixed point without
/// choosing existential `any` witnesses (GEN-3c).
pub(super) fn bind_type_equalities(
    program: &Program,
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
    let types = PackTypes::new(generics, packs);
    let known = (&types, held);
    for _ in 0..=generics.len() {
        let before = found.iter().filter(|argument| argument.is_some()).count();
        for condition in &conjuncts {
            if condition.relation() {
                equality(program, condition, generics, known, &[], found);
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
                program,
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
pub(super) fn body_mentions_generic(program: &Program, body: &SourceUse, target: Location) -> bool {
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
type Rank = (usize, usize);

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
        let mut terms = Vec::new();
        super::requirements::conjoined_terms(
            condition,
            &|part| part.predicate() != Some(Predicate::And),
            &mut terms,
        );
        let mut links = petgraph::unionfind::UnionFind::<usize>::new(base.len() + terms.len());
        let open = || {
            self.generics
                .iter()
                .enumerate()
                .filter(|(i, g)| base[*i].is_none() && !matches!(g.kind, GenericKind::Pack { .. }))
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
            let reads: Vec<_> = term.generic_reads(self.program).collect();
            for (i, generic) in open() {
                if reads.contains(&generic.at)
                    || term
                        .iteration_body()
                        .is_some_and(|body| body_mentions_generic(self.program, &body, generic.at))
                {
                    links.union(i, base.len() + n);
                }
            }
        }
        // Each union-find representative identifies one connected group.
        let mut groups = std::collections::BTreeMap::<_, Vec<_>>::new();
        for (n, term) in terms.into_iter().enumerate() {
            groups
                .entry(links.find(base.len() + n))
                .or_default()
                .push(term);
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
        if !may_bind(self.program, self.declaration) {
            return false;
        }
        let mut chosen = found.to_vec();
        let mut offered = false;
        let mut exhaustive = true;
        let mut failed = false;
        for terms in self.groups(condition, found) {
            let anys: Vec<_> = terms.iter().filter(|t| binding_any(t)).collect();
            if anys.is_empty() {
                failed |= terms.iter().any(|term| refutes(term, found));
                continue;
            }
            // GEN-3c.3: a filter can reject a whole branch once its
            // inputs are fixed. Never consult a sibling default while
            // an unread witness can still supply that input.
            let filters: Vec<_> = terms
                .iter()
                .filter(|term| !binding_any(term))
                .map(|term| {
                    let reads: Vec<_> = term.generic_reads(self.program).collect();
                    let inputs: Vec<_> = self
                        .generics
                        .iter()
                        .enumerate()
                        .filter(|(i, g)| {
                            found[*i].is_none()
                                && !matches!(g.kind, GenericKind::Pack { .. })
                                && reads.contains(&g.at)
                        })
                        .map(|(i, _)| i)
                        .collect();
                    (term, inputs)
                })
                .collect();
            let prune = |slot: usize, state: &[Option<Argument>]| {
                filters.iter().any(|(term, inputs)| {
                    inputs.contains(&slot)
                        && inputs.iter().all(|&i| state[i].is_some())
                        && refutes(term, state)
                })
            };
            let mut winners = Winners::default();
            let (progress, complete) =
                self.explore(&anys, found, close, &prune, &mut |state, ranks| {
                    if terms.iter().any(|term| refutes(term, state)) {
                        return false;
                    }
                    winners.consider(state, ranks);
                    true
                });
            offered |= progress;
            exhaustive &= complete;
            let Some(best) = winners.first.or(winners.common) else {
                // GEN-3c.3: an exhaustive refutation of this group
                // stands even when an independent view is incomplete.
                if progress && complete {
                    return true;
                }
                failed = true;
                continue;
            };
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

    /// GEN-10b.1–2: keep the first element and alternative of each
    /// distinct offer, including an exact match with the current state.
    fn offers(&self, condition: &SourceUse, state: &[Option<Argument>]) -> Option<Offers> {
        let view = condition.iteration_domain()?;
        let body = condition.iteration_body()?.condition_term();
        let name = condition.quantifier_name()?;
        let (elements, mut complete) = view_elements_with_completeness(
            self.program,
            view,
            &name.text,
            self.generics,
            self.packs,
            state,
        )?;
        let at = Location::new(self.declaration.at.file, name.span);
        let types = PackTypes::new(self.generics, self.packs);
        let mut offers = Vec::new();
        let mut refuted = self.typer.is_none() && complete;
        for (element, argument) in elements.iter().enumerate() {
            let keys = [(at, argument)];
            let (matches, checked) = if let Some(typer) = self.typer
                && let Some((index, value)) =
                    typer.value_equality(self.declaration, self.generics, &body, state, &keys)
            {
                let Some(value) = value else {
                    complete = false;
                    continue;
                };
                if state[index].as_ref().is_some_and(|given| given != &value) {
                    continue;
                }
                let mut trial = state.to_vec();
                if !self.held.contains(&self.generics[index].at) {
                    trial[index] = Some(value);
                }
                (
                    vec![AnyOffer {
                        element,
                        alternative: 0,
                        state: trial,
                    }],
                    true,
                )
            } else {
                body_offers(
                    self.program,
                    &body,
                    self.generics,
                    (&types, self.held),
                    &keys,
                    state,
                )
            };
            if refuted {
                refuted = matches.is_empty()
                    && type_relation_refuted(
                        self.program,
                        &body,
                        self.generics,
                        &types,
                        state,
                        &keys,
                    );
            }
            complete &= checked;
            for mut offer in matches {
                offer.element = element;
                if !offers.iter().any(|old: &AnyOffer| old.state == offer.state) {
                    offers.push(offer);
                }
            }
        }
        Some(Offers {
            matches: offers,
            complete,
            refuted,
        })
    }

    /// GEN-10b.5: explore in view order and deliver each complete trial
    /// immediately. A strict branch must supply its one unresolved slot.
    fn explore(
        &self,
        anys: &[&SourceUse],
        base: &[Option<Argument>],
        close: &dyn Fn(&mut [Option<Argument>]),
        prune: &impl Fn(usize, &[Option<Argument>]) -> bool,
        visit: &mut impl FnMut(&[Option<Argument>], Vec<Rank>) -> bool,
    ) -> (bool, bool) {
        let mut work = vec![base.to_vec()];
        let mut exhaustive = true;
        let mut progress = false;
        let mut first_ranks = Vec::new();
        'trial: while let Some(state) = work.pop() {
            let mut strict: Option<(usize, Vec<AnyOffer>)> = None;
            let mut other = Vec::new();
            let mut ranks = Vec::new();
            let mut unchanged = true;
            for any in anys {
                let Some(Offers {
                    matches: mut offers,
                    complete,
                    refuted,
                }) = self.offers(any, &state)
                else {
                    exhaustive = false;
                    ranks.push((usize::MAX, usize::MAX));
                    continue;
                };
                if refuted {
                    continue 'trial;
                }
                exhaustive &= complete;
                let exact = offers.iter().find(|o| !extends(&state, &o.state));
                ranks.push(exact.map_or((usize::MAX, usize::MAX), |o| (o.element, o.alternative)));
                let body = any
                    .iteration_body()
                    .expect("a quantified condition has a body");
                let reads: Vec<_> = body.generic_reads(self.program).collect();
                let open: Vec<_> = self
                    .generics
                    .iter()
                    .enumerate()
                    .filter(|(i, g)| {
                        state[*i].is_none()
                            && !matches!(g.kind, GenericKind::Pack { .. })
                            && (reads.contains(&g.at)
                                || body_mentions_generic(self.program, &body, g.at))
                    })
                    .map(|(i, _)| i)
                    .collect();
                if !offers.iter().any(|o| extends(&state, &o.state)) {
                    // GEN-10b.2,5: a set with no common parameter
                    // cannot supply another slot later. Keep its rank,
                    // whose absolute minimum is element 0, alternative 0.
                    if !progress
                        && body.condition_term().predicate() == Some(Predicate::Membership)
                        && let Some((_, set)) = body.condition_term().predicate_pair()
                        && !open.iter().any(|&i| {
                            every_alternative_names(self.program, &set, self.generics[i].at)
                        })
                    {
                        first_ranks.push((0, 0));
                    }
                    if exact.is_some() && !open.is_empty() {
                        exhaustive = false;
                    }
                    continue;
                }
                unchanged &= exact.is_some();
                if complete
                    && exact.is_none()
                    && let [slot] = open.as_slice()
                {
                    // GEN-10b.5: a complete view with just this open
                    // slot fixes its value uniquely at every rank. Record
                    // the first attainable rank before branching.
                    if anys.len() > 1 {
                        offers.retain(|offer| !prune(*slot, &offer.state));
                        if offers.is_empty() {
                            progress = true;
                            continue 'trial;
                        }
                    }
                    if !progress {
                        first_ranks.push((offers[0].element, offers[0].alternative));
                    }
                    if strict
                        .as_ref()
                        .is_none_or(|(i, old)| (offers.len(), slot) < (old.len(), i))
                    {
                        strict = Some((*slot, offers));
                    }
                } else {
                    for offer in offers {
                        if extends(&state, &offer.state) && !other.contains(&offer.state) {
                            other.push(offer.state);
                        }
                    }
                }
            }
            if strict.is_none() && unchanged {
                // A single strict list is visited in order. With several,
                // stop only if every list gave its unique first offer and
                // the joint trial survived the filters.
                let best = ranks == first_ranks
                    || (anys.len() == 1 && first_ranks.len() == 1 && ranks[0].0 != usize::MAX);
                if visit(&state, ranks) && best {
                    break;
                }
            }
            let next = match strict {
                Some((_, offers)) => offers.into_iter().map(|o| o.state).collect(),
                None => other,
            };
            progress |= !next.is_empty();
            for mut trial in next.into_iter().rev() {
                close(&mut trial);
                work.push(trial);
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
        .keys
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
    let complete =
        keys.len() == pack.keys.len() && !pack.infer_from_arguments && pack.types.iter().all(whole);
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

fn equality(
    program: &Program,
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
    let written = |node: &SourceUse, values: &[Option<Argument>]| -> Option<Type> {
        let ty = &program.written_of(node.owner, node.used)?.ty;
        let mut map: Vec<_> = generics
            .iter()
            .zip(values)
            .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
            .collect();
        map.extend_from_slice(keys);
        // GEN-3: `strip_null(T)` reads the resolved T; an unresolved T
        // supplies no type, as it does in a membership.
        super::requirements::strip_null(packs.project(ty, &map).ok()?)
    };
    let (Some(left), Some(right)) = (written(left, found), written(right, found)) else {
        return false;
    };
    if same_type(&left, &right) == Some(true) && !names_parameter(&left) && !names_parameter(&right)
    {
        return true;
    }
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
    if unresolved.len() != 1 {
        return false;
    }
    let mut trial = found.to_vec();
    // GEN-3: an unresolved const generic inside a type is not known
    // data either, even though names_parameter only finds type parameters.
    let known = |ty: &Type| !names_parameter(ty) && !super::inference::mentions(ty, &unresolved);
    if known(&left) {
        infer(&right, &left, generics, &mut trial);
    } else if known(&right) {
        infer(&left, &right, generics, &mut trial);
    } else {
        return false;
    }
    let map: Vec<_> = generics
        .iter()
        .zip(&trial)
        .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
        .collect();
    let left = crate::declared::substitute_within(&left, &map);
    let right = crate::declared::substitute_within(&right, &map);
    if names_parameter(&left) || names_parameter(&right) || same_type(&left, &right) != Some(true) {
        return false;
    }
    // One that is held is decided here by no element, a later one included.
    if !held.contains(&unresolved[0]) {
        found.clone_from_slice(&trial);
    }
    true
}

/// Offers in written order and whether every alternative could be
/// checked. A skipped alternative cannot prove rejection (GEN-3c).
fn body_offers(
    program: &Program,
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
            program,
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
                    state: trial,
                }],
                true,
            );
        }
        return (Vec::new(), true);
    }
    membership_offers(program, &relation, generics, (packs, held), keys, found)
}

fn type_relation_refuted(
    program: &Program,
    relation: &SourceUse,
    generics: &[GenericParameter],
    packs: &PackTypes<'_>,
    found: &[Option<Argument>],
    keys: &[(Location, &Argument)],
) -> bool {
    let relation = relation.condition_term();
    let Some((left, right)) = relation.predicate_pair() else {
        return false;
    };
    let own: Vec<_> = generics
        .iter()
        .zip(found)
        .filter_map(|(generic, value)| value.is_none().then_some(generic.at))
        .collect();
    let written = |node: &SourceUse| -> Option<Type> {
        let ty = &program.written_of(node.owner, node.used)?.ty;
        let mut map: Vec<_> = generics
            .iter()
            .zip(found)
            .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
            .collect();
        map.extend_from_slice(keys);
        let projected = super::requirements::strip_null(packs.project(ty, &map).ok()?)?;
        (!names_parameter(&projected)
            && !super::inference::mentions(&projected, &own)
            && whole(&projected))
        .then_some(projected)
    };
    match relation.predicate() {
        Some(Predicate::Equal) => {
            let (Some(l), Some(r)) = (written(&left), written(&right)) else {
                return false;
            };
            same_type(&l, &r) == Some(false)
        }
        Some(Predicate::NotEqual) => {
            let (Some(l), Some(r)) = (written(&left), written(&right)) else {
                return false;
            };
            same_type(&l, &r) == Some(true)
        }
        Some(Predicate::Membership) if right.constraint_set() => {
            let Some(l) = written(&left) else {
                return false;
            };
            let alts: Option<Vec<_>> = right.parts().map(|part| written(&part)).collect();
            let Some(alts) = alts else {
                return false;
            };
            alts.iter().all(|alt| same_type(&l, alt) == Some(false))
        }
        _ => false,
    }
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
    program: &Program,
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
        // GEN-3: an unresolved const generic inside a type is not known
        // data either, even though names_parameter only finds type
        // parameters.
        let known =
            |ty: &Type| !names_parameter(ty) && !super::inference::mentions(ty, &unresolved);
        if !known(&left) {
            return (offers, false);
        }
        match unresolved.len() {
            // The alternative is fully resolved: it tests, and binds
            // nothing.
            0 => {
                if same_type(&left, &alternative) == Some(true) {
                    offers.push(AnyOffer {
                        element: 0,
                        alternative: index,
                        state: found.to_vec(),
                    });
                }
            }
            1 => {
                if !every_alternative_names(program, right, unresolved[0]) {
                    continue;
                }
                let mut trial = found.to_vec();
                infer(&alternative, &left, generics, &mut trial);
                let map: Vec<_> = generics
                    .iter()
                    .zip(&trial)
                    .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
                    .collect();
                let checked_left = crate::declared::substitute_within(&left, &map);
                let checked = crate::declared::substitute_within(&alternative, &map);
                if names_parameter(&checked_left)
                    || names_parameter(&checked)
                    || same_type(&checked_left, &checked) != Some(true)
                {
                    continue;
                }
                let next = if held.contains(&unresolved[0]) {
                    found.to_vec()
                } else {
                    trial
                };
                offers.push(AnyOffer {
                    element: 0,
                    alternative: index,
                    state: next,
                });
            }
            // Another conjunct could resolve one of these parameters.
            _ => complete = false,
        }
    }
    (offers, complete)
}

/// GEN-3c.2, GEN-10b.5: count complete tuples on a small (3^4)
/// connected search, including a rejected prefix and a membership
/// with no common generic in its alternatives.
#[test]
fn only_one_complete_joint_witness_is_tested() {
    use crate::Scalar;
    use crate::types::Detail;
    use std::cell::Cell;

    for (extra, first) in [
        (" && any Y in types(Ts) { Y == A || Y == B }", Scalar::I64),
        (
            " && any Y in types(Ts) { Y in {A, B, C, D, i64} }",
            Scalar::I64,
        ),
        (" && !(A == i64)", Scalar::Str),
    ] {
        let program = crate::body::tests::analyse_callback(&format!(
            "module m
             const fn pick<A, B, C, D, ...Ts>(xs: ...Ts) -> i64
                 requires any W in types(Ts) {{ W == A }} && any X in types(Ts) {{ X == B }}
                       && any X in types(Ts) {{ X == C }} && any X in types(Ts) {{ X == D }}
                       && (A == B || C == D){extra} => 1",
        ));
        let module = program.module("m").unwrap();
        let index = module.scope["pick"][0];
        let declaration = &module.declarations[index];
        let Detail::Callable(signature) = &module.details[index] else {
            panic!("expected a function");
        };
        let types = [Scalar::I64, Scalar::Str, Scalar::Bool].map(Type::Scalar);
        let search = Witnesses {
            program: &program,
            declaration,
            generics: &signature.generics,
            packs: &[TypePackArgument::positional(4, types.to_vec())],
            held: &[],
            typer: None,
        };
        let condition = declaration.written_condition(&program).unwrap();
        let mut found = vec![None; signature.generics.len()];
        let trials = Cell::new(0);
        let int = Some(Argument::Type(Type::Scalar(Scalar::I64)));
        search.settle(&condition, &mut found, &|_| {}, &|term, state| {
            // W is checked once per complete tuple. Only the last
            // fixture can refute the first A before the other slots fill.
            if term
                .quantifier_name()
                .is_some_and(|name| name.text.as_ref() == "W")
            {
                trials.set(trials.get() + 1);
            }
            term.predicate() == Some(Predicate::Not) && state[0] == int
        });
        assert_eq!(trials.get(), 1, "{extra}");
        assert_eq!(found[0], Some(Argument::Type(Type::Scalar(first))));
        assert_eq!(found[1..4], vec![int; 3]);
    }
}
