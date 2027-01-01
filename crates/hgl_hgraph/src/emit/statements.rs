//! Writes the statements of value code as C++: a value function's, an
//! instance's, and a named test's. Part of the transpiler, the last
//! stage.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `let name = value` | `const T name = value;`, or `const T& name = value;` where it reads a place or a reference the copy rule lets it refer to (`hgl_lower::copies`) |
//! | `var name: T = value`, `var name: T` | `T name = value;`, `T name{};` (EXPR-3: it is assigned before it is read) |
//! | `name = value`, `name += value` | `name = value;`, or `name.append(value);` where the string append plan applies (TYPE-1, EXPR-3) |
//! | `items[i] = value`, `pair[0] = value` | `::hglrt::item(items, i) = value;`, `std::get<0>(pair) = value;` |
//! | `return`, `return value` | `return;`, `return value;` |
//! | `if`, `while`, `for item in items` | `if`, `while`, `for (const T& item : items)` (CTRL-10, CTRL-12); over a set or a dictionary, `composites`' |
//! | `point.x = value`, `book[key] = value` | `point.x = value;`, `::hglrt::entry(book, key) = value;` (`composites`) |
//! | `switch selector { case a: ... default: ... }` | the selector held once, and an `if` for each label, compared by value (CTRL-6) |
//! | A value `if` with a branch that returns | its statements before the statement that uses it, each value held in a `std::optional` (CTRL-10) |
//! | A call that assigns places, a value dropped | `call(...);`, `static_cast<void>(value);` |
//!
//! Contextual reads are written at their expressions (`expressions`).

use std::borrow::Cow;

use hgl_analyser::hir::{BinaryOperator, Body, Expr, ExprKind, LocalId, Stmt};
use hgl_analyser::{LocalKind, Program, Type};
use hgl_diagnostics::Location;
use hgl_lower::choice::{hoisted_body, outliving};
use hgl_lower::copies::Copies;
use hgl_lower::optimise::{BytesAppend, Optimisations, bytes_append};
use hgl_lower::statement::statement_at;

use super::Emitter;
use super::calls::changes;
use super::expressions::reads_an_element;
use super::names;
use super::reasons;
use hgl_lower::code::{Bind, Reads, Selection, StatementKind, Value, ValueKind};

mod hooks;
use super::values::INDENT;

/// What the code of one body is written with.
pub(super) struct Scope<'b> {
    /// The body.
    pub(super) body: &'b Body,
    /// SVC-13: member locals and the sites checked after the adaptor body.
    pub(super) channel_members: std::collections::BTreeMap<LocalId, String>,
    /// ERR-5. A value lambda shares its enclosing body's failure handler.
    propagation: std::cell::OnceCell<hgl_lower::code::Propagation>,
    /// What its `let`s and loops are bound to (the copy rule).
    // Cow borrows the test plan's result or owns a typed body's analysis.
    pub(super) copies: Cow<'b, Copies>,
    /// FN-12: list parameters that may receive a window view and their
    /// immutable aliases in the shared body of a value function.
    pub(super) window_lists: std::collections::BTreeSet<LocalId>,
    /// Only typed assignments still need to ask for an append plan.
    optimisations: std::cell::OnceCell<Optimisations>,
    /// True in a named test, where a statement is a test's (TST-3).
    pub(super) testing: bool,
    /// Declarations and assignments that prepare the statement's places.
    pub(super) before: Vec<String>,
    /// How many levels in what is written now is run only where
    /// something else decides it: the right of `&&` or `||`, a branch
    /// of an `if` written as an expression.
    pub(super) conditional: usize,
    /// True once something that may fail or do anything has been
    /// written of the statement being written (EXPR-13).
    pub(super) acted: bool,
    /// True once a local, a constant or a place has been read of the
    /// statement being written.
    pub(super) read: bool,
    /// True while the call that is the whole of a statement is written,
    /// until it starts: only it may assign places (FN-15).
    pub(super) statement_call: bool,
    /// While a compound assignment's value is written, its place and the
    /// C++ place it is: the value reads the place as its left operand,
    /// and reads it where the statement's held indices name it.
    pub(super) read_as: Option<(Expr, String)>,
    /// While an assignment's place is written, whether the part of it
    /// still to be written is the whole place of an assignment that is
    /// no compound one: a dictionary's entry there is added where the
    /// dictionary has not its key (EXPR-3). `None` outside an
    /// assignment's place: a `var` parameter's.
    pub(super) assigning: Option<bool>,
    /// The locals an enclosing `switch` hoisted out of its cases
    /// (UNIT-12): declared around it, and given their values where a
    /// case binds them, so a case body that binds one writes an
    /// assignment to it, not a declaration.
    pub(super) hoisted: Vec<LocalId>,
    /// The expected return type of the enclosing value body or value lambda,
    /// used to diagnose unsupported `any` / `any?` conversions before emit.
    pub(super) result: Option<Type>,
    /// Precomputed duplicate-name flags for `body.locals` (UNIT-10, UNIT-12).
    pub(super) local_names: names::LocalNames,
    /// Separate reference-route parameter names for dual-routed captured
    /// inputs inside a `switch_` branch (CTRL-2, TIME-10, FN-16).
    pub(super) ref_ports: std::collections::BTreeMap<usize, String>,
    /// Inside a `switch_` branch, the ports of each connection it reads of a
    /// `capture` in the graph around, by the capture's local and whether it
    /// is the error (ERR-7, CTRL-2).
    pub(super) captured_fields: std::collections::BTreeMap<(usize, bool), super::graphs::Ports>,
    /// Uses of branch locals, including through wiring-time choices and
    /// every branch output (CTRL-1, CTRL-4, EXPR-7, TIME-10).
    pub(super) demands: hgl_lower::references::RouteDemands,
    /// The names a loop binds to an entry or an element that has no whole
    /// value: each is the child's own view (TIME-9a.3).
    pub(super) shown: Vec<LocalId>,
    /// The `let`s of a graph that hold a cast of a plain connection: each is a
    /// connection or none, and no connection of a nullable (EXPR-34.9).
    pub(super) casts: std::collections::BTreeSet<LocalId>,
    /// The bindings of a hook that hold a child on the way to which stands a
    /// nullable: a use that reads the value says so (`endpoints`, TIME-9).
    pub(super) null_bound: std::collections::BTreeSet<LocalId>,
}

