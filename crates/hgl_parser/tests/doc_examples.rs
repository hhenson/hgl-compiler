//! SDOC-9: documentation examples use ordinary test syntax at the source
//! bytes of their comments, including in nested Markdown.

use hgl_diagnostics::{Category, Code, Diagnostics, Severity};
use hgl_lexer::{lex, literal::decode_string};
use hgl_parser::documentation::{Comment, attached, parse_examples};
use hgl_parser::{Entry, HasSpan, Limits, SyntaxKind, SyntaxNode, parse};
use hgl_source::{FileId, SourceMap};

fn parse_file(
    name: &str,
    input: impl Into<String>,
) -> (SourceMap, FileId, SyntaxNode, Diagnostics) {
    let mut sources = SourceMap::new();
    let file = sources.add(name, input).unwrap();
    let mut diagnostics = Diagnostics::new();
    let tokens = lex(&sources, file, &mut diagnostics);
    let parsed = parse(
        &sources,
        file,
        &tokens,
        Entry::SourceFile,
        Limits::DEFAULT,
        &mut diagnostics,
    );
    (sources, file, parsed.syntax(), diagnostics)
}

#[test]
fn runnable_and_shown_fences_keep_their_order_and_code_positions() {
    let input = r#"module demo.docs

/**
A réglage.

Examples:
    > ~~~hgl
    > let label = """
    >café
    > """
    > assert label == "café"
    > ~~~

    ~~~hgl no-run
    This is shown only.
    ~~~

    ```hgl
    assert false
    ```

Notes:
    ~~~hgl
    Another shown example.
    ~~~
*/
export const marker: i64 = 1
"#
    .replace('\n', "\r\n");
    let (sources, file, root, mut diagnostics) = parse_file("docs.hgl", input);
    let owner = root
        .children()
        .find(|node| node.kind() == SyntaxKind::ConstantDecl)
        .unwrap();
    let token = attached(&owner).unwrap();
    let comment = Comment::read(&token);
    let fences = comment.examples();
    let metadata: Vec<_> = fences
        .iter()
        .map(|fence| (fence.position, fence.runnable))
        .collect();
    assert_eq!(
        metadata,
        [
            (Some(1), true),
            (Some(2), false),
            (Some(3), true),
            (None, false)
        ]
    );

    let examples = parse_examples(&sources, file, &root, Limits::DEFAULT, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{:?}", diagnostics.as_slice());
    let assertions: Vec<_> = examples
        .iter()
        .map(|example| {
            let assertion = example
                .test
                .descendants_with_tokens()
                .filter_map(|element| element.into_token())
                .find(|token| token.kind() == SyntaxKind::KwAssert)
                .unwrap();
            assert_eq!(sources.file(file).slice(assertion.span()), "assert");
            (
                example.position,
                sources.file(file).line_col(assertion.span().start).line,
            )
        })
        .collect();
    assert_eq!(assertions, [(1, 11), (3, 19)]);
    // LEX-25: optional Markdown quote padding cannot enter the literal.
    let text_block = examples[0]
        .test
        .descendants_with_tokens()
        .filter_map(|element| element.into_token())
        .find(|token| token.text().starts_with("\"\"\""))
        .unwrap();
    assert_eq!(decode_string(text_block.text()).unwrap(), "café");
}

/// SDOC-3, SDOC-9: outdented fences are prose, even right after a
/// runnable fence. Warn at an `hgl` opener that ends `Examples:`. A
/// heading in the outdented fence is literal (SDOC-7).
#[test]
fn outdented_fences_end_the_examples_section() {
    for (between, prefix, info, expected_heading, warns) in [
        ("", "", "hgl", None, true),
        ("", "> ", "hgl", None, true),
        ("", "  ", "hgl", None, true),
        ("", "", "hgl no-run", None, false),
        ("Some prose.\n\n", "", "hgl", None, false),
        (
            "Returns:\n    A marker.\n\n",
            "",
            "hgl",
            Some("Returns:"),
            false,
        ),
    ] {
        let input = format!(
            "module demo.docs\n\n/**\nA marker.\n\nExamples:\n    ~~~hgl\n    assert true\n    ~~~\n\n{between}{prefix}~~~{info}\n{prefix}Notes:\n{prefix}assert )\n{prefix}~~~\n\nStatus:\n    Current.\n*/\nconst marker: i64 = 1\n"
        );
        let (sources, file, root, mut diagnostics) = parse_file("docs.hgl", input);
        let owner = root
            .children()
            .find(|node| node.kind() == SyntaxKind::ConstantDecl)
            .unwrap();
        let token = attached(&owner).unwrap();
        let comment = Comment::read(&token);
        let sections: Vec<_> = comment.sections().collect();
        assert_eq!(sections[0].heading(), Some("Examples:"));
        assert_eq!(sections[0].text(), "~~~hgl\nassert true\n~~~");
        assert_eq!(sections[1].heading(), expected_heading);
        let prose = &sections[sections.len() - 2];
        assert_eq!(prose.heading(), None);
        assert!(prose.text().contains("Notes:\n"));
        assert_eq!(sections.last().unwrap().heading(), Some("Status:"));

        let fences = comment.examples();
        assert_eq!(fences.len(), 2);
        assert_eq!(fences[0].position, Some(1));
        assert!(fences[0].runnable);
        assert_eq!(fences[1].position, None);
        assert!(!fences[1].runnable);
        let parsed = parse_examples(&sources, file, &root, Limits::DEFAULT, &mut diagnostics);
        assert_eq!(
            diagnostics.as_slice().len(),
            usize::from(warns),
            "{diagnostics:?}"
        );
        if let [warning] = diagnostics.as_slice() {
            assert_eq!(warning.severity, Severity::Warning);
            assert_eq!(warning.category, Category::Parse);
            assert_eq!(warning.code, Code::Local("doc.example_indent"));
            assert_eq!(warning.rule, Some("SDOC-3"));
            assert_eq!(warning.primary.file, file);
            assert_eq!(warning.primary.span.start, fences[1].fence.start);
            assert_eq!(sources.file(file).slice(warning.primary.span), "~~~hgl");
        }
        assert_eq!(parsed.len(), 1);
    }
}

/// SDOC-3, SDOC-9: once an outdented fence ends `Examples:`, each later
/// `hgl` opener warns too, until a heading or prose at the margin.
#[test]
fn every_hgl_fence_an_outdented_fence_displaces_warns() {
    let fence = |margin: &str, info: &str| {
        format!("{margin}~~~{info}\n{margin}assert false\n{margin}~~~\n")
    };
    for margin in ["", "  "] {
        let hgl = fence(margin, "hgl");
        let no_run = fence(margin, "hgl no-run");
        let text = fence(margin, "text");
        let indented = fence("    ", "hgl");
        // The lines under `Examples:`, the fences that run, and the
        // positions among all `hgl` openers of those that warn.
        for (body, runs, warned) in [
            (format!("{no_run}{hgl}"), 0, vec![0]),
            (format!("{text}\n{hgl}"), 0, vec![0]),
            (format!("{no_run}{text}{hgl}"), 0, vec![0]),
            (format!("{hgl}{hgl}"), 0, vec![0, 1]),
            (format!("{indented}{no_run}{hgl}"), 1, vec![1]),
            // The section has ended, so its margin no longer helps.
            (format!("{no_run}{indented}"), 0, vec![0]),
            (format!("{no_run}\nProse.\n\n{hgl}"), 0, vec![]),
            (format!("{no_run}\nReturns:\n    One.\n\n{hgl}"), 0, vec![]),
            (format!("{no_run}\nExamples:\n{indented}"), 1, vec![]),
            // The section's lines before the outdented fence still say
            // what is a fence after it: a list's content is indented
            // further, and an open fence is closed and not opened anew.
            (
                format!("    - Sample\n{no_run}{}", fence("        ", "hgl")),
                0,
                // A fence at the margin ends the list as well, and what
                // follows is indented code, which never ran.
                if margin.is_empty() { vec![] } else { vec![0] },
            ),
            (
                format!("    ~~~~text\n{no_run}    ~~~~\n{indented}"),
                0,
                vec![0],
            ),
            // The outdented opener is text of the fence around it.
            (format!("    ~~~~text\n{hgl}    ~~~~\n"), 0, vec![]),
            // An opener inside another fence is that fence's text.
            (format!("{margin}~~~~text\n{hgl}{margin}~~~~\n"), 0, vec![]),
        ] {
            let input = format!(
                "module demo.docs\n\n/**\nA marker.\n\nExamples:\n{body}*/\nconst marker: i64 = 1\n"
            );
            let openers: Vec<_> = input
                .match_indices("~~~hgl\n")
                .map(|(at, _)| at as u32)
                .collect();
            let (sources, file, root, mut diagnostics) = parse_file("docs.hgl", input);
            let parsed = parse_examples(&sources, file, &root, Limits::DEFAULT, &mut diagnostics);
            assert_eq!(parsed.len(), runs, "{body}");
            let found: Vec<_> = diagnostics
                .as_slice()
                .iter()
                .map(|warning| {
                    assert_eq!(warning.severity, Severity::Warning);
                    assert_eq!(warning.code, Code::Local("doc.example_indent"));
                    assert_eq!(sources.file(file).slice(warning.primary.span), "~~~hgl");
                    warning.primary.span.start
                })
                .collect();
            let expected: Vec<_> = warned.iter().map(|&index| openers[index]).collect();
            assert_eq!(found, expected, "{body}");
        }
    }
}

#[test]
fn malformed_example_is_reported_on_its_line_and_the_next_one_is_read() {
    let input = r#"module demo.docs

/**
Examples:
    ~~~hgl
    assert )
    ~~~
    ~~~hgl
    assert true
    ~~~
*/
const marker: i64 = 1
"#;
    let (sources, file, root, mut diagnostics) = parse_file("broken.hgl", input);
    assert!(diagnostics.is_empty(), "{:?}", diagnostics.as_slice());
    let examples = parse_examples(&sources, file, &root, Limits::DEFAULT, &mut diagnostics);
    assert_eq!(examples.len(), 2);
    assert!(diagnostics.has_errors());
    assert!(
        diagnostics.as_slice().iter().all(|diagnostic| {
            diagnostic.primary.file == file
                && sources
                    .file(file)
                    .line_col(diagnostic.primary.span.start)
                    .line
                    == 6
        }),
        "{:?}",
        diagnostics.as_slice()
    );
}

#[test]
fn a_fence_must_be_one_complete_test_body() {
    let input = r#"module demo.docs

/**
Examples:
    ~~~hgl
    }
    test another {
        assert true
    ~~~
    ~~~hgl
    let closing_brace = "}"
    assert closing_brace == "}"
    ~~~
*/
const marker: i64 = 1
"#;
    let (sources, file, root, mut diagnostics) = parse_file("early-close.hgl", input);
    let examples = parse_examples(&sources, file, &root, Limits::DEFAULT, &mut diagnostics);
    assert_eq!(examples.len(), 1);
    assert_eq!(examples[0].position, 2);
    let [diagnostic] = diagnostics.as_slice() else {
        panic!("{diagnostics:?}");
    };
    assert!(diagnostics.has_errors());
    assert_eq!(diagnostic.primary.file, file);
    assert_eq!(sources.file(file).slice(diagnostic.primary.span), "}");
    assert_eq!(
        sources
            .file(file)
            .line_col(diagnostic.primary.span.start)
            .line,
        6
    );
}

#[test]
fn implicit_fence_maps_missing_brace_to_the_end_of_code() {
    // SDOC-7/9: the synthetic test's EOF follows the last code character.
    for label in ["café", "cafe"] {
        for close in ["", "\n    }"] {
            let code = format!("assert true # {label}");
            let input = format!(
                "module m\n/**\nExamples:\n    ~~~hgl\n    if true {{\n        {code}{close}\n*/\nconst X: i64 = 1"
            );
            let end = (input.find(&code).unwrap() + code.len()) as u32;
            let (sources, file, root, mut diagnostics) = parse_file("docs.hgl", input);
            parse_examples(&sources, file, &root, Limits::DEFAULT, &mut diagnostics);
            if close.is_empty() {
                let [report] = diagnostics.as_slice() else {
                    panic!("expected one missing-brace diagnostic");
                };
                assert_eq!(report.primary.span, hgl_source::Span::empty(end));
                assert_eq!(sources.file(file).slice(report.primary.span), "");
            } else {
                assert!(!diagnostics.has_errors());
            }
        }
    }
}
