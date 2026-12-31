//! Prints a [`Document`]: decides which of its lines break.

use std::collections::HashMap;

use crate::document::{Document, Part, Word, columns, first_line};
use crate::tokens::indentation;

/// The spaces of one level.
pub(crate) const INDENT: usize = 4;

/// The columns a line may use however deep it is indented. Without them,
/// deep nesting would break every operand and still not fit.
const LEAST_COLUMNS: usize = 40;

/// The spaces before a comment at the end of the longest of its lines.
const COMMENT_GAP: usize = 2;

/// The text of `document`, with no line break after its last line. Lines
/// fit in `width` columns where they can. `form` is the form of a line
/// break that the source does not have (SDOC-5).
pub(crate) fn print(document: &Document, width: usize, form: &str) -> String {
    let mut printer = Printer {
        width,
        form,
        lines: vec![Line::default()],
        at: Place::default(),
        trying: false,
        chosen: HashMap::new(),
    };
    printer.run(document, 0, 0);
    text_of(&printer.lines)
}

/// A document that is still to be printed, with the indentation of the lines
/// it starts, and whether its group is broken.
type Entry<'d> = (&'d Document, usize, bool);

/// What stands between the last word printed and the next.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
enum Gap {
    #[default]
    None,
    Space,
    /// A line break, and a blank line if `blank`.
    Line {
        indent: usize,
        blank: bool,
    },
}

/// Where the printer has come to.
#[derive(Clone, Copy, Default)]
struct Place {
    /// The columns of the line so far, without `gap`.
    column: usize,
    /// The indentation of the line.
    indentation: usize,
    gap: Gap,
    /// True where a comment ends the line, so that the next word starts one.
    commented: bool,
    /// True once a word went past the width.
    too_wide: bool,
}

/// All that the choice between forms depends on: the choice itself, by its
/// address, the indentation, the place, and the columns that must follow
/// on the last line.
type Situation = (*const Document, usize, usize, usize, Gap, bool, usize);

struct Printer<'a> {
    width: usize,
    form: &'a str,
    lines: Vec<Line>,
    at: Place,
    /// True while a form is tried: only `at` changes then.
    trying: bool,
    /// The form chosen in each situation met so far. Without it, choices
    /// inside one another take twice the time for each level.
    chosen: HashMap<Situation, usize>,
}