impl<'b> Scope<'b> {
    /// Only typed owners that can return an error need a catch.
    pub(super) fn propagation(&self) -> hgl_lower::code::Propagation {
        *self
            .propagation
            .get_or_init(|| hgl_lower::code::Propagation::of(&self.body.statements))
    }

    /// This scope, for a body whose owner has read what it propagates:
    /// the body is not walked for it again.
    pub(super) fn propagating(mut self, propagates: hgl_lower::code::Propagation) -> Self {
        self.propagation = propagates.into();
        self
    }

    /// The function's body and its guards share the same parameter slots.
    pub(super) fn for_function(mut self, function: &hgl_lower::code::Function) -> Self {
        for (slot, calls) in function.list_calls.iter().enumerate() {
            if calls.is_some() {
                self.window_lists.insert(slot);
            }
        }
        self.propagating(function.propagates)
    }

    /// Whether a direct read can have either list representation (FN-12).
    pub(super) fn window_list(&self, value: &Value) -> bool {
        let Some(id) = value.local() else {
            return false;
        };
        self.window_lists.contains(&id)
    }

    /// The scope for a body and its locally bound places.
    pub(super) fn cold(program: &Program, body: &'b Body) -> Scope<'b> {
        let local_names = names::LocalNames::of(&body.locals);
        Self::with_names(program, body, local_names)
    }

    /// A scope that reuses precomputed duplicate-name flags for `body`.
    pub(super) fn with_names(
        program: &Program,
        body: &'b Body,
        local_names: names::LocalNames,
    ) -> Scope<'b> {
        Self::with_copies(body, local_names, Cow::Owned(Copies::of(program, body)))
    }

    /// TST-3: a test already has the copy analysis used by its assertions.
    pub(super) fn test(body: &'b Body, copies: &'b Copies) -> Self {
        let mut scope = Self::with_copies(
            body,
            names::LocalNames::of(&body.locals),
            Cow::Borrowed(copies),
        );
        scope.testing = true;
        scope
    }

    fn with_copies(
        body: &'b Body,
        local_names: names::LocalNames,
        copies: Cow<'b, Copies>,
    ) -> Self {
        Scope {
            body,
            propagation: Default::default(),
            channel_members: Default::default(),
            copies,
            window_lists: Default::default(),
            optimisations: Default::default(),
            testing: false,
            before: Vec::new(),
            conditional: 0,
            acted: false,
            read: false,
            statement_call: false,
            read_as: None,
            assigning: None,
            hoisted: Vec::new(),
            result: None,
            local_names,
            ref_ports: std::collections::BTreeMap::new(),
            captured_fields: std::collections::BTreeMap::new(),
            shown: Vec::new(),
            casts: std::collections::BTreeSet::new(),
            null_bound: std::collections::BTreeSet::new(),
            demands: Default::default(),
        }
    }

    /// A child scope over the same body, sharing `parent`'s precomputed
    /// duplicate-name flags in O(1). Child `compose` functions cannot access
    /// enclosing reference-route parameters, so `ref_ports` starts empty
    /// (CTRL-2).
    pub(super) fn child(program: &Program, parent: &Scope<'b>) -> Scope<'b> {
        let mut scope = Self::with_names(program, parent.body, parent.local_names.clone());
        scope.casts.clone_from(&parent.casts);
        scope.window_lists.clone_from(&parent.window_lists);
        scope
    }

    /// Whether some connection here has its designation on a port of its own
    /// (EXPR-7, FN-16).
    pub(super) fn has_references(&self) -> bool {
        let mut fields = self.captured_fields.values();
        !self.ref_ports.is_empty() || fields.any(|ports| ports.reference.is_some())
    }

    /// The C++ identifier of local binding `id` in this body (UNIT-10, UNIT-12).
    pub(super) fn local(&self, id: LocalId) -> String {
        self.local_names.local(&self.body.locals, id)
    }

    /// The `hgraph::Scalar` field label of captured local `id` in a generated child.
    pub(super) fn scalar_label(&self, id: LocalId) -> String {
        self.local_names.scalar_label(&self.body.locals, id)
    }
}

impl Emitter<'_> {
    /// Writes each of `statements`, value code, into `text`, `depth` levels in.
    /// A graph's own are `control`'s.
    pub(super) fn statements(
        &mut self,
        scope: &mut Scope,
        statements: &[Stmt],
        depth: usize,
        text: &mut String,
    ) {
        for statement in statements {
            self.statement(scope, statement, depth, text);
        }
    }

