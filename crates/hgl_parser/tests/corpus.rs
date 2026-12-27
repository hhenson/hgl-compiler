//! Every piece of HGL in the pinned specification parses cleanly.
//!
//! The corpus is each fenced `hgl` block in the Markdown under `spec/` and
//! each `.hgl` file there. A block is a whole file when it starts with a
//! `module` line, and otherwise a run of declarations or of statements;
//! each is parsed as what it is. For every item the test checks that
//!
//! * lexing and parsing report nothing, except for named pending samples;
//! * the tree's text is the source text;
//! * the tree holds no `Error` node.
//!
//! A second test rewrites every item with Windows (CRLF) and classic Mac
//! (CR) line breaks and checks that the tree keeps its shape.
//!
//! This is a smoke test of the parser against real HGL, not conformance:
//! it says the specification's own examples fit the grammar as this parser
//! reads it, not that each tree is the right one. `rules.rs` checks trees.

mod common;

use common::{corpus, entry_for, hgl_blocks, run};
use hgl_diagnostics::Diagnostics;
use hgl_lexer::{TokenKind, lex};
use hgl_parser::documentation::{documented_comment_spans, documented_lines};
use hgl_parser::{Entry, SyntaxNode};
use hgl_source::SourceMap;

/// A sample that awaits specific grammar work or a documentation correction.
struct Pending {
    /// The document's path under `spec/`.
    file: &'static str,
    /// The sample's opening line, stable when the document's line numbers move.
    opening: &'static str,
    /// The missing rules and the issues that will remove this entry.
    reason: &'static str,
}

const COLLECTION_OPS: &str = "hgl_core/spec/collection-operations.md";

const DIAGNOSTICS: &str = "hgl_core/spec/diagnostics.md";

const COMPOUND: &str = "hgl_core/spec/compound-assignment.md";

const MAPPING: &str = "hgl_core/spec/mapping.md";

const EXPRESSIONS: &str = "hgl_spec/spec/language/expressions-and-bindings.md";

const GENERICS: &str = "hgl_spec/spec/language/generics-and-operators.md";

const SOURCE_DOCS: &str = "hgl_spec/spec/language/source-documentation.md";

/// GEN-39 examples share the same pending declaration syntax.
const fn dispatch(opening: &'static str) -> Pending {
    Pending {
        file: GENERICS,
        opening,
        reason: "GEN-39, TST-1: dispatch declaration (#3844)",
    }
}

