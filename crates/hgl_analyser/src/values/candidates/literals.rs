//! What a call's two literal passes leave of its candidates: one takes every
//! integer literal as an `i64`, one takes it as an `f64` where a candidate
//! does (GEN-5 R1 and R3). And whether a candidate its `requires` excludes
//! counts at R3 (GEN-5j).

use super::*;
use crate::values::selection::LiteralReading;

impl Admissions<'_> {
    /// What R1 and R3 leave of `self`, admitted with every integer literal
    /// an `i64`, and `widened`, admitted with one taken as an `f64`, and
    /// whether that is `widened` (GEN-5f, GEN-5h, GEN-5i). A candidate not
    /// told of either way counts where it could still change that.
    pub(super) fn settle_literals(mut self, mut widened: Self) -> (Self, bool) {
        let reads = |admitted: &Self| admitted.known.iter().map(|(reads, _)| reads.len()).min();
        let (kept, fewer) = (reads(&self), reads(&widened));
        let left = selection::literal_reading(kept, self.fits, fewer);
        if left == LiteralReading::Widened {
            widened.untold |= self.untold;
            return (widened, true);
        }
        if left == LiteralReading::Neither {
            self.known.clear();
            self.possible
                .retain(|(reads, _)| fewer.is_some_and(|fewer| *reads <= fewer));
        }
        let settled = reads(&self).or(self.fits);
        self.untold |= (widened.possible.iter())
            .any(|(reads, _)| settled.is_none_or(|settled| *reads < settled));
        (self, false)
    }
}

/// What a candidate's `requires` comes to by the conditions that count with
/// its types (GEN-5j).
#[derive(Clone, Copy, PartialEq)]
pub(super) enum TypeCondition {
    Holds,
    Fails,
    /// It turns on a condition that does not count with them: a quantifier,
    /// or a condition on an option.
    Open,
    /// It turns on a condition on a type that this trial cannot tell.
    Untold,
}

impl Typer<'_> {
    /// Whether the complete `reading` is shown to count at R3 though the
    /// `requires` fails with it (GEN-5i, condition 1): its conditions on
    /// types are told and do not fail, and it reads every sequence as the
    /// candidates of `group` do. One not shown either way is noted in
    /// `found`, and leaves the literals as they are without it: a call is
    /// refused only for a candidate that is known to count.
    pub(super) fn counts_by_type(
        &mut self,
        search: &PackLiteralSearch<'_>,
        group: CandidateGroup<'_, '_>,
        type_packs: &[hir::TypePackArgument],
        reading: &[Type],
        found: &mut Found,
    ) -> bool {
        if !self.may_reread() {
            found.spent = true;
            return false;
        }
        let told = self.types_told(search, type_packs);
        if told == TypeCondition::Fails {
            return false;
        }
        let shown = told != TypeCondition::Untold
            && search.literals.iter().zip(reading).all(|(literal, ty)| {
                let argument = &search.given[literal.position];
                whole(ty) && group.reads_alike(self.env.program, argument, ty)
            });
        found.unproven |= !shown;
        shown
    }

    /// GEN-5j: what the conditions of the candidate's `requires` that count
    /// with its types come to with the literals read so far. A quantifier,
    /// and a condition on an option, a value parameter that no parameter's
    /// type writes, do not count with them.
    pub(super) fn types_told(
        &mut self,
        search: &PackLiteralSearch<'_>,
        type_packs: &[hir::TypePackArgument],
    ) -> TypeCondition {
        let program = self.env.program;
        let candidate = &program.modules[search.module].declarations[search.declaration];
        let Some(condition) = candidate.requirement(program) else {
            return TypeCondition::Holds;
        };
        let signature = search.signature;
        let options: Vec<_> = (signature.generics.iter())
            .filter(|generic| matches!(generic.kind, GenericKind::Value(_)))
            .filter(|generic| {
                !(signature.parameters.iter()).any(|p| mentions(&p.ty, &[generic.at]))
            })
            .map(|generic| generic.at)
            .collect();
        let mark = self.mark();
        let told = self.type_condition(
            (search.module, search.declaration),
            (search.generics, type_packs),
            &condition,
            &options,
        );
        self.take_back(mark, false);
        told
    }

    /// [`Typer::types_told`] of one part of the condition (GEN-15).
    fn type_condition(
        &mut self,
        callee: (usize, usize),
        generics: (&[Argument], &[hir::TypePackArgument]),
        part: &SourceUse,
        options: &[Location],
    ) -> TypeCondition {
        use TypeCondition::{Fails, Holds, Open, Untold};
        let program = self.env.program;
        let part = part.condition_term();
        if part.operations().all(|node| node.quantifier().is_none())
            && !part.generic_reads(program).any(|at| options.contains(&at))
        {
            return match self.condition_part_holds(callee, generics, (&[], &[]), &part) {
                Some(true) => Holds,
                Some(false) => Fails,
                None => Untold,
            };
        }
        // The value that one side alone gives the whole, and the other one.
        let (settles, neither) = match part.predicate() {
            Some(Predicate::And) => (Fails, Holds),
            Some(Predicate::Or) => (Holds, Fails),
            Some(Predicate::Not) => {
                let Some(side) = part.operand(Operand::Sole) else {
                    return Untold;
                };
                return match self.type_condition(callee, generics, &side, options) {
                    Holds => Fails,
                    Fails => Holds,
                    other => other,
                };
            }
            _ => return Open,
        };
        let mut sides = [Untold; 2];
        for (told, slot) in sides.iter_mut().zip([Operand::Left, Operand::Right]) {
            if let Some(side) = part.operand(slot) {
                *told = self.type_condition(callee, generics, &side, options);
            }
        }
        [settles, Untold, Open]
            .into_iter()
            .find(|value| sides.contains(value))
            .unwrap_or(neither)
    }
}
