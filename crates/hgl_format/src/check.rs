//! Compares a formatted file with its source.
//!
//! Formatting changes whitespace and nothing else, so everything but that
//! is held against the source: the tokens, the comments and where they
//! stand, the line breaks but for blank lines, and the shape of the tree
//! (SDOC-5). So is the line that an `# expect-error` names (TST-12). The
//! comparison knows nothing of how the layout is made.

use std::fmt;

use hgl_parser::SyntaxKind::{self, DocComment, LineContinuation};
use hgl_parser::{SyntaxNode, outline};

use crate::tokens::{Written, starts_clause, written};

/// What a formatted text has lost or changed. A place is the number of the
/// token in the file, from 1, comments and whitespace not counted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Damage {
    /// The text has a syntax error.
    Rejected,
    /// A token is lost, added, moved or written otherwise.
    Token {
        /// The first token that differs.
        place: usize,
    },
    /// A comment or a line continuation is lost, added, moved or written
    /// otherwise, or documents something else.
    Comment {
        /// The token before it, 0 for none.
        place: usize,
    },
    /// Two things share a line that did not, or the reverse, or a line
    /// break has another form (LEX-15), or an `# expect-error` names
    /// another line (TST-12).
    LineBreak {
        /// The token the line break stands before, or stood before.
        place: usize,
    },
    /// The same tokens form another tree.
    Tree,
}

impl fmt::Display for Damage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Damage::Rejected => f.write_str("the result has a syntax error"),
            Damage::Token { place } => write!(f, "token {place} differs"),
            Damage::Comment { place } => write!(f, "a comment after token {place} differs"),
            Damage::LineBreak { place } => {
                write!(f, "a line break before token {place} differs")
            }
            Damage::Tree => f.write_str("the syntax tree differs"),
        }
    }
}

/// A comment or a line continuation: the number of tokens before it, what
/// holds it if it documents something, and its text.
type Comment = (usize, Option<SyntaxKind>, String);

/// What must be the same in both texts.
struct Facts {
    tokens: Vec<(SyntaxKind, String)>,
    comments: Vec<Comment>,
    written: Vec<Written>,
    /// The line breaks after the last of `written`, each in its written form.
    trailing: Vec<String>,
}

impl Facts {
    fn of(root: &SyntaxNode) -> Facts {
        let (written, trailing) = written(root);
        let mut tokens = Vec::new();
        let mut comments = Vec::new();
        for one in &written {
            if one.is_significant() {
                tokens.push((one.kind(), one.text()));
            } else {
                // SDOC-1: a documentation comment is held by what it
                // documents. The place of any other comment is enough.
                let holder = (one.kind() == DocComment)
                    .then(|| one.token.parent().map(|node| node.kind()))
                    .flatten();
                comments.push((tokens.len(), holder, one.text()));
            }
        }
        Facts {
            tokens,
            comments,
            written,
            trailing,
        }
    }
}

/// Compares the tree of a source with that of its formatted text, and
/// gives the first damage found.
pub fn compare(before: &SyntaxNode, after: &SyntaxNode) -> Result<(), Damage> {
    let (source, result) = (Facts::of(before), Facts::of(after));
    if let Some(index) = first_difference(&source.tokens, &result.tokens) {
        return Err(Damage::Token { place: index + 1 });
    }
    if let Some(index) = first_difference(&source.comments, &result.comments) {
        let places = [&source, &result].map(|facts| facts.comments.get(index).map(|one| one.0));
        let place = places.into_iter().flatten().min().unwrap_or(0);
        return Err(Damage::Comment { place });
    }
    // Both have the same things written now, in the same order.
    let mut place = 0;
    let mut counts = false;
    for (index, (old, new)) in source.written.iter().zip(&result.written).enumerate() {
        place += usize::from(old.is_significant());
        // SDOC-5: a blank line between a continuation and a clause goes.
        let clause = || {
            let next = source.written[index..]
                .iter()
                .find(|one| one.is_significant());
            next.is_some_and(|next| starts_clause(&next.token))
        };
        let continued = index > 0 && source.written[index - 1].kind() == LineContinuation;
        if continued && new.breaks.is_empty() && clause() {
            counts = old.kind() == LineContinuation || old.is_annotation();
            continue;
        }
        // What stands before the first are blank lines.
        let same = index == 0
            || match old.breaks.first() {
                Some(form) => new.breaks.contains(form),
                None => new.breaks.is_empty(),
            };
        if !same {
            let place = place + usize::from(!old.is_significant());
            return Err(Damage::LineBreak { place });
        }
        // A blank line after a continuation is a line break to the parser
        // (LEX-26), and one after an annotation is the line it names
        // (TST-12), so none is added or lost there.
        if counts && old.breaks.len().min(2) != new.breaks.len().min(2) {
            return Err(Damage::LineBreak { place });
        }
        counts = old.kind() == LineContinuation || old.is_annotation();
    }
    // Whether a line follows an annotation at the end of the file, and
    // whether that is the last one, says what it names (TST-12).
    let annotated = source.written.last().is_some_and(Written::is_annotation);
    let ends = [&source, &result].map(|facts| &facts.trailing[..facts.trailing.len().min(2)]);
    let same = match ends {
        _ if annotated => ends[0] == ends[1],
        // One may be added or lost, and one that stays keeps its form.
        [[old, ..], [new, ..]] => old == new,
        _ => true,
    };
    if !same {
        return Err(Damage::LineBreak { place: place + 1 });
    }
    if outline(before) != outline(after) {
        return Err(Damage::Tree);
    }
    Ok(())
}

/// The first index at which two lists differ, in an item or in length.
fn first_difference<T: PartialEq>(left: &[T], right: &[T]) -> Option<usize> {
    let shared = left.iter().zip(right).take_while(|(a, b)| a == b).count();
    (shared < left.len().max(right.len())).then_some(shared)
}
