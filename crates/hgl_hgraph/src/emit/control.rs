//! Control flow over connections in a graph: an `if` or a `switch` whose
//! condition or selector is a connection (CTRL-2, CTRL-3, CTRL-5,
//! CTRL-6, CTRL-13 to CTRL-15), a `for` over a connection (CTRL-7,
//! CTRL-15), and a `var` that holds a connection.
//! Part of the transpiler, the last stage; a family of the dispatch point
//! (`forms`), which writes a graph's runs of statements so that it sees
//! what follows each.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `if open { price }`, `switch route { case "left": ... }` over a connection | a struct `switch_00_` in the graph's struct, a child graph `branch_00_` in it for each branch, and its static `wire_`, which wires them with hgraph's `compiled::switch_` on the condition or the selector: `switch_00_::wire_(wiring_, open, price)`; a branch with store access or fallible ordinary composition work is compiled by its `compose` callback when selected, the others by `compile_subgraph` before the run |
//! | A connection a branch reads of the graph around it (CTRL-7: "Captured temporal connections are bound whole") | an input of every branch, in the order of the locals, given to `switch_` |
//! | An ordinary value a branch reads | an `hgraph::Scalar` of every branch, given to `compile_subgraph` |
//! | An `if` with no `else` whose value is used (CTRL-3, CTRL-13) | the branch of `false` gives `::hglrt::never<S>(wiring_)`, a connection that never ticks |
//! | Selected outer bindings and a consumed `if` value (CTRL-4, CTRL-13, CTRL-14) | one port for a single result, or a structural bundle with a typed field per connection |
//! | What a reader outside gets as a branch is selected (CTRL-13: "In that cycle the connection samples a result that holds a value") | `::hglrt::selected_result(wiring_, key_, selected_)` over what `switch_` gives, `selected_results` for several connections; in a branch, a result that may itself be selected goes through `::hglrt::branch_result`, which passes its sample on |
//! | One that assigns nothing (CTRL-3: "An outputless if has no synthetic result") | branches with no result, `compiled::switch_sink_` |
//! | A `return` in a branch (CTRL-5, CTRL-14) | each branch is its statements and then the statements after the `if` or the `switch`, where it reaches them, and the graph returns what `switch_` gives |
//! | A `switch` with no `default` (CTRL-6: "An unmatched selector uses default or fails") | a default branch given the selector, which fails as it starts (`::hglrt::unmatched`) |
//! | `var x = c`, `x = d`, with `c`, `d` connections (CTRL-14) | `::hgraph::Port<S> x = c;`, `x = d;` |
//! | `x.bid = d`, a field of a struct or a constant position of a tuple of a `var` that holds a connection, at any depth (EXPR-15) | `x = ::hglrt::replaced_field<0>(x, d);`: a new structural port of `x`'s other children and `d`, so that a `let` that took `x` before keeps what it took |
//! | Legacy changing-membership loop pending rejection (#1290, CTRL-7, CTRL-15) | `compiled::map_sink_` with a `DeferredSubGraph` composed on member entry (FN-9) |
//! | `for item in items` over a connection of `list<T, N>` (CTRL-15) | the body written `N` times, each in a block where `item` is the list's child at that position |
//!
//! hgraph's `switch_` starts the branch a key selects, stops the one
//! before, and keeps it while the key is published again as it was: a
//! branch's state is fresh each time it is selected (CTRL-2). It binds the
//! started branch's inputs in that cycle, and an input bound to a valid
//! output is then modified: the branch's nodes run once with the values
//! held. A deferred branch's configuration is captured by value, its
//! boundary describes its ports before it is selected, and its checkpoint
//! signature identifies that branch across activations. A deferred child
//! gives multiple ports through a structural reference. Its single return goes through `hglrt::selected_child_result`, whose node
//! owns the terminal even where the result passes a boundary input through
//! or has forwarding topology. So does any branch whose result is a `T?`
//! connection (TYPE-14): hgraph checks a branch's physical terminal, not a
//! widened view, and a called graph may give such a view (hgraph#2189).
//! A deferred child that gives what a selection in it gives may forward to
//! another output, so its boundary is `hglrt::forwarding_boundary_of`, which
//! says so before the child is composed (CTRL-13).
//! What the result gives while a branch is
//! selected is hgraph's, but for the sample as it is selected.
//!
//! Lowering decides the child graphs, their boundaries, continuations and
//! composition timing (`hgl_lower::selection`). This family prints them.
//!
//! An `if` over an ordinary value whose value is a connection is C++'s
//! `if`, where the graph is built (CTRL-1).
//!
//! Not written yet, and reported: a `for` over a connection of a set
//! (hgraph's `compiled::map_` makes children for the keys of a dictionary
//! or the positions of a list, and takes no set of keys alone), a loop's
//! key read other than as the argument of a temporal parameter, a
//! `return` under a branch selected at runtime in an ordinary collection loop or
//! a range with unresolved bounds, and a return inside a consumed `if` expression.

use hgl_analyser::hir::{Expr, ExprKind, Stmt, ValueCategory, walk_statement_nodes};
use hgl_analyser::{LocalKind, Type};
use hgl_diagnostics::Location;
use hgl_lower::graphs::{
    always_returns, configured, key_read_as_value, may_return, named_in, parts, returning, taken,
};
use hgl_lower::reasons as lowering;
use hgl_lower::references::{Demand, RouteDemands};
use hgl_lower::selection::{self, Branch, Key, Lowered, Output, Selection, Site, Step};
use hgl_lower::services::ChildKind;

use super::Emitter;
use super::forms::Family;
use super::graphs::{Ports, WIRING};
use super::names;
use super::nodes::{Context, Kind, Role};
use super::services::Holds;
use super::statements::Scope;
use super::values::INDENT;
use crate::runtime;

/// FN-9, CRUN-7: bind an outer store name anew when the child starts.
fn store_binding(indent: &str, name: &str) -> String {
    format!(
        "{indent}[[maybe_unused]] const ::hglrt::GlobalState {name}{{{WIRING}.global_state()}};\n"
    )
}

