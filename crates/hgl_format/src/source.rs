//! A file as the layout reads it: its tokens, and with each the comments
//! that belong to it.
//!
//! The tree leaves a comment wherever it stands. The layout moves tokens to
//! other lines, so it must know which token a comment goes with: one at the
//! end of a line goes with the token before it, any other with the token
//! after it. Line continuations are left out: the layout breaks lines only
//! where none is needed (LEX-26).

use std::collections::HashMap;
use std::ops::Range;

use hgl_parser::SyntaxKind::DocComment;
use hgl_parser::{SyntaxElement, SyntaxNode, SyntaxToken};

use crate::document::{first_line, push_break};
use crate::tokens::{Written, indentation, named_line, start, without_continuations, written};

/// A comment that goes with the token after it.
pub(crate) struct Comment {
    pub(crate) written: Written,
    pub(crate) indentation: usize,
    /// True where what follows it stands on the same line.
    pub(crate) inline: bool,
}

/// A token of the grammar.
pub(crate) struct Token {
    pub(crate) written: Written,
    pub(crate) indentation: usize,
    pub(crate) before: Vec<Comment>,
    /// The comments between it and the end of its line.
    pub(crate) after: Option<String>,
}

pub(crate) struct Source {
    pub(crate) text: String,
    pub(crate) tokens: Vec<Token>,
    /// The comments after the last token, on lines of their own.
    pub(crate) end: Vec<Comment>,
    /// The tokens on each line that an `# expect-error` names (TST-12).
    pub(crate) named: Vec<Range<usize>>,
    /// What ends the file: its line breaks, as many as stay.
    pub(crate) ending: String,
    /// The number of each token, by where it starts.
    places: HashMap<u32, usize>,
}

impl Source {
    /// Reads the tree of a file. `form` is the form of an added line break.
    pub(crate) fn new(root: &SyntaxNode, form: &str) -> Source {
        let text = root.text().to_string();
        let (all, trailing) = written(root);
        let ending = match all.last() {
            None => String::new(),
            // Whether a line follows an annotation, and whether that is the
            // last of the file, says what the annotation names (TST-12).
            Some(last) if last.is_annotation() => {
                let mut ending = String::new();
                for form in trailing.iter().take(2) {
                    push_break(&mut ending, form);
                }
                ending
            }
            Some(_) => trailing.into_iter().next().unwrap_or(form.to_string()),
        };
        let named = named_tokens(&all).into_iter();
        let named = named.filter(|tokens| !tokens.is_empty()).collect();
        let all = without_continuations(all);
        let starts_line: Vec<bool> = all.iter().map(Written::starts_line).collect();
        let mut source = Source {
            text,
            tokens: Vec::new(),
            end: Vec::new(),
            named,
            ending,
            places: HashMap::new(),
        };
        let mut line = LineIndentation::default();
        // The comments since the last token.
        let mut before: Vec<Comment> = Vec::new();
        for (index, one) in all.into_iter().enumerate() {
            let ends_line = starts_line.get(index + 1).is_none_or(|starts| *starts);
            let indentation = line.of(&source.text, start(&one.token));
            if one.is_significant() {
                source.end_line(&mut before, one.starts_line());
                source.places.insert(start(&one.token), source.tokens.len());
                source.tokens.push(Token {
                    written: one,
                    indentation,
                    before: std::mem::take(&mut before),
                    after: None,
                });
            } else if one.is_comment() {
                if one.starts_line() {
                    source.end_line(&mut before, true);
                }
                before.push(Comment {
                    written: one,
                    indentation,
                    inline: !ends_line,
                });
            }
        }
        source.end_line(&mut before, true);
        source.end = before;
        source
    }

    /// Gives the comments `before` a line break, where there is one, to the
    /// token whose line they end. A comment of several lines and one that
    /// documents something stay with what follows.
    fn end_line(&mut self, before: &mut Vec<Comment>, breaks: bool) {
        let ends = |comment: &Comment| {
            !comment.written.starts_line()
                && comment.written.kind() != DocComment
                && !first_line(&comment.written.text()).1
        };
        let Some(last) = self.tokens.last_mut() else {
            return;
        };
        if breaks && last.after.is_none() && !before.is_empty() && before.iter().all(ends) {
            let texts: Vec<String> = before.drain(..).map(|one| one.written.text()).collect();
            last.after = Some(texts.join(" "));
        }
    }

    /// The number of `token`, which is one of the grammar.
    fn place(&self, token: &SyntaxToken) -> usize {
        self.places[&start(token)]
    }

