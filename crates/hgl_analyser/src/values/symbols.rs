//! `-value`, `!value` and the operators with two operands: each symbol
//! is read as the call of the core operator it stands for, with its
//! configuration. Value code keeps `&&` and `||` short-circuited
//! (NUM-1, EXPR-6, EXPR-10, GEN-5). `==` and `!=` of a trace compare traces
//! (TST-4). Part of the typing pass ([`super`]).

use super::SourceUse;
use super::braces::{
    AsWritten, contains_braced_literal, contains_field_literal, supplies_field_schema,
};
use super::candidates::{Given, Key, Settled, typed_by_place, unreadable, written_tuple};
use super::modes::Modes;
use super::written::Written;
use crate::body::{
    Term,
    origin::TokenRole,
    terms::{Aggregate, CoreName, Head, Operand, Policy, Primitive},
};
use crate::near_names::{among_call, among_unwritten};
use crate::values::call_terms::CallKeys;
use crate::values::call_terms::GivenTerms;
use crate::values::candidates::GivenOperands;
use crate::values::operands::SourceOperands;
use hgl_diagnostics::{Category, Code, Location, Section};
use hgl_source::Span;
use std::collections::HashSet;

use super::call_terms::Wanted;
use super::call_terms::options_of;
use super::fit::{no_context, open, whole};
use super::operands::{Read, takes_its_type, ungrouped, written_null};
use super::operators::{bare_result_parameter, has_generic_configuration_default};
use super::read_state::ExpressionFit;
use super::requests::{from_place, public_inputs};
use super::{BOOL, Typer};
use crate::hir::{
    Argument, BinaryOperator, Callee, DeferredOperator, DeferredOption, Expr, ExprKind, Form,
    UnaryOperator, Value, ValueCategory,
};
use crate::program::{Binding, OperatorRef};

use crate::types::{Detail, Scalar, Signature, TraceStyle, Type};
use crate::{codes, error};

impl<'a> Typer<'a> {
    /// `-value`, `!value`.
    ///
    /// `-` stands for core's `neg_` (the generics chapter: "Syntax binds
    /// these core identities"), and is read as the call of it: NUM-1,
    /// "Unary negation preserves the numeric type", and OPS-1 are what
    /// its candidates declare. `!` is of a bool (EXPR-6; OPS-5: "`&&`,
    /// `||`, and `!` take bools"). Composition selects `not_`.
    pub(super) fn unary(&mut self, node: &SourceUse, expected: Option<&Type>) -> (ExprKind, Type) {
        let config = node.configured().then_some(node);
        let (Some((identity, span)), Some(operand)) = (symbol(node), node.operand(Operand::Sole))
        else {
            return (ExprKind::Unread, Type::Unknown);
        };
        let at = Location::new(self.env.file, span);
        self.symbol_tokens.insert(node.at(), at);
        match identity {
            CoreName::Unary(UnaryOperator::Not) => {
                let operator = UnaryOperator::Not;
                let identity = self.symbol_operator(operator.identity(), at);
                if let Some(config) = config {
                    return self.configured_not(identity, at, config, operand);
                }
                if self.modes.graph()
                    && let Some(identity) = identity
                {
                    return self.graph_logic(
                        Form::Unary(operator),
                        identity,
                        at,
                        node,
                        vec![operand],
                    );
                }
                let source = operand;
                let operand = self.read_source(&source, Some(&BOOL));
                let operand = self.fit(operand, &BOOL, "the operand of `!`");
                if operand.ty == BOOL
                    && let Some(identity) = identity
                    && let Some(selected) =
                        self.scalar_selection(Form::Unary(operator), identity, at, vec![source])
                {
                    return selected;
                }
                let kind = ExprKind::Unary {
                    operator: UnaryOperator::Not,
                    operand: Box::new(operand),
                };
                (kind, BOOL)
            }
            CoreName::Unary(UnaryOperator::Negate) => {
                // LEX-7: 2^63 is an integer only as the operand of a
                // minus, where the two are the least `i64`.
                if config.is_none()
                    && crate::body::walk::is_least_magnitude(operand.body(), operand.used)
                {
                    return (
                        ExprKind::Literal(Value::Int(i64::MIN)),
                        Type::Scalar(Scalar::I64),
                    );
                }
                let operator = UnaryOperator::Negate;
                let identity = self.symbol_operator(operator.identity(), at);
                if let Some(operator) = identity {
                    self.report_site(
                        operator,
                        node.at(),
                        at,
                        crate::selections::Form::Unary,
                        expected,
                    );
                }
                // EXPR-13: "Unary configuration precedes its operand."
                let (given, faulty) = match (&config, identity) {
                    (Some(config), Some(identity)) => {
                        self.configuration(operator.symbol(), config, identity)
                    }
                    // Configuration of an operator the program does not
                    // have.
                    (Some(_), None) => return (ExprKind::Unread, Type::Unknown),
                    (None, _) => (Vec::new(), false),
                };
                let value = self.read_source(&operand, None);
                self.negation(
                    (operator, at),
                    identity,
                    Given::read(0, operand.clone(), value),
                    (given, faulty, config.is_some()),
                    expected,
                )
            }
            _ => (ExprKind::Unread, Type::Unknown),
        }
    }

    /// Select unary minus, or a configured `!`, after reading its operand
    /// and any configuration.
    fn negation(
        &mut self,
        operator: (UnaryOperator, Location),
        identity: Option<OperatorRef>,
        only: Given,
        written: (Vec<Given>, bool, bool),
        expected: Option<&Type>,
    ) -> (ExprKind, Type) {
        self.with_given_entries(|typer| {
            typer.read_negation(operator, identity, only, written, expected)
        })
    }

    fn read_negation(
        &mut self,
        (operator, at): (UnaryOperator, Location),
        identity: Option<OperatorRef>,
        mut only: Given,
        (mut given, faulty, configured): (Vec<Given>, bool, bool),
        expected: Option<&Type>,
    ) -> (ExprKind, Type) {
        self.type_pack_operand(&mut only);
        let (rule, unjudged) = match operator {
            UnaryOperator::Not => ("OPS-5", BOOL),
            UnaryOperator::Negate => ("OPS-1", Type::Unknown),
        };
        let symbol = Symbol {
            form: Form::Unary(operator),
            text: operator.symbol(),
            at,
            rule,
            unjudged,
            place: expected.filter(|place| !no_context(place)).cloned(),
        };
        // GEN-7: `-value` under `requires neg_(T) -> T`.
        if !configured
            && let Some(operator) = identity
            && let Some(result) = self.required(operator, &[&only], (None, expected), None)
        {
            self.report_per_instance(symbol.at);
            return self.call_required(
                operator,
                result,
                vec![only],
                Vec::new(),
                (symbol.form, symbol.at),
            );
        }
        // A graph operand can gain its type from an instance selection.
        // Remember what the minus asks of its candidate until then (GEN-7).
        if self.modes.graph()
            && !faulty
            && let Some(identity) = identity
            && (matches!(only.value.ty, Type::Unknown | Type::Hole)
                && self.listed_value(&only.value).is_none()
                || self.pending_brace(&only.value))
        {
            self.retain_read(Read::Symbol, only.source().at(), only.source().view());
            return (
                ExprKind::DeferredNegation {
                    operator,
                    identity,
                    at,
                    expected: symbol.place.map(Box::new),
                    lifted: self.modes.lifts_call(at),
                    operand_at: only.source().at(),
                    configuration: self.deferred_configuration(given),
                    operand: Box::new(only.value),
                },
                symbol.unjudged,
            );
        }
        // A nullable operand is an operand as another is: no candidate
        // takes one unless the usual read supplies it (ERR-12).
        let identity = identity.filter(|_| {
            matches!(only.value.ty, Type::Nullable(_))
                || !unjudged_operand(&only.value.ty)
                || self.listed_value(&only.value).is_some()
        });
        let Some(identity) = identity else {
            if !configured {
                return (
                    ExprKind::Unary {
                        operator,
                        operand: Box::new(only.value),
                    },
                    Type::Unknown,
                );
            }
            given.push(only);
            return (self.unselected(given, symbol.form), Type::Unknown);
        };
        given.push(only);
        if faulty {
            return (self.unselected(given, symbol.form), symbol.unjudged);
        }
        self.call_symbol(symbol, identity, given)
    }

    /// `left + right`, and each other operator with two operands.
    // Keep symbol trials off the recursive expression dispatch frame.
    #[inline(never)]
    pub(super) fn binary(&mut self, node: &SourceUse, expected: Option<&Type>) -> (ExprKind, Type) {
        // A chain, `a + b + c`, nests to the left as deep as it is long
        // (the parser's tree depth, not its nesting). It is read from
        // its innermost link outward, in a loop, so that its length
        // costs no stack. In a graph a link or a chain of `&&` or `||`
        // reads its own operands ([`Typer::graph_logic`]).
        let mut links = vec![node.clone()];
        loop {
            let last = links.last().expect("never empty");
            if self.modes.graph() && logical_operator(last).is_some() && !configured_link(last) {
                break;
            }
            match last.operand(Operand::Left) {
                Some(left) if binary(&left).is_some() => links.push(left),
                _ => break,
            }
        }
        // The link inside the one being read, as its left operand.
        let mut inside: Option<Expr> = None;
        // GEN-14, condition 3: a rejected application is not read again
        // as a comparison. The run of comparisons that begins at its name
        // has no type, and nothing more is reported of it.
        let mut rejected = links.last().is_some_and(|link| {
            self.env
                .program
                .is_rejected_application(link.owner, link.used)
        });
        loop {
            let link = links.pop().expect("never empty");
            rejected = rejected && binary(&link).is_some_and(BinaryOperator::is_comparison);
            if rejected {
                self.rejected_link(&link);
                if links.is_empty() {
                    return (ExprKind::Unread, Type::Unknown);
                }
                self.forget();
                inside = Some(Expr {
                    kind: ExprKind::Unread,
                    ty: Type::Unknown,
                    at: link.at(),
                    category: ValueCategory::Unsettled,
                    widened: false,
                });
                continue;
            }
            // The type the place expects is of the whole chain, which
            // is its outermost link: a link inside is an operand, read
            // as an argument is.
            let place = if links.is_empty() { expected } else { None };
            let (kind, ty) = self.binary_link(&link, inside.take(), place);
            if links.is_empty() {
                return (kind, ty);
            }
            // As `expression` would have made it.
            if matches!(kind, ExprKind::Unread) {
                self.forget();
            }
            inside = Some(Expr {
                kind,
                ty,
                at: link.at(),
                category: ValueCategory::Unsettled,
                widened: false,
            });
        }
    }

    /// GEN-14: whether `node` is the name of a generic type or callable
    /// whose `<` the resolver has rejected as a malformed application.
    pub(super) fn rejected_application(&self, node: &SourceUse) -> bool {
        node.parent().is_some_and(|parent| {
            parent.operand(Operand::Left).as_ref() == Some(node)
                && self
                    .env
                    .program
                    .is_rejected_application(parent.owner, parent.used)
        })
    }

    /// One comparison of a rejected application (GEN-14): what it writes
    /// after its operator is read for its own errors, with nothing asked
    /// of its type.
    fn rejected_link(&mut self, link: &SourceUse) {
        let entries = link.configuration().map(|(_, value)| value);
        let operands: Vec<_> = entries.chain(link.operand(Operand::Right)).collect();
        for operand in operands {
            self.read_source(&operand, Some(&Type::Unknown));
        }
    }

    /// True when the expression at `node` is one that gives a trace:
    /// an `eval`, a local one is bound to, or a block or an `if` producing
    /// one (CTRL-10).
    fn gives_trace(&mut self, node: &SourceUse) -> bool {
        let node = &ungrouped(node.clone());
        match node.term() {
            Term::Apply {
                head: Head::Primitive(Primitive::Eval | Primitive::Run),
                ..
            } => true,
            Term::Region { .. } => {
                let Some(tail) = node.tail() else {
                    return false;
                };
                // The block may declare the local that its tail reads.
                self.gives_trace(&tail) || self.reads_as_trace(node)
            }
            // CTRL-16: a condition on a type leaves one branch, so the `if`
            // is read whole and not each branch alone.
            _ if node.conditional() => self.reads_as_trace(node),
            _ if node.is_name() => self
                .source_local(node)
                .is_some_and(|local| matches!(self.flow.locals()[local].ty, Type::Trace { .. })),
            _ => false,
        }
    }

    /// TST-4: whether `node`, read here and taken back, is a trace. It is
    /// read only where one of its values can be one (EXPR-5).
    fn reads_as_trace(&mut self, node: &SourceUse) -> bool {
        if !self.may_return_trace(node, &mut Vec::new(), &mut HashSet::new()) || !self.may_reread()
        {
            return false;
        }
        let mark = self.mark();
        let value = self.read_source(node, None);
        self.take_back(mark, false);
        matches!(value.ty, Type::Trace { .. })
    }

    /// TST-4, EXPR-5: follow block-local aliases to their initializers
    /// before deciding whether a probe can find a trace. The first trace
    /// found ends the walk, so a declaration in `followed` gave none, and
    /// aliases that meet again are followed once.
    fn may_return_trace(
        &self,
        node: &SourceUse,
        blocks: &mut Vec<SourceUse>,
        followed: &mut HashSet<Location>,
    ) -> bool {
        let node = ungrouped(node.clone());
        match node.term() {
            Term::Apply {
                head: Head::Primitive(Primitive::Eval | Primitive::Run),
                ..
            } => true,
            Term::Region { .. } => {
                blocks.push(node.clone());
                let traced = node
                    .tail()
                    .is_some_and(|tail| self.may_return_trace(&tail, blocks, followed));
                blocks.pop();
                traced
            }
            _ if node.conditional() => [true, false].into_iter().any(|yes| {
                node.branch(yes)
                    .is_some_and(|branch| self.may_return_trace(&branch, blocks, followed))
            }),
            _ if node.is_name() => {
                if let Some(local) = self.source_local(&node) {
                    return matches!(self.flow.locals()[local].ty, Type::Trace { .. });
                }
                let Some(Binding::Local { at, .. }) = self.binding(&node) else {
                    return false;
                };
                if !followed.insert(*at) {
                    return false;
                }
                self.trace_initializer(*at, blocks)
                    .is_some_and(|value| self.may_return_trace(&value, blocks, followed))
            }
            _ => false,
        }
    }

