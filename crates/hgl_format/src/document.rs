//! What the formatter prints: text, spaces and line breaks, in groups.

/// A run of parts, in the order they are printed.
#[derive(Debug, Default)]
pub(crate) struct Document {
    parts: Vec<Part>,
}

/// One part of a [`Document`].
#[derive(Debug)]
enum Part {
    /// A token or a comment.
    Text(String),
    /// A line comment after the text of its line. The printer sets the
    /// spaces before it.
    Comment(String),
    /// This many spaces: between two tokens, or a line's indentation.
    Spaces(usize),
    /// A line break, in the form it is written in (LEX-15).
    Break(String),
    /// What stands between two brackets, with the brackets. A line is
    /// broken or joined a group at a time, once the width has an effect.
    Group(Document),
}

impl Document {
    pub(crate) fn text(&mut self, text: String) {
        self.parts.push(Part::Text(text));
    }

    pub(crate) fn comment(&mut self, text: String) {
        self.parts.push(Part::Comment(text));
    }

    pub(crate) fn spaces(&mut self, count: usize) {
        if count > 0 {
            self.parts.push(Part::Spaces(count));
        }
    }

    pub(crate) fn line_break(&mut self, form: String) {
        self.parts.push(Part::Break(form));
    }

    pub(crate) fn group(&mut self, group: Document) {
        self.parts.push(Part::Group(group));
    }

    /// The document as text. The comments at the ends of consecutive lines
    /// of one indentation stand under one another.
    pub(crate) fn print(&self) -> String {
        let mut lines = vec![Line::default()];
        self.print_into(&mut lines);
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
                // LEX-15: a carriage return and the line feed directly after
                // it are one break. The space keeps them two.
                if out.ends_with('\r') && line.end.starts_with('\n') {
                    out.push(' ');
                }
                out.push_str(&line.end);
            }
        }
        out
    }

    /// Calls itself for each group. The parser's nesting limit bounds how
    /// deep groups nest.
    fn print_into(&self, lines: &mut Vec<Line>) {
        for part in &self.parts {
            let line = lines.last_mut().expect("a line is begun");
            match part {
                Part::Text(text) => line.text.push_str(text),
                Part::Comment(text) => line.comment = Some(text.clone()),
                Part::Spaces(count) => line.text.extend(std::iter::repeat_n(' ', *count)),
                Part::Break(form) => {
                    line.end.clone_from(form);
                    lines.push(Line::default());
                }
                Part::Group(group) => group.print_into(lines),
            }
        }
    }
}

/// The spaces before a comment at the end of the longest of its lines.
const COMMENT_GAP: usize = 2;

/// A printed line. A token of several lines, such as a text block, is
/// within one.
#[derive(Default)]
struct Line {
    text: String,
    comment: Option<String>,
    /// The line break, or nothing at the end of the file.
    end: String,
}

impl Line {
    fn indentation(&self) -> usize {
        self.text.len() - self.text.trim_start_matches(' ').len()
    }

    /// The columns up to the comment.
    fn columns(&self) -> usize {
        let last = self.text.rsplit(['\n', '\r']).next().unwrap_or("");
        last.chars().count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_prints_in_its_place() {
        let mut group = Document::default();
        group.text("(".into());
        group.line_break("\r\n".into());
        group.spaces(4);
        group.text("a)".into());
        let mut document = Document::default();
        document.text("f".into());
        document.group(group);
        document.spaces(0);
        document.line_break("\n".into());
        assert_eq!(document.print(), "f(\r\n    a)\n");
    }

    #[test]
    fn a_carriage_return_and_a_line_feed_stay_two_breaks() {
        let mut document = Document::default();
        document.text("a".into());
        document.line_break("\r".into());
        document.line_break("\n".into());
        document.text("\\\r".into());
        document.line_break("\n".into());
        assert_eq!(document.print(), "a\r \n\\\r \n");
    }

    #[test]
    fn comments_of_consecutive_lines_are_aligned() {
        let mut document = Document::default();
        for (indent, text, comment) in [
            (0, "a", "# 1"),
            (0, "long", "# 2"),
            (4, "b", "# 3"),
            (4, "none", ""),
            (4, "c", "# 4"),
        ] {
            document.spaces(indent);
            document.text(text.into());
            if !comment.is_empty() {
                document.comment(comment.into());
            }
            document.line_break("\n".into());
        }
        assert_eq!(
            document.print(),
            "a     # 1\nlong  # 2\n    b  # 3\n    none\n    c  # 4\n"
        );
    }
}
