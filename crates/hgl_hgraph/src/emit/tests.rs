//! Writes a named test (TST-1 to TST-4) as a C++ function of the
//! module's test namespace, which the module's entry unit runs when its
//! command line names it, and the evals and traces in it. Part of the
//! transpiler, the last stage; a family of the dispatch point (`forms`)
//! for an eval, a trace and their comparison.
//!
//! Each statement of the test is told to the runtime library's test
//! host before it runs, `::hglrt::testing::statement()`, which takes the
//! line it is called on. Ordinary builds record a generated line. Debugger
//! builds give the marker and the statement the same HGL line. A test's
//! statements are written as a value function's are
//! (`statements`), and two are a test's own: `assert condition` is
//! `::hglrt::testing::check(condition)` (TST-4), and `assert
//! raises("code") { ... }` is `::hglrt::testing::raises("code", ...)`
//! of the block (TST-10).
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `eval target(value: [1, _, 3])` (TST-5, CEVAL-1) | `::hglrt::testing::evaluate<T>(entry)`: the entry wires core's `replay` of each trace written to the input it is given, the target, and core's `record` of its result under `"run.output"`, and, for a result whose delta is no T, a node `held_00_` that keeps the result read whole at each publication (`::hglrt::testing::hold`); `run target(...)` in an integration test runs in real time (TST-17); an eval of a target with no result is `::hglrt::testing::run(entry)` (TST-8) |
//! | `[7, _, 9]`, `[0s: 7, 2s: 9]` (TST-6, TST-7) | `::hglrt::testing::Dense<T>{7, std::nullopt, 9}`, `::hglrt::testing::Timed<T>{...}`, each cell as its type's family writes it |
//! | `assert left == right` of two traces (TST-4) | `::hglrt::testing::expect_same(left, right)`, the left one evaluated first; `!=` is `expect_different`; either as a value is `::hglrt::testing::same` |
//! | A trace given to a `const fn` (TST-16) | `::hglrt::testing::publications(trace)`, its publications as a list |
//! | `let seen = eval target(...)`, a `let` of a trace | `const auto seen = ...;`: the recording, or the trace written out, as the test host has it |
//!
//! What an eval's run evaluates, wires and records is lowering's plan of
//! it (`hgl_lower::runs::RunPlan`), which this file prints. An eval's
//! configuration, and an integration test's `inject run_config`, are the
//! lifecycle's (`lifecycle`). An eval of a value function is its lifted
//! node's (`lifting`), given the replays as its inputs and each default
//! the call leaves out as configuration, and written ahead of the test.

use hgl_analyser::Type;
use hgl_analyser::hir::{Cell, Expr, ExprKind, Node, Stmt};
use hgl_diagnostics::Location;
use hgl_lower::calls::DefaultValue;
use hgl_lower::instances::trace_payload;
use hgl_lower::runs::{CoreCall, Given, Mode, Side, TestStatement, Trace, TraceKind};
use hgl_lower::statement::statement_at;
use hgl_lower::wire::Operand;

use super::Emitter;
use super::forms::Family;
use super::graphs::{HeldInputs, WIRING};
use super::names;
use super::nodes::{Context, Kind, Placed};
use super::statements::Scope;
use super::values::INDENT;

