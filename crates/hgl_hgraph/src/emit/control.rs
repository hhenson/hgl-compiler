//! Control flow over connections in a graph: an `if` or a `switch` whose
//! condition or selector is a connection (CTRL-2, CTRL-3, CTRL-5,
//! CTRL-6, CTRL-13 to CTRL-15), a `for` over a connection of a fixed list
//! (CTRL-7, CTRL-15), and a `var` that holds a connection.
//! Part of the transpiler, the last stage. It writes the steps lowering
//! gives for a graph's statements.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `if open { price }` over a connection | a `switch_00_` struct whose `wire_` selects between child graphs with `::hglrt::if_<S>` |
//! | `switch route { case "left": ... }` over a connection | the same child graph layout, with `wire_` selecting on the key through `::hglrt::switch_<S>` |
//! | A branch's child graph | compiled by `::hglrt::compile_branch` in wiring, before the run, whether or not it is ever selected (FN-3) |
//! | A connection a branch reads of the graph around it (CTRL-7: "Captured temporal connections are bound whole") | an input of every branch, in the order of the locals, given to `switch_`; one made of separate connections, `[bid, ask]` or a struct with a field rebound, is an input at each position (`::hglrt::branch_inputs`, EXPR-9, EXPR-15) |
//! | An ordinary value a branch reads | an `hgraph::Scalar` of every branch, given where it is compiled |
//! | An `if` with no `else` whose value is used (CTRL-3, CTRL-13) | the branch of `false` gives `::hglrt::never<S>(wiring_)`, a connection that never ticks |
//! | Selected outer bindings and a consumed `if` value (CTRL-4, CTRL-13, CTRL-14) | one port for a single result, or a structural bundle with a typed field per connection |
//! | What a reader outside gets as a branch is selected (CTRL-13: "In that cycle the connection samples a result that holds a value") | `::hglrt::selected_result(wiring_, key_, selected_)` over what `switch_` gives, `selected_results` for several connections; in a branch, a result that may itself be selected goes through `::hglrt::branch_result`, which passes its sample on |
//! | One that assigns nothing (CTRL-3: "An outputless if has no synthetic result") | branches with no result, wired through `::hglrt::if_sink_` for `if` and `::hglrt::switch_<void>` for `switch` |
//! | A `return` in a branch (CTRL-5, CTRL-14) | each branch is its statements and then the statements after the `if` or the `switch`, where it reaches them, and the graph returns what `switch_` gives. Statements that several branches reach are written in each, under `::hglrt::Continuation`, which has each ordinary call that can be told from its absence made once, and a branch's own before them (FN-3) |
//! | A `switch` with no `default` (CTRL-6: "An unmatched selector uses default or fails") | a default branch given the selector, which fails as it starts (`::hglrt::unmatched`) |
//! | `var x = c`, `x = d`, with `c`, `d` connections (CTRL-14) | `::hgraph::Port<S> x = c;`, `x = d;` |
//! | `x.bid = d`, a field of a struct or a constant position of a tuple of a `var` that holds a connection, at any depth (EXPR-15) | `x = ::hglrt::replaced_field<0>(x, d);`: a new structural port of `x`'s other children and `d`, so that a `let` that took `x` before keeps what it took |
//! | `for item in items` over a connection of `list<T, N>` (CTRL-15) | the body written `N` times, each in a block where `item` is the list's child at that position |
//!
//! hgraph's `switch_` starts the branch a key selects, stops the one
//! before, and keeps it while the key is published again as it was: a
//! branch's state is fresh each time it is selected (CTRL-2). The runtime
//! gives loss its own key to stop the branch in that cycle. The switch binds the
//! started branch's inputs in that cycle, and an input bound to a valid
//! output is then modified: the branch's nodes run once with the values
//! held. A branch whose result is a `T?` connection (TYPE-14) gives it
//! through `hglrt::selected_child_result`, whose node owns the terminal:
//! hgraph checks a branch's physical terminal, not a widened view, and a
//! called graph may give such a view (hgraph#2189).
//! What the result gives while a branch is
//! selected is hgraph's, but for the sample as it is selected.
//!
//! Lowering decides the child graphs, their boundaries and continuations
//! (`hgl_lower::selection`), and what the arms of an `if`
//! or a `switch` over an ordinary value and a block hold
//! (`hgl_lower::choice`). This module prints them, and the statements of a
//! graph's own body with them (`hgl_lower::body`, #1657).
//!
//! An `if` over an ordinary value whose value is a connection is C++'s
//! `if`, where the graph is built (CTRL-1).
//!
//! Not written yet, and reported: a `return` under a branch selected at runtime in an ordinary collection loop or
//! a range with unresolved bounds, and a return inside a consumed `if` expression.

use hgl_analyser::hir::{Expr, ExprKind, Local, Stmt, ValueCategory};
use hgl_analyser::{LocalKind, Scalar, Type};
use hgl_diagnostics::Location;
use hgl_lower::choice::{Arm, Block, Choice};
use hgl_lower::reasons as lowering;
use hgl_lower::references::{Demand, RouteDemands, SwitchReferences};
use hgl_lower::selection::{Branch, CapturedField, Form, Key, Output, Selection, Shared, Step};
use hgl_lower::services::ChildKind;
use hgl_lower::statement::{Evaluate, Inside, Ordinary, Statement};
use hgl_lower::wire::Operand;

use super::Emitter;
use super::graphs::{HeldInputs, Ports, Printer, WIRING};
use super::names;
use super::nodes::{Context, Kind, Role};
use super::reasons;
use super::statements::{Alternatives, Otherwise, Scope};
use super::values::INDENT;
use crate::runtime;

/// `source`, an erased source, as a port.
fn erased_port(source: &str) -> String {
    format!("::hgraph::Port<void>{{{WIRING}, {source}}}")
}

/// SVC-39, ERR-7: the number by which a branch records that it read `field`, the
/// connection of a capture around it. The locals have the numbers before.
pub(super) fn field_read(locals: &[Local], (capture, error): (usize, bool)) -> usize {
    locals.len() + 2 * capture + usize::from(error)
}

/// What the family keeps while it writes a graph.
#[derive(Default)]
pub(super) struct State {
    /// The bindings that the copies of what follows a returning selection settle,
    /// by the mark of the copies ([`Shared::settles`]).
    settles: std::collections::HashMap<Location, Vec<usize>>,
    /// What wires of the value code being written.
    inside: Vec<Inside>,
}

/// An `if` over an ordinary value that lowering gave (CTRL-1).
impl<'i> Alternatives<'i> for &'i Choice {
    type Arm = &'i [Statement];

    fn condition(self, emitter: &mut Emitter, scope: &mut Scope) -> Option<String> {
        emitter
            .check_any_conversion(&Type::Scalar(Scalar::Bool), &self.on.value)
            .then(|| emitter.ordinary(scope, &self.on))
    }

    fn then(self) -> &'i [Statement] {
        &self.arms[0].body
    }

    fn otherwise(self) -> Option<&'i [Statement]> {
        self.arms.get(1).map(|arm| arm.body.as_slice())
    }

    fn else_if(arm: &'i [Statement]) -> Option<Self> {
        let [Statement { steps, .. }] = arm else {
            return None;
        };
        match steps.as_slice() {
            [Step::Choice(next)] if next.else_if => Some(next),
            _ => None,
        }
    }

    fn write(
        arm: &'i [Statement],
        emitter: &mut Emitter,
        scope: &mut Scope,
        depth: usize,
        text: &mut String,
    ) {
        emitter.body(scope, arm, depth, text);
    }
}

/// A connection of a `capture` as the branches of a selection take it (ERR-7).
struct BranchField {
    /// The capture's local, and whether this is its error.
    key: (usize, bool),
    /// The schema of the connection.
    schema: String,
    /// The ports a branch reads it by.
    ports: Ports,
    /// The inputs of a branch it takes: its value, its designation, or both.
    slots: Vec<FieldSlot>,
}

/// One input of a branch that a [`BranchField`] takes.
struct FieldSlot {
    /// The parameter's name.
    name: String,
    /// What the graph around gives.
    given: String,
    /// Whether it takes the designation of the connection (FN-16).
    preserved: bool,
}