    /// Find the written initializer of an immutable local in a block
    /// being inspected before that block has been typed (EXPR-3).
    fn trace_initializer(&self, at: Location, blocks: &[SourceUse]) -> Option<SourceUse> {
        for block in blocks.iter().rev() {
            let Term::Region { steps, .. } = block.term() else {
                continue;
            };
            for step in steps {
                let step = block.to(*step);
                let Term::Bind { binder } = step.term() else {
                    continue;
                };
                if binder.policy == Policy::Let
                    && binder.annotation.is_none()
                    && binder
                        .name
                        .as_ref()
                        .is_some_and(|name| Location::new(self.env.file, name.span) == at)
                {
                    return binder.default.and_then(|value| step.child(value));
                }
            }
        }
        None
    }

    /// `left == right` or `left != right` where one side gives a trace
    /// (TST-4). TST-3: a trace is "compared with `==` or `!=` against a
    /// trace written out or another eval". The side that gives a trace
    /// says what the other is: a sequence written out is read as a
    /// trace of the same cells and notation (TST-7).
    fn trace_comparison(
        &mut self,
        operator: BinaryOperator,
        (left, right): (&SourceUse, &SourceUse),
        left_leads: bool,
        config: Option<&SourceUse>,
    ) -> (ExprKind, Type) {
        // The operands are read in the order written (EXPR-13): a block
        // in one may assign what the other reads (CTRL-10). Where only
        // the right one gives a trace, what it is of is learned from a
        // reading that is taken back, and the left is then read as a
        // trace of that before the right is read where it stands.
        let reported = self.results.diagnostics.len();
        let (left, right) = if left_leads {
            let left = self.read_source(left, None);
            self.read_trace_options(operator, config);
            // An eval of a target with no result has been reported,
            // and what it is compared with is not judged (ERR-9).
            let expected = match &left.ty {
                ty @ Type::Trace { .. } => ty.clone(),
                _ => Type::Unknown,
            };
            let right = self.read_source(right, Some(&expected));
            let right = self.fit(right, &expected, "the trace it is compared with");
            (left, right)
        } else {
            let expected = if self.may_reread() {
                let mark = self.mark();
                let probe = self.read_source(right, None);
                self.take_back(mark, false);
                match probe.ty {
                    ty @ Type::Trace { .. } => ty,
                    _ => Type::Unknown,
                }
            } else {
                Type::Unknown
            };
            let left = self.read_source(left, Some(&expected));
            self.read_trace_options(operator, config);
            let right = self.read_source(right, None);
            // The right says what the left is to be, now that it is
            // read where it stands.
            let expected = match &right.ty {
                ty @ Type::Trace { .. } => ty.clone(),
                _ => Type::Unknown,
            };
            let left = self.fit(left, &expected, "the trace it is compared with");
            (left, right)
        };
        self.trace_expectation(&left, &right, true);
        self.trace_expectation(&right, &left, false);
        if let Some(config) = config {
            if self.results.diagnostics.len() == reported
                && matches!(
                    (&left.ty, &right.ty),
                    (Type::Trace { .. }, Type::Trace { .. })
                )
            {
                self.results.diagnostics.emit(
                    hgl_diagnostics::Diagnostic::error(
                        Category::Operator,
                        Code::Local(codes::local::TRACE_TOLERANCE_UNSUPPORTED),
                        config.at(),
                        "trace comparison tolerances are not supported yet",
                    )
                    .with_rule("TST-4"),
                );
            }
            return (ExprKind::Unread, BOOL);
        }
        let kind = ExprKind::TraceCompare {
            left: Box::new(left),
            right: Box::new(right),
            negated: operator == BinaryOperator::NotEqual,
        };
        (kind, BOOL)
    }

    /// CTRL-10, TST-5, TST-7: follow only the values a comparison operand
    /// can yield. A second recording has its own inputs and notation.
    fn trace_expectation(&mut self, expected: &Expr, trace: &Expr, expected_first: bool) {
        if let Some(arms) = expected.kind.branch_values() {
            for arm in arms {
                self.trace_expectation(arm, trace, expected_first);
            }
            return;
        }
        let ExprKind::Trace(cells) = &expected.kind else {
            return;
        };
        let Type::Trace { cell, style } = &trace.ty else {
            return;
        };
        // TIME-9a.3, TYPE-16: atomic<S> publishes S itself. Only a
        // distinct delta cell retains a structural endpoint to inspect.
        if let Type::Delta(payload) = cell.as_ref()
            && super::held::has_abstract_child(self.env.program, payload)
        {
            for cell in cells {
                if !cell.publication.is_delta()
                    && let Some(value) = &cell.value
                    && !matches!(value.kind, ExprKind::Literal(Value::Null))
                {
                    self.results.diagnostics.emit(error(
                        Category::Type,
                        codes::TYPE_MISMATCH,
                        value.at,
                        format!(
                            "a trace of `{payload}` has no whole value to compare, use a delta"
                        ),
                        "TST-5",
                    ));
                }
            }
        }
        // TST-7: report at the later trace, in either operand order.
        if let (
            Some(run),
            Type::Trace {
                style: Some(written),
                ..
            },
        ) = (style, &expected.ty)
            && !run.same_notation(*written)
        {
            if expected_first {
                self.trace_style(trace.at, *written, *run);
            } else {
                self.trace_style(expected.at, *run, *written);
            }
        }
    }

    /// Reports a trace of one style where the eval it belongs to has
    /// one of the other (TST-7).
    pub(super) fn trace_style(&mut self, at: Location, first: TraceStyle, later: TraceStyle) {
        let name = |style: TraceStyle| match style {
            TraceStyle::Dense => "dense",
            TraceStyle::Timed(_) => "timed",
        };
        self.results.diagnostics.emit(
            error(
                Category::Type,
                codes::TRACE_STYLE,
                at,
                format!(
                    "this trace is {}, and the eval's other traces are {}: one eval uses one \
                     style, its expectation included",
                    name(later),
                    name(first)
                ),
                "TST-7",
            )
            .with_note("dense is `[7, _, 9]`, and timed `[0s: 7, 2s: 9]`"),
        );
    }

    /// One link of a chain of binary operators: `left operator right`.
    /// `read` is the left operand, when it is the link inside this one
    /// and has been read.
    ///
    /// Boolean connectives short-circuit in value code, where the
    /// outermost link of a chain selects the candidate of the whole
    /// (EXPR-20). Composition reads their operands as dependencies
    /// (EXPR-6). The other symbols use [`Typer::symbol`].
    fn binary_link(
        &mut self,
        node: &SourceUse,
        read: Option<Expr>,
        place: Option<&Type>,
    ) -> (ExprKind, Type) {
        let (Some(left), Some(right), Some((CoreName::Binary(operator), span))) = (
            node.operand(Operand::Left),
            node.operand(Operand::Right),
            symbol(node),
        ) else {
            return (ExprKind::Unread, Type::Unknown);
        };
        let operator_at = Location::new(self.env.file, span);
        self.symbol_tokens.insert(node.at(), operator_at);
        self.with_symbol_limit(operator_at, |typer| {
            let operands = (read, left, right);
            let token = (operator, operator_at);
            if matches!(operator, BinaryOperator::And | BinaryOperator::Or) {
                typer.logic_link(node, token, operands)
            } else {
                typer.read_nonlogical_link(node, token, operands, place)
            }
        })
        .unwrap_or((ExprKind::Unread, Type::Unknown))
    }

    /// EXPR-20, GEN-10b: schema probes, nullable retries and final
    /// selection belong to one link. Nested operands own separate limits.
    fn with_symbol_limit<T>(
        &mut self,
        at: Location,
        read: impl FnOnce(&mut Self) -> T,
    ) -> Option<T> {
        self.with_witness_limit(at, |typer| {
            let outer = typer.scoped_symbol.replace(at);
            let result = read(typer);
            typer.scoped_symbol = outer;
            result
        })
    }

    /// TST-4: configured trace comparisons use only the harness's options.
    fn read_trace_options(&mut self, operator: BinaryOperator, config: Option<&SourceUse>) {
        let Some(config) = config else {
            return;
        };
        let mut names = HashSet::new();
        for (name, value) in config.configuration() {
            let text = name.text.as_ref();
            if !matches!(text, "abs" | "rel") {
                let of = format!("`{}`", operator.symbol());
                let call = (config.owner, config.used);
                self.results.diagnostics.emit(
                    error(
                        Category::Name,
                        codes::ARGUMENT_UNKNOWN,
                        Location::new(self.env.file, name.span),
                        format!(
                            "`{}` has no trace comparison option `{text}`",
                            operator.symbol()
                        ),
                        "TST-4",
                    )
                    .seeking(text, among_unwritten(of, "an option", ["abs", "rel"], call)),
                );
            } else if !names.insert(name.text.clone()) {
                self.results.diagnostics.emit(error(
                    Category::Name,
                    codes::ARGUMENT_DUPLICATE,
                    Location::new(self.env.file, name.span),
                    format!("`{text}` is given twice"),
                    "EXPR-10",
                ));
            }
            let expected = matches!(text, "abs" | "rel").then_some(Type::Scalar(Scalar::F64));
            let read = self.read_source(&value, expected.as_ref());
            if let Some(expected) = expected {
                self.fit(
                    read,
                    &expected,
                    &format!("the trace comparison option `{text}`"),
                );
            }
        }
    }

