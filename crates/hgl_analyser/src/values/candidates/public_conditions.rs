//! What a condition with laws says of a call (GEN-3, GEN-15, GEN-18): the
//! laws an operator's own `requires` asks of the call's functions, and
//! whether a part of a condition refuses the call. Part of [`super`],
//! whose selection asks both.

use super::*;
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;

impl<'a> Typer<'a> {
    /// GEN-18, GEN-3: what this call answers to each law the operator's
    /// own `requires` asks of one of its function parameters.
    pub(super) fn public_laws(
        &self,
        reading: &AdmissionReading<'_, 'a>,
        tried: &BoundCandidate<'_, 'a>,
    ) -> Vec<(crate::body::Site, Option<bool>)> {
        let Some(condition) = reading.operator_declaration.requirement(self.env.program) else {
            return Vec::new();
        };
        let operator = (reading.operator.module, reading.operator.declaration);
        crate::values::law_calls::verdicts(&condition, &|node| {
            self.law_call(operator, reading.public, node, &|parameter| {
                let slot = reading
                    .public
                    .candidate_parameters(tried.signature)
                    .nth(parameter)??;
                let position = tried
                    .bound
                    .iter()
                    .position(|place| place.parameter() == Some(slot))?;
                Some(&tried.given[position].value)
            })
        })
    }

    /// True when `part` of the `requires` of `callee` is false whatever
    /// its quantifiers come to, each being left untold (GEN-15).
    pub(in crate::values) fn condition_refuses(
        &mut self,
        callee: (usize, usize),
        generics: (&[Argument], &[hir::TypePackArgument]),
        laws: &[(crate::body::Site, Option<bool>)],
        part: &SourceUse,
    ) -> bool {
        let part = part.condition_term();
        // A part with no quantifier is judged as it is written.
        if part.operations().all(|node| node.quantifier().is_none()) {
            return self.condition_part_holds(callee, generics, (laws, &[]), &part) == Some(false);
        }
        let both = match part.predicate() {
            Some(Predicate::And) => true,
            Some(Predicate::Or) => false,
            // A quantifier, or the negation of a part that has one.
            _ => return false,
        };
        let mut sides = [Operand::Left, Operand::Right]
            .into_iter()
            .filter_map(|slot| part.operand(slot));
        // A conjunction is refused by either side, a disjunction by both.
        if both {
            sides.any(|side| self.condition_refuses(callee, generics, laws, &side))
        } else {
            sides.all(|side| self.condition_refuses(callee, generics, laws, &side))
        }
    }
}
