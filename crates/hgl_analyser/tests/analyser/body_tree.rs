//! The body tree's clean-parse lowering check (#1468, designer finding 2
//! on #1437): a tree the parser reads without a fault lowers to core
//! terms with no `Recovered` or `Missing` origin, no gap in either
//! reading of an undecided `<…>` run (GEN-14), and no name token
//! that no term or binder holds.
//!
//! The corpus is every piece of HGL of the pinned specification and core
//! (each fenced block and each `.hgl` file, the conformance cases
//! included), Core itself, and the workspace's examples. A file is read
//! as a source file only, and must parse cleanly. A fenced block is read
//! as a file, else as a run of declarations, else as a run of statements
//! in a function's body; one that parses cleanly none of those ways must
//! be one of [`UNPARSED`].

use crate::common;

/// The specification's fragments that do not parse cleanly yet, each
/// as its document under `spec/` and its first line, trimmed: the
/// parser corpus's pending samples (`hgl_parser/tests/corpus.rs`).
const UNPARSED: &[(&str, &str, &str)] = &[
    (
        "hgl_core/spec/compound-assignment.md",
        "export operator iadd_<L, R>(var lhs: L, rhs: R)",
        "ASG-1, ASG-5: `var` in a requirement's argument (#1051)",
    ),
    (
        "hgl_core/spec/compound-assignment.md",
        "struct Money { pence: i64 }",
        "ASG-1, ASG-2: a configured compound operator (#1051)",
    ),
    (
        "hgl_core/spec/diagnostics.md",
        "export operator debug_print<...As, ...Ks>(",
        "FN-19 pack spreading (#434)",
    ),
    (
        "hgl_spec/spec/language/expressions-and-bindings.md",
        "const fn tally(words: list<str>, step: i64) -> str {",
        "EXPR-18: a configured compound operator (#1051)",
    ),
    (
        "hgl_spec/spec/language/expressions-and-bindings.md",
        "enum Mode { fast, exact }",
        "EXPR-18: a configured compound operator (#1051)",
    ),
    (
        "hgl_spec/spec/language/expressions-and-bindings.md",
        "const fn closed_on(closed: set<date>, day: date) -> bool => day in closed",
        "EXPR-21: `x in c` at comparison precedence (#1339)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "operator bump<T>(var value: T, by: T)             # every candidate marks `value`",
        "GEN-6, FN-15: `var` in a requirement's argument (#1051)",
    ),
    (
        "hgl_core/spec/collection-operations.md",
        "export operator len<C>(values: C) -> i64",
        "EXPR-21, COLL-7: illustrative reference declaration block",
    ),
    (
        "hgl_core/spec/collection-operations.md",
        "module examples.collections",
        "EXPR-21: `x in c` at comparison precedence (#1339)",
    ),
    (
        "hgl_core/spec/mapping.md",
        "export enum Join { inner, outer, left }",
        "EXPR-21: `in` inside `requires` and illustrative declarations",
    ),
    (
        "hgl_spec/spec/language/source-documentation.md",
        "/** Runs `started`. */",
        "SDOC-1: a documentation comment before `application` (#2373)",
    ),
];

/// The fragments that parse and hold slices, `x[a:b:c]` (EXPR-35, GEN-19f,
/// GEN-21h), by document and opening line. The body tree has no term for a
/// slice until the analyser types it (#2936): each of these has that gap and
/// no other.
const SLICE_GAPS: &[(&str, &str)] = &[
    (
        "hgl_spec/spec/language/expressions-and-bindings.md",
        "module examples.slices",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "impl const fn slice{closed: ClosedEnds = .begin}(",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "module examples.composition_slices",
    ),
];

/// Returns the expected `(line, code)` `parse/...` annotations in `name`
/// after excluding parser/analyser hand-off cases.
fn expected_parse_errors(name: &str, text: &str) -> Vec<(usize, String)> {
    if !name.starts_with("hgl_core/tests/conformance/language/rejected/") {
        return Vec::new();
    }
    let mut expected: Vec<(usize, String)> = common::expected_rejections(text)
        .into_iter()
        .filter_map(|(line, code)| {
            let code = code.strip_prefix("parse/")?.to_string();
            Some((line, code))
        })
        .collect();
    if name == "hgl_core/tests/conformance/language/rejected/lexical_literals.hgl" {
        expected.retain(|(line, code)| !(*line == 598 && code == "number.integer_range"));
    }
    expected
}

/// Returns true when `text`'s front-end diagnostics match `expected` as a
/// multiset (including when `front_end_findings` is empty).
fn all_parse_errors_annotated(name: &str, text: &str, mut expected: Vec<(usize, String)>) -> bool {
    if !name.starts_with("hgl_core/tests/conformance/language/rejected/") {
        return false;
    }
    let checked = common::check_broken(&[(name, text)]);
    let Some(mut actual): Option<Vec<(usize, String)>> = checked
        .front_end_findings
        .iter()
        .map(|finding| {
            let rest = finding.at.strip_prefix(name)?.strip_prefix(':')?;
            let (line, column) = rest.split_once(':')?;
            let line = common::matched_line(text, line.parse().ok()?, column.parse().ok()?);
            let code = finding.code.strip_prefix("parse/")?.to_string();
            Some((line, code))
        })
        .collect()
    else {
        return false;
    };
    expected.sort();
    actual.sort();
    actual == expected
}

