//! Compares a formatted file with its source.
//!
//! Formatting changes whitespace, and may add a comma after the last item of
//! a list. All else is held against the source: the tokens, the comments and
//! where they stand, the forms of the line breaks, and the shape of the tree
//! (SDOC-5). So is the line that an `# expect-error` names (TST-12). The
//! comparison knows nothing of how the layout is made.

use std::fmt;
use std::ops::Range;

use hgl_lexer::literal::decode_string;
use hgl_parser::SyntaxKind::{self, Comma, DocComment, Str};
use hgl_parser::{HasSpan, SyntaxNode, SyntaxToken};

use crate::source::named_tokens;
use crate::tokens::{Written, first_break, is_closer, start, without_continuations, written};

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
    /// A comment is lost, added, moved to another token or written
    /// otherwise, or documents something else.
    Comment {
        /// The token before it, 0 for none.
        place: usize,
    },
    /// A line break has another form (LEX-15), or an `# expect-error` names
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

/// What must be the same in both texts.
struct Facts {
    written: Vec<Written>,
    /// The line breaks after the last of `written`, each in its written form.
    trailing: Vec<String>,
    /// The places in `written` of the tokens.
    tokens: Vec<usize>,
    /// For each annotation, the numbers of the tokens on the line it names.
    named: Vec<Range<usize>>,
}

/// A comment: the number of tokens before it, what holds it if it documents
/// something, and its text.
type Comment<'a> = (usize, Option<SyntaxKind>, &'a str);

impl Facts {
    fn of(root: &SyntaxNode) -> Facts {
        let (all, trailing) = written(root);
        let named = named_tokens(&all);
        let written = without_continuations(all);
        let tokens = (0..written.len())
            .filter(|index| written[*index].is_significant())
            .collect();
        Facts {
            written,
            trailing,
            tokens,
            named,
        }
    }

    fn token(&self, number: usize) -> Option<&SyntaxToken> {
        self.tokens
            .get(number)
            .map(|index| &self.written[*index].token)
    }

    /// True where the token `number` is the comma after the last item of a
    /// list.
    fn is_last_comma(&self, number: usize) -> bool {
        let is_comma = |number| self.token(number).is_some_and(|one| one.kind() == Comma);
        let before = number.checked_sub(1);
        is_comma(number)
            && before.is_some_and(|before| !is_comma(before))
            && self.token(number + 1).is_some_and(is_closer)
    }

    /// Leaves out the tokens `added`.
    fn remove(&mut self, added: &[usize]) {
        let places: Vec<usize> = added.iter().map(|number| self.tokens[*number]).collect();
        let mut index = 0;
        self.written.retain(|_| {
            index += 1;
            !places.contains(&(index - 1))
        });
        self.tokens = (0..self.written.len())
            .filter(|index| self.written[*index].is_significant())
            .collect();
        let left = |number: usize| number - added.iter().filter(|one| **one < number).count();
        for line in &mut self.named {
            *line = left(line.start)..left(line.end);
        }
    }

    fn comments(&self) -> Vec<Comment<'_>> {
        let mut before = 0;
        let mut comments = Vec::new();
        for one in &self.written {
            if one.is_significant() {
                before += 1;
            } else {
                // SDOC-1: a documentation comment is held by what it
                // documents. The place of any other comment is enough.
                let holder = (one.kind() == DocComment)
                    .then(|| one.token.parent().map(|node| node.kind()))
                    .flatten();
                comments.push((before, holder, one.token.text()));
            }
        }
        comments
    }
}

/// Compares the tree of a source with that of its formatted text, and
/// gives the first damage found.
pub fn compare(before: &SyntaxNode, after: &SyntaxNode) -> Result<(), Damage> {
    let (source, mut result) = (Facts::of(before), Facts::of(after));
    let added = added_commas(&source, &result)?;
    let commas: Vec<u32> = added
        .iter()
        .filter_map(|number| result.token(*number).map(start))
        .collect();
    result.remove(&added);

    let comments = [source.comments(), result.comments()];
    let same =
        |old: &Comment, new: &Comment| (old.0, old.1) == (new.0, new.1) && is_moved(old.2, new.2);
    if let Some(index) = first_difference(&comments[0], &comments[1], same) {
        let places = comments.map(|all| all.get(index).map(|one| one.0));
        let place = places.into_iter().flatten().min().unwrap_or(0);
        return Err(Damage::Comment { place });
    }

    compare_breaks(&source, &result, &first_break(&before.text().to_string()))?;
    if shape(before, &[]) != shape(after, &commas) {
        return Err(Damage::Tree);
    }
    Ok(())
}

