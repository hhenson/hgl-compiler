//! Reads the rules and the diagnostic catalogue out of the chapters.
//!
//! A rule is a list item that begins `- **ID.**`, up to the next text that
//! is not indented under it. A rule can have parts, `  ID-with-letter.
//! **Title.**` inside the item, and each is found by its own ID too. The
//! catalogue is in `errors-and-diagnostics.md`, and [`table`] reads its tables.
//!
//! Nothing here runs unless `hgl explain` does. `tests/explain.rs` compiles
//! this file into itself to hold it to the pins.

use std::ops::Range;

use hgl_diagnostics::nearest::{Allowance, nearest};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use super::chapters::{CHAPTERS, Chapter};
use super::rule_head::{canonical, words};
use super::table::{self, Kind, is_fence};

/// The chapter that has the catalogue.
const CATALOGUE: &str = "spec/language/errors-and-diagnostics.md";

/// A rule, or a part of one.
pub struct Rule {
    /// `EXPR-5`, or `TYPE-16e` for a part.
    pub id: String,
    /// The title of a part. A whole rule has none.
    pub title: Option<String>,
    /// The title of its chapter.
    pub chapter: String,
    /// The heading in the chapter that it stands under.
    pub section: String,
    /// The file that it is in.
    pub source: &'static Chapter,
    /// Its text as Markdown, without its ID and its title, moved to the margin.
    pub text: String,
}

impl Rule {
    /// The rule's line in a list: `EXPR-5 (Expressions and bindings)`.
    pub fn heading(&self) -> String {
        let mut place = self.chapter.clone();
        // Most rules are under a heading that says only "Rules", and a few
        // are before their chapter's first.
        if !matches!(self.section.as_str(), "" | "Rules") {
            place = format!("{place}, {}", self.section);
        }
        if self.source.repository == "hgl_core" {
            place.push_str("; core");
        }
        match &self.title {
            Some(title) => format!("{}: {title} ({place})", self.id),
            None => format!("{} ({place})", self.id),
        }
    }
}

/// A row of the catalogue.
pub struct Row {
    /// The code, such as `type.mismatch`.
    pub code: String,
    /// The table that it is in.
    pub kind: Kind,
    /// Its category, where the table gives one.
    pub category: Option<String>,
    /// What the code says, where the table gives it.
    pub condition: Option<String>,
    /// Its status, where the table gives one.
    pub status: Option<String>,
    /// The rules it cites, in the row's order.
    pub rules: Vec<String>,
}

impl Row {
    /// The code as a report writes it: `type/type.mismatch`, and alone where
    /// it has no category.
    pub fn written(&self) -> String {
        match &self.category {
            Some(category) => format!("{category}/{}", self.code),
            None => self.code.clone(),
        }
    }
}

/// The rules and the catalogue of the chapters that `hgl` carries.
pub struct Reference {
    /// Every rule, each followed by its parts.
    pub rules: Vec<Rule>,
    /// Every row of the catalogue.
    pub rows: Vec<Row>,
    /// The chapter that has the catalogue.
    pub catalogue: &'static Chapter,
}

