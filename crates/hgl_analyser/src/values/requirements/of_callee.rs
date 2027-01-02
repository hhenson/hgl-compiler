//! GEN-7c, conditions 5 and 6, and GEN-7g: the conjuncts of a callee's
//! `requires` that a generic body leaves to loop passes, to operator
//! selection, or to the type a selected candidate gives.

use super::{
    LawAnswer, TrialFacts, arguments_by_slot, conjoined_terms, named_operator, open_parameters,
    packs_pass_on, passes_on, reflects, required,
};
use crate::body::terms::Predicate;
use crate::hir;
use crate::program::Program;
use crate::program_tables::Entry;
use crate::type_facts::contains_query;
use crate::types::{Argument, ConstantValue, Type};
use crate::values::InstanceQueries;
use crate::values::operands::SourceOperands;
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

/// The conjuncts of the `requires` of `callee` that read one of its generic
/// parameters for whose position `reads` says so.
fn conjuncts_reading(
    program: &Program,
    callee: (usize, usize),
    reads: impl Fn(usize) -> bool,
) -> Vec<SourceUse> {
    let Some((parameters, condition)) = required(program, callee) else {
        return Vec::new();
    };
    let mut conjuncts = Vec::new();
    conjoined_terms(
        &condition,
        &|node| node.predicate() != Some(Predicate::And),
        &mut conjuncts,
    );
    let read = |at: Location| {
        let index = parameters.iter().position(|generic| generic.at == at);
        index.is_some_and(&reads)
    };
    conjuncts.retain(|conjunct| conjunct.generic_reads(program).any(read));
    conjuncts
}

/// GEN-7c.5, GEN-10d: the conjuncts of the `requires` of `callee`, a struct
/// applied to `arguments`, that read a parameter which a pack spread among them
/// leaves open. Those are judged in each instance, and the body proves the rest.
pub(super) fn conjuncts_of_spreads(
    program: &Program,
    callee: (usize, usize),
    arguments: (&[Argument], &[hir::TypePackArgument]),
) -> Vec<SourceUse> {
    let open = open_parameters(program, callee, arguments);
    if !open.contains(&true) {
        return Vec::new();
    }
    conjuncts_reading(program, callee, |index| open[index])
}