const PENDING: &[Pending] = &[
    dispatch("module examples.dispatch_worth"),
    dispatch("dispatch label(what: atomic<Instrument>) -> str { return what.id }"),
    dispatch("module examples.dispatch_covered"),
    dispatch("module examples.dispatch_generic"),
    dispatch("module examples.dispatch_state"),
    dispatch(r#"errors { "priced.no_price" }"#),
    dispatch("module examples.dispatch_parts"),
    dispatch("test by_block {"),
    dispatch("module examples.dispatch_basket"),
    Pending {
        file: GENERICS,
        opening: "mesh price(what: atomic<Instrument>) -> result<f64, error> {",
        reason: "GEN-40: proposed mesh declaration (#3022)",
    },
    Pending {
        file: DIAGNOSTICS,
        opening: "export operator debug_print<...As, ...Ks>(",
        reason: "FN-19 pack spreading (#434)",
    },
    Pending {
        file: COMPOUND,
        opening: "export operator iadd_<L, R>(var lhs: L, rhs: R)",
        reason: "ASG-1, ASG-5: `var` in a requirement's argument (#1051)",
    },
    Pending {
        file: COMPOUND,
        opening: "struct Money { pence: i64 }",
        reason: "ASG-1, ASG-2: a configured compound operator, `//={zero: .fail}` (#1051)",
    },
    Pending {
        file: EXPRESSIONS,
        opening: "const fn tally(words: list<str>, step: i64) -> str {",
        reason: "EXPR-18: a configured compound operator, `//={zero: .fail}` (#1051)",
    },
    Pending {
        file: EXPRESSIONS,
        opening: "enum Mode { fast, exact }",
        reason: "EXPR-18: a configured compound operator, `+={mode: .fast}` (#1051)",
    },
    Pending {
        file: GENERICS,
        opening: "operator bump<T>(var value: T, by: T)             # every candidate marks `value`",
        reason: "GEN-6, FN-15: `var` in a requirement's argument (#1051)",
    },
    Pending {
        file: EXPRESSIONS,
        opening: "const fn closed_on(closed: set<date>, day: date) -> bool => day in closed",
        reason: "EXPR-21: `x in c` at comparison precedence (#1339)",
    },
    Pending {
        file: COLLECTION_OPS,
        opening: "export operator len<C>(values: C) -> i64",
        reason: "EXPR-21, COLL-7: illustrative reference declaration block (`impl const fn make_set_` without body)",
    },
    Pending {
        file: COLLECTION_OPS,
        opening: "module examples.collections",
        reason: "EXPR-21: `x in c` at comparison precedence (#1339)",
    },
    Pending {
        file: MAPPING,
        opening: "export enum Join { inner, outer, left }",
        reason: "EXPR-21: `in` inside `requires` and illustrative declarations",
    },
    Pending {
        file: SOURCE_DOCS,
        opening: "/** Runs `started`. */",
        reason: "SDOC-1: a documentation comment before `application` (#2373)",
    },
];

/// 1-based `(line, code)` pairs from front-end `# expect-error(parse, "<code>")` annotations.
fn expected_parse_errors(text: &str, root: &SyntaxNode) -> Vec<(usize, String)> {
    let mut sources = SourceMap::new();
    let file = sources.add("rejected.hgl", text).unwrap();
    let source = sources.file(file);
    let documented = documented_lines(source, root);
    let mut annotated = Vec::new();
    let mut found = Vec::new();
    for line in 0..source.line_count() as usize {
        let Some(range) = source.line_range(line) else {
            continue;
        };
        let Some(inside) = source.text()[range]
            .trim()
            .strip_prefix("# expect-error(")
            .and_then(|rest| rest.strip_suffix(')'))
        else {
            continue;
        };
        annotated.push(line);
        let Some((category, code)) = inside.split_once(',') else {
            continue;
        };
        let code = code.trim().trim_matches('"');
        if category.trim() == "parse" {
            found.push((line, code.to_string()));
        }
    }
    found
        .into_iter()
        .map(|(line, code)| {
            let mut target = line + 1;
            while annotated.contains(&target) {
                target += 1;
            }
            let target = documented
                .iter()
                .find(|(comment, _)| *comment == target)
                .map_or(target, |(_, declaration)| *declaration);
            (target + 1, code)
        })
        .collect()
}

/// The line, from 1, that a parse error at `line` and `column` of `text`
/// is matched at (TST-13): inside a text block or a comment, the end of the
/// file included where it is left unclosed, the line it begins on. Inside
/// the documentation comment of a declaration that TST-12 sends an
/// annotation past, it is the line the declaration begins on.
fn matched_line(text: &str, root: &SyntaxNode, line: usize, column: usize) -> usize {
    let mut sources = SourceMap::new();
    let file = sources.add("<sample>", text).expect("a source file");
    let source = sources.file(file);
    let at = (line, column);
    let place = |offset: u32| {
        let place = source.line_col(offset);
        (place.line as usize, place.column as usize)
    };
    for token in lex(&sources, file, &mut Diagnostics::new()) {
        let written = source.slice(token.span);
        let closed = match token.kind {
            TokenKind::Str if written.starts_with("\"\"\"") => is_closed_text_block(written),
            TokenKind::BlockComment | TokenKind::DocComment => {
                written.len() >= 4 && written.ends_with("*/")
            }
            _ => continue,
        };
        let (start, end) = (place(token.span.start), place(token.span.end));
        if start <= at && (at < end || (at == end && !closed)) {
            if token.kind != TokenKind::DocComment {
                return start.0;
            }
            // The lines of the pairs are counted from 0.
            return documented_comment_spans(source, root)
                .find(|(comment, _)| *comment == token.span)
                .map_or(start.0, |(_, declaration)| declaration + 1);
        }
    }
    line
}

/// Whether `text`, which begins with `"""`, is a text block that is closed
/// (LEX-25): a last `"""` whose first quote a backslash escapes is no end.
fn is_closed_text_block(text: &str) -> bool {
    let Some(body) = text
        .strip_prefix("\"\"\"")
        .and_then(|rest| rest.strip_suffix("\"\"\""))
    else {
        return false;
    };
    let backslashes = body.bytes().rev().take_while(|&byte| byte == b'\\');
    backslashes.count().is_multiple_of(2)
}

/// TST-13, TST-12, LEX-25: an error at the end of the file is matched where
/// the token it leaves unclosed begins, and one in a declaration's
/// documentation comment at the declaration.
#[test]
fn an_error_in_an_unclosed_token_is_matched_where_the_token_begins() {
    let matched = |text: &str, line, column| {
        let tree = run(Entry::SourceFile, text).tree;
        matched_line(text, &tree, line, column)
    };
    let end = |text: &str| {
        let last = text.rsplit('\n').next().expect("a last line");
        matched(text, text.matches('\n').count() + 1, last.len() + 1)
    };
    assert_eq!(end("module m\n/** left open\nto the end"), 2);
    assert_eq!(end("module m\n/* left open\nto the end"), 2);
    let block = "module m\nconst A: str = \"\"\"\n    text\n    ";
    assert_eq!(end(&format!("{block}\\\"\"\"")), 2, "an escaped quote");
    assert_eq!(
        end(&format!("{block}\\\\\"\"\"")),
        4,
        "an escaped backslash"
    );
    let documented = "module m\n/** Says\nwhat it is. */\nconst A: i64 = 1\n";
    assert_eq!(matched(documented, 3, 1), 4, "the declaration's line");
    assert_eq!(matched(documented, 4, 1), 4);
    let same_line = "module m\n# annotation\n/** A */ /* gap */ /** B */\nconst X: i64 = 1\n";
    assert_eq!(matched(same_line, 3, 1), 3);
    assert_eq!(matched(same_line, 3, 20), 4);
}

#[test]
fn the_specification_corpus_parses_cleanly() {
    let samples = corpus();
    let mut failures = Vec::new();
    // How many samples were parsed as a file, as declarations and as
    // statements.
    let mut counts = [0usize; 3];
    let mut met = vec![0; PENDING.len()];
    for sample in &samples {
        let entry = entry_for(&sample.text);
        counts[entry as usize] += 1;
        let outcome = run(entry, &sample.text);
        let accepted = outcome.findings.is_empty() && !outcome.has_error_node();
        let path = sample
            .origin
            .rsplit_once(':')
            .map_or(sample.origin.as_str(), |(path, _)| path);
        let opening = sample.text.trim_start().lines().next().unwrap_or("");
        let mut expected_parse =
            if path.starts_with("hgl_core/tests/conformance/language/rejected/") {
                expected_parse_errors(&sample.text, &outcome.tree)
            } else {
                Vec::new()
            };
        // LEX-23: standalone `0x8000_0000_0000_0000` without unary `-` is
        // checked semantically by `hgl_analyser`, not `hgl_parser`.
        if path == "hgl_core/tests/conformance/language/rejected/lexical_literals.hgl" {
            expected_parse.retain(|(line, code)| !(*line == 598 && code == "number.integer_range"));
        }
        let actual: Option<Vec<(usize, String)>> = outcome
            .findings
            .iter()
            .map(|finding| {
                let (line, column) = finding.at.split_once(':')?;
                let line = matched_line(
                    &sample.text,
                    &outcome.tree,
                    line.parse().ok()?,
                    column.parse().ok()?,
                );
                Some((line, finding.code.clone()))
            })
            .collect();
        let parse_expected = match actual {
            Some(mut actual) => {
                actual.sort();
                expected_parse.sort();
                actual == expected_parse
            }
            None => false,
        };
        if let Some((index, pending)) = PENDING
            .iter()
            .enumerate()
            .find(|(_, item)| item.file == path && item.opening == opening)
        {
            met[index] += 1;
            assert!(
                !accepted,
                "{} now parses: remove its pending entry ({})",
                sample.origin, pending.reason
            );
        } else if !parse_expected || (expected_parse.is_empty() && !accepted) {
            let detail = if outcome.findings.is_empty() && !expected_parse.is_empty() {
                format!("clean parse missed expected parse errors {expected_parse:?}")
            } else {
                outcome.report.clone()
            };
            failures.push(format!("{} ({entry:?}):\n{detail}", sample.origin));
        }
    }
    // Shown by `cargo test -- --nocapture`.
    println!(
        "parsed {} samples: {} files, {} runs of declarations, {} runs of statements; \
         {} pending samples",
        samples.len(),
        counts[0],
        counts[1],
        counts[2],
        PENDING.len()
    );
    // Each way in is exercised; a change to the corpus that removes one
    // should be noticed.
    assert!(counts.iter().all(|count| *count > 0), "{counts:?}");
    assert!(
        failures.is_empty(),
        "{} of {} samples did not parse cleanly:\n{}",
        failures.len(),
        samples.len(),
        failures.join("\n")
    );
    for (pending, count) in PENDING.iter().zip(met) {
        assert_eq!(
            count, 1,
            "pending sample {}: {} ({})",
            pending.file, pending.opening, pending.reason
        );
    }
}

#[test]
fn the_corpus_parses_alike_under_every_line_break_form() {
    // LEX-15: LF, CRLF and CR are each one line break and mean the same.
    // LEX-5: so they separate statements alike.
    //
    // The outline shows a token's text in its debug form, where a line
    // break is the two characters `\` and `n`. CRLF first, so that its
    // carriage return is not rewritten twice.
    let normalised = |outline: String| outline.replace("\\r\\n", "\\n").replace("\\r", "\\n");
    for sample in &corpus() {
        let entry = entry_for(&sample.text);
        let expected = run(entry, &sample.text);
        for (name, line_break) in [("CRLF", "\r\n"), ("CR", "\r")] {
            let rewritten = sample.text.replace('\n', line_break);
            assert_eq!(entry_for(&rewritten), entry);
            let outcome = run(entry, &rewritten);
            assert_eq!(
                normalised(outcome.outline()),
                normalised(expected.outline()),
                "{} with {name} line breaks",
                sample.origin
            );
            // Same diagnostics on the same lines; columns too, since a
            // line break is never inside a line.
            assert_eq!(
                outcome.findings, expected.findings,
                "{} with {name} line breaks",
                sample.origin
            );
        }
    }
}

#[test]
fn the_three_entries_are_told_apart() {
    assert_eq!(entry_for("module a\n"), Entry::SourceFile);
    assert_eq!(
        entry_for("# note\nconst fn f() => 1\n"),
        Entry::Declarations
    );
    assert_eq!(entry_for("native type Handle\n"), Entry::Declarations);
    // `const` alone is a name (LEX-9).
    assert_eq!(entry_for("const = 1\n"), Entry::Statements);
    assert_eq!(entry_for("1.0 / 0.0\n"), Entry::Statements);
}

#[test]
fn block_extraction_finds_only_hgl_fences() {
    let markdown = "\
intro
```hgl
let a = 1
```
```ebnf
a = b ;
```
";
    assert_eq!(hgl_blocks(markdown), [(3, "let a = 1\n".to_string())]);
}
