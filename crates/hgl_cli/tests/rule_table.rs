//! `docs/rules.md` against the pinned specification and this workspace.
//!
//! `docs/rules.md` lists the chapter files under `docs/rules/`, which
//! hold every rule of the pinned specification and core with the stage
//! that implements it. A list kept by hand drifts, so these tests read it
//! and check what can be checked mechanically:
//!
//! * every rule the pinned documents define has an entry, and no entry
//!   names a rule they do not define, so raising the pin shows which
//!   entries to add;
//! * every entry names a known stage and state, and no entry is repeated;
//! * an entry marked `done` or `partial` names a rule that its stage's
//!   code cites in its crates or runtime library;
//! * the entries of one rule are together and a family's rules are in
//!   order;
//! * the pins share the same rule-head scripts.
//!
//! An entry is a stage's line `stage: state` under the rule's `## RULE`
//! heading. They do not check that a `done` or `partial` entry is true. The stage's
//! own tests do that; this file only stops the table claiming a rule
//! nothing mentions.

mod common;

#[allow(dead_code)]
#[path = "common/checked.rs"]
mod checked;
#[allow(dead_code)]
#[path = "common/markdown.rs"]
mod markdown;
#[allow(dead_code)]
#[path = "common/rules.rs"]
mod rules;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use checked::{Checked, Document};
use common::workspace;
use markdown::read_text;
use rules::{rule_parts, rule_shaped, rules_defined};
use walkdir::WalkDir;

/// The stages an entry may name, each with the crates that implement it.
///
/// A stage with no crate yet has an empty list. Marking one of its rows
/// `done` or `partial` fails until its crates are added here.
const STAGES: [(&str, &[&str]); 12] = [
    ("lexer", &["hgl_source", "hgl_lexer"]),
    ("parser", &["hgl_parser"]),
    ("formatter", &["hgl_format"]),
    (
        "analyser",
        &["hgl_program", "hgl_analyser", "hgl_value_rules"],
    ),
    ("optimiser", &["hgl_lower"]),
    ("lowering", &["hgl_lower"]),
    ("hgraph", &["hgl_hgraph"]),
    ("hgl-rust", &["hgl_rust", "hgl_value_rules"]),
    ("runner", &["hgl_runner"]),
    (
        "driver",
        &[
            "hgl_cli",
            "hgl_driver",
            "hgl_targets",
            "hgl_hgraph_driver",
            "hgl_rust_driver",
        ],
    ),
    ("diagnostics", &["hgl_diagnostics"]),
    ("docs", &["hgl_doc"]),
];

/// Each target's runtime directory and the source and test files to scan.
const LIBRARIES: [(&str, &str, &[&str]); 2] = [
    ("hgraph", "runtime/hgraph", &["h", "cpp"]),
    ("hgl-rust", "runtime/rust", &["rs"]),
];

/// The states an entry may have.
const STATES: [&str; 4] = ["done", "partial", "planned", "unscheduled"];

/// The rule-head checker and its tests, shared byte for byte by the pins.
const RULE_HEAD_SCRIPTS: [&str; 2] = ["check_rule_heads.py", "test_check_rule_heads.py"];

/// One stage's entry for a rule in a chapter file of `docs/rules/`.
struct Row {
    /// The rule, for example `LEX-8`.
    rule: String,
    /// The stage that implements it.
    stage: String,
    /// `done`, `partial`, `planned` or `unscheduled`.
    state: String,
    /// Where the entry's `stage: state` line is, as `docs/rules/x.md
    /// line N`, for failure messages.
    at: String,
}

/// Collect citations in the stage's sources and tests.
fn citations(directory: &Path, extensions: &[&str], cited: &mut BTreeSet<String>) {
    for entry in WalkDir::new(directory) {
        let entry = entry.expect("a directory entry");
        let path = entry.path();
        if path.is_file()
            && path
                .extension()
                .is_some_and(|ext| extensions.iter().any(|wanted| ext == *wanted))
        {
            cited.extend(rule_shaped(&read_text(path)).map(str::to_owned));
        }
    }
}

/// Read a row's stage and state. Stages may have hyphen-separated words.
/// The table checks the names separately so an unknown name can be reported.
fn stage_and_state(line: &str) -> Option<(&str, &str)> {
    let (stage, state) = line.split_once(": ")?;
    let word = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_lowercase());
    (stage.split('-').all(word) && word(state)).then_some((stage, state))
}