impl Printer<'_> {
    /// Prints `document` as part of a broken group. `after` is the number of
    /// columns that must follow it on its last line.
    fn run(&mut self, document: &Document, indent: usize, after: usize) {
        let mut left = vec![(document, indent, true)];
        while let Some((document, indent, broken)) = left.pop() {
            if self.trying && self.at.too_wide {
                return;
            }
            match document.part() {
                Part::Word(word) => self.word(word, indent),
                Part::Space => self.space(),
                Part::Comment(text) => self.comment(text),
                Part::Line if broken => self.line_break(indent, false),
                Part::Line => self.space(),
                Part::SoftLine if broken => self.line_break(indent, false),
                Part::SoftLine => {}
                Part::Break(blank) => self.line_break(indent, *blank),
                Part::Fill(columns) => {
                    if broken && self.column() + 1 + columns > self.limit() {
                        self.line_break(indent, false);
                    } else {
                        self.space();
                    }
                }
                Part::BeforeBody => {
                    if self.at.indentation > indent && self.at.gap == Gap::None {
                        self.line_break(indent, false);
                    } else {
                        self.space();
                    }
                }
                Part::SameLine => {
                    if matches!(self.at.gap, Gap::Line { .. }) && !self.at.commented {
                        self.at.gap = Gap::Space;
                    }
                }
                Part::LastComma => {
                    if broken {
                        self.write(",");
                    }
                }
                Part::All(parts) => {
                    left.extend(parts.iter().rev().map(|part| (part, indent, broken)));
                }
                Part::Indented(inner) => left.push((inner, indent + INDENT, broken)),
                Part::Broken(inner) => left.push((inner, indent, true)),
                Part::Flat(inner) => left.push((inner, indent, false)),
                Part::Group(inner) => {
                    let broken =
                        broken && !self.fits(inner, columns_after(&left, after, self.limit()));
                    left.push((inner, indent, broken));
                }
                Part::Choice(forms) => {
                    let form = if broken {
                        self.choose(forms, indent, columns_after(&left, after, self.limit()))
                    } else {
                        0
                    };
                    left.push((&forms[form], indent, broken));
                }
            }
        }
    }

    /// The place in `forms` of the first form whose lines all fit, else of
    /// the last.
    fn choose(&mut self, forms: &[Document], indent: usize, after: usize) -> usize {
        let situation = (
            forms.as_ptr(),
            indent,
            self.at.column,
            self.at.indentation,
            self.at.gap,
            self.at.commented,
            after,
        );
        if let Some(form) = self.chosen.get(&situation) {
            return *form;
        }
        let last = forms.len() - 1;
        let form = (0..last)
            .find(|form| self.try_form(&forms[*form], indent, after))
            .unwrap_or(last);
        self.chosen.insert(situation, form);
        form
    }

    /// True where each line of `form` fits, printed here.
    fn try_form(&mut self, form: &Document, indent: usize, after: usize) -> bool {
        if let Part::Flat(inner) = form.part() {
            return self.fits(inner, after);
        }
        let (at, trying) = (self.at, self.trying);
        self.at.too_wide = false;
        self.trying = true;
        self.run(form, indent, after);
        let ends = self.at.commented || self.column() + after <= self.limit();
        let fits = !self.at.too_wide && ends;
        (self.at, self.trying) = (at, trying);
        fits
    }

    /// True where `document` fits on the line, with `after` columns behind
    /// it.
    fn fits(&self, document: &Document, after: usize) -> bool {
        let limit = self.limit();
        let used = self.column();
        let (columns, ends) = first_columns((document, 0, false), limit);
        used + columns + if ends { 0 } else { after } <= limit
    }

    /// The column at which the next word starts.
    fn column(&self) -> usize {
        match self.at.gap {
            Gap::None => self.at.column,
            Gap::Space => self.at.column + 1,
            Gap::Line { indent, .. } => indent,
        }
    }

    /// The columns that the line of the next word may take.
    fn limit(&self) -> usize {
        let indentation = match self.at.gap {
            Gap::Line { indent, .. } => indent,
            _ => self.at.indentation,
        };
        self.width.max(indentation + LEAST_COLUMNS)
    }

    /// The line that is being printed.
    fn line(&mut self) -> &mut Line {
        self.lines.last_mut().expect("a line is begun")
    }

    fn space(&mut self) {
        if self.at.gap == Gap::None {
            self.at.gap = Gap::Space;
        }
    }

    fn line_break(&mut self, indent: usize, blank: bool) {
        let before = matches!(self.at.gap, Gap::Line { blank: true, .. });
        self.at.gap = Gap::Line {
            indent,
            blank: blank || before,
        };
    }

    /// A comment ends the line that the last word stands on.
    fn comment(&mut self, text: &str) {
        self.at.commented = true;
        if !self.trying {
            self.line().comment = Some(text.to_string());
        }
    }

    fn word(&mut self, word: &Word, indent: usize) {
        if self.at.commented && !matches!(self.at.gap, Gap::Line { .. }) {
            self.line_break(indent, false);
        }
        match std::mem::take(&mut self.at.gap) {
            Gap::None => {}
            Gap::Space => self.write(" "),
            Gap::Line { indent, blank } => self.start_line(indent, blank, &word.breaks),
        }
        let before = self.at.too_wide;
        self.write_lines(word);
        if word.is_comment {
            self.at.too_wide = before;
        }
    }

    /// Ends the line, and starts one that is indented by `indent`. `breaks`
    /// are the forms that the source has here.
    fn start_line(&mut self, indent: usize, blank: bool, breaks: &[String]) {
        self.at.commented = false;
        self.at.column = indent;
        self.at.indentation = indent;
        if self.trying {
            return;
        }
        // No blank line stands below an opening bracket.
        let last = self.line();
        let blank = blank && !last.text.ends_with(['{', '(', '[']);
        let begins_the_file = last.text.is_empty() && self.lines.len() == 1;
        if !begins_the_file {
            for form in forms(breaks, blank, self.form) {
                self.line().end = form.to_string();
                self.lines.push(Line::default());
            }
        }
        self.line().text = " ".repeat(indent);
    }

    /// Adds `text`, which has one line.
    fn write(&mut self, text: &str) {
        self.at.column += columns(text);
        self.at.too_wide |= self.at.column > self.limit();
        if !self.trying {
            self.line().text.push_str(text);
        }
    }

    /// Adds the text of `word`. Further lines move with the first, where
    /// they are indented enough for that: a text block keeps its value
    /// (LEX-25), and a comment the indentation of its lines to one another
    /// (SDOC-2).
    fn write_lines(&mut self, word: &Word) {
        if !first_line(&word.text).1 {
            return self.write(&word.text);
        }
        let moved = moved(&word.text, word.indentation, self.at.indentation);
        let last = moved.rsplit(['\n', '\r']).next().unwrap_or("");
        self.at.column = columns(last);
        self.at.indentation = indentation(last);
        if !self.trying {
            self.line().text.push_str(&moved);
        }
    }
}

