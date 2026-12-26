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
    alternative: usize,
    state: Vec<Option<Argument>>,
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
    bind_except(program, declaration, generics, packs, &[], found);
}

/// Whether a positive `any` of the `requires` of `declaration` may bind one
/// of its parameters (GEN-10b).
pub(super) fn may_bind(program: &Program, declaration: &Declaration) -> bool {
    !positive_anys(program, declaration).is_empty()
}

/// Positive plain `any` conjuncts of `declaration`'s `requires` (GEN-10b).
pub(super) fn positive_anys(program: &Program, declaration: &Declaration) -> Vec<SourceUse> {
    let Some(condition) = declaration.written_condition(program) else {
        return Vec::new();
    };
    let mut conjuncts = Vec::new();
    positive(&condition, &mut conjuncts);
    conjuncts
        .into_iter()
        .filter(|condition| condition.quantifier_name().is_some())
        .collect()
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

/// All candidate witness bindings offered by a single positive `any` conjunct
/// on `state`, in pack/view element order and then written alternative order
/// (GEN-10b, conditions 1 and 2). `None` when the iteration domain is not yet
/// resolved.
fn offers_for_any(
    program: &Program,
    declaration: &Declaration,
    condition: &SourceUse,
    generics: &[GenericParameter],
    (packs, held): (&[TypePackArgument], &[Location]),
    state: &[Option<Argument>],
) -> Option<(Vec<AnyOffer>, bool)> {
    let (view, body, name) = (
        condition.iteration_domain()?,
        condition.iteration_body()?,
        condition.quantifier_name()?,
    );
    let (elements, mut complete) =
        view_elements_with_completeness(program, view, &name.text, generics, packs, state)?;
    let at = Location::new(declaration.at.file, name.span);
    let types = PackTypes::new(generics, packs);
    let mut offers = Vec::new();
    for argument in &elements {
        let (matches, all_checked) = body_offers(
            program,
            &body,
            generics,
            (&types, held),
            &[(at, argument)],
            state,
        );
        complete &= all_checked;
        for offer in matches {
            if !offers
                .iter()
                .any(|existing: &AnyOffer| existing.state == offer.state)
            {
                offers.push(offer);
            }
        }
    }
    Some((offers, complete))
}

/// The rank `(element_index, alternative_index)` of `state` on a positive
/// `any` conjunct, or `None` if its domain is resolved and no element holds
/// with `state` (GEN-10b, condition 5).
fn rank_for_any(
    program: &Program,
    declaration: &Declaration,
    condition: &SourceUse,
    generics: &[GenericParameter],
    packs: &[TypePackArgument],
    state: &[Option<Argument>],
) -> Option<(usize, usize)> {
    let (Some(view), Some(body), Some(name)) = (
        condition.iteration_domain(),
        condition.iteration_body(),
        condition.quantifier_name(),
    ) else {
        return Some((0, 0));
    };
    let Some((elements, _)) =
        view_elements_with_completeness(program, view, &name.text, generics, packs, state)
    else {
        return Some((0, 0));
    };
    let at = Location::new(declaration.at.file, name.span);
    let types = PackTypes::new(generics, packs);
    for (elem_idx, argument) in elements.iter().enumerate() {
        if let Some(offer) = body_offers(
            program,
            &body,
            generics,
            (&types, &[]),
            &[(at, argument)],
            state,
        )
        .0
        .into_iter()
        .find(|offer| !extends(state, &offer.state))
        {
            // GEN-10b.5: rank this binding, never an extension of it.
            return Some((elem_idx, offer.alternative));
        }
    }
    None
}

/// Select the unique winning binding across `surviving` states that is ranked
/// first by every positive `any` conjunct, leaving disagreeing `any`-bound
/// generics unresolved (GEN-3c condition 3, GEN-10b condition 5).
pub(super) fn select_agreed_binding(
    program: &Program,
    declaration: &Declaration,
    anys: &[SourceUse],
    generics: &[GenericParameter],
    packs: &[TypePackArgument],
    base: &[Option<Argument>],
    surviving: &[Vec<Option<Argument>>],
) -> Option<Vec<Option<Argument>>> {
    if surviving.is_empty() {
        return None;
    }
    if surviving.len() == 1 {
        return Some(surviving[0].clone());
    }
    let ranks: Vec<Vec<(usize, usize)>> = surviving
        .iter()
        .map(|state| {
            anys.iter()
                .map(|any| {
                    rank_for_any(program, declaration, any, generics, packs, state)
                        .unwrap_or((usize::MAX, usize::MAX))
                })
                .collect()
        })
        .collect();
    let min_ranks: Vec<(usize, usize)> = (0..anys.len())
        .map(|any_idx| {
            ranks
                .iter()
                .map(|row| row[any_idx])
                .min()
                .unwrap_or((usize::MAX, usize::MAX))
        })
        .collect();
    let universal: Vec<&Vec<Option<Argument>>> = surviving
        .iter()
        .zip(&ranks)
        .filter_map(|(state, row)| (*row == min_ranks).then_some(state))
        .collect();
    if universal.len() == 1 {
        return Some(universal[0].clone());
    }
    let pool: Vec<&Vec<Option<Argument>>> = if !universal.is_empty() {
        universal
    } else {
        surviving.iter().collect()
    };
    let mut merged = base.to_vec();
    for slot in 0..generics.len() {
        if merged[slot].is_some() {
            continue;
        }
        let first = &pool[0][slot];
        if first.is_some() && pool[1..].iter().all(|other| &other[slot] == first) {
            merged[slot] = first.clone();
        }
    }
    Some(merged)
}

/// [`bind`], which leaves each parameter at one of `held` unresolved: what an
/// argument still to settle may say of it comes first (GEN-12). A conjunct
/// that would bind one binds nothing, and every other binds as it does.
pub(super) fn bind_except(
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
    bind_type_equalities(program, declaration, generics, packs, held, found);
    let anys = positive_anys(program, declaration);
    if anys.is_empty() {
        return;
    }
    let mut conjuncts = Vec::new();
    positive(&condition, &mut conjuncts);
    let types = PackTypes::new(generics, packs);
    let type_refuted = |state: &[Option<Argument>]| -> bool {
        for term in &conjuncts {
            if term.relation() && type_relation_refuted(program, term, generics, &types, state) {
                return true;
            }
        }
        anys.iter().any(|any| {
            let (Some(view), Some(name)) = (any.iteration_domain(), any.quantifier_name()) else {
                return false;
            };
            if let Some((_, true)) =
                view_elements_with_completeness(program, view, &name.text, generics, packs, state)
            {
                rank_for_any(program, declaration, any, generics, packs, state).is_none()
            } else {
                false
            }
        })
    };
    let (candidates, _) = explore_any_witnesses(
        program,
        declaration,
        &anys,
        generics,
        (packs, held),
        found,
        &mut |state| {
            bind_type_equalities(program, declaration, generics, packs, held, state);
        },
    );
    let surviving: Vec<_> = candidates
        .into_iter()
        .filter(|state| !type_refuted(state))
        .collect();
    if let Some(chosen) = select_agreed_binding(
        program,
        declaration,
        &anys,
        generics,
        packs,
        found,
        &surviving,
    ) {
        found.clone_from_slice(&chosen);
    }
}

/// GEN-10b.5: if the whole condition consists of independent pack
/// equalities, each first match wins regardless of the others. Avoid
/// constructing the Cartesian product of those choices.
fn independent_witnesses(
    program: &Program,
    declaration: &Declaration,
    anys: &[SourceUse],
    generics: &[GenericParameter],
    evidence: (&[TypePackArgument], &[Location]),
    base: &[Option<Argument>],
) -> Option<Vec<Option<Argument>>> {
    if anys.len() < 2 {
        return None;
    }
    let condition = declaration.written_condition(program)?;
    let mut terms = Vec::new();
    super::requirements::conjoined_terms(
        &condition,
        &|term| term.predicate() != Some(Predicate::And),
        &mut terms,
    );
    if terms.len() != anys.len() {
        return None;
    }
    let mut chosen = base.to_vec();
    for any in anys {
        super::requirements::pack_view(any.iteration_domain()?)?;
        let body = any.iteration_body()?.condition_term();
        if body.predicate() != Some(Predicate::Equal) {
            return None;
        }
        let mut open = generics.iter().enumerate().filter(|(index, generic)| {
            base[*index].is_none()
                && !matches!(generic.kind, GenericKind::Pack { .. })
                && body_mentions_generic(program, &body, generic.at)
        });
        let (index, _) = open.next()?;
        if open.next().is_some() || chosen[index].is_some() {
            return None;
        }
        let (offers, true) = offers_for_any(program, declaration, any, generics, evidence, base)?
        else {
            return None;
        };
        chosen[index] = Some(offers.first()?.state[index].clone()?);
    }
    Some(chosen)
}

/// Explores combinations of bindings offered by `anys`, closing each step
/// under `close` (`&&`-order invariant). Also returns `true` when at least one
/// `any` constrained an open generic and every `any` domain was completely
/// known without leaving an unconstrained 0-unknown satisfaction path.
pub(super) fn explore_any_witnesses(
    program: &Program,
    declaration: &Declaration,
    anys: &[SourceUse],
    generics: &[GenericParameter],
    (packs, held): (&[TypePackArgument], &[Location]),
    base: &[Option<Argument>],
    close: &mut dyn FnMut(&mut [Option<Argument>]),
) -> (Vec<Vec<Option<Argument>>>, bool) {
    if let Some(chosen) =
        independent_witnesses(program, declaration, anys, generics, (packs, held), base)
    {
        return (vec![chosen], true);
    }
    let mut leaves: Vec<Vec<Option<Argument>>> = Vec::new();
    let mut worklist: Vec<Vec<Option<Argument>>> = vec![base.to_vec()];
    let mut visited = Vec::new();
    let mut exhaustive = !anys.is_empty();
    let mut any_offered = false;

    while let Some(state) = worklist.pop() {
        let mut per_any = Vec::new();
        for any in anys {
            let Some((offers, complete)) =
                offers_for_any(program, declaration, any, generics, (packs, held), &state)
            else {
                exhaustive = false;
                continue;
            };
            if !complete {
                exhaustive = false;
            }
            let has_progress = offers.iter().any(|offer| extends(&state, &offer.state));
            let has_unchanged = offers.iter().any(|offer| !extends(&state, &offer.state));
            if has_progress {
                let first_slot = offers
                    .iter()
                    .find_map(|offer| {
                        (0..generics.len())
                            .find(|&g| state[g].is_none() && offer.state[g].is_some())
                    })
                    .unwrap_or(generics.len());
                // GEN-10b: only a fully explored domain can rule out
                // witnesses offered by a different conjunct.
                let strict = complete
                    && !has_unchanged
                    && any.iteration_body().is_some_and(|body| {
                        generics
                            .iter()
                            .zip(&state)
                            .filter(|(g, v)| {
                                v.is_none()
                                    && !matches!(g.kind, GenericKind::Pack { .. })
                                    && body_mentions_generic(program, &body, g.at)
                            })
                            .count()
                            <= 1
                    });
                per_any.push((strict, offers, has_unchanged, first_slot));
            } else if has_unchanged
                && state
                    .iter()
                    .zip(generics)
                    .any(|(v, g)| v.is_none() && !matches!(g.kind, GenericKind::Pack { .. }))
                && let Some(body) = any.iteration_body()
                && generics
                    .iter()
                    .zip(&state)
                    .any(|(g, v)| v.is_none() && body_mentions_generic(program, &body, g.at))
            {
                exhaustive = false;
            }
        }

        if per_any.is_empty() {
            leaves.push(state);
            continue;
        }

        any_offered = true;
        // Prefer fail-first `any`s that have no 0-unknown bypass and no
        // multi-unknown skipped alternatives, ordered canonically by the
        // generic parameter index they bind (never by `&&` operand order).
        let strict: Vec<_> = per_any.iter().filter(|branch| branch.0).collect();

        let branching_order = strict.is_empty();
        let next_offers: Vec<Vec<Option<Argument>>> = if let Some(min_key) = strict
            .iter()
            .map(|(_, offers, _, slot)| (offers.len(), *slot))
            .min()
        {
            let mut chosen = Vec::new();
            for (_, offers, _, slot) in strict {
                if (offers.len(), *slot) == min_key {
                    for offer in offers {
                        if !chosen.contains(&offer.state) {
                            chosen.push(offer.state.clone());
                        }
                    }
                }
            }
            chosen
        } else {
            let mut union = Vec::new();
            let all_have_unchanged = per_any.iter().all(|(_, _, u, _)| *u);
            if all_have_unchanged {
                union.push(state.clone());
            }
            for (_, offers, _, _) in &per_any {
                for offer in offers {
                    if extends(&state, &offer.state) && !union.contains(&offer.state) {
                        union.push(offer.state.clone());
                    }
                }
            }
            union
        };

        for mut next in next_offers {
            if !extends(&state, &next) {
                leaves.push(next);
                continue;
            }
            close(&mut next);
            // Each edge fills at least one slot. Only the union can
            // reach the same assignment by different binding orders.
            // Never rank an unexpanded assignment as a finished trial.
            if branching_order {
                if visited.contains(&next) {
                    continue;
                }
                visited.push(next.clone());
            }
            worklist.push(next);
        }
    }

    (leaves, exhaustive && any_offered)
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
        let map: Vec<_> = generics
            .iter()
            .zip(found)
            .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
            .collect();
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