    /// Writes `statement` into `text`, `depth` levels in, after what it
    /// needs run before it (`Scope::before`). Each line it writes is given
    /// the HGL file and line of the statement outside a test, and in a test
    /// written for a debugger (`stamped`). The debugger also maps the
    /// test host's marker to the statement (`tests`).
    pub(super) fn statement(
        &mut self,
        scope: &mut Scope,
        statement: &Stmt,
        depth: usize,
        text: &mut String,
    ) {
        let at = statement_at(statement, &scope.body.locals);
        self.statement_at(scope, at, statement, depth, text);
    }

    /// ERR-1: use the plan's place when it accompanies the statement.
    pub(super) fn statement_at(
        &mut self,
        scope: &mut Scope,
        at: Location,
        statement: &Stmt,
        depth: usize,
        text: &mut String,
    ) {
        let mut whole = String::new();
        self.with_statement_prelude(scope, depth, &mut whole, |emitter, scope, written| {
            emitter.statement_text(scope, statement, depth, written)
        });
        self.push_stamped(scope, at, &whole, text);
    }

    /// Collect work that must run before a statement, including the
    /// evaluation of a composition loop's source or bounds (EXPR-16).
    pub(super) fn with_statement_prelude(
        &mut self,
        scope: &mut Scope,
        depth: usize,
        text: &mut String,
        write: impl FnOnce(&mut Self, &mut Scope, &mut String),
    ) {
        let indent = INDENT.repeat(depth);
        let mut written = String::new();
        let outer_before = std::mem::take(&mut scope.before);
        let outer_acted = std::mem::replace(&mut scope.acted, false);
        let outer_read = std::mem::replace(&mut scope.read, false);
        write(self, scope, &mut written);
        for written in std::mem::replace(&mut scope.before, outer_before) {
            for line in written.lines() {
                text.push_str(&format!("{indent}{line}\n"));
            }
        }
        scope.acted = outer_acted;
        scope.read = outer_read;
        text.push_str(&written);
    }

    /// Write the loop header after holding both bounds in source order
    /// (EXPR-16). Advancing the last included value cannot overflow: the
    /// cursor needs only reach the exclusive bound.
    pub(super) fn range_header(
        &mut self,
        scope: &mut Scope,
        lower: &Expr,
        upper: &Expr,
        binding: &str,
    ) -> String {
        if !self.check_any_conversion(&Type::Scalar(hgl_analyser::Scalar::I64), lower)
            || !self.check_any_conversion(&Type::Scalar(hgl_analyser::Scalar::I64), upper)
        {
            return "for (;;) { break;".to_string();
        }
        self.range_loop(scope, lower, upper, binding, |e, s, v| e.expression(s, v))
    }

    fn range_loop<T>(
        &mut self,
        scope: &mut Scope,
        lower: &T,
        upper: &T,
        binding: &str,
        write: impl Fn(&mut Self, &mut Scope, &T) -> String,
    ) -> String {
        let start = names::temporary("range_start", self.temporary());
        let limit = names::temporary("range_limit", self.temporary());
        let cursor = names::temporary("range_value", self.temporary());
        let value = write(self, scope, lower);
        scope
            .before
            .push(format!("const ::hgraph::Int {start} = {value};"));
        let value = write(self, scope, upper);
        scope
            .before
            .push(format!("const ::hgraph::Int {limit} = {value};"));
        format!(
            "for (auto {cursor} = {start}; {cursor} < {limit}; ++{cursor}) {{ [[maybe_unused]] const auto {binding} = {cursor};"
        )
    }

    /// Pushes `written`, the code of the statement at `at`, onto `text`, each
    /// of its lines given the statement's HGL file and line (`stamped`).
    pub(super) fn push_stamped(
        &mut self,
        scope: &Scope,
        at: Location,
        written: &str,
        text: &mut String,
    ) {
        let directive = if scope.testing && !self.debugger {
            None
        } else {
            self.line_directive(at)
        };
        match directive {
            Some(directive) => text.push_str(&super::stamped(&directive, written)),
            None => text.push_str(written),
        }
    }

