//! Control flow in a value function, a hook and a graph: blocks, `if`,
//! `while`, `for` and `switch`, and what is assigned on each path
//! (CTRL-5, CTRL-10 to CTRL-15). Part of the typing pass ([`super`]).

use super::SourceUse;
use crate::body::{
    Slot, Term, TokenSite, Use,
    terms::{Head, Match, Operand, Predicate, Primitive},
};
use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location};

use super::expressions::ExpressionFit;
use super::fit::{is_integer_literal, not_null, nullable, open};
use super::held::held_type;
use super::modes::CapturePlace;
use super::operands::takes_its_type;

use super::operands::ungrouped;
use super::{BOOL, Fact, Typer};
use crate::constant::Fault;
use crate::declared::agree;
use crate::hir::{
    self, Callee, Expr, ExprKind, FIELD_LOOP_LOCAL_PREFIX, IfInference, Local, LocalId, Stmt,
    ValueCategory,
};
use crate::program::{LocalKind, Program};
use crate::types::{Argument, Constant, ConstantValue, Detail, MemberOf, NamedKind, Scalar, Type};
use crate::{codes, error};

/// CTRL-13: a graph's no-else `if` has its branch's type where it is a
/// connection and a nullable branch type where it is an ordinary value.
/// A deferred category leaves the type open until instance selection.
pub(super) fn no_else_type(ty: Type, condition: ValueCategory, branch: ValueCategory) -> Type {
    use ValueCategory::{Connection, Unsettled, Value};
    match (condition, branch) {
        (Connection, _) | (_, Connection) => ty,
        (Value, Value) => nullable(ty),
        (Unsettled, _) | (_, Unsettled) => Type::Unknown,
    }
}

/// CTRL-15 and FN-3: a graph tests its `while` condition when it is
/// built, so the condition cannot be a connection.
pub(super) fn while_connection(condition: &Expr, category: ValueCategory) -> Option<Diagnostic> {
    (category == ValueCategory::Connection).then(|| {
        error(
            Category::Phase,
            codes::CONNECTION_AS_CONSTANT,
            condition.at,
            "the condition of a `while` is tested while the graph is built, and this is \
             a connection"
                .to_string(),
            "FN-3",
        )
    })
}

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

/// The number of iterations of a fixed-size list (EXPR-17).
pub(super) fn fixed_list_extent(ty: &Type) -> Option<&Constant> {
    let Type::List {
        size: Some(size), ..
    } = ty
    else {
        return None;
    };
    (!matches!(size.value, ConstantValue::Unbounded)).then_some(size)
}

/// EXPR-17: a graph instance may recover a fixed list type, or use
/// the count proved by the constant reader. A connection can only use
/// its type. An arbitrary sequence's written length is no such proof.
pub(super) fn composed_extent<'a>(
    ty: &'a Type,
    over: ValueCategory,
    collection_size: Option<&'a Constant>,
) -> Option<&'a Constant> {
    fixed_list_extent(ty)
        .filter(|extent| crate::constant::worked_out(&extent.value))
        .or_else(|| collection_size.filter(|_| over == ValueCategory::Value))
}

