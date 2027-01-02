//! What the formatter prints, before its lines are decided.
//!
//! A [`Document`] is a tree of texts and of places where a line may break.
//! It is the form of Wadler's and Prettier's printers: a *group* stands on
//! one line where it fits, else its line breaks are taken, the outermost
//! group first. Where a construct has several good forms, a *choice* lists
//! them, and the first whose lines all fit is printed.
//!
//! `printer` turns a document into text.

use std::rc::Rc;

/// A part of the printed text. A copy shares its parts, so one can stand in
/// several forms of a choice.
#[derive(Debug, Clone)]
pub(crate) struct Document {
    part: Rc<Part>,
    /// True where it takes several lines whatever the width.
    breaks: bool,
    /// True where it ends in a comment that runs to the end of its line.
    /// Nothing breaks for such a comment itself, but what follows does.
    ends_in_comment: bool,
}

/// One part of a [`Document`].
#[derive(Debug)]
pub(crate) enum Part {
    Word(Word),
    /// The space between two words of one line.
    Space,
    /// A comment that ends its line. The printer sets the spaces before it.
    Comment(String),
    /// A line break where the group is broken, else a space.
    Line,
    /// A line break where the group is broken, else nothing.
    SoftLine,
    /// A line break whatever the group does, and a blank line if true.
    Break(bool),
    /// A space, or a line break where the group is broken and this many
    /// columns do not fit on the line. It fills lines with short items.
    Fill(usize),
    /// Before a body's `{`: a space, or a line break where the line is
    /// indented deeper than the statement that the body belongs to.
    BeforeBody,
    /// A space instead of a line break directly before it.
    SameLine,
    /// The comma after the last item, where the group is broken. It goes
    /// before a comment that ends the item's line.
    LastComma,
    All(Vec<Document>),
    /// One level deeper after each line break.
    Indented(Document),
    /// Flat where it fits in the rest of the line, else broken.
    Group(Document),
    /// Broken in any case.
    Broken(Document),
    /// Flat in any case.
    Flat(Document),
    /// The first whose lines all fit, else the last.
    Choice(Vec<Document>),
}

/// A token, or a comment that does not end its line.
#[derive(Debug, Default)]
pub(crate) struct Word {
    /// The text as written. A text block or a comment may have several
    /// lines.
    pub(crate) text: String,
    /// The line breaks before it in the source, each in its written form.
    /// A line break printed here takes these forms (LEX-15).
    pub(crate) breaks: Vec<String>,
    /// The indentation of its line in the source. The further lines of the
    /// text move with the first.
    pub(crate) indentation: usize,
    /// True for a comment on a line of its own. One that is too long makes
    /// nothing break.
    pub(crate) is_comment: bool,
}

/// The columns that `text` takes. It has one line.
pub(crate) fn columns(text: &str) -> usize {
    text.chars().count()
}

/// The first line of `text`, and whether there are more.
pub(crate) fn first_line(text: &str) -> (&str, bool) {
    match text.find(['\n', '\r']) {
        Some(end) => (&text[..end], true),
        None => (text, false),
    }
}

impl Document {
    fn new(part: Part, breaks: bool, ends_in_comment: bool) -> Document {
        Document {
            part: Rc::new(part),
            breaks,
            ends_in_comment,
        }
    }

    /// As [`Document::new`], where `inner` says how it breaks and ends.
    fn around(inner: Document, part: impl FnOnce(Document) -> Part) -> Document {
        let (breaks, ends_in_comment) = (inner.breaks, inner.ends_in_comment);
        Document::new(part(inner), breaks, ends_in_comment)
    }

    pub(crate) fn word(word: Word) -> Document {
        Document::new(Part::Word(word), false, false)
    }

    /// Source text that is printed as it is, on as many lines as it has.
    pub(crate) fn verbatim(word: Word) -> Document {
        let breaks = first_line(&word.text).1;
        Document::new(Part::Word(word), breaks, false)
    }

    pub(crate) fn space() -> Document {
        Document::new(Part::Space, false, false)
    }

    pub(crate) fn comment(text: String) -> Document {
        Document::new(Part::Comment(text), false, true)
    }

    pub(crate) fn line() -> Document {
        Document::new(Part::Line, false, false)
    }

    pub(crate) fn soft_line() -> Document {
        Document::new(Part::SoftLine, false, false)
    }

    /// A line break, and with `blank` a blank line.
    pub(crate) fn line_break(blank: bool) -> Document {
        Document::new(Part::Break(blank), true, false)
    }

    pub(crate) fn fill(columns: usize) -> Document {
        Document::new(Part::Fill(columns), false, false)
    }

    pub(crate) fn before_body() -> Document {
        Document::new(Part::BeforeBody, false, false)
    }

    pub(crate) fn same_line() -> Document {
        Document::new(Part::SameLine, false, false)
    }

    pub(crate) fn last_comma() -> Document {
        Document::new(Part::LastComma, false, false)
    }

    /// One after the other.
    pub(crate) fn all(documents: impl IntoIterator<Item = Document>) -> Document {
        let mut parts: Vec<Document> = Vec::new();
        let mut breaks = false;
        for document in documents {
            if document.is_empty() {
                continue;
            }
            breaks |= document.breaks || parts.last().is_some_and(|last| last.ends_in_comment);
            parts.push(document);
        }
        if parts.len() == 1 {
            return parts.remove(0);
        }
        let ends_in_comment = parts.last().is_some_and(|last| last.ends_in_comment);
        Document::new(Part::All(parts), breaks, ends_in_comment)
    }

