//! Writes a named test (TST-1 to TST-4) as a C++ function of the
//! module's test namespace, which the module's entry unit runs when its
//! command line names it, and the evals and traces in it. Part of the
//! transpiler, the last stage; a family of the dispatch point (`forms`)
//! for an eval, a trace and their comparison.
//!
//! Each statement of the test is told to the runtime library's test
//! host before it runs, `::hglrt::testing::statement()`, which takes the
//! line it is called on. Ordinary builds record a generated line. Debugger
//! builds give the marker and the statement the same HGL line. The test plan
//! supplies the order and the assertions (TST-3, TST-4, TST-10).
//! Ordinary value statements use `statements`. `assert condition` is
//! `::hglrt::testing::check(condition)` (TST-4), and `assert
//! raises("code") { ... }` is `::hglrt::testing::raises("code", ...)`
//! of the block (TST-10).
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `eval target(value: [1, _, 3])` (TST-5, CEVAL-1) | `::hglrt::testing::evaluate<T>(entry)`: the entry wires core's `replay` of each trace written to the input it is given, the target, and core's `record` of its result under `"run.output"`, and, for a result whose delta is no T, a node `held_00_` that keeps the result read whole at each publication (`::hglrt::testing::hold`); `run target(...)` in an integration test runs in real time (TST-17); an eval of a target with no result is `::hglrt::testing::run(entry)` (TST-8) |
//! | `[7, _, 9]`, `[0s: 7, 2s: 9]` (TST-6, TST-7) | `::hglrt::testing::Dense<T>{7, std::nullopt, 9}`, `::hglrt::testing::Timed<T>{...}`, each cell as its type's family writes it |
//! | `assert left == right` of two traces (TST-4) | `::hglrt::testing::expect_same(left, right)`, the left one evaluated first; `!=` is `expect_different`; either as a value is `::hglrt::testing::same`. With `{abs: a, rel: r}`, evaluated between the two (EXPR-13), each has `::hglrt::testing::tolerance(a, r)` as well |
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
use hgl_analyser::hir::{Cell, ConfigEntry, Expr, ExprKind, Node, Publication, Stmt, Value};
use hgl_diagnostics::Location;
use hgl_lower::calls::DefaultValue;
use hgl_lower::instances::trace_payload;
use hgl_lower::runs::{CoreCall, Given, Mode, Side, TestStatement, Tolerance, Trace, TraceKind};
use hgl_lower::wire::Operand;

use super::Emitter;
use super::forms::Family;
use super::graphs::{HeldInputs, WIRING};
use super::names;
use super::nodes::{Context, Kind, Placed};
use super::reasons;
use super::statements::Scope;
use super::values::INDENT;

