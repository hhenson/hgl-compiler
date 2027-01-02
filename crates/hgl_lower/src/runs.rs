//! What a run is: an eval's in a test (TST-5, TST-8; core's CEVAL-1 to
//! CEVAL-5), and an application's run statement (UNIT-14, RUN-1),
//! decided once for every target (#1950, #1942 stage 3). Part of
//! lowering.
//!
//! ```text
//! test body, run statement --[Runs::of]--> RunPlan --> (target prints its entry and run)
//! ```
//!
//! A [`TestPlan`] lists the statements of one test in order (TST-3),
//! naming the runs it makes, keeps and compares by place (TST-4, TST-16).
//! Ordinary assertions use the same value code as node guards (TST-4), and
//! ordinary statements the code of a value function ([`TestStatement::Code`]).
//! A [`RunPlan`] says, with no target's words, what a run evaluates
//! before its entry is wired and in what order (EXPR-2, EXPR-13): its
//! bounds (RUN-6, CRUN-2), then each trace a core `replay` gives an
//! input (CEVAL-1, CEVAL-2) and each ordinary argument and default it
//! holds; the call of its target over those inputs, as [`wire`] gives a
//! held call or a lifted one (FN-6, TST-5); what core's `record` records
//! (CRUN-8, TST-8); and its mode (RUN-3, CRUN-4, CRUN-5). Value code, a
//! trace's cells or an argument's value, stays the typed tree.
//!
//! A form lowering does not express is an [`Unwritten`] with a reason of
//! lowering's, of its `RUNS` list. Whether a target can write a type is
//! the target's.

use std::collections::{BTreeMap, HashMap, HashSet, hash_map::Entry};

use hgl_analyser::hir::{
    Body, Cell, ConfigEntry, Expr, ExprKind, Local, LocalId, Node, Stmt, walk_statement_nodes,
    walk_statements,
};
use hgl_analyser::monomorphise::Wiring;
use hgl_analyser::{
    Argument as GenericArgument, DeclarationKind, Detail, Injectable, LocalKind, Program, Role,
    Signature, Type,
};
use hgl_diagnostics::Location;

use crate::calls::{LeftOut, changes_in_scope, left_out, may_fail, runtime_arguments};
use crate::code::{
    Block, Calls, Lower, Pending, Reads, Returns, Statement as Action, StatementKind, Value, Values,
};
use crate::copies::Copies;
use crate::instances::{Instances, core_function, run_result, run_wiring};
use crate::operations::Operations;
use crate::reasons;
use crate::selection::Site;
use crate::statement::{Ordinary, statement_at};
use crate::wire::{self, Held, Operand, Run, Unwritten, readers::Collector};
use crate::work::{Work, note};

/// The plan of one eval, by the place of its `eval` expression.
pub type Planned = (Location, Result<RunPlan, Unwritten>);

/// A test's statements and the runs they use (TST-3). A place names a
/// statement even inside value code, where a target can reach it while
/// writing a loop or a branch. Only the lists give execution order.
#[derive(Default)]
pub struct TestPlan {
    /// Local names and types for blocks inside ordinary assertions (TST-4).
    pub locals: Vec<crate::nodes::Local>,
    /// TST-3, SVC-11: bindings first, then the body. Look each place up
    /// with [`Self::statement`], as for the body of [`TestStatement::Raises`].
    pub statements: Vec<Location>,
    /// FN-13, FN-15: shared by assertion lowering and the remaining typed code.
    pub copies: Copies,
    by_place: HashMap<Location, TestStatement>,
    // CTRL-12, TYPE-18: the analyser unrolls a field loop before lowering.
    // Only additional passes need the typed input to distinguish copies.
    passes: HashMap<Location, Vec<(Stmt, TestStatement)>>,
    pass_evals: HashMap<Location, Vec<(Expr, Planned)>>,
    // CTRL-10: a nullable recording is an ordinary binding in the plan,
    // but its storage still needs the run's original result (TST-16).
    optional_sources: HashMap<LocalId, Expr>,
    // CTRL-10: a trace binding can keep the result of a value choice.
    trace_choices: HashMap<LocalId, Expr>,
    evals: Vec<Planned>,
}

/// The trace a binding keeps, even through aliases (TST-16).
#[derive(Debug)]
pub struct TraceOrigin<'a> {
    /// Where the result call or the literal is written (TST-14).
    pub at: Location,
    /// The recorded result or the literal's payload, before taking its delta.
    pub ty: &'a Type,
    /// How the trace was produced.
    pub kind: TraceKind,
}

/// The forms of a test trace (TST-5 to TST-7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraceKind {
    /// An eval's recorded publications.
    Recording,
    /// A cell per step, including gaps.
    Dense,
    /// Each publication carries its own key.
    Timed,
}

impl TraceKind {
    /// TST-6, TST-7: a literal without keys is dense.
    pub fn of_cells(cells: &[Cell]) -> Self {
        if cells.iter().any(|cell| cell.time.is_some()) {
            Self::Timed
        } else {
            Self::Dense
        }
    }
}

/// A planned action paired with its source for a target that still writes
/// typed value statements. The source distinguishes unrolled copies (CTRL-12).
#[derive(Clone, Copy)]
pub struct TestStep<'a> {
    /// The statement's place (ERR-1).
    pub at: Location,
    /// The action in this copy of the block.
    pub action: &'a TestStatement,
    /// The typed copy, also used to select runs with a shared place.
    pub source: &'a Stmt,
}

impl<'a> TestStep<'a> {
    /// TST-10: the statements of a raises block in execution order.
    pub fn raised(self) -> impl Iterator<Item = (Location, &'a Stmt)> {
        let (TestStatement::Raises { body: places, .. }, Stmt::AssertRaises { body, .. }) =
            (self.action, self.source)
        else {
            unreachable!("only raises has a nested test block")
        };
        steps(places, body)
    }
}

// Pair the planned order with the typed copies. The statement writer
// resolves the action once, on the same path as a nested statement.
fn steps<'a>(
    places: &'a [Location],
    sources: &'a [Stmt],
) -> impl Iterator<Item = (Location, &'a Stmt)> {
    debug_assert_eq!(places.len(), sources.len());
    places.iter().copied().zip(sources)
}

