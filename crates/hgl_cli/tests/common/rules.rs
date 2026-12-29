//! One index of the pinned rule heads for the stage table and document links.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use pulldown_cmark::{Event, Tag, TagEnd};

use super::common::workspace;
use super::markdown::{markdown, markdown_in, read_text};

/// Splits a rule ID into its family and number, e.g. `LEX-8` into `("LEX", 8)`.
pub fn rule_parts(text: &str) -> Option<(&str, u32)> {
    let (family, number) = text.split_once('-')?;
    if family.is_empty()
        || !family.bytes().all(|b| b.is_ascii_uppercase())
        || !number.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Some((family, number.parse().ok()?))
}

/// Rule IDs in prose or source comments, as whole words.
pub fn rule_shaped(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .filter(|piece| rule_parts(piece).is_some())
}

/// Rules and their defining chapters, read once per test program.
pub fn rules_defined() -> &'static BTreeMap<String, PathBuf> {
    // LazyLock shares the completed index across concurrent tests.
    static RULES: LazyLock<BTreeMap<String, PathBuf>> = LazyLock::new(|| {
        let mut rules = BTreeMap::new();
        for directory in ["spec/hgl_spec/spec/language", "spec/hgl_core/spec"] {
            for path in markdown_in(&workspace().join(directory)) {
                let chapter = path.strip_prefix(workspace()).unwrap();
                read_chapter(chapter, &read_text(&path), &mut rules);
            }
        }
        assert!(!rules.is_empty(), "no rules in the pinned chapters");
        rules
    });
    &RULES
}

/// The number of words of each rule that a chapter defines: those of its list
/// item, and of a table that directly follows it. An illustration is not the
/// rule: neither a code block inside the item nor what comes after the item.
pub fn rule_words(text: &str, words: &mut BTreeMap<String, usize>) {
    let count = |range: &Range<usize>| text[range.clone()].split_whitespace().count();
    let code: Vec<_> = markdown(text)
        .filter(|(event, _, _)| matches!(event, Event::Start(Tag::CodeBlock(_))))
        .map(|(_, range, _)| range)
        .collect();
    for (event, range, _) in markdown(text) {
        if let Event::Start(Tag::Item) = event
            && let Some(head) = text[range.clone()].strip_prefix("- **")
            && let Some((id, _)) = head.split_once(".** ")
            && rule_parts(id).is_some()
        {
            let table = text[range.end..]
                .trim_start()
                .lines()
                .take_while(|line| line.starts_with('|'))
                .flat_map(str::split_whitespace)
                .count();
            let shown: usize = code
                .iter()
                .filter(|block| range.start <= block.start && block.end <= range.end)
                .map(count)
                .sum();
            words.insert(id.to_owned(), count(&range) - shown + table);
        }
    }
}

/// Include near misses so a malformed ID cannot disappear from the table.
fn candidate(text: &str) -> bool {
    text.split_once('-').is_some_and(|(family, rest)| {
        family.starts_with(|c: char| c.is_ascii_uppercase())
            && family
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            && rest.starts_with(char::is_numeric)
    })
}

/// Only `- **ID.** text` defines a rule. Read visible text so a link
/// or code span in bold cannot hide a malformed head.
pub(crate) fn read_chapter(chapter: &Path, text: &str, rules: &mut BTreeMap<String, PathBuf>) {
    let mut bold = Vec::<String>::new();
    for (event, range, line) in markdown(text) {
        match event {
            Event::Start(Tag::Item) => {
                // An unclosed delimiter produces no Strong event.
                if let Some(head) = text[range].lines().next().unwrap().strip_prefix("- **")
                    && candidate(head)
                {
                    assert!(
                        head.split_once(".** ")
                            .is_some_and(|(id, _)| rule_parts(id).is_some()),
                        "{}:{line}: malformed rule head",
                        chapter.display()
                    );
                }
            }
            Event::Start(Tag::Strong) => bold.push(String::new()),
            Event::Text(words) | Event::Code(words) => {
                if let Some(span) = bold.last_mut() {
                    span.push_str(&words);
                }
            }
            Event::End(TagEnd::Strong) => {
                let head = bold.pop().unwrap();
                if !candidate(&head) {
                    continue;
                }
                let id = head.trim_end_matches('.');
                let prefix = text[..range.start].rsplit('\n').next().unwrap();
                assert!(
                    rule_parts(id).is_some()
                        && prefix == "- "
                        && text[range.clone()] == format!("**{id}.**")
                        && text[range.end..]
                            .strip_prefix(' ')
                            .is_some_and(|s| s.starts_with(|c: char| !c.is_whitespace())),
                    "{}:{line}: expected `- **ID.** text`, found {head}",
                    chapter.display()
                );
                assert!(
                    rules.insert(id.to_owned(), chapter.to_owned()).is_none(),
                    "{}:{line}: duplicate rule {id}",
                    chapter.display()
                );
            }
            _ => {}
        }
    }
}
