//! The body tree's clean-parse lowering check (#1468, designer finding 2
//! on #1437): a tree the parser reads without a fault lowers to core
//! terms with no `Recovered` or `Missing` origin, no gap but the
//! comparison arm of an undecided `<…>` run (GEN-14), and no name token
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
        "hgl_spec/spec/language/functions-and-phases.md",
        "const fn rounded{places: i64 = 2}(value: f64) -> f64",
        "FN-20: a declaration's `expect` lines (#1331)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "struct Pair<A, B> { fields: tuple<A, B> }",
        "GEN-10, GEN-29: `tuple<...Ts>` (#1336)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "struct Pair<A, B> {",
        "GEN-10, GEN-29: `tuple<...Ts>` (#1336)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "operator bump<T>(var value: T, by: T)             # every candidate marks `value`",
        "GEN-6, FN-15: `var` in a requirement's argument (#1051)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "const fn echo<...Ts>(value: tuple<...Ts>) -> tuple<...Ts> => value",
        "GEN-10, GEN-29: `tuple<...Ts>` (#1336)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "module examples.categories",
        "GEN-10, GEN-29: `tuple<...Ts>` (#1336)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "module examples.tuple_specificity",
        "GEN-10, GEN-29: `tuple<...Ts>` (#1336)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "const fn pick<const K: i64>(v: i64) -> str {",
        "GEN-10, GEN-29: `tuple<...Ts>` (#1336)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "module examples.pack_expansion",
        "GEN-10, GEN-29: `tuple<...Ts>` (#1336)",
    ),
    (
        "hgl_spec/spec/language/generics-and-operators.md",
        "module examples.pack_patterns",
        "GEN-10, GEN-29: `tuple<...Ts>` (#1336)",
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
        "hgl_spec/explanations/services-and-adaptors.md",
        "module market",
        "SVC-1 to SVC-31: services and adaptors syntax",
    ),
    (
        "hgl_spec/explanations/services-and-adaptors.md",
        "application desk.live",
        "SVC-11, SVC-20: `bind` statement syntax",
    ),
    (
        "hgl_spec/spec/language/functions-and-phases.md",
        "module examples.loop_forms",
        "EXPR-17: `loop_entries` with `iteration_pattern` (#1636)",
    ),
    (
        "hgl_spec/spec/language/services-and-adaptors.md",
        "export feed ticks() -> Tick",
        "SVC-1 to SVC-31: services and adaptors declaration syntax",
    ),
    (
        "hgl_spec/spec/language/services-and-adaptors.md",
        "application examples.market.live",
        "SVC-11: `bind` statement syntax",
    ),
    (
        "hgl_spec/spec/language/services-and-adaptors.md",
        "export subscribe latest<T>(key: str) -> T",
        "SVC-2, SVC-10: `subscribe` and `adaptor` syntax",
    ),
    (
        "hgl_spec/spec/language/services-and-adaptors.md",
        "module examples.services.desk",
        "SVC-1 to SVC-31: services and adaptors syntax",
    ),
    (
        "hgl_spec/spec/language/services-and-adaptors.md",
        "module examples.services.wire",
        "SVC-1 to SVC-31: services and adaptors syntax",
    ),
    (
        "hgl_spec/spec/language/services-and-adaptors.md",
        "module examples.services.wire part provider",
        "SVC-30: `native adaptor` syntax",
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
        expected.retain(|(line, code)| !(*line == 585 && code == "number.integer_range"));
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
            let line = rest.split_once(':')?.0.parse::<usize>().ok()?;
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
    for sample in &fragments {
        match common::clean_parse(&sample.origin, &sample.text) {
            Some(parsed) => faults.extend(hgl_analyser::body_tree_lowering_faults(&[parsed])),
            None => {
                let document = sample.origin.rsplit_once(':').map_or("", |(file, _)| file);
                let opening = sample.text.lines().next().unwrap_or("").trim();
                unparsed.push((document.to_string(), opening.to_string()));
            }
        }
    }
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
