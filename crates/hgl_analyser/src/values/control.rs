//! Control flow in a value function, a hook and a graph: blocks, `if`,
//! `while`, `for` and `switch`, and what is assigned on each path
//! (CTRL-5, CTRL-10 to CTRL-15). Part of the typing pass ([`super`]).

use crate::constant::ConstantSubstitution;
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use easy_ext::ext;
use std::collections::{HashMap, HashSet};

use super::SourceUse;
use crate::body::{
    Slot, Term, TokenSite, Use,
    terms::{Head, Match, Operand, Predicate, Primitive},
};
use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location};

use super::call_checks::fixed_expression;
use super::constants::INTEGER;
use super::constants::RangePasses;
use super::expressions::{ExpressionFit, ListEntry};
use super::fit::{no_context, not_null, nullable, open, pending_box, widen_tail};
use super::forms::{iterates, received_type};
use super::held::held_type;
use super::lifting::{
    bound_by_loop, counted_when_built, fixed_list_extent, iteration_types, no_else_type,
    while_connection,
};
use super::modes::{ArmAdmission, CapturePlace, Modes};
use super::operands::{branch_is_null, branch_needs_context};
use super::read_flow::LoopMark;
use super::read_results::Reports;

use super::operands::ungrouped;
use super::{BOOL, Fact, Typer, children};
use crate::constant::Fault;
use crate::hir::{self, Expr, ExprKind, IfInference, LocalId, Stmt, ValueCategory};
use crate::program::{LocalKind, Program};
use crate::program_tables::Entry;
use crate::type_facts::{mentions_any, type_has_instance_query};
use crate::types::{Argument, Constant, ConstantValue, Detail, MemberOf, NamedKind, Scalar, Type};
use crate::{codes, error};

pub(super) const RANGE_LOWER: &str = "the lower bound of this range";
pub(super) const RANGE_UPPER: &str = "the upper bound of this range";

/// EXPR-16: composition evaluates a range bound while building the graph.
pub(super) fn range_connection(
    bound: &Expr,
    name: &str,
    category: ValueCategory,
) -> Option<Diagnostic> {
    (category == ValueCategory::Connection).then(|| {
        error(
            Category::Phase,
            codes::CONNECTION_AS_CONSTANT,
            bound.at,
            format!("{name} is evaluated where the graph is built, and this is a connection"),
            "EXPR-16",
        )
    })
}

pub(super) fn comprehension_extent_error(at: Location) -> Diagnostic {
    error(
        Category::Type,
        codes::LIST_SIZE,
        at,
        "the number of passes of this list comprehension is not known at compile time".to_string(),
        "EXPR-17",
    )
}

/// Show a symbolic range extent as an expression instead of a range type.
fn extent_text(node: &SourceUse, value: &ConstantValue) -> String {
    if let ConstantValue::RangeLength(lower, _) = value
        && let (Some(first), Some(last)) =
            (node.operand(Operand::Lower), node.operand(Operand::Upper))
    {
        if matches!(**lower, ConstantValue::Int(0)) {
            return last.text().to_string();
        }
        let (first, last) = (first.text(), last.text());
        return format!("if ({last}) > ({first}) {{ ({last}) - ({first}) }} else {{ 0 }}");
    }
    node.text().to_string()
}

/// CTRL-15: "Over a connection of a tuple a `for` rejects, and so it does
/// over one of `list<T>`, `set<T>`, or `dict<K, V>`, whose members change
/// while the program runs (CTRL-7)." `list<T, unbounded>` grows as
/// `list<T>` does, and a nullable or result connection is read as the
/// collection it gives (ERR-12, ERR-15). A loop form iterates what a
/// `for` does (EXPR-17). `over` is the category of `sequence`.
pub(super) fn changing_sequence(sequence: &Expr, over: ValueCategory) -> bool {
    let ty = received_type(&sequence.ty, iterates);
    over == ValueCategory::Connection
        && (matches!(ty, Type::Tuple(_)) || iterates(ty) && fixed_list_extent(ty).is_none())
}

/// The report of a [`changing_sequence`], at the sequence. The catalogue
/// row is proposed.
pub(super) fn changing_sequence_error(sequence: &Expr) -> Diagnostic {
    let ty = received_type(&sequence.ty, iterates);
    let message = if matches!(ty, Type::Tuple(_)) {
        format!("this is a connection of `{ty}`, and a graph does not loop over a tuple")
    } else {
        format!(
            "this is a connection of `{ty}`, whose members are not fixed where the graph is \
             built, and a graph's loop is unrolled there"
        )
    };
    error(
        Category::Type,
        codes::FOR_SEQUENCE,
        sequence.at,
        message,
        "CTRL-15",
    )
}

pub(super) use super::read_state::ValueUse;

/// What a block or an `if` comes to.
///
/// `#[derive(Clone)]` asks the compiler to write the code that copies
/// one.
#[derive(Clone)]
pub(super) enum Outcome {
    /// It has a value of this type.
    Value(Type),
    /// It has none: its last statement is no expression.
    Nothing,
    /// Every path through it returns from the function.
    Returns,
    /// It is null and nothing else: an `if` with no `else` whose branch
    /// returns (CTRL-10: "as if its `else` were null").
    Null,
}

/// One branch of an `if`, as it was read.
struct Branch {
    /// The branch: a block, or the `if` of an `else if`.
    value: Expr,
    /// What it comes to.
    outcome: Outcome,
    /// What is assigned at its end.
    assigned: Vec<bool>,
    /// True when every path through it has returned.
    returned: bool,
    /// What it has proved of values at its end, the condition's own facts
    /// among them (EXPR-34, ERR-12).
    proved: Vec<Fact>,
}

/// The value of a `switch` label, for telling two alike (CTRL-6).
use hir::LabelValue as Label;

// ---- Control flow in a value function ----

impl<'a> Typer<'a> {
    /// The statements of a block before its value, read in order, and
    /// the expression that is its value: its last statement, when that
    /// is an expression (CTRL-10).
    pub(super) fn block_head(&mut self, block: &SourceUse) -> (Vec<Stmt>, Option<SourceUse>) {
        let Term::Region { steps, .. } = block.term() else {
            return (Vec::new(), None);
        };
        (
            self.read_statements(steps.iter().map(|step| block.to(*step))),
            block.tail(),
        )
    }

    /// An expression that may be a block or an `if`, with what it comes to.
    pub(super) fn flow(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        value_use: ValueUse,
    ) -> (Expr, Outcome) {
        let (value, outcome, _) =
            self.flow_with_fit(node, expected, value_use, ExpressionFit::Value);
        (value, outcome)
    }

    /// ERR-12, TYPE-14. An intrinsic null test can accept a compound
    /// operand that yields null or returns without inferring a payload.
    /// No outcome is left to check when that reading suffices. In
    /// composition a temporal condition makes the operand a connection,
    /// and a connection has a type (CTRL-13).
    pub(super) fn flow_for_expression(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        value_use: ValueUse,
        fit: ExpressionFit,
    ) -> (Expr, Option<Outcome>, Use) {
        let fit = if fit == ExpressionFit::NullTest {
            let mark = self.mark();
            let (value, outcome, source) =
                self.flow_with_fit(node, Some(&Type::Unknown), value_use, fit);
            if matches!(outcome, Outcome::Null | Outcome::Returns) {
                if matches!(outcome, Outcome::Null) && self.selected_at_runtime(&value) {
                    self.results.diagnostics.emit(error(
                        Category::Type,
                        codes::NULL_CONTEXT,
                        node.at(),
                        "a temporal condition makes this a connection, and no branch gives \
                         it a type: give a branch a value of a type, or write the type of \
                         a `let` that holds it"
                            .to_string(),
                        "TYPE-14",
                    ));
                }
                return (value, None, source);
            }
            self.take_back(mark, false);
            ExpressionFit::Value
        } else {
            fit
        };
        let (value, outcome, source) = self.flow_with_fit(node, expected, value_use, fit);
        (value, Some(outcome), source)
    }

    /// CTRL-13: whether a connection is the condition of an `if` that
    /// `value` comes from, in a graph's composition. [`Typer::category`]
    /// does not say so of an `if` with no branch that gives a value.
    fn selected_at_runtime(&self, value: &Expr) -> bool {
        // CTRL-5: a block that has returned on every path gives no value.
        if !self.in_composition() || matches!(value.kind, ExprKind::Block { returns: true, .. }) {
            return false;
        }
        let selects = matches!(&value.kind, ExprKind::If { condition, .. }
            if self.category(condition) == ValueCategory::Connection);
        selects
            || value
                .kind
                .branch_values()
                .into_iter()
                .flatten()
                .any(|branch| self.selected_at_runtime(branch))
    }

    /// CTRL-16: carry the selected occurrence through nested conditionals.
    pub(super) fn flow_with_fit(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        value_use: ValueUse,
        fit: ExpressionFit,
    ) -> (Expr, Outcome, Use) {
        // ERR-10: the warning names the written expression. Grouping
        // (EXPR-1) and a folded conditional (CTRL-16) lose that span.
        let dropped = (value_use == ValueUse::Discarded).then(|| node.at());
        // "Parentheses select grouping" (EXPR-1).
        let node = &ungrouped(node.clone());
        // SOURCE-4: a block or an `if` whose value is used is a value
        // expression, and a `yield` inside it is reported.
        let valued = value_use.is_used() && (node.block() || node.conditional());
        let read = |typer: &mut Self| match node.term() {
            Term::Region { .. } if node.block() => {
                let (value, outcome) = typer.block(node, expected, value_use, fit);
                (value, outcome, node.used)
            }
            Term::Select { .. } if node.conditional() => {
                typer.conditional(node, expected, value_use, fit)
            }
            _ => {
                // ERR-7: a statement that drops a capture uses it nowhere.
                let holding = if value_use.is_used() {
                    typer.modes.holding_capture()
                } else {
                    Some(CapturePlace::Call(node.at()))
                };
                let (value, source) =
                    typer.with_position(Modes::HOLDING_CAPTURE, holding, |typer| {
                        typer.expression_with_fit(node, expected, value_use, fit)
                    });
                let outcome = if fit == ExpressionFit::NullTest
                    && matches!(value.kind, ExprKind::Literal(hir::Value::Null))
                    && value.ty == Type::Unknown
                {
                    Outcome::Null
                } else if value_use == ValueUse::Inferred
                    && value.ty == Type::Unknown
                    && let ExprKind::Call { callee, .. } = &value.kind
                    && (typer.call_has_no_result(callee)
                        || typer.deferred_without_result(callee, value.at))
                {
                    Outcome::Nothing
                } else {
                    Outcome::Value(value.ty.clone())
                };
                (value, outcome, source)
            }
        };
        let (value, outcome, source) = if valued {
            self.with_position(Modes::VALUED, self.modes.valued() + 1, read)
        } else {
            read(self)
        };
        // CTRL-10, CTRL-16: a selected arm ending in a declaration
        // has no value, whatever the unselected arm would give.
        if let Some(at) = dropped
            && matches!(outcome, Outcome::Value(_) | Outcome::Null)
        {
            self.results.record_dropped(at);
        }
        // A block or conditional tail does not pass through expression reading.
        self.record_leaf(node.view().to(source), &value);
        (value, outcome, source)
    }

    /// CTRL-10: "A block whose last statement is an expression has that
    /// expression's value and type; any other block has none."
    ///
    /// Where the place says what it expects, the value is checked
    /// against that here, where it is written; the block is then of the
    /// type expected and is not reported again.
    fn block(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        value_use: ValueUse,
        fit: ExpressionFit,
    ) -> (Expr, Outcome) {
        let at = node.at();
        // EXPR-34, condition 4: "The proof follows paths": what the block
        // proves of a value holds after it.
        let frame = self.flow.proof_frame();
        let (expression, outcome) = self.block_read(node, expected, value_use, at, fit);
        let proved = self.flow.take_proofs(frame);
        self.flow.prove(proved);
        (expression, outcome)
    }

    /// The block `node`, read: see [`Typer::block`].
    fn block_read(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        value_use: ValueUse,
        at: Location,
        fit: ExpressionFit,
    ) -> (Expr, Outcome) {
        let (statements, last) = self.block_head(node);
        let (value, outcome) = match last {
            // CTRL-5: what follows a `return` is not reached. It is read
            // for what it reports itself, and is not the block's value.
            Some(last) if self.flow.returned() => {
                let (value, _) = self.with_position(Modes::INFERRED_LIST_HOLES, None, |typer| {
                    typer.flow(&last, Some(&Type::Unknown), ValueUse::Discarded)
                });
                (Some(Box::new(value)), Outcome::Returns)
            }
            Some(last) => {
                self.note_tail_facts(&last);
                let (value, outcome, _) = self.flow_with_fit(&last, expected, value_use, fit);
                match (outcome, expected) {
                    (Outcome::Value(_), Some(expected)) if !open(expected) => {
                        let reported = self.results.diagnostics.len();
                        // A branch of a graph's `if` or `switch` gives
                        // its connection across a reference as the
                        // place it stands in does (TIME-10).
                        // FN-12: keep the physical type for admission at the call.
                        let pattern_type = if fit.lifts() && self.lifted_tail(&value, expected) {
                            Some(value.ty.clone())
                        } else {
                            fit.input_type(&value, expected)
                        };
                        // EXPR-9: `{a}` is a block, and `{a,}` the set of one member.
                        let meant = crate::brackets::one_member(node.view(), expected)
                            .filter(|(_, member)| self.admits(member, &value.ty))
                            .map(|(sole, _)| sole.text().to_string());
                        let value = self.with_input_fit_report(fit, |typer| {
                            typer.fit_input(
                                value,
                                pattern_type.as_ref().unwrap_or(expected),
                                "the value of this block",
                            )
                        });
                        if let Some(sole) = meant
                            && self.results.diagnostics.len() == reported + 1
                        {
                            let report = self.results.diagnostics.as_slice()[reported].clone();
                            self.results.drop_diagnostics(reported);
                            self.results.diagnostics.emit(
                                report.with_note(format!(
                                    "write `{{{sole},}}` for a set of one member"
                                )),
                            );
                        }
                        let ty = if self.results.diagnostics.len() == reported {
                            value.ty.clone()
                        } else {
                            expected.clone()
                        };
                        (Some(Box::new(value)), Outcome::Value(ty))
                    }
                    (outcome, _) => (Some(Box::new(value)), outcome),
                }
            }
            None => (None, Outcome::Nothing),
        };
        // CTRL-5: a block that has returned on every path comes to
        // that, whatever follows the `return`.
        let outcome = if self.flow.returned() {
            Outcome::Returns
        } else {
            outcome
        };
        // The tree keeps a tail that is not reached, and says so.
        let returns = matches!(outcome, Outcome::Returns);
        let ty = match &outcome {
            Outcome::Value(ty) => ty.clone(),
            Outcome::Nothing | Outcome::Returns | Outcome::Null => Type::Unknown,
        };
        let kind = ExprKind::Block {
            statements,
            value,
            returns,
        };
        (
            Expr {
                kind,
                ty,
                at,
                category: ValueCategory::Unsettled,
                widened: false,
            },
            outcome,
        )
    }

