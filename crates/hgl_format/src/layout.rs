//! Says in what forms each construct may stand.
//!
//! [`lay_out`] goes through the tree once and makes the document of each
//! node from those of its parts. `lists`, `declarations`, `blocks`,
//! `operators` and `tables` hold the rules for the constructs they are named
//! after. `shapes` holds the questions several of them ask about a node. Here
//! are the token with its comments, the run of parts with nothing special,
//! and what stays as written.

mod blocks;
mod declarations;
mod lists;
mod operators;
mod shapes;
mod tables;

use std::ops::Range;

use hgl_parser::SyntaxKind::*;
use hgl_parser::{SyntaxElement, SyntaxNode};

use crate::document::{Document, Word, first_line};
use crate::source::{Comment, Source, parts};
use crate::tokens::{spaced, spaced_beside_comment};

/// Lays out the file whose tree is `root`. Definitions that fit in `width`
/// columns are short ones.
pub(crate) fn lay_out(root: &SyntaxNode, source: Source, width: usize) -> Document {
    let mut layout = Layout {
        placed: vec![false; source.tokens.len()],
        source,
        width,
        level: 0,
    };
    layout.file(root)
}

struct Layout {
    source: Source,
    /// For each token, whether the comments before it are in the document
    /// already: those of an item stand outside of what the item breaks.
    placed: Vec<bool>,
    width: usize,
    /// How many blocks hold the item that is laid out.
    level: usize,
}

/// What the formatter does with the blank lines between two items.
#[derive(Clone, Copy, PartialEq)]
enum Blank {
    /// The author's choice stays, at most one.
    Kept,
    /// One stands there.
    Added,
    /// None does.
    Removed,
}

impl Layout {
    fn file(&mut self, root: &SyntaxNode) -> Document {
        let mut all = self.items(&parts(root));
        all.push(comment_lines(&self.source.end));
        Document::all(all)
    }

    /// The document of one part of a node.
    fn element(&mut self, element: &SyntaxElement) -> Document {
        match element {
            SyntaxElement::Token(_) => self.token(self.source.first(element)),
            SyntaxElement::Node(node) => self.node(node),
        }
    }

    fn node(&mut self, node: &SyntaxNode) -> Document {
        let parts = parts(node);
        match node.kind() {
            FnDecl | NativeFnDecl | OperatorDecl | InterfaceDecl | AdaptorDecl
            | NativeAdaptorDecl | TestDecl => self.declaration(node),
            InjectDecl | InstantiateDecl | ServesClause => self.names(&parts),
            StructDecl | NativeTypeDecl | TestContext | NativeContractBody => self.members(node),
            ForStmt | WhileStmt | WhenStmt | LifecycleBlock | RaisesAssertion => {
                self.headed_block(&parts)
            }
            Block => self.block(node).in_place(),
            SwitchStmt => self.switch(&parts),
            SwitchCase | SwitchDefault => self.case(&parts),
            IfExpr => self.if_else(node),
            ArrowBody => self.arrow_body(&parts),
            BinaryExpr | ConstraintBinary => self.chain(node),
            ListComprehension | PackComprehension => self.comprehension(&parts),
            // `{:}` is an empty dictionary.
            KeyedExpr if parts.len() == 3 && parts[1].kind() == Colon => self.sequence(&parts),
            ArgList | ConfigParamList | ConstraintAny | ConstraintCall | ConstraintEach
            | ConstraintParen | ConstraintSet | EnumDecl | ErrorCodesDecl | GenericParams
            | ImportSet | KeyedExpr | OperatorConfig | OperatorProperties | ParamList
            | ParenExpr | SequenceExpr | SetExpr | TupleExpr => self.list(node),
            _ => self.sequence(&parts),
        }
    }

    /// The parts one after the other, with the spaces between them. What
    /// follows a comment that needs a line of its own is indented.
    fn sequence(&mut self, parts: &[SyntaxElement]) -> Document {
        let mut line = Vec::new();
        let mut further = Vec::new();
        for (index, part) in parts.iter().enumerate() {
            let first = self.source.first(part);
            let to = if further.is_empty() && !self.follows_comment(first, index) {
                &mut line
            } else {
                &mut further
            };
            if index > 0 {
                to.push(self.gap(first));
            }
            to.push(self.element(part));
        }
        line.push(Document::all(further).indented());
        Document::all(line)
    }

    /// True where the part at `index` of a sequence, whose first token is
    /// `first`, stands below a comment.
    fn follows_comment(&self, first: usize, index: usize) -> bool {
        let above = |index: usize| self.source.tokens[index].after.is_some();
        let own_line = self.source.tokens[first]
            .before
            .iter()
            .any(|one| !one.inline);
        index > 0 && (own_line || above(first - 1))
    }

