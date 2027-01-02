//! The services-and-adaptors chapter's grammar: interfaces, adaptors,
//! native adaptors, `bind`, and the words LEX-10 gives a meaning only in
//! their places.
//!
//! Syntax only, as in `rules.rs`: each test shows the tree accepted
//! source gives, in the one-line form of [`hgl_parser::outline`], or the
//! diagnostic rejected source gets. What a declaration means is the
//! analyser's (hgl-compiler#1995, #1996). These are no conformance claim.

mod common;
mod expectations;

use common::run;
use expectations::{accepted, declarations, statements};
use hgl_parser::Entry;

/// Every rejection here must use the catalogue's `syntax.expected_token`.
fn rejected(entry: Entry, text: &str) -> Vec<String> {
    expectations::rejected(entry, text, |finding| {
        assert_eq!(finding.code, "syntax.expected_token");
        assert!(finding.catalogued);
    })
}

// ---- SVC-2: interfaces ----

#[test]
fn each_kind_of_interface_is_a_name_with_a_signature() {
    // SVC-2: "The word that begins an interface's declaration names its
    // kind: `feed`, `subscribe`, `request`, `publish` or `channel`. The
    // declaration is a name with a signature, and has no body."
    assert_eq!(
        declarations("export feed ticks() -> Tick"),
        "InterfaceDecl[\"export\" \"feed\" \"ticks\" ParamList[\"(\" \")\"] \
         ReturnType[\"->\" NamedType[\"Tick\"]]]"
    );
    assert_eq!(
        declarations("subscribe quotes(symbol: str) -> f64"),
        "InterfaceDecl[\"subscribe\" \"quotes\" \
         ParamList[\"(\" Param[\"symbol\" \":\" ScalarType[\"str\"]] \")\"] \
         ReturnType[\"->\" ScalarType[\"f64\"]]]"
    );
    // A `request`'s configuration parameter, `timeout` (SVC-7).
    assert_eq!(
        declarations(
            "export request place{timeout: duration = 5s}(order: atomic<Order>) \
             -> response<atomic<Order>, Ack>"
        ),
        "InterfaceDecl[\"export\" \"request\" \"place\" \
         ConfigParamList[\"{\" Param[\"timeout\" \":\" ScalarType[\"duration\"] \"=\" \
         Literal[\"5s\"]] \"}\"] \
         ParamList[\"(\" Param[\"order\" \":\" AtomicType[\"atomic\" \"<\" NamedType[\"Order\"] \">\"]] \")\"] \
         ReturnType[\"->\" NamedType[\"response\" GenericArgs[\"<\" \
         AtomicType[\"atomic\" \"<\" NamedType[\"Order\"] \">\"] \",\" NamedType[\"Ack\"] \">\"]]]]"
    );
    // SVC-51: one parameter in parentheses, and no result type.
    assert_eq!(
        declarations("export publish audit(event: Event)"),
        "InterfaceDecl[\"export\" \"publish\" \"audit\" \
         ParamList[\"(\" Param[\"event\" \":\" NamedType[\"Event\"]] \")\"]]"
    );
    // SVC-14: a channel's parameter and its result are each optional.
    assert_eq!(
        declarations("channel sink(send: i64)"),
        "InterfaceDecl[\"channel\" \"sink\" \
         ParamList[\"(\" Param[\"send\" \":\" ScalarType[\"i64\"]] \")\"]]"
    );
    assert_eq!(
        declarations("channel samples() -> f64"),
        "InterfaceDecl[\"channel\" \"samples\" ParamList[\"(\" \")\"] \
         ReturnType[\"->\" ScalarType[\"f64\"]]]"
    );
}

#[test]
fn an_interface_takes_generic_parameters_and_a_requires() {
    // SVC-3b item 7: "each may write a `requires` (GEN-3): an interface
    // after its result type", here on a line of its own.
    assert_eq!(
        declarations(
            "export subscribe recent<T, const n: i64>(symbol: str) -> list<T, n>\n    \
             requires T in {i64, f64}"
        ),
        "InterfaceDecl[\"export\" \"subscribe\" \"recent\" \
         GenericParams[\"<\" GenericParam[\"T\"] \",\" \
         GenericParam[\"const\" \"n\" \":\" ScalarType[\"i64\"]] \">\"] \
         ParamList[\"(\" Param[\"symbol\" \":\" ScalarType[\"str\"]] \")\"] \
         ReturnType[\"->\" ListType[\"list\" \"<\" NamedType[\"T\"] \",\" NameExpr[\"n\"] \">\"]] \
         RequiresClause[\"requires\" ConstraintRelation[NamedType[\"T\"] \"in\" \
         ConstraintSet[\"{\" ScalarType[\"i64\"] \",\" ScalarType[\"f64\"] \"}\"]]]]"
    );
    assert_eq!(
        declarations("publish sent<T>(value: T) requires numeric(T)"),
        "InterfaceDecl[\"publish\" \"sent\" GenericParams[\"<\" GenericParam[\"T\"] \">\"] \
         ParamList[\"(\" Param[\"value\" \":\" NamedType[\"T\"]] \")\"] \
         RequiresClause[\"requires\" ConstraintCall[\"numeric\" \"(\" NamedType[\"T\"] \")\"]]]"
    );
    // After its parentheses where it has no result.
    assert_eq!(
        declarations("channel tap<T>(send: T) requires numeric(T)"),
        "InterfaceDecl[\"channel\" \"tap\" GenericParams[\"<\" GenericParam[\"T\"] \">\"] \
         ParamList[\"(\" Param[\"send\" \":\" NamedType[\"T\"]] \")\"] \
         RequiresClause[\"requires\" ConstraintCall[\"numeric\" \"(\" NamedType[\"T\"] \")\"]]]"
    );
}

