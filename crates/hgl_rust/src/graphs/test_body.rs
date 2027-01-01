//! Test statements and the runs they wire, in the Rust transpiler.
//! Follow lowering's plan in order, including the body of each raises.

use std::fmt::Write as _;

use hgl_analyser::Type;
use hgl_analyser::hir::{Cell, Expr, Local, Node, Stmt};
use hgl_diagnostics::Location;
use hgl_lower::code::Value;
use hgl_lower::runs::{
    Field, Given, Mode, Other, Replayed, RunPlan, Side, TestPlan, TestStatement, Tolerance, Trace,
};
use hgl_lower::simple;
use hgl_lower::statement::statement_at;
use hgl_lower::wire::Operand;

use super::structs::struct_of;
use super::{Piece, Writer, indent};
use crate::collections::{Entries, Keyed, listed};
use crate::composites::{PATH, Shape, atomic_type, nullable_scalar};
use crate::names;
use crate::nodes::Code;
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

/// Whether the test works out one of these bounds, which can then fail in it (ERR-1).
fn computed(given: &[(Field, Operand)]) -> bool {
    given.iter().any(|(_, of)| simple::bound(of).is_none())
}

/// The Rust of the parts of one run of a test, before they are put together.
struct Written {
    /// Whether it simulates or goes by the clock (RUN-3).
    mode: Mode,
    /// Whether the test works out one of its bounds.
    computed: bool,
    /// Its configuration, `None` for that of a test.
    config: String,
    /// The type that its result is recorded as.
    result: String,
    /// The cells of the trace that it is compared with, if that is written out.
    cells: String,
    /// The body of the closure that wires it.
    wired: String,
}

impl Written {
    /// The type of `cells`, which the host compares with the result.
    fn trace(&self) -> String {
        format!(
            "&[(::hgl_engine::Time, <{} as ::hgl_test_host::Recorded>::Cell)]",
            self.result
        )
    }
}

