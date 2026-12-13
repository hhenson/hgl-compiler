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
use hgl_parser::documentation::attached;
use hgl_parser::{Entry, HasSpan, SyntaxNode};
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

const EXPLANATIONS_SERVICES: &str = "hgl_spec/explanations/services-and-adaptors.md";

const EXPRESSIONS: &str = "hgl_spec/spec/language/expressions-and-bindings.md";

const GENERICS: &str = "hgl_spec/spec/language/generics-and-operators.md";

const FUNCTIONS: &str = "hgl_spec/spec/language/functions-and-phases.md";

const SERVICES: &str = "hgl_spec/spec/language/services-and-adaptors.md";

const PENDING: &[Pending] = &[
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
        file: FUNCTIONS,
        opening: "const fn rounded{places: i64 = 2}(value: f64) -> f64",
        reason: "FN-20: a declaration's `expect` lines (#1331)",
    },
    Pending {
        file: GENERICS,
        opening: "struct Pair<A, B> { fields: tuple<A, B> }",
        reason: "GEN-10, GEN-29: a type pack written as an expansion, `tuple<...Ts>` (#1336)",
    },
    Pending {
        file: GENERICS,
        opening: "struct Pair<A, B> {",
        reason: "GEN-10, GEN-29: a type pack written as an expansion, `tuple<...Ts>` (#1336)",
    },
    Pending {
        file: GENERICS,
        opening: "const fn echo<...Ts>(value: tuple<...Ts>) -> tuple<...Ts> => value",
        reason: "GEN-10, GEN-29: a type pack written as an expansion, `tuple<...Ts>` (#1336)",
    },
    Pending {
        file: GENERICS,
        opening: "module examples.categories",
        reason: "GEN-10, GEN-29: a type pack written as an expansion, `tuple<...Ts>` (#1336)",
    },
    Pending {
        file: GENERICS,
        opening: "module examples.tuple_specificity",
        reason: "GEN-10, GEN-29: a type pack written as an expansion, `tuple<...Ts>` (#1336)",
    },
    Pending {
        file: GENERICS,
        opening: "const fn pick<const K: i64>(v: i64) -> str {",
        reason: "GEN-10, GEN-29: a type pack written as an expansion, `tuple<...Ts>` (#1336)",
    },
    Pending {
        file: GENERICS,
        opening: "module examples.pack_expansion",
        reason: "GEN-10, GEN-29: a type pack written as an expansion, `tuple<...Ts>` (#1336)",
    },
    Pending {
        file: GENERICS,
        opening: "module examples.pack_patterns",
        reason: "GEN-10, GEN-29: a type pack written as an expansion, `tuple<...Ts>` (#1336)",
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
        file: FUNCTIONS,
        opening: "module examples.loop_forms",
        reason: "EXPR-17: `loop_entries` with `iteration_pattern` (`for key, price in prices`) (#1636)",
    },
    Pending {
        file: EXPLANATIONS_SERVICES,
        opening: "module market",
        reason: "SVC-1 to SVC-31: services and adaptors syntax",
    },
    Pending {
        file: EXPLANATIONS_SERVICES,
        opening: "application desk.live",
        reason: "SVC-11, SVC-20: `bind` statement syntax",
    },
    Pending {
        file: SERVICES,
        opening: "export feed ticks() -> Tick",
        reason: "SVC-1 to SVC-31: services and adaptors declaration syntax",
    },
    Pending {
        file: SERVICES,
        opening: "application examples.market.live",
        reason: "SVC-11: `bind` statement syntax",
    },
    Pending {
        file: SERVICES,
        opening: "export subscribe latest<T>(key: str) -> T",
        reason: "SVC-2, SVC-10: `subscribe` and `adaptor` syntax",
    },
    Pending {
        file: SERVICES,
        opening: "module examples.services.desk",
        reason: "SVC-1 to SVC-31: services and adaptors syntax",
    },
    Pending {
        file: SERVICES,
        opening: "module examples.services.wire",
        reason: "SVC-1 to SVC-31: services and adaptors syntax",
    },
    Pending {
        file: SERVICES,
        opening: "module examples.services.wire part provider",
        reason: "SVC-30: `native adaptor` syntax",
    },
];

/// Each 0-based `(comment_line, declaration_line)` pair where a documentation
/// comment stands alone on its line and attaches to a declaration (TST-12).
fn documented_lines(source: &hgl_source::SourceFile, root: &SyntaxNode) -> Vec<(usize, usize)> {
    root.descendants()
        .filter_map(|node| {
            let comment = attached(&node)?;
            let start = comment.span().start;
            let line = source.line_index(start);
            let range = source.line_range(line)?;
            if !source.text()[range.start..start as usize]
                .chars()
                .all(|character| character == ' ' || character == '\t')
            {
                return None;
            }
            let first = node
                .descendants_with_tokens()
                .filter_map(|element| element.into_token())
                .find(|token| !token.kind().is_trivia())?;
            Some((line, source.line_index(first.span().start)))
        })
        .collect()
}

/// 1-based `(line, code)` pairs from `# expect-error(parse, "<code>")` annotations.
fn expected_parse_errors(text: &str, root: &SyntaxNode) -> Vec<(usize, String)> {
    let mut sources = SourceMap::new();
    let file = sources.add("rejected.hgl", text).unwrap();
    let source = sources.file(file);
    let documented = documented_lines(source, root);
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
        let Some((category, code)) = inside.split_once(',') else {
            continue;
        };
        if category.trim() == "parse" {
            found.push((line, code.trim().trim_matches('"').to_string()));
        }
    }
    let annotated: Vec<usize> = found.iter().map(|(line, _)| *line).collect();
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
        let expected_parse = if path.starts_with("hgl_core/tests/conformance/language/rejected/") {
            expected_parse_errors(&sample.text, &outcome.tree)
        } else {
            Vec::new()
        };
        let parse_expected = !expected_parse.is_empty()
            && !outcome.findings.is_empty()
            && outcome.findings.iter().all(|finding| {
                let line = finding
                    .at
                    .split_once(':')
                    .and_then(|(l, _)| l.parse::<usize>().ok());
                line.is_some_and(|line| {
                    expected_parse
                        .iter()
                        .any(|(l, c)| *l == line && c == &finding.code)
                })
            });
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
        } else if !accepted && !parse_expected {
            failures.push(format!(
                "{} ({entry:?}):\n{}",
                sample.origin, outcome.report
            ));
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
