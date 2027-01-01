//! The rules of the specification that the parser implements, one group
//! of tests for each.
//!
//! Each test names its rule and shows it at work on a small piece of
//! source: the tree that accepted source gives, or the diagnostic that
//! rejected source gets. Trees are written in the one-line form of
//! [`hgl_parser::outline`]: a node is its kind with its children in
//! brackets, a token is its text in quotes.
//!
//! These tests say what this parser does with each rule. They are not a
//! conformance claim: the specification's conformance cases are run by a
//! later stage.

mod common;
mod expectations;
#[path = "rules/key_parts.rs"]
mod key_parts;
#[path = "rules/recovery.rs"]
mod recovery;

use common::run;
use expectations::{accepted, declarations, statements};
use hgl_parser::{Entry, SyntaxKind};

/// Only the parser's local nesting limit has an uncatalogued code.
fn rejected(entry: Entry, text: &str) -> Vec<String> {
    expectations::rejected(entry, text, |finding| {
        let limit = finding.code == "syntax.nesting_limit";
        assert_eq!(finding.catalogued, !limit, "{}", finding.code);
    })
}

/// Checks that `text` parses to the same tree as `plain`, which is the
/// same source without the line breaks under test.
fn same_tree(entry: Entry, text: &str, plain: &str) {
    assert_eq!(accepted(entry, text), accepted(entry, plain), "`{text}`");
}

// ---- LEX-4 ----

#[test]
fn braces_delimit_a_block_and_indentation_means_nothing() {
    // LEX-4: "Braces delimit blocks. Indentation is non-semantic."
    let indented = "when {\n    step()\n    other()\n}";
    let ragged = "when {\nstep()\n            other()\n  }";
    assert_eq!(statements(indented), statements(ragged));
    assert_eq!(
        statements(indented),
        "WhenStmt[\"when\" Block[\"{\" \
         ExprStmt[CallExpr[NameExpr[\"step\"] ArgList[\"(\" \")\"]]] \
         ExprStmt[CallExpr[NameExpr[\"other\"] ArgList[\"(\" \")\"]]] \"}\"]]"
    );
}

#[test]
fn a_semicolon_does_not_end_a_statement() {
    // LEX-4: "A semicolon is not an ordinary statement terminator."
    assert_eq!(
        rejected(Entry::Statements, "let a = 1;"),
        ["LEX-4 1:10: `;` does not end a statement"]
    );
    assert_eq!(
        rejected(Entry::Statements, "let a = 1; let b = 2"),
        ["LEX-4 1:10: `;` does not end a statement"]
    );
    // "Native hook markers are a separate declaration form": NATIVE-3
    // below.
}

// ---- LEX-5 ----

#[test]
fn a_line_break_separates_statements_and_declarations() {
    // LEX-5: "A newline separates declarations or statements only where
    // one can end."
    assert_eq!(
        statements("let a = 1\nlet b = 2"),
        "LocalDecl[\"let\" \"a\" \"=\" Literal[\"1\"]] LocalDecl[\"let\" \"b\" \"=\" Literal[\"2\"]]"
    );
    assert_eq!(
        rejected(Entry::Declarations, "fn a() {} fn b() {}"),
        ["LEX-5 1:11: expected a line break, found `fn`"]
    );
    assert_eq!(
        rejected(Entry::Declarations, "struct P { x: f64 y: f64 }"),
        ["LEX-5 1:19: expected a line break, found `y`"]
    );
}

#[test]
fn a_line_break_inside_a_list_is_ignored() {
    // LEX-5: "Ignore it inside parentheses, brackets, and angle-bracketed
    // lists, and inside braces that hold a list rather than statements or
    // members: import sets, constraint sets and `each` constraints,
    // operator property lists, pack types, and operator configuration".
    // Blank lines too: nothing in there is a line of its own.
    use Entry::{Declarations, Statements};
    for (entry, text, plain) in [
        (Statements, "f(\n    a,\n\n    b\n)", "f(a, b)"),
        (Statements, "[\n    a,\n    b\n]", "[a, b]"),
        (Statements, "a[\n    0\n]", "a[0]"),
        (
            Statements,
            "let x: dict<\n    str,\n    f64\n> = y",
            "let x: dict<str, f64> = y",
        ),
        (Statements, "Box<\n    i64\n>(\n    1\n)", "Box<i64>(1)"),
        (
            Declarations,
            "use a.b::{\n    c,\n    d\n}",
            "use a.b::{c, d}",
        ),
        (
            Declarations,
            "fn f<\n    T\n>() requires T in {\n    i64,\n    f64\n} {}",
            "fn f<T>() requires T in {i64, f64} {}",
        ),
        (
            Declarations,
            "fn f<...Ts>() requires each T in Ts {\n    p(T)\n} {}",
            "fn f<...Ts>() requires each T in Ts { p(T) } {}",
        ),
        (
            Declarations,
            "operator add(a: i64) -> i64 properties<\n    i64\n> {\n    associative,\n    identity = 0\n}",
            "operator add(a: i64) -> i64 properties<i64> { associative, identity = 0 }",
        ),
        (
            Declarations,
            "fn f(rest: ...{\n    str\n}) {}",
            "fn f(rest: ...{str}) {}",
        ),
        (
            Statements,
            "a /{\n    zero: .error\n} b",
            "a /{zero: .error} b",
        ),
    ] {
        same_tree(entry, text, plain);
    }
}

#[test]
fn a_line_break_in_an_incomplete_statement_is_ignored() {
    // LEX-5: "ignore the one line break between two tokens where the
    // declaration or statement before it is incomplete". What follows
    // need not look like a continuation: nothing could have ended.
    use Entry::{Declarations, Statements};
    for (entry, text, plain) in [
        (Statements, "let a = b +\n    c", "let a = b + c"),
        (Statements, "let a = b &&\n    c", "let a = b && c"),
        (Statements, "a +=\n    2", "a += 2"),
        (Statements, "let a =\n    1", "let a = 1"),
        (Statements, "let\n    a = 1", "let a = 1"),
        (Statements, "let a = -\n    b", "let a = -b"),
        // A token that could begin a statement completes this one, which
        // cannot end where it stands.
        (Statements, "let a =\n    (b)", "let a = (b)"),
        (Statements, "let a =\n    [b]", "let a = [b]"),
        (Statements, "let a =\n    !b", "let a = !b"),
        (Statements, "let a = b +\n    (c)", "let a = b + (c)"),
        // A `-` there is the prefix operator: no operand stands before it.
        (Statements, "let a =\n    -b", "let a = -b"),
        (Statements, "let a = b *\n    -c", "let a = b * -c"),
        (Statements, "let u:\n    i64 = 1", "let u: i64 = 1"),
        (Statements, "a.\n    b", "a.b"),
        (
            Statements,
            "when\n    ready { step() }",
            "when ready { step() }",
        ),
        (Statements, "for a\n    in b { c }", "for a in b { c }"),
        (Statements, "yield a:\n    b", "yield a: b"),
        (
            Statements,
            "if a { b } else\nif c { d }",
            "if a { b } else if c { d }",
        ),
        (Declarations, "enum E { a,\n    b }", "enum E { a, b }"),
        (
            Declarations,
            "struct S : A,\n    B {}",
            "struct S : A, B {}",
        ),
        (Declarations, "fn f() =>\n    1", "fn f() => 1"),
        (Declarations, "fn\nf()\n-> i64 => 1", "fn f() -> i64 => 1"),
        (Declarations, "use a.b\n    as c", "use a.b as c"),
        (
            Declarations,
            "dispatch\n    f(a: atomic<A>) -> f64",
            "dispatch f(a: atomic<A>) -> f64",
        ),
        (
            Declarations,
            "struct S { a:\n    i64 }",
            "struct S { a: i64 }",
        ),
        (
            Declarations,
            "fn f<T>() requires !\n    p(T) => 1",
            "fn f<T>() requires !p(T) => 1",
        ),
    ] {
        same_tree(entry, text, plain);
    }
}

#[test]
fn a_line_that_cannot_begin_a_statement_continues_the_one_before() {
    // LEX-5: "or where the token after it cannot begin a declaration or
    // statement and continues the one before".
    use Entry::{Declarations, Statements};
    for (entry, text, plain) in [
        (Statements, "let a = b\n    + c", "let a = b + c"),
        (Statements, "let a = b\n    == c", "let a = b == c"),
        // "`-` at the start of a line is the binary operator".
        (Statements, "let a = b\n    - c", "let a = b - c"),
        (Statements, "return\n    -value", "return -value"),
        (Statements, "let a = b\n    .c\n    .d()", "let a = b.c.d()"),
        (Statements, "let a\n    = 1", "let a = 1"),
        (Statements, "var x: i64\n    = 1", "var x: i64 = 1"),
        (Statements, "var a: f64\n    ?", "var a: f64?"),
        (Statements, "total\n    += 1", "total += 1"),
        (Statements, "f(a\n, b)", "f(a, b)"),
        (
            Statements,
            "if a { b }\nelse if c { d }\nelse { e }",
            "if a { b } else if c { d } else { e }",
        ),
        (
            Declarations,
            "fn f() -> i64\n    => 1",
            "fn f() -> i64 => 1",
        ),
        (
            Declarations,
            "fn f()\n    -> i64 { return 1 }",
            "fn f() -> i64 { return 1 }",
        ),
        (
            Declarations,
            "fn f<T>() -> T\n    requires T in {i64, f64}\n    => 1",
            "fn f<T>() -> T requires T in {i64, f64} => 1",
        ),
        (
            Declarations,
            "enum E {\n    a\n    , b\n}",
            "enum E { a, b }",
        ),
        (Declarations, "struct S\n    : A {}", "struct S : A {}"),
    ] {
        same_tree(entry, text, plain);
    }
    // "a `properties` clause continues its operator declaration", though
    // `properties` is a name.
    same_tree(
        Entry::Declarations,
        "operator add(a: i64) -> i64\n    properties<i64>\n    { associative }",
        "operator add(a: i64) -> i64 properties<i64> { associative }",
    );
    // A `<` that starts a line continues it, and is then read as on one
    // line.
    same_tree(
        Entry::Statements,
        "let x = a\n< b > (c)",
        "let x = a < b > (c)",
    );
}

#[test]
fn a_line_that_can_begin_a_statement_begins_one() {
    // LEX-5: "A token that can begin a declaration or statement does:
    // `!`, `(`, and `[` start a new statement, so a prefix `!`, a call,
    // and an index do not continue a line."
    let first = "LocalDecl[\"let\" \"a\" \"=\" NameExpr[\"b\"]]";
    assert_eq!(
        statements("let a = b\n!c"),
        format!("{first} ExprStmt[UnaryExpr[\"!\" NameExpr[\"c\"]]]")
    );
    assert_eq!(
        statements("let a = b\n(c)"),
        format!("{first} ExprStmt[ParenExpr[\"(\" NameExpr[\"c\"] \")\"]]")
    );
    assert_eq!(
        statements("let a = b\n[c]"),
        format!("{first} ExprStmt[SequenceExpr[\"[\" NameExpr[\"c\"] \"]\"]]")
    );
    // A call needs nothing more than its callee, so the callee can end
    // the line; `eval` cannot, and is covered above.
    assert_eq!(
        statements("let a = f\n(c)"),
        "LocalDecl[\"let\" \"a\" \"=\" NameExpr[\"f\"]] ExprStmt[ParenExpr[\"(\" NameExpr[\"c\"] \")\"]]"
    );
    // A name, however far it is indented (LEX-6), and `return`'s value.
    assert_eq!(
        statements("let a = b\n        c"),
        format!("{first} ExprStmt[NameExpr[\"c\"]]")
    );
    assert_eq!(
        statements("return\nvalue"),
        "ReturnStmt[\"return\"] ExprStmt[NameExpr[\"value\"]]"
    );
}

#[test]
fn two_line_breaks_always_separate() {
    // LEX-5: "Two or more line breaks between two tokens, as around a
    // blank line, always separate." What is incomplete stays so.
    assert_eq!(
        rejected(Entry::Statements, "let a = b +\n\n    c")[0],
        "- 1:12: expected an expression, found end of line"
    );
    assert_eq!(
        rejected(Entry::Statements, "let a = b\n\n    + c"),
        ["- 3:5: expected a statement, found `+`"]
    );
    assert_eq!(
        rejected(Entry::Statements, "if a { b }\n\nelse { c }"),
        ["- 3:1: expected a statement, found `else`"]
    );
    assert_eq!(
        rejected(Entry::Declarations, "fn f() -> i64\n\n    => 1")[0],
        "- 1:14: expected `=>` or `{`, found end of line"
    );
    assert_eq!(
        rejected(
            Entry::Declarations,
            "operator add(a: i64) -> i64\n\n    properties<i64> { associative }"
        ),
        ["- 3:5: expected a declaration, found `properties`"]
    );
    // A line that holds only a comment is a line: two line breaks.
    assert_eq!(
        rejected(Entry::Statements, "let a = b\n    # why\n    + c"),
        ["- 3:5: expected a statement, found `+`"]
    );
    // A comment at the end of a line adds none.
    same_tree(
        Entry::Statements,
        "let a = b  # why\n    + c",
        "let a = b + c",
    );
    // Between statements, and between the members of an enum, blank
    // lines are where the grammar has line breaks already.
    same_tree(
        Entry::Statements,
        "let a = 1\n\n\nlet b = 2",
        "let a = 1\nlet b = 2",
    );
    same_tree(
        Entry::Declarations,
        "enum E {\n    a,\n\n    b\n}",
        "enum E { a, b }",
    );
}

#[test]
fn a_bodys_opening_brace_can_follow_its_header_by_one_line() {
    // LEX-5: a body's brace continues its incomplete header.
    for (text, plain) in [
        ("fn f()\n{}", "fn f() {}"),
        (
            "const fn f() -> i64\n{ return 1 }",
            "const fn f() -> i64 { return 1 }",
        ),
        (
            "impl const fn f(a: i64) -> i64\n{ return a }",
            "impl const fn f(a: i64) -> i64 { return a }",
        ),
        ("native fn f()\n{ when; }", "native fn f() { when; }"),
        (
            "native type S\n{ value: i64 }",
            "native type S { value: i64 }",
        ),
        ("struct S\n{ value: i64 }", "struct S { value: i64 }"),
        ("enum E\n{ a, b }", "enum E { a, b }"),
        ("test t\n{ assert true }", "test t { assert true }"),
        (
            "integration_test t\n{ assert true }",
            "integration_test t { assert true }",
        ),
        (
            "const fn f<T>(a: T) -> T\nrequires T in {i64, f64}\n{ return a }",
            "const fn f<T>(a: T) -> T requires T in {i64, f64} { return a }",
        ),
        (
            "fn f(\n    a: i64,\n    b: i64,\n) -> i64\n{ return a }",
            "fn f(a: i64, b: i64,) -> i64 { return a }",
        ),
    ] {
        same_tree(Entry::Declarations, text, plain);
    }
    for (text, plain) in [
        ("when ready\n{ step() }", "when ready { step() }"),
        ("when\n{ step() }", "when { step() }"),
        ("start\n{ step() }", "start { step() }"),
        ("stop\n{ step() }", "stop { step() }"),
        (
            "if ready\n{ step() }\nelse if again\n{ retry() }\nelse\n{ finish() }",
            "if ready { step() } else if again { retry() } else { finish() }",
        ),
        (
            "for item in items\n{ step(item) }",
            "for item in items { step(item) }",
        ),
        ("while ready\n{ step() }", "while ready { step() }"),
        (
            "switch value\n{\ncase 1:\n{ step() }\ndefault:\n{ finish() }\n}",
            "switch value {\ncase 1: { step() }\ndefault: { finish() }\n}",
        ),
        (
            "let f = fn(a: i64) -> i64\n{ return a }",
            "let f = fn(a: i64) -> i64 { return a }",
        ),
    ] {
        same_tree(Entry::Statements, text, plain);
    }
}

#[test]
fn reserved_switch_and_raises_take_a_body_on_the_next_line() {
    // LEX-5, LEX-10: the keyword determines the form before its body.
    for selector in ["(k)", " -k", " .buy", "(k).a", "(a, b)"] {
        let text = format!("switch{selector}\n{{ default: step() }}");
        let plain = format!("switch{selector} {{ default: step() }}");
        same_tree(Entry::Statements, &text, &plain);
        assert!(statements(&text).starts_with("SwitchStmt["), "{text}");
    }
    let text = "assert raises(\"value.missing_key\")\n{ lookup(key) }";
    same_tree(
        Entry::Statements,
        text,
        "assert raises(\"value.missing_key\") { lookup(key) }",
    );
    assert!(statements(text).starts_with("AssertStmt[\"assert\" RaisesAssertion["));
}

#[test]
fn two_line_breaks_separate_a_body_from_its_header() {
    let message =
        "LEX-5 3:1: two or more line breaks separate a body's opening brace from its header";
    for (entry, text) in [
        (Entry::Declarations, "fn f()\n\n{}"),
        (Entry::Declarations, "native fn f()\n\n{ when; }"),
        (
            Entry::Declarations,
            "test t\n# Separate line\n{ assert true }",
        ),
        (Entry::Declarations, "fn f() /* first\nsecond */\n{}"),
        (Entry::Statements, "if ready\n\n{ step() }"),
        (Entry::Statements, "switch(k)\n\n{ default: step() }"),
        (
            Entry::Statements,
            "assert raises(\"value.missing_key\")\n\n{ lookup(key) }",
        ),
        (Entry::Statements, "let f = fn()\n\n{ step() }"),
    ] {
        assert_eq!(rejected(entry, text), [message]);
    }
}

#[test]
fn a_brace_after_a_complete_statement_begins_its_own_block() {
    // LEX-5: a statement that can end before `{` ends at the line break.
    for text in ["return x", "call(x)", "x = y"] {
        assert_eq!(
            statements(&format!("{text}\n{{ step() }}")),
            format!("{} {}", statements(text), statements("{ step() }"))
        );
    }
}

#[test]
fn a_next_line_if_body_preserves_the_condition_brace_rules() {
    // CTRL-9: the first brace outside parentheses opens the body.
    same_tree(
        Entry::Statements,
        "if ready\n{ step() }",
        "if ready { step() }",
    );
    same_tree(
        Entry::Statements,
        "if ({ ready })\n{ step() }",
        "if ({ ready }) { step() }",
    );
    assert_eq!(
        rejected(Entry::Statements, "if ready == { other }\n{ step() }"),
        ["CTRL-9 1:13: expected an expression, found `{`"]
    );
    same_tree(
        Entry::Statements,
        "if (Record(value: { true }).value)\n{ step() }",
        "if (Record(value: { true }).value) { step() }",
    );
    assert!(
        rejected(Entry::Statements, "if Record\n{ value: true }\n{ step() }")
            .iter()
            .any(|message| message.contains("found `:`"))
    );
}

#[test]
fn a_member_is_an_expression_only_as_the_first_statement_of_its_block() {
    // LEX-5: "`.member` (TYPE-7) begins no statement after another. Where
    // no statement precedes it in its block it is an expression, and may
    // be the block's value (CTRL-10): `{ .buy }`."
    let branches = statements("if rising { .buy } else { .sell }");
    assert!(
        branches.contains("ImpliedMember[\".\" \"buy\"]"),
        "{branches}"
    );
    assert!(
        branches.contains("ImpliedMember[\".\" \"sell\"]"),
        "{branches}"
    );
    // On a line of its own, after the brace.
    same_tree(
        Entry::Statements,
        "if rising {\n    .buy\n} else {\n    .sell\n}",
        "if rising { .buy } else { .sell }",
    );
    // After a statement it reaches into that statement, as before.
    same_tree(
        Entry::Statements,
        "{\n    step()\n    .buy\n}",
        "{ step().buy }",
    );
    // Outside a block it begins no statement.
    assert!(!rejected(Entry::Statements, ".buy").is_empty());
}

// ---- LEX-6 ----

#[test]
fn two_statements_on_one_line_are_rejected() {
    // LEX-6: "Two ordinary statements on one physical line are rejected."
    assert_eq!(
        rejected(Entry::Statements, "let a = 1 let b = 2"),
        ["LEX-6 1:11: expected a line break, found `let`"]
    );
    // Both statements are in the tree.
    let outcome = run(Entry::Statements, "let a = 1 let b = 2");
    assert!(!outcome.has_error_node());

    let after_return = run(Entry::Statements, "return let x = 1");
    assert_eq!(after_return.findings.len(), 1);
    assert_eq!(after_return.findings[0].rule, Some("LEX-6"));
    assert_eq!(after_return.findings[0].at, "1:8");
    assert!(
        after_return
            .tree
            .children()
            .map(|node| node.kind())
            .eq([SyntaxKind::ReturnStmt, SyntaxKind::LocalDecl,])
    );
    assert!(!after_return.has_error_node());
}

