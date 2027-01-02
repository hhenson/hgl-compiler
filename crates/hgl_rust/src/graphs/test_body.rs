//! Test statements and the runs they wire, in the Rust transpiler.
//! Follow lowering's plan in order, including the body of each raises.

use std::fmt::Write as _;

use hgl_analyser::hir::{Cell, Expr, ExprKind, Local, Node, Stmt, walk_statements};
use hgl_analyser::{Program, Scalar, Type};
use hgl_diagnostics::Location;
use hgl_lower::code::Value;
use hgl_lower::nodes;
use hgl_lower::runs::{
    Compared, Field, Given, Mode, Other, Replayed, RunPlan, Side, TestPlan, TestStatement,
    Tolerance, Trace, TraceKind,
};
use hgl_lower::simple::{self, Simple};
use hgl_lower::statement::statement_at;
use hgl_lower::wire::Operand;

use super::structs::{NULL, holds_window, struct_of};
use super::{Piece, Writer, indent};
use crate::collections::{Changed, Entries, Keyed, PATH as COLLECTIONS, listed};
use crate::composites::{
    PATH, Shape, atomic_type, nullable_keyed, nullable_scalar, nullable_shape,
};
use crate::names::{self, STARTED};
use crate::nodes::{Code, Inside, ordinary_type};
use crate::program::place;
use crate::reasons;
use crate::windows::Window;

/// The last instant of the year 9999, in microseconds from the epoch (TYPE-2).
/// Replay times may lie past the run's exclusive end
/// (CEVAL-2, CRUN-2). The test host limits which cycles run.
const LAST_TIME: i64 = 253_402_300_799_999_999;

/// How to interpret empty updates in composite trace cells (TST-4, TST-5).
#[derive(Clone, Copy)]
pub(super) enum TraceUse {
    /// Replay publishes the leaves named in the input.
    Replay,
    /// An expectation must also distinguish omitted children.
    Expected,
}

/// What the traces at hand need that the test works out (TST-3, TST-5, TST-7). Each value
/// is bound to a name before the traces are made, in the order written (EXPR-2).
#[derive(Default)]
pub(super) struct Computed {
    /// How many names the test has so far.
    names: usize,
    /// The `let` of each value, at the indentation `pad`.
    before: String,
    pad: String,
    /// The `let` of the cells of each recording that is replayed. One can fail, which
    /// is found after the values of all inputs are worked out.
    replays: String,
    /// They stand where a run is wired, whose failure such a value is (RUN-4). Elsewhere
    /// it is one of the test's statement.
    wiring: bool,
    /// RUN-3. That run is in real time.
    real_time: bool,
    /// The times of the trace at hand, each with its place.
    times: Vec<(String, Location)>,
    /// One of these is known only as the test runs, and so is whether they rise.
    late: bool,
    /// The wiring reads when its run starts.
    started: bool,
}

/// Where the text at hand stands in a test.
#[derive(Clone, Copy)]
pub(super) struct Standing {
    /// The place of the test in the module.
    index: usize,
    /// The number of its statement, for a failure (ERR-1).
    statement: usize,
    /// It stands in what a run is given, which has the `test` of the Rust function then. So
    /// no other run can be made, and a failure is a `Fault`.
    in_run: bool,
}

/// Where a value of a test is worked out.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Stands {
    /// Among the statements of the test.
    Statement,
    /// In the bounds of a run (RUN-6).
    Bounds,
    /// Where a run is wired (RUN-4). In the code of a `graph` the store is that of the wiring
    /// (FN-9).
    Wiring { graph: bool },
}

/// What fails where a value is worked out in a run, and elsewhere.
const FAULT: &str = "::hgl_engine::Fault";
const TEST_FAILURE: &str = "::hgl_test_host::TestFailure";

/// What becomes of the recording of an `eval`.
enum Use<'a> {
    /// TST-8. Nothing.
    Dropped,
    /// TST-4. It is compared with these cells, exactly.
    Compared(Written<'a>),
    /// TST-16. It is bound to this Rust name, and `kept` is the host's word for how much
    /// of it is needed.
    Kept { name: String, kept: String },
}

/// A trace written out beside `==` or `!=` (TST-4).
#[derive(Clone, Copy)]
struct Written<'a> {
    cells: &'a [Cell],
    negated: bool,
    /// It stands to the left, and so is evaluated first (EXPR-2).
    left: bool,
}

/// The Rust of the cells of such a trace.
struct HeldTo {
    cells: String,
    /// The statements that work out their values.
    before: String,
    /// Their times, each with its place, where only the test knows whether these rise. They
    /// read the start of the recording.
    times: String,
}

/// TST-16. The Rust type of what a recording of a result of the type `ty` holds, where that
/// is a scalar, an enum, a nullable of one or an arrival of a window.
fn scalar_recording(program: &Program, ty: &Type) -> Option<String> {
    let of = match ty {
        Type::RollingWindow { value, .. } => value.as_ref(),
        ty => ty,
    };
    nullable_scalar(program, of).or_else(|| super::single_type(program, of).map(str::to_owned))
}

/// Whether the test works out one of these bounds, which can then fail in it (ERR-1).
fn computed(given: &[(Field, Operand)]) -> bool {
    given.iter().any(|(_, of)| simple::bound(of).is_none())
}

/// The host's form of a comparison with `cells`, and `within` is the Rust of the options.
fn expected(cells: &str, negated: bool, left: bool, within: &str) -> String {
    format!(
        "::hgl_test_host::Expected {{ cells: &[{cells}], negated: {negated}, left: {left}, within: {within} }}"
    )
}

/// A comparison of traces, as lowering has it (TST-4).
#[derive(Clone, Copy)]
struct Comparison<'a> {
    at: Location,
    left: &'a Side,
    within: &'a [(Tolerance, Value)],
    right: &'a Side,
    negated: bool,
    /// It is a value, and no assertion.
    valued: bool,
}

/// The test that is written.
#[derive(Clone, Copy)]
struct Test<'a> {
    /// Its place in the module.
    index: usize,
    plan: &'a TestPlan,
    /// The analyser's, by which the plan finds a statement of an unrolled loop
    /// (CTRL-12).
    locals: &'a [Local],
}