    /// CTRL-10: "In a value function the condition of an `if` or a
    /// `while` is a `bool`: a `bool?` there is read, and a null fails the
    /// read (ERR-12); a number, or any other type, rejects." CTRL-13: in
    /// composition "A `bool?` there is read as ERR-12 says". ERR-15: "a
    /// condition ... expect[s] the T": a `result<bool, error>` there is
    /// its `bool`, a failure raised. For `result<bool?, error>`, the
    /// condition takes the `bool?` and then reads it.
    pub(super) fn condition(&mut self, node: &SourceUse) -> Expr {
        let value = self.expression(node, Some(&BOOL));
        self.fit_condition(value)
    }

    /// Checks the condition's type and takes the reads required by CTRL-13.
    pub(super) fn fit_condition(&mut self, value: Expr) -> Expr {
        if let Some(taken) = self.taken(&BOOL, &value.ty) {
            return self.take(value, taken);
        }
        if value.ty != Type::Unknown && value.ty != BOOL {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                value.at,
                format!("this is `{}`, and a condition is a `bool`", value.ty),
                self.conditional_rule(),
            ));
        }
        value
    }

    /// The rule that says what a loop and a `switch` are where this one
    /// stands: CTRL-15 in a graph, CTRL-12 in a value function and a
    /// hook.
    fn loop_rule(&self) -> &'static str {
        if self.modes.graph() {
            "CTRL-15"
        } else {
            "CTRL-12"
        }
    }

    /// One branch of an `if`, read from what is assigned before the
    /// `if`.
    fn branch(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        value_use: ValueUse,
        (before, before_returned, proved): (&[bool], bool, &[Fact]),
        fit: ExpressionFit,
    ) -> Branch {
        self.flow.resume(before, before_returned, true);
        // ERR-3: the arm starts with its side of the condition.
        let frame = self.flow.proof_frame();
        self.flow.prove(proved.iter().cloned());
        let (mut value, outcome, _) = self.flow_with_fit(node, expected, value_use, fit);
        // CTRL-10, GEN-7 I3: a returning switch contributes no branch
        // value. Leave the proof of coverage to the instance without
        // marking this path unconditionally returned (CTRL-14).
        let outcome = if value_use.is_used()
            && matches!(outcome, Outcome::Nothing)
            && self.returning_expression(&value).is_some()
        {
            if let ExprKind::Block { returns, .. } = &mut value.kind {
                *returns = true;
            }
            self.leave_result_use(node, value.at);
            Outcome::Returns
        } else {
            outcome
        };
        let proved = self.flow.take_proofs(frame);
        Branch {
            value,
            outcome,
            assigned: self.flow.assigned().to_vec(),
            returned: self.flow.returned(),
            proved,
        }
    }

    /// CTRL-10, TYPE-10, FN-12: an input can supply the element type
    /// while the branches decide the actual size or connection form.
    fn keep_branch_input(
        &self,
        fit: ExpressionFit,
        expected: Option<&Type>,
        then: &Branch,
        other: Option<&Branch>,
    ) -> bool {
        match fit {
            ExpressionFit::ListParameter => true,
            ExpressionFit::LiftedParameter | ExpressionFit::LiftedPattern(_) => expected
                .is_some_and(|ty| {
                    super::slots::takes_any_size(ty)
                        || self.lifted_tail(&then.value, ty)
                        || other.is_some_and(|arm| self.lifted_tail(&arm.value, ty))
                }),
            _ => false,
        }
    }

    /// Join branch proofs, assignments and return coverage before fitting
    /// the branch values (CTRL-11, CTRL-14, ERR-12).
    fn join_conditional(
        &mut self,
        at: Location,
        then: &Branch,
        other: Option<&Branch>,
        before: &[bool],
        before_returned: bool,
        when_false: &[Fact],
    ) {
        // ERR-3, ERR-12, TIME-4, EXPR-34: each arm carries its condition
        // and its body's proofs. An omitted else carries just the false side.
        let (of_else, assigned, else_returned) = match other {
            Some(arm) => (arm.proved.as_slice(), arm.assigned.as_slice(), arm.returned),
            None => (when_false, before, before_returned),
        };
        match (then.returned, else_returned) {
            (true, false) => self.flow.prove(of_else.iter().cloned()),
            (false, true) => self.flow.prove(then.proved.iter().cloned()),
            (false, false) => {
                let met = self.facts_met(&[&then.proved, of_else]);
                self.flow.prove(met);
            }
            (true, true) => {}
        }

        // What is assigned after: by every branch that does not return.
        self.flow
            .join((&then.assigned, then.returned), (assigned, else_returned));

        // CTRL-14, FN-7: a final conditional can supply a continuation
        // only through both arms. Reuse each arm's ordinary flow result;
        // any arm still waiting for a switch must prove its coverage.
        self.flow.record_returning_tail(at, None);
        if !self.flow.returned()
            && let Some(other) = other
        {
            let covered = |branch: &Branch| {
                if branch.returned {
                    Some(&[][..])
                } else {
                    self.returning_expression(&branch.value)
                }
            };
            if let (Some(then), Some(other)) = (covered(then), covered(other)) {
                let switches = then.iter().chain(other).copied().collect();
                self.flow.record_returning_tail(at, Some(switches));
            }
        }
    }

    /// `if condition { ... } else { ... }`.
    ///
    /// CTRL-10: "An `if` whose value is used has the one type its two
    /// branches' values have, as the entries of a sequence have one
    /// (EXPR-9): a null branch makes it `T?`, and two types reject.
    /// With no `else` it is as if its `else` were null ... Where the
    /// place expects a type, each branch's value is checked against it.
    /// A branch that returns from the function gives the `if` no value
    /// and takes no part in its type (CTRL-5)."
    ///
    /// CTRL-11: a `var` "is assigned after an `if` when every branch
    /// that does not return assigns it, so not by an `if` with no
    /// `else`".
    // Keep the branch state off the stack of every intervening block.
    #[inline(never)]
    fn conditional(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        value_use: ValueUse,
        fit: ExpressionFit,
    ) -> (Expr, Outcome, Use) {
        let at = node.at();
        let (Some(condition), Some(then)) = (node.guard(), node.branch(true)) else {
            self.forget();
            self.flow.record_unread();
            let unread = Expr {
                kind: ExprKind::Unread,
                ty: Type::Unknown,
                at,
                category: ValueCategory::Unsettled,
                widened: false,
            };
            return (unread, Outcome::Value(Type::Unknown), node.used);
        };
        let otherwise = node.branch(false);
        let branches = (&then, otherwise.as_ref());
        let place = (expected, value_use, fit);
        let guard = ungrouped(condition.clone());
        let loop_pack_guard =
            super::tables::loop_pack_guard(self.env.program, guard.owner, guard.used);
        let admit = !self.modes.naming_tests() || self.modes.admitting_branch();
        let mut checked_condition = None;
        // CTRL-16: "an `if` in any body whose condition is a constant
        // expression that holds a test of a type" (EXPR-34). The condition
        // is read first: that resolves the types it compares.
        let by_type = !self.modes.lexical_default_dependencies()
            && guard.predicate() != Some(Predicate::Membership)
            && self.holds_type_test(&guard);
        if by_type {
            checked_condition = Some(self.condition(&condition));
        }
        let by_type = by_type.then(|| self.type_condition(&guard));
        let selected = if self.modes.lexical_default_dependencies() {
            None
        } else if guard.predicate() == Some(Predicate::Membership) {
            let (kind, _) = self.pack_key_membership(&guard);
            match kind {
                ExprKind::Literal(hir::Value::Bool(selected)) => Some(selected),
                kind => {
                    // CTRL-16, GEN-7j: a direct pack guard leaves its arms to
                    // the instance. Check declaration admission in field
                    // passes, around a loop over the fields of a generic
                    // struct, and in an admission read already in progress.
                    let admit = if admit
                        && (self.modes.admitting_branch()
                            || !self.flow.fields().is_empty()
                            || !self.flow.field_passes().is_empty())
                    {
                        ArmAdmission::Whole
                    } else if !self.modes.naming_tests() || self.modes.field_loops().is_some() {
                        ArmAdmission::FieldLoops
                    } else {
                        ArmAdmission::Nothing
                    };
                    return self.instance_branches(kind, branches, place, node, admit);
                }
            }
        } else if let Some(Some(answer)) = by_type {
            let Some(selected) = answer else {
                let kind = ExprKind::DeferredPackCondition;
                let admit = ArmAdmission::Nothing;
                return self.instance_branches(kind, branches, place, node, admit);
            };
            Some(selected)
        } else if self.instance_pass_condition(&guard, &condition)
            || self.open_pass_condition(&guard)
        {
            // CTRL-16: "such an `if` ... has its branch selected and
            // checked in each instance where its loop ... names one".
            // GEN-7j: start a declaration read where this field guard
            // encloses a pack guard, or continue one already in progress.
            let admit = admit && self.admits_deferred_field_branches(branches);
            let admit = ArmAdmission::when(admit);
            return self.instance_branches(ExprKind::Unread, branches, place, node, admit);
        } else {
            // TYPE-18, CTRL-16: a pass's guard holding a `type(...)` query is
            // checked in the pass's lexical scope before it is folded: the
            // constant reader can answer the query without reading its
            // operand's calls, whose checks, as a bare `eq_` callback's
            // parts, the guard still makes (OPS-2, FN-17, #1788). The
            // operand is typed, not evaluated.
            if checked_condition.is_none()
                && (!self.flow.field_passes().is_empty() || !self.flow.pack_passes().is_empty())
                && super::type_queries::holds_type_query(&condition)
            {
                checked_condition = Some(self.condition(&condition));
            }
            let selected = self
                .active_range_condition(&condition, &mut checked_condition)
                .or_else(|| self.active_pack_condition(&condition))
                .or_else(|| {
                    if self.flow.field_passes().is_empty() || checked_condition.is_some() {
                        return None;
                    }
                    // TYPE-18: check the guard in this pass's lexical scope
                    // before asking for a constant that uses its type queries.
                    let queries = self.type_query_locations.len();
                    checked_condition = Some(self.condition(&condition));
                    if self.type_query_locations.len() == queries {
                        return None;
                    }
                    self.active_field_condition(&condition)
                });
            if selected.is_none()
                && loop_pack_guard
                && self.defer_field_pack_guard(&guard, &condition, &mut checked_condition)
            {
                return self.instance_branches(
                    ExprKind::DeferredPackCondition,
                    branches,
                    place,
                    node,
                    ArmAdmission::when(admit),
                );
            }
            selected
        };
        if let Some(selected) = selected {
            // CTRL-16: a constant condition in a concrete pass
            // checks only the selected branch.
            if by_type.is_some()
                && let Some(skipped) = if selected {
                    otherwise.as_ref()
                } else {
                    Some(&then)
                }
            {
                self.skip_branch(skipped);
            }
            if let Some(branch) = if selected { Some(then) } else { otherwise } {
                self.report_pack_branch(&branch);
                if by_type.is_some() {
                    self.branch_types(&branch);
                }
                let (value, outcome, source) =
                    self.flow_with_fit(&branch, expected, value_use, fit);
                // A prepared argument keeps the whole if, while the HIR
                // returned to its call carries only the chosen expression.
                if matches!(
                    node.parent_edge(),
                    Some((_, crate::body::walk::Edge::Input(_)))
                ) {
                    self.retain_read(super::Read::Branch, value.at, branch.view().to(source));
                }
                return (value, outcome, source);
            }
            let (kind, outcome) = if value_use.is_used() {
                (ExprKind::Literal(hir::Value::Null), Outcome::Null)
            } else {
                (
                    ExprKind::Block {
                        statements: Vec::new(),
                        value: None,
                        returns: false,
                    },
                    Outcome::Nothing,
                )
            };
            return (
                Expr {
                    kind,
                    ty: Type::Unknown,
                    at,
                    category: ValueCategory::Value,
                    widened: false,
                },
                outcome,
                node.used,
            );
        }
        // CTRL-16: "A condition that is no constant expression checks both
        // branches, as any `if` does", with the types written in them.
        if by_type.is_some()
            || loop_pack_guard
            || super::tables::loop_name_guard(self.env.program, guard.owner, guard.used)
        {
            for branch in [Some(&then), otherwise.as_ref()].into_iter().flatten() {
                self.report_pack_branch(branch);
                if by_type.is_some() {
                    self.branch_types(branch);
                }
            }
        }
        let condition = checked_condition.unwrap_or_else(|| self.condition(&condition));
        let reported = self.results.diagnostics.len();
        let result = self.runtime_conditional(node, condition, branches, place);
        // CTRL-16: a mixed guard is recognized in the field pass. Tie
        // the limit report to its arms, not the rest of the range body.
        if self.results.diagnostics.len() > reported
            && let Some(at) = self.limited_field_range(&guard)
            && !self.results.diagnostics.as_slice().iter().any(|report| {
                report.primary == at && report.code.as_str() == codes::local::RANGE_PASSES
            })
        {
            self.tell_pass_limit(&RangePasses::TooMany, reported, at);
        }
        result
    }

    /// The `if` whose condition selects no arm here: both are read.
    // `conditional` recurs through the arms it selects or defers, which need
    // none of this state. Keep it out of that frame.
    #[inline(never)]
    fn runtime_conditional(
        &mut self,
        node: &SourceUse,
        condition: Expr,
        (then, otherwise): (&SourceUse, Option<&SourceUse>),
        (expected, value_use, fit): (Option<&Type>, ValueUse, ExpressionFit),
    ) -> (Expr, Outcome, Use) {
        // CTRL-1: "A wiring-time condition chooses which branch to
        // compose. A temporal condition in composition selects a child
        // graph at runtime."
        let selects = if self.modes.graph() {
            self.category(&condition)
        } else {
            ValueCategory::Value
        };
        // A branch selected at runtime: a `var` before it is declared
        // outside (CTRL-14). The nearest such `if` says which are: one
        // inside another has its own, and a `var` of the outer branch
        // is declared before the inner.
        let outer = self.flow.temporal();
        if selects == ValueCategory::Connection {
            self.flow.enter_runtime_branch();
        }
        // ERR-12: the bindings the condition proves are not null, where
        // it holds and where it does not.
        let (when_true, when_false) = self.null_tests(&condition);
        let before = self.flow.assigned().to_vec();
        let before_returned = self.flow.returned();
        let (in_then, in_else) = (
            (before.as_slice(), before_returned, when_true.as_slice()),
            (before.as_slice(), before_returned, when_false.as_slice()),
        );
        // The place says what a branch's value is, when it says. With
        // nothing said, a branch that is `null` or `.member` takes its
        // type from the other branch, which is then read first.
        let told = expected.is_some_and(|expected| !no_context(expected));
        // A place of `any` says nothing of the other branch, but a `null`
        // is no value of it (TYPE-8, TYPE-14), whatever that branch is.
        let any = expected.is_some_and(|expected| *expected == Type::Scalar(Scalar::Any));
        let from_other = |first: &Outcome, second: &SourceUse| match first {
            _ if any && branch_is_null(second) => None,
            // TYPE-14: a null beside an `any` is an `any?`'s.
            Outcome::Value(ty) if *ty != Type::Unknown && branch_is_null(second) => {
                Some(nullable(ty.clone()))
            }
            Outcome::Value(ty) if !open(ty) => Some(ty.clone()),
            _ => None,
        };
        let by_place = branch_needs_context;
        let (then, other) = match otherwise {
            None => (self.branch(then, expected, value_use, in_then, fit), None),
            Some(otherwise) if !told && by_place(then) && !by_place(otherwise) => {
                let other = self.branch(otherwise, expected, value_use, in_else, fit);
                let hint = from_other(&other.outcome, then);
                let then = self.branch(then, hint.as_ref().or(expected), value_use, in_then, fit);
                (then, Some(other))
            }
            Some(otherwise) => {
                let then = self.branch(then, expected, value_use, in_then, fit);
                let hint = if !told && by_place(otherwise) {
                    from_other(&then.outcome, otherwise)
                } else {
                    None
                };
                let other = self.branch(
                    otherwise,
                    hint.as_ref().or(expected),
                    value_use,
                    in_else,
                    fit,
                );
                (then, Some(other))
            }
        };
        self.flow.leave_runtime_branch(outer);
        self.join_conditional(
            node.at(),
            &then,
            other.as_ref(),
            &before,
            before_returned,
            &when_false,
        );
        let place = (expected, value_use, fit);
        self.joined_arms(node, condition, (then, other), place, selects)
    }

    /// CTRL-10, CTRL-13: the `if` its two arms make, once both are read.
    // Apart from the reading, so that its state is not on the stack then.
    #[inline(never)]
    fn joined_arms(
        &mut self,
        node: &SourceUse,
        condition: Expr,
        (mut then, mut other): (Branch, Option<Branch>),
        (expected, value_use, fit): (Option<&Type>, ValueUse, ExpressionFit),
        selects: ValueCategory,
    ) -> (Expr, Outcome, Use) {
        let told = expected.is_some_and(|expected| !no_context(expected));
        let any = expected.is_some_and(|expected| *expected == Type::Scalar(Scalar::Any));
        let fixed_place = any && value_use.is_used()
            || told && !self.keep_branch_input(fit, expected, &then, other.as_ref());
        // CTRL-10, TYPE-8: box the selected arm before adding the missing
        // path. The enclosing place reads the resulting optional box.
        // TYPE-14, ERR-9: a rejected null has no type to box. Preserve
        // that recovery type instead of manufacturing a checked read.
        if any
            && value_use.is_used()
            && other.is_none()
            && matches!(&then.outcome, Outcome::Value(ty) if !open(ty))
        {
            let boxed = Type::Scalar(Scalar::Any);
            then.value = self.fit_input(then.value, &boxed, "the conditional's result");
            then.outcome = Outcome::Value(boxed);
        }
        let outcome = match (
            then.outcome.clone(),
            other.as_ref().map(|other| other.outcome.clone()),
        ) {
            (Outcome::Returns, Some(Outcome::Returns)) => Outcome::Returns,
            (Outcome::Returns, Some(outcome)) | (outcome, Some(Outcome::Returns)) => outcome,
            (Outcome::Value(_), Some(Outcome::Value(_))) => {
                let ty = match (expected, &mut other) {
                    // CTRL-10, TYPE-8: an any place supplies no literal
                    // context but each selected arm still has to fit it.
                    (Some(expected), Some(other)) if any && value_use.is_used() => {
                        for arm in [&mut then, other] {
                            let ty = &arm.value.ty;
                            if matches!(ty, Type::Nullable(_)) || pending_box(ty) {
                                arm.value = self.fit_input(
                                    arm.value.clone(),
                                    expected,
                                    "the conditional's result",
                                );
                            }
                        }
                        expected.clone()
                    }
                    (Some(expected), _) if fixed_place => expected.clone(),
                    // CTRL-10 gives the one type to "an `if` whose value
                    // is used". One whose value is dropped has branches
                    // of any types.
                    _ if !value_use.is_used() => Type::Unknown,
                    (_, Some(other)) => self.one_type(&mut then.value, &mut other.value),
                    (_, None) => then.value.ty.clone(),
                };
                Outcome::Value(ty)
            }
            // CTRL-13: with no `else`, "under a temporal condition it is
            // a connection of `T` that never ticks while the condition
            // is false (CTRL-3): `T`, not `T?`. Under a wiring-time
            // condition a branch that is an ordinary value makes it a
            // `T?`, as in a value function, and a branch that is a
            // connection makes it a connection of `T` that never ticks
            // where the branch is not composed." So a branch that is a
            // connection gives a connection of `T` whatever the
            // condition is. Otherwise, where the condition or the
            // branch is not settled, neither is the type.
            (Outcome::Value(ty), None) if self.modes.graph() => {
                Outcome::Value(no_else_type(ty, selects, self.category(&then.value)))
            }
            // CTRL-10: with no `else` the conditional keeps its `T?`
            // even when its place guides the branch's literal type.
            // ERR-12: the enclosing fit takes the payload where needed.
            (Outcome::Value(ty), None) => Outcome::Value(nullable(ty)),
            // The same holds where the branch written returns: the `if`
            // is then null and nothing else.
            (Outcome::Returns | Outcome::Null, None) => Outcome::Null,
            // A branch that is null alone is a null branch: it "makes
            // it `T?`".
            (Outcome::Null, Some(Outcome::Null)) => Outcome::Null,
            (Outcome::Null, Some(Outcome::Value(ty)))
            | (Outcome::Value(ty), Some(Outcome::Null)) => Outcome::Value(nullable(ty)),
            _ => Outcome::Nothing,
        };
        let ty = match &outcome {
            Outcome::Value(ty) => ty.clone(),
            Outcome::Nothing | Outcome::Returns | Outcome::Null => Type::Unknown,
        };
        // TYPE-14: a branch that is a `T` where the `if` is a `T?` is
        // widened at the branch's value.
        if matches!(ty, Type::Nullable(_)) {
            if matches!(then.outcome, Outcome::Value(_)) {
                widen_tail(self.env.program, &mut then.value, &ty);
            }
            if let Some(other) = &mut other
                && matches!(other.outcome, Outcome::Value(_))
            {
                widen_tail(self.env.program, &mut other.value, &ty);
            }
        }
        // CTRL-10: record the surviving branch from the same outcomes
        // that decide the source's type. A dead tail is no branch value.
        let inference = match (
            value_use.is_used(),
            &then.outcome,
            other.as_ref().map(|other| &other.outcome),
        ) {
            (true, Outcome::Value(_), Some(Outcome::Value(_))) if !fixed_place => IfInference::Both,
            (true, Outcome::Value(_), Some(Outcome::Returns)) => IfInference::Then,
            (true, Outcome::Returns, Some(Outcome::Value(_))) => IfInference::Otherwise,
            _ => IfInference::None,
        };
        let kind = ExprKind::If {
            condition: Box::new(condition),
            then: Box::new(then.value),
            otherwise: other.map(|other| Box::new(other.value)),
            inference,
        };
        (
            Expr {
                kind,
                ty,
                at: node.at(),
                category: ValueCategory::Unsettled,
                widened: false,
            },
            outcome,
            node.used,
        )
    }

    /// The body of a loop. CTRL-11: a `var` is "never [assigned] by a
    /// loop's body, which may run no times"; nor does a `return` in it
    /// end every path.
    pub(super) fn loop_body(&mut self, block: Option<&SourceUse>) -> Vec<Stmt> {
        let before = self.flow.assigned().to_vec();
        let before_returned = self.flow.returned();
        // ERR-12: a body may run no times, so what a null test proves
        // inside it is proved of nothing after the loop.
        let frame = self.flow.present().len();
        let statements =
            block.map_or_else(Vec::new, |block| self.read_statements(block.statements()));
        self.flow.cut_facts(frame);
        self.flow.resume(&before, before_returned, true);
        statements
    }

    /// CTRL-12: "`while condition { ... }` repeats its body while the
    /// condition holds; the form with no condition is a source's
    /// (SOURCE-4) and rejects there."
    pub(super) fn while_loop(&mut self, node: &SourceUse) -> Stmt {
        let at = node.at();
        // SOURCE-4: an omitted guard lowers to true at the loop's own site.
        let condition = node
            .iteration_domain()
            .filter(|guard| guard.site() != node.site() && !guard.block());
        let condition = match condition {
            Some(condition) => Some(self.condition(&condition)),
            // CTRL-12: "the form with no condition is a source's". An
            // anonymous function has its own body (FN-14), even in a
            // source, so the form rejects there.
            None if self.modes.generating() && self.env.anonymous.is_none() => None,
            None => {
                let keyword = node
                    .tokens()
                    .next()
                    .map_or(at, |keyword| Location::new(self.env.file, keyword.span));
                self.results.diagnostics.emit(error(
                    Category::Phase,
                    codes::WHILE_CONDITION,
                    keyword,
                    format!(
                        "a `while` with no condition is for a source that yields: in a {} it \
                         has one",
                        if self.modes.graph() {
                            "graph"
                        } else {
                            "value function"
                        }
                    ),
                    self.loop_rule(),
                ));
                None
            }
        };
        // CTRL-15: "The condition of a `while` is an ordinary `bool`,
        // tested while the graph is built: a connection there rejects
        // (FN-3)".
        if self.modes.graph()
            && let Some(condition) = &condition
            && let Some(report) = while_connection(condition, self.category(condition))
        {
            self.results.diagnostics.emit(report);
        }
        // ERR-12: the body is reached only where the condition holds,
        // so what it proves is not null is not null there.
        let frame = self.flow.present().len();
        let (when_true, when_false) =
            (condition.as_ref()).map_or_else(Default::default, |it| self.null_tests(it));
        self.flow.prove(when_true);
        let body = self.loop_body(node.iteration_body().as_ref());
        self.flow.cut_facts(frame);
        // ERR-3, ERR-12, EXPR-34, TIME-4: the condition is false on exit,
        // even when the body never ran.
        self.flow.prove(when_false);
        Stmt::While {
            condition,
            body,
            at,
        }
    }

    /// CTRL-12: "`for item in items` runs its body for each element of a
    /// list, in index order, or of a set, and `for key, value in
    /// entries` for each key and value of a dictionary. One name over a
    /// dictionary, two over a list or a set, and any other type after
    /// `in` reject; a nullable list, set, or dictionary there is read".
    pub(super) fn for_loop(&mut self, node: &SourceUse) -> Stmt {
        let at = node.at();
        let Some(domain) = node.iteration_domain().filter(|domain| !domain.block()) else {
            return self.unread(node);
        };
        // GEN-17: use the resolver's classification of the loop domain.
        if self.env.program.is_pack_key_loop(node.owner, node.used) {
            return self.pack_key_loop(node, &ungrouped(domain));
        }
        let names = node.iteration_names();
        let sequence = self.loop_iterable(&domain);
        // CTRL-7, CTRL-15: compose one lexical block per field.
        if let Some(members) = self.iteration_fields(&sequence, &names) {
            let body = node.iteration_body();
            let statements =
                self.field_passes((&domain, sequence), &names, members, |typer, mut pass| {
                    pass.extend(typer.loop_body(body.as_ref()));
                    Some(pass_block(pass, at))
                });
            return pass_block(statements, at);
        }
        if let Some(statement) = self.range_loop(node, &domain, &sequence, &names) {
            return statement;
        }
        let (names, outer, _, generic_fields) = self.bind_iteration(&domain, &sequence, &names);
        // CTRL-13, CTRL-15, CTRL-16, GEN-7: only the instance can tell
        // whether a guard on the first binder selects one field arm or
        // needs both arms checked for a collection.
        if self.modes.graph() && open(&sequence.ty) && matches!(names.len(), 1 | 2) {
            self.results.defer_field_loop();
            if self.env.inputs.arguments.is_none() && !self.env.signature.generics.is_empty() {
                self.flow.bind_possible_field_name(names[0]);
            }
        }
        let body = self.with_iteration_admission(generic_fields, |typer| {
            typer.loop_body(node.iteration_body().as_ref())
        });
        self.flow.leave_loop(outer);
        Stmt::For {
            names,
            sequence,
            body,
            at,
        }
    }

    /// GEN-7c.4, GEN-7j.2, EXPR-17: even in an arm selected only by
    /// an instance, check a generic field loop's body for every layout.
    fn with_iteration_admission<R>(
        &mut self,
        generic_fields: bool,
        read: impl FnOnce(&mut Self) -> R,
    ) -> R {
        if generic_fields && let Some(choices) = self.modes.field_loops().cloned() {
            self.with_position(Modes::BRANCH_MEMBERSHIPS, Some(choices), read)
        } else {
            read(self)
        }
    }

    /// CTRL-12, EXPR-17: both loop forms introduce the same bindings.
    fn bind_iteration(
        &mut self,
        domain: &SourceUse,
        sequence: &Expr,
        names: &[TokenSite],
    ) -> (Vec<LocalId>, LoopMark, ValueCategory, bool) {
        // CTRL-12, GEN-7: check a category-bound loop without assuming any
        // field type. The instance reads this syntax with its nominal layout.
        let mut field_item = None;
        let (layout, atomic) = self.iteration_layout(sequence);
        let generic_fields = matches!(names.len(), 1 | 2)
            && matches!(layout, Type::Parameter { .. } | Type::PackMember { .. })
            && self.requires_struct(layout);
        let types = if generic_fields {
            self.results.defer_field_loop();
            // GEN-19b: with one name, `getattr_(q, name)` reads the field,
            // and the type it has is named so.
            let (bound, shown) = match names.get(1) {
                Some(value) => (value, value.text.to_string()),
                None => (
                    &names[0],
                    format!("getattr_({}, {})", domain.text(), names[0].text),
                ),
            };
            let at = Location::new(self.env.file, bound.span);
            field_item = Some((at, shown.clone(), layout.clone()));
            // EXPR-7: field_types describes the declared field, while
            // the second binding reads its projection from the receiver.
            let field = Type::Parameter { name: shown, at };
            vec![
                Type::Scalar(Scalar::Str),
                if atomic { Type::atomic(field) } else { field },
            ]
        } else {
            self.loop_bindings(sequence, names.len())
        };
        // CTRL-15: what the loop binds.
        let over = if self.modes.graph() {
            self.category(sequence)
        } else {
            ValueCategory::Value
        };
        let categories = if generic_fields {
            vec![ValueCategory::Value, over]
        } else {
            bound_by_loop(over, &sequence.ty, names.len())
        };
        let names: Vec<LocalId> = names
            .iter()
            .zip(types)
            .map(|(name, ty)| {
                let at = Location::new(self.env.file, name.span);
                self.declare(name.text.as_ref(), at, LocalKind::Iteration, ty, true)
            })
            .collect();
        for (local, category) in names.iter().zip(categories) {
            self.flow.settle_category(*local, category);
        }
        // CTRL-15, FN-19: a loop over a pack binds each entry in its turn.
        if matches!(sequence.kind, ExprKind::DeferredPackRead)
            && self.connected_pack(domain.view()).is_some()
        {
            let bound = names.iter().map(|&name| self.flow.locals()[name].at);
            self.pack_connections.extend(bound);
        }
        let outer = self.enter_loop(domain, sequence, &names);
        if let Some((at, label, over)) = field_item {
            self.flow.bind_field(super::read_flow::FieldBinding {
                name: names[0],
                over,
                at,
                label,
                choices: None,
            });
            // GEN-10h, GEN-7d: declaration trials predate the field. Include
            // it for conversions, keeping exact `is` bounds out of operators.
            self.refresh_conversion_bounds();
            if let Some(choices) = self.finite_domains().parameter_choices(at) {
                let types = choices
                    .iter()
                    .filter_map(|choice| match choice {
                        Argument::Type(ty) => Some(ty.clone()),
                        _ => None,
                    })
                    .collect();
                self.flow.set_field_choices(types);
            }
        }
        (names, outer, over, generic_fields)
    }

    /// CTRL-15, CTRL-16: the loop `node` over the range `sequence`, read at
    /// `domain`, whose passes its body needs one by one. Each composes the
    /// body with the name as its constant. `None` for any other loop.
    fn range_loop(
        &mut self,
        node: &SourceUse,
        domain: &SourceUse,
        sequence: &Expr,
        names: &[TokenSite],
    ) -> Option<Stmt> {
        let (at, block) = (node.at(), node.iteration_body()?);
        let (name, passes) = self.passes_of(domain, sequence, names, &block)?;
        let RangePasses::Known(values) = passes else {
            let local = self.declare(&name.0, name.1, LocalKind::Iteration, INTEGER.clone(), true);
            self.flow.settle_category(local, ValueCategory::Value);
            let outer = if matches!(passes, RangePasses::InInstance) {
                // GEN-7j, condition 1: the instance supplies the passes.
                let outer = self.enter_loop(domain, sequence, &[local]);
                self.flow.bind_pending_range(local);
                outer
            } else {
                // CTRL-16: past the limit the name is an ordinary i64.
                // Checking indexes across the range would ignore runtime guards.
                self.flow.loop_mark()
            };
            let reported = self.results.diagnostics.len();
            let body = self.loop_body(Some(&block));
            self.flow.leave_loop(outer);
            self.tell_pass_limit(&passes, reported, sequence.at);
            return Some(Stmt::For {
                names: vec![local],
                sequence: sequence.clone(),
                body,
                at,
            });
        };
        let name = (name.0.as_str(), name.1);
        let count = pass_total(&values);
        let passes = self.telling_once(|typer| {
            values
                .map(|value| {
                    let body = typer
                        .in_range_pass(name, value, count, |typer| typer.loop_body(Some(&block)));
                    pass_block(body, at)
                })
                .collect()
        });
        Some(pass_block(passes, at))
    }

    /// CTRL-16: a loop of more passes than are read one by one is read with
    /// its name as an ordinary value. Where that reading rejects, from the
    /// report `reported` on, the limit may be why, and is told.
    fn tell_pass_limit(&mut self, passes: &RangePasses, reported: usize, at: Location) {
        if matches!(passes, RangePasses::TooMany) && self.results.diagnostics.len() != reported {
            let what = "reads a loop's name as a constant";
            self.report_pass_limit(at, what, crate::INSTANCES);
        }
    }

    /// The name, with where it is declared, and the passes of a graph's loop
    /// over `sequence`, a range of constant bounds, where `body` needs them
    /// one by one (CTRL-16).
    fn passes_of(
        &mut self,
        domain: &SourceUse,
        sequence: &Expr,
        names: &[TokenSite],
        body: &SourceUse,
    ) -> Option<((String, Location), RangePasses)> {
        let [name] = names else {
            return None;
        };
        if !self.modes.graph()
            || !self.constant_range(domain, sequence)
            || !self.bounds_answered_by_core(sequence)
        {
            return None;
        }
        let at = Location::new(self.env.file, name.span);
        let passes = self.range_passes(domain, at, body)?;
        // GEN-5, GEN-7: an operator can select another candidate in each pass,
        // at one place. An instance selects them as it reads the passes.
        if self.env.inputs.arguments.is_none() && !self.env.generic_locations().is_empty() {
            self.defer_use(body, Entry::Pass, body.at());
        }
        Some(((name.text.to_string(), at), passes))
    }

    /// GEN-7, GEN-17: `for key in arg_keys(Ps)` composes its body once
    /// per key of the type pack, in the order the pack declares them.
    /// The passes exist only where the pack is known, in an instance;
    /// elsewhere the loop is left for each instance to unroll. In a
    /// pass the key reads as its constant, a name as a `str` and a
    /// position as an `i64`, and a constant branch selects (CTRL-16).
    fn pack_key_loop(&mut self, node: &SourceUse, iterable: &SourceUse) -> Stmt {
        let at = node.at();
        let names = node.iteration_names();
        let [name] = names.as_slice() else {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                at,
                "`arg_keys` gives one iteration binding".to_string(),
                self.loop_rule(),
            ));
            return self.unread(node);
        };
        // GEN-17: `arg_keys` takes a single type pack name. The resolver
        // looked the name up rather than the form itself.
        let collection = iterable.clone();
        let Some(pack) = super::pack_entries::pack_operand(&collection).filter(|_| {
            !collection.configured()
                && collection
                    .view()
                    .arguments()
                    .next()
                    .is_some_and(|(label, _)| label.is_none())
        }) else {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                iterable.at(),
                "`arg_keys` takes a single type pack name".to_string(),
                "GEN-17",
            ));
            return self.unread(node);
        };
        if !self.check_key_pack(&pack) {
            return self.unread(node);
        }
        // GEN-7: the passes exist only where the pack is known.
        let Some(pack) = self.iterable_pack(iterable) else {
            // GEN-7b.3: the instance unrolls the loop, but the declaration
            // must already justify operations on an arbitrary entry.
            if let Some(crate::program::Binding::Local { at: pack, .. }) = self.binding(&pack) {
                let key = Location::new(self.env.file, name.span);
                self.read_deferred_arms(
                    node.iteration_body(),
                    ArmAdmission::Whole,
                    |typer, body| {
                        typer.declare(&name.text, key, LocalKind::Iteration, Type::Unknown, true);
                        typer.flow.bind_symbolic_key(key, *pack);
                        typer.loop_body(Some(body));
                    },
                );
            }
            return Stmt::Expr(Expr {
                kind: ExprKind::DeferredPackKeyLoop,
                ty: Type::Unknown,
                at,
                category: ValueCategory::Unsettled,
                widened: false,
            });
        };
        let name_at = Location::new(self.env.file, name.span);
        let mut passes = Vec::new();
        let type_queries = self.type_query_locations.len();
        for key in pack.keys.iter().cloned() {
            let Some(argument) = super::pack_entries::pack_key_argument(&key) else {
                continue;
            };
            // Each pass binds the key as its constant and composes the
            // body, as a computed spread's pass reads its entry (FN-19).
            let outer = self
                .flow
                .enter_pack_pass((name_at, argument), name.text.to_string(), key);
            passes.push(pass_block(
                self.loop_body(node.iteration_body().as_ref()),
                at,
            ));
            self.flow.leave_pack_pass(outer);
            // TYPE-18: the same query can name a different entry in the next pass.
            self.restore_type_queries(type_queries);
        }
        pass_block(passes, at)
    }

    /// CTRL-12, EXPR-17: only a nominal struct with one or two
    /// bindings expands into a pass per field.
    fn iteration_fields(
        &self,
        sequence: &Expr,
        names: &[TokenSite],
    ) -> Option<&'a [crate::types::Member]> {
        if matches!(names.len(), 1 | 2)
            && let Type::Named {
                module,
                declaration,
                kind: NamedKind::Struct,
                ..
            } = self.iteration_layout(sequence).0
            && let Some(Detail::Struct(layout)) =
                self.env.program.modules[*module].details.get(*declaration)
        {
            Some(&layout.members)
        } else {
            None
        }
    }

    /// CTRL-12/15: visit the nominal layout, which has the parents'
    /// fields in order before the struct's own. Each pass has a typed
    /// field binding and its own lexical block.
    fn field_passes(
        &mut self,
        (domain, sequence): (&SourceUse, Expr),
        names: &[TokenSite],
        members: &[crate::types::Member],
        mut visit: impl FnMut(&mut Self, Vec<Stmt>) -> Option<Stmt>,
    ) -> Vec<Stmt> {
        let mut statements = Vec::new();
        let sequence = self.held_sequence(domain.view(), sequence);
        let base = sequence.map(|sequence| {
            let category = if self.modes.graph() {
                self.category(&sequence)
            } else {
                ValueCategory::Value
            };
            self.flow.hold(sequence, category, &mut statements)
        });
        let name = &names[0];
        let name_at = Location::new(self.env.file, name.span);
        let type_queries = self.type_query_locations.len();
        let selections = self.results.selections_recorded();
        let reported = self.results.diagnostics.len();
        for field in members {
            let observed = self.results.reports().map_or(0, Reports::len);
            let name_ty = Type::Scalar(Scalar::Str);
            let name_local = self.declare(
                name.text.as_ref(),
                name_at,
                LocalKind::Iteration,
                name_ty.clone(),
                true,
            );
            self.flow.settle_category(name_local, ValueCategory::Value);
            let mut pass = vec![Stmt::Declare {
                local: name_local,
                value: Some(Expr {
                    kind: ExprKind::Literal(hir::Value::Str(field.name.clone())),
                    ty: name_ty,
                    at: name_at,
                    category: ValueCategory::Value,
                    widened: false,
                }),
            }];
            if let (Some(value), Some(base)) = (names.get(1), &base) {
                let value_at = Location::new(self.env.file, value.span);
                let (kind, ty) = self.member_value(
                    base.clone(),
                    &field.name,
                    value_at,
                    false,
                    None,
                    (None, false),
                );
                let local = self.declare(
                    &value.text,
                    value_at,
                    LocalKind::Iteration,
                    ty.clone(),
                    true,
                );
                self.flow.settle_category(local, base.category);
                pass.push(Stmt::Declare {
                    local,
                    value: Some(Expr {
                        kind,
                        ty,
                        at: value_at,
                        category: base.category,
                        widened: false,
                    }),
                });
            }
            let pass_name = Argument::Constant(Constant {
                text: name.text.to_string(),
                value: ConstantValue::Str(field.name.clone()),
            });
            self.flow.enter_field_pass(name_at, pass_name);
            statements.extend(visit(self, pass));
            self.flow.leave_field_pass();
            // TYPE-18: the next pass reads the same syntax with a
            // different field binding. Keep only the enclosing queries.
            self.restore_type_queries(type_queries);
            // CORE-11: each pass has calls of its own, at the same sites.
            if let Some(reports) = self
                .results
                .reports()
                .filter(|reports| reports.every_call())
            {
                reports.list_cases(observed);
            }
        }
        // GEN-7e, CTRL-16: reread each pass with its own field binding when
        // an instance must select a call. ERR-9: keep declaration rejections here.
        if self.results.selections_recorded() != selections
            && self.results.diagnostics.len() == reported
        {
            self.results.defer_field_loop();
        }
        statements
    }

    /// GEN-7j: preserve declaration admission in a deferred field branch
    /// that encloses a pack guard or is already being checked for admission.
    fn admits_deferred_field_branches(
        &self,
        (then, otherwise): (&SourceUse, Option<&SourceUse>),
    ) -> bool {
        self.modes.admitting_branch()
            || [Some(then), otherwise]
                .into_iter()
                .flatten()
                .flat_map(SourceUse::operations)
                .any(|part| {
                    part.guard()
                        .is_some_and(|guard| Self::holds_pack_membership(&guard))
                })
    }

    /// CTRL-16, GEN-7j: a known field name can be compared with a generic
    /// constant that only the instance supplies.
    fn defer_concrete_field_condition(&mut self, guard: &SourceUse, condition: &SourceUse) -> bool {
        if self.flow.field_passes().is_empty()
            || !super::tables::loop_name_guard(self.env.program, guard.owner, guard.used)
            || !self
                .source_constant(guard, Some(&BOOL))
                .is_ok_and(|value| self.left_to_instances(&value))
        {
            return false;
        }
        self.condition(condition);
        self.results.defer_field_loop();
        true
    }

    /// GEN-7j: hold projected arm types until the instance has checked the
    /// guard in the loop's concrete scope. Where a field pass is pending,
    /// read the guard for its declaration-time checks before deferring its arms.
    fn defer_field_pack_guard(
        &mut self,
        guard: &SourceUse,
        condition: &SourceUse,
        checked: &mut Option<Expr>,
    ) -> bool {
        if self.env.inputs.arguments.is_none() {
            self.defer_use(guard, Entry::Pass, guard.at());
        }
        if self.flow.field_passes().is_empty() && self.flow.fields().is_empty() {
            return false;
        }
        checked.get_or_insert_with(|| self.condition(condition));
        self.condition_needs_instance(guard)
    }

    /// An `if` whose branch only an instance selects. Read its arms for
    /// value-test names and any remaining declaration checks (GEN-7j).
    /// A `var` either assigns is taken as assigned until selection
    /// (CTRL-11, CTRL-16).
    fn instance_branches(
        &mut self,
        kind: ExprKind,
        (then, otherwise): (&SourceUse, Option<&SourceUse>),
        (expected, value_use, fit): (Option<&Type>, ValueUse, ExpressionFit),
        node: &SourceUse,
        admit: ArmAdmission,
    ) -> (Expr, Outcome, Use) {
        let branches = [Some(then), otherwise].into_iter().flatten().cloned();
        self.read_deferred_arms(branches, admit, |typer, branch| {
            typer.flow_with_fit(branch, expected, value_use, fit);
        });
        self.flow.record_unread();
        for assignment in then
            .operations()
            .chain(otherwise.into_iter().flat_map(SourceUse::operations))
        {
            if let Some(place) = assignment.operand(Operand::Place).map(ungrouped)
                && place.is_name()
                && let Some(local) = self.source_local(&place)
            {
                self.flow.assign(local);
            }
        }
        let ty = expected.cloned().unwrap_or(Type::Unknown);
        let outcome = if value_use.is_used() {
            Outcome::Value(ty.clone())
        } else {
            Outcome::Nothing
        };
        let read = Expr {
            kind,
            ty,
            at: node.at(),
            category: ValueCategory::Unsettled,
            widened: false,
        };
        (read, outcome, node.used)
    }

    /// CTRL-16: in a generic body, a condition that is a constant once the
    /// loops around it, over a struct's fields or a range, have their passes,
    /// or once an instance supplies what it compares a pass's name with.
    /// `guard` is `condition` without its grouping.
    fn instance_pass_condition(&mut self, guard: &SourceUse, condition: &SourceUse) -> bool {
        self.instance_field_condition(guard)
            || self.leaves_range_condition(guard)
            || self.defer_concrete_field_condition(guard, condition)
    }

    /// CTRL-16: in a generic body, a condition that is a constant once
    /// the field loops around it have their passes. It reads the name of
    /// such a loop, no other local and no call; the instance selects its
    /// branch.
    fn instance_field_condition(&self, condition: &SourceUse) -> bool {
        let possible = self.flow.possible_field_names();
        if (self.flow.fields().is_empty() && possible.is_empty())
            || Self::holds_pack_membership(condition)
        {
            return false;
        }
        let mut pending = false;
        for part in condition.operations() {
            match part.term() {
                _ if part.callee().is_some() || part.projection() => return false,
                _ if part.is_name() => {
                    let Some(local) = self.source_local(&part) else {
                        continue;
                    };
                    if possible.contains(&local)
                        || self.flow.fields().iter().any(|field| field.name == local)
                    {
                        pending = true;
                    } else if !self
                        .flow
                        .field_passes()
                        .iter()
                        .any(|(at, _)| *at == self.flow.locals()[local].at)
                    {
                        return false;
                    }
                }
                _ => {}
            }
        }
        pending
    }

    /// CTRL-16, GEN-7j: a field pass checks only the selected arm of a
    /// constant guard, including one that reads the instance's pack keys.
    fn active_field_condition(&self, condition: &SourceUse) -> Option<bool> {
        if self.flow.field_passes().is_empty() {
            return None;
        }
        if Self::holds_pack_membership(condition)
            && let Ok(selected) = self.read_pack_condition(condition, None)
        {
            return Some(selected);
        }
        match self.source_constant(condition, Some(&BOOL)) {
            Ok(ConstantValue::Bool(value)) => Some(value),
            _ => None,
        }
    }

    /// CTRL-16: [`Typer::active_field_condition`], where a pass of a range can
    /// be among those being read. Its guard is checked as any is, which says
    /// whether the constant reader works its operators out.
    fn active_range_condition(
        &mut self,
        condition: &SourceUse,
        checked: &mut Option<Expr>,
    ) -> Option<bool> {
        if !self.flow.range_counts().is_empty() && !Self::holds_pack_membership(condition) {
            let read = checked.get_or_insert_with(|| self.condition(condition));
            if !self.answered_by_core(read) {
                return None;
            }
        }
        self.active_field_condition(condition)
    }

    /// CTRL-16: a graph range whose bounds are compile-time constants
    /// gives each pass a constant name. Track it only while reading that
    /// pass's body. Over any other range the name is an ordinary value.
    fn enter_loop(&mut self, node: &SourceUse, sequence: &Expr, names: &[LocalId]) -> LoopMark {
        let outer = self.flow.loop_mark();
        if self.modes.graph() && self.constant_range(node, sequence) {
            self.flow.bind_range(names);
            if let [name] = names {
                let known = self.bounds_answered_by_core(sequence);
                self.flow
                    .bind_range_domain(*name, known.then(|| node.clone()));
            }
        }
        outer
    }

    /// True where `sequence`, read at `node`, is a range whose bounds are
    /// both compile-time constants (EXPR-16, GEN-8c): neither names a local
    /// or a `const` parameter. The name of an enclosing pass over such a
    /// range is itself a constant (CTRL-16).
    fn constant_range(&self, node: &SourceUse, sequence: &Expr) -> bool {
        let ExprKind::Range { lower, upper } = &sequence.kind else {
            return false;
        };
        let constant = |local| self.flow.unrolled_range_bindings().contains(&local);
        // An instance can hold a `const` parameter's value in place of its
        // name, so the names are those written.
        let written = node.view();
        crate::body::walk::references(written.body(), written.used)
            .filter_map(|name| self.local_use(written.to(name)))
            .all(constant)
            && [(lower, Operand::Lower), (upper, Operand::Upper)]
                .into_iter()
                .all(|(bound, slot)| {
                    fixed_expression(bound, &|read| {
                        matches!(read.kind, ExprKind::Local(local) | ExprKind::Narrowed(local)
                        if constant(local))
                    }) || self
                        .range_bound(node, slot)
                        .is_some_and(|value| crate::constant::worked_out(&value))
                })
    }

    /// An iterable has the ordinary collection rules (CTRL-12), or is a
    /// range whose bounds are ordinary `i64` values (EXPR-16).
    pub(super) fn loop_iterable(&mut self, node: &SourceUse) -> Expr {
        if !node.direct()
            || !matches!(
                node.term(),
                Term::Apply {
                    head: Head::Primitive(Primitive::Range),
                    ..
                }
            )
        {
            if let Some(pack) = self.homogeneous_pack_iterable(node) {
                return pack;
            }
            let value = self.expression(node, None);
            return self.received(value, iterates);
        }
        let (Some(lower), Some(upper)) =
            (node.operand(Operand::Lower), node.operand(Operand::Upper))
        else {
            return Expr {
                kind: ExprKind::Unread,
                ty: Type::Unknown,
                at: node.at(),
                category: ValueCategory::Unsettled,
                widened: false,
            };
        };
        let mut bound = |node: &SourceUse, name: &str| {
            let expected = Type::Scalar(Scalar::I64);
            let value = self.expression(node, Some(&expected));
            let value = self.fit(value, &expected, name);
            if self.modes.graph()
                && let Some(report) = range_connection(&value, name, self.category(&value))
            {
                self.results.diagnostics.emit(report);
            }
            Box::new(value)
        };
        let lower = bound(&lower, RANGE_LOWER);
        let upper = bound(&upper, RANGE_UPPER);
        Expr {
            kind: ExprKind::Range { lower, upper },
            ty: Type::List {
                element: Box::new(Type::Scalar(Scalar::I64)),
                size: None,
            },
            at: node.at(),
            category: ValueCategory::Value,
            widened: false,
        }
    }

    /// EXPR-17: hold the receiver once and expand one entry per field in
    /// layout order. Each entry owns its bindings, just like a statement pass.
    fn field_list(
        &mut self,
        entry: &SourceUse,
        (domain, sequence): (&SourceUse, Expr),
        names: &[TokenSite],
        members: &[crate::types::Member],
        expected: Option<&Type>,
        fit: ExpressionFit,
    ) -> (ExprKind, Type) {
        let (mut element, fixed) = match not_null(expected) {
            Some(Type::List { element, size }) => (
                Some((**element).clone()),
                size.as_ref()
                    .is_some_and(|size| !matches!(size.value, ConstantValue::Unbounded)),
            ),
            _ => (None, false),
        };
        let over_connection =
            self.modes.graph() && self.category(&sequence) == ValueCategory::Connection;
        let publication = expected.and_then(|ty| fit.entry_place(ty));
        let mut rejected_entry = false;
        let mut entries = Vec::with_capacity(members.len());
        let statements =
            self.field_passes((domain, sequence), names, members, |typer, statements| {
                let before = typer.flow.assigned().to_vec();
                let returned = typer.flow.returned();
                let present = typer.flow.present().len();
                let (value, _) =
                    typer.expression_with_fit(entry, element.as_ref(), ValueUse::Required, fit);
                // EXPR-17, TYPE-12: each pass can give a different type,
                // but every pass reads the same written entry. Report it once.
                if !typer.modes.graph()
                    && !rejected_entry
                    && typer.reject_window_entry(&value, publication)
                {
                    rejected_entry = true;
                    element = Some(Type::Unknown);
                }
                let ty = element.get_or_insert_with(|| value.ty.clone());
                let value = typer.fit_list_entry(value, ty, fit);
                let carried = if fit.lifts() && typer.lifted_entry(&value, ty) {
                    value.ty.clone()
                } else {
                    ty.clone()
                };
                typer.flow.cut_facts(present);
                typer.flow.resume(&before, returned, true);
                entries.push(Expr::unsettled(
                    ExprKind::Block {
                        statements,
                        value: Some(Box::new(value)),
                        returns: false,
                    },
                    carried,
                    entry.at(),
                ));
                None
            });
        // EXPR-9: as for [], an any context supplies no element type.
        if element.is_none() && not_null(expected).is_none_or(|ty| *ty == Type::Scalar(Scalar::Any))
        {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::SEQUENCE_CONTEXT,
                entry.at(),
                "nothing here says what this sequence holds: write its type".to_string(),
                "EXPR-9",
            ));
        }
        let connected = over_connection
            || self.modes.graph()
                && entries
                    .iter()
                    .any(|entry| self.category(entry) == ValueCategory::Connection);
        let element = element.unwrap_or(Type::Unknown);
        let wired = self.wired_element(entries.iter(), &element, fit);
        let ty = Type::List {
            element: Box::new(wired.unwrap_or(element)),
            size: if fixed || connected {
                Self::pass_count(entries.len())
            } else {
                None
            },
        };
        let value = Expr::unsettled(ExprKind::Sequence(entries), ty.clone(), entry.at());
        (
            ExprKind::Block {
                statements,
                value: Some(Box::new(value)),
                returns: false,
            },
            ty,
        )
    }

    /// Check the list type and the scope of each entry (EXPR-17).
    pub(super) fn list_comprehension(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        fit: ExpressionFit,
    ) -> (ExprKind, Type) {
        let names = node.iteration_names();
        let (Some(sequence_node), Some(entry), false) = (
            node.iteration_domain(),
            node.iteration_body(),
            names.is_empty(),
        ) else {
            return (ExprKind::Unread, Type::Unknown);
        };
        let before_sequence = self.results.diagnostics.len();
        let mut sequence = self.loop_iterable(&sequence_node);
        // EXPR-17: the names bind as a `for` statement's do (CTRL-12).
        if let Some(members) = self.iteration_fields(&sequence, &names) {
            return self.field_list(
                &entry,
                (&sequence_node, sequence),
                &names,
                members,
                expected,
                fit,
            );
        }
        let passes = self.passes_of(&sequence_node, &sequence, &names, &entry);
        if let Some((name, RangePasses::Known(values))) = &passes {
            return self.range_list(node, (&entry, name), values, expected, fit);
        }
        let (bindings, outer, over, generic_fields) =
            self.bind_iteration(&sequence_node, &sequence, &names);
        let sequence_reported = self.results.diagnostics.len() != before_sequence;
        let (element, expected_size) = match not_null(expected) {
            Some(Type::List { element, size }) => (Some(&**element), size.as_ref()),
            _ => (None, None),
        };
        let fixed = expected_size.filter(|size| !matches!(size.value, ConstantValue::Unbounded));
        let reported = self.results.diagnostics.len();
        if let (Some((_, RangePasses::InInstance)), [name]) = (&passes, bindings.as_slice()) {
            self.flow.bind_pending_range(*name);
        }
        let value = self.with_iteration_admission(generic_fields, |typer| {
            typer.list_entry(&entry, element, fit)
        });
        self.flow.leave_loop(outer);
        if let Some((_, passes)) = &passes {
            self.tell_pass_limit(passes, reported, sequence.at);
        }
        // GEN-8c: prove a constant collection once, while its lexical
        // scope is available. Keep that proof through graph settlement.
        let mut collection_size = if self.modes.graph()
            && !generic_fields
            && !sequence_reported
            && over != ValueCategory::Connection
            && fixed_list_extent(&sequence.ty).is_none()
        {
            self.ordinary_collection_extent(&sequence_node, &mut sequence)
        } else {
            None
        };
        let before_size = self.results.diagnostics.len();
        let size = if sequence_reported || generic_fields {
            fixed.cloned()
        } else if let Some(size) = &collection_size {
            Some(size.clone())
        } else {
            self.comprehension_size(&sequence_node, &sequence, fixed, over)
        };
        // EXPR-17: ordinary entries over an ordinary iterable make the
        // list they would make written out. A connection keeps the count.
        let category = (self.modes.graph() && fixed.is_none())
            .then(|| super::lifting::join_categories(over, self.category(&value)));
        // GEN-7 I3: a collection that awaits selection decides the size,
        // even where a connected entry already decides the category.
        let pending = category.is_some_and(|category| {
            category == ValueCategory::Unsettled
                || over == ValueCategory::Unsettled
                    && !matches!(sequence.kind, ExprKind::Range { .. })
        }) && !sequence_reported;
        if pending
            && matches!(sequence.kind, ExprKind::Range { .. })
            && let Type::List { size: extent, .. } = &mut sequence.ty
        {
            // A range has no collection type of its own. Keep the bounds'
            // count here so generic placement projects it with the type.
            // No count is one known only when the graph is built, and one
            // already reported is held as not worked out.
            *extent = if self.results.diagnostics.len() == before_size {
                size.clone()
            } else {
                Some(Constant {
                    text: String::new(),
                    value: ConstantValue::Unevaluated,
                })
            };
        }
        // EXPR-17, GEN-7 I6: a connected field list is fixed even
        // before the instance supplies the layout and hence its count.
        let size = if generic_fields && category == Some(ValueCategory::Connection) {
            Some(super::inference::unsaid())
        } else {
            size
        };
        let ty = if pending
            || self.modes.graph() && !sequence_reported && size.is_none() && open(&sequence.ty)
        {
            // The fixed list's size and the type of the binding can
            // still depend on instance selection.
            Type::Unknown
        } else {
            Type::List {
                element: Box::new(
                    element
                        .filter(|ty| !(fit.lifts() && self.lifted_entry(&value, ty)))
                        .cloned()
                        .unwrap_or_else(|| value.ty.clone()),
                ),
                // EXPR-17, GEN-5d: retain the count for inference without
                // giving an ordinary list a fixed type outside a sized place.
                size: if fixed.is_none() && category.is_none_or(|c| c == ValueCategory::Value) {
                    collection_size = size;
                    expected_size.cloned()
                } else {
                    size
                },
            }
        };
        (
            ExprKind::ListComprehension {
                composition: self.modes.graph(),
                names: bindings,
                sequence: Box::new(sequence),
                entry: Box::new(value),
                ordinary_size: expected_size.filter(|_| pending).cloned(),
                collection_size: collection_size.map(Box::new),
            },
            ty,
        )
    }

    /// EXPR-17, CTRL-16: the list that the loop form `node` makes of `entry`,
    /// read once for each of `values`, "the name being the constant it is
    /// there": the list of the same entries written out (EXPR-9).
    fn range_list(
        &mut self,
        node: &SourceUse,
        (entry, name): (&SourceUse, &(String, Location)),
        values: &std::ops::Range<i64>,
        expected: Option<&Type>,
        fit: ExpressionFit,
    ) -> (ExprKind, Type) {
        // A loop form makes a list. The place of another collection says
        // nothing of its entries, and reports the list.
        let expected = expected.filter(|expected| {
            !matches!(
                not_null(Some(*expected)),
                Some(Type::Set(_) | Type::Dict { .. } | Type::Trace { .. })
            )
        });
        let count = pass_total(values);
        let (kind, mut ty) = self.telling_once(|typer| {
            let items: Vec<ListEntry> = values
                .clone()
                .map(|value| {
                    let pass = (name.0.as_str(), name.1);
                    let (tail, null) =
                        typer.in_range_pass(pass, value, count, |typer| typer.pass_tail(entry));
                    ListEntry {
                        node: entry.clone(),
                        tail,
                        null,
                        pass: Some((name.clone(), value, count)),
                    }
                })
                .collect();
            typer.sequence_entries(node, &items, expected, fit)
        });
        // EXPR-17: ordinary entries make the ordinary list they would make
        // written out. A connection keeps the count.
        if let (ExprKind::Sequence(entries), Type::List { size, .. }) = (&kind, &mut ty)
            && (size.as_ref()).is_none_or(|size| matches!(size.value, ConstantValue::Unbounded))
            && (entries.iter()).any(|entry| self.category(entry) != ValueCategory::Value)
        {
            *size = Self::pass_count(entries.len());
        }
        (kind, ty)
    }

    /// CTRL-16: what `entry` ends in in the pass being read, through each block
    /// and each `if` that a constant condition selects a branch of, and whether
    /// that is the null of an `if` with no `else` (CTRL-10).
    fn pass_tail(&mut self, entry: &SourceUse) -> (SourceUse, bool) {
        let mut tail = ungrouped(entry.clone());
        loop {
            if tail.block()
                && let Some(value) = tail.tail()
            {
                tail = ungrouped(value);
                continue;
            }
            let Some(guard) = tail.guard().filter(|_| tail.conditional()) else {
                break;
            };
            let mark = self.mark();
            let selected = self.active_range_condition(&guard, &mut None);
            self.take_back(mark, false);
            match selected.map(|selected| tail.branch(selected)) {
                Some(Some(branch)) => tail = ungrouped(branch),
                Some(None) => return (tail, true),
                None => break,
            }
        }
        (tail, false)
    }

    /// A fixed comprehension's size is the count of its passes, known
    /// before composition or wherever a fixed list is expected (EXPR-17).
    fn comprehension_size(
        &mut self,
        node: &SourceUse,
        sequence: &Expr,
        expected: Option<&Constant>,
        over: ValueCategory,
    ) -> Option<Constant> {
        let size = if matches!(sequence.kind, ExprKind::Range { .. }) {
            let read = |slot| self.range_bound(node, slot);
            match (read(Operand::Lower), read(Operand::Upper)) {
                (Some(lower), Some(upper))
                    if self.bounds_answered_by_core(sequence)
                        && crate::constant::worked_out(&lower)
                        && crate::constant::worked_out(&upper) =>
                {
                    Some(ConstantValue::range_length(lower, upper))
                }
                _ => None,
            }
        } else if let Some(size) = fixed_list_extent(&sequence.ty) {
            if crate::constant::worked_out(&size.value) {
                return Some(Constant {
                    text: size.value.key().unwrap_or_else(|| size.text.clone()),
                    value: size.value.clone(),
                });
            }
            None
        } else if !self.modes.graph() && matches!(sequence.kind, ExprKind::Call { .. }) {
            self.constant_call_extent(node, &sequence.ty)
                .map(|size| size.value)
        } else if !self.modes.graph()
            && let ExprKind::Sequence(entries) = &sequence.kind
            && matches!(sequence.ty, Type::List { .. })
        {
            i64::try_from(entries.len()).ok().map(ConstantValue::Int)
        } else if !self.modes.graph()
            && matches!(sequence.kind, ExprKind::Pairs(_))
            && let Type::Dict { key, .. } = &sequence.ty
            && let Some(count) = self.written_entry_count(node, key)
        {
            // EXPR-9 rejects a repeated constant key, so written constant
            // keys make as many passes as there are entries.
            i64::try_from(count).ok().map(ConstantValue::Int)
        } else if !self.modes.graph()
            && let ExprKind::Constant {
                module,
                declaration,
            } = sequence.kind
        {
            // UNIT-13: a constant read by its name makes the passes of the
            // value it is written with.
            self.module_collection_extent(module, declaration)
                .map(|size| size.value)
        } else {
            None
        };
        let Some(value) = size.filter(crate::constant::worked_out) else {
            // A literal's elements may be open, but its use of a
            // runtime parameter already rules out a constant count.
            if open(&sequence.ty)
                && (!self.modes.graph()
                    || !matches!(sequence.kind, ExprKind::Sequence(_) | ExprKind::Pairs(_)))
            {
                return expected.cloned();
            }
            // EXPR-17: the loop gives a `list<T>` with no size, which a
            // place that takes `list<T, N>` rejects (TYPE-10). Where the
            // iterable awaits selection, the instance decides both the
            // count and the fit, and the expected size stands in (GEN-7 I3).
            if self.modes.graph() && over == ValueCategory::Unsettled {
                return expected.cloned();
            }
            let when_built = if matches!(sequence.kind, ExprKind::Range { .. }) {
                !self.constant_range(node, sequence)
            } else {
                counted_when_built(sequence, over)
            };
            if self.modes.graph() && !when_built {
                self.results
                    .diagnostics
                    .emit(comprehension_extent_error(sequence.at));
                return expected.cloned();
            }
            return None;
        };
        Some(Constant {
            text: value.key().unwrap_or_else(|| extent_text(node, &value)),
            value,
        })
    }

    /// EXPR-17, GEN-8c: an unsized ordinary collection has a static
    /// count only if it is a compile-time constant.
    fn ordinary_collection_extent(
        &self,
        node: &SourceUse,
        sequence: &mut Expr,
    ) -> Option<Constant> {
        if let ExprKind::GenericValue { at, .. } = sequence.kind
            && iterates(&sequence.ty)
        {
            // GEN-7 I6: only an unbound parameter can defer the check.
            // A module constant held by name still has its own initializer.
            let Some((_, given)) = self.env.instance().iter().find(|(param, _)| *param == at)
            else {
                return Some(self.deferred_collection_extent(node));
            };
            let Argument::Constant(Constant {
                value:
                    ConstantValue::Named {
                        module,
                        declaration,
                        ..
                    },
                ..
            }) = given
            else {
                return None;
            };
            sequence.kind = ExprKind::Constant {
                module: *module,
                declaration: *declaration,
            };
        }

        match (&sequence.kind, &sequence.ty) {
            (
                ExprKind::Constant {
                    module,
                    declaration,
                },
                _,
            ) => self.module_collection_extent(*module, *declaration),
            // A set written here has individual members to read. A
            // substituted set argument instead has the parameter's spelling.
            (ExprKind::Sequence(items), ty @ Type::Set(_))
                if node.view().ungrouped().aggregate().is_some() =>
            {
                self.literal_key_extent(node, ty, items.len())
            }
            (ExprKind::Call { .. }, ty) => self.constant_call_extent(node, ty),
            (ExprKind::Sequence(_), ty) => {
                Self::collection_count(self.given_constant(node, Some(ty)).ok()?)
            }
            // A substituted dictionary has the parameter's spelling too.
            (ExprKind::Pairs(items), Type::Dict { .. })
                if node.view().ungrouped().aggregate().is_none() =>
            {
                Self::pass_count(items.len())
            }
            (ExprKind::Pairs(items), ty @ Type::Dict { value, .. }) => {
                for pair in node.view().ungrouped().entries() {
                    let read = self
                        .read_value(pair.operand(Operand::Value)?, Some(value))
                        .ok()?;
                    if !crate::constant::worked_out(&read) {
                        return None;
                    }
                }
                self.literal_key_extent(node, ty, items.len())
            }
            _ => None,
        }
    }

    /// EXPR-9, EXPR-17: the duplicate check guarantees one pass per entry
    /// only when every set member or dictionary key has a known identity.
    /// A generic key defers that check without hiding a runtime key.
    fn literal_key_extent(
        &self,
        node: &SourceUse,
        collection: &Type,
        entries: usize,
    ) -> Option<Constant> {
        let mut deferred = false;
        let mut count = 0;
        for entry in node.view().ungrouped().entries() {
            let (key, ty) = match collection {
                Type::Set(element) => (entry, element),
                Type::Dict { key, .. } => (entry.operand(Operand::Key)?, key),
                _ => return None,
            };
            let value = self.read_value(key, Some(ty)).ok()?;
            if value.key().is_none() {
                if !self.env.signature.generics.iter().any(|generic| {
                    value.names_one_of(&[generic.at])
                        && !self.env.instance().iter().any(|(at, _)| *at == generic.at)
                }) {
                    return None;
                }
                deferred = true;
            }
            count += 1;
        }
        if count != entries {
            return None;
        }
        if deferred {
            return Some(self.deferred_collection_extent(node));
        }
        Self::pass_count(count)
    }

    /// GEN-7 I6: read the loop again with the collection or key supplied.
    fn deferred_collection_extent(&self, node: &SourceUse) -> Constant {
        self.env.program.defer_to_instances(
            self.env.declaration.typing_owner(),
            (node.owner, node.used),
            crate::obligations::Entry::Pass,
            node.at(),
        );
        Constant {
            text: node.text().to_string(),
            value: ConstantValue::Unknown,
        }
    }

    fn pass_count(count: usize) -> Option<Constant> {
        Some(Constant {
            text: count.to_string(),
            value: ConstantValue::Int(i64::try_from(count).ok()?),
        })
    }

    /// GEN-8c.3, EXPR-17: count the evaluated result in both graph and
    /// value code, including a call written in a constant's initializer.
    fn constant_call_extent(&self, node: &SourceUse, ty: &Type) -> Option<Constant> {
        Self::collection_count(self.checked_value(node.view(), Some(ty)).ok()?)
    }

    fn collection_count(value: ConstantValue) -> Option<Constant> {
        if !crate::constant::worked_out(&value) {
            return None;
        }
        match value {
            ConstantValue::List(items)
            | ConstantValue::Set(items, _)
            | ConstantValue::Dict(items, _) => Self::pass_count(items.len()),
            ConstantValue::StringSet(items) => Self::pass_count(items.len()),
            _ => None,
        }
    }

    /// UNIT-13, EXPR-9: a list keeps every position. Set members and
    /// dictionary keys can coalesce unless their identities are known.
    /// Only then does the duplicate check guarantee one pass per entry.
    fn module_collection_extent(
        &self,
        mut module: usize,
        mut declaration: usize,
    ) -> Option<Constant> {
        let program = self.env.program;
        let mut seen = std::collections::HashSet::new();
        while seen.insert((module, declaration)) {
            let unit = &program.modules[module];
            let source = || unit.declarations[declaration].source_root(program, Slot::Value);
            let Some(constant) = unit.constants.get(declaration).and_then(Option::as_ref) else {
                // The initializer of another constant can name this one
                // before its value is recorded. Follow what is written.
                let Some(Detail::Constant(ty)) = unit.details.get(declaration) else {
                    return None;
                };
                let written = ungrouped(source()?);
                if let Some((next, &[index])) = self.named_declarations(&written) {
                    (module, declaration) = (next, index);
                    continue;
                }
                if written.callee().is_some() {
                    return self.constant_call_extent(&written, ty);
                }
                written.view().aggregate()?;
                let entries = written.view().entries().count();
                return match ty {
                    Type::List { .. } => Self::pass_count(entries),
                    Type::Set(_) | Type::Dict { .. } => {
                        self.literal_key_extent(&written, ty, entries)
                    }
                    _ => None,
                };
            };
            let value = &constant.value;
            if let ExprKind::Constant {
                module: next,
                declaration: index,
            } = value.kind
            {
                (module, declaration) = (next, index);
                continue;
            }
            return match (&value.kind, &value.ty) {
                (ExprKind::Call { .. }, ty) => self.constant_call_extent(&source()?, ty),
                (ExprKind::Sequence(entries), Type::List { .. }) => Self::pass_count(entries.len()),
                (ExprKind::Sequence(entries), Type::Set(_)) => {
                    self.literal_key_extent(&source()?, &value.ty, entries.len())
                }
                (ExprKind::Pairs(entries), Type::Dict { .. }) => {
                    self.literal_key_extent(&source()?, &value.ty, entries.len())
                }
                _ => None,
            };
        }
        None
    }

    /// The source check for a `for` sequence and its binding types.
    pub(super) fn loop_bindings(&mut self, sequence: &Expr, count: usize) -> Vec<Type> {
        let ty = &sequence.ty;
        // CTRL-15: no number of names repairs a sequence that rejects, so
        // it is asked before they are counted.
        let changing = self.modes.graph() && changing_sequence(sequence, self.category(sequence));
        if changing {
            self.results
                .diagnostics
                .emit(changing_sequence_error(sequence));
        }
        if let Some(types) = iteration_types(ty, count) {
            // TIME-9a.3, TYPE-9, TYPE-11: a loop binds the child. In a
            // hook its read type uses the atomic payload or held list.
            // TYPE-12 applies where a consumer needs the child whole.
            let reads = self.modes.hook().is_some() || self.node_condition();
            return types
                .into_iter()
                .map(|ty| {
                    if reads {
                        held_type(self.env.program, ty).without_key_parts()
                    } else {
                        ty.without_key_parts()
                    }
                })
                .collect();
        }
        if !open(ty) && !changing {
            let message = if matches!(sequence.kind, ExprKind::Range { .. }) {
                "a range gives one iteration binding".to_string()
            } else if count == 1 {
                format!("this is `{ty}`, and `for` with one name loops over a list or a set")
            } else {
                format!("this is `{ty}`, and `for` with two names loops over a dictionary")
            };
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                sequence.at,
                message,
                self.loop_rule(),
            ));
        }
        vec![Type::Unknown; count]
    }

    /// How many members the enum `ty` has; `None` for a type that is no
    /// enum.
    pub(super) fn enum_members(&self, ty: &Type) -> Option<usize> {
        enum_members(self.env.program, ty)
    }

    /// CTRL-12, CTRL-15: read an ordinary selector in the form the switch takes.
    pub(super) fn switch_selector(&mut self, selector: Expr) -> Expr {
        self.ordinary_payload(selector, |typer, ty| {
            typer.enum_members(ty).is_some()
                || matches!(ty, Type::Scalar(Scalar::Bool | Scalar::I64 | Scalar::Str))
        })
    }

    /// CTRL-12 and CTRL-15: the selector chooses the type of every label.
    pub(super) fn switch_type(&mut self, selector: &Expr) -> (Type, Option<usize>) {
        let members = self.enum_members(&selector.ty);
        if open(&selector.ty)
            || members.is_some()
            || matches!(
                selector.ty,
                Type::Scalar(Scalar::Bool | Scalar::I64 | Scalar::Str)
            )
        {
            return (selector.ty.clone(), members);
        }
        self.results.diagnostics.emit(selector_type_error(
            &selector.ty,
            selector.at,
            self.loop_rule(),
        ));
        (Type::Unknown, None)
    }

    /// CTRL-12: "A `switch` there selects on a `bool`, `i64`, `str`, or
    /// enum value. Each label is a constant of the selector's type."
    /// CTRL-6: "Duplicate values reject, including differently spelled
    /// equal enum members. There is no fallthrough ... Enum coverage
    /// can establish exhaustiveness". CTRL-11: a `var` is assigned
    /// "after a `switch` when every case that does not return assigns
    /// it and the cases leave no value out, with a `default` or by
    /// covering an enum". ERR-3: the case each side of the selector
    /// selects carries the tag fact its side proves, and the fact
    /// holds on the paths that survive a case that returns.
    pub(super) fn switch(&mut self, node: &SourceUse) -> Stmt {
        let at = node.at();
        let Term::Select {
            subject: Some(subject),
            arms,
        } = node.term()
        else {
            return self.unread(node);
        };
        let Some(selector) = node.child(*subject) else {
            return self.unread(node);
        };
        let selector = self.expression(&selector, None);
        let selector = self.switch_selector(selector);
        // CTRL-15: "a `switch` over an ordinary value composes the one
        // case selected, and over a connection each case is a child
        // graph selected at runtime ... a case's assignments and returns
        // follow CTRL-14."
        let outer = self.flow.temporal();
        if self.modes.graph() && self.category(&selector) == ValueCategory::Connection {
            self.flow.enter_runtime_branch();
        }
        let (of, _) = self.switch_type(&selector);
        // ERR-3: where the selector is a direct guard, its two sides
        // prove the tag; each case selects one of them (CTRL-6). A
        // saved bool, a test of anything else, or a test of a
        // connection proves nothing.
        let (when_true, when_false) = self.null_tests(&selector);
        let before = self.flow.assigned().to_vec();
        let before_returned = self.flow.returned();
        // What is assigned at the end of each case and whether it returned.
        let mut ends: Vec<(Vec<bool>, bool)> = Vec::new();
        // The switches each case's return waits for, `None` where one does
        // not return whatever they cover (CTRL-14).
        let mut tails: Vec<Option<Vec<Location>>> = Vec::new();
        // ERR-3: hold the default exit apart until label coverage is known.
        let mut end_facts = Vec::new();
        let mut default_exit = None;
        let mut seen: Vec<(ConstantValue, Location)> = Vec::new();
        // The labels that reject for repeating one of `seen`.
        let mut repeats = 0;
        // Whether each case's label is an implied member, `.buy`, whose
        // type is the selector's (TYPE-7).
        let mut implied = Vec::new();
        let mut cases = Vec::new();
        let mut default = None;
        for arm in arms {
            let part = node.to(arm.body);
            match arm.test {
                Match::Label(label) => {
                    let mut inside = part.statements();
                    let operand = node.child(label);
                    let missing = operand.is_none();
                    let Some(written) = operand.or_else(|| inside.next()) else {
                        continue;
                    };
                    self.flow.resume(&before, before_returned, false);
                    // CTRL-12: on recovery the first statement supplies
                    // the constant read and its site. It is no label expression.
                    let label = if missing {
                        self.forget();
                        Expr {
                            kind: ExprKind::Unread,
                            ty: Type::Unknown,
                            at: written.at(),
                            category: ValueCategory::Unsettled,
                            widened: false,
                        }
                    } else {
                        // FN-7: a direct call in a label is no composition.
                        self.with_position(Modes::COMPILE_TIME, true, |typer| {
                            typer.expression(&written, Some(&of))
                        })
                    };
                    let label = self.fit(label, &of, "the selector");
                    // CTRL-6: "Switch labels are typed source constants,
                    // compared by resolved value": each is read as a
                    // value of the selector's type (`crate::constant`).
                    let read = self.source_constant(&written, Some(&of));
                    // FN-3: "Where a constant is required, a `switch`
                    // label ... a connection rejects."
                    if self.modes.graph() && self.category(&label) == ValueCategory::Connection {
                        self.results.diagnostics.emit(error(
                            Category::Phase,
                            codes::CONNECTION_AS_CONSTANT,
                            label.at,
                            "a `switch` label is a constant, and this is a connection".to_string(),
                            "FN-3",
                        ));
                    } else if matches!(read, Err(Fault::NotConstant)) {
                        // UNIT-13: a constant is "a compile-time constant
                        // where ... a `switch` label (CTRL-12) requires
                        // one". CTRL-12: "Each label is a constant of
                        // the selector's type". GEN-8 says what such a
                        // constant is: "a literal, an enum member however
                        // it is written (TYPE-7) ... a constant (UNIT-13),
                        // a generic value parameter in scope, or a
                        // constant expression of those". One that is a
                        // constant whose value this pass does not work
                        // out, `-{shifted: true} 1` of a candidate of the
                        // program's own, is a label: whether it repeats
                        // another is left unjudged (CTRL-6, "compared by
                        // resolved value").
                        self.results.diagnostics.emit(error(
                            Category::Type,
                            codes::SWITCH_LABEL_CONSTANT,
                            label.at,
                            "a `switch` label is a compile-time constant, and this is known \
                             only when the program runs"
                                .to_string(),
                            "CTRL-12",
                        ));
                    } else if let Ok(value) = &read
                        && !crate::constant::worked_out(value)
                        && (self.constants)
                            .reads_left_out(self.env.program, (written.owner, written.used))
                    {
                        // LEX-12: a constant computed from a zoned datetime
                        // with no offset "is worked out as the program runs".
                        self.results.diagnostics.emit(error(
                            Category::Type,
                            codes::SWITCH_LABEL_CONSTANT,
                            label.at,
                            format!(
                                "a `switch` label is a compile-time constant, and this is none: {}",
                                crate::constant::LEFT_OUT
                            ),
                            "CTRL-12",
                        ));
                    } else if let Ok(value) = &read {
                        // GEN-7l, ERR-9: placement compares resolved labels,
                        // but a computed label can also fail to evaluate.
                        if !matches!(value, ConstantValue::Parameter { .. }) {
                            self.defer_value_check(value, written.view());
                        }
                        self.report_failed_constant(
                            written.view(),
                            &of,
                            label.at,
                            "a `switch` label",
                        );
                    }
                    // CTRL-6, GEN-7 I8: a reread judges both duplicates
                    // and return paths here, before placing the body.
                    let constant = match read.ok() {
                        Some(ConstantValue::Unevaluated) => {
                            configured_label(self.env.program, &label, self.env.instance())
                                .or(Some(ConstantValue::Unevaluated))
                        }
                        other => other,
                    };
                    let case_type = if of == Type::Unknown { &label.ty } else { &of };
                    let value = constant.as_ref().and_then(|constant| {
                        children::label(self.env.program, constant, case_type)
                    });
                    if let Some(constant) = constant {
                        match seen
                            .iter()
                            // CTRL-6: "compared by resolved value", as the
                            // selector's `==` compares them when the
                            // program runs (`ConstantValue::equals`).
                            .find(|(other, _)| other.equals(&constant) == Some(true))
                        {
                            Some((_, first)) => {
                                repeats += 1;
                                self.results
                                    .diagnostics
                                    .emit(duplicate_switch_label(label.at, *first));
                            }
                            None => seen.push((constant, label.at)),
                        }
                    }
                    // ERR-3: the case the selector selects proves what
                    // its side of the selector proves in it (CTRL-6).
                    let case_facts: &[Fact] = match value {
                        Some(Label::Bool(true)) => &when_true,
                        Some(Label::Bool(false)) => &when_false,
                        _ => &[],
                    };
                    // What a case proves holds in no other case, and
                    // after the `switch` where each surviving path has
                    // proved it (ERR-3, EXPR-34).
                    let frame = self.flow.proof_frame();
                    self.flow.prove(case_facts.iter().cloned());
                    let body = self.read_statements(inside);
                    let proved = self.flow.take_proofs(frame);
                    ends.push((self.flow.assigned().to_vec(), self.flow.returned()));
                    tails.push(self.case_tail(&body));
                    end_facts.push(proved);
                    implied.push(!missing && ungrouped(written).implied());
                    cases.push(hir::Case { label, value, body });
                }
                Match::Default => {
                    self.flow.resume(&before, before_returned, false);
                    // ERR-3: a `default` takes the selector values no
                    // case names (CTRL-6): the one side the cases
                    // leave, which proves that side's fact. Where they
                    // leave both sides it proves none; where they
                    // cover both it is unreachable and survives
                    // nothing.
                    let (true_taken, false_taken) = bool_sides(&seen);
                    let default_facts: &[Fact] = match (true_taken, false_taken) {
                        (false, true) => &when_true,
                        (true, false) => &when_false,
                        _ => &[],
                    };
                    let frame = self.flow.proof_frame();
                    self.flow.prove(default_facts.iter().cloned());
                    let body = self.read_statements(part.statements());
                    let proved = self.flow.take_proofs(frame);
                    default_exit = Some((
                        (self.flow.assigned().to_vec(), self.flow.returned()),
                        self.case_tail(&body),
                        proved,
                    ));
                    default = Some(body);
                }
                _ => {}
            }
        }
        // CTRL-6: without a named case the sole default stays in the
        // flow even for an enum with no members.
        let left_out = self
            .values_left_out(&of, &seen)
            .filter(|_| !cases.is_empty());
        let covers = default.is_some() || left_out == Some(0);
        // GEN-7: or they do in each instance that keeps its labels
        // distinct, which every instance judges for itself (I8). One that
        // repeats a label has rejected for it: the value that label leaves
        // out is no second error (ERR-9).
        let declared = self.env.instance().is_empty();
        let (true_taken, false_taken) = bool_sides(&seen);
        // An enum or Boolean covered by the named cases never takes the
        // default, even though its body is checked (CTRL-6, ERR-3).
        // GEN-7 I8: pending labels must also be distinct in every valid
        // instance. A default already made the switch exhaustive above.
        let covered = left_out == Some(0)
            || true_taken && false_taken
            || default.is_some()
                && declared
                && covers_every_value(self.env.program, &selector, &cases, declared);
        let distinct = !covers
            && left_out.is_some_and(|left| {
                if declared {
                    covers_remaining(&cases, left)
                } else {
                    repeats >= left
                }
            });
        if distinct && declared {
            self.defer_use(node, Entry::ValueCheck, at);
        }
        // GEN-7, I3: a candidate each instance selects gives the selector
        // a type of its own, whose values may be more or fewer.
        let provisional = declared && self.provisional_type(&selector, 0).is_some();
        let deferred = provisional || matches!(selector.ty, Type::Unknown | Type::Parameter { .. });
        let explicit = if deferred {
            self.explicit_label_type(&cases, &implied)
        } else {
            None
        };
        let exhaustive = covers || distinct;
        // GEN-7 I3: a default makes the switch exhaustive, but whether
        // its exit contributes still depends on the instance's selector.
        // Check the named exits now and reread the join at each call.
        // Without a default, even both Boolean labels must wait for
        // placement to confirm the selector type (GEN-7 I3, CTRL-11).
        let default_may_exit = default.is_some() && !covered && !cases.is_empty();
        let pending_coverage = deferred
            && (!exhaustive || default_may_exit)
            && self.switch_waits_for_instance(&cases, explicit, &seen);
        let defer_default = default_may_exit && pending_coverage;
        if covers && provisional || defer_default {
            self.defer_use(node, Entry::ResultUse, at);
        }
        if !covered
            && !defer_default
            && let Some((end, tail, facts)) = default_exit
        {
            ends.push(end);
            tails.push(tail);
            end_facts.push(facts);
        }
        let waits = !exhaustive && pending_coverage;
        if ends.is_empty() || !(exhaustive || waits) {
            self.flow.resume(&before, before_returned, false);
        } else if exhaustive {
            self.flow.join_cases(&ends);
        } else {
            // CTRL-11: assigned if the instance's selector leaves no value
            // out, which each instance judges where that says more (I3).
            // The return stays pending: `returning_tails` carries it.
            self.flow.resume(&before, before_returned, false);
            let unproved = self.flow.assigned().to_vec();
            self.flow.join_cases(&ends);
            let assigned = self.flow.assigned().to_vec();
            if assigned != unproved {
                self.defer_use(node, Entry::ResultUse, at);
            }
            self.flow.resume(&assigned, before_returned, false);
        }
        // CTRL-6, CTRL-14: it returns once its own coverage, and that of
        // the switches its cases end in, is proved.
        let pending = ((exhaustive || waits) && !tails.is_empty() && !self.flow.returned())
            .then(|| tails.into_iter().collect::<Option<Vec<_>>>())
            .flatten()
            .map(|inner| (inner.into_iter().flatten().chain(waits.then_some(at))).collect());
        self.flow.record_returning_tail(at, pending);
        // ERR-3, CTRL-11: merge the proofs of each surviving case, including
        // its body. A missing Boolean side carries only its selector facts.
        let unmatched: Option<&[Fact]> = match (default.is_some(), true_taken, false_taken) {
            (false, false, true) => Some(&when_true),
            (false, true, false) => Some(&when_false),
            _ => None,
        };
        // EXPR-34, condition 4: "Where paths meet". A selector that no case
        // names is a path that proves no more than its side does.
        let omitted = match (exhaustive, covered) {
            (true, _) | (_, true) => None,
            _ => Some(unmatched.unwrap_or_default()),
        };
        let survivors: Vec<&[Fact]> = (end_facts.iter().zip(&ends))
            .filter(|(_, (_, returned))| !*returned)
            .map(|(proved, _)| proved.as_slice())
            .chain(omitted)
            .collect();
        let met = self.facts_met(&survivors);
        self.flow.prove(met);
        self.flow.leave_runtime_branch(outer);
        Stmt::Switch {
            selector,
            cases,
            covered,
            default,
            at,
        }
    }

    /// The switches the return at the end of a case's `body` waits for:
    /// none where it has returned, and `None` where it does not return.
    fn case_tail(&self, body: &[Stmt]) -> Option<Vec<Location>> {
        if self.flow.returned() {
            return Some(Vec::new());
        }
        self.returning_statement(body.last()).map(<[_]>::to_vec)
    }

    /// CTRL-6: how many values of `ty`, a `bool` or an enum, the labels in
    /// `seen` do not name. `None` for a type labels cannot cover.
    fn values_left_out(&self, ty: &Type, seen: &[(ConstantValue, Location)]) -> Option<usize> {
        if *ty == Type::Scalar(Scalar::Bool) {
            let (taken_true, taken_false) = bool_sides(seen);
            return Some(usize::from(!taken_true) + usize::from(!taken_false));
        }
        let covered = seen
            .iter()
            .filter(|(label, _)| matches!(label, ConstantValue::Member(_)))
            .count();
        (self.enum_members(ty)).map(|members| members.saturating_sub(covered))
    }

    /// CTRL-12, CTRL-15, GEN-7a D1: even with a default, explicit labels
    /// must agree on one selector type. A label whose type an instance
    /// selects cannot decide it here. On a conflict, no single type is
    /// available for counting the remaining values (ERR-9).
    fn explicit_label_type<'b>(
        &mut self,
        cases: &'b [hir::Case],
        implied: &[bool],
    ) -> Option<&'b Type> {
        let mut explicit = None;
        for (case, implied) in cases.iter().zip(implied) {
            let label = &case.label;
            if *implied
                || !(matches!(
                    label.ty,
                    Type::Scalar(Scalar::Bool | Scalar::I64 | Scalar::Str)
                ) || self.enum_members(&label.ty).is_some())
                || self.provisional_type(label, 0).is_some()
            {
                continue;
            }
            if let Some(ty) = explicit
                && !crate::declared::agree(ty, &label.ty)
            {
                self.conforms(&label.ty, ty, label.at, "the first explicit label");
                return None;
            }
            explicit = Some(&label.ty);
        }
        explicit
    }

    /// CTRL-6, GEN-7: whether an instance that settles the type of the
    /// selector can still prove that the `cases` leave no value out.
    /// Only a generic declaration body can be specialized; `any` never
    /// settles to a `bool` or enum, nor can `i64`/`str` labels cover one.
    /// An explicit label says the type, and too few labels
    /// cover it in no instance (GEN-7a). An implied one, `.buy`, says only
    /// the type the selector has here, which may be provisional (TYPE-7).
    fn switch_waits_for_instance(
        &self,
        cases: &[hir::Case],
        explicit: Option<&Type>,
        seen: &[(ConstantValue, Location)],
    ) -> bool {
        let coverable = |case: &hir::Case| {
            !matches!(
                case.value,
                Some(Label::Int(_) | Label::Str(_) | Label::Float(_))
            ) && !matches!(case.label.ty, Type::Scalar(Scalar::I64 | Scalar::Str))
        };
        // An implied member is counted once: among those `seen` names.
        let named = |case: &hir::Case| {
            (seen.iter()).any(|(label, at)| {
                *at == case.label.at && matches!(label, ConstantValue::Member(_))
            })
        };
        let settled = (cases.iter())
            .filter(|case| {
                case.label.ty == Type::Unknown && !named(case) || settled_by_instance(case)
            })
            .count();
        !self.env.signature.generics.is_empty()
            && self.env.instance().is_empty()
            && cases.iter().all(coverable)
            && explicit
                .and_then(|ty| self.values_left_out(ty, seen))
                .is_none_or(|left_out| settled >= left_out)
    }

    /// The switches the return of a body that ends in `tail` waits for:
    /// the proof goes through its tail only (CTRL-14, FN-7).
    pub(super) fn returning_statement(&self, tail: Option<&Stmt>) -> Option<&[Location]> {
        match tail? {
            Stmt::Expr(value) => self.returning_expression(value),
            Stmt::Switch { at, .. } => self.flow.returning_tails().get(at).map(Vec::as_slice),
            _ => None,
        }
    }

    fn returning_expression(&self, tail: &Expr) -> Option<&[Location]> {
        if let ExprKind::Block {
            statements, value, ..
        } = &tail.kind
        {
            match value {
                Some(value) => self.returning_expression(value),
                None => self.returning_statement(statements.last()),
            }
        } else {
            self.flow.returning_tails().get(&tail.at).map(Vec::as_slice)
        }
    }
}

