//! Memoised readings of an expression or a callback within one construct
//! (#1039, steps 2 and 3; EXPR-5, FN-17, GEN-5).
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
//! selection and sink state; and what it reads of the requirement tests
//! standing where it began (GEN-10, GEN-13, GEN-16). Nothing is kept
//! while a requirement test is run again each way or answered for the
//! record. A membership alternative is in the key twice: as the trial's
//! arguments in the environment, and as the types the call's requirement
//! test is supplied with.
//!
//! The tests standing where a reading began it reads only by key: it
//! looks for a repeat of a requirement (`repeat`), for one under test
//! (`known_answer`), counts one operator's tests against GEN-13's bound,
//! and reads an answer kept for another candidate. The solver notes those
//! lookups while the reading is under way. Where none found anything
//! below the reading, it stands under any tests where the same keys find
//! nothing either and no operator stands more often; a reading that found
//! something below it stands only under the same tests.
//!
//! An operator call whose result is a closed scalar type that every
//! candidate gives ([`Typer::closed_result`]) is kept by that type, not
//! by the type its place expects: the place infers no generic parameter
//! (GEN-2) and tells no candidate from another (GEN-5), and what fits it
//! is [`Typer::fit`]'s to say. A committed read where nothing or that
//! type is expected uses it; a trial where another plain type is expected
//! has it fitted there, which reports as the reading would have.
//!
//! Two parts of that state are compared more narrowly, each because the
//! reading cannot see the rest. An anonymous function's body is read in a
//! scope of its own, so a callback's reading takes from the enclosing
//! anonymous scope only where its locals begin (FN-7, CTRL-5). A repeat
//! depends on which candidates the active tests exclude (GEN-16d).
//! Of the root and repeats a whole test keeps,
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
//! that left typing unchanged (no report, result or flow change) is
//! *pure* and can be reused wherever its context recurs, including a
//! committed read. FMT-3 retry records, GEN-5 observations and warning
//! facts (UNIT-12, ERR-10) travel with its HIR for use after typing.
//! A reading that changed something serves only a trial that takes it
//! back ([`Typer::take_back`]), which asks only for the value read and
//! whether it was reported. A reading used again without its effects is
//! counted, so a reading around it is not judged pure; a literal trial
//! is taken back whole, and leaves the count as it found it.
//!
//! What is not part of the key, on purpose: the caches, which a reading
//! may fill but which do not change what it reads; and the construct's
//! allowance of rereads (EXPR-5), which a reused reading does not spend.
//! The memo is emptied where a construct begins or ends.

use crate::values::SourceUse;
use crate::values::operands::SourceOperands;
use std::rc::Rc;

use crate::body::Site;