    /// The text of `statement`, `depth` levels in, without what it needs
    /// run before it.
    pub(super) fn statement_text(
        &mut self,
        scope: &mut Scope,
        statement: &Stmt,
        depth: usize,
        text: &mut String,
    ) {
        // The statements of a hook, a source and a graph that are no value
        // code's are the dispatch point's (`forms`).
        if self.form_statement(scope, statement, depth, text) {
            return;
        }
        let indent = INDENT.repeat(depth);
        let body = scope.body;
        match statement {
            Stmt::Return { value, .. } => {
                let value = value.as_ref().map(|value| self.values(scope).value(value));
                self.give(scope, value.as_ref(), &indent, text);
            }
            // EXPR-3: `let` is immutable and `var` may be assigned.
            Stmt::Declare {
                local,
                value: Some(value),
            } => {
                let declared = &body.locals[*local];
                let bind = (declared.kind != LocalKind::Var)
                    .then(|| self.bind(self.program, &scope.copies, *local, &declared.ty, value));
                let value = self.values(scope).value(value);
                self.declare(scope, *local, bind, &value, &indent, text);
            }
            // EXPR-3: "A binding must be definitely assigned before it is
            // read", so the value it starts with is never read.
            Stmt::Declare { local, value: None } => {
                self.reserve_local(scope, *local, &indent, text)
            }
            // A local str can take the lowered in-place append (TYPE-1).
            // Other compound assignments write the selected symbol's value.
            Stmt::Assign {
                local,
                operator,
                value,
                ..
            } => {
                if !self.check_any_conversion(&body.locals[*local].ty, value) {
                    return;
                }
                let name = scope.local(*local);
                if let Some(parts) = scope
                    .optimisations
                    .get_or_init(|| Optimisations::of(body))
                    .text_append(self.program, statement)
                {
                    for part in parts {
                        let value = self.expression(scope, part);
                        text.push_str(&format!("{indent}{name}.append({value});\n"));
                    }
                } else if let Some(append) = bytes_append(self.program, statement) {
                    let written = self.appended(scope, &name, &append);
                    text.push_str(&format!("{indent}{written};\n"));
                } else {
                    let value = self.assigned_value(scope, *operator, value);
                    text.push_str(&format!("{indent}{name} = {value};\n"));
                }
            }
            // GEN-20a: `x[k] = v` is `setitem_(x, k, v)`, and FN-15: a
            // `var` starts with what its place holds "once every argument
            // of the call is evaluated". So the indices come first, in
            // written order, then the value, and then the place is looked
            // up, as C++ does of `place = value`: where the value or the
            // place runs statements, or the place is an element and the
            // value or one of its indices may fail, each index is held
            // first. A compound assignment reads the place it writes, as
            // its value's left operand, where the held indices name it, so
            // that each index is evaluated once (`assigned_value`).
            Stmt::AssignPlace {
                place,
                operator,
                value,
                at,
            } => {
                if !self.check_any_conversion(&place.ty, value) {
                    return;
                }
                let holds = place.has_nullable_receiver()
                    || changes(value)
                    || changes(place)
                    || (reads_an_element(place)
                        && (self.may_fail_here(value) || self.indexed_may_fail(place)));
                scope.assigning = Some(operator.is_none());
                let written = self.place_held(scope, place, holds);
                scope.assigning = None;
                let Some(written) = written else {
                    self.refuse(*at, &reasons::VALUE_ASSIGNMENT);
                    return;
                };
                if let Some(append) = bytes_append(self.program, statement) {
                    let written = self.appended(scope, &written, &append);
                    // EXPR-18: the element is looked up after the value.
                    scope.acted |= reads_an_element(place);
                    text.push_str(&format!("{indent}{written};\n"));
                    return;
                }
                let outer = operator
                    .is_some()
                    .then(|| scope.read_as.replace((place.clone(), written.clone())));
                let value = self.assigned_value(scope, *operator, value);
                if let Some(outer) = outer {
                    scope.read_as = outer;
                }
                text.push_str(&format!("{indent}{written} = {value};\n"));
            }
            // A block that stands as a statement: its statements, and its
            // value dropped (CTRL-5, CTRL-14).
            Stmt::Expr(Expr {
                kind: ExprKind::Block {
                    statements, value, ..
                },
                ..
            }) => {
                text.push_str(&format!("{indent}{{\n"));
                self.statements(scope, statements, depth + 1, text);
                if let Some(tail) = value {
                    self.statement(scope, &Stmt::Expr((**tail).clone()), depth + 1, text);
                }
                text.push_str(&format!("{indent}}}\n"));
            }
            // A call stands as a statement as it is; any other value, and
            // a call's that gives one, is dropped.
            Stmt::Expr(value) => {
                // CTRL-10: an `if` whose branches' values are dropped.
                let lowered = self.values(scope).dropped(value);
                if let Some(StatementKind::If(choice)) = &lowered {
                    self.if_text(scope, choice.as_ref(), depth, text);
                    return;
                }
                scope.statement_call = matches!(value.kind, ExprKind::Call { .. });
                let written = self.expression(scope, value);
                scope.statement_call = false;
                if self.gives_nothing(value) {
                    text.push_str(&format!("{indent}{written};\n"));
                } else {
                    text.push_str(&format!("{indent}static_cast<void>({written});\n"));
                }
            }
            // CTRL-12: `while condition { ... }`.
            Stmt::While {
                condition: Some(condition),
                body: statements,
                ..
            } => {
                let Some(header) =
                    self.while_header(scope, condition, statement_at(statement, &body.locals))
                else {
                    return;
                };
                text.push_str(&format!("{indent}{header}\n{indent}{{\n"));
                self.statements(scope, statements, depth + 1, text);
                text.push_str(&format!("{indent}}}\n"));
            }
            // CTRL-12: `for item in items { ... }` over a list. The name
            // is bound to each element in turn: a reference to it, or a
            // copy where the list could change while it is in scope (the
            // copy rule), and then the loop runs over what the list held
            // when it began.
            // CTRL-8: a hook iterates the collection's current values.
            Stmt::For {
                names: bound,
                sequence,
                body: statements,
                at,
            } => {
                let header = match (&sequence.kind, bound.as_slice()) {
                    (ExprKind::Range { lower, upper }, [name]) => {
                        let name = scope.local(*name);
                        self.range_header(scope, lower, upper, &name)
                    }
                    _ => {
                        let Some(header) =
                            self.collection_header(scope, bound, sequence, *at, &indent)
                        else {
                            return;
                        };
                        header
                    }
                };
                text.push_str(&format!("{indent}{header}\n"));
                self.statements(scope, statements, depth + 1, text);
                text.push_str(&format!("{indent}}}\n"));
            }
            // CTRL-6: the selector is evaluated once, and each label is
            // compared with it by value, in order; there is no
            // fallthrough.
            Stmt::Switch {
                selector,
                cases,
                covered,
                default,
                at,
            } => {
                // UNIT-12: "A `switch` case has no scope of its own: its
                // statements bind in the block around the `switch`". Each
                // case is a C++ block of its own, so a binding of one that
                // is read after the `switch` is hoisted: declared around
                // the `switch` (as a `var` with no first value is), and
                // given its value where the case binds it. A binding of a
                // case of a `switch` nested in a case binds in the block
                // around the outer `switch` too: the outer one declares
                // it, and the inner one writes the binding as an
                // assignment to it (`Scope::hoisted`).
                let hoists = outliving(statement, &body.statements, &scope.hoisted);
                for &local in &hoists {
                    let declared = Stmt::Declare { local, value: None };
                    self.statement(scope, &declared, depth, text);
                }
                let otherwise = match default {
                    _ if *covered => Otherwise::Covered,
                    Some(default) => Otherwise::Default(default.as_slice()),
                    None => Otherwise::Unmatched,
                };
                self.switch_text(
                    scope,
                    (&selector.ty, *at, hoists),
                    |emitter, scope| emitter.expression(scope, selector),
                    cases.iter().map(|case| (&case.label, case.body.as_slice())),
                    |emitter, scope, label| emitter.expression(scope, label),
                    otherwise,
                    |emitter, scope, statements, depth, text| {
                        let body = hoisted_body(statements, &scope.hoisted, &scope.body.locals);
                        emitter.statements(scope, &body, depth, text);
                    },
                    depth,
                    text,
                );
            }
            Stmt::Assert { at, .. } => self.refuse(*at, &reasons::VALUE_ASSERT),
            Stmt::AssertRaises { at, .. } => self.refuse(*at, &reasons::VALUE_ASSERT_RAISES),
            Stmt::While { at, .. } => self.refuse(*at, &reasons::WHILE_CONDITION),
            Stmt::Yield { at, .. } => self.refuse(*at, &reasons::VALUE_YIELD),
            Stmt::Hook { at, .. } => self.refuse(*at, &reasons::VALUE_HOOK),
            Stmt::Inject { at, .. } => self.refuse(*at, &reasons::VALUE_INJECT),
            Stmt::Bind(bind) => self.refuse(bind.at, &reasons::VALUE_STATEMENT),
            Stmt::Output { at, .. } | Stmt::ChannelStatus { at, .. } | Stmt::Unread { at } => {
                self.refuse(*at, &reasons::VALUE_STATEMENT)
            }
        }
    }

