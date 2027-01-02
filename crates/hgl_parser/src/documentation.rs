//! The layout of SDOC comments on the lossless tree. The analyser checks
//! names in this layout and the documentation stage publishes its text.

use std::ops::{Range, RangeInclusive};

use hgl_diagnostics::Diagnostics;
use hgl_lexer::{TokenKind, lex};
use hgl_source::{SourceFile, SourceMap, Span, line_break_length};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};

use crate::ast::{AstNode, Item, SourceFile as AstSourceFile};
use crate::{HasSpan, SyntaxKind, SyntaxNode, SyntaxToken};

mod examples;

pub use examples::{RunnableExample, parse_examples};

/// The comment attached to this node by the parser (SDOC-1).
///
/// Only documentable declarations can carry an attached comment; a
/// `SourceFile` or `Fragment` root may start with a detached
/// documentation comment as leading trivia, which is not attached.
pub fn attached(node: &SyntaxNode) -> Option<SyntaxToken> {
    if !crate::event::documentable(node.kind()) {
        return None;
    }
    node.children_with_tokens()
        .next()
        .and_then(|element| element.into_token())
        .filter(|token| token.kind() == SyntaxKind::DocComment)
}

/// Each 0-based line that begins, with only spaces, tabs or comments
/// before it, with the documentation comment of a declaration (SDOC-1,
/// TST-12), paired with the 0-based line the declaration begins on.
///
/// The parser makes a declaration's comment the first token of its node
/// (`attached`), so a comment that documents nothing, or the earlier of
/// two, is not listed.
pub fn documented_lines(source: &SourceFile, root: &SyntaxNode) -> Vec<(usize, usize)> {
    documented_comment_spans(source, root)
        .map(|(comment, declaration)| (source.line_index(comment.start), declaration))
        .collect()
}

/// Each line-leading attached documentation comment's exact span and
/// the 0-based line of its declaration (SDOC-1, TST-12, TST-13).
pub fn documented_comment_spans<'a>(
    source: &'a SourceFile,
    root: &'a SyntaxNode,
) -> impl Iterator<Item = (Span, usize)> + 'a {
    root.descendants().filter_map(move |node| {
        let comment = attached(&node)?;
        let start = comment.span().start;
        let line = source.line_index(start);
        let range = source.line_range(line)?;
        let mut before = comment.prev_token();
        while let Some(token) = before {
            if token.span().end as usize <= range.start {
                break;
            }
            if !matches!(
                token.kind(),
                SyntaxKind::Whitespace
                    | SyntaxKind::LineContinuation
                    | SyntaxKind::BlockComment
                    | SyntaxKind::DocComment
                    | SyntaxKind::LineComment
            ) {
                return None;
            }
            before = token.prev_token();
        }
        let first = node
            .descendants_with_tokens()
            .filter_map(|element| element.into_token())
            .find(|token| !token.kind().is_trivia())?;
        Some((comment.span(), source.line_index(first.span().start)))
    })
}

/// Each item in `root` (flattening unnamed `test { ... }` contexts) as
/// its 1-based inclusive line range and exact AST byte span.
pub fn owner_line_spans(
    source: &SourceFile,
    root: &SyntaxNode,
) -> Vec<(RangeInclusive<usize>, Span)> {
    let Some(tree) = AstSourceFile::cast(root.clone()) else {
        return Vec::new();
    };
    let mut pending: Vec<Item> = tree.items().collect();
    pending.reverse();
    let mut found = Vec::new();
    while let Some(item) = pending.pop() {
        if let Item::TestContext(context) = item {
            let mut inner: Vec<Item> = context.items().collect();
            inner.reverse();
            pending.extend(inner);
            continue;
        }
        let span = item.syntax().span();
        let last = span.end.saturating_sub(1).max(span.start);
        let first_line = source.line_index(span.start) + 1;
        let last_line = source.line_index(last) + 1;
        found.push((first_line..=last_line, span));
    }
    found
}

const HEADINGS: [&str; 13] = [
    "Args:",
    "Type Args:",
    "Returns:",
    "Raises:",
    "Ticks:",
    "Validity:",
    "Properties:",
    "Requires:",
    "Options:",
    "Rules:",
    "Status:",
    "Notes:",
    "Examples:",
];

