//! Writes the run's store where a program sets it before its nodes run,
//! and an application (UNIT-14, RUN-1 to RUN-3, RUN-6): its run
//! statement, as the function its executable runs. Part of the
//! transpiler, the last stage; a family of the dispatch point (`forms`)
//! for `inject global_state` in a graph and `inject run_config` in an
//! integration test.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `inject global_state` in a graph (FN-9) | `const ::hglrt::GlobalState global_state{wiring_.global_state()};`: the store of the run whose graph is being built, which hgraph's `Wiring` holds and carries onto the graph it builds |
//! | `put(global_state, "limit", limit)`, `get`, `has` in a graph (FN-9) | the library's natives, as a node's hook calls them (`capabilities.h`), called as `compose` runs: once, in the order written, before any node of the graph starts |
//! | `application demo.app` (UNIT-14) | `::hglrt::application::Output application_()` in the namespace of its module's unit, and `applications/app-demo-app.cpp`, whose `main` is the library's host of it (`assemble`) |
//! | `inject run_config{length: 3s}`, `inject global_state` and each `put` before the run statement (UNIT-14, RUN-6) | the function's first statements, in the order written, on a store of its own, `::hglrt::application::Store store_;`: `const ::hglrt::RunConfig run_config = ...;` (`lifecycle`), `const ::hglrt::GlobalState global_state{store_.view()};` and the natives' calls, which the run gives its graph before the entry is wired |
//! | `eval counted(upto: 3)`, `run counted()` (RUN-1, RUN-3) | `::hglrt::application::run<T, D>(store_, entry, bounds_, mode)`: the entry wires the call and core's `record` of its result under `"run.output"`, read with test eval's trace types (an atomic struct whole, a window by its arrival) (CRUN-8), as an eval's does; `run` of an entry with no result. `eval` is `Mode::simulation`, `run` `Mode::real_time` |
//! | The run's configuration (RUN-6) | `const ::hglrt::testing::Bounds bounds_ = ...;`, each field of the application's `run_config`, or `Bounds{}` where it injects none. `hgl run` writes what starts the application supplies over the braces before the program is compiled (`hgl_cli`) |
//! | The call's arguments (RUN-1) | where more than one of them may fail, or one runs statements, each argument is held first, in the order written (EXPR-2), as an eval's are |
//! | `inject run_config{...}` in an integration test (TST-17, RUN-6) | `const ::hglrt::RunConfig run_config = ...;` of its entries: `hgl test` supplies nothing, and the defaults stand |
//!
//! The library's `run` gives the run's output as text, and its host
//! (`hglrt/application_host.h`) writes it for the driver (`hgl_cli`).

use hgl_analyser::hir::{Body, Stmt};
use hgl_lower::calls::DefaultValue;
use hgl_lower::runs::{Given, Mode};
use hgl_lower::wire::Operand;

use super::Emitter;
use super::forms::Family;
use super::graphs::{HeldInputs, WIRING};
use super::names;
use super::nodes::{Context, Kind};
use super::statements::Scope;
use super::values::INDENT;
use crate::runtime;
use hgl_analyser::{Injectable, LocalKind};

/// The name of the function an application's run statement is written
/// as, in its module's namespace. No HGL name gives it
/// (`names::identifier`).
pub(crate) const APPLICATION: &str = "application_";

/// The name of the store an application's function sets (UNIT-14), of a
/// form no HGL name gives.
const SET: &str = "store_";

