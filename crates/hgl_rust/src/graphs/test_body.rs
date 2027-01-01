//! Test statements and the runs they wire, in the Rust transpiler.
//! Follow lowering's plan in order, including the body of each raises.

use std::fmt::Write as _;

use hgl_analyser::hir::{Cell, Expr, Local, Node, Stmt};
use hgl_analyser::{Scalar, Type};
use hgl_diagnostics::Location;
use hgl_lower::runs::{
    Field, Given, Mode, Other, Replayed, RunPlan, Side, TestPlan, TestStatement, Trace, TraceKind,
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
use crate::nodes::{Code, ordinary_type};
use crate::program::place;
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

/// What is said of a cell whose value no form here takes.
const NO_LITERAL: &str = "a cell of a trace that is no literal";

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

/// What becomes of the recording of an `eval`.
enum Use<'a> {
    /// TST-8. Nothing.
    Dropped,
    /// TST-4. It is compared with these cells.
    Compared(Written<'a>),
    /// TST-16. It is bound to this Rust name.
    Kept(String),
}

/// A trace written out beside `==` or `!=` (TST-4).
#[derive(Clone, Copy)]
struct Written<'a> {
    cells: &'a [Cell],
    negated: bool,
    /// It stands to the left, and so is evaluated first (EXPR-2).
    left: bool,
}

/// TST-16. The Rust type of what a recording of a result of the type `ty` holds, where that
/// is a scalar, an enum, a nullable of one or an arrival of a window.
fn scalar_recording(ty: &Type) -> Option<String> {
    let of = match ty {
        Type::RollingWindow { value, .. } => value.as_ref(),
        ty => ty,
    };
    nullable_scalar(of).or_else(|| super::single_type(of).map(str::to_owned))
}