    /// The first token of `element`.
    pub(crate) fn first(&self, element: &SyntaxElement) -> usize {
        let mut token = first_token(element);
        while let Some(one) = &token {
            if !one.kind().is_trivia() {
                return self.place(one);
            }
            token = one.next_token();
        }
        unreachable!("`parts` gives only what has a token")
    }

    /// The last token of `element`.
    pub(crate) fn last(&self, element: &SyntaxElement) -> usize {
        let mut token = match element {
            SyntaxElement::Token(token) => Some(token.clone()),
            SyntaxElement::Node(node) => node.last_token(),
        };
        while let Some(one) = &token {
            if !one.kind().is_trivia() {
                return self.place(one);
            }
            token = one.prev_token();
        }
        unreachable!("`parts` gives only what has a token")
    }

    /// True where a comment stands between the tokens `first` and `last`.
    pub(crate) fn has_comment(&self, first: usize, last: usize) -> bool {
        (first..last).any(|index| self.tokens[index].after.is_some())
            || (first + 1..=last).any(|index| !self.tokens[index].before.is_empty())
    }

    /// The source from the token `first` to the token `last`.
    pub(crate) fn between(&self, first: usize, last: usize) -> &str {
        let last = &self.tokens[last].written.token;
        let from = start(&self.tokens[first].written.token) as usize;
        &self.text[from..start(last) as usize + last.text().len()]
    }
}

fn first_token(element: &SyntaxElement) -> Option<SyntaxToken> {
    match element {
        SyntaxElement::Token(token) => Some(token.clone()),
        SyntaxElement::Node(node) => node.first_token(),
    }
}

/// The tokens and nodes directly under `node`, whitespace and comments left
/// out.
pub(crate) fn parts(node: &SyntaxNode) -> Vec<SyntaxElement> {
    node.children_with_tokens()
        .filter(|child| match child {
            SyntaxElement::Token(token) => !token.kind().is_trivia(),
            SyntaxElement::Node(node) => crate::tokens::first(node).is_some(),
        })
        .collect()
}

/// The indentation of the line that reading has come to. It is remembered from
/// one token to the next: a search back to the start of the line for each would
/// take time that grows with the square of the line's length.
#[derive(Default)]
struct LineIndentation {
    /// How much of the text has been searched for line breaks.
    searched: usize,
    /// The indentation of the line there, once it is known.
    columns: Option<usize>,
    /// The bytes searched in all, for the test of how the work grows.
    #[cfg(test)]
    work: usize,
}

impl LineIndentation {
    /// The indentation of the line of `offset`, which is never before the one
    /// asked for last.
    fn of(&mut self, text: &str, offset: u32) -> usize {
        let offset = offset as usize;
        let unsearched = &text[self.searched..offset];
        #[cfg(test)]
        {
            self.work += unsearched.len();
        }
        let line = unsearched
            .rfind(['\n', '\r'])
            .map(|end| self.searched + end + 1);
        self.searched = offset;
        match (line, self.columns) {
            (None, Some(columns)) => columns,
            (line, _) => *self.columns.insert(indentation(&text[line.unwrap_or(0)..])),
        }
    }
}

/// For each annotation of the file, the numbers of the tokens on the line it
/// names: none for a blank line.
pub(crate) fn named_tokens(all: &[Written]) -> Vec<Range<usize>> {
    let mut numbers = vec![0];
    for one in all {
        numbers.push(numbers[numbers.len() - 1] + usize::from(one.is_significant()));
    }
    (0..all.len())
        .filter(|index| all[*index].is_annotation())
        .map(|index| named_line(all, index))
        .map(|line| numbers[line.start]..numbers[line.end])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::LineIndentation;

    /// The indentation found for each word of `text`, and the bytes searched.
    fn read(text: &str) -> (Vec<usize>, usize) {
        let mut line = LineIndentation::default();
        let mut found = Vec::new();
        let mut before = ' ';
        for (offset, one) in text.char_indices() {
            if !one.is_whitespace() && before.is_whitespace() {
                found.push(line.of(text, u32::try_from(offset).unwrap()));
            }
            before = one;
        }
        (found, line.work)
    }

    #[test]
    fn each_word_has_the_indentation_of_its_line() {
        let (found, _) = read("a b\n  c d\r\te\r\n\n f g\nh");
        assert_eq!(found, [0, 0, 2, 2, 4, 1, 1, 0]);
    }

    #[test]
    fn a_long_line_is_searched_once() {
        // A search back to the start of the line for each word would read
        // some thousand times the text.
        let text = format!("    {}", "word ".repeat(2_000));
        let (found, work) = read(&text);
        assert_eq!(found, [4; 2_000]);
        assert!(work <= text.len(), "{work} bytes of {}", text.len());
    }
}
