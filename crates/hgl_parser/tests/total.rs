//! The parser is total: any text gives a tree, and never a crash.
//!
//! `docs/architecture.md` requires it of every stage: "bad input is
//! reported and processing continues". These tests feed the parser source
//! that is broken in many ways and check, for each text and each of the
//! three ways in, that
//!
//! * parsing returns (no panic, no endless loop, no stack overflow);
//! * the tree's text is the source text (checked by `common::run`);
//! * the tree is no deeper than the parser promises;
//! * an `Error` node comes with a diagnostic.
//!
//! The broken source is made from the specification's own examples, cut
//! short and with tokens removed, from random runs of tokens, and from
//! deep nesting.

mod common;

use std::ops::Range;
use std::sync::LazyLock;

use common::{Outcome, corpus, run, run_within};
use hgl_lexer::TokenKind;
use hgl_parser::{Entry, Limits, SyntaxNode};

/// The three ways in.
const ENTRIES: [Entry; 3] = [Entry::SourceFile, Entry::Declarations, Entry::Statements];

/// The most nodes on any path from `root` down. Walks without calling
/// itself, so that a tree that is too deep fails the test, not the stack.
fn depth(root: &SyntaxNode) -> usize {
    let mut deepest = 0;
    let mut current = 0usize;
    for step in root.preorder() {
        match step {
            rowan::WalkEvent::Enter(_) => {
                current += 1;
                deepest = deepest.max(current);
            }
            rowan::WalkEvent::Leave(_) => current -= 1,
        }
    }
    deepest
}

/// The byte range of each token of `text` that is not whitespace or a
/// comment.
fn tokens_of(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut sources = hgl_source::SourceMap::new();
    let file = sources.add("sample.hgl", text).unwrap();
    hgl_lexer::lex(&sources, file, &mut hgl_diagnostics::Diagnostics::new())
        .iter()
        .filter(|token| !token.kind.is_trivia())
        .map(|token| token.span.range())
        .collect()
}

/// Parses `text` every way and checks what must always hold. Returns the
/// three outcomes, in the order of [`ENTRIES`].
fn survives(text: &str) -> Vec<Outcome> {
    ENTRIES
        .iter()
        .map(|entry| {
            let outcome = run(*entry, text);
            assert!(
                depth(&outcome.tree) <= Limits::DEFAULT.tree_depth,
                "{text:.80}"
            );
            assert!(
                !outcome.has_error_node() || !outcome.findings.is_empty(),
                "an Error node without a diagnostic in {text:?} as {entry:?}"
            );
            outcome
        })
        .collect()
}

/// True when `outcome` has the report of a nesting limit.
fn reports_nesting(outcome: &Outcome) -> bool {
    outcome
        .findings
        .iter()
        .any(|finding| finding.code == "syntax.nesting_limit" && !finding.catalogued)
}

/// Share tokenisation across the corpus tests. Each test gets every
/// twelfth token of each input, so even a single long file is shared.
struct Input {
    text: String,
    tokens: Vec<Range<usize>>,
}

static INPUTS: LazyLock<Vec<Input>> = LazyLock::new(|| {
    corpus()
        .into_iter()
        .map(|sample| Input {
            tokens: tokens_of(&sample.text),
            text: sample.text,
        })
        .collect()
});

fn prefix(text: &str, token: &Range<usize>) {
    survives(&text[..token.end]);
}

fn removal(text: &str, token: &Range<usize>) {
    let without = format!("{}{}", &text[..token.start], &text[token.end..]);
    survives(&without);
}

#[test]
fn prefixes_and_removals_of_a_sample_module() {
    let sample = INPUTS
        .iter()
        .find(|input| {
            input.text.trim_start().starts_with("module ")
                && (12..=40).contains(&input.tokens.len())
        })
        .expect("a short module in the corpus");
    for token in &sample.tokens {
        prefix(&sample.text, token);
        removal(&sample.text, token);
    }
}

enum Edit {
    Prefix,
    Removal,
}

/// Removing either of two touching tokens with identical bytes leaves
/// the same text. A gap can contain trivia, so keep both across a gap.
fn repeats_previous(text: &str, tokens: &[Range<usize>], index: usize) -> bool {
    if index == 0 {
        return false;
    }
    let previous = &tokens[index - 1];
    let current = &tokens[index];
    previous.end == current.start && text[previous.clone()] == text[current.clone()]
}

