//! One index of the pinned rule heads for the stage table and document links.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use pulldown_cmark::{Event, Tag, TagEnd};

use super::common::workspace;
use super::markdown::{markdown, markdown_in, read_text};

#[path = "rule_head.rs"]
mod rule_head;
pub use rule_head::rule_parts;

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
                let start = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
                assert!(
                    range.start == start + 2
                        && rule_head::canonical(&text[start..]) == Some(id)
                        && text[range] == format!("**{id}.**"),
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
