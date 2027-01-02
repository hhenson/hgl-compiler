//! OPS-18: core's question whose `compare_` a type selects (#5378).
//!
//! A type of a program can compare by a `compare_` of the program's, or by
//! the one core declares for a list, a tuple or a struct. Core's `==` with a
//! tolerance goes part by part through the second kind alone, and a
//! requirement `compare_(T, T)` holds for both. So core declares a private
//! operator of the name [`SELECTS_CORE_COMPARE`], which no program can name.
//! OPS-18 is not in the pinned core yet, so `docs/rules/core/OPS.md` has this
//! under OPS-14:
//!
//! ```text
//! operator selects_core_compare<T>(value: T) -> bool
//! impl const fn selects_core_compare<T>(value: T) -> bool
//!     requires compare_(T, T) -> CmpResult => true
//! ```
//!
//! Its candidate is admitted only where core declares what answers the
//! `compare_` it requires. Core then writes `selects_core_compare(T)` in a
//! `requires`, or `!selects_core_compare(T)`. The answer is of the type
//! itself: a `list<Lot>` compares by core's candidate also where `Lot` has one
//! of the program's.

use super::*;
use crate::type_facts::mentions_any;

/// The private operator of core that asks it.
const SELECTS_CORE_COMPARE: &str = "selects_core_compare";

impl<'a> Typer<'a> {
    /// What core's comparison operators ask of a candidate after the other
    /// conditions of A6: an order (GEN-44a), or a `compare_` of core's own
    /// (OPS-18). `None` where it is not told.
    pub(super) fn comparison_tests_hold(
        &mut self,
        reading: &AdmissionReading<'_, 'a>,
        tried: &BoundCandidate<'_, 'a>,
        taken: &TakenCandidate<'a>,
    ) -> Option<bool> {
        match self.order_holds(reading, tried, taken) {
            Some(true) => self.core_compare_holds(reading, tried, taken),
            other => other,
        }
    }

    /// OPS-18: whether core declares the `compare_` that answers the
    /// requirement of a candidate of [`SELECTS_CORE_COMPARE`]. True for a
    /// candidate of any other operator.
    fn core_compare_holds(
        &mut self,
        reading: &AdmissionReading<'_, 'a>,
        tried: &BoundCandidate<'_, 'a>,
        taken: &TakenCandidate<'a>,
    ) -> Option<bool> {
        let program = self.env.program;
        if Some(reading.operator.module) != program.core()
            || reading.operator_declaration.name != SELECTS_CORE_COMPARE
        {
            return Some(true);
        }
        // GEN-7: another candidate can answer for an instance of an open
        // type, or of an open size in one, `list<Lot, N>`, so a body knows
        // this only where its `requires` states it. GEN-7b takes core's
        // general candidate as callable there, which does not say that each
        // instance selects it.
        let open = |argument: &Argument| match argument {
            Argument::Type(ty) => !whole(ty) || names_parameter(ty) || mentions_any(ty),
            Argument::Constant(constant) => constant.value.names_where(&|_| true),
            Argument::NoResult => false,
        };
        if taken.generics.iter().any(open) {
            return None;
        }
        let compare = self.selection.identity(program, "compare_")?;
        // The condition holds, so its requirement has an answer. It is read
        // with the tests underway, as the condition was (GEN-16d).
        let declared_in = self
            .answers(tried.module, tried.declaration, &taken.generics)
            .into_iter()
            .find_map(|answer| match answer {
                hir::Answer::Candidate {
                    operator, module, ..
                } if operator == (compare.module, compare.declaration) => Some(module),
                _ => None,
            })?;
        let own = Some(declared_in) == program.core();
        if !own && let Some(refused) = reading.options.refused {
            refused
                .borrow_mut()
                .insert((tried.module, tried.declaration));
        }
        Some(own)
    }
}
