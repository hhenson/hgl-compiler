//! Bounded quantifier-key search for literal tuple reads in `requires`
//! (EXPR-7, GEN-10a, GEN-13). Part of [`super`] (layer 9).
//!
//! Follows each selected element step by step — including nested literal reads
//! inside index expressions — so keys in unselected elements are never
//! enumerated, and bounds combination checks by [`Limit::Instances`].

use std::collections::HashSet;
use std::ops::ControlFlow;

use hgl_diagnostics::Location;
use hgl_source::FileId;

use crate::body::terms::{Aggregate, CoreName, Head, Input, Literal, Operand, Primitive};
use crate::body::walk::{self, own};
use crate::body::{OwnerBody, OwnerId, Slot, Term, Use};
use crate::constant::{
    Constants, OutsideTuple, Scope, Typed, combined, given_type, position, typed,
};
use crate::constant_values::{ConstantParts, Selected};
use crate::hir::{BinaryOperator, UnaryOperator};
use crate::limits::{Budget, Limit};
use crate::program::{Binding, Program};
use crate::types::{Argument, ConstantValue, GenericParameter, Scalar, Type};
use crate::values::SourceUse;
use crate::values::constants::with_operand_scope;
use crate::values::operands::SourceOperands;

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

/// A body-tree expression with its owner, used to walk literal reads without
/// copying.
#[derive(Clone, Copy)]
struct At<'b> {
    owner: OwnerId,
    body: &'b OwnerBody,
    used: Use,
}

impl<'b> At<'b> {
    fn to(self, used: Use) -> Self {
        Self { used, ..self }
    }

    fn term(self) -> &'b Term {
        self.body.term(self.used.term)
    }

    fn location(self, file: FileId) -> Location {
        Location::new(file, self.body.origin(self.used.at).span)
    }

    fn own(self) -> Self {
        self.to(own(self.body, self.used))
    }

    fn ungrouped(self) -> Self {
        self.to(walk::ungrouped(self.body, self.used)).own()
    }

    fn missing(self) -> bool {
        matches!(self.term(), Term::Gap { surviving } if surviving.is_empty())
    }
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
        let root = At {
            owner: at.owner,
            body: scope.program.body_tree.owner(at.owner),
            used: at.used,
        };
        let Some((literal, mut reads)) = required_literal(root) else {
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
fn reads_a_part(at: At<'_>) -> bool {
    matches!(
        at.term(),
        Term::Apply {
            head: Head::Identity(CoreName::GetAttr | CoreName::GetItem),
            ..
        }
    )
}

/// The input of `at` in operand slot `slot`.
fn operand<'b>(at: At<'b>, slot: Operand) -> Option<&'b Input> {
    at.term().operand(slot)
}

/// Written non-missing inputs of an application term.
fn written_inputs<'b>(at: At<'b>) -> Vec<&'b Input> {
    match at.term() {
        Term::Apply { inputs, .. } => inputs
            .iter()
            .filter(|input| !at.to(input.value).missing())
            .collect(),
        _ => Vec::new(),
    }
}

/// True where `literal` constructs `aggregate`.
fn constructs(literal: At<'_>, aggregate: Aggregate) -> bool {
    matches!(
        literal.term(),
        Term::Apply {
            head: Head::Primitive(Primitive::Aggregate(written)),
            ..
        } if *written == aggregate
    )
}