/// Distribute the original token indices across the twelve tests.
/// Only removals skip repeats, even when the run crosses offsets.
fn check_token_edits(offset: usize, edit: Edit) {
    let mut count = 0;
    for input in INPUTS.iter() {
        for index in (offset..input.tokens.len()).step_by(12) {
            let token = &input.tokens[index];
            match edit {
                Edit::Prefix => prefix(&input.text, token),
                Edit::Removal => {
                    if repeats_previous(&input.text, &input.tokens, index) {
                        continue;
                    }
                    removal(&input.text, token);
                }
            }
            count += 1;
        }
    }
    assert!(count > 0);
    println!("{count} edits");
}

// Each invocation creates two independently selectable tests.
macro_rules! corpus_part {
    ($name:ident, $offset:literal) => {
        mod $name {
            #[test]
            #[cfg_attr(not(feature = "nightly"), ignore = "nightly: exhaustive prefixes")]
            fn every_prefix_of_the_corpus_parses() {
                super::check_token_edits($offset, super::Edit::Prefix);
            }

            #[test]
            #[cfg_attr(
                not(feature = "nightly"),
                ignore = "nightly: exhaustive token removals"
            )]
            fn the_corpus_parses_with_any_one_token_removed() {
                super::check_token_edits($offset, super::Edit::Removal);
            }
        }
    };
}

corpus_part!(part_00, 0);
corpus_part!(part_01, 1);
corpus_part!(part_02, 2);
corpus_part!(part_03, 3);
corpus_part!(part_04, 4);
corpus_part!(part_05, 5);
corpus_part!(part_06, 6);
corpus_part!(part_07, 7);
corpus_part!(part_08, 8);
corpus_part!(part_09, 9);
corpus_part!(part_10, 10);
corpus_part!(part_11, 11);

#[test]
fn random_runs_of_tokens_parse() {
    // Every reserved word and symbol, some names and literals, and line
    // breaks, in an order no person would write.
    let mut vocabulary: Vec<&str> = TokenKind::KEYWORDS
        .iter()
        .chain(TokenKind::PUNCTUATION)
        .map(|(text, _)| *text)
        .collect();
    vocabulary.extend([
        "a",
        "b",
        "T",
        "const",
        "native",
        "type",
        "case",
        "default",
        "in",
        "each",
        "properties",
        "identity",
        "delta",
        "list",
        "signal",
        "unbounded",
        "_",
        "1",
        "2.5",
        "\"s\"",
        "1s",
        "@2026-01-01",
        "\n",
        "\n",
        "\n",
        "/** d */",
        "# c\n",
    ]);
    // A linear congruential generator: a few lines that give the same
    // "random" numbers on every run and every machine.
    let mut state = 0x2545_F491_4F6C_DD1D_u64;
    let mut next = |bound: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        // The high bits are the better ones.
        ((state >> 33) as usize) % bound
    };
    for _ in 0..3000 {
        let length = 1 + next(40);
        let mut text = String::new();
        for _ in 0..length {
            text.push_str(vocabulary[next(vocabulary.len())]);
            text.push(' ');
        }
        survives(&text);
    }
}

#[test]
fn a_long_list_of_comparisons_is_read_once() {
    // GEN-14: each `name <` might open generic arguments, and finding
    // that it does not means reading ahead. Read naively, each of these
    // would run to the closing bracket: for a list this long, minutes of
    // work. The parser remembers where an unclosed list's entries began.
    let count = 20_000;
    let comparisons: Vec<String> = (0..count).map(|i| format!("a{i} < b{i}")).collect();
    let list = comparisons.join(", ");
    for text in [
        format!("f({list})"),
        format!("[{list}]"),
        // A `>` at the end that closes nothing.
        format!("f({list}, y > z)"),
        // An argument that no generic argument list can hold.
        format!("f({list}, key: value, y > (z))"),
    ] {
        let outcome = run(Entry::Statements, &text);
        assert_eq!(outcome.findings, [], "{text:.40}");
        // Every one is a comparison.
        let comparisons = outcome
            .tree
            .descendants()
            .filter(|node| node.kind() == hgl_parser::SyntaxKind::BinaryExpr)
            .count();
        assert!(comparisons >= count, "{comparisons} in {text:.40}");
    }
}