/// What a question names.
pub enum Found<'a> {
    /// One rule.
    Rule(&'a Rule),
    /// The rows of one code: two where it is both a rejection and a failure.
    Code(Vec<&'a Row>),
}

impl Reference {
    /// Reads the chapters.
    pub fn read() -> Reference {
        let rules: Vec<Rule> = CHAPTERS.iter().flat_map(rules_in).collect();
        let catalogue = CHAPTERS
            .iter()
            .find(|chapter| chapter.path == CATALOGUE)
            .expect("the chapters hold the catalogue");
        let rows = rows_in(catalogue.text, &rules);
        Reference {
            rules,
            rows,
            catalogue,
        }
    }

    /// The rule with this ID.
    pub fn rule(&self, id: &str) -> Option<&Rule> {
        self.rules.iter().find(|rule| rule.id == id)
    }

    /// Finds a rule by its ID, or a code, with or without its category.
    pub fn find(&self, name: &str) -> Option<Found<'_>> {
        if let Some(rule) = self.rule(name) {
            return Some(Found::Rule(rule));
        }
        let rows: Vec<&Row> = self
            .rows
            .iter()
            .filter(|row| row.code == name || row.written() == name)
            .collect();
        (!rows.is_empty()).then_some(Found::Code(rows))
    }

    /// The rows that cite a rule or one of its parts.
    pub fn rows_of(&self, rule: &str) -> Vec<&Row> {
        let of_rule = |cited: &String| {
            cited
                .strip_prefix(rule)
                .is_some_and(|part| part.bytes().all(|byte| byte.is_ascii_lowercase()))
        };
        self.rows
            .iter()
            .filter(|row| row.rules.iter().any(of_rule))
            .collect()
    }

    /// The rule or code whose name is nearest to one that was not found, as
    /// [`nearest`] judges it. Capitals and small letters count as the same.
    pub fn nearest(&self, name: &str) -> Option<String> {
        let ids = self.rules.iter().map(|rule| rule.id.clone());
        // A code is found with its category and without it. Only a name with a
        // category is compared with both.
        let codes = self.rows.iter().flat_map(|row| {
            let written = name.contains('/').then(|| row.written());
            written.into_iter().chain([row.code.clone()])
        });
        let asked = name.to_lowercase();
        // Each name in small letters, and as it is written.
        let names: Vec<(String, String)> = ids
            .chain(codes)
            .map(|known| (known.to_lowercase(), known))
            .collect();
        // `nearest` takes the same name for no other, and here it is the one
        // that was meant.
        let same = names.iter().find(|(small, _)| *small == asked);
        let (_, known) = same.or_else(|| {
            let small = names.iter().map(|(small, _)| small.as_str());
            let near = nearest(&asked, small, &Allowance::default(), |_| true)?;
            names.iter().find(|(small, _)| small == near)
        })?;
        Some(known.clone())
    }
}

/// The ID of the part of `rule` that `line` of its item begins:
/// `TYPE-16e. **Title.** text`.
fn part_head<'a>(rule: &str, line: &'a str) -> Option<&'a str> {
    let (id, rest) = line.split_once(". ")?;
    let letters = id.strip_prefix(rule)?;
    (!letters.is_empty()
        && letters.bytes().all(|byte| byte.is_ascii_lowercase())
        && rest.starts_with("**"))
    .then_some(id)
}

/// The rules of a chapter, each followed by its parts.
fn rules_in(source: &'static Chapter) -> Vec<Rule> {
    let lines: Vec<&str> = source.text.lines().collect();
    let (mut chapter, mut section) = (String::new(), String::new());
    let mut rules = Vec::new();
    let mut fenced = false;
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at];
        at += 1;
        if is_fence(line) {
            fenced = !fenced;
        } else if fenced {
            // A `#` here is a comment of an example.
        } else if let Some(title) = line.strip_prefix("# ") {
            chapter = plain(title);
        } else if line.starts_with("##") {
            section = plain(line.trim_start_matches('#').trim());
        } else if let Some(id) = canonical(line) {
            let (_, first) = line.split_once(".** ").expect("a rule's head has its end");
            let end = item_end(&lines, at);
            let mut text = vec![first];
            // The list item's indent is not part of its text.
            text.extend(
                lines[at..end]
                    .iter()
                    .map(|l| l.strip_prefix("  ").unwrap_or(l)),
            );
            at = end;
            let rule = |id: &str, title, text| Rule {
                id: id.to_owned(),
                title,
                chapter: chapter.clone(),
                section: section.clone(),
                source,
                text,
            };
            rules.push(rule(id, None, joined(&text)));
            for (part, range) in parts(id, &text) {
                let written = joined(&text[range]);
                let (title, text) = titled(part, &written);
                rules.push(rule(part, Some(title), text));
            }
        }
    }
    rules
}

/// The line after the last of the item whose second line is `from`. A fenced
/// block that follows the item directly is the rule's too, and so is a table
/// that the item's last paragraph introduces.
fn item_end(lines: &[&str], from: usize) -> usize {
    let indented = |line: &&str| line.is_empty() || line.starts_with(' ');
    let end = from + lines[from..].iter().take_while(|l| indented(l)).count();
    match lines.get(end) {
        Some(line) if line.starts_with('|') && introduces_table(&lines[from - 1..end]) => {
            end + lines[end..]
                .iter()
                .take_while(|l| l.starts_with('|'))
                .count()
        }
        Some(line) if is_fence(line) => {
            let body = &lines[end + 1..];
            end + 1
                + body
                    .iter()
                    .position(|l| is_fence(l))
                    .map_or(body.len(), |at| at + 1)
        }
        _ => end,
    }
}