    pub(crate) fn empty() -> Document {
        Document::new(Part::All(Vec::new()), false, false)
    }

    pub(crate) fn indented(self) -> Document {
        if self.is_empty() {
            return self;
        }
        Document::around(self, Part::Indented)
    }

    pub(crate) fn group(self) -> Document {
        let part = if self.breaks {
            Part::Broken
        } else {
            Part::Group
        };
        Document::around(self, part)
    }

    pub(crate) fn broken(self) -> Document {
        let ends_in_comment = self.ends_in_comment;
        Document::new(Part::Broken(self), true, ends_in_comment)
    }

    /// A group as [`Document::broken`] has it, and any other document as it
    /// is.
    pub(crate) fn opened(&self) -> Document {
        match &*self.part {
            Part::Group(inner) => inner.clone().broken(),
            _ => self.clone(),
        }
    }

    /// The document on one line. One that breaks anyway stays as it is.
    pub(crate) fn flat(&self) -> Document {
        if self.breaks {
            return self.clone();
        }
        Document::around(self.clone(), Part::Flat)
    }

    /// The first of `forms` whose lines all fit, else the last. There is at
    /// least one. The first says whether the choice can stand on one line.
    pub(crate) fn choice(mut forms: Vec<Document>) -> Document {
        if forms.len() == 1 {
            return forms.remove(0);
        }
        let (breaks, ends_in_comment) = (forms[0].breaks, forms[0].ends_in_comment);
        Document::new(Part::Choice(forms), breaks, ends_in_comment)
    }

    pub(crate) fn part(&self) -> &Part {
        &self.part
    }

    pub(crate) fn is_empty(&self) -> bool {
        matches!(&*self.part, Part::All(parts) if parts.is_empty())
    }

    /// True where it takes several lines whatever the width.
    pub(crate) fn breaks(&self) -> bool {
        self.breaks
    }

    /// The columns it takes on one line, a comment at the end aside. `None`
    /// where it takes several lines.
    pub(crate) fn width(&self) -> Option<usize> {
        if self.breaks {
            return None;
        }
        let mut total = 0;
        let mut left = vec![self];
        while let Some(document) = left.pop() {
            match document.part() {
                Part::Word(word) => {
                    let (line, more) = first_line(&word.text);
                    if more {
                        return None;
                    }
                    total += columns(line);
                }
                Part::Space | Part::Line | Part::Fill(_) | Part::BeforeBody => total += 1,
                Part::Comment(_)
                | Part::SoftLine
                | Part::SameLine
                | Part::LastComma
                | Part::Break(_) => {}
                Part::All(parts) => left.extend(parts),
                Part::Indented(inner)
                | Part::Group(inner)
                | Part::Broken(inner)
                | Part::Flat(inner) => left.push(inner),
                Part::Choice(forms) => left.push(&forms[0]),
            }
        }
        Some(total)
    }
}

/// A printed line. A token of several lines, such as a text block, is
/// within one.
#[derive(Debug, Default)]
pub(crate) struct Line {
    /// The printed text up to any trailing comment.
    pub(crate) text: String,
    /// The comment that ends the line, without the spaces before it.
    pub(crate) comment: Option<String>,
    /// The line break, or nothing at the end of the text.
    pub(crate) end: String,
}

impl Line {
    fn indentation(&self) -> usize {
        let last = self.text.rsplit(['\n', '\r']).next().unwrap_or("");
        last.len() - last.trim_start_matches(' ').len()
    }

    /// The columns up to the comment.
    fn columns(&self) -> usize {
        columns(self.text.rsplit(['\n', '\r']).next().unwrap_or(""))
    }
}

/// Ends the last line of `out` with the line break `form`. LEX-15: a carriage
/// return and the line feed directly after it are one break. A space keeps
/// them two.
pub(crate) fn push_break(out: &mut String, form: &str) {
    if out.ends_with('\r') && form.starts_with('\n') {
        out.push(' ');
    }
    out.push_str(form);
}

/// The lines as text. The comments at the ends of consecutive lines of one
/// indentation stand under one another.
pub(crate) fn text_of(lines: &[Line], width: usize) -> String {
    const COMMENT_GAP: usize = 2;
    let mut out = String::new();
    let together = |left: &Line, right: &Line| {
        left.comment.is_some()
            && right.comment.is_some()
            && left.indentation() == right.indentation()
    };
    for run in lines.chunk_by(together) {
        let widest = run.iter().map(Line::columns).max().unwrap_or(0);
        // A long comment can already run past the width. In that case,
        // keep the usual two spaces throughout the run.
        let fits = run.iter().all(|line| {
            line.comment
                .as_ref()
                .is_none_or(|comment| widest + COMMENT_GAP + columns(comment) <= width)
        });
        for line in run {
            out.push_str(&line.text);
            if let Some(comment) = &line.comment {
                let extra = if fits { widest - line.columns() } else { 0 };
                let spaces = COMMENT_GAP + extra;
                out.extend(std::iter::repeat_n(' ', spaces));
                out.push_str(comment);
            }
            push_break(&mut out, &line.end);
        }
    }
    out
}
