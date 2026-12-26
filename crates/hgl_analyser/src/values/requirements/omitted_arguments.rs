//! What a call or a construction resolves of the generic parameters that
//! neither it, its place nor its arguments say anything of: what the
//! `requires` binds, and then the defaults (GEN-2d, GEN-3c). Part of the
//! `requires` checks ([`super`]).

use crate::body::terms::Predicate;
use crate::declared::substitute_within;
use crate::hir;
use crate::program::Declaration;
use crate::types::{Argument, Constant, GenericKind, GenericParameter, Type};
use crate::values::inference::defaulted_argument;
use crate::values::{SourceUse, Typer, quantifiers};
use hgl_diagnostics::Location;
use std::collections::HashSet;

/// Where each argument that [`Typer::settle_omitted`] resolved is from. One
/// entry for each generic parameter; `false` in all is what was known.
#[derive(Clone, Default)]
pub(in crate::values) struct Omitted {
    /// It was resolved here, by the `requires` or by a default.
    pub(in crate::values) resolved: Vec<bool>,
    /// It is a default, or a binding that is known only from defaults.
    pub(in crate::values) fallback: Vec<bool>,
    /// It is the parameter's own default.
    pub(in crate::values) defaulted: Vec<bool>,
}

impl Omitted {
    /// The parameters that took their own defaults, by position.
    pub(in crate::values) fn defaults(&self) -> Vec<usize> {
        let defaulted = self.defaulted.iter().enumerate();
        defaulted
            .filter_map(|(index, &defaulted)| defaulted.then_some(index))
            .collect()
    }

    /// Takes back what was resolved here, leaving what was known before.
    pub(in crate::values) fn withdraw(&self, found: &mut [Option<Argument>]) {
        for (value, &resolved) in found.iter_mut().zip(&self.resolved) {
            if resolved {
                *value = None;
            }
        }
    }
}

/// GEN-2d: take defaults whose diagnostics are judged separately.
pub(in crate::values) fn take_defaults(
    found: &mut [Option<Argument>],
    mut read: impl FnMut(usize, &[Option<Argument>]) -> Option<Argument>,
    bind: impl FnMut(&mut [Option<Argument>]),
) {
    let read =
        |index, state: &[Option<Argument>]| Ok::<_, std::convert::Infallible>(read(index, state));
    let _ = try_take_defaults(found, read, bind);
}