    /// What stands between the token `index` and the one before it: a space
    /// or nothing.
    fn gap(&self, index: usize) -> Document {
        let left = &self.source.tokens[index - 1].written.token;
        let right = &self.source.tokens[index];
        let space = match right.before.first() {
            Some(comment) => spaced_beside_comment(left, &comment.written.token),
            None => spaced(left, &right.written.token, right.written.gap),
        };
        if space {
            Document::space()
        } else {
            Document::empty()
        }
    }

    /// A token with its comments.
    fn token(&mut self, index: usize) -> Document {
        let before = if self.placed[index] {
            Document::empty()
        } else {
            self.comments_before(index)
        };
        Document::all([before, self.bare_token(index)])
    }

    /// A token without the comments before it.
    fn bare_token(&self, index: usize) -> Document {
        self.padded_token(index, 0)
    }

    /// Keep the spaces with a token that starts a line, so its break keeps
    /// the form written before the token (LEX-15).
    fn padded_token(&self, index: usize, spaces: usize) -> Document {
        let token = &self.source.tokens[index];
        let mut text = token.written.text();
        if spaces > 0 {
            text.insert_str(0, &" ".repeat(spaces));
        }
        let word = Document::word(Word {
            text,
            breaks: token.written.breaks.clone(),
            indentation: token.indentation,
            is_comment: false,
        });
        Document::all([word, self.comment_after(index)])
    }

    /// The comment at the end of the line of a token.
    fn comment_after(&self, index: usize) -> Document {
        let comment = self.source.tokens[index].after.clone();
        comment.map_or_else(Document::empty, Document::comment)
    }

    /// The comments before a token that does not start a line. Each that
    /// stood on a line of its own does so again.
    fn comments_before(&self, index: usize) -> Document {
        let comments = &self.source.tokens[index].before;
        match comments.first() {
            None => Document::empty(),
            Some(first) if first.inline => {
                let comments = self.comments(index, &self.blanks(index, Blank::Kept)[1..]);
                // A line break within a comment counts as one before it does
                // (LEX-5), and two would end the statement.
                if first_line(&first.written.text()).1 {
                    Document::all([Document::same_line(), comments])
                } else {
                    comments
                }
            }
            Some(_) => self.start_of_item(index, Blank::Kept),
        }
    }

    /// A line break and the comments before the token `index`, which starts
    /// an item.
    fn start_of_item(&self, index: usize, blank: Blank) -> Document {
        let blanks = self.blanks(index, blank);
        Document::all([
            Document::line_break(blanks[0]),
            self.comments(index, &blanks[1..]),
        ])
    }

    /// The comments before a token, up to where the token stands. `blanks`
    /// says what follows each: a blank line or none.
    fn comments(&self, index: usize, blanks: &[bool]) -> Document {
        let token = &self.source.tokens[index];
        let mut all = Vec::new();
        for (number, comment) in token.before.iter().enumerate() {
            all.push(Document::word(comment_word(comment)));
            let next = token.before.get(number + 1).map(|next| &next.written);
            let next = &next.unwrap_or(&token.written).token;
            if !comment.inline {
                all.push(Document::line_break(blanks[number]));
            } else if spaced_beside_comment(&comment.written.token, next) {
                all.push(Document::space());
            }
        }
        Document::all(all)
    }

    /// Whether a blank line stands before each comment before the token
    /// `index`, and before the token itself.
    fn blanks(&self, index: usize, blank: Blank) -> Vec<bool> {
        let token = &self.source.tokens[index];
        let written: Vec<_> = token
            .before
            .iter()
            .map(|comment| &comment.written)
            .chain([&token.written])
            .collect();
        let mut blanks: Vec<bool> = written
            .iter()
            .enumerate()
            .map(|(number, one)| {
                let above = number.checked_sub(1).map(|above| written[above]);
                // An annotation names the line below it, so a blank one there
                // stays (TST-12). None stands below a documentation comment.
                let annotated = above.is_some_and(|above| above.is_annotation());
                let documented = above.is_some_and(|above| above.kind() == DocComment);
                one.breaks.len() > 1 && !documented && (annotated || blank != Blank::Removed)
            })
            .collect();
        if blank == Blank::Added && !blanks.contains(&true) {
            blanks[0] = true;
        }
        blanks
    }

    /// The comments before the closing bracket `index`, a line each, or
    /// nothing. They stand with what the brackets hold.
    fn comments_at_end(&self, index: usize) -> Document {
        let token = &self.source.tokens[index];
        let lines = comment_lines(&token.before);
        let annotated = token.before.last();
        if annotated.is_some_and(|last| last.written.is_annotation()) {
            let blank = token.written.breaks.len() > 1;
            return Document::all([lines, Document::line_break(blank)]);
        }
        lines
    }

