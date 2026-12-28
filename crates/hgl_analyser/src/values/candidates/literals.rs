//! What a call's two literal passes leave of its candidates: one takes every
//! integer literal as an `i64`, one takes it as an `f64` where a candidate
//! does (GEN-5 R1 and R3). And whether a candidate its `requires` excludes
//! counts at R3 (GEN-5j).

use super::*;
use crate::values::fit::{arithmetic, negated};
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use crate::values::selection::LiteralReading;

/// True when an integer literal was widened among the entries of a
/// sequence or a tuple written out, or the arguments of a constructor or a
/// function's call that takes its generic arguments from its place, at any
/// depth. A literal widened inside another call by name among the entries is
/// that call's, and is not counted; one widened under a symbol that is
/// core's own arithmetic is. `value` is what `node` was read as.
pub(super) fn widens_an_entry(program: &Program, node: &SourceUse, value: &Expr) -> bool {
    let mut written = None;
    widens_within(program, value, &mut |at| {
        written
            .get_or_insert_with(|| super::adapting::writes_generics(node))
            .contains(&at)
    })
}

/// [`widens_an_entry`], where `fixed` tells the calls that write their own
/// generic arguments by where they stand.
fn widens_within(program: &Program, value: &Expr, fixed: &mut dyn FnMut(Location) -> bool) -> bool {
    let mut widens_an_entry = |value: &Expr| widens_within(program, value, &mut *fixed);
    match &value.kind {
        ExprKind::Widen(_) => true,
        // CTRL-10, ERR-12: taking the payload of a nullable conditional
        // still counts any literal widened while fitting its branches.
        ExprKind::NullRead { value, .. } => widens_an_entry(value),
        ExprKind::Sequence(entries) | ExprKind::Tuple(entries) => {
            entries.iter().any(widens_an_entry)
        }
        ExprKind::Construct { .. }
        | ExprKind::Call {
            callee: Callee::Function { .. },
            ..
        } => {
            let mut arguments = super::adapting::placed_arguments(program, value);
            arguments.any(widens_an_entry) && !fixed(value.at)
        }
        // Either side of a pair: `["a": 1]` where an `f64` is asked for.
        ExprKind::Pairs(entries) => entries
            .iter()
            .any(|(key, value)| widens_an_entry(key) || widens_an_entry(value)),
        // The value of a block, and of each branch of an `if`.
        ExprKind::Block { .. } | ExprKind::If { .. } => value
            .kind
            .branch_values()
            .is_some_and(|values| values.into_iter().any(widens_an_entry)),
        // A symbol among the entries is read with the entry's type as
        // its place, so that core's own arithmetic over literals may
        // widen them: the `1` of `[-1]`, the `1` and `2` of `[1 + 2]`,
        // where an `f64` is asked for. That is the entry's widening.
        _ => {
            negated(value).is_some_and(&mut widens_an_entry)
                || arithmetic(value)
                    .is_some_and(|(_, left, right)| widens_an_entry(left) || widens_an_entry(right))
        }
    }
}

/// GEN-5h: a literal can be an argument or part of one read by place.
pub(super) fn has_literals(given: &[Given]) -> bool {
    given
        .iter()
        .any(|argument| argument.by_place || is_integer_literal(&argument.value))
}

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

impl<'a> Typer<'a> {
    /// GEN-5: "Among candidates that tie and differ only in which
    /// integer literals they take as an `f64`, the one that takes every
    /// one of them as an `f64` is selected." So `1 + 2` where an `f64`
    /// is expected is the candidate for two `f64`, and not a tie with
    /// those that widen one literal.
    ///
    /// `selected` is the tied candidates, and is left as it is where
    /// they differ in anything else, or no one of them widens every
    /// literal.
    pub(super) fn prefer_widened(&self, selected: &mut Vec<Chosen<'a>>, given: &[Given]) {
        if selected
            .iter()
            .any(|chosen| chosen.taken.result != selected[0].taken.result)
        {
            return;
        }
        // GEN-5h.4: ignore places on which all candidates agree. A
        // generic option has a fitted value in each chosen instance,
        // both for a written call and for a requirement without HIR.
        let mut widest: Vec<usize> = (0..selected.len()).collect();
        for (position, argument) in given.iter().enumerate() {
            let types: Vec<_> = selected
                .iter()
                .map(|chosen| {
                    argument_place_type(&chosen.taken, &chosen.type_packs, chosen.bound[position])
                })
                .collect();
            if types.iter().all(|ty| *ty == types[0]) {
                continue;
            }
            if matches!(selected[0].bound[position], Place::Generic(_)) {
                // GEN-5h.2,4: a winning reading must take every differing
                // entry as float. Comparing the fitted trees also handles
                // crossed tuples, where no candidate widens every entry.
                let values: Option<Vec<_>> = selected
                    .iter()
                    .map(|chosen| {
                        let Place::Generic(slot) = chosen.bound[position] else {
                            return None;
                        };
                        let Argument::Constant(value) = &chosen.generics[slot] else {
                            return None;
                        };
                        Some(&value.value)
                    })
                    .collect();
                let Some(values) = values else { return };
                widest.retain(|&index| {
                    values
                        .iter()
                        .all(|value| widens_default_literals(value, values[index]))
                });
            } else if !argument.by_place
                && argument.explicit.is_none()
                && is_integer_literal(&argument.value)
            {
                widest.retain(|&index| types[index].is_some_and(accepts_float));
            } else {
                return;
            }
        }
        // GEN-5e.3: a literal preference cannot reverse opposite
        // exact matches. Compare just the proposed winner with its peers.
        if let [only] = widest[..]
            && selected.iter().all(|other| {
                self.exact_match(&selected[only], other, given, true) == Specific::Same
            })
        {
            let chosen = selected.swap_remove(only);
            selected.clear();
            selected.push(chosen);
        }
    }

