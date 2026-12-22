//! The defaults a call takes for generic value parameters when it selects
//! a candidate (GEN-2d, GEN-6g), and the call one of them rejects.

use super::*;
use crate::values::inference::failing_default;

/// What is known of the defaults a call takes with one candidate.
#[derive(Default)]
pub(in crate::values) struct TakenDefault {
    /// One that fails for the call: one its admission reads, if any does.
    pub(super) failed: Option<FailedDefault>,
    /// Whether the candidate's admission reads `failed`.
    required: bool,
    /// Whether an instance of the enclosing declaration may fail one, and
    /// whether the candidate's admission reads such a one.
    left: bool,
    left_required: bool,
}

/// A default a call takes that fails when it is evaluated for that call.
pub(in crate::values) struct FailedDefault {
    /// The parameter left to it.
    name: String,
    /// The default as it is written.
    text: String,
    /// The operator's name, and where the candidate that takes the
    /// default is declared.
    candidate: (String, Location),
}

/// A candidate and the operator it is of, each with its signature.
pub(in crate::values) type Implementation<'c> = (
    (&'c Declaration, &'c Signature),
    (&'c Declaration, &'c Signature),
);

impl Typer<'_> {
    /// GEN-6g: the default the candidate's `generic` takes, as written:
    /// its own, or else the one the operator writes for the parameter of
    /// that name.
    pub(in crate::values) fn candidate_default(
        &self,
        ((candidate, _), (operator, public)): Implementation<'_>,
        generic: &GenericParameter,
    ) -> Option<SourceUse> {
        let program = self.env.program;
        generic_default(program, candidate, generic).or_else(|| {
            let theirs = public.generics.iter().find(|theirs| {
                theirs.name == generic.name && matches!(theirs.kind, GenericKind::Value(_))
            })?;
            generic_default(program, operator, theirs)
                // GEN-18: a law of the operator's own callback parameter is
                // read with the candidate that writes it.
                .filter(|default| crate::laws::predicate(default.body(), default.used).is_none())
        })
    }

    /// The constant [`Typer::candidate_default`] comes to, of the
    /// candidate's generic parameters. `None` where the operator's is no
    /// value of the candidate's parameter, which then has none (GEN-6g).
    pub(in crate::values) fn candidate_default_constant(
        &self,
        implementation: Implementation<'_>,
        generic: &GenericParameter,
    ) -> Option<Constant> {
        let ((candidate, signature), (_, public)) = implementation;
        if generic_default(self.env.program, candidate, generic).is_some() {
            return self.default_constant(candidate, generic);
        }
        let default = self.candidate_default(implementation, generic)?;
        let GenericKind::Value(ty) = &generic.kind else {
            return None;
        };
        let expected = (!names_parameter(ty)).then_some(ty);
        // The operator's names its own parameters: the candidate's of the
        // same names stand for them.
        let value = self
            .source_constant(&default, expected)
            .ok()?
            .substituted(&|at| {
                let theirs = public.generics.iter().find(|theirs| theirs.at == at)?;
                let own = signature
                    .generics
                    .iter()
                    .find(|own| own.name == theirs.name)?;
                Some(ConstantValue::Parameter {
                    name: own.name.clone(),
                    at: own.at,
                })
            });
        let theirs: Vec<_> = public.generics.iter().map(|theirs| theirs.at).collect();
        (!value.names_one_of(&theirs)).then(|| Constant {
            text: constant_text(&default),
            value,
        })
    }

    /// GEN-2d, GEN-8c: what is known of the defaults of a call that admits
    /// the candidate with `generics`: those the candidate takes for the
    /// parameters at `defaulted`, and the operator's for each parameter the
    /// candidate does not declare, with the operator's arguments as `asked`
    /// gives them. `required` says whether admission reads the parameter of
    /// a name.
    pub(in crate::values) fn taken_default(
        &self,
        implementation: Implementation<'_>,
        (generics, defaulted): (&[Argument], &[usize]),
        asked: impl FnOnce() -> Vec<Argument>,
        required: &dyn Fn(&str) -> bool,
    ) -> TakenDefault {
        let ((candidate, signature), (operator, public)) = implementation;
        let mut taken = TakenDefault::default();
        let judge = |taken: &mut TakenDefault,
                     generic: &GenericParameter,
                     all: &Signature,
                     found: &[Option<Argument>],
                     default: Constant| {
            let own: Vec<_> = all.generics.iter().map(|generic| generic.at).collect();
            if !default_fails(&default, &own, found) {
                let given: Vec<_> = (own.iter().copied().zip(found))
                    .filter_map(|(at, given)| Some((at, given.as_ref()?)))
                    .collect();
                let program = self.env.program;
                let value = program.specialize_constant(&default.value, &given);
                taken.leave(self.may_fail_in_an_instance(&value), || {
                    required(&generic.name)
                });
                return;
            }
            // One admission reads rejects the call whichever is selected.
            let required = required(&generic.name);
            if taken.failed.is_none() || required && !taken.required {
                taken.required = required;
                taken.failed = Some(FailedDefault {
                    name: generic.name.clone(),
                    text: default.text,
                    candidate: (operator.name.clone(), candidate.at),
                });
            }
        };
        if !defaulted.is_empty() {
            let found: Vec<_> = generics.iter().cloned().map(Some).collect();
            for &index in defaulted {
                let generic = &signature.generics[index];
                if let Some(default) = self.candidate_default_constant(implementation, generic) {
                    judge(&mut taken, generic, signature, &found, default);
                }
            }
        }
        let theirs: Vec<_> = public
            .generics
            .iter()
            .enumerate()
            .filter(|(_, theirs)| {
                matches!(theirs.kind, GenericKind::Value(_))
                    && signature.generics.iter().all(|own| own.name != theirs.name)
                    && generic_default(self.env.program, operator, theirs).is_some()
            })
            .collect();
        if theirs.is_empty() {
            return taken;
        }
        let found: Vec<_> = asked().into_iter().map(Some).collect();
        for (index, generic) in theirs {
            // What the call gives, or its types decide, leaves no default.
            if let Some(Some(Argument::Constant(given))) = found.get(index)
                && crate::constant::worked_out(&given.value)
            {
                // The default may be in it already, of the enclosing body's
                // own parameters.
                taken.leave(self.may_fail_in_an_instance(&given.value), || {
                    required(&generic.name)
                });
            } else if let Some(default) = self.default_constant(operator, generic) {
                judge(&mut taken, generic, public, &found, default);
            }
        }
        taken
    }

    /// Whether the `requires` of `declaration` reads its generic value
    /// parameter `name`.
    pub(super) fn requirement_reads(
        &self,
        (declaration, signature): (&Declaration, &Signature),
        name: &str,
    ) -> bool {
        let program = self.env.program;
        let Some(parameter) = signature.generics.iter().find(|own| own.name == name) else {
            return false;
        };
        (declaration.requirement(program)).is_some_and(|condition| {
            (condition.generic_reads(program)).any(|at| at == parameter.at)
        })
    }

    /// Whether an instance of the enclosing declaration may fail `value`,
    /// which names its parameters. One handed on as it is given cannot.
    fn may_fail_in_an_instance(&self, value: &ConstantValue) -> bool {
        !matches!(value, ConstantValue::Parameter { .. }) && self.left_to_instances(value)
    }

    /// GEN-7 (I8): each instance of the enclosing declaration judges again
    /// a default this body cannot, where the admission of `chosen` reads it
    /// or the candidate is `selected`. The typed body need not hold it.
    pub(super) fn leave_default(&self, chosen: &Chosen<'_>, selected: bool) {
        let default = &chosen.default;
        if default.left_required || selected && default.left {
            self.env.program.defer_body_to_instances(
                self.env.declaration.typing_owner(),
                crate::obligations::Entry::ValueCheck,
                self.env.declaration.at,
            );
        }
    }
}

