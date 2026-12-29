//! The arguments of a selected call as a membership trial reads them (GEN-7,
//! EXPR-5), and what a call says of a candidate's `requires` (GEN-6). Part of
//! [`super`].

use super::*;
use crate::values::call_terms::SelectingTerms;

/// How deep a membership trial follows calls of selected operators given
/// as arguments to one another ([`Typer::trial_values`]).
const TRIAL_NESTING: usize = 8;

impl Typer<'_> {
    /// GEN-7, EXPR-5: the arguments of `selecting` as the instance with
    /// the generic arguments `combination` reads them, where one is the
    /// call of an operator each instance selects for: of the result the
    /// candidate selected with those arguments gives, a literal among its
    /// own arguments read as that candidate's parameter. An argument that
    /// is no such call, or that selects no candidate, keeps its type with
    /// the combination in place. `None` where none selects one: the trial
    /// then reads every argument so.
    /// A membership trial so judges `n1(items, n1(items, 1))` under
    /// `V in {i64, f64}` with the `f64` the inner call gives for `f64`
    /// (hgl-compiler#734). `depth` bounds the nesting it follows.
    pub(in crate::values) fn trial_values(
        &mut self,
        selecting: &Selecting,
        combination: &[(Location, Argument)],
        depth: usize,
    ) -> Option<Vec<Expr>> {
        if depth > TRIAL_NESTING {
            return None;
        }
        let selections: Vec<Selecting> = self.results.selections().to_vec();
        let no_packs = crate::values::dependent_packs::PackTypes::new(&[], &[]);
        let map: Vec<(Location, &Argument)> = combination.iter().map(|(at, a)| (*at, a)).collect();
        let own: Vec<Location> = combination.iter().map(|(at, _)| *at).collect();
        let in_place = |ty: &Type| {
            crate::values::fit::placed(no_packs.project(ty, &map).unwrap_or(Type::Unknown), &own)
        };
        let mut selected = false;
        let mut values = Vec::with_capacity(selecting.given().len());
        for given in selecting.given() {
            let mut value = Expr {
                ty: in_place(&given.value.ty),
                ..given.value.clone()
            };
            if let Some(inner) = selections.iter().find(|call| call.at == given.value.at) {
                let nested = self.trial_values(inner, combination, depth + 1);
                if let AtInstance::Selected(chosen, ..) =
                    self.select_at_instance(inner, combination, &no_packs, nested)
                    && let Some(result) = chosen.result()
                {
                    value.ty = result.clone();
                    selected = true;
                }
            }
            values.push(value);
        }
        selected.then_some(values)
    }

    /// GEN-6, GEN-7b, GEN-18: what a call says of `condition`, the `requires`
    /// of the candidate at `at`, beyond its generic arguments. The candidate
    /// as taken has the signature `signature`.
    pub(super) fn guard_facts(
        &mut self,
        (candidate, signature, at): (&Declaration, &Signature, (usize, usize)),
        (operator, public): (&Declaration, &Signature),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        (given, bound): (&[Given], &[Place]),
        condition: &SourceUse,
    ) -> GuardFacts {
        let program = self.env.program;
        let mut declared = vec![None; signature.parameters.len()];
        for (parameter, index) in public
            .parameters
            .iter()
            .zip(public.candidate_parameters(signature))
        {
            if let Some(index) = index {
                declared[index] = Some(parameter);
            }
        }
        let laws = self.candidate_laws(at, signature, condition, given, bound);
        // GEN-7b: what the body states of its own parameters, `N != 0`,
        // holds of a candidate that asks the same of them (#778).
        let stated = self.stated_parts(at, (generics, type_packs), condition);
        // GEN-6: the value an option parameter has at this call: what the
        // call gives it, or its default, the candidate's and then, for one
        // of the operator's own parameters, the operator's. `None` when it
        // is no constant this pass reads. Generic value parameters are
        // supplied through `generics` in `requires_told_with_options`.
        let option_names = condition_option_names(program, condition, &signature.parameters);
        let mut options: Vec<crate::values::requirements::CandidateOption> = Vec::new();
        for name in &option_names {
            let Some(index) = signature
                .parameters
                .iter()
                .position(|parameter| parameter.name == *name)
            else {
                continue;
            };
            let ty = &signature.parameters[index].ty;
            let argument = bound
                .iter()
                .position(|&place| place == Place::Parameter(index));
            let value = if let Some(position) = argument {
                self.option_constant(&given[position], Some(ty))
                    .and_then(Result::ok)
            } else {
                // A default and the file it is written in: the candidate's,
                // or else the operator's.
                let default =
                    default_at(program, candidate, &signature.parameters[index]).or_else(|| {
                        declared[index]
                            .and_then(|parameter| default_at(program, operator, parameter))
                    });
                match default {
                    Some(default) => self.read_value(default.view(), Some(ty)).ok(),
                    // Written `T?` and left out: it is null.
                    None => Some(ConstantValue::Null),
                }
            };
            if let Some(value) = value {
                options.push((name.clone(), ty.clone(), value));
            }
        }
        GuardFacts {
            laws,
            stated,
            options,
        }
    }
}