#[test]
fn interface_inputs_have_no_trailing_comma() {
    // SVC-2, SVC-51: the closing parenthesis follows the input type.
    for text in [
        "publish audit(x: i64,)",
        "subscribe quotes(x: i64,) -> i64",
        "request ask{timeout: duration = 1s}(x: i64,) -> response<i64, i64>",
        "channel wire(x: i64,) -> i64",
    ] {
        let column = text.find(')').expect("a closing parenthesis") + 1;
        assert_eq!(
            rejected(Entry::Declarations, text),
            [format!("- 1:{column}: expected a parameter, found `)`")]
        );
    }
    // FN-8, FN-18: function and configuration lists allow the comma.
    declarations("fn identity(x: i64,) -> i64 => x");
    declarations("request ask{timeout: duration = 1s,}(x: i64) -> response<i64, i64>");
}

#[test]
fn the_shape_of_each_kind_is_the_analysers() {
    // SVC-2 items 1 to 5 and 8 say which parameters each kind takes, and that
    // a mark or a default rejects "where it is declared": the analyser
    // judges those (hgl-compiler#1995). The parser reads the one form.
    for text in [
        "feed ticks(x: i64) -> i64",
        "subscribe quotes(const symbol: str = \"a\") -> f64",
        "request place(order: i64) -> response<i64, i64>",
        "publish audit{level: i64 = 1}() -> i64",
        "channel wide(a: i64, b: i64) -> i64",
    ] {
        declarations(text);
    }
}

// ---- SVC-10: adaptors ----

#[test]
fn an_adaptor_serves_interfaces_with_a_graph() {
    // SVC-10: `adaptor name{options} serves a, b, c { ... }`. The body is
    // a block; `ticks = x` there is an `AssignStmt`, and which statement
    // it is (an `output_assignment`, or EXPR-3's `assignment` to a local)
    // the analyser says by what `ticks` resolves to (SVC-10 item 5).
    assert_eq!(
        declarations(
            "export adaptor fix serves ticks, quotes, place {\n    ticks = ticks_of(msgs)\n}"
        ),
        "AdaptorDecl[\"export\" \"adaptor\" \"fix\" \
         ServesClause[\"serves\" Served[\"ticks\"] \",\" Served[\"quotes\"] \",\" Served[\"place\"]] \
         Block[\"{\" AssignStmt[NameExpr[\"ticks\"] \"=\" \
         CallExpr[NameExpr[\"ticks_of\"] ArgList[\"(\" Arg[NameExpr[\"msgs\"]] \")\"]]] \"}\"]]"
    );
    // SVC-3b items 3 and 7: generic parameters, options, a generic
    // `serves`, a qualified one (UNIT-2) and the adaptor's `requires`
    // after its `serves`.
    assert_eq!(
        declarations(
            "adaptor store<T>{depth: i64 = 1} serves latest<T>, market::ticks \
             requires T in {i64} {\n    market::ticks = 1\n}"
        ),
        "AdaptorDecl[\"adaptor\" \"store\" GenericParams[\"<\" GenericParam[\"T\"] \">\"] \
         ConfigParamList[\"{\" Param[\"depth\" \":\" ScalarType[\"i64\"] \"=\" Literal[\"1\"]] \"}\"] \
         ServesClause[\"serves\" Served[\"latest\" GenericArgs[\"<\" NamedType[\"T\"] \">\"]] \",\" \
         Served[QualifiedName[\"market\" \"::\" \"ticks\"]]] \
         RequiresClause[\"requires\" ConstraintRelation[NamedType[\"T\"] \"in\" \
         ConstraintSet[\"{\" ScalarType[\"i64\"] \"}\"]]] \
         Block[\"{\" AssignStmt[NameExpr[QualifiedName[\"market\" \"::\" \"ticks\"]] \"=\" \
         Literal[\"1\"]] \"}\"]]"
    );
}

#[test]
fn an_adaptor_without_serves_is_incomplete() {
    // The grammar requires `serves_clause` and at least one name in it.
    assert_eq!(
        rejected(Entry::Declarations, "adaptor a serves {\n}"),
        ["- 1:18: expected an interface's name, found `{`"]
    );
    assert_eq!(
        rejected(Entry::Declarations, "adaptor a\n\nfn f() => 1"),
        ["SVC-10 1:10: expected `serves`, found end of line"]
    );
}

// ---- SVC-10, SVC-49: what an adaptor's body assigns ----

