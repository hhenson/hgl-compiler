//! Bind a candidate’s parameters and choose how it reads each argument (GEN-5).

use super::*;

impl<'a> Typer<'a> {
    /// Gives each argument its place in a candidate, with which of the
    /// candidate's generic parameters the operator's `requires` decides.
    /// `None` where the arguments have no such places.
    pub(super) fn bind_candidate<'r>(
        &self,
        reading: &AdmissionReading<'_, 'a>,
        (module, declaration, signature): Candidate<'a>,
        given: &'r [Given],
    ) -> Option<(BoundCandidate<'r, 'a>, Vec<bool>)> {
        let declared_in = &self.env.program.modules[module];
        let candidate = &declared_in.declarations[declaration];
        let dependent = dependent_slot(declared_in, signature);
        let bound = bound(signature, reading.public, given, dependent)?;
        // ERR-14 and ERR-15: a checked child's ordinary type is the
        // child's value. A candidate that declares a result slot can
        // take the failure whole. A bare generic does not infer that
        // slot just because the child can fail when read.
        let mut with_results = Cow::Borrowed(given);
        for (position, (argument, place)) in given.iter().zip(&bound).enumerate() {
            let Some(index) = place.parameter() else {
                continue;
            };
            // TST-3, TST-16: a value candidate sees the trace's ordinary
            // publication list during inference and admission.
            if candidate.kind.role() == Some(Role::Value)
                && super::super::held::trace_result(&argument.value)
            {
                let argument = &mut with_results.to_mut()[position];
                argument.value = super::super::held::publications(argument.value.clone());
                argument.explicit = None;
                continue;
            }
            let expected = &signature.parameters[index].ty;
            if argument.reads_child()
                && matches!(expected, Type::Result { error, .. } if **error == Type::Error)
                && let Some(result) = checked_child_result(&argument.value)
                && (names_parameter(expected) || self.admits(expected, &result.ty))
            {
                with_results.to_mut()[position].value = result;
            }
        }
        // FN-17: a static argument takes a declared function slot.
        // Inference cannot turn an ordinary parameter into that slot.
        // A pack declared for a callback takes one for the callback's
        // own function parameter, as its call would (FN-8).
        if with_results.iter().zip(&bound).any(|(given, place)| {
            matches!(given.ty(), Type::Function(_))
                && !matches!(place, Place::Parameter(index) if matches!(signature.parameters[*index].ty, Type::Function(_)))
                && !matches!(place, Place::Pack(index, _) if Some(*index) == dependent)
        }) {
            return None;
        }
        let condition = candidate.requirement(self.env.program);
        let (publicly_decided, payload_parameters) =
            self.decided_parameters(reading, signature, condition.as_ref());
        let tried = BoundCandidate {
            module,
            declaration,
            signature,
            declared_in,
            candidate,
            bound,
            given: with_results,
            condition,
            payload_parameters,
        };
        Some((tried, publicly_decided))
    }
}

/// The nullable type that the arguments, in declared order, decide for the
/// generic parameter at `index` (GEN-2b), or `None` where they decide another.
pub(super) fn nullable_input(
    signature: &Signature,
    (given, bound): (&[Given], &[Place]),
    index: usize,
) -> Option<Argument> {
    let generics = &signature.generics;
    let mut found = vec![None; generics.len()];
    for (slot, parameter) in signature.parameters.iter().enumerate() {
        for (given, place) in given.iter().zip(bound) {
            if place.parameter() == Some(slot) {
                infer(&parameter.ty, given.inference_type(), generics, &mut found);
            }
        }
    }
    found[index]
        .take()
        .filter(|decided| matches!(decided, Argument::Type(Type::Nullable(_))))
}