    // EXPR-6: nested Boolean operands recurse through binary_link. Keep
    // the large schema and comparison temporaries off that call stack.
    #[inline(never)]
    fn read_nonlogical_link(
        &mut self,
        node: &SourceUse,
        (operator, operator_at): (BinaryOperator, Location),
        (mut read, left, right): (Option<Expr>, SourceUse, SourceUse),
        place: Option<&Type>,
    ) -> (ExprKind, Type) {
        let config = node.configured().then_some(node);
        // TST-4: "Harness comparison is intrinsic: compare presence,
        // exact present data, and shape/length; overload candidates
        // cannot change it."
        if self.env.testing()
            && read.is_none()
            && matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual)
        {
            let left_leads = self.gives_trace(&left);
            if left_leads || self.gives_trace(&right) {
                let config = config.filter(|config| config.configuration().next().is_some());
                return self.trace_comparison(operator, (&left, &right), left_leads, config);
            }
        }
        if config.is_none()
            && let Some(value) = self.pack_pass_key_comparison(operator, &left, &right)
        {
            return (ExprKind::Literal(Value::Bool(value)), BOOL);
        }
        // A null presence check is intrinsic, unlike the calls of a
        // comparison identity (GEN-4 and the generics chapter).
        let identity = if config.is_none()
            && matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual)
            && (written_null(&left) || written_null(&right))
        {
            None
        } else {
            self.symbol_operator(operator.identity(), operator_at)
        };
        if let Some(identity) = identity {
            self.report_site(
                identity,
                node.at(),
                operator_at,
                crate::selections::Form::Binary,
                place,
            );
        }
        // The generics chapter: a symbol's "operands are read as that
        // call's arguments are". Each is read with nothing expected of
        // it, and one with no type of its own, a `.member` or a
        // sequence written out, again as the parameter of the candidate
        // selected. EXPR-13: "left operand, configuration entries in
        // their written order, then right operand".
        let braced_left = if read.is_none()
            && contains_braced_literal(left.view())
            // EXPR-19, TYPE-5: a set or dictionary can itself give evidence.
            && (!contains_braced_literal(right.view()) || contains_field_literal(left.view()))
            && let Some(identity) = identity
        {
            // The configuration and the right operand are evidence alone here,
            // read again below where they are written (EXPR-13).
            let evidence = |typer: &mut Self| {
                let entries = config
                    .as_ref()
                    .map(|config| typer.configuration(operator.symbol(), config, identity).0)
                    .unwrap_or_default();
                (entries, typer.operand(1, right.clone()))
            };
            Some(self.braced_operand(identity, (left.clone(), 0), evidence, place))
        } else {
            None
        };
        let left_holes = has_operand_holes(&left);
        let right_holes = has_operand_holes(&right);
        let presence = config.is_none()
            && matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual);
        let left_null = presence && written_null(&left);
        let right_null = presence && written_null(&right);
        let left = match (read.take(), braced_left) {
            (Some(value), _) => Given::read(0, left.clone(), value),
            (None, Some(given)) => given,
            (None, None) if left_holes => {
                let value = self.read_source(&left, None);
                Given::read(0, left, value)
            }
            (None, None) if right_null && left.ungrouped().projection() => {
                self.operand_with_fit(0, left, ExpressionFit::NullTest)
            }
            (None, None) => self.operand(0, left),
        };
        let (entries, faulty) = match (&config, identity) {
            (Some(config), Some(identity)) => {
                self.configuration(operator.symbol(), config, identity)
            }
            // Configuration of an operator the program does not have.
            (Some(_), None) => return (ExprKind::Unread, Type::Unknown),
            (None, _) => (Vec::new(), false),
        };
        let right = if right_holes {
            let value = self.read_source(&right, None);
            Given::read(1, right, value)
        } else if left_null && right.ungrouped().projection() {
            self.operand_with_fit(1, right, ExpressionFit::NullTest)
        } else {
            self.right_operand(right, identity, Some(&left), &entries, place)
        };
        if left_holes || right_holes {
            return (ExprKind::Unread, Type::Unknown);
        }
        if let Some(identity) = identity.filter(|_| config.is_none()) {
            self.report_key_comparison(node, (operator, operator_at), identity, (&left, &right));
        }
        self.symbol(
            (operator, operator_at),
            identity,
            (left, right),
            (entries, faulty, config.is_some()),
            place,
        )
    }

    /// `left && right` or `left || right`, `read` its left operand where it
    /// has been read: configured, in composition, or short-circuited in
    /// value code (EXPR-6, EXPR-10, EXPR-20).
    fn logic_link(
        &mut self,
        node: &SourceUse,
        (operator, at): (BinaryOperator, Location),
        (read, left, right): (Option<Expr>, SourceUse, SourceUse),
    ) -> (ExprKind, Type) {
        if node.configured() {
            let identity = self.symbol_operator(operator.identity(), at);
            return self.configured_logic((operator, at), identity, node, (read, left, right));
        }
        let mut identity = None;
        if self.modes.graph() {
            let operands = logical_operands(node, operator);
            let identity = logical_call(operator, operands.len());
            if let Some(identity) = self.symbol_operator(identity, at) {
                return self.graph_logic(Form::Binary(operator), identity, at, node, operands);
            }
        } else if let Some(name) = logical_identity(node, operator) {
            identity = self.symbol_operator(name, at);
        }
        let left = match read {
            Some(left) => left,
            None => self.read_source(&left, Some(&BOOL)),
        };
        let value = self.scalar_logic(operator, left, &right);
        if let Some(identity) = identity {
            let operands = logical_operands(node, operator);
            if links_bools(&value, operator, operands.len())
                && let Some(selected) =
                    self.scalar_selection(Form::Binary(operator), identity, at, operands)
            {
                return selected;
            }
        }
        (value.kind, BOOL)
    }

    /// EXPR-10, EXPR-18: an operator's right operand can take a brace
    /// schema from the left operand and the candidates they share.
    pub(super) fn right_operand(
        &mut self,
        right: SourceUse,
        identity: Option<OperatorRef>,
        left: Option<&Given>,
        entries: &[Given],
        place: Option<&Type>,
    ) -> Given {
        if contains_braced_literal(right.view())
            && let (Some(identity), Some(left)) = (identity, left)
        {
            let evidence = |_: &mut Self| (entries.to_vec(), left.clone());
            return self.braced_operand(identity, (right, 1), evidence, place);
        }
        self.operand(1, right)
    }

    /// The operand `node`, which holds a brace literal, read as the type the
    /// candidates give it, else as any operand is. `evidence` gives the
    /// configuration's entries and the other operand. The operand is read
    /// with nothing expected of it only where a candidate asks for that or
    /// none gives a type, and that reading then stands: it is not made, or
    /// paid for, a second time (EXPR-5).
    fn braced_operand(
        &mut self,
        identity: OperatorRef,
        (node, position): (SourceUse, usize),
        evidence: impl Fn(&mut Self) -> (Vec<Given>, Given),
        place: Option<&Type>,
    ) -> Given {
        let mark = self.mark();
        let at = (&node, position);
        let mut written = AsWritten::Unasked;
        let mut schema = self.braced_symbol_place(identity, at, &evidence, place, &mut written);
        if has_operand_holes(&node) {
            // An operand's own reading leaves a hole unreported (EXPR-8).
            let value = self.read_source(&node, schema.as_ref());
            return Given::read(position, node, value);
        }
        if matches!(written, AsWritten::Asked) {
            // Made with nothing after it read, and before the evidence is
            // read again, so that each has its own locals (EXPR-13).
            written = AsWritten::Read(Box::new(self.operand(position, node.clone())));
            schema = self.braced_symbol_place(identity, at, &evidence, place, &mut written);
        }
        if let Some(ty) = schema {
            self.take_back(mark, false);
            let value = self.read_source(&node, Some(&ty));
            return Given::read(position, node, value);
        }
        match written {
            AsWritten::Read(given) => *given,
            _ => self.operand(position, node),
        }
    }

    /// EXPR-10 and TYPE-5: give a grouped brace operand a schema only if
    /// the other operand alone determines the same place across signatures.
    /// A candidate whose place remains generic supplies no schema; one that
    /// takes the brace as `written`, or a differing concrete candidate,
    /// leaves the brace to its ordinary reading. What `evidence` reads stands
    /// while the candidates are asked, and is then taken back.
    fn braced_symbol_place(
        &mut self,
        operator: OperatorRef,
        (node, position): (&SourceUse, usize),
        evidence: impl Fn(&mut Self) -> (Vec<Given>, Given),
        result: Option<&Type>,
        written: &mut AsWritten,
    ) -> Option<Type> {
        let mark = self.mark();
        let (mut given, other) = evidence(self);
        // EXPR-13: the left operand may assign a local before the real
        // right read. Its declared type is evidence even if this trial
        // reports it unassigned. Roll back the trial before reading in order.
        let schema = if whole(other.ty()) && !open(other.ty()) {
            let target = given.len() + position;
            given.push(other);
            let unread = Expr::unsettled(ExprKind::Unread, Type::Unknown, node.at());
            given.insert(target, Given::read(position, node.clone(), unread));
            self.candidate_brace_schema(operator, &mut given, target, result, written)
        } else {
            None
        };
        self.take_back(mark, false);
        // TYPE-5, EXPR-9: only field names take a struct schema. Keep
        // concrete collection places for a single reading of their entries.
        schema.filter(|ty| {
            !ty.any_part(&super::held::plain_struct, &|_| false)
                || supplies_field_schema(node.view(), ty)
        })
    }

    /// EXPR-6: read the right operand with the facts that hold on the
    /// path that evaluates it (ERR-3, ERR-12, CTRL-5, CTRL-11).
    fn scalar_logic(&mut self, operator: BinaryOperator, left: Expr, right: &SourceUse) -> Expr {
        let what = format!("an operand of `{}`", operator.symbol());
        let left = self.fit(left, &BOOL, &what);
        let right = self.guarded_operand(operator, &left, right, &what);
        scalar_link(operator, left, right)
    }

    /// EXPR-6: the right operand of a connective that evaluates it only
    /// where `left` does not decide, read with what holds there.
    fn guarded_operand(
        &mut self,
        operator: BinaryOperator,
        left: &Expr,
        right: &SourceUse,
        what: &str,
    ) -> Expr {
        let before = self.flow.assigned().to_vec();
        let before_returned = self.flow.returned();
        let (when_true, when_false) = self.null_tests(left);
        let frame = self.flow.present().len();
        self.flow.prove(if operator == BinaryOperator::And {
            when_true
        } else {
            when_false
        });
        let right = self.read_source(right, Some(&BOOL));
        self.flow.cut_facts(frame);
        self.flow.join_skipped(&before, before_returned);
        self.fit(right, &BOOL, what)
    }

    /// EXPR-20, GEN-5: the candidate an unconfigured `&&`, `||`, `!` or a
    /// chain in value code selects for its `operands`, each a bool.
    ///
    /// `None` where it is core's, as in every program that declares no
    /// other: the form then short-circuits as it is written (EXPR-6). A
    /// tie is reported, and the form stands, so that what it guards is not
    /// reported too (ERR-9). The operands are not read again: only their
    /// types select.
    fn scalar_selection(
        &mut self,
        form: Form,
        identity: OperatorRef,
        at: Location,
        operands: Vec<SourceUse>,
    ) -> Option<(ExprKind, Type)> {
        let core = self.env.program.core();
        // TIME-3: the forms of a `when` header are the language's own.
        if self.modes.header()
            || self
                .value_candidates(identity)
                .iter()
                .all(|(module, ..)| Some(*module) == core)
        {
            return None;
        }
        let given = operands
            .into_iter()
            .enumerate()
            .map(|(position, node)| {
                let value = Expr {
                    at: node.at(),
                    ty: BOOL,
                    kind: ExprKind::Unread,
                    category: ValueCategory::Value,
                    widened: false,
                };
                Given::read(position, node, value)
            })
            .collect();
        let mark = self.mark();
        let Some((kind, _)) = self.try_call_symbol(boolean_symbol(form, at), identity, given)
        else {
            return Some((ExprKind::Unread, Type::Unknown));
        };
        if self.results.diagnostics.len() != mark.results.diagnostics {
            return None;
        }
        self.take_back(mark, false);
        // Nothing says yet what a candidate of the program gives where the
        // left operand decides, so the form is left unread for it.
        matches!(
            kind,
            ExprKind::Call {
                callee: Callee::Candidate { module, .. },
                ..
            } if Some(module) != core
        )
        .then_some((ExprKind::Unread, BOOL))
    }

    /// EXPR-10, EXPR-13: `left &&{option: value} right`: the left operand,
    /// the configuration's entries and then the right operand. `read` is the
    /// left operand where it has been read. EXPR-20: the call evaluates both
    /// operands, so what the left one tests is not proved in the right one.
    fn configured_logic(
        &mut self,
        (operator, at): (BinaryOperator, Location),
        identity: Option<OperatorRef>,
        config: &SourceUse,
        (read, left, right): (Option<Expr>, SourceUse, SourceUse),
    ) -> (ExprKind, Type) {
        // Configuration of an operator the program does not have.
        let Some(identity) = identity else {
            return (ExprKind::Unread, Type::Unknown);
        };
        self.report_site(
            identity,
            config.at(),
            at,
            crate::selections::Form::Binary,
            Some(&BOOL),
        );
        let what = format!("an operand of `{}`", operator.symbol());
        let reported = self.results.diagnostics.len();
        let first = match read {
            Some(first) => first,
            None => self.read_source(&left, Some(&BOOL)),
        };
        let first = self.fit(first, &BOOL, &what);
        let (entries, faulty) = self.configuration(operator.symbol(), config, identity);
        let second = self.read_source(&right, Some(&BOOL));
        let second = self.fit(second, &BOOL, &what);
        let given = vec![Given::read(0, left, first), Given::read(1, right, second)];
        let faulty = faulty || self.results.diagnostics.len() != reported;
        self.configured_call(
            Form::Binary(operator),
            (identity, at),
            (given, entries, faulty),
        )
    }

    /// EXPR-13: `!{option: value} operand`, the configuration first.
    fn configured_not(
        &mut self,
        identity: Option<OperatorRef>,
        at: Location,
        config: &SourceUse,
        operand: SourceUse,
    ) -> (ExprKind, Type) {
        // Configuration of an operator the program does not have.
        let Some(identity) = identity else {
            return (ExprKind::Unread, Type::Unknown);
        };
        self.report_site(
            identity,
            config.at(),
            at,
            crate::selections::Form::Unary,
            Some(&BOOL),
        );
        let operator = UnaryOperator::Not;
        let reported = self.results.diagnostics.len();
        let (entries, faulty) = self.configuration(operator.symbol(), config, identity);
        let value = self.read_source(&operand, Some(&BOOL));
        let value = self.fit(value, &BOOL, "the operand of `!`");
        let faulty = faulty || self.results.diagnostics.len() != reported;
        self.configured_call(
            Form::Unary(operator),
            (identity, at),
            (vec![Given::read(0, operand, value)], entries, faulty),
        )
    }

    /// The call of `identity` that a configured Boolean symbol is, its
    /// `operands` read and fitted to a bool (EXPR-10, EXPR-20). In value
    /// code as in a graph it is the call by name with the same options,
    /// which evaluates every operand.
    fn configured_call(
        &mut self,
        form: Form,
        (identity, at): (OperatorRef, Location),
        (mut operands, entries, faulty): (Vec<Given>, Vec<Given>, bool),
    ) -> (ExprKind, Type) {
        match form {
            Form::Unary(operator) => self.negation(
                (operator, at),
                Some(identity),
                operands.remove(0),
                (entries, faulty, true),
                Some(&BOOL),
            ),
            Form::Binary(operator) => {
                let right = operands.remove(1);
                self.symbol(
                    (operator, at),
                    Some(identity),
                    (operands.remove(0), right),
                    (entries, faulty, true),
                    Some(&BOOL),
                )
            }
            Form::Named | Form::Slice | Form::Written => {
                unreachable!("a Boolean symbol has an operator token")
            }
        }
    }

    /// EXPR-6 and OPS-5: a graph gives every operand to the selected
    /// core identity. An unparenthesized chain gives a single pack.
    fn graph_logic(
        &mut self,
        form: Form,
        identity: OperatorRef,
        at: Location,
        node: &SourceUse,
        operands: Vec<SourceUse>,
    ) -> (ExprKind, Type) {
        let mark = self.mark();
        let reported = mark.results.diagnostics;
        let probing = self.modes.probing_logic();
        // EXPR-6: learn the whole tree's categories without recursively
        // retrying each inner connective's scalar flow. The real read below
        // keeps the graph phase and supplies each short-circuit path's facts.
        let nested_logic = operands.iter().any(|operand| {
            operand
                .operations()
                .any(|part| logical_operator(&part).is_some())
        });
        let mut given = self.with_position(Modes::PROBING_LOGIC, true, |typer| {
            typer.composed_operands(form, operands)
        });
        let scalar = given
            .iter()
            .all(|given| self.category(&given.value) == ValueCategory::Value);
        let scalar_flow = match form {
            Form::Binary(operator) if scalar => {
                self.results.diagnostics.len() != reported
                    || !self.flow.assigned().starts_with(mark.flow.assigned())
                    || self.flow.returned() != mark.flow.returned()
                    || self.guards_refine_later_operands(operator, &given)
            }
            _ => false,
        };
        if !probing && (nested_logic || scalar_flow) && self.may_reread() {
            self.take_back(mark, false);
            if let Form::Binary(operator) = form
                && scalar
            {
                let nodes = given.into_iter().map(Given::into_source);
                let sources: Vec<_> = nodes.collect();
                let (first, rest) = sources
                    .split_first()
                    .expect("a Boolean connective has operands");
                let first = self.read_source(first, Some(&BOOL));
                let value = rest.iter().fold(first, |left, right| {
                    self.scalar_logic(operator, left, right)
                });
                if links_bools(&value, operator, sources.len())
                    && let Some(selected) = self.scalar_selection(form, identity, at, sources)
                {
                    return selected;
                }
                return (value.kind, BOOL);
            }
            // A temporal outer form still reads scalar subtrees with their
            // own short-circuit facts, without letting those facts guard a
            // separate temporal operand. Unary forms retain their usual read.
            let sources = given.into_iter().map(Given::into_source).collect();
            given = self.composed_operands(form, sources);
        }
        if !scalar {
            let written = if matches!(form, Form::Unary(_)) {
                crate::selections::Form::Unary
            } else {
                crate::selections::Form::Binary
            };
            self.report_site(identity, node.at(), at, written, Some(&BOOL));
        }
        if self.results.diagnostics.len() != reported {
            // EXPR-6, ERR-12: a failed scalar Boolean probe still has a
            // value category, including a connective under `!`. Keep it so
            // an outer guard can reread it with its presence fact; retain
            // the probe's diagnostics until that guard-aware read.
            if probing && scalar {
                return self.call_logic(form, identity, at, given);
            }
            return (self.unselected(given, form), BOOL);
        }
        if given.iter().any(|given| {
            !whole(given.ty()) || self.category(&given.value) == ValueCategory::Unsettled
        }) {
            let arguments = given
                .into_iter()
                .map(|given| Argument {
                    parameter: None,
                    pack: None,
                    value: given.value,
                })
                .collect::<Vec<_>>();
            self.retain_read(Read::Logic, node.at(), node.view());
            let deferred = DeferredOperator {
                identity,
                list: node.at(),
                expected: Some(BOOL),
                generics: None,
                contextual: vec![false; arguments.len()],
                lifted: false,
                captured: false,
            };
            return (
                ExprKind::Call {
                    callee: Callee::DeferredOperator(Box::new(deferred)),
                    arguments,
                    form,
                    text: None,
                    braced: Vec::new(),
                    lifted: false,
                },
                BOOL,
            );
        }
        self.call_logic(form, identity, at, given)
    }

    /// The `operands` of a graph's connective, in source order. ERR-12: a
    /// connection that one of them tests against null is a T in those after
    /// it, which lowering wires in the branch of that test (EXPR-6, CTRL-2).
    fn composed_operands(&mut self, form: Form, operands: Vec<SourceUse>) -> Vec<Given> {
        let frame = self.flow.present().len();
        let given = operands
            .into_iter()
            .enumerate()
            .map(|(position, node)| {
                let value = self.read_source(&node, Some(&BOOL));
                if let Form::Binary(operator) = form
                    && self.in_composition()
                {
                    let facts = self.composed_presence(&value, operator);
                    self.flow.prove(facts);
                }
                Given::read(position, node, value)
            })
            .collect();
        self.flow.cut_facts(frame);
        given
    }

    /// ERR-12, EXPR-6: the connections that `operand` of a graph's `operator`
    /// proves present for the operands after it: by a null test of its own,
    /// under any `!`, or by those of a group of the same connective. These
    /// are the tests that lowering makes a branch of
    /// (`wire::lifting::guarded_logic`). An ordinary value's test guards no
    /// separate operand.
    fn composed_presence(&self, operand: &Expr, operator: BinaryOperator) -> Vec<super::Fact> {
        let core_call = |value: &Expr| match &value.kind {
            ExprKind::Call {
                callee: Callee::Candidate { module, .. },
                form,
                braced,
                ..
            } if Some(*module) == self.env.program.core() && braced.is_empty() => Some(*form),
            _ => None,
        };
        let mut tested = operand;
        let mut holds = operator == BinaryOperator::And;
        while core_call(tested) == Some(Form::Unary(UnaryOperator::Not))
            && let ExprKind::Call { arguments, .. } = &tested.kind
            && let [argument] = arguments.as_slice()
        {
            tested = &argument.value;
            holds = !holds;
        }
        if core_call(operand) == Some(Form::Binary(operator))
            && let ExprKind::Call { arguments, .. } = &operand.kind
        {
            return (arguments.iter())
                .flat_map(|argument| self.composed_presence(&argument.value, operator))
                .collect();
        }
        let (when_true, when_false) = self.null_tests(tested);
        let mut facts = if holds { when_true } else { when_false };
        facts.retain(|fact| {
            matches!(fact, super::Fact::Present(local)
                if self.flow.locals()[*local].category == ValueCategory::Connection)
        });
        facts
    }

    /// EXPR-6: a new presence fact can affect an operand only if it
    /// refers to the guarded binding. Other new facts retain the
    /// existing short-circuit reread.
    fn guards_refine_later_operands(&self, operator: BinaryOperator, operands: &[Given]) -> bool {
        let Some((_, guards)) = operands.split_last() else {
            return false;
        };
        guards.iter().enumerate().any(|(position, guard)| {
            let (when_true, when_false) = self.null_tests(&guard.value);
            let facts = if operator == BinaryOperator::And {
                when_true
            } else {
                when_false
            };
            facts.iter().any(|fact| {
                if self.flow.present().contains(fact) {
                    return false;
                }
                let super::Fact::Present(local) = fact else {
                    return true;
                };
                let declaration = self.flow.locals()[*local].at;
                operands[position + 1..].iter().any(|operand| {
                    let source = operand.source();
                    crate::body::walk::references(source.body(), source.used).any(|used| {
                        matches!(
                            self.env.program.binding_of(source.owner, used),
                            Some(Binding::Local { at, .. }) if *at == declaration
                        )
                    })
                })
            })
        })
    }

    /// Select an already-read Boolean form once its operands have types.
    pub(super) fn settle_logic(
        &mut self,
        form: Form,
        identity: OperatorRef,
        node: &SourceUse,
        arguments: &[Argument],
    ) -> Option<(ExprKind, Type)> {
        let (identity_at, span) = symbol(node)?;
        let operands = match form {
            Form::Binary(operator) if identity_at == CoreName::Binary(operator) => {
                logical_operands(node, operator)
            }
            Form::Unary(operator) if identity_at == CoreName::Unary(operator) => {
                vec![node.operand(Operand::Sole)?]
            }
            _ => return None,
        };
        let at = Location::new(self.env.file, span);
        let given = operands
            .into_iter()
            .zip(arguments)
            .enumerate()
            .map(|(position, (node, argument))| {
                Given::read(position, node.clone(), argument.value.clone())
            })
            .collect();
        Some(self.call_logic(form, identity, at, given))
    }

    fn call_logic(
        &mut self,
        form: Form,
        identity: OperatorRef,
        at: Location,
        given: Vec<Given>,
    ) -> (ExprKind, Type) {
        let what = match form {
            Form::Binary(operator) => format!("an operand of `{}`", operator.symbol()),
            Form::Unary(operator) => format!("the operand of `{}`", operator.symbol()),
            Form::Named | Form::Slice | Form::Written => {
                unreachable!("a Boolean symbol has an operator token")
            }
        };
        let reported = self.results.diagnostics.len();
        let given: Vec<_> = given
            .into_iter()
            .map(|mut given| {
                given.value = self.fit(given.value, &BOOL, &what);
                given
            })
            .collect();
        if self.results.diagnostics.len() != reported {
            return (self.unselected(given, form), BOOL);
        }
        // FN-6 and GEN-7: all-scalar wiring, including after instance
        // selection, keeps short-circuit reads and unary guard facts.
        if given
            .iter()
            .all(|given| self.category(&given.value) == ValueCategory::Value)
        {
            let sources = given.iter().map(|given| given.source().clone()).collect();
            if given.iter().all(|given| given.value.ty == BOOL)
                && let Some(selected) = self.scalar_selection(form, identity, at, sources)
            {
                return selected;
            }
            let mut operands = given.into_iter().map(|given| given.value);
            let first = operands.next().expect("a Boolean symbol has operands");
            let kind = match form {
                Form::Binary(operator) => {
                    operands
                        .fold(first, |left, right| scalar_link(operator, left, right))
                        .kind
                }
                Form::Unary(operator) => ExprKind::Unary {
                    operator,
                    operand: Box::new(first),
                },
                Form::Named | Form::Slice | Form::Written => {
                    unreachable!("a Boolean symbol has an operator token")
                }
            };
            return (kind, BOOL);
        }
        self.call_symbol(boolean_symbol(form, at), identity, given)
    }

    /// A symbol between two operands, as the call of the operator it
    /// stands for. `identity` is that operator, when the program has
    /// it; `entries` the configuration's entries, whether one of them
    /// was reported, and whether a configuration is written; `place`
    /// the type the symbol's place expects.
    ///
    /// The generics chapter: "A symbol is the call of its identity: its
    /// operands are read as that call's arguments are, the type its
    /// place expects is requested of the candidates (GEN-5), and its
    /// configuration gives the call's named arguments (EXPR-10)." The
    /// candidates of core's operators say what a symbol admits: NUM-1
    /// for numbers, OPS-1's table for the others, OPS-2 for the
    /// comparisons. "Every other pairing is a source rejection."
    ///
    /// An operand whose type is not known and a nullable one, whose
    /// payload needs its guard, are not judged here, and neither is a
    /// test against `null`: the symbol is then recorded as it is
    /// written. An operand that is a generic parameter has the
    /// operations its declaration requires (GEN-7).
    /// The generics chapter: "null presence checks ... have their own
    /// language rules; token shape alone does not make them extensible
    /// candidate calls."
    pub(super) fn symbol(
        &mut self,
        operator: (BinaryOperator, Location),
        identity: Option<OperatorRef>,
        operands: (Given, Given),
        written: (Vec<Given>, bool, bool),
        place: Option<&Type>,
    ) -> (ExprKind, Type) {
        self.with_given_entries(|typer| {
            typer.read_symbol(operator, identity, operands, written, place)
        })
    }

    fn read_symbol(
        &mut self,
        (operator, at): (BinaryOperator, Location),
        identity: Option<OperatorRef>,
        (mut left, mut right): (Given, Given),
        (entries, faulty, configured): (Vec<Given>, bool, bool),
        place: Option<&Type>,
    ) -> (ExprKind, Type) {
        use BinaryOperator as Op;
        self.type_pack_operand(&mut left);
        self.type_pack_operand(&mut right);
        let comparison = matches!(
            operator,
            Op::Equal | Op::NotEqual | Op::Less | Op::LessEqual | Op::Greater | Op::GreaterEqual
        );
        let logic = matches!(operator, Op::And | Op::Or);
        let symbol = Symbol {
            form: Form::Binary(operator),
            text: operator.symbol(),
            at,
            rule: if operator == Op::Membership {
                "EXPR-21"
            } else if comparison || matches!(operator, Op::Compare) {
                "OPS-2"
            } else if logic {
                "OPS-5"
            } else {
                "OPS-1"
            },
            // What the symbol gives when no candidate is selected: a
            // comparison is a bool whichever candidate it is, and so is a
            // Boolean form.
            unjudged: if comparison || logic || operator == Op::Membership {
                BOOL
            } else {
                Type::Unknown
            },
            place: place.filter(|place| !no_context(place)).cloned(),
        };
        // A nullable operand of `==` or `!=` is a test of presence, or a
        // comparison this pass does not judge. Of any other symbol it
        // is an operand as another is: no candidate takes one, unless a
        // module declares it, and the symbol is then rejected (ERR-12).
        // An operand whose type is known only in part says nothing of
        // the candidates either: a call that leaves a generic parameter
        // for its place to say, `repeat(1)`.
        let equality = matches!(operator, Op::Equal | Op::NotEqual);
        // EXPR-19, TYPE-14: `null` is written as it stands only in a
        // presence check. Beside any other symbol, or a configured one, it
        // is an argument of the call, typed by the candidate's parameter,
        // and a `T?` beside it in a configured one is an argument too.
        let presence = equality && !configured;
        let beside_null =
            configured && (written_null(left.source()) || written_null(right.source()));
        // ERR-2: a tag takes its type from the candidate just like a
        // contextual literal. Only a written null tests presence.
        let stands_alone = |operand: &Given| presence && written_null(operand.source());
        // GEN-7: an operand that is a generic parameter of the enclosing
        // declaration has the operations its requirements state:
        // `lhs + rhs` under `requires add_(T, T) -> T`.
        if !configured
            && !faulty
            && let Some(operator) = identity
            && let Some(result) = self.required(operator, &[&left, &right], (None, place), None)
        {
            self.report_per_instance(symbol.at);
            return self.call_required(
                operator,
                result,
                vec![left, right],
                Vec::new(),
                (symbol.form, symbol.at),
            );
        }
        let as_written = |operand: &Given| {
            stands_alone(operand)
                || !operand.by_place
                    && self.listed_value(&operand.value).is_none()
                    && match &operand.value.ty {
                        Type::Nullable(payload) if beside_null => open(payload) || !whole(payload),
                        // TYPE-8: mixed box equality compares the exact
                        // contained types without selecting a payload operator.
                        Type::Nullable(_) | Type::Scalar(Scalar::Any) => equality,
                        ty => unjudged_operand(ty) || !whole(ty),
                    }
        };
        let blocked = as_written(&left) || as_written(&right);
        // A graph operand may gain its type during instance selection
        // (GEN-7). Keep the identity when only the types of already-read
        // operands prevent selection, and leave intrinsic forms alone.
        if self.modes.graph()
            && !faulty
            && let Some(identity) = identity
            && (blocked || self.pending_brace(&left.value) || self.pending_brace(&right.value))
            && [&left, &right].into_iter().all(|operand| {
                (!operand.by_place || self.pending_brace(&operand.value))
                    && !stands_alone(operand)
                    && (!as_written(operand) || !whole(&operand.value.ty))
            })
        {
            let operands = [left.source().at(), right.source().at()];
            for (operand, at) in [&left, &right].into_iter().zip(operands) {
                self.retain_read(Read::Symbol, at, operand.source().view());
            }
            let (left, right) = self.operands_as_written(left, right, false);
            return (
                ExprKind::DeferredBinary {
                    operator,
                    identity,
                    at,
                    expected: symbol.place.map(Box::new),
                    lifted: self.modes.lifts_call(at),
                    operands,
                    configuration: self.deferred_configuration(entries),
                    left: Box::new(left),
                    right: Box::new(right),
                },
                symbol.unjudged,
            );
        }
        let Some(identity) = identity.filter(|_| !blocked) else {
            let (left_node, right_node) = (left.source().clone(), right.source().clone());
            // `==` or `!=` of two values that are no test of presence.
            let compared =
                equality && !faulty && !written_null(&left_node) && !written_null(&right_node);
            // OPS-12, GEN-5: a candidate a program declares for the pair
            // as it stands, a `T?` or a result whole, is selected before
            // the payloads are compared (EXPR-19, ERR-15).
            if compared
                && let Some(identity) = identity
                && [&left, &right]
                    .into_iter()
                    .any(|operand| matches!(operand.value.ty, Type::Nullable(_)))
            {
                let mut given = vec![left.clone()];
                given.extend(entries.iter().cloned());
                given.push(right.clone());
                // OPS-2, GEN-5: a configured comparison is an operator
                // call. A failed selection must keep its diagnostic.
                if configured {
                    return self.call_symbol(symbol, identity, given);
                }
                if let Some(selected) = self.declared_selection(&symbol, identity, given) {
                    return selected;
                }
            }
            // The operands as the symbol was given them, for selection.
            let given = [left.clone(), right.clone()];
            let mark = self.mark();
            let (left, right) = self.operands_as_written(left, right, presence);
            // ERR-15: a result "compared with `null`, where T is not
            // nullable, ... expects the `T?`", and where T is nullable
            // the T; beside any other operand that is no result, the T.
            let (left_type, right_type) = (left.ty.clone(), right.ty.clone());
            // OPS-2: judged with the operands as they are read, a
            // result's payload included (ERR-15), before that payload is
            // read. A pair that is no values of one type is for the
            // candidates to take, as any call's is (OPS-1, GEN-5): its
            // reading here is taken back, and its operands are read as
            // they were given, so that a result is taken whole where a
            // candidate takes one (ERR-15), with no read of its payload,
            // and a written operand is read as the candidate's parameter
            // (EXPR-8).
            if compared
                && !self.nullable_pairing(
                    &symbol,
                    (&left_node, &operand_type(&left_type, &right_type)),
                    (&right_node, &operand_type(&right_type, &left_type)),
                )
            {
                return self.called_as_given(mark, symbol, identity, given, entries);
            }
            let left = self.operand_form(left, &right_type, written_null(&right_node));
            let right = self.operand_form(right, &left_type, written_null(&left_node));
            // TYPE-14: beside a value that is never null this is no presence
            // check, and the `null` is an argument of `eq_` or `ne_`.
            if presence
                && !faulty
                && self.null_beside_plain(
                    symbol.at,
                    (&left_node, &left, &left_type),
                    (&right_node, &right, &right_type),
                )
            {
                let identity =
                    identity.or_else(|| self.symbol_operator(operator.identity(), symbol.at));
                return self.called_as_given(mark, symbol, identity, given, entries);
            }
            if !configured {
                let kind = ExprKind::Binary {
                    operator,
                    left: Box::new(left),
                    right: Box::new(right),
                    test_candidates: self.env.test_candidates,
                };
                return (kind, symbol.unjudged);
            }
            let mut given = vec![Given::read(0, left_node, left)];
            given.extend(entries);
            given.push(Given::read(1, right_node, right));
            return (self.unselected(given, symbol.form), symbol.unjudged);
        };
        let mut given = vec![left];
        given.extend(entries);
        given.push(right);
        if faulty {
            return (self.unselected(given, symbol.form), symbol.unjudged);
        }
        self.call_symbol(symbol, identity, given)
    }

    /// GEN-7, EXPR-9: braces already identify a set or dictionary, but a
    /// graph entry can still determine its type. An empty literal waiting
    /// only for a candidate's parameter must go through selection now.
    fn pending_brace(&self, value: &Expr) -> bool {
        matches!(
            (&value.kind, &value.ty),
            (ExprKind::Sequence(_), Type::Set(_)) | (ExprKind::Pairs(_), Type::Dict { .. })
        ) && !whole(&value.ty)
            && super::shared_packs::waiting_for_part(self, value)
    }

    /// Select a graph symbol once its operands have settled (GEN-5, GEN-7).
    /// Keep the operand HIR in written order and reuse the source selection.
    pub(super) fn settle_symbol(&mut self, kind: &ExprKind) -> Option<(ExprKind, Type)> {
        let (ExprKind::DeferredNegation { at, lifted, .. }
        | ExprKind::DeferredBinary { at, lifted, .. }) = kind
        else {
            return None;
        };
        // GEN-10b: replay includes the pending configuration as well as
        // selection. The call at this token must keep the same allowance.
        self.with_position(Modes::LIFTED_CALL, lifted.then_some(*at), |typer| {
            typer.with_symbol_limit(*at, |typer| typer.read_deferred_symbol(kind))
        })
        .unwrap_or(Some((ExprKind::Unread, Type::Unknown)))
    }

    fn read_deferred_symbol(&mut self, kind: &ExprKind) -> Option<(ExprKind, Type)> {
        match kind {
            ExprKind::DeferredNegation {
                operator,
                identity,
                at,
                expected,
                operand_at,
                configuration,
                operand,
                // `settle_symbol` has set the place it stands for.
                lifted: _,
            } if whole(&operand.ty) => {
                let mut only =
                    Given::read(0, self.symbol_operand(*operand_at)?, (**operand).clone());
                let entries = self.settle_configuration(*identity, configuration)?;
                if *operator == UnaryOperator::Not {
                    only.value = self.fit(only.value, &BOOL, "the operand of `!`");
                    let given = (vec![only], entries, false);
                    return Some(self.configured_call(
                        Form::Unary(*operator),
                        (*identity, *at),
                        given,
                    ));
                }
                Some(self.negation(
                    (*operator, *at),
                    Some(*identity),
                    only,
                    (entries, false, !configuration.is_empty()),
                    expected.as_deref(),
                ))
            }
            ExprKind::DeferredBinary {
                operator,
                identity,
                at,
                expected,
                operands,
                configuration,
                left,
                right,
                // `settle_symbol` has set the place it stands for.
                lifted: _,
            } if whole(&left.ty) && whole(&right.ty) => {
                let mut left = Given::read(0, self.symbol_operand(operands[0])?, (**left).clone());
                let mut right =
                    Given::read(1, self.symbol_operand(operands[1])?, (**right).clone());
                let entries = self.settle_configuration(*identity, configuration)?;
                if matches!(operator, BinaryOperator::And | BinaryOperator::Or) {
                    let what = format!("an operand of `{}`", operator.symbol());
                    left.value = self.fit(left.value, &BOOL, &what);
                    right.value = self.fit(right.value, &BOOL, &what);
                    let given = (vec![left, right], entries, false);
                    return Some(self.configured_call(
                        Form::Binary(*operator),
                        (*identity, *at),
                        given,
                    ));
                }
                Some(self.symbol(
                    (*operator, *at),
                    Some(*identity),
                    (left, right),
                    (entries, false, !configuration.is_empty()),
                    expected.as_deref(),
                ))
            }
            _ => None,
        }
    }

    /// GEN-7: the written operand a deferred symbol kept when it was read.
    fn symbol_operand(&self, at: Location) -> Option<SourceUse> {
        Some(self.retained_operand(Read::Symbol, at)?.retain())
    }

    /// Keep the EXPR-10 options without retaining a tentative reading
    /// whose locals and flow were already rolled back. Each option's
    /// written source stays in the typer's records.
    fn deferred_configuration(&mut self, entries: Vec<Given>) -> Vec<DeferredOption> {
        entries
            .into_iter()
            .filter_map(|given| {
                let name = given.key.name()?.to_string();
                let at = given.source().at();
                self.retain_read(Read::Option, at, given.source().view());
                Some(DeferredOption {
                    name,
                    at,
                    value: (!given.retried).then_some(given.value),
                })
            })
            .collect()
    }

    /// Restore the original EXPR-10 options for ordinary candidate selection.
    fn settle_configuration(
        &mut self,
        operator: OperatorRef,
        configuration: &[DeferredOption],
    ) -> Option<Vec<Given>> {
        if configuration.is_empty() {
            return Some(Vec::new());
        }
        let Detail::Callable(public) =
            &self.env.program.modules[operator.module].details[operator.declaration]
        else {
            return None;
        };
        let declaring = self.requirement_candidates(operator, true);
        let options = options_of(public, &declaring);
        self.index_instance_locals();
        configuration
            .iter()
            .map(|entry| {
                let node = self.retained_operand(Read::Option, entry.at)?.retain();
                let key = options.name_key(&entry.name, true);
                Some(match &entry.value {
                    Some(value) => Given {
                        constant: None,
                        key,
                        by_place: typed_by_place(&node),
                        alone: None,
                        by_function: false,
                        type_evidence: true,
                        gives_on: None,
                        dependent_callback: None,
                        node: Some(node.clone()),
                        value: value.clone(),
                        explicit: None,
                        retried: false,
                        spelled: None,
                        symbolic_place: None,
                    },
                    None => self.give(key, node),
                })
            })
            .collect()
    }

    /// OPS-12, GEN-5: `==` or `!=` of a pair, selected as any call is,
    /// where that selects, at any depth, a candidate a program declares:
    /// `eq_(Grade?, Grade?)`, or core's `ne_<T>` answered by it. Where
    /// candidates tie on the pair, that is reported as for any call
    /// (`operator.ambiguous`). A selected candidate takes each nullable
    /// operand whole, as a `T?` (TYPE-14), and stands with what its call
    /// reports, a requirement's (GEN-16). The selection is tentative and
    /// is taken back where it selects only core's candidates, one that
    /// reads a nullable operand's payload, or none: the pair is then
    /// compared as OPS-2 has it, by its payloads.
    /// Only where the program declares a value candidate of the symbol's
    /// operator, `eq_` or `compare_`.
    fn declared_selection(
        &mut self,
        symbol: &Symbol,
        identity: OperatorRef,
        given: Vec<Given>,
    ) -> Option<(ExprKind, Type)> {
        let program = self.env.program;
        let core = program.core();
        let operators: Vec<OperatorRef> = std::iter::once(identity)
            .chain(self.selection.identity(program, "eq_"))
            .chain(self.selection.identity(program, "compare_"))
            .collect();
        let declared = operators.into_iter().any(|operator| {
            self.value_candidates(operator)
                .into_iter()
                .any(|(module, _, _)| Some(module) != core)
        });
        if !declared {
            return None;
        }
        let mark = self.mark();
        let reported = mark.results.diagnostics;
        let before = self.results.selections().len();
        // The two written operands, the first given and the last, by
        // where each is written; the options between them are not judged.
        let nullable = |operand: &Given| matches!(operand.value.ty, Type::Nullable(_));
        let operands: Vec<Location> = [given.first(), given.last()]
            .into_iter()
            .flatten()
            .filter(|operand| nullable(operand))
            .map(|operand| operand.value.at)
            .collect();
        let Some((kind, ty)) = self.try_call_symbol(symbol.clone(), identity, given) else {
            return Some((ExprKind::Unread, Type::Unknown));
        };
        // TYPE-14: the candidate takes each nullable operand whole, a
        // `T?` still; one that reads its payload is a payload comparison.
        let selected = matches!(
            &kind,
            ExprKind::Call {
                callee: Callee::Candidate {
                    module,
                    requirements,
                    ..
                },
                arguments,
                lifted: false,
                ..
            } if !super::part_equalities::of_core(program, *module, requirements)
                && operands.iter().all(|at| arguments.iter().any(|argument| {
                    argument.value.at == *at && matches!(argument.value.ty, Type::Nullable(_))
                }))
        );
        let tied = self.results.diagnostics.as_slice()[reported..]
            .iter()
            .any(|diagnostic| diagnostic.code == Code::Catalogued(codes::OPERATOR_AMBIGUOUS));
        // A selected candidate stands with what its call reports: a
        // requirement whose structural `==` selects nothing (GEN-16).
        // GEN-7b, GEN-16b: a deferred selection of the whole pair
        // must reach its instance. An unread call alone is not evidence.
        let deferred = self.results.selections()[before..]
            .iter()
            .any(|call| call.operator == identity && call.name == symbol.at);
        if tied || selected || deferred {
            return Some((kind, ty));
        }
        // GEN-7e: a call left to the instances is compared again in each.
        let waits = self.results.diagnostics.len() == reported
            && matches!(
                &kind,
                ExprKind::Call {
                    callee: Callee::Unread,
                    ..
                }
            );
        self.take_back(mark, false);
        if waits {
            self.results.defer_type_fit();
        }
        None
    }

    /// OPS-2: "`==` and `!=` compare two values of one type ... Every
    /// other pairing is a source rejection" (OPS-1). True where `==` of a
    /// `T?` and a value takes them as values of one type: the other is a
    /// `T`, a `T?` or a value of either (TYPE-14), and what `==` selects
    /// for a nullable operand's payload is then recorded for the target
    /// ([`Typer::note_equality`]). True too where the pair is not judged
    /// here: no operand is nullable, one is of no whole type, or both
    /// are results (ERR-2). The operands are judged as they are read, a
    /// result's payload included (ERR-15). False for any other pair,
    /// which the operator's candidates are to take (GEN-5): a result
    /// whose payload is itself a result beside a `T?` among them.
    fn nullable_pairing(
        &mut self,
        symbol: &Symbol,
        (left_node, left): (&SourceUse, &Type),
        (right_node, right): (&SourceUse, &Type),
    ) -> bool {
        let nullable = |ty: &Type| matches!(ty, Type::Nullable(_));
        let result = |ty: &Type| matches!(ty, Type::Result { .. });
        if !(nullable(left) || nullable(right))
            || !whole(left)
            || !whole(right)
            || (result(left) && result(right))
        {
            return true;
        }
        if !self.equal_pair((left, left_node), (right, right_node)) {
            return false;
        }
        // OPS-2: a `T?` beside a `T` or a `T?` is equal where both are
        // null or both hold equal values, the payloads compared by what
        // `==` selects for their type. TYPE-3: of two types, a `Fill?`
        // beside an `Event?`, that is the one that takes the other.
        let compared = if self.admits(left, right) {
            [Some(left), None]
        } else if self.admits(right, left) {
            [Some(right), None]
        } else {
            [Some(left), Some(right)]
        };
        for ty in compared.into_iter().flatten() {
            if let Type::Nullable(payload) = ty {
                if self.env.dependent_part(payload) {
                    // GEN-7 (I1), GEN-13: the payload's `==` is selected
                    // with the instance's arguments. Each instance reads this
                    // comparison again to record it.
                    self.env.program.defer_to_instances(
                        self.env.declaration.typing_owner(),
                        (left_node.owner, left_node.used),
                        crate::obligations::Entry::Select,
                        symbol.at,
                    );
                }
                self.note_equality((**payload).clone());
                // GEN-5, FN-17: not while an enclosing call's candidates
                // are ranked; the selected reading checks it, a kept
                // lambda's replay included.
                if !self.modes.defer_parts() {
                    self.check_parts(ty, symbol.at);
                }
            }
        }
        true
    }

    /// True where a value of `left` and one of `right` are values of one
    /// type for `==` (OPS-2, TYPE-14): either is a value of the other,
    /// or one is a tuple written out whose entries take the positions of
    /// the other's tuple, or its payload's, as they are read expecting
    /// them (EXPR-8): `(1, "x")` beside a `tuple<f64, str>?`, and not
    /// `(typed, 1)` with `typed` a `tuple<f64, str>` beside a
    /// `tuple<tuple<i64, str>, i64>?`. Any other pair, two numbers of
    /// different types included, is the candidates' to take (GEN-5).
    fn equal_pair(
        &mut self,
        (left, left_node): (&Type, &SourceUse),
        (right, right_node): (&Type, &SourceUse),
    ) -> bool {
        if self.admits(left, right) || self.admits(right, left) {
            return true;
        }
        for (node, other) in [(left_node, right), (right_node, left)] {
            let beside = match other {
                Type::Tuple(_) => Some(other.clone()),
                _ => tuple_beside(other),
            };
            if written_tuple(node)
                && let Some(tuple) = beside
            {
                return self.reads_as(node, &tuple);
            }
        }
        false
    }

    /// True where `node` read as a value of `ty` reports nothing and
    /// comes to `ty`. The reading is taken back.
    fn reads_as(&mut self, node: &SourceUse, ty: &Type) -> bool {
        let mark = self.mark();
        let value = self.read_source(node, Some(ty));
        let fits = self.results.diagnostics.len() == mark.results.diagnostics && value.ty == *ty;
        self.take_back(mark, true);
        fits
    }

    /// The call an equality stands for, of its operands as they were given:
    /// what was read of them since `mark` is taken back (OPS-1, GEN-5).
    fn called_as_given(
        &mut self,
        mark: super::typer::Mark,
        symbol: Symbol,
        identity: Option<OperatorRef>,
        [left, right]: [Given; 2],
        entries: Vec<Given>,
    ) -> (ExprKind, Type) {
        self.take_back(mark, false);
        let mut given = vec![left];
        given.extend(entries);
        given.push(right);
        let Some(identity) = identity else {
            self.results.diagnostics.emit(error(
                Category::Operator,
                codes::OPERATOR_NO_CANDIDATE,
                symbol.at,
                format!("`{}` has no candidates", symbol.text),
                "OPS-2",
            ));
            return (self.unselected(given, symbol.form), symbol.unjudged);
        };
        self.call_symbol(symbol, identity, given)
    }

    /// TYPE-14: true for a `null` beside an operand that is never null,
    /// `i == null` for an `i64`, which is no presence check. Each operand
    /// is given with the form the comparison takes and the type it has as
    /// written: a result, and a checked temporal read, take their `T?`
    /// (ERR-14, ERR-15). A binding a test has refined is still declared a
    /// `T?` (ERR-12). A generic parameter is no nullable, whatever a call
    /// gives it, and is judged where its declaration is read (GEN-7). What
    /// an operator gives there is left to each instance, which compares the
    /// type its selected candidate gives (GEN-7 I3).
    fn null_beside_plain(
        &self,
        at: Location,
        left: (&SourceUse, &Expr, &Type),
        right: (&SourceUse, &Expr, &Type),
    ) -> bool {
        let (_, operand, written) = match (written_null(left.0), written_null(right.0)) {
            (true, false) => right,
            (false, true) => left,
            _ => return false,
        };
        // EXPR-34: a struct that is proved says nothing of null. The read
        // inside says whether a test has refined a `T?`.
        let operand = match &operand.kind {
            ExprKind::ProvedStruct(read) => read,
            _ => operand,
        };
        let refined = matches!(
            operand.kind,
            ExprKind::Narrowed(_) | ExprKind::DeferredPresent(_) | ExprKind::PresentChild(_)
        );
        // ERR-14, ERR-15: the operand may already have taken its nullable
        // form here, including when the checked read is inside a direct call.
        if refined
            || matches!(operand.kind, ExprKind::OrNull { .. })
            || self.takes_nullable_form(operand)
            || !never_null(written)
        {
            return false;
        }
        if !self.env.instance().is_empty() {
            return never_null(&operand.ty) && !self.declared_optional_input(operand);
        }
        // GEN-7: what an operator gives is each instance's to select, and
        // one may select a candidate that gives a `T?` or a result.
        match self.provisional_type(operand, 0) {
            Some(settled) if !never_null(&settled) => {
                let node = if written_null(left.0) {
                    right.0
                } else {
                    left.0
                };
                self.leave_result_use(node, at);
                false
            }
            settled => never_null(settled.as_ref().unwrap_or(&operand.ty)),
        }
    }

    /// An operand `value` of `==` or another symbol recorded as it is
    /// written, beside `other`, in the form its place takes: a result
    /// compared with `null` (`null_beside`) takes the form ERR-15 gives
    /// that comparison; one beside an operand that is no result, its T
    /// ("An operand of an operator expects the T where the operator's
    /// candidates take one"); beside a result, itself, as `==` of two
    /// results takes them whole (ERR-2).
    pub(super) fn operand_form(&mut self, value: Expr, other: &Type, null_beside: bool) -> Expr {
        if null_beside {
            return self.compared_with_null(value, None);
        }
        if !matches!(value.ty, Type::Result { .. })
            || matches!(other, Type::Result { .. })
            || no_context(other)
        {
            return value;
        }
        self.received(value, |_| false)
    }

    /// The operands of a symbol that is recorded as it is written, each
    /// read where it stands.
    ///
    /// TYPE-7: `.member` "names a member of the enum type its position
    /// expects": beside an operand, that operand's. "Parentheses select
    /// grouping" (EXPR-1): `(.buy)` is `.buy`. A `null` beside an
    /// operand is of that operand's type when it is nullable; beside
    /// any other, what it is of is not known here. So an operand whose
    /// first reading was taken back is read again with the other's
    /// type before it.
    fn operands_as_written(&mut self, left: Given, right: Given, presence: bool) -> (Expr, Expr) {
        let left = self.operand_beside(left, &right.value.ty);
        let right = self.operand_beside(right, &left.value.ty);
        let left_null = presence && written_null(left.source());
        let right_null = presence && written_null(right.source());
        // An operand read again: as the other's type where it takes its
        // type from it, and with nothing expected of it where it does
        // not, so that what it leaves unresolved is reported
        // (`generic.unresolved` for the `repeat(1)` of
        // `repeat(1) == repeat(2)`).
        //
        // `other` is the other operand's type where it has been read,
        // and `None` where it has not yet. A sequence or a tuple
        // written out beside an operand whose type is not known has
        // nothing to be read as, and that is the other operand's doing:
        // nothing is reported of it (ERR-9). So `eval f(...) == []` says
        // nothing of its `[]` while `eval` is not read.
        let reread = |this: &mut Self, operand: &Given, other: Option<&Type>, null_beside: bool| {
            let inner = operand.source().ungrouped();
            if null_beside
                && (inner.projection()
                    || operand.value.ty.is_untold() && (inner.block() || inner.conditional()))
            {
                this.read_source_with_fit(operand.source(), None, ExpressionFit::NullTest)
            } else if inner.result_tag().is_some() {
                this.read_source(operand.source(), result_beside(presence, other))
            } else if takes_its_type(operand.source()) {
                let expected = beside(operand.source(), other.unwrap_or(&Type::Unknown));
                this.read_source(operand.source(), Some(&expected))
            } else if operand.by_place
                && let Some(payload) =
                    other.and_then(|other| written_beside(operand.source(), other))
                && whole(&payload)
                && !open(&payload)
                && (!matches!(payload, Type::Tuple(_))
                    || this.takes_shape(operand.source(), &payload))
                && this.reads_as(operand.source(), &payload)
            {
                // TYPE-14, EXPR-5, EXPR-8, EXPR-9: "A `T` is a value where
                // a `T?` is expected", and `==` compares two values of one
                // type (OPS-2): a tuple written out beside a `T?` of a
                // tuple that takes its shape and reads as it is read as it, so its
                // entries are fitted to the positions (a `null` among
                // them included). So is a list, a set or a dictionary
                // written out beside a `T?` of its kind: `xs == []`.
                // Beside a tuple's delta a tuple is read as the delta's
                // `updated`, which that takes (TYPE-16d).
                let value = this.read_source(operand.source(), Some(&payload));
                match other {
                    Some(Type::Nullable(whole)) => super::fit::as_tuple_delta(value, whole),
                    _ => value,
                }
            } else if operand.by_place && other.is_some_and(open) {
                this.read_source(operand.source(), Some(&Type::Unknown))
            } else {
                this.read_source(operand.source(), None)
            }
        };
        match (left.retried, right.retried) {
            (false, false) => (left.value, right.value),
            (false, true) => {
                let right = reread(self, &right, Some(&left.value.ty), left_null);
                (left.value, right)
            }
            (true, false) => {
                let left = reread(self, &left, Some(&right.value.ty), right_null);
                (left, right.value)
            }
            // One that takes its type from the other is read after it.
            (true, true) if takes_its_type(left.source()) && !takes_its_type(right.source()) => {
                let right = reread(self, &right, None, left_null);
                let left = reread(self, &left, Some(&right.ty), right_null);
                (left, right)
            }
            (true, true) => {
                let left = reread(self, &left, None, right_null);
                let right = reread(self, &right, Some(&left.ty), left_null);
                (left, right)
            }
        }
    }

    /// True where `node`, a tuple written out, can take the shape of `ty`:
    /// `ty` is a tuple of as many positions, and each entry that is
    /// itself written out takes its position's shape in turn. A `null` or
    /// any other entry takes the position's type. A sequence or braces
    /// entry counts where it reads, expecting the position's type, to
    /// that type with nothing reported (`reads_as`): `[1]` at a `list<f64>`
    /// or a `list<i64, 1>` position. One that does not fit leaves the
    /// tuple read as written, with its own rejection: `(null, 3, 4)`
    /// beside a two-position payload, or `([null], 4)` beside a
    /// dictionary position (TYPE-14, EXPR-8, EXPR-9). A sequence that is
    /// no tuple's entry is `written_collection`'s.
    fn takes_shape(&mut self, node: &SourceUse, ty: &Type) -> bool {
        let node = node.ungrouped();
        if !written_tuple(&node) {
            return false;
        }
        // TYPE-16d: a tuple's delta takes the shape of its `updated`.
        if let Some(payload) = super::fit::delta_payload(ty) {
            return self.takes_shape(&node, &payload);
        }
        let Type::Tuple(positions) = ty else {
            return false;
        };
        let entries: Vec<_> = node.view().entries().map(Written::retain).collect();
        if entries.len() != positions.len() {
            return false;
        }
        for (entry, position) in entries.iter().zip(positions) {
            let position = match position {
                Type::Nullable(inner) => inner,
                position => position,
            };
            let fits = match entry.ungrouped().view().aggregate() {
                None => true,
                Some(Aggregate::Product) => self.takes_shape(entry, position),
                Some(_) => self.reads_as(entry, position),
            };
            if !fits {
                return false;
            }
        }
        true
    }

    /// An operand of a symbol, read as an argument is: with nothing
    /// expected of it. A reading that reports nothing and settles no
    /// whole type is taken back, as one of an operand with no type of
    /// its own is, and the operand is read again: as the selected
    /// candidate's parameter, or where the symbol is recorded as it is
    /// written, by [`Typer::operands_as_written`].
    pub(super) fn operand(&mut self, position: usize, node: SourceUse) -> Given {
        self.operand_with_fit(position, node, ExpressionFit::Value)
    }

    fn operand_with_fit(&mut self, position: usize, node: SourceUse, fit: ExpressionFit) -> Given {
        if let Some(given) = self.sliced_operand(&Key::Position(position), &node) {
            return given;
        }
        let mark = self.mark();
        let value = self.read_source_with_fit(&node, Some(&Type::Unknown), fit);
        let by_place = typed_by_place(&node);
        let retried = (by_place || !whole(&value.ty))
            && self.results.diagnostics.len() == mark.results.diagnostics
            && self.may_reread();
        let clean = self.results.diagnostics.len() == mark.results.diagnostics;
        let alone = (clean && !by_place && !retried)
            .then(|| self.alone(&node, &value))
            .flatten();
        if retried {
            self.take_back(mark, true);
        }
        Given {
            constant: None,
            key: Key::Position(position),
            by_place,
            alone,
            by_function: false,
            type_evidence: true,
            gives_on: None,
            dependent_callback: None,
            value,
            explicit: None,
            spelled: None,
            symbolic_place: None,
            retried,
            node: Some(node.clone()),
        }
    }

    /// GEN-19: select the call of core's `identity` that a dot or brackets
    /// denote.
    pub(super) fn call_part(
        &mut self,
        (operator, identity): (OperatorRef, &'static str),
        given: Vec<Given>,
        at: Location,
        expected: Option<&Type>,
    ) -> (ExprKind, Type) {
        let written = given[0].source().parent().map_or(at, |source| source.at());
        self.report_site(
            operator,
            written,
            at,
            crate::selections::Form::Named,
            expected,
        );
        let symbol = Symbol {
            form: Form::Named,
            text: identity,
            at,
            rule: "GEN-19",
            unjudged: Type::Unknown,
            place: expected.filter(|ty| !no_context(ty)).cloned(),
        };
        self.call_symbol(symbol, operator, given)
    }

    /// EXPR-33: the call of `operator`, core's `make_set_` or `make_dict_`
    /// called `name`, that a literal at `at` is. `literal` is its type as
    /// the literal alone, and `place` the one expected of it (GEN-5).
    pub(super) fn call_of_literal(
        &mut self,
        name: &'static str,
        operator: OperatorRef,
        given: Vec<Given>,
        at: Location,
        literal: &Type,
        place: Option<&Type>,
    ) -> (ExprKind, Type) {
        let symbol = Symbol {
            form: Form::Written,
            text: name,
            at,
            rule: "EXPR-33",
            unjudged: literal.clone(),
            place: place.cloned(),
        };
        self.call_symbol(symbol, operator, given)
    }

    /// GEN-19f: the call of core's `slice` that a slice at `at` is.
    /// `unjudged` is its type where no candidate is selected, and `place`
    /// the one expected of it (GEN-5).
    pub(super) fn call_of_slice(
        &mut self,
        at: Location,
        given: Vec<Given>,
        unjudged: Type,
        place: Option<&Type>,
    ) -> (ExprKind, Type) {
        let name = CoreName::Slice.identity();
        let Some(operator) = self.symbol_operator(name, at) else {
            return (self.unselected(given, Form::Slice), unjudged);
        };
        self.report_site(operator, at, at, crate::selections::Form::Named, place);
        let symbol = Symbol {
            form: Form::Slice,
            text: name,
            at,
            rule: "EXPR-35",
            unjudged,
            place: place.cloned(),
        };
        self.call_symbol(symbol, operator, given)
    }

    /// The operator of core's module that a symbol stands for, by its
    /// name: `add_` for `+`. GEN-4 and UNIT-3 apply to symbol calls too.
    pub(super) fn symbol_operator(
        &mut self,
        name: &'static str,
        at: Location,
    ) -> Option<OperatorRef> {
        let program = self.env.program;
        let identity = self.selection.identity(program, name)?;
        let core = &program.modules[identity.module];
        let declaration = &core.declarations[identity.declaration];
        // Compare unit identity, not path: a colliding rejection-case
        // file owner (`application core`, TST-20) shares path `core`
        // without belonging to Core's module (UNIT-3, GEN-4).
        if !std::ptr::eq(core, self.env.module) && !declaration.is_public() {
            self.results.diagnostics.emit(
                error(
                    Category::Operator,
                    codes::OPERATOR_NO_CANDIDATE,
                    at,
                    format!("this symbol calls `{name}`, which is private to module `core`"),
                    "GEN-4",
                )
                .with_related(declaration.at, "declared here"),
            );
            return None;
        }
        Some(identity)
    }

    /// The entries of a symbol's configuration, `{zero: .error}`, each
    /// read as a named argument of a call of `operator`, and whether
    /// one of them was reported or is of no known type.
    ///
    /// EXPR-10: "Bind these arguments to the same core identity as the
    /// named arguments of a call of it: to the operator's parameters
    /// and the options its candidates declare (GEN-6), with their
    /// roles, defaults, and ordinary argument checks."
    pub(super) fn configuration(
        &mut self,
        symbol: &str,
        config: &SourceUse,
        operator: OperatorRef,
    ) -> (Vec<Given>, bool) {
        let program = self.env.program;
        let Some(Detail::Callable(public)) = program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return (Vec::new(), true);
        };
        let declaring = self.requirement_candidates(operator, true);
        let options = options_of(public, &declaring);
        let reported = self.results.diagnostics.len();
        let mut names: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut given = Vec::new();
        for (name, value) in config.configuration() {
            let text = name.text.as_ref();
            let at = Location::new(self.env.file, name.span);
            let key = options.name_key(text, true);
            // Ordinary public parameters are supplied by the operands.
            // A configuration parameter or generic value parameter of
            // the same name takes precedence in braces (EXPR-10).
            let operand =
                key.public_parameter(public).is_some() && !matches!(key, Key::Configuration(_));
            if key.public_parameter(public).is_none() && !options.accepts_name(&key) {
                let callee = (operator.module, operator.declaration);
                let call = (config.owner, config.used);
                let near = among_call(symbol, Some(callee), call, Section::Configuration);
                self.results.diagnostics.emit(
                    error(
                        Category::Name,
                        codes::ARGUMENT_UNKNOWN,
                        at,
                        format!("`{symbol}` has no option `{text}`"),
                        "EXPR-10",
                    )
                    .seeking(text, near),
                );
            } else if operand || !names.insert(text.to_string()) {
                self.results.diagnostics.emit(error(
                    Category::Name,
                    codes::ARGUMENT_DUPLICATE,
                    at,
                    format!("`{text}` is given twice"),
                    "EXPR-10",
                ));
            }
            given.push(self.give(key, value));
        }
        let failed = self.constants_given(&given, public);
        let faulty = failed
            || self.results.diagnostics.len() != reported
            || given
                .iter()
                .any(|given| !given.by_place && open(&given.value.ty));
        (given, faulty)
    }

    /// Checks each candidate-only selector as a constant where the call
    /// stands. The public values were read with the public signature.
    ///
    /// GEN-8: "The value a call gives a generic value parameter is a
    /// compile-time constant ... Any other rejects."
    /// Return whether an option failed, including one already reported.
    pub(super) fn constants_given(&mut self, given: &[Given], public: &Signature) -> bool {
        let mut failed = false;
        for given in given {
            let Key::Generic(name) = &given.key else {
                continue;
            };
            if given.key.generic_parameter(public).is_some() {
                continue;
            }
            // Its type is the candidate's to say (GEN-6): it is read as a
            // value of that once the candidate is (`instance`). Whether
            // it is a constant at all is asked here, once.
            // GEN-8c, EXPR-10: an option can be a call on constants.
            let value = self.computed_constant(given.source(), None);
            if let Some(why) = self.not_constant(&value, given.source().view(), None) {
                failed = true;
                let at = given.source().at();
                // ERR-9, UNIT-13: do not repeat the enclosing constant's
                // evaluation failure at the option that caused it.
                if matches!(why, crate::constant::Refused::Fails)
                    && self.results.diagnostics.as_slice().iter().any(|prior| {
                        prior.code == Code::Catalogued(codes::CONSTANT_FAILURE)
                            && prior.primary.file == at.file
                            && prior.primary.span.start <= at.span.start
                            && prior.primary.span.end >= at.span.end
                    })
                {
                    continue;
                }
                let report = why.report(at, &format!("`{name}`"));
                self.results.diagnostics.emit(report);
            }
        }
        failed
    }

    /// EXPR-20, GEN-10b: give the whole selection the same allowance as
    /// the named call, including every candidate, retry and default.
    fn call_symbol(
        &mut self,
        symbol: Symbol,
        operator: OperatorRef,
        given: Vec<Given>,
    ) -> (ExprKind, Type) {
        self.try_call_symbol(symbol, operator, given)
            .unwrap_or((ExprKind::Unread, Type::Unknown))
    }

    // A speculative comparison or Boolean probe must keep exhaustion
    // instead of rolling it back and falling through to an intrinsic.
    fn try_call_symbol(
        &mut self,
        symbol: Symbol,
        operator: OperatorRef,
        given: Vec<Given>,
    ) -> Option<(ExprKind, Type)> {
        if self.scoped_symbol == Some(symbol.at) {
            return Some(self.select_symbol(symbol, operator, given));
        }
        self.with_witness_limit(symbol.at, |typer| {
            typer.select_symbol(symbol, operator, given)
        })
    }

    /// The call a symbol stands for: of `operator`, with `given`, the
    /// operands in their places and the configuration's entries by
    /// their names.
    ///
    /// GEN-5: "Select exactly one most-specific admitted candidate ...
    /// No match rejects; tied most-specific candidates are ambiguous."
    /// A symbol's operands select as the arguments of the call do. The
    /// type its place expects is not asked of the candidates: the
    /// result is checked against it where the symbol stands.
    fn select_symbol(
        &mut self,
        symbol: Symbol,
        operator: OperatorRef,
        given: Vec<Given>,
    ) -> (ExprKind, Type) {
        let program = self.env.program;
        let Some(Detail::Callable(public)) = program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return (self.unselected(given, symbol.form), symbol.unjudged);
        };
        let candidates = self.value_candidates(operator);
        if unreadable(public, &candidates) {
            return (self.unselected(given, symbol.form), symbol.unjudged);
        }
        if self.missing_configuration(public, &given, symbol.text, symbol.at) {
            return (self.unselected(given, symbol.form), symbol.unjudged);
        }
        let own_generics: Vec<Location> =
            public.generics.iter().map(|generic| generic.at).collect();
        let reported = self.results.diagnostics.len();
        let mut found = vec![None; public.generics.len()];
        let said = self.operator_generic_arguments(
            public,
            given.iter().map(|given| (&given.key, given.source())),
            &mut found,
        );
        if self.results.diagnostics.len() != reported {
            return (self.unselected(given, symbol.form), symbol.unjudged);
        }
        if said && !self.env.instance().is_empty() {
            // GEN-8: a public option can forward a constant from the
            // enclosing instance, just as a candidate's option can.
            let map: Vec<_> = self
                .env
                .instance()
                .iter()
                .map(|(at, argument)| (*at, argument))
                .collect();
            for argument in found.iter_mut().flatten() {
                *argument = crate::instance::placed(argument, &map);
            }
        }
        // An implicit configuration default can read the operator's
        // generics without changing what the symbol asks of its candidates.
        let has_default = has_generic_configuration_default(public);
        let (requested, result_sets, operator_generics) = if said || has_default {
            let supplied = public_inputs(public, &given);
            from_place(public, symbol.place.as_ref(), &supplied, &mut found);
            let requested = self.argument_output_requested(operator, public, found, &given, said);
            if let Some(unfit) = &requested.unfit {
                self.results
                    .diagnostics
                    .emit(unfit.diagnostic(public, symbol.at));
                return (self.unselected(given, symbol.form), symbol.unjudged);
            }
            if said {
                let sets = Ok(requested.result_sets);
                (requested.place, sets, requested.call_generics)
            } else {
                (
                    None,
                    self.listed_sets(operator, public, &[], &own_generics, None),
                    requested.call_generics,
                )
            }
        } else {
            (
                None,
                self.listed_sets(operator, public, &[], &own_generics, None),
                Vec::new(),
            )
        };
        let Ok(result_sets) = result_sets else {
            self.results
                .diagnostics
                .emit(crate::key_types::storage_limit(symbol.at));
            return (self.unselected(given, symbol.form), symbol.unjudged);
        };
        // GEN-5c condition 6: as a named call's place is.
        let lifted = (symbol.place.as_ref())
            .filter(|_| self.modes.lifts_call(symbol.at))
            .map(|place| self.lifted_symbol_place(public, place));
        let wanted = Wanted {
            named_spread: None,
            said: None,
            place: requested.as_ref().or(symbol.place.as_ref()),
            among: super::requirements::intersect_results(result_sets.iter().cloned()),
            explicit_result: false,
            lifted: lifted.map(|lifted| lifted.asking(requested.as_ref())),
            callback: None,
        };
        // The symbol's expression is the one its first operand is part of.
        let written = given
            .iter()
            .find(|given| matches!(given.key, Key::Position(0)))
            .and_then(|given| given.source().parent())
            .map_or(symbol.at, |node| node.at());
        if let Some(ty) = self.instances_select(
            (operator, &candidates),
            &given,
            (&wanted, None, &operator_generics),
            (&result_sets, &[]),
            (symbol.form, written, symbol.at),
            None,
        ) {
            let ty = if ty == Type::Hole {
                symbol.unjudged
            } else {
                ty
            };
            return (self.unselected(given, symbol.form), ty);
        }
        let past_requiring = self.solver.past_requiring();
        let cycles_before = self.solver.cycles();
        let ((((mut selected, untold), _), excluded), unjudged) =
            self.with_call_requirements(operator, &given, &wanted, symbol.at, |typer, frame| {
                typer.admitted_with_function_errors(
                    operator,
                    &candidates,
                    &given,
                    &wanted,
                    None,
                    frame,
                )
            });
        // GEN-16: a cycle found under this symbol's test is its
        // rejection, already reported at the symbol (`requires.cycle`):
        // it is not judged further, and no candidate is said to be
        // missing.
        if self.solver.cycles() > cycles_before {
            return (self.unselected(given, symbol.form), symbol.unjudged);
        }
        // GEN-7: "A generic body is checked under its stated
        // requirements". Where which candidates admit the symbol cannot be
        // told for a generic parameter of the declaration being read,
        // what its `requires` states settles it
        // ([`Typer::select_per_instance`]).
        // Where it is rejected the symbol's own report is made, with
        // what says why beside it.
        let mut unsettled: Vec<String> = Vec::new();
        let mut declaration_rejection = false;
        let mut untold = untold;
        {
            let provisional = (selected.len() == 1).then(|| &mut selected[0]);
            let asked = (&wanted, None, &operator_generics[..]);
            let sets = (&result_sets[..], &[][..]);
            let places = (symbol.form, written, symbol.at);
            let settled = self.select_per_instance(
                operator,
                &given,
                asked,
                sets,
                places,
                (untold, provisional),
            );
            // GEN-7b, condition 2: each side of an `||` can prove the use.
            let known = selected.len() == 1 && !untold;
            let uses = (operator, &candidates[..], &given[..]);
            let settled = self.select_by_sides(
                uses,
                asked,
                sets,
                places,
                None,
                (settled, known, past_requiring),
            );
            match settled {
                Settled::Deferred(ty) => {
                    let ty = if matches!(ty, Type::Unknown | Type::Hole) {
                        symbol.unjudged
                    } else {
                        ty
                    };
                    self.note_selected((operator, public), &given, &selected, &ty);
                    return (self.unselected(given, symbol.form), ty);
                }
                Settled::Elsewhere => {}
                Settled::Provisional => {
                    untold = false;
                    if let Some(ty) = selected[0].result().cloned() {
                        self.note_selected((operator, public), &given, &selected, &ty);
                    }
                }
                Settled::Rejected(report) => {
                    if report.code.as_str() == codes::OPERATOR_AMBIGUOUS
                        && report.rule == Some("ERR-15")
                        || report.code.as_str() == codes::REQUIRES_CYCLE
                    {
                        // GEN-16: the cycle is the call's rejection,
                        // and nothing else is said beside it. One an
                        // earlier pass reported is not reported again.
                        if report.code.as_str() != codes::REQUIRES_CYCLE
                            || !super::requirements::cycle_reported(
                                self.results.diagnostics,
                                report.primary,
                            )
                        {
                            self.report_branch_admission(report);
                        }
                        return (self.unselected(given, symbol.form), symbol.unjudged);
                    }
                    declaration_rejection = true;
                    unsettled = report.notes;
                    selected.clear();
                }
            }
        }
        let untold = untold && unsettled.is_empty();
        // Which candidates admit the call cannot be told, or an entry
        // could not be tried once the function's readings were used up
        // (`REREADS`): the symbol is then not judged.
        if untold || self.rereads == 0 && given.iter().any(|given| given.by_place) {
            // GEN-13: a requirement tested past [`REQUIRING`] is why.
            // GEN-3: so is a condition this compiler cannot judge.
            if untold && !self.report_past_requiring(past_requiring, symbol.at) {
                self.report_unjudged(unjudged, symbol.at);
            }
            return (self.unselected(given, symbol.form), symbol.unjudged);
        }
        let nullable_place = match wanted.place {
            Some(Type::Nullable(payload)) if self.modes.designating() != Some(symbol.at) => {
                Some(payload.as_ref())
            }
            _ => None,
        };
        if selected.is_empty()
            && unsettled.is_empty()
            && nullable_place.is_some()
            && let Some(provisional) =
                self.nullable_result_candidate(operator, &candidates, &given, &wanted)
        {
            // GEN-8: this binding only explains the unresolved result.
            selected.push(provisional);
        } else {
            self.report_decision(
                (symbol.at, None),
                operator,
                &wanted,
                &given,
                &selected,
                excluded,
            );
        }
        if selected.len() == 1
            && let Some(chosen) = selected.pop()
        {
            if let Some(diagnostic) = self.selection_fault(&chosen, symbol.at) {
                self.results.diagnostics.emit(diagnostic);
                return (self.unselected(given, symbol.form), Type::Unknown);
            }
            let unresolved = nullable_place
                .filter(|_| chosen.nullable_result_fallback)
                .map(|payload| {
                    let name =
                        &program.modules[operator.module].declarations[operator.declaration].name;
                    self.unresolved_operator_result(
                        (name, symbol.at),
                        public,
                        &given,
                        vec![None; public.generics.len()],
                        bare_result_parameter(public),
                        payload,
                    )
                });
            return self.called_with_result_diagnostic(
                operator,
                chosen,
                given,
                operator_generics,
                (symbol.form, symbol.at),
                unresolved,
            );
        }
        // `i64` and `f64`, and after them what the configuration gives:
        // `zero: .nan`.
        let operands: Vec<String> = given
            .iter()
            .filter(|given| matches!(given.key, Key::Position(_)))
            .map(|given| {
                // An operand with no type of its own is named as it is
                // written: `.buy`.
                if given.by_place {
                    format!("`{}`", given.source().text().to_string().trim())
                } else {
                    format!("`{}`", given.value.ty)
                }
            })
            .collect();
        let entries: Vec<String> = given
            .iter()
            .filter_map(|given| {
                let name = given.key.name()?;
                let value = if given.by_place {
                    given.source().text().to_string().trim().to_string()
                } else {
                    given.value.ty.to_string()
                };
                Some(format!("`{name}: {value}`"))
            })
            .collect();
        let mut takes = operands.join(" and ");
        if !entries.is_empty() {
            takes = format!("{takes} with {}", entries.join(", "));
        }
        // GEN-5: "the requested output before inputs".
        if let Some(place) = &symbol.place {
            takes = format!("{takes} to give `{place}`");
        }
        // GEN-19, condition 5: brackets of the language's own types keep
        // EXPR-7's code.
        if selected.is_empty()
            && symbol.text == CoreName::GetItem.identity()
            && self.missing_brackets(&given[0].value)
        {
            return (ExprKind::Unread, Type::Unknown);
        }
        let missing = if selected.is_empty()
            && symbol.text == CoreName::GetAttr.identity()
            && let [base, name] = given.as_slice()
            && let ExprKind::Literal(crate::hir::Value::Str(name)) = &name.value.kind
        {
            self.missing_read(&base.value, name, symbol.at)
        } else {
            None
        };
        if let Some(missing) = missing {
            self.results.diagnostics.emit(missing);
            return (ExprKind::Unread, Type::Unknown);
        }
        let diagnostic = if selected.is_empty() {
            (!declaration_rejection)
                .then(|| self.unordered_comparison(symbol.text, symbol.at, &given))
                .flatten()
                .unwrap_or_else(|| {
                    error(
                        Category::Operator,
                        codes::OPERATOR_NO_CANDIDATE,
                        symbol.at,
                        format!("`{}` takes no {takes}", symbol.text),
                        symbol.rule,
                    )
                })
        } else {
            let name = &program.modules[operator.module].declarations[operator.declaration].name;
            let mut diagnostic = error(
                Category::Operator,
                codes::OPERATOR_AMBIGUOUS,
                symbol.at,
                format!(
                    "{} value candidates of operator `{name}`, which `{}` stands for, take \
                     {takes} equally",
                    selected.len(),
                    symbol.text
                ),
                "GEN-5",
            );
            for chosen in &selected {
                let candidate = &program.modules[chosen.module].declarations[chosen.declaration];
                diagnostic = diagnostic.with_related(candidate.at, "this candidate");
            }
            diagnostic
        };
        let diagnostic = unsettled
            .into_iter()
            .fold(diagnostic, |diagnostic, note| diagnostic.with_note(note));
        // ERR-2, ERR-9: after selection fails, report a tag's missing
        // context or incompatible payload at the operand itself.
        let mut given = given;
        if selected.is_empty() && self.rejected_tags(symbol.form, &mut given) {
            return (self.unselected(given, symbol.form), Type::Unknown);
        }
        let diagnostic = if selected.is_empty() {
            self.with_missing_settings(diagnostic, operator, &candidates, (&given, &wanted))
        } else {
            diagnostic
        };
        if declaration_rejection || self.uses_generic_field(&given, wanted.place) {
            // GEN-7b: a generic argument or field type decides selection.
            self.report_branch_admission(diagnostic);
        } else {
            self.results.diagnostics.emit(diagnostic);
        }
        // What the place expects was asked of the candidates and none
        // gives it: the place is not then told the symbol is of another
        // type (ERR-9).
        let ty = match symbol.place {
            Some(_) => Type::Unknown,
            None => symbol.unjudged,
        };
        (self.unselected(given, symbol.form), ty)
    }

    /// GEN-5, ERR-2: a rejected binary call supplies no parameter types.
    /// Equality can still check a tag against the other operand's result.
    fn rejected_tags(&mut self, form: Form, given: &mut [Given]) -> bool {
        let Form::Binary(operator) = form else {
            return false;
        };
        let equality = matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual);
        let before = self.results.diagnostics.len();
        for index in 0..given.len() {
            let operand = &given[index];
            if !operand.retried
                || !matches!(operand.key, Key::Position(_))
                || operand.source().ungrouped().result_tag().is_none()
            {
                continue;
            }
            let other = if index == 0 {
                given.last()
            } else {
                given.first()
            };
            let expected = result_beside(equality, other.map(|other| &other.value.ty));
            let value = self.read_source(operand.source(), expected);
            given[index].value = value;
            given[index].retried = false;
        }
        self.results.diagnostics.len() != before
    }
}

