//! Memoised readings of an expression or a callback within one construct
//! (#1039, step 2; EXPR-5, FN-17, GEN-5).
//!
//! The typing pass reads some syntax more than once: an argument that
//! takes its type from its place is tried as each candidate's parameter
//! and read again as the selected one's (GEN-5, EXPR-5), and an anonymous
//! function given to an operator is read under the call's template and
//! again where the call is committed (FN-17). A callback holding another
//! such call reads that one twice for each of its own readings, so the
//! work doubled with each level of nesting (#821).
//!
//! A reading depends on the syntax node, the type expected of it, and the
//! state the reader is in. This module keeps each reading by its node,
//! with the expected type and that state ([`Context`]): the environment,
//! with the instance's or a membership trial's arguments (GEN-3, GEN-7);
//! the modes; the flow (locals, facts, assignment and return state); the
//! selection and sink state; and the requirement tests it stands under
//! (GEN-10, GEN-16). Nothing is kept while a requirement test is run
//! again each way or answered for the record. A membership alternative
//! is in the key twice: as the trial's arguments in the environment, and
//! as the types the call's requirement test is supplied with.
//!
//! Three parts of that state are compared more narrowly, each because the
//! reading cannot see the rest. An anonymous function's body is read in a
//! scope of its own, so a callback's reading takes from the enclosing
//! anonymous scope only where its locals begin (FN-7, CTRL-5). The
//! candidate a requirement test is admitting is read only to record a
//! repeat that leaves it out (GEN-16), which a pure reading does not do
//! and a trial takes back. And of the root and repeats a whole test keeps,
//! a reading reads only whether the root is kept and which repeats are,
//! to keep each once; where no whole test is underway, none: the next
//! test clears them where it begins.
//!
//! Whether a reading changed the solver's records is told by stamps,
//! numbers never given twice, and not by where the records are stored:
//! memory freed and used again would make a reused reading depend on the
//! allocator.
//!
//! What a reading changed decides where it may be used again. A reading
//! that changed nothing a taken-back reading would restore (no report,
//! no result, no flow) is *pure*, and stands for a reading anywhere its
//! context recurs, a committed one included: there is nothing to apply.
//! A reading that changed something serves only a trial that takes it
//! back ([`Typer::take_back`]), which asks only for the value read and
//! whether it was reported.
//!
//! What is not part of the key, on purpose: the caches, which a reading
//! may fill but which do not change what it reads; and the construct's
//! allowance of rereads (EXPR-5), which a reused reading does not spend.
//! The memo is emptied where a construct begins or ends.

use std::collections::HashMap;
use std::rc::Rc;

use hgl_diagnostics::Location;
use hgl_parser::{SyntaxKind, SyntaxNode};

use super::anonymous::ImmediateBindings;
use super::env::Env;
use super::modes::Modes;
use super::read_flow::Flow;
use super::read_results::{ResultsMark, Sinks};
use super::requirement_solver::{SolverContext, SolverFootprint};
use super::selection::SelectionMark;
use super::{Typer, calls::PairPhases};
use crate::hir::{Callee, Expr, ValueCategory};
use crate::syntax::ungrouped;
use crate::types::{FunctionType, Type};

/// The readings kept for the construct being read, by node.
#[derive(Default)]
pub(super) struct Readings<'a> {
    by_node: HashMap<Location, Vec<Reading<'a>>>,
}

impl Readings<'_> {
    /// Forgets every reading: a construct begins or ends.
    pub(super) fn clear(&mut self) {
        self.by_node.clear();
    }
}

/// What was expected of a reading.
#[derive(PartialEq)]
enum Expected {
    /// A value of this type (`Typer::expression`).
    Value(Type),
    /// A function of this template (FN-17).
    Callback(FunctionType),
}

/// What a reading gave.
#[derive(Clone)]
enum Read {
    /// The expression read.
    Value(Expr),
    /// The anonymous function read, and the type it was found to have.
    Callback(Option<(Callee, FunctionType)>),
}

/// One kept reading.
struct Reading<'a> {
    expected: Expected,
    context: Context<'a>,
    read: Read,
    /// True when it reported nothing.
    clean: bool,
    /// True when it changed nothing a taken-back reading restores.
    pure: bool,
}