impl TestPlan {
    /// TST-3, SVC-11: the executable block follows the service bindings.
    pub fn body<'a>(&'a self, test: &'a Body) -> impl Iterator<Item = (Location, &'a Stmt)> {
        let start = self.statements.len() - test.statements.len();
        steps(&self.statements[start..], &test.statements)
    }

    /// Resolve a statement inside value code, including a cloned branch
    /// or a hoisted declaration (CTRL-12, UNIT-12).
    pub fn step_for<'a>(&'a self, source: &'a Stmt, locals: &[Local]) -> Option<TestStep<'a>> {
        let at = statement_at(source, locals);
        let action = self
            .pass(at, source)
            .map(|(_, action)| action)
            .or_else(|| self.statement(at))?;
        Some(TestStep { at, action, source })
    }

    /// What the test does at `at`, including inside a nested block.
    /// For a repeated place this gives the first pass. Use [`Self::step_for`]
    /// while writing the statements of an unrolled loop.
    pub fn statement(&self, at: Location) -> Option<&TestStatement> {
        self.by_place.get(&at)
    }

    fn pass(&self, at: Location, statement: &Stmt) -> Option<&(Stmt, TestStatement)> {
        self.passes
            .get(&at)?
            .iter()
            .find(|(original, _)| match (original, statement) {
                (Stmt::Declare { local, .. }, Stmt::Declare { local: id, .. }) => local == id,
                _ => original == statement,
            })
    }

    /// Follow bindings to a literal or a recording (TST-16). A window's
    /// trace names only its arrivals, so take the result type from the run
    /// (TYPE-11). For a refused run or other value expression, leave the
    /// diagnostic to the initializer at its own place (TST-14).
    pub fn trace_origin(&self, mut local: LocalId, locals: &[Local]) -> Option<TraceOrigin<'_>> {
        loop {
            if let Some(source) = self.optional_sources.get(&local) {
                if let Some(earlier) = source.local_read() {
                    local = earlier;
                    continue;
                }
                return self.recording(source.at, Node::Expression(source));
            }
            let at = locals.get(local)?.at;
            let declaration = Stmt::Declare { local, value: None };
            let (source, action) = match self.pass(at, &declaration) {
                Some((original, action)) => (original, action),
                None => (&declaration, self.statement(at)?),
            };
            let TestStatement::Let {
                value: Some(value), ..
            } = action
            else {
                return None;
            };
            match value {
                Side::Local(earlier) => local = *earlier,
                Side::Cells { at, ty, cells } => {
                    return Some(TraceOrigin {
                        at: *at,
                        ty,
                        kind: TraceKind::of_cells(cells),
                    });
                }
                Side::Eval(place) => return self.recording(*place, Node::Statement(source)),
            }
        }
    }

    fn recording(&self, at: Location, source: Node<'_>) -> Option<TraceOrigin<'_>> {
        let run = self.eval_in(at, source)?.as_ref().ok()?;
        let record = run.record.as_ref()?;
        record.record.as_ref().ok()?;
        Some(TraceOrigin {
            at: run.call_at,
            ty: &record.ty,
            kind: TraceKind::Recording,
        })
    }

    /// CTRL-10, TST-4: collect the possible trace sources of a typed
    /// operand, following value tails and immutable trace bindings.
    pub fn expression_origins(&self, expr: &Expr, locals: &[Local]) -> Vec<TraceOrigin<'_>> {
        let mut origins = Vec::new();
        let mut visited = HashSet::new();
        if self.collect_origins(expr, locals, &mut origins, &mut visited) {
            origins
        } else {
            Vec::new()
        }
    }

    fn collect_origins<'a>(
        &'a self,
        expr: &Expr,
        locals: &[Local],
        origins: &mut Vec<TraceOrigin<'a>>,
        visited: &mut HashSet<LocalId>,
    ) -> bool {
        if let Some(branches) = expr.kind.branch_values() {
            return branches
                .into_iter()
                .all(|branch| self.collect_origins(branch, locals, origins, visited));
        }
        if let Some(local) = expr.local_read() {
            return self.collect_local_origins(local, locals, origins, visited);
        }
        self.recording(expr.at, Node::Expression(expr))
            .is_some_and(|source| {
                origins.push(source);
                true
            })
    }

    /// CTRL-10, TST-4, TST-16: the sources supplying a trace choice.
    /// An unresolved non-null arm leaves the choice without a plan.
    pub fn recording_origins(&self, value: &Value, locals: &[Local]) -> Vec<TraceOrigin<'_>> {
        let mut origins = Vec::new();
        let mut visited = HashSet::new();
        let unresolved = value.any_result(&mut |arm| {
            if arm.null_only {
                false
            } else if let Some(local) = arm.local() {
                !self.collect_local_origins(local, locals, &mut origins, &mut visited)
            } else if let Some(expr) = arm.expression() {
                !self.collect_origins(expr, locals, &mut origins, &mut visited)
            } else {
                true
            }
        });
        if unresolved { Vec::new() } else { origins }
    }

    /// TST-16: the possible sources of a test-local trace.
    pub fn local_origins(&self, local: LocalId, locals: &[Local]) -> Vec<TraceOrigin<'_>> {
        let mut origins = Vec::new();
        let mut visited = HashSet::new();
        if self.collect_local_origins(local, locals, &mut origins, &mut visited) {
            origins
        } else {
            Vec::new()
        }
    }

    fn collect_local_origins<'a>(
        &'a self,
        local: LocalId,
        locals: &[Local],
        origins: &mut Vec<TraceOrigin<'a>>,
        visited: &mut HashSet<LocalId>,
    ) -> bool {
        // Shared bindings only contribute their origins on the first visit.
        if !visited.insert(local) {
            return true;
        }
        if let Some(choice) = self.trace_choices.get(&local) {
            return self.collect_origins(choice, locals, origins, visited);
        }
        self.trace_origin(local, locals).is_some_and(|source| {
            origins.push(source);
            true
        })
    }

    /// The run here, or its first copy for an unrolled loop (CTRL-12).
    pub fn eval(&self, at: Location) -> Option<&Result<RunPlan, Unwritten>> {
        self.evals
            .iter()
            .find(|(written, _)| *written == at)
            .map(|(_, plan)| plan)
    }

    /// The run at `at` in the typed statement or expression being
    /// written. Only an unrolled loop can need a different plan for
    /// each copy of the same source expression (CTRL-12, TYPE-18).
    pub fn eval_in(&self, at: Location, source: Node<'_>) -> Option<&Result<RunPlan, Unwritten>> {
        let Some(copies) = self.pass_evals.get(&at) else {
            return self.eval(at);
        };
        let mut found = None;
        let mut visit = |value: &Expr| {
            if value.at == at
                && let Some((_, (_, plan))) = copies.iter().find(|(expr, _)| expr == value)
            {
                found = Some(plan);
            }
        };
        match source {
            Node::Expression(value) => visit(trace_tail(value)),
            Node::Statement(statement) => {
                hgl_analyser::hir::walk_statements(std::slice::from_ref(statement), &mut visit)
            }
        }
        found.or_else(|| self.eval(at))
    }

    /// CTRL-10: like graphs::alternative_statements, count a discarded
    /// block's tail and a non-block `else if` as statements. The typed
    /// walk sees only expressions here. Value blocks keep their tails.
    fn discarded(&mut self, value: &Expr) {
        match &value.kind {
            ExprKind::Block {
                value: Some(tail), ..
            } => self.discarded_statement(tail),
            ExprKind::If {
                then, otherwise, ..
            } => {
                for arm in std::iter::once(then.as_ref()).chain(otherwise.as_deref()) {
                    if let Some(tail) = crate::graphs::parts(arm).1 {
                        self.discarded_statement(tail);
                    }
                }
            }
            _ => {}
        }
    }

    fn discarded_statement(&mut self, value: &Expr) {
        self.by_place
            .entry(value.at)
            .or_insert_with(|| TestStatement::expression(value));
        self.discarded(value);
    }

    /// `code` lowers a statement of the test's own block or of a `raises` one.
    fn insert(&mut self, statement: &Stmt, values: &Values, code: Option<&Lower>) {
        if let Stmt::Declare {
            local,
            value: Some(value),
        } = statement
            && crate::types::is_optional_trace(&values.locals[*local].ty)
            && let Some(source) = recording_source(value)
        {
            self.optional_sources.insert(*local, source.clone());
        }
        if let Stmt::Declare {
            local,
            value: Some(value),
        } = statement
            && matches!(values.locals[*local].ty, Type::Trace { .. })
            && (value.kind.branch_values().is_some() || value.local_read().is_some())
        {
            self.trace_choices.insert(*local, value.clone());
        }
        let at = statement_at(statement, values.locals);
        let mut action = TestStatement::of(statement, values);
        if let (TestStatement::Other(Other::Value(_)), Some(lower)) = (&action, code) {
            let block = lower.block(std::slice::from_ref(statement));
            // One that has no lowered form keeps its name.
            let missing = |action: &Action| {
                matches!(action.kind, StatementKind::Typed(_)) && action.plan.is_none()
            };
            if !block.statements.iter().any(missing) {
                action = TestStatement::Code(block);
            }
        }
        match self.by_place.entry(at) {
            Entry::Vacant(entry) => {
                entry.insert(action);
            }
            // CTRL-12: declarations and assertions can name different
            // locals in each copy, and so can lowered code. The enclosing
            // pass blocks share a place too.
            Entry::Occupied(entry)
                if (matches!(action, TestStatement::Code(_))
                    || matches!(
                        statement,
                        Stmt::Declare { .. } | Stmt::Assert { .. } | Stmt::AssertRaises { .. }
                    ))
                    && !(matches!(entry.get(), TestStatement::Other(_))
                        && matches!(action, TestStatement::Other(_))) =>
            {
                self.passes
                    .entry(at)
                    .or_default()
                    .push((statement.clone(), action));
            }
            _ => {}
        }
        if let Stmt::Expr(value) = statement {
            self.discarded(value);
        }
    }
}

