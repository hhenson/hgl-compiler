//! The results that an operator's `requires` lists by types the call writes,
//! as `O in {T, result<T, error>}` does, and which of them a candidate is
//! asked for (GEN-5c, GEN-1a). Part of [`super`].

use super::*;

impl<'a> Typer<'a> {
    /// The requested outputs to try a candidate with, in order. GEN-5c,
    /// condition 5: where the operator's result is a parameter that the call
    /// does not write, those its `requires` lists by types the call writes.
    /// `None` is the output with no listed one, which is all there is for a
    /// callback and a required call: those ask for a whole signature (FN-17,
    /// GEN-16). `bare` says that the candidate's result is a type parameter
    /// alone, which its place and arguments are asked for first.
    pub(super) fn requested_outputs<'r>(
        &self,
        reading: &AdmissionReading<'r, 'a>,
        signature: &Signature,
        bare: bool,
    ) -> Vec<Option<&'r Type>> {
        let wanted = reading.wanted;
        let asks = !wanted.explicit_result
            && wanted.callback.is_none()
            && !reading.options.requirement_probe
            && signature.result.as_ref().is_some_and(names_parameter)
            && self.lists_a_written_type(reading.operator, reading.public, wanted.said);
        let among = wanted.among.as_deref().filter(|_| asks).unwrap_or_default();
        let mut outputs: Vec<_> = among.iter().map(Some).collect();
        if outputs.is_empty() || !bare && wanted.place.is_some() {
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
    /// result is the listed one, and `decided` says that its place or its
    /// arguments made it another.
    pub(super) fn output_settled(
        &mut self,
        tried: &BoundCandidate<'_, 'a>,
        (bare, place): (bool, Option<&Type>),
        asked: &Option<(Vec<Argument>, Vec<hir::TypePackArgument>)>,
        decided: bool,
    ) -> bool {
        match asked {
            // A place can still tell it from a later one (GEN-2b).
            Some(_) if !bare => place.is_none(),
            Some((generics, type_packs)) => {
                self.requires_known((tried.module, tried.declaration), generics, type_packs)
            }
            None => decided,
        }
    }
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