    /// `place += value` of a `bytes`, which C++ too evaluates from the right
    /// (EXPR-18).
    fn appended(&mut self, scope: &mut Scope, place: &str, append: &BytesAppend) -> String {
        let more = self.expression(scope, append.more);
        self.append_bytes(scope, place, more, append.nullable)
    }

    fn append_bytes(
        &mut self,
        scope: &mut Scope,
        place: &str,
        more: String,
        nullable: Option<Location>,
    ) -> String {
        scope.read = true;
        let Some(at) = nullable else {
            return format!("{place} += {more}");
        };
        scope.acted = true;
        let at = self.source_location(at);
        let library = crate::runtime::NAMESPACE;
        format!("::{library}::non_null_place({place}, {at}) += {more}")
    }

    /// The value of an assignment. EXPR-18: that of a compound one is the
    /// call of its operator, which reads the place, its first argument,
    /// after the others (`calls::value_call`).
    fn assigned_value(
        &mut self,
        scope: &mut Scope,
        operator: Option<BinaryOperator>,
        value: &Expr,
    ) -> String {
        self.pending.updating.set(operator.is_some());
        let written = self.expression(scope, value);
        self.pending.updating.set(false);
        written
    }

    /// FN-7: a value function's `return`, or one of a value lambda.
    fn give(&mut self, scope: &mut Scope, value: Option<&Value>, indent: &str, text: &mut String) {
        let Some(value) = value else {
            text.push_str(&format!("{indent}return;\n"));
            return;
        };
        if let Some(expected) = scope.result.clone()
            && !self.accepts(&expected, value)
        {
            return;
        }
        let value = self.code_value(scope, value);
        text.push_str(&format!("{indent}return {value};\n"));
    }

    // TST-16. An optional recording needs its origin even when declared
    // before the assignment that supplies it.
    fn local_storage_type(&mut self, scope: &Scope, local: LocalId) -> Option<String> {
        let declared = &scope.body.locals[local];
        self.storage_type(&declared.ty, declared.at, |plan| {
            plan.local_origins(local, &scope.body.locals)
        })
    }

    fn reserve_local(&mut self, scope: &Scope, local: LocalId, indent: &str, text: &mut String) {
        if let Some(ty) = self.local_storage_type(scope, local) {
            text.push_str(&format!(
                "{indent}[[maybe_unused]] {ty} {}{{}};\n",
                scope.local(local)
            ));
        }
    }