    /// One statement, member or declaration, without the comments before it.
    fn item(&mut self, element: &SyntaxElement) -> Document {
        let (first, last) = (self.source.first(element), self.source.last(element));
        self.placed[first] = true;
        if self.is_format_off(first) {
            return self.verbatim(first, last);
        }
        match self.kept(element) {
            Kept::Nothing => self.element(element),
            Kept::All => self.verbatim(first, last),
            Kept::Header(block) => {
                let brace = self.source.first(&block.clone().into());
                let gap = if self.source.tokens[brace].written.starts_line() {
                    Document::line_break(false)
                } else {
                    Document::space()
                };
                let header = self.verbatim(first, brace - 1);
                Document::all([header, gap, self.block(&block).over_lines])
            }
        }
    }

    /// The tokens from `first` to `last` as they are written.
    fn verbatim(&self, first: usize, last: usize) -> Document {
        let token = &self.source.tokens[first];
        let word = Document::verbatim(Word {
            text: self.source.between(first, last).to_string(),
            breaks: token.written.breaks.clone(),
            indentation: token.indentation,
            is_comment: false,
        });
        Document::all([word, self.comment_after(last)])
    }

    /// True where the comment directly above the token `index` is
    /// `# format: off`.
    fn is_format_off(&self, index: usize) -> bool {
        self.source.tokens[index].before.last().is_some_and(|last| {
            let text = last.written.text();
            text.strip_prefix('#').map(str::trim) == Some("format: off")
        })
    }

    /// What of `item` keeps its lines, so that each `# expect-error` in it or
    /// above it names the same tokens (TST-12).
    fn kept(&self, item: &SyntaxElement) -> Kept {
        let (first, last) = (self.source.first(item), self.source.last(item));
        let mut named = self
            .source
            .named
            .iter()
            .filter(|line| first < line.end && line.start <= last)
            .peekable();
        let (Some(line), Some(node)) = (named.peek(), item.as_node()) else {
            return if named.peek().is_some() {
                Kept::All
            } else {
                Kept::Nothing
            };
        };
        let mut kept = Kept::Nothing;
        let mut laid_out_from = first;
        if line.start == first {
            // The body is laid out below its header, where it takes lines of
            // its own.
            let body = node.last_child().filter(|body| body.kind() == Block);
            let Some(body) = body else { return Kept::All };
            let brace = self.source.first(&body.clone().into());
            let below = self.source.tokens[brace + 1].written.starts_line() && brace + 1 < last;
            // The brace stays on the line that is named, or off it.
            let ends_before = line.end == brace && !self.source.tokens[brace].written.starts_line();
            if !below || ends_before || line.end > brace + 1 {
                return Kept::All;
            }
            laid_out_from = brace;
            kept = Kept::Header(body);
        }
        for line in named.filter(|line| line.start >= laid_out_from) {
            if !self.is_line_within_item(node, line) {
                return Kept::All;
            }
        }
        kept
    }

    /// True where an item in a block or body within `node` has all the tokens
    /// of `line`: then that item says what keeps its lines.
    fn is_line_within_item(&self, node: &SyntaxNode, line: &Range<usize>) -> bool {
        let token = &self.source.tokens[line.start].written.token;
        let mut inner = token.parent_ancestors().take_while(|inner| inner != node);
        inner.any(|inner| {
            let holds_items = inner.parent().is_some_and(|holder| {
                matches!(
                    holder.kind(),
                    Block
                        | NativeTypeDecl
                        | StructDecl
                        | SwitchCase
                        | SwitchDefault
                        | SwitchStmt
                        | TestContext
                )
            });
            holds_items && line.end <= self.source.last(&inner.into()) + 1
        })
    }
}

/// What of an item keeps its lines.
enum Kept {
    Nothing,
    /// The lines before the block, which is its last part.
    Header(SyntaxNode),
    All,
}

/// Comments on lines of their own, each after a line break.
fn comment_lines(comments: &[Comment]) -> Document {
    let mut all = Vec::new();
    let mut inline = false;
    for comment in comments {
        all.push(if inline {
            Document::space()
        } else {
            Document::line_break(comment.written.breaks.len() > 1)
        });
        all.push(Document::word(comment_word(comment)));
        inline = comment.inline;
    }
    Document::all(all)
}

/// A comment that does not end the line of a token.
fn comment_word(comment: &Comment) -> Word {
    Word {
        text: comment.written.text(),
        breaks: comment.written.breaks.clone(),
        indentation: comment.indentation,
        is_comment: true,
    }
}