/// CTRL-10: follow only result arms. A missing arm supplies no recording.
fn recording_source(value: &Expr) -> Option<&Expr> {
    if value.local_read().is_some() || matches!(value.kind, ExprKind::Eval { .. }) {
        return Some(value);
    }
    value
        .kind
        .branch_values()?
        .into_iter()
        .find_map(recording_source)
}

/// What a test does at one place (TST-3). A run is named by its place
/// in [`Runs::eval`] so it shares the plan that later passes update.
#[derive(Debug)]
pub enum TestStatement {
    /// A bare `eval` or `run` at the statement's own place (TST-8, TST-17).
    Bare,
    /// A trace bound once (TST-16).
    Let {
        /// The local the test reads it from.
        local: LocalId,
        /// The run, cells or alias it keeps. For other initializers, such
        /// as a conditional, the statement supplies ordinary value code.
        value: Option<Side>,
    },
    /// A harness comparison (TST-4, EXPR-2).
    Compare {
        /// The trace evaluated first.
        left: Side,
        /// `abs` and `rel`, each an `f64` evaluated once, in the order
        /// written, between the two traces (EXPR-13). One left out is zero.
        within: Vec<(Tolerance, Value)>,
        /// The trace evaluated second.
        right: Side,
        /// True for `!=`.
        negated: bool,
    },
    /// TST-4: check a boolean, including a comparison used as a value.
    Assert {
        /// What must evaluate to true.
        holds: Box<Value>,
    },
    /// Expect an escaping failure from this block (TST-10, TST-11).
    Raises {
        /// The execution code to match.
        code: String,
        /// The block's statements in order, as in [`TestPlan::statements`].
        body: Vec<Location>,
    },
    /// RUN-6, TST-17: an integration test's `inject run_config{...}`.
    Configure {
        /// The local that the configuration is read from, by the test and by each run
        /// that leaves a bound out ([`Bounds::inherited`]).
        local: LocalId,
        /// Its entries, in the order written. Any other field is null.
        given: Vec<(Field, Operand)>,
    },
    /// TST-3: an ordinary statement of the test's own block or of a `raises` one,
    /// in the form of a value function's. A statement inside it that is an action
    /// of the test stays [typed](StatementKind::Typed): [`TestPlan::step_for`]
    /// gives that action.
    Code(Block),
    /// What the run plan leaves to another part of lowering.
    Other(Other),
}

/// An option of a comparison of traces (TST-4, NUM-4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tolerance {
    /// `abs`: how far apart two numbers may be.
    Absolute,
    /// `rel`: the same, as a part of the greater magnitude.
    Relative,
}

impl Tolerance {
    /// The option of the name `name`. The analyser refuses any other.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "abs" => Some(Self::Absolute),
            "rel" => Some(Self::Relative),
            _ => None,
        }
    }

    /// As it is written.
    pub fn name(self) -> &'static str {
        match self {
            Self::Absolute => "abs",
            Self::Relative => "rel",
        }
    }
}

