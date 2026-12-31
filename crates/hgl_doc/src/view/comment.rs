//! Projects SDOC comments for publication using the parser's shared layout
//! and fence reader. Each Markdown fragment retains the fences it will display.

use std::collections::HashMap;
use std::rc::Rc;

use hgl_parser::documentation::{Comment, fenced_lines, markdown_examples};
use pulldown_cmark::{Event, Options, Parser, Tag};
use serde::{Serialize, Serializer};
use unicase::UniCase;

/// A comment's normalized text and SDOC-2, SDOC-3 and SDOC-9 layout.
#[derive(Serialize)]
pub(crate) struct CommentDocumentation {
    /// The complete normalized comment.
    pub text: String,
    /// Its first paragraph.
    pub summary: Markdown,
    /// Sections in source order.
    pub sections: Vec<Section>,
    /// HGL fences in source order, with their original Examples ordinals.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub examples: Vec<Example>,
}

/// A recognized SDOC heading, authored heading or unheaded prose.
#[derive(Serialize)]
pub(crate) struct Section {
    /// The heading, if present, including its final colon.
    pub heading: Option<String>,
    /// Whether SDOC-3 defines the heading.
    pub recognized: bool,
    /// The full Markdown, including any structured entries as written.
    pub text: Markdown,
    /// The Markdown outside structured entries.
    #[serde(skip)]
    pub prose: Option<Markdown>,
    /// Named entries of the section, in source order.
    pub entries: Vec<Entry>,
}

/// A key and description from a structured section (SDOC-3).
#[derive(Serialize)]
pub(crate) struct Entry {
    /// The written key.
    pub key: String,
    /// The Markdown description.
    pub text: Markdown,
}

/// A CommonMark HGL fence (SDOC-7, SDOC-9).
#[derive(Serialize)]
pub(crate) struct Example {
    /// The code inside its delimiters.
    pub code: String,
    /// Its position in Examples, or none outside Examples.
    pub position: Option<usize>,
    /// Whether the fence is a test.
    pub runnable: bool,
}

/// Normalized comment Markdown and its HGL fences.
#[derive(Default)]
pub(crate) struct Markdown {
    /// The fragment's text.
    pub text: String,
    /// HGL fences by byte offset within the fragment.
    pub fences: Vec<Fence>,
    /// The link references of the whole section, where the text is one
    /// fragment of it. The fragments share one lookup, so `Rc`.
    pub references: Rc<References>,
}

/// What a link reference stands for (SDOC-7).
pub(crate) struct Reference {
    /// The link's destination.
    pub destination: String,
    /// Its title, empty where none is written.
    pub title: String,
}

/// A link reference definition and its place in the source.
struct Definition {
    place: (u32, usize),
    label: UniCase<String>,
    target: Reference,
}

/// The link references of a section by label. CommonMark compares labels
/// with their case folded, which `UniCase` does as its parser does.
#[derive(Default)]
pub(crate) struct References(HashMap<UniCase<String>, Reference>);

impl References {
    /// Of two definitions with one label, CommonMark takes the first.
    fn first_of(mut found: Vec<Definition>) -> Self {
        found.sort_by_key(|definition| definition.place);
        let mut references = HashMap::new();
        for definition in found {
            references
                .entry(definition.label)
                .or_insert(definition.target);
        }
        Self(references)
    }

    /// What a label stands for, when the section defines it.
    pub fn get(&self, label: &str) -> Option<&Reference> {
        if self.0.is_empty() {
            return None;
        }
        self.0.get(&UniCase::new(label.to_owned()))
    }
}

impl Serialize for Markdown {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.text)
    }
}

impl Markdown {
    fn read(text: String, in_examples: bool) -> Self {
        #[cfg(test)]
        READS.with(|reads| reads.set(reads.get() + 1));
        let fences = markdown_examples(&text, in_examples)
            .into_iter()
            .map(|example| Fence {
                offset: example.fence.start as usize,
                code: example.code,
                runnable: example.runnable,
            })
            .collect();
        Self {
            text,
            fences,
            references: Rc::default(),
        }
    }

    fn collect_examples(&self, in_examples: bool, examples: &mut Vec<Example>) {
        let mut position = 0;
        if in_examples {
            position = examples
                .iter()
                .rev()
                .find_map(|example| example.position)
                .unwrap_or(0);
        }
        examples.extend(self.fences.iter().map(|fence| Example {
            code: fence.code.clone(),
            position: in_examples.then(|| {
                position += 1;
                position
            }),
            runnable: fence.runnable,
        }));
    }
}

/// An HGL fence in a document fragment (SDOC-7, SDOC-9).
pub(crate) struct Fence {
    /// The byte offset of the CommonMark fence.
    pub offset: usize,
    /// The code inside its delimiters.
    pub code: String,
    /// Whether the fence is a test.
    pub runnable: bool,
}

