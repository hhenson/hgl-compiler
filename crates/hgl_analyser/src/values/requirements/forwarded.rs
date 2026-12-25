//! A generic value parameter passed on to a marked slot, `take<N>` for
//! `const M: Box<i64>` (EXPR-5, GEN-13a). The written-type pass judges the
//! slots whose type it can read alone; here every signature is known, and
//! what the declaration states of its types. Part of [`super`].

use super::*;
use crate::constant::Fault;
use crate::declared::{forwards, mentions, same_type};

impl Typer<'_> {
    /// Holds the arguments `ty` gives the struct it applies, written at
    /// `at`: a field, a signature, a local or a construction (#1699).
    pub(super) fn struct_forwards_fit(
        &mut self,
        at: Location,
        (module, declaration): (usize, usize),
        arguments: &[Argument],
    ) {
        let unit = &self.env.program.modules[module];
        let Some(Detail::Struct(read)) = unit.details.get(declaration) else {
            return;
        };
        let given: Vec<_> = arguments
            .iter()
            .map(|argument| (at, argument.clone()))
            .collect();
        let name = &unit.declarations[declaration].name;
        // The arguments of a struct with a pack are not one for each
        // parameter from the pack on.
        let fixed = |(index, _): &(usize, _)| {
            read.generics[..=*index]
                .iter()
                .all(|generic| !matches!(generic.kind, GenericKind::Pack { .. }))
        };
        let slots = (0..read.generics.len()).zip(&given).take_while(fixed);
        self.misforwarded(name, &read.generics, slots);
    }

    /// Whether a value parameter of this declaration is passed on to a
    /// marked slot of `callee`, whose generic parameters are `generics`,
    /// that not every value it may have fits. Reported at the argument.
    /// `given` has the slot of each argument.
    pub(in crate::values) fn misforwarded<'g>(
        &mut self,
        callee: &str,
        generics: &[GenericParameter],
        given: impl Iterator<Item = (usize, &'g (Location, Argument))>,
    ) -> bool {
        let given: Vec<_> = given
            .take_while(|(slot, _)| !matches!(generics[*slot].kind, GenericKind::Pack { .. }))
            .collect();
        let map: Vec<_> = given
            .iter()
            .map(|(slot, (_, argument))| (generics[*slot].at, argument))
            .collect();
        let mut found = false;
        for (slot, (at, argument)) in &given {
            let slot = &generics[*slot];
            let (
                GenericKind::Value(ty),
                Argument::Constant(Constant {
                    value: ConstantValue::Parameter { at: own, .. },
                    ..
                }),
            ) = (&slot.kind, argument)
            else {
                continue;
            };
            let expected = substitute_within(ty, &map);
            // The callee's parameters the call has still to infer.
            let open: Vec<_> = generics
                .iter()
                .map(|generic| generic.at)
                .filter(|at| map.iter().all(|(given, _)| given != at))
                .collect();
            let Some(refused) = self.refused_forward(*own, &expected, (generics, &open)) else {
                continue;
            };
            found = true;
            let place = format!("`{}` of `{callee}`", slot.name);
            if let Some(report) =
                Fault::Mismatch(Some(Box::new(refused))).report(*at, &place, &expected)
                && !self.results.diagnostics.as_slice().contains(&report)
            {
                self.results.diagnostics.emit(report);
            }
        }
        found
    }

    /// The type the parameter declared at `own` may have for which it is
    /// no value of `expected`. Where that is not known, one is refused if
    /// `expected` is a type of its own, as a body is judged where it is
    /// declared (GEN-7a, D1). A slot whose type names one of `open`, which
    /// the call still infers, or a parameter of this declaration, the `T`
    /// of `x: Fixed<T, K>` (GEN-2), is one that a call decides. A type that
    /// spreads a pack is not judged here.
    fn refused_forward(
        &self,
        own: Location,
        expected: &Type,
        (callee, open): (&[GenericParameter], &[Location]),
    ) -> Option<Type> {
        let generics = &self.env.signature.generics;
        let source = generics.iter().find(|generic| generic.at == own)?;
        let packs: Vec<_> = generics
            .iter()
            .chain(callee)
            .filter(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
            .map(|generic| generic.at)
            .collect();
        let spreads = |ty: &Type| {
            mentions(ty, &packs)
                || ty.any_part(&|part| matches!(part, Type::Expansion { .. }), &|_| false)
        };
        let declared = match &source.kind {
            GenericKind::Value(ty) if !crate::constant::unknown(ty) => Some(ty),
            _ => None,
        };
        let types = declared.map_or_else(
            || source.stated_types.as_deref().unwrap_or_default(),
            std::slice::from_ref,
        );
        types
            .iter()
            .find(|ty| {
                !spreads(ty) && !spreads(expected) && !self.fits_as_stated(expected, ty, open)
            })
            .cloned()
    }

    /// True where every value of type `ty` is one of `expected`, for each
    /// type and value the `requires` lets the parameters they name be
    /// (GEN-3, GEN-7a): `Box<T>` is `Box<i64>` under `T == i64`.
    fn fits_as_stated(&self, expected: &Type, ty: &Type, open: &[Location]) -> bool {
        let own = self.env.generic_locations();
        let fits = |expected: &Type, ty: &Type| {
            self.admits(expected, ty)
                || forwards(ty, expected, &own)
                    && (mentions(expected, open)
                        || mentions(expected, &own)
                        || same_type(ty, expected).is_some())
        };
        if fits(expected, ty) {
            return true;
        }
        let domains = self.finite_domains();
        let choices: Vec<_> = domains
            .memberships()
            .into_iter()
            .filter(|(at, _)| mentions(expected, &[*at]) || mentions(ty, &[*at]))
            .collect();
        if choices.is_empty() {
            return false;
        }
        let trials = domains.ordinary_trials(&choices);
        // Past the limit nothing is known of the product (GEN-3).
        trials.len() > crate::INSTANCES
            || trials.iter().all(|trial| {
                let map: Vec<_> = trial.iter().map(|(at, given)| (*at, given)).collect();
                fits(
                    &substitute_within(expected, &map),
                    &substitute_within(ty, &map),
                )
            })
    }
}