/// What the part read `at` is taken of, without surrounding parentheses.
fn base_of(at: At<'_>) -> Option<At<'_>> {
    let input = operand(at, Operand::Base)?;
    Some(at.to(walk::ungrouped(at.body, input.value)))
}

/// The literal tuple or list that `at` reads in a `requires`, with the reads
/// taken of it (outermost first).
fn required_literal(at: At<'_>) -> Option<(At<'_>, Vec<At<'_>>)> {
    let mut reads = Vec::new();
    let mut base = at;
    while reads_a_part(base) {
        reads.push(base);
        base = base_of(base)?;
    }
    (matches!(
        base.term(),
        Term::Apply {
            head: Head::Primitive(Primitive::Aggregate(
                Aggregate::Product | Aggregate::Sequence,
            )),
            ..
        }
    ) && at.body.parents.root(at.used.term) == Some(Slot::Requires))
    .then_some((base, reads))
}

/// True for a value typed as an `i64` index (EXPR-7).
fn is_index(key: &Typed) -> bool {
    matches!(key.ty(), Some(Type::Scalar(Scalar::I64)))
}

/// True where `expr` references the local declared at `target`.
fn mentions_location(program: &Program, expr: At<'_>, target: Location) -> bool {
    walk::references(expr.body, expr.used).any(|name| {
        matches!(
            program.binding_of(expr.owner, name),
            Some(Binding::Local { at, .. }) if *at == target
        )
    })
}

/// True where any key expression in `reads` references `target`.
fn reads_mention_location(program: &Program, reads: &[At<'_>], target: Location) -> bool {
    reads
        .iter()
        .filter_map(|&read| operand(read, Operand::Key).map(|key| read.to(key.value)))
        .any(|key| mentions_location(program, key, target))
}

/// True where `expr` or any key expression in `reads` references a key in
/// `bound`.
fn mentions_any_bound(
    program: &Program,
    expr: At<'_>,
    reads: &[At<'_>],
    bound: &[(Location, &Argument)],
) -> bool {
    bound.iter().any(|&(target, _)| {
        mentions_location(program, expr, target) || reads_mention_location(program, reads, target)
    })
}

/// True where `expr` contains a literal tuple or list read whose selection can
/// drop unbound quantifier keys from unselected elements.
fn contains_required_literal(expr: At<'_>) -> bool {
    walk::written(expr.body, [expr.used]).iter().any(|written| {
        let at = expr.to(Use {
            term: written.term,
            at: written.site,
        });
        reads_a_part(at) && required_literal(at).is_some()
    })
}

/// Extracts `(left, right, operator)` from an unconfigured binary expression
/// whose operator is integer index arithmetic.
fn index_binary<'b>(expr: At<'b>) -> Option<(At<'b>, At<'b>, BinaryOperator)> {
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
            | BinaryOperator::FloorDivide
            | BinaryOperator::Modulo
    ) {
        return None;
    }
    let left = expr.to(operand(expr, Operand::Left)?.value);
    let right = expr.to(operand(expr, Operand::Right)?.value);
    (!left.missing() && !right.missing()).then_some((left, right, *operator))
}

/// Applies `reads` (innermost first) to a non-aggregate `base`, recording the
/// first index outside a tuple in `outside` (EXPR-7). Returns the resulting
/// value when every step succeeds.
fn apply_reads(
    base: At<'_>,
    reads: &[At<'_>],
    scope: &Scope,
    outside: &mut Option<OutsideTuple>,
) -> Option<Typed> {
    let mut current = typed((base.owner, base.used), None, scope).ok()?;
    let mut failed = current.evaluation_failed();
    for &at in reads {
        let key_at = at.to(operand(at, Operand::Key)?.value);
        let key = typed((key_at.owner, key_at.used), None, scope).ok()?;
        if !is_index(&key) {
            return None;
        }
        let selected = match (current.ty(), &key.value) {
            (Some(Type::Tuple(_)), _) if key.evaluation_failed() => None,
            (None, _) if failed => None,
            (Some(Type::List { element, .. }), _) => Some((**element).clone()),
            (Some(Type::Tuple(types)), ConstantValue::Int(chosen)) => {
                let selected = position(*chosen, types.len());
                if selected.is_none() {
                    *outside = Some(OutsideTuple {
                        at: key_at.location(scope.file),
                        index: *chosen,
                        length: types.len() as u64,
                    });
                }
                selected.map(|idx| types[idx].clone())
            }
            _ => return None,
        };
        let Some(ty) = selected else {
            failed = true;
            current = Typed::of(ConstantValue::Unevaluated, None);
            continue;
        };
        if failed || key.evaluation_failed() {
            failed = true;
            current = Typed::of(ConstantValue::Unevaluated, Some(ty));
            continue;
        }
        match current.value.entry(&key.value) {
            Selected::Value(next) => current = Typed::of(next, Some(ty)),
            Selected::Outside => {
                failed = true;
                current = Typed::of(ConstantValue::Unevaluated, Some(ty));
            }
            Selected::Untold => return None,
        }
    }
    (!failed).then_some(current)
}

impl<'k> ReadSearch<'k> {
    /// Unbound quantifier keys referenced by `expr` that `self.keys` provides
    /// values for, in first-occurrence order.
    fn unbound_keys(&self, expr: At<'_>, scope: &Scope) -> Vec<(Location, &'k [Argument])> {
        let mut found = Vec::new();
        for name in walk::references(expr.body, expr.used) {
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

    /// True where a list literal `node` inside an index expression can select
    /// its indexed element without evaluating the other elements. Lists with
    /// `null` yield a nullable element (not an `i64` index), and a final list
    /// step whose elements include a non-integer literal or a name-only key
    /// domain cannot form a `list<i64>`.
    fn lazy_sequence_index(&self, node: At<'_>, rest: &[At<'_>], scope: &Scope) -> bool {
        let inputs = written_inputs(node);
        if inputs.is_empty() {
            return false;
        }
        inputs.iter().all(|input| {
            let elem = node.to(input.value).own();
            if matches!(elem.term(), Term::Atom(Literal::Null)) {
                return false;
            }
            if !rest.is_empty() {
                return true;
            }
            match elem.term() {
                Term::Atom(Literal::Integer(_)) => true,
                Term::Atom(_) => false,
                _ => {
                    let keys = self.unbound_keys(elem, scope);
                    keys.iter().all(|(_, values)| {
                        values.iter().any(|arg| {
                            matches!(
                                arg,
                                Argument::Constant(c) if matches!(c.value, ConstantValue::Int(_))
                            )
                        })
                    })
                }
            }
        })
    }

    /// Evaluates the index expression `expr`, binding quantifier keys lazily
    /// across nested literal reads so unselected elements do not enumerate
    /// unused keys (EXPR-7, GEN-10a, #6077).
    fn eval_index_values(
        &mut self,
        expr: At<'_>,
        scope: &Scope,
        limit_at: Location,
        outer_used: &dyn Fn(Location) -> bool,
        on_value: &mut dyn FnMut(&mut Self, &Scope<'_>, &Typed) -> ControlFlow<ReadStop>,
    ) -> ControlFlow<ReadStop> {
        let expr = expr.ungrouped();
        if expr.missing() {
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
        if !walk::configured(expr.body, expr.used) {
            if let Term::Apply {
                head: Head::Identity(CoreName::Unary(UnaryOperator::Negate)),
                ..
            } = expr.term()
                && let Some(sole) = operand(expr, Operand::Sole)
                && contains_required_literal(expr.to(sole.value))
            {
                return self.eval_index_values(
                    expr.to(sole.value),
                    scope,
                    limit_at,
                    outer_used,
                    &mut |search, scope, val| {
                        if val.evaluation_failed() || !is_index(val) {
                            return ControlFlow::Continue(());
                        }
                        let ConstantValue::Int(n) = val.value else {
                            return ControlFlow::Continue(());
                        };
                        let Some(neg) = n.checked_neg() else {
                            return ControlFlow::Continue(());
                        };
                        let result =
                            Typed::of(ConstantValue::Int(neg), Some(Type::Scalar(Scalar::I64)));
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
                        if left_val.evaluation_failed() || !is_index(left_val) {
                            return ControlFlow::Continue(());
                        }
                        search.eval_index_values(
                            right,
                            left_scope,
                            limit_at,
                            outer_used,
                            &mut |search, right_scope, right_val| {
                                if right_val.evaluation_failed() || !is_index(right_val) {
                                    return ControlFlow::Continue(());
                                }
                                let ConstantValue::Int(res) =
                                    combined(operator, &left_val.value, &right_val.value)
                                else {
                                    return ControlFlow::Continue(());
                                };
                                let result = Typed::of(
                                    ConstantValue::Int(res),
                                    Some(Type::Scalar(Scalar::I64)),
                                );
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
        (node, reads): (At<'_>, &[At<'_>]),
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
        let is_product = constructs(node, Aggregate::Product);
        let is_sequence = !is_product
            && constructs(node, Aggregate::Sequence)
            && self.lazy_sequence_index(node, rest, scope);
        if is_product || is_sequence {
            let Some(key_input) = operand(at, Operand::Key) else {
                return ControlFlow::Continue(());
            };
            let key_at = at.to(key_input.value);
            let inputs = written_inputs(node);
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
                    let Some(selected) = position(chosen, inputs.len()) else {
                        return ControlFlow::Continue(());
                    };
                    let element = node.to(inputs[selected].value);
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
        if choices.is_empty() {
            let mut outside = None;
            if let Some(value) = apply_reads(node, reads, scope, &mut outside) {
                return on_value(self, scope, &value);
            }
            return ControlFlow::Continue(());
        }
        self.with_bound_keys(scope, &choices, limit_at, &mut |search, scope| {
            let mut outside = None;
            let Some(value) = apply_reads(node, reads, scope, &mut outside) else {
                return ControlFlow::Continue(());
            };
            on_value(search, scope, &value)
        })
    }

    /// Unbound quantifier keys referenced by `node` or any key expression in
    /// `reads`, in first-occurrence order.
    fn branch_keys(
        &self,
        node: At<'_>,
        reads: &[At<'_>],
        scope: &Scope,
    ) -> Vec<(Location, &'k [Argument])> {
        let mut choices = self.unbound_keys(node, scope);
        for &read in reads {
            if let Some(key) = operand(read, Operand::Key) {
                for choice in self.unbound_keys(read.to(key.value), scope) {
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
        node: At<'_>,
        at: At<'_>,
        rest: &[At<'_>],
        scope: &Scope,
        choose: impl Fn(&Typed, Location) -> AggregateStep,
    ) -> ControlFlow<ReadStop> {
        let Some(key_input) = operand(at, Operand::Key) else {
            return ControlFlow::Continue(());
        };
        let key_at = at.to(key_input.value);
        let key_loc = key_at.location(scope.file);
        let inputs = written_inputs(node);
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
                let element = node.to(inputs[selected].value);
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
        node: At<'_>,
        reads: &[At<'_>],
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
        if constructs(node, Aggregate::Product) {
            let count = written_inputs(node).len();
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
        if constructs(node, Aggregate::Sequence) {
            if rest.is_empty() {
                return ControlFlow::Continue(());
            }
            let inputs = written_inputs(node);
            if inputs.is_empty()
                || inputs.iter().any(|input| {
                    matches!(node.to(input.value).own().term(), Term::Atom(Literal::Null))
                })
            {
                return ControlFlow::Continue(());
            }
            let Some(fallback) = inputs.iter().position(|input| {
                let elem = node.to(input.value).own();
                !(constructs(elem, Aggregate::Sequence) && written_inputs(elem).is_empty())
            }) else {
                return ControlFlow::Continue(());
            };
            let count = inputs.len();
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
        let limit_at = operand(at, Operand::Key)
            .map(|key| at.to(key.value).location(scope.file))
            .unwrap_or_else(|| node.location(scope.file));
        let run = |scope: &Scope| {
            let mut outside = None;
            let _ = apply_reads(node, reads, scope, &mut outside);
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