/// FN-9, RUN-4, CRUN-6: a deferred child outlives its parent wiring call.
/// Capture only the configurations by value, compile on the activation's live
/// wiring, and preserve the child's identity, construction phase and selection
/// time if composition fails.
/// One that `holds` a client finds the run's instances as it is composed.
pub(super) fn composer(
    graph: &str,
    identity: &str,
    scalars: impl Iterator<Item = String>,
    holds: &Holds,
) -> String {
    let mut captures = Vec::new();
    let mut given = vec![identity.to_string(), "live_".to_string()];
    for (index, value) in scalars.enumerate() {
        let name = names::temporary("configuration", index);
        captures.push(format!("{name} = {value}"));
        given.push(name);
    }
    let ns = runtime::NAMESPACE;
    let library = match holds.any() {
        true => super::services::LIBRARY.to_string(),
        false => format!("::{ns}"),
    };
    let captures = captures.join(", ");
    let given = given.join(", ");
    format!(
        "{library}::deferred_composer([{captures}](::hgraph::Wiring& live_) mutable {{ return ::{ns}::compile_deferred_subgraph<{graph}>({given}); }})"
    )
}

/// What the family keeps while it writes a graph.
#[derive(Default)]
pub(super) struct State {
    /// The locals of the graph being written that have a value where the
    /// statement being written stands: what a child graph written there
    /// may take of it (`hgl_lower::graphs::taken`).
    pub(super) bound: Vec<usize>,
    /// How many loops unrolled while the graph is built enclose what is
    /// written.
    unrolling: usize,
}

/// CTRL-11: wiring-time alternatives start from the bindings of the
/// condition and keep only those shared by all paths that continue.
#[derive(Default)]
pub(super) struct AlternativeBindings {
    common: Option<Vec<usize>>,
}

impl AlternativeBindings {
    fn include(&mut self, bound: &[usize]) {
        match &mut self.common {
            Some(common) => common.retain(|var| bound.contains(var)),
            None => self.common = Some(bound.to_vec()),
        }
    }

    /// Emit one arm without exposing its first assignments to its siblings.
    pub(super) fn arm<'p, T>(
        &mut self,
        emitter: &mut Emitter<'p>,
        continues: impl FnOnce() -> bool,
        write: impl FnOnce(&mut Emitter<'p>) -> T,
    ) -> T {
        if emitter.kind() != Some(Kind::Graph) {
            return write(emitter);
        }
        emitter.with_scoped_bindings(|emitter| {
            let result = write(emitter);
            if continues() {
                self.include(&emitter.control.bound);
            }
            result
        })
    }

    /// An omitted `else` also reaches the continuation with its input bindings.
    pub(super) fn finish(self, emitter: &mut Emitter, falls_through: bool) {
        if let Some(mut common) = self.common {
            if falls_through {
                common.retain(|var| emitter.control.bound.contains(var));
            }
            emitter.control.bound = common;
        }
    }
}

/// The control family.
pub(super) struct Control;

/// What writing a statement of a run came to.
enum Branched {
    /// It is not this family's.
    No,
    /// It is written, and the run goes on.
    Written,
    /// It is written with the statements after it, which are not written
    /// again.
    Ended,
}

impl Family for Control {
    // A graph's runs are this family's: a `return` in a branch selected
    // at runtime needs what follows it (CTRL-14), and a branch takes what
    // has a value where it is written (CTRL-7).
    fn statements(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        statements: &[Stmt],
        depth: usize,
        text: &mut String,
    ) -> bool {
        if emitter.kind() != Some(Kind::Graph) {
            return false;
        }
        // The graph's own body: its parameters have values.
        if std::ptr::eq(statements, scope.body.statements.as_slice()) {
            emitter.control.bound = (0..scope.body.locals.len())
                .filter(|&local| scope.body.locals[local].kind == LocalKind::Parameter)
                .collect();
            emitter.control.unrolling = 0;
        }
        for (index, statement) in statements.iter().enumerate() {
            let rest = &statements[index + 1..];
            // A statement written as branches has each of its lines given
            // its HGL line, as `Emitter::statement` gives a statement's.
            let mut branched = String::new();
            let written = emitter.branched(scope, statement, rest, depth, &mut branched);
            if matches!(written, Branched::No) {
                text.push_str(&branched);
            } else {
                emitter.push_stamped(scope, statement, &branched, text);
            }
            match written {
                Branched::Ended => break,
                Branched::Written => {}
                Branched::No => emitter.statement(scope, statement, depth, text),
            }
            emitter.bind_statement(statement);
        }
        true
    }
}

