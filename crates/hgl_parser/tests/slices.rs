//! EXPR-35: slices, `x[a:b:c]`, and which reading `a::b` has in brackets.
//!
//! `fixtures/slices/` holds HGL of the specification that is newer than
//! this repository's pin: `examples.slices`, `examples.composition_slices`
//! and the fragment of GEN-19f, as `hgl_spec` has them at `5f14367558c5`,
//! but for the first line of the second, its `eval-run` mark.
//! The corpus test reads them from the chapters once the pin has them.

mod common;

use common::{Outcome, entry_for, run};
use hgl_diagnostics::Diagnostics;
use hgl_lexer::lex;
use hgl_parser::ast::{AstNode, SliceExpr};
use hgl_parser::documentation::parse_examples;
use hgl_parser::{Entry, Limits, SyntaxKind, outline, parse};
use hgl_source::SourceMap;

/// Parses `text`, which the grammar accepts.
fn accepted(entry: Entry, text: &str) -> Outcome {
    let outcome = run(entry, text);
    assert_eq!(outcome.findings, [], "`{text}`\n{}", outcome.report);
    assert!(!outcome.has_error_node(), "`{text}`");
    outcome
}

/// Every slice of `outcome` in source order, the outer of two first, each
/// as its base, begin, end and step. `-` stands for a part left out.
fn slices(outcome: &Outcome) -> Vec<[String; 4]> {
    outcome
        .tree
        .descendants()
        .filter_map(SliceExpr::cast)
        .map(|slice| {
            [slice.base(), slice.begin(), slice.end(), slice.step()]
                .map(|part| part.map_or("-".to_string(), |node| node.text().to_string()))
        })
        .collect()
}

/// The parts of the one slice in the statement `text`.
fn parts(text: &str) -> [String; 4] {
    let found = slices(&accepted(Entry::Statements, text));
    let [slice] = found.as_slice() else {
        panic!("`{text}` has {} slices", found.len());
    };
    slice.clone()
}

/// A file in which `pc` is an import alias, with `body` as the value of a
/// function that has the parameters `xs` and `a`.
fn with_alias(body: &str) -> String {
    format!(
        "module m\n\nuse pricing.curves as pc\n\n\
         const fn f(xs: list<i64>, a: i64) -> i64 => {body}\n"
    )
}

/// The outline of the function body in [`with_alias`].
fn body(text: &str) -> String {
    let outcome = accepted(Entry::SourceFile, &with_alias(text));
    let arrow = outcome
        .tree
        .descendants()
        .find(|node| node.kind() == SyntaxKind::ArrowBody)
        .expect("a body");
    outline(&arrow.children().next().expect("an expression"))
}

/// Each diagnostic of the rejected statement `text`, as
/// `code rule line:column: message`, and the notes of all of them.
fn rejected(text: &str) -> (Vec<String>, String) {
    let outcome = run(Entry::Statements, text);
    let found = outcome
        .findings
        .iter()
        .map(|finding| {
            let rule = finding.rule.unwrap_or("-");
            format!(
                "{} {rule} {}: {}",
                finding.code, finding.at, finding.message
            )
        })
        .collect();
    (found, outcome.report)
}