/// Record a scalar Boolean link in its source span.
fn scalar_link(operator: BinaryOperator, left: Expr, right: Expr) -> Expr {
    let at = Location::new(
        left.at.file,
        Span::new(left.at.span.start, right.at.span.end),
    );
    Expr {
        kind: ExprKind::Binary {
            operator,
            left: Box::new(left),
            right: Box::new(right),
            test_candidates: None,
        },
        ty: BOOL,
        at,
        category: ValueCategory::Value,
        widened: false,
    }
}

/// EXPR-8: an ordinary operand of this shape should read without a trace place.
fn has_operand_holes(operand: &SourceUse) -> bool {
    let written = operand.view().ungrouped();
    written.aggregate() == Some(Aggregate::Sequence) && !written.sequence_holes().is_empty()
}

/// True when an operator's contract is not applied to an operand of
/// this type here: it is not known, or it is nullable, and its payload
/// needs its guard first. A generic parameter is judged: it has the
/// operations its declaration's requirements state (GEN-7), and those
/// of a candidate that takes any type.
fn unjudged_operand(ty: &Type) -> bool {
    open(ty) || matches!(ty, Type::Nullable(_))
}

/// TYPE-14: true when a value of this type is known never to be null, a
/// generic parameter's among them (UNIT-8, GEN-7). A result is compared as
/// its `T?` (ERR-15), and an `any` is not judged here (TYPE-8).
fn never_null(ty: &Type) -> bool {
    match ty {
        Type::Atomic(inner) | Type::Endpoint(inner) => never_null(inner),
        Type::Nullable(_) | Type::Result { .. } | Type::Expansion { .. } => false,
        ty => whole(ty) && !no_context(ty),
    }
}