impl Emitter<'_> {
    /// Writes named test `index` of the module.
    pub(super) fn test(&mut self, index: usize) {
        self.test = Some(index);
        let declared = &self.program.modules[self.module];
        let test = &declared.tests[index];
        let Some(Some(body)) = declared.test_bodies.get(index) else {
            self.unsupported(test.at, "a test with no block");
            return;
        };
        let mut scope = Scope::cold(self.program, body);
        scope.testing = true;
        let mut text = format!("void {}()\n{{\n", names::test_identifier(test, index));
        text = self.debug_stamp(test.at, text);
        for statement in &body.statements {
            // ERR-1: preserve the source statement of a runtime failure.
            let at = statement_at(statement, &body.locals);
            let directive = self.debug_position(at);
            let line = text.matches('\n').count() + usize::from(directive.is_some());
            self.piece.statements.push((line, at));
            let marked = names::testing("statement");
            let marker = format!("{INDENT}{marked}();\n");
            if let Some(directive) = directive {
                text.push_str(&super::stamped(&directive, &marker));
            } else {
                text.push_str(&marker);
            }
            self.statement(&mut scope, statement, 1, &mut text);
        }
        let end = test.span().end;
        text.push_str(&self.debug_end(test.at, end, "}\n".to_string()));
        self.piece.text = text;
    }

    /// The run at `at` and the trace it recorded (TST-5, TST-8, CEVAL-1).
    fn eval(&mut self, scope: &mut Scope, at: Location, source: Node) -> String {
        let runs = self.runs;
        let Some(plan) = self
            .test
            .and_then(|test| runs.test(self.module, test)?.eval_in(at, source))
        else {
            return self.missing(at, "an eval of this");
        };
        let plan = match plan {
            Ok(plan) => plan,
            Err(error) => return self.unwritten_wire(error),
        };
        // SVC-11: what the test binds serves the run, and each run has its
        // own instances (`services`).
        let services = self.services;
        let bound = self
            .test
            .and_then(|test| services.eval(self.module, test, at));
        let Some(served) = self.run_services(at, bound) else {
            return "0".to_string();
        };
        let library = names::testing("");
        let library = library.trim_end_matches("::");
        // EXPR-13: the configuration, written before the call (RUN-6),
        // and then the call's inputs in evaluation order (EXPR-2). Where
        // the plan is sequenced the configuration is held before the run,
        // which checks its bounds before the graph is built (CRUN-2:
        // `run.end_and_length`, CRUN-3: `run.bounds`), and each input is
        // held in the entry, in order, so that a failing argument fails the
        // run's construction (RUN-4, CRUN-6) as the plan's unsequenced form
        // does where an argument is written in the call (#2078).
        let mut steps = String::new();
        // In the entry: the inputs held, then the replays wired to them.
        let mut inputs = String::new();
        let mut ports = String::new();
        let mut text = format!(
            "[&](::hgraph::Wiring& {WIRING}, [[maybe_unused]] ::hgraph::DateTime start_) {{\n"
        );
        let indent = INDENT.repeat(2);
        // SVC-11 item 4: the options of each `bind` come before the bounds
        // and the arguments.
        for (at, option) in &served.options {
            let lines = indented(option, &indent);
            steps.push_str(&self.debug_stamp(*at, lines));
        }
        for line in &served.opening {
            text.push_str(&indented(line, &indent));
        }
        // RUN-6: the run's configuration gives its bounds (CRUN-2). An
        // integration test's `run` gives its mode.
        let configured_run = plan.bounds.configured();
        let mut bounds = if configured_run {
            let inherited = plan.bounds.inherited.map(|local| scope.local(local));
            self.run_bounds(scope, &plan.bounds, inherited, plan.at)
        } else {
            "{}".to_string()
        };
        if plan.sequenced && configured_run {
            let name = names::temporary("bounds", self.temporary());
            steps.push_str(&format!("{indent}const auto {name} = {bounds};\n"));
            bounds = name;
        }
        // Each input of the entry, by its place in the plan's `given`.
        let mut given: Vec<(usize, String)> = Vec::new();
        // What an input needs run before it is run in the entry before it,
        // not ahead of the statement: the preludes from here on.
        let outer = scope.before.len();
        let mut context = Context::new(
            Kind::Entry,
            scope.body.locals.len(),
            scope.local_names.clone(),
        );
        for (index, input) in plan.given.iter().enumerate() {
            match input {
                // CEVAL-1: "core's `replay` wired to each temporal input of
                // the target", each given its literal or recorded trace
                // (CEVAL-2). The runtime's replay applies the selected
                // whole or delta cell at its timestamp (CEVAL-3, TST-9).
                Given::Replayed(replayed) => {
                    let replay = match &replayed.replay {
                        Ok(replay) => self.core_wiring(*replay),
                        Err(error) => {
                            self.unwritten_wire(error);
                            return "0".to_string();
                        }
                    };
                    let Some(schema) = self.temporal_schema(&replayed.ty, replayed.at) else {
                        return "0".to_string();
                    };
                    let mut trace = String::new();
                    self.in_context(&mut context, |emitter| {
                        trace = match &replayed.trace {
                            Trace::Cells(cells) => {
                                emitter.trace_cells(scope, cells, replayed.at, &replayed.ty)
                            }
                            Trace::Value(value) => emitter.held_operand(scope, value),
                            _ => emitter.missing(replayed.at, "this trace"),
                        };
                    });
                    if plan.sequenced {
                        let name = names::temporary("trace", self.temporary());
                        inputs.push_str(&preludes(scope, outer, &indent));
                        inputs.push_str(&format!("{indent}const auto {name} = {trace};\n"));
                        trace = name;
                    }
                    let port = names::temporary("input", self.temporary());
                    ports.push_str(&preludes(scope, outer, &indent));
                    ports.push_str(&format!(
                        "{indent}const ::hgraph::Port<{schema}> {port} = {replay}({WIRING}, {library}::replay_items({trace}, start_));\n"
                    ));
                    given.push((index, port));
                }
                // EXPR-2: a `const` argument, or a default held after the
                // arguments written, as its HGL type, so that a later part
                // does not change it through a proxy
                // (`graphs::temporal_call`).
                Given::Held { value, ty, .. } => {
                    let written = match value {
                        Operand::Default { value, .. } => {
                            let Some(written) = self.write_default(&DefaultValue::Declared(value))
                            else {
                                return "0".to_string();
                            };
                            written
                        }
                        _ => {
                            let mut written = String::new();
                            self.in_context(&mut context, |emitter| {
                                written = emitter.held_operand(scope, value);
                            });
                            written
                        }
                    };
                    let name = names::temporary("argument", self.temporary());
                    let Some(ty) = self.written_type(ty, held_at(value, plan.at)) else {
                        return "0".to_string();
                    };
                    inputs.push_str(&preludes(scope, outer, &indent));
                    inputs.push_str(&format!("{indent}const {ty} {name} = {written};\n"));
                    given.push((index, name));
                }
                _ => return self.missing(plan.at, "an input of this eval"),
            }
        }
        text.push_str(&inputs);
        text.push_str(&ports);
        // The call: a temporal target wired over the inputs, or, TST-5, "A
        // selected value helper uses ordinary lifting": a lifted node, given
        // the replays as its inputs, which is written ahead of the test.
        let held = HeldInputs {
            given: &given,
            defaults: &[],
            references: &[],
            sink: plan.record.is_none(),
        };
        let mut target = String::new();
        self.with_sites(bound.map(|bound| &bound.entry), |emitter| {
            emitter.with_statement_prelude(scope, 2, &mut text, |emitter, scope, _| {
                emitter.in_context(&mut context, |emitter| {
                    target = emitter.print_run(scope, plan.call.clone(), held);
                });
            });
        });
        let closing: String = served
            .closing
            .iter()
            .map(|line| indented(line, &indent))
            .collect();
        // A node written already, where the eval is written again, is
        // not written twice.
        for node in context.lifted {
            if !self.ahead.contains(&node) {
                self.ahead.push(node);
            }
        }
        // CRUN-3, CRUN-4, CRUN-5: the run supplies the microstep and
        // chooses its simulation or real-time scheduling clock.
        let configured = match (configured_run, plan.mode) {
            (_, Mode::RealTime) => format!(", {bounds}, {library}::Mode::real_time"),
            (true, _) => format!(", {bounds}"),
            (false, _) => String::new(),
        };
        // CEVAL-1: "and the target's result as the entry's", recorded by
        // core's `record` under the run's key (CRUN-8). The recording
        // is retained by the fresh run created for this eval (CEVAL-4,
        // CEVAL-5).
        let run = match &plan.record {
            None => {
                text.push_str(&format!("{indent}{target};\n{closing}{INDENT}}}"));
                format!("{library}::run({text}{configured})")
            }
            Some(record) => {
                let result = &record.ty;
                let record_with = match &record.record {
                    Ok(record) => self.core_wiring(*record),
                    Err(error) => {
                        self.unwritten_wire(error);
                        return "0".to_string();
                    }
                };
                let Some((written, types)) = self.trace_types(result, plan.call_at) else {
                    return "0".to_string();
                };
                // TST-5: "one written as a T [is compared] with the value
                // the result holds once its cycle has published". Where the
                // plan says so, a node of the entry's own keeps that value
                // at each publication (`hglrt::testing::hold`): the result
                // read whole as its form reads it, or none where that read
                // fails. A result whose form no family writes is reported
                // where the target is written.
                if record.whole
                    && let Some(schema) = self.temporal_schema_of(result)
                {
                    let read = self.temporal_read(result, "result_", plan.call_at);
                    let holder = names::temporary("held", self.temporary());
                    let port = names::temporary("result", self.temporary());
                    let inner = INDENT.repeat(3);
                    let body = INDENT.repeat(4);
                    text.push_str(&format!(
                        "{indent}struct {holder}\n{indent}{{\n\
                         {inner}static void eval(::hgraph::In<\"result\", {schema}> result_, ::hgraph::DateTime now_)\n{inner}{{\n\
                         {body}if (!::{runtime}::fn_modified(result_))\n{body}{{\n{body}{INDENT}return;\n{body}}}\n\
                         {body}::std::optional<{written}> whole_;\n\
                         {body}try\n{body}{{\n{body}{INDENT}whole_.emplace({read});\n{body}}}\n\
                         {body}catch (const ::{runtime}::Failure&)\n{body}{{\n{body}}}\n\
                         {body}{library}::hold<{written}>(now_, ::std::move(whole_));\n\
                         {inner}}}\n{indent}}};\n\
                         {indent}const auto {port} = {target};\n\
                         {indent}::hgraph::wire<{holder}>({WIRING}, {port});\n",
                        runtime = crate::runtime::NAMESPACE,
                    ));
                    target = port;
                }
                text.push_str(&format!(
                    "{indent}{record_with}({WIRING}, {target}, ::hgraph::Str{{{library}::run_output}});\n{closing}{INDENT}}}"
                ));
                format!("{library}::evaluate<{types}>({text}{configured})")
            }
        };
        if steps.is_empty() {
            run
        } else {
            format!("[&]() {{\n{steps}{indent}return {run};\n{INDENT}}}()")
        }
    }

    /// The value of an input a run's plan holds: an argument's
    /// expression, or a trace read as it is.
    fn held_operand(&mut self, scope: &mut Scope, value: &Operand) -> String {
        match value {
            Operand::Value { value, .. } => self.expression(scope, &value.value),
            Operand::Default { value, .. } => self
                .write_default(&DefaultValue::Declared(value))
                .unwrap_or_else(|| "0".to_string()),
            _ => "0".to_string(),
        }
    }

    /// The wiring function of `call`, an instance of core's `replay` or
    /// `record` (CEVAL-1), which the piece then reaches.
    pub(super) fn core_wiring(&mut self, call: CoreCall) -> String {
        let program = self.program;
        let (module, declaration) = call.declaration;
        let suffix = self
            .instances
            .at(call.instance)
            .map(|instance| instance.suffix.clone());
        self.piece
            .reach
            .uses
            .insert((module, declaration, suffix.clone()));
        Placed::of(program, module, declaration, suffix.as_deref())
            .wiring_qualified(program, module)
    }

    /// The held type for `hold` and the template arguments of the trace
    /// (TST-5, TST-16).
    pub(super) fn trace_types(&mut self, ty: &Type, at: Location) -> Option<(String, String)> {
        let held = self.payload_type(ty, at)?;
        let types = self.held_and_delta(ty, held.clone(), at)?;
        Some((held, types))
    }

    /// The template arguments of a trace of `ty`, and of each of its cells
    /// (TST-5, TST-16): `held`, and, after it, core's exact delta type
    /// where that is no delta of `held`. A dictionary, a list or a tuple
    /// holds a window as a list but records its arrival (TYPE-11,
    /// TYPE-16), at any depth.
    pub(super) fn held_and_delta(
        &mut self,
        ty: &Type,
        held: String,
        at: Location,
    ) -> Option<String> {
        let composite = matches!(
            ty,
            Type::Dict { .. } | Type::List { .. } | Type::Tuple(_) | Type::Named { .. }
        );
        if composite && super::composites::changes_whole(ty) {
            let delta = self.written_type(&Type::delta(ty.clone()), at)?;
            Some(format!("{held}, {delta}"))
        } else {
            Some(held)
        }
    }

    /// The trace of `cells`, written at `at`, of `ty`.
    fn trace_cells(
        &mut self,
        scope: &mut Scope,
        cells: &[Cell],
        at: Location,
        ty: &Type,
    ) -> String {
        let library = names::testing("");
        let library = library.trim_end_matches("::");
        let Some((_, written)) = self.trace_types(ty, at) else {
            return "0".to_string();
        };
        // TST-6: a dense trace; TST-7: a timed one, each cell with its key.
        if TraceKind::of_cells(cells) == TraceKind::Dense {
            let mut written_cells = Vec::new();
            for Cell {
                value: cell,
                publication,
                ..
            } in cells
            {
                written_cells.push(match cell {
                    Some(cell) => self.trace_cell(scope, ty, cell, *publication),
                    None => "::std::nullopt".to_string(),
                });
            }
            return format!(
                "{library}::Dense<{written}>{{{}}}",
                written_cells.join(", ")
            );
        }
        let mut entries = Vec::new();
        for cell in cells {
            let (Some(time), Some(published)) = (&cell.time, &cell.value) else {
                return self.missing(at, "this timed trace");
            };
            let key = self.expression(scope, time);
            let published = self.trace_cell(scope, ty, published, cell.publication);
            entries.push(format!("{{{library}::TraceKey{{{key}}}, {published}}}"));
        }
        format!("{library}::Timed<{written}>{{{{{}}}}}", entries.join(", "))
    }

    /// A trace in a comparison or binding (TST-4, TST-16).
    fn compared(&mut self, scope: &mut Scope, side: &Side, statement: &Stmt) -> String {
        match side {
            Side::Eval(at) => self.eval(scope, *at, Node::Statement(statement)),
            Side::Cells { at, ty, cells } => self.trace_cells(scope, cells, *at, ty),
            Side::Local(local) => {
                scope.read = true;
                scope.local(*local)
            }
        }
    }
}

