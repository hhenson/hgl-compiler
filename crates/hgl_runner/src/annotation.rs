//! Reads `# expect-error` annotations (TST-12).
//!
//! ```text
//! # expect-error(type, "rolling_window.size_kind")
//! fn invalid(value: rolling_window<f64, 5m, 3>) { when {} }
//! ```
//!
//! An annotation is a line comment, alone on its line, of the form
//!
//! ```text
//! expect_error = "#", gap, "expect-error", "(", gap, error_category, gap, ",",
//!                gap, STRING_LITERAL, gap, ")", gap ;
//! gap = { ? U+0020 or U+0009 ? } ;
//! ```
//!
//! It says that the next line of source that is not itself an annotation
//! is rejected, with that category and code. Where that line begins with
//! the documentation comment of a declaration, the line meant is the one
//! the declaration begins on. The production gives the
//! characters of the comment, not tokens: the lexer has made the whole
//! comment one token, and this module reads inside it.

use std::collections::HashMap;

use hgl_diagnostics::{Category, Location, catalogue};
use hgl_lexer::literal::decode_string;
use hgl_parser::documentation::attached;
use hgl_parser::{HasSpan, SyntaxKind, SyntaxNode, SyntaxToken};
use hgl_source::{FileId, SourceFile, Span};

use crate::Problem;

/// A text block, block comment or documentation comment of one file,
/// paired with the line a diagnostic inside it is matched at (TST-13).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MatchRegion {
    /// Bytes covered by the token in its file.
    pub span: Span,
    /// The 0-based line a diagnostic inside this token is matched at:
    /// the declaration's first line for a documentation comment where
    /// TST-12 sends an annotation there, and the token's own first line
    /// otherwise.
    pub line: usize,
    /// True when the end of the file left this token unclosed, so the
    /// EOF position is inside it (TST-13).
    pub unclosed: bool,
}

/// One annotation: what it expects and which line it expects it on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expectation {
    /// The category expected.
    pub category: Category,
    /// The code expected. It is in the catalogue under that category, or,
    /// under `constraint`, an accepted code of the module (TST-12).
    pub code: String,
    /// Where the annotation is written.
    pub at: Location,
    /// The line the annotation applies to, counted from 0: the next line
    /// of its file that is not an annotation or, where that line begins
    /// with a declaration's documentation comment, the declaration's
    /// first line.
    pub line: usize,
}

/// What a line comment is.
#[derive(Debug, PartialEq, Eq)]
enum Comment {
    /// An ordinary comment.
    Plain,
    /// An annotation, with its category and code.
    Annotation(Category, String),
    /// A comment that begins `expect-error` and is not an annotation:
    /// invalid metadata (TST-12), with what is wrong.
    Invalid(String),
}