/// The host's form of a comparison with `cells`, a slice. `left` says that they are the
/// left operand, and `within` is the Rust of the options.
fn expected(cells: &str, negated: bool, left: bool, within: &str) -> String {
    format!(
        "::hgl_test_host::Expected {{ cells: {cells}, negated: {negated}, left: {left}, within: {within} }}"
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
        if self.piece.text.contains("test.reach(") {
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
            TestStatement::Bare => {
                let Some(plan) = self.planned(test, source, at) else {
                    return;
                };
                let run = self.written(test.index, plan, depth, None, None);
                self.make(&run, None, None, statement, depth);
            }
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
            TestStatement::Let { .. } => self.decline(at, "a `let` of a trace"),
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
            TestStatement::Other(reason) => {
                self.decline(
                    at,
                    match reason {
                        Other::Bind => "a `bind` statement in a test",
                        Other::Value(form) => form,
                    },
                );
            }
        }
    }

    /// The plan of the run at `run`, an `eval` of the statement `source`. Without one the
    /// test is declined.
    fn planned<'p>(&mut self, test: Test<'p>, source: &Stmt, run: Location) -> Option<&'p RunPlan> {
        match test.plan.eval_in(run, Node::Statement(source)) {
            Some(Ok(plan)) => return Some(plan),
            Some(Err(error)) => self.refuse(error),
            None => self.decline(run, "an `eval` without a run plan"),
        }
        None
    }

    /// TST-4, EXPR-13. A comparison of two traces: the left one, the options, the right one,
    /// each in its turn, and then the check. An eval that is compared with a trace written
    /// out is checked as it runs where no option comes after it, and is kept otherwise.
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
        } = compared;
        let (outer, pad) = (indent(depth), indent(depth + 1));
        match (left, right) {
            (Side::Eval(run), Side::Cells { cells, .. }) => {
                let Some(plan) = self.planned(test, source, *run) else {
                    return;
                };
                if within.is_empty() {
                    let run = self.written(test.index, plan, depth, Some(cells), None);
                    let trace = expected(&format!("&[{}]", run.cells), negated, false, "None");
                    return self.make(&run, None, Some(&trace), statement, depth);
                }
                let _ = writeln!(self.piece.text, "{outer}{{");
                let run = self.written(test.index, plan, depth + 1, Some(cells), None);
                let seen = names::temporary(0);
                self.keep(&run, (&seen, "Whole"), statement, depth + 1);
                let within = self.within(test, within, at, statement, depth + 1);
                let trace = expected(&format!("&[{}]", run.cells), negated, false, &within);
                let _ = writeln!(self.piece.text, "{pad}{seen}.check({trace})?;\n{outer}}}");
            }
            (Side::Cells { cells, .. }, Side::Eval(run)) => {
                let Some(plan) = self.planned(test, source, *run) else {
                    return;
                };
                // A bound that the test works out may change what a cell reads, as an
                // option may.
                if within.is_empty() && !computed(&plan.bounds.given) {
                    let run = self.written(test.index, plan, depth, Some(cells), None);
                    let trace = expected(&format!("&[{}]", run.cells), negated, true, "None");
                    return self.make(&run, None, Some(&trace), statement, depth);
                }
                let _ = writeln!(self.piece.text, "{outer}{{");
                let run = self.written(test.index, plan, depth + 1, Some(cells), None);
                let trace = names::temporary(0);
                let _ = writeln!(
                    self.piece.text,
                    "{pad}let {trace}: {} = &[{}];",
                    run.trace(),
                    run.cells
                );
                let within = self.within(test, within, at, statement, depth + 1);
                let trace = expected(&trace, negated, true, &within);
                self.make(&run, None, Some(&trace), statement, depth + 1);
                let _ = writeln!(self.piece.text, "{outer}}}");
            }
            (Side::Eval(first), Side::Eval(second)) => {
                let Some(first) = self.planned(test, source, *first) else {
                    return;
                };
                let Some(second) = self.planned(test, source, *second) else {
                    return;
                };
                let _ = writeln!(self.piece.text, "{outer}{{");
                let run = self.written(test.index, first, depth + 1, None, None);
                // The two options are 1 and 2.
                let (ours, theirs) = (names::temporary(0), names::temporary(3));
                self.keep(&run, (&ours, "Change"), statement, depth + 1);
                let within = self.within(test, within, at, statement, depth + 1);
                // The names of a composite's parts are a type of their own, which the two
                // share.
                let types = [first, second].map(|plan| plan.record.as_ref().map(|of| &of.ty));
                let shared = (types[0] == types[1]).then(|| run.result.clone());
                let other = self.written(test.index, second, depth + 1, None, shared);
                if other.result != run.result {
                    self.decline(
                        at,
                        "a comparison of two evals with results of different types",
                    );
                }
                self.keep(&other, (&theirs, "Change"), statement, depth + 1);
                let _ = writeln!(
                    self.piece.text,
                    "{pad}{ours}.compare(&{theirs}, {negated}, {within})?;\n{outer}}}"
                );
            }
            _ => self.decline(at, "a comparison of a trace that is bound or chosen"),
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
        let _ = writeln!(self.piece.text, "{pad}test.reach({statement});");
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

    /// TST-8, CEVAL-1: the parts of a fresh run, to stand at `depth`. `cells` are those of a
    /// trace that it is compared with, and `result` the type of its record where another run
    /// has that.
    fn written(
        &mut self,
        test: usize,
        plan: &RunPlan,
        depth: usize,
        cells: Option<&[Cell]>,
        result: Option<String>,
    ) -> Written {
        // SVC-11: one with adaptors to build, or that fails admission (RUN-2).
        // Lowering reports the second, and `hgl test` hears of it only here.
        let services = &self.lowered.services;
        if services.eval(self.module, test, plan.at).is_some()
            || services.refused(plan.at).is_some()
        {
            self.decline(plan.at, "a run that reaches a service");
        }
        let (config, start) = self.config(plan);
        self.inputs.clear();
        let mut wired = String::new();
        for given in &plan.given {
            let input = self.given(given, plan.at, &mut wired, depth + 1, start);
            self.inputs.push(input);
        }
        let result = match (result, &plan.record) {
            (Some(shared), _) => shared,
            (None, None) => "()".to_owned(),
            (None, Some(record)) => self.recorded(&record.ty, plan.at),
        };
        let recorded = plan.record.as_ref().map(|record| &record.ty);
        match &plan.call {
            Ok(run) => {
                for step in &run.steps {
                    wired.push_str(&self.step(step, plan.at, depth + 1, false));
                }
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
                    if Shape::of(self.lowered.program, ty).is_some() {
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
        let cells = cells.map_or_else(String::new, |cells| match recorded {
            Some(ty) if let Some(keyed) = Keyed::of(ty) => {
                self.keyed_cells(cells, (ty, keyed), start)
            }
            Some(ty) if listed(ty).is_some() => self.list_cells(cells, start),
            Some(ty) if Entries::of(self.lowered.program, ty).is_some() => {
                self.expected_entries(cells, ty, start)
            }
            Some(ty) if Shape::of(self.lowered.program, ty).is_some() => {
                self.expected_parts(cells, ty, start)
            }
            Some(Type::Atomic(whole)) => self.expected_atomic(cells, whole, start),
            _ => self.cells(cells, start, matches!(recorded, Some(Type::Nullable(_)))),
        });
        Written {
            mode: plan.mode,
            computed: computed(&plan.bounds.given),
            config,
            result,
            cells,
            wired,
        }
    }

    /// Makes the run, with what it is compared with as it goes, if anything. One that is
    /// `kept` is bound to this name, and the host's `Kept` says how much of it.
    fn make(
        &mut self,
        run: &Written,
        kept: Option<(&str, &str)>,
        compared: Option<&str>,
        statement: usize,
        depth: usize,
    ) {
        let Written {
            result,
            config,
            wired,
            ..
        } = run;
        let real_time = run.mode == Mode::RealTime;
        let mut bound = String::new();
        let call = if let Some((name, kept)) = kept {
            bound = format!("let {name} = ");
            let keep = if real_time { "keep_run" } else { "keep" };
            format!("test.{keep}::<{result}>({statement}, {config}, ::hgl_test_host::Kept::{kept}")
        } else if compared.is_none() && config == "None" && !real_time {
            format!("test.eval::<{result}>({statement}")
        } else {
            let compared = compared.map_or_else(|| "None".to_owned(), |of| format!("Some({of})"));
            let run = if real_time { "run" } else { "evaluate" };
            format!("test.{run}::<{result}>({statement}, {config}, {compared}")
        };
        let pad = indent(depth);
        if run.computed {
            // ERR-1. A bound that fails is of this statement.
            let _ = writeln!(self.piece.text, "{pad}test.reach({statement});");
        }
        let _ = writeln!(
            self.piece.text,
            "{pad}{bound}{call}, |wiring| {{\n{wired}{pad}}})?;"
        );
    }

    /// TST-16. Makes the run and keeps what it published, as [`make`](Self::make) has it.
    fn keep(&mut self, run: &Written, kept: (&str, &str), statement: usize, depth: usize) {
        self.make(run, Some(kept), None, statement, depth);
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

    /// One input of an `eval` at `at` (EXPR-2). A trace is wired in `wired`, and
    /// its name given.
    fn given(
        &mut self,
        given: &Given,
        at: Location,
        wired: &mut String,
        depth: usize,
        start: i64,
    ) -> String {
        match given {
            Given::Replayed(replayed) => {
                let name = names::input(self.inputs.len());
                // TST-7, ERR-19: fail inside construction, after the host
                // resolves bounds and before the engine receives any cells.
                if let Trace::Cells(cells) = &replayed.trace
                    && let Some(time) = cells
                        .iter()
                        .filter_map(|cell| cell.time.as_ref())
                        .find(|time| simple::micros(time, start).is_some_and(|offset| offset < 0))
                {
                    self.piece.engine.insert("Place");
                    let site = place(self.lowered, self.module, time.at);
                    let pad = indent(depth);
                    let _ = writeln!(
                        wired,
                        r#"{pad}wiring.fail(::hgl_engine::Fault::new("trace.before_start", {site}));
{pad}if wiring.failure().is_some() {{ return; }}"#
                    );
                }
                let replay = self.replay(replayed, start);
                let _ = writeln!(wired, "{}let {name} = {replay};", indent(depth));
                name
            }
            // EXPR-2. Evaluate computed defaults before borrowing wiring for the call.
            Given::Held { value, ty, .. }
                if matches!(value, hgl_lower::wire::Operand::Default { .. })
                    && value.simple().is_none() =>
            {
                let name = names::input(self.inputs.len());
                let ty = self.scalar(ty, at);
                let from = self.operand(value, at);
                let _ = writeln!(wired, "{}let {name}: {ty} = {from};", indent(depth));
                name
            }
            Given::Held { value, .. } => self.operand(value, at),
            _ => {
                self.decline(at, "an unrecognized `eval` argument form");
                String::new()
            }
        }
    }

    /// The engine's own `replay` of a trace written out (CEVAL-1, CEVAL-2). Core's
    /// is not needed for it.
    fn replay(&mut self, replayed: &Replayed, start: i64) -> String {
        let program = self.lowered.program;
        if struct_of(&replayed.ty).is_some() || Shape::of(program, &replayed.ty).is_some() {
            return self.parts_replay(replayed, start);
        }
        if let Type::Atomic(whole) = &replayed.ty
            && atomic_type(program, whole).is_some()
        {
            return self.atomic_replay(replayed, whole, start);
        }
        if let Some(keyed) = Keyed::of(&replayed.ty) {
            let Trace::Cells(cells) = &replayed.trace else {
                self.decline(replayed.at, "a trace that is not written out");
                return String::new();
            };
            let cells = self.keyed_cells(cells, (&replayed.ty, keyed), start);
            return format!("wiring.replay_edits::<{}>(vec![{cells}])", keyed.endpoint());
        }
        if let Some(element) = listed(&replayed.ty) {
            return self.list_replay(replayed, element, start);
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
        let ty = nullable
            .as_deref()
            .unwrap_or_else(|| self.single(ty, replayed.at));
        let Trace::Cells(cells) = &replayed.trace else {
            self.decline(replayed.at, "a trace that is not written out");
            return String::new();
        };
        let cells = self.cells(cells, start, nullable.is_some());
        if let Some(window) = window {
            return window.replay(&cells);
        }
        format!("wiring.replay::<{ty}>(vec![{cells}])")
    }

    /// The time and the value of each publication of a trace. A `_` is none, and
    /// the place of a cell is its time (TST-6), unless it has one (TST-7).
    fn cells(&mut self, cells: &[Cell], start: i64, nullable: bool) -> String {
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
            let named = simple::local(published);
            let value = match simple::literal(published).or(named) {
                None if let Some(member) = self.member_literal(published) => member,
                Some(value) => self.value(Some(value), published.at),
                None => {
                    let Some(text) =
                        simple::scalar_literal(published).and_then(super::scalar_literal)
                    else {
                        self.decline(published.at, "a cell of a trace that is no literal");
                        continue;
                    };
                    text
                }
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
        let data = self.held_literal(&plain);
        if matches!(plain.ty, Type::Nullable(_)) {
            data
        } else {
            format!("Some({data})")
        }
    }

    /// TST-5, TYPE-16. The cells of a trace of the set or the dictionary `ty` that
    /// publish, each with its time. `edit` writes one from what it gives, and is told
    /// whether that is a whole value.
    pub(super) fn edits(
        &mut self,
        cells: &[Cell],
        ty: &Type,
        start: i64,
        edit: impl Fn(&mut Self, simple::Entries<'_>, bool) -> String,
    ) -> Vec<(i64, String)> {
        self.each_cell(
            cells,
            start,
            |published| simple::entries(ty, published),
            edit,
        )
    }

    /// The same for a trace of any collection, by what `read` makes of a cell's value.
    pub(super) fn each_cell<'c, C>(
        &mut self,
        cells: &'c [Cell],
        start: i64,
        read: impl Fn(&'c Expr) -> Option<C>,
        edit: impl Fn(&mut Self, C, bool) -> String,
    ) -> Vec<(i64, String)> {
        let mut written = Vec::new();
        for (place, cell) in (0..).zip(cells) {
            let Some(published) = &cell.value else {
                continue;
            };
            let Some(time) = self.cell_time(cell, place, start) else {
                continue;
            };
            let Some(entries) = read(published) else {
                self.decline(published.at, "a cell of a trace that is no literal");
                continue;
            };
            let whole = !cell.publication.is_delta();
            written.push((time, edit(self, entries, whole)));
        }
        written
    }

    /// The list of the keys or the members that a change takes away.
    pub(super) fn removed_keys(&mut self, removed: Vec<&Expr>) -> String {
        let removed = removed.into_iter().map(|key| self.held_literal(key));
        format!("vec![{}]", removed.collect::<Vec<_>>().join(", "))
    }

    /// The cells of a trace of a set or a dictionary of scalars: each is a whole value or
    /// a change, to be published or to be compared with what was.
    fn keyed_cells(&mut self, cells: &[Cell], (ty, keyed): (&Type, Keyed), start: i64) -> String {
        let written = self.edits(cells, ty, start, |writer, entries, whole| {
            let given = entries.changed.into_iter().map(|(key, value)| {
                let key = writer.held_literal(key);
                match value {
                    Some(value) => format!("({key}, {})", writer.held_literal(value)),
                    None => key,
                }
            });
            let given = given.collect::<Vec<_>>();
            if whole {
                return whole_edit(keyed, &given);
            }
            let given = format!("vec![{}]", given.join(", "));
            let removed = writer.removed_keys(entries.removed);
            let delta = keyed.delta(&given, &removed);
            format!("{}({delta})", keyed.made("Edit::Delta"))
        });
        timed(&written)
    }

    /// FN-3, EXPR-9. The source that publishes once, at the start, the set or the
    /// dictionary `value` of the type `ty`. `None` where that is not written out.
    pub(super) fn keyed_constant(&mut self, value: &Expr, ty: &Type) -> Option<String> {
        let keyed = Keyed::of(ty)?;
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

    /// A member, a key or a value in a cell, fitted to its type (EXPR-5), or a local.
    pub(super) fn held_literal(&mut self, held: &Expr) -> String {
        self.written_literal(held).unwrap_or_else(|| {
            self.decline(held.at, "a cell of a trace that is no literal");
            String::new()
        })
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

    /// The time of `cell`, at `place` in its trace, in microseconds from the start.
    pub(super) fn cell_time(&mut self, cell: &Cell, place: i64, start: i64) -> Option<i64> {
        let Some(time) = &cell.time else {
            return Some(place);
        };
        // TST-7. An instant in the trace counts from the start of the run.
        if self.unknown_start && simple::micros(time, 0) != simple::micros(time, 1) {
            self.decline(
                time.at,
                "an instant in a trace of a run with a computed start",
            );
            return None;
        }
        let what = match simple::micros(time, start) {
            // TST-7, ERR-19: given() emits the construction failure.
            // Keep negative offsets here so every cell value is checked.
            Some(micros) if micros <= LAST_TIME - start => return Some(micros),
            Some(_) => "a time of a trace past the year 9999",
            None => "a nonliteral time of a trace",
        };
        self.decline(time.at, what);
        None
    }

    /// The Rust of the type of a result that is recorded, one whose text the test
    /// host writes.
    fn recorded(&mut self, ty: &Type, at: Location) -> String {
        if let Some(optional) = nullable_scalar(ty) {
            return optional;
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
        if let Some(element) = listed(ty) {
            return super::list_traces::record(element);
        }
        if let Some(entries) = Entries::of(self.lowered.program, ty) {
            return self.entries_record(&entries, ty);
        }
        if let Type::RollingWindow { value, .. } = ty
            && let Some(scalar) = super::scalar_type(value)
        {
            return scalar.to_owned();
        }
        let scalar = super::single_type(ty).unwrap_or_else(|| {
            self.decline(at, format!("the record of a result of type `{ty}`"));
            "()"
        });
        scalar.to_owned()
    }
}

/// The edit that publishes a whole set or dictionary of these members or entries.
fn whole_edit(keyed: Keyed, given: &[String]) -> String {
    format!("{}(vec![{}])", keyed.made("Edit::Whole"), given.join(", "))
}

/// The cells of a trace, each with its time.
pub(super) fn timed(cells: &[(i64, String)]) -> String {
    let cells = cells.iter().map(|(time, edit)| format!("({time}, {edit})"));
    cells.collect::<Vec<_>>().join(", ")
}