/// Whether a type the call is fitted against names the candidate's generic
/// value parameter `name`: that of a parameter given an argument, or the
/// result where the call has a `place`.
pub(super) fn fitted_type_reads(
    signature: &Signature,
    bound: &[Place],
    place: Option<&Type>,
    name: &str,
) -> bool {
    let Some(generic) = signature.generics.iter().find(|own| own.name == name) else {
        return false;
    };
    let result = signature.result.as_ref().filter(|_| place.is_some());
    (bound.iter().filter_map(|place| place.parameter()))
        .map(|index| &signature.parameters[index].ty)
        .chain(result)
        .any(|ty| mentions(ty, &[generic.at]))
}

impl TakenDefault {
    /// Notes a default that an instance `may_fail`.
    fn leave(&mut self, may_fail: bool, required: impl FnOnce() -> bool) {
        if may_fail {
            self.left = true;
            self.left_required |= required();
        }
    }

    /// The default that fails, where admission reads it.
    pub(in crate::values) fn required_failure(self) -> Option<FailedDefault> {
        self.failed.filter(|_| self.required)
    }
}

impl FailedDefault {
    /// GEN-2d, GEN-8c: the rejection of the call or the request at `at`
    /// for it. The candidate may not be the one a reader expects, so the
    /// report names it.
    pub(in crate::values) fn report(&self, at: Location) -> Diagnostic {
        let (operator, candidate) = &self.candidate;
        failing_default(&self.name, &self.text, at).with_related(
            *candidate,
            format!("this candidate of `{operator}` takes the default"),
        )
    }
}

impl Chosen<'_> {
    /// [`FailedDefault::report`] of the default this call takes with the
    /// candidate, where it fails.
    pub(in crate::values) fn default_fault(&self, at: Location) -> Option<Diagnostic> {
        Some(self.default.failed.as_ref()?.report(at))
    }
}

impl<'s> Admissions<'s> {
    /// GEN-2d, ERR-9: the candidate with a default that fails and that its
    /// admission reads, which rejects the call whatever the others are. In
    /// a `requires` it leaves the condition untold, and the enclosing
    /// instance may yet drop that candidate, where `pending`. Any other
    /// default is required only of the candidate selected.
    pub(super) fn required_failure(&mut self, pending: bool) -> Option<Chosen<'s>> {
        let fails =
            |chosen: &Chosen<'_>| chosen.default.failed.is_some() && chosen.default.required;
        if let Some(at) = self.known.iter().position(|(_, chosen)| fails(chosen)) {
            return Some(self.known.swap_remove(at).1);
        }
        let at = (self.possible.iter()).position(|(_, chosen)| !pending && fails(chosen))?;
        Some(self.possible.swap_remove(at).1)
    }
}