    // EXPR-3. A mutable place has no immutable binding mode.
    fn declare(
        &mut self,
        scope: &mut Scope,
        local: LocalId,
        bind: Option<Bind>,
        value: &Value,
        indent: &str,
        text: &mut String,
    ) {
        let declared = &scope.body.locals[local];
        if !self.accepts(&declared.ty, value) {
            return;
        }
        let written = self.code_value(scope, value);
        let Some(ty) = self.local_storage_type(scope, local) else {
            return;
        };
        let name = scope.local(local);
        let line = match bind {
            None => format!("{ty} {name} = {written};"),
            Some(Bind::Own | Bind::Copy) => format!("const {ty} {name} = {written};"),
            // EXPR-3, FN-12: a direct list alias can name either an owned
            // list or a borrowed window in the same value function body.
            Some(Bind::Refer) if scope.window_list(value) && declared.ty == value.ty => {
                scope.window_lists.insert(local);
                format!("const auto& {name} = {written};")
            }
            Some(Bind::Refer) => format!("const {ty}& {name} = {written};"),
        };
        text.push_str(&format!("{indent}[[maybe_unused]] {line}\n"));
    }

    /// CTRL-10, TST-4: check the conversion to bool before writing the condition.
    pub(super) fn code_condition(
        &mut self,
        scope: &mut Scope,
        condition: &Value,
    ) -> Option<String> {
        self.accepts(&Type::Scalar(hgl_analyser::Scalar::Bool), condition)
            .then(|| self.code_value(scope, condition))
    }

    /// CTRL-10: C++'s `if` for one that stands as a statement.
    pub(super) fn if_text<'i, I: Alternatives<'i>>(
        &mut self,
        scope: &mut Scope,
        first: I,
        depth: usize,
        text: &mut String,
    ) {
        let indent = INDENT.repeat(depth);
        let Some(condition) = first.condition(self, scope) else {
            return;
        };
        text.push_str(&format!("{indent}if ({condition})\n{indent}{{\n"));
        I::write(first.then(), self, scope, depth + 1, text);
        text.push_str(&format!("{indent}}}\n"));
        // An `else if` is written as one, where what its condition needs is
        // nothing to run before it.
        let mut otherwise = first.otherwise();
        while let Some(next) = otherwise.and_then(I::else_if) {
            let before = std::mem::take(&mut scope.before);
            let Some(condition) = next.condition(self, scope) else {
                return;
            };
            let runs_first = !std::mem::replace(&mut scope.before, before).is_empty();
            if runs_first {
                // The nested else block writes this condition again.
                break;
            }
            text.push_str(&format!("{indent}else if ({condition})\n{indent}{{\n"));
            I::write(next.then(), self, scope, depth + 1, text);
            text.push_str(&format!("{indent}}}\n"));
            otherwise = next.otherwise();
        }
        if let Some(otherwise) = otherwise {
            text.push_str(&format!("{indent}else\n{indent}{{\n"));
            I::write(otherwise, self, scope, depth + 1, text);
            text.push_str(&format!("{indent}}}\n"));
        }
    }

    /// CTRL-12: `while (condition)`, `None` where it is refused.
    pub(super) fn while_header(
        &mut self,
        scope: &mut Scope,
        condition: &Expr,
        at: Location,
    ) -> Option<String> {
        if !self.check_any_conversion(&Type::Scalar(hgl_analyser::Scalar::Bool), condition) {
            return None;
        }
        let condition_of = condition;
        let condition = self.expression(scope, condition);
        self.while_loop(scope, condition, at, || {
            hgl_lower::graphs::returning(Some(condition_of))
        })
    }

    fn while_loop(
        &mut self,
        scope: &Scope,
        condition: String,
        at: Location,
        returns: impl FnOnce() -> bool,
    ) -> Option<String> {
        if !scope.before.is_empty() {
            // What the condition needs run before it would be
            // run once, and not again for each pass.
            let returns = returns();
            self.refuse(
                at,
                if returns {
                    &reasons::VALUE_BLOCK_RETURN
                } else {
                    &reasons::LOOP_CONDITION_FAILURE
                },
            );
            return None;
        }
        Some(format!("while ({condition})"))
    }