#[derive(Clone, Copy)]
struct Line<'a> {
    text: &'a str,
    start: u32,
}

impl Line<'_> {
    fn blank(&self) -> bool {
        self.text.trim().is_empty()
    }

    fn without_margin(self) -> Self {
        let text = without_margin(self.text);
        self.without_prefix(self.text.len() - text.len())
    }

    fn without_prefix(self, bytes: usize) -> Self {
        Self {
            text: &self.text[bytes..],
            start: self.start + bytes as u32,
        }
    }
}

/// SDOC-2's normalized text and SDOC-3's ordered sections and prose.
pub struct Comment<'a> {
    lines: Vec<Line<'a>>,
    sections: Vec<Section<'a>>,
    /// The `hgl` openers that an outdented fence took out of `Examples:`:
    /// its own, and each later one before a heading or prose at the margin.
    outdented_examples: Vec<Span>,
}

impl<'a> Comment<'a> {
    /// Reads a documentation comment token, retaining spans for diagnostics.
    pub fn read(comment: &'a SyntaxToken) -> Self {
        Self::of_text(comment.text(), comment.span().start)
    }

    /// Reads a documentation comment from its text, `/** ... */`, written
    /// at byte `start` of its file, retaining spans for diagnostics.
    pub fn of_text(text: &'a str, start: u32) -> Self {
        let end = if text.len() >= 5 && text.ends_with("*/") {
            text.len() - 2
        } else {
            text.len()
        };
        let inner = text.get(3..end).unwrap_or("");
        let mut lines = comment_lines(inner, start + 3);
        // Text beside the opening delimiter is a summary, independent
        // of the indentation and headings of the lines that follow.
        let (first, body) = lines.split_first_mut().expect("a comment has a first line");
        first.text = first.text.trim_start_matches([' ', '\t']);
        if body.is_empty() {
            first.text = first.text.trim_end_matches([' ', '\t']);
        }
        let common = body
            .iter()
            .filter(|line| !line.blank())
            .map(|line| indent(line.text))
            .min()
            .unwrap_or(0);
        for line in body.iter_mut() {
            *line = line.without_prefix(indent(line.text).min(common));
        }
        let normalized = joined(&lines, |line| line.text);
        let mut sections = vec![Section {
            heading: None,
            lines: vec![lines[0]],
        }];
        // Each `Examples:` section that an outdented fence ended: its own
        // lines and those the fence displaced, with the number of its own.
        // `displacing` says whether the last one still takes lines.
        let mut displaced: Vec<(Vec<Line<'a>>, usize)> = Vec::new();
        let mut displacing = false;
        for (&line, fence) in lines[1..].iter().zip(fence_lines(&normalized).skip(1)) {
            let current = sections.last_mut().expect("a comment has a summary");
            // SDOC-3, SDOC-9: a fence needs the section's four-space
            // margin to belong to it. Only its opener can end a section.
            let at_boundary = match fence {
                None => !line.blank() && indent(line.text) == 0,
                Some(FenceLine::Opening { .. }) => indent(line.text) < 4,
                Some(FenceLine::Continuation) => false,
            };
            if at_boundary {
                if fence.is_none() {
                    displacing = false;
                } else if current.heading == Some("Examples:") {
                    displacing = true;
                    displaced.push((current.lines.clone(), current.lines.len()));
                }
            }
            if displacing && let Some((former, _)) = displaced.last_mut() {
                former.push(line);
            }
            if at_boundary {
                if fence.is_none()
                    && let Some(heading) = HEADINGS
                        .iter()
                        .copied()
                        .find(|heading| *heading == line.text.trim_end())
                {
                    sections.push(Section {
                        heading: Some(heading),
                        lines: Vec::new(),
                    });
                    continue;
                }
                if current.heading.is_some() {
                    sections.push(Section {
                        heading: None,
                        lines: vec![line],
                    });
                    continue;
                }
            }
            current.lines.push(line);
        }
        Comment {
            lines,
            sections,
            outdented_examples: displaced
                .iter()
                .flat_map(|(former, own)| hgl_openers(former, *own))
                .collect(),
        }
    }

    /// All text in source order, including headings, after SDOC-2 normalization.
    pub fn text(&self) -> String {
        joined(trim_blank(&self.lines), |line| line.text)
    }

    /// Initial unheaded prose, including a summary beside the opening delimiter.
    pub fn summary(&self) -> String {
        self.sections[0].text()
    }

    /// Whether the opening `/**` line carries non-blank summary text (SDOC-2).
    pub fn has_opening_summary(&self) -> bool {
        !self.lines[0].blank()
    }

    /// The recognized sections and any intervening unheaded prose, in order.
    pub fn sections(&self) -> impl Iterator<Item = &Section<'a>> {
        self.sections.iter().skip(1)
    }

