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
        pack.parameter == generic && pack.keys_forwarded && pack.forwarded_from.is_some()
    })
}

pub(super) fn bind_tuple_pack(
    typer: &Typer<'_>,
    signature: &Signature,
    (given, bound): (&[Given], &[Place]),
    spread: Option<Location>,
    reflected: bool,
    mut pack: hir::TypePackArgument,
) -> Option<hir::TypePackArgument> {
    if !super::super::inference::tuple_pack_fits(
        &pack,
        &signature.generics[pack.parameter],
        &typer.env.signature.generics,
        typer.env.program,
    ) {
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
        let (low, high) =
            tuple_pack_cardinality(&pack, &typer.env.signature.generics, typer.env.program);
        if let Some(source) = spread {
            if count != 0
                || pack.tuple_sources.as_slice() != [source]
                || !matches!(pack.types.as_slice(), [Type::Parameter { at, .. }] if *at == source)
                || !typer.candidate_spread_fits(source, signature, bound, slot)
            {
                return None;
            }
            pack.keys_forwarded = true;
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