/// The columns from here to the first place where the line may end: those of
/// what is `left`, and then `after`.
fn columns_after(left: &[Entry<'_>], after: usize, most: usize) -> usize {
    let mut total = 0;
    for entry in left.iter().rev() {
        let (columns, ends) = first_columns(*entry, most);
        total += columns;
        if ends || total > most {
            return total;
        }
    }
    total + after
}

/// The columns that a document takes up to its first line break, and whether
/// it has one. The count stops once it is over `most`.
fn first_columns(entry: Entry<'_>, most: usize) -> (usize, bool) {
    let mut total = 0;
    let mut left = vec![entry];
    while let Some((document, indent, broken)) = left.pop() {
        if total > most {
            return (total, true);
        }
        match document.part() {
            Part::Word(word) => {
                let (line, more) = first_line(&word.text);
                total += columns(line);
                if more {
                    return (total, true);
                }
            }
            Part::Line | Part::SoftLine | Part::Fill(_) if broken => return (total, true),
            Part::Break(_) | Part::Comment(_) => return (total, true),
            Part::Space | Part::Line | Part::Fill(_) | Part::BeforeBody => total += 1,
            Part::SoftLine | Part::SameLine => {}
            Part::LastComma => total += usize::from(broken),
            Part::All(parts) => {
                left.extend(parts.iter().rev().map(|part| (part, indent, broken)));
            }
            Part::Indented(inner) | Part::Group(inner) => left.push((inner, indent, broken)),
            Part::Broken(inner) => left.push((inner, indent, true)),
            Part::Flat(inner) => left.push((inner, indent, false)),
            Part::Choice(forms) => {
                let form = if broken { forms.len() - 1 } else { 0 };
                left.push((&forms[form], indent, broken));
            }
        }
    }
    (total, false)
}

/// The line breaks to print where the source has `breaks`: one, or two for a
/// blank line. One that the source does not have takes `form`.
fn forms<'a>(breaks: &'a [String], blank: bool, form: &'a str) -> Vec<&'a str> {
    let mut forms: Vec<&str> = breaks.iter().map(String::as_str).take(2).collect();
    forms.truncate(1 + usize::from(blank));
    while forms.len() < 1 + usize::from(blank) {
        // LEX-15: a line feed after a carriage return would make one break
        // of two, so it goes before.
        let joins = form.starts_with('\n') && forms.last() == Some(&"\r");
        forms.insert(if joins { 0 } else { forms.len() }, form);
    }
    forms
}

/// `text` with each line but the first moved from the indentation `from` to
/// `to`. It stays as it is where a line is not indented enough. A line of
/// whitespace alone is not moved.
fn moved(text: &str, from: usize, to: usize) -> String {
    let (more, less) = (to.saturating_sub(from), from.saturating_sub(to));
    let (more, less) = (" ".repeat(more), " ".repeat(less));
    let mut lines = text.split_inclusive(['\n', '\r']);
    let mut out = lines.next().unwrap_or("").to_string();
    for line in lines {
        if line.trim().is_empty() {
            out.push_str(line);
            continue;
        }
        let Some(rest) = line.strip_prefix(&less) else {
            return text.to_string();
        };
        out.push_str(&more);
        out.push_str(rest);
    }
    out
}

/// A printed line. A token of several lines, such as a text block, is
/// within one.
#[derive(Debug, Default)]
struct Line {
    text: String,
    comment: Option<String>,
    /// The line break, or nothing at the end of the text.
    end: String,
}

impl Line {
    fn indentation(&self) -> usize {
        self.text.len() - self.text.trim_start_matches(' ').len()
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
fn text_of(lines: &[Line]) -> String {
    let mut out = String::new();
    let together = |left: &Line, right: &Line| {
        left.comment.is_some()
            && right.comment.is_some()
            && left.indentation() == right.indentation()
    };
    for run in lines.chunk_by(together) {
        let widest = run.iter().map(Line::columns).max().unwrap_or(0);
        for line in run {
            out.push_str(&line.text);
            if let Some(comment) = &line.comment {
                let spaces = widest - line.columns() + COMMENT_GAP;
                out.extend(std::iter::repeat_n(' ', spaces));
                out.push_str(comment);
            }
            push_break(&mut out, &line.end);
        }
    }
    out
}