/// `open` written `count` times, then `middle`, then `close` as often.
fn nested(open: &str, middle: &str, close: &str, count: usize) -> String {
    format!("{}{middle}{}", open.repeat(count), close.repeat(count))
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
#[test]
fn deep_nesting_is_reported_not_fatal() {
    // Each of these would send a recursive-descent parser as deep as the
    // source goes. Far past the limit, the parser reports and stops
    // descending.
    let count = 3000;
    let texts = [
        nested("(", "a", ")", count),
        nested("[", "a", "]", count),
        nested("{", "a", "}", count),
        nested("f(", "a", ")", count),
        nested("a[", "a", "]", count),
        nested("-", "a", "", count),
        nested("!", "a", "", count),
        nested("a +{b: ", "c", "} d", count),
        nested("fn() => ", "a", "", count),
        nested("fn() { ", "a", " }", count),
        nested("if a { ", "b", " }", count),
        nested("if a { b } else ", "{ c }", "", count),
        nested("when { ", "a", " }", count),
        nested("switch a { case 1: ", "b", " }", count),
        format!("let x: {}", nested("list<", "i64", ">", count)),
        format!("let x: {}", nested("Box<", "i64", ">", count)),
        nested("Box<", "i64", ">", count) + "(1)",
        nested("a < ", "b", "", count),
        nested("test { ", "fn f() {}", " }", count),
        format!("fn f() requires {} {{}}", nested("!", "p(T)", "", count)),
        format!("fn f() requires {} {{}}", nested("(", "p(T)", ")", count)),
        format!(
            "fn f() requires T in {} {{}}",
            nested("{", "i64", "}", count)
        ),
        format!(
            "fn f() requires {} {{}}",
            nested("each T in Ts { ", "p(T)", " }", count)
        ),
        // Unclosed: the same, with nothing to come back up for.
        "(".repeat(count),
        "[".repeat(count),
        "{".repeat(count),
        "a<".repeat(count),
    ];
    for text in &texts {
        // Some of these are declarations and some statements; read as
        // what it is, each is too deep.
        let outcomes = survives(text);
        assert!(
            outcomes.iter().any(reports_nesting),
            "no nesting report for {text:.60}"
        );
    }
}

#[test]
fn nesting_within_the_limit_is_accepted() {
    // The limit is the compiler's, not the language's; ordinary depth is
    // nowhere near it.
    let count = 40;
    for text in [
        nested("(", "a", ")", count),
        nested("f(", "a", ")", count),
        nested("if a { ", "b", " }", count),
        format!("var x: {}", nested("list<", "i64", ">", count)),
    ] {
        let outcome = run(Entry::Statements, &text);
        assert_eq!(outcome.findings, [], "{text:.60}");
    }
}

#[test]
fn a_long_chain_is_accepted_and_an_endless_one_reported() {
    // `a + a + a ...` nests to the left: each operator adds a level to
    // the tree though the parser goes no deeper. So do suffixes.
    let sum = |count: usize| format!("a{}", " + a".repeat(count));
    let calls = |count: usize| format!("a{}", ".b()".repeat(count));

    for text in [sum(400), calls(200)] {
        let outcome = run(Entry::Statements, &text);
        assert_eq!(outcome.findings, [], "{text:.40}");
    }
    for text in [sum(50_000), calls(50_000)] {
        // As statements, which is what these are.
        let outcome = &survives(&text)[2];
        let codes: Vec<&str> = outcome
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect();
        // One report, however long the chain.
        assert_eq!(codes, ["syntax.nesting_limit"], "{text:.40}");
    }
}

#[test]
fn the_limits_are_the_callers_to_set() {
    // Lowered: what the defaults read is reported.
    let shallow = Limits {
        nesting: 3,
        ..Limits::DEFAULT
    };
    assert_eq!(run_within(shallow, Entry::Statements, "((a))").findings, []);
    let outcome = run_within(shallow, Entry::Statements, "((((a))))");
    assert!(reports_nesting(&outcome));
    assert_eq!(
        outcome.findings[0].message,
        "nesting deeper than 3 levels is not read"
    );

    let flat = Limits {
        tree_depth: 8,
        ..Limits::DEFAULT
    };
    assert_eq!(
        run_within(flat, Entry::Statements, "a + b + c").findings,
        []
    );
    let outcome = run_within(flat, Entry::Statements, "a + b + c + d + e + f + g + h + i");
    assert!(reports_nesting(&outcome));
    assert!(depth(&outcome.tree) <= 8);
    assert_eq!(
        outcome.findings[0].message,
        "a syntax tree deeper than 8 levels is not built"
    );

    // A tree always has its root, whatever the limit.
    let none = Limits {
        nesting: 0,
        tree_depth: 0,
    };
    let outcome = run_within(none, Entry::Statements, "a + b");
    assert!(reports_nesting(&outcome));
    assert_eq!(depth(&outcome.tree), 1);
}

#[test]
fn raised_limits_read_what_the_defaults_report() {
    let sum = format!("a{}", " + a".repeat(5000));
    let parentheses = nested("(", "a", ")", 2000);
    let ladder = nested("if a { b } else ", "{ c }", "", 3000);
    for text in [&sum, &parentheses, &ladder] {
        assert!(reports_nesting(&run(Entry::Statements, text)), "{text:.40}");
    }

    let raised = Limits {
        nesting: 2500,
        tree_depth: 8000,
    };
    // Deeper nesting takes more stack, which the caller provides:
    // `stack_size` says how much. `spawn` starts a thread and `join`
    // waits for it and hands back what its closure returned.
    let clean = std::thread::Builder::new()
        .stack_size(raised.stack_size())
        .spawn(move || {
            [sum, parentheses, ladder].iter().all(|text| {
                run_within(raised, Entry::Statements, text)
                    .findings
                    .is_empty()
            })
        })
        .expect("a thread starts")
        .join()
        .expect("parsing does not panic");
    assert!(clean);
}

#[test]
fn the_default_limits_fit_the_smallest_stack() {
    // The smallest stack the compiler meets is the 1 MiB of a Windows main
    // thread. Half of that is enough for the worst the default limits
    // allow, in a build of the `dev` profile (level 1).
    let texts = [
        nested("(", "a", ")", 3000),
        nested("f(a < ", "b", ")", 3000),
        format!("let x: {}", nested("Box<", "i64", ">", 3000)),
        format!("a{}", " + a".repeat(50_000)),
    ];
    std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(move || {
            for text in &texts {
                survives(text);
            }
        })
        .expect("a thread starts")
        .join()
        .expect("parsing does not panic");
    // The size advised for the defaults is well above what they need.
    assert!(Limits::DEFAULT.stack_size() >= 2 * 1024 * 1024);
}

#[test]
fn an_expect_probe_leaves_no_reading_behind() {
    // FN-20, GEN-14: after a declaration with no body, a line that begins
    // `expect(` is tried as a clause and taken back. The trial reads the
    // `(` as a parenthesis, one level deeper than the store call's
    // argument list, so at the nesting limit it cannot read `Box<i64>`
    // as a type; what it found must not decide the call's own reading
    // (r22 round 5).
    let limit = Limits {
        nesting: 2,
        ..Limits::DEFAULT
    };
    let text = "operator bump(x: i64) -> i64\nexpect(Box<i64>(1))";
    let outcome = run_within(limit, Entry::Declarations, text);
    assert_eq!(outcome.findings, [], "{text}");
    let outline = outcome.outline();
    assert!(outline.contains("TypedConstructor"), "{outline}");
}

#[test]
fn stray_parenthesis_keeps_the_enclosing_struct_brace() {
    let outcome = run(
        Entry::SourceFile,
        "module m\nstruct Bad { ( }\nstruct Good {}",
    );
    let structs: Vec<_> = outcome
        .tree
        .children()
        .filter(|node| node.kind() == hgl_parser::SyntaxKind::StructDecl)
        .collect();
    assert_eq!(structs.len(), 2, "{}", outcome.outline());
    assert_eq!(structs[1].text().to_string().trim(), "struct Good {}");
    assert!(!outcome.findings.is_empty());
    assert!(
        outcome
            .findings
            .iter()
            .all(|finding| finding.at.starts_with("2:"))
    );
}
