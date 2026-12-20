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

use hgl_analyser::hir::{Cell, Expr, ExprKind, Stmt};
use hgl_analyser::{Argument as GenericArgument, Type};
use hgl_diagnostics::Location;
use hgl_lower::calls::DefaultValue;
use hgl_lower::instances::{core_function, trace_payload};
use hgl_lower::runs::{CoreCall, Given, Mode, Trace};
use hgl_lower::wire::Operand;

use super::Emitter;
use super::forms::Family;
use super::graphs::{HeldInputs, WIRING};
use super::names;
use super::nodes::{Context, Kind, Placed};
use super::statements::{Scope, statement_at};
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

    /// `value`, an `eval target(...)` (TST-5, TST-8; core's CEVAL-1): a
    /// run of the entry made for it, and the trace it recorded, as
    /// lowering's plan of it says (`hgl_lower::runs`).
    fn eval(&mut self, scope: &mut Scope, value: &Expr) -> String {
        let ExprKind::Eval { call, .. } = &value.kind else {
            return self.missing(value.at, "an eval");
        };
        let runs = self.runs;
        let Some(plan) = self
            .test
            .and_then(|test| runs.eval(self.module, test, value.at))
        else {
            return self.missing(call.at, "an eval of this");
        };
        let plan = match plan {
            Ok(plan) => plan,
            Err(error) => return self.unwritten_wire(error),
        };
        let library = names::testing("");
        let library = library.trim_end_matches("::");
        // EXPR-13: the configuration, written before the call (RUN-6),
        // and then the call's inputs in evaluation order (EXPR-2). Where
        // the plan is sequenced each is held first, in that order, before
        // the run that reads them.
        let mut steps = String::new();
        let mut text = format!(
            "[&](::hgraph::Wiring& {WIRING}, [[maybe_unused]] ::hgraph::DateTime start_) {{\n"
        );
        let indent = INDENT.repeat(2);
        // RUN-6: the run's configuration gives its bounds (CRUN-2). An
        // integration test's `run` gives its mode.
        let configured_run = plan.bounds.configured();
        let mut bounds = if configured_run {
            self.run_bounds(scope, &plan.bounds, plan.at)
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
                        steps.push_str(&format!("{indent}const auto {name} = {trace};\n"));
                        trace = name;
                    }
                    let port = names::temporary("input", self.temporary());
                    text.push_str(&format!(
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
                    steps.push_str(&format!("{indent}const {ty} {name} = {written};\n"));
                    given.push((index, name));
                }
                _ => return self.missing(plan.at, "an input of this eval"),
            }
        }
        // The call: a temporal target wired over the inputs, or, TST-5, "A
        // selected value helper uses ordinary lifting": a lifted node, given
        // the replays as its inputs, which is written ahead of the test.
        let held = HeldInputs {
            given: &given,
            defaults: &[],
            sink: plan.record.is_none(),
        };
        let mut target = String::new();
        self.with_statement_prelude(scope, 2, &mut text, |emitter, scope, _| {
            emitter.in_context(&mut context, |emitter| {
                target = emitter.print_run(scope, plan.call.clone(), held);
            });
        });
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
                text.push_str(&format!("{indent}{target};\n{INDENT}}}"));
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
                let Some((written, types)) = self.trace_types(result, call.at) else {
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
                    let read = self.temporal_read(result, "result_", call.at);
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
                    "{indent}{record_with}({WIRING}, {target}, ::hgraph::Str{{{library}::run_output}});\n{INDENT}}}"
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
            Operand::Value { value, .. } => self.expression(scope, value),
            Operand::Default { value, .. } => self
                .write_default(&DefaultValue::Declared(value))
                .unwrap_or_else(|| "0".to_string()),
            _ => "0".to_string(),
        }
    }

    /// The wiring function of `call`, an instance of core's `replay` or
    /// `record` (CEVAL-1), which the piece then reaches.
    fn core_wiring(&mut self, call: CoreCall) -> String {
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

    /// The wiring function of the instance of core's temporal function
    /// `name`, `replay` or `record`, for `ty` (CEVAL-1), which the piece
    /// then reaches. `None` where there is none, which is reported at
    /// `at`.
    pub(super) fn core_instance(
        &mut self,
        name: &str,
        ty: &Type,
        at: hgl_diagnostics::Location,
    ) -> Option<String> {
        let program = self.program;
        let Some((module, declaration)) = core_function(program, name) else {
            self.unsupported(at, &format!("an eval with no core `{name}`"));
            return None;
        };
        let instances = self.instances;
        let Some(instance) = instances.find(
            program,
            (module, declaration),
            &[GenericArgument::Type(ty.clone())],
        ) else {
            self.unsupported(at, &format!("core's `{name}` of `{ty}`"));
            return None;
        };
        self.piece
            .reach
            .uses
            .insert((module, declaration, Some(instance.suffix.clone())));
        Some(
            Placed::of(program, module, declaration, Some(&instance.suffix))
                .wiring_qualified(program, module),
        )
    }

    /// The held type for `hold` and the template arguments of the trace
    /// (TST-5, TST-16). A dictionary holds a window as a list but records
    /// its arrival (TYPE-11, TYPE-16), so name core's exact delta type.
    fn trace_types(&mut self, ty: &Type, at: Location) -> Option<(String, String)> {
        let held = self.trace_payload_type(ty, at)?;
        let types = if matches!(ty, Type::Dict { .. }) && super::composites::changes_whole(ty) {
            let delta = self.written_type(&Type::delta(ty.clone()), at)?;
            format!("{held}, {delta}")
        } else {
            held.clone()
        };
        Some((held, types))
    }

    /// `value`, a trace written out (TST-5 to TST-7), of `ty`: dense, or
    /// timed, each cell as `ty`'s family writes it.
    fn trace(&mut self, scope: &mut Scope, value: &Expr, ty: &Type) -> String {
        let ExprKind::Trace(cells) = &value.kind else {
            return self.missing(value.at, "this trace");
        };
        self.trace_cells(scope, cells, value.at, ty)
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
        if cells.iter().all(|cell| cell.time.is_none()) {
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

    /// One side of a comparison of traces (TST-4): an eval, or a trace
    /// written out, of its own type.
    fn compared(&mut self, scope: &mut Scope, side: &Expr) -> String {
        match &side.kind {
            ExprKind::Eval { .. } => self.eval(scope, side),
            ExprKind::Trace(_) => match trace_payload(&side.ty) {
                Some(ty) => self.trace(scope, side, &ty),
                None => self.missing(side.at, "this trace"),
            },
            // A `let` that holds a trace, read as it is.
            _ if side.local_read().is_some() => self.expression(scope, side),
            _ => self.missing(side.at, "a comparison of this trace"),
        }
    }
}

/// Where the value `value` a plan holds is written; `otherwise` where
/// it names no place.
fn held_at(value: &Operand, otherwise: Location) -> Location {
    match value {
        Operand::Value { value, .. } => value.at,
        Operand::Default { value, .. } => value.value.at,
        _ => otherwise,
    }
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
                Some(emitter.eval(scope, value))
            }
            // TST-4: "Harness comparison is intrinsic", the left trace
            // first (EXPR-2).
            ExprKind::TraceCompare {
                left,
                right,
                negated,
            } => {
                scope.acted = true;
                let left = emitter.compared(scope, left);
                let right = emitter.compared(scope, right);
                let held_left = names::temporary("left", emitter.temporary());
                let held_right = names::temporary("right", emitter.temporary());
                let not = if *negated { "!" } else { "" };
                Some(format!(
                    "[&]() -> bool {{ const auto {held_left} = {left}; const auto {held_right} = {right}; return {not}{}({held_left}, {held_right}); }}()",
                    names::testing("same")
                ))
            }
            ExprKind::Trace(_) => match trace_payload(&value.ty) {
                Some(ty) => Some(emitter.trace(scope, value, &ty)),
                None => Some(emitter.missing(value.at, "this trace")),
            },
            // TST-16: "A trace given to a `const fn` is an ordinary value
            // there ... a `list<tuple<datetime, delta<T>>>`, one tuple for
            // each publication, in time order".
            ExprKind::Publications(trace) => {
                scope.acted = true;
                let trace = emitter.compared(scope, trace);
                Some(format!("{}({trace})", names::testing("publications")))
            }
            _ => None,
        }
    }

    // TST-4: an assertion that two traces are the same says where they
    // first differ.
    fn statement(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        statement: &Stmt,
        depth: usize,
        text: &mut String,
    ) -> bool {
        // TST-16: a `let` of a trace, an eval's or one written out, holds
        // it as the test host has it: a recording, or a trace of cells.
        if let Stmt::Declare {
            local,
            value: Some(value),
        } = statement
            && let Some(declared) = scope.body.locals.get(*local)
            && matches!(declared.ty, Type::Trace { .. })
        {
            let name = scope.local(*local);
            let written = emitter.expression(scope, value);
            text.push_str(&format!(
                "{}[[maybe_unused]] const auto {name} = {written};\n",
                INDENT.repeat(depth)
            ));
            return true;
        }
        let Stmt::Assert {
            condition:
                Expr {
                    kind:
                        ExprKind::TraceCompare {
                            left,
                            right,
                            negated,
                        },
                    ..
                },
            ..
        } = statement
        else {
            return false;
        };
        if !scope.testing {
            return false;
        }
        let indent = INDENT.repeat(depth);
        let inner = INDENT.repeat(depth + 1);
        let left = emitter.compared(scope, left);
        let right = emitter.compared(scope, right);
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