    /// CTRL-6: C++ for a `switch` over a value of type `ty`, which `select`
    /// writes: evaluated once, and each label compared with it by value, in
    /// order, with no fallthrough. `write` writes the statements of one
    /// case, `hoists` being declared already (UNIT-12).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn switch_text<L, A: Copy>(
        &mut self,
        scope: &mut Scope,
        (ty, at, hoists): (&Type, Location, Vec<LocalId>),
        select: impl FnOnce(&mut Self, &mut Scope) -> String,
        cases: impl Iterator<Item = (L, A)>,
        label_text: impl Fn(&mut Self, &mut Scope, L) -> String,
        otherwise: Otherwise<A>,
        write: impl Fn(&mut Self, &mut Scope, A, usize, &mut String),
        depth: usize,
        text: &mut String,
    ) {
        let indent = INDENT.repeat(depth);
        let Some(ty) = self.written_type(ty, at) else {
            return;
        };
        let selected = select(self, scope);
        let held = names::temporary("selected", self.temporary());
        text.push_str(&format!("{indent}{{\n"));
        let inner = INDENT.repeat(depth + 1);
        text.push_str(&format!("{inner}const {ty} {held} = {selected};\n"));
        let outer = scope.hoisted.clone();
        scope.hoisted.extend(hoists);
        let mut first = true;
        for (label, body) in cases {
            let label = label_text(self, scope, label);
            let word = if first { "if" } else { "else if" };
            first = false;
            text.push_str(&format!("{inner}{word} ({held} == {label})\n{inner}{{\n"));
            write(self, scope, body, depth + 2, text);
            text.push_str(&format!("{inner}}}\n"));
        }
        match otherwise {
            Otherwise::Default(body) => {
                if first {
                    text.push_str(&format!("{inner}{{\n"));
                } else {
                    text.push_str(&format!("{inner}else\n{inner}{{\n"));
                }
                write(self, scope, body, depth + 2, text);
                text.push_str(&format!("{inner}}}\n"));
            }
            // The labels name every value the selector can hold,
            // so no other is reached: C++ is told so.
            Otherwise::Covered => {
                text.push_str(&format!("{inner}else\n{inner}{{\n"));
                text.push_str(&format!("{inner}{INDENT}::std::unreachable();\n"));
                text.push_str(&format!("{inner}}}\n"));
            }
            // CTRL-6: "An unmatched selector uses default or
            // fails", with `switch.unmatched`.
            Otherwise::Unmatched => {
                let library = crate::runtime::NAMESPACE;
                let fail = format!(
                    "::{library}::fail(::{library}::codes::switch_unmatched, \"no case of the `switch` has the selector's value\");"
                );
                if first {
                    text.push_str(&format!("{inner}{fail}\n"));
                } else {
                    text.push_str(&format!(
                        "{inner}else\n{inner}{{\n{inner}{INDENT}{fail}\n{inner}}}\n"
                    ));
                }
            }
        }
        scope.hoisted = outer;
        text.push_str(&format!("{indent}}}\n"));
    }

    /// CTRL-10. Each giving path returns from a value lambda or fills
    /// the optional held outside an expression that can return early.
    pub(super) fn settled(
        &mut self,
        scope: &mut Scope,
        value: &Value,
        held: Option<(&Type, &str, &str)>,
        depth: usize,
        text: &mut String,
    ) {
        let indent = INDENT.repeat(depth);
        match &value.kind {
            ValueKind::Do(_, _, _) => {
                if held.is_some() {
                    text.push_str(&format!("{indent}{{\n"));
                }
                self.settled_run(
                    scope,
                    value,
                    held,
                    depth + usize::from(held.is_some()),
                    text,
                );
                if held.is_some() {
                    text.push_str(&format!("{indent}}}\n"));
                }
            }
            ValueKind::If(arms, _) => {
                if let Some((_, _, name)) = held {
                    let mut last = arms.as_ref();
                    while let Some(Value {
                        kind: ValueKind::If(next, _),
                        ..
                    }) = &last.otherwise
                    {
                        last = next;
                    }
                    if last.otherwise.is_none() {
                        text.push_str(&format!("{indent}{name}.emplace();\n"));
                    }
                }
                let mut whole = String::new();
                self.with_statement_prelude(scope, depth, &mut whole, |emitter, scope, text| {
                    emitter.if_text(scope, SettledIf { arms, held }, depth, text);
                });
                if held.is_some() {
                    text.push_str(&whole);
                } else {
                    self.push_stamped(scope, value.at, &whole, text);
                }
            }
            _ => {
                let mut whole = String::new();
                self.with_statement_prelude(scope, depth, &mut whole, |emitter, scope, text| {
                    if let Some((expected, ty, name)) = held {
                        // CTRL-10, TYPE-8: this leaf supplies the actual payload.
                        if !emitter.accepts(expected, value) {
                            return;
                        }
                        let value = emitter.code_value(scope, value);
                        text.push_str(&format!("{indent}{name}.emplace({ty}({value}));\n"));
                    } else {
                        emitter.give(scope, Some(value), &indent, text);
                    }
                });
                self.push_stamped(scope, value.at, &whole, text);
            }
        }
    }

    fn settled_run(
        &mut self,
        scope: &mut Scope,
        value: &Value,
        held: Option<(&Type, &str, &str)>,
        depth: usize,
        text: &mut String,
    ) {
        let ValueKind::Do(statements, last, _) = &value.kind else {
            return self.settled(scope, value, held, depth, text);
        };
        self.code_block(scope, statements, depth, text);
        // CTRL-5: an unreachable tail supplies no result to the held place.
        if let Some(last) = last
            && !(held.is_some() && statements.leaves())
        {
            self.settled(scope, last, held, depth, text);
        }
    }

    /// A new number for a name the piece makes (`names::temporary`).
    pub(super) fn temporary(&mut self) -> usize {
        self.temporaries += 1;
        self.temporaries - 1
    }

    /// The C++ place `place` is, which an assignment or a `var`
    /// parameter writes (EXPR-3, FN-15): a local, a list's element, a
    /// tuple's position, a struct's field, and a dictionary's entry, at
    /// any depth. `None` for any other.
    pub(super) fn place(&mut self, scope: &mut Scope, place: &Expr) -> Option<String> {
        self.place_held(scope, place, false)
    }

    /// [`Emitter::place`], each list's index held under a name of its
    /// own before the statement where `holds` is true.
    fn place_held(&mut self, scope: &mut Scope, place: &Expr, holds: bool) -> Option<String> {
        // Whether this is the whole place of an assignment that is no
        // compound one; what it is part of is not (EXPR-3).
        let adds = scope.assigning == Some(true);
        if scope.assigning.is_some() {
            scope.assigning = Some(false);
        }
        match &place.kind {
            ExprKind::Local(local) | ExprKind::Narrowed(local) => {
                scope.read = true;
                Some(scope.local(*local))
            }
            ExprKind::Index { base, index } => match &base.ty {
                Type::Tuple(_) => {
                    let ExprKind::Literal(hgl_analyser::hir::Value::Int(position)) = index.kind
                    else {
                        return None;
                    };
                    let base = self.place_held(scope, base, holds)?;
                    Some(format!("::std::get<{position}>({base})"))
                }
                // The list's own place is looked up with the element, once
                // every index is held (FN-15, GEN-20a).
                Type::List { .. } => {
                    if !self.check_any_conversion(&Type::Scalar(hgl_analyser::Scalar::I64), index) {
                        return None;
                    }
                    let site = self.index_location(index);
                    let item = format!("::{}::item", crate::runtime::NAMESPACE);
                    let listed = self.place_held(scope, base, holds)?;
                    let held = holds && !matches!(index.kind, ExprKind::Literal(_));
                    let written = self.expression(scope, index);
                    if held {
                        let name = names::temporary("index", self.temporary());
                        scope
                            .before
                            .push(format!("const ::hgraph::Int {name} = {written};"));
                        return Some(format!("{item}({listed}, {name}{site})"));
                    }
                    Some(format!("{item}({listed}, {written}{site})"))
                }
                // EXPR-3: "A key the dictionary has not is added"
                // (`composites`). FN-15: given to a `var` parameter, the
                // key must be there, and `adds` is false.
                Type::Dict { .. } => {
                    let listed = self.place_held(scope, base, holds)?;
                    self.dict_place(scope, (base, listed), index, holds, adds)
                }
                _ => None,
            },
            ExprKind::NullRead { value, raise, .. } => {
                let written = self.place_held(scope, value, holds)?;
                Some(self.nullable_place(*raise, &written, place.at))
            }
            // EXPR-3: "a field, `point.x = 1`" (`composites`).
            ExprKind::Field { base, member } => {
                let written = self.place_held(scope, base, holds)?;
                self.field_place(&base.ty, written, *member)
            }
            _ => None,
        }
    }

    /// True where `value` refers to a local, constant, or part of one.
    /// A contextual read or an ordered index expression yields a value.
    pub(super) fn refers(&self, value: &Expr) -> bool {
        Reads::refers(self, value)
    }
}