impl Writer<'_> {
    /// TST-3: each statement ends the test early on failure.
    pub(crate) fn test(mut self, index: usize, plan: &TestPlan, function: &str) -> Piece {
        let _ = writeln!(
            self.piece.text,
            "    pub fn {function}(test: &mut Running<'_>) -> TestResult {{"
        );
        let program = self.lowered.program;
        let body = program.modules[self.module].test_bodies[index]
            .as_ref()
            .expect("a planned test has a body");
        self.name_locals(&body.locals);
        let binds = plan.statements.len() - body.statements.len();
        for &at in &plan.statements[..binds] {
            self.decline_for(at, &reasons::TEST_BIND, None);
        }
        let test = Test {
            index,
            plan,
            locals: &body.locals,
        };
        for (number, (_, source)) in (binds + 1..).zip(plan.body(body)) {
            self.standing = Some(Standing {
                index,
                statement: number,
                in_run: false,
            });
            self.action(test, source, number, 2);
        }
        let start = self.piece.text.find('\n').unwrap() + 1;
        self.piece.text.insert_str(start, &self.described);
        if !self.nodes.is_empty() {
            self.piece
                .text
                .insert_str(start, &format!("        use super::*;\n{}", self.nodes));
        }
        self.piece.text.push_str("        Ok(())\n    }\n");
        if ["test.reach(", "let cell"]
            .iter()
            .any(|made| self.piece.text.contains(made))
        {
            let lints = "    #[allow(unused_parens, unused_braces)]\n";
            self.piece.text.insert_str(0, lints);
        }
        self.piece
    }

    /// Write `source`, a statement of the test or one inside it, as part of the
    /// test's statement numbered `statement`.
    fn action(&mut self, test: Test<'_>, source: &Stmt, statement: usize, depth: usize) {
        // After an unsupported binding its locals have no Rust names.
        if self.piece.reach.broken.is_some() {
            return;
        }
        let plan = test.plan;
        let Some(step) = plan.step_for(source, test.locals) else {
            let at = statement_at(source, test.locals);
            return self.decline_for(at, &reasons::TEST_UNLOWERED, None);
        };
        let at = step.at;
        match step.action {
            TestStatement::Bare => self.run(test, source, at, statement, Use::Dropped, depth),
            TestStatement::Compare {
                left,
                within,
                right,
                negated,
            } => {
                let compared = Comparison {
                    at,
                    left,
                    within,
                    right,
                    negated: *negated,
                    valued: false,
                };
                self.compare(test, source, compared, statement, depth);
            }
            TestStatement::Raises { code, .. } => {
                let pad = indent(depth);
                let _ = writeln!(
                    self.piece.text,
                    "{pad}test.raises({statement}, {code:?}, |test| {{"
                );
                for (_, inner) in step.raised() {
                    self.action(test, inner, statement, depth + 1);
                }
                let _ = writeln!(self.piece.text, "{pad}    Ok(())\n{pad}}})?;");
            }
            TestStatement::Configure { local, given } => {
                let pad = indent(depth);
                if computed(given) {
                    let _ = writeln!(self.piece.text, "{pad}test.reach({statement});");
                }
                let fields = self.bound_fields(given, at);
                let name = &self.locals[*local];
                let _ = writeln!(
                    self.piece.text,
                    "{pad}let {name} = ::hgl_engine::RunConfig {{ {fields}..::std::default::Default::default() }};"
                );
            }
            TestStatement::Let { local, value } => {
                let name = self.locals[*local].clone();
                match value {
                    // UNIT-12. A `switch` reserves the local before it gives it a trace.
                    _ if matches!(source, Stmt::Declare { value: None, .. }) => {
                        self.decline_for(at, &reasons::LET_IN_SWITCH, None);
                    }
                    Some(Side::Eval(run)) => {
                        let plan = test.plan.eval_in(*run, Node::Statement(source));
                        if let Some(Ok(plan)) = plan
                            && plan.mode == Mode::RealTime
                        {
                            self.decline_for(at, &reasons::LET_REAL_TIME, None);
                        }
                        // What reads it later can be a whole cell (TST-5).
                        let used = Use::Kept {
                            name,
                            kept: "Whole".to_owned(),
                        };
                        self.run(test, source, *run, statement, used, depth);
                    }
                    Some(Side::Local(earlier)) => {
                        let (pad, earlier) = (indent(depth), &self.locals[*earlier]);
                        let _ = writeln!(self.piece.text, "{pad}let {name} = {earlier}.clone();");
                    }
                    Some(Side::Cells { .. }) => {
                        self.decline_for(at, &reasons::LET_WRITTEN, None);
                    }
                    None => self.decline_for(at, &reasons::LET_CHOSEN, None),
                }
            }
            TestStatement::Assert { holds } => {
                let code = Code::Condition(holds);
                let (value, nests) = self.code(test, code, statement, depth);
                let pad = indent(depth);
                let written = if nests {
                    // TST-11. A failure inside it is no `Fault`, and it uses `test`.
                    format!(
                        "{pad}test.reach({statement});\n{pad}let temp0: bool = {value};\n\
                         {pad}test.check({statement}, || Ok(temp0))?;\n"
                    )
                } else {
                    format!("{pad}test.check({statement}, || Ok({value}))?;\n")
                };
                self.piece.text.push_str(&written);
            }
            TestStatement::Code(block) => {
                let pad = indent(depth);
                let _ = writeln!(self.piece.text, "{pad}test.reach({statement});");
                let (code, _) = self.code(test, Code::Block(block), statement, depth);
                self.piece.text.push_str(&code);
            }
            TestStatement::Other(Other::Bind) => {
                self.decline_for(at, &reasons::TEST_BIND, None);
            }
            TestStatement::Other(Other::Value(form)) => {
                self.decline_for(at, &reasons::TEST_STATEMENT, Some(form));
            }
        }
    }

    /// The `eval` at `run` in the statement `source`.
    fn run(
        &mut self,
        test: Test<'_>,
        source: &Stmt,
        run: Location,
        statement: usize,
        used: Use<'_>,
        depth: usize,
    ) {
        match test.plan.eval_in(run, Node::Statement(source)) {
            Some(Ok(plan)) => self.eval(test, plan, statement, used, depth),
            Some(Err(error)) => self.refuse(error),
            None => self.decline_for(run, &reasons::EVAL_PLAN, None),
        }
    }

    /// TST-4, EXPR-13. A comparison of two traces: the left one, the options, the right one,
    /// each in its turn, and then the check. An eval that is compared exactly with a trace
    /// written out is checked as it runs where nothing has to wait for it. One that is a value
    /// is a block that gives it.
    fn compare(
        &mut self,
        test: Test<'_>,
        source: &Stmt,
        compared: Comparison<'_>,
        statement: usize,
        depth: usize,
    ) {
        let Comparison {
            at,
            left,
            within,
            right,
            negated,
            valued,
        } = compared;
        let written = |cells, left| Written {
            cells,
            negated,
            left,
        };
        let alone = match (left, right) {
            (Side::Cells { .. }, Side::Cells { .. }) => {
                return self.decline_for(at, &reasons::COMPARED_TRACES, None);
            }
            (Side::Eval(run), Side::Cells { cells, .. }) => Some((*run, written(cells, false))),
            (Side::Cells { cells, .. }, Side::Eval(run)) => Some((*run, written(cells, true))),
            _ => None,
        };
        if let Some((run, written)) = alone
            && within.is_empty()
            && !valued
        {
            return self.run(test, source, run, statement, Use::Compared(written), depth);
        }
        let sides = [left, right];
        let mut types = Vec::new();
        for side in sides {
            types.push(match side {
                Side::Eval(run) => {
                    let plan = test.plan.eval_in(*run, Node::Statement(source));
                    let record = plan.and_then(|plan| plan.as_ref().ok()?.record.as_ref());
                    record.map(|record| record.ty.clone())
                }
                Side::Local(local) => match self.kept(test, *local) {
                    Some(ty) => Some(ty),
                    None => return self.decline_for(at, &reasons::COMPARED_UNKEPT, None),
                },
                Side::Cells { .. } => None,
            });
        }
        let (outer, pad) = (indent(depth), indent(depth + 1));
        let _ = writeln!(self.piece.text, "{outer}{{");
        let mut recordings = Vec::new();
        let mut held = None;
        let mut options = String::new();
        for (place, side) in sides.into_iter().enumerate() {
            if place == 1 {
                options = self.within(test, within, at, statement, depth + 1);
            }
            match side {
                Side::Eval(run) => {
                    let name = ["_left", "_right"][place].to_owned();
                    let kept = match sides[1 - place] {
                        Side::Cells { cells, .. } => self.kept_for(cells, types[place].as_ref()),
                        _ => "Change".to_owned(),
                    };
                    let used = Use::Kept {
                        name: name.clone(),
                        kept,
                    };
                    self.run(test, source, *run, statement, used, depth + 1);
                    recordings.push(name);
                }
                Side::Local(local) => recordings.push(self.locals[*local].clone()),
                Side::Cells { cells, .. } => {
                    // TST-7. An instant counts from the start that the recording has.
                    self.unknown_start = true;
                    let trace = self.held_to(cells, types[1 - place].as_ref(), 1, depth + 1);
                    let reached = self.reached(statement, depth + 1);
                    let before = &trace.before;
                    let _ = write!(self.piece.text, "{reached}{before}");
                    held = Some((trace, place == 0));
                }
            }
        }
        let (start, compared) = if let Some((trace, left)) = held {
            let expected = expected(&trace.cells, negated, left, &options);
            comparison(&recordings[0], &trace.times, &expected, &pad)
        } else {
            let records = [0, 1].map(|place| self.record_of(types[place].as_ref(), at));
            if records[0] != records[1] {
                self.decline_for(at, &reasons::COMPARED_RECORDINGS, None);
            }
            let (ours, theirs) = (&recordings[0], &recordings[1]);
            let compared = format!("{ours}.compare(&{theirs}, {negated}, {options})");
            (String::new(), compared)
        };
        let compared = if valued && self.in_run() {
            format!("::hgl_test_host::holds_in_run({compared})?")
        } else if valued {
            format!("::hgl_test_host::holds({compared})?")
        } else {
            format!("{compared}?;")
        };
        let reached = self.reached(statement, depth + 1);
        let _ = writeln!(
            self.piece.text,
            "{reached}{start}{pad}{compared}\n{outer}}}"
        );
    }

    /// Whether the text at hand stands in what a run is given.
    fn in_run(&self) -> bool {
        self.standing.is_some_and(|standing| standing.in_run)
    }

    /// The Rust line that says which statement the test is at (ERR-1). A run that is being
    /// made has said so.
    fn reached(&self, statement: usize, depth: usize) -> String {
        if self.in_run() {
            return String::new();
        }
        format!("{}test.reach({statement});\n", indent(depth))
    }

    /// TST-4, TST-5. The Rust of the value `source` of the test at hand, where a comparison of
    /// two traces is in it, and of what it fails with. `value` is its lowered form, with the
    /// `locals` that it reads, and `ty` the type that its place has. `None` for any other
    /// value, which the writer of value code has alone.
    pub(super) fn comparing(
        &mut self,
        source: &Expr,
        (locals, value): (&[nodes::Local], &Value),
        ty: &Type,
        stands: Stands,
        depth: usize,
    ) -> Option<(String, &'static str)> {
        let standing = self.standing?;
        let mut compares = false;
        walk_statements(&[Stmt::Expr(source.clone())], &mut |part| {
            compares |= matches!(part.kind, ExprKind::TraceCompare { .. });
        });
        if !compares {
            return None;
        }
        let (lowered, names, module) = (self.lowered, self.names, self.module);
        let plan = lowered.runs.test(module, standing.index)?;
        let body = lowered.program.modules[module].test_bodies[standing.index].as_ref()?;
        let test = Test {
            index: standing.index,
            plan,
            locals: &body.locals,
        };
        let in_run = standing.in_run || stands != Stands::Statement;
        // The comparison can have traces and a run of its own, beside those at hand.
        self.standing = Some(Standing { in_run, ..standing });
        let computed = std::mem::take(&mut self.computed);
        self.computed.names = computed.names;
        let inputs = std::mem::take(&mut self.inputs);
        let unknown_start = self.unknown_start;
        let mut nested = |inside: Inside<'_>, depth: usize| -> String {
            self.inside(test, inside, standing.statement, depth)
        };
        let wiring = stands == Stands::Wiring { graph: true };
        let made = crate::nodes::comparing(
            lowered,
            names,
            (module, locals),
            (value, ty),
            (wiring, depth),
            &mut nested,
        );
        let made = self.merged(made);
        self.standing = Some(standing);
        self.computed = Computed {
            names: self.computed.names,
            ..computed
        };
        self.inputs = inputs;
        self.unknown_start = unknown_start;
        Some((made, if in_run { FAULT } else { TEST_FAILURE }))
    }

    /// TST-4. The comparison `compared` that is a value, written as `source`: a Rust block
    /// that gives a `bool`.
    fn compared_value(
        &mut self,
        test: Test<'_>,
        source: &Expr,
        compared: &Compared,
        statement: usize,
        depth: usize,
    ) {
        if self.piece.reach.broken.is_some() {
            return;
        }
        let compared = Comparison {
            at: source.at,
            left: &compared.left,
            within: &compared.within,
            right: &compared.right,
            negated: compared.negated,
            valued: true,
        };
        // CTRL-12. The plan finds the run of a pass anywhere in a statement.
        let source = Stmt::Expr(source.clone());
        self.compare(test, &source, compared, statement, depth);
        self.piece.text = self.piece.text.trim().to_owned();
    }

    /// TST-5. The host's word for how much of each publication of a result of the type `ty` a
    /// comparison with `cells` reads. What a collection holds is a copy of the whole, and so
    /// is kept at the times of the whole cells alone, where these are written out.
    fn kept_for(&self, cells: &[Cell], ty: Option<&Type>) -> String {
        let program = self.lowered.program;
        let nullable = ty.is_some_and(|ty| nullable_keyed(program, ty).is_some());
        let collection = nullable
            || ty.is_some_and(|ty| {
                Keyed::of(program, ty).is_some() || Entries::of(program, ty).is_some()
            });
        if !collection {
            return "Whole".to_owned();
        }
        let whole = (0..).zip(cells).filter(|(_, cell)| {
            cell.value.as_ref().is_some_and(|value| {
                !cell.publication.is_delta()
                    && (!nullable || simple::composite_payload(value).is_some())
            })
        });
        let times = whole.map(|(place, cell)| match &cell.time {
            None => Some(place),
            // TST-7. An instant counts from a start that the run may set.
            Some(time) if time.ty == Type::Scalar(Scalar::Datetime) => None,
            Some(time) => simple::micros(time, 0),
        });
        match times.collect::<Option<Vec<i64>>>() {
            None => "Whole".to_owned(),
            Some(times) if times.is_empty() => "Change".to_owned(),
            Some(mut times) => {
                times.sort_unstable();
                format!("At(&{times:?})")
            }
        }
    }

    /// TST-4, EXPR-13. Evaluates the options `within` of the comparison at `at`, in the order
    /// written, and gives the host's form of them. An option can hold statements of the
    /// test, as the condition of an `assert` can (TST-3).
    fn within(
        &mut self,
        test: Test<'_>,
        within: &[(Tolerance, Value)],
        at: Location,
        statement: usize,
        depth: usize,
    ) -> String {
        if within.is_empty() {
            return "None".to_owned();
        }
        // ERR-1. An option that fails is of this statement.
        let pad = indent(depth);
        let reached = self.reached(statement, depth);
        self.piece.text.push_str(&reached);
        let (mut abs, mut rel) = ("0.0".to_owned(), "0.0".to_owned());
        for (number, (option, value)) in (1..).zip(within) {
            let (written, _) = self.code(test, Code::Condition(value), statement, depth);
            let name = names::temporary(number);
            let _ = writeln!(self.piece.text, "{pad}let {name}: f64 = {written};");
            match option {
                Tolerance::Absolute => abs = name,
                Tolerance::Relative => rel = name,
            }
        }
        self.piece.engine.insert("Place");
        let at = place(self.lowered, self.module, at);
        format!("Some(::hgl_test_host::Within {{ abs: {abs}, rel: {rel}, at: {at} }})")
    }

    /// The type of the result whose recording the test keeps in `local` (TST-16).
    fn kept(&self, test: Test<'_>, local: usize) -> Option<Type> {
        let origin = test.plan.trace_origin(local, test.locals)?;
        (origin.kind == TraceKind::Recording).then(|| origin.ty.clone())
    }

    /// The times of the trace at hand, each with its place, for the test host.
    fn times(&mut self) -> String {
        self.piece.engine.insert("Place");
        let times = std::mem::take(&mut self.computed.times);
        let times = times.into_iter().map(|(time, at)| {
            let at = place(self.lowered, self.module, at);
            format!("({time}, {at})")
        });
        times.collect::<Vec<_>>().join(", ")
    }

    /// TST-4. The cells that the recording of a result of the type `recorded` is held to,
    /// and the statements for them at `depth`.
    fn held_to(
        &mut self,
        cells: &[Cell],
        recorded: Option<&Type>,
        start: i64,
        depth: usize,
    ) -> HeldTo {
        self.works_at(false, depth);
        let cells = match recorded {
            Some(ty) if listed(self.lowered.program, ty).is_some() => {
                self.list_cells(cells, ty, start)
            }
            Some(ty) if let Some(keyed) = Keyed::of(self.lowered.program, ty) => {
                self.keyed_cells(cells, (ty, keyed), start)
            }
            Some(ty) if Entries::of(self.lowered.program, ty).is_some() => {
                self.expected_entries(cells, ty, start)
            }
            Some(ty) if Shape::of(self.lowered.program, ty).is_some() => {
                self.expected_parts(cells, ty, start)
            }
            Some(Type::Nullable(held)) if struct_of(held).is_some() => {
                self.expected_or_null(cells, held, start)
            }
            Some(ty) if let Some(keyed) = nullable_keyed(self.lowered.program, ty) => {
                self.nullable_cells(cells, (ty, keyed), start)
            }
            Some(Type::Atomic(whole)) => self.expected_atomic(cells, whole, start),
            _ => {
                let rust = recorded
                    .and_then(|ty| scalar_recording(self.lowered.program, ty))
                    .unwrap_or_default();
                // TYPE-14, TST-16. What arrives in a window can be a null too.
                let nullable = match recorded {
                    Some(Type::RollingWindow { value, .. }) => {
                        nullable_scalar(self.lowered.program, value).is_some()
                    }
                    recorded => matches!(recorded, Some(Type::Nullable(_))),
                };
                self.cells(cells, start, nullable, &rust)
            }
        };
        let mut times = String::new();
        if std::mem::take(&mut self.computed.late) {
            times = self.times();
        }
        HeldTo {
            cells,
            before: std::mem::take(&mut self.computed.before),
            times,
        }
    }

    /// Starts the traces that are worked out at `depth`: where a run is wired, or among the
    /// statements of the test.
    fn works_at(&mut self, wiring: bool, depth: usize) {
        self.computed = Computed {
            names: self.computed.names,
            pad: indent(depth),
            wiring,
            ..Computed::default()
        };
    }

    /// TST-3, TST-5. Works out `value`, which is no literal, as one of the type `ty`, before
    /// the traces at hand, and gives its name. `None` where value code has no form of `ty`.
    pub(super) fn worked_out(&mut self, value: &Expr, ty: &Type) -> Option<String> {
        let rust = ordinary_type(self.lowered.program, ty)?;
        let (locals, lowered) = simple::worked_out(self.lowered, &self.bindings, value);
        let stands = match self.computed.wiring {
            true => Stands::Wiring { graph: false },
            false => Stands::Statement,
        };
        let depth = self.computed.pad.len() / indent(1).len();
        let compared = self.comparing(value, (&locals, &lowered), ty, stands, depth);
        let (made, failure) = compared.unwrap_or_else(|| {
            let scope = (self.module, locals.as_slice());
            let made = crate::nodes::fitted(self.lowered, self.names, scope, &lowered, ty);
            (self.piece.expression(made), FAULT)
        });
        let name = self.cell_name();
        let Computed {
            before,
            pad,
            wiring,
            ..
        } = &mut self.computed;
        let tried = format!("(|| -> ::std::result::Result<{rust}, {failure}> {{ Ok({made}) }})()");
        // ERR-17, RUN-4. Nothing after the first failure is worked out.
        let _ = if *wiring {
            writeln!(before, "{pad}let {name}: {rust} = {};", or_fail(&tried))
        } else {
            writeln!(before, "{pad}let {name}: {rust} = {tried}?;")
        };
        Some(name)
    }

    /// The next name of a value that the test works out for a trace.
    fn cell_name(&mut self) -> String {
        let name = names::cell(self.computed.names);
        self.computed.names += 1;
        name
    }

    /// TST-3. Ordinary code, by the writer of value functions. It gives back what is the
    /// test's own in it: a statement, such as an `eval` in a loop, and a comparison of two
    /// traces. The flag says whether there is one.
    fn code(
        &mut self,
        test: Test<'_>,
        code: Code<'_>,
        statement: usize,
        depth: usize,
    ) -> (String, bool) {
        let mut nests = false;
        let (lowered, names, module) = (self.lowered, self.names, self.module);
        let mut nested = |inside: Inside<'_>, depth: usize| -> String {
            nests = true;
            self.inside(test, inside, statement, depth)
        };
        let locals = (module, test.plan.locals.as_slice());
        let made = crate::nodes::test_code(lowered, names, locals, code, depth, &mut nested);
        (self.merged(made), nests)
    }

    /// The Rust of `inside`, what is the test's own in ordinary code of its statement
    /// numbered `statement`.
    fn inside(
        &mut self,
        test: Test<'_>,
        inside: Inside<'_>,
        statement: usize,
        depth: usize,
    ) -> String {
        let around = std::mem::take(&mut self.piece.text);
        match inside {
            // TST-3. It needs the `test` that the run has, and its failure is no `Fault`.
            Inside::Statement(source) if self.in_run() => {
                let at = statement_at(source, test.locals);
                self.decline_for(at, &reasons::RUN_GIVEN, Some("a statement of the test"));
            }
            Inside::Statement(source) => self.action(test, source, statement, depth),
            Inside::Compared(source, compared) => {
                self.compared_value(test, source, compared, statement, depth);
            }
        }
        std::mem::replace(&mut self.piece.text, around)
    }

    /// The text of `made`, ordinary code, parts of which this has written and can have
    /// refused.
    fn merged(&mut self, made: Piece) -> String {
        // The first refusal in the text is the one reported.
        let start = |piece: &Piece| {
            let broken = piece.reach.broken.as_ref()?;
            Some(broken.primary.span.start)
        };
        if let (Some(inner), Some(outer)) = (start(&self.piece), start(&made))
            && outer < inner
        {
            self.piece.reach.broken = None;
        }
        self.piece.expression(made)
    }

    /// TST-8, CEVAL-1: wire a fresh run and optionally check its output.
    fn eval(
        &mut self,
        test: Test<'_>,
        plan: &RunPlan,
        statement: usize,
        used: Use<'_>,
        depth: usize,
    ) {
        if self.in_run() {
            return self.decline_for(plan.at, &reasons::RUN_GIVEN, Some("an `eval`"));
        }
        // SVC-11: one with adaptors to build, or that fails admission (RUN-2).
        // Lowering reports the second, and `hgl test` hears of it only here.
        let services = &self.lowered.services;
        if services.eval(self.module, test.index, plan.at).is_some()
            || services.refused(plan.at).is_some()
        {
            self.decline_for(plan.at, &reasons::RUN_SERVICE, None);
        }
        let (config, start) = self.config(plan);
        self.inputs.clear();
        self.works_at(true, depth + 1);
        self.computed.real_time = plan.mode == Mode::RealTime;
        let (mut wired, mut replays) = (String::new(), String::new());
        for given in &plan.given {
            let into = (&mut wired, &mut replays);
            let input = self.given(test, given, plan.at, into, depth + 1, start);
            self.inputs.push(input);
            // EXPR-2, CEVAL-2. Where more than one can fail, each value is worked out
            // before a trace is held to the start of the run.
            if !plan.sequenced {
                wired.push_str(&std::mem::take(&mut replays));
            }
        }
        wired.push_str(&replays);
        let recorded = plan.record.as_ref().map(|record| &record.ty);
        let result = self.record_of(recorded, plan.at);
        match &plan.call {
            Ok(run) => {
                wired.push_str(&self.steps(&run.steps, plan.at, depth + 1, false));
                // CEVAL-1: the result is recorded. A target with none is a
                // sink (TST-8).
                if let Some(ty) = recorded {
                    let mut connection = self.operand(&run.result, plan.at);
                    // TST-16. Exits wake followers but make no trace cell.
                    if let Some(window) = Window::of(self.lowered.program, ty) {
                        let kind = if window.timed() { "time" } else { "count" };
                        connection = format!(
                            "{{ let window = {connection}; wiring.{kind}_arrivals(window) }}"
                        );
                        let _ =
                            writeln!(wired, "{}let arrivals = {connection};", indent(depth + 1));
                        connection = "arrivals".into();
                    }
                    let pad = indent(depth + 1);
                    if Shape::of(self.lowered.program, ty).is_some()
                        || nullable_shape(self.lowered.program, ty).is_some()
                    {
                        let apart = super::structs::given_apart(
                            self.lowered,
                            self.names,
                            self.module,
                            (&connection, ty, plan.at),
                        );
                        let parts = self.piece.expression(apart);
                        let _ = writeln!(
                            wired,
                            "{pad}let parts = {parts};\n{pad}<{result}>::record(wiring, parts);"
                        );
                    } else {
                        let _ = writeln!(wired, "{pad}wiring.result({connection});");
                    }
                }
            }
            Err(unwritten) => self.refuse(unwritten),
        }
        let real_time = plan.mode == Mode::RealTime;
        let started = self.computed.started;
        let pad = indent(depth);
        if computed(&plan.bounds.given) {
            // ERR-1. A bound that fails is of this statement.
            let _ = writeln!(self.piece.text, "{pad}test.reach({statement});");
        }
        let keep = if real_time { "keep_run" } else { "keep" };
        let recording = |kept: &str| {
            format!(
                "test.{keep}::<{result}>({statement}, {config}, ::hgl_test_host::Kept::{kept}, \
                 |wiring, {STARTED}| {{\n{wired}{pad}}})?"
            )
        };
        let trace = match used {
            Use::Kept { name, kept } => {
                let kept = recording(&kept);
                let _ = writeln!(self.piece.text, "{pad}let {name} = {kept};");
                return;
            }
            Use::Dropped if started => {
                let _ = writeln!(self.piece.text, "{pad}{};", recording("Change"));
                return;
            }
            Use::Dropped => None,
            Use::Compared(written) => {
                let trace = self.held_to(written.cells, recorded, start, depth + 1);
                let (negated, left) = (written.negated, written.left);
                let expected = expected(&trace.cells, negated, left, "None");
                if started || !trace.times.is_empty() || !trace.before.is_empty() {
                    // EXPR-2. Cells to the right of the run are worked out once it has ended.
                    let inner = indent(depth + 1);
                    let kept = self.kept_for(written.cells, recorded);
                    let run = format!("{inner}let _seen = {};\n", recording(&kept));
                    let (start, compared) = comparison("_seen", &trace.times, &expected, &inner);
                    let compared = format!("{start}{inner}{compared}?;\n");
                    let before = trace.before;
                    let steps = if left {
                        format!("{inner}test.reach({statement});\n{before}{run}")
                    } else {
                        format!("{run}{before}")
                    };
                    let _ = writeln!(self.piece.text, "{pad}{{\n{steps}{compared}{pad}}}");
                    return;
                }
                Some(expected)
            }
        };
        let call = if trace.is_none() && !plan.bounds.configured() && !real_time {
            format!("test.eval::<{result}>({statement}")
        } else {
            let trace = trace.map_or_else(|| "None".to_owned(), |of| format!("Some({of})"));
            let run = if real_time { "run" } else { "evaluate" };
            format!("test.{run}::<{result}>({statement}, {config}, {trace}")
        };
        let _ = writeln!(
            self.piece.text,
            "{pad}{call}, |wiring| {{\n{wired}{pad}}})?;"
        );
    }

    /// RUN-6, CRUN-2: the host resolves these before calling the wiring closure.
    fn config(&mut self, plan: &RunPlan) -> (String, i64) {
        // CRUN-3: earliest_start is one microsecond after the epoch.
        let mut start = 1;
        self.unknown_start = plan.mode == Mode::RealTime;
        if !plan.bounds.configured() {
            return ("None".to_owned(), start);
        }
        for (field, operand) in &plan.bounds.given {
            if *field == Field::Start {
                match simple::bound(operand) {
                    Some(time) => start = time.unwrap_or(start),
                    None => self.unknown_start = true,
                }
            }
        }
        // RUN-6. A field that the run does not name is that of the configuration.
        let rest = match plan.bounds.inherited {
            Some(local) => {
                let mut given = plan.bounds.given.iter();
                self.unknown_start |= !given.any(|(field, _)| *field == Field::Start);
                self.locals[local].clone()
            }
            None => "::std::default::Default::default()".to_owned(),
        };
        let fields = self.bound_fields(&plan.bounds.given, plan.at);
        // ERR-17.5: bounds are checked before there is a node to report.
        self.piece.engine.insert("Place");
        let at = place(self.lowered, self.module, plan.at);
        (
            format!("Some((::hgl_engine::RunConfig {{ {fields}..{rest} }}, {at}))"),
            start,
        )
    }

    /// RUN-6. The fields of a `RunConfig` that are given, in the order written (EXPR-2).
    fn bound_fields(&mut self, given: &[(Field, Operand)], at: Location) -> String {
        let mut fields = String::new();
        for (field, operand) in given {
            let value = match simple::bound(operand) {
                Some(value) => format!("{value:?}"),
                None => self.computed_bound(operand, at),
            };
            let _ = write!(fields, "{}: {value}, ", field.name());
        }
        fields
    }

    /// RUN-6, UNIT-13. A bound that the test works out, in microseconds or null.
    fn computed_bound(&mut self, operand: &Operand, at: Location) -> String {
        let bound = match operand {
            Operand::Value { value, .. } => value
                .lowered(self.lowered, &self.bindings)
                .map(|(locals, lowered)| (&value.value, locals, lowered)),
            _ => None,
        };
        let Some((source, locals, value)) = bound else {
            self.decline_for(at, &reasons::RUN_BOUND, None);
            return String::new();
        };
        let ty = match &value.ty {
            ty @ Type::Nullable(_) => ty.clone(),
            ty => Type::Nullable(Box::new(ty.clone())),
        };
        let compared = self.comparing(source, (&locals, &value), &ty, Stands::Bounds, 2);
        let value = compared.map_or_else(
            || {
                let scope = (self.module, locals.as_slice());
                let piece = crate::nodes::fitted(self.lowered, self.names, scope, &value, &ty);
                self.piece.expression(piece)
            },
            |(made, _)| made,
        );
        format!("({value}).map(|time| time.micros())")
    }

    /// One input of an `eval` at `at` (EXPR-2). What is worked out for it goes to `wired`,
    /// and a trace is then held to the start and wired in `replays`, and its name given.
    fn given(
        &mut self,
        test: Test<'_>,
        given: &Given,
        at: Location,
        (wired, replays): (&mut String, &mut String),
        depth: usize,
        start: i64,
    ) -> String {
        match given {
            Given::Replayed(replayed) => {
                let name = names::input(self.inputs.len());
                let replay = self.replay(test, replayed, start);
                wired.push_str(&std::mem::take(&mut self.computed.before));
                replays.push_str(&std::mem::take(&mut self.computed.replays));
                // TST-7, ERR-19: fail inside construction, after the host
                // resolves bounds and before the engine receives any cells.
                if std::mem::take(&mut self.computed.late) {
                    self.computed.started = true;
                    let times = self.times();
                    let held = format!("::hgl_test_host::input_times(&[{times}], {STARTED})");
                    let _ = writeln!(replays, "{}{};", indent(depth), or_fail(&held));
                } else if let Trace::Cells(cells) = &replayed.trace
                    && let Some(time) = cells
                        .iter()
                        .filter_map(|cell| cell.time.as_ref())
                        .find(|time| simple::micros(time, start).is_some_and(|offset| offset < 0))
                {
                    self.piece.engine.insert("Place");
                    let site = place(self.lowered, self.module, time.at);
                    let pad = indent(depth);
                    let _ = writeln!(
                        replays,
                        r#"{pad}wiring.fail(::hgl_engine::Fault::new("trace.before_start", {site}));
{pad}if wiring.failure().is_some() {{ return; }}"#
                    );
                }
                self.computed.times.clear();
                let _ = writeln!(replays, "{}let {name} = {replay};", indent(depth));
                name
            }
            // EXPR-2, FN-15. What follows can change a `var` that it reads, and can fail.
            Given::Held { value, ty, .. } if let Some(name) = self.held_argument(value, ty) => {
                wired.push_str(&std::mem::take(&mut self.computed.before));
                name
            }
            Given::Held { value, .. } if value.simple() == Some(Simple::Null) => {
                "::std::option::Option::None".to_owned()
            }
            // EXPR-2. Evaluate what is computed before borrowing wiring for the call.
            Given::Held { value, ty, .. } if value.simple().is_none() => {
                let name = names::input(self.inputs.len());
                if let Some(from) = self.built(value, Some(ty)) {
                    let _ = writeln!(wired, "{}let {name} = {from};", indent(depth));
                    return name;
                }
                if matches!(value, Operand::Value { .. }) {
                    return self.operand(value, at);
                }
                let ty = self.setting_type(ty, at);
                let from = self.operand(value, at);
                let _ = writeln!(wired, "{}let {name}: {ty} = {from};", indent(depth));
                name
            }
            // EXPR-2, FN-15. The same of a `var` that is no scalar.
            Given::Held { value, .. } if matches!(value.simple(), Some(Simple::Local(local)) if self.vars[local]) =>
            {
                let name = names::input(self.inputs.len());
                let from = self.operand(value, at);
                let _ = writeln!(wired, "{}let {name} = {from};", indent(depth));
                name
            }
            Given::Held { value, .. } => self.operand(value, at),
            _ => {
                self.decline_for(at, &reasons::EVAL_ARGUMENT, None);
                String::new()
            }
        }
    }

    /// An ordinary argument of a run, worked out where it is written unless it is the same
    /// wherever it stands. `None` where it is no scalar or the call takes it in another form.
    fn held_argument(&mut self, value: &Operand, ty: &Type) -> Option<String> {
        let Operand::Value { value, .. } = value else {
            return None;
        };
        let value = &value.value;
        let rust = super::scalar_type(self.lowered.program, ty)?;
        if value.widened || value.ty != *ty {
            return None;
        }
        if let Some(written) = self.settled_literal(value) {
            return Some(written);
        }
        let name = self.worked_out(value, ty)?;
        let clone = if rust == super::STR { ".clone()" } else { "" };
        Some(format!("{name}{clone}"))
    }

    /// The engine's own `replay` of a trace written out or kept (CEVAL-1, CEVAL-2). Core's
    /// is not needed for it.
    fn replay(&mut self, test: Test<'_>, replayed: &Replayed, start: i64) -> String {
        let program = self.lowered.program;
        // TST-5. A cell would give a window in a part what arrives.
        if holds_window(program, &replayed.ty) {
            let ty = replayed.ty.to_string();
            self.decline_for(replayed.at, &reasons::TRACE_TYPE, Some(&ty));
            return String::new();
        }
        if struct_of(&replayed.ty).is_some() || Shape::of(program, &replayed.ty).is_some() {
            return self.parts_replay(replayed, start);
        }
        if let Type::Atomic(whole) = &replayed.ty
            && atomic_type(program, whole).is_some()
        {
            return self.atomic_replay(replayed, whole, start);
        }
        if let Some(keyed) = nullable_keyed(self.lowered.program, &replayed.ty) {
            let Trace::Cells(cells) = &replayed.trace else {
                self.decline_for(replayed.at, &reasons::TRACE_UNWRITTEN, None);
                return String::new();
            };
            let cells = self.nullable_cells(cells, (&replayed.ty, keyed), start);
            let (endpoint, edit) = (keyed.endpoint(), keyed.value("Edit"));
            return format!("wiring.replay_nullable::<{endpoint}, {edit}>(vec![{cells}])");
        }
        if let Some(element) = listed(self.lowered.program, &replayed.ty) {
            return self.list_replay(replayed, element, start);
        }
        if let Some(keyed) = Keyed::of(self.lowered.program, &replayed.ty) {
            let Trace::Cells(cells) = &replayed.trace else {
                self.decline_for(replayed.at, &reasons::TRACE_UNWRITTEN, None);
                return String::new();
            };
            let cells = self.keyed_cells(cells, (&replayed.ty, keyed), start);
            return format!("wiring.replay_edits::<{}>(vec![{cells}])", keyed.endpoint());
        }
        if let Some(entries) = Entries::of(program, &replayed.ty) {
            let Trace::Cells(cells) = &replayed.trace else {
                self.decline_for(replayed.at, &reasons::TRACE_UNWRITTEN, None);
                return String::new();
            };
            return self.entries_trace((cells, &entries), &replayed.ty, start);
        }

        // TST-16. Check the connection before its cells so an unsupported
        // type is reported at the argument, even for an empty trace.
        let window = Window::of(program, &replayed.ty);
        let ty = match &replayed.ty {
            Type::RollingWindow { value, .. } if window.is_some() => value.as_ref(),
            ty => ty,
        };
        let nullable = nullable_scalar(self.lowered.program, ty);
        let rust = match &nullable {
            Some(nullable) => nullable.clone(),
            None => self.single(ty, replayed.at).to_owned(),
        };
        let cells = match &replayed.trace {
            Trace::Cells(cells) => {
                let cells = self.cells(cells, start, nullable.is_some(), &rust);
                format!("vec![{cells}]")
            }
            Trace::Value(Operand::Value { value, .. })
                if let Some(Simple::Local(local)) = value.simple() =>
            {
                self.kept_cells(test, replayed, local, &rust)
            }
            _ => {
                self.decline_for(replayed.at, &reasons::TRACE_UNWRITTEN, None);
                return String::new();
            }
        };
        if let Some(window) = window {
            return window.replay(&cells);
        }
        format!("wiring.replay::<{rust}>({cells})")
    }

    /// CEVAL-2, TST-16. The cells of an input of what `rust` names, from the recording that
    /// `local` keeps, at the instants that this has. A `T` is one of a `T?` too (TYPE-14).
    fn kept_cells(
        &mut self,
        test: Test<'_>,
        replayed: &Replayed,
        local: usize,
        rust: &str,
    ) -> String {
        let held = self
            .kept(test, local)
            .as_ref()
            .and_then(|ty| scalar_recording(self.lowered.program, ty));
        let widened = replayed.nullable_widening;
        let given = held.map(|held| match widened {
            true => format!("::std::option::Option<{held}>"),
            false => held,
        });
        if given.as_deref() != Some(rust) {
            let ty = replayed.ty.to_string();
            self.decline_for(replayed.at, &reasons::TRACE_KEPT, Some(&ty));
            return String::new();
        }
        self.piece.engine.insert("Place");
        let at = place(self.lowered, self.module, replayed.at);
        let name = self.cell_name();
        let cells = format!("{}.replayed({STARTED}, {at})", self.locals[local]);
        let Computed {
            replays,
            pad,
            started,
            ..
        } = &mut self.computed;
        *started = true;
        let _ = writeln!(replays, "{pad}let {name} = {};", or_fail(&cells));
        if widened {
            format!("{name}.into_iter().map(|(time, value)| (time, Some(value))).collect()")
        } else {
            name
        }
    }

    /// The time and the value of each publication of a trace. A `_` is none, and
    /// the place of a cell is its time (TST-6), unless it has one (TST-7). `rust` is the
    /// Rust type of a value.
    fn cells(&mut self, cells: &[Cell], start: i64, nullable: bool, rust: &str) -> String {
        let mut written = Vec::new();
        for (place, cell) in (0..).zip(cells) {
            let Some(published) = &cell.value else {
                continue;
            };
            let Some(time) = self.cell_time(cell, place, start) else {
                continue;
            };
            if nullable {
                let value = self.nullable_cell(published);
                written.push(format!("({time}, {value})"));
                continue;
            }
            if cell.publication.is_delta() {
                self.decline_for(published.at, &reasons::TRACE_DELTA, None);
            }
            let value = match self.settled_literal(published) {
                Some(value) => value,
                None => self.fitting(published, &published.ty, rust),
            };
            written.push(format!("({time}, {value})"));
        }
        written.join(", ")
    }

    /// TYPE-14, TST-5. A null is a publication in either spelling.
    pub(super) fn nullable_cell(&mut self, value: &Expr) -> String {
        let Some(plain) = simple::nullable_payload(value) else {
            return "None".into();
        };
        let ty = match &plain.ty {
            Type::Nullable(_) => plain.ty.clone(),
            ty => Type::Nullable(Box::new(ty.clone())),
        };
        self.nullable_of(&plain, &ty)
    }

    /// TYPE-14, TST-5. A nullable scalar of the type `ty`, written out or worked out.
    pub(super) fn nullable_of(&mut self, plain: &Expr, ty: &Type) -> String {
        let optional = matches!(plain.ty, Type::Nullable(_));
        match self.settled_literal(plain) {
            Some(data) if optional => data,
            Some(data) => format!("Some({data})"),
            None => {
                let rust = nullable_scalar(self.lowered.program, ty).unwrap_or_default();
                self.fitting(plain, ty, &rust)
            }
        }
    }

    /// The name of `value`, worked out as one of the type `ty`, where its Rust type is
    /// `rust`, which its place has. It is declined where that is another.
    fn fitting(&mut self, value: &Expr, ty: &Type, rust: &str) -> String {
        let fits = ordinary_type(self.lowered.program, ty).as_deref() == Some(rust);
        let name = fits.then(|| self.worked_out(value, ty)).flatten();
        name.unwrap_or_else(|| {
            self.decline_for(value.at, &reasons::TRACE_CELL, None);
            String::new()
        })
    }

    /// TST-5, TYPE-16. The cells of a trace of the set or the dictionary `ty` that
    /// publish, each with its time. `edit` writes one from what it gives, and is told
    /// whether that is a whole value. See [`each_cell`](Self::each_cell) for the rest.
    pub(super) fn edits(
        &mut self,
        cells: (&[Cell], Option<&str>),
        ty: &Type,
        start: i64,
        edit: impl Fn(&mut Self, simple::Entries<'_>, bool) -> String,
        made: impl Fn(&Self, &str) -> Option<String>,
    ) -> Vec<(String, String)> {
        let read = |published| simple::entries(ty, published);
        self.each_cell(cells, start, read, edit, made)
    }

    /// The same for a trace of any collection, by what `read` makes of a cell's value. A
    /// whole value that is not written out is worked out, and `made` is given its name:
    /// one of the Rust type `plain`, that of the trace's type in value code.
    pub(super) fn each_cell<'c, C>(
        &mut self,
        (cells, plain): (&'c [Cell], Option<&str>),
        start: i64,
        read: impl Fn(&'c Expr) -> Option<C>,
        edit: impl Fn(&mut Self, C, bool) -> String,
        made: impl Fn(&Self, &str) -> Option<String>,
    ) -> Vec<(String, String)> {
        let mut written = Vec::new();
        for (place, cell) in (0..).zip(cells) {
            let Some(published) = &cell.value else {
                continue;
            };
            let Some(time) = self.cell_time(cell, place, start) else {
                continue;
            };
            let whole = !cell.publication.is_delta();
            let Some(entries) = read(published) else {
                if whole {
                    let name = self.fitting(published, &published.ty, plain.unwrap_or_default());
                    match made(self, &name) {
                        Some(made) => written.push((time, made)),
                        None => self.decline_for(published.at, &reasons::TRACE_CELL, None),
                    }
                } else {
                    self.decline_for(published.at, &reasons::TRACE_CHANGE, None);
                }
                continue;
            };
            written.push((time, edit(self, entries, whole)));
        }
        written
    }

    /// EXPR-2. That list, where it is written before what the change gives.
    pub(super) fn removed_before(&mut self, entries: &mut simple::Entries<'_>) -> Option<String> {
        let removed = entries
            .removed_first
            .then(|| std::mem::take(&mut entries.removed));
        removed.map(|removed| self.removed_keys(removed))
    }

    /// The list of the keys or the members that a change takes away.
    pub(super) fn removed_keys(&mut self, removed: Vec<&Expr>) -> String {
        let removed = removed.into_iter().map(|key| self.held_literal(key));
        format!("vec![{}]", removed.collect::<Vec<_>>().join(", "))
    }

    /// The cells of a trace of a set or a dictionary of scalars: each is a whole value or
    /// a change, to be published or to be compared with what was.
    fn keyed_cells(&mut self, cells: &[Cell], (ty, keyed): (&Type, Keyed), start: i64) -> String {
        let plain = ordinary_type(self.lowered.program, ty);
        let edit = |writer: &mut Self, entries: simple::Entries<'_>, whole: bool| {
            writer.keyed_edit(keyed, entries, whole)
        };
        let made = |_: &Self, whole: &str| Some(made_whole(keyed, whole));
        let written = self.edits((cells, plain.as_deref()), ty, start, edit, made);
        timed(&written)
    }

    /// TYPE-9, TYPE-16g. The cells of a trace of the nullable `ty`, whose V is `keyed`: each
    /// a null, or one of the V.
    fn nullable_cells(
        &mut self,
        cells: &[Cell],
        (ty, keyed): (&Type, Keyed),
        start: i64,
    ) -> String {
        let Type::Nullable(held) = ty else {
            unreachable!("the caller asked what it is the nullable of");
        };
        let plain = ordinary_type(self.lowered.program, held);
        let cells = payloads(cells);
        let cells = (cells.as_slice(), plain.as_deref());
        let present = |edit: String| format!("{COLLECTIONS}::NullEdit::Held({edit})");
        let made = |_: &Self, whole: &str| Some(present(made_whole(keyed, whole)));
        // EXPR-2, TST-7. A null keeps its turn among the others, whose times and values can
        // be worked out.
        let written = if let Keyed::List(_) = keyed {
            self.each_cell(
                cells,
                start,
                |value| or_null(value, simple::positions),
                |writer, positions, _| match positions {
                    Some(positions) => present(writer.list_edit(positions)),
                    None => NULL.to_owned(),
                },
                made,
            )
        } else {
            self.each_cell(
                cells,
                start,
                |value| or_null(value, |value| simple::entries(held, value)),
                |writer, entries, whole| match entries {
                    Some(entries) => present(writer.keyed_edit(keyed, entries, whole)),
                    None => NULL.to_owned(),
                },
                made,
            )
        };
        timed(&written)
    }

    /// What one cell of such a trace publishes that is written out.
    fn keyed_edit(
        &mut self,
        keyed: Keyed,
        mut entries: simple::Entries<'_>,
        whole: bool,
    ) -> String {
        let removed = self.removed_before(&mut entries);
        let given = entries.changed.into_iter().map(|(key, value)| {
            let key = self.held_literal(key);
            match value {
                Some(value) => format!("({key}, {})", self.held_literal(value)),
                None => key,
            }
        });
        let given = given.collect::<Vec<_>>();
        if whole {
            return whole_edit(keyed, &given);
        }
        let given = format!("vec![{}]", given.join(", "));
        let removed = removed.unwrap_or_else(|| self.removed_keys(entries.removed));
        let delta = keyed.delta(Changed {
            given: &given,
            removed: &removed,
            size: "None",
        });
        format!("{}({delta})", keyed.made("Edit::Delta"))
    }

    /// FN-3, EXPR-9. The source that publishes once, at the start, the set or the
    /// dictionary `value` of the type `ty`, or the list that grows. `None` where that is not
    /// written out.
    pub(super) fn keyed_constant(&mut self, value: &Expr, ty: &Type) -> Option<String> {
        let keyed = Keyed::of(self.lowered.program, ty)?;
        if let Keyed::List(element) = keyed {
            let simple::Positions::Whole(elements) = simple::positions(value)? else {
                return None;
            };
            let elements = elements.into_iter();
            let elements = elements.map(|element| self.written_literal(element));
            let edit = whole_edit(keyed, &elements.collect::<Option<Vec<_>>>()?);
            return Some(format!(
                "wiring.replay_list::<{element}>(vec![(0, {edit})])"
            ));
        }
        let entries = simple::entries(ty, value)?;
        let mut given = Vec::with_capacity(entries.changed.len());
        for (key, value) in entries.changed {
            let key = self.written_literal(key)?;
            given.push(match value {
                Some(value) => format!("({key}, {})", self.written_literal(value)?),
                None => key,
            });
        }
        let edit = whole_edit(keyed, &given);
        Some(format!(
            "wiring.replay_edits::<{}>(vec![(0, {edit})])",
            keyed.endpoint()
        ))
    }

    /// TST-5. The cells that a result of the dictionary `ty` is held to, whose entries
    /// have parts.
    fn expected_entries(&mut self, cells: &[Cell], ty: &Type, start: i64) -> String {
        let cells = self.entry_cells(cells, ty, start, TraceUse::Expected);
        let cells = cells.iter().map(|(time, edit)| {
            format!("({time}, ::hgl_engine::collections::EntriesCell::new({edit}))")
        });
        cells.collect::<Vec<_>>().join(", ")
    }

    /// A member, a key or a value in a cell, fitted to its type (EXPR-5), or the name of
    /// what the test works out for it.
    pub(super) fn held_literal(&mut self, held: &Expr) -> String {
        if let Some(written) = self.settled_literal(held) {
            return written;
        }
        let held = simple::payload(held);
        let rust = super::single_type(self.lowered.program, &held.ty).unwrap_or_default();
        self.fitting(&held, &held.ty, rust)
    }

    /// The same where it is a literal, or a local whose value is the same wherever the
    /// traces at hand name it. A `var` is read in the order written (EXPR-2), and so is a
    /// nullable that is proved present (ERR-12).
    fn settled_literal(&mut self, held: &Expr) -> Option<String> {
        if let Some(Simple::Local(local)) = simple::local(held)
            && (self.vars[local] || self.types[local] != held.ty)
        {
            return None;
        }
        self.written_literal(held)
    }

    /// The same, or `None` for any other value.
    fn written_literal(&mut self, held: &Expr) -> Option<String> {
        if let Some(value) = simple::fitted_literal(held).or_else(|| simple::local(held)) {
            return Some(self.value(Some(value), held.at));
        }
        if let Some(member) = self.member_literal(held) {
            return Some(member);
        }
        simple::scalar_literal(held).and_then(super::scalar_literal)
    }

    /// The Rust of the time of `cell`, at `place` in its trace, in microseconds from the
    /// start of the run.
    pub(super) fn cell_time(&mut self, cell: &Cell, place: i64, start: i64) -> Option<String> {
        let Some(time) = &cell.time else {
            return Some(place.to_string());
        };
        // TST-7. An instant in the trace counts from the start of the run.
        let instant = time.ty == Type::Scalar(Scalar::Datetime);
        let written = simple::micros(time, if instant { 0 } else { start });
        let offset = match written {
            Some(micros) if instant && self.unknown_start => {
                self.computed.late = true;
                format!("({micros} - {STARTED})")
            }
            // TST-7, ERR-19: given() emits the construction failure.
            // Keep negative offsets here so every cell value is checked.
            Some(micros) => {
                let micros = if instant { micros - start } else { micros };
                if micros > LAST_TIME - start {
                    self.decline_for(time.at, &reasons::TRACE_TIME_PAST, None);
                    return None;
                }
                // TYPE-2. Whether the start and the offset make an instant is known only
                // once the start is. A `run` in real time takes its own from the clock.
                let Computed {
                    wiring, real_time, ..
                } = self.computed;
                self.computed.late |= self.unknown_start && wiring && !real_time;
                micros.to_string()
            }
            None => {
                let Some(name) = self.worked_out(time, &time.ty) else {
                    self.decline_for(time.at, &reasons::TRACE_TIME, None);
                    return None;
                };
                self.computed.late = true;
                if instant {
                    format!("({name}.micros() - {STARTED})")
                } else {
                    format!("{name}.micros()")
                }
            }
        };
        self.computed.times.push((offset.clone(), time.at));
        Some(offset)
    }

    /// The Rust of the type that a result of the type `ty`, if any, is recorded as. Each HGL
    /// type has one in a test, as the names of a composite's parts are a Rust type of their
    /// own and two recordings compare only where they share it.
    fn record_of(&mut self, ty: Option<&Type>, at: Location) -> String {
        let Some(ty) = ty else {
            return "()".to_owned();
        };
        if let Some((_, made)) = self.records.iter().find(|(of, _)| of == ty) {
            return made.clone();
        }
        let made = self.recorded(ty, at);
        self.records.push((ty.clone(), made.clone()));
        made
    }

    /// The Rust of the type of a result that is recorded, one whose text the test
    /// host writes.
    fn recorded(&mut self, ty: &Type, at: Location) -> String {
        if let Some(optional) = nullable_scalar(self.lowered.program, ty) {
            return optional;
        }
        if holds_window(self.lowered.program, ty) {
            self.decline_for(at, &reasons::RECORD_TYPE, Some(&ty.to_string()));
            return "()".to_owned();
        }
        if let Some(shape) = Shape::of(self.lowered.program, ty).filter(Shape::is_kept) {
            let name = self.describe(ty);
            return format!("{PATH}::PartsRecord<{}, {name}>", shape.places());
        }
        if let Type::Atomic(whole) = ty
            && let Some(record) = self.atomic_record(whole)
        {
            return record;
        }
        if let Some(keyed) = Keyed::of(self.lowered.program, ty) {
            return keyed.value("Record");
        }
        if let Some(keyed) = nullable_keyed(self.lowered.program, ty) {
            return format!("{COLLECTIONS}::NullRecord<{}>", keyed.value("Record"));
        }
        if let Type::Nullable(held) = ty
            && let Some(shape) = nullable_shape(self.lowered.program, ty)
        {
            let name = self.describe(held);
            return format!("{PATH}::PartsOrNull<{}, {name}>", shape.places());
        }
        if let Some(entries) = Entries::of(self.lowered.program, ty) {
            return self.entries_record(&entries, ty);
        }
        if Window::of(self.lowered.program, ty).is_some()
            && let Some(arrival) = scalar_recording(self.lowered.program, ty)
        {
            return arrival;
        }
        let scalar = super::single_type(self.lowered.program, ty).unwrap_or_else(|| {
            self.decline_for(at, &reasons::RECORD_TYPE, Some(&ty.to_string()));
            "()"
        });
        scalar.to_owned()
    }
}

