//! Bind a candidate’s parameters and choose how it reads each argument (GEN-5).

use super::*;
use crate::values::call_terms::{CallbackOption, CallbackOptionSource};

/// FN-15, GEN-6c.5: whether a candidate takes a `var` `endpoint<T>`, the
/// output itself. An argument that is a value, a place of one among them,
/// is none, whatever its type is. A call of an operator reads each of its
/// arguments as a value until a place in `out` is given as its endpoint
/// (EXPR-18, #1051), so no such candidate takes one.
pub(in crate::values) fn takes_output(signature: &Signature) -> bool {
    signature
        .parameters
        .iter()
        .any(|parameter| parameter.var && matches!(parameter.ty, Type::Endpoint(_)))
}

impl<'a> Typer<'a> {
    /// GEN-5b.1: a value candidate with any var parameter cannot lift.
    pub(super) fn cannot_lift(&self, &(module, declaration, signature): &Candidate<'a>) -> bool {
        signature.parameters.iter().any(|parameter| parameter.var)
            && self.env.program.modules[module].declarations[declaration]
                .kind
                .role()
                == Some(Role::Value)
    }

    /// GEN-5b: any connection excludes changing value candidates, even
    /// when it is supplied to a different parameter.
    pub(super) fn excludes_changing(
        &self,
        candidates: &[Candidate<'a>],
        given: &[Given],
    ) -> Option<Location> {
        if !candidates
            .iter()
            .any(|candidate| self.cannot_lift(candidate))
        {
            return None;
        }
        given
            .iter()
            .find(|arg| self.category(&arg.value) == ValueCategory::Connection)
            .map(|arg| arg.value.at)
    }

    /// GEN-5b: exclude changing candidates before trying any reading.
    /// A rejected call can explain the exclusion without selecting one.
    pub(super) fn admit_candidates(
        &mut self,
        operator: OperatorRef,
        candidates: &[Candidate<'a>],
        given: &[Given],
        wanted: &Wanted,
        options: AdmissionOptions<'_>,
    ) -> Selection<'a> {
        // A requirement and a callback give no connection (GEN-16b.3, FN-17).
        let lifting = !options.requirement_probe
            && options.template_role.is_none()
            && self.excludes_changing(candidates, given).is_some();
        let excluded = |candidate: &Candidate<'a>| {
            takes_output(candidate.2) || lifting && self.cannot_lift(candidate)
        };
        let eligible: Vec<_>;
        let candidates = if candidates.iter().any(excluded) {
            eligible = candidates
                .iter()
                .copied()
                .filter(|candidate| !excluded(candidate))
                .collect();
            eligible.as_slice()
        } else {
            candidates
        };
        let sequence = (!options.requirement_probe
            && sequence_readings::may_compete(self.env.program, candidates, given, wanted))
        .then(|| self.sequence_candidates(operator, candidates, given, wanted, options))
        .flatten();
        let selection = sequence.unwrap_or_else(|| {
            let group = CandidateGroup::all(candidates);
            self.admit_reading(operator, group, given, wanted, options)
        });
        let (selected, untold) = &selection.0;
        if selected.len() > 1 && !untold {
            self.tied_repeat(operator, options.frame, selected);
        }
        selection
    }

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
    signature: &Signature,
    (given, bound): (&[Given], &[Place]),
    wanted: &Wanted,
) -> Vec<Option<Argument>> {
    let generics = &signature.generics;
    let mut found: Vec<Option<Argument>> = vec![None; generics.len()];
    if let Some(callback) = &wanted.callback {
        for (index, generic) in generics.iter().enumerate() {
            // FN-17d.5: bind the constant before inferring from the template.
            if matches!(generic.kind, GenericKind::Value(_) | GenericKind::Plain)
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
            // declares it: `scale: 1` is the `f64` one. GEN-13a: a plain
            // one has the type of its place in the candidate's signature.
            let declared = callable_value_pattern(typer.env.program, signature, index);
            let expected = declared.as_ref().filter(|ty| !names_parameter(ty));
            // GEN-6h: synthetic calls have the option's value but no source node.
            let text = match &given.node {
                Some(node) => constant_text(node),
                None if given.constant.is_some() => String::new(),
                None => continue,
            };
            let value = typer
                .option_constant(given, expected)
                .and_then(Result::ok)
                .or_else(|| {
                    // GEN-16h: a requirement's option of a plain parameter is
                    // read in its own type alone.
                    let plain = generics[index].kind == GenericKind::Value(Type::Unknown);
                    let own = plain.then_some(&Type::Unknown)?;
                    typer.option_constant(given, Some(own))?.ok()
                })
                .unwrap_or(ConstantValue::Unknown);
            found[index] = Some(Argument::Constant(Constant { text, value }));
        }
    }
    found
}

impl CallbackOption<'_> {
    /// GEN-8, FN-17d: fit a reference's value to the candidate's declared type.
    pub(super) fn fit(&self, typer: &Typer<'_>, expected: &Type) -> Result<ConstantValue, Fault> {
        if let CallbackOptionSource::Written(node) = &self.source {
            return typer.given_constant(node, Some(expected));
        }
        let read = crate::constant::Typed::of(self.value.value.clone(), Some(self.ty.clone()));
        crate::constant::fit(read, Some(expected), typer.env.program).or_else(|fault| {
            // EXPR-5 contextualizes literals in the candidate's type.
            // Read in the definition scope so a named constant keeps its type.
            if let CallbackOptionSource::Default {
                node,
                generics,
                arguments,
            } = &self.source
                && let Ok(value) = typer.instance_default_value(
                    crate::values::part_equalities::compare_constants,
                    node.view(),
                    expected,
                    (generics, arguments),
                )
                && literals::widens_default_literals(&self.value.value, &value)
            {
                Ok(value)
            } else {
                Err(fault)
            }
        })
    }
}
