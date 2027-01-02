//! Bounded quantifier-key search for literal tuple reads in `requires`
//! (EXPR-7, GEN-10a, GEN-13). Part of [`super`] (layer 9).
//!
//! Follows each selected element step by step — including nested literal reads
//! inside index expressions — so keys in unselected elements are never
//! enumerated, and bounds multi-key combination checks by [`Limit::Instances`].

use std::collections::HashSet;
use std::ops::ControlFlow;

use hgl_diagnostics::Location;

use crate::body::terms::{Aggregate, CoreName, Head, Operand};
use crate::body::{Slot, Term, Use, walk};
use crate::constant::{
    Constants, OutsideTuple, Scope, Typed, binary_type, combined, given_type, literal_read_from,
    negated_or_not, position, typed,
};
use crate::constant_values::ordinary_type;
use crate::hir::{BinaryOperator, UnaryOperator};
use crate::limits::{Budget, Limit};
use crate::program::{Binding, Program};
use crate::types::{Argument, ConstantValue, GenericParameter, Scalar, Type};
use crate::values::SourceUse;
use crate::values::constants::with_operand_scope;
use crate::values::operands::SourceOperands;
use crate::written_use::Written;

/// EXPR-7, GEN-13: the outcome of checking a single literal tuple read under
/// quantifier-key bindings.
pub(super) enum LiteralReadOutcome {
    /// Every tried combination stayed within its tuple, or produced no integer
    /// index.
    Inside,
    /// A reachable combination put an index outside its tuple.
    Outside(OutsideTuple),
    /// GEN-13: checking quantifier-key combinations reached the program's
    /// [`Limit::Instances`] budget at this index location.
    PastLimit(Location),
}

/// Early exit while searching quantifier-key combinations for a literal read.
enum ReadStop {
    /// A reachable combination put an index outside its tuple.
    Outside(OutsideTuple),
    /// GEN-13: the combination budget was exhausted at this index location.
    PastLimit(Location),
}

/// EXPR-7, GEN-10a, GEN-13: check a single literal tuple read `at` in a
/// `requires`, binding quantifier keys from `keys` on demand within the
/// program's [`Limit::Instances`] budget.
pub(super) fn outside_literal_read<'k>(
    at: &SourceUse,
    generics: &[GenericParameter],
    given: &[(Location, &Argument)],
    constants: (&Program, &Constants),
    keys: &'k dyn Fn(Location) -> Option<&'k [Argument]>,
) -> LiteralReadOutcome {
    with_operand_scope(at.at().file, generics, given, constants, |scope| {
        let Some((literal, mut reads)) = required_literal(at.view()) else {
            return LiteralReadOutcome::Inside;
        };
        reads.reverse();
        let mut search = ReadSearch {
            keys,
            budget: scope.program.limits.budget(Limit::Instances),
            bound_depth: 0,
        };
        match search.outside_of_node(literal, &reads, scope) {
            ControlFlow::Continue(()) => LiteralReadOutcome::Inside,
            ControlFlow::Break(ReadStop::Outside(found)) => LiteralReadOutcome::Outside(found),
            ControlFlow::Break(ReadStop::PastLimit(loc)) => LiteralReadOutcome::PastLimit(loc),
        }
    })
}

/// Shared key-domain lookup and GEN-13 combination budget for one literal
/// tuple read.
struct ReadSearch<'k> {
    keys: &'k dyn Fn(Location) -> Option<&'k [Argument]>,
    budget: Budget,
    /// Number of quantifier keys bound along the active search path. Single-key
    /// scans are linear in the pack's own keys; the budget applies when two or
    /// more keys combine.
    bound_depth: usize,
}

/// Outcome of indexing an aggregate literal at one read step.
enum AggregateStep {
    /// No element can be selected for this key value.
    Skip,
    /// The index falls outside a tuple literal.
    Outside(OutsideTuple),
    /// Descend into the input at this position when further reads follow.
    Select(usize),
}

/// True for `base.member` and `base[key]`.
fn reads_a_part(at: Written<'_>) -> bool {
    matches!(
        at.term(),
        Term::Apply {
            head: Head::Identity(CoreName::GetAttr | CoreName::GetItem),
            ..
        }
    )
}

