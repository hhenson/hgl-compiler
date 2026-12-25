//! GEN-7c, condition 6, and GEN-7r: what the `requires` of a function that a
//! generic body calls, or of a struct it applies, asks of an operator. The
//! body states none of it where it is declared: each instance judges it, of
//! the types the instance gives.

use super::{
    LawAnswer, TrialFacts, conjoined_terms, named_operator, packs_pass_on, passes_on, reflects,
    required,
};
use crate::body::{Site, terms::Predicate};
use crate::hir;
use crate::program::Program;
use crate::program_tables::Entry;
use crate::types::Argument;
use crate::values::{SourceUse, Typer};
use hgl_diagnostics::Location;

/// What a condition told of a callee comes to: see
/// [`Typer::requires_told_of_callee`].
pub(super) struct ToldOfCallee {
    /// The callee's condition.
    pub(super) condition: SourceUse,
    /// Whether it holds, the conjuncts left to each instance apart.
    pub(super) held: Option<bool>,
    /// Why a constant in it is not worked out.
    pub(super) unvalued: Option<super::Unvalued>,
}

/// The conjuncts of the `requires` of `callee` that hold a named operator
/// requirement. A conjunct is a term that `&&` joins, or the whole condition.
pub(super) fn operator_conjuncts(program: &Program, callee: (usize, usize)) -> Vec<SourceUse> {
    let Some((_, condition)) = required(program, callee) else {
        return Vec::new();
    };
    let mut conjuncts = Vec::new();
    conjoined_terms(
        &condition,
        &|node| node.predicate() != Some(Predicate::And),
        &mut conjuncts,
    );
    conjuncts.retain(|conjunct| {
        conjunct
            .operations()
            .any(|node| node.constraint_call() && named_operator(program, &node).is_some())
    });
    conjuncts
}

impl Typer<'_> {
    /// GEN-7c, condition 6: the conjuncts of the `requires` of `callee` that
    /// hold a named operator requirement and name what the body's generic
    /// parameters decide, with `generics` and `type_packs` given. A conjunct
    /// is a term that `&&` joins, or the whole condition.
    pub(super) fn conjuncts_of_operators(
        &self,
        callee: (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
    ) -> Vec<SourceUse> {
        let program = self.env.program;
        let own: Vec<Location> = self.env.generic_locations();
        let Some((parameters, _)) = required(program, callee) else {
            return Vec::new();
        };
        if own.is_empty()
            || !passes_on(generics, &own)
                && !reflects(generics, &own)
                && !packs_pass_on(type_packs, &own)
        {
            return Vec::new();
        }
        let decided = |at: Location| {
            let Some(index) = parameters.iter().position(|generic| generic.at == at) else {
                return false;
            };
            let given = generics.get(index).map_or(&[][..], std::slice::from_ref);
            let packs: Vec<_> = type_packs
                .iter()
                .filter(|pack| pack.parameter == index)
                .cloned()
                .collect();
            passes_on(given, &own) || reflects(given, &own) || packs_pass_on(&packs, &own)
        };
        let mut conjuncts = operator_conjuncts(program, callee);
        conjuncts.retain(|conjunct| conjunct.generic_reads(program).any(decided));
        conjuncts
    }

    /// The `requires` of `callee`, a function that the body calls or a struct
    /// it applies at `at`, told with `generics` and `type_packs`. What it
    /// asks of an operator for the body's own parameters is left to each
    /// instance, which reads the call again (GEN-7r).
    pub(super) fn requires_told_of_callee(
        &mut self,
        at: Location,
        callee: (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        member_fault: Option<
            &std::cell::RefCell<Option<crate::values::dependent_packs::MemberFault>>,
        >,
        laws: &[LawAnswer],
    ) -> Option<ToldOfCallee> {
        let left = self.conjuncts_of_operators(callee, (generics, type_packs));
        let stated: Vec<Site> = left.iter().map(SourceUse::site).collect();
        for conjunct in &left {
            self.defer_use(conjunct, Entry::Select, at);
        }
        let (condition, held, unvalued) = self.requires_for_trial(
            callee,
            (generics, type_packs),
            member_fault,
            TrialFacts {
                laws,
                stated: &stated,
                ..TrialFacts::default()
            },
        )?;
        Some(ToldOfCallee {
            condition,
            held,
            unvalued,
        })
    }
}