    /// Whether the whole call shows that a candidate counts at R3 with its
    /// pack's literals read by type (GEN-5i, condition 1): it reads every
    /// sequence of every argument as the group does, and the operator's own
    /// conditions on types are told and do not fail (GEN-5j).
    pub(super) fn call_counts_by_type(
        &mut self,
        reading: &AdmissionReading<'_, '_>,
        tried: &BoundCandidate<'_, '_>,
        taken: &TakenCandidate<'_>,
    ) -> bool {
        let program = self.env.program;
        let (given, bound, packs) = (&*tried.given, &tried.bound[..], &taken.type_packs[..]);
        let alike = given.iter().zip(bound).all(|(argument, &place)| {
            let ty = parameter_type(&taken.signature, packs, place);
            !argument.by_place || reading.group.reads_alike(program, argument, ty)
        });
        if !alike {
            return false;
        }
        let (arguments, packs) = self.public_bindings(
            reading.operator,
            reading.public,
            (&taken.signature, (packs, bound)),
            (reading.wanted.place, reading.wanted.said),
            given,
        );
        let operator = (reading.operator.module, reading.operator.declaration);
        let told = self.types_told(operator, reading.public, (&arguments, &packs), &[]);
        matches!(told, TypeCondition::Holds | TypeCondition::Open)
    }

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
        let told = self.search_told(search, type_packs);
        if told == TypeCondition::Fails {
            return false;
        }
        let shown = told != TypeCondition::Untold
            && search.literals.iter().zip(reading).all(|(literal, ty)| {
                let argument = &search.given[literal.position];
                group.reads_alike(self.env.program, argument, Some(ty))
            });
        found.unproven |= !shown;
        shown
    }

    /// [`Typer::types_told`] of the candidate with the literals read so far.
    pub(super) fn search_told(
        &mut self,
        search: &PackLiteralSearch<'_>,
        type_packs: &[hir::TypePackArgument],
    ) -> TypeCondition {
        self.types_told(
            (search.module, search.declaration),
            search.signature,
            (search.generics, type_packs),
            &[],
        )
    }

    /// GEN-5j: what the conditions of the `requires` of `callee` that count
    /// with its types come to. A quantifier, and a condition on an option, a
    /// value parameter that no parameter's type writes, do not count with
    /// them.
    pub(super) fn types_told(
        &mut self,
        callee: (usize, usize),
        signature: &Signature,
        generics: (&[Argument], &[hir::TypePackArgument]),
        laws: &[(crate::body::Site, Option<bool>)],
    ) -> TypeCondition {
        let program = self.env.program;
        let declaration = &program.modules[callee.0].declarations[callee.1];
        let Some(condition) = declaration.requirement(program) else {
            return TypeCondition::Holds;
        };
        let options: Vec<_> = (signature.generics.iter())
            .filter(|generic| matches!(generic.kind, GenericKind::Value(_)))
            .filter(|generic| {
                !(signature.parameters.iter()).any(|p| mentions(&p.ty, &[generic.at]))
            })
            .map(|generic| generic.at)
            .collect();
        let mark = self.mark();
        let told = self.type_condition_part(callee, generics, &condition, &options, laws);
        self.take_back(mark, false);
        told
    }

    /// [`Typer::types_told`] of one part of the condition (GEN-15).
    fn type_condition_part(
        &mut self,
        callee: (usize, usize),
        generics: (&[Argument], &[hir::TypePackArgument]),
        part: &SourceUse,
        options: &[Location],
        laws: &[(crate::body::Site, Option<bool>)],
    ) -> TypeCondition {
        use TypeCondition::{Fails, Holds, Open, Untold};
        let program = self.env.program;
        let part = part.condition_term();
        if part.operations().all(|node| node.quantifier().is_none())
            && !part.generic_reads(program).any(|at| options.contains(&at))
        {
            return match self.condition_part_holds(callee, generics, (laws, &[]), &part) {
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
                return match self.type_condition_part(callee, generics, &side, options, laws) {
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
                *told = self.type_condition_part(callee, generics, &side, options, laws);
            }
        }
        [settles, Untold, Open]
            .into_iter()
            .find(|value| sides.contains(value))
            .unwrap_or(neither)
    }
}