impl Emitter<'_> {
    /// Writes `statements`, a run lowering gave, `depth` levels in.
    pub(super) fn body(
        &mut self,
        scope: &mut Scope,
        statements: &[Statement],
        depth: usize,
        text: &mut String,
    ) {
        for statement in statements {
            self.lowered(scope, statement, depth, text);
        }
    }

    /// Writes one statement lowering gave. Each line is given the
    /// statement's HGL line, as `Emitter::statement` gives one's.
    fn lowered(
        &mut self,
        scope: &mut Scope,
        statement: &Statement,
        depth: usize,
        text: &mut String,
    ) {
        let mut written = String::new();
        self.with_statement_prelude(scope, depth, &mut written, |emitter, scope, text| {
            match statement.steps.as_slice() {
                // Rewritten with the rest of the run in it, it is a statement
                // of its own (CTRL-5).
                [Step::Choice(Choice { at, .. }) | Step::Block(Block { at, .. })]
                    if statement.ends =>
                {
                    let mut again = String::new();
                    emitter.with_statement_prelude(
                        scope,
                        depth,
                        &mut again,
                        |emitter, scope, text| {
                            emitter.write_steps(scope, &statement.steps, depth, text);
                        },
                    );
                    emitter.push_stamped(scope, *at, &again, text);
                }
                steps => emitter.write_steps(scope, steps, depth, text),
            }
        });
        self.push_stamped(scope, statement.at, &written, text);
    }

    /// Value code of a graph, with what of it lowering says wires.
    pub(super) fn ordinary(&mut self, scope: &mut Scope, value: &Ordinary) -> String {
        self.with_inside(&value.inside, |emitter| {
            emitter.expression(scope, &value.value)
        })
    }

    /// Writes value code of a graph whose `if`s and blocks `inside` lowers.
    pub(super) fn with_inside<T>(
        &mut self,
        inside: &[Inside],
        write: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let outer = std::mem::replace(&mut self.control.inside, inside.to_vec());
        let result = write(self);
        self.control.inside = outer;
        result
    }

    /// CTRL-10: the statements of the `if` or the block at `at` of the value
    /// code being written, where they wire. A test's and an application's
    /// value code wires nothing.
    pub(super) fn wired_inside(&self, at: Location) -> Option<Vec<Statement>> {
        let inside = self.control.inside.iter().find(|entry| entry.at == at)?;
        (self.kind() == Some(Kind::Graph)).then(|| inside.body.clone())
    }

    /// Writes the steps of one statement: the producers of what its last step
    /// takes, and that step.
    fn write_steps(&mut self, scope: &mut Scope, steps: &[Step], depth: usize, text: &mut String) {
        let Some((last, producers)) = steps.split_last() else {
            return;
        };
        match last {
            Step::Wire(wire) => self.wire_statement(scope, producers, wire, depth, text),
            last => {
                let mut printer = Printer::run(producers, HeldInputs::default());
                self.write_step(scope, &mut printer, last, depth, text);
            }
        }
    }

    /// Prints a step already decided by lowering, whose operands `printer`
    /// has.
    fn write_step(
        &mut self,
        scope: &mut Scope,
        printer: &mut Printer,
        step: &Step,
        depth: usize,
        text: &mut String,
    ) {
        let indent = INDENT.repeat(depth);
        match step {
            Step::Wire(_) => unreachable!("a wire is written with its producers"),
            // MAP-10: a map that stands alone gives no result.
            Step::KeyedMap(map) => {
                let call = self.keyed_map(scope, printer, map);
                text.push_str(&format!("{indent}{call};\n"));
            }
            Step::Reduction(_) => unreachable!("a reduction supplies a temp"),
            Step::Each(each) => self.composition_loop(scope, printer, each, depth, text),
            Step::Evaluate(Evaluate { statement, inside }) => {
                self.with_inside(inside, |emitter| {
                    emitter.statement_text(scope, statement, depth, text);
                });
            }
            Step::Choice(choice) => match choice.form {
                Form::If => self.if_text(scope, choice, depth, text),
                Form::Switch => self.choice_switch(scope, choice, depth, text),
            },
            Step::Block(block) => {
                text.push_str(&format!("{indent}{{\n"));
                // FN-3, CTRL-5: a later copy takes what the first one's calls
                // on the store gave.
                if let Some(mark) = block.shared {
                    self.continuation(scope, mark, &format!("{indent}{INDENT}"), text);
                }
                self.body(scope, &block.body, depth + 1, text);
                text.push_str(&format!("{indent}}}\n"));
            }
            Step::Reserve(local) => self.reserved(scope, *local, depth, text),
            Step::Leave => text.push_str(&format!("{indent}return;\n")),
            Step::Refused { error, first } => {
                for value in first {
                    self.expression(scope, value);
                }
                self.unwritten_wire(error);
            }
            Step::Selection(selection) => {
                if let Some(call) = self.selection(scope, printer, selection) {
                    text.push_str(&format!("{indent}{call};\n"));
                }
            }
        }
    }

    /// CTRL-5: the start of a copy of what follows the returning selection at
    /// `mark`. CTRL-14, TIME-9a.1: a binding that the branches give it is one
    /// connection there, which hides the branch's own.
    fn continuation(&mut self, scope: &Scope, mark: Location, indent: &str, text: &mut String) {
        let lib = runtime::NAMESPACE;
        let id = mark.span.start;
        let settles = self.control.settles.get(&mark).cloned().unwrap_or_default();
        if settles.is_empty() {
            text.push_str(&format!(
                "{indent}const ::{lib}::Continuation continuation_{{{id}}};\n"
            ));
            return;
        }
        if settles.iter().any(|local| scope.casts.contains(local)) {
            self.missing_reason(mark, &reasons::PLAIN_ABSTRACT);
            return;
        }
        let names: Vec<_> = settles.iter().map(|&local| scope.local(local)).collect();
        text.push_str(&format!(
            "{indent}const ::{lib}::SettledContinuation continuation_{{{id}, {WIRING}, {}}};\n",
            names.join(", ")
        ));
        let mut hidden = String::new();
        for (at, (local, name)) in settles.iter().zip(&names).enumerate() {
            let reference = scope.ref_ports.get(local).filter(|port| *port != name);
            for (kind, name) in [("settled", Some(name)), ("settled_ref", reference)] {
                let Some(name) = name else { continue };
                let held = names::temporary(kind, at);
                text.push_str(&format!(
                    "{indent}const auto {held} = continuation_.settled({at}, {name});\n"
                ));
                hidden.push_str(&format!("{indent}[[maybe_unused]] auto {name} = {held};\n"));
            }
        }
        text.push_str(&hidden);
    }

    /// CTRL-6, CTRL-15: a `switch` over an ordinary value, which composes the
    /// one case selected. What its cases bind for the statements after it is
    /// declared around it (UNIT-12).
    fn choice_switch(
        &mut self,
        scope: &mut Scope,
        choice: &Choice,
        depth: usize,
        text: &mut String,
    ) {
        for &local in &choice.binds {
            let step = match self.role(local) {
                Role::Connection => Step::Reserve(local),
                _ => Step::Evaluate(Evaluate {
                    statement: Stmt::Declare { local, value: None },
                    inside: Vec::new(),
                }),
            };
            let declared = Statement::reserve_binding(scope.body.locals[local].at, step);
            self.lowered(scope, &declared, depth, text);
        }
        let otherwise = match choice.arms.last() {
            Some(Arm {
                key: Key::Default,
                body,
                ..
            }) => Otherwise::Default(body.as_slice()),
            Some(Arm {
                key: Key::Unmatched,
                ..
            }) => Otherwise::Unmatched,
            _ => Otherwise::Covered,
        };
        let cases = choice.arms.iter().filter_map(|arm| match &arm.key {
            Key::Label(label, _) => Some((&**label, arm.body.as_slice())),
            _ => None,
        });
        self.switch_text(
            scope,
            (&choice.on.value.ty, choice.at, choice.binds.clone()),
            |emitter, scope| emitter.ordinary(scope, &choice.on),
            cases,
            |emitter, scope, label| emitter.expression(scope, label),
            otherwise,
            |emitter, scope, body, depth, text| emitter.body(scope, body, depth, text),
            depth,
            text,
        );
    }

    /// A capability that hgraph cannot carry as a child configuration.
    fn configured_capability(&self, scope: &Scope, configured: &[usize]) -> Option<String> {
        let program = self.program;
        configured
            .iter()
            .find_map(|&local| match &scope.body.locals[local].ty {
                Type::Named {
                    module,
                    declaration,
                    ..
                } => super::endpoints::capability_type(program, *module, *declaration)
                    .map(|_| {
                        program.modules[*module].declarations[*declaration]
                            .name
                            .clone()
                    })
                    // CSVC-23: an id is an ordinary value.
                    .filter(|name| !super::endpoints::is_id(name)),
                _ => None,
            })
    }

    /// `choice`, an `if` over an ordinary value whose value is a connection
    /// (CTRL-1, CTRL-13), where `demand` is what is done with it. Where the
    /// graph keeps separate reference routes, the `if` gives both.
    pub(super) fn composed_if(
        &mut self,
        scope: &mut Scope,
        choice: &Choice,
        demand: Demand,
    ) -> Option<Ports> {
        let ty = choice.gives.as_ref()?.ty(&scope.body.locals);
        let Some(schema) = self.temporal_schema(ty, choice.at) else {
            return Some(Ports::single("0".into()));
        };
        let tested = self.ordinary(scope, &choice.on);
        // Each branch's `return` gives the `if`'s value, from the lambda.
        let result = self
            .temporal
            .as_mut()
            .map(|context| context.result.replace(ty.clone()));
        let ports = if scope.has_references() {
            self.composed_routes(scope, choice, (&schema, &tested), demand)
        } else {
            Ports::single(self.composed_value(scope, choice, (&schema, &tested)))
        };
        if let (Some(context), Some(result)) = (self.temporal.as_mut(), result) {
            context.result = result;
        }
        Some(ports)
    }

    /// CTRL-1: "A wiring-time condition chooses which branch to compose";
    /// CTRL-13: "Under a wiring-time condition ... a branch that is a
    /// connection makes it a connection of `T` that never ticks where the
    /// branch is not composed": C++'s `if` where the graph is built, in a
    /// lambda called where it stands, each branch its statements and then its
    /// value, an ordinary value wired as a constant (FN-3).
    fn composed_value(
        &mut self,
        scope: &mut Scope,
        choice: &Choice,
        (schema, tested): (&str, &str),
    ) -> String {
        let mut text =
            format!("[&]() -> ::hgraph::Port<{schema}> {{\n{INDENT}if ({tested})\n{INDENT}{{\n");
        for (index, arm) in choice.arms.iter().enumerate() {
            if index > 0 {
                text.push_str(&format!("{INDENT}}}\n{INDENT}else\n{INDENT}{{\n"));
            }
            let Some((statements, last, from)) = arm.given() else {
                unreachable!("an arm gives what its choice gives")
            };
            self.body(scope, statements, 2, &mut text);
            if arm.silent() {
                text.push_str(&format!(
                    "{INDENT}{INDENT}return ::{}::never<{schema}>({WIRING});\n",
                    runtime::NAMESPACE
                ));
            } else if scope.conditional != 0 {
                // FN-3: value code around it takes a `return` as its own, and
                // a connection is not written there yet.
                if !arm.constant() {
                    self.missing_reason(last.at, &lowering::CONNECTION_HERE);
                }
            } else {
                self.returned_last(scope, (last, from), 2, &mut text);
            }
        }
        text.push_str(&format!("{INDENT}}}\n}}()"));
        text
    }

    /// Writes the `return` of `from`, which `last`, the last statement of an
    /// arm or a branch, gives: a statement of its own, at the line of the value.
    fn returned_last(
        &mut self,
        scope: &mut Scope,
        (last, from): (&Statement, &Operand),
        depth: usize,
        text: &mut String,
    ) {
        let mut written = String::new();
        self.with_statement_prelude(scope, depth, &mut written, |emitter, scope, text| {
            emitter.returned_from(scope, &last.steps, from, depth, text);
        });
        self.push_stamped(scope, last.at, &written, text);
    }

    /// Emits a wiring-time `if` that keeps both value and reference routes in
    /// a `std::pair` held once whenever either arm carries a reference route
    /// (CTRL-1, CTRL-13, FN-16, TIME-10). Falls back to a single `Port<S>`
    /// lambda when neither arm produces a separate reference route.
    /// Each arm inherits the demand on the result, including projections.
    fn composed_routes(
        &mut self,
        scope: &mut Scope,
        choice: &Choice,
        (schema, tested): (&str, &str),
        demand: Demand,
    ) -> Ports {
        let mut render_arm = |arm: &Arm| -> (String, Option<Ports>) {
            let Some((statements, last, from)) = arm.given() else {
                unreachable!("an arm gives what its choice gives")
            };
            // This lambda stays inline inside the enclosing C++ function, so
            // it can read the enclosing `ref_ports` without mutating `scope`.
            let mut branch_scope =
                Scope::with_names(self.program, scope.body, scope.local_names.clone());
            branch_scope.ref_ports = scope.ref_ports.clone();
            branch_scope.captured_fields = scope.captured_fields.clone();
            // CTRL-1, CTRL-13: the enclosing branch already followed both
            // routes through this arm's tail to every consumer of the choice.
            branch_scope.demands.clone_from(&scope.demands);
            branch_scope.conditional = scope.conditional;
            branch_scope.casts.clone_from(&scope.casts);
            branch_scope
                .channel_members
                .clone_from(&scope.channel_members);
            let mut body = String::new();
            self.body(&mut branch_scope, statements, 2, &mut body);
            if arm.silent() {
                return (body, None);
            }
            let mut printer = Printer::run(&last.steps, HeldInputs::default());
            let pair = printer
                .operand_with_demand(self, &mut branch_scope, from, demand)
                .unwrap_or_else(|| Ports::single("0".into()));
            for line in std::mem::take(&mut branch_scope.before) {
                for part in line.lines() {
                    body.push_str(&format!("{INDENT}{INDENT}{part}\n"));
                }
            }
            (body, Some(pair))
        };
        let [then_arm, else_arm] = choice.arms.as_slice() else {
            unreachable!("an `if` whose value is used has two arms")
        };
        let then_arm = render_arm(then_arm);
        let else_arm = render_arm(else_arm);
        let saw_ref = then_arm
            .1
            .as_ref()
            .is_some_and(|ports| ports.reference.is_some())
            || else_arm
                .1
                .as_ref()
                .is_some_and(|ports| ports.reference.is_some());
        if saw_ref {
            let mut format_arm = |(mut body, tail): (String, Option<Ports>)| -> String {
                match tail {
                    Some(Ports {
                        value: val,
                        reference: Some(r),
                    }) => {
                        body.push_str(&format!("{INDENT}{INDENT}return {{{val}, {r}}};\n"));
                    }
                    Some(Ports {
                        value: val,
                        reference: None,
                    }) => {
                        let held = names::temporary("selected", self.temporary());
                        body.push_str(&format!(
                            "{INDENT}{INDENT}const auto {held} = {val};\n\
                                 {INDENT}{INDENT}return {{{held}, {held}}};\n"
                        ));
                    }
                    None => {
                        let never = names::temporary("never", self.temporary());
                        body.push_str(&format!(
                                "{INDENT}{INDENT}const auto {never} = ::{}::never<{schema}>({WIRING});\n\
                                 {INDENT}{INDENT}return {{{never}, {never}}};\n",
                                runtime::NAMESPACE
                            ));
                    }
                }
                body
            };
            let then_body = format_arm(then_arm);
            let else_body = format_arm(else_arm);
            let pair_ty =
                format!("::std::pair<::hgraph::Port<{schema}>, ::hgraph::Port<{schema}>>");
            let lambda = format!(
                "[&]() -> {pair_ty} {{\n{INDENT}if ({tested})\n{INDENT}{{\n{then_body}{INDENT}}}\n{INDENT}else\n{INDENT}{{\n{else_body}{INDENT}}}\n}}()"
            );
            let held = super::graphs::Printer::hold(self, scope, "choice", "auto", lambda);
            Ports {
                value: format!("{held}.first"),
                reference: Some(format!("{held}.second")),
            }
        } else {
            let format_arm = |(mut body, tail): (String, Option<Ports>)| -> String {
                match tail {
                    Some(Ports { value: val, .. }) => {
                        body.push_str(&format!("{INDENT}{INDENT}return {val};\n"))
                    }
                    None => {
                        body.push_str(&format!(
                            "{INDENT}{INDENT}return ::{}::never<{schema}>({WIRING});\n",
                            runtime::NAMESPACE
                        ));
                    }
                }
                body
            };
            let then_body = format_arm(then_arm);
            let else_body = format_arm(else_arm);
            Ports::single(format!(
                "[&]() -> ::hgraph::Port<{schema}> {{\n{INDENT}if ({tested})\n{INDENT}{{\n{then_body}{INDENT}}}\n{INDENT}else\n{INDENT}{{\n{else_body}{INDENT}}}\n}}()"
            ))
        }
    }

    /// CTRL-1, SVC-23: evaluate the marker in the ordinary arm itself.
    /// A captured connection excluded by that choice is no input.
    pub(super) fn read_capture(&self, local: usize, port: String) -> String {
        if let Some(context) = &self.temporal
            && context.traced_inputs.contains(&local)
        {
            format!("::hglrt::services::SelectionReads::read({local}, {port})")
        } else {
            port
        }
    }

    /// CTRL-14: mark a write only after the right side and both routes
    /// have been evaluated, so they can still read the incoming binding.
    pub(super) fn replace_capture(&self, local: usize) -> String {
        if self
            .temporal
            .as_ref()
            .is_some_and(|context| context.traced_inputs.contains(&local))
        {
            format!("::hglrt::services::SelectionReads::replace({local}); ")
        } else {
            String::new()
        }
    }

    /// Prints `selection` as hgraph's `switch_` over its key, with a child
    /// graph for each branch, each giving a connection of its result, or
    /// nothing (CTRL-3). The struct that wires it is written into the
    /// graph's struct; gives the call of its `wire_`, or `None` where
    /// something is not written yet, which is reported.
    ///
    /// Each connection the branches take is an input of every branch,
    /// given to `switch_` whole (CTRL-7); each ordinary value is its
    /// configuration, an `hgraph::Scalar`, given where it is compiled, with
    /// the graph around it (FN-3). `printer` has the producers of the key.
    pub(super) fn selection(
        &mut self,
        scope: &mut Scope,
        printer: &mut Printer,
        selection: &Selection,
    ) -> Option<String> {
        let program = self.program;
        let locals = &scope.body.locals;
        let (at, what) = (selection.at, selection.form.keyword());
        let (inputs, configured) = (&selection.captures.inputs, &selection.captures.configured);
        // Each branch's key as C++: a condition's value, or a `case`'s label.
        let mut labels = Vec::with_capacity(selection.branches.len());
        for branch in &selection.branches {
            labels.push(match &branch.key {
                Key::Condition(value) => Some(value.to_string()),
                Key::Label(label, _) => Some(self.expression(scope, label)),
                Key::Default | Key::Unmatched => None,
            });
        }
        if let Some(name) = self.configured_capability(scope, configured) {
            self.unsupported(
                at,
                &super::reasons::CHILD_CAPABILITY
                    .text
                    .replace("{name}", &name),
            );
            return None;
        }
        // What each is in the C++ written: the key's schema and type, each
        // input's schema, each configuration's type, and the result's
        // schema.
        let key_schema = self.temporal_schema(&selection.key_ty, selection.key_at)?;
        let key_type = self.written_type(&selection.key_ty, selection.key_at)?;
        // ERR-7: a branch takes each connection it reads of a `capture`, with
        // the type of that connection, and not the whole.
        let whole = |local: &usize| selection.fields.iter().all(|f| f.capture != *local);
        let inputs: Vec<usize> = inputs.iter().copied().filter(whole).collect();
        let inputs = &inputs;
        // TIME-9a.1: a selection that takes or gives a connection with a plain
        // abstract struct in it keeps what it was given (`GivenBranches`).
        let keeps = |emitter: &Self, ty: &Type| emitter.keeps_given(ty);
        let given = inputs
            .iter()
            .any(|&local| scope.casts.contains(&local) || keeps(self, &locals[local].ty))
            || selection.fields.iter().any(|field| keeps(self, &field.ty))
            || selection
                .gives
                .iter()
                .any(|output| keeps(self, output.ty(locals)));
        // Of what a branch gives the statements after it too (CTRL-14).
        let mut settles = selection.shared.iter().flat_map(|shared| &shared.settles);
        let unsettled = settles.any(|&local| !self.plain_abstract(&locals[local].ty));
        if let Some(shared) = &selection.shared {
            self.control
                .settles
                .insert(shared.mark, shared.settles.clone());
        }
        if unsettled {
            return Some(self.missing_reason(at, &reasons::PLAIN_ABSTRACT));
        }
        // EXPR-34.9: carry presence as configuration and the original
        // connection as a port. A partial success needs no whole read.
        let mut casts = Vec::new();
        let mut ports = Vec::new();
        for &local in inputs {
            let mut ty = &locals[local].ty;
            let mut name = scope.local(local);
            if scope.casts.contains(&local)
                && let Type::Nullable(inner) = ty
            {
                ty = inner;
                name = names::temporary("payload", local);
                casts.push((local, names::temporary("present", local)));
            }
            let schema = self.temporal_schema(ty, locals[local].at)?;
            ports.push((name, schema));
        }
        let mut scalars = Vec::new();
        for &local in configured {
            let written = self.written_type(&locals[local].ty, locals[local].at)?;
            scalars.push((local, scope.local(local), written));
        }
        let schemas: Vec<_> = selection
            .gives
            .iter()
            .map(|output| self.temporal_schema(output.ty(locals), at))
            .collect::<Option<_>>()?;
        // CTRL-4: a structural bundle keeps a port of each field's own schema.
        let mut structs = String::new();
        let output = match schemas.as_slice() {
            [] => None,
            [schema] => Some(schema.clone()),
            _ => {
                let fields: Vec<_> = schemas
                    .iter()
                    .enumerate()
                    .map(|(i, schema)| format!("::hgraph::Field<\"{i}\", {schema}>"))
                    .collect();
                structs.push_str(&format!(
                    "{INDENT}using outputs_ = ::hgraph::UnNamedTSB<{}>;\n\n",
                    fields.join(", ")
                ));
                Some("outputs_".to_string())
            }
        };
        let returns = match &output {
            Some(schema) => format!("::hgraph::Port<{schema}>"),
            None => "void".to_string(),
        };
        let number = self.temporary();
        let name = names::temporary("switch", number);
        let line = self.line_of(at);
        let label = names::string(&format!(
            "{}:{what} on line {line}",
            program.modules[self.module].path
        ));
        // CTRL-2, TIME-10, FN-16: preserve `REF<S>` on captured inputs that
        // may flow to a `REF` input inside a branch or forwarding graph, and
        // append a separate reference slot when the same input is also projected.
        let switch_refs = self.preserved_switch_references(scope.body, selection);
        let dual_ports: Vec<(usize, String, String)> = inputs
            .iter()
            .zip(&ports)
            .filter(|(local, _)| switch_refs.needs_dual_route(**local))
            .map(|(local, (_, schema))| (*local, names::temporary("ref", *local), schema.clone()))
            .collect();
        let mut fields = Vec::new();
        for field in &selection.fields {
            fields.push(self.branch_field(scope, &switch_refs, field, at)?);
        }
        let field_ports: Vec<String> = fields
            .iter()
            .flat_map(|field| field.slots.iter().map(move |slot| (field, slot)))
            .map(|(field, slot)| {
                let (schema, name) = (&field.schema, &slot.name);
                format!("[[maybe_unused]] ::hgraph::Port<{schema}> {name}")
            })
            .collect();
        // SVC-13: the children that hold a client of a service.
        let holds = self.holds(at, &[ChildKind::If, ChildKind::Switch]);

        // FN-3, SVC-23, SVC-39: wiring settles the ordinary choices of every
        // branch, so what they read is known once all are composed.
        // SVC-40: a temporal branch may make an ordinary choice before
        // reading a member. Propagate only the reads its wiring reaches.
        let members: Vec<_> = inputs
            .iter()
            .filter_map(|local| {
                scope
                    .channel_members
                    .get(local)
                    .map(|sites| (*local, sites.clone()))
            })
            .collect();
        let mut traced = Vec::new();
        if self.trace_captures
            || !members.is_empty()
            || self
                .temporal
                .as_ref()
                .is_some_and(|context| !context.traced_inputs.is_empty())
        {
            traced.clone_from(inputs);
            // ERR-7: so are the connections that the branches take of a capture.
            traced.extend(fields.iter().map(|field| field_read(locals, field.key)));
        }
        self.piece.services |= !traced.is_empty();
        // The branches, each a child graph.
        let mut compiled = Vec::new();
        // What wires each branch a first time, up to what follows them.
        let mut rehearsed = Vec::new();
        let mut fallback = None;
        for (position, (branch, case)) in selection.branches.iter().zip(&labels).enumerate() {
            let graph = names::temporary("branch", position);
            let mut parameters = vec![format!("[[maybe_unused]] ::hgraph::Wiring& {WIRING}")];
            let takes_key = matches!(branch.key, Key::Unmatched);
            if takes_key {
                // CTRL-2, CTRL-6: only a present key can fail to match.
                parameters.push(format!(
                    "::hgraph::Port<::hgraph::TS<::hgraph::Optional<{key_type}>>> key_"
                ));
            }
            let demand = &switch_refs.branches[position];
            let mut ref_bindings = Vec::new();
            let mut branch_ref_ports = std::collections::BTreeMap::new();
            for (&local, (port, schema)) in inputs.iter().zip(&ports) {
                if switch_refs.needs_dual_route(local) && demand.get(local) != Demand::Projected {
                    let value_param = names::temporary("value", local);
                    let ref_port = names::temporary("ref", local);
                    parameters.push(format!(
                        "[[maybe_unused]] ::hgraph::Port<{schema}> {value_param}"
                    ));
                    ref_bindings.push((local, port.clone(), ref_port, schema.clone()));
                } else {
                    parameters.push(format!("[[maybe_unused]] ::hgraph::Port<{schema}> {port}"));
                    if switch_refs.needs_dual_route(local) {
                        branch_ref_ports.insert(local, names::temporary("ref", local));
                    }
                }
            }
            for (_, ref_port, schema) in &dual_ports {
                parameters.push(format!(
                    "[[maybe_unused]] ::hgraph::Port<{schema}> {ref_port}"
                ));
            }
            parameters.extend_from_slice(&field_ports);
            for (local, scalar, written) in &scalars {
                // FN-1: as hgraph holds a configuration (`configuration`).
                let held = super::configuration::held(program, &locals[*local].ty, written);
                let parameter = if branch.declares.contains(local) {
                    names::temporary("configuration", *local)
                } else {
                    scalar.clone()
                };
                parameters.push(format!(
                    "[[maybe_unused]] ::hgraph::Scalar<{}, {held}> {parameter}",
                    scope.scalar_label(*local)
                ));
            }
            for (_, flag) in &casts {
                parameters.push(format!(
                    "[[maybe_unused]] ::hgraph::Scalar<\"{flag}\", bool> {flag}"
                ));
            }
            let body = self.branch_body(
                scope,
                branch,
                at,
                &key_type,
                output.as_deref(),
                &schemas,
                &ref_bindings,
                &branch_ref_ports,
                demand,
                inputs,
                &fields,
                &traced,
            )?;
            let comment = match &branch.key {
                Key::Condition(value) => {
                    format!("The branch selected while the condition is `{value}`.")
                }
                Key::Label(case, _) => {
                    format!(
                        "The branch of the `case` on line {}.",
                        self.line_of(case.at)
                    )
                }
                Key::Default => {
                    "The branch of `default`, which a value no case has selects.".to_string()
                }
                Key::Unmatched => {
                    "The branch a value no case has selects: it fails (CTRL-6).".to_string()
                }
            };
            structs.push_str(&format!(
                "{INDENT}// {comment}\n{INDENT}struct {graph}\n{INDENT}{{\n\
                 {INDENT}{INDENT}static constexpr auto name = {label};\n\
                 {INDENT}{INDENT}static {returns} compose({})\n{INDENT}{INDENT}{{\n{body}{INDENT}{INDENT}}}\n{INDENT}}};\n\n",
                parameters.join(", ")
            ));
            let given_values = scalars
                .iter()
                .map(|(local, scalar, written)| {
                    super::configuration::given(program, &locals[*local].ty, written, scalar)
                })
                .chain(casts.iter().map(|(_, flag)| flag.clone()));
            let graph = match &output {
                Some(_) => graph,
                None => holds.sink_graph(&graph),
            };
            let rehearses = selection
                .shared
                .as_ref()
                .is_some_and(|shared| shared.rehearsed)
                && !takes_key;
            // FN-3: what wires the branch, whose graph a rehearsal may already
            // have wired.
            let mut once = |wired: String| {
                if !rehearses {
                    return wired;
                }
                let index = rehearsed.len();
                let call = format!("continued_.branch({index}, [&] {{ return {wired}; }})");
                rehearsed.push(wired);
                call
            };
            if given {
                // TIME-9a.1: composed before any is closed, so that what they
                // give says which struct the selection has.
                let scalars: Vec<_> = given_values.collect();
                let (of, taken) = if rehearses {
                    let open = format!("branches_.open<{graph}>({})", scalars.join(", "));
                    (String::new(), format!(", {}", once(open)))
                } else {
                    let taken = scalars.iter().map(|value| format!(", {value}"));
                    (format!("<{graph}>"), taken.collect())
                };
                compiled.push(match case {
                    Some(case) => format!(
                        "branches_.add{of}(::hgraph::Value{{static_cast<{key_type}>({case})}}{taken})"
                    ),
                    None => format!("branches_.otherwise{of}({takes_key}{taken})"),
                });
                continue;
            }
            // CTRL-2, EXPR-9, EXPR-15: a branch has an input at each position of
            // a connection made of separate ones. The one that fails takes the
            // key first and reads no other input.
            let (compile, inputs) = if takes_key {
                ("compile_child", "::hglrt::Calls::inputs(inputs_, true)")
            } else {
                ("compile_branch", "shaped_")
            };
            let mut arguments = vec![WIRING.to_string(), inputs.to_string()];
            arguments.extend(given_values);
            let arguments = arguments.join(", ");
            let graph_call = once(format!("::hglrt::{compile}<{graph}>({arguments})"));
            match (&branch.key, case) {
                // CTRL-6: "Switch labels are typed source constants ...
                // compared by resolved value": hgraph's `switch_` selects
                // the first branch whose key equals the selector's value.
                (Key::Condition(_) | Key::Label(..), Some(case)) => compiled.push(format!(
                    "::hgraph::SwitchBranchGraph{{::hgraph::Value{{static_cast<{key_type}>({case})}}, {graph_call}}}"
                )),
                (Key::Unmatched, _) => {
                    fallback = Some(format!("::hgraph::SwitchBranchGraph{{{{}}, {graph_call}, true}}"))
                }
                _ => fallback = Some(format!("::hgraph::SwitchBranchGraph{{{{}}, {graph_call}}}")),
            }
        }
        // Its `wire_`, given the key, the connections the branches take and
        // the values they are configured with.
        let mut parameters = vec![
            format!("::hgraph::Wiring& {WIRING}"),
            format!("::hgraph::Port<{key_schema}> key_"),
        ];
        for (port, schema) in &ports {
            parameters.push(format!("[[maybe_unused]] ::hgraph::Port<{schema}> {port}"));
        }
        for (_, ref_port, schema) in &dual_ports {
            parameters.push(format!(
                "[[maybe_unused]] ::hgraph::Port<{schema}> {ref_port}"
            ));
        }
        parameters.extend(field_ports);
        for (local, _) in &members {
            parameters.push(format!(
                "const ::hglrt::channels::CallSites& member_{local}_"
            ));
        }
        for (local, scalar, written) in &scalars {
            let taken = super::values::parameter_type(program, &locals[*local].ty, false, written);
            parameters.push(format!("[[maybe_unused]] {taken} {scalar}"));
        }
        for (_, flag) in &casts {
            parameters.push(format!("bool {flag}"));
        }
        let deeper = INDENT.repeat(2);
        let mut wiring = String::new();
        if let Some(Shared { mark, .. }) = &selection.shared {
            // FN-3, CTRL-5: each ordinary call is made once, those of the
            // branches before those of what follows.
            wiring.push_str(&format!(
                "{deeper}::{}::SharedContinuation continued_{{{}}};\n",
                runtime::NAMESPACE,
                mark.span.start
            ));
        }
        if holds.any() {
            // SVC-13: what `holding` below finds is what these children hold.
            let library = super::services::LIBRARY;
            wiring.push_str(&format!("{deeper}const {library}::Children children_;\n"));
        }
        let rehearse = |wiring: &mut String| {
            for call in &rehearsed {
                wiring.push_str(&format!(
                    "{deeper}continued_.rehearse([&] {{ return {call}; }});\n"
                ));
            }
        };
        // FN-3: keep a result-bearing selection whose children hold a sink
        // with one passive no-output reader in the enclosing graph.
        let holds_sink = selection
            .branches
            .iter()
            .any(|branch| self.holds_sink_for(&branch.body));
        // CTRL-7: branches need the original input shapes during composition.
        // SVC-23, SVC-39: filter the sources only after every branch
        // (including the fallback) has recorded its reads.
        let inherited = self.temporal.as_ref()?.traced_inputs.clone();
        let mut erased = Vec::new();
        let mut taken = vec![WIRING.to_string()];
        let mut filter = String::new();
        let routes = inputs.iter().zip(&ports).map(|(&local, (port, schema))| {
            let preserve =
                switch_refs.preserved.contains(&local) && !switch_refs.projected.contains(&local);
            (local, port, schema, preserve)
        });
        let dual = dual_ports
            .iter()
            .map(|(local, port, schema)| (*local, port, schema, true));
        // ERR-7: the connections of captures follow every other input.
        let slots = fields.iter().flat_map(|field| {
            let read = field_read(locals, field.key);
            let slots = field.slots.iter();
            slots.map(move |slot| (read, &slot.name, &field.schema, slot.preserved))
        });
        let taken_ports = routes.chain(dual).chain(slots);
        for (index, (local, port, schema, preserve)) in taken_ports.enumerate() {
            if given {
                taken.push(if preserve {
                    self.reference_port(schema, port)
                } else {
                    port.clone()
                });
            } else {
                let source = if preserve {
                    self.preserved_port(schema, port)
                } else {
                    format!("{port}.erased()")
                };
                erased.push(source);
            }
            if traced.contains(&local) {
                let outer = if inherited.contains(&local) {
                    ", true"
                } else {
                    ""
                };
                let silent = format!("::{}::never<{schema}>({WIRING})", runtime::NAMESPACE);
                let silent = if preserve {
                    self.preserved_port(schema, &silent)
                } else {
                    format!("{silent}.erased()")
                };
                let replace = if given {
                    format!("branches_.replace_source({index}, {silent})")
                } else {
                    format!("shaped_.sources[{index}] = {silent}")
                };
                filter.push_str(&format!(
                    "{deeper}if (!reads_.input({local}{outer})) {replace};\n"
                ));
            }
        }
        if !traced.is_empty() {
            let force = if members.is_empty() { "" } else { "{true}" };
            wiring.push_str(&format!(
                "{deeper}::hglrt::services::SelectionReads reads_{force};\n"
            ));
            for (local, _) in &members {
                filter.push_str(&format!(
                    "{deeper}if (reads_.input({local})) member_{local}_.note_read();\n"
                ));
            }
        }
        if given {
            let nothing = format!("{}::Nothing", super::services::LIBRARY);
            let form = output
                .as_deref()
                .unwrap_or(if holds.any() { &nothing } else { "void" });
            wiring.push_str(&format!(
                "{deeper}::{}::GivenBranches<{}{}> branches_{{{}}};\n",
                runtime::NAMESPACE,
                form,
                // CTRL-14: each of several connections has its own sample.
                if schemas.len() > 1 { ", true" } else { "" },
                taken.join(", ")
            ));
            if holds.any() {
                // SVC-13: name the switch itself before sampling its outputs.
                let hold = if output.is_some() {
                    holds.named("result_".into())
                } else {
                    holds.sink("result_", form)
                };
                wiring.push_str(&format!(
                    "{deeper}branches_.on_selection = [&](const auto& result_) {{ {hold}; }};\n"
                ));
            }
            rehearse(&mut wiring);
            for graph in &compiled {
                wiring.push_str(&format!("{deeper}{graph};\n"));
            }
            wiring.push_str(&filter);
            let select = match selection.form {
                Form::If => "if_",
                Form::Switch => "switch_",
            };
            let returns = if output.is_none() && holds.any() {
                ""
            } else {
                "return "
            };
            wiring.push_str(&format!(
                "{deeper}{returns}branches_.{select}(key_, {holds_sink});\n"
            ));
        } else {
            let qualifier = if traced.is_empty() { "const " } else { "" };
            wiring.push_str(&format!(
                "{deeper}const ::std::array<::hgraph::WiringPortRef, {}> inputs_{{{}}};\n",
                erased.len(),
                erased.join(", ")
            ));
            // One input list for a selection with a result and for one without.
            wiring.push_str(&format!(
                "{deeper}{qualifier}auto shaped_ = ::{}::branch_inputs(inputs_);\n\
                 {deeper}::std::vector<::hgraph::SwitchBranchGraph> branches_;\n",
                runtime::NAMESPACE
            ));
            rehearse(&mut wiring);
            for graph in &compiled {
                wiring.push_str(&format!("{deeper}branches_.push_back({graph});\n"));
            }
            if !traced.is_empty()
                && let Some(graph) = &mut fallback
            {
                wiring.push_str(&format!("{deeper}auto fallback_ = {graph};\n"));
                *graph = "::std::move(fallback_)".to_string();
            }
            wiring.push_str(&filter);
            let key = match selection.form {
                Form::If => "key_.erased()",
                Form::Switch => "key_",
            };
            let mut arguments = format!("{WIRING}, {key}, shaped_.sources, ::std::move(branches_)");
            if let Some(fallback) = &fallback {
                arguments.push_str(&format!(", {fallback}"));
            }
            let selected = |schema: &str| {
                let select = if selection.form == Form::If {
                    format!("::hglrt::if_<{schema}>")
                } else {
                    format!("::hglrt::switch_<{schema}>")
                };
                format!("::hgraph::Port<void>{{{WIRING}, {select}({arguments})}}.as<{schema}>()")
            };
            // CTRL-14: each of several connections has its own sample.
            let sampled = match schemas.len() {
                1 => "selected_result",
                _ => "selected_results",
            };
            match &output {
                // CTRL-13: a reader outside samples the result as a branch is
                // selected, also where the next branch gives the same endpoint.
                Some(schema) => {
                    let keep = if holds_sink {
                        format!(
                            "{deeper}::{}::keep({WIRING}, selected_);\n",
                            runtime::NAMESPACE
                        )
                    } else {
                        String::new()
                    };
                    wiring.push_str(&format!(
                        "{deeper}const auto selected_ = {};\n\
                     {keep}\
                     {deeper}return ::{}::{sampled}({WIRING}, key_, selected_);\n",
                        holds.named(selected(schema)),
                        runtime::NAMESPACE
                    ));
                }
                None if holds.any() => {
                    let nothing = format!("{}::Nothing", super::services::LIBRARY);
                    let sink = holds.sink(&selected(&nothing), &nothing);
                    wiring.push_str(&format!("{deeper}{sink};\n"));
                }
                None => {
                    let select = if selection.form == Form::If {
                        "::hglrt::if_sink_"
                    } else {
                        "::hglrt::switch_<void>"
                    };
                    wiring.push_str(&format!("{deeper}{select}({arguments});\n"));
                }
            }
        }
        let text = format!(
            "// The `{what}` on line {line} over a connection (CTRL-2, CTRL-13 to CTRL-15): a child\n\
             // graph for each branch, of which hgraph's `switch_` runs the one selected.\n\
             struct {name}\n{{\n{structs}\
             {INDENT}static {returns} wire_({})\n{INDENT}{{\n{wiring}{INDENT}}}\n}};\n",
            parameters.join(", ")
        );
        if let Some(context) = self.temporal.as_mut() {
            context.lifted.push(text);
        }
        // The call: the key, then each input and each configuration as the
        // graph being written has them.
        let key_port = printer
            .operand(self, scope, &selection.key)
            .unwrap_or_else(|| "0".into());
        // C++ call arguments can be evaluated in either order. If computing
        // the key runs statements, take the captured ports after those run.
        let key_arg = if selection.key_assigns {
            Printer::hold(self, scope, "key", "auto", key_port)
        } else {
            key_port
        };
        let mut given = vec![WIRING.to_string(), key_arg];
        for (local, (port, schema)) in inputs.iter().zip(&ports) {
            if scope.casts.contains(local) {
                let cast = scope.local(*local);
                given.push(format!(
                    "{cast}.present() ? {cast}.value() : ::hglrt::never<{schema}>({WIRING})"
                ));
                continue;
            }
            let preserve = switch_refs.preserved.contains(local);
            let route = if preserve && !switch_refs.projected.contains(local) {
                scope.ref_ports.get(local).unwrap_or(port)
            } else {
                port
            };
            // Nested selections report only the inputs they take.
            given.push(if traced.contains(local) {
                route.clone()
            } else {
                self.read_capture(*local, route.clone())
            });
        }
        for (local, _, _) in &dual_ports {
            given.push(
                scope
                    .ref_ports
                    .get(local)
                    .cloned()
                    .unwrap_or_else(|| scope.local(*local)),
            );
        }
        for field in &fields {
            let read = field_read(locals, field.key);
            given.extend(field.slots.iter().map(|slot| {
                if traced.contains(&read) {
                    slot.given.clone()
                } else {
                    self.read_capture(read, slot.given.clone())
                }
            }));
        }
        given.extend(members.into_iter().map(|(_, sites)| sites));
        for &local in configured {
            let read = Expr {
                kind: ExprKind::Local(local),
                ty: locals[local].ty.clone(),
                at,
                category: ValueCategory::Value,
                widened: false,
            };
            given.push(self.expression(scope, &read));
        }
        for (local, _) in casts {
            given.push(format!("{}.present()", scope.local(local)));
        }
        let call = format!("{name}::wire_({})", given.join(", "));
        Some(match selection.gives.as_slice() {
            [] | [Output::Value { .. }] => call,
            [Output::Returned(_)]
                if self
                    .temporal
                    .as_ref()
                    .is_some_and(|context| context.routes_return) =>
            {
                // FN-16: a selection gives one route; return it as both.
                format!("return {}", super::graphs::same_routes(&call))
            }
            [Output::Returned(_)] => format!("return {}", self.branch_result(call)),
            [Output::Var(var)] => {
                let name = scope.local(*var);
                let replace = self.replace_capture(*var);
                if let Some(ref_var) = scope.ref_ports.get(var) {
                    format!("[&] {{ {name} = {call}; {ref_var} = {name}; {replace}}}()")
                } else if !replace.is_empty() {
                    format!("[&] {{ {name} = {call}; {replace}}}()")
                } else {
                    format!("{name} = {call}")
                }
            }
            outputs => {
                // EXPR-2: keep the call and its rebindings at the expression
                // site. A nested selection can itself be a call argument.
                let mut bindings = String::new();
                let mut value = String::new();
                for (index, output) in outputs.iter().enumerate() {
                    let field = format!("::hglrt::selection_field<{index}>(selected_)");
                    match output {
                        Output::Var(var) => {
                            let name = scope.local(*var);
                            bindings.push_str(&format!("{name} = {field}; "));
                            if let Some(ref_var) = scope.ref_ports.get(var) {
                                bindings.push_str(&format!("{ref_var} = {name}; "));
                            }
                            bindings.push_str(&self.replace_capture(*var));
                        }
                        Output::Value { .. } => value = format!("return {field}; "),
                        Output::Returned(_) => {
                            unreachable!("a returning selection has a single output")
                        }
                    }
                }
                format!("[&] {{ const auto selected_ = {call}; {bindings}{value}}}()")
            }
        })
    }

    /// ERR-7, CTRL-2: how the branches of a selection take `field`, a
    /// connection of a `capture` in the graph around. The capture stays there.
    /// A `.value` that may reach a `ref` reader keeps its designation, on a
    /// port of its own where a branch also projects it, as any other input
    /// does (TIME-10, FN-16).
    fn branch_field(
        &mut self,
        scope: &Scope,
        routes: &SwitchReferences,
        field: &CapturedField,
        at: Location,
    ) -> Option<BranchField> {
        let schema = self.temporal_schema(&field.ty, at)?;
        let key = (field.capture, field.error);
        let outer = match scope.captured_fields.get(&key) {
            Some(ports) => ports.clone(),
            None => {
                let read = if field.error {
                    "captured_error"
                } else {
                    "captured_value"
                };
                let (library, capture) = (runtime::NAMESPACE, scope.local(field.capture));
                Ports::single(format!("::{library}::{read}({capture})"))
            }
        };
        let designation = outer.reference.unwrap_or_else(|| outer.value.clone());
        let preserved = !field.error && routes.preserved.contains(&field.capture);
        let name = names::temporary("field", self.temporary());
        let mut ports = Ports::single(name.clone());
        let mut slots = Vec::new();
        if !preserved || routes.projected.contains(&field.capture) {
            slots.push(FieldSlot {
                preserved: false,
                name,
                given: outer.value,
            });
            if preserved {
                let reference = names::temporary("ref_field", self.temporary());
                slots.push(FieldSlot {
                    preserved: true,
                    name: reference.clone(),
                    given: designation,
                });
                ports.reference = Some(reference);
            }
        } else {
            slots.push(FieldSlot {
                preserved: true,
                name,
                given: designation,
            });
        }
        Some(BranchField {
            key,
            schema,
            ports,
            slots,
        })
    }

    /// [`Self::preserved_port`], a source, as a port.
    fn reference_port(&self, schema: &str, port: &str) -> String {
        erased_port(&self.preserved_port(schema, port))
    }

    /// The statements of the child graph `branch`'s `compose`, which takes
    /// the connections and the configurations of `selection`, and gives a
    /// connection of its result or nothing. `key` is the selector's C++
    /// type and the result's schema. `None` where something is not written
    /// yet, which is reported.
    #[allow(clippy::too_many_arguments)]
    fn branch_body(
        &mut self,
        scope: &mut Scope,
        branch: &Branch,
        at: Location,
        key_type: &str,
        output: Option<&str>,
        schemas: &[String],
        ref_bindings: &[(usize, String, String, String)],
        branch_ref_ports: &std::collections::BTreeMap<usize, String>,
        demand: &RouteDemands,
        inputs: &[usize],
        fields: &[BranchField],
        traced: &[usize],
    ) -> Option<String> {
        let indent = INDENT.repeat(3);
        let locals = &scope.body.locals;
        if let Key::Unmatched = branch.key {
            let site = if self.position.is_some() {
                format!(", {}", self.source_location(at))
            } else {
                String::new()
            };
            let text = match output {
                Some(schema) => format!(
                    "{indent}return ::{}::unmatched<{key_type}, {schema}>({WIRING}, key_{site});\n",
                    runtime::NAMESPACE
                ),
                None => format!(
                    "{indent}::{}::unmatched_sink<{key_type}>({WIRING}, key_{site});\n",
                    runtime::NAMESPACE
                ),
            };
            return Some(text);
        }
        let mut text = String::new();
        for &(local, ref port, ref ref_port, ref schema) in ref_bindings {
            // Branches that do not project a dual-routed input bind its name
            // directly to the reference route; keep `var` bindings mutable
            // (CTRL-2, CTRL-14, TIME-10, FN-16).
            let qualifier = if locals[local].kind == LocalKind::Var {
                ""
            } else {
                "const "
            };
            text.push_str(&format!(
                "{indent}[[maybe_unused]] {qualifier}::hgraph::Port<{schema}> {port} = {ref_port};\n"
            ));
        }
        // FN-9: the outer names of the run's store.
        for &store in &branch.body.captures.stores {
            text.push_str(&super::store::binding(&indent, &scope.local(store)));
        }
        for &var in &branch.declares {
            let local = &locals[var];
            let name = scope.local(var);
            let declaration = if self.role(var) == Role::Connection {
                let schema = self.temporal_schema(&local.ty, local.at)?;
                format!("::hgraph::Port<{schema}> {name}{{}}")
            } else if branch.body.captures.configured.contains(&var) {
                let parameter = names::temporary("configuration", var);
                let initial = super::configuration::read(self.program, &local.ty, &parameter);
                format!("auto {name} = {initial}")
            } else {
                let ty = self.written_type(&local.ty, local.at)?;
                format!("{ty} {name}{{}}")
            };
            text.push_str(&format!("{indent}[[maybe_unused]] {declaration};\n"));
        }
        // The branch's own context: its connections are those of the
        // graph it is written in, and each value it is configured with is
        // its `hgraph::Scalar`, read as `configuration` holds it.
        let outer = self.temporal.as_ref()?;
        let mut context = Context::new(Kind::Graph, locals.len(), scope.local_names.clone());
        context.roles = outer.roles.clone();
        for &local in &branch.body.captures.configured {
            context.roles[local] = if branch.declares.contains(&local) {
                Role::Plain
            } else {
                Role::Config
            };
        }
        if let [output] = branch.body.gives.as_slice() {
            context.result = Some(output.ty(locals).clone());
        }
        context.selection_branch = true;
        context.traced_inputs = traced.to_vec();
        let mut branch_scope = Scope::child(self.program, scope);
        for &local in inputs {
            if scope.casts.contains(&local) {
                branch_scope.casts.insert(local);
                let payload = names::temporary("payload", local);
                let flag = names::temporary("present", local);
                let name = scope.local(local);
                text.push_str(&format!("{indent}[[maybe_unused]] const auto {name} = ::hglrt::branch_cast({payload}, {flag}.value());\n"));
            }
        }
        for (&local, ref_port) in branch_ref_ports {
            branch_scope.ref_ports.insert(local, ref_port.clone());
        }
        for field in fields {
            let ports = field.ports.clone();
            branch_scope.captured_fields.insert(field.key, ports);
        }
        let apart = branch_scope.has_references();
        // Keep a mutable ref-route mirror for any connection `var` declared or
        // captured inside a projecting branch so reassignments from dual-routed
        // locals preserve their reference route (CTRL-14, TIME-10, FN-16).
        if apart {
            for &var in &branch.declares {
                if locals[var].kind == LocalKind::Var
                    && self.role(var) == Role::Connection
                    && let Some(schema) = self.temporal_schema(&locals[var].ty, locals[var].at)
                {
                    let ref_alias = names::temporary("ref_alias", self.temporary());
                    text.push_str(&format!(
                        "{indent}[[maybe_unused]] ::hgraph::Port<{schema}> {ref_alias}{{}};\n"
                    ));
                    branch_scope.ref_ports.insert(var, ref_alias);
                }
            }
            for &local in inputs {
                if locals[local].kind == LocalKind::Var
                    && !branch_ref_ports.contains_key(&local)
                    && !branch.declares.contains(&local)
                    && let Some(schema) = self.temporal_schema(&locals[local].ty, locals[local].at)
                {
                    let port = scope.local(local);
                    let ref_alias = names::temporary("ref_alias", self.temporary());
                    text.push_str(&format!(
                        "{indent}[[maybe_unused]] ::hgraph::Port<{schema}> {ref_alias} = {port};\n"
                    ));
                    branch_scope.ref_ports.insert(local, ref_alias);
                }
            }
        }
        if !traced.is_empty() {
            text.push_str(&format!(
                "{indent}::hglrt::services::SelectionReads::incoming();\n"
            ));
        }
        self.in_context(&mut context, |emitter| {
            // CTRL-4, CTRL-14: use the same demand as the captures, including
            // every output even when a multi-output tail stays in sources.
            if apart {
                branch_scope.demands.clone_from(demand);
            }
            let (wiring, body) = branch.split_wiring();
            if let Some(discarded) = &branch.discarded {
                // FN-3, CTRL-6: a return in the covered default ends only
                // its wiring. The selection still receives silent outputs.
                let result = discarded
                    .result
                    .as_ref()
                    .and_then(|ty| emitter.temporal_schema(ty, at))
                    .map_or_else(
                        || "void".to_owned(),
                        |schema| format!("::hgraph::Port<{schema}>"),
                    );
                let context = emitter.temporal.as_mut().expect("branch context");
                let saved = std::mem::replace(&mut context.result, discarded.result.clone());
                context.selection_branch = false;
                text.push_str(&format!("{indent}(void)[&]() -> {result} {{\n"));
                emitter.body(&mut branch_scope, wiring, 4, &mut text);
                text.push_str(&format!("{indent}}}();\n"));
                let context = emitter.temporal.as_mut().expect("branch context");
                context.result = saved;
                context.selection_branch = true;
            }
            let (Some(schema), Some((last, statements))) = (
                output.filter(|_| !branch.sources.is_empty()),
                body.split_last(),
            ) else {
                return emitter.body(&mut branch_scope, body, 3, &mut text);
            };
            emitter.body(&mut branch_scope, statements, 3, &mut text);
            match branch.sources.as_slice() {
                // CTRL-3: an omitted branch gives a connection that never ticks.
                [source] if last.silent(source) => text.push_str(&format!(
                    "{indent}return ::hglrt::never<{schema}>({WIRING});\n"
                )),
                // A lone result uses the usual graph return, including its
                // source line.
                [source] => {
                    emitter.returned_last(&mut branch_scope, (last, source), 3, &mut text);
                }
                _ => emitter.with_statement_prelude(
                    &mut branch_scope,
                    3,
                    &mut text,
                    |emitter, scope, text| {
                        emitter.branch_outputs(scope, (branch, last), schema, schemas, text);
                    },
                ),
            }
        });
        // What the branch wires that is a struct of its own, a lifted
        // call's node or another `switch_`'s, is written in the graph's
        // struct with the rest.
        if let Some(outer) = self.temporal.as_mut() {
            outer.lifted.append(&mut context.lifted);
        }
        Some(text)
    }

    /// CTRL-3, CTRL-4: assemble a multi-output boundary of what the `last`
    /// statement of `branch` gives. The braced children evaluate in order, so
    /// a nested value expression finishes rebinding locals before their ports
    /// are taken.
    fn branch_outputs(
        &mut self,
        scope: &mut Scope,
        (branch, last): (&Branch, &Statement),
        schema: &str,
        fields: &[String],
        text: &mut String,
    ) {
        let indent = INDENT.repeat(3);
        let mut printer = Printer::run(&last.steps, HeldInputs::default());
        let mut children = Vec::new();
        let given = branch
            .body
            .gives
            .iter()
            .any(|out| self.keeps_given(out.ty(&scope.body.locals)));
        for (index, (source, field)) in branch.sources.iter().zip(fields).enumerate() {
            let port = if last.silent(source) {
                format!("::hglrt::never<{field}>({WIRING})")
            } else {
                let port = printer
                    .operand(self, scope, source)
                    .unwrap_or_else(|| "0".into());
                Printer::hold(self, scope, "output", "auto", port)
            };
            if given {
                children.push(format!(
                    "::hglrt::branch_result({WIRING}, ::hgraph::Port<{field}>{{{port}}}, {index})"
                ));
                continue;
            }
            children.push(format!(
                "::hglrt::selection_reference(::hglrt::branch_result({WIRING}, {port}, {index})).erased()"
            ));
        }
        if given {
            text.push_str(&format!(
                "{indent}return ::hglrt::made<{schema}>({WIRING}, {});\n",
                children.join(", ")
            ));
            return;
        }
        let source = format!(
            "::hgraph::WiringPortRef::structural_source(::hgraph::schema_descriptor<{schema}>::ts_meta(), {{{}}})",
            children.join(", ")
        );
        let port = format!("::hgraph::Port<{schema}>{{{WIRING}, {source}}}");
        text.push_str(&format!("{indent}return {port};\n"));
    }
}