/// Whether the last paragraph of an item introduces the table after it: "The
/// expected output is:" or "observes what this table gives" (CAP-8). Another
/// table there is the chapter's, as the operators after OPS-17 are.
fn introduces_table(item: &[&str]) -> bool {
    let mut paragraph: Vec<&str> = item
        .iter()
        .rev()
        .map(|line| line.trim())
        .skip_while(|line| line.is_empty())
        .take_while(|line| !line.is_empty())
        .collect();
    paragraph.reverse();
    let paragraph = paragraph.join(" ");
    paragraph.ends_with(':') || paragraph.contains("this table")
}

/// The parts of `rule`, each with its lines in the rule's `text`.
fn parts<'a>(rule: &str, text: &[&'a str]) -> Vec<(&'a str, Range<usize>)> {
    let mut heads = Vec::new();
    let mut fenced = false;
    for (at, line) in text.iter().enumerate() {
        fenced ^= is_fence(line);
        if !fenced && let Some(id) = part_head(rule, line) {
            heads.push((id, at));
        }
    }
    let ends: Vec<usize> = heads.iter().skip(1).map(|&(_, at)| at).collect();
    heads
        .into_iter()
        .zip(ends.into_iter().chain([text.len()]))
        .map(|((id, at), end)| (id, at..end))
        .collect()
}

/// Splits the text of a part into its title and what follows it. The title
/// can run over a line's end.
fn titled(id: &str, written: &str) -> (String, String) {
    let body = written[id.len()..].trim_start_matches(". ");
    let body = body.strip_prefix("**").unwrap_or(body);
    let (title, text) = body.split_once("**").unwrap_or(("", body));
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    (
        plain(title.trim_end_matches('.')),
        text.trim_start().to_owned(),
    )
}

/// Lines as one text, without the empty ones at its end.
fn joined(lines: &[&str]) -> String {
    lines.join("\n").trim_end().to_owned()
}

/// The rows of the catalogue in `text`. Of what a row cites only the IDs of
/// `rules` are kept: `UTF-8` has the form of one.
pub fn rows_in(text: &str, rules: &[Rule]) -> Vec<Row> {
    table::entries(text)
        .into_iter()
        .map(|entry| Row {
            rules: cited(entry.citing.as_deref().unwrap_or_default(), rules),
            code: entry.code,
            kind: entry.kind,
            category: entry.category,
            condition: entry.condition,
            status: entry.status,
        })
        .collect()
}

/// The rules that `text` names, each once.
fn cited(text: &str, rules: &[Rule]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for word in words(text) {
        if word.contains('-')
            && !found.iter().any(|id| id == word)
            && rules.iter().any(|rule| rule.id == word)
        {
            found.push(word.to_owned());
        }
    }
    found
}

/// Markdown as text for a terminal: a link is its text alone, and bold and
/// slanted text has no marks. All else, code blocks and tables among it,
/// stays as it is written.
pub fn plain(markdown: &str) -> String {
    /// A link or a marked text that is open, and what was found inside it.
    struct Open {
        whole: Range<usize>,
        inner: Option<Range<usize>>,
    }
    let mut open: Vec<Open> = Vec::new();
    let mut cuts: Vec<Range<usize>> = Vec::new();
    for (event, range) in Parser::new_ext(markdown, Options::ENABLE_TABLES).into_offset_iter() {
        if let Event::End(TagEnd::Link | TagEnd::Strong | TagEnd::Emphasis) = event {
            let ended = open.pop().expect("an end follows its start");
            if let Some(inner) = ended.inner {
                cuts.push(ended.whole.start..inner.start);
                cuts.push(inner.end..ended.whole.end);
            }
            continue;
        }
        if let Some(around) = open.last_mut() {
            let inner = around.inner.get_or_insert(range.clone());
            inner.start = inner.start.min(range.start);
            inner.end = inner.end.max(range.end);
        }
        if let Event::Start(Tag::Link { .. } | Tag::Strong | Tag::Emphasis) = event {
            open.push(Open {
                whole: range,
                inner: None,
            });
        }
    }
    cuts.sort_by_key(|cut| cut.start);
    let mut text = String::with_capacity(markdown.len());
    let mut kept = 0;
    for cut in cuts {
        text.push_str(&markdown[kept..cut.start]);
        kept = cut.end;
    }
    text.push_str(&markdown[kept..]);
    text
}
