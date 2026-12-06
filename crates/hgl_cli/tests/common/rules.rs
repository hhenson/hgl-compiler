//! The rules the pinned specification and core define, read from their
//! Markdown under `spec/`.
//!
//! `rule_table.rs` checks `docs/rules/` against them, and a checked
//! document's citations are checked against them (see `checked.rs`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use super::workspace;

/// The directories that hold the pinned documents' rules, relative to
/// the workspace root: the specification's language chapters and core's
/// chapters.
const RULE_DIRECTORIES: [&str; 2] = ["spec/hgl_spec/spec/language", "spec/hgl_core/spec"];

/// Splits a rule ID into its family and number: `LEX-8` gives `("LEX", 8)`.
/// Text that is not a rule ID gives `None`.
pub fn rule_parts(text: &str) -> Option<(&str, u32)> {
    let (family, number) = text.split_once('-')?;
    let is_family = !family.is_empty() && family.bytes().all(|byte| byte.is_ascii_uppercase());
    let is_number = !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit());
    if is_family && is_number {
        Some((family, number.parse().ok()?))
    } else {
        None
    }
}

/// The rules the pinned documents define, each with the chapter that
/// defines it, relative to the workspace root:
/// `spec/hgl_spec/spec/language/source-text.md` for `LEX-8`.
///
/// A definition is a list item that opens with the ID in bold:
/// `- **LEX-8.** Nested generic closers ...`.
pub fn rules_defined() -> BTreeMap<String, PathBuf> {
    let root = workspace();
    let mut defined = BTreeMap::new();
    for directory in RULE_DIRECTORIES {
        for chapter in markdown_in(&root.join(directory)) {
            let text = fs::read_to_string(&chapter).unwrap_or_else(|error| {
                panic!(
                    "cannot read {}: {error}; are the `spec/` submodules checked out?",
                    chapter.display()
                )
            });
            let relative = Path::new(directory).join(chapter.file_name().expect("a file name"));
            for line in text.lines() {
                let rule = line
                    .strip_prefix("- **")
                    .and_then(|rest| rest.split_once(".**"))
                    .map(|(rule, _)| rule);
                if let Some(rule) = rule.filter(|rule| rule_parts(rule).is_some()) {
                    defined.insert(rule.to_owned(), relative.clone());
                }
            }
        }
    }
    assert!(!defined.is_empty(), "no rule found in the pinned documents");
    defined
}

/// Every `.md` file directly inside `directory`, in name order.
fn markdown_in(directory: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(directory).unwrap_or_else(|error| {
        panic!(
            "cannot list {}: {error}; are the `spec/` submodules checked out?",
            directory.display()
        )
    });
    let mut files: Vec<PathBuf> = entries
        .map(|entry| entry.expect("a directory entry").path())
        .filter(|path| path.extension().is_some_and(|found| found == "md"))
        .collect();
    // read_dir promises no order; sorting keeps failure messages stable.
    files.sort();
    files
}