/// An unconfigured `&&`, `||` or `!`, or a chain, as the call it is
/// (EXPR-20, OPS-5).
fn boolean_symbol(form: Form, at: Location) -> Symbol {
    let text = match form {
        Form::Binary(operator) => operator.symbol(),
        Form::Unary(operator) => operator.symbol(),
        Form::Named | Form::Slice | Form::Written => {
            unreachable!("a Boolean symbol has an operator token")
        }
    };
    Symbol {
        form,
        text,
        at,
        rule: "OPS-5",
        unjudged: BOOL,
        place: Some(BOOL),
    }
}

/// True where `value`, `operands` operands that [`scalar_link`] joined by
/// `operator`, holds only bools: one that is not has been reported, and
/// nothing is selected for it (ERR-9).
fn links_bools(value: &Expr, operator: BinaryOperator, operands: usize) -> bool {
    let mut link = value;
    for _ in 1..operands {
        match &link.kind {
            ExprKind::Binary {
                operator: joined,
                left,
                right,
                ..
            } if *joined == operator && right.ty == BOOL => link = left,
            _ => return false,
        }
    }
    link.ty == BOOL
}

/// True for `&&` or `||` with configuration, which is a call of its own
/// two operands and no link of the chain it stands in.
fn configured_link(node: &SourceUse) -> bool {
    node.configured() && logical_operator(node).is_some()
}

