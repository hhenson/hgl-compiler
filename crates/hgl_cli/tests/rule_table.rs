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
//!   code cites: its crates' Rust, and the C++ of its runtime library;
//! * the entries of one rule are together and a family's rules are in
//!   order;
//! * once both pins participate, their two shared rule-head scripts are
//!   complete pairs and byte-identical.
//!
//! An entry is a stage's line `stage: state` under the rule's `## RULE`
//! heading. They do not check that a `done` or `partial` entry is true. The stage's
//! own tests do that; this file only stops the table claiming a rule
//! nothing mentions.

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use common::rules::{rule_parts, rules_defined, rules_in_chapter};
use common::{scratch, workspace};

/// The stages an entry may name, each with the crates that implement it.
///
/// A stage with no crate yet has an empty list. Marking one of its rows
/// `done` or `partial` fails until its crates are added here.
const STAGES: [(&str, &[&str]); 12] = [
    ("lexer", &["hgl_source", "hgl_lexer"]),
    ("parser", &["hgl_parser"]),
    ("formatter", &[]),
    ("analyser", &["hgl_analyser", "hgl_value_rules"]),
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

/// The stages whose runtime library is part of them, each with the
/// library's directory under the workspace root. Its C++ sources and
/// tests cite the rules they implement as the crates' Rust does.
const LIBRARIES: [(&str, &str); 1] = [("hgraph", "runtime/hgraph")];

/// The extensions of the C++ files of a runtime library.
const CPP: [&str; 2] = ["h", "cpp"];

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

/// Reads a file under the workspace root as text.
fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| {
        panic!(
            "cannot read {}: {error}; are the `spec/` submodules checked out?",
            path.display()
        )
    })
}

/// The first shared rule-head script missing from either pin or whose bytes
/// differ. The check stays inactive until each pin contains at least one of
/// the scripts; after that, both complete pairs are required.
fn differing_rule_head_script(spec: &Path, core: &Path) -> Option<&'static str> {
    let participates = |directory: &Path| {
        RULE_HEAD_SCRIPTS
            .iter()
            .any(|name| directory.join(name).is_file())
    };
    if !participates(spec) || !participates(core) {
        return None;
    }
    for name in RULE_HEAD_SCRIPTS {
        let spec_file = spec.join(name);
        let core_file = core.join(name);
        if !spec_file.is_file() || !core_file.is_file() {
            return Some(name);
        }
        let spec_bytes = fs::read(&spec_file).expect("the specification's script is readable");
        let core_bytes = fs::read(&core_file).expect("core's script is readable");
        if spec_bytes != core_bytes {
            return Some(name);
        }
    }
    None
}

/// Every file under `directory`, at any depth, whose extension is one of
/// `extensions`.
fn files_under(directory: &Path, extensions: &[&str]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    // A list of directories still to visit stands in for recursion.
    let mut pending = vec![directory.to_path_buf()];
    while let Some(next) = pending.pop() {
        let entries = fs::read_dir(&next)
            .unwrap_or_else(|error| panic!("cannot list {}: {error}", next.display()));
        for entry in entries {
            let path = entry.expect("a directory entry").path();
            if path.is_dir() {
                pending.push(path);
            } else if path
                .extension()
                .is_some_and(|found| extensions.iter().any(|wanted| found == *wanted))
            {
                found.push(path);
            }
        }
    }
    found
}

