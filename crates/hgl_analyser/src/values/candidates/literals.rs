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

impl Typer<'_> {
    /// GEN-5j: whether the candidate's `requires` fails with the literals
    /// read so far by a condition that counts with its types, so that it
    /// does not settle what a literal is. A quantifier, and a condition on
    /// an option, a value parameter that no parameter's type writes, do not
    /// count with them.
    pub(super) fn types_refuse(
        &mut self,
        search: &PackLiteralSearch<'_>,
        type_packs: &[hir::TypePackArgument],
    ) -> bool {
        let program = self.env.program;
        let candidate = &program.modules[search.module].declarations[search.declaration];
        let Some(condition) = candidate.requirement(program) else {
            return false;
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
        let refuses = self.condition_is(
            false,
            (search.module, search.declaration),
            (search.generics, type_packs),
            &condition,
            &|part| part.generic_reads(program).any(|at| options.contains(&at)),
        );
        self.take_back(mark, false);
        refuses
    }
}