/// Whether the test works out one of these bounds, which can then fail in it (ERR-1).
fn computed(given: &[(Field, Operand)]) -> bool {
    given.iter().any(|(_, of)| simple::bound(of).is_none())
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
            self.decline(at, "a `bind` statement in a test");
        }
        let test = Test {
            index,
            plan,
            locals: &body.locals,
        };
        for (number, (_, source)) in (binds + 1..).zip(plan.body(body)) {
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
            return self.decline(at, "a test statement without a lowered form");
        };
        let at = step.at;
        match step.action {
            TestStatement::Bare => self.run(test, source, at, statement, Use::Dropped, depth),
            TestStatement::Compare {
                left,
                right,
                negated,
            } => {
                let written = |cells, left| Written {
                    cells,
                    negated: *negated,
                    left,
                };
                match (left, right) {
                    (Side::Cells { .. }, Side::Cells { .. }) => {
                        self.decline(at, "a comparison of two traces that are written out");
                    }
                    (Side::Eval(run), Side::Cells { cells, .. }) => {
                        let used = Use::Compared(written(cells, false));
                        self.run(test, source, *run, statement, used, depth);
                    }
                    (Side::Cells { cells, .. }, Side::Eval(run)) => {
                        let used = Use::Compared(written(cells, true));
                        self.run(test, source, *run, statement, used, depth);
                    }
                    (Side::Local(local), Side::Cells { cells, .. }) => {
                        let written = written(cells, false);
                        self.compare_kept(test, (*local, at), written, statement, depth);
                    }
                    (Side::Cells { cells, .. }, Side::Local(local)) => {
                        let written = written(cells, true);
                        self.compare_kept(test, (*local, at), written, statement, depth);
                    }
                    _ => {
                        let sides = [(left, "_left"), (right, "_right")];
                        self.compare_runs(test, (source, at), sides, *negated, statement, depth);
                    }
                }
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
                        self.decline(at, "a `let` of a trace in a `switch`");
                    }
                    Some(Side::Eval(run)) => {
                        self.run(test, source, *run, statement, Use::Kept(name), depth);
                    }
                    Some(Side::Local(earlier)) => {
                        let (pad, earlier) = (indent(depth), &self.locals[*earlier]);
                        let _ = writeln!(self.piece.text, "{pad}let {name} = {earlier}.clone();");
                    }
                    Some(Side::Cells { .. }) => {
                        self.decline(at, "a `let` of a trace that is written out");
                    }
                    None => self.decline(at, "a `let` of a trace that is chosen"),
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
            TestStatement::Other(reason) => self.decline(
                at,
                match reason {
                    Other::Bind => "a `bind` statement in a test",
                    Other::Value(form) => form,
                },
            ),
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
            None => self.decline(run, "an `eval` without a run plan"),
        }
    }

    /// The type of the result whose recording the test keeps in `local` (TST-16).
    fn kept(&self, test: Test<'_>, local: usize) -> Option<Type> {
        let origin = test.plan.trace_origin(local, test.locals)?;
        (origin.kind == TraceKind::Recording).then(|| origin.ty.clone())
    }

    /// TST-4, TST-16. Holds the recording that `local` keeps to a trace written out.
    fn compare_kept(
        &mut self,
        test: Test<'_>,
        (local, at): (usize, Location),
        written: Written<'_>,
        statement: usize,
        depth: usize,
    ) {
        let Some(ty) = self.kept(test, local) else {
            return self.decline(at, "a comparison of a trace that no single `eval` gave");
        };
        // TST-7. An instant counts from the start that the recording has.
        self.unknown_start = true;
        let (expected, before) = self.expected(written, Some(&ty), 1, depth + 1);
        let pad = indent(depth);
        let inner = indent(depth + 1);
        let compared = self.comparison(&self.locals[local].clone(), &expected, &inner);
        let _ = writeln!(
            self.piece.text,
            "{pad}{{\n{inner}test.reach({statement});\n{before}{compared}{pad}}}"
        );
    }

    /// TST-4, TST-16. Compares two recordings, of which one at least is kept or both are of
    /// this statement. They are made in the order written (EXPR-2).
    fn compare_runs(
        &mut self,
        test: Test<'_>,
        (source, at): (&Stmt, Location),
        sides: [(&Side, &str); 2],
        negated: bool,
        statement: usize,
        depth: usize,
    ) {
        let pad = indent(depth);
        let _ = writeln!(self.piece.text, "{pad}{{");
        let mut of = Vec::new();
        let mut names = Vec::new();
        for (side, name) in sides {
            let (ty, name) = match side {
                Side::Eval(run) => {
                    let used = Use::Kept(name.to_owned());
                    self.run(test, source, *run, statement, used, depth + 1);
                    let plan = test.plan.eval_in(*run, Node::Statement(source));
                    let record = plan.and_then(|plan| plan.as_ref().ok()?.record.as_ref());
                    (record.map(|record| record.ty.clone()), name.to_owned())
                }
                Side::Local(local) => (self.kept(test, *local), self.locals[*local].clone()),
                Side::Cells { .. } => unreachable!("the caller compares cells"),
            };
            of.push(ty.as_ref().and_then(scalar_recording));
            names.push(name);
        }
        if of[0].is_none() || of[0] != of[1] {
            self.decline(
                at,
                "a comparison of two recordings that are not of one scalar",
            );
        }
        let inner = indent(depth + 1);
        let _ = writeln!(
            self.piece.text,
            "{inner}test.reach({statement});\n{inner}{}.compare(&{}, {negated})?;\n{pad}}}",
            names[0], names[1]
        );
    }

    /// TST-4. The statements that hold the recording `name` to `expected`. An instant in
    /// this counts from the start of the run (TST-7).
    fn comparison(&mut self, name: &str, expected: &str, pad: &str) -> String {
        let mut text = format!("{pad}let {STARTED} = {name}.start();\n");
        if std::mem::take(&mut self.computed.late) {
            let times = self.times();
            let _ = writeln!(text, "{pad}::hgl_test_host::ordered_times(&[{times}])?;");
        }
        let _ = writeln!(text, "{pad}{name}.expect({expected})?;");
        text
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
    /// at `depth`, and the statements that work them out.
    fn expected(
        &mut self,
        written: Written<'_>,
        recorded: Option<&Type>,
        start: i64,
        depth: usize,
    ) -> (String, String) {
        let Written {
            cells,
            negated,
            left,
        } = written;
        self.works_at(false, depth);
        let cells = match recorded {
            Some(ty) if listed(ty).is_some() => self.list_cells(cells, ty, start),
            Some(ty) if let Some(keyed) = Keyed::of(ty) => {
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
            Some(ty) if let Some(keyed) = nullable_keyed(ty) => {
                self.nullable_cells(cells, (ty, keyed), start)
            }
            Some(Type::Atomic(whole)) => self.expected_atomic(cells, whole, start),
            _ => {
                let rust = recorded.and_then(scalar_recording).unwrap_or_default();
                // TYPE-14, TST-16. What arrives in a window can be a null too.
                let nullable = match recorded {
                    Some(Type::RollingWindow { value, .. }) => nullable_scalar(value).is_some(),
                    recorded => matches!(recorded, Some(Type::Nullable(_))),
                };
                self.cells(cells, start, nullable, &rust)
            }
        };
        let expected = format!(
            "::hgl_test_host::Expected {{ cells: &[{cells}], negated: {negated}, left: {left} }}"
        );
        (expected, std::mem::take(&mut self.computed.before))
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
        let (locals, value) = simple::worked_out(self.lowered, &self.bindings, value);
        let scope = (self.module, locals.as_slice());
        let made = crate::nodes::fitted(self.lowered, self.names, scope, &value, ty);
        let made = self.piece.expression(made);
        let name = self.cell_name();
        let Computed {
            before,
            pad,
            wiring,
            ..
        } = &mut self.computed;
        let tried = format!(
            "(|| -> ::std::result::Result<{rust}, ::hgl_engine::Fault> {{ Ok({made}) }})()"
        );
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

    /// TST-3. Ordinary code, by the writer of value functions. It gives back each
    /// statement in it that is the test's own, such as an `eval` in a loop. The flag
    /// says whether there is one.
    fn code(
        &mut self,
        test: Test<'_>,
        code: Code<'_>,
        statement: usize,
        depth: usize,
    ) -> (String, bool) {
        let mut nests = false;
        let (lowered, names, module) = (self.lowered, self.names, self.module);
        let mut nested = |source: &Stmt, depth: usize| -> String {
            nests = true;
            let around = std::mem::take(&mut self.piece.text);
            self.action(test, source, statement, depth);
            std::mem::replace(&mut self.piece.text, around)
        };
        let locals = (module, test.plan.locals.as_slice());
        let made = crate::nodes::test_code(lowered, names, locals, code, depth, &mut nested);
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
        (self.piece.expression(made), nests)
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
        // SVC-11: one with adaptors to build, or that fails admission (RUN-2).
        // Lowering reports the second, and `hgl test` hears of it only here.
        let services = &self.lowered.services;
        if services.eval(self.module, test.index, plan.at).is_some()
            || services.refused(plan.at).is_some()
        {
            self.decline(plan.at, "a run that reaches a service");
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
        let result = match &plan.record {
            None => "()".to_owned(),
            Some(record) => self.recorded(&record.ty, plan.at),
        };
        let recorded = plan.record.as_ref().map(|record| &record.ty);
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
        let kept = format!(
            "test.keep::<{result}>({statement}, {config}, |wiring, {STARTED}| {{\n{wired}{pad}}})?"
        );
        let expected = match used {
            Use::Kept(name) => {
                if real_time {
                    self.decline(plan.at, "a `let` of a `run` in real time");
                }
                let _ = writeln!(self.piece.text, "{pad}let {name} = {kept};");
                return;
            }
            Use::Dropped => None,
            Use::Compared(written) => {
                let (expected, before) = self.expected(written, recorded, start, depth + 1);
                Some((expected, before, written.left))
            }
        };
        let late = match &expected {
            Some((_, before, _)) => self.computed.late || !before.is_empty(),
            None => false,
        };
        if started || late {
            if real_time {
                let what = "a trace that is worked out beside a `run` in real time";
                self.decline(plan.at, what);
            }
            let Some((expected, before, left)) = expected else {
                let _ = writeln!(self.piece.text, "{pad}{kept};");
                return;
            };
            // EXPR-2. Cells to the right of the run are worked out once it has ended.
            let inner = indent(depth + 1);
            let run = format!("{inner}let _seen = {kept};\n");
            let compared = self.comparison("_seen", &expected, &inner);
            let steps = if left {
                format!("{inner}test.reach({statement});\n{before}{run}")
            } else {
                format!("{run}{before}")
            };
            let _ = writeln!(self.piece.text, "{pad}{{\n{steps}{compared}{pad}}}");
            return;
        }
        let call = if expected.is_none() && !plan.bounds.configured() && !real_time {
            format!("test.eval::<{result}>({statement}")
        } else {
            let expected = match expected {
                Some((expected, ..)) => format!("Some({expected})"),
                None => "None".to_string(),
            };
            let run = if real_time { "run" } else { "evaluate" };
            format!("test.{run}::<{result}>({statement}, {config}, {expected}")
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
            Operand::Value { value, .. } => value.lowered(self.lowered, &self.bindings),
            _ => None,
        };
        let Some((locals, value)) = bound else {
            self.decline(at, "a bound of a run that is no value of the test");
            return String::new();
        };
        let ty = match &value.ty {
            ty @ Type::Nullable(_) => ty.clone(),
            ty => Type::Nullable(Box::new(ty.clone())),
        };
        let scope = (self.module, locals.as_slice());
        let piece = crate::nodes::fitted(self.lowered, self.names, scope, &value, &ty);
        let value = self.piece.expression(piece);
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
                self.decline(at, "an unrecognized `eval` argument form");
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
        let rust = super::scalar_type(ty)?;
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
            let what = format!("a trace of the type `{}`", replayed.ty);
            self.decline(replayed.at, what);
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
        if let Some(keyed) = nullable_keyed(&replayed.ty) {
            let Trace::Cells(cells) = &replayed.trace else {
                self.decline(replayed.at, "a trace that is not written out");
                return String::new();
            };
            let cells = self.nullable_cells(cells, (&replayed.ty, keyed), start);
            let (endpoint, edit) = (keyed.endpoint(), keyed.value("Edit"));
            return format!("wiring.replay_nullable::<{endpoint}, {edit}>(vec![{cells}])");
        }
        if let Some(element) = listed(&replayed.ty) {
            return self.list_replay(replayed, element, start);
        }
        if let Some(keyed) = Keyed::of(&replayed.ty) {
            let Trace::Cells(cells) = &replayed.trace else {
                self.decline(replayed.at, "a trace that is not written out");
                return String::new();
            };
            let cells = self.keyed_cells(cells, (&replayed.ty, keyed), start);
            return format!("wiring.replay_edits::<{}>(vec![{cells}])", keyed.endpoint());
        }
        if let Some(entries) = Entries::of(program, &replayed.ty) {
            let Trace::Cells(cells) = &replayed.trace else {
                self.decline(replayed.at, "a trace that is not written out");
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
        let nullable = nullable_scalar(ty);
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
                self.decline(replayed.at, "a trace that is not written out");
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
        let held = self.kept(test, local).as_ref().and_then(scalar_recording);
        let widened = replayed.nullable_widening;
        let given = held.map(|held| match widened {
            true => format!("::std::option::Option<{held}>"),
            false => held,
        });
        if given.as_deref() != Some(rust) {
            let what = format!("a kept trace as an input of the type `{}`", replayed.ty);
            self.decline(replayed.at, what);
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
                self.decline(published.at, "a delta in a trace");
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
        let optional = matches!(plain.ty, Type::Nullable(_));
        match self.settled_literal(&plain) {
            Some(data) if optional => data,
            Some(data) => format!("Some({data})"),
            None => {
                let ty = match optional {
                    true => plain.ty.clone(),
                    false => Type::Nullable(Box::new(plain.ty.clone())),
                };
                let rust = nullable_scalar(&ty).unwrap_or_default();
                self.fitting(&plain, &ty, &rust)
            }
        }
    }

    /// The name of `value`, worked out as one of the type `ty`, where its Rust type is
    /// `rust`, which its place has. It is declined where that is another.
    fn fitting(&mut self, value: &Expr, ty: &Type, rust: &str) -> String {
        let fits = ordinary_type(self.lowered.program, ty).as_deref() == Some(rust);
        let name = fits.then(|| self.worked_out(value, ty)).flatten();
        name.unwrap_or_else(|| {
            self.decline(value.at, NO_LITERAL);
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
                        None => self.decline(published.at, NO_LITERAL),
                    }
                } else {
                    self.decline(published.at, "a change in a trace that is not written out");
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
        let keyed = Keyed::of(ty)?;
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
        let rust = super::single_type(&held.ty).unwrap_or_default();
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
                    self.decline(time.at, "a time of a trace past the year 9999");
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
                    self.decline(time.at, "a nonliteral time of a trace");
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

    /// The Rust of the type of a result that is recorded, one whose text the test
    /// host writes.
    fn recorded(&mut self, ty: &Type, at: Location) -> String {
        if let Some(optional) = nullable_scalar(ty) {
            return optional;
        }
        if holds_window(self.lowered.program, ty) {
            self.decline(at, format!("the record of a result of type `{ty}`"));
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
        if let Some(keyed) = Keyed::of(ty) {
            return keyed.value("Record");
        }
        if let Some(keyed) = nullable_keyed(ty) {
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
            && let Some(arrival) = scalar_recording(ty)
        {
            return arrival;
        }
        let scalar = super::single_type(ty).unwrap_or_else(|| {
            self.decline(at, format!("the record of a result of type `{ty}`"));
            "()"
        });
        scalar.to_owned()
    }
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