/// Reads the annotations and diagnostic match regions of one file, in
/// source order. What is wrong with an annotation that cannot be read
/// is added to `problems`.
pub(crate) fn read(
    source: &SourceFile,
    file: FileId,
    root: &SyntaxNode,
    problems: &mut Vec<Problem>,
) -> (Vec<Expectation>, Vec<MatchRegion>) {
    // Each annotation as (its own line, category, code, location), the
    // line it applies to still unknown.
    let mut found: Vec<(usize, Category, String, Location)> = Vec::new();
    let comments = root
        .descendants_with_tokens()
        .filter_map(|element| element.into_token())
        .filter(|token| token.kind() == SyntaxKind::LineComment);
    for comment in comments {
        let at = Location::new(file, comment.span());
        let (category, code) = match classify(comment.text()) {
            Comment::Plain => continue,
            Comment::Invalid(reason) => {
                problems.push(Problem::at(at, reason));
                continue;
            }
            Comment::Annotation(category, code) => (category, code),
        };
        let line = source.line_index(at.span.start);
        if !alone_on_line(source, line, at.span.start) {
            problems.push(Problem::at(
                at,
                "an `expect-error` annotation stands alone on its line (TST-12)",
            ));
            continue;
        }
        found.push((line, category, code, at));
    }

    if found.is_empty() {
        return (Vec::new(), Vec::new());
    }

    // TST-12: an annotation "applies to the next physical source line
    // that is not itself an annotation, so several may precede one line".
    let targets = target_lines(found.iter().map(|(line, ..)| *line));
    let documented = documented_comments(source, root);
    let regions = match_regions(source, root, &documented.by_span);
    let lines = source.line_count() as usize;
    let mut expectations = Vec::new();
    for ((_, category, code, at), target) in found.into_iter().zip(targets) {
        if target >= lines {
            problems.push(Problem::at(
                at,
                "an `expect-error` annotation applies to the next line, and none follows (TST-12)",
            ));
            continue;
        }
        // TST-12: "Where the documentation comment of a declaration
        // (SDOC-1) begins on that line with only spaces, tabs or
        // comments before it, the annotation applies to the line the
        // declaration begins on".
        let target = documented
            .by_start_line
            .get(&target)
            .copied()
            .unwrap_or(target);
        expectations.push(Expectation {
            category,
            code,
            at,
            line: target,
        });
    }
    (expectations, regions)
}

/// For each of `annotated`, the line after the block of consecutive
/// annotation lines it is in (TST-12). `annotated` ascends: an annotation
/// stands alone on its line.
///
/// Read from the last line back, so an annotation directly before another
/// takes its target and no block is walked twice.
fn target_lines(annotated: impl DoubleEndedIterator<Item = usize>) -> Vec<usize> {
    let mut targets = Vec::new();
    // The annotation line after the one being read, with its target.
    let mut following: Option<(usize, usize)> = None;
    for line in annotated.rev() {
        #[cfg(test)]
        TARGET_LOOKUPS.set(TARGET_LOOKUPS.get() + 1);
        let target = match following {
            Some((next, target)) if next == line + 1 => target,
            _ => line + 1,
        };
        following = Some((line, target));
        targets.push(target);
    }
    targets.reverse();
    targets
}

