//! Files and declarations: the units-and-names, functions-and-phases,
//! types-and-values, generics-and-operators, native-boundaries and
//! tests-and-eval chapters.

// Brings every kind into scope by its bare name, so that the grammar reads
// `self.at(KwFn)` and not `self.at(SyntaxKind::KwFn)`.
use crate::kind::SyntaxKind::*;
use crate::parser::{Bracket, Choice, Context, Parser, Verdict};

/// Where the current list of items is written.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Module,
    Application,
    Test,
}

/// The declaration that starts at the cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    Module,
    Use,
    Function,
    Dispatch,
    Mesh,
    Struct,
    Enum,
    Operator,
    Instantiate,
    NativeType,
    NativeFunction,
    Constant,
    /// `errors { ... }`, a module's declared error codes (ERR-16).
    ErrorCodes,
    Test,
    TestContext,
    /// An application's run statement: `run call` or `eval call`.
    Run,
    /// A statement that sets an application's store: `inject ...`, or
    /// a call.
    Store,
    /// `feed`, `subscribe`, `request`, `publish` or `channel` and a name:
    /// an interface (SVC-2).
    Interface,
    /// `adaptor` and a name (SVC-10).
    Adaptor,
    /// `native adaptor` and a name (SVC-30).
    NativeAdaptor,
    /// `bind` and what it binds (SVC-11): an application's statement,
    /// and read as one in a module for the analyser to reject.
    Bind,
    /// `export` before something that is no declaration.
    StrayExport,
    /// An annotation marker separated from its name by a blank line.
    StrayAnnotation,
}