pub(super) fn read(text: &str, start: u32) -> CommentDocumentation {
    let comment = Comment::of_text(text, start);
    let mut summary = Markdown::default();
    let mut sections = Vec::new();
    let mut examples = Vec::new();
    prose_sections(
        &comment.summary(),
        &mut sections,
        &mut examples,
        Some((&mut summary, comment.has_opening_summary())),
    );
    for section in comment.sections() {
        let text = section.text();
        let Some(heading) = section.heading() else {
            prose_sections(&text, &mut sections, &mut examples, None);
            continue;
        };
        let mut entries: Vec<_> = section
            .entries()
            .map(|entry| Entry {
                key: entry.name.to_string(),
                text: Markdown::read(entry.text(), false),
            })
            .collect();
        let prose = (!entries.is_empty()).then(|| section.prose());
        let mut found = Vec::new();
        if let Some(prose) = &prose {
            for (entry, read) in section.entries().zip(&entries) {
                // An entry is one stretch of the file, so its key places it.
                definitions(&read.text.text, |_| entry.span.start, &mut found);
            }
            definitions(&prose.text, |offset| prose.line_start(offset), &mut found);
        }
        let references = Rc::new(References::first_of(found));
        for entry in &mut entries {
            entry.text.references = Rc::clone(&references);
        }
        let prose = prose.map(|prose| Markdown {
            references,
            ..Markdown::read(prose.text, false)
        });
        // SDOC-7: an entry can open a fence immediately after its key.
        // The parser orders those fences with the section's own by source site.
        let text = if entries.is_empty() {
            let in_examples = heading == "Examples:";
            let text = Markdown::read(text, in_examples);
            text.collect_examples(in_examples, &mut examples);
            text
        } else {
            examples.extend(section.examples().into_iter().map(|example| Example {
                code: example.code,
                position: example.position,
                runnable: example.runnable,
            }));
            // SDOC-3: HTML renders contract sections in full. Only the
            // parameter tables render separate entry and prose fragments.
            if matches!(heading, "Requires:" | "Properties:") {
                Markdown::read(text, false)
            } else {
                Markdown {
                    text,
                    ..Markdown::default()
                }
            }
        };
        sections.push(Section {
            heading: Some(heading.to_string()),
            recognized: true,
            prose,
            text,
            entries,
        });
    }
    CommentDocumentation {
        text: comment.text(),
        summary,
        sections,
        examples,
    }
}

/// Adds the link reference definitions of a fragment to `found`, each with
/// its place: the source position that `source` gives for its offset, then
/// the offset itself.
fn definitions(text: &str, source: impl Fn(usize) -> u32, found: &mut Vec<Definition>) {
    let parser = Parser::new_ext(text, Options::ENABLE_TABLES);
    for (label, definition) in parser.reference_definitions().iter() {
        let offset = definition.span.start;
        found.push(Definition {
            place: (source(offset), offset),
            label: UniCase::new(label.to_owned()),
            target: Reference {
                destination: definition.dest.to_string(),
                title: definition.title.as_deref().unwrap_or_default().to_owned(),
            },
        });
    }
}