/// How many passes a range of `values` has, as many as are read one by one.
fn pass_total(values: &std::ops::Range<i64>) -> usize {
    usize::try_from(values.end - values.start).unwrap_or(usize::MAX)
}

fn pass_block(statements: Vec<Stmt>, at: Location) -> Stmt {
    Stmt::Expr(Expr {
        kind: ExprKind::Block {
            statements,
            value: None,
            returns: false,
        },
        ty: Type::Unknown,
        at,
        category: ValueCategory::Value,
        widened: false,
    })
}

/// The names introduced by an iteration.
#[ext(StatementSource)]
impl SourceUse {
    /// CTRL-15: the names introduced by this iteration.
    pub(super) fn iteration_names(&self) -> Vec<TokenSite> {
        let Term::Iterate { binders, .. } = self.term() else {
            return Vec::new();
        };
        binders.iter().filter_map(|b| b.name.clone()).collect()
    }
}

/// CTRL-6: a later switch label repeats the first label's resolved value.
pub(super) fn duplicate_switch_label(label: Location, first: Location) -> Diagnostic {
    error(
        Category::Type,
        codes::SWITCH_DUPLICATE_LABEL,
        label,
        "this label has the value of an earlier one".to_string(),
        "CTRL-6",
    )
    .with_related(first, "first here")
}