#[test]
fn an_output_or_status_assignment_takes_a_qualified_name() {
    // SVC-10 item 4: the name "alone, or qualified for an interface the
    // module reads through an alias, `market::ticks = ...`". SVC-49 item
    // 1: `wire.status = link`, and `market::wire.status = link`. EXPR-3's
    // `place` has no qualified name; the parser reads one into the same
    // tree, an `AssignStmt` whose place holds a `QualifiedName`.
    assert_eq!(
        statements("market::ticks = x"),
        "AssignStmt[NameExpr[QualifiedName[\"market\" \"::\" \"ticks\"]] \"=\" NameExpr[\"x\"]]"
    );
    assert_eq!(
        statements("wire.status = link\nmarket::wire.status = link"),
        "AssignStmt[MemberExpr[NameExpr[\"wire\"] \".\" \"status\"] \"=\" NameExpr[\"link\"]] \
         AssignStmt[MemberExpr[NameExpr[QualifiedName[\"market\" \"::\" \"wire\"]] \".\" \"status\"] \
         \"=\" NameExpr[\"link\"]]"
    );
    // One shape for either reading (SVC-49 item 1): `p.status = 1` for a
    // local `p` is EXPR-3's assignment, and its tree is the same.
    assert_eq!(
        statements("p.status = 1"),
        "AssignStmt[MemberExpr[NameExpr[\"p\"] \".\" \"status\"] \"=\" Literal[\"1\"]]"
    );
    // A qualified name that assigns nothing is the expression it was.
    assert_eq!(
        statements("market::ticks(1)"),
        "ExprStmt[CallExpr[NameExpr[QualifiedName[\"market\" \"::\" \"ticks\"]] \
         ArgList[\"(\" Arg[Literal[\"1\"]] \")\"]]]"
    );
}

#[test]
fn an_output_assignment_is_a_statement_of_any_block() {
    // SVC-38: "The assignment of an output (SVC-10) is a statement of
    // the adaptor's body itself, and stands in no block inside it". The
    // grammar's `statement` admits one in any block; that it stands at
    // the body's level is the analyser's to judge (#1995).
    assert_eq!(
        declarations("adaptor a serves ticks {\n    if ready {\n        ticks = 1\n    }\n}"),
        "AdaptorDecl[\"adaptor\" \"a\" ServesClause[\"serves\" Served[\"ticks\"]] \
         Block[\"{\" ExprStmt[IfExpr[\"if\" NameExpr[\"ready\"] \
         Block[\"{\" AssignStmt[NameExpr[\"ticks\"] \"=\" Literal[\"1\"]] \"}\"]]] \"}\"]]"
    );
}

// ---- SVC-30: native adaptors ----

#[test]
fn a_native_adaptor_is_declared_without_a_body() {
    // SVC-30: `native adaptor name{options} serves a_channel`, exported
    // on its declaration and nowhere else (NATIVE-1).
    assert_eq!(
        declarations("export native adaptor socket{host: str, port: i64 = 9000} serves wire"),
        "NativeAdaptorDecl[\"export\" \"native\" \"adaptor\" \"socket\" \
         ConfigParamList[\"{\" Param[\"host\" \":\" ScalarType[\"str\"]] \",\" \
         Param[\"port\" \":\" ScalarType[\"i64\"] \"=\" Literal[\"9000\"]] \"}\"] \
         ServesClause[\"serves\" Served[\"wire\"]]]"
    );
}

#[test]
fn a_native_adaptors_implementation_lists_its_hooks() {
    // SVC-30 item 3: "the same head with a body that lists the hooks",
    // the `native_contract_body` of native boundaries.
    assert_eq!(
        declarations(
            "native adaptor socket{host: str} serves wire {\n    start;\n    when;\n    stop;\n}"
        ),
        "NativeAdaptorDecl[\"native\" \"adaptor\" \"socket\" \
         ConfigParamList[\"{\" Param[\"host\" \":\" ScalarType[\"str\"]] \"}\"] \
         ServesClause[\"serves\" Served[\"wire\"]] \
         NativeContractBody[\"{\" NativeHook[\"start\" \";\"] NativeHook[\"when\" \";\"] \
         NativeHook[\"stop\" \";\"] \"}\"]]"
    );
    // Which hooks, and that `{}` is no implementation, are the
    // analyser's (SVC-30 item 3, hgl-compiler#1996).
    declarations("native adaptor socket serves wire {}");
    // The exported form is the declaration, which has no body.
    assert_eq!(
        rejected(
            Entry::Declarations,
            "export native adaptor socket serves wire {}"
        ),
        ["- 1:42: expected a line break, found `{`"]
    );
}

// ---- SVC-11: bind ----

