//! What a call's two literal passes leave of its candidates: one takes every
//! integer literal as an `i64`, one takes it as an `f64` where a candidate
//! does (GEN-5 R1 and R3).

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
