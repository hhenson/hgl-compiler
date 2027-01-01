//! Parser tests for contextual names, line breaks and recovery.

use super::{Entry, SyntaxKind, declarations, rejected, run, same_tree, statements};

#[test]
fn case_can_start_a_statement_in_a_switch_arm() {
    // LEX-10, CTRL-6: only a complete label ends the arm.
    let tree = declarations(
        "const fn f() -> i64 {\nvar case = 0\nswitch true { case true: case = 1 }\nreturn case\n}",
    );
    assert!(tree.contains(r#"AssignStmt[NameExpr["case"]"#));
    let calls = statements("switch x { case 1: case(2) case (3): case() }");
    assert_eq!(calls.matches("SwitchCase[").count(), 2);
    assert_eq!(calls.matches("CallExpr[").count(), 2);
}

#[test]
fn a_later_switch_label_can_recover_its_missing_colon() {
    // CTRL-6, LEX-10: the second value cannot follow a name in a statement.
    let outcome = run(
        Entry::Statements,
        "switch x { case 1: return 1\ncase 2\nreturn 2 }",
    );
    assert_eq!(outcome.findings.len(), 1, "{}", outcome.report);
    assert_eq!(
        outcome.findings[0].message,
        "expected `:`, found end of line"
    );
    assert_eq!(outcome.outline().matches("SwitchCase[").count(), 2);
}

#[test]
fn contextual_headers_continue_to_the_name_at_file_scope() {
    // LEX-5, LEX-10, GEN-39a, MESH-1.
    for (word, rest) in [
        ("dispatch", "magnitude(sample: atomic<Reading>) -> f64"),
        (
            "mesh",
            "heading<T>(row: T) -> result<str, error> => ok(\"batch\")",
        ),
    ] {
        same_tree(
            Entry::SourceFile,
            &format!("module m\n{word}\n{rest}"),
            &format!("module m\n{word} {rest}"),
        );
        rejected(Entry::SourceFile, &format!("module m\n{word}\n\n{rest}"));
        declarations(&format!("test names {{\n{word}\nstep()\n}}"));
    }
}

#[test]
fn pack_key_membership_obeys_blank_lines() {
    // GEN-17, LEX-5.
    same_tree(
        Entry::Statements,
        "if SECOND in\narg_keys(Ps) { return 1 }",
        "if SECOND in arg_keys(Ps) { return 1 }",
    );
    rejected(
        Entry::Statements,
        "if SECOND in\n\narg_keys(Ps) { return 1 }",
    );
    statements("if (SECOND in\n\narg_keys(Ps)) { return 1 }");
}

#[test]
fn list_recovery_leaves_the_next_named_function() {
    // FN-10, LEX-5.
    let outcome = run(Entry::Declarations, "fn bad(x: i64\nfn keep() {}");
    assert!(!outcome.findings.is_empty());
    assert!(outcome.tree.children().any(|node| {
        node.kind() == SyntaxKind::FnDecl && node.text().to_string().trim() == "fn keep() {}"
    }));
    assert!(statements("apply(\nfn(x) => x)").contains("FnExpr["));
}

#[test]
fn an_encoding_error_keeps_the_prefix_without_parser_reports() {
    // LEX-16: the prefix may end in the middle of a declaration.
    let mut sources = hgl_source::SourceMap::new();
    let file = sources
        .add_bytes("m.hgl", b"module m\nfn f(\xff) {}".to_vec())
        .unwrap();
    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    let parsed = hgl_parser::parse_file(
        &sources,
        file,
        Entry::SourceFile,
        hgl_parser::Limits::DEFAULT,
        &mut diagnostics,
    );
    assert_eq!(parsed.syntax().text().to_string(), "module m\nfn f(");
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(
        diagnostics.as_slice()[0].code.as_str(),
        "syntax.invalid_encoding"
    );
}

#[test]
fn a_date_that_is_none_is_refused_where_a_file_is_read() {
    // LEX-11: `@2026-02-30` has the shape of a date, so only its value is wrong.
    let mut sources = hgl_source::SourceMap::new();
    let text = "module m\nconst d: date = @2026-02-30\n";
    let file = sources.add("m.hgl", text).unwrap();
    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    let limits = hgl_parser::Limits::DEFAULT;
    hgl_parser::parse_file(&sources, file, Entry::SourceFile, limits, &mut diagnostics);
    assert_eq!(diagnostics.len(), 1);
    let found = &diagnostics.as_slice()[0];
    assert_eq!(found.code.as_str(), "date_time.invalid_field");
    assert_eq!(sources.file(file).slice(found.primary.span), "@2026-02-30");
}

#[test]
fn only_closed_documentation_needs_an_attachment() {
    // LEX-2, SDOC-1.
    for (end, code) in [("", "comment.unclosed"), (" */", "doc.unattached")] {
        let outcome = run(Entry::SourceFile, &format!("module m\n/** unfinished{end}"));
        assert_eq!(outcome.findings.len(), 1, "{}", outcome.report);
        assert_eq!(outcome.findings[0].code, code);
    }
}

#[test]
fn a_second_read_into_one_sink_says_nothing_new() {
    // ERR-9: the sink refuses the lexer's repeated report, and the token is
    // still malformed (LEX-2, SDOC-1, LEX-18).
    for (text, code) in [
        ("module m\n/** unfinished", "comment.unclosed"),
        (
            "module m\nconst d: date = @2026-02-29x\n",
            "date_time.malformed",
        ),
    ] {
        let mut sources = hgl_source::SourceMap::new();
        let file = sources.add("m.hgl", text).unwrap();
        let mut diagnostics = hgl_diagnostics::Diagnostics::new();
        for read in 1..=2 {
            let limits = hgl_parser::Limits::DEFAULT;
            hgl_parser::parse_file(&sources, file, Entry::SourceFile, limits, &mut diagnostics);
            let codes: Vec<_> = (diagnostics.as_slice().iter())
                .map(|report| report.code.as_str())
                .collect();
            assert_eq!(codes, [code], "read {read} of {text:?}");
        }
    }
}
