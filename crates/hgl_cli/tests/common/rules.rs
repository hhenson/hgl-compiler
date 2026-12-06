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
/// A definition is a list item that opens with the ID in bold. Until the
/// pins take hgl_spec#325 and hgl_core#246, all three written forms are read:
/// `- **LEX-8.**`, `- **IDX-1. Read identities.**` and
/// `- **CORE-1 — Purpose.**`. A bold rule ID in any other form is an error.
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
            for (index, line) in text.lines().enumerate() {
                match rule_head(line) {
                    Ok(Some(rule)) => {
                        defined.insert(rule.to_owned(), relative.clone());
                    }
                    Ok(None) => {}
                    Err(error) => panic!("{}:{}: {error}", relative.display(), index + 1),
                }
            }
        }
    }
    assert!(!defined.is_empty(), "no rule found in the pinned documents");
    defined
}

/// Reads the rule ID at the head of a list item, if the item has one.
///
/// The three temporary forms are `**ID.**`, `**ID. Title.**` and
/// `**ID — Title.**`. Another form of a bold rule ID is an error rather than
/// a rule silently omitted from the table.
pub fn rule_head(line: &str) -> Result<Option<&str>, String> {
    let Some(rest) = line.strip_prefix("- **") else {
        return Ok(None);
    };
    let Some((head, _)) = rest.split_once("**") else {
        return if rule_prefix(rest).is_some() {
            Err(format!("unterminated bold rule head: `{line}`"))
        } else {
            Ok(None)
        };
    };
    let Some(rule) = rule_prefix(head) else {
        return Ok(None);
    };
    let suffix = &head[rule.len()..];
    let titled = |prefix: &str| {
        suffix.strip_prefix(prefix).is_some_and(|title| {
            title
                .strip_suffix('.')
                .is_some_and(|title| !title.is_empty())
        })
    };
    if suffix == "." || titled(". ") || titled(" — ") {
        Ok(Some(rule))
    } else {
        Err(format!(
            "unsupported bold rule head `- **{head}**`; expected `- **ID.**`, \
             `- **ID. Title.**` or `- **ID — Title.**`"
        ))
    }
}

/// The rule ID at the start of `text`, before its punctuation or title.
fn rule_prefix(text: &str) -> Option<&str> {
    let end = text
        .find(|character: char| {
            !(character.is_ascii_uppercase() || character.is_ascii_digit() || character == '-')
        })
        .unwrap_or(text.len());
    let rule = &text[..end];
    rule_parts(rule).map(|_| rule)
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
