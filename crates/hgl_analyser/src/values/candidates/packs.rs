//! Tuple constraints and argument keys for operator candidates (GEN-32).

use super::*;

/// GEN-32. Only a whole spread checked by bind_tuple_pack carries its
/// keys through the candidate's corresponding named parameter.
pub(super) fn forwarded<'a>(
    signature: &Signature,
    packs: &'a [hir::TypePackArgument],
    slot: usize,
) -> Option<&'a hir::TypePackArgument> {
    let parameter = &signature.parameters[slot];
    if parameter.pack != Some(Pack::Named) {
        return None;
    }
    let generic = type_pack(parameter, &signature.generics)?;
    packs.iter().find(|pack| {
        pack.parameter == generic && pack.key_source.is_some() && pack.forwarded_from.is_some()
    })
}

/// FN-8b, EXPR-2: gives each of the arguments `given` that a pack takes the
/// entry of `packs` that is its own. [`bound`] counts them as they are
/// written, and a callback that names the pack orders it as the callback's
/// parameters are. An argument given by its name is found by that name.
pub(super) fn keyed_places(
    signature: &Signature,
    packs: &[hir::TypePackArgument],
    given: &[Given],
    bound: &[Place],
) -> Vec<Place> {
    let mut places = bound.to_vec();
    for (slot, parameter) in signature.parameters.iter().enumerate() {
        let Some(pack) = type_pack(parameter, &signature.generics)
            .and_then(|generic| packs.iter().find(|pack| pack.parameter == generic))
        else {
            continue;
        };
        let taken: Vec<usize> = (bound.iter().enumerate())
            .filter(|(_, place)| matches!(place, Place::Pack(index, _) if *index == slot))
            .map(|(argument, _)| argument)
            .collect();
        let names = taken.iter().map(|&argument| given[argument].key.name());
        let entries = super::super::shared_packs::entries_by_name(&pack.keys, names);
        for (argument, entry) in taken.into_iter().zip(entries) {
            places[argument] = Place::Pack(slot, entry);
        }
    }
    places
}

/// A candidate with what a call gives it, where, and the result it asks for.
pub(super) type CandidateCall<'c> = (
    &'c Declaration,
    &'c Signature,
    &'c [Given],
    &'c [Place],
    &'c Wanted<'c>,
);

/// GEN-10c, GEN-31: binds the packs that an equality or a default gave
/// after the inputs. The slot of a reflected pack is filled by then.
pub(super) fn capture_solved(
    typer: &Typer<'_>,
    (_, signature, given, bound, wanted): CandidateCall<'_>,
    found: &mut [Option<Argument>],
    type_packs: &mut Vec<hir::TypePackArgument>,
) -> Option<()> {
    let enclosing = &typer.env.signature.generics;
    for pack in super::super::inference::tuple_pack_bindings(&signature.generics, found, enclosing)
    {
        let spread = wanted.named_spread;
        let pack = bind_tuple_pack(typer, signature, (given, bound), spread, false, pack)?;
        type_packs.retain(|other| other.parameter != pack.parameter);
        type_packs.push(pack);
    }
    type_packs.sort_by_key(|pack| pack.parameter);
    Some(())
}

pub(super) fn bind_tuple_pack(
    typer: &Typer<'_>,
    signature: &Signature,
    (given, bound): (&[Given], &[Place]),
    spread: Option<Location>,
    reflected: bool,
    mut pack: hir::TypePackArgument,
) -> Option<hir::TypePackArgument> {
    let (low, high) = typer.call_pack_widths(&pack);
    if let GenericKind::Pack { minimum, maximum } = signature.generics[pack.parameter].kind
        && !super::super::unification::widths_fit((low, high), (minimum, maximum))
    {
        return None;
    }
    // GEN-32, GEN-17a. The tuple supplies types. The arguments
    // supply keys unless a callback names the pack.
    if let Some(slot) = signature.parameters.iter().position(|parameter| {
        parameter.pack == Some(Pack::Named)
            && type_pack(parameter, &signature.generics) == Some(pack.parameter)
    }) {
        let entries = given
            .iter()
            .zip(bound)
            .filter(|(_, place)| place.parameter() == Some(slot))
            .map(|(argument, _)| argument.key.name());
        let count = entries.clone().count() as u64;
        if let Some(source) = spread {
            if count != 0
                || pack.tuple_sources.as_slice() != [source]
                || !matches!(pack.types.as_slice(), [Type::Parameter { at, .. }] if *at == source)
                || !typer.candidate_spread_fits(source, signature, bound, slot)
            {
                return None;
            }
            pack.key_source = Some(source);
        } else {
            if low != count || high != Some(count) {
                return None;
            }
            if !reflected {
                super::super::arguments::capture_named_pack_keys(&mut pack, entries);
            }
        }
    }
    Some(pack)
}
