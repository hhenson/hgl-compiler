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
use hgl_parser::Entry;

/// A sample that awaits specific grammar work or a documentation correction.
struct Pending {
    /// The document's path under `spec/`.
    file: &'static str,
    /// The sample's opening line, stable when the document's line numbers move.
    opening: &'static str,
    /// The missing rules and the issues that will remove this entry.
    reason: &'static str,
}

const DIAGNOSTICS: &str = "hgl_core/spec/diagnostics.md";

const COMPOUND: &str = "hgl_core/spec/compound-assignment.md";

const EXPRESSIONS: &str = "hgl_spec/spec/language/expressions-and-bindings.md";

const GENERICS: &str = "hgl_spec/spec/language/generics-and-operators.md";

const ERRORS: &str = "hgl_spec/spec/language/errors-and-diagnostics.md";

const FUNCTIONS: &str = "hgl_spec/spec/language/functions-and-phases.md";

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
        file: ERRORS,
        opening: "module examples.results",
        reason: "ERR-16: an `errors` declaration (#1453)",
    },
    Pending {
        file: ERRORS,
        opening: "module examples.orders",
        reason: "ERR-16: an `errors` declaration (#1453)",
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
];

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
        } else if !accepted {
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