#[test]
fn a_bind_names_an_adaptor_with_its_options_and_a_path() {
    // SVC-11: "The first braces of a `bind_statement` are the options of
    // `bind` itself (SVC-20), and those after the name the adaptor's".
    assert_eq!(
        declarations(
            "bind market::fix\n\
             bind{max_pending: 10_000} market::fix_socket{host: \"fix.example\", port: 9876}\n\
             bind market::fix at \"venue.b\"\n\
             bind store<f64>"
        ),
        "BindStmt[\"bind\" BindTarget[QualifiedName[\"market\" \"::\" \"fix\"]]] \
         BindStmt[\"bind\" OperatorConfig[\"{\" ConfigArg[\"max_pending\" \":\" Literal[\"10_000\"]] \"}\"] \
         BindTarget[QualifiedName[\"market\" \"::\" \"fix_socket\"] OperatorConfig[\"{\" \
         ConfigArg[\"host\" \":\" Literal[\"\\\"fix.example\\\"\"]] \",\" \
         ConfigArg[\"port\" \":\" Literal[\"9876\"]] \"}\"]]] \
         BindStmt[\"bind\" BindTarget[QualifiedName[\"market\" \"::\" \"fix\"]] \"at\" \
         Literal[\"\\\"venue.b\\\"\"]] \
         BindStmt[\"bind\" BindTarget[\"store\" GenericArgs[\"<\" ScalarType[\"f64\"] \">\"]]]"
    );
    // An `at` with no path is incomplete.
    assert_eq!(
        rejected(Entry::Declarations, "bind x at"),
        ["- 1:10: expected an expression, found end of file"]
    );
}

#[test]
fn a_bind_stands_among_an_applications_statements() {
    // SVC-11 item 2, UNIT-14: between the declarations and the run
    // statement.
    assert_eq!(
        accepted(
            Entry::SourceFile,
            "application examples.market.live\n\nuse examples.market as market\n\n\
             bind market::fix\nbind market::fix at \"venue.b\"\n\nrun market::strategy()\n"
        ),
        "ApplicationDecl[\"application\" ModulePath[\"examples\" \".\" \"market\" \".\" \"live\"]] \
         UseDecl[\"use\" ModulePath[\"examples\" \".\" \"market\"] \"as\" \"market\"] \
         BindStmt[\"bind\" BindTarget[QualifiedName[\"market\" \"::\" \"fix\"]]] \
         BindStmt[\"bind\" BindTarget[QualifiedName[\"market\" \"::\" \"fix\"]] \"at\" \
         Literal[\"\\\"venue.b\\\"\"]] \
         RunStmt[RunExpr[\"run\" CallExpr[NameExpr[QualifiedName[\"market\" \"::\" \"strategy\"]] \
         ArgList[\"(\" \")\"]]]]"
    );
    // SVC-11 item 3: one among a module's items is read as a `bind`, for
    // the analyser to reject (`application.statement`).
    assert_eq!(
        accepted(Entry::SourceFile, "module m\n\nbind fix\n"),
        "ModuleDecl[\"module\" ModulePath[\"m\"]] BindStmt[\"bind\" BindTarget[\"fix\"]]"
    );
}

#[test]
fn a_test_binds_after_its_declarations_and_before_its_statements() {
    // TST-1, TST-3, SVC-28: a test declares an adaptor, binds it, then
    // asserts.
    assert_eq!(
        declarations(
            "test stubbed {\n    adaptor echo serves wire {\n        wire = wire.send\n    }\n    \
             bind listener\n    bind echo\n    assert eval listened() == [_, 7]\n}"
        ),
        "TestDecl[\"test\" \"stubbed\" Block[\"{\" \
         AdaptorDecl[\"adaptor\" \"echo\" ServesClause[\"serves\" Served[\"wire\"]] \
         Block[\"{\" AssignStmt[NameExpr[\"wire\"] \"=\" MemberExpr[NameExpr[\"wire\"] \".\" \"send\"]] \"}\"]] \
         BindStmt[\"bind\" BindTarget[\"listener\"]] BindStmt[\"bind\" BindTarget[\"echo\"]] \
         AssertStmt[\"assert\" BinaryExpr[EvalExpr[\"eval\" CallExpr[NameExpr[\"listened\"] \
         ArgList[\"(\" \")\"]]] \"==\" SequenceExpr[\"[\" Hole[\"_\"] \",\" Literal[\"7\"] \"]\"]]] \
         \"}\"]]"
    );
    // TST-3's `test_block`: a `bind` after another statement is read as
    // one (LEX-10), and reported.
    assert_eq!(
        rejected(
            Entry::Declarations,
            "test t {\n    assert x\n    bind echo\n}"
        ),
        ["TST-3 3:5: a test's `bind` statements precede its other statements"]
    );
}

#[test]
fn a_test_declares_no_native_or_exported_adaptor() {
    // TST-1: an adaptor a test declares "is never a native one", and a
    // declaration of a test is not exported (SVC-2 item 7).
    assert_eq!(
        rejected(
            Entry::Declarations,
            "test t {\n    native adaptor socket serves wire\n}"
        ),
        ["TST-1 2:5: a named test admits no imports or native declarations"]
    );
    // SVC-2 item 7: keep the export mark for the analyser's test.export.
    let exported =
        declarations("test t {\n    export adaptor echo serves wire {\n        wire = 1\n    }\n}");
    assert!(exported.contains("AdaptorDecl[\"export\""), "{exported}");
    // An unnamed test context holds no adaptor (TST-1's `test_item`).
    assert_eq!(
        rejected(
            Entry::Declarations,
            "test {\n    adaptor echo serves wire {\n        wire = 1\n    }\n}"
        ),
        ["TST-1 2:5: a test context holds functions, structs, enums and named tests"]
    );
}