/// The literal tuple or list that `at` reads in a `requires`, with the reads
/// taken of it (outermost first).
fn required_literal(at: Written<'_>) -> Option<(Written<'_>, Vec<Written<'_>>)> {
    let mut reads = Vec::new();
    let mut base = at;
    while reads_a_part(base) {
        reads.push(base);
        base = base.operand(Operand::Base)?.ungrouped();
    }
    (matches!(
        base.aggregate(),
        Some(Aggregate::Product | Aggregate::Sequence)
    ) && at.body().parents.root(at.used.term) == Some(Slot::Requires))
    .then_some((base, reads))
}

/// True for a value typed as an `i64` index (EXPR-7).
fn is_index(key: &Typed) -> bool {
    matches!(key.ty(), Some(Type::Scalar(Scalar::I64)))
}

/// True where `val` is a non-failing, non-nullable, non-`any` scalar value
/// suitable for unconfigured unary or binary folding (OPS-1, TYPE-14).
fn is_plain_scalar(val: &Typed) -> bool {
    !val.evaluation_failed()
        && matches!(val.ty(), Some(Type::Scalar(scalar)) if *scalar != Scalar::Any)
}

/// True where `expr` references the local declared at `target`.
fn mentions_location(program: &Program, expr: Written<'_>, target: Location) -> bool {
    walk::references(expr.body(), expr.used).any(|name| {
        matches!(
            program.binding_of(expr.owner, name),
            Some(Binding::Local { at, .. }) if *at == target
        )
    })
}