/// Where the value `value` a plan holds is written; `otherwise` where
/// it names no place.
fn held_at(value: &Operand, otherwise: Location) -> Location {
    match value {
        Operand::Value { value, .. } => value.value.at,
        Operand::Default { value, .. } => value.value.at,
        _ => otherwise,
    }
}

/// The lines `scope` was given to run first since it held `outer` of
/// them, taken from it, each at `indent`: what a run's input needs, run
/// in the entry before the input (RUN-4).
fn preludes(scope: &mut Scope, outer: usize, indent: &str) -> String {
    let at = outer.min(scope.before.len());
    scope
        .before
        .drain(at..)
        .flat_map(|before| {
            before
                .lines()
                .map(|line| format!("{indent}{line}\n"))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The lines of `text`, each at `indent`.
pub(super) fn indented(text: &str, indent: &str) -> String {
    text.lines()
        .map(|line| format!("{indent}{line}\n"))
        .collect()
}

/// The tests' family: evals, traces, and their comparison.
pub(super) struct Tests;

impl Family for Tests {
    fn expression(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        value: &Expr,
    ) -> Option<String> {
        match &value.kind {
            ExprKind::Eval { .. } => {
                scope.acted = true;
                Some(emitter.eval(scope, value.at, Node::Expression(value)))
            }
            // TST-4: "Harness comparison is intrinsic", the left trace
            // first (EXPR-2).
            ExprKind::TraceCompare {
                left,
                right,
                negated,
            } => {
                scope.acted = true;
                let left = emitter.expression(scope, left);
                let right = emitter.expression(scope, right);
                let held_left = names::temporary("left", emitter.temporary());
                let held_right = names::temporary("right", emitter.temporary());
                let not = if *negated { "!" } else { "" };
                Some(format!(
                    "[&]() -> bool {{ const auto {held_left} = {left}; const auto {held_right} = {right}; return {not}{}({held_left}, {held_right}); }}()",
                    names::testing("same")
                ))
            }
            ExprKind::Trace(cells) => match trace_payload(&value.ty) {
                Some(ty) => Some(emitter.trace_cells(scope, cells, value.at, &ty)),
                None => Some(emitter.missing(value.at, "this trace")),
            },
            // TST-16: "A trace given to a `const fn` is an ordinary value
            // there ... a `list<tuple<datetime, delta<T>>>`, one tuple for
            // each publication, in time order".
            ExprKind::Publications(trace) => {
                scope.acted = true;
                let trace = emitter.expression(scope, trace);
                Some(format!("{}({trace})", names::testing("publications")))
            }
            _ => None,
        }
    }

    // TST-3: the statement writer reaches even a nested test statement
    // by its place. TST-4: a failed comparison reports the first mismatch.
    fn statement(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        statement: &Stmt,
        depth: usize,
        text: &mut String,
    ) -> bool {
        if !scope.testing {
            return false;
        }
        let runs = emitter.runs;
        let Some(plan) = emitter
            .test
            .and_then(|test| runs.test(emitter.module, test))
        else {
            return false;
        };
        let locals = &scope.body.locals;
        let Some(action) = plan.statement_for(statement, locals) else {
            return false;
        };
        let indent = INDENT.repeat(depth);
        // UNIT-12: the synthetic declaration only provides storage. If
        // lowering has no trace to store, let the initializer in the case
        // report its own refusal (TST-14), even through an alias.
        if let Stmt::Declare { local, value: None } = statement
            && matches!(locals[*local].ty, Type::Trace { .. })
        {
            if let Some(origin) = plan.trace_origin(*local, locals)
                && let Some((_, types)) = emitter.trace_types(origin.ty, origin.at)
            {
                let storage = names::testing(match origin.kind {
                    TraceKind::Recording => "Recording",
                    TraceKind::Dense => "Dense",
                    TraceKind::Timed => "Timed",
                });
                let name = scope.local(*local);
                text.push_str(&format!(
                    "{indent}[[maybe_unused]] {storage}<{types}> {name}{{}};\n"
                ));
            }
            return true;
        }
        let (left, right, negated) = match action {
            TestStatement::Bare => {
                scope.acted = true;
                let run = emitter.eval(
                    scope,
                    statement_at(statement, locals),
                    Node::Statement(statement),
                );
                text.push_str(&format!("{indent}static_cast<void>({run});\n"));
                return true;
            }
            // TST-16: keep the recording or cells as the test host has them.
            TestStatement::Let { local, value } => {
                // statements.rs writes the assignment inside a switch case.
                if !matches!(statement, Stmt::Declare { value: Some(_), .. }) {
                    return false;
                }
                let name = scope.local(*local);
                scope.acted = matches!(value, Side::Eval(_));
                let written = emitter.compared(scope, value, statement);
                text.push_str(&format!(
                    "{indent}[[maybe_unused]] const auto {name} = {written};\n"
                ));
                return true;
            }
            TestStatement::Compare {
                left,
                right,
                negated,
            } => (left, right, negated),
            // TST-10: statements.rs writes the block and its ordinary value code.
            TestStatement::Raises { .. } | TestStatement::Other(_) => return false,
        };
        let inner = INDENT.repeat(depth + 1);
        let left = emitter.compared(scope, left, statement);
        let right = emitter.compared(scope, right, statement);
        let held_left = names::temporary("left", emitter.temporary());
        let held_right = names::temporary("right", emitter.temporary());
        let expect = if *negated {
            names::testing("expect_different")
        } else {
            names::testing("expect_same")
        };
        text.push_str(&format!(
            "{indent}[&] {{\n{inner}const auto {held_left} = {left};\n{inner}const auto {held_right} = {right};\n{inner}{expect}({held_left}, {held_right});\n{indent}}}();\n"
        ));
        true
    }
}

#[cfg(test)]
mod regression {
    //! Check the C++ at the point where the value writer hands a
    //! transformed statement back to the test writer.
    use hgl_analyser::{CORE_FILES, ParsedFile, analyse};
    use hgl_diagnostics::{Diagnostics, render};
    use hgl_lexer::{lex, literal};
    use hgl_parser::{Entry, Limits, parse};
    use hgl_source::SourceMap;

    fn emitted(test: &str) -> (crate::Output, Diagnostics, SourceMap) {
        let source = format!("module m\nfn pass(x: i64) -> i64 => x\n{test}\n");
        let mut sources = SourceMap::new();
        let mut diagnostics = Diagnostics::new();
        let parsed: Vec<_> = [("m.hgl", source.as_str())]
            .into_iter()
            .chain(CORE_FILES)
            .map(|(name, text)| {
                let id = sources.add(name, text).unwrap();
                let tokens = lex(&sources, id, &mut diagnostics);
                literal::validate_literals(&sources, id, &tokens, &mut diagnostics);
                let tree = parse(
                    &sources,
                    id,
                    &tokens,
                    Entry::SourceFile,
                    Limits::default(),
                    &mut diagnostics,
                );
                let mut file = ParsedFile::new(id, &tree).with_source(sources.file(id).clone());
                file.compiler_supplied = name != "m.hgl";
                file
            })
            .collect();
        let program = analyse(&parsed, &mut diagnostics);
        let lowered = hgl_lower::lower(
            &program,
            crate::CALLABLE_LIMITS,
            crate::RETURNING_PASSES,
            &mut diagnostics,
        );
        assert!(
            !diagnostics.has_errors(),
            "{}",
            render::to_string(&sources, &diagnostics)
        );
        let output =
            crate::transpile_for(&lowered, &crate::runtime::provides, None, &mut diagnostics);
        (output, diagnostics, sources)
    }

    fn written(test: &str) -> String {
        let (output, diagnostics, sources) = emitted(test);
        assert!(
            !diagnostics.has_errors(),
            "{}",
            render::to_string(&sources, &diagnostics)
        );
        output
            .files
            .into_iter()
            .find(|file| file.path == "modules/mod-m.cpp")
            .unwrap()
            .text
    }

    /// CTRL-12, TYPE-18, TST-4, TST-16: both the replay and the expected
    /// cells, as well as the trace bindings, belong to the current field.
    #[test]
    fn field_passes_use_their_own_traces() {
        let cpp = written(
            "struct Pair {
    a: i64
    b: i64
}
test fields {
    let pair = Pair(a: 1, b: 2)
    for name, val in pair {
        let seen = eval pass([val])
        let copy = seen
        assert copy == [val]
    }
}",
        );
        let (_, fields) = cpp.split_once("void fields_hgl()").unwrap();
        let (first, second) = fields.split_once("name_hgl_l6_").unwrap();
        for (pass, value, seen, copy) in [(first, 3, 4, 5), (second, 7, 8, 9)] {
            assert_eq!(
                pass.matches(&format!("{{val_hgl_l{value}_}}")).count(),
                2,
                "{pass}"
            );
            assert!(
                pass.contains(&format!("const auto seen_hgl_l{seen}_ = ")),
                "{pass}"
            );
            assert!(
                pass.contains(&format!("copy_hgl_l{copy}_ = seen_hgl_l{seen}_;")),
                "{pass}"
            );
            assert!(pass.contains(&format!(" = copy_hgl_l{copy}_;")), "{pass}");
        }
    }

    /// UNIT-12, TST-3: only storage precedes the switch. Its case
    /// evaluates the trace exactly once, after the argument is bound.
    #[test]
    fn hoisted_trace_runs_only_in_its_case() {
        let cpp = written(
            "test switched {
    switch true {
        default:
            let n = 1
            let seen = eval pass([n])
            let saved = seen
    }
    assert saved == seen
}",
        );
        let (before, case) = cpp.split_once("n_hgl = 1;").unwrap();
        assert!(
            before.contains("Recording<::hgraph::Int> seen_hgl{};"),
            "{before}"
        );
        assert!(
            before.contains("Recording<::hgraph::Int> saved_hgl{};"),
            "{before}"
        );
        assert!(case.contains("saved_hgl = seen_hgl;"), "{case}");
        assert_eq!(cpp.matches("::testing::evaluate<").count(), 1);
        assert!(
            case.contains("seen_hgl = ::hglrt::testing::evaluate<"),
            "{case}"
        );
        assert!(case.contains("::testing::expect_same("));
    }

    /// UNIT-12, TST-14: for both an unsupported recording type and an
    /// ordinary value expression, only the initializer blocks the test.
    /// Neither hoisted declaration should add a diagnostic.
    #[test]
    fn hoisted_traces_are_refused_once_at_the_origin() {
        for initializer in [
            "eval maker([1])",
            "if true { eval pass([1]) } else { eval pass([2]) }",
        ] {
            let (output, diagnostics, sources) = emitted(&format!(
                "fn maker(x: i64) -> rolling_window<i64?, 3> {{ when {{ return x }} }}
test switched {{
    switch true {{
        default:
            let seen = {initializer}
            let saved = seen
    }}
    assert saved == seen
}}"
            ));
            let blocked = output.tests[0].blocked.as_ref().unwrap();
            let at = blocked.primary;
            let file = sources.file(at.file);
            assert_eq!(file.slice(at.span), initializer, "{diagnostics:?}");
            // The target can also refuse the window in maker's declaration.
            let start = file.text().find("test switched").unwrap();
            let in_test: Vec<_> = diagnostics
                .as_slice()
                .iter()
                .filter(|d| d.primary.file == at.file && d.primary.span.start as usize >= start)
                .collect();
            assert_eq!(in_test, [blocked], "{diagnostics:?}");
        }
    }

    /// CTRL-10, TST-4, TST-16: a block with just a tail preserves the
    /// trace binding and the harness's first-mismatch report.
    #[test]
    fn empty_blocks_preserve_trace_bindings_and_comparisons() {
        let cpp = written(
            "test wrapped {
    let seen = { eval pass([1]) }
    let saved = { seen }
    assert { saved } == eval pass([1])
}",
        );
        assert!(cpp.contains("const auto saved_hgl = seen_hgl;"));
        assert!(cpp.contains("::testing::expect_same("));
    }
}