/// The reader's state where a reading begins: what the reading reads
/// besides its syntax and its expected type (see the module's comment).
pub(super) struct Context<'a> {
    /// The environment, held so that it is compared while it lives.
    env: Rc<Env<'a>>,
    /// The modes the reading is in.
    modes: Modes,
    /// The locals, facts, and assignment and return state.
    flow: Flow,
    /// The values a direct anonymous call knows of its inputs.
    immediate_values: Option<ImmediateBindings>,
    /// The pair call whose phases are being learnt (FN-4).
    pair_scope: Option<Location>,
    /// The capture categories an open graph declaration is checked with.
    callback_captures: Vec<ValueCategory>,
    /// How many pair role probes the reading is inside (FN-4).
    probing_pair_role: u32,
    /// Which result sinks are collecting.
    sinks: Sinks,
    /// The requirement tests underway (GEN-10, GEN-16).
    solver: SolverContext,
    /// Whether the construct's allowance was spent: a reading made then
    /// reads less.
    spent: bool,
    /// What the reading may change besides the flow: compared after it.
    footprint: Footprint,
}

/// The counts and positions a reading that records something moves.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Footprint {
    results: ResultsMark,
    type_queries: usize,
    immediate_calls: Option<usize>,
    graph_immediate_values: Option<usize>,
    selection: SelectionMark,
    probe_saw_temporal: bool,
    solver: SolverFootprint,
    spent: bool,
}

/// True when two lists of immediate values hold the same values: the
/// same locals, each with the same shared `Rc` (`Rc::ptr_eq` compares
/// where two `Rc`s point, not what they hold).
fn same_bindings(a: &Option<ImmediateBindings>, b: &Option<ImmediateBindings>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|((l, x), (m, y))| l == m && Rc::ptr_eq(x, y))
        }
        (None, None) => true,
        _ => false,
    }
}