    /// The HGL fences in the comment (SDOC-7, SDOC-9). Only a fence
    /// marked `hgl` under an Examples section is a runnable test.
    pub fn examples(&self) -> Vec<Example> {
        let mut position = 0;
        let mut examples = Vec::new();
        for section in &self.sections {
            section.read_examples(&mut position, &mut examples);
        }
        examples
    }
}

/// Reads one CommonMark fragment using its original byte positions.
fn read_examples(
    lines: &[Line<'_>],
    in_examples: bool,
    ordinal: &mut usize,
    examples: &mut Vec<Example>,
) {
    let starts: Vec<_> = joined_starts(lines).collect();
    let text = joined(lines, |line| line.text);
    let mut markdown = Parser::new_ext(&text, Options::ENABLE_TABLES).into_offset_iter();
    while let Some((event, fence)) = markdown.next() {
        let Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) = event else {
            continue;
        };
        if !matches!(info.as_ref(), "hgl" | "hgl no-run") {
            continue;
        }
        let position = in_examples.then(|| {
            *ordinal += 1;
            *ordinal
        });
        let mut code = String::new();
        let mut source = Vec::new();
        let mut code_end = fence.start;
        for (event, range) in markdown.by_ref() {
            match event {
                Event::End(pulldown_cmark::TagEnd::CodeBlock) => break,
                Event::Text(rendered) => {
                    if !range.is_empty() {
                        code_end = range.start + text[range.clone()].trim_end_matches('\n').len();
                    }
                    source.extend(code_source(lines, &starts, range, code.len()));
                    code.push_str(&rendered);
                }
                _ => {}
            }
        }
        examples.push(Example {
            code,
            position,
            runnable: in_examples && info.as_ref() == "hgl",
            fence: Span::new(
                source_offset(lines, &starts, fence.start),
                source_offset(lines, &starts, fence.end),
            ),
            source,
            code_end: source_offset(lines, &starts, code_end),
        });
    }
}

/// Reads the HGL fences of a normalized Markdown fragment (SDOC-7, SDOC-9).
/// The returned fence spans are relative to `text`.
pub fn markdown_examples(text: &str, in_examples: bool) -> Vec<Example> {
    let mut examples = Vec::new();
    let mut ordinal = 0;
    read_examples(
        &comment_lines(text, 0),
        in_examples,
        &mut ordinal,
        &mut examples,
    );
    examples
}

/// One recognized SDOC-3 section or a stretch of unheaded prose.
pub struct Section<'a> {
    heading: Option<&'static str>,
    lines: Vec<Line<'a>>,
}

impl<'a> Section<'a> {
    /// SDOC-7, SDOC-9: fences in this section and its entry descriptions,
    /// ordered by source site. Positions start at one within this section.
    pub fn examples(&self) -> Vec<Example> {
        let mut examples = Vec::new();
        self.read_examples(&mut 0, &mut examples);
        examples
    }

    fn read_examples(&self, position: &mut usize, examples: &mut Vec<Example>) {
        let start = examples.len();
        read_examples(
            &self.markdown_lines(),
            self.heading == Some("Examples:"),
            position,
            examples,
        );
        for entry in self.entries() {
            // A fence can begin right after the key (SDOC-7).
            read_examples(&entry.markdown_lines(), false, position, examples);
        }
        examples[start..].sort_by_key(|example| example.fence.start);
        examples.dedup_by_key(|example| example.fence.start);
    }