/// A symbol being read as the call of the operator it stands for.
#[derive(Clone)]
struct Symbol {
    /// How the call is written.
    form: Form,
    /// The symbol: `+`.
    text: &'static str,
    /// Where it is written.
    at: Location,
    /// The rule that says what the symbol admits.
    rule: &'static str,
    /// The type of the expression where no candidate is selected.
    unjudged: Type,
    /// The type the symbol's place expects, when it is known: the
    /// output requested of the candidates (GEN-5).
    place: Option<Type>,
}

/// What is expected of an expression that takes its type from its
/// place, `node`, beside an operand of type `other`: for `.member`, the
/// operand's type; for `null`, the operand's type when it is nullable.
fn beside(node: &SourceUse, other: &Type) -> Type {
    if is_implied_member(node) || matches!(other, Type::Nullable(_)) {
        other.clone()
    } else {
        Type::Unknown
    }
}

/// The tuple that one written out beside an operand of type `other` is read
/// as (TYPE-14): the payload of a `T?` of a tuple, and of a `T?` of a tuple's
/// delta that delta's `updated` (TYPE-16d).
fn tuple_beside(other: &Type) -> Option<Type> {
    let Type::Nullable(payload) = other else {
        return None;
    };
    match payload.as_ref() {
        tuple @ Type::Tuple(_) => Some(tuple.clone()),
        Type::Delta(of) => match of.as_ref() {
            Type::Tuple(positions) => Some(Type::updated_positions(positions)),
            _ => None,
        },
        _ => None,
    }
}