impl Reads for Emitter<'_> {
    fn input(&self, local: LocalId) -> bool {
        self.input_reader(local).is_some() || self.role(local) == super::nodes::Role::Input
    }

    fn checked(&self, local: LocalId) -> bool {
        self.role(local) == super::nodes::Role::Out || self.input_reader(local).is_some()
    }
}

/// What a `switch` does with a value none of its labels has (CTRL-6).
pub(super) enum Otherwise<A> {
    /// Its `default`.
    Default(A),
    /// Its labels name every value.
    Covered,
    /// It fails.
    Unmatched,
}

/// An `if` that stands as a statement, as [`Emitter::if_text`] reads it:
/// one of value code (`hooks`), or one of a graph's (`control`).
pub(super) trait Alternatives<'i>: Copy {
    /// What one branch holds.
    type Arm: Copy;
    /// Its condition's text. `None` where that is refused.
    fn condition(self, emitter: &mut Emitter, scope: &mut Scope) -> Option<String>;
    /// The branch of `true`.
    fn then(self) -> Self::Arm;
    /// The branch of `false`, where one is written.
    fn otherwise(self) -> Option<Self::Arm>;
    /// The `if` that `arm`, a branch of `false`, is, where it is an `else if`.
    fn else_if(arm: Self::Arm) -> Option<Self>;
    /// Writes the statements of `arm`, `depth` levels in.
    fn write(
        arm: Self::Arm,
        emitter: &mut Emitter,
        scope: &mut Scope,
        depth: usize,
        text: &mut String,
    );
}

/// CTRL-10. A direct else-if stays chained only in a hoisted choice.
/// A value lambda has a distinct stamped statement for each choice.
#[derive(Clone, Copy)]
struct SettledIf<'i> {
    arms: &'i Selection,
    held: Option<(&'i Type, &'i str, &'i str)>,
}

impl<'i> Alternatives<'i> for SettledIf<'i> {
    type Arm = (&'i Value, Option<(&'i Type, &'i str, &'i str)>);

    fn condition(self, emitter: &mut Emitter, scope: &mut Scope) -> Option<String> {
        emitter.code_condition(scope, &self.arms.cond)
    }
    fn then(self) -> Self::Arm {
        (&self.arms.then, self.held)
    }
    fn otherwise(self) -> Option<Self::Arm> {
        Some((self.arms.otherwise.as_ref()?, self.held))
    }
    fn else_if((arm, held): Self::Arm) -> Option<Self> {
        let ValueKind::If(arms, _) = &arm.kind else {
            return None;
        };
        held.map(|_| Self { arms, held })
    }
    fn write(
        (arm, held): Self::Arm,
        emitter: &mut Emitter,
        scope: &mut Scope,
        depth: usize,
        text: &mut String,
    ) {
        emitter.settled_run(scope, arm, held, depth, text);
    }
}