/// TST-13, TST-12, LEX-25: an error at the end of the file is matched where
/// the token it leaves unclosed begins, and one in a declaration's
/// documentation comment at the declaration.
#[test]
fn an_error_in_an_unclosed_token_is_matched_where_the_token_begins() {
    let end = |text: &str| {
        let last = text.rsplit('\n').next().expect("a last line");
        common::matched_line(text, text.matches('\n').count() + 1, last.len() + 1)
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
    assert_eq!(
        common::matched_line(documented, 3, 1),
        4,
        "the declaration's line"
    );
    assert_eq!(common::matched_line(documented, 4, 1), 4);
}

/// Lowers each whole file, read as a source file only: the faults of
/// those that parse cleanly, and the names of those that do not.
fn lower_files(files: &[common::Sample]) -> (Vec<String>, Vec<String>) {
    let mut faults = Vec::new();
    let mut unparsed = Vec::new();
    for sample in files {
        let expected_parse = expected_parse_errors(&sample.origin, &sample.text);
        match common::clean_file(&sample.origin, &sample.text) {
            Some(parsed) => {
                if !expected_parse.is_empty()
                    && !all_parse_errors_annotated(&sample.origin, &sample.text, expected_parse)
                {
                    unparsed.push(sample.origin.clone());
                } else {
                    faults.extend(hgl_analyser::body_tree_lowering_faults(&[parsed]));
                }
            }
            None if !expected_parse.is_empty()
                && all_parse_errors_annotated(&sample.origin, &sample.text, expected_parse) => {}
            None => unparsed.push(sample.origin.clone()),
        }
    }
    (faults, unparsed)
}

#[test]
fn every_clean_parse_of_the_corpus_lowers_without_gaps() {
    // Whole files: each must parse cleanly.
    let mut files: Vec<common::Sample> = Vec::new();
    // The specification's fragments: those that do not parse are listed.
    let mut fragments: Vec<common::Sample> = Vec::new();
    for sample in common::spec_hgl() {
        if sample.origin.contains(".md:") {
            fragments.push(sample);
        } else {
            files.push(sample);
        }
    }
    files.extend(common::workspace_examples());
    files.extend(
        hgl_analyser::CORE_FILES
            .iter()
            .map(|(name, text)| common::Sample {
                origin: name.to_string(),
                text: text.to_string(),
            }),
    );
    assert!(files.len() > 100 && fragments.len() > 300);

    // A file is a source file: it is never retried as a fragment, so a
    // file-level fault (a missing `module` line, UNIT-1) is reported. The
    // corpus goes the same way as this headerless file.
    let headerless = common::Sample {
        origin: "headerless.hgl".to_string(),
        text: "const fn f() -> i64 => 1\n".to_string(),
    };
    let (_, probe) = lower_files(std::slice::from_ref(&headerless));
    assert_eq!(
        probe,
        ["headerless.hgl"],
        "a file with no `module` line is no clean parse"
    );
    let (mut faults, unparsed_files) = lower_files(&files);
    assert!(
        unparsed_files.is_empty(),
        "accepted files that do not parse cleanly: {unparsed_files:?}"
    );

    let mut unparsed: Vec<(String, String)> = Vec::new();
    let mut slice_gaps: Vec<(String, String)> = Vec::new();
    for sample in &fragments {
        let document = sample.origin.rsplit_once(':').map_or("", |(file, _)| file);
        let opening = sample.text.lines().next().unwrap_or("").trim();
        match common::clean_parse(&sample.origin, &sample.text) {
            Some(parsed) => {
                let (slices, others): (Vec<_>, Vec<_>) =
                    hgl_analyser::body_tree_lowering_faults(&[parsed])
                        .into_iter()
                        .partition(|fault| {
                            SLICE_GAPS.contains(&(document, opening))
                                && fault.contains(" Slice gap: ")
                        });
                if !slices.is_empty() {
                    slice_gaps.push((document.to_string(), opening.to_string()));
                }
                faults.extend(others);
            }
            None => unparsed.push((document.to_string(), opening.to_string())),
        }
    }
    let mut expected_gaps: Vec<(String, String)> = SLICE_GAPS
        .iter()
        .map(|(document, opening)| (document.to_string(), opening.to_string()))
        .collect();
    slice_gaps.sort();
    expected_gaps.sort();
    assert_eq!(
        slice_gaps, expected_gaps,
        "the fragments with a slice's gap are the listed ones"
    );
    let mut expected: Vec<(String, String)> = UNPARSED
        .iter()
        .map(|(document, opening, _)| (document.to_string(), opening.to_string()))
        .collect();
    unparsed.sort();
    expected.sort();
    assert_eq!(
        unparsed, expected,
        "the fragments that do not parse cleanly are the listed ones"
    );
    println!(
        "{} files and {} of {} fragments lowered",
        files.len(),
        fragments.len() - unparsed.len(),
        fragments.len()
    );
    assert!(
        faults.is_empty(),
        "{} faults in clean parses:\n{}",
        faults.len(),
        faults.join("\n")
    );
}