/// Why a statement has no action in the run plan.
#[derive(Debug, PartialEq, Eq)]
pub enum Other {
    /// SVC-11: a binding supplies services to each run.
    Bind,
    /// TST-3: any other value code, named for diagnostics: a statement inside
    /// another, and one with no lowered form.
    Value(&'static str),
}

/// Whether `source` holds a trace comparison, including one in a nested statement (TST-4).
pub fn compares_traces(source: &Expr) -> bool {
    let mut compares = false;
    walk_statements(&[Stmt::Expr(source.clone())], &mut |part| {
        compares |= matches!(part.kind, ExprKind::TraceCompare { .. });
    });
    compares
}

/// A comparison of two traces that is a value, and no assertion of its own (TST-4): bound by
/// a `let`, or a part of a condition. [`TestStatement::Compare`] has the same parts.
#[derive(Debug, Clone)]
pub struct Compared {
    /// The trace evaluated first.
    pub left: Side,
    /// The options, as [`TestStatement::Compare`] has them (EXPR-13).
    pub within: Vec<(Tolerance, Value)>,
    /// The trace evaluated second.
    pub right: Side,
    /// True for `!=`.
    pub negated: bool,
}

impl Compared {
    /// What `value` compares, where it is such a comparison and each side is a trace that
    /// [`Side::of`] has.
    pub(crate) fn of(value: &Expr, values: &Values) -> Option<Self> {
        let ExprKind::TraceCompare {
            left,
            within,
            right,
            negated,
        } = &value.kind
        else {
            return None;
        };
        let (left, right) = (Side::of(left)?, Side::of(right)?);
        let within = within.iter().filter_map(|entry| {
            Some((Tolerance::named(&entry.field)?, values.value(&entry.value)))
        });
        Some(Self {
            left,
            within: within.collect(),
            right,
            negated: *negated,
        })
    }
}

/// One side of a trace comparison or the value of a trace binding (TST-4, TST-16).
#[derive(Debug, Clone)]
pub enum Side {
    /// A recording, by its place in [`Runs::eval`].
    Eval(Location),
    /// A trace written out (TST-5 to TST-7).
    Cells {
        /// Where the trace is written.
        at: Location,
        /// The payload type before taking its delta. Boxing it keeps a
        /// pair of sides small even when neither is a literal.
        ty: Box<Type>,
        /// The publications, including their times and gaps.
        cells: Vec<Cell>,
    },
    /// A trace bound earlier in the test.
    Local(LocalId),
}

impl Side {
    /// Classify a typed expression that supplies a trace (TST-4, TST-16).
    pub fn of(value: &Expr) -> Option<Self> {
        let value = trace_tail(value);
        match &value.kind {
            ExprKind::Eval { .. } => Some(Self::Eval(value.at)),
            ExprKind::Trace(cells) => Some(Self::Cells {
                at: value.at,
                ty: Box::new(value.ty.trace_payload()?),
                cells: cells.clone(),
            }),
            _ => value.local_read().map(Self::Local),
        }
    }
}

/// CTRL-10: empty blocks supply their tail. Use the same expression when
/// classifying a trace and finding its eval in an unrolled pass (CTRL-12).
fn trace_tail(mut value: &Expr) -> &Expr {
    while let ExprKind::Block {
        statements,
        value: Some(inner),
        ..
    } = &value.kind
        && statements.is_empty()
    {
        value = inner;
    }
    value
}

impl TestStatement {
    fn expression(value: &Expr) -> Self {
        if matches!(value.kind, ExprKind::Eval { .. }) {
            Self::Bare
        } else {
            Self::Other(Other::Value("an expression statement in a test"))
        }
    }

    fn of(statement: &Stmt, values: &Values) -> Self {
        let locals = values.locals;
        match statement {
            Stmt::Expr(value) => Self::expression(value),
            Stmt::Inject { local, config, .. }
                if locals[*local].kind == LocalKind::Inject(Injectable::RunConfig)
                    && let Ok(given) = entries(config) =>
            {
                Self::Configure {
                    local: *local,
                    given,
                }
            }
            Stmt::Declare {
                local,
                value: Some(value),
            } if matches!(locals[*local].ty, Type::Trace { .. }) => Self::Let {
                local: *local,
                value: Side::of(value),
            },
            Stmt::Assert { condition, .. }
                if let Some(compared) = Compared::of(condition, values) =>
            {
                let Compared {
                    left,
                    within,
                    right,
                    negated,
                } = compared;
                Self::Compare {
                    left,
                    within,
                    right,
                    negated,
                }
            }
            Stmt::Assert { condition, .. } => Self::Assert {
                holds: Box::new(values.value(condition)),
            },
            Stmt::AssertRaises {
                code: Some(code),
                body,
                ..
            } => Self::Raises {
                code: code.clone(),
                body: body.iter().map(|s| statement_at(s, locals)).collect(),
            },
            _ => Self::Other(Other::Value(value_form(statement, locals))),
        }
    }
}

/// The form left to ordinary value lowering, for a diagnostic (TST-3).
fn value_form(statement: &Stmt, locals: &[Local]) -> &'static str {
    match statement {
        Stmt::Bind(_) => "a `bind` statement in a test",
        Stmt::Assert { .. } => "an `assert` statement in a test",
        Stmt::AssertRaises { .. } => "an `assert raises` statement in a test",
        Stmt::Declare { local, .. } if locals[*local].kind == LocalKind::Var => {
            "a `var` statement in a test"
        }
        Stmt::Declare { .. } => "a `let` statement in a test",
        Stmt::Assign { .. } | Stmt::AssignPlace { .. } => "an assignment in a test",
        Stmt::Output { .. } => "an output assignment in a test",
        Stmt::ChannelStatus { .. } => "a channel status assignment in a test",
        Stmt::Inject { .. } => "an `inject` statement in a test",
        Stmt::Hook { .. } => "a node hook in a test",
        Stmt::Return { .. } => "a `return` statement in a test",
        Stmt::Yield { .. } => "a `yield` statement in a test",
        Stmt::For { .. } => "a `for` loop in a test",
        Stmt::While { .. } => "a `while` loop in a test",
        Stmt::Switch { .. } => "a `switch` statement in a test",
        Stmt::Expr(_) => "an expression statement in a test",
        Stmt::Unread { .. } => "an unread statement in a test",
    }
}

/// The reads of a test's assertions. Its locals are ordinary values. The
/// statements inside a condition stay typed, with their lowered form beside
/// them for a target that reads no typed tree.
struct Asserted<'a>(&'a Lower<'a>);