/// GEN-2d: fill all reachable defaults before rebinding requirements.
/// A pass can only fill empty slots, so even forward references and
/// cycles terminate. The caller decides which slots to reserve or reject.
pub(in crate::values) fn try_take_defaults<E>(
    found: &mut [Option<Argument>],
    mut read: impl FnMut(usize, &[Option<Argument>]) -> Result<Option<Argument>, E>,
    mut bind: impl FnMut(&mut [Option<Argument>]),
) -> Result<(), E> {
    loop {
        let mut taken = false;
        loop {
            let mut changed = false;
            for index in 0..found.len() {
                if found[index].is_none()
                    && let Some(argument) = read(index, found)?
                {
                    found[index] = Some(argument);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
            taken = true;
        }
        if !taken {
            return Ok(());
        }
        bind(found);
    }
}

impl Typer<'_> {
    /// Resolves what is not yet `found` of the generic parameters of
    /// `declaration`, whose packs hold `packs`.
    ///
    /// GEN-2d: "Defaults are taken together and last of all: each parameter
    /// that what is written, the place, the arguments and what `requires`
    /// binds, by an equality or a positive `any` (GEN-3, GEN-10), leave
    /// unresolved takes its default", and "`requires` may then bind another
    /// parameter from the defaults". So no binding is ever compared with a
    /// default that it comes before, nor taken from one that is replaced.
    ///
    /// An argument still to settle may decide a parameter at one of `late`
    /// (GEN-12): no type is bound to that one before it has.
    pub(in crate::values) fn settle_omitted(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
        packs: &[hir::TypePackArgument],
        (defaults, late): (&[Option<Constant>], &HashSet<Location>),
        found: &mut [Option<Argument>],
    ) -> Omitted {
        let mut held: Vec<Location> = generics
            .iter()
            .filter(|generic| !matches!(generic.kind, GenericKind::Value(_)))
            .map(|generic| generic.at)
            .filter(|at| late.contains(at))
            .collect();
        if self.modes.graph() && !self.env.signature.generics.is_empty() {
            for at in quantifiers::pending_pack_generics(
                self.env.program,
                declaration,
                generics,
                packs,
                found,
            ) {
                if !held.contains(&at) {
                    held.push(at);
                }
            }
        }
        let bind = |found: &mut [Option<Argument>]| {
            self.bind_unheld(declaration, generics, (packs, &held), found);
        };
        let known: Vec<bool> = found.iter().map(Option::is_some).collect();
        bind(found);
        let before_defaults: Vec<bool> = found.iter().map(Option::is_some).collect();
        let own: Vec<Location> = generics.iter().map(|generic| generic.at).collect();
        let mut defaulted = vec![false; generics.len()];
        take_defaults(
            found,
            |index, found| {
                if held.contains(&generics[index].at) {
                    return None;
                }
                let argument = defaults
                    .get(index)
                    .and_then(Option::as_ref)
                    .and_then(|default| {
                        defaulted_argument(self.env.program, default.clone(), index, &own, found)
                    });
                defaulted[index] = argument.is_some();
                argument
            },
            bind,
        );
        let resolved = (known.iter().zip(&*found))
            .map(|(known, found)| !known && found.is_some())
            .collect();
        let fallback = (before_defaults.iter().zip(&*found))
            .map(|(before, found)| !before && found.is_some())
            .collect();
        Omitted {
            resolved,
            fallback,
            defaulted,
        }
    }

    /// What the `requires` of `declaration` binds of its parameters from
    /// those `found`, by an equality of types or of values, or by a positive
    /// `any`, to a fixed point (GEN-3c, GEN-10b). It replaces nothing.
    pub(in crate::values) fn bind_by_requirement(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
        packs: &[hir::TypePackArgument],
        found: &mut [Option<Argument>],
    ) {
        self.bind_unheld(declaration, generics, (packs, &[]), found);
    }

    /// A type equality may supply a value and vice versa. Close both before
    /// choosing a witness and after each offer (GEN-3c).
    fn close_equalities(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
        packs: &[hir::TypePackArgument],
        held: &[Location],
        state: &mut [Option<Argument>],
    ) {
        loop {
            let before = state.iter().filter(|argument| argument.is_some()).count();
            quantifiers::bind_type_equalities(
                self.env.program,
                declaration,
                generics,
                packs,
                held,
                state,
            );
            self.generic_value_equalities(declaration, generics, packs, held, state);
            if state.iter().filter(|argument| argument.is_some()).count() == before {
                break;
            }
        }
    }

    /// [`Typer::bind_by_requirement`], leaving any parameter at `held`
    /// untouched (GEN-3c, GEN-10b, GEN-12).
    pub(in crate::values) fn bind_unheld(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
        (packs, held): (&[hir::TypePackArgument], &[Location]),
        found: &mut [Option<Argument>],
    ) {
        self.bind_witnesses(declaration, generics, (packs, held), packs, found);
    }

    /// MAP-2, GEN-17: a contextual literal can supply a witness, but its
    /// provisional type cannot refute an `each` before fit_pack_literals.
    /// Check all conjuncts with the other entries, then admission checks
    /// the same condition with the fitted literals.
    pub(in crate::values) fn bind_before_literal_fit(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
        packs: &[hir::TypePackArgument],
        contextual: &[(usize, usize)],
        found: &mut [Option<Argument>],
    ) {
        let mut known = packs.to_vec();
        for &(parameter, position) in contextual {
            if let Some(ty) = known
                .iter_mut()
                .find(|pack| pack.parameter == parameter)
                .and_then(|pack| pack.types.get_mut(position))
            {
                *ty = Type::Unknown;
            }
        }
        self.bind_witnesses(declaration, generics, (packs, &[]), &known, found);
    }

    fn bind_witnesses(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
        (packs, held): (&[hir::TypePackArgument], &[Location]),
        known: &[hir::TypePackArgument],
        found: &mut [Option<Argument>],
    ) {
        let program = self.env.program;
        let Some(condition) = declaration.written_condition(program) else {
            return;
        };
        let mut close_equalities = |state: &mut [Option<Argument>]| {
            self.close_equalities(declaration, generics, packs, held, state);
        };
        close_equalities(found);
        let has_open = generics.iter().zip(&*found).any(|(generic, value)| {
            !matches!(generic.kind, GenericKind::Pack { .. }) && value.is_none()
        });
        if !has_open {
            return;
        }
        let anys = quantifiers::positive_anys(program, declaration);
        if anys.is_empty() {
            return;
        }
        let (candidates, _) = quantifiers::explore_any_witnesses(
            program,
            declaration,
            &anys,
            generics,
            (packs, held),
            found,
            &mut close_equalities,
        );
        // Find the declaration once for the entire set of trials.
        let target = super::declaration_index(program, declaration);
        let surviving: Vec<_> = candidates
            .into_iter()
            .filter(|state| {
                target.is_none_or(|target| {
                    self.condition_holds_for_binding(target, &condition, generics, known, state)
                        != Some(false)
                })
            })
            .collect();
        if let Some(chosen) = quantifiers::select_agreed_binding(
            program,
            declaration,
            &anys,
            generics,
            packs,
            found,
            &surviving,
        ) {
            found.clone_from_slice(&chosen);
            close_equalities(found);
        }
    }

    /// Candidate full bindings offered by the positive `any` conjuncts of
    /// `declaration`, paired with whether those `any`s exhaustively constrain
    /// at least one open generic over completely known domains (GEN-3c).
    pub(super) fn offered_requirement_bindings(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
        found: &[Option<Argument>],
        packs: &[hir::TypePackArgument],
    ) -> (Vec<Vec<Option<Argument>>>, bool) {
        let program = self.env.program;
        let mut base = found.to_vec();
        let mut close_equalities = |state: &mut [Option<Argument>]| {
            self.close_equalities(declaration, generics, packs, &[], state);
        };
        close_equalities(&mut base);
        let anys = quantifiers::positive_anys(program, declaration);
        if anys.is_empty() {
            return (Vec::new(), false);
        }
        quantifiers::explore_any_witnesses(
            program,
            declaration,
            &anys,
            generics,
            (packs, &[]),
            &base,
            &mut close_equalities,
        )
    }

    /// Binds generic value parameters from the positive conjunctive
    /// equalities of values of `declaration`, `N == M + 1`, revisiting them
    /// until no more can be resolved (GEN-3c).
    pub(in crate::values) fn generic_value_equalities(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
        packs: &[hir::TypePackArgument],
        held: &[Location],
        found: &mut [Option<Argument>],
    ) {
        self.bind_value_conjuncts(declaration, generics, packs, held, found, true);
    }

    /// GEN-3c, GEN-10b.1: evaluate the opposite side of an equality in
    /// the scope of this witness. Only a known value can bind the slot.
    fn value_offer(
        &self,
        constant: &SourceUse,
        expected: &Type,
        bindings: (&[GenericParameter], &[Argument]),
        own: &[Location],
        keys: &[(Location, &Argument)],
    ) -> Option<Argument> {
        // GEN-7c.2, GEN-17a: even a pending pack has keys.
        // Wait for the declared value type before binding one.
        if let [(_, Argument::Constant(_))] = keys
            && (!crate::values::fit::whole(expected) || crate::type_facts::mentions_any(expected))
        {
            return None;
        }
        self.instance_value_with_keys(constant.view(), expected, bindings, keys)
            .ok()
            .filter(|value| crate::constant::worked_out(value) && !value.names_one_of(own))
            .map(|value| {
                Argument::Constant(Constant {
                    text: constant.text().trim().to_string(),
                    value,
                })
            })
    }

    /// GEN-3c.3: return whether a nonempty view offered only refuted
    /// bindings. This distinguishes an unmet requirement from a missing
    /// input without leaving a failed trial in the call.
    pub(super) fn bind_value_conjuncts(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
        packs: &[hir::TypePackArgument],
        held: &[Location],
        found: &mut [Option<Argument>],
        witnesses: bool,
    ) -> bool {
        let Some(condition) = declaration.written_condition(self.env.program) else {
            return false;
        };
        let mut conjuncts = Vec::new();
        quantifiers::positive(&condition, &mut conjuncts);
        let own: Vec<Location> = generics.iter().map(|generic| generic.at).collect();
        let target =
            std::cell::LazyCell::new(|| super::declaration_index(self.env.program, declaration));
        let has_plain = conjuncts.iter().any(|part| part.relation());
        let compound = condition.condition_term().predicate() == Some(Predicate::And);
        let parameter = |operand: &SourceUse| self.value_parameter_slot(generics, operand);
        let is_candidate = declaration.kind.candidate().is_some()
            || matches!(
                declaration.kind,
                crate::program::DeclarationKind::NativeCandidateImplementation(..)
            );
        loop {
            let mut changed = false;
            let mut exhausted = false;
            for conjunct in &conjuncts {
                let body = conjunct.iteration_body();
                if !witnesses && body.is_some() {
                    continue;
                }
                let relation = body.as_ref().unwrap_or(conjunct).condition_term();
                if relation.predicate() != Some(Predicate::Equal) {
                    continue;
                }
                let Some((ref left, ref right)) = relation.predicate_pair() else {
                    continue;
                };
                let open = |index: &usize| found[*index].is_none();
                let (index, constant) =
                    match (parameter(left).filter(open), parameter(right).filter(open)) {
                        (Some(index), None) => (index, right),
                        (None, Some(index)) => (index, left),
                        _ => continue,
                    };
                if held.contains(&generics[index].at) {
                    continue;
                }
                // GEN-6e, GEN-6f: on an operator candidate, comparing an option
                // with a standalone constant (`requires zero == .error`) states
                // which option value selects the candidate rather than binding
                // an omitted option; an equality derived from another generic
                // parameter of the candidate (`requires M == N + 1`, `b == a`)
                // binds per GEN-2d and GEN-3c.
                if is_candidate
                    && !constant
                        .generic_reads(self.env.program)
                        .any(|at| own.contains(&at))
                {
                    continue;
                }
                let GenericKind::Value(ty) = &generics[index].kind else {
                    continue;
                };
                let resolved: Vec<Argument> = found
                    .iter()
                    .map(|argument| argument.clone().unwrap_or(Argument::Type(Type::Unknown)))
                    .collect();
                let map: Vec<_> = own.iter().copied().zip(&resolved).collect();
                let expected = substitute_within(ty, &map);
                // GEN-10b.1, GEN-15a: each key offers a value in view order.
                // The rest of the condition can still rule that value out.
                let evaluate = |keys: &[(Location, &Argument)]| {
                    self.value_offer(constant, &expected, (generics, &resolved), &own, keys)
                };
                let value = if let Some(domain) = conjunct.iteration_domain() {
                    let Some(name) = conjunct.quantifier_name() else {
                        continue;
                    };
                    let at = Location::new(declaration.at.file, name.span);
                    let Some((elements, complete)) = quantifiers::view_elements_with_completeness(
                        self.env.program,
                        domain,
                        &name.text,
                        generics,
                        packs,
                        found,
                    ) else {
                        continue;
                    };
                    let mut all_refuted = complete && !elements.is_empty();
                    let chosen = elements.iter().find_map(|element| {
                        let Some(offer) = evaluate(&[(at, element)]) else {
                            all_refuted = false;
                            return None;
                        };
                        if compound && let Some(callee) = *target {
                            let mut trial = found.to_vec();
                            trial[index] = Some(offer.clone());
                            // A plain equality may depend on this key. Close
                            // those alone so the trial never tries itself.
                            if has_plain {
                                self.bind_value_conjuncts(
                                    declaration,
                                    generics,
                                    packs,
                                    held,
                                    &mut trial,
                                    false,
                                );
                            }
                            if self.condition_holds_for_binding(
                                callee, &condition, generics, packs, &trial,
                            ) == Some(false)
                            {
                                return None;
                            }
                        }
                        Some(offer)
                    });
                    exhausted |= chosen.is_none() && all_refuted;
                    chosen
                } else {
                    evaluate(&[])
                };
                let Some(value) = value else {
                    continue;
                };
                found[index] = Some(value);
                changed = true;
            }
            if !changed {
                return exhausted;
            }
        }
    }
}
