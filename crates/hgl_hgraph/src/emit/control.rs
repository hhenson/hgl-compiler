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
//! | One that assigns nothing (CTRL-3: "An outputless if has no synthetic result") | branches with no result, `compiled::switch_sink_` |
//! | A `return` in a branch (CTRL-5, CTRL-14) | each branch is its statements and then the statements after the `if` or the `switch`, where it reaches them, and the graph returns what `switch_` gives |
//! | A `switch` with no `default` (CTRL-6: "An unmatched selector uses default or fails") | a default branch given the selector, which fails as it starts (`::hglrt::unmatched`) |
//! | `var x = c`, `x = d`, with `c`, `d` connections (CTRL-14) | `::hgraph::Port<S> x = c;`, `x = d;` |
//! | `x.bid = d`, a field of a struct or a constant position of a tuple of a `var` that holds a connection, at any depth (EXPR-15) | `x = ::hglrt::replaced_field<0>(x, d);`: a new structural port of `x`'s other children and `d`, so that a `let` that took `x` before keeps what it took |
//! | `for name, price in prices`, `for item in items` over a connection of `dict<K, V>` or `list<T>` (CTRL-7, CTRL-15) | a struct `each_00_` in the graph's struct, its child graph `child_`, given the key where the body reads it, the member and what it takes, and its `wire_`, which wires it with hgraph's `compiled::map_sink_`: a child for each key or position |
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
//! or has forwarding topology. What the result gives while a branch is
//! selected is hgraph's.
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
//! key read other than as the argument of a temporal parameter, the
//! store read in a loop's body (hgraph builds a mapping child graph
//! on a wiring of its own, which neither sees nor sets the root's store),
//! an ordinary value that may fail computed in a loop's child, in a graph
//! called there at any depth, or as the default of a parameter a call there
//! leaves out (hgraph compiles every mapping child as the graph around it is
//! built, where FN-9 has its calls evaluated as the child is built), a
//! `return` under a branch selected at runtime in a loop unrolled while
//! the graph is built, and a return inside a consumed `if` expression.

use hgl_analyser::hir::{Expr, ExprKind, Stmt, ValueCategory, walk_statement_nodes};
use hgl_analyser::{LocalKind, Type};
use hgl_diagnostics::Location;
use hgl_lower::graphs::{
    always_returns, composes_store, computed_while_built, configured, key_read_as_value,
    may_return, named_in, parts, returning, taken,
};
use hgl_lower::selection::{self, Branch, Key, Lowered, Output, Selection, Site, Step};
use hgl_lower::types::fixed_list_size;

use super::Emitter;
use super::forms::Family;
use super::graphs::WIRING;
use super::names::{self, identifier};
use super::nodes::{Context, Kind, Role};
use super::statements::Scope;
use super::values::INDENT;
use crate::runtime;