impl Emitter<'_> {
    /// Writes the module's application (UNIT-14): its run's
    /// configuration, what sets its run's store, and its run statement,
    /// as the function [`APPLICATION`].
    ///
    /// UNIT-14: "Between its declarations and its run statement it may
    /// inject `run_config`, giving the run's configuration its defaults
    /// (RUN-6), and set the run's store: `inject global_state`, and then
    /// calls of `put` on it. Each is evaluated once, in the order
    /// written, before the run's graph is built". RUN-1: "its run
    /// statement is `run call` or `eval call` ... The statement gives no
    /// configuration: the run's is supplied to it (RUN-6). The entry's
    /// result, if any, is the run's output". RUN-3: "The word of a run
    /// statement is its mode." RUN-6: "`run_config` reads the
    /// configuration as supplied, what starts the application over
    /// those defaults": `hgl run` has written that over the braces.
    pub(super) fn application(&mut self) {
        let program = self.program;
        let declared = &program.modules[self.module];
        let Some(run) = &declared.run_body else {
            // The analyser gave the statement no reading: the program was
            // rejected, and nothing is written of it.
            if let Some(at) = declared
                .run
                .as_ref()
                .map(|run| run.at)
                .or_else(|| declared.application_at())
            {
                self.unsupported(at, "this application's run statement");
            }
            return;
        };
        let library = runtime::NAMESPACE;
        let testing = names::testing("");
        let testing = testing.trim_end_matches("::");
        let inner = INDENT.repeat(2);

        // RUN-4, CRUN-1, CRUN-6: the entry hands fresh state and its
        // pre-run store to the application host for execution and cleanup.
        // UNIT-14: the run's configuration and the store, set first, in
        // the order written, by value code "read as a constant's is ...
        // with no parameter in scope".
        let mut text = format!("{INDENT}::{library}::application::Store {SET};\n");
        // The C++ name of the application's `run_config`, where it
        // injects one, as the store's statements bind it.
        let mut configured: Option<String> = None;
        if let Some(store) = &declared.store_body {
            let mut setting = Scope::cold(program, store);
            for statement in &store.statements {
                match statement {
                    Stmt::Inject { local, config, at }
                        if store.locals[*local].kind == LocalKind::Inject(Injectable::RunConfig) =>
                    {
                        let name = setting.local(*local);
                        let value = self.run_config_value(&mut setting, config);
                        // Each line given the HGL file and line of the
                        // `inject` (`stamped`), as a held argument's is.
                        let mut held = String::new();
                        for before in std::mem::take(&mut setting.before) {
                            for line in before.lines() {
                                held.push_str(&format!("{INDENT}{line}\n"));
                            }
                        }
                        held.push_str(&format!(
                            "{INDENT}[[maybe_unused]] const ::{library}::RunConfig {name} = {value};\n"
                        ));
                        match self.line_directive(*at) {
                            Some(directive) => text.push_str(&super::stamped(&directive, &held)),
                            None => text.push_str(&held),
                        }
                        configured = Some(name);
                    }
                    Stmt::Inject { local, .. } => text.push_str(&format!(
                        "{INDENT}[[maybe_unused]] const ::{library}::GlobalState {}{{{SET}.view()}};\n",
                        setting.local(*local)
                    )),
                    _ => self.statement(&mut setting, statement, 1, &mut text),
                }
            }
        }

        // The plan of the run statement (`hgl_lower::runs`): what it
        // holds before its entry is wired, its bounds, its call and what
        // it records.
        let runs = self.runs;
        let plan = match runs.application(self.module) {
            Some(Ok(plan)) => plan,
            Some(Err(error)) => {
                self.unwritten_wire(error);
                return;
            }
            None => {
                self.unsupported(run.at, "this application's run statement");
                return;
            }
        };
        // CTRL-17: the call stands in the body read for copies, so a loop
        // form in an argument that changes the place it reads holds a copy.
        let entry_arguments = Body {
            locals: run.locals.clone(),
            statements: vec![Stmt::Expr(run.call.clone())],
        };
        let mut scope = Scope::cold(program, &entry_arguments);
        // UNIT-14, RUN-1, RUN-6: a comprehension in the store can give
        // the injection a different C++ name (UNIT-10, UNIT-12). Bind
        // the run's name to that same object before either held or
        // inline entry arguments read it.
        let inherited = plan.bounds.inherited.map(|local| scope.local(local));
        if let (Some(entry), Some(store)) = (&inherited, &configured)
            && entry != store
        {
            text.push_str(&format!(
                "{INDENT}[[maybe_unused]] const auto& {entry} = {store};\n"
            ));
        }
        // SVC-11: what the application binds serves its run.
        let services = self.services;
        let bound = services.application(self.module);
        let served = match bound {
            Some(bound) => {
                let Some(served) = self.run_services(bound) else {
                    return;
                };
                served
            }
            None => super::services::RunServices::default(),
        };
        // Each held after what it needs run before it, at `indent`, each of
        // those lines given the HGL file and line of what it holds
        // (`Emitter::line_directive`, `stamped`).
        let hold = |text: &mut String,
                    scope: &mut Scope,
                    indent: &str,
                    directive: Option<String>,
                    line: String| {
            let mut held = String::new();
            for before in std::mem::take(&mut scope.before) {
                for line in before.lines() {
                    held.push_str(&format!("{indent}{line}\n"));
                }
            }
            held.push_str(&format!("{indent}{line}\n"));
            match directive {
                Some(directive) => text.push_str(&super::stamped(&directive, &held)),
                None => text.push_str(&held),
            }
        };
        // SVC-11 item 4: the options of each `bind`, before the bounds.
        for (at, option) in &served.options {
            let directive = self.line_directive(*at);
            let option = option.replace('\n', &format!("\n{INDENT}"));
            hold(&mut text, &mut scope, INDENT, directive, option);
        }
        // RUN-6, CRUN-2: the bounds of the configuration supplied, every
        // field of the application's `run_config` (`lifecycle`), read
        // before the entry's arguments (EXPR-13) and checked by the run
        // before its graph is built (CRUN-2: `run.end_and_length`, CRUN-3:
        // `run.bounds`).
        let bounds = if plan.bounds.configured() {
            self.run_bounds(&mut scope, &plan.bounds, configured.or(inherited), plan.at)
        } else {
            format!("{testing}::Bounds{{}}")
        };
        let directive = self.line_directive(run.at);
        hold(
            &mut text,
            &mut scope,
            INDENT,
            directive,
            format!("const {testing}::Bounds bounds_ = {bounds};"),
        );
        // EXPR-2: "the arguments written, then the defaults of those left
        // out": where the plan is sequenced, each is held first, in that
        // order, as its HGL type, so that a later part does not change it
        // through a proxy (`graphs::temporal_call`). Each is held in the
        // entry, as the graph is built: a failing argument fails the run's
        // construction (RUN-4, CRUN-6) after its bounds are checked, as one
        // written in the call does (#2078).
        let mut inputs = String::new();
        let mut given: Vec<(usize, String)> = Vec::new();
        for (index, input) in plan.given.iter().enumerate() {
            let Given::Held { value, ty, .. } = input else {
                self.missing(plan.at, "an input of this run");
                return;
            };
            let at = match value {
                Operand::Value { value, .. } => value.at,
                Operand::Default { value, .. } => value.value.at,
                _ => plan.at,
            };
            let written = match value {
                Operand::Default { value, .. } => {
                    let Some(written) = self.write_default(&DefaultValue::Declared(value)) else {
                        return;
                    };
                    written
                }
                Operand::Value { value, .. } => self.expression(&mut scope, value),
                _ => {
                    self.missing(at, "an input of this run");
                    return;
                }
            };
            let Some(ty) = self.written_type(ty, at) else {
                return;
            };
            let name = names::temporary("argument", self.temporary());
            let directive = self.line_directive(at);
            hold(
                &mut inputs,
                &mut scope,
                &inner,
                directive,
                format!("const {ty} {name} = {written};"),
            );
            given.push((index, name));
        }

        // The entry: the call wired, and core's `record` of its result
        // under the run's key (CRUN-8), each of its lines given the HGL
        // file and line of the call (`stamped`).
        let directive = self.line_directive(run.call.at);
        let mut entry = String::new();
        let mut called = Scope::child(program, &scope);
        let mut context = Context::new(
            Kind::Entry,
            entry_arguments.locals.len(),
            scope.local_names.clone(),
        );
        let held = HeldInputs {
            given: &given,
            defaults: &[],
            references: &[],
            sink: plan.record.is_none(),
        };
        let mut target = String::new();
        self.with_sites(bound.map(|bound| &bound.entry), |emitter| {
            emitter.in_context(&mut context, |emitter| {
                target = emitter.print_run(&mut called, plan.call.clone(), held);
            });
        });
        for before in std::mem::take(&mut called.before) {
            for line in before.lines() {
                entry.push_str(&format!("{inner}{line}\n"));
            }
        }
        let mode = match plan.mode {
            Mode::RealTime => "real_time",
            _ => "simulation",
        };
        let ran = match &plan.record {
            Some(record) => {
                let result = &record.ty;
                // CRUN-8: the run's output is core's recording of the
                // result, a trace of it (TST-16), which a family may not
                // write yet. It is read as test eval reads it (CEVAL-4):
                // an atomic struct whole and a window by its arrival
                // (TYPE-16, TYPE-16a), not as the value the result holds.
                let Some((_, types)) = self.trace_types(result, run.call.at) else {
                    return;
                };
                let record = match &record.record {
                    Ok(record) => self.core_wiring(*record),
                    Err(error) => {
                        self.unwritten_wire(error);
                        return;
                    }
                };
                entry.push_str(&format!(
                    "{inner}{record}({WIRING}, {target}, ::hgraph::Str{{{testing}::run_output}});\n"
                ));
                format!("::{library}::application::run<{types}>")
            }
            None => {
                entry.push_str(&format!("{inner}{target};\n"));
                format!("::{library}::application::run")
            }
        };
        let lines = |lines: &[String]| -> String {
            lines
                .iter()
                .map(|line| format!("{inner}{line}\n"))
                .collect()
        };
        entry.push_str(&lines(&served.closing));
        let entry = match directive {
            Some(directive) => super::stamped(&directive, &entry),
            None => entry,
        };
        // What serves the run, and then the inputs held, each stamped with
        // its own line, ahead of the call's lines.
        let entry = lines(&served.opening) + &inputs + &entry;
        let run_at = declared
            .run
            .as_ref()
            .map_or(run.at, |statement| statement.at);
        let line = self.program.line_of(run_at).unwrap_or(0);
        let line = self
            .position
            .and_then(|source| source(run.at, line))
            .map_or(line, |(_, original_line)| original_line);
        let word = if run.real_time { "run" } else { "eval" };
        self.piece.text = format!(
            "// The run statement of application {}, line {line}: `{word}` (UNIT-14, RUN-1, RUN-3).\n\
             ::{library}::application::Output {APPLICATION}()\n{{\n{text}\
             {INDENT}return {ran}({SET}, [&](::hgraph::Wiring& {WIRING}, [[maybe_unused]] ::hgraph::DateTime start_) {{\n\
             {entry}{INDENT}}}, bounds_, {testing}::Mode::{mode});\n}}\n",
            declared.path
        );
    }
}