#[test]
fn a_bind_in_a_function_is_no_statement() {
    // SVC-11 item 3: "In a function's body ... `bind` is an ordinary
    // name, and the words of a `bind` written there are no statement
    // (`syntax.expected_token`)."
    assert_eq!(
        rejected(Entry::Declarations, "fn f() {\n    bind market::fix\n}"),
        ["LEX-6 2:10: expected a line break, found `market`"]
    );
}

// ---- SVC-3a: interface_reference ----

#[test]
fn a_service_is_given_with_its_options_and_no_call() {
    // SVC-3a item 3: `map(quotes{path: "venue.b"}, symbols)`.
    assert_eq!(
        statements("map(quotes{path: \"venue.b\"}, symbols)"),
        "ExprStmt[CallExpr[NameExpr[\"map\"] ArgList[\"(\" \
         Arg[InterfaceReference[\"quotes\" OperatorConfig[\"{\" \
         ConfigArg[\"path\" \":\" Literal[\"\\\"venue.b\\\"\"]] \"}\"]]] \",\" \
         Arg[NameExpr[\"symbols\"]] \")\"]]]"
    );
    // With generic arguments and a qualified name, and last in its list.
    assert_eq!(
        statements("each(symbols, market::latest<f64>{path: \"b\"})"),
        "ExprStmt[CallExpr[NameExpr[\"each\"] ArgList[\"(\" Arg[NameExpr[\"symbols\"]] \",\" \
         Arg[InterfaceReference[QualifiedName[\"market\" \"::\" \"latest\"] \
         GenericArgs[\"<\" ScalarType[\"f64\"] \">\"] OperatorConfig[\"{\" \
         ConfigArg[\"path\" \":\" Literal[\"\\\"b\\\"\"]] \"}\"]]] \")\"]]]"
    );
    // A name given alone is the expression it was.
    assert_eq!(
        statements("map(quotes, symbols)"),
        "ExprStmt[CallExpr[NameExpr[\"map\"] ArgList[\"(\" Arg[NameExpr[\"quotes\"]] \",\" \
         Arg[NameExpr[\"symbols\"]] \")\"]]]"
    );
}

// ---- SVC-3, SVC-7, SVC-16: calls need nothing new ----

#[test]
fn a_call_of_an_interface_is_a_call_with_configuration() {
    // SVC-3 item 1, SVC-7, SVC-3b item 1 and SVC-16: a call's `path`,
    // `timeout` and generic arguments, and the receiving forms, are
    // calls with configuration as EXPR-10 has them: no new node.
    assert_eq!(
        statements(
            "let px_b = quotes{path: \"venue.b\"}(\"ABC\")\n\
             let fast = place{timeout: 1s}(order)\n\
             let a = latest<f64>{path: \"b\"}(\"a\")\n\
             let b = burst{max_burst: 4}(wire(7))\n\
             let c = conflate(wire(7))"
        ),
        "LocalDecl[\"let\" \"px_b\" \"=\" CallExpr[NameExpr[\"quotes\"] OperatorConfig[\"{\" \
         ConfigArg[\"path\" \":\" Literal[\"\\\"venue.b\\\"\"]] \"}\"] \
         ArgList[\"(\" Arg[Literal[\"\\\"ABC\\\"\"]] \")\"]]] \
         LocalDecl[\"let\" \"fast\" \"=\" CallExpr[NameExpr[\"place\"] OperatorConfig[\"{\" \
         ConfigArg[\"timeout\" \":\" Literal[\"1s\"]] \"}\"] ArgList[\"(\" Arg[NameExpr[\"order\"]] \")\"]]] \
         LocalDecl[\"let\" \"a\" \"=\" TypedConstructor[\"latest\" GenericArgs[\"<\" ScalarType[\"f64\"] \">\"] \
         OperatorConfig[\"{\" ConfigArg[\"path\" \":\" Literal[\"\\\"b\\\"\"]] \"}\"] \
         ArgList[\"(\" Arg[Literal[\"\\\"a\\\"\"]] \")\"]]] \
         LocalDecl[\"let\" \"b\" \"=\" CallExpr[NameExpr[\"burst\"] OperatorConfig[\"{\" \
         ConfigArg[\"max_burst\" \":\" Literal[\"4\"]] \"}\"] ArgList[\"(\" \
         Arg[CallExpr[NameExpr[\"wire\"] ArgList[\"(\" Arg[Literal[\"7\"]] \")\"]]] \")\"]]] \
         LocalDecl[\"let\" \"c\" \"=\" CallExpr[NameExpr[\"conflate\"] ArgList[\"(\" \
         Arg[CallExpr[NameExpr[\"wire\"] ArgList[\"(\" Arg[Literal[\"7\"]] \")\"]]] \")\"]]]"
    );
}

// ---- LEX-10: the chapter's words elsewhere ----