impl Parser<'_> {
    // ---- Roots ----

    /// ```text
    /// source_file = [ NL ], ( module_decl | application_decl ),
    ///               { NL, top_level_item }, [ NL ], EOF ;
    /// ```
    pub(crate) fn source_file(&mut self) {
        self.start(SourceFile);
        // UNIT-1: a file names one module, before anything else.
        // UNIT-14: "An application is one file, headed `application
        // name`, where a module's files are headed `module name`."
        let scope = if self.at(KwModule) {
            let errors = self.errors;
            self.module_decl();
            self.end_of_item(errors, false);
            Scope::Module
        } else if self.at_application() {
            let errors = self.errors;
            self.application_decl();
            self.end_of_item(errors, false);
            Scope::Application
        } else {
            self.expected_rule("`module` or `application`", "UNIT-1");
            Scope::Module
        };
        self.items(scope);
        self.finish();
    }

    /// Declarations with no `module` line before them.
    pub(crate) fn declarations(&mut self) {
        self.start(Fragment);
        self.items(Scope::Module);
        self.finish();
    }

    /// Statements with no block around them.
    pub(crate) fn statements(&mut self) {
        self.start(Fragment);
        loop {
            self.lines(
                "a statement",
                "LEX-6",
                |_| false,
                |parser| parser.statement(),
            );
            if self.at(Eof) {
                break;
            }
            // `lines` stops at a `}`; here no block is open for it to close.
            self.begin_entry();
            self.expected("a statement");
            self.leaf(Error);
        }
        self.finish();
    }

    // ---- Items ----

    /// `{ NL, top_level_item }`, and the items of a test context when
    /// `in_test`:
    ///
    /// ```text
    /// top_level_item = use_decl | declaration | store_statement | bind_statement
    ///                | run_statement ;
    /// declaration = function_decl | struct_decl | enum_decl | operator_decl
    ///             | instantiate_decl | native_type_decl | native_function_decl
    ///             | test_decl | test_context
    ///             | interface_decl | adaptor_decl | native_adaptor_decl ;
    /// test_item = function_decl | struct_decl | enum_decl | test_decl ;
    /// ```
    fn items(&mut self, scope: Scope) {
        let in_test = scope == Scope::Test;
        loop {
            if self.at(Eof) || (in_test && self.at(RBrace)) {
                break;
            }
            // The line breaks before the item have separated it from the
            // last one and are not counted against its first token.
            self.begin_entry();
            let Some(item) = self.item_kind(in_test) else {
                // UNIT-14: keep other statements distinct so the analyser
                // can reject each at its own word (application.statement).
                if self.at_application_statement(scope) {
                    let errors = self.errors;
                    self.start(StoreStmt);
                    self.statement();
                    self.finish();
                    self.end_of_item(errors, false);
                    continue;
                }
                self.expected("a declaration");
                self.skip_to_item(scope);
                continue;
            };
            match item {
                // UNIT-1: one `module` line, and `source_file` has taken it.
                Item::Module => self.error(
                    "a file has one `module` line, and it comes first",
                    "UNIT-1",
                    None,
                ),
                // RUN-1: a run statement is an item of a file. Whether
                // the file is an application's is the analyser's to say
                // (`run.position`).
                Item::Run if !in_test => {}
                // UNIT-14: so is a statement that sets the run's store.
                Item::Store if !in_test => {}
                // SVC-11 item 3: a `bind` among a file's items is read
                // as one; the analyser says whether the file is an
                // application's (`application.statement`).
                Item::Bind if !in_test => {}
                Item::Function
                | Item::Struct
                | Item::Enum
                | Item::Test
                | Item::StrayExport
                | Item::StrayAnnotation => {}
                // TST-1: an unnamed test context holds helper functions,
                // types and named tests. The item is parsed all the same.
                _ if in_test => self.error(
                    "a test context holds functions, structs, enums and named tests",
                    "TST-1",
                    None,
                ),
                _ => {}
            }
            let errors = self.errors;
            self.item(item);
            self.end_of_item(errors, in_test);
        }
    }

    /// Checks what follows an item. `errors` is the error count from
    /// before the item.
    fn end_of_item(&mut self, errors: usize, in_test: bool) {
        if self.errors != errors {
            self.recover_item_tail(in_test);
        } else if !(self.at(Eof) || self.at_line_start() || (in_test && self.at(RBrace))) {
            // LEX-5: a line break separates declarations.
            self.expected_rule("a line break", "LEX-5");
        }
    }

    /// Says which declaration starts at the cursor, from the tokens there.
    /// `None` when none does.
    ///
    /// Every declaration is recognised here, before any of it is parsed,
    /// so that its node can be opened knowing its kind.
    fn item_kind(&self, in_test: bool) -> Option<Item> {
        match self.current() {
            KwModule => return Some(Item::Module),
            KwUse => return Some(Item::Use),
            // TST-17: `@timeout(...)` stands before an integration test.
            // LEX-10: `timeout` is a name with that meaning only here.
            At if self.cut_at(1) => return Some(Item::StrayAnnotation),
            At if self.nth_word(1, "timeout") => return Some(Item::Test),
            // ERR-10: any other annotation stands before a function.
            At => return Some(Item::Function),
            // RUN-1: `eval` or `run` where an item starts begins a run
            // statement. Both are reserved words (LEX-10).
            KwEval | KwRun => return Some(Item::Run),
            // UNIT-14: `store_statement = inject_decl | IDENTIFIER,
            // call_suffix`, what an application sets its run's store
            // with. No declaration begins with either.
            KwInject => return Some(Item::Store),
            Ident if self.nth(1) == LParen => return Some(Item::Store),
            // LEX-10, ERR-16: `errors` begins a block where it begins a
            // top-level item and `{` follows; it is a name elsewhere.
            Ident if self.nth_word(0, "errors") && self.nth(1) == LBrace => {
                return Some(Item::ErrorCodes);
            }
            // LEX-10, SVC-11: `bind` begins a `bind` where a top-level
            // item begins and a name follows it, at once or after its
            // own braces. `export` is never written on one.
            Ident if self.at_bind(!in_test) => return Some(Item::Bind),
            // UNIT-14, LEX-10: `bind{limit: 2}(1)` is an ordinary call.
            Ident if self.call_configuration_at(1) => return Some(Item::Store),
            _ => {}
        }
        // `export` may come first; the declaration is named by what
        // follows it.
        let exported = self.at(KwExport);
        let n = usize::from(exported);
        if exported && self.cut_at(n) {
            return Some(Item::StrayExport);
        }
        let item = match self.nth(n) {
            KwFn | KwImpl => Item::Function,
            KwAbstract | KwStruct => Item::Struct,
            KwEnum => Item::Enum,
            KwOperator => Item::Operator,
            // LEX-10, GEN-39a: only before a declaration's name.
            Ident if self.nth_word(n, "dispatch") && self.declaration_name_at(n + 1, !in_test) => {
                Item::Dispatch
            }
            Ident if self.nth_word(n, "mesh") && self.declaration_name_at(n + 1, !in_test) => {
                Item::Mesh
            }
            KwInstantiate => Item::Instantiate,
            KwTest if self.nth(n + 1) == LBrace => Item::TestContext,
            KwTest => Item::Test,
            // LEX-10, TST-17: `integration_test` is a name that takes
            // its meaning "before a test's name".
            Ident if self.nth_word(n, "integration_test") && self.nth(n + 1) == Ident => Item::Test,
            // LEX-9, LEX-10: `const` and `native` are names that take a
            // meaning from where they stand. Before `fn` or `type` at the
            // start of a declaration, they are modifiers.
            Ident if self.nth_word(n, "const") && self.nth(n + 1) == KwFn => Item::Function,
            // UNIT-13: before a name, `const` begins a constant.
            Ident if self.nth_word(n, "const") && self.nth(n + 1) == Ident => Item::Constant,
            Ident if self.nth_word(n, "native") && self.nth_word(n + 1, "type") => Item::NativeType,
            // SVC-2 item 7, LEX-10: `feed`, `subscribe`, `request`,
            // `publish`, `channel` and `adaptor` begin a declaration where
            // a top-level item begins, after `export` too, and a name
            // follows the word; `adaptor` after `native` as well.
            // Elsewhere each is a name: `fn feed()` declares a function,
            // and `feed(1)` is a call (a store statement, above).
            // LEX-5: at file scope one line break can follow `export`,
            // `native`, or the declaration word. In a test the service
            // word and the name after it share a line.
            Ident if self.at_interface_word(n, !in_test) => Item::Interface,
            Ident if self.at_adaptor_word(n, !in_test) => Item::Adaptor,
            Ident if self.at_native_adaptor_words(n, !in_test) => Item::NativeAdaptor,
            // `native impl` begins a native candidate of an operator:
            // `impl` is a reserved word, so nothing else follows `native`
            // with it.
            Ident
                if self.nth_word(n, "native")
                    && (self.nth(n + 1) == KwFn
                        || self.nth(n + 1) == KwImpl
                        || self.nth_word(n + 1, "const") && self.nth(n + 2) == KwFn) =>
            {
                Item::NativeFunction
            }
            _ if exported => Item::StrayExport,
            _ => return None,
        };
        Some(item)
    }

    /// Parses the declaration `item_kind` found at the cursor.
    fn item(&mut self, item: Item) {
        match item {
            Item::Module => self.module_decl(),
            Item::Use => self.use_decl(),
            Item::Function => self.function_decl(),
            Item::Dispatch | Item::Mesh => {
                // GEN-39a, MESH-1: a graph signature with an optional default body.
                self.start(FnDecl);
                self.eat(KwExport);
                self.bump();
                self.expect_name(if item == Item::Mesh {
                    "a mesh name"
                } else {
                    "a dispatch name"
                });
                // GEN-40: a mesh's key may name its parts, as a `subscribe`'s.
                self.callable_header(item == Item::Mesh, true);
                self.function_body(false);
                self.finish();
            }
            Item::Struct => self.struct_decl(),
            Item::Enum => self.enum_decl(),
            Item::Operator => self.operator_decl(),
            Item::Instantiate => self.instantiate_decl(),
            Item::NativeType => self.native_type_decl(),
            Item::NativeFunction => self.native_function_decl(),
            Item::Constant => self.constant_decl(),
            Item::ErrorCodes => self.error_codes_decl(),
            Item::Test => self.test_decl(),
            Item::TestContext => self.test_context(),
            Item::Run => self.run_statement(),
            Item::Store => self.store_statement(),
            Item::Interface => self.interface_decl(),
            Item::Adaptor => self.adaptor_decl(),
            Item::NativeAdaptor => self.native_adaptor_decl(),
            Item::Bind => self.bind_statement(),
            Item::StrayExport => {
                self.leaf(Error);
                self.expected("a declaration");
            }
            Item::StrayAnnotation => {
                self.expected_rule("an annotation name after `@`", "LEX-5");
                self.leaf(Error);
            }
        }
    }

    /// UNIT-14: after ruling out declarations and ordinary store items,
    /// a name can still begin a generic call (EXPR-10) or assignment
    /// (EXPR-3). Recovery must stop at the same words as normal parsing.
    fn at_application_statement(&self, scope: Scope) -> bool {
        scope == Scope::Application
            && (super::is_statement_keyword(self.current())
                || matches!(self.current(), KwIf | Ident))
    }

    /// Steps over tokens, into one `Error` node, up to the next line that
    /// starts an item. Takes at least one token.
    fn skip_to_item(&mut self, scope: Scope) {
        let mut depth = 0usize;
        self.start(Error);
        loop {
            match self.current() {
                LBrace => depth += 1,
                RBrace => depth = depth.saturating_sub(1),
                _ => {}
            }
            self.bump();
            if self.at(Eof) {
                break;
            }
            if depth == 0 {
                // The `}` that closes the enclosing test context.
                if scope == Scope::Test && self.at(RBrace) {
                    break;
                }
                if self.at_line_start()
                    && (self.item_kind(scope == Scope::Test).is_some()
                        || self.at_application_statement(scope))
                {
                    break;
                }
            }
        }
        self.finish();
    }

    /// Takes an `export` that stands before a declaration the grammar
    /// gives no exported form, and reports it.
    fn no_export(&mut self) {
        if self.at(KwExport) {
            self.bump();
            self.expected(
                "`fn`, `const fn`, `const`, `struct`, `enum`, `operator` or `native type`",
            );
        }
    }

    /// ```text
    /// constant_decl = [ "export" ], "const", IDENTIFIER, ":", value_type,
    ///     "=", const_expression ;
    /// ```
    ///
    /// UNIT-13: "A constant, `const name: T = expression`, names one
    /// ordinary value of the type T."
    fn constant_decl(&mut self) {
        self.start(ConstantDecl);
        self.eat(KwExport);
        self.expect_word("const");
        self.expect_name("a constant's name");
        if self.eat(Colon) {
            self.type_();
        } else {
            self.expected_rule("`:`", "UNIT-13");
        }
        // The value is on the declaration's line, as a field's default
        // is: an `=` on a later line begins nothing (LEX-5).
        if self.at_assign_on_line() {
            self.eat_assign();
            self.expression();
        } else {
            self.expected_rule("`=`", "UNIT-13");
        }
        self.finish();
    }

    // ---- Units and names ----

    /// `module_decl = "module", module_path, [ "part", IDENTIFIER ] ;`
    fn module_decl(&mut self) {
        self.start(ModuleDecl);
        self.bump();
        self.module_path();
        if self.eat(KwPart) {
            self.expect_name("a part name");
        }
        self.finish();
    }

    /// True at `application` followed by a name. LEX-10: `application`
    /// is a name that takes its meaning "at the head of a file".
    fn at_application(&self) -> bool {
        self.nth_word(0, "application") && self.nth(1) == Ident
    }

    /// `application_decl = "application", module_path ;`
    fn application_decl(&mut self) {
        self.start(ApplicationDecl);
        self.bump();
        self.module_path();
        self.finish();
    }

    /// ```text
    /// run_statement = run_expression | eval_expression ;
    /// ```
    ///
    /// The cursor is on `run` or `eval`.
    fn run_statement(&mut self) {
        self.start(RunStmt);
        let kind = if self.at(KwEval) { EvalExpr } else { RunExpr };
        self.run_form(kind);
        self.finish();
    }

    /// `store_statement = inject_decl | IDENTIFIER, call_suffix ;`
    ///
    /// UNIT-14: "Between its declarations and its run statement it may
    /// inject `run_config`, giving the run's configuration its defaults
    /// (RUN-6), and set the run's store: `inject global_state`, and then
    /// calls of `put` on it." Which names and which calls is the
    /// analyser's to say (`application.statement`).
    fn store_statement(&mut self) {
        self.start(StoreStmt);
        if self.at(KwInject) {
            self.inject_decl();
        } else {
            // `item_kind` has seen a name and a call suffix, and no
            // more of an expression than that.
            self.named_call_stmt();
        }
        self.finish();
    }

    /// `module_path = IDENTIFIER, { ".", IDENTIFIER } ;`
    fn module_path(&mut self) {
        self.start(ModulePath);
        self.expect_name("a module name");
        while self.eat(Dot) {
            self.expect_name("a module name");
        }
        self.finish();
    }

    /// ```text
    /// use_decl = "use", module_path, ( "::", import_set | "as", IDENTIFIER ) ;
    /// import_set = "{", import_name, { ",", import_name }, [ "," ], "}" ;
    /// ```
    fn use_decl(&mut self) {
        self.start(UseDecl);
        self.bump();
        self.module_path();
        if self.eat(ColonColon) {
            if self.at(LBrace) && !self.cut() {
                self.start(ImportSet);
                self.bump();
                // LEX-5: line breaks do not count inside an import set.
                self.nested(Context::PLAIN, |parser| {
                    if parser.at(RBrace) {
                        parser.expected("a name");
                    }
                    parser.list(RBrace, "a name", true, |parser| {
                        parser.eat(Ident);
                    });
                });
                self.finish();
            } else {
                self.expected("`{`");
            }
        } else if self.eat(KwAs) {
            // LEX-5: no name is taken across a blank line.
            if self.at(Ident) && !self.cut() {
                self.declare_alias();
            }
            self.expect_name("a name");
        } else {
            self.expected("`::` or `as`");
        }
        self.finish();
    }

    // ---- Functions ----

    /// ```text
    /// function_decl = { warning_annotation, NL },
    ///     [ "export" | "impl" ], [ "const" ], "fn",
    ///     callable_name, [ generic_parameters ], [ configuration_parameters ],
    ///     function_signature, [ requires_clause ], { expect_clause },
    ///     function_body ;
    /// function_body = "=>", expression | block ;
    /// ```
    fn function_decl(&mut self) {
        self.start(FnDecl);
        // ERR-10: `@suppress_warning("...")` stands on the lines before a
        // named function.
        let mut annotated = false;
        while self.at(At) {
            annotated = true;
            self.warning_annotation();
            if self.cut() {
                self.expected_rule("a function declaration", "ERR-10");
                self.finish();
                return;
            }
            if self.at_line_start() {
                self.begin_entry();
            } else if !self.at(Eof) {
                self.expected_rule("a line break", "ERR-10");
            }
        }
        if annotated && self.item_kind(false) != Some(Item::Function) {
            self.expected_rule("a function declaration", "ERR-10");
            self.finish();
            return;
        }

        if self.eat(KwExport) {
            if self.at(KwImpl) && !self.cut() {
                // The grammar has `export` or `impl`, and no form with
                // both: a candidate is reached through its operator
                // (UNIT-3).
                self.expected("`fn` or `const`");
                self.bump();
            }
        } else {
            self.eat(KwImpl);
        }
        // FN-5: `const` is a modifier here because `fn` follows it. As the
        // function's name, after `fn`, it is an ordinary identifier.
        // GEN-4: `impl const fn` is a value candidate of its operator.
        if self.at_word("const") && self.nth(1) == KwFn && !self.cut() {
            self.bump();
        }
        self.expect(KwFn);
        self.expect_name("a function name");
        self.callable_header(false, true);
        self.expect_clauses();
        self.function_body(true);
        self.finish();
    }

    fn function_body(&mut self, required: bool) {
        // LEX-5: `=>` cannot begin a declaration, so it may start a line.
        if self.at(FatArrow) && !self.cut() {
            self.arrow_body();
        } else if self.at(LBrace) {
            self.body_block();
        } else if required {
            self.expected("`=>` or `{`");
        }
    }

    /// `{ expect_clause }` after a declaration's signature and its
    /// `requires`, each clause on a line of its own or not (FN-20).
    ///
    /// LEX-10: `expect` is a contextual name, "at the head of a clause
    /// after a declaration's signature". There, and only there, it begins
    /// a clause; a function, a parameter or a local may be named `expect`.
    /// A blank line ends the declaration's header, as it ends any
    /// statement (LEX-5).
    fn expect_clauses(&mut self) {
        while self.at_word("expect") && !self.cut() {
            self.expect_clause();
        }
    }

    /// `expect_clause = "expect", expression, "raises", STRING_LITERAL ;`
    ///
    /// FN-20: "a line that lists none is incomplete
    /// (`syntax.expected_token`)". The code is last on the line, so the
    /// condition ends at `raises`, a reserved word that continues no
    /// expression, and the body's `{` after it is no part of the clause.
    fn expect_clause(&mut self) {
        self.start(ExpectClause);
        self.bump();
        if self.goes_on("a condition") {
            self.expression();
            if self.eat(KwRaises) {
                self.expect(Str);
            } else {
                self.expected_rule("`raises` and the code the line lists", "FN-20");
            }
        }
        self.finish();
    }

    /// FN-20: "A declaration with no body, an operator's or a native one,
    /// takes no `expect`." The clause is read, so what follows it is
    /// read as it would be, and reported once. A line that begins
    /// `expect(`, the `(` directly after the name, may be a call
    /// (LEX-27): a store statement of an application (UNIT-14), which may
    /// follow the declaration. It is a clause when `raises` follows:
    /// `expect(x > 0) raises ...` and `expect (x > 0) raises ...` both are.
    fn no_expect_clauses(&mut self, what: &str) {
        while self.at_word("expect")
            && !self.cut()
            && !(self.broken()
                && self.nth(1) == LParen
                && self.adjacent_at(1)
                && !self.raises_follows())
        {
            self.error(
                &format!("{what} takes no `expect`: it has no body whose call it guards"),
                "FN-20",
                Some("an `expect` line is written on a function or an `impl` candidate"),
            );
            self.expect_clause();
        }
    }

    /// True when a `raises` (FN-20) follows the condition the name under
    /// the cursor begins: the line is an `expect` clause, not a statement,
    /// which no `raises` is part of. The condition is read as the clause
    /// reads it, then taken back, so it ends where LEX-5 ends it, across a
    /// line break where an operator waits for its operand (EXPR-10 among
    /// them) and at a blank line. The probe reads the `(` as a
    /// parenthesis, a level deeper than a call's argument list, so it
    /// keeps nothing it learns ([`Parser::choose_apart`]).
    fn raises_follows(&mut self) -> bool {
        let verdict = self.choose_apart(Choice::ExpectClause, |parser| {
            parser.bump();
            parser.expression();
            if parser.at(KwRaises) && !parser.cut() {
                Verdict::Yes
            } else {
                Verdict::No
            }
        });
        verdict == Verdict::Yes
    }

    /// `warning_annotation = "@", "suppress_warning", "(", STRING_LITERAL, ")" ;`
    fn warning_annotation(&mut self) {
        self.start(WarningAnnotation);
        self.bump();
        // LEX-10: `suppress_warning` is a name with a meaning only here.
        if self.at_word("suppress_warning") && !self.cut() {
            self.bump();
        } else {
            self.expected_rule("`suppress_warning`", "ERR-10");
        }
        if self.at(LParen) && !self.cut() {
            // LEX-27: an annotation's argument is a call's.
            self.attached(Bracket::Call);
            self.bump();
            self.nested(Context::PLAIN, |parser| {
                parser.expect(Str);
                parser.close(RParen);
            });
        } else {
            self.expected("`(`");
        }
        self.finish();
    }

    /// The part of a declaration shared by functions, operators, native
    /// functions and interfaces: `[ generic_parameters ], [ configuration_parameters ],
    /// function_signature, [ requires_clause ]`.
    pub(super) fn callable_header(&mut self, subscription: bool, trailing: bool) {
        if self.at(Lt) && !self.nl() {
            self.generic_params();
        }
        // FN-18: a declaration puts its configuration parameters before the parentheses.
        if self.at(LBrace) && !self.cut() {
            self.configuration_params();
        }
        self.signature(subscription, trailing);
        // A `requires` clause may stand on its own line.
        if self.at(KwRequires) && !self.nl() {
            self.requires_clause();
        }
    }

    /// `configuration_parameters = "{", parameter, { ",", parameter }, [ "," ], "}" ;`
    ///
    /// FN-18: a declaration's braced configuration parameters. The
    /// cursor is on the `{`.
    pub(super) fn configuration_params(&mut self) {
        self.start(ConfigParamList);
        self.bump();
        self.nested(Context::PLAIN, |parser| {
            if parser.at(RBrace) {
                parser.expected_rule("a configuration parameter", "FN-18");
            }
            parser.list(RBrace, "a configuration parameter", true, |parser| {
                // GEN-45: declaration metadata, separate from options.
                if parser.at_word("ordered")
                    && parser.nth(1) == Colon
                    && matches!(parser.nth(2), KwFalse | KwTrue | KwRequires)
                {
                    parser.start(OrderStatement);
                    parser.bump();
                    parser.bump();
                    if parser.at(KwRequires) {
                        parser.requires_clause();
                    } else {
                        parser.expect(KwFalse);
                    }
                    parser.finish();
                } else {
                    parser.parameter(false);
                }
            });
        });
        self.finish();
    }

    /// ```text
    /// function_signature = "(", [ parameters ], ")", [ "->", [ "ref" ], type ] ;
    /// parameters = parameter, { ",", parameter }, [ "," ] ;
    /// ```
    fn signature(&mut self, subscription: bool, trailing: bool) {
        // The parameter list is required, so one line break before it is
        // ignored: the declaration is incomplete without it.
        if self.at(LParen) && !self.cut() {
            // LEX-27: `fn f(x)` and `fn f<T>(x)`, with nothing before the
            // `(`.
            self.attached(Bracket::Parameters);
            self.start(ParamList);
            self.bump();
            self.nested(Context::PLAIN, |parser| {
                parser.list(RParen, "a parameter", trailing, |parser| {
                    parser.parameter(subscription)
                });
            });
            self.finish();
        } else {
            self.expected("`(`");
        }
        // LEX-5: a result arrow may start a line.
        if self.at(Arrow) && !self.nl() {
            self.start(ReturnType);
            self.bump();
            // FN-16: "and its result, `-> ref f64`". The mark is a mode
            // of the result, no part of its type; which functions may
            // take it is for the analyser.
            self.eat(KwRef);
            self.type_();
            self.finish();
        }
    }

    /// `"->", type`: the result of an anonymous function or of a
    /// constraint call, which takes no `ref` (FN-16 gives the mark to a
    /// declared function's result alone).
    pub(crate) fn return_type(&mut self) {
        self.start(ReturnType);
        self.bump();
        // A body or the end of the constraint follows, and no slice's `::`.
        self.nested(self.context.within_slice_part(), Self::type_);
        self.finish();
    }

    /// `"=>", expression`
    ///
    /// FN-10: the body is the whole expression, up to the enclosing
    /// delimiter, a comma at the level of the enclosing list, or a line
    /// break that counts. That is where `expression` stops in any case.
    pub(crate) fn arrow_body(&mut self) {
        self.start(ArrowBody);
        self.bump();
        self.expression();
        self.finish();
    }

    /// ```text
    /// parameter = [ "ref" ], IDENTIFIER, ":", type, [ "=", const_expression ]
    ///           | "const", IDENTIFIER, ":", value_type, [ "=", const_expression ]
    ///           | "var", IDENTIFIER, ":", value_type
    ///           | [ "const" ], IDENTIFIER, ":", pack, [ "=", const_expression ]
    ///           | IDENTIFIER, ":", function_type ;
    /// ```
    ///
    /// One permissive form is parsed: an optional `const`, a name, a type
    /// or pack, an optional default. The grammar admits `const` and a
    /// default on a pack so that FN-8 rejects them by rule; that and
    /// which other combinations mean something is for the analyser.
    ///
    /// FN-15: a `var` parameter is `"var", IDENTIFIER, ":", value_type`,
    /// and no more: it is no pack and has no default, so neither is
    /// read after one, and what is written there is not expected.
    ///
    /// FN-16: a `ref` parameter is `"ref"`, a name, a type and an
    /// optional default: "A `ref` parameter is neither `const` nor a
    /// pack", so no `const` and no `...` is read after the mark. Which
    /// functions may take it is for the analyser.
    fn parameter(&mut self, subscription: bool) {
        let var = self.at(KwVar);
        let reference = self.at(KwRef);
        let constant = self.at_word("const") && self.nth(1) == Ident;
        if !self.at(Ident) && !var && !reference {
            return;
        }
        self.start(Param);
        if var || reference {
            self.bump();
            if !self.at(Ident) {
                self.expected("a parameter's name");
                self.finish();
                return;
            }
        } else if constant {
            // FN-5, LEX-9: `const` is a modifier only before the
            // parameter's name. In `const: i64` it is the name.
            self.bump();
        }
        self.bump();
        if self.eat(Colon) {
            if self.at_line_start() && self.at_interface_word(0, false) {
                self.expected("a type");
                self.finish();
                return;
            }
            if !var
                && !reference
                && !constant
                && (self.at(KwFn) || self.at_word("const") && self.nth(1) == KwFn)
            {
                self.function_type();
                self.finish();
                return;
            }
            if !var && !reference && self.at(Ellipsis) {
                self.pack();
            } else if subscription {
                self.subscription_type();
            } else {
                self.type_();
            }
        } else {
            self.expected("`:`");
        }
        if !var && self.at_assign() {
            self.eat_assign();
            self.expression();
        }
        self.finish();
    }

    /// FN-8: `...T` is positional, `...{T}` named. A named pack may name
    /// the function parameter its arguments are declared for.
    ///
    /// ```text
    /// pack = "...", type, [ cardinality ]
    ///      | "...", "{", type, [ "for", IDENTIFIER, [ "without", without_names ] ],
    ///        "}", [ cardinality ] ;
    /// ```
    fn pack(&mut self) {
        self.bump();
        if self.at(LBrace) {
            self.start(PackType);
            self.bump();
            self.nested(Context::PLAIN, |parser| {
                parser.type_();
                if parser.at(KwFor) {
                    parser.pack_for();
                }
                parser.close(RBrace);
            });
            self.finish();
        } else {
            self.type_();
        }
        // GEN-10: a cardinality follows the pack it bounds. A `{` after a
        // glued `>=` begins the default (LEX-17), not a cardinality.
        if self.at(LBrace) && !self.at_assign() {
            self.cardinality();
        }
    }

    /// FN-8: `"for", IDENTIFIER, [ "without", IDENTIFIER, { ",", IDENTIFIER } ]`.
    fn pack_for(&mut self) {
        self.start(PackFor);
        self.bump();
        self.expect_name("a function parameter's name");
        // LEX-10: `without` is contextual; it can also be a name.
        if self.at_word("without") {
            self.bump();
            self.expect_name("an exclusion name");
            while self.eat(Comma) {
                self.expect_name("an exclusion name");
            }
        }
        self.finish();
    }

    /// FN-17: `[ "const" ], "fn", "(", [ function_type_parameters ],
    /// ")", [ "->", [ "ref" ], type ]`. An input is a type with an
    /// optional name, or a pack (GEN-17).
    fn function_type(&mut self) {
        self.start(FunctionType);
        if self.at_word("const") {
            self.bump();
        }
        self.expect(KwFn);
        if self.at(LParen) {
            self.attached(Bracket::Parameters);
            self.start(ParamList);
            self.bump();
            self.nested(Context::PLAIN, |parser| {
                parser.list(RParen, "a function type parameter", true, |parser| {
                    parser.start(FunctionTypeParam);
                    if parser.at(Ellipsis) {
                        parser.pack();
                    } else {
                        if parser.at(Ident) && parser.nth(1) == Colon {
                            parser.bump();
                            parser.bump();
                        }
                        parser.type_();
                    }
                    parser.finish();
                });
            });
            self.finish();
        } else {
            self.expected("`(`");
        }
        if self.at(Arrow) && !self.nl() {
            self.start(ReturnType);
            self.bump();
            self.eat(KwRef);
            self.type_();
            self.finish();
        }
        self.finish();
    }

    // ---- Structures and enumerations ----

    /// ```text
    /// struct_decl = [ "export" ], [ "abstract" ], "struct", IDENTIFIER,
    ///     [ generic_parameters ], [ ":", named_type, { ",", named_type } ],
    ///     [ requires_clause ],
    ///     "{", [ NL ], [ struct_member, { NL, struct_member }, [ NL ] ], "}" ;
    /// ```
    fn struct_decl(&mut self) {
        self.start(StructDecl);
        self.eat(KwExport);
        self.eat(KwAbstract);
        self.expect(KwStruct);
        self.expect_name("a struct name");
        if self.at(Lt) && !self.nl() {
            self.generic_params();
        }
        if self.at(Colon) && !self.nl() {
            self.start(StructBases);
            self.bump();
            loop {
                if self.at(Ident) && !self.cut() {
                    self.named_type();
                } else {
                    self.expected("a type name");
                    break;
                }
                if !self.eat(Comma) {
                    break;
                }
            }
            self.finish();
        }
        if self.at(KwRequires) && !self.nl() {
            self.requires_clause();
        }
        if self.at(LBrace) {
            self.check_body_brace();
            self.bump();
            self.nested(Context::BLOCK, |parser| {
                // LEX-5: one member to a line.
                parser.lines(
                    "a field",
                    "LEX-5",
                    |_| false,
                    |parser| parser.struct_member(),
                );
                parser.close_brace();
            });
        } else {
            self.expected("`{`");
        }
        self.finish();
    }

    /// ```text
    /// struct_member = member_name, ":", type, [ "=", const_expression ]
    ///               | member_name, "=", const_expression ;
    /// ```
    fn struct_member(&mut self) {
        // LEX-9: `time` may name a field.
        if !self.at_member_name() {
            return;
        }
        self.start(StructMember);
        self.bump();
        let typed = self.eat(Colon);
        if typed {
            self.type_();
        }
        if self.at_assign_on_line() {
            self.eat_assign();
            let context = Context {
                field_default: true,
                ..self.context
            };
            self.nested(context, Self::expression);
        } else if !typed {
            self.expected("`:` or `=`");
        }
        self.finish();
    }

    /// ```text
    /// enum_decl = [ "export" ], "enum", IDENTIFIER,
    ///     "{", [ NL ], [ enum_member, { ",", [ NL ], enum_member }, [ "," ] ], [ NL ], "}" ;
    /// enum_member = member_name, [ "=", const_expression ] ;
    /// ```
    fn enum_decl(&mut self) {
        self.start(EnumDecl);
        self.eat(KwExport);
        self.expect(KwEnum);
        self.expect_name("an enum name");
        if self.at(LBrace) {
            self.check_body_brace();
            self.bump();
            // Line breaks count here: the grammar admits one after `{`,
            // after a comma and before `}`, and the list helper asks for
            // them in just those places.
            self.nested(Context::BLOCK, |parser| {
                parser.list(RBrace, "an enum member", true, |parser| {
                    // LEX-9: a member may take a type's reserved name,
                    // as the `error` of `/{zero: .error}` does.
                    if !parser.at_member_name() {
                        return;
                    }
                    parser.start(EnumMember);
                    parser.bump();
                    if parser.at_assign_on_line() {
                        parser.eat_assign();
                        parser.expression();
                    }
                    parser.finish();
                });
            });
        } else {
            self.expected("`{`");
        }
        self.finish();
    }

    // ---- Error codes ----

    /// ```text
    /// error_codes_decl = "errors", "{", [ NL ], STRING_LITERAL,
    ///     { ",", [ NL ], STRING_LITERAL }, [ "," ], [ NL ], "}" ;
    /// ```
    ///
    /// ERR-16: "one or more string literals, each a code". Whether the
    /// module has one block, and what each code is, are the analyser's.
    fn error_codes_decl(&mut self) {
        self.start(ErrorCodesDecl);
        // `item_kind` has seen the name and the brace.
        self.bump();
        self.check_body_brace();
        self.bump();
        self.nested(Context::BLOCK, |parser| {
            if parser.at(RBrace) {
                // `list` accepts no entries; a block holds a code.
                parser.expected_rule("an error code", "ERR-16");
            }
            parser.list(RBrace, "an error code", true, |parser| {
                if parser.at(Str) {
                    parser.leaf(ErrorCode);
                }
            });
        });
        self.finish();
    }

    // ---- Operators ----

    /// ```text
    /// operator_decl = [ "export" ], "operator", callable_name, [ generic_parameters ],
    ///     function_signature, [ requires_clause ], { operator_properties } ;
    /// ```
    fn operator_decl(&mut self) {
        self.start(OperatorDecl);
        // UNIT-3 and GEN-4: `export` belongs to the operator declaration.
        self.eat(KwExport);
        self.expect(KwOperator);
        self.expect_name("an operator name");
        self.callable_header(false, true);
        self.no_expect_clauses("an operator's declaration");
        // LEX-10: `properties` is a name with a meaning only here. Like
        // `requires`, a properties clause may stand on its own line.
        // LEX-5: a `properties` clause continues its operator declaration.
        while self.at_word("properties") && !self.cut() {
            self.operator_properties();
        }
        self.finish();
    }

    /// ```text
    /// operator_properties = "properties", "<", value_type, { ",", value_type }, ">",
    ///     "{", operator_property, { ",", operator_property }, [ "," ], "}" ;
    /// ```
    fn operator_properties(&mut self) {
        self.start(OperatorProperties);
        self.bump();
        if self.at(Lt) && !self.nl() {
            self.attached(Bracket::Generics);
            self.angle_list("a type", false, false, None, None, |parser| {
                parser.type_();
            });
        } else {
            self.expected("`<`");
        }
        if self.at(LBrace) && !self.cut() {
            self.bump();
            // LEX-5: line breaks do not count inside a property list.
            self.nested(Context::PLAIN, |parser| {
                if parser.at(RBrace) {
                    parser.expected("a property");
                }
                parser.list(RBrace, "a property", true, |parser| {
                    parser.operator_property()
                });
            });
        } else {
            self.expected("`{`");
        }
        self.finish();
    }

    /// `operator_property = "associative" | "commutative" | "identity", "=", const_expression ;`
    fn operator_property(&mut self) {
        if !self.at(Ident) {
            return;
        }
        let known = ["associative", "commutative", "identity"].contains(&self.text(0));
        if !known {
            self.expected("`associative`, `commutative` or `identity`");
        }
        self.start(OperatorProperty);
        let identity = self.at_word("identity");
        self.bump();
        if identity {
            if self.at_assign() {
                self.eat_assign();
                self.expression();
            } else {
                self.expected("`=`");
            }
        } else if self.at_assign() {
            // Only `identity` has a value; the others are bare markers.
            // The value is read all the same, so that the list goes on.
            self.expected("`,` or `}`");
            self.eat_assign();
            self.expression();
        }
        self.finish();
    }

    /// ```text
    /// instantiate_decl = "instantiate", instantiation, { ",", instantiation }, [ "," ] ;
    /// instantiation = callable_name, "<", materialization_argument,
    ///     { ",", materialization_argument }, [ "," ], ">" ;
    /// ```
    fn instantiate_decl(&mut self) {
        self.start(InstantiateDecl);
        self.no_export();
        self.expect(KwInstantiate);
        loop {
            self.start(Instantiation);
            self.expect_name("a function name");
            if self.at(Lt) && !self.nl() {
                self.attached(Bracket::Generics);
                self.start(GenericArgs);
                self.argument_list(false, Self::materialization_argument);
                self.finish();
            } else {
                self.expected("`<`");
            }
            self.finish();
            if !self.eat(Comma) {
                break;
            }
            // A comma may end the list. It goes on only when another
            // instantiation follows.
            if !(self.at(Ident) && self.nth(1) == Lt) || self.cut() {
                break;
            }
        }
        self.finish();
    }

    // ---- Native boundaries ----

    /// ```text
    /// native_type_decl = [ "export" ], "native", "type", IDENTIFIER,
    ///     [ native_type_body ] ;
    /// native_type_body = "{", [ NL ],
    ///     [ native_property, { NL, native_property }, [ NL ] ], "}" ;
    /// native_property = member_name, ":", value_type ;
    /// ```
    ///
    /// NATIVE-6: "A native type may declare read-only properties, each a
    /// name and an ordinary value type, written as a struct's typed
    /// fields are."
    fn native_type_decl(&mut self) {
        self.start(NativeTypeDecl);
        self.eat(KwExport);
        self.expect_word("native");
        self.expect_word("type");
        self.expect_name("a type name");
        // The native type body takes the same layout as a struct (LEX-5).
        if self.at(LBrace) {
            self.check_body_brace();
            self.bump();
            self.nested(Context::BLOCK, |parser| {
                // LEX-5: one property to a line.
                parser.lines(
                    "a property",
                    "LEX-5",
                    |_| false,
                    |parser| parser.native_property(),
                );
                parser.close_brace();
            });
        }
        self.finish();
    }

    /// `native_property = member_name, ":", value_type ;`
    fn native_property(&mut self) {
        // LEX-9: any word names a member. What is no name is left for
        // the caller's line discipline, as a struct's member is.
        if !self.at_member_name() {
            return;
        }
        self.start(NativeProperty);
        self.bump();
        if self.eat(Colon) {
            self.type_();
        } else {
            self.expected("`:`");
        }
        self.finish();
    }

    /// ```text
    /// native_function_decl = [ "export" ], "native", [ "const" ], "fn",
    ///     callable_name, [ generic_parameters ], function_signature,
    ///     [ requires_clause ]
    ///   | "native", [ "impl" ], [ "const" ], "fn", callable_name,
    ///     [ generic_parameters ], function_signature, [ requires_clause ],
    ///     [ native_contract_body ] ;
    /// ```
    ///
    /// NATIVE-1: "A native function that is no candidate is private
    /// unless exported, as a function is (UNIT-3). `export` is written
    /// on its declaration, the form with no body, and nowhere else."
    fn native_function_decl(&mut self) {
        self.start(NativeFnDecl);
        let exported = self.eat(KwExport);
        self.expect_word("native");
        // NATIVE-1: `native impl` declares a candidate of an operator.
        if self.at(KwImpl) && !self.cut() {
            if exported {
                // The grammar has `export` or `impl`, and no form with
                // both: a candidate is reached through its operator
                // (UNIT-3).
                self.expected("`fn` or `const`");
            }
            self.bump();
        }
        if self.at_word("const") && !self.cut() {
            self.bump();
        }
        self.expect(KwFn);
        self.expect_name("a function name");
        self.callable_header(false, true);
        self.no_expect_clauses("a native declaration");
        // NATIVE-3: no body is a declaration; `{}` and `{ when; }` are
        // implementations. A brace on the next line still opens that
        // body (LEX-5).
        if self.at(LBrace) {
            if exported {
                // The exported form is the declaration, which has no
                // body: the part that implements it does not repeat
                // `export`.
                self.expected("a line break");
            }
            self.check_body_brace();
            self.native_contract_body();
        }
        self.finish();
    }

    /// ```text
    /// native_contract_body = "{", [ NL ], { ( inject_decl, [ ";" ] | native_hook ), [ NL ] }, "}" ;
    /// native_hook = ( "start" | "when" | "stop" ), ";" ;
    /// ```
    pub(super) fn native_contract_body(&mut self) {
        self.start(NativeContractBody);
        self.bump();
        self.nested(Context::BLOCK, |parser| {
            loop {
                match parser.current() {
                    RBrace | Eof => break,
                    KwInject => {
                        parser.begin_entry();
                        parser.inject_decl();
                        parser.eat(Semicolon);
                    }
                    // LEX-4: the one place a semicolon belongs.
                    KwStart | KwWhen | KwStop if parser.nth(1) == Semicolon && !parser.nl_at(1) => {
                        parser.start(NativeHook);
                        parser.bump();
                        parser.bump();
                        parser.finish();
                    }
                    _ => {
                        // NATIVE-3: a contract body states what the native
                        // code does; it holds no statements.
                        parser.begin_entry();
                        parser.expected_rule("`inject`, `start;`, `when;` or `stop;`", "NATIVE-3");
                        parser.skip_line(true);
                    }
                }
            }
            parser.close_brace();
        });
        self.finish();
    }

    // ---- Tests ----

    /// ```text
    /// test_decl = "test", IDENTIFIER, test_block
    ///           | [ timeout_annotation, NL ], "integration_test", IDENTIFIER, test_block ;
    /// ```
    fn test_decl(&mut self) {
        let start = self.at(At).then(|| self.snapshot());
        self.start(TestDecl);
        // TST-17: `@timeout(5s)` stands on the line before an
        // integration test, and before nothing else.
        if let Some(start) = start {
            self.timeout_annotation();
            if self.cut() {
                // LEX-5: keep the stranded prefix as an error item.
                self.rollback(&start);
                self.start(Error);
                self.timeout_annotation();
                self.expected_rule("an integration test on the next line", "TST-17");
                self.finish();
                return;
            }
            if self.at_line_start() {
                self.begin_entry();
            } else if !self.at(Eof) {
                self.expected_rule("a line break", "TST-17");
            }
            if !(self.nth_word(0, "integration_test") && self.nth(1) == Ident) {
                self.expected_rule("an integration test", "TST-17");
                self.finish();
                return;
            }
        }
        self.no_export();
        // `item_kind` has seen which of the two words this is.
        if self.nth_word(0, "integration_test") {
            self.bump();
        } else {
            self.expect(KwTest);
        }
        self.expect_name("a test name");
        if self.at(LBrace) {
            self.check_body_brace();
            self.block_with(Self::test_block_contents);
        } else {
            self.expected("`{`");
        }
        self.finish();
    }

    /// TST-1: a named test starts with private declarations, each followed
    /// by a line break. The block's statements follow that prefix.
    fn test_block_contents(&mut self) {
        while let Some(item) = self.test_declaration_kind() {
            self.begin_entry();
            let errors = self.errors;
            self.test_declaration(item);
            if self.errors != errors {
                // TST-13, ERR-9: keep the offending token in the declaration.
                self.recover_item_tail(true);
            } else if !self.at_line_start() {
                let expected = if item == Item::Function {
                    "a line break after a test helper"
                } else {
                    "a line break after a test declaration"
                };
                self.expected_rule(expected, "TST-1");
            }
        }
        // TST-3, SVC-11 item 2: a test's `bind` statements stand after
        // its declarations and before its other statements. LEX-10: a
        // `bind` is read as one wherever a statement of the test begins,
        // so one written later is read, and reported.
        let mut statements = false;
        // LEX-5: a leading `.member` is read as an expression without the
        // closure below; a cursor moved past `begin` at its first call
        // says a statement came first.
        let begin = self.position;
        let mut first = true;
        self.block_statements(|parser| {
            if std::mem::take(&mut first) && parser.position != begin {
                statements = true;
            }
            if parser.at_bind(false) {
                let start = parser.position;
                let errors = parser.errors;
                parser.bind_statement();
                // `{ bind_statement, NL }`: a line break follows every
                // `bind`, the last too, so the `}` cannot follow at once.
                if parser.errors == errors && parser.at(RBrace) && !parser.at_line_start() {
                    parser.expected_rule("a line break after a test's `bind`", "TST-3");
                }
                if statements {
                    parser.error_behind(
                        start,
                        "a test's `bind` statements precede its other statements",
                        "TST-3",
                    );
                }
            } else if let Some(item) = parser.test_declaration_kind() {
                let message = if item == Item::Function {
                    "a test helper must precede the test's statements"
                } else {
                    "a declaration must precede the test's statements"
                };
                parser.error(message, "TST-1", None);
                // Read the whole misplaced declaration for recovery, so
                // its body braces cannot close the test's block.
                parser.start(Error);
                parser.item(item);
                parser.finish();
            } else {
                statements = true;
                parser.statement();
            }
        });
    }

    /// Finds a test declaration without confusing a function expression
    /// with a named function or an operator call with a declaration.
    fn test_declaration_kind(&self) -> Option<Item> {
        match self.item_kind(true)? {
            Item::Function if self.at_named_test_function() => Some(Item::Function),
            // TST-1, LEX-10: `adaptor` begins a declaration of a test,
            // after `export` too; `native adaptor` is read for recovery.
            item @ (Item::Constant
            | Item::Struct
            | Item::Enum
            | Item::Operator
            | Item::Dispatch
            | Item::Mesh
            | Item::Adaptor
            | Item::Use
            | Item::NativeType
            | Item::NativeFunction
            | Item::NativeAdaptor) => Some(item),
            _ => None,
        }
    }

    /// A named function or an attached warning annotation. A named
    /// function has a name where an anonymous one's parameters begin.
    fn at_named_test_function(&self) -> bool {
        if self.at(At) && self.nth_word(1, "suppress_warning") {
            return true;
        }
        let visibility = usize::from(self.at(KwExport));
        let role = visibility + usize::from(self.nth(visibility) == KwImpl);
        let modifier = role + usize::from(self.nth_word(role, "const"));
        self.nth(modifier) == KwFn && self.nth(modifier + 1) == Ident
    }

    /// TST-1: candidates use ordinary function syntax. Imports and
    /// native declarations are read only for error recovery.
    fn test_declaration(&mut self, item: Item) {
        match item {
            Item::Use | Item::NativeType | Item::NativeFunction | Item::NativeAdaptor => {
                self.error(
                    "a named test admits no imports or native declarations",
                    "TST-1",
                    None,
                );
                self.start(Error);
                self.item(item);
                self.finish();
            }
            // TST-1, SVC-2 item 7: preserve `export` for the analyser's
            // test.export check, as in an unnamed context.
            _ => self.item(item),
        }
    }

    /// `timeout_annotation = "@", "timeout", "(", TEMPORAL_LITERAL, ")" ;`
    ///
    /// TST-17: "The annotation's literal is a duration".
    fn timeout_annotation(&mut self) {
        self.start(TimeoutAnnotation);
        self.bump();
        // `item_kind` has seen the word.
        self.bump();
        if self.at(LParen) && !self.cut() {
            // LEX-27: an annotation's argument is a call's.
            self.attached(Bracket::Call);
            self.bump();
            self.nested(Context::PLAIN, |parser| {
                if parser.at(Duration) {
                    parser.bump();
                } else {
                    parser.expected_rule("a duration", "TST-17");
                }
                parser.close(RParen);
            });
        } else {
            self.expected("`(`");
        }
        self.finish();
    }

    /// `test_context = "test", "{", [ NL ], [ test_item, { NL, test_item }, [ NL ] ], "}" ;`
    fn test_context(&mut self) {
        self.start(TestContext);
        self.no_export();
        self.expect(KwTest);
        // A context inside a context is reported (TST-1) and parsed, so
        // this function can call itself; `enter` bounds that.
        if self.at(LBrace) && self.enter() {
            self.check_body_brace();
            self.bump();
            self.nested(Context::BLOCK, |parser| {
                parser.items(Scope::Test);
                parser.close_brace();
            });
            self.leave();
        }
        self.finish();
    }
}