impl Reads for Asserted<'_> {
    fn value_block(&self, statements: &[Stmt], _: &[Local]) -> Block {
        let lowered = statements.iter().map(|statement| {
            let source = std::slice::from_ref(statement);
            let made = self.0.block(source).statements.into_iter();
            made.map(|action| Action {
                plan: action.plan.or(Some(Box::new(action.kind))),
                ..Action::new(action.at, StatementKind::Typed(Box::new(statement.clone())))
            })
        });
        Block {
            statements: lowered.flatten().collect(),
        }
    }

    fn plans_parts(&self) -> bool {
        true
    }

    fn input(&self, _: LocalId) -> bool {
        false
    }

    fn checked(&self, _: LocalId) -> bool {
        false
    }
}

/// The tests of a program and each application's run statement.
#[derive(Default)]
pub struct Runs {
    /// Each test by the module's position and the test's.
    tests: BTreeMap<(usize, usize), TestPlan>,
    /// By the module's position, its application's run statement
    /// (UNIT-14).
    applications: BTreeMap<usize, Result<RunPlan, Unwritten>>,
}

impl Runs {
    /// The runs of `program`, each lowered with `instances`, `operations` and
    /// `readers` (GEN-2, ERR-12), and an anonymous graph it calls with at
    /// most `passes` passes (CTRL-5).
    pub fn of(
        program: &Program,
        instances: &Instances,
        operations: &Operations,
        readers: &Collector,
        passes: usize,
    ) -> Runs {
        let mut runs = Runs::default();
        // A test has no parameter and gives nothing.
        let signature = Signature {
            generics: Vec::new(),
            parameters: Vec::new(),
            result: None,
            reference: false,
        };
        for (module, unit) in program.modules.iter().enumerate() {
            for (test, body) in unit.test_bodies.iter().enumerate() {
                let Some(body) = body else { continue };
                let site = Site {
                    program,
                    instances,
                    locals: &body.locals,
                    statements: &body.statements,
                    hoisted: &[],
                    // A test's statements are value code: an eval's entry
                    // binds no connection of the test's (CEVAL-1).
                    bound: &[],
                    is_connection: &|_| false,
                    readers,
                    unrolled: false,
                    result: None,
                    passes,
                };
                let copies = Copies::of(program, body);
                let pending = Pending::default();
                let optimisations = crate::optimise::Optimisations::of(body);
                let lower = Lower {
                    program,
                    signature: &signature,
                    body,
                    returns: Returns::Tests,
                    copies: &copies,
                    optimisations: Some(&optimisations),
                    selected_empty: false,
                    reads: &[],
                    calls: Calls::of(instances, operations, &copies, &pending),
                };
                let asserted = Asserted(&lower);
                let values = Values {
                    reads: &asserted,
                    ..Values::settled(program, body, instances, operations, &copies, &pending)
                };
                let mut plan = TestPlan {
                    locals: crate::code::locals(program, body),
                    ..TestPlan::default()
                };
                // SVC-11: the analyser keeps bindings outside the body.
                for bind in unit.binds.iter().filter(|bind| bind.test == Some(test)) {
                    plan.statements.push(bind.at);
                    plan.by_place
                        .insert(bind.at, TestStatement::Other(Other::Bind));
                }
                plan.statements.extend(
                    body.statements
                        .iter()
                        .map(|s| statement_at(s, &body.locals)),
                );
                // RUN-3: an eval stands only among a test's statements;
                // one given as another's trace is found inside it.
                // A compound assignment, `items[i] += 1`, keeps its place
                // and a copy of it in the call it makes (EXPR-3): an eval
                // read there is one eval, planned once.
                let mut first = HashMap::new();
                // The statements that a target meets as actions of the test.
                // The walk reaches a `raises` before its body.
                let mut own: HashSet<*const Stmt> =
                    body.statements.iter().map(std::ptr::from_ref).collect();
                walk_statement_nodes(&body.statements, &mut |node| match node {
                    Node::Statement(statement) => {
                        if let Stmt::AssertRaises { body, .. } = statement {
                            own.extend(body.iter().map(std::ptr::from_ref));
                        }
                        let code = own.contains(&std::ptr::from_ref(statement));
                        plan.insert(statement, &values, code.then_some(&lower));
                    }
                    Node::Expression(value) if matches!(value.kind, ExprKind::Eval { .. }) => {
                        let at = value.at;
                        let original = match first.entry(at) {
                            Entry::Vacant(entry) => {
                                entry.insert(value);
                                plan.evals.push((at, eval(&site, value)));
                                return;
                            }
                            Entry::Occupied(entry) => *entry.get(),
                        };
                        // CTRL-12: a pass can change the inputs of the run
                        // itself. A copied place in an assignment is identical.
                        if original == value {
                            return;
                        }
                        let copies = plan.pass_evals.entry(at).or_default();
                        if !copies.iter().any(|(expr, _)| expr == value) {
                            let copy = (at, eval(&site, value));
                            crate::check::debug_runs(std::slice::from_ref(&copy), &site);
                            copies.push((value.clone(), copy));
                        }
                    }
                    Node::Expression(_) => {}
                });
                crate::check::debug_runs(&plan.evals, &site);
                plan.copies = copies;
                runs.tests.insert((module, test), plan);
            }
            // UNIT-14, RUN-1: an application's run statement, read with
            // its own locals: the injected `run_config`, and those
            // declared inside its arguments. Its value code binds no
            // connection, as an eval's does not.
            if let Some(run) = &unit.run_body {
                let site = Site {
                    program,
                    instances,
                    locals: &run.locals,
                    statements: &[],
                    hoisted: &[],
                    bound: &[],
                    is_connection: &|_| false,
                    readers,
                    unrolled: false,
                    result: None,
                    passes,
                };
                let plan = vec![(run.at, application(&site, run))];
                crate::check::debug_runs(&plan, &site);
                if let Some((_, plan)) = plan.into_iter().next() {
                    runs.applications.insert(module, plan);
                }
            }
        }
        runs
    }

    /// The plan of the run statement of the application module
    /// `module` (UNIT-14). `None` where it is no application, or its
    /// statement was not read.
    pub fn application(&self, module: usize) -> Option<&Result<RunPlan, Unwritten>> {
        self.applications.get(&module)
    }

    /// Each application, by its module's position, and the plan of its
    /// run statement, for the printed form.
    pub fn applications(&self) -> impl Iterator<Item = (usize, &Result<RunPlan, Unwritten>)> {
        self.applications
            .iter()
            .map(|(module, plan)| (*module, plan))
    }