#[test]
fn every_part_of_a_slice_may_be_left_out() {
    // EXPR-35, condition 1.
    for (text, expected) in [
        ("xs[:]", ["xs", "-", "-", "-"]),
        ("xs[a:]", ["xs", "a", "-", "-"]),
        ("xs[:b]", ["xs", "-", "b", "-"]),
        ("xs[a:b]", ["xs", "a", "b", "-"]),
        ("xs[::]", ["xs", "-", "-", "-"]),
        ("xs[a::]", ["xs", "a", "-", "-"]),
        ("xs[::c]", ["xs", "-", "-", "c"]),
        ("xs[a::c]", ["xs", "a", "-", "c"]),
        ("xs[:b:]", ["xs", "-", "b", "-"]),
        ("xs[a:b:]", ["xs", "a", "b", "-"]),
        ("xs[:b:c]", ["xs", "-", "b", "c"]),
        ("xs[a:b:c]", ["xs", "a", "b", "c"]),
        // `: :` is `::` with the reading as a name left out.
        ("xs[: :]", ["xs", "-", "-", "-"]),
        ("xs[a: :b]", ["xs", "a", "-", "b"]),
        ("xs[-3:-1:-2]", ["xs", "-3", "-1", "-2"]),
        ("xs[10::-2]", ["xs", "10", "-", "-2"]),
        ("xs[a::-1]", ["xs", "a", "-", "-1"]),
        ("xs[n + 1:len(xs) - 1]", ["xs", "n + 1", "len(xs) - 1", "-"]),
        ("f(x)[1:]", ["f(x)", "1", "-", "-"]),
        ("p.row[p.a::b]", ["p.row", "p.a", "-", "b"]),
        ("xs[a<b:c>(d)]", ["xs", "a<b", "c>(d)", "-"]),
        ("xs[\n    1 :\n    3\n]", ["xs", "1", "3", "-"]),
    ] {
        assert_eq!(parts(text), expected, "`{text}`");
    }
}

#[test]
fn the_slices_of_the_owners_program_are_read() {
    for (text, expected) in [
        ("let head = data[:4]", ["data", "-", "4", "-"]),
        ("let back = xs[::-1]", ["xs", "-", "-", "-1"]),
        ("let word = line[2:5]", ["line", "2", "5", "-"]),
    ] {
        assert_eq!(parts(text), expected, "`{text}`");
    }
}

#[test]
fn a_slice_is_a_node_of_its_own() {
    let tree = |text: &str| accepted(Entry::Statements, text).outline();
    assert_eq!(
        tree("xs[1::2]"),
        "Fragment[ExprStmt[SliceExpr[NameExpr[\"xs\"] \"[\" Literal[\"1\"] \"::\" \
         Literal[\"2\"] \"]\"]]]"
    );
    // EXPR-7: without a colon it is an index still.
    assert_eq!(
        tree("xs[1]"),
        "Fragment[ExprStmt[IndexExpr[NameExpr[\"xs\"] \"[\" Literal[\"1\"] \"]\"]]]"
    );
    assert_eq!(
        tree("xs[1:3][0]"),
        "Fragment[ExprStmt[IndexExpr[SliceExpr[NameExpr[\"xs\"] \"[\" Literal[\"1\"] \":\" \
         Literal[\"3\"] \"]\"] \"[\" Literal[\"0\"] \"]\"]]]"
    );
    let both = slices(&accepted(Entry::Statements, "xs[ys[1:]:][::2]"));
    assert_eq!(
        both,
        [
            ["xs[ys[1:]:]", "-", "-", "2"],
            ["xs", "ys[1:]", "-", "-"],
            ["ys", "1", "-", "-"],
        ]
    );
}