/// What `node`, written out beside an operand of type `other`, is read as:
/// a tuple as [`tuple_beside`] says, and a list, a set or a dictionary as
/// the payload of a `T?` of its kind (TYPE-14, EXPR-9).
fn written_beside(node: &SourceUse, other: &Type) -> Option<Type> {
    tuple_beside(other).or_else(|| match other {
        Type::Nullable(payload) if written_collection(node, payload) => {
            Some(payload.as_ref().clone())
        }
        _ => None,
    })
}

/// The type an operand of `ty` beside one of `other` has once it is in
/// the form [`Typer::operand_form`] gives it, beside no `null`, with
/// nothing read: a result's T beside an operand that is no result
/// (ERR-15), else `ty`.
fn operand_type(ty: &Type, other: &Type) -> Type {
    if !matches!(ty, Type::Result { .. })
        || matches!(other, Type::Result { .. })
        || no_context(other)
    {
        return ty.clone();
    }
    super::forms::received_type(ty, |_| false).clone()
}

/// EXPR-9: true for a sequence or braces written out beside a value of a
/// list, a set or a dictionary, which can say what it holds.
fn written_collection(node: &SourceUse, ty: &Type) -> bool {
    matches!(ty, Type::List { .. } | Type::Set(_) | Type::Dict { .. })
        && matches!(
            node.ungrouped().view().aggregate(),
            Some(kind) if !matches!(kind, Aggregate::Product)
        )
}