    /// TST-3: the statements of a test, even where it has no runs.
    pub fn test(&self, module: usize, test: usize) -> Option<&TestPlan> {
        self.tests.get(&(module, test))
    }

    /// The plan of the eval written at `at` in test `test` of module
    /// `module`. `None` where no eval stands there. For a field loop
    /// this gives the first pass. [`TestPlan::eval_in`] resolves each copy.
    pub fn eval(
        &self,
        module: usize,
        test: usize,
        at: Location,
    ) -> Option<&Result<RunPlan, Unwritten>> {
        self.test(module, test)?.eval(at)
    }

    /// Each test, by module and test, and its plans in the
    /// order the walk of the test's statements first meets each eval,
    /// for the printed form. That is not always the order written: the
    /// walk meets an eval among a call's arguments before one in the
    /// bounds of the eval around it, though the bounds are evaluated
    /// first (EXPR-2). A target finds a plan by its place
    /// ([`Runs::eval`]), not by this order.
    pub fn tests(&self) -> impl Iterator<Item = ((usize, usize), &[Planned])> {
        self.tests
            .iter()
            .map(|(key, plan)| (*key, plan.evals.as_slice()))
    }

    /// The number of distinct source runs, counting an unrolled site once.
    pub fn len(&self) -> usize {
        self.tests
            .values()
            .map(|plan| plan.evals.len())
            .sum::<usize>()
            + self.applications.len()
    }

    /// True where the program has no run.
    pub fn is_empty(&self) -> bool {
        self.applications.is_empty() && self.tests.values().all(|plan| plan.evals.is_empty())
    }

    /// Every planned run in `self`, mutable, for post-lowering passes such as
    /// sink marking (FN-3).
    pub(crate) fn plans_mut(&mut self) -> impl Iterator<Item = &mut Result<RunPlan, Unwritten>> {
        let evals = self.tests.values_mut().flat_map(|test| {
            let copies = test.pass_evals.values_mut().flatten().map(|(_, plan)| plan);
            test.evals.iter_mut().chain(copies).map(|(_, plan)| plan)
        });
        evals.chain(self.applications.values_mut())
    }
}

/// One run: an eval's (TST-5, TST-8, CEVAL-1), or an application's
/// run statement (UNIT-14, RUN-1).
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct RunPlan {
    /// The `eval` expression, or the run statement.
    pub at: Location,
    /// The target call, for diagnostics on the result (TST-5).
    pub call_at: Location,
    /// RUN-6, CRUN-2: evaluated before `given` (EXPR-13).
    pub bounds: Bounds,
    /// What the run evaluates before its entry is wired, in evaluation
    /// order (EXPR-2): the arguments written, then the defaults held,
    /// in parameter order. `given[i]` is `Operand::Input { index: i }`
    /// of `call`. Held or not, each is evaluated as the run's graph is
    /// built, after its bounds are checked (CRUN-2, CRUN-3): an
    /// argument's failure is the run's in construction (RUN-4, CRUN-6),
    /// whether or not the run is `sequenced` (#2078).
    pub given: Vec<Given>,
    /// EXPR-2: `bounds` and each of `given` is held, one at a time, in
    /// that order.
    pub sequenced: bool,
    /// The target's call over `given`: a held call of a temporal
    /// function or service, or a lifted value function (TST-5, FN-6), whose last
    /// step gives the result.
    pub call: Result<Run, Unwritten>,
    /// CEVAL-1, CRUN-8: what core's `record` records, an application's
    /// output among them (RUN-1); `None` for a target with no result
    /// (TST-8).
    pub record: Option<Record>,
    /// RUN-3, CRUN-4, CRUN-5.
    pub mode: Mode,
}

/// One input of a run's entry, evaluated before the entry is wired.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum Given {
    /// A trace argument, given through core's `replay`: always an input.
    Replayed(Replayed),
    /// A `const` argument or a default, held where the run is
    /// sequenced (EXPR-2).
    #[non_exhaustive]
    Held {
        /// The argument's value (`Operand::Value`) or the default
        /// (`Operand::Default`, UNIT-7).
        value: Operand,
        /// The type it is held as.
        ty: Type,
        /// FN-1, FN-6: whether the parameter is declared `const`. A lifted
        /// call can also hold an ordinary parameter's default here.
        constant: bool,
    },
}

/// A trace given to an input through core's `replay` (CEVAL-1, CEVAL-2).
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Replayed {
    /// The argument.
    pub at: Location,
    /// The input's type.
    pub ty: Type,
    /// Core's `replay` of `ty`.
    pub replay: Result<CoreCall, Unwritten>,
    /// What is replayed.
    pub trace: Trace,
    /// TYPE-14: wrap each recorded delta for a nullable replay input.
    pub nullable_widening: bool,
}

/// The trace a `replay` is given.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum Trace {
    /// Written out (TST-6, TST-7), each cell with its publication, the
    /// whole value or a delta (TST-5, TYPE-16).
    Cells(Vec<Cell>),
    /// A `let` of a trace, or an eval's recording, read as it is
    /// (TST-16; CEVAL-2).
    Value(Operand),
}

/// An instance of a temporal function of core's: `replay` or `record`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct CoreCall {
    /// The function, by its module's position and its own.
    pub declaration: (usize, usize),
    /// Its position in [`Instances`] (GEN-2).
    pub instance: usize,
}

/// What a run records (CEVAL-1, CRUN-8).
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Record {
    /// The type of the target's result.
    pub ty: Type,
    /// Core's `record` of `ty`.
    pub record: Result<CoreCall, Unwritten>,
    /// TST-5: the result is compared as the value read whole after each
    /// publication, since `delta<T>` is no T and T is no window
    /// (TYPE-11). The target says whether it can write that read.
    /// False for an application, whose output is compared with nothing.
    pub whole: bool,
}

/// A run's bounds (RUN-6, CRUN-2).
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct Bounds {
    /// The entries of `eval{...}`, in the order written.
    pub given: Vec<(Field, Operand)>,
    /// The injected `run_config` each field not given is read from, a
    /// local of the body the plan's value code is read in: an
    /// integration test's (TST-17), or an application's run statement's,
    /// every field of whose run is that configuration's (RUN-6). Else
    /// each field not given is null.
    pub inherited: Option<LocalId>,
    /// EXPR-2: the entries are held, one at a time, in the order written.
    pub sequenced: bool,
}

impl Bounds {
    /// True where the run is given bounds at all.
    pub fn configured(&self) -> bool {
        !self.given.is_empty() || self.inherited.is_some()
    }
}