    /// The section's heading, including its colon. Unheaded prose has none.
    pub fn heading(&self) -> Option<&'static str> {
        self.heading
    }

    /// The section's contents, with its four-space margin removed.
    pub fn text(&self) -> String {
        joined(trim_blank(&self.lines), |line| {
            if self.heading.is_some() {
                without_margin(line.text)
            } else {
                line.text
            }
        })
    }

    /// Section text in Markdown coordinates and each line's original start.
    fn markdown_lines(&self) -> Vec<Line<'a>> {
        trim_blank(&self.lines)
            .iter()
            .map(|&line| {
                if self.heading.is_some() {
                    line.without_margin()
                } else {
                    line
                }
            })
            .collect()
    }

    /// Keys whose spelling SDOC-3 defines, with their original source spans.
    pub fn entries(&self) -> impl Iterator<Item = Entry<'_>> {
        self.entry_lines().map(|(_, entry)| entry)
    }

    /// The Markdown outside parameter entries. The HTML renderer shows
    /// entries in a table while retaining the section's surrounding prose.
    pub fn prose(&self) -> Prose {
        let entries = self
            .entry_lines()
            .map(|(line, entry)| line..line + 1 + entry.continuation_length());
        let mut entries = entries.peekable();
        let lines: Vec<_> = self
            .lines
            .iter()
            .enumerate()
            .filter_map(|(index, line)| {
                while entries.peek().is_some_and(|entry| index >= entry.end) {
                    entries.next();
                }
                (!entries.peek().is_some_and(|entry| entry.contains(&index)))
                    .then_some(line.without_margin())
            })
            .collect();
        let lines = trim_blank(&lines);
        Prose {
            text: joined(lines, |line| line.text),
            starts: joined_starts(lines)
                .zip(lines.iter().map(|line| line.start))
                .collect(),
        }
    }

    fn entry_lines(&self) -> impl Iterator<Item = (usize, Entry<'_>)> {
        let mut excluded = Vec::new();
        if matches!(
            self.heading,
            Some("Args:" | "Type Args:" | "Requires:" | "Properties:")
        ) {
            // The four spaces that delimit the section are outside its
            // Markdown. Use their original lines to recover key spans.
            let normalized = joined(&self.lines, |line| without_margin(line.text));
            excluded.extend(fenced_lines(&normalized));
            if self.heading == Some("Requires:") && normalized.contains("]:") {
                // SDOC-7: definitions, including duplicates, leave gaps in
                // Markdown content. Container and closing events span their
                // entire block, including any definitions inside it.
                let mut events = Parser::new_ext(&normalized, Options::ENABLE_TABLES)
                    .into_offset_iter()
                    .filter(|(event, _)| {
                        !matches!(
                            event,
                            Event::Start(Tag::BlockQuote(_) | Tag::List(_) | Tag::Item)
                                | Event::End(_)
                        )
                    })
                    .peekable();
                let mut start = 0;
                for (line, skip) in normalized.split('\n').zip(&mut excluded) {
                    while events.peek().is_some_and(|(_, span)| span.end <= start) {
                        events.next();
                    }
                    *skip |= events.peek().is_none_or(|(_, span)| span.start > start);
                    start += line.len() + 1;
                }
            }
        }
        self.lines
            .iter()
            .enumerate()
            .zip(excluded)
            .filter_map(|((index, line), skip)| {
                if skip || indent(line.text) != 4 {
                    return None;
                }
                let content = &line.text[4..];
                let length = if self.heading == Some("Requires:") {
                    requirement_separator(content)?
                } else {
                    let first = content.chars().next()?;
                    if !(first.is_alphabetic() || first == '_') {
                        return None;
                    }
                    content.find(|letter: char| !(letter.is_alphanumeric() || letter == '_'))?
                };
                let value = content[length..].strip_prefix(':')?;
                Some((
                    index,
                    Entry {
                        name: &content[..length],
                        span: Span::new(line.start + 4, line.start + 4 + length as u32),
                        value,
                        following: &self.lines[index + 1..],
                    },
                ))
            })
    }
}