#[test]
fn what_stands_before_a_double_colon_in_brackets_decides() {
    // EXPR-35, condition 9. An import alias qualifies the name after it.
    let named = "IndexExpr[NameExpr[\"xs\"] \"[\" \
                 NameExpr[QualifiedName[\"pc\" \"::\" \"b\"]] \"]\"]";
    assert_eq!(body("xs[pc::b]"), named);
    // One that a parameter hides is read as the alias still.
    let hidden = "module m\n\nuse pricing.curves as pc\n\n\
                  const fn f(xs: list<i64>, pc: i64) -> i64 => xs[pc::b]\n";
    assert!(slices(&accepted(Entry::SourceFile, hidden)).is_empty());
    // Any other name begins a slice. Whether it is a parameter, a local, a
    // constant, an enum, a function or nothing is the analyser's to say.
    for name in ["a", "local", "LIMIT", "Side", "helper", "nothing"] {
        assert_eq!(
            body(&format!("xs[{name}::b]")),
            format!(
                "SliceExpr[NameExpr[\"xs\"] \"[\" NameExpr[\"{name}\"] \"::\" \
                 NameExpr[\"b\"] \"]\"]"
            )
        );
    }
    let ends = |text: &str| {
        let found = slices(&accepted(Entry::SourceFile, &with_alias(text)));
        assert_eq!(found.len(), 1, "`{text}`");
        found[0].clone()
    };
    for (text, expected) in [
        // Both readings in one pair of brackets.
        ("xs[pc::b:3]", ["xs", "pc::b", "3", "-"]),
        ("xs[pc::b::2]", ["xs", "pc::b", "-", "2"]),
        ("xs[1:pc::b]", ["xs", "1", "pc::b", "-"]),
        ("xs[a::pc::b]", ["xs", "a", "-", "pc::b"]),
        ("xs[2::pc::b]", ["xs", "2", "-", "pc::b"]),
        // The name need not be all of the begin or the step.
        ("xs[1 + a::b * 2]", ["xs", "1 + a", "-", "b * 2"]),
        ("xs[a::f(1)]", ["xs", "a", "-", "f(1)"]),
        // No name on each side, or a member's name before it.
        ("xs[pc::-1]", ["xs", "pc", "-", "-1"]),
        // How a slice is written whatever the name is.
        ("xs[pc: :b]", ["xs", "pc", "-", "b"]),
        ("xs[(pc)::b]", ["xs", "(pc)", "-", "b"]),
        ("xs[a.pc::b]", ["xs", "a.pc", "-", "b"]),
    ] {
        assert_eq!(ends(text), expected, "`{text}`");
    }
}

#[test]
fn a_delimiter_in_the_brackets_ends_the_reading_as_a_slice() {
    // EXPR-35, condition 9: "outside any parentheses, brackets or braces
    // within them". There `a::b` is a name whatever `a` is (UNIT-2).
    for text in ["xs[(a::b)]", "xs[f(a::b)]", "xs[[a::b]]", "xs[{ a::b }]"] {
        let outcome = accepted(Entry::Statements, text);
        assert!(slices(&outcome).is_empty(), "`{text}`");
        assert!(outcome.outline().contains("QualifiedName"), "`{text}`");
    }
    // And outside brackets altogether.
    let outcome = accepted(Entry::Statements, "let x = a::b");
    assert!(outcome.outline().contains("QualifiedName"));
    // Brackets within brackets begin again.
    assert_eq!(parts("xs[(ys[a::b])]"), ["ys", "a", "-", "b"]);
}

