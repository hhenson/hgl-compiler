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
use super::unification::infer;
use crate::declared::{names_parameter, same_type};
use crate::hir::{PackKey, TypePackArgument};
use crate::program::{Binding, Declaration, Program};
use crate::types::{Argument, Constant, ConstantValue, GenericParameter, Type};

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
    let Some(condition) = declaration.written_condition(program) else {
        return false;
    };
    let mut conjuncts = Vec::new();
    positive(&condition, &mut conjuncts);
    conjuncts
        .iter()
        .any(|condition| condition.quantifier_name().is_some())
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
    let mut conjuncts = Vec::new();
    positive(&condition, &mut conjuncts);
    let types = PackTypes::new(generics, packs);
    let known = (&types, held);
    for _ in 0..=generics.len() {
        let before = found.iter().filter(|argument| argument.is_some()).count();
        for condition in &conjuncts {
            if condition.relation() {
                equality(program, condition, generics, known, &[], found);
                continue;
            }
            let (Some(view), Some(body)) =
                (condition.iteration_domain(), condition.iteration_body())
            else {
                continue;
            };
            let Some(name) = condition.quantifier_name() else {
                continue;
            };
            let at = Location::new(declaration.at.file, name.span);
            let Some(elements) = view_elements(program, view, &name.text, generics, packs, found)
            else {
                continue;
            };
            for argument in &elements {
                // GEN-10: the body of an `any` may be a membership in
                // a set of types, which binds as an equality does.
                if equality(program, &body, generics, known, &[(at, argument)], found)
                    || membership(program, &body, generics, known, &[(at, argument)], found)
                {
                    break;
                }
            }
        }
        if found.iter().filter(|argument| argument.is_some()).count() == before {
            break;
        }
    }
}

/// What an `any` over `view` gives its `name`, in order (GEN-10b): the types
/// or the keys of a pack, or the types of a struct's fields, a parent's
/// first (CTRL-15). `None` where that is not known: the pack is not settled,
/// or nothing has resolved the struct yet, which another conjunct may do.
pub(super) fn view_elements(
    program: &Program,
    view: SourceUse,
    name: &str,
    generics: &[GenericParameter],
    packs: &[TypePackArgument],
    found: &[Option<Argument>],
) -> Option<Vec<Argument>> {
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
        return Some(fields.into_iter().map(Argument::Type).collect());
    }
    let (callee, subject) = super::requirements::pack_view(view)?;
    if !unbound(&callee) {
        return None;
    }
    let index = parameter(&subject)?;
    let pack = packs.iter().find(|pack| pack.parameter == index)?;
    if callee.bare_name() == Some("types") {
        return Some(pack.types.iter().cloned().map(Argument::Type).collect());
    }
    let keys = pack.keys.iter().filter_map(|key| {
        let value = match key {
            PackKey::Name(name) => ConstantValue::Str(name.clone()),
            PackKey::Position(position) => ConstantValue::Int(i64::try_from(*position).ok()?),
        };
        Some(Argument::Constant(Constant {
            text: name.to_string(),
            value,
        }))
    });
    Some(keys.collect())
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
/// binds the one unresolved generic as an equality does. The
/// alternatives are taken in the order written, and the first that can
/// hold binds. An alternative binds only where every other part of it
/// is resolved, the T of a `strip_null(T)` it names included, and the
/// unresolved generic stands inside no `strip_null` (GEN-3).
fn membership(
    program: &Program,
    relation: &SourceUse,
    generics: &[GenericParameter],
    (packs, held): (&PackTypes<'_>, &[Location]),
    keys: &[(Location, &Argument)],
    found: &mut [Option<Argument>],
) -> bool {
    let relation = &relation.condition_term();
    if !relation.relation() {
        return false;
    }
    let Some((ref left, ref right)) = relation.predicate_pair() else {
        return false;
    };
    if !right.constraint_set() || relation.predicate() != Some(Predicate::Membership) {
        return false;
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
        return false;
    };
    for alternative in right.parts() {
        let Some(alternative) = written(&alternative, found) else {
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
            return false;
        }
        match unresolved.len() {
            // The alternative is fully resolved: it tests, and binds
            // nothing.
            0 => {
                if same_type(&left, &alternative) == Some(true) {
                    return true;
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
                if !held.contains(&unresolved[0]) {
                    found.clone_from_slice(&trial);
                }
                return true;
            }
            _ => {}
        }
    }
    false
}