#[test]
fn the_chapters_words_are_names_where_no_declaration_begins() {
    // SVC-2 item 7: "Everywhere else each is an ordinary name: `fn feed()
    // -> i64` declares a function, and a statement `feed(1)` calls one."
    assert_eq!(
        declarations("fn feed() -> i64 => 1"),
        "FnDecl[\"fn\" \"feed\" ParamList[\"(\" \")\"] ReturnType[\"->\" ScalarType[\"i64\"]] \
         ArrowBody[\"=>\" Literal[\"1\"]]]"
    );
    for word in [
        "feed",
        "subscribe",
        "request",
        "publish",
        "channel",
        "adaptor",
        "serves",
        "bind",
        "at",
    ] {
        // A function's name, a parameter's, a local's, and a call.
        declarations(&format!("fn {word}({word}: i64) -> i64 => {word}"));
        statements(&format!("let {word} = 1\n{word}(1)\nlet x = {word}.y"));
    }
    // LEX-10: "`feed(1)` and `bind{limit: 1}(x)` are calls of ordinary
    // names". Where a top-level item begins, `feed(1)` is a store
    // statement of an application (UNIT-14).
    assert_eq!(
        statements("feed(1)\nbind{limit: 1}(x)\nbind(x)"),
        "ExprStmt[CallExpr[NameExpr[\"feed\"] ArgList[\"(\" Arg[Literal[\"1\"]] \")\"]]] \
         ExprStmt[CallExpr[NameExpr[\"bind\"] OperatorConfig[\"{\" \
         ConfigArg[\"limit\" \":\" Literal[\"1\"]] \"}\"] ArgList[\"(\" Arg[NameExpr[\"x\"]] \")\"]]] \
         ExprStmt[CallExpr[NameExpr[\"bind\"] ArgList[\"(\" Arg[NameExpr[\"x\"]] \")\"]]]"
    );
    assert_eq!(
        accepted(Entry::SourceFile, "application a\n\nfeed(1)\n\nrun f()\n"),
        "ApplicationDecl[\"application\" ModulePath[\"a\"]] \
         StoreStmt[ExprStmt[CallExpr[NameExpr[\"feed\"] ArgList[\"(\" Arg[Literal[\"1\"]] \")\"]]]] \
         RunStmt[RunExpr[\"run\" CallExpr[NameExpr[\"f\"] ArgList[\"(\" \")\"]]]]"
    );
}

#[test]
fn a_word_followed_by_no_name_begins_no_declaration() {
    // LEX-10: "only where a name follows the word". `export feed` with
    // no name after it is no interface.
    assert_eq!(
        rejected(Entry::Declarations, "export feed(1)"),
        ["- 1:8: expected a declaration, found `feed`"]
    );
    // `at` on the line after a `bind` begins a statement of its own: an
    // application's store call.
    assert_eq!(
        declarations("bind x\nat(1)"),
        "BindStmt[\"bind\" BindTarget[\"x\"]] \
         StoreStmt[ExprStmt[CallExpr[NameExpr[\"at\"] ArgList[\"(\" Arg[Literal[\"1\"]] \")\"]]]]"
    );
    // A `bind` needs its name on its line.
    assert_eq!(
        statements("bind\nfix"),
        "ExprStmt[NameExpr[\"bind\"]] ExprStmt[NameExpr[\"fix\"]]"
    );
}

#[test]
fn contextual_service_words_continue_at_file_scope() {
    // LEX-10 and LEX-5: a contextual word on its own line in a test
    // can finish a statement.
    assert_eq!(
        declarations("test t {\nlet adaptor = 1\nadaptor\nf()\n}"),
        "TestDecl[\"test\" \"t\" Block[\"{\" LocalDecl[\"let\" \"adaptor\" \"=\" Literal[\"1\"]] \
         ExprStmt[NameExpr[\"adaptor\"]] ExprStmt[CallExpr[NameExpr[\"f\"] ArgList[\"(\" \")\"]]] \"}\"]]"
    );
    assert_eq!(
        declarations("test t {\nlet feed = 1\nfeed\nf()\n}"),
        "TestDecl[\"test\" \"t\" Block[\"{\" LocalDecl[\"let\" \"feed\" \"=\" Literal[\"1\"]] \
         ExprStmt[NameExpr[\"feed\"]] ExprStmt[CallExpr[NameExpr[\"f\"] ArgList[\"(\" \")\"]]] \"}\"]]"
    );
    // SVC-20: a test's bare name still ends its own statement.
    let separate = run(
        Entry::Declarations,
        "test t { bind\n{max_pending: 100} market }",
    );
    assert!(!separate.outline().contains("BindStmt["));
    // LEX-5: a blank line always separates, so `export` takes no word
    // after one; a single line break is crossed, as for `export fn`.
    assert_eq!(
        rejected(Entry::Declarations, "export\n\nfeed ticks() -> i64"),
        ["- 1:7: expected a declaration, found end of line"]
    );
    assert_eq!(
        declarations("export\nfeed ticks() -> i64"),
        "InterfaceDecl[\"export\" \"feed\" \"ticks\" ParamList[\"(\" \")\"] \
         ReturnType[\"->\" ScalarType[\"i64\"]]]"
    );
    // LEX-5: file-level declarations may continue across one break.
    for (head, tail) in [
        ("feed", "ticks() -> i64"),
        ("export feed", "ticks() -> i64"),
        ("adaptor", "live serves ticks {}"),
        ("native", "adaptor fix serves ticks"),
        ("native adaptor", "fix serves ticks"),
        ("bind", "market::fix"),
        // LEX-10, SVC-20: a file-level bind can continue with options.
        (
            "bind",
            "{max_pending: 100} market::fix{first: 100.0, quotes: 5}",
        ),
    ] {
        assert_eq!(
            declarations(&format!("{head}\n{tail}")),
            declarations(&format!("{head} {tail}")),
        );
        assert!(!rejected(Entry::Declarations, &format!("{head}\n\n{tail}")).is_empty());
    }
}