impl Emitter<'_> {
    /// CTRL-1, CTRL-10: the two control forms awaiting the graph walk.
    pub(super) fn composed_value(&mut self, scope: &mut Scope, value: &Expr) -> String {
        match &value.kind {
            ExprKind::If {
                condition,
                then,
                otherwise,
                ..
            } => self.composed_if(scope, value, condition, then, otherwise.as_deref()),
            ExprKind::Block { .. } => self.missing_reason(value.at, &lowering::WIRE_BLOCK),
            _ => unreachable!("lowering retains only ordinary choices and blocks"),
        }
    }

    /// Like [`Self::composed_value`], also carrying a paired reference-route
    /// expression when either branch of a wiring-time `if` selects a
    /// dual-routed `ref` port (CTRL-1, CTRL-13, FN-16, TIME-10).
    /// Each arm inherits the demand on the result, including projections.
    pub(super) fn composed_value_with_ref(
        &mut self,
        scope: &mut Scope,
        value: &Expr,
        demand: Demand,
    ) -> Ports {
        match &value.kind {
            ExprKind::If {
                condition,
                then,
                otherwise,
                ..
            } if !scope.ref_ports.is_empty() => self.composed_if_with_ref(
                scope,
                value,
                condition,
                then,
                otherwise.as_deref(),
                demand,
            ),
            _ => Ports::single(self.composed_value(scope, value)),
        }
    }

    /// Bindings established only in this path are usable while it is
    /// emitted, but do not become definite in the enclosing graph (CTRL-11).
    pub(super) fn with_scoped_bindings<T>(&mut self, write: impl FnOnce(&mut Self) -> T) -> T {
        if self.kind() != Some(Kind::Graph) {
            return write(self);
        }
        let entry = self.control.bound.clone();
        let result = write(self);
        self.control.bound = entry;
        result
    }

    /// Locals of an unrolled loop are in scope while its body is written
    /// and can be taken by a temporal branch (CTRL-7, CTRL-15, EXPR-17).
    pub(super) fn with_unrolled_bindings<T>(
        &mut self,
        names: &[usize],
        write: impl FnOnce(&mut Self) -> T,
    ) -> T {
        if self.kind() != Some(Kind::Graph) {
            return write(self);
        }
        self.with_scoped_bindings(|emitter| {
            emitter.control.bound.extend(names);
            emitter.control.unrolling += 1;
            let result = write(emitter);
            emitter.control.unrolling -= 1;
            result
        })
    }

    /// Notes what `statement` gives a value: a local declared with one,
    /// assigned, or a capability injected (FN-9).
    fn bind_statement(&mut self, statement: &Stmt) {
        let bound = match statement {
            Stmt::Declare {
                local,
                value: Some(_),
            }
            | Stmt::Assign { local, .. }
            | Stmt::Inject { local, .. } => *local,
            _ => return,
        };
        if !self.control.bound.contains(&bound) {
            self.control.bound.push(bound);
        }
    }

    /// Lowers what stands where the graph being written is, with `lower`
    /// given the [`Site`]: the locals with a value there, those that hold
    /// a connection, and the result a `return` gives.
    pub(super) fn at_site<T>(&self, scope: &Scope, lower: impl FnOnce(&Site) -> T) -> T {
        let locals = &scope.body.locals;
        let site = Site {
            program: self.program,
            instances: self.instances,
            locals,
            bound: &self.control.bound,
            is_connection: &|local| self.role(local) == Role::Connection,
            readers: self.readers,
            unrolled: self.control.unrolling > 0,
            result: self
                .temporal
                .as_ref()
                .and_then(|context| context.result.as_ref()),
        };
        lower(&site)
    }

    /// Ask lowering for the graph step at this statement. A temporal
    /// selection may take the rest of the run as its continuation.
    fn branched(
        &mut self,
        scope: &mut Scope,
        statement: &Stmt,
        rest: &[Stmt],
        depth: usize,
        text: &mut String,
    ) -> Branched {
        let ended = |ends: bool| match ends {
            true => Branched::Ended,
            false => Branched::Written,
        };
        match self.at_site(scope, |site| selection::statement(site, statement, rest)) {
            Lowered::Step { step, ends } => {
                self.with_statement_prelude(scope, depth, text, |emitter, scope, text| {
                    emitter.write_step(scope, step, depth, text);
                });
                ended(ends)
            }
            Lowered::Unwritten { unwritten, ends } => {
                // Case labels precede the branches in source order. Preserve their
                // diagnostics and dependencies even when lowering refuses the body.
                if let Stmt::Switch { cases, .. } = statement {
                    for case in cases {
                        self.expression(scope, &case.label);
                    }
                }
                self.unsupported(unwritten.at, unwritten.reason.text);
                ended(ends)
            }
            Lowered::Continued(again) => {
                self.statement(scope, &again, depth, text);
                Branched::Ended
            }
            Lowered::No => Branched::No,
        }
    }

    /// Walk adjacent HIR statements together so a return can see its
    /// continuation in a branch or composition pass (CTRL-5, CTRL-14).
    pub(super) fn write_steps(
        &mut self,
        scope: &mut Scope,
        steps: impl IntoIterator<Item = Step>,
        depth: usize,
        text: &mut String,
    ) {
        let mut run = Vec::new();
        let mut producers = Vec::new();
        for step in steps {
            match step {
                Step::Hir(statement) => run.push(statement),
                step => {
                    self.statements(scope, &run, depth, text);
                    run.clear();
                    if step.temp().is_some() {
                        producers.push(step);
                    } else if let Step::Wire(wire) = step {
                        self.wire_statement(
                            scope,
                            std::mem::take(&mut producers),
                            wire,
                            depth,
                            text,
                        );
                    } else {
                        self.write_step(scope, step, depth, text);
                    }
                }
            }
        }
        self.statements(scope, &run, depth, text);
    }

    /// Prints a step already decided by lowering.
    fn write_step(&mut self, scope: &mut Scope, step: Step, depth: usize, text: &mut String) {
        match step {
            Step::Wire(wire) => self.wire_statement(scope, vec![], wire, depth, text),
            Step::KeyedMap(_) | Step::Reduction(_) => unreachable!("a mapping supplies a temp"),
            Step::Each(each) => self.composition_loop(scope, each, depth, text),
            Step::Hir(Stmt::For {
                names,
                sequence,
                body,
                at,
            }) => self.each(scope, (&names, &sequence), &body, at, depth, text),
            Step::Hir(statement) => self.statement(scope, &statement, depth, text),
            Step::Selection(selection) => {
                if let Some(call) = self.selection(scope, selection) {
                    text.push_str(&format!("{}{call};\n", INDENT.repeat(depth)));
                }
            }
        }
    }

    /// The changing-membership HIR fallback, pending #1290.
    ///
    /// Keep this legacy sink path separate from composition loops (CTRL-7,
    /// CTRL-15). Like a result-bearing map, it binds ports whole and owns
    /// ordinary captures until each activation (FN-9, MAP-7).
    fn each(
        &mut self,
        scope: &mut Scope,
        (names, sequence): (&[usize], &Expr),
        body: &[Stmt],
        at: Location,
        depth: usize,
        text: &mut String,
    ) {
        let program = self.program;
        let locals = &scope.body.locals;
        // The key hgraph gives each child, and the member's own connection.
        let (key, member, element) = match (&sequence.ty, names) {
            (Type::Dict { value, .. }, [key, member]) => (Some(*key), *member, &**value),
            (Type::List { element, .. }, [member]) => (None, *member, &**element),
            // hgraph's `compiled::map_` makes its children for the keys of
            // a dictionary or the positions of a list it multiplexes, and
            // takes no set of keys alone.
            (Type::Set(_), _) => {
                self.unsupported(at, "a `for` over a connection of a set");
                return;
            }
            _ => {
                self.unsupported(at, "this `for`");
                return;
            }
        };
        if let Some(key) = key
            && let Some(read) = key_read_as_value(program, key, body)
        {
            self.unsupported(
                read,
                "a loop's key read other than as the argument of a temporal parameter",
            );
            return;
        }
        let mut read: Vec<usize> = Vec::new();
        let mut declared: Vec<usize> = names.to_vec();
        walk_statement_nodes(body, &mut |node| named_in(node, &mut read, &mut declared));
        let key = key.filter(|key| read.contains(key));
        let bound = self.control.bound.clone();
        let inputs = taken(locals, &bound, &[], read.clone(), &declared);
        let configured = configured(
            locals,
            |local| self.role(local) == Role::Connection,
            &read,
            &declared,
            &bound,
        );
        // FN-9, CRUN-7: a captured store alias refers to the live wiring,
        // never a configuration copied from the enclosing graph.
        let store_type = program.capability_type("global_state");
        let (stores, configured): (Vec<_>, Vec<_>) = configured
            .into_iter()
            .partition(|&local| store_type.as_ref() == Some(&locals[local].ty));
        if let Some(name) = self.configured_capability(scope, &configured) {
            self.unsupported(at, &format!("a `{name}` read in a loop's body"));
            return;
        }
        let Some(element) = self.temporal_schema(element, at) else {
            return;
        };
        let mut ports = Vec::new();
        for &local in &inputs {
            let Some(schema) = self.temporal_schema(&locals[local].ty, locals[local].at) else {
                return;
            };
            ports.push((scope.local(local), schema));
        }
        let mut scalars = Vec::new();
        for &local in &configured {
            let Some(written) = self.written_type(&locals[local].ty, locals[local].at) else {
                return;
            };
            scalars.push((local, scope.local(local), written));
        }
        // The child's parameters: the key, where the body reads it, the
        // member's connection, then what it takes.
        let mut parameters = vec![format!("[[maybe_unused]] ::hgraph::Wiring& {WIRING}")];
        if let Some(key) = key {
            let Some(schema) = self.temporal_schema(&locals[key].ty, locals[key].at) else {
                return;
            };
            parameters.push(format!(
                "[[maybe_unused]] ::hgraph::Port<{schema}> {}",
                scope.local(key)
            ));
        }
        parameters.push(format!(
            "[[maybe_unused]] ::hgraph::Port<{element}> {}",
            scope.local(member)
        ));
        for (port, schema) in &ports {
            parameters.push(format!("[[maybe_unused]] ::hgraph::Port<{schema}> {port}"));
        }
        for (local, scalar, written) in &scalars {
            // FN-1: as hgraph holds a configuration (`configuration`).
            let held = super::configuration::held(program, &locals[*local].ty, written);
            parameters.push(format!(
                "[[maybe_unused]] ::hgraph::Scalar<{}, {held}> {scalar}",
                scope.scalar_label(*local)
            ));
        }
        // The child's own context: the key and the member are connections
        // of it, and each value it is configured with its `hgraph::Scalar`.
        let Some(outer) = self.temporal.as_ref() else {
            return;
        };
        let mut context = Context::new(Kind::Graph, locals.len(), scope.local_names.clone());
        context.roles = outer.roles.clone();
        context.roles[member] = Role::Connection;
        if let Some(key) = key {
            context.roles[key] = Role::Connection;
        }
        for &local in &configured {
            context.roles[local] = Role::Config;
        }
        let mut child_bound: Vec<usize> = inputs.iter().chain(&configured).copied().collect();
        child_bound.push(member);
        child_bound.extend(key);
        let mut statements = String::new();
        for store in stores {
            statements.push_str(&store_binding(&INDENT.repeat(3), &scope.local(store)));
            child_bound.push(store);
        }
        let mut child_scope = Scope::child(program, scope);
        let before = std::mem::replace(&mut self.control.bound, child_bound);
        let unrolling = std::mem::take(&mut self.control.unrolling);
        self.in_context(&mut context, |emitter| {
            emitter.statements(&mut child_scope, body, 3, &mut statements);
        });
        self.control.bound = before;
        self.control.unrolling = unrolling;
        if let Some(outer) = self.temporal.as_mut() {
            outer.lifted.append(&mut context.lifted);
        }
        let number = self.temporary();
        let name = names::temporary("each", number);
        let line = self.line_of(at);
        let label = names::string(&format!(
            "{}:for on line {line}",
            program.modules[self.module].path
        ));
        // Its `wire_`, given the collection, the connections the child
        // takes and the values it is configured with.
        let mut wired = vec![
            format!("::hgraph::Wiring& {WIRING}"),
            "::hgraph::WiringPortRef collection_".to_string(),
        ];
        for (port, schema) in &ports {
            wired.push(format!("[[maybe_unused]] ::hgraph::Port<{schema}> {port}"));
        }
        for (local, scalar, written) in &scalars {
            let taken = super::values::parameter_type(program, &locals[*local].ty, false, written);
            wired.push(format!("[[maybe_unused]] {taken} {scalar}"));
        }
        let erased: Vec<String> = ports
            .iter()
            .map(|(port, _)| format!("{port}.erased()"))
            .collect();
        let given = scalars.iter().map(|(local, scalar, written)| {
            super::configuration::given(program, &locals[*local].ty, written, scalar)
        });
        let holds = self.holds(at, &[ChildKind::Each]);
        let child = holds.sink_graph("child_");
        let compose = composer(&child, &label, given, &holds);
        let keyed = if key.is_some() {
            "::hgraph::MapKeyArg::First"
        } else {
            "::hgraph::MapKeyArg::None"
        };
        let deeper = INDENT.repeat(2);
        let mapped = format!(
            "({WIRING}, collection_, broadcast_, ::hgraph::DeferredSubGraph{{::hgraph::boundary_of<{child}>(), {compose}, {label}}}, {keyed})"
        );
        let map = if holds.any() {
            // SVC-13: a map with no result has no node to name.
            let nothing = format!("{}::Nothing", super::services::LIBRARY);
            let schema = match &sequence.ty {
                Type::Dict { key, .. } => {
                    let Some(key) = self.written_type(key, at) else {
                        return;
                    };
                    format!("::hgraph::TSD<{key}, {nothing}>")
                }
                _ => format!("::hgraph::TSL<{nothing}>"),
            };
            holds.sink(
                &format!(
                    "::hgraph::Port<void>{{{WIRING}, ::hgraph::compiled::map_{mapped}}}.as<{schema}>()"
                ),
                &schema,
            )
        } else {
            format!("::hgraph::compiled::map_sink_{mapped}")
        };
        let struct_text = format!(
            "// The `for` on line {line} over a connection (CTRL-7, CTRL-15): a child graph for\n\
             // each member, which hgraph's `map_` runs while the member is there.\n\
             struct {name}\n{{\n\
             {INDENT}struct child_\n{INDENT}{{\n\
             {INDENT}{INDENT}static constexpr auto name = {label};\n\
             {INDENT}{INDENT}static void compose({})\n{INDENT}{INDENT}{{\n{statements}{INDENT}{INDENT}}}\n{INDENT}}};\n\n\
             {INDENT}static void wire_({})\n{INDENT}{{\n\
             {deeper}const ::std::array<::hgraph::WiringPortRef, {}> broadcast_{{{}}};\n\
             {deeper}{map};\n\
             {INDENT}}}\n}};\n",
            parameters.join(", "),
            wired.join(", "),
            erased.len(),
            erased.join(", "),
        );
        if let Some(context) = self.temporal.as_mut() {
            context.lifted.push(struct_text);
        }
        let collection = self.connection(scope, sequence, &sequence.ty);
        let mut arguments = vec![WIRING.to_string(), format!("{collection}.erased()")];
        arguments.extend(ports.iter().map(|(port, _)| port.clone()));
        for &local in &configured {
            let read = Expr {
                kind: ExprKind::Local(local),
                ty: locals[local].ty.clone(),
                at,
                category: ValueCategory::Value,
                widened: false,
            };
            arguments.push(self.expression(scope, &read));
        }
        text.push_str(&format!(
            "{}{name}::wire_({});\n",
            INDENT.repeat(depth),
            arguments.join(", ")
        ));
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

    /// The `if` `value` over the ordinary value `condition`, whose value
    /// is a connection (CTRL-1: "A wiring-time condition chooses which
    /// branch to compose"; CTRL-13: "Under a wiring-time condition ... a
    /// branch that is a connection makes it a connection of `T` that
    /// never ticks where the branch is not composed"): C++'s `if` where
    /// the graph is built, in a lambda called where it stands, each
    /// branch its statements and then its value, an ordinary value wired
    /// as a constant (FN-3).
    fn composed_if(
        &mut self,
        scope: &mut Scope,
        value: &Expr,
        condition: &Expr,
        then: &Expr,
        otherwise: Option<&Expr>,
    ) -> String {
        let (then_statements, then_value) = parts(then);
        let other = otherwise.map(parts);
        let returns = may_return(then_statements)
            || returning(then_value)
            || other.is_some_and(|(statements, value)| may_return(statements) || returning(value));
        if returns {
            return self.missing(value.at, "a `return` in an `if` whose value is used here");
        }
        let Some(schema) = self.temporal_schema(&value.ty, value.at) else {
            return "0".to_string();
        };
        let tested = self.expression(scope, condition);
        // Each branch's `return` gives the `if`'s value, from the lambda.
        let result = self
            .temporal
            .as_mut()
            .map(|context| context.result.replace(value.ty.clone()));
        let mut text =
            format!("[&]() -> ::hgraph::Port<{schema}> {{\n{INDENT}if ({tested})\n{INDENT}{{\n");
        let mut branch = |emitter: &mut Self,
                          (statements, given): (&[Stmt], Option<&Expr>),
                          text: &mut String| {
            let mut all = statements.to_vec();
            if let Some(given) = given {
                all.push(Stmt::Return {
                    value: Some(given.clone()),
                    at: given.at,
                });
            }
            emitter.statements(scope, &all, 2, text);
            if given.is_none() && !always_returns(emitter.program, &all) {
                text.push_str(&format!(
                    "{INDENT}{INDENT}return ::{}::never<{schema}>({WIRING});\n",
                    runtime::NAMESPACE
                ));
            }
        };
        let mut bindings = AlternativeBindings::default();
        bindings.arm(
            self,
            || true,
            |emitter| branch(emitter, (then_statements, then_value), &mut text),
        );
        text.push_str(&format!("{INDENT}}}\n{INDENT}else\n{INDENT}{{\n"));
        bindings.arm(
            self,
            || true,
            |emitter| branch(emitter, other.unwrap_or((&[], None)), &mut text),
        );
        bindings.finish(self, false);
        text.push_str(&format!("{INDENT}}}\n}}()"));
        if let (Some(context), Some(result)) = (self.temporal.as_mut(), result) {
            context.result = result;
        }
        text
    }

    /// Emits a wiring-time `if` that keeps both value and reference routes in
    /// a `std::pair` held once whenever either arm carries a reference route
    /// (CTRL-1, CTRL-13, FN-16, TIME-10). Falls back to a single `Port<S>`
    /// lambda when neither arm produces a separate reference route.
    fn composed_if_with_ref(
        &mut self,
        scope: &mut Scope,
        value: &Expr,
        condition: &Expr,
        then: &Expr,
        otherwise: Option<&Expr>,
        demand: Demand,
    ) -> Ports {
        let (then_statements, then_value) = parts(then);
        let other = otherwise.map(parts);
        let returns = may_return(then_statements)
            || returning(then_value)
            || other.is_some_and(|(statements, value)| may_return(statements) || returning(value));
        if returns {
            return Ports::single(self.composed_if(scope, value, condition, then, otherwise));
        }
        let Some(schema) = self.temporal_schema(&value.ty, value.at) else {
            return Ports::single("0".into());
        };
        let tested = self.expression(scope, condition);
        let result = self
            .temporal
            .as_mut()
            .map(|context| context.result.replace(value.ty.clone()));
        let render_arm = |emitter: &mut Self,
                          (statements, given): (&[Stmt], Option<&Expr>)|
         -> (String, Option<Ports>) {
            // This lambda stays inline inside the enclosing C++ function, so
            // it can read the enclosing `ref_ports` without mutating `scope`.
            let mut branch_scope =
                Scope::with_names(emitter.program, scope.body, scope.local_names.clone());
            branch_scope.ref_ports = scope.ref_ports.clone();
            // CTRL-1, CTRL-13: the enclosing branch already followed both
            // routes through this arm's tail to every consumer of the choice.
            branch_scope.demands.clone_from(&scope.demands);
            branch_scope.conditional = scope.conditional;
            let mut body = String::new();
            emitter.statements(&mut branch_scope, statements, 2, &mut body);
            let tail = if let Some(given) = given {
                let run = emitter.at_site(&branch_scope, |site| {
                    hgl_lower::wire::connection(site, given, &value.ty)
                });
                let pair = match run {
                    Ok(run) => {
                        let mut printer = super::graphs::Printer::run(
                            emitter,
                            &mut branch_scope,
                            run.steps,
                            super::graphs::HeldInputs::default(),
                        );
                        printer
                            .operand_with_demand(emitter, &mut branch_scope, &run.result, demand)
                            .unwrap_or_else(|| Ports::single("0".into()))
                    }
                    Err(error) => Ports::single(emitter.unwritten_wire(&error)),
                };
                for line in std::mem::take(&mut branch_scope.before) {
                    for part in line.lines() {
                        body.push_str(&format!("{INDENT}{INDENT}{part}\n"));
                    }
                }
                Some(pair)
            } else {
                None
            };
            (body, tail)
        };
        let mut bindings = AlternativeBindings::default();
        let mut then_arm = (String::new(), None);
        bindings.arm(
            self,
            || true,
            |emitter| then_arm = render_arm(emitter, (then_statements, then_value)),
        );
        let mut else_arm = (String::new(), None);
        bindings.arm(
            self,
            || true,
            |emitter| else_arm = render_arm(emitter, other.unwrap_or((&[], None))),
        );
        bindings.finish(self, false);
        if let (Some(context), Some(result)) = (self.temporal.as_mut(), result) {
            context.result = result;
        }
        let saw_ref = then_arm
            .1
            .as_ref()
            .is_some_and(|ports| ports.reference.is_some())
            || else_arm
                .1
                .as_ref()
                .is_some_and(|ports| ports.reference.is_some());
        if saw_ref {
            let mut format_arm = |(mut body, tail): (String, Option<Ports>),
                                  stmts: &[Stmt]|
             -> String {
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
                    None if !always_returns(self.program, stmts) => {
                        let never = names::temporary("never", self.temporary());
                        body.push_str(&format!(
                                "{INDENT}{INDENT}const auto {never} = ::{}::never<{schema}>({WIRING});\n\
                                 {INDENT}{INDENT}return {{{never}, {never}}};\n",
                                runtime::NAMESPACE
                            ));
                    }
                    None => {}
                }
                body
            };
            let then_body = format_arm(then_arm, then_statements);
            let else_stmts = other.map_or(&[][..], |(s, _)| s);
            let else_body = format_arm(else_arm, else_stmts);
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
            let format_arm =
                |(mut body, tail): (String, Option<Ports>), stmts: &[Stmt]| -> String {
                    match tail {
                        Some(Ports { value: val, .. }) => {
                            body.push_str(&format!("{INDENT}{INDENT}return {val};\n"))
                        }
                        None if !always_returns(self.program, stmts) => {
                            body.push_str(&format!(
                                "{INDENT}{INDENT}return ::{}::never<{schema}>({WIRING});\n",
                                runtime::NAMESPACE
                            ));
                        }
                        None => {}
                    }
                    body
                };
            let then_body = format_arm(then_arm, then_statements);
            let else_stmts = other.map_or(&[][..], |(s, _)| s);
            let else_body = format_arm(else_arm, else_stmts);
            Ports::single(format!(
                "[&]() -> ::hgraph::Port<{schema}> {{\n{INDENT}if ({tested})\n{INDENT}{{\n{then_body}{INDENT}}}\n{INDENT}else\n{INDENT}{{\n{else_body}{INDENT}}}\n}}()"
            ))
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
    /// configuration, an `hgraph::Scalar`, given where it is compiled. A
    /// branch that needs the live store or can fail during composition
    /// is compiled by its callback on activation (FN-9, ERR-5).
    pub(super) fn selection(&mut self, scope: &mut Scope, selection: Selection) -> Option<String> {
        let program = self.program;
        let locals = &scope.body.locals;
        let (key, at, what) = (&selection.key, selection.at, selection.form.keyword());
        let (inputs, configured) = (&selection.captures.inputs, &selection.captures.configured);
        // Each branch's key as C++: a condition's value, or a `case`'s label.
        let mut labels = Vec::with_capacity(selection.branches.len());
        for branch in &selection.branches {
            labels.push(match &branch.key {
                Key::Condition(value) => Some(value.to_string()),
                Key::Label(label) => Some(self.expression(scope, label)),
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
        let key_schema = self.temporal_schema(&key.ty, key.at)?;
        let key_type = self.written_type(&key.ty, key.at)?;
        let mut ports = Vec::new();
        for &local in inputs {
            let schema = self.temporal_schema(&locals[local].ty, locals[local].at)?;
            ports.push((scope.local(local), schema));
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
        let switch_refs = self.preserved_switch_references(scope.body, &selection);
        let dual_ports: Vec<(usize, String, String)> = inputs
            .iter()
            .zip(&ports)
            .filter(|(local, _)| switch_refs.needs_dual_route(**local))
            .map(|(local, (_, schema))| (*local, names::temporary("ref", *local), schema.clone()))
            .collect();
        // SVC-13: the children that hold a client of a service.
        let holds = self.holds(at, &[ChildKind::If, ChildKind::Switch]);
        // The branches, each a child graph.
        let mut compiled = Vec::new();
        let mut fallback = None;
        for (position, (mut branch, case)) in
            selection.branches.into_iter().zip(&labels).enumerate()
        {
            let graph = names::temporary("branch", position);
            let mut parameters = vec![format!("[[maybe_unused]] ::hgraph::Wiring& {WIRING}")];
            let takes_key = matches!(branch.key, Key::Unmatched);
            if takes_key {
                parameters.push(format!("::hgraph::Port<{key_schema}> key_"));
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
            let deferred = branch.body.built.on_activation();
            // A deferred child's declared boundary must match the terminal
            // it builds. A multi-output arm publishes a reference to the
            // separately bound fields (FN-9, CTRL-4).
            let branch_returns = if deferred && schemas.len() > 1 {
                "::hgraph::Port<::hgraph::REF<outputs_>>"
            } else {
                &returns
            };
            let (body, forwards_result) = self.branch_body(
                scope,
                &mut branch,
                &key_type,
                output.as_deref(),
                &schemas,
                &ref_bindings,
                &branch_ref_ports,
                demand,
                inputs,
            )?;
            let comment = match &branch.key {
                Key::Condition(value) => {
                    format!("The branch selected while the condition is `{value}`.")
                }
                Key::Label(case) => {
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
                 {INDENT}{INDENT}static {branch_returns} compose({})\n{INDENT}{INDENT}{{\n{body}{INDENT}{INDENT}}}\n{INDENT}}};\n\n",
                parameters.join(", ")
            ));
            let given = scalars.iter().map(|(local, scalar, written)| {
                super::configuration::given(program, &locals[*local].ty, written, scalar)
            });
            let graph = match &output {
                Some(_) => graph,
                None => holds.sink_graph(&graph),
            };
            let graph_call = if deferred {
                let signature = names::string(&format!(
                    "{}:{what} on line {line}:branch {position}",
                    program.modules[self.module].path
                ));
                let compose = composer(&graph, &signature, given, &holds);
                // CTRL-13, FN-9: hgraph composes this branch once it is
                // selected, so its boundary says before that its terminal may
                // forward. A result the `switch_` owns could not follow it.
                let boundary = if forwards_result {
                    format!("::{}::forwarding_boundary_of", runtime::NAMESPACE)
                } else {
                    "::hgraph::boundary_of".to_string()
                };
                format!("{{}}, {takes_key}, {boundary}<{graph}>(), {compose}, {signature}")
            } else {
                let mut arguments = vec![WIRING.to_string()];
                arguments.extend(given);
                format!(
                    "::hgraph::compile_subgraph<{graph}>({})",
                    arguments.join(", ")
                )
            };
            match (&branch.key, case) {
                // CTRL-6: "Switch labels are typed source constants ...
                // compared by resolved value": hgraph's `switch_` selects
                // the first branch whose key equals the selector's value.
                (Key::Condition(_) | Key::Label(_), Some(case)) => compiled.push(format!(
                    "::hgraph::SwitchBranchGraph{{::hgraph::Value{{static_cast<{key_type}>({case})}}, {graph_call}}}"
                )),
                (Key::Unmatched, _) if !deferred => {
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
        for (local, scalar, written) in &scalars {
            let taken = super::values::parameter_type(program, &locals[*local].ty, false, written);
            parameters.push(format!("[[maybe_unused]] {taken} {scalar}"));
        }
        let deeper = INDENT.repeat(2);
        let mut wiring = format!("{deeper}::std::vector<::hgraph::SwitchBranchGraph> branches_;\n");
        for graph in &compiled {
            wiring.push_str(&format!("{deeper}branches_.push_back({graph});\n"));
        }
        let mut erased: Vec<String> = inputs
            .iter()
            .zip(&ports)
            .map(|(local, (port, schema))| {
                if switch_refs.preserved.contains(local) && !switch_refs.projected.contains(local) {
                    self.preserved_port(&locals[*local].ty, schema, port.clone())
                } else {
                    format!("{port}.erased()")
                }
            })
            .collect();
        for (local, ref_port, schema) in &dual_ports {
            erased.push(self.preserved_port(&locals[*local].ty, schema, ref_port.clone()));
        }
        wiring.push_str(&format!(
            "{deeper}const ::std::array<::hgraph::WiringPortRef, {}> inputs_{{{}}};\n",
            erased.len(),
            erased.join(", ")
        ));
        let mut arguments = format!("{WIRING}, key_.erased(), inputs_, ::std::move(branches_)");
        if let Some(fallback) = &fallback {
            arguments.push_str(&format!(", {fallback}"));
        }
        let selected = |schema: &str| {
            format!(
                "::hgraph::Port<void>{{{WIRING}, ::hgraph::compiled::switch_({arguments})}}.as<{schema}>()"
            )
        };
        // CTRL-14: each of several connections has its own sample.
        let sampled = match schemas.len() {
            1 => "selected_result",
            _ => "selected_results",
        };
        match &output {
            // CTRL-13: a reader outside samples the result as a branch is
            // selected, also where the next branch gives the same endpoint.
            Some(schema) => wiring.push_str(&format!(
                "{deeper}const auto selected_ = {};\n\
                 {deeper}return ::{}::{sampled}({WIRING}, key_, selected_);\n",
                holds.named(selected(schema)),
                runtime::NAMESPACE
            )),
            None if holds.any() => {
                let nothing = format!("{}::Nothing", super::services::LIBRARY);
                let sink = holds.sink(&selected(&nothing), &nothing);
                wiring.push_str(&format!("{deeper}{sink};\n"));
            }
            None => wiring.push_str(&format!(
                "{deeper}::hgraph::compiled::switch_sink_({arguments});\n"
            )),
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
        let key_port = self.connection(scope, key, &key.ty);
        // C++ call arguments can be evaluated in either order. If computing
        // the key runs statements, take the captured ports after those run.
        let key_arg = if selection.key_assigns {
            super::graphs::Printer::hold(self, scope, "key", "auto", key_port)
        } else {
            key_port
        };
        let mut given = vec![WIRING.to_string(), key_arg];
        for (local, (port, _)) in inputs.iter().zip(&ports) {
            if switch_refs.preserved.contains(local) && !switch_refs.projected.contains(local) {
                given.push(
                    scope
                        .ref_ports
                        .get(local)
                        .cloned()
                        .unwrap_or_else(|| port.clone()),
                );
            } else {
                given.push(port.clone());
            }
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
        let call = format!("{name}::wire_({})", given.join(", "));
        // CTRL-4: every output variable now has a binding, including one
        // first assigned by all arms of this selection.
        for output in &selection.gives {
            if let Output::Var(var) = output
                && !self.control.bound.contains(var)
            {
                self.control.bound.push(*var);
            }
        }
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
            [Output::Returned(_)]
                if self
                    .temporal
                    .as_ref()
                    .is_some_and(|context| context.selection_branch && context.owns_result) =>
            {
                if let Some(context) = self.temporal.as_mut() {
                    context.forwards_result = true;
                }
                format!("return ::hglrt::deferred_branch_result({WIRING}, {call})")
            }
            [Output::Returned(_)] => format!("return {}", self.branch_result(call)),
            [Output::Var(var)] => {
                let name = scope.local(*var);
                if let Some(ref_var) = scope.ref_ports.get(var) {
                    format!("[&] {{ {name} = {call}; {ref_var} = {name}; }}()")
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

    /// The statements of the child graph `branch`'s `compose`, which takes
    /// the connections and the configurations of `selection`, and gives a
    /// connection of its result or nothing. `key` is the selector's C++
    /// type and the result's schema. With them, whether the terminal of a
    /// deferred branch may forward to another output. `None` where something is
    /// not written yet, which is reported.
    #[allow(clippy::too_many_arguments)]
    fn branch_body(
        &mut self,
        scope: &mut Scope,
        branch: &mut Branch,
        key_type: &str,
        output: Option<&str>,
        schemas: &[String],
        ref_bindings: &[(usize, String, String, String)],
        branch_ref_ports: &std::collections::BTreeMap<usize, String>,
        demand: &RouteDemands,
        inputs: &[usize],
    ) -> Option<(String, bool)> {
        let indent = INDENT.repeat(3);
        let locals = &scope.body.locals;
        if let Key::Unmatched = branch.key {
            let text = match output {
                Some(schema) => format!(
                    "{indent}return ::{}::unmatched<{key_type}, {schema}>({WIRING}, key_);\n",
                    runtime::NAMESPACE
                ),
                None => format!(
                    "{indent}::{}::unmatched_sink<{key_type}>({WIRING}, key_);\n",
                    runtime::NAMESPACE
                ),
            };
            return Some((text, false));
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
        let mut bound: Vec<usize> = branch
            .body
            .captures
            .inputs
            .iter()
            .chain(&branch.body.captures.configured)
            .copied()
            .collect();
        if branch.body.built.on_activation() {
            for &store in &branch.body.captures.stores {
                text.push_str(&store_binding(&indent, &scope.local(store)));
                bound.push(store);
            }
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
        context.owns_result = branch.body.built.on_activation();
        context.selection_branch = true;
        let mut branch_scope = Scope::child(self.program, scope);
        for (&local, ref_port) in branch_ref_ports {
            branch_scope.ref_ports.insert(local, ref_port.clone());
        }
        // Keep a mutable ref-route mirror for any connection `var` declared or
        // captured inside a projecting branch so reassignments from dual-routed
        // locals preserve their reference route (CTRL-14, TIME-10, FN-16).
        if !branch_ref_ports.is_empty() {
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
        let before = std::mem::replace(&mut self.control.bound, bound);
        self.in_context(&mut context, |emitter| {
            // A lone result uses the usual graph return, including its source
            // line and the owned terminal of a deferred branch.
            if let [Some(value)] = branch.sources.as_slice() {
                branch.body.steps.push(Step::Hir(Stmt::Return {
                    at: value.at,
                    value: Some(value.clone()),
                }));
            }
            // CTRL-4, CTRL-14: use the same demand as the captures, including
            // every output even when a multi-output tail stays in sources.
            if !branch_ref_ports.is_empty() {
                branch_scope.demands.clone_from(demand);
            }
            emitter.write_steps(&mut branch_scope, branch.body.steps.drain(..), 3, &mut text);
            if let Some(schema) = output {
                emitter.with_statement_prelude(
                    &mut branch_scope,
                    3,
                    &mut text,
                    |emitter, scope, text| {
                        emitter.branch_outputs(scope, branch, schema, schemas, text);
                    },
                );
            }
        });
        self.control.bound = before;
        // What the branch wires that is a struct of its own, a lifted
        // call's node or another `switch_`'s, is written in the graph's
        // struct with the rest.
        if let Some(outer) = self.temporal.as_mut() {
            outer.lifted.append(&mut context.lifted);
        }
        Some((text, context.forwards_result))
    }

    /// CTRL-3, CTRL-4: emit a silent value or assemble a multi-output
    /// boundary. The braced children evaluate in order, so a nested value
    /// expression finishes rebinding locals before their ports are taken.
    fn branch_outputs(
        &mut self,
        scope: &mut Scope,
        branch: &Branch,
        schema: &str,
        fields: &[String],
        text: &mut String,
    ) {
        let indent = INDENT.repeat(3);
        match branch.sources.as_slice() {
            [] | [Some(_)] => return,
            [None] => {
                text.push_str(&format!(
                    "{indent}return ::hglrt::never<{schema}>({WIRING});\n"
                ));
                return;
            }
            _ => {}
        }
        let mut children = Vec::new();
        let outputs = branch.sources.iter().zip(&branch.body.gives).zip(fields);
        for (index, ((source, output), field)) in outputs.enumerate() {
            let port = match source {
                Some(expr) => {
                    let port = self.connection(scope, expr, output.ty(&scope.body.locals));
                    super::graphs::Printer::hold(self, scope, "output", "auto", port)
                }
                None => format!("::hglrt::never<{field}>({WIRING})"),
            };
            children.push(format!(
                "::hglrt::selection_reference(::hglrt::branch_result({WIRING}, {port}, {index})).erased()"
            ));
        }
        let source = format!(
            "::hgraph::WiringPortRef::structural_source(::hgraph::schema_descriptor<{schema}>::ts_meta(), {{{}}})",
            children.join(", ")
        );
        let port = if branch.body.built.on_activation() {
            // Materialize hgraph's structural REF terminal even if the fields
            // reconstruct an input. A deferred arm must own its terminal.
            let refs = format!("::hgraph::REF<{schema}>");
            format!(
                "::hgraph::Port<{refs}>{{{WIRING}, ::hgraph::graph_wiring_detail::adapt_source_for_input({WIRING}, ::hgraph::schema_descriptor<{refs}>::ts_meta(), {source})}}"
            )
        } else {
            format!("::hgraph::Port<{schema}>{{{WIRING}, {source}}}")
        };
        text.push_str(&format!("{indent}return {port};\n"));
    }
}
