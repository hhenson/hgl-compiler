//! The results that an operator's `requires` lists by types the call writes,
//! as `O in {T, result<T, error>}` does, and which of them a candidate is
//! asked for (GEN-5c, GEN-1a). Part of [`super`].

use super::*;

impl<'a> Typer<'a> {
    /// The requested outputs to try a candidate with, in order. GEN-5c,
    /// condition 5: where the operator's result is a parameter that the call
    /// does not write, those its `requires` lists by types the call writes.
    /// The place is then no more than checked against the result.
    ///
    /// `None` is the output with no listed one, whose place is asked before
    /// the arguments. It is all there is for a callback and a required call,
    /// which ask for a whole signature (FN-17, GEN-16). It is also the last
    /// one where the candidate's result is a type parameter alone, `bare`,
    /// that a parameter names too: the place then says what an argument is
    /// taken as, an integer literal as an `f64` (GEN-2b, condition 2).
    pub(super) fn requested_outputs<'r>(
        &self,
        reading: &AdmissionReading<'r, 'a>,
        signature: &Signature,
        bare: bool,
    ) -> Vec<Option<&'r Type>> {
        let wanted = reading.wanted;
        let own: Vec<_> = signature.generics.iter().map(|one| one.at).collect();
        let asks = !wanted.explicit_result
            && wanted.callback.is_none()
            && !reading.options.requirement_probe
            && (signature.result.as_ref()).is_some_and(|result| mentions(result, &own))
            && self.lists_a_written_type(reading.operator, reading.public, wanted.said);
        let Some(among) = wanted.among.as_deref().filter(|_| asks) else {
            return vec![None];
        };
        if !bare {
            // The first type that the result can be is the one asked for.
            let mut outputs = Vec::new();
            for listed in among {
                let can_be = can_be(signature, listed);
                if can_be != Some(false) {
                    outputs.push(Some(listed));
                }
                if can_be == Some(true) {
                    break;
                }
            }
            return outputs;
        }
        let mut outputs: Vec<_> = among.iter().map(Some).collect();
        let named = bare_result(signature).map(|index| own[index]);
        if wanted.place.is_some()
            && (signature.parameters.iter())
                .any(|parameter| mentions(&parameter.ty, named.as_slice()))
        {
            outputs.push(None);
        }
        outputs
    }

    /// Whether a membership of the operator's result names a type parameter
    /// that the call writes, `said`: the `T` of `O in {T, result<T, error>}`.
    fn lists_a_written_type(
        &self,
        operator: OperatorRef,
        public: &Signature,
        said: Option<&[Option<Argument>]>,
    ) -> bool {
        let written: Vec<Location> = (public.generics.iter())
            .zip(said.unwrap_or_default())
            .filter(|(_, said)| matches!(said, Some(Argument::Type(_))))
            .map(|(generic, _)| generic.at)
            .collect();
        !written.is_empty()
            && (self.result_memberships(operator, public).iter().flatten())
                .flat_map(SourceUse::parts)
                .filter_map(|member| self.env.program.written_of(member.owner, member.used))
                .any(|member| mentions(&member.ty, &written))
    }

    /// Whether a candidate's own `requires` is known to hold with these
    /// generic arguments. One that states none holds.
    fn requires_known(
        &mut self,
        (module, declaration): (usize, usize),
        generics: &[Argument],
        type_packs: &[hir::TypePackArgument],
    ) -> bool {
        self.requires_told_with_options(
            (module, declaration),
            (generics, type_packs),
            (&[], &[]),
            &[],
            None,
        )
        .is_none_or(|(_, held, _)| held == Some(true))
    }

    /// Whether no later listed result is tried where this one did not admit
    /// the candidate. `asked` holds the candidate's arguments where its
    /// result is the listed one, and `decided` says that its arguments made
    /// it another.
    pub(super) fn output_settled(
        &mut self,
        tried: &BoundCandidate<'_, 'a>,
        bare: bool,
        asked: &Option<(Vec<Argument>, Vec<hir::TypePackArgument>)>,
        decided: bool,
    ) -> bool {
        match asked {
            Some((generics, type_packs)) => {
                !bare
                    || self.requires_known((tried.module, tried.declaration), generics, type_packs)
            }
            None => decided,
        }
    }
}

/// GEN-5c, condition 5: whether a candidate's result can be `listed`, that
/// type itself. `None` where the type alone does not say one of the
/// parameters the result names, as a pack's types: the arguments tell.
fn can_be(signature: &Signature, listed: &Type) -> Option<bool> {
    let result = signature.result.as_ref()?;
    let generics = &signature.generics;
    let mut found = vec![None; generics.len()];
    infer(result, listed, generics, &mut found);
    let mut map = Vec::new();
    for (generic, found) in generics.iter().zip(&found) {
        if mentions(result, &[generic.at]) {
            if matches!(generic.kind, GenericKind::Pack { .. }) {
                return None;
            }
            map.push((generic.at, found.as_ref()?));
        }
    }
    let own: Vec<_> = generics.iter().map(|generic| generic.at).collect();
    Some(placed(substitute_within(result, &map), &own) == *listed)
}

/// The one destination that core's two permitted enum results share.
pub(super) fn enum_conversion_destination<'a>(one: &'a Type, two: &'a Type) -> Option<&'a Type> {
    match (one, two) {
        (destination, Type::Result { value, error })
        | (Type::Result { value, error }, destination)
            if **error == Type::Error
                && destination == value.as_ref()
                && matches!(
                    destination,
                    Type::Named {
                        kind: NamedKind::Enum,
                        ..
                    } | Type::Parameter { .. }
                        | Type::PackMember { .. }
                ) =>
        {
            Some(destination)
        }
        _ => None,
    }
}

/// The position of the type parameter that a candidate's result is, where
/// it is one and nothing more.
pub(super) fn bare_result(signature: &Signature) -> Option<usize> {
    bare_parameter(signature.result.as_ref()?, &signature.generics)
}

/// GEN-5c, condition 5: a listed result is that type itself, and binds a
/// result with a structure of its own before the place does. A parameter
/// alone takes it last, where nothing else says what it is: that one is
/// given back, by its position, with the type.
pub(super) fn bind_listed<'t>(
    listed: Option<&'t Type>,
    signature: &Signature,
    found: &mut [Option<Argument>],
) -> Option<(usize, &'t Type)> {
    let (listed, result) = listed.zip(signature.result.as_ref())?;
    let open = bare_result(signature);
    if open.is_none() {
        infer(result, listed, &signature.generics, found);
    }
    Some((open?, listed))
}