#[test]
fn a_qualified_place_takes_one_member_and_plain_assignment() {
    // EXPR-3: `place = IDENTIFIER, { index_suffix | member_suffix }` has
    // no qualified root. SVC-10 and SVC-49 add `qualified_name = ...` and
    // `qualified_name, ".", member_name = ...` only, with `=`. Anything
    // more is an expression, and the `=` after it stands alone (LEX-6).
    for (text, at, found) in [
        ("m::x[0] = v", "1:9", "`=`"),
        ("m::x.y.z = v", "1:10", "`=`"),
        ("m::x += v", "1:6", "`+=`"),
        ("m::x.status -= v", "1:13", "`-=`"),
    ] {
        assert_eq!(
            rejected(Entry::Statements, text),
            [format!("LEX-6 {at}: expected a line break, found {found}")],
            "`{text}`"
        );
    }
    // An unqualified place keeps all of EXPR-3.
    assert_eq!(
        statements("x.y[0] += v"),
        "AssignStmt[IndexExpr[MemberExpr[NameExpr[\"x\"] \".\" \"y\"] \"[\" Literal[\"0\"] \"]\"] \
         \"+=\" NameExpr[\"v\"]]"
    );
}

#[test]
fn a_grouped_interface_reference_is_still_one() {
    // EXPR-1: parentheses group, and `interface_reference` is a
    // `primary_expr`, so SVC-3a item 3's argument may be grouped.
    assert_eq!(
        statements("map((quotes{path: \"b\"}), symbols)"),
        "ExprStmt[CallExpr[NameExpr[\"map\"] ArgList[\"(\" Arg[ParenExpr[\"(\" \
         InterfaceReference[\"quotes\" OperatorConfig[\"{\" ConfigArg[\"path\" \":\" \
         Literal[\"\\\"b\\\"\"]] \"}\"]] \")\"]] \",\" Arg[NameExpr[\"symbols\"]] \")\"]]]"
    );
    assert_eq!(
        statements("map(((q<i64>{a: 1})), s)"),
        "ExprStmt[CallExpr[NameExpr[\"map\"] ArgList[\"(\" Arg[ParenExpr[\"(\" ParenExpr[\"(\" \
         InterfaceReference[\"q\" GenericArgs[\"<\" ScalarType[\"i64\"] \">\"] OperatorConfig[\"{\" \
         ConfigArg[\"a\" \":\" Literal[\"1\"]] \"}\"]] \")\"] \")\"]] \",\" Arg[NameExpr[\"s\"]] \")\"]]]"
    );
}

#[test]
fn a_tests_last_bind_is_followed_by_a_line_break() {
    // TST-3: `test_block = "{", [ NL ], { test_declaration, NL },
    // { bind_statement, NL }, ...`: the `}` does not follow a `bind` at
    // once.
    assert_eq!(
        rejected(Entry::Declarations, "test t { bind echo }"),
        ["TST-3 1:20: expected a line break after a test's `bind`, found `}`"]
    );
    assert_eq!(
        rejected(Entry::Declarations, "test t {\n    bind echo }"),
        ["TST-3 2:15: expected a line break after a test's `bind`, found `}`"]
    );
}

#[test]
fn a_call_of_bind_in_a_test_is_a_call() {
    // LEX-10: "`bind{limit: 1}(x)` [is a call] of ordinary names", in a
    // named test as in a statement (#1994 item 6); and so is
    // `wire{reset: again}(x)`, a call with configuration.
    assert_eq!(
        declarations("test t {\n    bind{limit: 1}(x)\n    bind(x)\n    wire{reset: again}(x)\n}"),
        "TestDecl[\"test\" \"t\" Block[\"{\" ExprStmt[CallExpr[NameExpr[\"bind\"] OperatorConfig[\"{\" \
         ConfigArg[\"limit\" \":\" Literal[\"1\"]] \"}\"] ArgList[\"(\" Arg[NameExpr[\"x\"]] \")\"]]] \
         ExprStmt[CallExpr[NameExpr[\"bind\"] ArgList[\"(\" Arg[NameExpr[\"x\"]] \")\"]]] \
         ExprStmt[CallExpr[NameExpr[\"wire\"] OperatorConfig[\"{\" ConfigArg[\"reset\" \":\" \
         NameExpr[\"again\"]] \"}\"] ArgList[\"(\" Arg[NameExpr[\"x\"]] \")\"]]] \"}\"]]"
    );
}

