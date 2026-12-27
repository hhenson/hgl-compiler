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

use hgl_analyser::hir::{BinaryOperator, Body, Expr, ExprKind, LocalId, Stmt};
use hgl_analyser::{LocalKind, Program, Type};
use hgl_diagnostics::Location;
use hgl_lower::choice::{hoisted_body, outliving};
use hgl_lower::copies::Copies;
use hgl_lower::graphs::{alternative_statements, switch_cases_cover};
use hgl_lower::optimise::{BytesAppend, Optimisations, bytes_append};
use hgl_lower::statement::statement_at;

use super::Emitter;
use super::calls::changes;
use super::expressions::reads_an_element;
use super::names;
use super::reasons;
use hgl_lower::code::{Bind, Reads, Selection, Value, ValueKind};

mod hooks;
use super::values::INDENT;

/// What the code of one body is written with.
pub(super) struct Scope<'b> {
    /// The body.
    pub(super) body: &'b Body,
    /// ERR-5. A value lambda shares its enclosing body's failure handler.
    propagation: std::cell::OnceCell<hgl_lower::code::Propagation>,
    /// What its `let`s and loops are bound to (the copy rule).
    pub(super) copies: Copies,
    /// The body plans for target-independent optimisations.
    optimisations: Optimisations,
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
    /// While a compound assignment's value is written, until the call it
    /// is starts: that call's first argument is what the place holds,
    /// which it reads after its other arguments (EXPR-18).
    pub(super) updating: bool,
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
    /// Uses of branch locals, including through wiring-time choices and
    /// every branch output (CTRL-1, CTRL-4, EXPR-7, TIME-10).
    pub(super) demands: hgl_lower::references::RouteDemands,
}

impl<'b> Scope<'b> {
    /// Only typed owners that can return an error need a catch.
    pub(super) fn propagation(&self) -> hgl_lower::code::Propagation {
        *self
            .propagation
            .get_or_init(|| hgl_lower::code::Propagation::of(&self.body.statements))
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
        Scope {
            body,
            propagation: Default::default(),
            copies: Copies::of(program, body),
            optimisations: Optimisations::of(body),
            testing: false,
            before: Vec::new(),
            conditional: 0,
            acted: false,
            read: false,
            statement_call: false,
            read_as: None,
            updating: false,
            assigning: None,
            hoisted: Vec::new(),
            result: None,
            local_names,
            ref_ports: std::collections::BTreeMap::new(),
            demands: Default::default(),
        }
    }

