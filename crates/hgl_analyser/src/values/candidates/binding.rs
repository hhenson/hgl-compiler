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
                && matches!(not_null(Some(expected)), Some(Type::Result { error, .. }) if **error == Type::Error)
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

/// GEN-2, GEN-8: the generic value parameters that the call writes, or that
/// the callback it stands for fixes, before the place or an argument says more.
pub(super) fn written_values(
    typer: &Typer<'_>,
    generics: &[GenericParameter],
    (given, bound): (&[Given], &[Place]),
    wanted: &Wanted,
) -> Vec<Option<Argument>> {
    let mut found: Vec<Option<Argument>> = vec![None; generics.len()];
    if let Some(callback) = &wanted.callback {
        for (index, generic) in generics.iter().enumerate() {
            if matches!(generic.kind, GenericKind::Value(_))
                && let Some(option) = callback
                    .values
                    .iter()
                    .find(|option| option.name == generic.name)
            {
                found[index] = Some(Argument::Constant(option.value.clone()));
            }
        }
    }
    // GEN-2: what the call writes decides first. A generic value
    // parameter it gives by name is that, whatever an argument's type
    // would say of it: `pick(pair, N: 3)` for `value: list<i64, N>` asks
    // for a list of three, and a list of two is then no argument for it.
    for (position, place) in bound.iter().enumerate() {
        if let Place::Generic(index) = *place {
            let given = &given[position];
            // EXPR-5: a value of the option's type, as this candidate
            // declares it: `scale: 1` is the `f64` one.
            let expected = match &generics[index].kind {
                GenericKind::Value(ty) if !names_parameter(ty) => Some(ty),
                _ => None,
            };
            // GEN-6h: synthetic calls have the option's value but no source node.
            let text = match &given.node {
                Some(node) => constant_text(node),
                None if given.constant.is_some() => String::new(),
                None => continue,
            };
            let value = typer
                .option_constant(given, expected)
                .and_then(Result::ok)
                .unwrap_or(ConstantValue::Unknown);
            found[index] = Some(Argument::Constant(Constant { text, value }));
        }
    }
    found
}
