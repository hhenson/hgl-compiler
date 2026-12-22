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
//! that left typing unchanged (no report, result or flow change) is
//! *pure* and can be reused wherever its context recurs, including a
//! committed read. FMT-3 retry records travel with the HIR of a pure
//! read. They are consumed only after typing.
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
use std::collections::HashMap;
use std::rc::Rc;

use crate::body::Site;

use super::anonymous::ImmediateBindings;
use super::control::ValueUse;
use super::env::Env;
use super::expressions::ExpressionFit;
use super::modes::Modes;
use super::read_flow::Flow;
use super::read_results::{ResultsMark, Sinks};
use super::requirement_solver::{SolverContext, SolverFootprint};
use super::selection::SelectionMark;
use super::{Typer, calls::PairPhases};
use crate::hir::{BinaryOperator, Callee, Expr, ValueCategory};
use crate::program::{DeclarationKind, OperatorRef, PatternKey, PendingPattern};
use crate::types::{Detail, FunctionType, Type};

/// The readings kept for this construct, by written occurrence.
#[derive(Default)]
pub(super) struct Readings<'a> {
    by_node: HashMap<Site, Vec<Reading<'a>>>,
    /// How many readings for trials that will be taken back are under
    /// way ([`Typer::trial_expression`]).
    trials: u32,
    /// How many times a reading was used again whose effects were not
    /// applied: an impure one, in a trial. A reading around such a use
    /// is not judged pure: what it would have changed was not seen.
    unapplied: u64,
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
    /// A call of an operator whose result is this closed type, however
    /// its place is typed, read for this use and this fit
    /// ([`Typer::closed_result`]).
    Closed(Type, ValueUse, ExpressionFit),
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
    // GEN-5 observations follow the HIR without making a pure read impure.
    reports: Box<[super::reports::Event]>,
    expected: Expected,
    context: Context<'a>,
    read: Read,
    /// FMT-3: these deferred calls have no effect on typing. Replay them
    /// with their HIR even when the original trial was taken back.
    patterns: Box<[(PatternKey, PendingPattern)]>,
    /// True when it reported nothing.
    clean: bool,
    /// True when it left typing unchanged apart from its deferred calls.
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
    pair_scope: Option<Site>,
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
    /// First selection observation of this reading.
    reports: usize,
    /// First deferred format call made by this reading.
    patterns: usize,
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
    unapplied: u64,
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
    /// What the reading reads of the requirement tests below it is
    /// observed from here until [`Typer::keep_reading`] or
    /// [`Typer::drop_reading`] ends it.
    fn reading_context(&mut self) -> Option<Context<'a>> {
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
            reports: self.results.reports.map_or(0, super::Reports::len),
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
            // Observations are replayable, like FMT-3 patterns.
            results: self.results.footprint(),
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

    /// True when nothing has changed since `context` was taken, but the
    /// caches: the reading made since then is pure.
    fn unchanged_since(&self, context: &Context<'a>) -> bool {
        self.footprint() == context.footprint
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
    fn reading(&mut self, at: Site, expected: &Expected, pure: bool) -> Option<(Read, bool)> {
        let found = self.kept_reading(at, expected, pure)?;
        if let Some(reports) = self.results.reports {
            reports.replay(&found.reports);
        }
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
    fn drop_reading(&mut self) {
        self.solver.forget_observation();
    }

    /// Keeps a reading made in `context`, which reported nothing where
    /// `clean`; it is pure where nothing has changed since `context`
    /// but the caches. One that spent the construct's allowance is not
    /// kept: it read less than a reading with allowance would.
    fn keep_reading(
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
            reports: self
                .results
                .reports
                .filter(|_| pure)
                .map(|reports| reports.since(context.reports))
                .unwrap_or_default(),
            patterns,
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
        node: &SourceUse,
        template: &FunctionType,
    ) -> Option<(Callee, FunctionType)> {
        let at = node.site();
        let expected = Expected::Callback(template.clone());
        if let Some((Read::Callback(read), _)) = self.reading(at, &expected, true) {
            return read;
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
        } else {
            self.drop_reading();
        }
        read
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
        // The trial is taken back whole (`fits_literal`): a reading used
        // again in it without its effects leaves none to miss around it.
        // A reading inside the trial still sees the count.
        let unapplied = self.readings.unapplied;
        let read = self.trial_reading(node, ty);
        self.readings.unapplied = unapplied;
        read
    }

    fn trial_reading(&mut self, node: &SourceUse, ty: &Type) -> Option<(Expr, bool)> {
        let at = node.site();
        let expected = Expected::Value(ty.clone());
        if let Some((Read::Value(value), clean)) = self.reading(at, &expected, false) {
            return Some((value, clean));
        }
        if !self.may_reread() {
            return None;
        }
        let context = self.reading_context();
        let reported = self.results.diagnostics.len();
        self.readings.trials += 1;
        let value = self.read_source(node, Some(ty));
        self.readings.trials -= 1;
        let clean = self.results.diagnostics.len() == reported;
        if let Some(context) = context {
            self.keep_reading(at, expected, context, Read::Value(value.clone()), clean);
        }
        Some((value, clean))
    }

    /// GEN-5: the committed reading of `node` as a value of `ty`, using
    /// a pure trial's reading made in the same context, including any
    /// pending format checks that belong to its HIR.
    pub(super) fn committed_expression(&mut self, node: &SourceUse, ty: &Type) -> Expr {
        let at = node.site();
        if let Some((Read::Value(value), _)) = self.reading(at, &Expected::Value(ty.clone()), true)
        {
            return value;
        }
        self.read_source(node, Some(ty))
    }

    /// The result of the operator call written at `node`, where its
    /// place cannot shape it: the operator's result is a scalar type
    /// that names none of its generic parameters, and every candidate's
    /// is that type, so no place infers a generic parameter (GEN-2) or
    /// tells one candidate from another (GEN-5). A comparison, `==`, and
    /// a call of such an operator by name. `None` for any other node, and
    /// in composition and a type's operand, which read their own forms.
    pub(super) fn closed_result(&mut self, node: &SourceUse) -> Option<Type> {
        use crate::body::{
            Term,
            terms::{CoreName, Head, Operand},
        };
        if !node.direct() || super::braces::contains_braced_literal(node.view()) {
            return None;
        }
        let program = self.env.program;
        let operator = if let Term::Apply {
            head: Head::Identity(CoreName::Binary(symbol)),
            ..
        } = node.term()
        {
            // `&&` and `||` short-circuit, and a null presence check is
            // not a call (EXPR-6, ERR-12).
            if matches!(symbol, BinaryOperator::And | BinaryOperator::Or)
                || [Operand::Left, Operand::Right].into_iter().any(|slot| {
                    node.view()
                        .operand(slot)
                        .is_some_and(|operand| operand.null())
                })
            {
                return None;
            }
            self.selection.identity(program, symbol.identity())?
        } else {
            let callee = node.callee()?;
            if !callee.is_name() || node.result_tag().is_some() {
                return None;
            }
            let (module, declarations) = self.named_declarations(&callee)?;
            let [declaration] = declarations else {
                return None;
            };
            if program.modules[module].declarations[*declaration].kind != DeclarationKind::Operator
            {
                return None;
            }
            OperatorRef {
                module,
                declaration: *declaration,
            }
        };
        let Some(Detail::Callable(public)) = program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return None;
        };
        let result @ Type::Scalar(_) = public.result.as_ref()? else {
            return None;
        };
        self.selection
            .candidates(
                program,
                self.env.declaration,
                operator,
                true,
                self.env.test_candidates,
            )
            .iter()
            .all(|(_, _, candidate)| candidate.result.as_ref() == Some(result))
            .then(|| result.clone())
    }

    /// Reads the operator call `node`, whose result is the closed type
    /// `result` ([`Typer::closed_result`]), or uses a reading of it kept
    /// in the same context. A reading where nothing or `result` itself is
    /// expected reads as one where the other is. A trial that expects
    /// another type of it has the kept reading fitted there: that type
    /// is no form `result` takes, so the fit reports, as the reading
    /// would have; the trial asks only whether it reported.
    pub(super) fn memoised_closed(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        (value_use, fit): (ValueUse, ExpressionFit),
        result: Type,
    ) -> Expr {
        let at = node.site();
        let key = Expected::Closed(result.clone(), value_use, fit);
        let agreeing = expected.is_none_or(|ty| *ty == Type::Unknown || *ty == result);
        let trial = self.readings.trials > 0;
        if agreeing {
            if let Some((Read::Value(value), true)) = self.reading(at, &key, !trial) {
                return value;
            }
        } else if trial
            && let Some(place) = expected.filter(|place| plain(place))
            && let Some((Read::Value(value), true)) = self.reading(at, &key, false)
        {
            // What the reading would have reported is not applied.
            self.readings.unapplied += 1;
            return self.fit(value, place, "its place");
        }
        let context = if agreeing {
            self.reading_context()
        } else {
            None
        };
        let reported = self.results.diagnostics.len();
        let (value, _) = self.expression_with_fit_read(node, expected, value_use, fit);
        if let Some(context) = context {
            if value.ty == result {
                let clean = self.results.diagnostics.len() == reported;
                self.keep_reading(at, key, context, Read::Value(value.clone()), clean);
            } else {
                self.drop_reading();
            }
        }
        value
    }
}

/// A place a closed result fits only where it is that type: whole, and
/// none of the forms a value takes from its place (TYPE-9, TYPE-14,
/// ERR-12, ERR-15).
fn plain(place: &Type) -> bool {
    super::fit::whole(place)
        && matches!(
            place,
            Type::Scalar(_) | Type::List { .. } | Type::Tuple(_) | Type::Dict { .. } | Type::Set(_)
        )
}