fn enum_members(program: &Program, ty: &Type) -> Option<usize> {
    let Type::Named {
        module,
        declaration,
        ..
    } = ty
    else {
        return None;
    };
    match program.modules[*module].details.get(*declaration) {
        Some(Detail::Enum(read)) => Some(read.members.len()),
        _ => None,
    }
}

/// GEN-7 I8: in a declaration, each label settled by an instance must
/// take a distinct remaining value for that instance to be valid.
fn covers_remaining(cases: &[hir::Case], left: usize) -> bool {
    cases
        .iter()
        .filter(|case| settled_by_instance(case))
        .count()
        >= left
}

/// CTRL-6: do the labels alone cover the selector? A placed graph must
/// prove coverage from its resolved values. A declaration may also use
/// the distinctness required of every valid instance (GEN-7 I8).
pub(crate) fn covers_every_value(
    program: &Program,
    selector: &Expr,
    cases: &[hir::Case],
    declared: bool,
) -> bool {
    // CTRL-6: a default-only switch has no covering labels.
    if cases.is_empty() {
        return false;
    }
    let boolean = selector.ty == Type::Scalar(Scalar::Bool);
    let size = if boolean {
        2
    } else if let Some(members) = enum_members(program, &selector.ty) {
        members
    } else {
        return false;
    };
    let mut covered = HashSet::new();
    let mut pending = 0;
    for case in cases {
        // A configured label can already have a value even if a skipped
        // operand names a parameter. Only unresolved cases can add to it.
        match case.resolved_label(program, declared) {
            Some(Label::Bool(side)) if boolean => {
                covered.insert(usize::from(side));
            }
            Some(Label::Member(member))
                if !boolean && case.label.ty == selector.ty && member < size =>
            {
                covered.insert(member);
            }
            None if declared && settled_by_instance(case) => pending += 1,
            _ => {}
        }
    }
    covered.len() + pending >= size
}

