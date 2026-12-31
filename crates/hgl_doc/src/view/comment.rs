//! Projects SDOC comments for publication using the parser's shared layout
//! and fence reader. Each Markdown fragment retains the fences it will display.

use hgl_parser::documentation::{Comment, fenced_lines, markdown_examples};
use pulldown_cmark::{Event, Options, Parser, Tag};
use serde::{Serialize, Serializer};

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
    /// The link reference definitions of the whole section, where the text
    /// is one fragment of it. They resolve what the text leaves undefined.
    pub references: String,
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
            references: String::new(),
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

pub(super) fn read(text: &str, start: u32, is_struct: bool) -> CommentDocumentation {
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
            // SDOC-3 does not give a spelling for struct field keys.
            .filter(|_| !is_struct || heading != "Args:")
            .map(|entry| Entry {
                key: entry.name.to_string(),
                text: Markdown::read(entry.text(), false),
            })
            .collect();
        let mut prose = (!entries.is_empty()).then(|| Markdown::read(section.prose(), false));
        // SDOC-7: a definition holds for its whole section, whichever of the
        // fragments rendered on their own it is written in.
        let references: String = entries
            .iter()
            .map(|entry| &entry.text)
            .chain(&prose)
            .map(|fragment| definitions(&fragment.text))
            .collect();
        for fragment in entries
            .iter_mut()
            .map(|entry| &mut entry.text)
            .chain(&mut prose)
        {
            fragment.references.clone_from(&references);
        }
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
            // The table renders the entry and prose fragments. The full
            // text is kept for the JSON section.
            Markdown {
                text,
                ..Markdown::default()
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

/// The CommonMark link reference definitions of a fragment as written, one
/// after another. The first of two with one label holds, so order matters.
fn definitions(text: &str) -> String {
    let parser = Parser::new_ext(text, Options::ENABLE_TABLES);
    let mut spans: Vec<_> = parser
        .reference_definitions()
        .iter()
        .map(|(_, definition)| definition.span.clone())
        .collect();
    spans.sort_unstable_by_key(|span| span.start);
    spans
        .into_iter()
        .flat_map(|span| [&text[span], "\n"])
        .collect()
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
    use super::{READS, read};

    #[test]
    fn examples_fragment_is_read_once() {
        // SDOC-7, SDOC-9: one summary and one runnable section.
        READS.take();
        let comment = read(
            "/** Summary.\nExamples:\n    ~~~hgl\n    assert true\n    ~~~\n*/",
            0,
            false,
        );
        assert_eq!(READS.take(), 2);
        assert!(comment.sections[0].text.fences[0].runnable);
        assert!(comment.sections[0].prose.is_none());
    }
}