/// Splits the prose left by SDOC-3 into a first-paragraph summary, plain
/// prose, and authored headings. Code fences protect literal text
/// (SDOC-7). Only the parser's recognized sections
/// above can carry entries for the declaration. When `summary` carries an
/// opening-line flag from SDOC-2, line zero came from beside `/**` and is
/// never classified as an authored heading.
fn prose_sections(
    text: &str,
    sections: &mut Vec<Section>,
    examples: &mut Vec<Example>,
    summary: Option<(&mut Markdown, bool)>,
) {
    let lines: Vec<_> = text.lines().collect();
    let literal: Vec<_> = fenced_lines(text).collect();
    let opening_summary = summary
        .as_ref()
        .is_some_and(|(_, has_opening)| *has_opening);
    let headings = authored_headings(text, &lines, &literal, opening_summary);
    let heading_at = |at| headings[at];
    let mut at = 0;
    if let Some((summary, _)) = summary {
        // SDOC-7: only a root paragraph is a summary. Leave an opening
        // list intact in the prose, including fences after a blank line.
        if headings.first().is_some_and(Option::is_none)
            && let Some((Event::Start(Tag::Paragraph), range)) =
                Parser::new_ext(text, Options::ENABLE_TABLES)
                    .into_offset_iter()
                    .next()
        {
            at = text[..range.end].lines().count();
        }
        *summary = Markdown::read(lines[..at].join("\n"), false);
        summary.collect_examples(false, examples);
    }

    while let Some(&line) = lines.get(at) {
        if blank(line) {
            at += 1;
            continue;
        }
        let heading = heading_at(at);
        let start = at + usize::from(heading.is_some());
        at = start + 1;
        while at < lines.len() {
            let next = lines[at];
            let in_section = match heading {
                Some(_) => blank(next) || next.starts_with("    "),
                None => heading_at(at).is_none(),
            };
            if !in_section {
                break;
            }
            at += 1;
        }
        let contents = &lines[start..at];
        let first = contents
            .iter()
            .position(|line| !blank(line))
            .unwrap_or(contents.len());
        let end = contents
            .iter()
            .rposition(|line| !blank(line))
            .map_or(first, |last| last + 1);
        let text = contents[first..end]
            .iter()
            .map(|line| {
                if heading.is_some() {
                    line.strip_prefix("    ").unwrap_or(line)
                } else {
                    line
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let text = Markdown::read(text, false);
        text.collect_examples(false, examples);
        sections.push(Section {
            heading: heading.map(str::to_string),
            recognized: false,
            text,
            entries: Vec::new(),
            prose: None,
        });
    }
}

/// SDOC-3, SDOC-7: a heading can begin only at a root Markdown paragraph.
fn authored_headings<'a>(
    text: &str,
    lines: &[&'a str],
    literal: &[bool],
    opening_summary: bool,
) -> Vec<Option<&'a str>> {
    let mut offset = 0;
    let offsets: Vec<_> = text
        .split_inclusive('\n')
        .map(|line| {
            let start = offset;
            offset += line.len();
            start
        })
        .collect();
    let mut headings = vec![None; lines.len()];
    let mut start = 0;
    while start < lines.len() {
        let base = offsets[start];
        let mut depth = 0;
        let heading = Parser::new_ext(&text[base..], Options::ENABLE_TABLES)
            .into_offset_iter()
            .find_map(|(event, range)| {
                match event {
                    Event::Start(tag) => {
                        let paragraph = depth == 0 && matches!(tag, Tag::Paragraph);
                        depth += 1;
                        if paragraph
                            && let Ok(at) = offsets.binary_search(&(base + range.start))
                            && !(at == 0 && opening_summary || literal[at])
                            && let Some(heading) = authored_heading(&lines[at..])
                        {
                            return Some((at, heading));
                        }
                    }
                    Event::End(_) => depth -= 1,
                    _ => {}
                }
                None
            });
        let Some((at, heading)) = heading else {
            break;
        };
        headings[at] = Some(heading);
        // The authored section owns its indented body. Parse the remaining
        // prose from that boundary, including a consecutive authored heading.
        start = at + 1;
        while start < lines.len() && (blank(lines[start]) || lines[start].starts_with("    ")) {
            start += 1;
        }
    }
    headings
}

fn authored_heading<'a>(lines: &[&'a str]) -> Option<&'a str> {
    let (line, remaining) = lines.split_first()?;
    let heading = line.trim_end();
    (!line.starts_with([' ', '\t'])
        && heading.ends_with(':')
        && remaining
            .iter()
            .find(|line| !blank(line))
            .is_some_and(|line| line.starts_with("    ")))
    .then_some(heading)
}

fn blank(line: &str) -> bool {
    line.trim().is_empty()
}

#[cfg(test)]
thread_local! {
    static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::{READS, read};

    #[test]
    fn contract_entries_preserve_the_written_key_and_fenced_prose() {
        // SDOC-3, GEN-16h: only the final colon starts the description.
        let comment = read(
            r#"/** A contract.
Requires:
    pc::accept{label: "a:b"}(T): Check: required.
Properties:
    associative:
    ~~~hgl
    absent: literal
    ~~~
*/"#,
            0,
        );
        let requirements = &comment.sections[0].entries;
        assert_eq!(requirements.len(), 1);
        assert_eq!(requirements[0].key, r#"pc::accept{label: "a:b"}(T)"#);
        assert_eq!(requirements[0].text.text, "Check: required.");
        let properties = &comment.sections[1];
        assert_eq!(properties.entries.len(), 1);
        assert_eq!(properties.entries[0].key, "associative");
        assert_eq!(properties.text.fences.len(), 1);
    }

    #[test]
    fn examples_fragment_is_read_once() {
        // SDOC-7, SDOC-9: one summary and one runnable section.
        READS.take();
        let comment = read(
            "/** Summary.\nExamples:\n    ~~~hgl\n    assert true\n    ~~~\n*/",
            0,
        );
        assert_eq!(READS.take(), 2);
        assert!(comment.sections[0].text.fences[0].runnable);
        assert!(comment.sections[0].prose.is_none());
    }

    #[test]
    fn a_sections_fragments_share_one_reference_lookup() {
        // SDOC-7: the first definition in source order holds.
        let comment = read(
            "/** Summary.\nArgs:\n    a: One.\n\n        [r]: /a\n\n    [R]: /prose\n    b: Two.\n\n        [r]: /b\n*/",
            0,
        );
        let section = &comment.sections[0];
        let prose = &section.prose.as_ref().unwrap().references;
        assert_eq!(prose.get("r").unwrap().destination, "/a");
        assert_eq!(section.entries.len(), 2);
        for entry in &section.entries {
            assert!(Rc::ptr_eq(prose, &entry.text.references));
        }
    }
}