/// CTRL-6: the label roots in an owner's switches.
pub(super) fn switch_labels(owner: &crate::body::OwnerBody) -> impl Iterator<Item = Use> + '_ {
    owner
        .terms
        .iter()
        .flat_map(|term| match term {
            Term::Select { arms, .. } => arms.as_slice(),
            _ => &[],
        })
        .filter_map(|arm| match arm.test {
            Match::Label(label) => Some(label),
            _ => None,
        })
}

/// CTRL-6, GEN-5, EXPR-13: configured symbols reachable through input edges,
/// with the number of operands before configuration.
pub(super) fn configured_symbols(
    owner: &crate::body::OwnerBody,
    roots: impl IntoIterator<Item = Use>,
) -> impl Iterator<Item = (&'static str, usize)> + '_ {
    use crate::body::terms::{CoreName, Role};

    crate::body::walk::reached(owner, roots)
        .into_iter()
        .filter_map(|reached| {
            let Term::Apply {
                head: Head::Identity(symbol),
                inputs,
            } = owner.term(reached.term)
            else {
                return None;
            };
            let operands = match symbol {
                CoreName::Binary(_) => 2,
                CoreName::Unary(_) => 1,
                _ => return None,
            };
            inputs
                .iter()
                .any(|input| matches!(input.role, Role::Configuration(_)))
                .then_some((symbol.identity(), operands))
        })
}

/// CTRL-6, TYPE-5, UNIT-8: typing a default can itself check a switch
/// label with a fresh reader. Leave nested speculative reads to the
/// ordinary defaults pass and its cycle check. Once typing returns, the
/// original reader follows further defaults with its own dependency stack.
fn early_label_default(
    program: &Program,
    field: crate::types::FieldRef,
    ty: &Type,
) -> Option<crate::hir::DefaultExpr> {
    use super::operator_defaults::FieldDefaultReads;
    use std::cell::RefCell;

    thread_local! {
        static SPECIALIZING: RefCell<()> = const { RefCell::new(()) };
    }
    SPECIALIZING.with(|active| {
        // The borrow spans specialization and is released even on unwinding.
        let _guard = active.try_borrow_mut().ok()?;
        program.read_field_default(field, &[], None, ty, &mut Diagnostics::new())
    })
}

/// EXPR-13, CTRL-6: convert the selected implementation's result just
/// like a literal or enum member supplied by placement.
fn configured_label(
    program: &Program,
    label: &Expr,
    instance: &[(Location, Argument)],
) -> Option<ConstantValue> {
    let result =
        crate::known_constants::configured_label(program, label, instance, early_label_default)?;
    placed_label_constant(program, &result, 0, &mut HashMap::new())
}

/// The label of a case.
#[ext(CaseLabels)]
impl hir::Case {
    /// CTRL-6, GEN-13: matching, coverage and duplicate checks use one
    /// value. Configured calls can be inside a named constant even at declaration.
    pub(crate) fn resolved_label(&self, program: &Program, declared: bool) -> Option<Label> {
        if let Some(value) = &self.value {
            return Some(value.clone());
        }
        if !declared && let Some(value) = placed_label_value(program, &self.label) {
            return Some(value);
        }
        configured_label(program, &self.label, &[])
            .and_then(|constant| children::label(program, &constant, &self.label.ty))
    }
}

/// CTRL-6 in an instance: every `switch` of the placed body is judged
/// by its labels' resolved values. The generic pass could not judge a
/// label that names a generic value parameter (CTRL-12), itself or in
/// a constant expression of it (GEN-8); the instance gives it the
/// value the call passes (GEN-13), and two labels of one value reject
/// at the repeated label, as two the generic pass judges reject there.
pub(crate) fn check_instance_switch_labels(
    program: &Program,
    body: &hir::Body,
    diagnostics: &mut Diagnostics,
) {
    hir::walk_statement_nodes(&body.statements, &mut |node| {
        let hir::Node::Statement(Stmt::Switch { cases, .. }) = node else {
            return;
        };
        let mut seen: Vec<(hir::LabelValue, Location)> = Vec::new();
        for case in cases {
            // The value the generic pass resolved the label to, or, for
            // one it could not, the value the placed label expression
            // comes to in this instance, read as the constant reader
            // reads one.
            let Some(value) = case.resolved_label(program, false) else {
                continue;
            };
            match seen.iter().find(|(other, _)| *other == value) {
                Some((_, first)) => {
                    let report = duplicate_switch_label(case.label.at, *first);
                    if !diagnostics.as_slice().contains(&report) {
                        diagnostics.emit(report);
                    }
                }
                None => seen.push((value, case.label.at)),
            }
        }
    });
}

/// CTRL-6 in an instance: populate each `switch` case label whose value
/// was unresolved in the generic pass and became concrete after placement
/// (GEN-13), so instance return-coverage checks and lowering both see it.
pub(crate) fn resolve_placed_switch_labels(program: &Program, body: &mut hir::Body) {
    hir::walk_statement_nodes_mut(&mut body.statements, &mut |node| {
        let hir::NodeMut::Statement(Stmt::Switch {
            selector,
            cases,
            covered,
            ..
        }) = node
        else {
            return;
        };
        for case in cases.iter_mut() {
            if case.value.is_none() {
                case.value = case.resolved_label(program, false);
            }
        }
        *covered = covers_every_value(program, selector, cases, false);
    });
}

/// The value of a label expression the instance's placement gave its
/// value (GEN-13): the constant the placed expression comes to, read
/// as the constant reader reads one (GEN-8): a literal, an enum
/// member, a module constant by its value (UNIT-13), or a constant
/// expression of those, which the reader's combiners fold. `None` for
/// one the instance still does not resolve, which stays unjudged
/// (CTRL-6, "compared by resolved value").
fn placed_label_value(program: &Program, label: &Expr) -> Option<hir::LabelValue> {
    placed_label_constant(program, label, 0, &mut HashMap::new())
        .and_then(|constant| children::label(program, &constant, &label.ty))
}

/// How many module constants one placed label's value is followed
/// through before it is left unjudged. The reader follows a chain of
/// constants however long, each read once, and reports a cycle as
/// `constant.cycle`; one past this many links in one label is not
/// read again here.
const LABEL_CONSTANT_LINKS: usize = 256;

/// The constant a placed label expression comes to (GEN-8): a literal,
/// an enum member, a module constant by its value (UNIT-13), or a
/// constant expression of those, an operation among them the reader's
/// combiners fold. `links` is how many module constants the value has
/// been followed through. `None` for one that is still not valued, a
/// constant a `const fn` computes among them (#240).
fn placed_label_constant(
    program: &Program,
    label: &Expr,
    links: usize,
    known: &mut HashMap<(usize, usize), Option<ConstantValue>>,
) -> Option<ConstantValue> {
    if links > LABEL_CONSTANT_LINKS {
        return None;
    }
    match &label.kind {
        ExprKind::Literal(hir::Value::Int(value)) => Some(ConstantValue::Int(*value)),
        ExprKind::Literal(hir::Value::Bool(value)) => Some(ConstantValue::Bool(*value)),
        ExprKind::Literal(hir::Value::Str(value)) => Some(ConstantValue::Str(value.clone())),
        ExprKind::Literal(hir::Value::Float(value)) => Some(ConstantValue::Float(*value)),
        ExprKind::EnumMember {
            module,
            declaration,
            member,
        } => {
            let Detail::Enum(read) = program.modules.get(*module)?.details.get(*declaration)?
            else {
                return None;
            };
            Some(ConstantValue::Member(MemberOf {
                of: None,
                name: read.members.get(*member)?.name.clone(),
            }))
        }
        // UNIT-13: a constant of a module has its one value wherever
        // it is read, here the one the module records for it.
        ExprKind::Constant {
            module,
            declaration,
        } => {
            let id = (*module, *declaration);
            if let Some(value) = known.get(&id) {
                return value.clone();
            }
            let value = &program
                .modules
                .get(*module)?
                .constants
                .get(*declaration)?
                .as_ref()?
                .value;
            // UNIT-13: mark an active read to break cycles, then reuse
            // its answer on every path through this label's constants.
            known.insert(id, None);
            let read = placed_label_constant(program, value, links + 1, known);
            known.insert(id, read.clone());
            read
        }
        // A symbol the instance placed among the constants; the
        // reader's own combiners fold it where the operands are valued
        // (NUM-1, NUM-3, OPS-1).
        _ if crate::known_constants::builtin_operation(program, label) => {
            if let Some((operator, left, right)) = label.kind.binary() {
                let left = placed_label_constant(program, left, links, known)?;
                let right = placed_label_constant(program, right, links, known)?;
                Some(crate::constant::combined(operator, &left, &right))
            } else {
                let (operator, operand) = label.kind.unary()?;
                let operand = placed_label_constant(program, operand, links, known)?;
                Some(crate::constant::negated_or_not(operator, &operand))
            }
        }
        _ => None,
    }
}

/// CTRL-6: which sides of a `bool` selector the cases of a `switch`
/// name, from the constants its labels read to. Both true of a `bool`
/// selector only: a label of any other type's selector is no `bool`
/// constant.
fn bool_sides(seen: &[(ConstantValue, Location)]) -> (bool, bool) {
    seen.iter().fold(
        (false, false),
        |(taken_true, taken_false), (constant, _)| {
            (
                taken_true || matches!(constant, ConstantValue::Bool(true)),
                taken_false || matches!(constant, ConstantValue::Bool(false)),
            )
        },
    )
}

/// CTRL-12, GEN-8: whether an instance gives the label of `case` its value:
/// it names a generic value parameter, itself or in a constant expression,
/// or asks for a type that names a generic parameter or that each instance
/// selects, `type(input) == type(0)` (TYPE-18). A constant whose value is
/// not worked out names none (UNIT-13), and is no better known in an
/// instance (GEN-7a).
fn settled_by_instance(case: &hir::Case) -> bool {
    let mut names = false;
    case.label.walk(&mut |part| {
        names |= match &part.kind {
            ExprKind::GenericValue { .. } => true,
            ExprKind::Literal(hir::Value::Type(ty)) => {
                mentions_any(ty)
                    || type_has_instance_query(ty)
                    || ty.any_part(&|part| matches!(part, Type::Unknown), &|_| false)
            }
            _ => false,
        };
    });
    names && case.value.is_none()
}

/// CTRL-12, CTRL-15: the switch cannot select on this type.
pub(super) fn selector_type_error(ty: &Type, at: Location, rule: &'static str) -> Diagnostic {
    error(
        Category::Type,
        codes::TYPE_MISMATCH,
        at,
        format!("this is `{ty}`, and a `switch` selects on a `bool`, `i64`, `str` or enum value"),
        rule,
    )
}