impl Typer<'_> {
    /// Rejects the call at `at`, whose `requires`, `condition`, is false.
    pub(in crate::values) fn reject_unmet(
        &mut self,
        at: Location,
        callee: (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        condition: &SourceUse,
    ) {
        let report = self.unmet_with_field(callee, at, condition, (generics, type_packs));
        self.reject(report, callee, generics, type_packs);
    }

    /// Rejects the call at `at`, whose `requires`, `condition`, is not known to
    /// hold for `reason`.
    pub(in crate::values) fn reject_untold(
        &mut self,
        at: Location,
        callee: (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        (condition, reason): (&SourceUse, &str),
    ) {
        let report = super::untold_with_reason(self.env.program, callee, at, condition, reason);
        self.reject(report, callee, generics, type_packs);
    }

    /// `judge`, with the conjuncts at `sites` of the condition it judges left
    /// to the instance, which knows what they name.
    pub(in crate::values) fn leaving_to_instance<R>(
        &mut self,
        sites: Vec<crate::body::Site>,
        judge: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let outer = std::mem::replace(&mut self.left_to_instance, sites);
        let judged = judge(self);
        self.left_to_instance = outer;
        judged
    }

    /// GEN-7c.5: a loop's name can decide a constant argument or a
    /// constant nested in a type. A projected pack member is still a type
    /// the body must prove from its stated bounds (GEN-17b).
    pub(super) fn conjuncts_of_field_names(
        &self,
        callee: (usize, usize),
        (generics, packs): (&[Argument], &[hir::TypePackArgument]),
    ) -> Vec<SourceUse> {
        let pending: Vec<_> = self
            .pending_pass_names()
            .chain(self.flow.symbolic_key_names())
            .collect();
        if pending.is_empty() {
            return Vec::new();
        }
        let program = self.env.program;
        let (generics, packs) = &arguments_by_slot(program, callee, (generics, packs));
        let names_field = |ty: &Type| {
            ty.any_part_within(
                &|_| false,
                &|constant| constant.value.names_one_of(&pending),
                &|part| !matches!(part, Type::PackMember { .. }),
            )
        };
        conjuncts_reading(program, callee, |index| match generics.get(index) {
            Some(Argument::Constant(constant)) if constant.value.names_one_of(&pending) => true,
            Some(Argument::Type(ty)) if names_field(ty) => true,
            _ => packs
                .iter()
                .any(|pack| pack.parameter == index && pack.types_with_prefix().any(names_field)),
        })
    }

    /// GEN-7g, TYPE-18: the conjuncts of the `requires` of `callee` that
    /// read a parameter given a `type(...)` of the body whose operand holds
    /// the result of a candidate each instance selects. The type is the
    /// instance's, so its reading of the body judges them, and the body
    /// proves the rest (GEN-7c). A query whose type the declaration knows is
    /// a type by now, and one written outside the body is no use the body
    /// makes of a result: neither is left.
    pub(super) fn conjuncts_of_selected_types(
        &self,
        callee: (usize, usize),
        (generics, packs): (&[Argument], &[hir::TypePackArgument]),
    ) -> Vec<SourceUse> {
        // An instance has every type its body is judged with.
        if !self.env.instance().is_empty() {
            return Vec::new();
        }
        let program = self.env.program;
        let owner = self.env.declaration.typing_owner();
        let selected = |value: &ConstantValue| {
            contains_query(value, &|query| {
                matches!(query, ConstantValue::InstanceTypeQuery { at, .. }
                    if program.queries_in_body(owner, *at))
            })
        };
        let holds = |ty: &Type| ty.any_part(&|_| false, &|constant| selected(&constant.value));
        let (generics, packs) = &arguments_by_slot(program, callee, (generics, packs));
        conjuncts_reading(program, callee, |index| match generics.get(index) {
            Some(Argument::Constant(constant)) if selected(&constant.value) => true,
            Some(Argument::Type(ty)) if holds(ty) => true,
            _ => packs
                .iter()
                .any(|pack| pack.parameter == index && pack.types_with_prefix().any(holds)),
        })
    }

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
        let own = self.stated_for();
        let (generics, type_packs) = &arguments_by_slot(program, callee, (generics, type_packs));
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
        let field = self.conjuncts_of_field_names(callee, (generics, type_packs));
        let sites = (left.iter().chain(&field).map(SourceUse::site))
            .chain(self.left_to_instance.iter().copied());
        let stated: Vec<_> = super::stated_to_hold(sites).collect();
        for conjunct in &left {
            self.defer_use(conjunct, Entry::Select, at);
        }
        for conjunct in &field {
            self.defer_use(conjunct, Entry::Pass, at);
        }
        let (condition, held, unvalued) = self.requires_for_trial(
            callee,
            (generics, type_packs),
            member_fault,
            TrialFacts {
                laws,
                // GEN-16, GEN-17b: project direct member operands just
                // as for a candidate's requirements.
                supplied_packs: true,
                stated: &stated,
                ..TrialFacts::default()
            },
        )?;
        if held.is_none() {
            let unit = &self.env.program.modules[callee.0];
            let name = unit.declarations[callee.1].name.as_str();
            if matches!(name, "added" | "first_data_key" | "reduce") {
                eprintln!(
                    "REQUIREMENT_DEBUG {name} in {} at {at:?}: generics={generics:#?}, packs={type_packs:#?}",
                    self.env.declaration.name,
                );
            }
        }
        Some(ToldOfCallee {
            condition,
            held,
            unvalued,
        })
    }
}
