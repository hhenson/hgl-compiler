//! The rules the pinned specification and core define, read from their
//! Markdown under `spec/`.
//!
//! `rule_table.rs` checks `docs/rules/` against them, and a checked
//! document's citations are checked against them (see `checked.rs`).

use std::collections::BTreeMap;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

use pulldown_cmark::{Event, Parser, Tag, TagEnd};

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
            for rule in rules_in_chapter(&relative, &text).unwrap_or_else(|error| panic!("{error}"))
            {
                defined.insert(rule, relative.clone());
            }
        }
    }
    assert!(!defined.is_empty(), "no rule found in the pinned documents");
    defined
}

/// One Markdown strong span and its visible text.
struct StrongSpan {
    /// The complete source span, including its delimiters.
    source: Range<usize>,
    /// Text events inside the span, used to recognise a rule-ID candidate.
    text: String,
}

/// Whether a list item's opening candidate produced a Markdown strong span.
struct ItemSpan {
    /// The complete list-item source, including its bullet.
    source: Range<usize>,
    /// True when the strong span opens immediately after the `- ` bullet.
    opening_strong: bool,
}

/// Reads every rule definition in one chapter.
///
/// Markdown parsing keeps fenced and inline code out of the rule table and
/// gives each strong span's exact source range. Until the pins take
/// hgl_spec#325 and hgl_core#246, the accepted heads are the top-level list
/// items `- **ID.** text`, `- **ID. Title.** text` and
/// `- **ID — Title.** text`. Every other strong span beginning with a rule-ID
/// candidate is an error naming the chapter and line.
pub fn rules_in_chapter(chapter: &Path, text: &str) -> Result<Vec<String>, String> {
    let mut rules = Vec::new();
    let mut strong: Vec<StrongSpan> = Vec::new();
    let mut items: Vec<ItemSpan> = Vec::new();
    for (event, range) in Parser::new(text).into_offset_iter() {
        match event {
            Event::Start(Tag::Item) => items.push(ItemSpan {
                source: range,
                opening_strong: false,
            }),
            Event::End(TagEnd::Item) => {
                let item = items.pop().expect("a list item ends once begun");
                let source = &text[item.source.clone()];
                if !item.opening_strong
                    && source
                        .strip_prefix("- **")
                        .and_then(rule_candidate)
                        .is_some()
                {
                    return Err(chapter_error(
                        chapter,
                        text,
                        item.source.start,
                        "unsupported or unterminated bold rule head",
                    ));
                }
            }
            Event::Start(Tag::Strong) => {
                if let Some(item) = items.last_mut()
                    && range.start == item.source.start + 2
                    && text[item.source.clone()].starts_with("- **")
                {
                    item.opening_strong = true;
                }
                strong.push(StrongSpan {
                    source: range,
                    text: String::new(),
                });
            }
            Event::End(TagEnd::Strong) => {
                let span = strong.pop().expect("a strong span ends once begun");
                if let Some(rule) = rule_in_strong(chapter, text, &span)? {
                    rules.push(rule);
                }
            }
            Event::Text(words) | Event::Code(words) => {
                if let Some(span) = strong.last_mut() {
                    span.text.push_str(&words);
                }
            }
            Event::SoftBreak => {
                if let Some(span) = strong.last_mut() {
                    span.text.push('\n');
                }
            }
            _ => {}
        }
    }
    Ok(rules)
}

/// Validates one strong span and returns its rule ID when it defines a rule.
fn rule_in_strong(chapter: &Path, text: &str, span: &StrongSpan) -> Result<Option<String>, String> {
    let Some(rule) = rule_candidate(&span.text) else {
        return Ok(None);
    };
    let error = |message: &str| chapter_error(chapter, text, span.source.start, message);
    let (family, number) = rule.split_once('-').expect("a candidate has a hyphen");
    if !family.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err(error(&format!(
            "bold rule ID candidate `{rule}` has a family that is not uppercase letters"
        )));
    }
    if !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(error(&format!(
            "bold rule ID candidate `{rule}` has a number that is not ASCII digits"
        )));
    }
    if number.parse::<u32>().is_err() {
        return Err(error(&format!(
            "bold rule ID candidate `{rule}` has a number above u32"
        )));
    }

    let source = &text[span.source.clone()];
    let inner = source
        .strip_prefix("**")
        .and_then(|rest| rest.strip_suffix("**"));
    let Some(inner) = inner else {
        return Err(error(&format!(
            "bold rule ID `{rule}` must use `**`, not another strong delimiter"
        )));
    };
    let suffix = &inner[rule.len()..];
    let titled = |prefix: &str| {
        suffix.strip_prefix(prefix).is_some_and(|title| {
            title
                .strip_suffix('.')
                .is_some_and(|title| !title.trim().is_empty())
        })
    };
    if suffix != "." && !titled(". ") && !titled(" — ") {
        return Err(error(&format!(
            "unsupported bold rule head `{source}`; expected `- **ID.** text`, \
             `- **ID. Title.** text` or `- **ID — Title.** text`"
        )));
    }

    let line_start = text[..span.source.start]
        .rfind('\n')
        .map_or(0, |newline| newline + 1);
    let after = &text[span.source.end..];
    let line_end = after.find('\n').unwrap_or(after.len());
    let text_follows = after[..line_end].strip_prefix(' ').is_some_and(|rest| {
        rest.chars()
            .next()
            .is_some_and(|character| !character.is_whitespace())
    });
    if &text[line_start..span.source.start] != "- " || !text_follows {
        return Err(error(&format!(
            "rule `{rule}` does not begin a `- **{rule}.** text` top-level list item"
        )));
    }
    Ok(Some(rule.to_owned()))
}

/// The `FAMILY-NUMBER` candidate at the start of `text`.
///
/// The number stops at the end of its digit run. Trailing letters or hyphens
/// remain in the strong span and make its form invalid rather than hiding the
/// candidate from the gate.
fn rule_candidate(text: &str) -> Option<&str> {
    let mut characters = text.char_indices();
    let (_, first) = characters.next()?;
    if !first.is_ascii_uppercase() {
        return None;
    }
    let mut hyphen = None;
    for (index, character) in characters.by_ref() {
        if character == '-' {
            hyphen = Some(index);
            break;
        }
        if !(character.is_ascii_uppercase() || character.is_ascii_digit()) {
            return None;
        }
    }
    let number_start = hyphen? + 1;
    let mut number_end = number_start;
    for (index, character) in characters {
        if !character.is_numeric() {
            break;
        }
        number_end = index + character.len_utf8();
    }
    if number_end == number_start {
        None
    } else {
        Some(&text[..number_end])
    }
}

/// An error with a chapter's one-based source line.
fn chapter_error(chapter: &Path, text: &str, offset: usize, message: &str) -> String {
    let line = text[..offset].matches('\n').count() + 1;
    format!("{}:{line}: {message}", chapter.display())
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
