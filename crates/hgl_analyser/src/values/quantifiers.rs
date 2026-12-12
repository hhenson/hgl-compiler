//! Binding equalities and existential pack constraints (GEN-3, GEN-10).
//!
//! Only positive conjuncts can contribute a binding. A trial is private until
//! both sides are known equal, so a failed earlier pack entry cannot leak
//! its tentative inference into the entry that follows.

use super::SourceUse;
use crate::body::terms::{CollectionMode, Predicate};
use hgl_diagnostics::Location;

use super::dependent_packs::PackTypes;
use super::inference::infer;
use crate::declared::{names_parameter, same_type};
use crate::hir::{PackKey, TypePackArgument};
use crate::program::{Declaration, Program};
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
    let Some(condition) = declaration.written_condition(program) else {
        return;
    };
    let mut conjuncts = Vec::new();
    positive(&condition, &mut conjuncts);
    let types = PackTypes::new(generics, packs);
    for _ in 0..=generics.len() {
        let before = found.iter().filter(|argument| argument.is_some()).count();
        for condition in &conjuncts {
            if condition.relation() {
                equality(program, condition, generics, &types, &[], found);
                continue;
            }
            let mut parts = condition.parts();
            let (Some(view), Some(body)) = (parts.next(), parts.next()) else {
                continue;
            };
            let Some((callee, pack_name)) = super::requirements::pack_view(view) else {
                continue;
            };
            if program.binding_of(callee.owner, callee.used).is_some() {
                continue;
            }
            let Some(parameter) = generics
                .iter()
                .position(|generic| generic.name == pack_name.text())
            else {
                continue;
            };
            let Some(pack) = packs.iter().find(|pack| pack.parameter == parameter) else {
                continue;
            };
            // `any` is a scalar keyword; only the bound name is an Ident.
            let Some(name) = condition.tokens().find(|token| token.is_identifier()) else {
                continue;
            };
            let at = Location::new(declaration.at.file, name.span);
            for (index, ty) in pack.types.iter().enumerate() {
                let argument = if callee.text() == "types" {
                    Argument::Type(ty.clone())
                } else {
                    let value = match &pack.keys[index] {
                        PackKey::Name(name) => ConstantValue::Str(name.clone()),
                        PackKey::Position(position) => {
                            let Ok(position) = i64::try_from(*position) else {
                                continue;
                            };
                            ConstantValue::Int(position)
                        }
                    };
                    Argument::Constant(Constant {
                        text: name.text.to_string(),
                        value,
                    })
                };
                // GEN-10: the body of an `any` may be a membership in
                // a set of types, which binds as an equality does.
                if equality(program, &body, generics, &types, &[(at, &argument)], found)
                    || membership(program, &body, generics, &types, &[(at, &argument)], found)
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

/// GEN-3: only positive conjuncts may contribute an inferred binding.
pub(super) fn positive(node: &SourceUse, conjuncts: &mut Vec<SourceUse>) {
    super::requirements::conjoined_terms(
        node,
        &|part| part.relation() || part.quantifier() == Some(CollectionMode::Any),
        conjuncts,
    )
}

fn equality(
    program: &Program,
    relation: &SourceUse,
    generics: &[GenericParameter],
    packs: &PackTypes<'_>,
    keys: &[(Location, &Argument)],
    found: &mut [Option<Argument>],
) -> bool {
    let relation = &relation.condition_term();
    if !relation.relation() || relation.predicate() != Some(Predicate::Equal) {
        return false;
    }
    let sides: Vec<_> = relation.parts().collect();
    let [left, right] = sides.as_slice() else {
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
    found.clone_from_slice(&trial);
    true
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
    packs: &PackTypes<'_>,
    keys: &[(Location, &Argument)],
    found: &mut [Option<Argument>],
) -> bool {
    let relation = &relation.condition_term();
    if !relation.relation() {
        return false;
    }
    let operands: Vec<_> = relation.parts().collect();
    let [left, right] = operands.as_slice() else {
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
                found.clone_from_slice(&trial);
                return true;
            }
            _ => {}
        }
    }
    false
}