/// What the family keeps while it writes a graph.
#[derive(Default)]
pub(super) struct State {
    /// The locals of the graph being written that have a value where the
    /// statement being written stands: what a child graph written there
    /// may take of it (`hgl_lower::graphs::taken`).
    bound: Vec<usize>,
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
    pub(super) fn arm<'p>(
        &mut self,
        emitter: &mut Emitter<'p>,
        continues: impl FnOnce() -> bool,
        write: impl FnOnce(&mut Emitter<'p>),
    ) {
        if emitter.kind() != Some(Kind::Graph) {
            write(emitter);
            return;
        }
        let entry = emitter.control.bound.clone();
        write(emitter);
        if continues() {
            self.include(&emitter.control.bound);
        }
        emitter.control.bound = entry;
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
                Branched::No => emitter.plain_statement(scope, statement, depth, text),
            }
            emitter.bind_statement(statement);
        }
        true
    }

    fn statement(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        statement: &Stmt,
        depth: usize,
        text: &mut String,
    ) -> bool {
        if emitter.kind() != Some(Kind::Graph) {
            return false;
        }
        let indent = INDENT.repeat(depth);
        match statement {
            // CTRL-14: "A `var` keeps the category of its first value".
            Stmt::Declare {
                local,
                value: Some(value),
            } if scope.body.locals[*local].kind == LocalKind::Var
                && emitter.role(*local) == Role::Connection =>
            {
                let declared = &scope.body.locals[*local];
                let (ty, at, name) = (declared.ty.clone(), declared.at, identifier(&declared.name));
                let port = emitter.connection(scope, value, &ty);
                if let Some(schema) = emitter.temporal_schema(&ty, at) {
                    text.push_str(&format!(
                        "{indent}[[maybe_unused]] ::hgraph::Port<{schema}> {name} = {port};\n"
                    ));
                }
                true
            }
            // A `var` declared with no value is given one on each path
            // before it is read (CTRL-14: "With none before, every branch
            // that does not return assigns it").
            Stmt::Declare { local, value: None } if emitter.role(*local) == Role::Connection => {
                let declared = &scope.body.locals[*local];
                let (ty, at, name) = (declared.ty.clone(), declared.at, identifier(&declared.name));
                if let Some(schema) = emitter.temporal_schema(&ty, at) {
                    text.push_str(&format!(
                        "{indent}[[maybe_unused]] ::hgraph::Port<{schema}> {name}{{}};\n"
                    ));
                }
                true
            }
            // A real assignment to a `let` rejects (EXPR-3): one that
            // reaches here is the binding of a case of a `switch` over
            // an ordinary value, hoisted by UNIT-12 and given its value
            // here (`statements::hoisted_body`).
            Stmt::Assign { local, value, .. } if emitter.role(*local) == Role::Connection => {
                let declared = &scope.body.locals[*local];
                let (ty, name) = (declared.ty.clone(), identifier(&declared.name));
                let port = emitter.connection(scope, value, &ty);
                text.push_str(&format!("{indent}{name} = {port};\n"));
                true
            }
            // EXPR-15: "In a graph, an assignment into a place of a `var`
            // is copy on write ... `point.x = price` rebinds `point` to a
            // new connection". The `var` is given that new port; a `let`
            // that took it before keeps the one it took.
            Stmt::AssignPlace {
                place, value, at, ..
            } if connection_root(emitter, place).is_some() => {
                let Some(local) = connection_root(emitter, place) else {
                    return false;
                };
                let name = identifier(&scope.body.locals[local].name);
                let part = emitter.connection(scope, value, &place.ty);
                match emitter.rebound_place(scope, place, part) {
                    Some(port) => text.push_str(&format!("{indent}{name} = {port};\n")),
                    None => emitter.unsupported(*at, "an assignment to this part of a connection"),
                }
                true
            }
            _ => false,
        }
    }

    fn wiring(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        value: &Expr,
    ) -> Option<String> {
        let ExprKind::If {
            condition,
            then,
            otherwise,
            ..
        } = &value.kind
        else {
            return None;
        };
        if !condition.is_connection() {
            return Some(emitter.composed_if(scope, value, condition, then, otherwise.as_deref()));
        }
        // CTRL-13: an `if` over a connection whose value is used is a
        // selection that gives that value (`hgl_lower::selection`).
        let lowered = emitter.at_site(scope, |site| selection::value(site, value))?;
        Some(match lowered {
            Ok(selection) => emitter
                .selection(scope, selection)
                .unwrap_or_else(|| "0".to_string()),
            Err(unwritten) => emitter.missing(unwritten.at, unwritten.reason.text),
        })
    }
}

/// The `var` connection a place of a graph is inside, where its root is
/// one (EXPR-15).
fn connection_root(emitter: &Emitter, place: &Expr) -> Option<usize> {
    match place.place_root().kind {
        ExprKind::Local(local) if emitter.role(local) == Role::Connection => Some(local),
        _ => None,
    }
}

