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

    /// The document as text.
    pub(crate) fn print(&self) -> String {
        let mut out = String::new();
        self.print_into(&mut out);
        out
    }

    /// Calls itself for each group. The parser's nesting limit bounds how
    /// deep groups nest.
    fn print_into(&self, out: &mut String) {
        for part in &self.parts {
            match part {
                Part::Text(text) | Part::Break(text) => out.push_str(text),
                Part::Spaces(count) => out.extend(std::iter::repeat_n(' ', *count)),
                Part::Group(group) => group.print_into(out),
            }
        }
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
}