use super::Typer;
use super::operands::argument_place;
use super::read_state::{
    Context, Expected, ExpressionFit, Footprint, ImmediateBindings, PairPhases, Read, Reading,
};
use crate::codes::local::SLICE_UNSUPPORTED;
use crate::hir::Expr;
use crate::types::{FunctionType, Type};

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
    /// What the reading reads of the requirement tests below it is
    /// observed from here until [`Typer::keep_reading`] or
    /// [`Typer::drop_reading`] ends it.
    pub(super) fn reading_context(&mut self) -> Option<Context<'a>> {
        let solver = self.solver.reading_context()?;
        self.solver.observe();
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
            results: self.results.mark(),
            patterns: self.env.program.pattern_mark(),
            footprint: self.footprint(),
        })
    }

    fn immediate_values(&self) -> Option<ImmediateBindings> {
        self.anonymous_flow
            .as_ref()
            .and_then(|scope| scope.immediate_values.clone())
    }

    fn pair_scope(&self) -> Option<Site> {
        self.selection.pair_phases.as_ref().map(PairPhases::scope)
    }

    fn footprint(&self) -> Footprint {
        Footprint {
            // A trial rolls both back. Replaying warning facts alone
            // cannot restore the judgement or the pending part check.
            requirement_uses: self.requirement_use_mark(),
            deferred_keys: self.deferred_key_mark(),
            deferred_bodies: self.deferred_bodies.len(),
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
            unapplied: self.readings.unapplied,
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

    /// True when only caches and replayable observations have changed.
    pub(super) fn unchanged_since(&self, context: &Context<'a>) -> bool {
        self.footprint() == context.footprint
            && self.results.unchanged_since(context.results)
            && Rc::ptr_eq(&self.env, &context.env)
            && self.modes == context.modes
            && self.results.sinks() == context.sinks
            && self.pair_scope() == context.pair_scope
            && self.selection.callback_captures == context.callback_captures
            && self.selection.probing_pair_role == context.probing_pair_role
            && same_bindings(&self.immediate_values(), &context.immediate_values)
            && self.flow == context.flow
    }

    /// Find a reading without applying it, including for a callback probe.
    fn kept_reading(&self, at: Site, expected: &Expected, pure: bool) -> Option<&Reading<'a>> {
        self.readings.by_node.get(&at)?.iter().find(|reading| {
            (reading.pure || !pure)
                && reading.expected == *expected
                && self.in_context(&reading.context, expected)
        })
    }

    /// The kept reading of `at` with `expected` in the reader's present
    /// context. Using an impure one is counted ([`Readings::unapplied`]).
    pub(super) fn reading(
        &mut self,
        at: Site,
        expected: &Expected,
        pure: bool,
    ) -> Option<(Read, bool)> {
        hgl_program::probe::tick();
        hgl_program::probe::count("reading asked");
        let found = self.kept_reading(at, expected, pure)?;
        hgl_program::probe::count("reading used again");
        self.results.replay(&found.observations);
        if !found.patterns.is_empty() {
            self.env
                .program
                .record_patterns(found.patterns.iter().cloned());
        }
        let (read, clean) = (found.read.clone(), found.clean);
        if !found.pure {
            self.readings.unapplied += 1;
        }
        Some((read, clean))
    }

    /// Ends the observation of a reading that is not kept.
    pub(super) fn drop_reading(&mut self) {
        self.solver.forget_observation();
    }

    /// Keeps a reading made in `context`, which reported nothing where
    /// `clean`. A pure reading keeps its observations for replay.
    /// One that spent the construct's allowance is not
    /// kept: it read less than a reading with allowance would.
    pub(super) fn keep_reading(
        &mut self,
        at: Site,
        expected: Expected,
        mut context: Context<'a>,
        read: Read,
        clean: bool,
    ) {
        self.solver.observed(&mut context.solver);
        if self.spent != context.spent {
            return;
        }
        let pure = clean && self.unchanged_since(&context);
        let patterns = if pure {
            self.env.program.patterns_since(context.patterns)
        } else {
            Box::default()
        };
        self.readings.by_node.entry(at).or_default().push(Reading {
            observations: if pure {
                self.results.observations_since(context.results)
            } else {
                Default::default()
            },
            patterns,
            expected,
            context,
            read,
            clean,
            pure,
        });
    }

    /// True when a pure reading of the anonymous function written at
    /// `node` (grouped or not) as a value of `template` is kept for the
    /// present context: [`Typer::memoised_callback`] then reads nothing.
    pub(super) fn keeps_callback(&self, node: &SourceUse, template: &FunctionType) -> bool {
        let node = node.ungrouped();
        node.lambda()
            && self
                .kept_reading(node.site(), &Expected::Callback(template.clone()), true)
                .is_some()
    }

    /// GEN-5, EXPR-5: reads `node` as a value of `ty` for a trial that
    /// will be taken back, giving the value and whether the reading
    /// reported nothing. A reading kept in the same context is used
    /// again, pure or not: the trial asks only for those two. `None`
    /// where it is not kept and the construct's allowance is spent: the
    /// caller then leaves its call unjudged.
    pub(super) fn trial_expression(&mut self, node: &SourceUse, ty: &Type) -> Option<(Expr, bool)> {
        self.trial_with_fit(node, ty, ExpressionFit::Value)
    }

    /// GEN-5c.6: a value candidate and a temporal candidate can ask for
    /// the same type but accept different calls in the argument.
    pub(super) fn trial_with_fit(
        &mut self,
        node: &SourceUse,
        ty: &Type,
        fit: ExpressionFit,
    ) -> Option<(Expr, bool)> {
        // The trial is taken back whole (`fits_literal`): a reading used
        // again in it without its effects leaves none to miss around it.
        // A reading inside the trial still sees the count.
        let unapplied = self.readings.unapplied;
        let read = self.trial_reading(node, ty, fit);
        self.readings.unapplied = unapplied;
        read
    }

    fn trial_reading(
        &mut self,
        node: &SourceUse,
        ty: &Type,
        fit: ExpressionFit,
    ) -> Option<(Expr, bool)> {
        let at = node.site();
        let expected = Expected::Value(ty.clone(), fit);
        if let Some((Read::Value(value), clean)) = self.reading(at, &expected, false) {
            return Some((value, clean));
        }
        if !self.may_reread() {
            return None;
        }
        let context = self.reading_context();
        let reported = self.results.diagnostics.len();
        self.readings.trials += 1;
        let value = self.read_source_with_fit(node, argument_place(ty, node), fit);
        self.readings.trials -= 1;
        // ERR-9: a slice that waits for core's `slice` has the type of its
        // row (EXPR-35), and says nothing against the candidate. The reading
        // that stands reports it, so this one is not kept for that.
        let waits = (self.results).drop_reports_of(SLICE_UNSUPPORTED, reported);
        let clean = self.results.diagnostics.len() == reported;
        if let Some(context) = context.filter(|_| !waits) {
            self.keep_reading(at, expected, context, Read::Value(value.clone()), clean);
        }
        Some((value, clean))
    }

    /// GEN-5: the committed reading of `node` as a value of `ty`, using
    /// a pure trial's reading made in the same context, including any
    /// pending format checks that belong to its HIR.
    pub(super) fn committed_expression(&mut self, node: &SourceUse, ty: &Type) -> Expr {
        let at = node.site();
        if let Some((Read::Value(value), _)) =
            self.reading(at, &Expected::Value(ty.clone(), ExpressionFit::Value), true)
        {
            return value;
        }
        self.read_source(node, argument_place(ty, node))
    }
}

/// A place a closed result fits only where it is that type: whole, and
/// none of the forms a value takes from its place (TYPE-9, TYPE-14,
/// ERR-12, ERR-15).
pub(super) fn plain(place: &Type) -> bool {
    super::fit::whole(place)
        && matches!(
            place,
            Type::Scalar(_) | Type::List { .. } | Type::Tuple(_) | Type::Dict { .. } | Type::Set(_)
        )
}

impl PairPhases {
    /// The occurrence that started this pair probe.
    pub(super) fn scope(&self) -> Site {
        self.call.site()
    }
}