/// ERR-2, ERR-15: equality compares whole results, including a constructor
/// beside a result. Other symbols need a candidate to supply its type.
fn result_beside(equality: bool, other: Option<&Type>) -> Option<&Type> {
    if equality && matches!(super::fit::not_null(other), Some(Type::Result { .. })) {
        other
    } else {
        None
    }
}

/// True when an expression is `.member`, in parentheses or not.
fn is_implied_member(node: &SourceUse) -> bool {
    node.ungrouped().implied()
}

/// The Boolean identity, told once at the outer link
/// of an unparenthesized chain (the generics chapter). A grouped link
/// has a parenthesis node between it and the surrounding operator.
fn logical_identity(node: &SourceUse, operator: BinaryOperator) -> Option<&'static str> {
    let same_link =
        |part: &SourceUse| logical_operator(part) == Some(operator) && !configured_link(part);
    if node
        .parent()
        .is_some_and(|parent| same_link(&parent) && parent.parts().any(|part| part == *node))
    {
        return None;
    }
    Some(logical_call(
        operator,
        if node.parts().any(|part| same_link(&part)) {
            3
        } else {
            2
        },
    ))
}

/// The Boolean connective at this link. A group is an operand of its own.
fn logical_operator(node: &SourceUse) -> Option<BinaryOperator> {
    binary(node).filter(|operator| matches!(operator, BinaryOperator::And | BinaryOperator::Or))
}

/// Recover the flat source chain without recursive descent into its left spine.
fn logical_operands(node: &SourceUse, operator: BinaryOperator) -> Vec<SourceUse> {
    let mut pending = vec![node.clone()];
    let mut operands = Vec::new();
    while let Some(node) = pending.pop() {
        if logical_operator(&node) == Some(operator) && !configured_link(&node) {
            pending.extend(node.parts().collect::<Vec<_>>().into_iter().rev());
        } else {
            operands.push(node);
        }
    }
    operands
}

/// OPS-5 and GEN-5: chains and pairs have different core identities.
fn logical_call(operator: BinaryOperator, operands: usize) -> &'static str {
    match (operator, operands > 2) {
        (BinaryOperator::And, true) => "all_",
        (BinaryOperator::Or, true) => "any_",
        _ => operator.identity(),
    }
}

/// GEN-4: the identity of a written operator and its diagnostic span.
/// A grouped operation is a separate operand in a chain (EXPR-1).
fn symbol(node: &SourceUse) -> Option<(CoreName, Span)> {
    let Term::Apply {
        head: Head::Identity(identity @ (CoreName::Binary(_) | CoreName::Unary(_))),
        ..
    } = node.term()
    else {
        return None;
    };
    if !node.direct() {
        return None;
    }
    let origin = node.store.origin(node.site());
    let (_, token) = origin
        .tokens
        .iter()
        .find(|(role, _)| *role == TokenRole::Operator)?;
    Some((*identity, token.span))
}

/// EXPR-10: the binary operation denoted by a written symbol.
fn binary(node: &SourceUse) -> Option<BinaryOperator> {
    match symbol(node)?.0 {
        CoreName::Binary(op) => Some(op),
        _ => None,
    }
}

/// The token at which a source symbol call is diagnosed.
pub(super) fn symbol_span(node: &SourceUse) -> Option<Span> {
    Some(symbol(node)?.1)
}
