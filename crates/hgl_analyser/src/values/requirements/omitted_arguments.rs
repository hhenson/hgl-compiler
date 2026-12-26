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

/// GEN-2d.3,5: a default can name a later parameter. Resolve each
/// available default once. A cycle leaves its slots unresolved.
/// Returns whether any slot was filled.
pub(in crate::values) fn resolve_option_defaults(
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
    mut resolve: impl FnMut(usize, &GenericParameter, &[Option<Argument>]) -> Option<Argument>,
) -> bool {
    let mut taken = false;
    loop {
        let mut changed = false;
        for (index, generic) in generics.iter().enumerate() {
            if found[index].is_none()
                && matches!(generic.kind, GenericKind::Value(_))
                && let Some(value) = resolve(index, generic, found)
            {
                found[index] = Some(value);
                changed = true;
            }
        }
        if !changed {
            return taken;
        }
        taken = true;
    }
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
        let held: Vec<Location> = generics
            .iter()
            .filter(|generic| !matches!(generic.kind, GenericKind::Value(_)))
            .map(|generic| generic.at)
            .filter(|at| late.contains(at))
            .collect();
        let bind = |found: &mut [Option<Argument>]| {
            self.bind_unheld(declaration, generics, (packs, &held), found);
        };
        let known: Vec<bool> = found.iter().map(Option::is_some).collect();
        bind(found);
        let before_defaults: Vec<bool> = found.iter().map(Option::is_some).collect();
        let own: Vec<Location> = generics.iter().map(|generic| generic.at).collect();
        let mut defaulted = vec![false; generics.len()];
        // A default may name one declared later, so all that can be worked
        // out are taken before the `requires` reads any.
        while resolve_option_defaults(generics, found, |index, _, found| {
            let default = defaults.get(index)?.as_ref()?;
            let argument =
                defaulted_argument(self.env.program, default.clone(), index, &own, found)?;
            defaulted[index] = true;
            Some(argument)
        }) {
            // GEN-3c: an equality may in turn unlock another default.
            bind(found);
        }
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

    /// [`Typer::bind_by_requirement`], but for the types at `held`.
    fn bind_unheld(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
        (packs, held): (&[hir::TypePackArgument], &[Location]),
        found: &mut [Option<Argument>],
    ) {
        let unresolved = |found: &[Option<Argument>]| {
            let missing = found.iter().filter(|argument| argument.is_none());
            missing.count()
        };
        loop {
            let before = unresolved(found);
            if before == 0 {
                break;
            }
            quantifiers::bind_except(self.env.program, declaration, generics, packs, held, found);
            self.generic_value_equalities(declaration, generics, packs, found);
            if unresolved(found) == before {
                break;
            }
        }
    }

    /// Binds generic value parameters from the positive conjunctive
    /// equalities of values of `declaration`, `N == M + 1`, revisiting them
    /// until no more can be resolved (GEN-3c).
    pub(in crate::values) fn generic_value_equalities(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
        packs: &[hir::TypePackArgument],
        found: &mut [Option<Argument>],
    ) {
        self.bind_value_conjuncts(declaration, generics, packs, found, true);
    }

    /// GEN-3c.3: return whether a nonempty view offered only refuted
    /// bindings. This distinguishes an unmet requirement from a missing
    /// input without leaving a failed trial in the call.
    pub(super) fn bind_value_conjuncts(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
        packs: &[hir::TypePackArgument],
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
                    self.instance_value_with_keys(
                        constant.view(),
                        &expected,
                        (generics, &resolved),
                        keys,
                    )
                    .ok()
                    .filter(|value| crate::constant::worked_out(value) && !value.names_one_of(&own))
                    .map(|value| {
                        Argument::Constant(Constant {
                            text: constant.text().trim().to_string(),
                            value,
                        })
                    })
                };
                let value = if let Some(domain) = conjunct.iteration_domain() {
                    let Some(name) = conjunct.quantifier_name() else {
                        continue;
                    };
                    let at = Location::new(declaration.at.file, name.span);
                    let Some(elements) = quantifiers::view_elements(
                        self.env.program,
                        domain,
                        &name.text,
                        generics,
                        packs,
                        found,
                    ) else {
                        continue;
                    };
                    let mut all_refuted = !elements.is_empty();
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