/// True where any key expression in `reads` references `target`.
fn reads_mention_location(program: &Program, reads: &[Written<'_>], target: Location) -> bool {
    reads
        .iter()
        .filter_map(|&read| read.operand(Operand::Key))
        .any(|key| mentions_location(program, key, target))
}

/// True where `expr` or any key expression in `reads` references a key in
/// `bound`.
fn mentions_any_bound(
    program: &Program,
    expr: Written<'_>,
    reads: &[Written<'_>],
    bound: &[(Location, &Argument)],
) -> bool {
    bound.iter().any(|&(target, _)| {
        mentions_location(program, expr, target) || reads_mention_location(program, reads, target)
    })
}

/// True where `expr` contains a literal tuple or list read whose selection can
/// drop unbound quantifier keys from unselected elements.
fn contains_required_literal(expr: Written<'_>) -> bool {
    walk::written(expr.body(), [expr.used])
        .iter()
        .any(|written| {
            let at = expr.to(Use {
                term: written.term,
                at: written.site,
            });
            reads_a_part(at) && required_literal(at).is_some()
        })
}

/// Extracts `(left, right, operator)` from an unconfigured binary expression
/// whose operator can fold scalar operands toward an index (NUM-1, OPS-1).
fn index_binary<'b>(expr: Written<'b>) -> Option<(Written<'b>, Written<'b>, BinaryOperator)> {
    let Term::Apply {
        head: Head::Identity(CoreName::Binary(operator)),
        ..
    } = expr.term()
    else {
        return None;
    };
    if !matches!(
        operator,
        BinaryOperator::Add
            | BinaryOperator::Subtract
            | BinaryOperator::Multiply
            | BinaryOperator::Divide
            | BinaryOperator::FloorDivide
            | BinaryOperator::Modulo
    ) {
        return None;
    }
    let left = expr.operand(Operand::Left)?;
    let right = expr.operand(Operand::Right)?;
    Some((left, right, *operator))
}

impl<'k> ReadSearch<'k> {
    /// Unbound quantifier keys referenced by `expr` that `self.keys` provides
    /// values for, in first-occurrence order.
    fn unbound_keys(&self, expr: Written<'_>, scope: &Scope) -> Vec<(Location, &'k [Argument])> {
        let mut found = Vec::new();
        for name in walk::references(expr.body(), expr.used) {
            if let Some(Binding::Local { at, .. }) = scope.program.binding_of(expr.owner, name)
                && !scope.arguments.iter().any(|(bound, _)| bound == at)
                && !found.iter().any(|(seen, _)| seen == at)
                && let Some(values) = (self.keys)(*at)
            {
                found.push((*at, values));
            }
        }
        found
    }

    /// Runs `check` with each combination of values for `choices` added to
    /// `scope`, stopping at the first [`ReadStop`] or once `self.budget` is
    /// spent when two or more quantifier keys combine (GEN-13).
    fn with_bound_keys(
        &mut self,
        scope: &Scope,
        choices: &[(Location, &[Argument])],
        limit_at: Location,
        check: &mut dyn FnMut(&mut Self, &Scope<'_>) -> ControlFlow<ReadStop>,
    ) -> ControlFlow<ReadStop> {
        let Some(((at, values), rest)) = choices.split_first() else {
            if self.bound_depth > 1 && self.budget.spend(1).is_err() {
                return ControlFlow::Break(ReadStop::PastLimit(limit_at));
            }
            return check(self, scope);
        };
        self.bound_depth += 1;
        let mut outcome = ControlFlow::Continue(());
        for value in *values {
            let mut arguments = scope.arguments.to_vec();
            arguments.push((*at, value));
            let next = Scope {
                parameter: &|query| {
                    if query == *at
                        && let Argument::Constant(constant) = value
                    {
                        return given_type(scope.program, &constant.value);
                    }
                    (scope.parameter)(query)
                },
                arguments: &arguments,
                ..*scope
            };
            if let ControlFlow::Break(stop) = self.with_bound_keys(&next, rest, limit_at, check) {
                outcome = ControlFlow::Break(stop);
                break;
            }
        }
        self.bound_depth -= 1;
        outcome
    }

    /// True where `elem` is guaranteed to evaluate without failure to an `i64`
    /// under every choice of unbound quantifier keys (EXPR-9, ERR-9).
    fn guaranteed_int_element(&self, elem: Written<'_>, scope: &Scope) -> bool {
        let elem = elem.ungrouped().own();
        if matches!(elem.term(), Term::Reference { .. })
            && let Some(Binding::Local { at, .. }) = scope.program.binding_of(elem.owner, elem.used)
            && !scope.arguments.iter().any(|(bound, _)| bound == at)
            && let Some(values) = (self.keys)(*at)
        {
            return !values.is_empty()
                && values.iter().all(|arg| {
                    matches!(
                        arg,
                        Argument::Constant(c) if matches!(c.value, ConstantValue::Int(_))
                    )
                });
        }
        if !self.unbound_keys(elem, scope).is_empty() {
            return false;
        }
        typed((elem.owner, elem.used), None, scope).is_ok_and(|val| {
            !val.evaluation_failed() && is_index(&val) && matches!(val.value, ConstantValue::Int(_))
        })
    }

    /// True where `node` is a homogeneous non-empty list literal of nesting
    /// `depth` whose leaf entries all evaluate without failure to `i64`, so
    /// projecting one element without binding keys in sibling elements preserves
    /// both list element typing (EXPR-9) and evaluation failure (ERR-9).
    fn guaranteed_list_shape(&self, node: Written<'_>, depth: usize, scope: &Scope) -> bool {
        let node = node.ungrouped();
        if node.aggregate() != Some(Aggregate::Sequence) {
            return false;
        }
        let entries: Vec<_> = node.entries().collect();
        if entries.is_empty() {
            return false;
        }
        if depth == 0 {
            entries
                .into_iter()
                .all(|entry| self.guaranteed_int_element(entry, scope))
        } else {
            entries
                .into_iter()
                .all(|entry| self.guaranteed_list_shape(entry, depth - 1, scope))
        }
    }

    /// Evaluates the index expression `expr`, binding quantifier keys lazily
    /// across nested literal reads so unselected elements do not enumerate
    /// unused keys (EXPR-7, GEN-10a, #6077).
    fn eval_index_values(
        &mut self,
        expr: Written<'_>,
        scope: &Scope,
        limit_at: Location,
        outer_used: &dyn Fn(Location) -> bool,
        on_value: &mut dyn FnMut(&mut Self, &Scope<'_>, &Typed) -> ControlFlow<ReadStop>,
    ) -> ControlFlow<ReadStop> {
        let expr = expr.ungrouped();
        if expr.child_use(expr.used).is_none() {
            return ControlFlow::Continue(());
        }
        let choices = self.unbound_keys(expr, scope);
        if choices.is_empty() {
            if let Ok(value) = typed((expr.owner, expr.used), None, scope) {
                return on_value(self, scope, &value);
            }
            return ControlFlow::Continue(());
        }
        if let Some((literal, mut inner_reads)) = required_literal(expr)
            && !inner_reads.is_empty()
        {
            inner_reads.reverse();
            return self.eval_literal_read(
                (literal, &inner_reads),
                scope,
                limit_at,
                outer_used,
                on_value,
            );
        }
        if !walk::configured(expr.body(), expr.used) {
            if let Term::Apply {
                head: Head::Identity(CoreName::Unary(UnaryOperator::Negate)),
                ..
            } = expr.term()
                && let Some(sole) = expr.operand(Operand::Sole)
                && contains_required_literal(sole)
            {
                return self.eval_index_values(
                    sole,
                    scope,
                    limit_at,
                    outer_used,
                    &mut |search, scope, val| {
                        if !is_plain_scalar(val) {
                            return ControlFlow::Continue(());
                        }
                        let value = negated_or_not(UnaryOperator::Negate, &val.value);
                        let Some(ty) = ordinary_type(scope.program, &value) else {
                            return ControlFlow::Continue(());
                        };
                        let result = Typed::of(value, Some(ty));
                        on_value(search, scope, &result)
                    },
                );
            }
            if let Some((left, right, operator)) = index_binary(expr)
                && (contains_required_literal(left) || contains_required_literal(right))
            {
                let left_used =
                    |loc| outer_used(loc) || mentions_location(scope.program, right, loc);
                return self.eval_index_values(
                    left,
                    scope,
                    limit_at,
                    &left_used,
                    &mut |search, left_scope, left_val| {
                        if !is_plain_scalar(left_val) {
                            return ControlFlow::Continue(());
                        }
                        search.eval_index_values(
                            right,
                            left_scope,
                            limit_at,
                            outer_used,
                            &mut |search, right_scope, right_val| {
                                if !is_plain_scalar(right_val) {
                                    return ControlFlow::Continue(());
                                }
                                let Some(expected_ty) =
                                    binary_type(operator, left_val.ty(), right_val.ty())
                                else {
                                    return ControlFlow::Continue(());
                                };
                                let value = combined(operator, &left_val.value, &right_val.value);
                                let Some(ty) = ordinary_type(right_scope.program, &value) else {
                                    return ControlFlow::Continue(());
                                };
                                if ty != expected_ty {
                                    return ControlFlow::Continue(());
                                }
                                let result = Typed::of(value, Some(ty));
                                on_value(search, right_scope, &result)
                            },
                        )
                    },
                );
            }
        }
        self.with_bound_keys(scope, &choices, limit_at, &mut |search, scope| {
            let Ok(value) = typed((expr.owner, expr.used), None, scope) else {
                return ControlFlow::Continue(());
            };
            on_value(search, scope, &value)
        })
    }

    /// Follows `reads` (innermost first) from `node` inside an index
    /// expression, descending only into the selected element so unused keys in
    /// other elements are never bound (EXPR-7, GEN-10a, #6077).
    fn eval_literal_read(
        &mut self,
        (node, reads): (Written<'_>, &[Written<'_>]),
        scope: &Scope,
        limit_at: Location,
        outer_used: &dyn Fn(Location) -> bool,
        on_value: &mut dyn FnMut(&mut Self, &Scope<'_>, &Typed) -> ControlFlow<ReadStop>,
    ) -> ControlFlow<ReadStop> {
        let Some((&at, rest)) = reads.split_first() else {
            return self.eval_index_values(node, scope, limit_at, outer_used, on_value);
        };
        let node = node.ungrouped();
        if let Some((literal, mut inner_reads)) = required_literal(node)
            && !inner_reads.is_empty()
        {
            inner_reads.reverse();
            inner_reads.extend_from_slice(reads);
            return self.eval_literal_read(
                (literal, &inner_reads),
                scope,
                limit_at,
                outer_used,
                on_value,
            );
        }
        let is_product = node.aggregate() == Some(Aggregate::Product);
        let is_sequence = !is_product && self.guaranteed_list_shape(node, rest.len(), scope);
        if is_product || is_sequence {
            let Some(key_at) = at.operand(Operand::Key) else {
                return ControlFlow::Continue(());
            };
            let entries: Vec<_> = node.entries().collect();
            let before = scope.arguments.len();
            let mut checked_independent = HashSet::new();
            let key_used = |loc| {
                outer_used(loc)
                    || mentions_location(scope.program, node, loc)
                    || reads_mention_location(scope.program, rest, loc)
            };
            return self.eval_index_values(
                key_at,
                scope,
                limit_at,
                &key_used,
                &mut |search, scope, key| {
                    if !is_index(key) || key.evaluation_failed() {
                        return ControlFlow::Continue(());
                    }
                    let ConstantValue::Int(chosen) = key.value else {
                        return ControlFlow::Continue(());
                    };
                    let Some(selected) = position(chosen, entries.len()) else {
                        return ControlFlow::Continue(());
                    };
                    let element = entries[selected];
                    let newly_bound = &scope.arguments[before..];
                    let independent =
                        !mentions_any_bound(scope.program, element, rest, newly_bound)
                            && !newly_bound.iter().any(|&(loc, _)| outer_used(loc));
                    if independent && !checked_independent.insert(selected) {
                        return ControlFlow::Continue(());
                    }
                    search.eval_literal_read((element, rest), scope, limit_at, outer_used, on_value)
                },
            );
        }
        let choices = self.branch_keys(node, reads, scope);
        let read_uses: Vec<Use> = reads.iter().map(|read| read.used).collect();
        if choices.is_empty() {
            let mut outside = None;
            if let Ok(value) =
                literal_read_from((node.owner, node.used), &read_uses, scope, &mut outside)
                && !value.evaluation_failed()
            {
                return on_value(self, scope, &value);
            }
            return ControlFlow::Continue(());
        }
        self.with_bound_keys(scope, &choices, limit_at, &mut |search, scope| {
            let mut outside = None;
            let Ok(value) =
                literal_read_from((node.owner, node.used), &read_uses, scope, &mut outside)
            else {
                return ControlFlow::Continue(());
            };
            if value.evaluation_failed() {
                return ControlFlow::Continue(());
            }
            on_value(search, scope, &value)
        })
    }

    /// Unbound quantifier keys referenced by `node` or any key expression in
    /// `reads`, in first-occurrence order.
    fn branch_keys(
        &self,
        node: Written<'_>,
        reads: &[Written<'_>],
        scope: &Scope,
    ) -> Vec<(Location, &'k [Argument])> {
        let mut choices = self.unbound_keys(node, scope);
        for &read in reads {
            if let Some(key) = read.operand(Operand::Key) {
                for choice in self.unbound_keys(key, scope) {
                    if !choices.iter().any(|(seen, _)| *seen == choice.0) {
                        choices.push(choice);
                    }
                }
            }
        }
        choices
    }

    /// Evaluates one indexing step `at` against an aggregate literal `node`,
    /// binding only the unbound keys needed by `at`'s index and deduplicating
    /// repeated selections whose keys do not appear in the chosen element or
    /// `rest`.
    fn outside_of_aggregate(
        &mut self,
        node: Written<'_>,
        at: Written<'_>,
        rest: &[Written<'_>],
        scope: &Scope,
        choose: impl Fn(&Typed, Location) -> AggregateStep,
    ) -> ControlFlow<ReadStop> {
        let Some(key_at) = at.operand(Operand::Key) else {
            return ControlFlow::Continue(());
        };
        let key_loc = key_at.at();
        let entries: Vec<_> = node.entries().collect();
        let before = scope.arguments.len();
        let mut checked_independent = HashSet::new();
        let outer_used = |loc| {
            mentions_location(scope.program, node, loc)
                || reads_mention_location(scope.program, rest, loc)
        };
        self.eval_index_values(
            key_at,
            scope,
            key_loc,
            &outer_used,
            &mut |search, scope, key| {
                let selected = match choose(key, key_loc) {
                    AggregateStep::Skip => return ControlFlow::Continue(()),
                    AggregateStep::Outside(found) => {
                        return ControlFlow::Break(ReadStop::Outside(found));
                    }
                    AggregateStep::Select(selected) => selected,
                };
                if rest.is_empty() {
                    return ControlFlow::Continue(());
                }
                let element = entries[selected];
                let newly_bound = &scope.arguments[before..];
                if !mentions_any_bound(scope.program, element, rest, newly_bound)
                    && !checked_independent.insert(selected)
                {
                    return ControlFlow::Continue(());
                }
                search.outside_of_node(element, rest, scope)
            },
        )
    }

    /// Follows `reads` (innermost first) from `node`, binding only the
    /// quantifier keys needed at each step and descending only into the
    /// selected element.
    fn outside_of_node(
        &mut self,
        node: Written<'_>,
        reads: &[Written<'_>],
        scope: &Scope,
    ) -> ControlFlow<ReadStop> {
        let Some((&at, rest)) = reads.split_first() else {
            return ControlFlow::Continue(());
        };
        let node = node.ungrouped();
        if let Some((literal, mut inner_reads)) = required_literal(node)
            && !inner_reads.is_empty()
        {
            inner_reads.reverse();
            inner_reads.extend_from_slice(reads);
            return self.outside_of_node(literal, &inner_reads, scope);
        }
        if node.aggregate() == Some(Aggregate::Product) {
            let count = node.entries().count();
            return self.outside_of_aggregate(node, at, rest, scope, |key, key_loc| {
                if !is_index(key) || key.evaluation_failed() {
                    return AggregateStep::Skip;
                }
                let ConstantValue::Int(chosen) = key.value else {
                    return AggregateStep::Skip;
                };
                match position(chosen, count) {
                    Some(selected) => AggregateStep::Select(selected),
                    None => AggregateStep::Outside(OutsideTuple {
                        at: key_loc,
                        index: chosen,
                        length: count as u64,
                    }),
                }
            });
        }
        if node.aggregate() == Some(Aggregate::Sequence) {
            if rest.is_empty() {
                return ControlFlow::Continue(());
            }
            let entries: Vec<_> = node.entries().collect();
            if entries.is_empty() || entries.iter().any(|entry| entry.null()) {
                return ControlFlow::Continue(());
            }
            let Some(fallback) = entries.iter().position(|entry| {
                let elem = entry.ungrouped();
                !(elem.aggregate() == Some(Aggregate::Sequence) && elem.entries().next().is_none())
            }) else {
                return ControlFlow::Continue(());
            };
            let count = entries.len();
            return self.outside_of_aggregate(node, at, rest, scope, |key, _| {
                if !is_index(key) {
                    return AggregateStep::Skip;
                }
                let selected = match key.value {
                    ConstantValue::Int(chosen) if !key.evaluation_failed() => {
                        position(chosen, count).unwrap_or(fallback)
                    }
                    _ => fallback,
                };
                AggregateStep::Select(selected)
            });
        }
        let choices = self.branch_keys(node, reads, scope);
        let limit_at = reads
            .iter()
            .filter_map(|read| read.operand(Operand::Key))
            .find(|&key| !self.unbound_keys(key, scope).is_empty())
            .or_else(|| at.operand(Operand::Key))
            .unwrap_or(node)
            .at();
        let read_uses: Vec<Use> = reads.iter().map(|read| read.used).collect();
        let run = |scope: &Scope| {
            let mut outside = None;
            let _ = literal_read_from((node.owner, node.used), &read_uses, scope, &mut outside);
            match outside {
                Some(found) => ControlFlow::Break(ReadStop::Outside(found)),
                None => ControlFlow::Continue(()),
            }
        };
        if choices.is_empty() {
            return run(scope);
        }
        self.with_bound_keys(scope, &choices, limit_at, &mut |_, scope| run(scope))
    }
}