/// Every rule ID that appears anywhere in `text`, as in a comment that
/// says "LEX-8: digits then letters are a duration".
fn rules_mentioned(text: &str) -> BTreeSet<String> {
    // Cutting at every character that cannot be part of an ID leaves the
    // IDs, and many other words, as whole pieces.
    text.split(|character: char| !(character.is_ascii_alphanumeric() || character == '-'))
        .filter(|piece| rule_parts(piece).is_some())
        .map(str::to_owned)
        .collect()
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
    let index = read(&workspace().join("docs/rules.md"));
    // The chapters are the index's links `- [Title](rules/name.md)`.
    let chapters: Vec<&str> = index
        .lines()
        .filter_map(|line| {
            line.strip_prefix("- [")?
                .split_once("](")?
                .1
                .strip_suffix(')')
        })
        .filter(|link| link.starts_with("rules/"))
        .collect();
    assert!(!chapters.is_empty(), "docs/rules.md lists no chapter");
    let mut rows = Vec::new();
    for chapter in chapters {
        let text = read(&workspace().join("docs").join(chapter));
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
fn a_stage_name_can_contain_hyphens() {
    assert_eq!(
        stage_and_state("hgl-rust: partial"),
        Some(("hgl-rust", "partial"))
    );
    assert_eq!(
        stage_and_state("unknown-target: done"),
        Some(("unknown-target", "done"))
    );
    assert_eq!(stage_and_state("hgl--rust: partial"), None);
    assert_eq!(stage_and_state("hgl-rust: not-yet"), None);
}

/// Scans a synthetic chapter with a stable name for error assertions.
fn chapter(text: &str) -> Result<Vec<String>, String> {
    rules_in_chapter(Path::new("spec/chapter.md"), text)
}

/// Asserts that a synthetic chapter is rejected and returns its error.
fn bad_chapter(text: &str) -> String {
    let error = match chapter(text) {
        Err(error) => error,
        Ok(rules) => panic!("the malformed chapter {text:?} was accepted: {rules:?}"),
    };
    assert!(
        error.starts_with("spec/chapter.md:"),
        "error has no chapter and line: {error}"
    );
    error
}

#[test]
fn the_three_current_rule_head_forms_are_read() {
    for (line, rule) in [
        ("- **LEX-8.** Nested generic closers.", "LEX-8"),
        ("- **IDX-1. Read identities and bindings.** Scope.", "IDX-1"),
        ("- **CORE-1 — Purpose.** Specify the API.", "CORE-1"),
    ] {
        assert_eq!(chapter(line).unwrap(), [rule]);
    }
}

#[test]
fn a_bold_rule_id_in_another_form_is_an_error() {
    for line in [
        "- **IDX-1** Read identities.",
        "- **IDX-1: Read identities.** Scope.",
        "- **IDX-1. Read identities** Scope.",
        "- **CORE-1 — Purpose** Scope.",
        "- **IDX-1. Read identities.",
        "- **IDX-1.**",
        "- **IDX-1.**No space",
        "- **IDX-1.**   ",
        "- **IDX-1.**: No space",
        "- **IDX-1.   .** Blank title",
    ] {
        bad_chapter(line);
    }
    assert!(chapter("- **Bold prose.** Not a rule.").unwrap().is_empty());
}

#[test]
fn a_strong_rule_id_outside_the_top_level_list_form_is_an_error() {
    for line in [
        "**IDX-1.** No bullet.",
        "* **IDX-1.** Another bullet.",
        "  - **IDX-1.** Indented.",
        "-  **IDX-1.** Extra spacing.",
        "- __IDX-1.__ Underscore strong.",
        "### **IDX-1.** A heading.",
        "Prefix **IDX-1.** Mid-line.",
    ] {
        bad_chapter(line);
    }
}

#[test]
fn malformed_rule_id_candidates_are_errors() {
    for line in [
        "- **CORE-1-Purpose.** Scope.",
        "- **CORE-1--Purpose.** Scope.",
        "- **IDX-1A.** Scope.",
        "- **V2-1.** Scope.",
        "- **IDX-１.** Scope.",
        "- **IDX-4294967296.** Scope.",
    ] {
        bad_chapter(line);
    }
    assert_eq!(
        chapter("- **ONE-4294967295.** The maximum.\n- **ONE-0000000000001.** Leading zeroes.")
            .unwrap(),
        ["ONE-4294967295", "ONE-0000000000001"]
    );
}

#[test]
fn fenced_and_inline_code_do_not_define_rules() {
    let text = "````text\n\
                ```\n\
                - **ONE-1. A title.** In a fence.\n\
                ```\n\
                ~~~hgl\n\
                - **TWO-2.** Also in a fence.\n\
                ~~~\n\
                ````\n\
                Write `- **THREE-3. A title.**` as code.\n\
                Write `- **FOUR-4. A title.**\n\
                across a soft wrap` as code.\n";
    assert!(chapter(text).unwrap().is_empty());
}

#[test]
fn code_spans_do_not_hide_a_later_strong_rule_id() {
    bad_chapter("With `**kwargs` in prose, **FN-2 — Title.** is malformed.");
    bad_chapter("- An unmatched ` here.\n- **IDX-1** A literal ` here.");
}

#[test]
fn markdown_delimiter_rules_are_used() {
    assert!(chapter("prefix__IDX-1__suffix").unwrap().is_empty());
    bad_chapter("- ***IDX-1. Read identities.*** Scope.");
}

#[test]
fn an_error_names_the_chapter_and_source_line() {
    let error = bad_chapter("Prose.\n\n### **IDX-1.** A heading.\n");
    assert!(error.starts_with("spec/chapter.md:3:"), "{error}");
}

#[test]
fn shared_rule_head_scripts_are_byte_identical_where_both_pins_have_them() {
    let root = workspace();
    let difference = differing_rule_head_script(
        &root.join("spec/hgl_spec/scripts"),
        &root.join("spec/hgl_core/scripts"),
    );
    assert_eq!(
        difference, None,
        "the rule-head script differs between the specification and core pins: {difference:?}"
    );
}

#[test]
fn a_difference_in_either_shared_rule_head_script_is_named() {
    for different in RULE_HEAD_SCRIPTS {
        let root = scratch(&format!("rule-head-scripts-{different}"));
        let spec = root.join("spec");
        let core = root.join("core");
        fs::create_dir_all(&spec).unwrap();
        fs::create_dir_all(&core).unwrap();
        for name in RULE_HEAD_SCRIPTS {
            fs::write(spec.join(name), "same").unwrap();
            fs::write(core.join(name), "same").unwrap();
        }
        fs::write(core.join(different), "different").unwrap();
        assert_eq!(differing_rule_head_script(&spec, &core), Some(different));
    }
}

#[test]
fn a_rule_head_script_is_not_compared_until_both_pins_have_it() {
    let root = scratch("rule-head-script-not-shared");
    let spec = root.join("spec");
    let core = root.join("core");
    fs::create_dir_all(&spec).unwrap();
    fs::create_dir_all(&core).unwrap();
    fs::write(spec.join(RULE_HEAD_SCRIPTS[0]), "specification only").unwrap();
    assert_eq!(differing_rule_head_script(&spec, &core), None);
}

#[test]
fn a_missing_companion_rule_head_script_is_named_once_both_pins_participate() {
    let root = scratch("rule-head-script-missing-companion");
    let spec = root.join("spec");
    let core = root.join("core");
    fs::create_dir_all(&spec).unwrap();
    fs::create_dir_all(&core).unwrap();
    for name in RULE_HEAD_SCRIPTS {
        fs::write(spec.join(name), "same").unwrap();
    }
    fs::write(core.join(RULE_HEAD_SCRIPTS[0]), "same").unwrap();
    assert_eq!(
        differing_rule_head_script(&spec, &core),
        Some(RULE_HEAD_SCRIPTS[1])
    );
}

#[test]
fn the_table_lists_exactly_the_rules_the_pinned_documents_define() {
    let defined: BTreeSet<String> = rules_defined().into_keys().collect();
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
    for (stage, crates) in STAGES {
        // Every rule ID mentioned in the stage's source and tests.
        let mut cited = BTreeSet::new();
        for name in crates {
            for file in files_under(&root.join("crates").join(name), &["rs"]) {
                cited.extend(rules_mentioned(&read(&file)));
            }
        }
        let library = LIBRARIES
            .iter()
            .find(|(owner, _)| *owner == stage)
            .map(|(_, directory)| *directory);
        if let Some(directory) = library {
            for file in files_under(&root.join(directory), &CPP) {
                cited.extend(rules_mentioned(&read(&file)));
            }
        }
        for row in rows() {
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