#[test]
fn a_switch_label_can_follow_a_bare_return_on_the_same_line() {
    // LEX-6, CTRL-6: the next label delimits the arm without a required NL.
    for label in [
        "default",
        "case 2",
        "case .sell",
        "case -1",
        "case (1 + 2)",
        "case case",
    ] {
        let one_line = format!("switch x {{ case 1: return {label}: return }}");
        let two_lines = format!("switch x {{ case 1: return\n{label}: return }}");
        same_tree(Entry::Statements, &two_lines, &one_line);
        let tree = statements(&one_line);
        let arms = tree.matches("SwitchCase[").count() + tree.matches("SwitchDefault[").count();
        assert_eq!(arms, 2, "{tree}");
        assert_eq!(tree.matches(r#"ReturnStmt["return"]"#).count(), 2, "{tree}");
    }

    // LEX-6 still separates ordinary statements within an arm.
    assert_eq!(
        rejected(Entry::Statements, "switch x { case 1: return x step() }"),
        ["LEX-6 1:29: expected a line break, found `step`"]
    );
}

#[test]
fn indentation_does_not_join_statements() {
    // LEX-6: "Inside blocks, indentation alone cannot join statements."
    assert_eq!(
        statements("let a = b\n    c"),
        "LocalDecl[\"let\" \"a\" \"=\" NameExpr[\"b\"]] ExprStmt[NameExpr[\"c\"]]"
    );
}

#[test]
fn an_inject_list_continues_after_a_comma() {
    // LEX-6: "An inject list may continue after a comma when the next
    // line begins with a name."
    assert_eq!(
        statements("inject out,\n    clock"),
        "InjectDecl[\"inject\" \"out\" \",\" \"clock\"]"
    );
    assert_eq!(
        statements("inject out, clock,\nreturn"),
        "InjectDecl[\"inject\" \"out\" \",\" \"clock\" \",\"] ReturnStmt[\"return\"]"
    );
}

// ---- LEX-9 ----

#[test]
fn a_reserved_word_names_a_member_and_labels_an_argument() {
    // LEX-9: "A member name is any word of identifier form, a hard
    // reserved word included: the name of a struct field or enum member,
    // a member reached with `.`, and a named-argument label cannot be
    // taken for what the word reserves: `quote.time`, `ranges.list`,
    // `.error`, `order.if`."
    assert_eq!(
        statements("quote.time = clock.time"),
        "AssignStmt[MemberExpr[NameExpr[\"quote\"] \".\" \"time\"] \"=\" \
         MemberExpr[NameExpr[\"clock\"] \".\" \"time\"]]"
    );
    assert_eq!(
        statements("f(time: now)"),
        "ExprStmt[CallExpr[NameExpr[\"f\"] ArgList[\"(\" Arg[\"time\" \":\" NameExpr[\"now\"]] \")\"]]]"
    );
    assert_eq!(
        declarations("struct Tick { time: datetime }"),
        "StructDecl[\"struct\" \"Tick\" \"{\" StructMember[\"time\" \":\" ScalarType[\"datetime\"]] \"}\"]"
    );
    // So is every type's name, scalar or built-in.
    assert_eq!(
        statements("ranges.list = quote.date"),
        "AssignStmt[MemberExpr[NameExpr[\"ranges\"] \".\" \"list\"] \"=\" \
         MemberExpr[NameExpr[\"quote\"] \".\" \"date\"]]"
    );
    assert_eq!(
        statements("f(set: members, duration: 1s)"),
        "ExprStmt[CallExpr[NameExpr[\"f\"] ArgList[\"(\" Arg[\"set\" \":\" NameExpr[\"members\"]] \",\" \
         Arg[\"duration\" \":\" Literal[\"1s\"]] \")\"]]]"
    );
    assert_eq!(
        declarations(
            "struct Ranges {\n    list: list<f64>\n    result: i64 = 0\n    str = \"x\"\n}"
        ),
        "StructDecl[\"struct\" \"Ranges\" \"{\" \
         StructMember[\"list\" \":\" ListType[\"list\" \"<\" ScalarType[\"f64\"] \">\"]] \
         StructMember[\"result\" \":\" ScalarType[\"i64\"] \"=\" Literal[\"0\"]] \
         StructMember[\"str\" \"=\" Literal[\"\\\"x\\\"\"]] \"}\"]"
    );
    // The label of an operator's configuration is a member name too.
    statements("a /{list: b} c");
    assert_eq!(
        statements("f(value, str: value)"),
        "ExprStmt[CallExpr[NameExpr[\"f\"] ArgList[\"(\" Arg[NameExpr[\"value\"]] \",\" \
         Arg[\"str\" \":\" NameExpr[\"value\"]] \")\"]]]"
    );
    // And every other reserved word.
    assert_eq!(
        statements("order.if = quote.return"),
        "AssignStmt[MemberExpr[NameExpr[\"order\"] \".\" \"if\"] \"=\" \
         MemberExpr[NameExpr[\"quote\"] \".\" \"return\"]]"
    );
    assert_eq!(
        declarations("struct Keywords {\n    let: i64\n    module: str = \"m\"\n    fn = 1\n}"),
        "StructDecl[\"struct\" \"Keywords\" \"{\" \
         StructMember[\"let\" \":\" ScalarType[\"i64\"]] \
         StructMember[\"module\" \":\" ScalarType[\"str\"] \"=\" Literal[\"\\\"m\\\"\"]] \
         StructMember[\"fn\" \"=\" Literal[\"1\"]] \"}\"]"
    );
    assert_eq!(
        declarations("enum Keyword { if, else, true }"),
        "EnumDecl[\"enum\" \"Keyword\" \"{\" EnumMember[\"if\"] \",\" EnumMember[\"else\"] \",\" \
         EnumMember[\"true\"] \"}\"]"
    );
    assert_eq!(
        statements("f(return: 1, true: 2, when: .if)"),
        "ExprStmt[CallExpr[NameExpr[\"f\"] ArgList[\"(\" Arg[\"return\" \":\" Literal[\"1\"]] \",\" \
         Arg[\"true\" \":\" Literal[\"2\"]] \",\" \
         Arg[\"when\" \":\" ImpliedMember[\".\" \"if\"]] \")\"]]]"
    );
    // The word keeps its own meaning where no member name is due.
    assert_eq!(
        statements("f(true, if a { b } else { c })"),
        "ExprStmt[CallExpr[NameExpr[\"f\"] ArgList[\"(\" Arg[Literal[\"true\"]] \",\" \
         Arg[IfExpr[\"if\" NameExpr[\"a\"] Block[\"{\" ExprStmt[NameExpr[\"b\"]] \"}\"] \"else\" \
         Block[\"{\" ExprStmt[NameExpr[\"c\"]] \"}\"]]] \")\"]]]"
    );
    // "A reserved word names no parameter, local, function, or type."
    assert_eq!(
        rejected(Entry::Statements, "let time = 1"),
        ["- 1:5: expected a name, found `time`"]
    );
    assert_eq!(
        rejected(Entry::Statements, "let x = time"),
        ["- 1:9: expected an expression, found `time`"]
    );
    assert!(!rejected(Entry::Declarations, "fn f(if: i64) {}").is_empty());
    // The lone `_` is not a word of identifier form (LEX-1).
    assert_eq!(
        rejected(Entry::Statements, "let x = quote._"),
        ["- 1:15: expected a member name, found `_`"]
    );
}

#[test]
fn const_is_a_modifier_or_a_name_by_position() {
    // LEX-9: "`const` is a modifier only in positions that admit it;
    // elsewhere it is an ordinary identifier, including callable and
    // imported names (FN-5)."
    // FN-5 is the same rule from the functions chapter.
    assert_eq!(
        declarations("const fn const(const: i64, const n: i64 = 3) -> i64 => const"),
        "FnDecl[\"const\" \"fn\" \"const\" ParamList[\"(\" \
         Param[\"const\" \":\" ScalarType[\"i64\"]] \",\" \
         Param[\"const\" \"n\" \":\" ScalarType[\"i64\"] \"=\" Literal[\"3\"]] \")\"] \
         ReturnType[\"->\" ScalarType[\"i64\"]] ArrowBody[\"=>\" NameExpr[\"const\"]]]"
    );
    assert_eq!(
        declarations("use a.b::{const}"),
        "UseDecl[\"use\" ModulePath[\"a\" \".\" \"b\"] \"::\" ImportSet[\"{\" \"const\" \"}\"]]"
    );
    assert_eq!(
        declarations("fn f<const N: i64, const>() {}"),
        "FnDecl[\"fn\" \"f\" GenericParams[\"<\" GenericParam[\"const\" \"N\" \":\" ScalarType[\"i64\"]] \
         \",\" GenericParam[\"const\"] \">\"] ParamList[\"(\" \")\"] Block[\"{\" \"}\"]]"
    );
    assert_eq!(
        statements("const = const(7)"),
        "AssignStmt[NameExpr[\"const\"] \"=\" \
         CallExpr[NameExpr[\"const\"] ArgList[\"(\" Arg[Literal[\"7\"]] \")\"]]]"
    );
}

// ---- GEN-2 ----

/// GEN-2: "A generic value parameter of a function or a candidate may
/// have a default". The grammar: `"const", IDENTIFIER, ":", value_type,
/// [ "=", const_expression ]`. GEN-14: "At the current generic nesting
/// level, `>` closes the argument list", so the default ends at it.
#[test]
fn a_generic_value_parameter_may_have_a_default() {
    assert_eq!(
        declarations("fn f<const zero: Zero = .ieee, T>() {}"),
        "FnDecl[\"fn\" \"f\" GenericParams[\"<\" GenericParam[\"const\" \"zero\" \":\" \
         NamedType[\"Zero\"] \"=\" ImpliedMember[\".\" \"ieee\"]] \",\" GenericParam[\"T\"] \">\"] \
         ParamList[\"(\" \")\"] Block[\"{\" \"}\"]]"
    );
    assert_eq!(
        declarations("fn f<const N: i64 = 2 + 1>() {}"),
        "FnDecl[\"fn\" \"f\" GenericParams[\"<\" GenericParam[\"const\" \"N\" \":\" \
         ScalarType[\"i64\"] \"=\" BinaryExpr[Literal[\"2\"] \"+\" Literal[\"1\"]]] \">\"] \
         ParamList[\"(\" \")\"] Block[\"{\" \"}\"]]"
    );
    // A default with nothing after the `=`.
    assert!(!rejected(Entry::Declarations, "fn f<const N: i64 = >() {}").is_empty());
}

// ---- LEX-10 ----

#[test]
fn a_contextual_name_is_an_ordinary_name_elsewhere() {
    // LEX-10: "Each acquires its special meaning only in its defined
    // positions. A contextual spelling is not globally reserved."
    assert_eq!(
        statements("let native = 1\nlet type = native\nlet each = case\nlet in = default"),
        "LocalDecl[\"let\" \"native\" \"=\" Literal[\"1\"]] \
         LocalDecl[\"let\" \"type\" \"=\" NameExpr[\"native\"]] \
         LocalDecl[\"let\" \"each\" \"=\" NameExpr[\"case\"]] \
         LocalDecl[\"let\" \"in\" \"=\" NameExpr[\"default\"]]"
    );
    // In its position the same spelling has its meaning.
    assert_eq!(
        declarations("native type type"),
        "NativeTypeDecl[\"native\" \"type\" \"type\"]"
    );
}

#[test]
fn a_return_value_can_start_with_a_contextual_switch_name() {
    // LEX-10: the label needs its colon. A value can start like a label.
    for value in ["default", "case", "case.member", "case(2)", "case - 1"] {
        let returned = statements(&format!("return {value}"));
        assert!(
            returned.starts_with(r#"ReturnStmt["return" "#),
            "{returned}"
        );
        let tree = statements(&format!("switch x {{ case 1: return {value} }}"));
        assert!(tree.contains(&returned), "{tree}");
    }
    assert_eq!(
        statements("return default"),
        r#"ReturnStmt["return" NameExpr["default"]]"#
    );
    // LEX-5: a label on the next line leaves the returned name intact.
    for label in ["default", "case -1"] {
        let tree = statements(&format!(
            "switch x {{ case 1: return case\n{label}: return }}"
        ));
        assert!(
            tree.contains(r#"ReturnStmt["return" NameExpr["case"]]"#),
            "{tree}"
        );
    }
}

/// CTRL-6: beside the value it takes, the parser keeps the label that `case`
/// would begin. Every byte of the other reading keeps its place.
#[test]
fn the_other_reading_of_a_return_before_a_label_is_kept() {
    use hgl_parser::{HasSpan, with_return_ended};

    let other = |text: &str| {
        let parsed = run(Entry::Statements, text);
        assert_eq!(parsed.findings, [], "{text}");
        let (root, comparisons) = (parsed.tree, parsed.comparisons);
        let found = root.descendants().find_map(|node| {
            let label = comparisons.label_after(&node)?;
            assert_eq!(node.kind(), SyntaxKind::ReturnStmt);
            Some((node.first_child()?.span(), label))
        });
        found.map(|(name, label)| {
            let ended = with_return_ended(&root, &[&comparisons], name);
            assert_eq!(ended.text().to_string(), text);
            (label, hgl_parser::outline(&ended))
        })
    };
    for (text, label, same) in [
        (
            "switch x { case 1: return case case -1: return 5 default: return 0 }",
            "case -1:",
            "switch x { case 1: return\ncase case -1: return 5 default: return 0 }",
        ),
        (
            "switch x { case 1: return /* a */ case default: return 0 }",
            "default:",
            "switch x { case 1: return\ncase default: return 0 }",
        ),
    ] {
        let (found, outline) = other(text).expect(text);
        assert_eq!(found, label);
        let same = statements(same);
        assert!(outline.contains(&same), "{outline}\n{same}");
    }
    for text in [
        "switch x { case 1: return (case) default: return 0 }",
        "switch x { case 1: return case\n default: return 0 }",
        "switch x { case 1: return case 2: return 0 }",
        "switch x { case 1: return case case 2: return 0 }",
        // LEX-27: a call's `(` touches its name, so this is no call of `case`.
        "switch x { case 1: return case case (2): return 0 }",
        "switch x { case 1: return case }",
    ] {
        assert_eq!(other(text), None, "{text}");
    }
}

/// CTRL-6: one `return` ends before its name, and another stays as it is: one
/// that follows it, one in an arm of its `switch`, and one in the label that
/// its name begins.
#[test]
fn one_return_of_two_ends_before_its_name() {
    use hgl_parser::{HasSpan, with_return_ended};

    for (text, first, second) in [
        (
            "switch x { case 1: return case case -1: return case default: return 0 }",
            "switch x { case 1: return\ncase case -1: return case default: return 0 }",
            "switch x { case 1: return case case -1: return\ncase default: return 0 }",
        ),
        (
            "switch x { case 1: switch y { case 2: return case default: {} }\nreturn case default: return 0 }",
            "switch x { case 1: switch y { case 2: return\ncase default: {} }\nreturn case default: return 0 }",
            "switch x { case 1: switch y { case 2: return case default: {} }\nreturn\ncase default: return 0 }",
        ),
        (
            "switch x { case 1: return case case -(fn(y: i64) -> i64 { switch y { case 2: return case default: return 0 } })(1): return 5 default: return 0 }",
            "switch x { case 1: return\ncase case -(fn(y: i64) -> i64 { switch y { case 2: return case default: return 0 } })(1): return 5 default: return 0 }",
            "switch x { case 1: return case case -(fn(y: i64) -> i64 { switch y { case 2: return\ncase default: return 0 } })(1): return 5 default: return 0 }",
        ),
    ] {
        let parsed = run(Entry::Statements, text);
        assert_eq!(parsed.findings, [], "{text}");
        let kept = &parsed.comparisons;
        let found = parsed.tree.descendants().filter_map(|node| {
            kept.label_after(&node)?;
            Some(node.first_child()?.span())
        });
        let mut names: Vec<_> = found.collect();
        names.sort_unstable();
        assert_eq!(names.len(), 2, "{text}");
        for (name, same) in names.into_iter().zip([first, second]) {
            let ended = with_return_ended(&parsed.tree, &[kept], name);
            assert_eq!(ended.text().to_string(), text);
            let same = statements(same);
            let outline = hgl_parser::outline(&ended);
            assert!(outline.contains(&same), "{outline}\n{same}");
        }
    }
}

/// CTRL-6: the label that `case` would begin can nest deeper than the one
/// there. It is kept only where the tree with it is within the limit.
#[test]
fn a_label_too_deep_for_the_tree_is_no_other_reading() {
    use common::run_within;
    use hgl_parser::{HasSpan, Limits, SyntaxNode, with_return_ended};

    fn depth(node: &SyntaxNode) -> usize {
        1 + node
            .children()
            .map(|child| depth(&child))
            .max()
            .unwrap_or(0)
    }
    let text = "switch x { case 1: return case case(2): return 0 default: return 0 }";
    let name = |parsed: &common::Outcome| {
        let mut nodes = parsed.tree.descendants();
        nodes.find_map(|node| {
            parsed.comparisons.label_after(&node)?;
            Some(node.first_child()?.span())
        })
    };
    let parsed = run(Entry::Statements, text);
    let kept = name(&parsed).expect("another reading");
    let ended = with_return_ended(&parsed.tree, &[&parsed.comparisons], kept);
    let needed = depth(&ended);
    assert!(needed > depth(&parsed.tree));
    for (tree_depth, expected) in [(needed, Some(kept)), (needed - 1, None)] {
        let limits = Limits {
            tree_depth,
            ..Limits::DEFAULT
        };
        let parsed = run_within(limits, Entry::Statements, text);
        assert_eq!(parsed.findings, [], "{tree_depth}");
        assert_eq!(name(&parsed), expected, "{tree_depth}");
    }
}

#[test]
fn switch_and_raises_are_reserved_except_as_member_names() {
    // LEX-9, LEX-10: keywords may name members and argument labels.
    for word in ["switch", "raises"] {
        declarations(&format!("struct S {{ {word}: i64 }}"));
        declarations(&format!("enum E {{ {word} }}"));
        statements(&format!("f({word}: value.{word})"));
        for (entry, text) in [
            (Entry::Statements, format!("let {word} = 1")),
            (Entry::Declarations, format!("fn f({word}: i64) {{}}")),
            (Entry::Declarations, format!("fn {word}() {{}}")),
            (Entry::Declarations, format!("struct {word} {{}}")),
        ] {
            assert!(!rejected(entry, &text).is_empty(), "{text}");
        }
    }
    for text in ["switch(k)", "assert raises(x) == 1"] {
        let findings = rejected(Entry::Statements, text);
        assert!(
            findings
                .iter()
                .any(|finding| finding.contains("expected `{`")),
            "{text}: {findings:?}"
        );
    }
}

#[test]
fn the_name_of_a_built_in_type_is_reserved() {
    // The hard reserved words include the names of the built-in types:
    // `atomic tuple list set dict rolling_window result ref signal delta error`.
    // Each is the type and nothing else.
    assert_eq!(
        statements("let x: list<i64> = values"),
        "LocalDecl[\"let\" \"x\" \":\" ListType[\"list\" \"<\" ScalarType[\"i64\"] \">\"] \"=\" NameExpr[\"values\"]]"
    );
    assert_eq!(
        statements("let x: signal = source"),
        "LocalDecl[\"let\" \"x\" \":\" SignalType[\"signal\"] \"=\" NameExpr[\"source\"]]"
    );
    // None is a name: of a local, a function, a type or a parameter
    // (LEX-9).
    for text in [
        "let list = 1",
        "let x = result",
        "for set in items { }",
        "let error = 1",
        "let x = error",
    ] {
        let found = rejected(Entry::Statements, text);
        assert!(!found.is_empty(), "{text}");
    }
    for text in [
        "fn signal() {}",
        "struct tuple { x: i64 }",
        "enum dict { a }",
        "fn f(ref: i64) {}",
        "fn f<atomic>(x: atomic) {}",
    ] {
        let found = rejected(Entry::Declarations, text);
        assert!(!found.is_empty(), "{text}");
    }
    // Each is safe as a member name, where it cannot be taken for the
    // type (LEX-9).
    statements("let x = quote.set");
    statements("let x = Ranges(dict: 1)");
    declarations("struct S {\n    rolling_window: i64\n    signal: signal\n}");
    // `rolling` alone is no reserved word: it names what a program
    // declares, a parameter among them.
    declarations("const fn rolled(rolling: i64) -> i64 => rolling");
    // Without its arguments a built-in type is incomplete.
    assert_eq!(
        rejected(Entry::Statements, "let x: list = values"),
        ["- 1:13: expected `<`, found `=`"]
    );
    // `delta` begins a delta constructor in an expression, and takes
    // one type.
    assert_eq!(
        statements("delta<set<i64>>(added: {1,})"),
        "ExprStmt[DeltaConstructor[\"delta\" GenericArgs[\"<\" SetType[\"set\" \"<\" ScalarType[\"i64\"] \">\"] \">\"] \
         ArgList[\"(\" Arg[\"added\" \":\" SetExpr[\"{\" Literal[\"1\"] \",\" \"}\"]] \")\"]]]"
    );
    assert_eq!(
        rejected(Entry::Statements, "delta<i64, f64>(added: {1,})"),
        ["- 1:10: expected `>`, found `,`"]
    );
}

#[test]
fn a_scalar_type_called_directly_is_no_expression() {
    // LEX-10: "`str(value)`, `bytes(value)`, and `any(value)` are no
    // expressions, and each rejects as a token that begins none does
    // (`syntax.expected_token`)". Each is reported once, and what its
    // parentheses hold is still read.
    for (text, reports) in [
        (
            "str(value)",
            &["LEX-10 1:1: expected an expression, found `str`"][..],
        ),
        (
            "bytes(value)",
            &["LEX-10 1:1: expected an expression, found `bytes`"],
        ),
        (
            "any(value)",
            &["LEX-10 1:1: expected an expression, found `any`"],
        ),
        (
            "str()",
            &["LEX-10 1:1: expected an expression, found `str`"],
        ),
        // Apart from its `(` it is no more an expression (LEX-27).
        (
            "let s = str (x)",
            &["LEX-10 1:9: expected an expression, found `str`"],
        ),
        (
            "str(Side.sell) == \"sell\"",
            &["LEX-10 1:1: expected an expression, found `str`"],
        ),
        (
            "let s = \"n \" + str(n)",
            &["LEX-10 1:16: expected an expression, found `str`"],
        ),
        (
            "f(str(value), str: value)",
            &["LEX-10 1:3: expected an expression, found `str`"],
        ),
        (
            "let a = [str(x), any(y)]",
            &[
                "LEX-10 1:10: expected an expression, found `str`",
                "LEX-10 1:18: expected an expression, found `any`",
            ],
        ),
        (
            "if str(x) == y { f() }",
            &["LEX-10 1:4: expected an expression, found `str`"],
        ),
        (
            "let a = f(x)\nstr(a)",
            &["LEX-10 2:1: expected an expression, found `str`"],
        ),
        // On a continuation line (LEX-5) the report is on the name, not
        // at the end of the line before it.
        (
            "let s =\n    str(x)",
            &["LEX-10 2:5: expected an expression, found `str`"],
        ),
        (
            "let s = \"n \" +\n    bytes(n)",
            &["LEX-10 2:5: expected an expression, found `bytes`"],
        ),
        (
            "let s = str",
            &["- 1:9: expected an expression, found `str`"],
        ),
    ] {
        assert_eq!(rejected(Entry::Statements, text), reports, "{text}");
        for finding in run(Entry::Statements, text).findings {
            assert_eq!(finding.code, "syntax.expected_token", "{text}");
        }
    }
    assert_eq!(
        rejected(
            Entry::Declarations,
            "const fn f(x: i64) -> any =>\n    any(x)"
        ),
        ["LEX-10 2:5: expected an expression, found `any`"]
    );
    // The form to write is an ordinary generic call (GEN-8).
    statements("convert<str>(Side.sell) == \"sell\"");
    statements("convert<bytes>(value)");
}

#[test]
fn a_scalar_type_called_directly_is_told_its_conversion() {
    // LEX-10: "a conversion is written `convert<str>(value)`". The rule names
    // no other form for `any(value)`, so its report has no such note.
    for (text, note) in [
        (
            "str(x)",
            Some("a conversion is written `convert<str>(value)`"),
        ),
        (
            "bytes(x)",
            Some("a conversion is written `convert<bytes>(value)`"),
        ),
        ("any(x)", None),
    ] {
        let report = run(Entry::Statements, text).report;
        match note {
            Some(note) => assert!(report.contains(note), "{report}"),
            None => assert!(!report.contains("convert<"), "{report}"),
        }
    }
}

#[test]
fn a_statement_after_a_scalar_type_called_directly_is_still_read() {
    // LEX-10, LEX-5: the rejected call ends with its `)`, and the next
    // line is a statement of its own.
    let outcome = run(Entry::Statements, "str(a)\nlet b = 1");
    assert_eq!(outcome.findings.len(), 1, "{}", outcome.report);
    assert_eq!(outcome.findings[0].at, "1:1");
    let outline = outcome.outline();
    assert!(
        outline.ends_with("LocalDecl[\"let\" \"b\" \"=\" Literal[\"1\"]]]"),
        "{outline}"
    );
}

// ---- LEX-14 ----

#[test]
fn the_full_comparison_continues_a_line_as_any_binary_operator_does() {
    // LEX-14: "Its newline behavior follows LEX-5's binary operator rule.
    // Operator configuration uses ordinary brace/colon tokens."
    assert_eq!(
        statements("let order = left\n    <=> right"),
        "LocalDecl[\"let\" \"order\" \"=\" BinaryExpr[NameExpr[\"left\"] \"<=>\" NameExpr[\"right\"]]]"
    );
    assert_eq!(
        statements("a <=>{nan: last} b"),
        "ExprStmt[BinaryExpr[NameExpr[\"a\"] \"<=>\" \
         OperatorConfig[\"{\" ConfigArg[\"nan\" \":\" NameExpr[\"last\"]] \"}\"] NameExpr[\"b\"]]]"
    );
}

// ---- LEX-17 ----

#[test]
fn gt_eq_does_not_close_generic_arguments() {
    // LEX-17: "`>` directly followed by `=` is `>=` even after generic
    // arguments: write `list<i64> = value`."
    assert_eq!(
        statements("let x: list<i64> = value"),
        "LocalDecl[\"let\" \"x\" \":\" ListType[\"list\" \"<\" ScalarType[\"i64\"] \">\"] \"=\" NameExpr[\"value\"]]"
    );
    assert_eq!(
        rejected(Entry::Statements, "let x: list<i64>= value"),
        ["LEX-17 1:16: `>=` is one token and does not close generic arguments"]
    );
    // The token is not split: the tree holds the `>=` the lexer gave.
    let outcome = run(Entry::Statements, "let x: list<i64>= value\nlet y = 1");
    assert_eq!(outcome.rules(), ["LEX-17"]);
    assert!(outcome.outline().contains("ScalarType[\"i64\"] \">=\"]"));
    // "No token joins `>` to a following `>`": nested lists close with
    // separate tokens.
    assert_eq!(
        statements("let x: dict<str, list<f64>> = y"),
        "LocalDecl[\"let\" \"x\" \":\" DictType[\"dict\" \"<\" ScalarType[\"str\"] \",\" \
         ListType[\"list\" \"<\" ScalarType[\"f64\"] \">\"] \">\"] \"=\" NameExpr[\"y\"]]"
    );
}

// ---- LEX-21 ----

#[test]
fn a_comment_that_holds_a_line_break_counts_as_one() {
    // LEX-21: "A block or documentation comment separates tokens as
    // whitespace does. One that contains a line break also counts as one
    // line break at its position."
    assert_eq!(
        statements("let a = 1 /* one\ntwo */ let b = 2"),
        "LocalDecl[\"let\" \"a\" \"=\" Literal[\"1\"]] LocalDecl[\"let\" \"b\" \"=\" Literal[\"2\"]]"
    );
    assert_eq!(
        rejected(Entry::Statements, "let a = 1 /* note */ let b = 2"),
        ["LEX-6 1:22: expected a line break, found `let`"]
    );
    // So a call does not reach across one (LEX-5).
    assert_eq!(
        statements("let a = b /* one\ntwo */ (c)"),
        "LocalDecl[\"let\" \"a\" \"=\" NameExpr[\"b\"]] ExprStmt[ParenExpr[\"(\" NameExpr[\"c\"] \")\"]]"
    );
    // "A line comment ends before its line break, which remains."
    assert_eq!(
        statements("let a = 1 # note\nlet b = 2"),
        "LocalDecl[\"let\" \"a\" \"=\" Literal[\"1\"]] LocalDecl[\"let\" \"b\" \"=\" Literal[\"2\"]]"
    );
}

// ---- LEX-26 ----

#[test]
fn a_backslash_before_a_line_break_continues_the_line() {
    // LEX-26: "its line break is not a line break: the next line
    // continues the current one whatever it begins with".
    for (text, plain) in [
        ("return \\\n    value", "return value"),
        ("when ready \\\n{ step() }", "when ready { step() }"),
        ("let a = b \\\n    !c", "let a = b !c"),
        // Spaces and tabs may stand between the `\` and the line break.
        ("return \\  \t\n    value", "return value"),
        // Each form of line break (LEX-15).
        ("return \\\r\n    value", "return value"),
        ("return \\\r    value", "return value"),
    ] {
        let joined = run(Entry::Statements, text);
        let plain = run(Entry::Statements, plain);
        // The same tree, and the same diagnostics: `b !c` is as wrong on
        // one line as on two.
        assert_eq!(joined.outline(), plain.outline(), "{text:?}");
        assert_eq!(joined.rules(), plain.rules(), "{text:?}");
    }
    // It joins one line break. A blank line after it still separates.
    assert_eq!(
        statements("return \\\n\n    value"),
        "ReturnStmt[\"return\"] ExprStmt[NameExpr[\"value\"]]"
    );
    // The tree keeps it, as it keeps all whitespace.
    let outcome = run(Entry::Statements, "return \\\n    value");
    assert!(
        outcome
            .tree
            .descendants_with_tokens()
            .any(|element| element.kind() == SyntaxKind::LineContinuation)
    );
}

#[test]
fn a_backslash_anywhere_else_begins_no_token() {
    // LEX-26: "No comment follows the `\` on its line. Outside a string
    // literal or comment, any other `\` begins no token".
    let outcome = run(Entry::Statements, "let a = b \\ + c");
    assert_eq!(outcome.rules(), ["LEX-26"]);
    assert_eq!(outcome.findings[0].code, "syntax.unexpected_character");
    let outcome = run(Entry::Statements, "let a = b \\ # note\n    + c");
    assert_eq!(outcome.rules(), ["LEX-26"]);
}

// ---- LEX-27 ----

#[test]
fn a_call_and_an_index_touch_what_they_apply_to() {
    // LEX-27: "The `(` of a call and the `[` of an index directly follow
    // what they apply to... `f(x)` is a call and `x[i]` an index."
    assert_eq!(
        statements("f(x)"),
        "ExprStmt[CallExpr[NameExpr[\"f\"] ArgList[\"(\" Arg[NameExpr[\"x\"]] \")\"]]]"
    );
    assert_eq!(
        statements("x[i]"),
        "ExprStmt[IndexExpr[NameExpr[\"x\"] \"[\" NameExpr[\"i\"] \"]\"]]"
    );
    // The chapter's fragment: an index, then a call of what it selects.
    assert_eq!(
        statements("rows[0](x)"),
        "ExprStmt[CallExpr[IndexExpr[NameExpr[\"rows\"] \"[\" Literal[\"0\"] \"]\"] \
         ArgList[\"(\" Arg[NameExpr[\"x\"]] \")\"]]]"
    );
    // Inside the brackets, and around a `.`, spacing is free.
    for (text, plain) in [
        ("f( x , y )", "f(x, y)"),
        ("x[ i ]", "x[i]"),
        ("a . b(c)", "a.b(c)"),
    ] {
        same_tree(Entry::Statements, text, plain);
    }
}

#[test]
fn a_call_or_an_index_that_stands_apart_is_rejected() {
    // LEX-27: "`f (x)` and `x [i]` on one line are rejected". "A call
    // here is a call suffix, the arguments of a typed or delta
    // constructor, `raises(...)`, a
    // constraint call, and a warning or a timeout annotation."
    let call = "a call's `(` directly follows what it calls";
    let index = "an index's `[` directly follows what it indexes";
    for (entry, text, at, message) in [
        (Entry::Statements, "f (x)", "1:3", call),
        (Entry::Statements, "x [i]", "1:3", index),
        (Entry::Statements, "let a = g(f (x))", "1:13", call),
        (Entry::Statements, "a.b (c)", "1:5", call),
        (
            Entry::Statements,
            "let e = error (message: x)",
            "1:15",
            call,
        ),
        (Entry::Statements, "let e = eval f (x: [1])", "1:16", call),
        (
            Entry::Statements,
            "assert raises (\"x\") { f() }",
            "1:15",
            call,
        ),
        (Entry::Statements, "x [0] = 1", "1:3", index),
        (
            Entry::Declarations,
            "fn f() requires p (T) {}",
            "1:19",
            call,
        ),
        // Nothing may stand between: not a comment, not a continuation,
        // and inside brackets not a line break either.
        (Entry::Statements, "f/* why */(x)", "1:11", call),
        (Entry::Statements, "let a = f \\\n    (x)", "2:5", call),
        (Entry::Statements, "g(f\n(x))", "2:1", call),
    ] {
        assert_eq!(
            rejected(entry, text),
            [format!("LEX-27 {at}: {message}")],
            "{text}"
        );
    }
    // What was meant is plain, so the tree is the call's.
    let outcome = run(Entry::Statements, "f (x)");
    assert_eq!(
        outcome.outline(),
        "Fragment[ExprStmt[CallExpr[NameExpr[\"f\"] ArgList[\"(\" Arg[NameExpr[\"x\"]] \")\"]]]]"
    );
}

#[test]
fn on_the_next_line_a_bracket_begins_a_statement() {
    // LEX-27: "on the next line, `(x)` and `[i]` begin a statement of
    // their own (LEX-5)."
    assert_eq!(
        statements("f\n(x)"),
        "ExprStmt[NameExpr[\"f\"]] ExprStmt[ParenExpr[\"(\" NameExpr[\"x\"] \")\"]]"
    );
    assert_eq!(
        statements("x\n[i]"),
        "ExprStmt[NameExpr[\"x\"]] ExprStmt[SequenceExpr[\"[\" NameExpr[\"i\"] \"]\"]]"
    );
    // `eval` is nothing without its call, and a conversion without
    // its `(`.
    assert_eq!(
        rejected(Entry::Statements, "let a = eval\n(b)")[0],
        "- 1:13: expected a call, found end of line"
    );
    assert_eq!(
        rejected(Entry::Statements, "let a = str\n(b)")[0],
        "- 1:9: expected an expression, found `str`"
    );
    // What applies to nothing is free: grouping and a sequence.
    for text in [
        "let a = b + (c)",
        "return (x)",
        "let s = [1, 2]",
        "if (a) { b }",
    ] {
        statements(text);
    }
}

#[test]
fn a_definitions_brackets_touch_what_they_follow() {
    // LEX-27: "the `(` of a call or a parameter list, the `[` of an
    // index, the `<` of generic parameters or arguments, and the `{` of a
    // cardinality: `f<T>(x)`, `rows[i]`, and `...T{2}`, never `f <T>(x)`,
    // `f<T> (x)`, `rows [i]`, or `...T {2}`."
    let parameters = "a parameter list's `(` directly follows what it belongs to";
    let generics = "the `<` of generic parameters or arguments directly follows the name";
    let cardinality = "a cardinality's `{` directly follows the pack it bounds";
    let call = "a call's `(` directly follows what it calls";
    for (entry, text, at, message) in [
        (Entry::Declarations, "fn f (x: i64) => x", "1:6", parameters),
        (Entry::Declarations, "fn f <T>(x: T) => x", "1:6", generics),
        (
            Entry::Declarations,
            "fn f<T> (x: T) => x",
            "1:9",
            parameters,
        ),
        (
            Entry::Declarations,
            "fn f\n(x: i64) => x",
            "2:1",
            parameters,
        ),
        (Entry::Statements, "let f = fn (x) => x", "1:12", parameters),
        (
            Entry::Declarations,
            "operator add <T>(a: T) -> T",
            "1:14",
            generics,
        ),
        (
            Entry::Declarations,
            "native fn n (a: i64) -> i64",
            "1:13",
            parameters,
        ),
        (
            Entry::Declarations,
            "struct Box <T> { value: T }",
            "1:12",
            generics,
        ),
        (
            Entry::Declarations,
            "instantiate add <i64>",
            "1:17",
            generics,
        ),
        (
            Entry::Declarations,
            "operator add(a: i64) -> i64 properties <i64> { associative }",
            "1:40",
            generics,
        ),
        (Entry::Statements, "var x: list <i64>", "1:13", generics),
        (Entry::Statements, "var x: Box <i64>", "1:12", generics),
        (
            Entry::Declarations,
            "fn f(values: ...f64 {2}) {}",
            "1:21",
            cardinality,
        ),
        (
            Entry::Declarations,
            "fn f<...Ts {2}>() {}",
            "1:12",
            cardinality,
        ),
        (
            Entry::Declarations,
            "@suppress_warning (\"a\")\nfn f() {}",
            "1:19",
            call,
        ),
    ] {
        assert_eq!(
            rejected(entry, text),
            [format!("LEX-27 {at}: {message}")],
            "{text}"
        );
    }
    // Inside the brackets spacing is free, as is what follows them.
    same_tree(
        Entry::Declarations,
        "fn f< T >( x: T ) -> T => x",
        "fn f<T>(x: T) -> T => x",
    );
}

#[test]
fn a_less_than_apart_from_its_name_is_a_comparison() {
    // LEX-27: "In an expression, a `<` that stands apart from the name
    // before it is a comparison."
    assert_eq!(
        statements("a <b>(c)"),
        "ExprStmt[BinaryExpr[BinaryExpr[NameExpr[\"a\"] \"<\" NameExpr[\"b\"]] \">\" \
         ParenExpr[\"(\" NameExpr[\"c\"] \")\"]]]"
    );
    // One that touches its name is one too, where no constructor follows.
    assert_eq!(
        statements("a<b"),
        "ExprStmt[BinaryExpr[NameExpr[\"a\"] \"<\" NameExpr[\"b\"]]]"
    );
    // Where the tokens cannot be comparisons, the constructor was meant,
    // and the gap is what is wrong.
    assert_eq!(
        rejected(Entry::Statements, "Box <i64>(value: 7)"),
        ["LEX-27 1:5: the `<` of generic parameters or arguments directly follows the name"]
    );
}

// ---- UNIT-14, RUN-1 ----

#[test]
fn an_application_is_headed_by_its_line_and_holds_a_run_statement() {
    // UNIT-14: "An application is one file, headed `application name`,
    // where a module's files are headed `module name`."
    assert_eq!(
        accepted(Entry::SourceFile, "application pricing.live\n"),
        "ApplicationDecl[\"application\" ModulePath[\"pricing\" \".\" \"live\"]]"
    );
    // RUN-1: "its run statement is `run call` or `eval call`". The
    // grammar: `run_expression = "run", [ operator_configuration ],
    // run_target`.
    assert_eq!(
        accepted(Entry::SourceFile, "application a\n\nrun beat()\n"),
        "ApplicationDecl[\"application\" ModulePath[\"a\"]] \
         RunStmt[RunExpr[\"run\" CallExpr[NameExpr[\"beat\"] ArgList[\"(\" \")\"]]]]"
    );
    // RUN-6: the configuration is the analyser's to reject on an
    // application's run statement (`run.configuration`); the grammar
    // has it after the word.
    assert_eq!(
        accepted(
            Entry::SourceFile,
            "application a\n\neval{end: last} beat(every: 1s)\n"
        ),
        "ApplicationDecl[\"application\" ModulePath[\"a\"]] \
         RunStmt[EvalExpr[\"eval\" OperatorConfig[\"{\" ConfigArg[\"end\" \":\" \
         NameExpr[\"last\"]] \"}\"] CallExpr[NameExpr[\"beat\"] \
         ArgList[\"(\" Arg[\"every\" \":\" Literal[\"1s\"]] \")\"]]]]"
    );
    // LEX-10: `application` is a name elsewhere, and a function may be
    // named so. `run` is a hard reserved word, and names nothing.
    let named = accepted(
        Entry::SourceFile,
        "module a\n\nfn application() { beat() }\n",
    );
    assert!(named.contains("FnDecl[\"fn\" \"application\""), "{named}");
    assert_eq!(
        rejected(Entry::SourceFile, "module a\n\nfn run() {}\n"),
        ["- 3:4: expected a function name, found `run`"]
    );
    // An application has no parts.
    assert_eq!(
        rejected(Entry::SourceFile, "application a part one\n"),
        ["LEX-5 1:15: expected a line break, found `part`"]
    );
    // A run statement is one form, and ends its line.
    assert_eq!(
        rejected(Entry::SourceFile, "application a\nrun beat() == [1]\n"),
        ["LEX-5 2:12: expected a line break, found `==`"]
    );
    // LEX-27: the `(` of the call touches what it calls.
    assert_eq!(
        rejected(Entry::SourceFile, "application a\nrun beat ()\n"),
        ["LEX-27 2:10: a call's `(` directly follows what it calls"]
    );
    // TST-5: "`eval 7` and `eval pass_through_i64`, where no call
    // follows the word (`syntax.expected_token`)"; and a call in
    // parentheses, which is no `run_target`.
    assert_eq!(
        rejected(Entry::SourceFile, "application a\neval 7\n"),
        ["- 2:6: expected a call, found `7`"]
    );
    assert_eq!(
        rejected(Entry::SourceFile, "application a\neval beat\n"),
        ["- 3:1: expected `(`, found end of file"]
    );
    assert_eq!(
        rejected(Entry::SourceFile, "application a\nrun (beat())\n"),
        ["- 2:5: expected a call, found `(`"]
    );
    // TST-1: a test context holds no run statement.
    assert_eq!(
        rejected(Entry::SourceFile, "module a\ntest {\n    run beat()\n}\n"),
        ["TST-1 3:5: a test context holds functions, structs, enums and named tests"]
    );
}

#[test]
fn a_run_takes_a_configuration_in_braces_and_a_call() {
    // RUN-6: "A run statement in a test gives its run's configuration as
    // an operator is given its own (EXPR-10), in braces after the word:
    // `eval{start: a, end: b} call`." EXPR-10: "The brace is the next
    // token; spaces may stand between."
    let plain = statements("eval{start: a, end: b} target(value: [1])");
    assert_eq!(
        plain,
        "ExprStmt[EvalExpr[\"eval\" OperatorConfig[\"{\" ConfigArg[\"start\" \":\" \
         NameExpr[\"a\"]] \",\" ConfigArg[\"end\" \":\" NameExpr[\"b\"]] \"}\"] \
         CallExpr[NameExpr[\"target\"] ArgList[\"(\" Arg[\"value\" \":\" \
         SequenceExpr[\"[\" Literal[\"1\"] \"]\"]] \")\"]]]]"
    );
    same_tree(
        Entry::Statements,
        "eval {start: a, end: b} target(value: [1])",
        "eval{start: a, end: b} target(value: [1])",
    );
    // `run_target = ( IDENTIFIER | qualified_name ), [ generic_arguments
    // ], call_suffix`: a qualified name, and generic arguments, which
    // make the call a typed constructor's form, as any call of a
    // generic function is.
    assert!(
        statements("run{length: 1s} feed::beats(every: 10ms)")
            .contains("CallExpr[NameExpr[QualifiedName[\"feed\" \"::\" \"beats\"]]"),
    );
    assert_eq!(
        statements("eval through<i64>(value: [7])"),
        "ExprStmt[EvalExpr[\"eval\" TypedConstructor[\"through\" \
         GenericArgs[\"<\" ScalarType[\"i64\"] \">\"] ArgList[\"(\" Arg[\"value\" \
         \":\" SequenceExpr[\"[\" Literal[\"7\"] \"]\"]] \")\"]]]]"
    );
    // The form is an operand: compared, bound, and given to a call.
    assert!(statements("assert eval f() == [1]").contains("BinaryExpr[EvalExpr["));
    assert!(statements("let seen = run f()").contains("LocalDecl[\"let\" \"seen\" \"=\" RunExpr["));
    assert!(statements("assert ticks(eval f()) == 1").contains("Arg[EvalExpr["));
    // EXPR-10: "Reject empty configuration".
    assert_eq!(
        rejected(Entry::Statements, "eval{} f()"),
        ["EXPR-10 1:5: an operator configuration has at least one entry"]
    );
}

#[test]
fn an_inject_names_a_configuration_after_a_name() {
    // RUN-6, the temporal model's grammar: `inject_decl = "inject",
    // injected, { ",", injected }, [ "," ] ; injected = IDENTIFIER, [
    // operator_configuration ]`. "`run_config` takes one, and no other
    // capability does", which is the analyser's to say.
    assert_eq!(
        statements("inject run_config{length: 3s}, clock"),
        "InjectDecl[\"inject\" \"run_config\" OperatorConfig[\"{\" ConfigArg[\"length\" \
         \":\" Literal[\"3s\"]] \"}\"] \",\" \"clock\"]"
    );
    assert!(statements("inject clock {step: 1s}").contains("OperatorConfig["));
    // LEX-5: a brace on the next line begins a statement of its own.
    let block = statements("inject clock\n{ step }");
    assert!(
        block.starts_with("InjectDecl[\"inject\" \"clock\"] ExprStmt[Block["),
        "{block}"
    );
}

#[test]
fn an_application_writes_what_sets_its_runs_store() {
    // UNIT-14: "Between its declarations and its run statement it may
    // inject `run_config`, giving the run's configuration its defaults
    // (RUN-6), and set the run's store: `inject global_state`, and then
    // calls of `put` on it." `store_statement = inject_decl |
    // IDENTIFIER, call_suffix`.
    assert_eq!(
        accepted(
            Entry::SourceFile,
            "application a\n\ninject run_config{length: 3s}\ninject global_state\nput(global_state, \"limit\", 3)\n\nrun beat()\n"
        ),
        "ApplicationDecl[\"application\" ModulePath[\"a\"]] \
         StoreStmt[InjectDecl[\"inject\" \"run_config\" OperatorConfig[\"{\" \
         ConfigArg[\"length\" \":\" Literal[\"3s\"]] \"}\"]]] \
         StoreStmt[InjectDecl[\"inject\" \"global_state\"]] \
         StoreStmt[ExprStmt[CallExpr[NameExpr[\"put\"] ArgList[\"(\" \
         Arg[NameExpr[\"global_state\"]] \",\" Arg[Literal[\"\\\"limit\\\"\"]] \",\" \
         Arg[Literal[\"3\"]] \")\"]]]] \
         RunStmt[RunExpr[\"run\" CallExpr[NameExpr[\"beat\"] ArgList[\"(\" \")\"]]]]"
    );
    // Whether the file is an application's, which capability it
    // injects and which function it calls are the analyser's to say:
    // each of these is a store statement to the parser.
    for text in [
        "module a\n\ninject global_state\n",
        "application a\n\ninject clock\n",
        "application a\n\nhas(store, \"limit\")\n",
    ] {
        let outline = accepted(Entry::SourceFile, text);
        assert!(outline.contains("StoreStmt["), "{outline}");
    }
    // A statement ends its line, and is a call and no other expression.
    assert_eq!(
        rejected(
            Entry::SourceFile,
            "application a\nput(store, \"a\", 1) + 2\n"
        ),
        ["LEX-5 2:20: expected a line break, found `+`"]
    );
    // UNIT-14: the analyser reports application.statement at the let.
    let local = accepted(Entry::SourceFile, "application a\nlet limit = 3\n");
    assert!(local.contains("StoreStmt[LocalDecl["), "{local}");
    assert!(!rejected(Entry::SourceFile, "application a\n1 + 2\n").is_empty());
    // TST-1: a test context holds none.
    assert_eq!(
        rejected(
            Entry::SourceFile,
            "module a\ntest {\n    inject global_state\n}\n"
        ),
        ["TST-1 3:5: a test context holds functions, structs, enums and named tests"]
    );
}

// ---- TST-17 ----

#[test]
fn an_integration_test_is_a_test_that_may_write_run() {
    // TST-17: "An integration test, `integration_test name { ... }`, is
    // a named test that may run in real time: beside `eval` it writes
    // `run call`".
    assert_eq!(
        accepted(
            Entry::Declarations,
            "integration_test live {\n    let seen = run{length: limit} beat()\n}"
        ),
        "TestDecl[\"integration_test\" \"live\" Block[\"{\" LocalDecl[\"let\" \"seen\" \"=\" \
         RunExpr[\"run\" OperatorConfig[\"{\" ConfigArg[\"length\" \":\" \
         NameExpr[\"limit\"]] \"}\"] CallExpr[NameExpr[\"beat\"] ArgList[\"(\" \")\"]]]] \
         \"}\"]]"
    );
    // LEX-10: `run` is a hard reserved word, and the form is read
    // wherever an operand is due: in a test that is no integration
    // test, where the analyser rejects it (`run.position`), and in a
    // function.
    let plain = accepted(
        Entry::Declarations,
        "test plain {\n    let seen = run beat()\n}",
    );
    assert!(plain.contains("RunExpr[\"run\""), "{plain}");
    // The form reaches into what the block holds.
    let inner = accepted(
        Entry::Declarations,
        "integration_test live {\n    if ready { assert ticks(run beat()) > 0 }\n}",
    );
    assert!(inner.contains("RunExpr[\"run\""), "{inner}");
    let function = accepted(Entry::Declarations, "fn f() -> i64 => run beat()");
    assert!(function.contains("RunExpr[\"run\""), "{function}");
    // `run` is no name.
    assert_eq!(
        rejected(Entry::Declarations, "test plain {\n    let seen = run\n}"),
        ["- 2:19: expected a call, found end of line"]
    );
    // LEX-10: `integration_test` is a name anywhere else.
    let named = accepted(Entry::Declarations, "fn integration_test() {}");
    assert!(
        named.contains("FnDecl[\"fn\" \"integration_test\""),
        "{named}"
    );
    // RUN-6: its configuration is in braces, and no argument of a call.
    assert_eq!(
        rejected(
            Entry::Declarations,
            "integration_test live {\n    let seen = run(entry: beat())\n}"
        )
        .len(),
        1
    );
}

#[test]
fn an_integration_test_takes_a_timeout_on_the_line_before_it() {
    // TST-17: "It is time-bound: it runs within a time limit by the host
    // clock, the duration `@timeout(5s)` gives on the line before it".
    assert_eq!(
        accepted(
            Entry::Declarations,
            "@timeout(5s)\nintegration_test live {\n    assert true\n}"
        ),
        "TestDecl[TimeoutAnnotation[\"@\" \"timeout\" \"(\" \"5s\" \")\"] \
         \"integration_test\" \"live\" Block[\"{\" AssertStmt[\"assert\" \
         Literal[\"true\"]] \"}\"]]"
    );
    // LEX-10: `timeout` "acquires its special meaning only in its
    // defined positions": it is a name anywhere else, and `@` before
    // any other word is the annotation of a function (ERR-10).
    let named = accepted(
        Entry::Declarations,
        "fn timeout(timeout: i64) -> i64 => timeout",
    );
    assert!(named.contains("FnDecl[\"fn\" \"timeout\""), "{named}");
    // LEX-18: "`@` directly followed by a digit or `[` begins a
    // temporal literal": the two uses of `@` are told apart by what
    // follows it.
    let literal = accepted(Entry::Statements, "let at = @2026-09-03T09:30:00Z");
    assert!(!literal.contains("TimeoutAnnotation"), "{literal}");

    // The annotation is an integration test's alone: before a test
    // that is none, and before a function, it is a syntax error.
    for text in [
        "@timeout(5s)\ntest plain {\n    assert true\n}",
        "@timeout(5s)\nfn f() {}",
        // On the line before the test, and not on its line.
        "@timeout(5s) integration_test live {\n    assert true\n}",
        // "The annotation's literal is a duration".
        "@timeout(5)\nintegration_test live {\n    assert true\n}",
        "@timeout(\"5s\")\nintegration_test live {\n    assert true\n}",
        "@timeout(1M)\nintegration_test live {\n    assert true\n}",
        "@timeout()\nintegration_test live {\n    assert true\n}",
        "@timeout\nintegration_test live {\n    assert true\n}",
    ] {
        // Each is the parser's `syntax.expected_token`: it says what
        // it expected there.
        let findings = rejected(Entry::Declarations, text);
        assert!(
            findings.iter().all(|finding| finding.contains("expected ")),
            "`{text}`: {findings:?}"
        );
    }
}

// ---- UNIT-1 ----

#[test]
fn a_file_opens_with_one_module_line() {
    // UNIT-1: "A file names one module and optionally one part".
    assert_eq!(
        accepted(Entry::SourceFile, "module pricing.curves part bootstrap\n"),
        "ModuleDecl[\"module\" ModulePath[\"pricing\" \".\" \"curves\"] \"part\" \"bootstrap\"]"
    );
    assert_eq!(
        accepted(
            Entry::SourceFile,
            "\n# a comment first\nmodule a\n\nfn f() {}\n"
        ),
        "ModuleDecl[\"module\" ModulePath[\"a\"]] FnDecl[\"fn\" \"f\" ParamList[\"(\" \")\"] Block[\"{\" \"}\"]]"
    );
    assert_eq!(
        rejected(Entry::SourceFile, "fn f() {}"),
        ["UNIT-1 1:1: expected `module` or `application`, found `fn`"]
    );
    assert_eq!(
        rejected(Entry::SourceFile, ""),
        ["UNIT-1 1:1: expected `module` or `application`, found end of file"]
    );
    assert_eq!(
        rejected(Entry::SourceFile, "module a\nmodule b"),
        ["UNIT-1 2:1: a file has one `module` line, and it comes first"]
    );
    assert_eq!(
        rejected(Entry::SourceFile, "module a fn f() {}"),
        ["LEX-5 1:10: expected a line break, found `fn`"]
    );
}

// ---- UNIT-13 ----

#[test]
fn a_constant_is_a_name_a_type_and_an_expression() {
    // UNIT-13: "A constant, `const name: T = expression`, names one
    // ordinary value of the type T."
    assert_eq!(
        accepted(Entry::SourceFile, "module a\nconst scale: i64 = 2\n"),
        concat!(
            "ModuleDecl[\"module\" ModulePath[\"a\"]] ",
            "ConstantDecl[\"const\" \"scale\" \":\" ScalarType[\"i64\"] \"=\" Literal[\"2\"]]"
        )
    );
    // UNIT-3: it is exported as a function is. Its expression is any
    // expression, and may run over lines as any does (LEX-5).
    assert_eq!(
        accepted(
            Entry::SourceFile,
            "module a\nexport const first: list<i64> = [1,\n    scale + 1]\n"
        ),
        concat!(
            "ModuleDecl[\"module\" ModulePath[\"a\"]] ",
            "ConstantDecl[\"export\" \"const\" \"first\" \":\" ",
            "ListType[\"list\" \"<\" ScalarType[\"i64\"] \">\"] \"=\" ",
            "SequenceExpr[\"[\" Literal[\"1\"] \",\" ",
            "BinaryExpr[NameExpr[\"scale\"] \"+\" Literal[\"1\"]] \"]\"]]"
        )
    );
    // `const` before `fn` is still a function's modifier, and `const`
    // is a name where no declaration starts (LEX-9).
    assert_eq!(
        accepted(
            Entry::SourceFile,
            "module a\nconst fn const() -> i64 => 1\n"
        ),
        concat!(
            "ModuleDecl[\"module\" ModulePath[\"a\"]] ",
            "FnDecl[\"const\" \"fn\" \"const\" ParamList[\"(\" \")\"] ",
            "ReturnType[\"->\" ScalarType[\"i64\"]] ArrowBody[\"=>\" Literal[\"1\"]]]"
        )
    );
    // The type and the value are both written.
    assert_eq!(
        rejected(Entry::SourceFile, "module a\nconst scale = 2\n"),
        ["UNIT-13 2:13: expected `:`, found `=`"]
    );
    assert_eq!(
        rejected(Entry::SourceFile, "module a\nconst scale: i64\nfn f() {}\n"),
        ["UNIT-13 2:17: expected `=`, found end of line"]
    );
    // TST-1: a test context holds no constant.
    assert_eq!(
        rejected(
            Entry::SourceFile,
            "module a\ntest {\n    const scale: i64 = 2\n}\n"
        ),
        ["TST-1 3:5: a test context holds functions, structs, enums and named tests"]
    );
}

// ---- TYPE-14, TYPE-15 ----

#[test]
fn a_question_mark_after_a_type_makes_it_nullable() {
    // TYPE-14: "`T?` denotes an ordinary value that is either a T or
    // null".
    assert_eq!(
        statements("var a: f64?"),
        "LocalDecl[\"var\" \"a\" \":\" NullableType[ScalarType[\"f64\"] \"?\"]]"
    );
    assert_eq!(
        declarations("const fn probe(value: f64? = 2.0) -> f64? => value"),
        "FnDecl[\"const\" \"fn\" \"probe\" ParamList[\"(\" \
         Param[\"value\" \":\" NullableType[ScalarType[\"f64\"] \"?\"] \"=\" Literal[\"2.0\"]] \")\"] \
         ReturnType[\"->\" NullableType[ScalarType[\"f64\"] \"?\"]] ArrowBody[\"=>\" NameExpr[\"value\"]]]"
    );
}

#[test]
fn the_nullable_suffix_covers_the_whole_type_before_it() {
    // TYPE-15: "The suffix applies to the complete preceding type:
    // `list<f64?>` has nullable elements; `list<f64>?` is a nullable list
    // value".
    assert_eq!(
        statements("var a: list<f64?>"),
        "LocalDecl[\"var\" \"a\" \":\" ListType[\"list\" \"<\" NullableType[ScalarType[\"f64\"] \"?\"] \">\"]]"
    );
    assert_eq!(
        statements("var b: list<f64>?"),
        "LocalDecl[\"var\" \"b\" \":\" NullableType[ListType[\"list\" \"<\" ScalarType[\"f64\"] \">\"] \"?\"]]"
    );
    assert_eq!(
        statements("var c: m::Box<i64>?"),
        "LocalDecl[\"var\" \"c\" \":\" NullableType[NamedType[QualifiedName[\"m\" \"::\" \"Box\"] \
         GenericArgs[\"<\" ScalarType[\"i64\"] \">\"]] \"?\"]]"
    );
}

/// ERR-5 and TYPE-15: a place takes the form of the result. The
/// question mark remains a type suffix.
#[test]
fn postfix_question_mark_is_rejected_in_an_expression() {
    for source in ["let c = f(x)?", "let d: f64? = (a /{zero: .error} b)?"] {
        assert!(
            rejected(Entry::Statements, source)
                .iter()
                .any(|finding| { finding.contains("found `?`") })
        );
    }
}

#[test]
fn the_result_forms_are_calls() {
    // ERR-13: "`ok`, `err`, `is_ok`, `is_err`, and `capture` are
    // contextual names (LEX-10): as the callee of a call each is the
    // form this chapter defines".
    assert_eq!(
        statements("return ok(v)"),
        "ReturnStmt[\"return\" CallExpr[NameExpr[\"ok\"] ArgList[\"(\" Arg[NameExpr[\"v\"]] \")\"]]]"
    );
    for text in [
        "return err(error(message: \"negative\", code: \"price.negative\"))",
        "if is_err(outcome) { return 0 }",
        "if is_ok(outcome) { return outcome.value }",
        "let seen = capture(required, value)",
        "let named = capture(required, value: price)",
    ] {
        let outline = statements(text);
        assert!(outline.contains("CallExpr[NameExpr["), "{text}: {outline}");
    }
}

#[test]
fn a_native_type_may_declare_properties() {
    // NATIVE-6: "A native type may declare read-only properties, each a
    // name and an ordinary value type, written as a struct's typed
    // fields are."
    assert_eq!(
        declarations("export native type Alarm"),
        "NativeTypeDecl[\"export\" \"native\" \"type\" \"Alarm\"]"
    );
    assert_eq!(
        declarations("native type Clock {\n    evaluation_time: datetime\n    now: datetime\n}"),
        "NativeTypeDecl[\"native\" \"type\" \"Clock\" \"{\" \
         NativeProperty[\"evaluation_time\" \":\" ScalarType[\"datetime\"]] \
         NativeProperty[\"now\" \":\" ScalarType[\"datetime\"]] \"}\"]"
    );
    // LEX-9: a reserved word names a member.
    assert_eq!(
        declarations("native type Span { time: duration? }"),
        "NativeTypeDecl[\"native\" \"type\" \"Span\" \"{\" \
         NativeProperty[\"time\" \":\" NullableType[ScalarType[\"duration\"] \"?\"]] \"}\"]"
    );
}

#[test]
fn endpoint_is_a_type_of_one_argument() {
    // TYPE-12: "`endpoint<T>` is the endpoint of a temporal value of T".
    // The type grammar: `endpoint_type = "endpoint", "<", type, ">"`.
    assert_eq!(
        declarations("native const fn valid<T>(input: endpoint<T>) -> bool"),
        "NativeFnDecl[\"native\" \"const\" \"fn\" \"valid\" \
         GenericParams[\"<\" GenericParam[\"T\"] \">\"] \
         ParamList[\"(\" Param[\"input\" \":\" EndpointType[\"endpoint\" \"<\" \
         NamedType[\"T\"] \">\"]] \")\"] ReturnType[\"->\" ScalarType[\"bool\"]]]"
    );
}

// ---- EXPR-1, EXPR-11 ----

#[test]
fn operators_bind_by_tier() {
    // EXPR-1: lowest `||`, then `&&`, equality, comparison, additive,
    // multiplicative, unary, postfix.
    assert_eq!(
        statements("a || b && c == d < e + f * -g"),
        "ExprStmt[BinaryExpr[NameExpr[\"a\"] \"||\" BinaryExpr[NameExpr[\"b\"] \"&&\" \
         BinaryExpr[NameExpr[\"c\"] \"==\" BinaryExpr[NameExpr[\"d\"] \"<\" \
         BinaryExpr[NameExpr[\"e\"] \"+\" BinaryExpr[NameExpr[\"f\"] \"*\" \
         UnaryExpr[\"-\" NameExpr[\"g\"]]]]]]]]]"
    );
    // Postfix binds tighter than a prefix operator.
    assert_eq!(
        statements("-a.b(c)[0]"),
        "ExprStmt[UnaryExpr[\"-\" IndexExpr[CallExpr[MemberExpr[NameExpr[\"a\"] \".\" \"b\"] \
         ArgList[\"(\" Arg[NameExpr[\"c\"]] \")\"]] \"[\" Literal[\"0\"] \"]\"]]]"
    );
}

#[test]
fn binary_operators_group_to_the_left_and_prefix_ones_to_the_right() {
    // EXPR-1: binary operators are left-associative, unary ones
    // right-associative.
    assert_eq!(
        statements("a - b - c"),
        "ExprStmt[BinaryExpr[BinaryExpr[NameExpr[\"a\"] \"-\" NameExpr[\"b\"]] \"-\" NameExpr[\"c\"]]]"
    );
    assert_eq!(
        statements("a // b % c"),
        "ExprStmt[BinaryExpr[BinaryExpr[NameExpr[\"a\"] \"//\" NameExpr[\"b\"]] \"%\" NameExpr[\"c\"]]]"
    );
    assert_eq!(
        statements("!-a"),
        "ExprStmt[UnaryExpr[\"!\" UnaryExpr[\"-\" NameExpr[\"a\"]]]]"
    );
}

#[test]
fn parentheses_group_and_a_tuple_has_a_comma() {
    // EXPR-1: "a tuple has a comma".
    assert_eq!(
        statements("(a + b) * c"),
        "ExprStmt[BinaryExpr[ParenExpr[\"(\" BinaryExpr[NameExpr[\"a\"] \"+\" NameExpr[\"b\"]] \")\"] \
         \"*\" NameExpr[\"c\"]]]"
    );
    assert_eq!(
        statements("(a)"),
        "ExprStmt[ParenExpr[\"(\" NameExpr[\"a\"] \")\"]]"
    );
    assert_eq!(
        statements("(a,)"),
        "ExprStmt[TupleExpr[\"(\" NameExpr[\"a\"] \",\" \")\"]]"
    );
    assert_eq!(
        statements("(a, b)"),
        "ExprStmt[TupleExpr[\"(\" NameExpr[\"a\"] \",\" NameExpr[\"b\"] \")\"]]"
    );
    // EXPR-8: `()` is the empty tuple.
    assert_eq!(statements("()"), "ExprStmt[TupleExpr[\"(\" \")\"]]");
}

#[test]
fn the_full_comparison_sits_with_the_comparisons() {
    // EXPR-11: `<=>` at the comparison tier: tighter than equality,
    // looser than addition.
    assert_eq!(
        statements("a == b <=> c + 1"),
        "ExprStmt[BinaryExpr[NameExpr[\"a\"] \"==\" BinaryExpr[NameExpr[\"b\"] \"<=>\" \
         BinaryExpr[NameExpr[\"c\"] \"+\" Literal[\"1\"]]]]]"
    );
    assert_eq!(
        statements("1.0 <=> 2.0"),
        "ExprStmt[BinaryExpr[Literal[\"1.0\"] \"<=>\" Literal[\"2.0\"]]]"
    );
}

// ---- EXPR-34 ----

#[test]
fn a_test_for_a_struct_sits_with_the_comparisons_and_takes_a_type() {
    // EXPR-34.7: the cast binds before equality and takes a type.
    assert_eq!(
        statements("a as Round == b"),
        "ExprStmt[BinaryExpr[IsExpr[NameExpr[\"a\"] \"as\" NamedType[\"Round\"]] \"==\" \
         NameExpr[\"b\"]]]"
    );
    // EXPR-34: "It stands at the tier of a comparison (EXPR-1). S is a type
    // written with its generic arguments".
    assert_eq!(
        statements("a is Round && b"),
        "ExprStmt[BinaryExpr[IsExpr[NameExpr[\"a\"] \"is\" NamedType[\"Round\"]] \"&&\" \
         NameExpr[\"b\"]]]"
    );
    assert_eq!(
        statements("a + 1 is Round == c"),
        "ExprStmt[BinaryExpr[IsExpr[BinaryExpr[NameExpr[\"a\"] \"+\" Literal[\"1\"]] \"is\" \
         NamedType[\"Round\"]] \"==\" NameExpr[\"c\"]]]"
    );
    assert_eq!(
        statements("a[0].b is m::Base<i64, 2>?"),
        "ExprStmt[IsExpr[MemberExpr[IndexExpr[NameExpr[\"a\"] \"[\" Literal[\"0\"] \"]\"] \".\" \"b\"] \
         \"is\" NullableType[NamedType[QualifiedName[\"m\" \"::\" \"Base\"] GenericArgs[\"<\" \
         ScalarType[\"i64\"] \",\" Literal[\"2\"] \">\"]] \"?\"]]]"
    );
    // A type stands on the left too: a struct with its arguments, and a
    // pack's member.
    assert_eq!(
        statements("Base<i64> is Shape"),
        "ExprStmt[IsExpr[FunctionReference[\"Base\" GenericArgs[\"<\" ScalarType[\"i64\"] \">\"]] \
         \"is\" NamedType[\"Shape\"]]]"
    );
    assert_eq!(
        statements("Ps[k] is Ps[j]"),
        "ExprStmt[IsExpr[IndexExpr[NameExpr[\"Ps\"] \"[\" NameExpr[\"k\"] \"]\"] \"is\" \
         PackMemberType[\"Ps\" \"[\" \"j\" \"]\"]]]"
    );
    // The braces that follow open a body, and `is` first on its line goes
    // on with the line before (LEX-5): it begins no statement.
    assert!(statements("if a is Round { b }").contains("NamedType[\"Round\"]] Block["));
    assert!(statements("a\nis Round").starts_with("ExprStmt[IsExpr["));
    // Another comparison may follow the type, and arithmetic a test in
    // parentheses.
    assert!(statements("a is Round <= b").starts_with("ExprStmt[BinaryExpr[IsExpr["));
    assert!(statements("(a is Round) + 1").starts_with("ExprStmt[BinaryExpr[ParenExpr["));
}

#[test]
fn a_test_for_a_struct_takes_no_option_no_negated_form_and_no_value() {
    for text in [
        "a is {exact: true} Round",
        "a is !Round",
        "a is 1",
        "a is",
        "a !is Round",
        // The grammar of a comparison has no arithmetic after the type.
        "a is Round + 1",
        "a == b is Round * 2",
        "a && b is Round - 1",
    ] {
        let run = run(Entry::Statements, text);
        assert!(
            run.report.contains("syntax.expected_token"),
            "{text}: {}",
            run.report
        );
    }
}

// ---- EXPR-9 ----

#[test]
fn operand_braces_preserve_blocks_and_identify_collections_by_their_delimiter() {
    for (source, form) in [
        ("let x = {}", "Block["),
        ("let x = {a}", "Block["),
        ("let x = {a,}", "SetExpr["),
        ("let x = {,}", "SetExpr["),
        ("let x = {:}", "KeyedExpr["),
        ("let x = {f(a: 1): 2}", "KeyedExpr["),
        ("let x = {if: 1}", "KeyedExpr["),
    ] {
        assert!(statements(source).contains(form), "{source}");
    }
    let errors = rejected(Entry::Statements, "let x = {a: 1, b}");
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("EXPR-9") && errors[0].contains("not both"));
}

#[test]
fn a_sequence_holds_values_or_pairs() {
    // EXPR-9: "`[a]` has one value entry; `[a: b]` has one pair entry...
    // Empty brackets have no entries."
    assert_eq!(statements("[]"), "ExprStmt[SequenceExpr[\"[\" \"]\"]]");
    assert_eq!(
        statements("[a]"),
        "ExprStmt[SequenceExpr[\"[\" NameExpr[\"a\"] \"]\"]]"
    );
    assert_eq!(
        statements("[a: b, c: d]"),
        "ExprStmt[SequenceExpr[\"[\" SequencePair[NameExpr[\"a\"] \":\" NameExpr[\"b\"]] \",\" \
         SequencePair[NameExpr[\"c\"] \":\" NameExpr[\"d\"]] \"]\"]]"
    );
    assert_eq!(
        statements("[1s: 7]"),
        "ExprStmt[SequenceExpr[\"[\" SequencePair[Literal[\"1s\"] \":\" Literal[\"7\"]] \"]\"]]"
    );
    // `_` leaves an entry out.
    assert_eq!(
        statements("[1.0, _, 3.0,]"),
        "ExprStmt[SequenceExpr[\"[\" Literal[\"1.0\"] \",\" Hole[\"_\"] \",\" Literal[\"3.0\"] \",\" \"]\"]]"
    );
}

#[test]
fn a_sequence_that_mixes_values_and_pairs_is_rejected() {
    // EXPR-9: "Entries are either all values or all colon-separated
    // pairs; mixing these forms is a source error."
    assert_eq!(
        rejected(Entry::Statements, "[a, b: c]"),
        ["EXPR-9 1:5: a sequence holds values or pairs, not both"]
    );
    assert_eq!(
        rejected(Entry::Statements, "[a: b, c, d]"),
        ["EXPR-9 1:8: a sequence holds values or pairs, not both"]
    );
}

// ---- EXPR-17 ----

#[test]
fn a_loop_form_takes_an_iteration_pattern() {
    // EXPR-17: "`loop_entries = "for", iteration_pattern, "in", iterable,
    // ":", expression`": one name, or two (CTRL-12).
    assert_eq!(
        statements("[for x in xs: x]"),
        "ExprStmt[ListComprehension[\"[\" \"for\" \"x\" \"in\" NameExpr[\"xs\"] \":\" NameExpr[\"x\"] \"]\"]]"
    );
    assert_eq!(
        statements("[for key, price in prices: price]"),
        "ExprStmt[ListComprehension[\"[\" \"for\" \"key\" \",\" \"price\" \"in\" \
         NameExpr[\"prices\"] \":\" NameExpr[\"price\"] \"]\"]]"
    );
    // A third name, or a missing second one, is a syntax error.
    assert!(
        !run(Entry::Statements, "[for a, b, c in xs: a]")
            .findings
            .is_empty()
    );
    assert!(
        !run(Entry::Statements, "[for a, in xs: a]")
            .findings
            .is_empty()
    );
}

// ---- EXPR-10 ----

#[test]
fn named_braces_after_an_operator_are_its_configuration() {
    // EXPR-10: "A symbol operator may carry named configuration
    // immediately after its token: `a /{zero: .ieee} b`... A named-entry
    // brace in this position is configuration, not the right operand's
    // block."
    assert_eq!(
        statements("a /{zero: .ieee} b"),
        "ExprStmt[BinaryExpr[NameExpr[\"a\"] \"/\" \
         OperatorConfig[\"{\" ConfigArg[\"zero\" \":\" ImpliedMember[\".\" \"ieee\"]] \"}\"] NameExpr[\"b\"]]]"
    );
    assert_eq!(
        statements("a =={abs: 1e-9, rel: 1e-6,} b"),
        "ExprStmt[BinaryExpr[NameExpr[\"a\"] \"==\" OperatorConfig[\"{\" \
         ConfigArg[\"abs\" \":\" Literal[\"1e-9\"]] \",\" ConfigArg[\"rel\" \":\" Literal[\"1e-6\"]] \",\" \"}\"] \
         NameExpr[\"b\"]]]"
    );
    assert_eq!(
        statements("-{wrap: true} a"),
        "ExprStmt[UnaryExpr[\"-\" OperatorConfig[\"{\" ConfigArg[\"wrap\" \":\" Literal[\"true\"]] \"}\"] \
         NameExpr[\"a\"]]]"
    );
    // A brace that holds statements is the operand.
    assert_eq!(
        statements("a / { b }"),
        "ExprStmt[BinaryExpr[NameExpr[\"a\"] \"/\" Block[\"{\" ExprStmt[NameExpr[\"b\"]] \"}\"]]]"
    );
    assert_eq!(
        statements("a / {}"),
        "ExprStmt[BinaryExpr[NameExpr[\"a\"] \"/\" Block[\"{\" \"}\"]]]"
    );
}

#[test]
fn a_configuration_goes_where_its_operator_goes() {
    // LEX-5 with EXPR-10: an operator that needs its operand is
    // incomplete, with or without its configuration.
    for (text, plain) in [
        ("a /\n    {zero: .ieee} b", "a /{zero: .ieee} b"),
        ("a /{zero: .ieee}\n    b", "a /{zero: .ieee} b"),
        ("a\n    /{zero: .ieee} b", "a /{zero: .ieee} b"),
        ("let x = !\n    {mode: 1} true", "let x = !{mode: 1} true"),
        ("let x = !{mode: 1}\n    true", "let x = !{mode: 1} true"),
    ] {
        same_tree(Entry::Statements, text, plain);
    }
    assert_eq!(
        rejected(Entry::Statements, "let x = !{mode: 1}\n\ntrue")[0],
        "- 1:19: expected an expression, found end of line"
    );
}

#[test]
fn an_empty_operator_configuration_is_rejected() {
    // EXPR-10: "Reject empty configuration".
    assert_eq!(
        rejected(Entry::Statements, "a /{} b"),
        ["EXPR-10 1:4: an operator configuration has at least one entry"]
    );
}

#[test]
fn a_configuration_entry_takes_an_explicit_generic_function_reference() {
    // FN-17 admits a generic function reference as a function argument,
    // and EXPR-10 gives a braced entry the same binding as a named one.
    assert_eq!(
        statements("route{action: same<i64>}(13)"),
        "ExprStmt[CallExpr[NameExpr[\"route\"] OperatorConfig[\"{\" \
         ConfigArg[\"action\" \":\" FunctionReference[\"same\" GenericArgs[\"<\" ScalarType[\"i64\"] \">\"]]] \
         \"}\"] ArgList[\"(\" Arg[Literal[\"13\"]] \")\"]]]"
    );
    // The same reference as a named argument of the call's parentheses.
    assert_eq!(
        statements("route(13, action: same<i64>)"),
        "ExprStmt[CallExpr[NameExpr[\"route\"] ArgList[\"(\" Arg[Literal[\"13\"]] \",\" \
         Arg[\"action\" \":\" FunctionReference[\"same\" GenericArgs[\"<\" ScalarType[\"i64\"] \">\"]]] \")\"]]]"
    );
    // A call after the generic arguments is still a constructor.
    assert_eq!(
        statements("route{action: same<i64>(13)}(7)"),
        "ExprStmt[CallExpr[NameExpr[\"route\"] OperatorConfig[\"{\" ConfigArg[\"action\" \":\" \
         TypedConstructor[\"same\" GenericArgs[\"<\" ScalarType[\"i64\"] \">\"] \
         ArgList[\"(\" Arg[Literal[\"13\"]] \")\"]]] \"}\"] ArgList[\"(\" Arg[Literal[\"7\"]] \")\"]]]"
    );
}

// ---- FN-8 ----

#[test]
fn a_pack_parameter_has_a_positional_and_a_named_form() {
    // FN-8: "Positional packs may be homogeneous or use a declared type
    // pack; named packs retain source names."
    assert_eq!(
        declarations("fn f(first: i64, rest: ...i64, named: ...{str}) {}"),
        "FnDecl[\"fn\" \"f\" ParamList[\"(\" Param[\"first\" \":\" ScalarType[\"i64\"]] \",\" \
         Param[\"rest\" \":\" \"...\" ScalarType[\"i64\"]] \",\" \
         Param[\"named\" \":\" \"...\" PackType[\"{\" ScalarType[\"str\"] \"}\"]] \")\"] Block[\"{\" \"}\"]]"
    );
    assert_eq!(
        declarations("fn f<...Ts>(items: ...Ts) {}"),
        "FnDecl[\"fn\" \"f\" GenericParams[\"<\" GenericParam[\"...\" \"Ts\"] \">\"] \
         ParamList[\"(\" Param[\"items\" \":\" \"...\" NamedType[\"Ts\"]] \")\"] Block[\"{\" \"}\"]]"
    );
    // "Packs have no defaults, cannot be const, and follow all fixed
    // parameters" is the analyser's part of the rule: the forms parse.
    let outcome = run(
        Entry::Declarations,
        "fn f(const rest: ...i64 = 1, last: i64) {}",
    );
    assert_eq!(outcome.findings, []);
}

#[test]
fn a_pack_declared_for_a_function_keeps_the_function_and_exclusions() {
    // FN-8: the pack is declared for a function parameter. Each exclusion
    // names one generic value parameter, whether its value is a name or set.
    for (inside, ending) in [
        ("", ""),
        (" without key", r#" "without" "key""#),
        (" without key, index", r#" "without" "key" "," "index""#),
        (" without given", r#" "without" "given""#),
    ] {
        let tree = declarations(&format!(
            "operator pass<R, ...Ps, ...As>(f: fn(...{{Ps}}) -> R, args: ...{{As for f{inside}}}) -> R"
        ));
        assert!(
            tree.contains(&format!(
                r#"PackType["{{" NamedType["As"] PackFor["for" "f"{ending}] "}}"]"#
            )),
            "{tree}"
        );
    }
}

#[test]
fn a_pack_for_clause_needs_a_function_and_any_written_exclusion_names() {
    // FN-8: both the function and the exclusions are identifiers.
    for inside in ["As for", "As for f without", "As for f without key,"] {
        rejected(
            Entry::Declarations,
            &format!("operator pass<...As>(f: fn(), args: ...{{{inside}}})"),
        );
    }
}

// ---- GEN-17 ----

#[test]
fn a_function_type_reads_packs_after_fixed_parameters() {
    // FN-17 and GEN-17: a function type reads a pack as one input. The
    // named form can follow a fixed named input.
    let tree =
        declarations("operator pass<R, ...Ps>(f: const fn(scale: f64, ...{Ps}{1:*}) -> R) -> R");
    assert!(
        tree.contains(
            r#"FunctionType["const" "fn" ParamList["(" FunctionTypeParam["scale" ":" ScalarType["f64"]] "," FunctionTypeParam["..." PackType["{" NamedType["Ps"] "}"] Cardinality["{" "1" ":" "*" "}"]] ")"] ReturnType["->" NamedType["R"]]]"#
        ),
        "{tree}"
    );
    let positional = declarations("fn run_it(f: fn(i64, ...f64)) {}");
    assert!(
        positional.contains(r#"FunctionTypeParam["..." ScalarType["f64"]]"#),
        "{positional}"
    );
}

#[test]
fn a_pack_member_can_be_nested_in_a_type() {
    // GEN-17 and pack_member: Ps[arg] is itself a type. TYPE-15: the
    // question mark covers the entire member.
    let tree = declarations("fn read<...Ps>(f: fn(...{Ps}), x: Ps[arg]?) -> dict<i64, Ps[arg]> {}");
    let member = r#"PackMemberType["Ps" "[" "arg" "]"]"#;
    for expected in [
        format!(r#"NullableType[{member} "?"]"#),
        format!(r#"DictType["dict" "<" ScalarType["i64"] "," {member} ">"]"#),
    ] {
        assert!(tree.contains(&expected), "{tree}");
    }
    rejected(Entry::Declarations, "fn read(x: Ps[1]) {}");
    assert!(rejected(Entry::Declarations, "fn read(x: Ps [arg]) {}")[0].starts_with("LEX-27 "));
}

#[test]
fn a_constraint_walks_pack_keys_and_compares_member_types() {
    // GEN-17 and GEN-3: the key iterator is a call and either operand of
    // a relation can read a type under the key.
    let tree = declarations(
        "operator check<K, ...Ps, ...As>(f: fn(...{Ps}), args: ...{As for f})
         requires each arg in arg_keys(As) {
             As[arg] == dict<K, Ps[arg]> || dict<K, As[arg]> == Ps[arg]
             || As[arg] in {Ps[arg], dict<K, Ps[arg]>} || arg in arg_keys(Ps)
         }",
    );
    assert!(
        tree.contains(
            r#"ConstraintEach["each" "arg" "in" CallExpr[NameExpr["arg_keys"] ArgList["(" Arg[NameExpr["As"]] ")"]]"#
        ),
        "{tree}"
    );
    assert_eq!(tree.matches("ConstraintRelation[").count(), 4, "{tree}");
    assert_eq!(tree.matches("PackMemberType[").count(), 3, "{tree}");
    assert_eq!(tree.matches("IndexExpr[").count(), 4, "{tree}");
}

#[test]
fn a_bare_index_in_a_type_or_value_position_keeps_its_index_tree() {
    // GEN-3 and GEN-17: a bare Name[Name] could be a type member or
    // an index expression. The binding decides. EXPR-7: in an expression
    // position the same text remains ordinary indexing.
    let index = r#"IndexExpr[NameExpr["table"] "[" NameExpr["key"] "]"]"#;
    let tree = declarations("fn count(x: Sized<table[key]>) requires table[key] == 1 {}");
    assert!(
        tree.contains(&format!(r#"GenericArgs["<" {index} ">"]"#)),
        "{tree}"
    );
    assert!(
        tree.contains(&format!(r#"ConstraintRelation[{index} "==" Literal["1"]]"#)),
        "{tree}"
    );
    assert_eq!(
        statements("let x = table[key]"),
        format!(r#"LocalDecl["let" "x" "=" {index}]"#)
    );
}

// ---- FN-10 ----

#[test]
fn an_arrow_body_runs_to_its_enclosing_delimiter_or_line_end() {
    // FN-10: "An arrow body consumes the complete expression up to its
    // enclosing delimiter or significant newline. A comma at the
    // surrounding argument/list level ends the body; a comma in a nested
    // expression does not."
    assert_eq!(
        statements("apply(fn(x) => x + 1, 7)"),
        "ExprStmt[CallExpr[NameExpr[\"apply\"] ArgList[\"(\" Arg[FnExpr[\"fn\" \
         ParamList[\"(\" LambdaParam[\"x\"] \")\"] ArrowBody[\"=>\" BinaryExpr[NameExpr[\"x\"] \"+\" Literal[\"1\"]]]]] \
         \",\" Arg[Literal[\"7\"]] \")\"]]]"
    );
    assert_eq!(
        statements("f(fn(x) => (x, 1), 2)"),
        "ExprStmt[CallExpr[NameExpr[\"f\"] ArgList[\"(\" Arg[FnExpr[\"fn\" \
         ParamList[\"(\" LambdaParam[\"x\"] \")\"] ArrowBody[\"=>\" \
         TupleExpr[\"(\" NameExpr[\"x\"] \",\" Literal[\"1\"] \")\"]]]] \",\" Arg[Literal[\"2\"]] \")\"]]]"
    );
    assert_eq!(
        statements("let f = fn(x) => x + 1\ng()"),
        "LocalDecl[\"let\" \"f\" \"=\" FnExpr[\"fn\" ParamList[\"(\" LambdaParam[\"x\"] \")\"] \
         ArrowBody[\"=>\" BinaryExpr[NameExpr[\"x\"] \"+\" Literal[\"1\"]]]]] \
         ExprStmt[CallExpr[NameExpr[\"g\"] ArgList[\"(\" \")\"]]]"
    );
    // "Operators and calls within that expression belong to the body."
    assert_eq!(
        statements("fn(x) => x(7)"),
        "ExprStmt[FnExpr[\"fn\" ParamList[\"(\" LambdaParam[\"x\"] \")\"] ArrowBody[\"=>\" \
         CallExpr[NameExpr[\"x\"] ArgList[\"(\" Arg[Literal[\"7\"]] \")\"]]]]]"
    );
}

#[test]
fn an_anonymous_function_is_parenthesized_before_it_is_used() {
    // FN-10: "Parenthesize an anonymous function before calling it or
    // applying an operation to the function itself."
    assert_eq!(
        statements("(fn(x) => x + 1)(7)"),
        "ExprStmt[CallExpr[ParenExpr[\"(\" FnExpr[\"fn\" ParamList[\"(\" LambdaParam[\"x\"] \")\"] \
         ArrowBody[\"=>\" BinaryExpr[NameExpr[\"x\"] \"+\" Literal[\"1\"]]]] \")\"] \
         ArgList[\"(\" Arg[Literal[\"7\"]] \")\"]]]"
    );
    let message = "an anonymous function is parenthesized before it is called or operated on";
    // Called, or the left operand: reported at what is applied.
    assert_eq!(
        rejected(Entry::Statements, "fn(x) { return x }(7)"),
        [format!("FN-10 1:19: {message}")]
    );
    assert_eq!(
        rejected(Entry::Statements, "let f = fn(x) { return x } + 1"),
        [format!("FN-10 1:28: {message}")]
    );
    // The right operand, or a prefix operator's: reported at the function.
    assert_eq!(
        rejected(Entry::Statements, "let x = 1 + fn() { return 2 }"),
        [format!("FN-10 1:13: {message}")]
    );
    assert_eq!(
        rejected(Entry::Statements, "let x = 1 + fn(y) => y"),
        [format!("FN-10 1:13: {message}")]
    );
    assert_eq!(
        rejected(Entry::Statements, "let x = !fn() { return true }"),
        [format!("FN-10 1:10: {message}")]
    );
    // Parenthesized, or a whole value, it is accepted.
    for text in [
        "let x = 1 + (fn() { return 2 })",
        "let x = !(fn() { return true })",
        "let f = fn(y) => y",
        "f = fn(y) { return y }",
        "apply(fn(y) => y, with: fn(z) { return z })",
        "return fn(y) => y + 1",
        "[fn(y) => y, fn(z) => z]",
    ] {
        statements(text);
    }
}

// ---- GEN-4 ----

#[test]
fn a_candidate_is_temporal_or_value_and_is_not_exported() {
    // GEN-4: "An `impl fn` is a temporal candidate of the operator it
    // names and an `impl const fn` a value candidate."
    assert_eq!(
        declarations("impl fn doubled(value: f64) -> f64 => value"),
        "FnDecl[\"impl\" \"fn\" \"doubled\" ParamList[\"(\" Param[\"value\" \":\" ScalarType[\"f64\"]] \")\"] \
         ReturnType[\"->\" ScalarType[\"f64\"]] ArrowBody[\"=>\" NameExpr[\"value\"]]]"
    );
    assert_eq!(
        declarations("impl const fn doubled(value: i64) -> i64 => value"),
        "FnDecl[\"impl\" \"const\" \"fn\" \"doubled\" ParamList[\"(\" Param[\"value\" \":\" ScalarType[\"i64\"]] \")\"] \
         ReturnType[\"->\" ScalarType[\"i64\"]] ArrowBody[\"=>\" NameExpr[\"value\"]]]"
    );
    // The grammar has `export` or `impl`, not both (UNIT-3: a candidate
    // "is reached only through" its operator).
    assert_eq!(
        rejected(
            Entry::Declarations,
            "export impl const fn doubled(value: i64) -> i64 => value"
        ),
        ["- 1:8: expected `fn` or `const`, found `impl`"]
    );
}

// ---- GEN-8 ----

#[test]
fn an_underscore_keeps_an_instantiate_parameter_open() {
    // GEN-8: "`_` there retains a generic parameter".
    assert_eq!(
        declarations("instantiate convert<_, f64>, add<i64, 3>,"),
        "InstantiateDecl[\"instantiate\" \
         Instantiation[\"convert\" GenericArgs[\"<\" Hole[\"_\"] \",\" ScalarType[\"f64\"] \">\"]] \",\" \
         Instantiation[\"add\" GenericArgs[\"<\" ScalarType[\"i64\"] \",\" Literal[\"3\"] \">\"]] \",\"]"
    );
    // Only there: generic arguments elsewhere have no `_`.
    assert_eq!(
        rejected(Entry::Statements, "var x: Box<_>"),
        ["- 1:12: expected a type or a value, found `_`"]
    );
}

// ---- GEN-10 ----

#[test]
fn type_expansions_keep_the_pattern_in_each_argument_position() {
    // GEN-10, GEN-29, GEN-30: tuples (including value tuples), named
    // types, calls and FN-17 references all take an expansion.
    let types = declarations(
        "struct Row<...Ts> { cells: tuple<str, ...Ts> }\n\
         const fn f<...Ts>(xs: tuple<...list<Ts>>) -> Pair<...Ts> => make<...Ts>(xs)",
    );
    assert_eq!(types.matches("TypeExpansion[").count(), 4);
    assert!(types.contains(r#"TypeExpansion["..." ListType["list" "<" NamedType["Ts"] ">"]]"#));
    assert!(types.contains(r#"GenericArgs["<" TypeExpansion["..." NamedType["Ts"]] ">"]"#));
    let refs = statements("apply(echo<...Ts>, ops::pick<i64, ...Us>)");
    assert_eq!(refs.matches("FunctionReference[").count(), 2);
    assert_eq!(refs.matches("TypeExpansion[").count(), 2);
}

#[test]
fn an_expansion_requires_a_type_and_a_type_argument_position() {
    // GEN-32: the named parameter pack form fails at the opening brace.
    let outcome = run(Entry::Statements, "let x: tuple<...{Ks}> = ()");
    assert_eq!(outcome.findings[0].code, "syntax.expected_token");
    assert_eq!(outcome.findings[0].at, "1:17");
    // GEN-10, GEN-8: neither a list element nor a materialization
    // argument is a list of type arguments.
    rejected(Entry::Statements, "let x: list<...Ts> = []");
    rejected(Entry::Declarations, "instantiate echo<...Ts>");
}

#[test]
fn a_cardinality_follows_the_pack_it_bounds() {
    // GEN-10: "A cardinality follows the pack it bounds, on a pack
    // parameter or a generic pack parameter: `{n}`, `{n:*}`, and `{n:m}`
    // mean exact, minimum, and inclusive bounded arity."
    assert_eq!(
        declarations("operator first_of<T>(values: ...T{1:*}) -> T"),
        "OperatorDecl[\"operator\" \"first_of\" GenericParams[\"<\" GenericParam[\"T\"] \">\"] \
         ParamList[\"(\" Param[\"values\" \":\" \"...\" NamedType[\"T\"] \
         Cardinality[\"{\" \"1\" \":\" \"*\" \"}\"]] \")\"] ReturnType[\"->\" NamedType[\"T\"]]]"
    );
    assert_eq!(
        declarations("operator pair_of<...Ts{2}>(values: ...Ts) -> str"),
        "OperatorDecl[\"operator\" \"pair_of\" GenericParams[\"<\" GenericParam[\"...\" \"Ts\" \
         Cardinality[\"{\" \"2\" \"}\"]] \">\"] ParamList[\"(\" Param[\"values\" \":\" \"...\" NamedType[\"Ts\"]] \")\"] \
         ReturnType[\"->\" ScalarType[\"str\"]]]"
    );
    // The grammar admits one after the braced pack form as well.
    assert_eq!(
        declarations("operator described(fields: ...{str}{1:4}) -> str"),
        "OperatorDecl[\"operator\" \"described\" ParamList[\"(\" Param[\"fields\" \":\" \"...\" \
         PackType[\"{\" ScalarType[\"str\"] \"}\"] Cardinality[\"{\" \"1\" \":\" \"4\" \"}\"]] \")\"] \
         ReturnType[\"->\" ScalarType[\"str\"]]]"
    );
}

#[test]
fn a_cardinality_stands_nowhere_else_and_holds_integers() {
    // The chapter's rejection: "a cardinality on a parameter that is no
    // pack, as in `value: f64{2}`".
    assert_eq!(
        rejected(Entry::Declarations, "fn f(value: f64{2}) {}"),
        ["- 1:16: expected `,` or `)`, found `{`"]
    );
    // `cardinality = "{", INTEGER_LITERAL, [ ":", ( INTEGER_LITERAL | "*" ) ], "}" ;`
    assert_eq!(
        rejected(Entry::Declarations, "fn f(values: ...f64{}) {}"),
        ["- 1:21: expected an integer, found `}`"]
    );
    assert_eq!(
        rejected(Entry::Declarations, "fn f(values: ...f64{1:}) {}"),
        ["- 1:23: expected an integer or `*`, found `}`"]
    );
    assert_eq!(
        rejected(Entry::Declarations, "fn f(values: ...f64{n}) {}")[0],
        "- 1:21: expected an integer, found `n`"
    );
}

// ---- GEN-14 ----

#[test]
fn angle_brackets_after_a_name_in_a_type_are_generic_arguments() {
    // GEN-14: "In a type position... `<` opens generic arguments rather
    // than a comparison."
    assert_eq!(
        statements("var a: Box<Box<i64>>"),
        "LocalDecl[\"var\" \"a\" \":\" NamedType[\"Box\" GenericArgs[\"<\" \
         NamedType[\"Box\" GenericArgs[\"<\" ScalarType[\"i64\"] \">\"]] \">\"]]]"
    );
}

#[test]
fn a_constructor_that_cannot_be_a_comparison_is_a_constructor() {
    // GEN-14, as far as the parser can take it: when the tokens read only
    // as generic arguments and a call, that is what they are.
    assert_eq!(
        statements("Box<i64>(value: 7)"),
        "ExprStmt[TypedConstructor[\"Box\" GenericArgs[\"<\" ScalarType[\"i64\"] \">\"] \
         ArgList[\"(\" Arg[\"value\" \":\" Literal[\"7\"]] \")\"]]]"
    );
    // A named argument cannot stand in parentheses on its own.
    assert_eq!(
        statements("Box<T>(value: 7)"),
        "ExprStmt[TypedConstructor[\"Box\" GenericArgs[\"<\" NamedType[\"T\"] \">\"] \
         ArgList[\"(\" Arg[\"value\" \":\" Literal[\"7\"]] \")\"]]]"
    );
    assert_eq!(
        statements("m::Box<i64>(1)"),
        "ExprStmt[TypedConstructor[QualifiedName[\"m\" \"::\" \"Box\"] GenericArgs[\"<\" ScalarType[\"i64\"] \">\"] \
         ArgList[\"(\" Arg[Literal[\"1\"]] \")\"]]]"
    );
    // Two comparisons need a comma that separates; a statement has none.
    assert_eq!(
        statements("a<b, c>(d)"),
        "ExprStmt[TypedConstructor[\"a\" GenericArgs[\"<\" NamedType[\"b\"] \",\" NamedType[\"c\"] \">\"] \
         ArgList[\"(\" Arg[NameExpr[\"d\"]] \")\"]]]"
    );
}

#[test]
fn a_comparison_that_cannot_be_a_constructor_is_a_comparison() {
    // GEN-14: with no `>` and `(` to close and call, `<` compares.
    assert_eq!(
        statements("a < b"),
        "ExprStmt[BinaryExpr[NameExpr[\"a\"] \"<\" NameExpr[\"b\"]]]"
    );
    assert_eq!(
        statements("a < b > c"),
        "ExprStmt[BinaryExpr[BinaryExpr[NameExpr[\"a\"] \"<\" NameExpr[\"b\"]] \">\" NameExpr[\"c\"]]]"
    );
    assert_eq!(
        statements("a < b && c > d"),
        "ExprStmt[BinaryExpr[BinaryExpr[NameExpr[\"a\"] \"<\" NameExpr[\"b\"]] \"&&\" \
         BinaryExpr[NameExpr[\"c\"] \">\" NameExpr[\"d\"]]]]"
    );
}

#[test]
fn each_name_in_a_list_is_judged_on_its_own() {
    // GEN-14: a comparison before a constructor in one list. The failed
    // reading of `a <` as generic arguments does not spoil `c<d>(e)`.
    assert_eq!(
        statements("f(a < b, c<i64>(e))"),
        "ExprStmt[CallExpr[NameExpr[\"f\"] ArgList[\"(\" \
         Arg[BinaryExpr[NameExpr[\"a\"] \"<\" NameExpr[\"b\"]]] \",\" \
         Arg[TypedConstructor[\"c\" GenericArgs[\"<\" ScalarType[\"i64\"] \">\"] \
         ArgList[\"(\" Arg[NameExpr[\"e\"]] \")\"]]] \")\"]]]"
    );
    assert_eq!(
        statements("f(a < b, c < d, e < g)"),
        "ExprStmt[CallExpr[NameExpr[\"f\"] ArgList[\"(\" \
         Arg[BinaryExpr[NameExpr[\"a\"] \"<\" NameExpr[\"b\"]]] \",\" \
         Arg[BinaryExpr[NameExpr[\"c\"] \"<\" NameExpr[\"d\"]]] \",\" \
         Arg[BinaryExpr[NameExpr[\"e\"] \"<\" NameExpr[\"g\"]]] \")\"]]]"
    );
    // Nested generic arguments close one after another.
    assert_eq!(
        statements("Outer<Inner<i64>, f64>(x)"),
        "ExprStmt[TypedConstructor[\"Outer\" GenericArgs[\"<\" \
         NamedType[\"Inner\" GenericArgs[\"<\" ScalarType[\"i64\"] \">\"]] \",\" ScalarType[\"f64\"] \">\"] \
         ArgList[\"(\" Arg[NameExpr[\"x\"]] \")\"]]]"
    );
}

#[test]
fn tokens_that_read_both_ways_are_marked_undecided() {
    // GEN-14 decides by what the name is, which the analyser knows. The
    // parser records its guess, the constructor, in a node of its own
    // (owner decision of 2026-11-13, `docs/architecture/parser.md`).
    assert_eq!(
        statements("a<b>(c)"),
        "ExprStmt[UndecidedConstructor[\"a\" GenericArgs[\"<\" NamedType[\"b\"] \">\"] \
         ArgList[\"(\" Arg[NameExpr[\"c\"]] \")\"]]]"
    );
    assert_eq!(
        statements("f(a<b, c>(d))"),
        "ExprStmt[CallExpr[NameExpr[\"f\"] ArgList[\"(\" Arg[UndecidedConstructor[\"a\" \
         GenericArgs[\"<\" NamedType[\"b\"] \",\" NamedType[\"c\"] \">\"] \
         ArgList[\"(\" Arg[NameExpr[\"d\"]] \")\"]]] \")\"]]]"
    );
    // A generic argument may be any constant expression, so a range
    // check whose bound touches its `>` reads both ways as well. Spaces
    // inside the angle brackets change nothing.
    assert_eq!(
        statements("a< b && c >(d)"),
        "ExprStmt[UndecidedConstructor[\"a\" GenericArgs[\"<\" \
         BinaryExpr[NameExpr[\"b\"] \"&&\" NameExpr[\"c\"]] \">\"] ArgList[\"(\" Arg[NameExpr[\"d\"]] \")\"]]]"
    );
    // The node keeps every token, so the analyser can re-read it.
    let outcome = run(Entry::Statements, "f(a<b, c>(d))");
    let undecided = outcome
        .tree
        .descendants()
        .find(|node| node.kind() == SyntaxKind::UndecidedConstructor)
        .expect("an undecided node");
    assert_eq!(undecided.text().to_string(), "a<b, c>(d)");
}

#[test]
fn a_parenthesis_apart_from_the_closer_is_no_constructors() {
    // LEX-27 settles what GEN-14 alone leaves open: a constructor's `(`
    // touches the `>`. With a space there the tokens are comparisons.
    assert_eq!(
        statements("a < b > (c)"),
        "ExprStmt[BinaryExpr[BinaryExpr[NameExpr[\"a\"] \"<\" NameExpr[\"b\"]] \">\" \
         ParenExpr[\"(\" NameExpr[\"c\"] \")\"]]]"
    );
    assert_eq!(
        statements("f(a < b, c > (d))"),
        "ExprStmt[CallExpr[NameExpr[\"f\"] ArgList[\"(\" \
         Arg[BinaryExpr[NameExpr[\"a\"] \"<\" NameExpr[\"b\"]]] \",\" \
         Arg[BinaryExpr[NameExpr[\"c\"] \">\" ParenExpr[\"(\" NameExpr[\"d\"] \")\"]]] \")\"]]]"
    );
    // Where the tokens cannot be comparisons, the constructor was meant,
    // and the gap is what is wrong.
    assert_eq!(
        rejected(Entry::Statements, "Box<i64> (value: 7)"),
        ["LEX-27 1:10: a call's `(` directly follows what it calls"]
    );
}

#[test]
fn a_greater_than_inside_generic_arguments_is_parenthesized() {
    // GEN-14: "At the current generic nesting level, `>` closes the
    // argument list; parenthesize a greater-than expression used as a
    // constant argument."
    assert_eq!(
        statements("var x: Size<(a > b)>"),
        "LocalDecl[\"var\" \"x\" \":\" NamedType[\"Size\" GenericArgs[\"<\" \
         ParenExpr[\"(\" BinaryExpr[NameExpr[\"a\"] \">\" NameExpr[\"b\"]] \")\"] \">\"]]]"
    );
    // Other relations need no parentheses.
    assert_eq!(
        statements("var x: Size<N >= 3, M + 1>"),
        "LocalDecl[\"var\" \"x\" \":\" NamedType[\"Size\" GenericArgs[\"<\" \
         BinaryExpr[NameExpr[\"N\"] \">=\" Literal[\"3\"]] \",\" \
         BinaryExpr[NameExpr[\"M\"] \"+\" Literal[\"1\"]] \">\"]]]"
    );
    // Unparenthesized, the list ends at the first `>`.
    assert_eq!(
        rejected(Entry::Statements, "var x: Size<a > b>"),
        [
            "LEX-6 1:17: expected a line break, found `b`",
            "- 1:19: expected an expression, found end of file"
        ]
    );
}

#[test]
fn a_less_than_that_would_take_the_outer_closer_compares() {
    // GEN-14c: the first `>` closes the argument list. After a constant's
    // name the attached `<` compares, whether or not it is spaced.
    for (attached, spaced) in [
        ("f<n<3>()", "f<n < 3>()"),
        ("F<n<3>(v: 1)", "F<n < 3>(v: 1)"),
        ("f<n<3, 4>()", "f<n < 3, 4>()"),
        ("f<4, n<3>()", "f<4, n < 3>()"),
        ("f<n<3, n<4>()", "f<n < 3, n < 4>()"),
        ("f<n<g(m)>()", "f<n < g(m)>()"),
        ("f<1 + n<3>()", "f<1 + n < 3>()"),
        ("f<on && n<3>()", "f<on && n < 3>()"),
        ("f<l::n<3>()", "f<l::n < 3>()"),
        ("h(f<n<3>())", "h(f<n < 3>())"),
        ("f<n<3>{by: 2}(1)", "f<n < 3>{by: 2}(1)"),
        // An element or an argument after the call.
        ("[f<n<3>(), true]", "[f<n < 3>(), true]"),
        ("[f<n<3>(), a > b]", "[f<n < 3>(), a > b]"),
        ("h(f<n<3>(), f<m<4>())", "h(f<n < 3>(), f<m < 4>())"),
        ("f<n<3>() == g<m<4>()", "f<n < 3>() == g<m < 4>()"),
        // LEX-27: a `(` that stands apart belongs to no call.
        ("f<n<3>() > (m)", "f<n < 3>() > (m)"),
        ("[f<n<3>() > (m), true]", "[f<n < 3>() > (m), true]"),
        ("f<4, n<3>() > (m)", "f<4, n < 3>() > (m)"),
        // A call beside it, or inside it, is still one.
        ("f<g<i64>(3) + n<3>()", "f<g<i64>(3) + n < 3>()"),
        ("f<n<g<i64>(3)>()", "f<n < g<i64>(3)>()"),
        ("f<g<4>(3), n<3>()", "f<g<4>(3), n < 3>()"),
        ("f<n<3, g<i64>(3), 4>()", "f<n < 3, g<i64>(3), 4>()"),
        // GEN-14 sets no length.
        (
            "f<n<3, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16>()",
            "f<n < 3, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16>()",
        ),
    ] {
        // `F < n<3>(v: 1)` is a comparison too, and the spaced form is none.
        let tree = statements(attached).replace("Undecided", "Typed");
        let expected = statements(spaced).replace("Undecided", "Typed");
        assert_eq!(tree, expected, "{attached}");
        assert!(tree.contains("Constructor["), "{tree}");
    }
    // Nor does it bound how many names compare, or what stands before them.
    for count in [15, 16, 17, 40, 100] {
        let compared = |less: &str| {
            let entries: Vec<String> = (0..count).map(|at| format!("n{at}{less}3")).collect();
            entries.join(", ")
        };
        let applied = "g<i64>(3), ".repeat(count);
        for (before, after) in [
            ("f<", ">()"),
            ("[f<", ">(), true]"),
            ("f<", ">() > (m)"),
            ("var x: F<", ">"),
        ] {
            for applied in ["", applied.as_str()] {
                let source = |less| format!("{before}{applied}{}{after}", compared(less));
                let tree = statements(&source("<")).replace("Undecided", "Typed");
                let expected = statements(&source(" < ")).replace("Undecided", "Typed");
                assert!(tree == expected, "{count} {before} {after} {applied}");
            }
        }
    }
    // An application that leaves the outer `>` is still an argument.
    for source in [
        "f<g<i64>(3)>()",
        "f<g<3>(4)>()",
        "f<g<i64>(3)<4>()",
        "f<Box<n>>()",
    ] {
        let tree = statements(source);
        assert!(
            tree.contains("[\"g\" GenericArgs") || tree.contains("NamedType[\"Box\""),
            "{tree}"
        );
        assert!(
            tree.replace("Undecided", "Typed")
                .starts_with("ExprStmt[TypedConstructor[\"f\""),
            "{tree}"
        );
    }
}

#[test]
fn an_attached_comparison_before_an_attached_run_keeps_both_readings() {
    // GEN-14: `a<b` stands before `c<d, e>(g)`, which reads both ways
    // itself and takes a comma of the list.
    for source in [
        "f(a<b, c<d, e>(g))",
        "f(a<b, c<d, e<h>(g))",
        "[a<b, c<d, e<h<1>(g)]",
        "[a<b<c, d>(e)]",
    ] {
        let outcome = run(Entry::Statements, source);
        assert_eq!(outcome.findings, [], "{source}");
        // The first run is the whole of it: `a` read as a generic name.
        let run = outcome
            .tree
            .descendants()
            .find(|node| node.kind() == SyntaxKind::UndecidedConstructor)
            .expect("an undecided run");
        assert!(run.text().to_string().starts_with("a<"), "{source}");
        // Read as a value, `a` is compared, and the later run stands.
        let fork = outcome.comparisons.fork(&run).expect("a comparison");
        let compared = fork
            .comparison
            .descendants()
            .find(|node| node.kind() == SyntaxKind::BinaryExpr)
            .expect("a comparison of `a`");
        assert!(compared.text().to_string().starts_with("a<b"), "{source}");
        assert!(
            fork.comparison.descendants().any(|node| {
                node.kind() == SyntaxKind::UndecidedConstructor
                    && !node.text().to_string().starts_with("a<")
            }),
            "{source}"
        );
    }
    // The readings of a long list stay few.
    let list: Vec<String> = (0..20_000).map(|i| format!("a{i}<b{i}")).collect();
    let outcome = run(
        Entry::Statements,
        &format!("f({}, c<d<1>(g))", list.join(", ")),
    );
    assert_eq!(outcome.findings, []);
    let compared = outcome
        .tree
        .descendants()
        .filter(|node| node.kind() == SyntaxKind::BinaryExpr)
        .count();
    assert!(compared >= 19_980, "{compared}");
}

#[test]
fn many_calls_with_an_attached_comparison_read_alike() {
    // GEN-14c: each call of a long list closes at its own `>`.
    for call in ["f<n<3>()", "f<g<i64>(3) + n<3>()", "f<n<3, 4>()"] {
        let list = |call: &str| format!("[{}]", vec![call; 600].join(", "));
        let spaced = call.replace("n<3", "n < 3");
        let attached = statements(&list(call)).replace("Undecided", "Typed");
        let expected = statements(&list(&spaced)).replace("Undecided", "Typed");
        assert!(attached == expected, "{call}");
    }
    // The bound on such readings is none on lists nested as written.
    for depth in [15, 20, 45, 90] {
        for argument in ["A<i64, ", "A<1, ", "A<list<i64>, i64, "] {
            let nested = format!("{}i64{}", argument.repeat(depth), ">".repeat(depth));
            for source in [format!("var x: {nested}"), format!("let x = {nested}(1)")] {
                let outcome = run(Entry::Statements, &source);
                assert_eq!(outcome.findings, [], "{source}");
            }
        }
    }
}

// ---- GEN-15, GEN-16 ----

#[test]
fn constraints_bind_negation_then_conjunction_then_disjunction() {
    // GEN-15.
    assert_eq!(
        declarations("fn f() requires p(A) || q(A) && !r(A) {}"),
        "FnDecl[\"fn\" \"f\" ParamList[\"(\" \")\"] RequiresClause[\"requires\" \
         ConstraintBinary[ConstraintCall[\"p\" \"(\" NamedType[\"A\"] \")\"] \"||\" \
         ConstraintBinary[ConstraintCall[\"q\" \"(\" NamedType[\"A\"] \")\"] \"&&\" \
         ConstraintNot[\"!\" ConstraintCall[\"r\" \"(\" NamedType[\"A\"] \")\"]]]]] Block[\"{\" \"}\"]]"
    );
    assert_eq!(
        declarations("fn f() requires (p(A) || q(A)) && r(A) {}"),
        "FnDecl[\"fn\" \"f\" ParamList[\"(\" \")\"] RequiresClause[\"requires\" \
         ConstraintBinary[ConstraintParen[\"(\" ConstraintBinary[ConstraintCall[\"p\" \"(\" NamedType[\"A\"] \")\"] \
         \"||\" ConstraintCall[\"q\" \"(\" NamedType[\"A\"] \")\"]] \")\"] \"&&\" \
         ConstraintCall[\"r\" \"(\" NamedType[\"A\"] \")\"]]] Block[\"{\" \"}\"]]"
    );
}

#[test]
fn a_constraint_call_has_one_form_with_an_optional_result() {
    // GEN-16.
    assert_eq!(
        declarations("fn f() requires comparable(T) && m::converts(A, list<B>) -> C {}"),
        "FnDecl[\"fn\" \"f\" ParamList[\"(\" \")\"] RequiresClause[\"requires\" ConstraintBinary[\
         ConstraintCall[\"comparable\" \"(\" NamedType[\"T\"] \")\"] \"&&\" \
         ConstraintCall[QualifiedName[\"m\" \"::\" \"converts\"] \"(\" NamedType[\"A\"] \",\" \
         ListType[\"list\" \"<\" NamedType[\"B\"] \">\"] \")\" ReturnType[\"->\" NamedType[\"C\"]]]]] \
         Block[\"{\" \"}\"]]"
    );
    // Relations and `each` are the other terms of the grammar.
    assert_eq!(
        declarations("fn f() requires type(N) in {i64, f64} && N == 3 && T is Shape {}"),
        "FnDecl[\"fn\" \"f\" ParamList[\"(\" \")\"] RequiresClause[\"requires\" ConstraintBinary[ConstraintBinary[\
         ConstraintRelation[TypeOfExpr[\"type\" \"(\" NameExpr[\"N\"] \")\"] \"in\" \
         ConstraintSet[\"{\" ScalarType[\"i64\"] \",\" ScalarType[\"f64\"] \"}\"]] \"&&\" \
         ConstraintRelation[NamedType[\"N\"] \"==\" Literal[\"3\"]]] \"&&\" \
         ConstraintRelation[NamedType[\"T\"] \"is\" NamedType[\"Shape\"]]]] Block[\"{\" \"}\"]]"
    );
    assert_eq!(
        declarations("fn f<...Ts>() requires each T in Ts { numeric(T) } {}"),
        "FnDecl[\"fn\" \"f\" GenericParams[\"<\" GenericParam[\"...\" \"Ts\"] \">\"] ParamList[\"(\" \")\"] \
         RequiresClause[\"requires\" ConstraintEach[\"each\" \"T\" \"in\" NamedType[\"Ts\"] \"{\" \
         ConstraintCall[\"numeric\" \"(\" NamedType[\"T\"] \")\"] \"}\"]] Block[\"{\" \"}\"]]"
    );
}

#[test]
fn a_constraint_call_names_its_options_in_braces() {
    // GEN-16h: written as in a call's braces, before the types. An option
    // is given a constant or a type.
    assert_eq!(
        declarations("fn f() requires add_{invalid: .identity, abs: f64,}(T, T) -> T {}"),
        "FnDecl[\"fn\" \"f\" ParamList[\"(\" \")\"] RequiresClause[\"requires\" \
         ConstraintCall[\"add_\" OperatorConfig[\"{\" ConfigArg[\"invalid\" \":\" \
         ImpliedMember[\".\" \"identity\"]] \",\" ConfigArg[\"abs\" \":\" ScalarType[\"f64\"]] \",\" \"}\"] \
         \"(\" NamedType[\"T\"] \",\" NamedType[\"T\"] \")\" ReturnType[\"->\" NamedType[\"T\"]]]] \
         Block[\"{\" \"}\"]]"
    );
    // A qualified name, a parameter and an expression as the constant.
    let tree = declarations("fn f() requires !m::paced{mode: M, steps: N + 1}(T) {}");
    assert!(
        tree.contains(
            "ConstraintCall[QualifiedName[\"m\" \"::\" \"paced\"] OperatorConfig[\"{\" \
             ConfigArg[\"mode\" \":\" NamedType[\"M\"]]"
        ),
        "{tree}"
    );
    assert!(
        tree.contains("BinaryExpr[NameExpr[\"N\"] \"+\" Literal[\"1\"]]"),
        "{tree}"
    );
}

#[test]
fn an_argument_of_a_constraint_call_states_a_modifier() {
    // GEN-16g: "An argument of a requirement may state a modifier, `var`
    // or `const`, before its type".
    assert_eq!(
        declarations("fn f() requires bump(var T, const list<T>, T) {}"),
        "FnDecl[\"fn\" \"f\" ParamList[\"(\" \")\"] RequiresClause[\"requires\" \
         ConstraintCall[\"bump\" \"(\" ConstraintArg[\"var\" NamedType[\"T\"]] \",\" \
         ConstraintArg[\"const\" ListType[\"list\" \"<\" NamedType[\"T\"] \">\"]] \",\" \
         NamedType[\"T\"] \")\"]] Block[\"{\" \"}\"]]"
    );
    // LEX-5: line breaks do not count inside the parentheses.
    same_tree(
        Entry::Declarations,
        "fn f() requires bump(\n    var T,\n    var\n    T) {}",
        "fn f() requires bump(var T, var T) {}",
    );
    // LEX-9: `const` is a name where no operand follows it.
    for text in [
        "fn f() requires bump(const, T) {}",
        "fn f() requires bump(const) {}",
        "fn f() requires bump(const + 1) {}",
        "fn f() requires bump(const{by: 1}(1)) {}",
    ] {
        let tree = declarations(text);
        assert!(!tree.contains("ConstraintArg["), "{text}: {tree}");
    }
    // GEN-3: braces that no call follows are a set, after a modifier too.
    let tree = declarations("fn f() requires bump(const {i64, str}) {}");
    assert!(
        tree.contains("ConstraintArg[\"const\" ConstraintSet["),
        "{tree}"
    );
    // One modifier, and an operand after it.
    for text in [
        "fn f() requires bump(var) {}",
        "fn f() requires bump(var var T) {}",
        "fn f() requires bump(ref T) {}",
    ] {
        assert!(
            !run(Entry::Declarations, text).findings.is_empty(),
            "{text}"
        );
    }
}

#[test]
fn a_compound_assignment_takes_a_configuration() {
    // EXPR-3: "assignment = place, ( "=" | compound_operator,
    // [ operator_configuration ] ), expression". EXPR-18: it "may carry
    // configuration after its token, `count //={zero: .fail} step`".
    assert_eq!(
        statements("count //={zero: .fail} step"),
        "AssignStmt[NameExpr[\"count\"] \"//=\" OperatorConfig[\"{\" \
         ConfigArg[\"zero\" \":\" ImpliedMember[\".\" \"fail\"]] \"}\"] NameExpr[\"step\"]]"
    );
    for operator in ["+=", "-=", "*=", "/=", "//=", "%="] {
        let tree = statements(&format!("a.b[0] {operator}{{mode: 1}} {{ 2 }}"));
        assert!(tree.contains("OperatorConfig["), "{operator}: {tree}");
        assert!(tree.contains("Block["), "{operator}: {tree}");
    }
    // "A brace after the token is read as one after a symbol is (EXPR-10)".
    let keyed = statements("point += ({x: 1.0})");
    assert!(!keyed.contains("OperatorConfig["), "{keyed}");
    assert!(!statements("a += { b }").contains("OperatorConfig["));
    assert_eq!(
        rejected(Entry::Statements, "a +={} b"),
        ["EXPR-10 1:5: an operator configuration has at least one entry"]
    );
    // A plain assignment has none: the brace is its value.
    assert!(!statements("a = {x: 1}").contains("OperatorConfig["));
}

#[test]
fn a_brace_after_a_requires_opens_options_only_before_a_call() {
    // The grammar's note: a `{` opens `constraint_options` only where a
    // `(` directly follows its `}`. Any other opens the body.
    for body in [
        "{ return 1 }",
        "{\n    let x = {a: 1}\n    return g{b: 2}(x)\n}",
    ] {
        let tree = declarations(&format!("fn f() requires stable {body}\n"));
        assert!(
            tree.contains("RequiresClause[\"requires\" ConstraintValue[\"stable\"]] Block["),
            "{tree}"
        );
    }
    let tree = declarations("struct S requires stable { a: i64 }\nfn g(x: i64) {}\n");
    assert!(tree.contains("ConstraintValue[\"stable\"]"), "{tree}");
    // Options are named, there is at least one, and none is a set.
    for source in [
        "fn f() requires add_{}(T, T) {}",
        "fn f() requires add_{f64}(T, T) {}",
        "fn f() requires add_{abs: {f64}}(T, T) {}",
        "fn f() requires add_{abs: }(T, T) {}",
    ] {
        assert!(
            !rejected(Entry::Declarations, source).is_empty(),
            "{source}"
        );
    }
}

#[test]
fn a_constraint_relation_has_an_operand_on_each_side() {
    // The grammar: `constraint_relation = constraint_operand,
    // ( "==" | "in" | "is" ), constraint_operand ;`. A missing operand is
    // not made up for by what follows: here the function's own body.
    assert_eq!(
        rejected(Entry::Declarations, "fn f<T>() requires T == => 1"),
        ["- 1:25: expected a type or a value, found `=>`"]
    );
    assert_eq!(
        rejected(Entry::Declarations, "fn f<T>() requires T in => 1"),
        ["- 1:25: expected a type or a value, found `=>`"]
    );
    assert_eq!(
        rejected(Entry::Declarations, "fn f<T>() requires T is => 1"),
        ["- 1:25: expected a type or a value, found `=>`"]
    );
    assert_eq!(
        rejected(Entry::Declarations, "fn f() requires == 3 {}"),
        ["- 1:17: expected a constraint, found `==`"]
    );
    assert_eq!(
        rejected(Entry::Declarations, "fn f<...Ts>() requires each T in => 1"),
        ["- 1:34: expected a type or a value, found `=>`"]
    );
    assert_eq!(
        rejected(Entry::Declarations, "fn f() requires p(T,) {}"),
        ["- 1:21: expected a type or a value, found `)`"]
    );
}

#[test]
fn a_constraint_follows_the_line_rules_of_an_expression() {
    // LEX-5: `&&`, `||` and a relation's operator cannot begin a
    // declaration, so each may start a line; and a constraint that still
    // needs an operand or a term is incomplete.
    for (text, plain) in [
        (
            "fn f() requires p(T) &&\n    q(T) {}",
            "fn f() requires p(T) && q(T) {}",
        ),
        (
            "fn f() requires p(T)\n    || q(T) {}",
            "fn f() requires p(T) || q(T) {}",
        ),
        (
            "fn f() requires T in\n    {i64, f64} {}",
            "fn f() requires T in {i64, f64} {}",
        ),
        (
            "fn f() requires T\n    == U {}",
            "fn f() requires T == U {}",
        ),
        (
            "fn f() requires T\n    in {i64} {}",
            "fn f() requires T in {i64} {}",
        ),
        (
            "fn f<...Ts>() requires each\n    T in Ts { p(T) } {}",
            "fn f<...Ts>() requires each T in Ts { p(T) } {}",
        ),
    ] {
        same_tree(Entry::Declarations, text, plain);
    }
    assert_eq!(
        rejected(Entry::Declarations, "fn f<T>() requires !\n\np(T) => 1")[0],
        "- 1:21: expected a constraint, found end of line"
    );
    assert_eq!(
        rejected(Entry::Declarations, "fn f<T>() requires T in\n\n{i64} {}")[0],
        "- 1:24: expected a type or a value, found end of line"
    );
}

#[test]
fn blank_lines_separate_constraint_results_and_injected_names() {
    // LEX-5: one break can continue either form, and parentheses ignore
    // even a blank line in a constraint.
    let plain = "const fn twice<T>(x: T) -> T requires add_(T, T) -> T => x + x";
    same_tree(
        Entry::Declarations,
        &plain.replace(") -> T =>", ")\n-> T =>"),
        plain,
    );
    accepted(
        Entry::Declarations,
        "const fn twice<T>(x: T) -> T requires (add_(T, T)\n\n-> T) => x + x",
    );
    for gap in ["\n\n", "\n# comment\n"] {
        let text = plain.replace(") -> T =>", &format!("){gap}-> T =>"));
        assert!(!rejected(Entry::Declarations, &text).is_empty());
    }
    same_tree(
        Entry::Declarations,
        "fn f() { inject\nclock }",
        "fn f() { inject clock }",
    );
    assert!(
        rejected(Entry::Declarations, "fn f() { inject\n\nclock }")[0]
            .contains("expected a name, found end of line")
    );
}

#[test]
fn a_blank_line_after_in_separates_a_constraint_category() {
    // LEX-5, GEN-3: a category operand cannot follow `in` across a blank line.
    for category in ["abstract struct", "struct", "enum"] {
        let text = format!("fn f<T>() requires T in\n\n{category} {{}}");
        assert_eq!(
            rejected(Entry::Declarations, &text)[0],
            "- 1:24: expected a type or a value, found end of line"
        );
    }
}

#[test]
fn a_blank_line_between_abstract_and_struct_separates_the_keywords() {
    // LEX-5, GEN-3: both keywords must belong to the same constraint.
    let text = "fn f<T>() requires T in abstract\n\nstruct {}";
    let outcome = run(Entry::Declarations, text);
    assert!(!outcome.findings.is_empty(), "`{text}` should be rejected");
    assert!(
        !outcome
            .tree
            .descendants()
            .any(|node| node.kind() == SyntaxKind::ConstraintCategory)
    );
}

#[test]
fn an_abstract_struct_constraint_continues_where_line_breaks_are_ignored() {
    // LEX-5, GEN-3: one break continues an incomplete constraint, and
    // parentheses ignore even blank lines.
    let plain = "fn f<T>() requires T in abstract struct {}";
    for text in [
        "fn f<T>() requires T in\nabstract struct {}",
        "fn f<T>() requires T in abstract\nstruct {}",
    ] {
        same_tree(Entry::Declarations, text, plain);
    }
    same_tree(
        Entry::Declarations,
        "fn f<T>() requires (T in\n\nabstract\n\nstruct) {}",
        "fn f<T>() requires (T in abstract struct) {}",
    );
}

// ---- CTRL-9 ----

#[test]
fn the_first_brace_after_when_or_while_opens_the_body() {
    // CTRL-9: "After `if`, `for`, `switch`, `when`, or `while`, the first
    // `{` outside parentheses, brackets, and operator configuration
    // (EXPR-10) opens the body ... `when` and `while` may have none."
    // The specification's illustrations for `when`:
    let step = "Block[\"{\" ExprStmt[CallExpr[NameExpr[\"step\"] ArgList[\"(\" \")\"]]] \"}\"]";
    assert_eq!(
        statements("when { step() }"),
        format!("WhenStmt[\"when\" {step}]")
    );
    assert_eq!(
        statements("when ready { step() }"),
        format!("WhenStmt[\"when\" NameExpr[\"ready\"] {step}]")
    );
    assert_eq!(
        statements("when ({ ready }) { step() }"),
        format!(
            "WhenStmt[\"when\" ParenExpr[\"(\" Block[\"{{\" ExprStmt[NameExpr[\"ready\"]] \"}}\"] \")\"] {step}]"
        )
    );
    // `while` is alike.
    assert_eq!(
        statements("while { step() }"),
        format!("WhileStmt[\"while\" {step}]")
    );
    assert_eq!(
        statements("while running { step() }"),
        format!("WhileStmt[\"while\" NameExpr[\"running\"] {step}]")
    );
    // Brackets and operator configuration hold braces of their own.
    assert_eq!(
        statements("when [{ a }][0] { step() }"),
        format!(
            "WhenStmt[\"when\" IndexExpr[SequenceExpr[\"[\" Block[\"{{\" ExprStmt[NameExpr[\"a\"]] \"}}\"] \"]\"] \
             \"[\" Literal[\"0\"] \"]\"] {step}]"
        )
    );
    assert_eq!(
        statements("while a /{zero: .error} b { step() }"),
        format!(
            "WhileStmt[\"while\" BinaryExpr[NameExpr[\"a\"] \"/\" \
             OperatorConfig[\"{{\" ConfigArg[\"zero\" \":\" ImpliedMember[\".\" \"error\"]] \"}}\"] NameExpr[\"b\"]] {step}]"
        )
    );
}

#[test]
fn a_brace_in_a_condition_is_parenthesized() {
    // CTRL-9's rejection: `when { ready } { step() }`. "The first block
    // is the body, so a second statement follows on its line (LEX-6)."
    assert_eq!(
        rejected(Entry::Statements, "when { ready } { step() }"),
        ["LEX-6 1:16: expected a line break, found `{`"]
    );
    // "An expression there that contains any other brace is
    // parenthesized."
    let message = "an expression with a brace in it is parenthesized before the `{` of a body";
    assert_eq!(
        rejected(Entry::Statements, "when if a { b } else { c } { step() }"),
        [format!("CTRL-9 1:6: {message}")]
    );
    assert_eq!(
        rejected(Entry::Statements, "when fn() { return 1 } { step() }"),
        [format!("CTRL-9 1:11: {message}")]
    );
    assert_eq!(
        rejected(Entry::Statements, "when a == { b } { c }"),
        ["CTRL-9 1:11: expected an expression, found `{`"]
    );
    // Parenthesized, each is accepted.
    for text in [
        "when (if a { b } else { c }) { step() }",
        "when f(fn() { return 1 }) { step() }",
        "when a == ({ b }) { c }",
    ] {
        statements(text);
    }
}

#[test]
fn the_first_brace_after_if_for_or_switch_opens_the_body() {
    // CTRL-9: "The expression before it is the condition of an `if`,
    // `when`, or `while`, the sequence of a `for`, or the selector of a
    // `switch`". The specification's illustrations:
    let step = "Block[\"{\" ExprStmt[CallExpr[NameExpr[\"step\"] ArgList[\"(\" \")\"]]] \"}\"]";
    let ready = "ParenExpr[\"(\" Block[\"{\" ExprStmt[NameExpr[\"ready\"]] \"}\"] \")\"]";
    assert_eq!(
        statements("if ready { step() }"),
        format!("ExprStmt[IfExpr[\"if\" NameExpr[\"ready\"] {step}]]")
    );
    assert_eq!(
        statements("if ({ ready }) { step() }"),
        format!("ExprStmt[IfExpr[\"if\" {ready} {step}]]")
    );
    assert_eq!(
        statements("for item in items { step() }"),
        format!("ForStmt[\"for\" \"item\" \"in\" NameExpr[\"items\"] {step}]")
    );
    // A block may be the sequence of a `for` or the selector of a
    // `switch` in parentheses, as it may be a condition.
    assert_eq!(
        statements("for item in ({ ready }) { step() }"),
        format!("ForStmt[\"for\" \"item\" \"in\" {ready} {step}]")
    );
    assert!(
        statements("switch ({ ready }) {\n    default:\n        step()\n}").starts_with(&format!(
            "SwitchStmt[\"switch\" {ready} \"{{\" SwitchDefault["
        ))
    );
    // Brackets and operator configuration hold braces of their own, and
    // an `else if` is a condition like the first.
    for text in [
        "if [{ a }][0] { step() }",
        "if a /{zero: .error} b > 1 { step() }",
        "if a { b } else if ({ c }) { d } else { e }",
        "for item in [{ a }] { step() }",
        "switch items[{ a }] {\n    default:\n        step()\n}",
    ] {
        statements(text);
    }
}

#[test]
fn a_brace_before_the_body_of_if_for_or_switch_is_parenthesized() {
    // CTRL-9's rejection: `if { ready } { step() }` "has no condition
    // before its first `{`".
    let missing = "CTRL-9 1:4: expected an expression, found `{`";
    assert_eq!(
        rejected(Entry::Statements, "if { ready } { step() }"),
        [missing]
    );
    // "An expression there that contains any other brace is
    // parenthesized": a block, an `if`, a function with a block body.
    let message = "an expression with a brace in it is parenthesized before the `{` of a body";
    assert_eq!(
        rejected(Entry::Statements, "if a == { b } { c }"),
        ["CTRL-9 1:9: expected an expression, found `{`"]
    );
    assert_eq!(
        rejected(Entry::Statements, "if if a { b } else { c } { d }"),
        [format!("CTRL-9 1:4: {message}")]
    );
    assert_eq!(
        rejected(Entry::Statements, "if fn() { return 1 } { d }"),
        [format!("CTRL-9 1:9: {message}")]
    );
    assert_eq!(
        rejected(Entry::Statements, "if a { b } else if { c } { d }"),
        ["CTRL-9 1:20: expected an expression, found `{`"]
    );
    assert_eq!(
        rejected(Entry::Statements, "for item in { items } { step() }"),
        ["CTRL-9 1:13: expected an expression, found `{`"]
    );
    assert_eq!(
        rejected(
            Entry::Statements,
            "for item in if a { b } else { c } { step() }"
        ),
        [format!("CTRL-9 1:13: {message}")]
    );
    // After `switch` the first `{` opens the cases, so what the block
    // holds is read as cases.
    assert_eq!(
        rejected(
            Entry::Statements,
            "switch { kind } {\n    default:\n        step()\n}"
        )[0],
        "CTRL-9 1:8: expected an expression, found `{`"
    );
    // The note says what to write.
    let outcome = run(Entry::Statements, "if { ready } { step() }");
    assert!(outcome.report.contains(message), "{}", outcome.report);
}

#[test]
fn a_misread_header_leaves_no_statement() {
    // CTRL-9: "the first `{` outside parentheses, brackets, and operator
    // configuration (EXPR-10) opens the body". Where the line goes on after
    // that block, neither the header nor the body is what was meant: each is
    // an `Error` node, and one syntax error is reported.
    for text in [
        "when { ready } { return 1 }",
        "while { ready } { step() }",
        "if f{by: 1}(value) == 2 { return 1 }",
        "for item in f{by: 1}(value) { step() }",
        "switch f{by: 1}(value) { }",
    ] {
        let outcome = run(Entry::Statements, &format!("{text}\nstep()"));
        assert_eq!(outcome.findings.len(), 1, "{text}: {}", outcome.report);
        let outline = outcome.outline();
        for kind in [
            "WhenStmt",
            "WhileStmt",
            "IfExpr",
            "ForStmt",
            "SwitchStmt",
            "ReturnStmt",
        ] {
            assert!(!outline.contains(kind), "{text}: {outline}");
        }
        // The next line is a statement as before.
        assert!(
            outline.ends_with("ExprStmt[CallExpr[NameExpr[\"step\"] ArgList[\"(\" \")\"]]]]"),
            "{text}: {outline}"
        );
    }
    // An error in a header itself, the first or an `else if`'s, drops
    // nothing.
    for text in [
        "let x = if type(delta<A>) == b { 1 } else { 2 } + 1",
        "let x = if a { 1 } else if type(delta<A>) == b { 2 } else { 3 } + 1",
    ] {
        let outcome = run(Entry::Statements, text);
        assert!(outcome.outline().contains("IfExpr"), "{}", outcome.report);
    }
    // EXPR-10: a `{` after an `if` in an expression can be the configuration
    // of a call, and nothing is misread.
    for text in [
        "let x = if c { 1 } else { 2 }{k: 1}(3)",
        "let x = if c { 1 }{k: 1}(3)",
        "return if a { f } else if b { g } else { h }{k: 1}(3)",
    ] {
        let outcome = run(Entry::Statements, text);
        assert!(outcome.findings.is_empty(), "{text}: {}", outcome.report);
        assert!(!outcome.has_error_node(), "{text}: {}", outcome.outline());
        assert!(outcome.outline().contains("IfExpr"), "{text}");
    }
    // A statement whose body goes on over lines keeps what was read.
    let outcome = run(
        Entry::Statements,
        "when ready {\n    let = 1\n    step()\n} other",
    );
    assert!(outcome.outline().contains("WhenStmt"), "{}", outcome.report);
}

// ---- NATIVE-1 ----

#[test]
fn a_native_candidate_is_written_with_impl() {
    // NATIVE-1: "A `native impl fn` or `native impl const fn` declares a
    // candidate of the operator it names (GEN-4), temporal or value,
    // whose body a provider supplies."
    assert_eq!(
        declarations("native impl fn total(lhs: f64, rhs: f64) -> f64"),
        "NativeFnDecl[\"native\" \"impl\" \"fn\" \"total\" ParamList[\"(\" \
         Param[\"lhs\" \":\" ScalarType[\"f64\"]] \",\" Param[\"rhs\" \":\" ScalarType[\"f64\"]] \")\"] \
         ReturnType[\"->\" ScalarType[\"f64\"]]]"
    );
    assert_eq!(
        declarations("native impl const fn total(lhs: i64, rhs: i64) -> i64 {}"),
        "NativeFnDecl[\"native\" \"impl\" \"const\" \"fn\" \"total\" ParamList[\"(\" \
         Param[\"lhs\" \":\" ScalarType[\"i64\"]] \",\" Param[\"rhs\" \":\" ScalarType[\"i64\"]] \")\"] \
         ReturnType[\"->\" ScalarType[\"i64\"]] NativeContractBody[\"{\" \"}\"]]"
    );
    // The order is fixed: `native`, `impl`, `const`, `fn`.
    assert!(!rejected(Entry::Declarations, "native const impl fn total() -> i64").is_empty());
}

// ---- NATIVE-1 ----

#[test]
fn export_stands_on_a_native_functions_declaration() {
    // NATIVE-1: "A native function that is no candidate is private
    // unless exported, as a function is (UNIT-3). `export` is written
    // on its declaration, the form with no body, and nowhere else."
    assert_eq!(
        declarations("export native const fn describe(value: i64) -> str"),
        "NativeFnDecl[\"export\" \"native\" \"const\" \"fn\" \"describe\" \
         ParamList[\"(\" Param[\"value\" \":\" ScalarType[\"i64\"]] \")\"] \
         ReturnType[\"->\" ScalarType[\"str\"]]]"
    );
    assert_eq!(
        declarations("export native fn accumulate(value: i64) -> i64"),
        "NativeFnDecl[\"export\" \"native\" \"fn\" \"accumulate\" \
         ParamList[\"(\" Param[\"value\" \":\" ScalarType[\"i64\"]] \")\"] \
         ReturnType[\"->\" ScalarType[\"i64\"]]]"
    );
    // A candidate is reached through its operator, and the part that
    // implements a declaration does not repeat `export`.
    assert_eq!(
        rejected(
            Entry::Declarations,
            "export native impl const fn total(lhs: i64, rhs: i64) -> i64"
        ),
        ["- 1:15: expected `fn` or `const`, found `impl`"]
    );
    assert_eq!(
        rejected(
            Entry::Declarations,
            "export native const fn describe(value: i64) -> str {}"
        ),
        ["- 1:52: expected a line break, found `{`"]
    );
}

// ---- NATIVE-3 ----

#[test]
fn a_native_function_has_no_body_or_a_contract_body() {
    // NATIVE-3: "A temporal implementation `{}` denotes a graph;
    // `{ when; }` denotes a node... A missing body is a declaration, not
    // an empty implementation." The parser keeps the three forms apart;
    // what each means is the analyser's part of the rule.
    assert_eq!(
        declarations("native fn accumulate(value: i64) -> i64"),
        "NativeFnDecl[\"native\" \"fn\" \"accumulate\" ParamList[\"(\" Param[\"value\" \":\" ScalarType[\"i64\"]] \")\"] \
         ReturnType[\"->\" ScalarType[\"i64\"]]]"
    );
    assert_eq!(
        declarations("native const fn describe() -> str {}"),
        "NativeFnDecl[\"native\" \"const\" \"fn\" \"describe\" ParamList[\"(\" \")\"] \
         ReturnType[\"->\" ScalarType[\"str\"]] NativeContractBody[\"{\" \"}\"]]"
    );
    assert_eq!(
        declarations(
            "native fn node() -> i64 {\n    inject out\n    start;\n    when;\n    stop;\n}"
        ),
        "NativeFnDecl[\"native\" \"fn\" \"node\" ParamList[\"(\" \")\"] ReturnType[\"->\" ScalarType[\"i64\"]] \
         NativeContractBody[\"{\" InjectDecl[\"inject\" \"out\"] NativeHook[\"start\" \";\"] \
         NativeHook[\"when\" \";\"] NativeHook[\"stop\" \";\"] \"}\"]]"
    );
    // The grammar lets the markers share a line, and `inject` take a `;`.
    assert_eq!(
        declarations("native fn node() -> i64 { inject out, clock; when; }"),
        "NativeFnDecl[\"native\" \"fn\" \"node\" ParamList[\"(\" \")\"] ReturnType[\"->\" ScalarType[\"i64\"]] \
         NativeContractBody[\"{\" InjectDecl[\"inject\" \"out\" \",\" \"clock\"] \";\" NativeHook[\"when\" \";\"] \"}\"]]"
    );
    assert_eq!(
        declarations("export native type Handle\nnative type Other"),
        "NativeTypeDecl[\"export\" \"native\" \"type\" \"Handle\"] NativeTypeDecl[\"native\" \"type\" \"Other\"]"
    );
}

#[test]
fn a_contract_body_holds_no_statements() {
    // NATIVE-3: the body states a contract; the grammar admits `inject`
    // and hook markers in it and nothing else.
    assert_eq!(
        rejected(
            Entry::Declarations,
            "native fn node() -> i64 {\n    let x = 1\n    when;\n}"
        ),
        ["NATIVE-3 2:5: expected `inject`, `start;`, `when;` or `stop;`, found `let`"]
    );
    assert_eq!(
        rejected(
            Entry::Declarations,
            "native fn node() -> i64 {\n    start { }\n}"
        ),
        ["NATIVE-3 2:5: expected `inject`, `start;`, `when;` or `stop;`, found `start`"]
    );
    // A hook marker is its word and its `;`. No blank line parts them.
    assert_eq!(
        rejected(
            Entry::Declarations,
            "native fn node() -> i64 {\n    when\n\n    ;\n}"
        )[0],
        "NATIVE-3 2:5: expected `inject`, `start;`, `when;` or `stop;`, found `when`"
    );
}

// ---- ERR-10 ----

#[test]
fn a_warning_annotation_stands_before_a_named_function() {
    // ERR-10: "At a named function, `@suppress_warning(
    // "node.no_activation")` acknowledges the dormant-node warning for
    // that declaration".
    assert_eq!(
        declarations("@suppress_warning(\"node.no_activation\")\nfn quiet() {}"),
        "FnDecl[WarningAnnotation[\"@\" \"suppress_warning\" \"(\" \"\\\"node.no_activation\\\"\" \")\"] \
         \"fn\" \"quiet\" ParamList[\"(\" \")\"] Block[\"{\" \"}\"]]"
    );
    assert_eq!(
        declarations("@suppress_warning(\"a\")\n@suppress_warning(\"b\")\nexport fn f() {}"),
        "FnDecl[WarningAnnotation[\"@\" \"suppress_warning\" \"(\" \"\\\"a\\\"\" \")\"] \
         WarningAnnotation[\"@\" \"suppress_warning\" \"(\" \"\\\"b\\\"\" \")\"] \
         \"export\" \"fn\" \"f\" ParamList[\"(\" \")\"] Block[\"{\" \"}\"]]"
    );
}

#[test]
fn a_misplaced_warning_annotation_is_rejected() {
    // ERR-10, with the grammar: `{ warning_annotation, NL }` before a
    // function declaration.
    assert_eq!(
        rejected(
            Entry::Declarations,
            "@suppress_warning(\"a\") fn quiet() {}"
        ),
        ["ERR-10 1:24: expected a line break, found `fn`"]
    );
    assert_eq!(
        rejected(Entry::Declarations, "@suppress_warning(\"a\")\nstruct S {}"),
        ["ERR-10 2:1: expected a function declaration, found `struct`"]
    );
    assert_eq!(
        rejected(Entry::Declarations, "@other(\"a\")\nfn f() {}"),
        ["ERR-10 1:2: expected `suppress_warning`, found `other`"]
    );
    // An anonymous function has no declaration to annotate.
    assert_eq!(
        rejected(
            Entry::Statements,
            "@suppress_warning(\"a\")\nlet f = fn() => 1"
        ),
        ["- 1:1: expected a statement, found `@`"]
    );
}

// ---- TST-1 ----

#[test]
fn a_test_context_holds_helpers_types_and_named_tests() {
    // TST-1: "Unnamed contexts contribute private fn/const-fn helpers,
    // unexported struct/enum types, and named tests".
    assert_eq!(
        declarations(
            "test {\n    fn helper() => 1\n    const fn two() => 2\n    struct S {}\n    \
             enum E { a }\n    test named { assert true }\n}"
        ),
        "TestContext[\"test\" \"{\" FnDecl[\"fn\" \"helper\" ParamList[\"(\" \")\"] ArrowBody[\"=>\" Literal[\"1\"]]] \
         FnDecl[\"const\" \"fn\" \"two\" ParamList[\"(\" \")\"] ArrowBody[\"=>\" Literal[\"2\"]]] \
         StructDecl[\"struct\" \"S\" \"{\" \"}\"] EnumDecl[\"enum\" \"E\" \"{\" EnumMember[\"a\"] \"}\"] \
         TestDecl[\"test\" \"named\" Block[\"{\" AssertStmt[\"assert\" Literal[\"true\"]] \"}\"]] \"}\"]"
    );
    assert_eq!(
        declarations("test { fn helper() => 1 }"),
        "TestContext[\"test\" \"{\" FnDecl[\"fn\" \"helper\" ParamList[\"(\" \")\"] ArrowBody[\"=>\" Literal[\"1\"]]] \"}\"]"
    );
}

#[test]
fn a_test_context_admits_nothing_else() {
    // TST-1: "Nested contexts, imports, native declarations... are not
    // admitted here." Exports and operator implementations are the
    // analyser's part of the rule.
    let message = "a test context holds functions, structs, enums and named tests";
    for item in [
        "use a.b::{c}",
        "test { }",
        "native fn n() -> i64",
        "native type Handle",
        "operator add(a: i64) -> i64",
        "dispatch value(x: atomic<Shape>) -> i64",
        "instantiate add<i64>",
    ] {
        assert_eq!(
            rejected(Entry::Declarations, &format!("test {{\n    {item}\n}}")),
            [format!("TST-1 2:5: {message}")],
            "{item}"
        );
    }
    // Each is parsed all the same.
    let outcome = run(
        Entry::Declarations,
        "test {\n    use a.b::{c}\n    fn f() {}\n}",
    );
    assert!(!outcome.has_error_node());
}

// ---- SDOC-1 ----

/// The kinds of the nodes of `text` whose first token is a documentation
/// comment: the declarations it documents.
fn documented(entry: Entry, text: &str) -> Vec<SyntaxKind> {
    let outcome = run(entry, text);
    assert_eq!(outcome.findings, [], "`{text}`\n{}", outcome.report);
    outcome
        .tree
        .descendants()
        .filter(|node| {
            node.first_token()
                .is_some_and(|token| token.kind() == SyntaxKind::DocComment)
                // The comment belongs to the innermost node that starts
                // with it, and the root starts with everything.
                && node.kind() != outcome.tree.kind()
        })
        .map(|node| node.kind())
        .collect()
}

#[test]
fn a_documentation_comment_documents_the_declaration_after_it() {
    // SDOC-1: "`/** ... */` immediately before a module, function/native
    // function, operator, constant, struct, field, enum, enum member, native
    // type, a native type's property, or test documents that declaration."
    let text = "/** The module. */\nmodule a\n\
                /** A function. */\nexport const fn f() => 1\n\
                /** A native. */\nnative fn n() -> i64\n\
                /** An operator. */\noperator add(a: i64) -> i64\n\
                /** A struct. */\nstruct Quote {\n    /** A field. */\n    bid: f64\n}\n\
                /** An enum. */\nexport enum Side {\n    /** A member. */\n    buy,\n    \
                /** Another. */\n    sell,\n}\n\
                /** A native type. */\nexport native type Handle {\n    \
                /** A property. */\n\n    level: i64\n    limit: i64\n}\n\
                /** A test. */\ntest t { assert true }\n";
    assert_eq!(
        documented(Entry::SourceFile, text),
        [
            SyntaxKind::ModuleDecl,
            SyntaxKind::FnDecl,
            SyntaxKind::NativeFnDecl,
            SyntaxKind::OperatorDecl,
            SyntaxKind::StructDecl,
            SyntaxKind::StructMember,
            SyntaxKind::EnumDecl,
            SyntaxKind::EnumMember,
            SyntaxKind::EnumMember,
            SyntaxKind::NativeTypeDecl,
            SyntaxKind::NativeProperty,
            SyntaxKind::TestDecl,
        ]
    );
    // "Only whitespace may intervene": blank lines do; an annotation is
    // part of the function.
    assert_eq!(
        documented(Entry::Declarations, "/** Doc. */\n\n\nfn f() {}"),
        [SyntaxKind::FnDecl]
    );
    assert_eq!(
        documented(
            Entry::Declarations,
            "/** Doc. */\n@suppress_warning(\"a\")\nfn f() {}"
        ),
        [SyntaxKind::FnDecl]
    );
}

#[test]
fn a_documentation_comment_that_documents_nothing_is_rejected() {
    // SDOC-1: "Ordinary comments remain comments. Repeated/unattached
    // documentation or a body comment claiming a later declaration is
    // rejected."
    let unattached = "documentation comment documents no declaration";
    assert_eq!(
        rejected(Entry::Declarations, "/** One. */\n/** Two. */\nfn f() {}"),
        ["SDOC-1 1:1: a declaration has one documentation comment"]
    );
    assert_eq!(
        rejected(Entry::Declarations, "/** Doc. */\n# note\nfn f() {}"),
        [format!("SDOC-1 1:1: {unattached}")]
    );
    assert_eq!(
        rejected(
            Entry::Declarations,
            "fn f() {\n    /** In a body. */\n    return 1\n}"
        ),
        [format!("SDOC-1 2:5: {unattached}")]
    );
    assert_eq!(
        rejected(Entry::Declarations, "fn f() {}\n/** At the end. */\n"),
        [format!("SDOC-1 2:1: {unattached}")]
    );
    // The rule lists what can be documented. An import is not in it, nor
    // an `instantiate` declaration.
    assert_eq!(
        rejected(Entry::Declarations, "/** Imports. */\nuse a.b::{c}"),
        [format!("SDOC-1 1:1: {unattached}")]
    );
    assert_eq!(
        rejected(Entry::Declarations, "/** Kept. */\ninstantiate add<i64>"),
        [format!("SDOC-1 1:1: {unattached}")]
    );
    // Each has its own catalogued code.
    let outcome = run(
        Entry::Declarations,
        "/** One. */\n/** Two. */\nfn f() {}\n/** End. */",
    );
    let codes: Vec<&str> = outcome
        .findings
        .iter()
        .map(|finding| finding.code.as_str())
        .collect();
    assert_eq!(codes, ["doc.repeated", "doc.unattached"]);
}

/// SDOC-1: an application header takes the nearest documentation comment.
#[test]
fn application_headers_take_documentation_comments() {
    let application = "application m\nfn f() -> i64 => 1\neval f()\n";
    let documented = format!("/** Runs one thing. */\n{application}");
    assert!(run(Entry::SourceFile, &documented).findings.is_empty());
    let repeated = format!("/** Earlier. */\n{documented}");
    let outcome = run(Entry::SourceFile, &repeated);
    assert_eq!(outcome.findings.len(), 1);
    assert_eq!(outcome.findings[0].code, "doc.repeated");
    assert_eq!(outcome.findings[0].at, "1:1");
}

#[test]
fn native_property_comments_require_whitespace_and_a_property() {
    // SDOC-1: only whitespace may intervene. Repeated or unattached
    // comments are rejected at the comment.
    let text = concat!(
        "native type Thing {\n",
        "    /** Separated. */\n",
        "    # An ordinary comment.\n",
        "    lower: i64\n",
        "    /** Repeated. */\n",
        "    /** The upper limit. */\n",
        "    upper: i64\n",
        "    /** Stranded. */\n",
        "}\n",
        "const next: i64 = 1\n",
    );
    let outcome = run(Entry::Declarations, text);
    assert!(!outcome.has_error_node());
    let findings: Vec<_> = outcome
        .findings
        .iter()
        .map(|finding| {
            assert_eq!(finding.rule, Some("SDOC-1"));
            assert!(finding.catalogued);
            (finding.at.as_str(), finding.code.as_str())
        })
        .collect();
    assert_eq!(
        findings,
        [
            ("2:5", "doc.unattached"),
            ("5:5", "doc.repeated"),
            ("8:5", "doc.unattached"),
        ]
    );
}

// ---- TYPE-7 ----

#[test]
fn a_leading_dot_names_a_member_of_the_expected_enum() {
    // TYPE-7: "Where a position expects the enum's type, `.member`
    // names one too: the value of an argument or configuration option of
    // that type, an initializer or result declared with it, an operand
    // compared with it, a `switch` label for a selector of it." The
    // chapter's illustration:
    assert_eq!(
        statements("if side == .buy { return .sell }"),
        "ExprStmt[IfExpr[\"if\" BinaryExpr[NameExpr[\"side\"] \"==\" ImpliedMember[\".\" \"buy\"]] \
         Block[\"{\" ReturnStmt[\"return\" ImpliedMember[\".\" \"sell\"]] \"}\"]]]"
    );
    assert_eq!(
        statements("assert opposite(.buy) == Side.sell"),
        "AssertStmt[\"assert\" BinaryExpr[CallExpr[NameExpr[\"opposite\"] \
         ArgList[\"(\" Arg[ImpliedMember[\".\" \"buy\"]] \")\"]] \"==\" \
         MemberExpr[NameExpr[\"Side\"] \".\" \"sell\"]]]"
    );
    // "in a `switch` on a `Side`, `case .buy:` takes it from the
    // selector."
    assert_eq!(
        statements("switch side {\n    case .buy:\n        step()\n}"),
        "SwitchStmt[\"switch\" NameExpr[\"side\"] \"{\" SwitchCase[\"case\" ImpliedMember[\".\" \"buy\"] \":\" \
         ExprStmt[CallExpr[NameExpr[\"step\"] ArgList[\"(\" \")\"]]]] \"}\"]"
    );
    // An argument by name, an initializer, a sequence.
    for text in [
        "place(side: .buy, size: 1)",
        "let side: Side = .buy",
        "let sides: list<Side> = [.buy, .sell]",
    ] {
        assert!(statements(text).contains("ImpliedMember["), "{text}");
    }
    // LEX-9: a type's reserved name is a member name, so the division
    // policy `.error` is one: "`a /{zero: .ieee} b`" (EXPR-10).
    assert_eq!(
        statements("a /{zero: .error} b"),
        "ExprStmt[BinaryExpr[NameExpr[\"a\"] \"/\" \
         OperatorConfig[\"{\" ConfigArg[\"zero\" \":\" ImpliedMember[\".\" \"error\"]] \"}\"] NameExpr[\"b\"]]]"
    );
    // After an operand a `.` reaches into it, on the same line or the
    // next (LEX-5): no statement begins with `.member`.
    assert_eq!(
        statements("let side = quote\n    .side"),
        "LocalDecl[\"let\" \"side\" \"=\" MemberExpr[NameExpr[\"quote\"] \".\" \"side\"]]"
    );
    assert_eq!(
        rejected(Entry::Statements, "step()\n\n.buy"),
        ["- 3:1: expected a statement, found `.`"]
    );
    assert_eq!(
        rejected(Entry::Statements, "let x = .5"),
        ["- 1:10: expected a member name, found `5`"]
    );
}

#[test]
fn error_is_reserved_and_still_constructs_and_names_a_member() {
    // `error` is a hard reserved word: the type, and no name.
    assert_eq!(
        statements("let x: error = failed"),
        "LocalDecl[\"let\" \"x\" \":\" ErrorType[\"error\"] \"=\" NameExpr[\"failed\"]]"
    );
    // LEX-10: "`error(message: text)` a constructor despite `error`
    // being so" (ERR-4).
    assert_eq!(
        statements("error(message: \"bad\", code: \"x.y\")"),
        "ExprStmt[TypeCall[\"error\" ArgList[\"(\" Arg[\"message\" \":\" Literal[\"\\\"bad\\\"\"]] \",\" \
         Arg[\"code\" \":\" Literal[\"\\\"x.y\\\"\"]] \")\"]]]"
    );
    // LEX-9: `.error` is a member, as ERR-3 and ERR-7 name it.
    assert_eq!(
        statements("outcome.error"),
        "ExprStmt[MemberExpr[NameExpr[\"outcome\"] \".\" \"error\"]]"
    );
    // And an enum may declare a member of that name, or of any type's
    // name, which `.error` then names (TYPE-7).
    assert_eq!(
        declarations("enum ZeroPolicy { ieee, nan, error = 3 }"),
        "EnumDecl[\"enum\" \"ZeroPolicy\" \"{\" EnumMember[\"ieee\"] \",\" EnumMember[\"nan\"] \",\" \
         EnumMember[\"error\" \"=\" Literal[\"3\"]] \"}\"]"
    );
    declarations("enum Kind { list, date, str }");
    // An enum's own name is not a member name.
    assert!(!rejected(Entry::Declarations, "enum error { a }").is_empty());
}

// ---- FN-15 ----

/// FN-15: "A value function ... may mark a parameter `var`". The
/// grammar has `"var", IDENTIFIER, ":", value_type`: no default, and no
/// pack.
#[test]
fn a_var_parameter_is_a_mark_a_name_and_a_type() {
    assert_eq!(
        declarations("const fn bump(var count: i64, by: i64) {}"),
        "FnDecl[\"const\" \"fn\" \"bump\" ParamList[\"(\" \
         Param[\"var\" \"count\" \":\" ScalarType[\"i64\"]] \",\" \
         Param[\"by\" \":\" ScalarType[\"i64\"]] \")\"] Block[\"{\" \"}\"]]"
    );
    declarations("native const fn append<V>(var values: list<V>, item: V)");
    // `var` is a keyword, and is no parameter's name.
    assert!(!rejected(Entry::Declarations, "const fn f(var: i64) {}").is_empty());
    assert_eq!(
        rejected(Entry::Declarations, "const fn f(var count: i64 = 1) {}"),
        ["- 1:27: expected `,` or `)`, found `=`"]
    );
    assert!(!rejected(Entry::Declarations, "const fn f(var rest: ...i64) {}").is_empty());
    assert!(!rejected(Entry::Declarations, "const fn f(const var count: i64) {}").is_empty());
}

// ---- FN-16, TYPE-12 ----

/// FN-16: "A node (FN-2, NATIVE-3) may mark a temporal parameter `ref`,
/// `ref low: f64`, and its result, `-> ref f64`." The grammar has
/// `[ "ref" ], IDENTIFIER, ":", type, [ "=", const_expression ]` and
/// `"->", [ "ref" ], type`: the mark stands before the name, and before
/// the result's type, each a token of the node it marks.
#[test]
fn ref_marks_a_parameter_and_a_result() {
    assert_eq!(
        declarations("fn pick(flag: bool, ref low: f64) -> ref f64 => low"),
        "FnDecl[\"fn\" \"pick\" ParamList[\"(\" \
         Param[\"flag\" \":\" ScalarType[\"bool\"]] \",\" \
         Param[\"ref\" \"low\" \":\" ScalarType[\"f64\"]] \")\"] \
         ReturnType[\"->\" \"ref\" ScalarType[\"f64\"]] \
         ArrowBody[\"=>\" NameExpr[\"low\"]]]"
    );
    // A default is read after one, as the production has it; which
    // functions take the mark is for the analyser.
    declarations("fn f(ref low: f64 = 1.0) -> ref f64 => low");
    declarations("native fn route<T>(idx: i64, ref items: list<T, 3>) -> ref T");
    // "A `ref` parameter is neither `const` nor a pack": no `const` and
    // no `...` is read after the mark.
    assert!(!rejected(Entry::Declarations, "fn f(ref rest: ...f64) {}").is_empty());
    assert!(!rejected(Entry::Declarations, "fn f(ref const low: f64) {}").is_empty());
    assert!(!rejected(Entry::Declarations, "fn f(const ref low: f64) {}").is_empty());
    assert!(!rejected(Entry::Declarations, "fn f(ref var low: f64) {}").is_empty());
    // `ref` is a reserved word, and names no parameter (LEX-9).
    assert!(!rejected(Entry::Declarations, "fn f(ref: f64) {}").is_empty());
    // An anonymous function's parameter and result take no mark.
    assert!(!rejected(Entry::Statements, "let f = fn(ref x: f64) => x").is_empty());
    assert!(!rejected(Entry::Statements, "let f = fn(x: f64) -> ref f64 => x").is_empty());
}

/// TYPE-12: "`ref` is no type ... `ref<T>` is not written, so a
/// reference is no element of a collection, field of a struct, key,
/// window value, atomic payload, const value, or target of another
/// reference, and `list<ref<f64>>` and `ref<ref<f64>>` are syntax
/// errors."
#[test]
fn ref_starts_no_type() {
    assert_eq!(
        rejected(Entry::Declarations, "fn f(low: ref<f64>) {}"),
        ["- 1:11: expected a type, found `ref`"]
    );
    for text in [
        "fn f(values: list<ref<f64>>) {}",
        "fn f(ref low: ref<f64>) {}",
        "fn f() -> ref<f64> {}",
        "fn f() -> ref ref f64 {}",
        "struct S { target: ref<f64> }",
    ] {
        assert!(!rejected(Entry::Declarations, text).is_empty(), "{text}");
    }
    assert!(!rejected(Entry::Statements, "let x: ref<f64> = y").is_empty());
}

// ---- LEX-28, TYPE-17 ----

/// LEX-28: a tenor literal is one token, and an expression of its own.
/// TYPE-17: `tenor` is a scalar type, and a reserved word: it names the
/// type and nothing a program declares.
#[test]
fn a_tenor_is_a_literal_and_a_scalar_type() {
    assert_eq!(
        declarations("const fn quarter(lag: tenor = 2B) -> tenor => 3M"),
        "FnDecl[\"const\" \"fn\" \"quarter\" ParamList[\"(\" \
         Param[\"lag\" \":\" ScalarType[\"tenor\"] \"=\" Literal[\"2B\"]] \")\"] \
         ReturnType[\"->\" ScalarType[\"tenor\"]] ArrowBody[\"=>\" Literal[\"3M\"]]]"
    );
    // A list may begin with one.
    declarations("const fn rules() -> list<tenor> => [1W, 1Y6M]");
    assert!(
        !rejected(
            Entry::Declarations,
            "const fn f() -> i64 { let tenor = 1\n return 1 }"
        )
        .is_empty()
    );
}

// ---- TST-13 ----

/// TST-13: "Use the primary range's first character and the EOF
/// position's line for EOF errors." An error for what the end of the
/// file cut short points at the end of the file, after the blank lines
/// and comments that close it. One for what the end of a line cut short
/// points just after the last token of that line.
#[test]
fn an_error_at_the_end_of_the_file_points_at_the_end_of_the_file() {
    assert_eq!(
        rejected(
            Entry::Declarations,
            "fn open() {\n    step()\n\n# the file ends here\n"
        ),
        ["- 5:1: expected `}`, found end of file"]
    );
    assert_eq!(
        rejected(Entry::Declarations, "fn open() {\n    step()"),
        ["- 2:11: expected `}`, found end of file"]
    );
    assert_eq!(
        rejected(Entry::Declarations, "fn open() ->\n\nfn next() {}\n"),
        ["- 1:13: expected a type, found end of line"]
    );
}

#[test]
fn any_quantifies_a_pack_and_remains_a_scalar_type_elsewhere() {
    // GEN-10: only `any name in` starts the existential quantifier.
    let tree = declarations("operator pick<...Ts>() requires any T in types(Ts) { T == i64 }");
    assert!(tree.contains("ConstraintAny["), "{tree}");
    let tree = declarations("operator pick<T>() requires T == any");
    assert!(tree.contains("ScalarType[\"any\"]"), "{tree}");
    rejected(
        Entry::Declarations,
        "operator pick<...Ts>() requires any T in types(Ts) {}",
    );
}

#[test]
fn bool_generic_terms_compose_with_law_predicates() {
    // GEN-3, GEN-18: bare bool terms, negation, and law calls compose.
    let tree = declarations(
        "operator fold<const law: bool>(f: fn(i64, i64) -> i64) requires law && (!law || associative(f))",
    );
    assert!(tree.contains("ConstraintValue[\"law\"]"), "{tree}");
    assert!(tree.contains("ConstraintCall["), "{tree}");
    declarations("operator fold<T>(f: fn(T, T) -> T) requires commutative(f)");
}

#[test]
fn pack_spreads_are_distinct_from_written_arguments() {
    // FN-19: a spread may stand among positional and named arguments.
    let read = run(Entry::Statements, "f(...(args), 2, item: 3, ...kwargs)");
    assert!(read.findings.is_empty(), "{}", read.report);
    let tree = read.outline();
    assert!(
        tree.contains(r#"PackSpreadArg["..." ParenExpr["(" NameExpr["args"] ")"]]"#),
        "{tree}"
    );
    assert!(
        tree.contains(
            r#"Arg["item" ":" Literal["3"]] "," PackSpreadArg["..." NameExpr["kwargs"]]"#
        ),
        "{tree}"
    );
    rejected(Entry::Statements, "f(...)");
    rejected(Entry::Statements, "f(item: ...kwargs)");
}

/// TYPE-18, GEN-13: the query is one expression, in a requirement as in a body.
#[test]
fn type_queries_have_one_form_in_a_requirement_and_a_body() {
    let tree = statements("let kind = type(f(1 + 2))");
    assert!(tree.contains("TypeOfExpr["), "{tree}");
    assert!(tree.contains("CallExpr["), "{tree}");
    let tree = declarations("const fn f<const N: i64>() requires type(N) in {i64, f64} {}");
    assert!(tree.contains("ConstraintRelation[TypeOfExpr["), "{tree}");
    assert!(!tree.contains("CallExpr[NameExpr[\"type\"]"), "{tree}");
    let tree = declarations(
        "const fn f<const N: i64>() requires (type(N) in {i64, f64}) && check(type(N)) {}",
    );
    assert!(tree.contains("ConstraintRelation[TypeOfExpr["), "{tree}");
    assert!(
        tree.contains("ConstraintCall[\"check\" \"(\" TypeOfExpr["),
        "{tree}"
    );
    rejected(Entry::Statements, "let kind = type()");
    rejected(Entry::Statements, "let kind = type(1, 2)");
}

/// LEX-10, TYPE-18: type-name reservation is semantic; Type remains an
/// identifier in value, callable, parameter, member and label positions.
#[test]
fn type_is_contextual_in_value_and_member_positions() {
    for text in [
        "struct Type { count: i64 }",
        "enum Type { member }",
        "fn Type(value: i64) -> i64 => value",
        "fn value(Type: i64) -> i64 => Type",
        "const Type: i64 = 1",
        "struct Record { Type: Type }",
        "enum Choice { Type }",
    ] {
        declarations(text);
    }
    statements("let Type = Record(Type: Kind.Type)\nlet selected = Type.Type");
    statements("let t: Type = type(42)\nlet nested = type(type(t))");
    statements("let type = 1\nRecord(type: type)");
}

// ---- ERR-16 ----

#[test]
fn an_errors_block_holds_string_codes() {
    // ERR-16: "one or more string literals, each a code". A comma may
    // trail, and a line break may follow `{`, each comma and the last code.
    assert_eq!(
        declarations("errors { \"order.lot\", \"order.price\" }"),
        "ErrorCodesDecl[\"errors\" \"{\" ErrorCode[\"\\\"order.lot\\\"\"] \",\" \
         ErrorCode[\"\\\"order.price\\\"\"] \"}\"]"
    );
    same_tree(
        Entry::Declarations,
        "errors {\n    \"order.lot\",\n    \"order.price\",\n}",
        "errors { \"order.lot\", \"order.price\", }",
    );
    // SDOC-1: a documentation comment documents the code it precedes,
    // so it is not reported as documenting nothing (`doc.unattached`).
    declarations("errors {\n    /** A lot. */\n    \"order.lot\",\n}");
}

#[test]
fn an_errors_block_holds_a_code() {
    // ERR-16: `errors { }` "rejects as syntax": a block holds a code.
    let found = rejected(Entry::Declarations, "errors { }");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].starts_with("ERR-16 1:10: expected an error code"),
        "{found:?}"
    );
    // What is no string literal is no code.
    rejected(Entry::Declarations, "errors { order }");
    rejected(Entry::Declarations, "errors { \"a\" \"b\" }");
    rejected(Entry::Declarations, "errors { , }");
}

#[test]
fn errors_is_a_name_except_where_a_block_begins() {
    // LEX-10, ERR-16: "`errors` ... begins this block where it begins a
    // top-level item and `{` follows, and is an ordinary identifier
    // everywhere else."
    statements("let errors = quantity % 100");
    statements("errors = errors + 1");
    declarations("fn errors(value: i64) -> i64 => value");
    declarations("fn f(errors: i64) -> i64 => errors");
    declarations("const errors: i64 = 1");
    declarations("struct Report { errors: i64 }");
    declarations("errors(1)");
    // ERR-16, UNIT-14: in an application, a top-level `errors{` line is the
    // error-codes block, never a store statement with options.
    assert_eq!(
        accepted(
            Entry::SourceFile,
            "application app\nerrors{\"app.code\"}\nfn f() -> i64 => 1\nrun f()"
        ),
        "ApplicationDecl[\"application\" ModulePath[\"app\"]] \
         ErrorCodesDecl[\"errors\" \"{\" ErrorCode[\"\\\"app.code\\\"\"] \"}\"] \
         FnDecl[\"fn\" \"f\" ParamList[\"(\" \")\"] ReturnType[\"->\" ScalarType[\"i64\"]] ArrowBody[\"=>\" Literal[\"1\"]]] \
         RunStmt[RunExpr[\"run\" CallExpr[NameExpr[\"f\"] ArgList[\"(\" \")\"]]]]"
    );
}

#[test]
fn an_errors_block_stands_among_declarations_not_in_a_test() {
    // ERR-16: "at any place among that file's declarations".
    declarations("fn f() -> i64 => 1\nerrors { \"a.b\" }\nfn g() -> i64 => 2");
    // ERR-16, TST-1: "a test declares none".
    let found = rejected(Entry::Declarations, "test {\n    errors { \"a.b\" }\n}");
    assert!(found[0].starts_with("TST-1 "), "{found:?}");
    // It is not exported: `export` takes a declaration of a name.
    rejected(Entry::Declarations, "export errors { \"a.b\" }");
}

/// GEN-14, EXPR-1 and EXPR-2: the retained comparison must group just
/// like a directly written comparison. Both forks keep the same bytes.
#[test]
fn comparison_forks_end_at_the_first_common_expression() {
    use hgl_parser::{HasSpan, outline};
    let cases = [
        ("f(a<b,c>(d))", "f(a < b,c > (d))"),
        ("x + a<b>(c) * y", "x + a < b > (c) * y"),
        ("-a<b>(c).v", "-a < b > (c).v"),
        ("x <= a<b>(c)", "x <= a < b > (c)"),
        ("(a<b,c>(d))", "(a < b,c > (d))"),
        ("[x, a<b,c>(d), y]", "[x, a < b,c > (d), y]"),
        ("f(x, -a<b,c>(d) + y, z)", "f(x, -a < b,c > (d) + y, z)"),
        ("a<b>(c)[i]", "a < b > (c)[i]"),
        ("lib::a<b>(c)", "lib::a < b > (c)"),
        // FN-10: the arrow stops before the comma.
        ("f(fn(x) => x<b,c>(d))", "f(fn(x) => x < b,c > (d))"),
        ("(fn(x) => a<b,c>(d))", "(fn(x) => a < b,c > (d))"),
        ("[fn(x) => a<b,c>(d)]", "[fn(x) => a < b,c > (d)]"),
        // EXPR-9, CTRL-10: the same braces can hold a block or set.
        ("{ a<b,c>(d) }", "{ a < b,c > (d) }"),
    ];
    for (written, spaced) in cases {
        let parsed = run(
            Entry::Statements,
            &format!("let answer = flag && {written} == true\n"),
        );
        assert!(parsed.findings.is_empty(), "{}", parsed.report);
        let run = parsed
            .tree
            .descendants()
            .find(|n| n.kind() == SyntaxKind::UndecidedConstructor)
            .unwrap();
        let fork = parsed.comparisons.fork(&run).unwrap();
        assert_eq!(fork.constructor.text().to_string(), written);
        assert_eq!(fork.comparison.text().to_string(), written);
        assert_eq!(fork.comparison.span(), fork.constructor.span());
        assert_eq!(
            format!("ExprStmt[{}]", outline(&fork.comparison)),
            statements(spaced),
            "{written}"
        );
    }
}

/// GEN-14: only retain a comparison if it fits the enclosing grammar.
#[test]
fn angle_readings_respect_the_expression_slot() {
    for source in [
        // TYPE-16, EXPR-10, EXPR-9, TST-4: no unlabelled next entry.
        "delta<Row>(flag:a<b,c>(d))",
        "f{opt:a<b,c>(d)}()",
        "[1:a<b,c>(d)]",
        "{key:a<b,c>(d)}",
        "assert raises(a<b,c>(d)) {}",
        // EXPR-16: both bounds stop at additive expressions.
        "for i in 0..<a<b>(c) {}",
        "for i in a<b>(c) + 1..<10 {}",
    ] {
        let tree = statements(source);
        assert!(tree.contains("TypedConstructor"), "{tree}");
        assert!(!tree.contains("UndecidedConstructor"), "{tree}");
    }
    for source in [
        // GEN-3, FN-8: additive operands and parameter defaults.
        "fn f() requires a<b>(c) == true {}",
        "fn f() requires pred(a<b,c>(d)) {}",
        "fn f(v:i64 = a<b,c>(d)) {}",
        "fn f{v:i64 = a<b,c>(d)}() {}",
    ] {
        let tree = declarations(source);
        assert!(tree.contains("TypedConstructor"), "{tree}");
    }
    // EXPR-16, GEN-14c: the shorter call would put a comparison in
    // the upper bound. Only parentheses admit that reading.
    for (source, allowed) in [
        ("for i in 0..<f<n<3>() >(y) {}", false),
        ("for i in 0..<(f<n<3>() >(y)) {}", true),
    ] {
        let parsed = run(Entry::Statements, source);
        assert!(parsed.findings.is_empty(), "{}", parsed.report);
        let inner = parsed
            .tree
            .descendants()
            .find(|node| node.kind() == SyntaxKind::TypedConstructor && node.text() == "n<3>()")
            .expect("nested call");
        assert_eq!(
            parsed.comparisons.fork(&inner).is_some(),
            allowed,
            "{source}"
        );
    }
    // Parentheses reset the grammar. A plain iterable is unrestricted.
    for source in ["for i in 0..<(a<b>(c)) {}", "for i in a<b>(c) {}"] {
        assert!(statements(source).contains("UndecidedConstructor"));
    }
}

/// GEN-14, EXPR-9: an entry's colon rules out the reading that
/// exposes a comma, even if several other comparisons lead to it.
#[test]
fn pair_restricts_only_the_run_that_splits() {
    let parsed = run(
        Entry::Statements,
        "let answer = {1:a<b<c<d,e>(f)>(g)>(h)}\n",
    );
    assert!(parsed.findings.is_empty(), "{}", parsed.report);
    let mut root = parsed.tree;
    for name in ["a", "b"] {
        let run = root
            .descendants()
            .find(|n| n.kind() == SyntaxKind::UndecidedConstructor)
            .unwrap();
        assert!(run.text().to_string().starts_with(name));
        root = parsed.comparisons.fork(&run).unwrap().comparison;
    }
    assert!(
        root.descendants()
            .any(|n| n.kind() == SyntaxKind::TypedConstructor && n.text() == "c<d,e>(f)")
    );
    assert!(
        !root
            .descendants()
            .any(|n| n.kind() == SyntaxKind::UndecidedConstructor)
    );
}

/// GEN-14c: at the current generic nesting level a bare greater-than
/// closes an argument list. Parentheses admit the comparison trial.
/// EXPR-16 and GEN-3 restrict only the outer additive expression.
#[test]
fn angle_readings_inside_generic_arguments_keep_their_delimiter() {
    for source in [
        "f(outer<A<b<1,2>(E)>(F)>(5))",
        "for i in 0 ..< outer<i64,A<1>(2)>(3) {}",
        "fn read<const N:i64>() requires outer<i64,A<1>(2)>(N) == 3 {}",
    ] {
        let parse = |text: &str| {
            if source.starts_with("fn ") {
                declarations(text)
            } else {
                statements(text)
            }
        };
        let bare = parse(source);
        assert!(bare.contains("TypedConstructor[\"A\""), "{bare}");
        let grouped = source
            .replace("A<b<1,2>(E)>(F)", "(A<b<1,2>(E)>(F))")
            .replace("A<1>(2)", "(A<1>(2))");
        let grouped = parse(&grouped);
        assert!(grouped.contains("UndecidedConstructor[\"A\""), "{grouped}");
    }
}

// ---- FN-20 ----

/// The declarations of FN-20's accepted fragment.
const EXPECT_FRAGMENT: &str = r#"const fn rounded{places: i64 = 2}(value: f64) -> f64
    expect places >= 0 raises "numeric.out_of_range"
    expect places <= 15 raises "numeric.out_of_range"
{
    return value
}

fn clipped(price: f64, floor: f64, const scale: f64 = 1.0) -> f64
    expect scale > 0.0 raises "numeric.out_of_range"
    expect floor >= 0.0 raises "order.floor"
    expect price >= 0.0 raises "order.price"
{
    when modified(price) {
        if price < floor { return floor * scale }
        return price * scale
    }
}

fn floored(price: f64, floor: f64?) -> f64
    expect floor != null raises "order.floor"
{
    when modified(price) && valid(price) { return price }
}

const fn stepped(step: i64) -> result<i64, error>
    expect step > 0 raises "numeric.out_of_range"
{
    return ok(step)
}

native const fn allowed(lot: i64) -> bool

const fn sized(lot: i64) -> i64
    expect lot > 0 raises "numeric.out_of_range"
    expect allowed(lot) raises "order.lot"
{
    return lot
}
"#;

#[test]
fn a_declaration_states_what_it_expects_of_a_call() {
    // FN-20: "A function or a candidate may state, after its signature
    // and its `requires`, what it expects of a call ... any number of
    // lines." Each line is a clause of the function's declaration.
    let outcome = run(Entry::Declarations, EXPECT_FRAGMENT);
    assert_eq!(outcome.findings, [], "{}", outcome.report);
    let clauses: Vec<usize> = outcome
        .tree
        .children()
        .filter(|item| item.kind() == SyntaxKind::FnDecl)
        .map(|function| {
            function
                .children()
                .filter(|part| part.kind() == SyntaxKind::ExpectClause)
                .count()
        })
        .collect();
    assert_eq!(clauses, [2, 3, 1, 1, 2]);
    assert_eq!(
        declarations("const fn f(x: i64) -> i64 expect x > 0 raises \"numeric.out_of_range\" => x"),
        "FnDecl[\"const\" \"fn\" \"f\" ParamList[\"(\" Param[\"x\" \":\" ScalarType[\"i64\"]] \")\"] \
         ReturnType[\"->\" ScalarType[\"i64\"]] \
         ExpectClause[\"expect\" BinaryExpr[NameExpr[\"x\"] \">\" Literal[\"0\"]] \"raises\" \
         \"\\\"numeric.out_of_range\\\"\"] \
         ArrowBody[\"=>\" NameExpr[\"x\"]]]"
    );
    // After a `requires`, and on an `impl` candidate (GEN-4).
    declarations(
        "const fn g<T>(x: T) -> T\n    requires T in {i64}\n    \
         expect x > 0 raises \"c\"\n{\n    return x\n}",
    );
    declarations("impl const fn add(x: i64, y: i64) -> i64\n    expect y > 0 raises \"c\"\n=> x");
    // LEX-5: a blank line ends the declaration's header.
    rejected(
        Entry::Declarations,
        "const fn f(x: i64) -> i64\n\n    expect x > 0 raises \"c\"\n=> x",
    );
}

#[test]
fn expect_is_a_name_except_where_a_clause_begins() {
    // LEX-10, FN-20: "`expect` is a contextual name: it begins a clause
    // only here, and is an ordinary identifier everywhere else."
    declarations("fn expect(value: i64) -> i64 => value");
    declarations("fn f(expect: i64) -> i64 => expect");
    statements("let expect = 1\nexpect = expect + 1");
    declarations("const expect: i64 = 1");
    declarations("struct Check { expect: i64 }");
    declarations("const fn f(x: i64) -> i64\n    expect expect(x) raises \"c\"\n=> x");
    // UNIT-14: `expect(...)` after a native declaration is a store
    // statement of the file, and no clause.
    declarations("native fn f(x: i64) -> i64\nexpect(1)");
}

#[test]
fn an_expect_line_lists_its_code() {
    // FN-20: "a line that lists none is incomplete
    // (`syntax.expected_token`)".
    let found = rejected(
        Entry::Declarations,
        "const fn f(x: i64) -> i64\n    expect x > 0\n{\n    return x\n}",
    );
    assert!(
        found[0].starts_with("FN-20 2:17: expected `raises` and the code the line lists"),
        "{found:?}"
    );
    let found = rejected(
        Entry::Declarations,
        "const fn f(x: i64) -> i64\n    expect x > 0 raises\n{\n    return x\n}",
    );
    assert!(found[0].contains("expected a string literal"), "{found:?}");
    let found = rejected(
        Entry::Declarations,
        "const fn f(x: i64) -> i64\n    expect x > 0 raises code\n{\n    return x\n}",
    );
    assert!(found[0].contains("expected a string literal"), "{found:?}");
    rejected(
        Entry::Declarations,
        "const fn f(x: i64) -> i64 expect\n=> x",
    );
}

#[test]
fn a_declaration_with_no_body_takes_no_expect() {
    // FN-20: "A declaration with no body, an operator's or a native one,
    // takes no `expect`."
    let found = rejected(
        Entry::Declarations,
        "operator bump(x: i64) -> i64\n    expect x > 0 raises \"c\"",
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].starts_with("FN-20 2:5: an operator's declaration takes no `expect`"),
        "{found:?}"
    );
    let found = rejected(
        Entry::Declarations,
        "native const fn allowed(lot: i64) -> bool expect lot > 0 raises \"c\"",
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].starts_with("FN-20 1:43: a native declaration takes no `expect`"),
        "{found:?}"
    );
}

#[test]
fn a_parenthesised_condition_on_a_declaration_with_no_body_is_a_clause() {
    // FN-20, LEX-27: `expect (x > 0) raises ...` on the line after an
    // operator is a clause, which it takes none of; `expect(1)`, its `(`
    // directly after the name, is a call.
    let found = rejected(
        Entry::Declarations,
        "operator bump(x: i64) -> i64\nexpect (x > 0) raises \"c\"",
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].starts_with("FN-20 2:1: an operator's declaration takes no `expect`"),
        "{found:?}"
    );
    declarations("operator bump(x: i64) -> i64\nexpect(1)");
    // r22: with `raises` after it, `expect(x > 0)` on its own line is a
    // clause too, after an operator and after a native declaration.
    for (source, what) in [
        (
            "operator bump(x: i64) -> i64\nexpect(x > 0) raises \"c\"",
            "an operator's declaration",
        ),
        (
            "native const fn allowed(lot: i64) -> bool\nexpect(lot > 0) raises \"c\"",
            "a native declaration",
        ),
    ] {
        let found = rejected(Entry::Declarations, source);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].starts_with(&format!("FN-20 2:1: {what} takes no `expect`")),
            "{found:?}"
        );
    }
    declarations("operator bump(x: i64) -> i64\nexpect(1)\nexpect(2)");
    // r22 round 3, LEX-5: a condition that goes on across a line break,
    // at a leading `&&` or after a trailing one, is still the clause.
    // r22 round 4, EXPR-10: a named operator configuration waits for its
    // right operand on the next line too.
    for source in [
        "operator bump(x: i64) -> i64\nexpect(x > 0)\n    && x < 10 raises \"c\"",
        "operator bump(x: i64) -> i64\nexpect(x > 0) &&\n    x < 10 raises \"c\"",
        "operator bump(x: f64) -> f64\nexpect(x) /{zero: .ieee}\n    2.0 > 0.0 raises \"c\"",
    ] {
        let found = rejected(Entry::Declarations, source);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].starts_with("FN-20 2:1: an operator's declaration takes no `expect`"),
            "{found:?}"
        );
    }
    // A blank line ends the store call before a `raises` after it.
    assert!(
        !rejected(
            Entry::Declarations,
            "operator bump(x: i64) -> i64\nexpect(1)\n\nraises \"c\""
        )
        .iter()
        .any(|found| found.contains("takes no `expect`"))
    );
}

/// LEX-10, ERR-8: restart is contextual and the single entry admits a trailing comma.
#[test]
fn capture_configuration() {
    statements("let restart = true\nlet seen = capture{restart: restart,}(share, x)");
    statements("let seen = other{retry: true}(x)");
    for options in ["", "retry: true", "restart: true, restart: false"] {
        let source = format!("let seen = capture{{{options}}}(share, x)");
        rejected(Entry::Statements, &source);
    }
}

#[test]
fn strip_null_in_generic_arguments_depends_on_requires() {
    // LEX-10, GEN-3d, GEN-14a: the same tokens can name a function or a type.
    let value = declarations("struct S { x: Tag<strip_null(one)> }");
    assert!(value.contains("CallExpr["), "{value}");
    let requirement = declarations("struct S<T, U> requires T in {Tag<strip_null(U)>} { x: T }");
    assert!(requirement.contains("StripNullType["), "{requirement}");
}

#[test]
fn field_defaults_stop_before_keyword_member_names() {
    // LEX-5, LEX-9: these names can start a field or continue an expression.
    for (value, name) in [("1", "is"), ("if true { 1 }", "else")] {
        let single = format!("struct S {{ x: i64 = {value}\n{name}: i64 }}");
        let blank = format!("struct S {{ x: i64 = {value}\n\n{name}: i64 }}");
        same_tree(Entry::Declarations, &single, &blank);
        for separator in [": i64 = 2", "= 2"] {
            let prefix = format!("struct S {{ x: i64 = {value}\n{name}");
            same_tree(
                Entry::Declarations,
                &format!("{prefix}{separator} }}"),
                &format!("{prefix}\n{separator} }}"),
            );
        }
        assert_eq!(declarations(&single).matches("StructMember[").count(), 2);
    }
    assert!(statements("x\nis S").contains("IsExpr["));
    assert!(statements("if true { 1 }\nelse { 2 }").contains("\"else\""));
}

#[test]
fn a_missing_initializer_leaves_a_named_function() {
    // UNIT-13, FN-10: the next fn starts a declaration if a name follows it.
    for function in ["fn keep() {}", "const fn keep() {}"] {
        let input = format!("const X: i64 =\n{function}");
        let outcome = run(Entry::Declarations, &input);
        assert_eq!(outcome.findings.len(), 1, "{}", outcome.report);
        assert_eq!(outcome.findings[0].at, "1:15");
        assert_eq!(
            outcome.findings[0].message,
            "expected an expression, found end of line"
        );
        assert!(
            outcome.tree.children().any(|node| {
                node.kind() == SyntaxKind::FnDecl && node.text().to_string().trim() == function
            }),
            "{}",
            outcome.outline()
        );
        assert!(!outcome.outline().contains("FnExpr["));
    }
    // LEX-10: a standalone `const` is still an identifier.
    declarations("const X: i64 =\nconst\nfn keep() {}");
    assert!(declarations("fn make() =>\nfn(x) => x").contains("FnExpr["));
}

#[test]
fn relations_take_full_additive_operands() {
    // GEN-3, EXPR-10, CTRL-10: braces within an operand can belong to a
    // configured call or an arithmetic operand.
    for (right, expected) in [
        ("op{step: 1}(2)", "OperatorConfig["),
        ("{ 1 } + 1", "BinaryExpr[Block["),
        ("{ [1] }[0] + 1", "BinaryExpr[IndexExpr[Block["),
    ] {
        let source = format!("fn f<const N: i64>() requires N == {right} {{}}");
        let tree = declarations(&source);
        assert!(
            tree.contains("ConstraintRelation[") && tree.contains(expected),
            "{tree}"
        );
        assert!(tree.ends_with("Block[\"{\" \"}\"]]"), "{tree}");
    }
    assert!(!declarations("fn f<const N: i64>() requires N == M {}").contains("CallExpr["));
    assert!(
        declarations("fn f<const N: i64>() requires N in { 1, 2 } {}").contains("ConstraintSet[")
    );
}

#[test]
fn blank_lines_leave_stranded_declaration_prefixes() {
    // LEX-5, ERR-10, TST-17: neither marker owns anything past a blank line.
    for (prefix, item, kind) in [
        (
            "@",
            "timeout(5s)\nintegration_test live {}",
            SyntaxKind::StoreStmt,
        ),
        (
            "@",
            "@timeout(5s)\nintegration_test live {}",
            SyntaxKind::TestDecl,
        ),
        (
            "@timeout(5s)",
            "integration_test live {}",
            SyntaxKind::TestDecl,
        ),
        ("export", "integration_test live {}", SyntaxKind::TestDecl),
        ("export", "fn keep() {}", SyntaxKind::FnDecl),
    ] {
        let input = format!("{prefix}\n\n{item}");
        let outcome = run(Entry::Declarations, &input);
        assert!(!outcome.findings.is_empty());
        let mut children = outcome.tree.children();
        assert_eq!(children.next().unwrap().kind(), SyntaxKind::Error);
        let recovered = children.next().unwrap();
        assert_eq!(recovered.kind(), kind);
        assert!(
            recovered
                .text()
                .to_string()
                .trim_start()
                .starts_with(item.lines().next().unwrap())
        );
        assert!(
            outcome
                .findings
                .iter()
                .all(|finding| finding.at.starts_with("1:"))
        );
    }
    accepted(
        Entry::Declarations,
        "@timeout(5s)\nintegration_test live {}",
    );
    accepted(Entry::Declarations, "export\nfn keep() {}");
}

#[test]
fn broken_angle_types_leave_outer_closers_and_parameters() {
    // GEN-3, GEN-17, LEX-8: a missing inner closer or a missing outer
    // angle delimiter does not consume a following parameter.
    for (broken, complete, at, closers) in [
        (
            "list<list<strip_null(T>>",
            "list<list<strip_null(T)>>",
            ">",
            2,
        ),
        ("list<list<Ps[k>>", "list<list<Ps[k]>>", ">", 2),
        ("list<list<i64>", "list<list<i64>, N>", ",", 1),
        ("tuple<list<i64>", "tuple<list<i64>, T>", ",", 1),
    ] {
        let outcome = run(
            Entry::Declarations,
            &format!("fn f(x: {broken}, y: i64) {{}}"),
        );
        assert_eq!(outcome.findings.len(), 1, "{}", outcome.report);
        assert!(
            outcome.findings[0]
                .message
                .contains(&format!("found `{at}`"))
        );
        assert_eq!(outcome.outline().matches("Param[").count(), 2);
        assert_eq!(outcome.outline().matches("\">\"").count(), closers);
        assert!(outcome.outline().contains("Block[\"{\" \"}\"]"));
        accepted(
            Entry::Declarations,
            &format!("fn f(x: {complete}, y: i64) {{}}"),
        );
    }
}

/// EXPR-1, EXPR-21, LEX-10: only the word between operands is an operator.
#[test]
fn membership_binds_as_a_comparison() {
    assert_eq!(
        statements("a + 1 in s == in"),
        r#"ExprStmt[BinaryExpr[BinaryExpr[BinaryExpr[NameExpr["a"] "+" Literal["1"]] "in" NameExpr["s"]] "==" NameExpr["in"]]]"#
    );
    assert_eq!(
        statements("!x in s"),
        r#"ExprStmt[BinaryExpr[UnaryExpr["!" NameExpr["x"]] "in" NameExpr["s"]]]"#
    );
    statements("for in in items { use_item(in) }");
    declarations("const fn f<T>(in: T) -> bool requires T in {i64} => in in {1, 2}");
}

/// LEX-10, GEN-17, EXPR-21: other calls of `arg_keys` supply the collection.
#[test]
fn pack_membership_requires_exactly_one_pack_name() {
    assert!(statements("in in arg_keys(Ps)").contains("PackKeyMembership["));
    assert!(statements("x in arg_keys").contains("BinaryExpr["));
    for arguments in ["", "a, b", "1", "a + b"] {
        let tree = statements(&format!("x in arg_keys({arguments})"));
        assert!(
            tree.contains(r#""in" CallExpr[NameExpr["arg_keys"]"#),
            "{tree}"
        );
    }
}

/// EXPR-21, LEX-5, LEX-26: a leading name starts a new logical line.
#[test]
fn membership_continues_only_on_its_logical_line() {
    use Entry::Statements;
    same_tree(Statements, "day in\nclosed", "day in closed");
    same_tree(Statements, "day \\\nin closed", "day in closed");
    same_tree(Statements, "(day\nin closed)", "(day in closed)");
    same_tree(Statements, "[day\nin closed]", "[day in closed]");
    same_tree(
        Statements,
        "let s = {day\nin closed,}",
        "let s = {day in closed,}",
    );
    // GEN-14, LEX-5: only the generic reading encloses the newline in a list.
    let split = statements("f<day\nin closed>()");
    let plain = statements("f<day in closed>()");
    let argument = plain.strip_prefix("ExprStmt[UndecidedConstructor").unwrap();
    assert_eq!(split, format!("ExprStmt[TypedConstructor{argument}"));
    same_tree(Statements, "(f<day\nin closed>())", "(f<day in closed>())");
    statements("let found = day\nin = closed");
    rejected(Statements, "if day\nin closed { return false }");
    rejected(Statements, "day in\n\nclosed");
}

/// EXPR-10, EXPR-21, CTRL-9: braces after the operator have the usual roles.
#[test]
fn membership_distinguishes_options_from_operands() {
    assert!(statements("x in{strict: true} s").contains("OperatorConfig["));
    for source in [r#"x in {"key": 1}"#, "x in ({key: 1})"] {
        assert!(statements(source).contains("KeyedExpr["));
    }
    statements("if n in ({1, 2}) { return true }");
    rejected(Entry::Statements, "if n in {1, 2} { return true }");
}