/// SDOC-3: only a top-level colon separates a requirement from its text.
/// The lexer keeps qualified names, strings and clock or offset colons
/// distinct from that separator (LEX-11, LEX-12). Discard diagnostics
/// because the description after the key is Markdown.
fn requirement_separator(content: &str) -> Option<usize> {
    let mut sources = SourceMap::new();
    let file = sources.add("<documentation requirement>", content).ok()?;
    // SourceMap removes a leading byte order mark. Keep the comment offset.
    let prefix = content.len() - sources.file(file).text().len();
    let mut depth = 0_usize;
    for token in lex(&sources, file, &mut Diagnostics::new()) {
        match token.kind {
            // GEN-16h: constraint options can contain named arguments.
            TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
            TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                depth = depth.saturating_sub(1);
            }
            TokenKind::Colon if depth == 0 => {
                let index = prefix + token.span.start as usize;
                return (index > 0).then_some(index);
            }
            _ => {}
        }
    }
    None
}

/// The Markdown of a section outside its entries (SDOC-3). Lines of it can
/// stand apart in the file, with entries between them.
pub struct Prose {
    /// The lines, joined.
    pub text: String,
    /// Where each line starts, in `text` and in the source file.
    starts: Vec<(usize, u32)>,
}

impl Prose {
    /// The byte in the source file where the line that holds a byte of
    /// `text` starts.
    pub fn line_start(&self, offset: usize) -> u32 {
        let after = self.starts.partition_point(|&(start, _)| start <= offset);
        after.checked_sub(1).map_or(0, |line| self.starts[line].1)
    }
}

/// An HGL code fence in a documentation comment (SDOC-7, SDOC-9).
pub struct Example {
    /// The contents read by CommonMark, without the fence.
    pub code: String,
    /// The position among the comment's `Examples:` fences, from one.
    /// A fence outside that section has no position.
    pub position: Option<usize>,
    /// Whether the compiler checks and runs this fence as a test.
    pub runnable: bool,
    /// The original fence, including its delimiters where present.
    pub fence: Span,
    source: Vec<CodeSource>,
    code_end: u32,
}

/// A run of the fence's rendered bytes with their original positions.
/// A tab partly consumed by Markdown can leave synthetic spaces.
struct CodeSource {
    offset: usize,
    start: usize,
    synthetic: bool,
}

/// Pulldown ranges index the joined Markdown. The line records retain the
/// original byte positions, including the margins and the source line breaks.
fn source_offset(lines: &[Line<'_>], starts: &[usize], offset: usize) -> u32 {
    let line = starts.partition_point(|&start| start <= offset) - 1;
    lines[line].start + (offset - starts[line]) as u32
}

fn code_source<'a>(
    lines: &'a [Line<'_>],
    starts: &'a [usize],
    range: Range<usize>,
    offset: usize,
) -> impl Iterator<Item = CodeSource> + 'a {
    let Range { start, end } = range;
    let first = starts.partition_point(|&line| line <= start) - 1;
    let synthetic = (start == end).then(|| CodeSource {
        offset,
        start: source_offset(lines, starts, start).saturating_sub(1) as usize,
        synthetic: true,
    });
    let written = lines[first..]
        .iter()
        .zip(&starts[first..])
        .take_while(move |(_, line)| start != end && **line < end)
        .map(move |(line, &line_start)| {
            let from = start.max(line_start);
            CodeSource {
                offset: offset + from - start,
                start: line.start as usize + from - line_start,
                synthetic: false,
            }
        });
    synthetic.into_iter().chain(written)
}

/// A structured key (SDOC-3) and its description.
pub struct Entry<'a> {
    /// The name or written requirement before the colon.
    pub name: &'a str,
    /// The original byte span of the name in the source file.
    pub span: Span,
    value: &'a str,
    following: &'a [Line<'a>],
}

impl Entry<'_> {
    /// Markdown after the colon, with the continuation's common indent removed.
    pub fn text(&self) -> String {
        joined(&self.markdown_lines(), |line| line.text)
    }

    fn markdown_lines(&self) -> Vec<Line<'_>> {
        let text = self.value.strip_prefix(' ').unwrap_or(self.value);
        let first = Line {
            text,
            start: self.span.end + 1 + (self.value.len() - text.len()) as u32,
        };
        let following = trim_end_blank(&self.following[..self.continuation_length()]);
        let common = following
            .iter()
            .filter(|line| !line.blank())
            .map(|line| indent(line.text))
            .min()
            .unwrap_or(0);
        std::iter::once(first)
            .chain(
                following
                    .iter()
                    .map(|line| line.without_prefix(indent(line.text).min(common))),
            )
            .skip_while(|line| line.text.is_empty())
            .collect()
    }

    fn continuation_length(&self) -> usize {
        self.following
            .iter()
            .position(|line| !line.blank() && indent(line.text) <= 4)
            .unwrap_or(self.following.len())
    }
}