#[cfg(test)]
thread_local! {
    /// Lines [`target_lines`] looks at to find what annotations apply to.
    static TARGET_LOOKUPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The 0-based line a diagnostic whose primary location starts at byte
/// `offset` is matched at (TST-13).
///
/// Uses the line of `offset` itself unless `offset` falls inside a text
/// block, block comment or documentation comment in `regions` (sorted
/// by start byte and non-overlapping). The end of the file is inside a
/// text block or comment that it leaves unclosed.
pub(crate) fn match_line(source: &SourceFile, regions: &[MatchRegion], offset: u32) -> usize {
    // `partition_point` finds the first region that starts after
    // `offset`, so the only region that can contain `offset` is the one
    // directly before it.
    let index = regions.partition_point(|region| region.span.start <= offset);
    if let Some(previous) = index.checked_sub(1) {
        let region = &regions[previous];
        if offset < region.span.end || (offset == region.span.end && region.unclosed) {
            return region.line;
        }
    }
    source.line_index(offset)
}

/// Indexed table of declaration documentation comments that satisfy TST-12,
/// shared by TST-12 annotation targeting and TST-13 diagnostic matching.
struct DocumentedComments {
    /// Comment start line -> declaration start line.
    by_start_line: HashMap<usize, usize>,
    /// Comment token span -> declaration start line.
    by_span: HashMap<Span, usize>,
}

/// Each documentation comment attached to a declaration (SDOC-1) that
/// begins on its line with only spaces, tabs or comments before it
/// (TST-12).
///
/// The parser makes a declaration's comment the first token of its node
/// (`attached`), so a comment that documents nothing, or the earlier of
/// two, is not listed. Any documented declaration counts, not only one
/// that can own a case: a module, a field, an enum member, a
/// declaration in a test. TST-12 and TST-13 share this table so both
/// choose the same comments.
fn documented_comments(source: &SourceFile, root: &SyntaxNode) -> DocumentedComments {
    let mut by_start_line = HashMap::new();
    let mut by_span = HashMap::new();
    for node in root.descendants() {
        let Some(comment) = attached(&node) else {
            continue;
        };
        let span = comment.span();
        let line = source.line_index(span.start);
        if !only_spaces_or_comments_before(source, line, &comment) {
            continue;
        }
        // The declaration begins at its first token that is not
        // trivia; the comment and the whitespace after it are.
        let Some(first) = node
            .descendants_with_tokens()
            .filter_map(|element| element.into_token())
            .find(|token| !token.kind().is_trivia())
        else {
            continue;
        };
        let decl_line = source.line_index(first.span().start);
        by_start_line.entry(line).or_insert(decl_line);
        by_span.insert(span, decl_line);
    }
    DocumentedComments {
        by_start_line,
        by_span,
    }
}

/// Every text block, block comment and documentation comment of `root`,
/// in source order, with the line a diagnostic inside it is matched at
/// (TST-13).
fn match_regions(
    source: &SourceFile,
    root: &SyntaxNode,
    documented_by_span: &HashMap<Span, usize>,
) -> Vec<MatchRegion> {
    let mut regions = Vec::new();
    for token in root
        .descendants_with_tokens()
        .filter_map(|element| element.into_token())
    {
        let span = token.span();
        let region = match token.kind() {
            SyntaxKind::DocComment => {
                // TST-13: an error in a declaration's documentation
                // comment is matched at the declaration's line where
                // TST-12 sends an annotation there, on whichever line
                // of the comment it falls.
                let line = documented_by_span
                    .get(&span)
                    .copied()
                    .unwrap_or_else(|| source.line_index(span.start));
                MatchRegion {
                    span,
                    line,
                    unclosed: !is_closed_block_comment(token.text()),
                }
            }
            SyntaxKind::BlockComment => MatchRegion {
                span,
                line: source.line_index(span.start),
                unclosed: !is_closed_block_comment(token.text()),
            },
            SyntaxKind::Str if token.text().starts_with("\"\"\"") => MatchRegion {
                span,
                line: source.line_index(span.start),
                unclosed: !is_closed_text_block(token.text()),
            },
            _ => continue,
        };
        regions.push(region);
    }
    regions
}

/// True when `text` is a closed block or documentation comment:
/// `/* ... */` with a closing `*/` distinct from the opening `/*`.
fn is_closed_block_comment(text: &str) -> bool {
    text.len() >= 4 && text.ends_with("*/")
}

/// True when `text` is a closed text block (`"""..."""`, LEX-25).
///
/// The closing `"""` is real only when its first quote is not escaped
/// by an odd run of immediately preceding backslashes in the body.
fn is_closed_text_block(text: &str) -> bool {
    let Some(body) = text
        .strip_prefix("\"\"\"")
        .and_then(|rest| rest.strip_suffix("\"\"\""))
    else {
        return false;
    };
    let backslashes = body
        .as_bytes()
        .iter()
        .rev()
        .take_while(|&&byte| byte == b'\\')
        .count();
    backslashes.is_multiple_of(2)
}

/// True when only spaces, tabs or comments stand before `token` on line
/// `line` (TST-12).
fn only_spaces_or_comments_before(source: &SourceFile, line: usize, token: &SyntaxToken) -> bool {
    let Some(range) = source.line_range(line) else {
        return false;
    };
    let line_start = range.start as u32;
    let mut prev = token.prev_token();
    while let Some(before) = prev {
        if before.span().end <= line_start {
            break;
        }
        if !matches!(
            before.kind(),
            SyntaxKind::Whitespace | SyntaxKind::BlockComment | SyntaxKind::DocComment
        ) {
            return false;
        }
        prev = before.prev_token();
    }
    true
}

/// True when only spaces and tabs stand before byte `offset` on line
/// `line`.
fn alone_on_line(source: &SourceFile, line: usize, offset: u32) -> bool {
    let Some(range) = source.line_range(line) else {
        return false;
    };
    source.text()[range.start..offset as usize]
        .chars()
        .all(|character| character == ' ' || character == '\t')
}

/// `text` without the spaces and tabs it starts with: the grammar's
/// `gap`.
fn after_gap(text: &str) -> &str {
    text.trim_start_matches([' ', '\t'])
}

/// True for an annotation whose code the catalogue does not list under its
/// category: it is well formed only where the module accepts the code
/// (TST-12, ERR-16), as one that an `expect` line lists (FN-20).
pub(crate) fn listed_only(expectation: &Expectation) -> bool {
    !catalogue::contains(expectation.category, &expectation.code)
}

/// Reads the text of one line comment against the `expect_error`
/// production.
fn classify(comment: &str) -> Comment {
    // A line comment starts with `#`. `strip_prefix` gives the rest, or
    // `None` when the text starts with something else.
    let Some(body) = comment.strip_prefix('#') else {
        return Comment::Plain;
    };
    let Some(rest) = after_gap(body).strip_prefix("expect-error") else {
        return Comment::Plain;
    };
    // TST-12: from here the comment "begins `expect-error` after `#` and
    // any spaces or tabs". It is an annotation or it is invalid.
    let invalid = |reason: &str| {
        Comment::Invalid(format!(
            "invalid `expect-error` annotation: {reason} (TST-12)"
        ))
    };
    let Some(rest) = rest.strip_prefix('(') else {
        return invalid("`(` directly follows `expect-error`");
    };
    let rest = after_gap(rest);

    // The category runs up to the gap or the comma after it.
    let end = rest.find([' ', '\t', ',', ')', '"']).unwrap_or(rest.len());
    let (category_text, rest) = rest.split_at(end);
    let Some(rest) = after_gap(rest).strip_prefix(',') else {
        return invalid("a comma follows the category");
    };
    let rest = after_gap(rest);

    // The code is a string literal: from its `"` to the next `"` that no
    // backslash precedes.
    if !rest.starts_with('"') {
        return invalid("the code is a string literal");
    }
    let mut end = None;
    let mut escaped = false;
    // `char_indices` gives each character with its byte position;
    // `skip(1)` steps over the opening quote.
    for (index, character) in rest.char_indices().skip(1) {
        match character {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => {
                end = Some(index);
                break;
            }
            _ => {}
        }
    }
    let Some(end) = end else {
        return invalid("the code's string has no closing quote");
    };
    // `..=end` includes the closing quote, which is one byte.
    let (literal, rest) = rest.split_at(end + 1);
    let Ok(code) = decode_string(literal) else {
        return invalid("the code is not a valid string literal");
    };

    let Some(rest) = after_gap(rest).strip_prefix(')') else {
        return invalid("`)` follows the code");
    };
    if !after_gap(rest).is_empty() {
        return invalid("nothing follows `)` on the line");
    }

    // TST-12: the code, "with its category, must be a row of the diagnostic
    // catalog; with the category `constraint` it may also be any accepted
    // code of the module (ERR-16)". Which those are the analysed program
    // says ([`listed_only`]).
    let Some(category) = Category::from_name(category_text) else {
        return invalid(&format!("`{category_text}` is not a source category"));
    };
    if !catalogue::contains(category, &code) && category != Category::Constraint {
        return invalid(&format!(
            "the diagnostic catalogue has no `{code}` in category `{category_text}`"
        ));
    }
    Comment::Annotation(category, code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Parsed;
    use crate::{Selection, run};

    /// TST-12: annotations on consecutive lines share the line after the
    /// last of them, and a line between two blocks parts them.
    #[test]
    fn each_block_of_annotations_has_one_target() {
        assert!(target_lines(std::iter::empty()).is_empty());
        assert_eq!(
            target_lines([1, 2, 3, 5, 8, 9].into_iter()),
            [4, 4, 4, 6, 10, 10]
        );
    }

    /// TST-12, TST-14: a block of annotations is resolved in work linear
    /// in its length, also in a run whose path filter selects no case.
    #[test]
    fn a_block_of_annotations_is_resolved_in_linear_work() {
        for count in [64, 128] {
            let text = format!(
                "module m\n{}const fn bad() -> i64 => \"text\"\n",
                "# expect-error(type, \"type.mismatch\")\n".repeat(count)
            );
            let parsed = Parsed::of(&text);
            let file = &parsed.files[0];
            let source = parsed.sources.file(file.file);

            let mut problems = Vec::new();
            TARGET_LOOKUPS.set(0);
            let (expectations, _) = read(source, file.file, &file.root, &mut problems);
            assert_eq!(TARGET_LOOKUPS.get(), count);
            assert!(problems.is_empty(), "{problems:?}");
            assert_eq!(expectations.len(), count);
            for (index, expectation) in expectations.iter().enumerate() {
                // In source order: the first annotation is on line 2.
                assert_eq!(source.line_index(expectation.at.span.start), index + 1);
                assert_eq!(expectation.category, Category::Type);
                assert_eq!(expectation.code, "type.mismatch");
                // Counted from 0: line `count + 2` of the file.
                assert_eq!(expectation.line + 1, count + 2);
            }

            let nothing = Selection {
                source_files: Some(std::collections::HashSet::new()),
                ..Selection::default()
            };
            TARGET_LOOKUPS.set(0);
            let report = run(
                &parsed.sources,
                &parsed.files,
                &hgl_analyser::Kept::new(),
                &parsed.front_end,
                &nothing,
                None,
            );
            assert_eq!(TARGET_LOOKUPS.get(), count);
            assert!(report.problems.is_empty(), "{:?}", report.problems);
            assert!(report.surviving.is_empty(), "{:?}", report.surviving);
            assert!(report.cases.is_empty(), "{:?}", report.cases);
        }
    }

    /// The reason a comment is invalid, without the words around it.
    fn reason(comment: &str) -> String {
        match classify(comment) {
            Comment::Invalid(reason) => reason
                .trim_start_matches("invalid `expect-error` annotation: ")
                .trim_end_matches(" (TST-12)")
                .to_string(),
            other => panic!("{comment:?} is {other:?}"),
        }
    }

    /// TST-12 and the `expect_error` production: a gap of spaces and
    /// tabs is allowed in six places and nowhere else.
    #[test]
    fn the_form_is_the_production() {
        let expected = Comment::Annotation(Category::Type, "rolling_window.size_kind".to_string());
        for comment in [
            "# expect-error(type, \"rolling_window.size_kind\")",
            "#expect-error(type,\"rolling_window.size_kind\")",
            "#\t expect-error( \ttype \t, \t\"rolling_window.size_kind\" \t) \t",
        ] {
            assert_eq!(classify(comment), expected, "{comment:?}");
        }
        assert_eq!(
            classify("# expect-error(function-kind, \"x\")"),
            Comment::Invalid(
                "invalid `expect-error` annotation: the diagnostic catalogue has no `x` in \
                 category `function-kind` (TST-12)"
                    .to_string()
            )
        );
        // Any row of the catalogue may be expected, not only a `parse`
        // one.
        assert_eq!(
            classify("# expect-error(name, \"name.duplicate\")"),
            Comment::Annotation(Category::Name, "name.duplicate".to_string())
        );
        // The code is a string literal, read as one (LEX-24).
        assert_eq!(
            classify("# expect-error(parse, \"string\\u{2E}unclosed\")"),
            Comment::Annotation(Category::Parse, "string.unclosed".to_string())
        );
    }

    #[test]
    fn other_comments_are_plain() {
        for comment in [
            "#",
            "# a comment",
            "# expects-error(type, \"rolling_window.size_kind\")",
            "# see expect-error(type, \"rolling_window.size_kind\")",
            "# Expect-Error(type, \"rolling_window.size_kind\")",
            "## expect-error(type, \"rolling_window.size_kind\")",
        ] {
            assert_eq!(classify(comment), Comment::Plain, "{comment:?}");
        }
    }

    /// TST-12: "A line comment that begins `expect-error` after `#` and
    /// any spaces or tabs, without that form, is invalid metadata".
    #[test]
    fn a_comment_that_begins_expect_error_without_the_form_is_invalid() {
        let cases = [
            ("# expect-error", "`(` directly follows `expect-error`"),
            (
                "# expect-error (type, \"rolling_window.size_kind\")",
                "`(` directly follows `expect-error`",
            ),
            (
                "# expect-errors(type, \"rolling_window.size_kind\")",
                "`(` directly follows `expect-error`",
            ),
            (
                "# expect-error(type \"rolling_window.size_kind\")",
                "a comma follows the category",
            ),
            (
                "# expect-error(type, rolling_window.size_kind)",
                "the code is a string literal",
            ),
            (
                "# expect-error(type, \"rolling_window.size_kind)",
                "the code's string has no closing quote",
            ),
            (
                "# expect-error(type, \"rolling\\q\")",
                "the code is not a valid string literal",
            ),
            (
                "# expect-error(type, \"rolling_window.size_kind\"",
                "`)` follows the code",
            ),
            (
                "# expect-error(type, \"rolling_window.size_kind\", \"again\")",
                "`)` follows the code",
            ),
            (
                "# expect-error(type, \"rolling_window.size_kind\") and more",
                "nothing follows `)` on the line",
            ),
            (
                "# expect-error(types, \"rolling_window.size_kind\")",
                "`types` is not a source category",
            ),
            (
                "# expect-error(build, \"rolling_window.size_kind\")",
                "`build` is not a source category",
            ),
            (
                "# expect-error(, \"rolling_window.size_kind\")",
                "`` is not a source category",
            ),
            // The category is part of what is catalogued.
            (
                "# expect-error(parse, \"rolling_window.size_kind\")",
                "the diagnostic catalogue has no `rolling_window.size_kind` in category `parse`",
            ),
            // An execution code is not a source code.
            (
                "# expect-error(type, \"value.missing_key\")",
                "the diagnostic catalogue has no `value.missing_key` in category `type`",
            ),
            // Nor is a code local to this compiler.
            (
                "# expect-error(parse, \"syntax.nesting_limit\")",
                "the diagnostic catalogue has no `syntax.nesting_limit` in category `parse`",
            ),
        ];
        for (comment, expected) in cases {
            assert_eq!(reason(comment), expected, "{comment:?}");
        }
    }

    #[test]
    fn closed_comment_and_text_block_checks_handle_edge_cases() {
        assert!(!is_closed_block_comment("/*"));
        assert!(!is_closed_block_comment("/*/"));
        assert!(!is_closed_block_comment("/**"));
        assert!(!is_closed_block_comment("/* unclosed\n"));
        assert!(is_closed_block_comment("/**/"));
        assert!(is_closed_block_comment("/* ok */"));
        assert!(is_closed_block_comment("/** ok */"));

        assert!(!is_closed_text_block("\"\"\""));
        assert!(!is_closed_text_block("\"\"\"\""));
        assert!(!is_closed_text_block("\"\"\"\\\"\"\""));
        assert!(!is_closed_text_block("\"\"\"\n\\\\\\\"\"\""));
        assert!(!is_closed_text_block("\"\"\"\n    unclosed\n"));
        assert!(is_closed_text_block("\"\"\"\"\"\""));
        assert!(is_closed_text_block("\"\"\"\n    ok\n    \"\"\""));
        assert!(is_closed_text_block("\"\"\"\n\\\\\"\"\""));
        assert!(is_closed_text_block("\"\"\"\n\\\"\"\"\""));
    }
}