/// The entries of every chapter file, in the order `docs/rules.md`
/// lists the chapters: under each `## RULE` heading, the lines of the
/// form `stage: state`.
fn rows() -> Vec<Row> {
    let index = Document::read(&Checked::new("docs/rules.md", "docs"));
    let chapters = index
        .destinations("Chapters")
        .filter(|link| link.starts_with("rules/"));
    let mut rows = Vec::new();
    for chapter in chapters {
        let text = read_text(&workspace().join("docs").join(chapter));
        let mut rule: Option<&str> = None;
        for (index, line) in text.lines().enumerate() {
            if let Some(heading) = line.strip_prefix("## ") {
                rule = rule_parts(heading).map(|_| heading);
                continue;
            }
            if let (Some(rule), Some((stage, state))) = (rule, stage_and_state(line)) {
                rows.push(Row {
                    rule: rule.to_owned(),
                    stage: stage.to_owned(),
                    state: state.to_owned(),
                    at: format!("docs/{chapter} line {}", index + 1),
                });
            }
        }
    }
    assert!(!rows.is_empty(), "docs/rules/ has no rule entry");
    rows
}

#[test]
fn shared_rule_head_scripts_are_byte_identical_where_both_pins_have_them() {
    let root = workspace().join("spec");
    for name in RULE_HEAD_SCRIPTS {
        let script = |repo: &str| {
            fs::read(root.join(repo).join("scripts").join(name))
                .unwrap_or_else(|error| panic!("{repo}/{name}: {error}"))
        };
        assert!(
            script("hgl_spec") == script("hgl_core"),
            "{name} differs between pins"
        );
    }
}

#[test]
fn the_table_lists_exactly_the_rules_the_pinned_documents_define() {
    let defined: BTreeSet<String> = rules_defined().keys().cloned().collect();
    let listed: BTreeSet<String> = rows().into_iter().map(|row| row.rule).collect();

    // `difference` gives the members of one set missing from the other.
    let missing: Vec<&String> = defined.difference(&listed).collect();
    let unknown: Vec<&String> = listed.difference(&defined).collect();
    assert!(
        missing.is_empty() && unknown.is_empty(),
        "docs/rules/ and the pinned documents disagree.\n\
         Defined but not listed: {missing:?}\n\
         Listed but not defined: {unknown:?}"
    );
}

#[test]
fn every_row_names_a_known_stage_and_state_once() {
    let mut seen = BTreeSet::new();
    for row in rows() {
        let at = &row.at;
        assert!(
            STAGES.iter().any(|(stage, _)| *stage == row.stage),
            "{at}: unknown stage `{}`",
            row.stage
        );
        assert!(
            STATES.contains(&row.state.as_str()),
            "{at}: unknown state `{}`",
            row.state
        );
        // `insert` returns false when the set already held the value.
        assert!(
            seen.insert((row.rule.clone(), row.stage.clone())),
            "{at}: a second entry for {} in stage `{}`",
            row.rule,
            row.stage
        );
    }
}

#[test]
fn a_done_or_partial_row_names_a_rule_its_stage_cites() {
    let root = workspace();
    let rows = rows();
    for (stage, crates) in STAGES {
        // Every rule ID mentioned in the stage's source and tests.
        let mut cited = BTreeSet::new();
        for name in crates {
            citations(&root.join("crates").join(name), &["rs"], &mut cited);
        }
        let library = LIBRARIES.iter().find(|(owner, _, _)| *owner == stage);
        if let Some(&(_, directory, extensions)) = library {
            citations(&root.join(directory), extensions, &mut cited);
        }
        for row in &rows {
            if row.stage == stage && (row.state == "done" || row.state == "partial") {
                assert!(
                    cited.contains(&row.rule),
                    "{}: {} is `{}` in stage `{stage}`, \
                     but no file under {crates:?} or {library:?} cites it",
                    row.at,
                    row.rule,
                    row.state
                );
            }
        }
    }
}

#[test]
fn the_rows_of_a_rule_are_together_and_a_family_is_in_order() {
    // Rules whose rows have ended: seeing one again means its rows are
    // split.
    let mut finished: BTreeSet<String> = BTreeSet::new();
    let mut previous: Option<Row> = None;
    for row in rows() {
        // `if let ... && ...` binds `before` and tests it in one condition.
        if let Some(before) = &previous
            && before.rule != row.rule
        {
            finished.insert(before.rule.clone());
            assert!(
                !finished.contains(&row.rule),
                "{}: the entries of {} are not together",
                row.at,
                row.rule
            );
            let (family_before, number_before) =
                rule_parts(&before.rule).expect("an entry holds a rule ID");
            let (family, number) = rule_parts(&row.rule).expect("an entry holds a rule ID");
            assert!(
                family_before != family || number_before < number,
                "{}: {} follows {}",
                row.at,
                row.rule,
                before.rule
            );
        }
        previous = Some(row);
    }
}

#[test]
#[should_panic(expected = "malformed rule head")]
fn a_code_span_cannot_close_a_rule_head() {
    rules::read_chapter(
        Path::new("new.md"),
        "- **NEW-1. See `x.** y` here.",
        &mut Default::default(),
    );
}