/// The store's family: `inject global_state` where a graph is built,
/// and `inject run_config` in an integration test.
pub(super) struct Apps;

impl Family for Apps {
    // FN-9: "A graph injects `global_state` and no other, and uses it
    // where the graph is built: each call on it is evaluated once then,
    // in the order written, before any node of that graph starts". CRUN-7:
    // "A graph that injects the store puts values there as it is built".
    // It is the store of the wiring the graph is built on, which hgraph
    // carries onto the graph built; each call on it is the library's
    // native, called as `compose` runs.
    fn statement(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        statement: &Stmt,
        depth: usize,
        text: &mut String,
    ) -> bool {
        let Stmt::Inject { local, config, .. } = statement else {
            return false;
        };
        let kind = scope.body.locals[*local].kind;
        // TST-17: "An integration test may inject `run_config`, before its
        // other statements: what runs the test supplies the configuration
        // of its runs, and the braces give defaults". `hgl test` supplies
        // nothing, so the configuration is the defaults.
        if kind == LocalKind::Inject(Injectable::RunConfig) && scope.testing {
            let indent = INDENT.repeat(depth);
            let value = emitter.run_config_value(scope, config);
            for before in std::mem::take(&mut scope.before) {
                for line in before.lines() {
                    text.push_str(&format!("{indent}{line}\n"));
                }
            }
            text.push_str(&format!(
                "{indent}[[maybe_unused]] const ::{}::RunConfig {} = {value};\n",
                runtime::NAMESPACE,
                scope.local(*local)
            ));
            return true;
        }
        if kind != LocalKind::Inject(Injectable::GlobalState) || emitter.kind() != Some(Kind::Graph)
        {
            return false;
        }
        text.push_str(&format!(
            "{}[[maybe_unused]] const ::{}::GlobalState {}{{{WIRING}.global_state()}};\n",
            INDENT.repeat(depth),
            runtime::NAMESPACE,
            scope.local(*local)
        ));
        true
    }
}