/// A field of core's `RunConfig` (CAP-7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Field {
    /// Where the run starts, inclusive.
    Start,
    /// Where it ends, exclusive.
    End,
    /// How long it runs from its start.
    Length,
}

impl Field {
    /// The fields in the order `RunConfig` declares them.
    pub const ALL: [Field; 3] = [Field::Start, Field::End, Field::Length];

    /// The field's name in HGL.
    pub fn name(self) -> &'static str {
        match self {
            Field::Start => "start",
            Field::End => "end",
            Field::Length => "length",
        }
    }

    /// The field named `name`.
    pub fn named(name: &str) -> Option<Field> {
        Field::ALL.into_iter().find(|field| field.name() == name)
    }
}

/// A run's mode (RUN-3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Mode {
    /// `eval`: simulated time (CRUN-4).
    Simulation,
    /// `run`, in an integration test (TST-17) or an application's run
    /// statement: real time (CRUN-5).
    RealTime,
}

/// The plan of `value`, an `eval target(...)` of a test at `site`.
fn eval(site: &Site, value: &Expr) -> Result<RunPlan, Unwritten> {
    let ExprKind::Eval { call, .. } = &value.kind else {
        return Err(Unwritten::ruled_out(value.at, "TST-5"));
    };
    let Some(wiring) = run_wiring(site.program, call, &value.ty) else {
        return Err(Unwritten::ruled_out(call.at, "TST-5"));
    };
    wired(site, value, wiring)
}

/// [`eval`], wired with `wiring`.
pub(crate) fn wired(site: &Site, value: &Expr, wiring: Wiring) -> Result<RunPlan, Unwritten> {
    let ExprKind::Eval {
        call,
        config,
        inherited,
        real_time,
    } = &value.kind
    else {
        return Err(Unwritten::ruled_out(value.at, "TST-5"));
    };
    planned(
        site,
        Part {
            at: value.at,
            call,
            config,
            inherited: *inherited,
            real_time: *real_time,
            inputs: &wiring.inputs,
            result: wiring.result,
            compared: true,
            temporal: false,
        },
    )
}

/// The plan of `run`, an application's run statement at `site`
/// (UNIT-14). RUN-1: "its run statement is `run call` or `eval call` ...
/// The entry's result, if any, is the run's output", recorded as an
/// eval's is (CRUN-8); an entry has no temporal parameter, so nothing is
/// replayed. RUN-6: "a field the statement does not name is the
/// injected configuration's", and it names none.
fn application(site: &Site, run: &hgl_analyser::hir::Run) -> Result<RunPlan, Unwritten> {
    if !matches!(run.call.kind, ExprKind::Call { .. }) {
        return Err(Unwritten::ruled_out(run.call.at, "RUN-1"));
    }
    let inherited = run
        .locals
        .iter()
        .position(|local| local.kind == LocalKind::Inject(Injectable::RunConfig));
    planned(
        site,
        Part {
            at: run.at,
            call: &run.call,
            config: &[],
            inherited,
            real_time: run.real_time,
            inputs: &[],
            result: run_result(site.program, run),
            compared: false,
            // RUN-1: "a run statement's call is of an entry", a temporal
            // function, native or not: its call is held, never lifted.
            temporal: true,
        },
    )
}

/// What a run is planned from: an eval's or a run statement's parts.
struct Part<'a> {
    /// The eval or the run statement.
    at: Location,
    /// The call of the target.
    call: &'a Expr,
    /// The entries of `eval{...}`.
    config: &'a [ConfigEntry],
    /// The injected `run_config`, where its fields are inherited.
    inherited: Option<LocalId>,
    /// `run`, not `eval` (RUN-3).
    real_time: bool,
    /// Each input a trace is replayed to, by the argument's position.
    inputs: &'a [(usize, Type)],
    /// The type of the target's result, where it has one.
    result: Option<Type>,
    /// True where the result is compared with a trace (TST-5).
    compared: bool,
    /// True where the target is known to be temporal whatever its
    /// declaration: an application's entry (RUN-1), a native one
    /// among them (NATIVE-1). A temporal `fn` or service is also wired as
    /// a held call, and a value function is lifted (TST-5).
    temporal: bool,
}