#[test]
fn a_documentation_example_sees_the_aliases_of_its_file() {
    // SDOC-9: an example is parsed apart from the file it stands in.
    let text = "module m\n\nuse pricing.curves as pc\n\n\
                /**\nA note.\n\nExamples:\n    ```hgl\n    let x = xs[pc::b]\n    \
                let y = xs[a::b]\n    ```\n*/\nexport const marker: i64 = 1\n";
    let mut sources = SourceMap::new();
    let file = sources.add("docs.hgl", text).unwrap();
    let mut diagnostics = Diagnostics::new();
    let limits = Limits::default();
    let tokens = lex(&sources, file, &mut diagnostics);
    let entry = Entry::SourceFile;
    let root = parse(&sources, file, &tokens, entry, limits, &mut diagnostics).syntax();
    let examples = parse_examples(&sources, file, &root, limits, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let tree = outline(&examples[0].test);
    assert!(
        tree.contains("QualifiedName[\"pc\" \"::\" \"b\"]"),
        "{tree}"
    );
    assert!(
        tree.contains("NameExpr[\"a\"] \"::\" NameExpr[\"b\"]"),
        "{tree}"
    );
}

#[test]
fn a_slice_is_never_assigned() {
    // EXPR-35, condition 7: the report stands at the first colon.
    for (text, column, colon) in [
        ("xs[1:3] = ys", 5, ":"),
        ("xs[:] = ys", 4, ":"),
        ("xs[1:3] += ys", 5, ":"),
        ("xs[a::b] = ys", 5, "::"),
        ("xs[a::b] *= ys", 5, "::"),
        ("xs[1:3][0] = y", 5, ":"),
        ("p.xs[1:3].name = y", 7, ":"),
        ("xs[0][1:3] = ys", 8, ":"),
    ] {
        let (found, report) = rejected(text);
        assert_eq!(
            found,
            [format!(
                "syntax.expected_token EXPR-35 1:{column}: expected `]`, found `{colon}`"
            )],
            "`{text}`"
        );
        assert!(
            report.contains("a slice is read, and never assigned"),
            "{report}"
        );
    }
    // The statement after it is read as usual.
    let outcome = run(Entry::Statements, "xs[1:3] = ys\nxs[0] = y\n");
    assert_eq!(outcome.findings.len(), 1, "{}", outcome.report);
    assert!(outcome.outline().contains("AssignStmt[IndexExpr["));
    // An element is assigned, also one that an alias's constant selects,
    // and a slice stands in the index of a place and on the right.
    accepted(Entry::Statements, "xs[len(ys[1:])] = ys[1:][0]");
    let assigned = "module m\n\nuse pricing.curves as pc\n\n\
                    fn f() {\n    xs[pc::b] = 1\n}\n";
    let outcome = accepted(Entry::SourceFile, assigned);
    assert!(outcome.outline().contains("AssignStmt[IndexExpr["));
    // A comparison is no assignment.
    accepted(Entry::Statements, "assert xs[1:3] == ys");
}

#[test]
fn a_slice_has_at_most_three_parts() {
    for (text, column, colon) in [
        ("xs[a:b:c:d]", 9, ":"),
        ("xs[a::b:c]", 8, ":"),
        ("xs[a:b::c]", 7, "::"),
        ("xs[:::]", 6, ":"),
    ] {
        let (found, report) = rejected(text);
        assert_eq!(
            found,
            [format!(
                "syntax.expected_token EXPR-35 1:{column}: expected `]`, found `{colon}`"
            )],
            "`{text}`"
        );
        assert!(report.contains("a begin, an end and a step"), "{report}");
    }
    // EXPR-7: brackets hold something, and one thing.
    let (found, _) = rejected("xs[]");
    assert_eq!(
        found,
        ["syntax.expected_token - 1:4: expected an expression, found `]`"]
    );
    let (found, _) = rejected("xs[1:2, 3]");
    assert_eq!(
        found,
        ["syntax.expected_token - 1:7: expected `]`, found `,`"]
    );
}

#[test]
fn the_specifications_slices_parse() {
    // The number of slices each writes, counted by hand.
    for (text, count) in [
        (include_str!("fixtures/slices/slices.hgl"), 15),
        (include_str!("fixtures/slices/composition_slices.hgl"), 8),
        (include_str!("fixtures/slices/candidate.hgl"), 1),
    ] {
        let outcome = accepted(entry_for(text), text);
        assert_eq!(slices(&outcome).len(), count, "{:?}", slices(&outcome));
    }
    // GEN-19f: the declaration, its option and a call that gives it.
    let candidate = accepted(
        Entry::Declarations,
        include_str!("fixtures/slices/candidate.hgl"),
    );
    let tree = candidate.outline();
    assert!(
        tree.starts_with("Fragment[FnDecl[\"impl\" \"const\" \"fn\" \"slice\" ConfigParamList["),
        "{tree}"
    );
    assert!(
        tree.contains("CallExpr[NameExpr[\"slice\"] OperatorConfig["),
        "{tree}"
    );
}

#[test]
fn a_slice_cut_short_anywhere_still_gives_a_tree() {
    // `run` checks that the tree holds the whole text and that each
    // diagnostic points inside it.
    for text in [
        "xs[a:b:c]",
        "xs[a::b] = ys",
        "xs[1:3] += ys[::-1]",
        "xs[pc::b:c] = 1",
    ] {
        for end in 0..=text.len() {
            run(Entry::Statements, &text[..end]);
            // And without the character at `end`.
            let rest = text.get(end + 1..).unwrap_or("");
            run(Entry::Statements, &format!("{}{rest}", &text[..end]));
        }
    }
}