/// EXPR-17: "Any other ordinary iterable has a count known only when the
/// graph is built, a `const` parameter of `list<T>`, `set<T>`, or
/// `dict<K, V>` and a call of a value function that gives one among them".
/// A constant (UNIT-13) or a generic value parameter is a compile-time
/// constant (GEN-8c): a count the constant reader cannot prove for one
/// stays `list.size`. A range is not among those listed and keeps it too.
/// A connection whose members change rejects before it is counted
/// ([`changing_sequence`]). A nullable or result iterable is read as the
/// collection it gives (ERR-12, ERR-15).
pub(super) fn counted_when_built(sequence: &Expr, over: ValueCategory) -> bool {
    over == ValueCategory::Value
        && iterates(super::forms::received_type(&sequence.ty, iterates))
        && !matches!(
            sequence.kind,
            ExprKind::Range { .. } | ExprKind::Constant { .. } | ExprKind::GenericValue { .. }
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
    let ty = super::forms::received_type(&sequence.ty, iterates);
    over == ValueCategory::Connection
        && (matches!(ty, Type::Tuple(_)) || iterates(ty) && fixed_list_extent(ty).is_none())
}

/// The report of a [`changing_sequence`], at the sequence. The catalogue
/// row is proposed.
pub(super) fn changing_sequence_error(sequence: &Expr) -> Diagnostic {
    let ty = super::forms::received_type(&sequence.ty, iterates);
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

/// What a loop binds, by what it loops over (CTRL-15).
///
/// "`for item in items` over an ordinary list, set, or dictionary
/// composes its body once for each element, with ordinary values bound
/// ... Over a connection of `list<T, N>` it composes its body `N` times,
/// `item` a connection of `T`". A connection whose members change, or of
/// a tuple, has rejected ([`changing_sequence`]): its names stay unsettled,
/// so that the body adds no report.
pub(super) fn bound_by_loop(over: ValueCategory, ty: &Type, names: usize) -> Vec<ValueCategory> {
    use ValueCategory::{Connection, Unsettled, Value};
    let bound = match over {
        Connection if fixed_list_extent(ty).is_some() => Connection,
        Connection if iterates(ty) || matches!(ty, Type::Tuple(_)) => Unsettled,
        // What is looped over is not settled: neither is what is bound.
        Unsettled => Unsettled,
        _ => Value,
    };
    vec![bound; names]
}

/// CTRL-12 and CTRL-15: a `for` reads these collection types.
pub(super) fn iterates(ty: &Type) -> bool {
    matches!(ty, Type::List { .. } | Type::Set(_) | Type::Dict { .. })
}

/// The types of the loop bindings in order, for the supported shape.
pub(super) fn iteration_types(ty: &Type, names: usize) -> Option<Vec<&Type>> {
    match (ty, names) {
        (Type::List { element, .. } | Type::Set(element), 1) => Some(vec![element]),
        (Type::Dict { key, value }, 2) => Some(vec![key, value]),
        _ => None,
    }
}

/// How a flow expression's result is used.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ValueUse {
    /// A statement or the tail of a function with no result (FN-7).
    Discarded,
    Required,
    /// The inferred tail of a callback can give no result (FN-17).
    Inferred,
}

impl ValueUse {
    pub(super) fn is_used(self) -> bool {
        self != Self::Discarded
    }
}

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

    /// CTRL-16: carry the selected occurrence through nested conditionals.
    pub(super) fn flow_with_fit(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        value_use: ValueUse,
        fit: ExpressionFit,
    ) -> (Expr, Outcome, Use) {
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
                    typer.modes.holding_capture
                } else {
                    Some(CapturePlace::Call(node.at()))
                };
                let (value, source) = typer.with_position(
                    |modes| &mut modes.holding_capture,
                    holding,
                    |typer| typer.expression_with_fit(node, expected, value_use, fit),
                );
                let outcome = if value_use == ValueUse::Inferred
                    && value.ty == Type::Unknown
                    && let ExprKind::Call { callee, .. } = &value.kind
                    && typer.call_has_no_result(callee)
                {
                    Outcome::Nothing
                } else {
                    Outcome::Value(value.ty.clone())
                };
                (value, outcome, source)
            }
        };
        let (value, outcome, source) = if valued {
            self.with_position(|modes| &mut modes.valued, self.modes.valued + 1, read)
        } else {
            read(self)
        };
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
        // ERR-12: what a null test proves inside the block holds to its
        // end.
        let frame = self.flow.present.len();
        let (expression, outcome) = self.block_read(node, expected, value_use, at, fit);
        self.flow.present.truncate(frame);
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
            Some(last) if self.flow.returned => {
                let (value, _) = self.flow(&last, Some(&Type::Unknown), ValueUse::Discarded);
                (Some(Box::new(value)), Outcome::Returns)
            }
            Some(last) => {
                let (value, outcome, _) = self.flow_with_fit(&last, expected, value_use, fit);
                match (outcome, expected) {
                    (Outcome::Value(_), Some(expected)) if !open(expected) => {
                        let reported = self.results.diagnostics.len();
                        // A branch of a graph's `if` or `switch` gives
                        // its connection across a reference as the
                        // place it stands in does (TIME-10).
                        let pattern_type = fit.input_type(&value, expected);
                        let value = self.fit_input(
                            value,
                            pattern_type.as_ref().unwrap_or(expected),
                            "the value of this block",
                        );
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
        let outcome = if self.flow.returned {
            Outcome::Returns
        } else {
            outcome
        };
        let ty = match &outcome {
            Outcome::Value(ty) => ty.clone(),
            Outcome::Nothing | Outcome::Returns | Outcome::Null => Type::Unknown,
        };
        let kind = ExprKind::Block { statements, value };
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
        if !open(&value.ty) && value.ty != BOOL {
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

    /// The rule that says what an `if` is where this one stands:
    /// CTRL-13 in a graph, CTRL-10 in a value function and a hook.
    fn conditional_rule(&self) -> &'static str {
        if self.modes.graph {
            "CTRL-13"
        } else {
            "CTRL-10"
        }
    }

    /// The rule that says what a loop and a `switch` are where this one
    /// stands: CTRL-15 in a graph, CTRL-12 in a value function and a
    /// hook.
    fn loop_rule(&self) -> &'static str {
        if self.modes.graph {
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
        self.flow.assigned = restored(before, self.flow.locals.len(), true);
        self.flow.returned = before_returned;
        // ERR-12: what the condition proves holds in the branch, and no
        // further.
        let frame = self.flow.present.len();
        self.flow.present.extend_from_slice(proved);
        let (value, outcome, _) = self.flow_with_fit(node, expected, value_use, fit);
        self.flow.present.truncate(frame);
        Branch {
            value,
            outcome,
            assigned: self.flow.assigned.clone(),
            returned: self.flow.returned,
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
            self.flow.unsure = true;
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
        let guard = ungrouped(condition.clone());
        let mut checked_condition = None;
        let selected = if self.modes.lexical_default_dependencies {
            None
        } else if guard.predicate() == Some(Predicate::Membership) {
            let (kind, _) = self.pack_key_membership(&guard);
            match kind {
                ExprKind::Literal(hir::Value::Bool(selected)) => Some(selected),
                kind => {
                    // An unresolved guard leaves both alternatives to its instance.
                    let branches = (&then, otherwise.as_ref());
                    return self.instance_branches(kind, branches, expected, value_use, node);
                }
            }
        } else if self.instance_field_condition(&guard) {
            // CTRL-16: "such an `if` ... has its branch selected and
            // checked in each instance where its loop ... names one".
            let branches = (&then, otherwise.as_ref());
            return self.instance_branches(ExprKind::Unread, branches, expected, value_use, node);
        } else {
            // TYPE-18, CTRL-16: a pass's guard holding a `type(...)` query is
            // checked in the pass's lexical scope before it is folded: the
            // constant reader can answer the query without reading its
            // operand's calls, whose checks, as a bare `eq_` callback's
            // parts, the guard still makes (OPS-2, FN-17, #1788). The
            // operand is typed, not evaluated.
            if !self.flow.field_passes.is_empty() && holds_type_query(&condition) {
                checked_condition = Some(self.condition(&condition));
            }
            self.active_field_condition(&condition)
                .or_else(|| self.active_pack_condition(&condition))
                .or_else(|| {
                    if self.flow.field_passes.is_empty() || checked_condition.is_some() {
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
                })
        };
        if let Some(selected) = selected {
            // CTRL-16: a constant condition in a concrete pass
            // checks only the selected branch.
            if let Some(branch) = if selected { Some(then) } else { otherwise } {
                self.report_pack_branch(&branch);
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
        let condition = checked_condition.unwrap_or_else(|| self.condition(&condition));
        // CTRL-1: "A wiring-time condition chooses which branch to
        // compose. A temporal condition in composition selects a child
        // graph at runtime."
        let selects = if self.modes.graph {
            self.category(&condition)
        } else {
            ValueCategory::Value
        };
        // A branch selected at runtime: a `var` before it is declared
        // outside (CTRL-14). The nearest such `if` says which are: one
        // inside another has its own, and a `var` of the outer branch
        // is declared before the inner.
        let outer = self.flow.temporal;
        if selects == ValueCategory::Connection {
            self.flow.temporal = Some(self.flow.locals.len());
        }
        // ERR-12: the bindings the condition proves are not null, where
        // it holds and where it does not.
        let (when_true, when_false) = self.null_tests(&condition);
        let before = self.flow.assigned.clone();
        let before_returned = self.flow.returned;
        let (in_then, in_else) = (
            (before.as_slice(), before_returned, when_true.as_slice()),
            (before.as_slice(), before_returned, when_false.as_slice()),
        );
        // The place says what a branch's value is, when it says. With
        // nothing said, a branch that is `null` or `.member` takes its
        // type from the other branch, which is then read first.
        let told = expected.is_some_and(|expected| !open(expected));
        let from_other = |first: &Outcome, second: &SourceUse| match first {
            // TYPE-14: a null beside an `any` is an `any?`'s.
            Outcome::Value(ty) if *ty != Type::Unknown && branch_is_null(second) => {
                Some(nullable(ty.clone()))
            }
            Outcome::Value(ty) if !open(ty) => Some(ty.clone()),
            _ => None,
        };
        let by_place = |branch: &SourceUse| branch_takes_its_type(branch);
        let (mut then, mut other) = match &otherwise {
            None => (self.branch(&then, expected, value_use, in_then, fit), None),
            Some(otherwise) if !told && by_place(&then) && !by_place(otherwise) => {
                let other = self.branch(otherwise, expected, value_use, in_else, fit);
                let hint = from_other(&other.outcome, &then);
                let then = self.branch(&then, hint.as_ref().or(expected), value_use, in_then, fit);
                (then, Some(other))
            }
            Some(otherwise) => {
                let then = self.branch(&then, expected, value_use, in_then, fit);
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
        self.flow.temporal = outer;
        // ERR-12: "including after a terminating null branch". Where
        // one branch returns, what follows the `if` is reached only
        // through the other, and what that one's side of the condition
        // proves holds to the end of the block the `if` stands in.
        let else_returned = other
            .as_ref()
            .map_or(before_returned, |other| other.returned);
        if then.returned && !else_returned {
            self.flow.present.extend_from_slice(&when_false);
        } else if else_returned && !then.returned && other.is_some() {
            self.flow.present.extend_from_slice(&when_true);
        }

        // What is assigned after: by every branch that does not return.
        let count = self.flow.locals.len();
        match &other {
            Some(other) => {
                self.flow.assigned = joined(
                    (&then.assigned, then.returned),
                    (&other.assigned, other.returned),
                    count,
                );
                self.flow.returned = then.returned && other.returned;
            }
            None => {
                self.flow.assigned = joined(
                    (&then.assigned, then.returned),
                    (&before, before_returned),
                    count,
                );
                self.flow.returned = then.returned && before_returned;
            }
        }

        // CTRL-14: a final conditional can supply a continuation only
        // through both arms. Reuse each arm's ordinary flow result;
        // any arm still waiting for a switch must prove its coverage.
        if self.modes.graph {
            self.flow.returning_tails.remove(&at);
            if !self.flow.returned
                && let Some(other) = &other
            {
                let covered = |branch: &Branch| {
                    if branch.returned {
                        Some(&[][..])
                    } else {
                        self.returning_expression(&branch.value)
                    }
                };
                if let (Some(then), Some(other)) = (covered(&then), covered(other)) {
                    let switches = then.iter().chain(other).copied().collect();
                    self.flow.returning_tails.insert(at, switches);
                }
            }
        }

        let outcome = match (
            then.outcome.clone(),
            other.as_ref().map(|other| other.outcome.clone()),
        ) {
            (Outcome::Returns, Some(Outcome::Returns)) => Outcome::Returns,
            (Outcome::Returns, Some(outcome)) | (outcome, Some(Outcome::Returns)) => outcome,
            (Outcome::Value(_), Some(Outcome::Value(_))) => {
                let ty = match (expected, &mut other) {
                    (Some(expected), _) if told => expected.clone(),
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
            (Outcome::Value(ty), None) if self.modes.graph => {
                Outcome::Value(no_else_type(ty, selects, self.category(&then.value)))
            }
            // "With no `else` it is as if its `else` were null: its
            // value is a `T?`".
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
                widen_tail(&mut then.value, &ty);
            }
            if let Some(other) = &mut other
                && matches!(other.outcome, Outcome::Value(_))
            {
                widen_tail(&mut other.value, &ty);
            }
        }
        // CTRL-10: record the surviving branch from the same outcomes
        // that decide the source's type. A dead tail is no branch value.
        let inference = match (
            value_use.is_used(),
            &then.outcome,
            other.as_ref().map(|other| &other.outcome),
        ) {
            (true, Outcome::Value(_), Some(Outcome::Value(_))) if !told => IfInference::Both,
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
                at,
                category: ValueCategory::Unsettled,
                widened: false,
            },
            outcome,
            node.used,
        )
    }

    /// The one type the values of two branches have, with nothing
    /// expected of them: the type of both; the wider of a `T` and a
    /// `T?`; an `f64` for an integer literal and an `f64`, the literal
    /// widened (EXPR-5). Two types are reported at the second branch.
    pub(super) fn one_type(&mut self, then: &mut Expr, other: &mut Expr) -> Type {
        let (first, second) = (then.ty.clone(), other.ty.clone());
        // TYPE-14: `any?` is the wider of `any` and `any?`, though what
        // else an `any` is beside is open (TYPE-8).
        let any = Type::Scalar(Scalar::Any);
        if first == any && second == nullable(any.clone()) {
            widen_tail(then, &second);
            return second;
        }
        if second == any && first == nullable(any) {
            widen_tail(other, &first);
            return first;
        }
        if open(&first) || open(&second) {
            return Type::Unknown;
        }
        if agree(&first, &second) || self.admits(&first, &second) {
            widen_tail(other, &first);
            return first;
        }
        if self.admits(&second, &first) {
            widen_tail(then, &second);
            return second;
        }
        let float = Type::Scalar(Scalar::F64);
        if second == float
            && let Some(widened) = widened_block(then)
        {
            *then = widened;
            return float;
        }
        if first == float
            && let Some(widened) = widened_block(other)
        {
            *other = widened;
            return float;
        }
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::TYPE_MISMATCH,
            other.at,
            format!("this branch is `{second}`, and the other is `{first}`"),
            self.conditional_rule(),
        ));
        first
    }

    /// The body of a loop. CTRL-11: a `var` is "never [assigned] by a
    /// loop's body, which may run no times"; nor does a `return` in it
    /// end every path.
    pub(super) fn loop_body(&mut self, block: Option<&SourceUse>) -> Vec<Stmt> {
        let before = self.flow.assigned.clone();
        let before_returned = self.flow.returned;
        // ERR-12: a body may run no times, so what a null test proves
        // inside it is proved of nothing after the loop.
        let frame = self.flow.present.len();
        let statements =
            block.map_or_else(Vec::new, |block| self.read_statements(block.statements()));
        self.flow.present.truncate(frame);
        self.flow.assigned = restored(&before, self.flow.locals.len(), true);
        self.flow.returned = before_returned;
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
            None if self.modes.generating && self.env.anonymous.is_none() => None,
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
                        if self.modes.graph {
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
        if self.modes.graph
            && let Some(condition) = &condition
            && let Some(report) = while_connection(condition, self.category(condition))
        {
            self.results.diagnostics.emit(report);
        }
        // ERR-12: the body is reached only where the condition holds,
        // so what it proves is not null is not null there.
        let frame = self.flow.present.len();
        if let Some(condition) = &condition {
            let (when_true, _) = self.null_tests(condition);
            self.flow.present.extend(when_true);
        }
        let body = self.loop_body(node.iteration_body().as_ref());
        self.flow.present.truncate(frame);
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
        let Some(sequence) = node.iteration_domain().filter(|domain| !domain.block()) else {
            return self.unread(node);
        };
        // GEN-17: use the resolver's classification of the loop domain.
        if self.env.program.is_pack_key_loop(node.owner, node.used) {
            return self.pack_key_loop(node, &ungrouped(sequence));
        }
        let names = node.iteration_names();
        let sequence = self.loop_iterable(&sequence);
        if !self.modes.graph
            && matches!(names.len(), 1 | 2)
            && let Type::Named {
                module,
                declaration,
                kind: NamedKind::Struct,
                ..
            } = &sequence.ty
            && let Some(Detail::Struct(layout)) =
                self.env.program.modules[*module].details.get(*declaration)
        {
            return self.field_loop(node, sequence, &names, &layout.members);
        }
        // CTRL-12, GEN-7: check a category-bound loop without assuming any
        // field type. The instance reads this syntax with its nominal layout.
        let mut field_item = None;
        let generic_fields = !self.modes.graph
            && matches!(names.len(), 1 | 2)
            && matches!(
                sequence.ty,
                Type::Parameter { .. } | Type::PackMember { .. }
            )
            && super::requirements::category_holds(
                self.env.program,
                &sequence.ty,
                super::requirements::Categories::ANY_STRUCT,
            ) == Some(true);
        let types = if generic_fields {
            self.results.defer_field_loop();
            let mut types = vec![Type::Scalar(Scalar::Str)];
            if let Some(value) = names.get(1) {
                let at = Location::new(self.env.file, value.span);
                types.push(Type::Parameter {
                    name: value.text.to_string(),
                    at,
                });
                field_item = Some((at, value.text.to_string(), sequence.ty.clone()));
            }
            types
        } else {
            self.loop_bindings(&sequence, names.len())
        };
        // CTRL-15: what the loop binds.
        let over = if self.modes.graph {
            self.category(&sequence)
        } else {
            ValueCategory::Value
        };
        let categories = bound_by_loop(over, &sequence.ty, names.len());
        let names: Vec<LocalId> = names
            .iter()
            .zip(types)
            .map(|(name, ty)| {
                let at = Location::new(self.env.file, name.span);
                self.declare(name.text.as_ref(), at, LocalKind::Iteration, ty, true)
            })
            .collect();
        for (local, category) in names.iter().zip(categories) {
            self.flow.locals[*local].category = category;
        }
        let range_scope = self.enter_range_bindings(&sequence, &names);
        // GEN-10: a positive `each` over the struct's field types makes
        // its operations known for the field value in the body.
        let field_items = self.flow.field_items.len();
        self.flow.field_items.extend(field_item);
        // GEN-19: the field name reads that field of another value.
        let field_names = self.flow.field_names.len();
        if generic_fields {
            let value = names
                .get(1)
                .map(|&local| self.flow.locals[local].ty.clone());
            self.flow
                .field_names
                .push((names[0], sequence.ty.clone(), value));
        }
        let body = self.loop_body(node.iteration_body().as_ref());
        self.flow.field_names.truncate(field_names);
        self.flow.field_items.truncate(field_items);
        self.flow.unrolled_range_bindings.truncate(range_scope);
        Stmt::For {
            names,
            sequence,
            body,
            at,
        }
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
        let Some(pack) = super::forwarded_packs::pack_operand(&collection).filter(|_| {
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
        for key in pack.keys.iter().cloned() {
            let Some(argument) = super::forwarded_packs::pack_key_argument(&key) else {
                continue;
            };
            // Each pass binds the key as its constant and composes the
            // body, as a computed spread's pass reads its entry (FN-19).
            let before = self.flow.bound.len();
            self.flow.bound.push((name_at, argument));
            self.flow.pack_passes.push((name.text.to_string(), key));
            passes.push(pass_block(
                self.loop_body(node.iteration_body().as_ref()),
                at,
            ));
            self.flow.pack_passes.pop();
            self.flow.bound.truncate(before);
        }
        pass_block(passes, at)
    }

    /// CTRL-12/15: visit the nominal layout, which has the parents'
    /// fields in order before the struct's own. Each pass has a typed
    /// field binding and its own lexical block.
    fn field_loop(
        &mut self,
        node: &SourceUse,
        sequence: Expr,
        names: &[TokenSite],
        members: &[crate::types::Member],
    ) -> Stmt {
        let at = node.at();
        let body = node.iteration_body();
        let held = self.flow.locals.len();
        let base = Expr {
            kind: ExprKind::Local(held),
            ty: sequence.ty.clone(),
            at: sequence.at,
            category: ValueCategory::Value,
            widened: false,
        };
        self.flow.locals.push(Local {
            name: format!("{FIELD_LOOP_LOCAL_PREFIX}{held}"),
            at: base.at,
            kind: LocalKind::Let,
            ty: base.ty.clone(),
            category: ValueCategory::Value,
        });
        self.flow.assigned.push(true);
        let mut statements = vec![Stmt::Declare {
            local: held,
            value: Some(sequence),
        }];
        let name = &names[0];
        let name_at = Location::new(self.env.file, name.span);
        let type_queries = self.type_query_locations.len();
        // A written type inside the loop may differ in every pass.
        // Each HIR binding keeps its own type. The module's written
        // table can store only one type at a source location.
        let outer_written = self.results.resolved_written.take();
        for field in members {
            let name_ty = Type::Scalar(Scalar::Str);
            let name_local = self.declare(
                name.text.as_ref(),
                name_at,
                LocalKind::Iteration,
                name_ty.clone(),
                true,
            );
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
            if let Some(value) = names.get(1) {
                let value_at = Location::new(self.env.file, value.span);
                let (kind, ty) = self.member_value(base.clone(), &field.name, value_at, false);
                let local = self.declare(
                    &value.text,
                    value_at,
                    LocalKind::Iteration,
                    ty.clone(),
                    true,
                );
                pass.push(Stmt::Declare {
                    local,
                    value: Some(Expr {
                        kind,
                        ty,
                        at: value_at,
                        category: ValueCategory::Value,
                        widened: false,
                    }),
                });
            }
            self.flow.field_passes.push((
                name_at,
                Argument::Constant(Constant {
                    text: name.text.to_string(),
                    value: ConstantValue::Str(field.name.clone()),
                }),
            ));
            pass.extend(self.loop_body(body.as_ref()));
            self.flow.field_passes.pop();
            // TYPE-18: the next pass reads the same syntax with a
            // different field binding. Keep only the enclosing queries.
            self.restore_type_queries(type_queries);
            statements.push(pass_block(pass, at));
        }
        self.results.resolved_written = outer_written;
        pass_block(statements, at)
    }

    /// An `if` whose branch only an instance selects: neither branch is
    /// read here, and a `var` either assigns is taken as assigned, for
    /// the instance to check again with the branch it selects (CTRL-11,
    /// CTRL-16).
    fn instance_branches(
        &mut self,
        kind: ExprKind,
        (then, otherwise): (&SourceUse, Option<&SourceUse>),
        expected: Option<&Type>,
        value_use: ValueUse,
        node: &SourceUse,
    ) -> (Expr, Outcome, Use) {
        self.flow.unsure = true;
        for assignment in then
            .operations()
            .chain(otherwise.into_iter().flat_map(SourceUse::operations))
        {
            if let Some(place) = assignment.operand(Operand::Place).map(ungrouped)
                && place.is_name()
                && let Some(local) = self.source_local(&place)
            {
                self.flow.assigned[local] = true;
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

    /// CTRL-16: in a generic body, a condition that is a constant once
    /// the field loops around it have their passes. It reads the name of
    /// such a loop, no other local and no call; the instance selects its
    /// branch.
    fn instance_field_condition(&self, condition: &SourceUse) -> bool {
        if self.flow.field_names.is_empty() || !self.flow.field_passes.is_empty() {
            return false;
        }
        let mut names = false;
        for part in condition.operations() {
            match part.term() {
                _ if part.callee().is_some() || part.projection() => return false,
                _ if part.is_name() => {
                    let Some(local) = self.source_local(&part) else {
                        continue;
                    };
                    if !self
                        .flow
                        .field_names
                        .iter()
                        .any(|(name, ..)| *name == local)
                    {
                        return false;
                    }
                    names = true;
                }
                _ => {}
            }
        }
        names
    }

    /// CTRL-16: a constant branch in a struct pass is checked only where
    /// selected. An ordinary runtime condition keeps its usual typing.
    fn active_field_condition(&self, condition: &SourceUse) -> Option<bool> {
        if self.flow.field_passes.is_empty() {
            return None;
        }
        match self.source_constant(condition, Some(&BOOL)) {
            Ok(ConstantValue::Bool(value)) => Some(value),
            _ => None,
        }
    }

    /// CTRL-16: a graph range with fixed bounds gives each pass a
    /// constant name. Track it only while reading that pass's body.
    fn enter_range_bindings(&mut self, sequence: &Expr, names: &[LocalId]) -> usize {
        let scope = self.flow.unrolled_range_bindings.len();
        if self.modes.graph
            && let ExprKind::Range { lower, upper } = &sequence.kind
            && self.is_fixed(lower, &self.flow.unrolled_range_bindings)
            && self.is_fixed(upper, &self.flow.unrolled_range_bindings)
        {
            self.flow.unrolled_range_bindings.extend_from_slice(names);
        }
        scope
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
            if self.modes.graph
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
        let binding_types = self.loop_bindings(&sequence, names.len());
        let sequence_reported = self.results.diagnostics.len() != before_sequence;
        let over = if self.modes.graph {
            self.category(&sequence)
        } else {
            ValueCategory::Value
        };
        let item_categories = bound_by_loop(over, &sequence.ty, names.len());
        let bindings: Vec<LocalId> = names
            .iter()
            .zip(binding_types)
            .map(|(name, ty)| {
                let at = Location::new(self.env.file, name.span);
                self.declare(name.text.as_ref(), at, LocalKind::Iteration, ty, true)
            })
            .collect();
        for (local, category) in bindings.iter().zip(item_categories) {
            self.flow.locals[*local].category = category;
        }
        let (element, expected_size) = match not_null(expected) {
            Some(Type::List { element, size }) => (Some(&**element), size.as_ref()),
            _ => (None, None),
        };
        let fixed = expected_size.filter(|size| !matches!(size.value, ConstantValue::Unbounded));
        // It is possible to make no entries. What happens in an entry
        // cannot prove a binding assigned, present, or returned after it.
        let before = self.flow.assigned.clone();
        let returned = self.flow.returned;
        let present = self.flow.present.len();
        let range_scope = self.enter_range_bindings(&sequence, &bindings);
        let (value, _) = self.expression_with_fit(&entry, element, ValueUse::Required, fit);
        self.flow.unrolled_range_bindings.truncate(range_scope);
        let value = match element {
            Some(element) => {
                let pattern_type = fit.input_type(&value, element);
                self.fit_input(
                    value,
                    pattern_type.as_ref().unwrap_or(element),
                    "this list entry",
                )
            }
            None => value,
        };
        self.flow.present.truncate(present);
        self.flow.assigned = restored(&before, self.flow.locals.len(), true);
        self.flow.returned = returned;
        // GEN-8c: prove a constant collection once, while its lexical
        // scope is available. Keep that proof through graph settlement.
        let collection_size = if self.modes.graph
            && !sequence_reported
            && over != ValueCategory::Connection
            && fixed_list_extent(&sequence.ty).is_none()
        {
            self.ordinary_collection_extent(&sequence_node, &mut sequence)
        } else {
            None
        };
        let size = if sequence_reported {
            fixed.cloned()
        } else if let Some(size) = &collection_size {
            Some(size.clone())
        } else if self.modes.graph || fixed.is_some() {
            self.comprehension_size(&sequence_node, &sequence, fixed, over)
        } else {
            None
        };
        // EXPR-17: ordinary entries over an ordinary iterable make the
        // list they would make written out. A connection keeps the count.
        let category = (self.modes.graph && fixed.is_none())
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
            *extent = size.clone();
        }
        let ty = if pending
            || self.modes.graph && !sequence_reported && size.is_none() && open(&sequence.ty)
        {
            // The fixed list's size and the type of the binding can
            // still depend on instance selection.
            Type::Unknown
        } else {
            Type::List {
                element: Box::new(element.cloned().unwrap_or_else(|| value.ty.clone())),
                size: if category == Some(ValueCategory::Value) {
                    expected_size.cloned()
                } else {
                    size
                },
            }
        };
        (
            ExprKind::ListComprehension {
                composition: self.modes.graph,
                names: bindings,
                sequence: Box::new(sequence),
                entry: Box::new(value),
                ordinary_size: expected_size.filter(|_| pending).cloned(),
                collection_size: collection_size.map(Box::new),
            },
            ty,
        )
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
            let read = |slot| {
                // GEN-7: a forwarded body is checked again with the
                // instance's sizes, including those used in range bounds.
                self.given_constant(&node.operand(slot)?, Some(&Type::Scalar(Scalar::I64)))
                    .ok()
            };
            match (read(Operand::Lower), read(Operand::Upper)) {
                (Some(lower), Some(upper))
                    if crate::constant::worked_out(&lower)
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
        } else if !self.modes.graph
            && let ExprKind::Sequence(entries) = &sequence.kind
            && matches!(sequence.ty, Type::List { .. })
        {
            i64::try_from(entries.len()).ok().map(ConstantValue::Int)
        } else if !self.modes.graph
            && matches!(sequence.kind, ExprKind::Pairs(_))
            && let Type::Dict { key, .. } = &sequence.ty
            && let Some(count) = self.written_entry_count(node, key)
        {
            // EXPR-9 rejects a repeated constant key, so written constant
            // keys make as many passes as there are entries.
            i64::try_from(count).ok().map(ConstantValue::Int)
        } else {
            None
        };
        let Some(value) = size.filter(crate::constant::worked_out) else {
            // A literal's elements may be open, but its use of a
            // runtime parameter already rules out a constant count.
            if open(&sequence.ty)
                && (!self.modes.graph
                    || !matches!(sequence.kind, ExprKind::Sequence(_) | ExprKind::Pairs(_)))
            {
                return expected.cloned();
            }
            // EXPR-17: the loop gives a `list<T>` with no size, which a
            // place that takes `list<T, N>` rejects (TYPE-10). Where the
            // iterable awaits selection, the instance decides both the
            // count and the fit, and the expected size stands in (GEN-7 I3).
            if self.modes.graph && over == ValueCategory::Unsettled {
                return expected.cloned();
            }
            if self.modes.graph && !counted_when_built(sequence, over) {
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
            (ExprKind::Sequence(_), ty) => {
                let constant = self.given_constant(node, Some(ty)).ok()?;
                if !crate::constant::worked_out(&constant) {
                    return None;
                }
                match constant {
                    ConstantValue::List(items) => Self::pass_count(items.len()),
                    ConstantValue::StringSet(items) => Self::pass_count(items.len()),
                    _ => None,
                }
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
            let value = &unit.constants.get(declaration)?.as_ref()?.value;
            let source = || unit.declarations[declaration].source_root(program, Slot::Value);
            if let ExprKind::Constant {
                module: next,
                declaration: index,
            } = value.kind
            {
                (module, declaration) = (next, index);
                continue;
            }
            return match (&value.kind, &value.ty) {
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
        let changing = self.modes.graph && changing_sequence(sequence, self.category(sequence));
        if changing {
            self.results
                .diagnostics
                .emit(changing_sequence_error(sequence));
        }
        if let Some(types) = iteration_types(ty, count) {
            // TIME-1, TYPE-9, TYPE-11: a hook, and a node's condition, read
            // the collection's value, whose items are values: an atomic
            // child's payload, and the list a window holds, as `orders[key]`
            // reads them. A graph's loop binds the connections.
            let reads = self.modes.hook.is_some() || self.node_condition();
            return types
                .into_iter()
                .map(|ty| {
                    if reads {
                        held_type(self.env.program, ty)
                    } else {
                        ty.clone()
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
        let Type::Named {
            module,
            declaration,
            ..
        } = ty
        else {
            return None;
        };
        match self.env.program.modules[*module].details.get(*declaration) {
            Some(Detail::Enum(read)) => Some(read.members.len()),
            _ => None,
        }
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
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::TYPE_MISMATCH,
            selector.at,
            format!(
                "this is `{}`, and a `switch` selects on a `bool`, `i64`, `str` or enum value",
                selector.ty
            ),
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
        // CTRL-15: "a `switch` over an ordinary value composes the one
        // case selected, and over a connection each case is a child
        // graph selected at runtime ... a case's assignments and returns
        // follow CTRL-14."
        let outer = self.flow.temporal;
        if self.modes.graph && self.category(&selector) == ValueCategory::Connection {
            self.flow.temporal = Some(self.flow.locals.len());
        }
        let (of, members) = self.switch_type(&selector);
        // ERR-3: where the selector is a direct guard, its two sides
        // prove the tag; each case selects one of them (CTRL-6). A
        // saved bool, a test of anything else, or a test of a
        // connection proves nothing.
        let (when_true, when_false) = self.null_tests(&selector);
        let before = self.flow.assigned.clone();
        let before_returned = self.flow.returned;
        // What is assigned at the end of each case, whether it has
        // returned, and what the selector proves in it (ERR-3).
        let mut ends: Vec<(Vec<bool>, bool)> = Vec::new();
        let mut end_facts: Vec<(&[Fact], bool)> = Vec::new();
        let mut seen: Vec<(ConstantValue, Location)> = Vec::new();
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
                    self.flow.assigned = restored(&before, self.flow.locals.len(), false);
                    self.flow.returned = before_returned;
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
                        self.expression(&written, Some(&of))
                    };
                    let label = self.fit(label, &of, "the selector");
                    // CTRL-6: "Switch labels are typed source constants,
                    // compared by resolved value": each is read as a
                    // value of the selector's type (`crate::constant`).
                    let read = self.source_constant(&written, Some(&of));
                    // FN-3: "Where a constant is required, a `switch`
                    // label ... a connection rejects."
                    if self.modes.graph && self.category(&label) == ValueCategory::Connection {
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
                        && crate::constant::reads_left_out_offset(
                            self.env.program,
                            (written.owner, written.used),
                            &crate::constant::Followed::default(),
                        )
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
                    } else if read.is_ok() {
                        let at = label.at;
                        self.report_failed_constant(written.view(), &of, at, "a `switch` label");
                    }
                    let constant = read.ok();
                    let case_type = if of == Type::Unknown { &label.ty } else { &of };
                    let value = constant
                        .as_ref()
                        .and_then(|constant| self::label(self.env.program, constant, case_type));
                    if let Some(constant) = constant {
                        match seen
                            .iter()
                            // CTRL-6: "compared by resolved value", as the
                            // selector's `==` compares them when the
                            // program runs (`ConstantValue::equals`).
                            .find(|(other, _)| other.equals(&constant) == Some(true))
                        {
                            Some((_, first)) => self
                                .results
                                .diagnostics
                                .emit(duplicate_switch_label(label.at, *first)),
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
                    // What a case's own body proves holds in no other
                    // case and of itself after the `switch`; what the
                    // selector proves in the case survives it on paths
                    // that do not return (ERR-3).
                    let frame = self.flow.present.len();
                    self.flow.present.extend_from_slice(case_facts);
                    let body = self.read_statements(inside);
                    self.flow.present.truncate(frame);
                    ends.push((self.flow.assigned.clone(), self.flow.returned));
                    end_facts.push((case_facts, false));
                    cases.push(hir::Case { label, value, body });
                }
                Match::Default => {
                    self.flow.assigned = restored(&before, self.flow.locals.len(), false);
                    self.flow.returned = before_returned;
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
                    let frame = self.flow.present.len();
                    self.flow.present.extend_from_slice(default_facts);
                    let body = self.read_statements(part.statements());
                    self.flow.present.truncate(frame);
                    ends.push((self.flow.assigned.clone(), self.flow.returned));
                    end_facts.push((default_facts, true_taken && false_taken));
                    default = Some(body);
                }
                _ => {}
            }
        }
        let covered = seen
            .iter()
            .filter(|(label, _)| matches!(label, ConstantValue::Member(_)))
            .count();
        let exhaustive = default.is_some() || members.is_some_and(|count| covered == count);
        let cases_return = !ends.is_empty() && ends.iter().all(|(_, returned)| *returned);
        if self.modes.graph {
            if open(&selector.ty) && default.is_none() && cases_return {
                self.flow.returning_tails.insert(at, vec![at]);
            } else {
                self.flow.returning_tails.remove(&at);
            }
        }
        let count = self.flow.locals.len();
        if exhaustive && !ends.is_empty() {
            self.flow.assigned = (0..count)
                .map(|local| {
                    // A local a later case declares is not assigned
                    // at the end of an earlier one.
                    ends.iter().all(|(assigned, returned)| {
                        *returned || assigned.get(local).copied().unwrap_or(false)
                    })
                })
                .collect();
            self.flow.returned = cases_return;
        } else {
            self.flow.assigned = restored(&before, count, false);
            self.flow.returned = before_returned;
        }
        // ERR-3: "Track ... terminating branches, and merges": what the
        // selector proves holds after the `switch` where every path
        // that survives it has the fact: through a case or a `default`
        // that does not return, and with no `default` through the side
        // no case names, which fails the run when selected (CTRL-6)
        // and so is reached only with that side's value. A returning
        // case and an unreachable `default` are no surviving paths,
        // nor is an unmatched selector once the cases name both sides
        // of a `bool`.
        let (true_taken, false_taken) = bool_sides(&seen);
        let unmatched: Option<&[Fact]> = match (default.is_some(), true_taken, false_taken) {
            (false, false, true) => Some(&when_true),
            (false, true, false) => Some(&when_false),
            _ => None,
        };
        let survivors: Vec<&[Fact]> = end_facts
            .iter()
            .zip(&ends)
            .filter(|((_, unreachable), (_, returned))| !*unreachable && !*returned)
            .map(|((facts, _), _)| *facts)
            .chain(unmatched)
            .collect();
        let merged: Vec<Fact> = match survivors.split_first() {
            Some((first, rest)) => first
                .iter()
                .filter(|fact| rest.iter().all(|facts| facts.contains(fact)))
                .cloned()
                .collect(),
            None => Vec::new(),
        };
        self.flow.present.extend(merged);
        self.flow.temporal = outer;
        Stmt::Switch {
            selector,
            cases,
            default,
            at,
        }
    }

    /// The proof of a graph's continuation goes through its tail only.
    pub(super) fn returning_statement(&self, tail: Option<&Stmt>) -> Option<&[Location]> {
        match tail? {
            Stmt::Expr(value) => self.returning_expression(value),
            Stmt::Switch { at, .. } => self.flow.returning_tails.get(at).map(Vec::as_slice),
            _ => None,
        }
    }

    fn returning_expression(&self, tail: &Expr) -> Option<&[Location]> {
        if let ExprKind::Block { statements, value } = &tail.kind {
            match value {
                Some(value) => self.returning_expression(value),
                None => self.returning_statement(statements.last()),
            }
        } else {
            self.flow.returning_tails.get(&tail.at).map(Vec::as_slice)
        }
    }
}

fn pass_block(statements: Vec<Stmt>, at: Location) -> Stmt {
    Stmt::Expr(Expr {
        kind: ExprKind::Block {
            statements,
            value: None,
        },
        ty: Type::Unknown,
        at,
        category: ValueCategory::Value,
        widened: false,
    })
}

/// What was assigned at `before`, for as many locals as there are now.
/// One declared since is `since`: assigned, when its block has ended
/// and it is in scope no more; not assigned, when it is a `switch`
/// case's, which is in scope after the `switch` (UNIT-12) on paths that
/// did not declare it.
fn restored(before: &[bool], count: usize, since: bool) -> Vec<bool> {
    let mut assigned = before.to_vec();
    assigned.resize(count, since);
    assigned
}

/// What is assigned where two paths meet: a local both assign, a path
/// that has returned counting as assigning all (CTRL-5: "Definite
/// assignment ignores paths that have already returned").
pub(super) fn joined(first: (&[bool], bool), second: (&[bool], bool), count: usize) -> Vec<bool> {
    let on = |(assigned, returned): (&[bool], bool), local: usize| {
        returned || assigned.get(local).copied().unwrap_or(true)
    };
    (0..count)
        .map(|local| on(first, local) && on(second, local))
        .collect()
}

impl SourceUse {
    /// CTRL-5: all statements in a discarded block, including its tail.
    pub(super) fn statements(&self) -> impl Iterator<Item = Self> {
        let steps = match self.term() {
            Term::Region { steps, tail } => Some(steps.iter().chain(tail.iter())),
            _ => None,
        };
        steps.into_iter().flatten().map(|step| self.to(*step))
    }
    /// CTRL-15: the names introduced by this iteration.
    fn iteration_names(&self) -> Vec<TokenSite> {
        let Term::Iterate { binders, .. } = self.term() else {
            return Vec::new();
        };
        binders.iter().filter_map(|b| b.name.clone()).collect()
    }
}

/// True when a branch's value takes its type from its place: `null` or
/// `.member`, as the value of a block, of a branch of the `if` of an
/// `else if`, or in parentheses.
pub(super) fn branch_takes_its_type(branch: &SourceUse) -> bool {
    let branch = &ungrouped(branch.clone());
    match branch.term() {
        Term::Region { .. } if branch.block() => branch
            .tail()
            .is_some_and(|value| branch_takes_its_type(&value)),
        Term::Select { .. } if branch.conditional() => [true, false]
            .into_iter()
            .filter_map(|yes| branch.branch(yes))
            .any(|inner| branch_takes_its_type(&inner)),
        _ => takes_its_type(branch),
    }
}

/// True when a branch's value, found as [`branch_takes_its_type`] finds
/// it, is `null`.
pub(super) fn branch_is_null(branch: &SourceUse) -> bool {
    let branch = &ungrouped(branch.clone());
    match branch.term() {
        Term::Region { .. } if branch.block() => {
            branch.tail().is_some_and(|value| branch_is_null(&value))
        }
        Term::Select { .. } if branch.conditional() => [true, false]
            .into_iter()
            .filter_map(|yes| branch.branch(yes))
            .any(|inner| branch_is_null(&inner)),
        _ => takes_its_type(branch) && !branch.implied(),
    }
}

/// TYPE-14: marks the value a branch ends in as widened to `ty`, looking
/// through the blocks that hold it.
///
/// Each block on the way is marked too: a selection reads a branch
/// through one block less than the branch is written in.
pub(super) fn widen_tail(branch: &mut Expr, ty: &Type) {
    super::fit::mark_widened(branch, ty);
    if let ExprKind::Block {
        value: Some(tail), ..
    } = &mut branch.kind
    {
        widen_tail(tail, ty);
    }
}

/// The block `branch` with its value, an integer literal, widened to an
/// `f64` (EXPR-5); `None` when its value is no integer literal.
fn widened_block(branch: &Expr) -> Option<Expr> {
    let ExprKind::Block {
        statements,
        value: Some(value),
    } = &branch.kind
    else {
        return None;
    };
    if !is_integer_literal(value) {
        return None;
    }
    let float = Type::Scalar(Scalar::F64);
    let widened = Expr {
        kind: ExprKind::Widen(value.clone()),
        ty: float.clone(),
        at: value.at,
        category: ValueCategory::Unsettled,
        widened: false,
    };
    Some(Expr {
        kind: ExprKind::Block {
            statements: statements.clone(),
            value: Some(Box::new(widened)),
        },
        ty: float,
        at: branch.at,
        category: ValueCategory::Unsettled,
        widened: false,
    })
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
            let Some(value) = case
                .value
                .clone()
                .or_else(|| placed_label_value(program, &case.label))
            else {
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

/// The value of a label expression the instance's placement gave its
/// value (GEN-13): the constant the placed expression comes to, read
/// as the constant reader reads one (GEN-8): a literal, an enum
/// member, a module constant by its value (UNIT-13), or a constant
/// expression of those, which the reader's combiners fold. `None` for
/// one the instance still does not resolve, which stays unjudged
/// (CTRL-6, "compared by resolved value").
fn placed_label_value(program: &Program, label: &Expr) -> Option<hir::LabelValue> {
    placed_label_constant(program, label, 0)
        .and_then(|constant| self::label(program, &constant, &label.ty))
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
fn placed_label_constant(program: &Program, label: &Expr, links: usize) -> Option<ConstantValue> {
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
            let value = &program
                .modules
                .get(*module)?
                .constants
                .get(*declaration)?
                .as_ref()?
                .value;
            placed_label_constant(program, value, links + 1)
        }
        // A symbol the instance placed among the constants; the
        // reader's own combiners fold it where the operands are valued
        // (NUM-1, NUM-3, OPS-1).
        ExprKind::Call {
            callee: Callee::Candidate { .. },
            arguments,
            form: hir::Form::Binary(operator),
            ..
        } => {
            let operand = |parameter: usize| {
                arguments
                    .iter()
                    .find(|argument| argument.parameter == Some(parameter))
                    .and_then(|argument| placed_label_constant(program, &argument.value, links))
            };
            Some(crate::constant::combined(
                *operator,
                &operand(0)?,
                &operand(1)?,
            ))
        }
        ExprKind::Call {
            callee: Callee::Candidate { .. },
            arguments,
            form: hir::Form::Unary(operator),
            ..
        } => {
            let operand = arguments
                .iter()
                .find(|argument| argument.parameter == Some(0))
                .and_then(|argument| placed_label_constant(program, &argument.value, links))?;
            Some(crate::constant::negated_or_not(*operator, &operand))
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

/// A constant as the stages after the analyser hold a `switch` label's
/// value (`hir::Case::value`) and a key a child is read by: of the
/// types a label may be (CTRL-12), and a float. A member of an enum is
/// by its position among the members of `ty`, the selector's enum.
/// `None` for one of another type, or not valued.
pub(super) fn label(program: &Program, value: &ConstantValue, ty: &Type) -> Option<Label> {
    Some(match value {
        ConstantValue::Int(value) => Label::Int(*value),
        ConstantValue::Bool(value) => Label::Bool(*value),
        ConstantValue::Str(value) => Label::Str(value.clone()),
        ConstantValue::Float(value) => return Label::float(*value),
        ConstantValue::Member(named) => {
            let Some(Type::Named {
                module,
                declaration,
                ..
            }) = not_null(Some(ty))
            else {
                return None;
            };
            let Some(Detail::Enum(read)) = program.modules[*module].details.get(*declaration)
            else {
                return None;
            };
            Label::Member(
                read.members
                    .iter()
                    .position(|member| member.name == named.name)?,
            )
        }
        _ => return None,
    })
}

/// True where `node` holds a `type(...)` query (TYPE-18).
fn holds_type_query(node: &SourceUse) -> bool {
    let mut queries = Vec::new();
    super::type_queries::outermost_type_queries(node, &mut queries);
    !queries.is_empty()
}