/// The plan of the run `part` describes, at `site`.
fn planned(site: &Site, part: Part) -> Result<RunPlan, Unwritten> {
    let program = site.program;
    let Part {
        at: run_at,
        call,
        config,
        inherited,
        real_time,
        inputs,
        result,
        compared,
        temporal: entry,
    } = part;
    let ExprKind::Call {
        callee, arguments, ..
    } = &call.kind
    else {
        return Err(Unwritten::ruled_out(call.at, "TST-5"));
    };
    let signature = callee.declaration().and_then(|(module, declaration)| {
        match program.modules[module].details.get(declaration) {
            Some(Detail::Callable(signature)) => Some(signature),
            _ => None,
        }
    });
    // TST-5, SVC-3 and SVC-3a: wire a service as a temporal call.
    // Ordinary service wiring resolves its instance, including the default path.
    let kind = callee
        .declaration()
        .map(|(module, declaration)| program.modules[module].declarations[declaration].kind);
    let temporal = entry
        || matches!(
            kind,
            Some(
                DeclarationKind::Function(Role::Temporal)
                    | DeclarationKind::Dispatch
                    | DeclarationKind::Interface(_)
                    | DeclarationKind::Mesh
            )
        );
    // The defaults of the `const` parameters the call leaves out, which
    // are evaluated after the arguments written (EXPR-2); of a value
    // function, which is lifted, of every parameter it leaves out, which
    // binds as configuration (FN-6).
    let left: Vec<_> = signature
        .map(|signature| {
            signature
                .parameters
                .iter()
                .enumerate()
                .filter(|(index, parameter)| {
                    (parameter.constant || !temporal)
                        && !crate::calls::names_instance(kind, parameter)
                        && !arguments
                            .iter()
                            .any(|argument| argument.parameter == Some(*index))
                })
                .filter_map(|(index, parameter)| {
                    match left_out(program, callee, index, parameter) {
                        Some(LeftOut::Default(default)) => {
                            Some((index, parameter.constant, default))
                        }
                        _ => None,
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    // EXPR-2, EXPR-13, FN-15: hold each part in order if two may fail
    // or one can change a later read. An input that evaluates
    // to a recording and may fail is held too.
    let entries = || config.iter().map(|entry| &entry.value);
    let failing = arguments
        .iter()
        .map(|argument| &argument.value)
        .chain(left.iter().map(|(_, _, default)| &**default))
        .chain(entries())
        .filter(|part| may_fail(part))
        .count();
    let bounds = bounds(site, config, inherited)?;
    let sequenced = failing > 1
        || bounds.sequenced
        || arguments.iter().any(|argument| {
            let value = &argument.value;
            changes_in_scope(program, site.locals, value)
                || (matches!(value.ty, Type::Trace { .. })
                    && !matches!(value.kind, ExprKind::Trace(_))
                    && may_fail(value))
        });
    // CEVAL-1: "core's `replay` wired to each temporal input of the
    // target", each given its literal or recorded trace (CEVAL-2); with a
    // `const` argument held where the run is sequenced.
    let mut given = Vec::new();
    // The positions a held call takes, or those a lifted one does, each of
    // these with the type of its replay.
    let mut positions = Vec::new();
    let mut lifted = Vec::new();
    // The inputs are in the order of the arguments they are of.
    let mut inputs = inputs.iter().peekable();
    for (position, argument) in runtime_arguments(arguments) {
        let at = argument.value.at;
        if !matches!(argument.value.ty, Type::Trace { .. }) {
            let constant = argument
                .parameter
                .and_then(|index| signature?.parameters.get(index))
                .is_some_and(|parameter| {
                    parameter.constant && !crate::calls::names_instance(kind, parameter)
                });
            if sequenced && constant {
                given.push(Given::Held {
                    value: Operand::Value {
                        value: held(&argument.value),
                    },
                    ty: argument.value.ty.clone(),
                    constant,
                });
                if temporal {
                    positions.push(position);
                } else {
                    lifted.push((position, None));
                }
            }
            continue;
        }
        note(Work::ReplayPosition);
        let Some((_, ty)) = inputs.next_if(|(given, _)| *given == position) else {
            return Err(Unwritten::ruled_out(at, "CEVAL-1"));
        };
        let trace = match &argument.value.kind {
            ExprKind::Trace(cells) => Trace::Cells(cells.clone()),
            _ => Trace::Value(Operand::Value {
                value: held(&argument.value),
            }),
        };
        let nullable_widening = matches!(trace, Trace::Value(_))
            && matches!(
                (ty, argument.value.ty.trace_payload()),
                (Type::Nullable(payload), Some(actual)) if **payload == actual
            );
        given.push(Given::Replayed(Replayed {
            at,
            ty: ty.clone(),
            replay: core(site, "replay", ty, at),
            trace,
            nullable_widening,
        }));
        if temporal {
            positions.push(position);
        } else {
            lifted.push((position, Some(ty.clone())));
        }
    }
    // EXPR-2: "the arguments written, then the defaults of those left
    // out": where the parts are held, each default is held too, in the
    // order of the parameters. A value function's default that cannot
    // fail is the same value wherever it is evaluated: its lifted node
    // binds it where it is wired.
    let mut defaults = Vec::new();
    if sequenced {
        for (index, constant, default) in left {
            if !temporal && !may_fail(&default) {
                continue;
            }
            let ty = default.ty.clone();
            given.push(Given::Held {
                value: wire::default_operand(index, default, 0),
                ty,
                constant,
            });
            defaults.push(index);
        }
    }
    let wired = if temporal {
        wire::held_call(
            site,
            call,
            Held {
                given: &positions,
                defaults: &defaults,
                raw: &[],
                widened: &[],
                named: None,
            },
        )
    } else {
        // TST-5: "A selected value helper uses ordinary lifting".
        wire::lifted(site, call, &lifted, &defaults, result.as_ref())
    };
    // CEVAL-1: "and the target's result as the entry's", recorded under
    // the run's key (CRUN-8).
    let record = result.map(|ty| Record {
        record: core(site, "record", &ty, call.at),
        // TST-5: "one written as a T [is compared] with the value the
        // result holds once its cycle has published". A window's trace
        // holds its arrivals (TYPE-11): no cell of it is written whole.
        whole: compared
            && Type::delta(ty.clone()) != ty
            && !matches!(ty, Type::RollingWindow { .. }),
        ty,
    });
    Ok(RunPlan {
        at: run_at,
        call_at: call.at,
        bounds,
        given,
        sequenced,
        call: wired,
        record,
        mode: if real_time {
            Mode::RealTime
        } else {
            Mode::Simulation
        },
    })
}

/// `value`, value code of a test or an application, where no statement wires.
fn held(value: &Expr) -> Box<Ordinary> {
    Box::new(Ordinary {
        value: value.clone(),
        inside: Vec::new(),
        after: 0,
    })
}

/// The bounds `config`, an eval's entries, give its run, with each
/// field none names read from `inherited` (RUN-6).
fn bounds(
    site: &Site,
    config: &[ConfigEntry],
    inherited: Option<LocalId>,
) -> Result<Bounds, Unwritten> {
    let values = || config.iter().map(|entry| &entry.value);
    let sequenced = values().filter(|value| may_fail(value)).count() > 1
        || values().any(|value| changes_in_scope(site.program, site.locals, value));
    Ok(Bounds {
        given: entries(config)?,
        inherited,
        sequenced,
    })
}

/// The entries of a configuration in braces, each as an ordinary value (RUN-6).
fn entries(config: &[ConfigEntry]) -> Result<Vec<(Field, Operand)>, Unwritten> {
    let entry = |entry: &ConfigEntry| {
        // The analyser reports a field `RunConfig` does not have.
        let Some(field) = Field::named(&entry.field) else {
            return Err(Unwritten::ruled_out(entry.value.at, "RUN-6"));
        };
        let value = held(&entry.value);
        Ok((field, Operand::Value { value }))
    };
    config.iter().map(entry).collect()
}

/// The instance of core's temporal function `name` for `ty` (CEVAL-1).
fn core(site: &Site, name: &str, ty: &Type, at: Location) -> Result<CoreCall, Unwritten> {
    let program = site.program;
    let Some(declaration) = core_function(program, name) else {
        return Err(Unwritten {
            parameter: Some(name.to_string()),
            ..Unwritten::new(at, &reasons::EVAL_CORE)
        });
    };
    site.instances
        .find(program, declaration, &[GenericArgument::Type(ty.clone())])
        .map(|instance| CoreCall {
            declaration,
            instance: instance.position,
        })
        // CEVAL-1: monomorphisation asks for both with the run's own types.
        .ok_or_else(|| Unwritten::ruled_out(at, "CEVAL-1"))
}
