//! `docs/rules.md` against the pinned specification and this workspace.
//!
//! `docs/rules.md` lists the chapters under `docs/rules/`, which hold
//! every rule of the pinned specification and core with the stage that
//! implements it: in the chapter's file, or in the folder of its name, with
//! a file for each rule or, for core, each family. A list kept by hand
//! drifts, so these tests read it and check what can be checked
//! mechanically:
//!
//! * every rule the pinned documents define has an entry, and no entry
//!   names a rule they do not define, so raising the pin shows which
//!   entries to add;
//! * every entry names a known stage and state, and no entry is repeated;
//! * an entry marked `done` or `partial` names a rule that its stage's
//!   code cites in its crates or runtime library;
//! * a rule has one heading in all the files, and where its chapter has a
//!   folder it is in the file of its name there or, in core, its family;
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
use markdown::{markdown_in, read_text};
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
            "hgl_inputs",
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

/// One stage's entry for a rule in a file under `docs/rules/`.
struct Row {
    /// The rule, for example `LEX-8`.
    rule: String,
    /// The stage that implements it.
    stage: String,
    /// `done`, `partial`, `planned` or `unscheduled`.
    state: String,
    /// The file it is in, relative to `docs`: `rules/x.md` or
    /// `rules/x/LEX-8.md`.
    file: String,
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

/// The folder of a chapter's rules: `rules/x` for `rules/x.md`.
fn folder(chapter: &str) -> &str {
    chapter.strip_suffix(".md").expect("a chapter is Markdown")
}

/// Every file with entries, as its path relative to `docs` and its text:
/// the chapters in the order `docs/rules.md` lists them, each followed by
/// the files of its folder, if it has one, in rule order.
fn files() -> Vec<(String, String)> {
    let docs = workspace().join("docs");
    let index = Document::read(&Checked::new("docs/rules.md", "docs"));
    let chapters = index
        .destinations("Chapters")
        // The introduction links files of the folders as examples.
        .filter(|link| link.starts_with("rules/") && link.matches('/').count() == 1);
    let mut files = Vec::new();
    for chapter in chapters {
        files.push((chapter.to_owned(), read_text(&docs.join(chapter))));
        let folder = folder(chapter);
        if !docs.join(folder).is_dir() {
            continue;
        }
        let mut parts: Vec<(String, String)> = markdown_in(&docs.join(folder))
            .into_iter()
            .map(|path| {
                let stem = path.file_stem().expect("a file has a name");
                let stem = stem.to_str().expect("a rule's file name is UTF-8");
                (stem.to_owned(), read_text(&path))
            })
            .collect();
        // By number, so that GEN-10 follows GEN-9. A family's file has no
        // number and is ordered by its name.
        parts.sort_by(|(a, _), (b, _)| {
            let key = |stem| rule_parts(stem).unwrap_or((stem, 0));
            key(a.as_str()).cmp(&key(b.as_str()))
        });
        files.extend(
            parts
                .into_iter()
                .map(|(stem, text)| (format!("{folder}/{stem}.md"), text)),
        );
    }
    files
}

/// The entries of every file under `docs/rules/`, in the order of
/// [`files`].
fn rows() -> Vec<Row> {
    let rows = rows_in(&files());
    assert!(!rows.is_empty(), "docs/rules/ has no rule entry");
    rows
}

/// The entries of `files`, each a path and its text: under each `## RULE`
/// heading, the lines of the form `stage: state`. Panics where a rule has
/// a second heading, in the same file or in another.
fn rows_in(files: &[(String, String)]) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut headed = BTreeSet::new();
    for (file, text) in files {
        let mut rule: Option<&str> = None;
        for (index, line) in text.lines().enumerate() {
            let at = format!("docs/{file} line {}", index + 1);
            if let Some(heading) = line.strip_prefix("## ") {
                rule = rule_parts(heading).map(|_| heading);
                if let Some(rule) = rule {
                    assert!(headed.insert(rule), "{at}: a second heading for {rule}");
                }
                continue;
            }
            if let (Some(rule), Some((stage, state))) = (rule, stage_and_state(line)) {
                rows.push(Row {
                    rule: rule.to_owned(),
                    stage: stage.to_owned(),
                    state: state.to_owned(),
                    file: file.clone(),
                    at,
                });
            }
        }
    }
    rows
}

#[test]
fn shared_rule_head_scripts_are_byte_identical_where_both_pins_have_them() {
    let root = workspace().join("spec");
    for name in RULE_HEAD_SCRIPTS {
        let script = |repo: &str| {
            let folder = match repo {
                "hgl_spec" => root.join("hgl_spec/scripts"),
                "hgl_core" => root.join("hgl_core/scripts"),
                _ => unreachable!("a rule-head script pin"),
            };
            fs::read(folder.join(name)).unwrap_or_else(|error| panic!("{repo}/{name}: {error}"))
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

/// Whether `file` is the place of `rule`: in a folder, the file of its family
/// for core and of its full ID for any other chapter. The page of a chapter
/// is the place only where the chapter has no folder.
fn in_its_file(file: &str, rule: &str, has_folder: bool) -> bool {
    let (family, _) = rule_parts(rule).expect("an entry holds a rule ID");
    // `rules/x.md` or `rules/x/NAME.md`.
    match folder(file).split('/').collect::<Vec<_>>()[..] {
        ["rules", _] => !has_folder,
        ["rules", "core", name] => name == family,
        ["rules", _, name] => name == rule,
        _ => false,
    }
}

#[test]
fn a_rule_of_a_chapter_with_a_folder_is_in_the_file_of_its_name() {
    let docs = workspace().join("docs");
    for row in rows() {
        let has_folder = docs.join(folder(&row.file)).is_dir();
        assert!(
            in_its_file(&row.file, &row.rule, has_folder),
            "{}: {} is in the wrong file",
            row.at,
            row.rule
        );
    }
}

#[test]
fn only_core_names_a_file_by_its_family() {
    assert!(in_its_file("rules/core/NUM.md", "NUM-1", false));
    assert!(!in_its_file("rules/core/NUM-1.md", "NUM-1", false));
    assert!(in_its_file("rules/x/NEW-1.md", "NEW-1", false));
    assert!(!in_its_file("rules/x/NEW.md", "NEW-1", false));
    assert!(!in_its_file("rules/x/NEW-2.md", "NEW-1", false));
    assert!(in_its_file("rules/x.md", "NEW-1", false));
    assert!(!in_its_file("rules/x.md", "NEW-1", true));
}

#[test]
#[should_panic(expected = "docs/rules/x/NEW-1.md line 1: a second heading for NEW-1")]
fn a_rule_given_in_two_files_is_refused() {
    // Two stages, so that no entry is repeated: only the heading is.
    let file = |name: &str, text: &str| (name.to_owned(), text.to_owned());
    rows_in(&[
        file("rules/x.md", "# X\n\n## NEW-1\n\nparser: done\n"),
        file("rules/x/NEW-1.md", "## NEW-1\n\nanalyser: done\n"),
    ]);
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