/// TST-4. What holds the recording `name` to `expected`: the statement that comes first, and
/// the `Result` of it. An instant in `expected` counts from the start of the run, as one in
/// `times` does, which are there where only the test knows whether they rise (TST-7).
fn comparison(name: &str, times: &str, expected: &str, pad: &str) -> (String, String) {
    let compared = if times.is_empty() {
        format!("{name}.expect({expected})")
    } else {
        format!("{name}.expect_timed(&[{times}], {expected})")
    };
    (format!("{pad}let {STARTED} = {name}.start();\n"), compared)
}

/// RUN-4, ERR-17. The value of `tried`, a `Result`, where a run is wired. A failure is that
/// of the run, whose wiring ends there.
fn or_fail(tried: &str) -> String {
    format!(
        "match {tried} {{ Ok(value) => value, Err(fault) => {{ wiring.fail(fault); return; }} }}"
    )
}

/// The edit that publishes `whole`, the name of an ordinary value of `keyed`.
fn made_whole(keyed: Keyed, whole: &str) -> String {
    format!("{}({whole}{})", keyed.made("Edit::Whole"), keyed.sequence())
}

/// The cells of the trace of a nullable collection, each with what it publishes of the V
/// (TYPE-16g). One that publishes a null stays as it is.
fn payloads(cells: &[Cell]) -> Vec<Cell> {
    let held = |value: &Expr| simple::composite_payload(value).unwrap_or_else(|| value.clone());
    let cells = cells.iter().map(|cell| Cell {
        value: cell.value.as_ref().map(held),
        ..cell.clone()
    });
    cells.collect()
}

/// What `read` makes of `value`, a cell of such a trace, with nothing in it for a null.
fn or_null<'c, C>(value: &'c Expr, read: impl Fn(&'c Expr) -> Option<C>) -> Option<Option<C>> {
    if simple::composite_payload(value).is_none() {
        return Some(None);
    }
    read(value).map(Some)
}

/// The edit that publishes a whole set or dictionary of these members or entries.
fn whole_edit(keyed: Keyed, given: &[String]) -> String {
    format!("{}(vec![{}])", keyed.made("Edit::Whole"), given.join(", "))
}

/// The cells of a trace, each with its time.
pub(super) fn timed(cells: &[(String, String)]) -> String {
    let cells = cells.iter().map(|(time, edit)| format!("({time}, {edit})"));
    cells.collect::<Vec<_>>().join(", ")
}