#[test]
fn a_services_declaration_takes_its_documentation() {
    // SDOC-1: a documentation comment documents "an interface, an
    // adaptor, a native adaptor (SVC-2, SVC-10, SVC-30)".
    let outcome = run(
        Entry::Declarations,
        "/** Price. */\nfeed price() -> i64\n/** A. */\nadaptor a serves price {\n}\n\
         /** N. */\nnative adaptor n serves price",
    );
    assert_eq!(outcome.findings, [], "{}", outcome.report);
    let documented: Vec<_> = outcome
        .tree
        .children()
        .map(|node| {
            let first = node.first_token().expect("a token");
            (node.kind(), first.kind())
        })
        .collect();
    use hgl_parser::SyntaxKind as K;
    assert_eq!(
        documented,
        [
            (K::InterfaceDecl, K::DocComment),
            (K::AdaptorDecl, K::DocComment),
            (K::NativeAdaptorDecl, K::DocComment),
        ]
    );
}

#[test]
fn a_blank_line_or_comment_before_a_declaration_begins_it_still() {
    // LEX-5: only the gap after `export` is checked; a blank line or a
    // comment line before the word itself separates as before.
    for gap in ["\n", "# note\n"] {
        assert_eq!(
            declarations(&format!(
                "test t {{\n{gap}adaptor echo serves wire {{ wire = 1 }}\nbind echo\n}}"
            )),
            "TestDecl[\"test\" \"t\" Block[\"{\" AdaptorDecl[\"adaptor\" \"echo\" \
             ServesClause[\"serves\" Served[\"wire\"]] Block[\"{\" AssignStmt[NameExpr[\"wire\"] \
             \"=\" Literal[\"1\"]] \"}\"]] BindStmt[\"bind\" BindTarget[\"echo\"]] \"}\"]]"
        );
        accepted(
            Entry::SourceFile,
            &format!("module m\n{gap}feed f() -> i64\n{gap}native adaptor n serves f\n"),
        );
    }
}

#[test]
fn a_binds_target_may_follow_its_options_on_the_next_line() {
    // SVC-11: the target is required after `bind`'s options, which
    // finish no statement, so one line break before it is crossed and a
    // blank line is not (LEX-5).
    assert_eq!(
        declarations("bind{max_pending: 8}\nmarket::socket"),
        "BindStmt[\"bind\" OperatorConfig[\"{\" ConfigArg[\"max_pending\" \":\" Literal[\"8\"]] \"}\"] \
         BindTarget[QualifiedName[\"market\" \"::\" \"socket\"]]]"
    );
    assert_eq!(
        declarations("test t {\n    bind{max_pending: 8}\n    echo\n}"),
        "TestDecl[\"test\" \"t\" Block[\"{\" BindStmt[\"bind\" OperatorConfig[\"{\" \
         ConfigArg[\"max_pending\" \":\" Literal[\"8\"]] \"}\"] BindTarget[\"echo\"]] \"}\"]]"
    );
    assert_eq!(
        rejected(
            Entry::Declarations,
            "bind{max_pending: 8}\n\nmarket::socket"
        ),
        ["- 1:1: expected a declaration, found `bind`"]
    );
    // A configured call is still a call.
    assert_eq!(
        statements("bind{limit: 1}(x)"),
        "ExprStmt[CallExpr[NameExpr[\"bind\"] OperatorConfig[\"{\" \
         ConfigArg[\"limit\" \":\" Literal[\"1\"]] \"}\"] ArgList[\"(\" Arg[NameExpr[\"x\"]] \")\"]]]"
    );
}

#[test]
fn a_leading_implied_member_precedes_a_tests_bind() {
    // TST-3: a `.member` that begins a test's block (LEX-5) is one of its
    // statements, so a `bind` after it is out of order.
    assert_eq!(
        rejected(Entry::Declarations, "test t {\n.buy\nbind echo\n}"),
        ["TST-3 3:1: a test's `bind` statements precede its other statements"]
    );
}

#[test]
fn a_missing_parameter_type_leaves_the_next_interface() {
    // SVC-2, LEX-10: a bare `feed` can still name a type.
    accepted(Entry::Declarations, "publish ok(x:\nfeed)");
    // LEX-5, SVC-2: a file-scope header can continue on the next line.
    for header in ["feed keep() -> i64", "feed\nkeep() -> i64"] {
        let outcome = run(Entry::Declarations, &format!("publish bad(x:\n{header}"));
        let interfaces: Vec<_> = outcome
            .tree
            .children()
            .filter(|node| node.kind() == hgl_parser::SyntaxKind::InterfaceDecl)
            .collect();
        assert!(!outcome.findings.is_empty());
        assert_eq!(interfaces.len(), 2, "{}", outcome.outline());
        assert_eq!(interfaces[1].text().to_string().trim(), header);
    }
}
