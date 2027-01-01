//! The quantifiers over a pack or the fields of a struct, and one pass of
//! `each E in types(Ps)` or `any E in types(Ps)`, and of the
//! same over `field_types(T)`: the quantifier's body with its name bound
//! to one type (GEN-10). Part of the `requires` evaluator ([`super`]).

use super::*;
use crate::values::operands::SourceOperands;

/// GEN-10: the body of a quantifier with its name bound to `ty`, which
/// is `entry` of a type pack where the quantifier visits one.
pub(super) fn type_pass(
    body: &SourceUse,
    of: &Condition,
    scope: &PackScope<'_>,
    keys: &[ConstraintKey<'_>],
    (bound, ty): (&TokenSite, &Type),
    entry: Option<(Location, usize)>,
) -> Option<bool> {
    let bound_at = Location::new(scope.file, bound.span);
    let mut nested = keys.to_vec();
    nested.push(ConstraintKey {
        name: bound.text.as_ref(),
        at: bound_at,
        argument: Argument::Type(ty.clone()),
        entry: entry.map(|(pack, position)| PackEntry {
            name: bound_at,
            pack,
            position,
            key: None,
        }),
        exact: true,
        named: None,
    });
    let type_of = |name: &str| {
        if name == bound.text.as_ref() {
            (whole(ty) && !names_parameter(ty)).then(|| ty.clone())
        } else {
            (of.type_of)(name)
        }
    };
    let written = |operand: &SourceUse| {
        if operand.named_type()
            && matches!(
                of.program.binding_of(operand.owner, operand.used),
                Some(Binding::Local { at, .. }) if *at == bound_at
            )
        {
            type_of(bound.text.as_ref())
        } else {
            (scope.annotation)(operand, &nested).or_else(|| (of.annotation)(operand))
        }
    };
    let here = Condition {
        type_of: &type_of,
        annotation: &written,
        ..*of
    };
    holds_with_packs(body, &here, Some(scope), &nested)
}

/// GEN-7c, GEN-10a: an unknown pack may supply an entry, but the
/// conditions independent of that entry must still permit a witness.
/// Test one symbolic entry, leaving only what needs it to the instance.
pub(super) fn reflected_witness(
    node: &SourceUse,
    of: &Condition,
    scope: &PackScope<'_>,
    keys: &[ConstraintKey<'_>],
) -> Option<bool> {
    let bound = node.quantifier_name()?;
    let at = Location::new(scope.file, bound.span);
    let body = node.iteration_body()?;
    let (view, _) = pack_view(node.iteration_domain()?)?;
    if view.bare_name() == Some("arg_keys") {
        return holds_with_packs(&body, of, Some(scope), keys);
    }
    let ty = Type::Parameter {
        at,
        name: bound.text.to_string(),
    };
    type_pass(&body, of, scope, keys, (bound, &ty), None)
}

/// GEN-10: test every selected type, with the quantifier's name bound
/// to that member. One false test settles the verdict even where
/// another is untold. An empty pack has no false or untold test.
pub(super) fn each_holds(
    node: &SourceUse,
    of: &Condition,
    scope: &PackScope<'_>,
    keys: &[ConstraintKey<'_>],
) -> Option<bool> {
    let existential = node.quantifier() == Some(CollectionMode::Any);
    let bound = node.quantifier_name()?;
    let iterable = node.iteration_domain()?;
    let body = node.iteration_body()?;
    if let Some((_, subject)) = field_view(iterable.clone()) {
        // GEN-10: the type the view is of: a name an enclosing
        // quantifier binds, or a generic parameter of the declaration.
        // `alias::Row` is only a declaration of the module aliased.
        let name = subject.bare_name();
        let ty = name
            .and_then(|name| {
                keys.iter()
                    .rev()
                    .find(|key| key.name == name)
                    .and_then(|key| match &key.argument {
                        Argument::Type(ty) => Some(ty.clone()),
                        Argument::Constant(_) | Argument::NoResult => None,
                    })
            })
            .or_else(|| name.and_then(|name| (of.type_of)(name)))
            .or_else(|| (scope.named)(&subject))?;
        // "Over a type that is no struct neither quantifier holds."
        let Some(types) = field_types(of.program, &ty)? else {
            return Some(false);
        };
        let mut held = Some(!existential);
        for ty in &types {
            match after_unresolved(Some(scope), held.is_none(), || {
                type_pass(&body, of, scope, keys, (bound, ty), None)
            }) {
                Some(value) if value == existential => return Some(value),
                Some(_) => {}
                None => held = None,
            }
        }
        return held;
    }
    let (view, pack) = pack_view(iterable)?;
    let pack_at = match of.program.binding_of(pack.owner, pack.used) {
        Some(Binding::Local { at, .. }) => Some(*at),
        _ => None,
    };
    let pack = (scope.pack)(&view, &pack)?;
    let mut held = Some(!existential);
    if view.bare_name() == Some("arg_keys") {
        return keys_hold(node, of, scope, keys, (pack_at, pack));
    }
    // GEN-17: reflection keeps the ordinary inputs after the template's
    // fixed slots. A trial supplies only what comes after those inputs.
    let reflected = pack.forwarded_from.is_some() && !pack.holds_its_source();
    let suffix = scope
        .suffixes
        .iter()
        .find(|trial| trial.parameter == pack.parameter);
    let extra = suffix.into_iter().flat_map(|trial| &trial.types);
    let fixed = PackScope {
        // The unlisted type's trial answers apply only to the suffix.
        deferred: &[],
        ..*scope
    };
    for (position, ty) in pack.types.iter().chain(extra).enumerate() {
        let scope = if suffix.is_some() && position < pack.types.len() {
            &fixed
        } else {
            scope
        };
        let stands_for = ty;
        let (source, ty) = pack.element_source(ty);
        let bounds = source.and_then(|at| type_pack_bounds(of.program, at));
        if bounds.is_some_and(|(_, maximum)| maximum == Some(0)) {
            continue;
        }
        // GEN-7c.2: the caller's `requires` answers for a pack of its own.
        if stated_of(node, scope, (source, stands_for)) {
            if existential {
                return Some(true);
            }
            continue;
        }
        let entry = pack_at.map(|pack| (pack, position));
        let optional = source.is_some()
            && bounds.is_none_or(|(minimum, _)| minimum == 0)
            && !visiting(keys, pack_at, position);
        match after_unresolved(Some(scope), held.is_none() || optional, || {
            type_pass(&body, of, scope, keys, (bound, ty), entry)
        }) {
            Some(value) if value == existential => {
                // A decisive any-true or each-false answer needs an
                // actual element. A symbolic pack may still be empty.
                if optional {
                    held = None;
                } else {
                    return Some(value);
                }
            }
            Some(_) => {}
            None => held = None,
        }
    }
    // A fixed witness or counterexample returned above. Otherwise the
    // result still depends on the untried suffix (GEN-10a).
    held.filter(|_| {
        !reflected
            || suffix.is_some()
            || pack
                .forwarded_from
                .is_some_and(|source| (scope.caller_pack)(source).is_empty())
    })
}

/// GEN-7c.2: whether the caller states what the quantifier `node` asks of the
/// entries of its pack `source`, for which `marker` stands in the callee's. A
/// pattern written for the pack gives types that the caller does not speak of.
fn stated_of(
    node: &SourceUse,
    scope: &PackScope<'_>,
    (source, marker): (Option<Location>, &Type),
) -> bool {
    matches!(marker, Type::Parameter { .. })
        && source.is_some_and(|source| scope.stated_entries.contains(&(node.site(), source)))
}

/// GEN-10a, GEN-17a: an enclosing pass over either view witnesses this
/// entry on this pass only. A different splice in the pack may still be
/// empty, and the witness tells us nothing about the spelling of its key.
fn visiting(keys: &[ConstraintKey<'_>], pack: Option<Location>, position: usize) -> bool {
    keys.iter().any(|key| {
        key.entry
            .as_ref()
            .is_some_and(|entry| Some(entry.pack) == pack && entry.position == position)
    })
}

/// GEN-10, GEN-17: the same over the keys of `pack`, the callee's at `pack_at`.
fn keys_hold(
    node: &SourceUse,
    of: &Condition,
    scope: &PackScope<'_>,
    keys: &[ConstraintKey<'_>],
    (pack_at, pack): (Option<Location>, &hir::TypePackArgument),
) -> Option<bool> {
    let existential = node.quantifier() == Some(CollectionMode::Any);
    let bound = node.quantifier_name()?;
    let body = node.iteration_body()?;
    let mut held = Some(!existential);
    let at = Location::new(scope.file, bound.span);
    let exact = pack_keys::exact(pack);
    // GEN-32: the call may give each of the types its key.
    let names = !pack.keys_from_arguments && (scope.takes_names)(pack);
    let named = (!exact && names)
        .then(|| Some(pack_keys::NameKey::of(of.program, pack_at?, pack)))
        .flatten();
    // GEN-10a: an empty pack has no passes. For a mixed capture, keep
    // the representative keys aligned with the types used by projection.
    if !exact
        && !pack.keys_from_arguments
        && pack.types.iter().all(|ty| {
            pack.element_source(ty)
                .0
                .is_some_and(|source| (scope.caller_pack)(source).is_empty())
        })
    {
        return held;
    }
    if let Some((operand, present)) = pack_keys::quantified_operand(node) {
        let asked = constraint_key(&operand, keys);
        // GEN-17: a representative key cannot witness membership. A name that
        // is not known can, where the pack is known to have it.
        if asked.is_some_and(|key| !key.exact && key.named.is_none()) {
            return None;
        }
        if (!exact || asked.is_some_and(|key| key.named.is_some()))
            && let Some(value @ (ConstantValue::Int(_) | ConstantValue::Str(_))) =
                constraint_constant(&operand, asked, of, Some(scope))
        {
            let has = pack_keys::asked_key((of.program, scope), (pack_at?, pack), (&value, asked));
            return has.map(|has| has == present);
        }
    }
    let mut nested = keys.to_vec();
    let fixed = pack_keys::reflected_prefix(pack).len();
    for (position, key) in pack.keys.iter().enumerate() {
        // GEN-17a: fixed callback inputs keep their positions. A written
        // argument beside a spread has a known key only if named.
        let marker = pack.types.get(position);
        let source = marker.and_then(|ty| pack.element_source(ty).0);
        if marker.is_some_and(|marker| stated_of(node, scope, (source, marker))) {
            if existential {
                return Some(true);
            }
            continue;
        }
        let written = source.is_none()
            && !pack.keys_from_arguments
            && (matches!(key, hir::PackKey::Name(_)) || position < fixed);
        let value = match key {
            hir::PackKey::Name(name) => ConstantValue::Str(name.clone()),
            hir::PackKey::Position(position) => ConstantValue::Int(i64::try_from(*position).ok()?),
        };
        nested.push(ConstraintKey {
            name: bound.text.as_ref(),
            at,
            argument: Argument::Constant(Constant {
                text: bound.text.as_ref().to_string(),
                value,
            }),
            // GEN-17: the pass's key names an entry of the pack, which
            // the nullable-tie replay reads as it reads the pack.
            entry: pack_at.map(|pack| PackEntry {
                name: at,
                pack,
                position,
                key: Some(key.clone()),
            }),
            exact: exact || written,
            named: named.filter(|_| !written),
        });
        // GEN-17: written operands such as Field<key> take this
        // pass's key before falling back to an enclosing type binding.
        let annotation = |operand: &SourceUse| {
            (scope.annotation)(operand, &nested).or_else(|| (of.annotation)(operand))
        };
        let here = Condition {
            annotation: &annotation,
            ..*of
        };
        let empty = |at| (scope.caller_pack)(at).lengths().0 == 0;
        // GEN-10a, GEN-17a: a length trial expands the type view but
        // keeps a single symbolic key for the whole named source. Every
        // type pass witnesses that key, including passes after the first.
        let witnessed = visiting(keys, pack_at, position)
            || pack.types.len() == 1
                && pack.key_source.is_some()
                && keys.iter().any(|key| {
                    key.entry
                        .as_ref()
                        .is_some_and(|entry| Some(entry.pack) == pack_at && entry.key.is_none())
                });
        let optional = !pack.keys_from_arguments && source.is_some_and(empty) && !witnessed;
        let checked = after_unresolved(Some(scope), held.is_none() || optional, || {
            holds_with_packs(&body, &here, Some(scope), &nested)
        });
        nested.pop();
        match checked {
            // As for a type: it needs an entry, which a pack may not have.
            Some(value) if value == existential => {
                if !optional {
                    return Some(value);
                }
                held = None;
            }
            Some(_) => {}
            None => held = None,
        }
    }
    held
}