/// Marks each LF-separated line touched by a CommonMark fenced code
/// block, including its delimiters (SDOC-7). The input is normalized
/// Markdown without any enclosing SDOC section's four-space margin.
pub fn fenced_lines(text: &str) -> impl Iterator<Item = bool> {
    fence_lines(text).map(|line| line.is_some())
}

enum FenceLine {
    Opening { offset: usize, hgl: bool },
    Continuation,
}

fn fence_lines(text: &str) -> impl Iterator<Item = Option<FenceLine>> {
    let mut fences = Parser::new_ext(text, Options::ENABLE_TABLES)
        .into_offset_iter()
        .filter_map(|(event, range)| match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => {
                Some((range, info.as_ref() == "hgl"))
            }
            _ => None,
        })
        .peekable();
    let mut start = 0;
    text.split('\n').map(move |line| {
        let end = start + line.len();
        while fences.peek().is_some_and(|(range, _)| range.end <= start) {
            fences.next();
        }
        // The range starts on the opener. Blank lines through the
        // closing delimiter also belong to the block.
        let fenced = fences
            .peek()
            .filter(|(range, _)| range.start <= end)
            .map(|(range, hgl)| {
                if range.start >= start {
                    FenceLine::Opening {
                        offset: range.start - start,
                        hgl: *hgl,
                    }
                } else {
                    FenceLine::Continuation
                }
            });
        start = end + 1;
        fenced
    })
}

/// The span of each `hgl` fence opener after the first `own` lines of a
/// section. All of `lines` are read, with the section's four-space margin
/// removed: a list or a fence that opens in its own lines decides what is
/// a fence in the later ones.
fn hgl_openers(lines: &[Line<'_>], own: usize) -> Vec<Span> {
    let text = joined(lines, |line| without_margin(line.text));
    lines
        .iter()
        .map(|line| line.without_margin())
        .zip(fence_lines(&text))
        .skip(own)
        .filter_map(|(line, fence)| match fence {
            Some(FenceLine::Opening { offset, hgl: true }) => Some(Span::new(
                line.start + offset as u32,
                line.start + line.text.len() as u32,
            )),
            _ => None,
        })
        .collect()
}

fn comment_lines(text: &str, start: u32) -> Vec<Line<'_>> {
    let mut lines = Vec::new();
    let mut from = 0;
    let mut at = 0;
    while at < text.len() {
        let Some(length) = line_break_length(&text.as_bytes()[at..]) else {
            at += 1;
            continue;
        };
        lines.push(Line {
            text: &text[from..at],
            start: start + from as u32,
        });
        at += length;
        from = at;
    }
    lines.push(Line {
        text: &text[from..],
        start: start + from as u32,
    });
    lines
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

fn without_margin(line: &str) -> &str {
    line.strip_prefix("    ").unwrap_or(line)
}

fn trim_end_blank<'a, 'text>(lines: &'a [Line<'text>]) -> &'a [Line<'text>] {
    let end = lines
        .iter()
        .rposition(|line| !line.blank())
        .map_or(0, |last| last + 1);
    &lines[..end]
}

fn trim_blank<'a, 'text>(lines: &'a [Line<'text>]) -> &'a [Line<'text>] {
    let start = lines
        .iter()
        .position(|line| !line.blank())
        .unwrap_or(lines.len());
    trim_end_blank(&lines[start..])
}

fn joined<'text>(lines: &[Line<'text>], text: impl Fn(&Line<'text>) -> &'text str) -> String {
    lines.iter().map(text).collect::<Vec<_>>().join("\n")
}

/// Where each line starts in the text that [`joined`] makes of the lines'
/// own text, with one byte for the line feed between two.
fn joined_starts(lines: &[Line<'_>]) -> impl Iterator<Item = usize> {
    lines.iter().scan(0, |next, line| {
        let start = *next;
        *next += line.text.len() + 1;
        Some(start)
    })
}