impl Emitter<'_> {
    /// Writes named test `index` of the module.
    pub(super) fn test(&mut self, index: usize) {
        self.test = Some(index);
        let declared = &self.program.modules[self.module];
        let test = &declared.tests[index];
        let (Some(Some(body)), Some(plan)) = (
            declared.test_bodies.get(index),
            self.runs.test(self.module, index),
        ) else {
            self.refuse(test.at, &reasons::TEST_BLOCK);
            return;
        };
        let mut scope = Scope::test(body, &plan.copies);
        let mut text = format!("void {}()\n{{\n", names::test_identifier(test, index));
        text = self.debug_stamp(test.at, text);
        for (at, statement) in plan.body(body) {
            // ERR-1: preserve the source statement of a runtime failure.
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
            self.statement_at(&mut scope, at, statement, 1, &mut text);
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
            return self.missing_reason(at, &reasons::EVAL_CALL);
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
                            _ => emitter.missing_reason(replayed.at, &reasons::UNPLANNED_TRACE),
                        };
                    });
                    if plan.sequenced {
                        let name = names::temporary("trace", self.temporary());
                        inputs.push_str(&preludes(scope, outer, &indent));
                        inputs.push_str(&format!("{indent}const auto {name} = {trace};\n"));
                        trace = name;
                    }
                    let operation = if replayed.nullable_widening {
                        let Some(delta) =
                            self.written_type(&Type::delta(replayed.ty.clone()), replayed.at)
                        else {
                            return "0".to_string();
                        };
                        format!("replay_items_as<{delta}>")
                    } else {
                        "replay_items".to_string()
                    };
                    let port = names::temporary("input", self.temporary());
                    ports.push_str(&preludes(scope, outer, &indent));
                    ports.push_str(&format!(
                        "{indent}const ::hgraph::Port<{schema}> {port} = {replay}({WIRING}, {library}::{operation}({trace}, start_));\n"
                    ));
                    given.push((index, port));
                }
                // EXPR-2: a `const` argument, or a default held after the
                // arguments written, as its HGL type, so that a later part
                // does not change it through a proxy
                // (`graphs::temporal_call`).
                Given::Held {
                    value,
                    ty,
                    constant,
                    ..
                } => {
                    let mut written = match value {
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
                    if *constant {
                        let Some(argument) = self.constant_operand(value, written) else {
                            return "0".to_string();
                        };
                        written = argument;
                    }
                    let name = names::temporary("argument", self.temporary());
                    let Some(ty) = self.written_type(ty, held_at(value, plan.at)) else {
                        return "0".to_string();
                    };
                    inputs.push_str(&preludes(scope, outer, &indent));
                    inputs.push_str(&format!("{indent}const {ty} {name} = {written};\n"));
                    given.push((index, name));
                }
                _ => return self.missing_reason(plan.at, &reasons::EVAL_INPUT),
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
                         {body}const auto before_ = ::{runtime}::failures_raised();\n\
                         {body}try\n{body}{{\n{body}{INDENT}whole_.emplace({read});\n{body}}}\n\
                         {body}catch (const ::{runtime}::Failure&)\n{body}{{\n{body}{INDENT}::{runtime}::discard_handled_failure(before_);\n{body}}}\n\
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
        ) || matches!(ty, Type::Nullable(inner) if hgl_lower::types::has_members(inner));
        if composite && super::composites::changes_whole(ty) {
            let delta = self.written_type(&Type::delta(ty.clone()), at)?;
            Some(format!("{held}, {delta}"))
        } else {
            Some(held)
        }
    }

    /// Recover the result type for an expectation of a recorded delta.
    /// TST-5 and TYPE-16: the publication type alone cannot distinguish
    /// a trace of a collection from a trace whose value is its delta.
    fn expected_delta(&self, scope: &Scope<'_>, opposite: &Side, source: Node<'_>) -> Option<Type> {
        let plan = self.runs.test(self.module, self.test?)?;
        let ty = match opposite {
            Side::Eval(at) => {
                let run = plan.eval_in(*at, source)?.as_ref().ok()?;
                &run.record.as_ref()?.ty
            }
            Side::Local(local) => {
                let origins = plan.local_origins(*local, &scope.body.locals);
                return common_delta(&origins);
            }
            Side::Cells { .. } => return None,
        };
        matches!(ty, Type::Delta(_)).then(|| ty.clone())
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
                    Some(cell) => self.expected_cell(scope, ty, cell, *publication),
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
                return self.missing_reason(at, &reasons::TIMED_TRACE);
            };
            let key = self.expression(scope, time);
            let published = self.expected_cell(scope, ty, published, cell.publication);
            entries.push(format!("{{{library}::TraceKey{{{key}}}, {published}}}"));
        }
        format!("{library}::Timed<{written}>{{{{{}}}}}", entries.join(", "))
    }

    /// A distinct delta publishes whole when it is the result type (TYPE-16).
    fn expected_cell(
        &mut self,
        scope: &mut Scope<'_>,
        ty: &Type,
        value: &Expr,
        publication: Publication,
    ) -> String {
        let publication = if let Type::Delta(of) = ty {
            if &value.ty != ty {
                return self.missing_reason(value.at, &reasons::DELTA_PAYLOAD_CELL);
            }
            // TST-5, TST-6, TYPE-16: the typed null literal is a delta
            // whose payload is empty. A dense gap uses the outer optional.
            let nullable = matches!(of.as_ref(), Type::Nullable(_))
                || matches!(
                    of.as_ref(),
                    Type::Atomic(inner) if matches!(inner.as_ref(), Type::Nullable(_))
                );
            if nullable && matches!(value.kind, ExprKind::Literal(Value::Null)) {
                let Some(written) = self.payload_type(ty, value.at) else {
                    return "0".to_string();
                };
                return format!("{written}{{::std::nullopt}}");
            }
            Publication::Whole
        } else {
            publication
        };
        self.trace_cell(scope, ty, value, publication)
    }

    /// A trace in a comparison or binding (TST-4, TST-16).
    fn compared(
        &mut self,
        scope: &mut Scope,
        side: &Side,
        statement: &Stmt,
        opposite: Option<&Side>,
    ) -> String {
        match side {
            Side::Eval(at) => self.eval(scope, *at, Node::Statement(statement)),
            Side::Cells { at, ty, cells } => {
                let delta = opposite.and_then(|other| {
                    self.expected_delta(scope, other, Node::Statement(statement))
                });
                self.trace_cells(scope, cells, *at, delta.as_ref().unwrap_or(ty))
            }
            Side::Local(local) => {
                scope.read = true;
                scope.local(*local)
            }
        }
    }

    /// Write a value operand using the opposite recording's result type
    /// for an expected delta (TST-5).
    fn compared_expression(&mut self, scope: &mut Scope, value: &Expr, other: &Expr) -> String {
        if let Some(Side::Cells { at, cells, .. }) = Side::of(value) {
            let delta = match Side::of(other) {
                Some(opposite) => self.expected_delta(scope, &opposite, Node::Expression(other)),
                None => self.test.and_then(|test| {
                    let plan = self.runs.test(self.module, test)?;
                    common_delta(&plan.expression_origins(other, &scope.body.locals))
                }),
            };
            if let Some(ty) = delta {
                return self.trace_cells(scope, &cells, at, &ty);
            }
        }
        self.expression(scope, value)
    }

    /// The options of a comparison used as a value, each as it is written.
    fn compared_options(
        &mut self,
        scope: &mut Scope,
        within: &[ConfigEntry],
    ) -> Vec<(Tolerance, String)> {
        let options = within.iter().filter_map(|entry| {
            let option = Tolerance::named(&entry.field)?;
            Some((option, self.expression(scope, &entry.value)))
        });
        options.collect()
    }

    /// EXPR-13: the declarations that evaluate the left trace, the options in
    /// the order written and the right trace, and the arguments that compare
    /// them (TST-4). An option left out is zero (NUM-4).
    fn held_comparison(
        &mut self,
        left: &str,
        within: &[(Tolerance, String)],
        right: &str,
    ) -> (Vec<String>, String) {
        let held_left = names::temporary("left", self.temporary());
        let mut lines = vec![format!("const auto {held_left} = {left};")];
        let (mut abs, mut rel) = ("0.0".to_string(), "0.0".to_string());
        for (option, value) in within {
            let held = names::temporary(option.name(), self.temporary());
            lines.push(format!("const ::hgraph::Float {held} = {value};"));
            match option {
                Tolerance::Absolute => abs = held,
                Tolerance::Relative => rel = held,
            }
        }
        let held_right = names::temporary("right", self.temporary());
        lines.push(format!("const auto {held_right} = {right};"));
        let mut arguments = format!("{held_left}, {held_right}");
        if !within.is_empty() {
            let tolerance = names::testing("tolerance");
            arguments.push_str(&format!(", {tolerance}({abs}, {rel})"));
        }
        (lines, arguments)
    }

    /// TST-4, EXPR-2: evaluate the traces once in written order, then
    /// compare them as a value.
    fn trace_comparison(
        &mut self,
        left: &str,
        within: &[(Tolerance, String)],
        right: &str,
        negate: bool,
    ) -> String {
        let (lines, arguments) = self.held_comparison(left, within, right);
        let function = names::testing("same");
        let not = if negate { "!" } else { "" };
        format!(
            "[&]() -> bool {{ {} return {not}{function}({arguments}); }}()",
            lines.join(" ")
        )
    }

    /// TST-4, EXPR-2: evaluate the assertion's operands in written order
    /// before asking the harness to report a mismatch.
    fn trace_assertion(
        &mut self,
        left: &str,
        within: &[(Tolerance, String)],
        right: &str,
        negated: bool,
        depth: usize,
    ) -> String {
        let indent = INDENT.repeat(depth);
        let inner = INDENT.repeat(depth + 1);
        let (lines, arguments) = self.held_comparison(left, within, right);
        let expect = if negated {
            names::testing("expect_different")
        } else {
            names::testing("expect_same")
        };
        format!(
            "{indent}[&] {{\n{inner}{}\n{inner}{expect}({arguments});\n{indent}}}();\n",
            lines.join(&format!("\n{inner}"))
        )
    }
}

