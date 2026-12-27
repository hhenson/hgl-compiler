//! The arguments of a selected call as a membership trial reads them (GEN-7,
//! EXPR-5). Part of [`super`].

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
}