/// Compares the tokens, and gives the numbers of those in `result` that are
/// added commas.
fn added_commas(source: &Facts, result: &Facts) -> Result<Vec<usize>, Damage> {
    let mut added = Vec::new();
    let mut number = 0;
    loop {
        let place = number + added.len();
        match (source.token(number), result.token(place)) {
            (None, None) => return Ok(added),
            (Some(old), Some(new)) if is_same_token(old, new) => number += 1,
            (Some(_), Some(_)) if result.is_last_comma(place) => added.push(place),
            _ => return Err(Damage::Token { place: number + 1 }),
        }
    }
}

/// A text block may be indented otherwise, with the same value (LEX-25). Any
/// other token keeps its spelling.
fn is_same_token(old: &SyntaxToken, new: &SyntaxToken) -> bool {
    let is_moved_block = || {
        let values = [old, new].map(|one| decode_string(one.text()));
        old.kind() == Str
            && old.text().starts_with("\"\"\"")
            && is_moved(old.text(), new.text())
            && values[0].is_ok()
            && values[0] == values[1]
    };
    old.kind() == new.kind() && (old.text() == new.text() || is_moved_block())
}

/// True where `new` is `old` with its further lines moved to another
/// indentation, all by the same number of spaces.
fn is_moved(old: &str, new: &str) -> bool {
    let lines = [old, new].map(|text| text.split_inclusive(['\n', '\r']).collect::<Vec<_>>());
    let shift = |lines: &[&str]| {
        let further = lines.iter().skip(1).find(|line| !line.trim().is_empty());
        further.map_or(0, |line| line.len() - line.trim_start_matches(' ').len())
    };
    let (from, to) = (shift(&lines[0]), shift(&lines[1]));
    let less = " ".repeat(from.saturating_sub(to));
    let more = " ".repeat(to.saturating_sub(from));
    lines[0].len() == lines[1].len()
        && lines[0]
            .iter()
            .zip(&lines[1])
            .enumerate()
            .all(|(index, (old, new))| {
                let moves = index > 0 && !old.trim().is_empty();
                old == new && !moves
                    || moves
                        && old.strip_prefix(&less) == new.strip_prefix(&more)
                        && new.starts_with(&more)
            })
}

/// Compares the line breaks. One that stays keeps its form, and an added one
/// takes `form` (SDOC-5).
fn compare_breaks(source: &Facts, result: &Facts, form: &str) -> Result<(), Damage> {
    // Both have the same things written now, in the same order.
    let mut place = 0;
    for (index, (old, new)) in source.written.iter().zip(&result.written).enumerate() {
        place += usize::from(old.is_significant());
        let kept = |one: &String| old.breaks.contains(one) || one == form;
        let stays = old.breaks.is_empty() || new.breaks.iter().any(|one| old.breaks.contains(one));
        // What stands before the first are blank lines.
        if index > 0 && !new.breaks.is_empty() && !(stays && new.breaks.iter().all(kept)) {
            let place = place + usize::from(!old.is_significant());
            return Err(Damage::LineBreak { place });
        }
    }
    let mut lines = source.named.iter().zip(&result.named);
    if let Some((old, _)) = lines.find(|(old, new)| old != new) {
        return Err(Damage::LineBreak {
            place: old.start + 1,
        });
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
    Ok(())
}

/// The kind of each node under `root`, with the number of tokens before its
/// start and before its end, a node before those within it. The commas that
/// start at one of `added` are not counted.
fn shape(root: &SyntaxNode, added: &[u32]) -> Vec<(SyntaxKind, usize, usize)> {
    let tokens = root.descendants_with_tokens().filter_map(|element| {
        let token = element.into_token()?;
        (!token.kind().is_trivia()).then(|| start(&token))
    });
    let tokens: Vec<u32> = tokens.filter(|start| !added.contains(start)).collect();
    let before = |offset: u32| tokens.partition_point(|start| *start < offset);
    root.descendants()
        .map(|node| {
            let span = node.span();
            (node.kind(), before(span.start), before(span.end))
        })
        .collect()
}

/// The first index at which two lists differ, in an item or in length.
fn first_difference<T>(left: &[T], right: &[T], same: impl Fn(&T, &T) -> bool) -> Option<usize> {
    let pairs = left.iter().zip(right);
    let shared = pairs.take_while(|(left, right)| same(left, right)).count();
    (shared < left.len().max(right.len())).then_some(shared)
}