impl<'a> Typer<'a> {
    /// The context a reading begins in, or `None` where nothing may be
    /// kept: while a requirement test is run again each way or answered
    /// for the record ([`super::Solver::reading_context`]).
    fn reading_context(&self) -> Option<Context<'a>> {
        let solver = self.solver.reading_context()?;
        Some(Context {
            env: Rc::clone(&self.env),
            modes: self.modes.clone(),
            flow: self.flow.clone(),
            immediate_values: self.immediate_values(),
            pair_scope: self.pair_scope(),
            callback_captures: self.selection.callback_captures.clone(),
            probing_pair_role: self.selection.probing_pair_role,
            sinks: self.results.sinks(),
            solver,
            spent: self.spent,
            footprint: self.footprint(),
        })
    }

    fn immediate_values(&self) -> Option<ImmediateBindings> {
        self.anonymous_flow
            .as_ref()
            .and_then(|scope| scope.immediate_values.clone())
    }

    fn pair_scope(&self) -> Option<Location> {
        self.selection.pair_phases.as_ref().map(PairPhases::scope)
    }

    fn footprint(&self) -> Footprint {
        Footprint {
            results: self.results.mark(),
            type_queries: self.type_query_locations.len(),
            immediate_calls: self
                .anonymous_flow
                .as_ref()
                .map(|scope| scope.immediate_calls.len()),
            graph_immediate_values: self
                .graph_immediate_values
                .get()
                .and_then(Option::as_ref)
                .map(Vec::len),
            selection: self.selection.mark(),
            probe_saw_temporal: self.selection.probe_saw_temporal,
            solver: self.solver.footprint(),
            spent: self.spent,
        }
    }

    /// True when the reader is in `context` again: a reading made there
    /// reads the same here.
    fn in_context(&self, context: &Context<'a>, expected: &Expected) -> bool {
        let scope_result = !matches!(expected, Expected::Callback(_));
        self.spent == context.spent
            && self.solver.in_context(&context.solver)
            && (Rc::ptr_eq(&self.env, &context.env)
                || self.env.reads_as(&context.env, scope_result))
            && self.modes == context.modes
            && self.selection.probing_pair_role == context.probing_pair_role
            && self.selection.callback_captures == context.callback_captures
            && self.pair_scope() == context.pair_scope
            && self.results.sinks() == context.sinks
            && self.selection.mark() == context.footprint.selection
            && self.selection.probe_saw_temporal == context.footprint.probe_saw_temporal
            && same_bindings(&self.immediate_values(), &context.immediate_values)
            && self.flow == context.flow
    }

    /// True when nothing has changed since `context` was taken, but the
    /// caches: the reading made since then is pure.
    fn unchanged_since(&self, context: &Context<'a>) -> bool {
        self.footprint() == context.footprint
            && Rc::ptr_eq(&self.env, &context.env)
            && self.modes == context.modes
            && self.selection.callback_captures == context.callback_captures
            && self.selection.probing_pair_role == context.probing_pair_role
            && same_bindings(&self.immediate_values(), &context.immediate_values)
            && self.flow == context.flow
    }

    /// The kept reading of `at` with `expected` in the reader's present
    /// context; a pure one only where `pure`.
    fn reading(&self, at: Location, expected: &Expected, pure: bool) -> Option<(&Read, bool)> {
        self.readings
            .by_node
            .get(&at)?
            .iter()
            .find(|reading| {
                (reading.pure || !pure)
                    && reading.expected == *expected
                    && self.in_context(&reading.context, expected)
            })
            .map(|reading| (&reading.read, reading.clean))
    }

    /// Keeps a reading made in `context`, which reported nothing where
    /// `clean`; it is pure where nothing has changed since `context`
    /// but the caches. One that spent the construct's allowance is not
    /// kept: it read less than a reading with allowance would.
    fn keep_reading(
        &mut self,
        at: Location,
        expected: Expected,
        context: Context<'a>,
        read: Read,
        clean: bool,
    ) {
        if self.spent != context.spent {
            return;
        }
        let pure = clean && self.unchanged_since(&context);
        self.readings.by_node.entry(at).or_default().push(Reading {
            expected,
            context,
            read,
            clean,
            pure,
        });
    }

    /// FN-17: reads the anonymous function `node` as a value of
    /// `template`, or reuses a pure reading of it made in the same
    /// context. A pure reading changed nothing, so the one it stands for
    /// may be a trial or the committed read alike.
    pub(super) fn memoised_callback(
        &mut self,
        node: &SyntaxNode,
        template: &FunctionType,
    ) -> Option<(Callee, FunctionType)> {
        let at = self.at(node);
        let expected = Expected::Callback(template.clone());
        if let Some((Read::Callback(read), _)) = self.reading(at, &expected, true) {
            return read.clone();
        }
        let Some(context) = self.reading_context() else {
            return self.anonymous_target(node, template, false);
        };
        let read = self.anonymous_target(node, template, false);
        let clean = self.results.diagnostics.len() == context.footprint.results.diagnostics;
        // Only a pure reading of a callback is kept: its callers do not
        // say whether they take it back.
        if clean && self.unchanged_since(&context) {
            self.keep_reading(at, expected, context, Read::Callback(read.clone()), clean);
        }
        read
    }

    /// True when a pure reading of the anonymous function written at
    /// `node` (grouped or not) as a value of `template` is kept for the
    /// present context: [`Typer::memoised_callback`] then reads nothing.
    pub(super) fn keeps_callback(&self, node: &SyntaxNode, template: &FunctionType) -> bool {
        let node = ungrouped(node.clone());
        node.kind() == SyntaxKind::FnExpr
            && self
                .reading(self.at(&node), &Expected::Callback(template.clone()), true)
                .is_some()
    }

    /// GEN-5, EXPR-5: reads `node` as a value of `ty` for a trial that
    /// will be taken back, giving the value and whether the reading
    /// reported nothing. A reading kept in the same context is used
    /// again, pure or not: the trial asks only for those two. `None`
    /// where it is not kept and the construct's allowance is spent: the
    /// caller then leaves its call unjudged.
    pub(super) fn trial_expression(
        &mut self,
        node: &SyntaxNode,
        ty: &Type,
    ) -> Option<(Expr, bool)> {
        let at = self.at(node);
        let expected = Expected::Value(ty.clone());
        if let Some((Read::Value(value), clean)) = self.reading(at, &expected, false) {
            return Some((value.clone(), clean));
        }
        if !self.may_reread() {
            return None;
        }
        let context = self.reading_context();
        let reported = self.results.diagnostics.len();
        let value = self.expression(node, Some(ty));
        let clean = self.results.diagnostics.len() == reported;
        if let Some(context) = context {
            self.keep_reading(at, expected, context, Read::Value(value.clone()), clean);
        }
        Some((value, clean))
    }

    /// GEN-5: the committed reading of `node` as a value of `ty`, using
    /// a pure trial's reading made in the same context: it changed
    /// nothing, so there is nothing of it to apply.
    pub(super) fn committed_expression(&mut self, node: &SyntaxNode, ty: &Type) -> Expr {
        let at = self.at(node);
        if let Some((Read::Value(value), _)) = self.reading(at, &Expected::Value(ty.clone()), true)
        {
            return value.clone();
        }
        self.expression(node, Some(ty))
    }
}