    /// A child scope over the same body, sharing `parent`'s precomputed
    /// duplicate-name flags in O(1). Child `compose` functions cannot access
    /// enclosing reference-route parameters, so `ref_ports` starts empty
    /// (CTRL-2).
    pub(super) fn child(program: &Program, parent: &Scope<'b>) -> Scope<'b> {
        Self::with_names(program, parent.body, parent.local_names.clone())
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
        let mut whole = String::new();
        self.with_statement_prelude(scope, depth, &mut whole, |emitter, scope, written| {
            emitter.statement_text(scope, statement, depth, written)
        });
        let at = statement_at(statement, &scope.body.locals);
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
        let start = names::temporary("range_start", self.temporary());
        let limit = names::temporary("range_limit", self.temporary());
        let cursor = names::temporary("range_value", self.temporary());
        let value = self.expression(scope, lower);
        scope
            .before
            .push(format!("const ::hgraph::Int {start} = {value};"));
        let value = self.expression(scope, upper);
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
            Stmt::Return { value: None, .. } => text.push_str(&format!("{indent}return;\n")),
            Stmt::Return {
                value: Some(value), ..
            } => {
                if let Some(expected) = scope.result.clone()
                    && !self.check_any_conversion(&expected, value)
                {
                    return;
                }
                let value = self.expression(scope, value);
                text.push_str(&format!("{indent}return {value};\n"));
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
                let declared = &body.locals[*local];
                let Some(ty) = self.written_type(&declared.ty, declared.at) else {
                    return;
                };
                text.push_str(&format!(
                    "{indent}[[maybe_unused]] {ty} {}{{}};\n",
                    scope.local(*local)
                ));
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
                if let Some(parts) = scope.optimisations.text_append(self.program, statement) {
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
                let holds = changes(value)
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
            // CTRL-10: an `if` that stands as a statement, whose
            // branches' values are dropped.
            Stmt::Expr(
                value @ Expr {
                    kind: ExprKind::If { .. },
                    ..
                },
            ) => {
                self.if_text(scope, WrittenIf(value), depth, text);
            }
            // A block that stands as a statement: its statements, and its
            // value dropped.
            Stmt::Expr(
                block @ Expr {
                    kind: ExprKind::Block { .. },
                    ..
                },
            ) => {
                text.push_str(&format!("{indent}{{\n"));
                self.branch(scope, block, depth + 1, text);
                text.push_str(&format!("{indent}}}\n"));
            }
            // A call stands as a statement as it is; any other value, and
            // a call's that gives one, is dropped.
            Stmt::Expr(value) => {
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
                    Some(default) => Otherwise::Default(default.as_slice()),
                    None if switch_cases_cover(self.program, &selector.ty, cases) => {
                        Otherwise::Covered
                    }
                    None => Otherwise::Unmatched,
                };
                self.switch_text(
                    scope,
                    (&selector.ty, *at, hoists),
                    |emitter, scope| emitter.expression(scope, selector),
                    cases.iter().map(|case| (&case.label, case.body.as_slice())),
                    otherwise,
                    |emitter, scope, statements, depth, text| {
                        let body = hoisted_body(statements, &scope.hoisted, &scope.body.locals);
                        emitter.statements(scope, &body, depth, text);
                    },
                    depth,
                    text,
                );
            }
            Stmt::Assert { condition, .. } if scope.testing => {
                if !self.check_any_conversion(&Type::Scalar(hgl_analyser::Scalar::Bool), condition)
                {
                    return;
                }
                let condition = self.expression(scope, condition);
                let check = names::testing("check");
                text.push_str(&format!("{indent}{check}({condition});\n"));
            }
            // TST-10: the block is run, and the test fails unless it
            // fails with that code; it goes on after the assertion where
            // it does.
            Stmt::AssertRaises {
                code: Some(code),
                body: statements,
                ..
            } if scope.testing => {
                let raises = names::testing("raises");
                text.push_str(&format!(
                    "{indent}{raises}({}, [&] {{\n",
                    names::string(code)
                ));
                // TST-11: the harness tests the escaping failure rather
                // than treating a failed inner assertion as one.
                self.statements(scope, statements, depth + 1, text);
                text.push_str(&format!("{indent}}});\n"));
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
        scope.read = true;
        let Some(at) = append.nullable else {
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
        scope.updating = operator.is_some();
        let written = self.expression(scope, value);
        scope.updating = false;
        written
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
        let Some(ty) = self.written_type(&declared.ty, declared.at) else {
            return;
        };
        let name = scope.local(local);
        let line = match bind {
            None => format!("{ty} {name} = {written};"),
            Some(Bind::Own) => format!("const {ty} {name} = {written};"),
            Some(Bind::Refer) => format!("const {ty}& {name} = {written};"),
        };
        text.push_str(&format!("{indent}[[maybe_unused]] {line}\n"));
    }

    fn code_condition(&mut self, scope: &mut Scope, condition: &Value) -> Option<String> {
        self.accepts(&Type::Scalar(hgl_analyser::Scalar::Bool), condition)
            .then(|| self.code_value(scope, condition))
    }

    fn if_condition(&mut self, scope: &mut Scope, condition: &Expr) -> Option<String> {
        self.check_any_conversion(&Type::Scalar(hgl_analyser::Scalar::Bool), condition)
            .then(|| self.expression(scope, condition))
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
        if !scope.before.is_empty() {
            // What the condition needs run before it would be
            // run once, and not again for each pass.
            let returns = hgl_lower::graphs::returning(Some(condition_of));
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
    pub(super) fn switch_text<'c, A: Copy>(
        &mut self,
        scope: &mut Scope,
        (ty, at, hoists): (&Type, Location, Vec<LocalId>),
        select: impl FnOnce(&mut Self, &mut Scope) -> String,
        cases: impl Iterator<Item = (&'c Expr, A)>,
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
            let label = self.expression(scope, label);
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

    /// Writes the statements of `branch`, a block or the `if` of an
    /// `else if`, `depth` levels in, its value dropped.
    fn branch(&mut self, scope: &mut Scope, branch: &Expr, depth: usize, text: &mut String) {
        if let ExprKind::Block {
            statements,
            value: None,
        } = &branch.kind
        {
            self.statements(scope, statements, depth, text);
        } else {
            // CTRL-5, CTRL-14: the dropped tail is part of the same run.
            self.statements(scope, &alternative_statements(Some(branch)), depth, text);
        }
    }

    /// CTRL-10. Each giving path returns from a value lambda or fills
    /// the optional held outside an expression that can return early.
    pub(super) fn settled(
        &mut self,
        scope: &mut Scope,
        value: &Value,
        held: Option<(&str, &str)>,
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
                if let Some((_, name)) = held {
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
                    if let Some((ty, name)) = held {
                        let value = emitter.code_value(scope, value);
                        text.push_str(&format!("{indent}{name}.emplace({ty}({value}));\n"));
                    } else if scope
                        .result
                        .clone()
                        .is_none_or(|ty| emitter.accepts(&ty, value))
                    {
                        let value = emitter.code_value(scope, value);
                        text.push_str(&format!("{indent}return {value};\n"));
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
        held: Option<(&str, &str)>,
        depth: usize,
        text: &mut String,
    ) {
        let ValueKind::Do(statements, last, _) = &value.kind else {
            return self.settled(scope, value, held, depth, text);
        };
        self.hook_block(scope, statements, depth, text);
        if let Some(last) = last {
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
            // EXPR-3: "a field, `point.x = 1`" (`composites`).
            ExprKind::Field { base, member } => {
                let written = self.place_held(scope, base, holds)?;
                self.field_place(&base.ty, written, *member)
            }
            _ => None,
        }
    }

    /// True where an index of the place `place`, at any depth, may fail.
    pub(super) fn indexed_may_fail(&self, place: &Expr) -> bool {
        match &place.kind {
            ExprKind::Index { base, index } => {
                self.may_fail_here(index) || self.indexed_may_fail(base)
            }
            ExprKind::Field { base, .. } => self.indexed_may_fail(base),
            _ => false,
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
/// one of the typed tree, or one lowering gave (`control`).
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

/// An `if` of the typed tree, whose branches' values are dropped (CTRL-10).
#[derive(Clone, Copy)]
struct WrittenIf<'i>(&'i Expr);

impl<'i> WrittenIf<'i> {
    fn parts(self) -> (&'i Expr, &'i Expr, Option<&'i Expr>) {
        match &self.0.kind {
            ExprKind::If {
                condition,
                then,
                otherwise,
                ..
            } => (condition, then, otherwise.as_deref()),
            _ => unreachable!("made of an `if`"),
        }
    }
}

impl<'i> Alternatives<'i> for WrittenIf<'i> {
    type Arm = &'i Expr;

    fn condition(self, emitter: &mut Emitter, scope: &mut Scope) -> Option<String> {
        let (condition, ..) = self.parts();
        emitter.if_condition(scope, condition)
    }

    fn then(self) -> &'i Expr {
        self.parts().1
    }

    fn otherwise(self) -> Option<&'i Expr> {
        self.parts().2
    }

    fn else_if(arm: &'i Expr) -> Option<Self> {
        matches!(arm.kind, ExprKind::If { .. }).then_some(Self(arm))
    }

    fn write(
        arm: &'i Expr,
        emitter: &mut Emitter,
        scope: &mut Scope,
        depth: usize,
        text: &mut String,
    ) {
        emitter.branch(scope, arm, depth, text);
    }
}

/// CTRL-10. A direct else-if stays chained only in a hoisted choice.
/// A value lambda has a distinct stamped statement for each choice.
#[derive(Clone, Copy)]
struct SettledIf<'i> {
    arms: &'i Selection,
    held: Option<(&'i str, &'i str)>,
}

impl<'i> Alternatives<'i> for SettledIf<'i> {
    type Arm = (&'i Value, Option<(&'i str, &'i str)>);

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