/// TST-5: an expectation holds delta values when every possible recording
/// has that delta as its result type.
fn common_delta(origins: &[hgl_lower::runs::TraceOrigin<'_>]) -> Option<Type> {
    let first = origins.first()?;
    (matches!(first.ty, Type::Delta(_))
        && origins
            .iter()
            .all(|origin| origin.kind == TraceKind::Recording && origin.ty == first.ty))
    .then(|| first.ty.clone())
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
                within,
                right,
                negated,
            } => {
                scope.acted = true;
                let written_left = emitter.compared_expression(scope, left, right);
                let options = emitter.compared_options(scope, within);
                let written_right = emitter.compared_expression(scope, right, left);
                Some(emitter.trace_comparison(&written_left, &options, &written_right, *negated))
            }
            ExprKind::Trace(cells) => match trace_payload(&value.ty) {
                Some(ty) => Some(emitter.trace_cells(scope, cells, value.at, &ty)),
                None => Some(emitter.missing_reason(value.at, &reasons::UNPLANNED_TRACE)),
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
        let Some(step) = plan.step_for(statement, &scope.body.locals) else {
            return false;
        };
        let action = step.action;
        let locals = &scope.body.locals;
        let indent = INDENT.repeat(depth);
        // UNIT-12: the synthetic declaration only provides storage. If
        // lowering has no trace to store, let the initializer in the case
        // report its own refusal (TST-14), even through an alias.
        if let TestStatement::Let { local, .. } = action
            && matches!(statement, Stmt::Declare { value: None, .. })
        {
            if !plan.local_origins(*local, locals).is_empty() {
                let declared = &locals[*local];
                if let Some(storage) = emitter.storage_type(&declared.ty, declared.at, |plan| {
                    plan.local_origins(*local, locals)
                }) {
                    let name = scope.local(*local);
                    text.push_str(&format!("{indent}[[maybe_unused]] {storage} {name}{{}};\n"));
                }
            }
            return true;
        }
        let (left, within, right, negated) = match action {
            TestStatement::Bare => {
                scope.acted = true;
                let run = emitter.eval(scope, step.at, Node::Statement(statement));
                text.push_str(&format!("{indent}static_cast<void>({run});\n"));
                return true;
            }
            // TST-16: keep the recording or cells as the test host has them.
            TestStatement::Let { local, value } => {
                // statements.rs writes the assignment inside a switch case.
                let Stmt::Declare {
                    value: Some(initializer),
                    ..
                } = statement
                else {
                    return false;
                };
                let name = scope.local(*local);
                // TST-14: infer the binding even for ordinary value code.
                // Only the initializer can refuse the trace type.
                let written = match value {
                    Some(side) => {
                        scope.acted = matches!(side, Side::Eval(_));
                        emitter.compared(scope, side, statement, None)
                    }
                    None => emitter.expression(scope, initializer),
                };
                text.push_str(&format!(
                    "{indent}[[maybe_unused]] const auto {name} = {written};\n"
                ));
                return true;
            }
            TestStatement::Compare {
                left,
                within,
                right,
                negated,
            } => (left, within, right, negated),
            TestStatement::Assert { holds } => {
                // TST-4, TYPE-14: use the condition's type and place for a refusal.
                if let Some(Expr {
                    kind:
                        ExprKind::TraceCompare {
                            left,
                            within,
                            right,
                            negated,
                        },
                    ..
                }) = holds.expression()
                {
                    let written_left = emitter.compared_expression(scope, left, right);
                    let options = emitter.compared_options(scope, within);
                    let written_right = emitter.compared_expression(scope, right, left);
                    text.push_str(&emitter.trace_assertion(
                        &written_left,
                        &options,
                        &written_right,
                        *negated,
                        depth,
                    ));
                } else if let Some(condition) = emitter.code_condition(scope, holds) {
                    let check = names::testing("check");
                    text.push_str(&format!("{indent}{check}({condition});\n"));
                }
                return true;
            }
            TestStatement::Raises { code, .. } => {
                // TST-10, TST-11: only a failure escaping the block is tested.
                let raises = names::testing("raises");
                text.push_str(&format!(
                    "{indent}{raises}({}, [&] {{\n",
                    names::error_code(code)
                ));
                for (at, inner) in step.raised() {
                    emitter.statement_at(scope, at, inner, depth + 1, text);
                }
                text.push_str(&format!("{indent}}});\n"));
                return true;
            }
            // The typed statement is written as an application's is (`apps`).
            TestStatement::Configure { .. } | TestStatement::Code(_) | TestStatement::Other(_) => {
                return false;
            }
        };
        let written_left = emitter.compared(scope, left, statement, Some(right));
        let options: Vec<_> = within
            .iter()
            .map(|(option, value)| (*option, emitter.code_value(scope, value)))
            .collect();
        let written_right = emitter.compared(scope, right, statement, Some(left));
        text.push_str(&emitter.trace_assertion(
            &written_left,
            &options,
            &written_right,
            *negated,
            depth,
        ));
        true
    }
}