impl Emitter<'_> {
    /// Locals of an unrolled loop are in scope while its body is written
    /// and can be taken by a temporal branch (CTRL-7, CTRL-15, EXPR-17).
    pub(super) fn with_unrolled_bindings<T>(
        &mut self,
        names: &[usize],
        write: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let before = self.control.bound.clone();
        self.control.bound.extend(names);
        self.control.unrolling += 1;
        let result = write(self);
        self.control.unrolling -= 1;
        self.control.bound = before;
        result
    }

    /// Writes `statement` of a graph that is no control flow of this
    /// family's. The names of a loop unrolled while the graph is built
    /// have values in its body.
    fn plain_statement(
        &mut self,
        scope: &mut Scope,
        statement: &Stmt,
        depth: usize,
        text: &mut String,
    ) {
        if let Stmt::For { names, .. } = statement {
            self.with_unrolled_bindings(names, |emitter| {
                emitter.statement(scope, statement, depth, text);
            });
            return;
        }
        self.statement(scope, statement, depth, text);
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
    fn at_site<T>(&self, scope: &Scope, lower: impl FnOnce(&Site) -> T) -> T {
        let locals = &scope.body.locals;
        let site = Site {
            program: self.program,
            instances: self.instances,
            locals,
            bound: &self.control.bound,
            is_connection: &|local| self.role(local) == Role::Connection,
            unrolled: self.control.unrolling > 0,
            result: self
                .temporal
                .as_ref()
                .and_then(|context| context.result.as_ref()),
        };
        lower(&site)
    }

    /// Writes `statement` of a graph where it is an `if` or a `switch`
    /// over a connection, as `hgl_lower::selection` lowers it with `rest`,
    /// the statements after it, or a `for` over a connection.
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
                self.write_step(scope, step, depth, text);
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
            Lowered::No => match statement {
                Stmt::For {
                    names,
                    sequence,
                    body,
                    at,
                } if sequence.is_connection() => {
                    self.each(scope, (names, sequence), body, *at, depth, text);
                    Branched::Written
                }
                _ => Branched::No,
            },
        }
    }

    /// Prints a step already decided by lowering.
    fn write_step(&mut self, scope: &mut Scope, step: Step, depth: usize, text: &mut String) {
        match step {
            Step::Hir(statement) => self.statement(scope, &statement, depth, text),
            Step::Selection(selection) => {
                if let Some(call) = self.selection(scope, selection) {
                    text.push_str(&format!("{}{call};\n", INDENT.repeat(depth)));
                }
            }
        }
    }

    /// A `for` of a graph over a connection (CTRL-15): "Over a connection
    /// of `list<T, N>` it composes its body `N` times, `item` a
    /// connection of `T` ... Over a connection of `list<T>`, `set<T>`, or
    /// `dict<K, V>` it makes one child for each member (CTRL-7): `item` is
    /// a connection of `T` for a list and an ordinary `T`, the member
    /// itself, for a set; `key` is an ordinary `K` and `value` a
    /// connection of `V` for a dictionary."
    ///
    /// The child is a graph of its own, which hgraph's `compiled::map_sink_`
    /// runs for each key of a dictionary or each position of a list: it
    /// keeps a child while its member stays and stops it where the member
    /// is removed, and one added again starts fresh (CTRL-7: "Update
    /// keeps the child; removal stops it; reinsertion creates fresh
    /// state"). The connections the body reads of the graph around it are
    /// given to each child whole ("Captured temporal connections are bound
    /// whole and add no membership"), and each ordinary value as its
    /// configuration. hgraph gives a child its key as a connection, so a
    /// key is read only as the whole argument of a temporal parameter
    /// (`hgl_lower::graphs::key_read_as_value`), where a connection is
    /// what is taken.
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
            (Type::List { element, size }, [member]) => {
                if let Some(size) = fixed_list_size(size.as_ref()) {
                    // TYPE-4: a fixed list holds exactly its size.
                    let hgl_analyser::ConstantValue::Int(count) = size.value else {
                        self.unsupported(at, "a `for` over a connection of a list of this size");
                        return;
                    };
                    let count = u64::try_from(count).unwrap_or(0);
                    self.unrolled_each(
                        scope,
                        (*member, sequence, element, count),
                        body,
                        at,
                        depth,
                        text,
                    );
                    return;
                }
                (None, *member, &**element)
            }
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
        if self.reads_a_capability(scope, &configured, at) {
            return;
        }
        if composes_store(program, self.instances, locals, body, &[]) {
            self.unsupported(at, "the store in a loop's body, a child graph that hgraph builds on a wiring of its own, which neither sees nor sets the root's store");
            return;
        }
        if self.computes_while_built(body, &[]) {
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
            ports.push((identifier(&locals[local].name), schema));
        }
        let mut scalars = Vec::new();
        for &local in &configured {
            let Some(written) = self.written_type(&locals[local].ty, locals[local].at) else {
                return;
            };
            scalars.push((local, identifier(&locals[local].name), written));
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
                identifier(&locals[key].name)
            ));
        }
        parameters.push(format!(
            "[[maybe_unused]] ::hgraph::Port<{element}> {}",
            identifier(&locals[member].name)
        ));
        for (port, schema) in &ports {
            parameters.push(format!("[[maybe_unused]] ::hgraph::Port<{schema}> {port}"));
        }
        for (local, scalar, written) in &scalars {
            // FN-1: as hgraph holds a configuration (`configuration`).
            let held = super::configuration::held(program, &locals[*local].ty, written);
            parameters.push(format!(
                "[[maybe_unused]] ::hgraph::Scalar<{}, {held}> {scalar}",
                names::string(&locals[*local].name)
            ));
        }
        // The child's own context: the key and the member are connections
        // of it, and each value it is configured with its `hgraph::Scalar`.
        let Some(outer) = self.temporal.as_ref() else {
            return;
        };
        let mut context = Context::new(Kind::Graph, locals.len());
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
        let mut child_scope = Scope::cold(program, scope.body);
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
        let mut given = vec![WIRING.to_string()];
        given.extend(scalars.iter().map(|(local, scalar, written)| {
            super::configuration::given(program, &locals[*local].ty, written, scalar)
        }));
        let keyed = if key.is_some() {
            "::hgraph::MapKeyArg::First"
        } else {
            "::hgraph::MapKeyArg::None"
        };
        let deeper = INDENT.repeat(2);
        let struct_text = format!(
            "// The `for` on line {line} over a connection (CTRL-7, CTRL-15): a child graph for\n\
             // each member, which hgraph's `map_` runs while the member is there.\n\
             struct {name}\n{{\n\
             {INDENT}struct child_\n{INDENT}{{\n\
             {INDENT}{INDENT}static constexpr auto name = {label};\n\
             {INDENT}{INDENT}static void compose({})\n{INDENT}{INDENT}{{\n{statements}{INDENT}{INDENT}}}\n{INDENT}}};\n\n\
             {INDENT}static void wire_({})\n{INDENT}{{\n\
             {deeper}const ::std::array<::hgraph::WiringPortRef, {}> broadcast_{{{}}};\n\
             {deeper}::hgraph::compiled::map_sink_({WIRING}, collection_, broadcast_, ::hgraph::compile_subgraph<child_>({}), {keyed});\n\
             {INDENT}}}\n}};\n",
            parameters.join(", "),
            wired.join(", "),
            erased.len(),
            erased.join(", "),
            given.join(", "),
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
            };
            arguments.push(self.expression(scope, &read));
        }
        text.push_str(&format!(
            "{}{name}::wire_({});\n",
            INDENT.repeat(depth),
            arguments.join(", ")
        ));
    }

    /// A `for` over a connection of `list<T, N>`, `size` its `N` (CTRL-15:
    /// "it composes its body `N` times, `item` a connection of `T`"): the
    /// body written once for each position, where the graph is built, in
    /// a block of its own in which `item` is the connection of that
    /// position, the list's child as its temporal form gives it.
    /// Core's fixed reductions wire each step this way (RED-1, RED-2).
    /// Their HGL bodies choose the positions and initial accumulator
    /// for the tree and ordered forms (RED-3, RED-5, RED-6).
    #[allow(clippy::too_many_arguments)]
    fn unrolled_each(
        &mut self,
        scope: &mut Scope,
        (item, sequence, element, size): (usize, &Expr, &Type, u64),
        body: &[Stmt],
        at: Location,
        depth: usize,
        text: &mut String,
    ) {
        // The list is read once for each position. A fitted pack already
        // has one connection per position, as a local list has children.
        let entries = match &sequence.kind {
            ExprKind::Local(_) => None,
            ExprKind::Sequence(entries)
                if entries.iter().all(|entry| {
                    matches!(entry.kind, ExprKind::Local(_) | ExprKind::PackEntry { .. })
                }) =>
            {
                Some(entries.as_slice())
            }
            _ => {
                self.unsupported(
                    at,
                    "a `for` over a connection of a fixed list that is no local",
                );
                return;
            }
        };
        let Some(schema) = self.temporal_schema(element, at) else {
            return;
        };
        let indent = INDENT.repeat(depth);
        // Hold every connection before the first pass can rebind a local.
        let entries: Option<Vec<_>> = entries.map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    let name = names::temporary("each_entry", self.temporary());
                    let port = self.connection(scope, entry, element);
                    text.push_str(&format!(
                        "{indent}const ::hgraph::Port<{schema}> {name} = {port};\n"
                    ));
                    name
                })
                .collect()
        });
        let name = identifier(&scope.body.locals[item].name);
        let role = self.role(item);
        if let Some(context) = self.temporal.as_mut() {
            context.roles[item] = Role::Connection;
        }
        let before = self.control.bound.clone();
        self.control.unrolling += 1;
        for position in 0..size {
            let entry = usize::try_from(position)
                .ok()
                .and_then(|position| entries.as_deref()?.get(position));
            let port = if let Some(entry) = entry {
                entry.clone()
            } else {
                let child = Expr {
                    kind: ExprKind::Index {
                        base: Box::new(sequence.clone()),
                        index: Box::new(Expr {
                            kind: ExprKind::Literal(hgl_analyser::hir::Value::Int(
                                i64::try_from(position).unwrap_or(i64::MAX),
                            )),
                            ty: Type::Scalar(hgl_analyser::Scalar::I64),
                            at,
                            category: ValueCategory::Value,
                        }),
                    },
                    ty: element.clone(),
                    at,
                    category: ValueCategory::Connection,
                };
                self.wiring_form(scope, &child)
            };
            text.push_str(&format!(
                "{indent}{{\n{indent}{INDENT}[[maybe_unused]] const ::hgraph::Port<{schema}> {name} = {port};\n"
            ));
            self.control.bound.push(item);
            self.statements(scope, body, depth + 1, text);
            text.push_str(&format!("{indent}}}\n"));
            self.control.bound.clone_from(&before);
        }
        self.control.unrolling -= 1;
        if let Some(context) = self.temporal.as_mut() {
            context.roles[item] = role;
        }
    }

    /// Reports an ordinary value that may fail which a mapping child
    /// computes, in `statements` or in `tails`, the values it gives, and
    /// says whether it did. FN-9: a child of a `for` over a temporal
    /// collection "is built then, and its calls are evaluated then", as the
    /// member starts; hgraph compiles every mapping child once, while the
    /// graph around it is built, and so would compute it before that
    /// ([`computed_while_built`]).
    fn computes_while_built(&mut self, statements: &[Stmt], tails: &[&Expr]) -> bool {
        let Some(computed) = computed_while_built(self.program, self.instances, statements, tails)
        else {
            return false;
        };
        self.unsupported(
            computed,
            "an ordinary value that may fail computed in a loop's body, which hgraph computes while the graph around it is built",
        );
        true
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
                } => super::endpoints::capability_type(program, *module, *declaration).map(|_| {
                    program.modules[*module].declarations[*declaration]
                        .name
                        .clone()
                }),
                _ => None,
            })
    }

    /// Reports a capability captured by the current mapping implementation (FN-9).
    fn reads_a_capability(&mut self, scope: &Scope, configured: &[usize], at: Location) -> bool {
        let Some(name) = self.configured_capability(scope, configured) else {
            return false;
        };
        if name == "GlobalState" {
            self.unsupported(
                at,
                "the store in a loop's body, a child graph that hgraph builds on a wiring of its own, which neither sees nor sets the root's store",
            );
        } else {
            self.unsupported(at, &format!("a `{name}` read in a loop's body"));
        }
        true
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
            if given.is_none() && !always_returns(&all) {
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
    fn selection(&mut self, scope: &mut Scope, selection: Selection) -> Option<String> {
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
            ports.push((identifier(&locals[local].name), schema));
        }
        let mut scalars = Vec::new();
        for &local in configured {
            let written = self.written_type(&locals[local].ty, locals[local].at)?;
            scalars.push((local, identifier(&locals[local].name), written));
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
            for (port, schema) in &ports {
                parameters.push(format!("[[maybe_unused]] ::hgraph::Port<{schema}> {port}"));
            }
            for (local, scalar, written) in &scalars {
                // FN-1: as hgraph holds a configuration (`configuration`).
                let held = super::configuration::held(program, &locals[*local].ty, written);
                parameters.push(format!(
                    "[[maybe_unused]] ::hgraph::Scalar<{}, {held}> {scalar}",
                    names::string(&locals[*local].name)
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
            let body =
                self.branch_body(scope, &mut branch, &key_type, output.as_deref(), &schemas)?;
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
            let mut given = vec![WIRING.to_string()];
            given.extend(scalars.iter().map(|(local, scalar, written)| {
                super::configuration::given(program, &locals[*local].ty, written, scalar)
            }));
            let graph_call = format!("::hgraph::compile_subgraph<{graph}>({})", given.join(", "));
            let graph_call = if deferred {
                // The composer outlives `wire_`, so it owns each captured
                // configuration. Its stable signature is required for
                // checkpoint recovery of a child composed at selection.
                let captures: Vec<String> = given
                    .iter()
                    .skip(1)
                    .enumerate()
                    .map(|(index, value)| {
                        format!("{} = {value}", names::temporary("configuration", index))
                    })
                    .collect();
                let mut live_given = vec!["live_".to_string()];
                live_given.extend(
                    (0..scalars.len()).map(|index| names::temporary("configuration", index)),
                );
                let signature = names::string(&format!(
                    "{}:{what} on line {line}:branch {position}",
                    program.modules[self.module].path
                ));
                format!(
                    "{{}}, {takes_key}, ::hgraph::boundary_of<{graph}>(), \
                     [{}](::hgraph::Wiring& live_) mutable {{ return ::hgraph::compile_subgraph<{graph}>({}); }}, {signature}",
                    captures.join(", "),
                    live_given.join(", ")
                )
            } else {
                graph_call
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
        for (local, scalar, written) in &scalars {
            let taken = super::values::parameter_type(program, &locals[*local].ty, false, written);
            parameters.push(format!("[[maybe_unused]] {taken} {scalar}"));
        }
        let deeper = INDENT.repeat(2);
        let mut wiring = format!("{deeper}::std::vector<::hgraph::SwitchBranchGraph> branches_;\n");
        for graph in &compiled {
            wiring.push_str(&format!("{deeper}branches_.push_back({graph});\n"));
        }
        let erased: Vec<String> = ports
            .iter()
            .map(|(port, _)| format!("{port}.erased()"))
            .collect();
        wiring.push_str(&format!(
            "{deeper}const ::std::array<::hgraph::WiringPortRef, {}> inputs_{{{}}};\n",
            erased.len(),
            erased.join(", ")
        ));
        let mut arguments = format!("{WIRING}, key_.erased(), inputs_, ::std::move(branches_)");
        if let Some(fallback) = &fallback {
            arguments.push_str(&format!(", {fallback}"));
        }
        match &output {
            Some(schema) => wiring.push_str(&format!(
                "{deeper}return ::hgraph::Port<void>{{{WIRING}, ::hgraph::compiled::switch_({arguments})}}.as<{schema}>();\n"
            )),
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
            "key_".to_string()
        } else {
            key_port.clone()
        };
        let mut given = vec![WIRING.to_string(), key_arg];
        given.extend(ports.iter().map(|(port, _)| port.clone()));
        for &local in configured {
            let read = Expr {
                kind: ExprKind::Local(local),
                ty: locals[local].ty.clone(),
                at,
                category: ValueCategory::Value,
            };
            given.push(self.expression(scope, &read));
        }
        let call = format!("{name}::wire_({})", given.join(", "));
        let call = if selection.key_assigns {
            format!("[&] {{ const auto key_ = {key_port}; return {call}; }}()")
        } else {
            call
        };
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
            [] | [Output::Value(_)] => call,
            [Output::Returned(_)] => format!("return {call}"),
            [Output::Var(var)] => format!("{} = {call}", identifier(&locals[*var].name)),
            outputs => {
                // EXPR-2: keep the call and its rebindings at the expression
                // site. A nested selection can itself be a call argument.
                let mut bindings = String::new();
                let mut value = String::new();
                for (index, output) in outputs.iter().enumerate() {
                    let field = format!("::hglrt::selection_field<{index}>(selected_)");
                    match output {
                        Output::Var(var) => {
                            let name = identifier(&locals[*var].name);
                            bindings.push_str(&format!("{name} = {field}; "));
                        }
                        Output::Value(_) => value = format!("return {field}; "),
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
    /// type and the result's schema. `None` where something is not written
    /// yet, which is reported.
    fn branch_body(
        &mut self,
        scope: &mut Scope,
        branch: &mut Branch,
        key_type: &str,
        output: Option<&str>,
        schemas: &[String],
    ) -> Option<String> {
        let indent = INDENT.repeat(3);
        let locals = &scope.body.locals;
        if let Key::Unmatched = branch.key {
            return Some(match output {
                Some(schema) => format!(
                    "{indent}return ::{}::unmatched<{key_type}, {schema}>({WIRING}, key_);\n",
                    runtime::NAMESPACE
                ),
                None => format!(
                    "{indent}::{}::unmatched_sink<{key_type}>({WIRING}, key_);\n",
                    runtime::NAMESPACE
                ),
            });
        }
        let mut text = String::new();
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
                let name = identifier(&locals[store].name);
                text.push_str(&format!("{indent}[[maybe_unused]] const ::hglrt::GlobalState {name}{{{WIRING}.global_state()}};\n"));
                bound.push(store);
            }
        }
        for &var in &branch.declares {
            let schema = self.temporal_schema(&locals[var].ty, locals[var].at)?;
            text.push_str(&format!(
                "{indent}[[maybe_unused]] ::hgraph::Port<{schema}> {}{{}};\n",
                identifier(&locals[var].name)
            ));
        }
        // The branch's own context: its connections are those of the
        // graph it is written in, and each value it is configured with is
        // its `hgraph::Scalar`, read as `configuration` holds it.
        let outer = self.temporal.as_ref()?;
        let mut context = Context::new(Kind::Graph, locals.len());
        context.roles = outer.roles.clone();
        for &local in &branch.body.captures.configured {
            context.roles[local] = Role::Config;
        }
        if let [output] = branch.body.gives.as_slice() {
            context.result = Some(output.ty(locals).clone());
        }
        context.owns_result = branch.body.built.on_activation();
        let mut branch_scope = Scope::cold(self.program, scope.body);
        let before = std::mem::replace(&mut self.control.bound, bound);
        self.in_context(&mut context, |emitter| {
            // The HIR walk needs a whole run to see each return's continuation.
            let mut run = Vec::new();
            for step in branch.body.steps.drain(..) {
                match step {
                    Step::Hir(statement) => run.push(statement),
                    Step::Selection(_) => {
                        emitter.statements(&mut branch_scope, &run, 3, &mut text);
                        run.clear();
                        emitter.write_step(&mut branch_scope, step, 3, &mut text);
                    }
                }
            }
            // A lone result uses the usual graph return, including its source
            // line and the owned terminal of a deferred branch.
            if let [Some(value)] = branch.sources.as_slice() {
                run.push(Stmt::Return {
                    at: value.at,
                    value: Some(value.clone()),
                });
            }
            emitter.statements(&mut branch_scope, &run, 3, &mut text);
            if let Some(schema) = output {
                emitter.branch_outputs(&mut branch_scope, branch, schema, schemas, &mut text);
            }
        });
        self.control.bound = before;
        // What the branch wires that is a struct of its own, a lifted
        // call's node or another `switch_`'s, is written in the graph's
        // struct with the rest.
        if let Some(outer) = self.temporal.as_mut() {
            outer.lifted.append(&mut context.lifted);
        }
        Some(text)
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
        for ((source, output), field) in branch.sources.iter().zip(&branch.body.gives).zip(fields) {
            let port = match source {
                Some(expr) => self.connection(scope, expr, output.ty(&scope.body.locals)),
                None => format!("::hglrt::never<{field}>({WIRING})"),
            };
            children.push(format!("::hglrt::selection_reference({port}).erased()"));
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
