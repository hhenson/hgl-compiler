//! What is written in a file, and where a space stands between two tokens.
//!
//! A token's kind alone does not say how it is spaced: `<` compares or
//! opens type arguments, `-` subtracts or negates, `{` opens a block or a
//! set. The node that holds the token tells them apart.

use std::ops::Range;

use hgl_lexer::TokenKind;
use hgl_parser::SyntaxKind::{self, *};
use hgl_parser::{HasSpan, SyntaxNode, SyntaxToken};
use hgl_source::line_break_length;

/// A token, a comment or a line continuation, with what stands before it.
pub(crate) struct Written {
    pub(crate) token: SyntaxToken,
    /// The line breaks since the one before, each in its written form.
    pub(crate) breaks: Vec<String>,
    /// Whether any whitespace or line break stands before it.
    pub(crate) gap: bool,
}

impl Written {
    pub(crate) fn kind(&self) -> SyntaxKind {
        self.token.kind()
    }

    /// True for a token of the grammar: no comment and no continuation.
    pub(crate) fn is_significant(&self) -> bool {
        !self.kind().is_trivia()
    }

    /// True for the first thing on its line.
    pub(crate) fn starts_line(&self) -> bool {
        !self.breaks.is_empty()
    }

    pub(crate) fn is_comment(&self) -> bool {
        matches!(self.kind(), LineComment | BlockComment | DocComment)
    }

    /// True for a line comment that begins `expect-error`. It names the
    /// line below it, also where that is a blank one (TST-12).
    pub(crate) fn is_annotation(&self) -> bool {
        self.kind() == LineComment
            && self.token.text().strip_prefix('#').is_some_and(|text| {
                text.trim_start_matches([' ', '\t'])
                    .starts_with("expect-error")
            })
    }

    /// The text as written. A comment keeps any spaces at its end.
    pub(crate) fn text(&self) -> String {
        self.token.text().to_string()
    }
}

/// Everything written under `root`, and the line breaks after the last.
pub(crate) fn written(root: &SyntaxNode) -> (Vec<Written>, Vec<String>) {
    let mut all = Vec::new();
    let mut breaks = Vec::new();
    let mut gap = false;
    for token in root
        .descendants_with_tokens()
        .filter_map(|element| element.into_token())
    {
        match token.kind() {
            Whitespace => gap = true,
            Newline => {
                gap = true;
                breaks.push(token.text().to_string());
            }
            _ => {
                all.push(Written {
                    token,
                    breaks: std::mem::take(&mut breaks),
                    gap,
                });
                gap = false;
            }
        }
    }
    (all, breaks)
}

/// `all` without the line continuations. They are whitespace, and their line
/// breaks are none (LEX-26). Those before one go to what follows it.
pub(crate) fn without_continuations(all: Vec<Written>) -> Vec<Written> {
    let mut left: Vec<Written> = Vec::new();
    let mut breaks = Vec::new();
    let mut continued = false;
    for mut one in all {
        breaks.append(&mut one.breaks);
        if one.kind() == LineContinuation {
            // An annotation above it names a line with nothing on it.
            if breaks.len() == 1 && left.last().is_some_and(Written::is_annotation) {
                breaks.push(breaks[0].clone());
            }
            continued = true;
            continue;
        }
        one.breaks = std::mem::take(&mut breaks);
        one.gap |= std::mem::take(&mut continued);
        left.push(one);
    }
    left
}

/// The columns of the whitespace at the start of `line`. A tab counts as
/// four.
pub(crate) fn indentation(line: &str) -> usize {
    line.chars()
        .map_while(|one| match one {
            ' ' => Some(1),
            '\t' => Some(4),
            _ => None,
        })
        .sum()
}

/// The form of the first line break of `text`, also one inside a comment, a
/// text block or a continuation, or LF. SDOC-5: a break that is added takes
/// it.
pub(crate) fn first_break(text: &str) -> String {
    (0..text.len())
        .find_map(|at| {
            let length = line_break_length(&text.as_bytes()[at..])?;
            Some(text[at..at + length].to_string())
        })
        .unwrap_or_else(|| "\n".to_string())
}

/// What stands on the line that the annotation `all[index]` names (TST-12):
/// the next line that is no annotation, or the line of the declaration whose
/// documentation comment begins there. Empty for a blank line and at the end
/// of the file.
pub(crate) fn named_line(all: &[Written], index: usize) -> Range<usize> {
    let mut from = index + 1;
    while from < all.len() && all[from].breaks.len() == 1 && all[from].is_annotation() {
        from += 1;
    }
    if all.get(from).is_none_or(|one| one.breaks.len() != 1) {
        return from..from;
    }
    let ends = |at: usize| {
        let several = all[at].token.text().contains(['\n', '\r']);
        several || all.get(at + 1).is_none_or(|next| !next.breaks.is_empty())
    };
    // Only comments may stand before the documentation comment on its line.
    // It has a declaration: one that documents nothing is a syntax error
    // (SDOC-1), and no such file is laid out.
    let mut at = from;
    while all[at].is_comment() && all[at].kind() != DocComment && !ends(at) {
        at += 1;
    }
    if all[at].kind() == DocComment
        && let Some(after) = all[at..].iter().position(Written::is_significant)
    {
        from = at + after;
    }
    let mut to = from;
    while !ends(to) {
        to += 1;
    }
    from..to + 1
}

/// Where a token starts, from the start of the file.
pub(crate) fn start(token: &SyntaxToken) -> u32 {
    token.span().start
}

/// Where the first token of `node` starts, its documentation comment aside.
pub(crate) fn first(node: &SyntaxNode) -> Option<u32> {
    node.descendants_with_tokens()
        .filter_map(|element| element.into_token())
        .find(|token| !token.kind().is_trivia())
        .map(|token| start(&token))
}

/// The kind of the node that holds `token`.
fn holder(token: &SyntaxToken) -> SyntaxKind {
    token.parent().map_or(Error, |node| node.kind())
}

/// True where `token` is the first of the node that holds it.
fn leads(token: &SyntaxToken) -> bool {
    token.parent().and_then(|node| first(&node)) == Some(start(token))
}

/// True for a `<` or `>` that is a bracket and does not compare.
fn is_angle(token: &SyntaxToken) -> bool {
    matches!(token.kind(), Lt | Gt) && !matches!(holder(token), BinaryExpr | ConstraintRelation)
}

pub(crate) fn is_opener(token: &SyntaxToken) -> bool {
    match token.kind() {
        LParen | LBracket | LBrace => true,
        Lt => is_angle(token),
        _ => false,
    }
}

pub(crate) fn is_closer(token: &SyntaxToken) -> bool {
    match token.kind() {
        RParen | RBracket | RBrace => true,
        Gt => is_angle(token),
        _ => false,
    }
}

/// True for a brace with a space inside it: `{ a }` of a block or a
/// declaration, and not `{a}` of a set, an import or a configuration.
pub(crate) fn is_padded(token: &SyntaxToken) -> bool {
    matches!(token.kind(), LBrace | RBrace)
        && !matches!(
            holder(token),
            Cardinality
                | ConfigParamList
                | ConstraintSet
                | ImportSet
                | KeyedExpr
                | KeyedType
                | OperatorConfig
                | PackComprehension
                | PackType
                | SetExpr
        )
}

/// True for an opening bracket that touches what it follows: a call's, an
/// index's, a type argument list's (LEX-27), or a configuration's.
fn is_attached(token: &SyntaxToken) -> bool {
    let holder = holder(token);
    match token.kind() {
        // The others are nodes of their own: `return (a)`, `in [a, b]`.
        LParen | LBracket => !matches!(
            holder,
            ConstraintParen | ListComprehension | ParenExpr | SequenceExpr | TupleExpr
        ),
        LBrace => matches!(
            holder,
            Cardinality | ConfigParamList | ImportSet | OperatorConfig | PackType
        ),
        Lt => is_angle(token),
        _ => false,
    }
}

/// True for a `-` or `!` before its one operand.
fn is_prefix(token: &SyntaxToken) -> bool {
    match token.kind() {
        Bang => true,
        Minus => holder(token) != BinaryExpr,
        _ => false,
    }
}

/// True where both tokens stand in one constructor that also reads as
/// comparisons, `a<b>(c)`. Only the analyser knows which it is (GEN-14),
/// so the author's spacing is kept there.
fn undecided(left: &SyntaxToken, right: &SyntaxToken) -> bool {
    let mut node = right.parent();
    while let Some(inner) = node {
        if inner.kind() == UndecidedConstructor && inner.span().start <= start(left) {
            return true;
        }
        node = inner.parent();
    }
    false
}

/// True where two tokens that stand apart could be read as others once
/// they touch: `: :` in a slice, or `1 .member`.
fn would_join(left: &SyntaxToken, right: &SyntaxToken) -> bool {
    let literal = matches!(left.kind(), Int | Float | Duration | Tenor | Temporal);
    if literal && right.kind() == Dot || left.kind() == Temporal && right.kind() == Colon {
        return true;
    }
    let joined = format!("{}{}", left.text(), right.text());
    // LEX-17: the longest symbol that matches is the token.
    TokenKind::PUNCTUATION.iter().any(|(symbol, _)| {
        symbol.len() > left.text().len()
            && symbol.starts_with(left.text())
            && joined.starts_with(symbol)
    })
}

/// Whether a space stands between two tokens of one line, with nothing but
/// whitespace between them. `gap` says whether the source has any there.
pub(crate) fn spaced(left: &SyntaxToken, right: &SyntaxToken, gap: bool) -> bool {
    if undecided(left, right) || gap && would_join(left, right) {
        return gap;
    }
    if is_opener(left) {
        // `{}` is empty, padded or not.
        return is_padded(left) && !is_closer(right);
    }
    if is_closer(right) {
        return is_padded(right);
    }
    let after = match left.kind() {
        ColonColon | RangeUntil | Dot | Ellipsis | At => false,
        Colon => !matches!(holder(left), SliceExpr | Cardinality),
        _ => !is_prefix(left),
    };
    after
        && match right.kind() {
            Comma | Semicolon | Question | ColonColon | RangeUntil => false,
            // `struct Quote : Base`, and `price: f64`.
            Colon => holder(right) == StructBases,
            // `.buy` of an expected type, and `{type, .field}` of a key.
            Dot => leads(right) || holder(right) == KeyedType && left.kind() == Comma,
            _ => !is_attached(right),
        }
}

/// Whether a space stands between `left` and `right` where one of them is a
/// comment within a line.
pub(crate) fn spaced_beside_comment(left: &SyntaxToken, right: &SyntaxToken) -> bool {
    if right.kind().is_trivia() {
        return !is_opener(left) || is_padded(left);
    }
    let touches = matches!(right.kind(), Comma | Semicolon) || is_closer(right);
    !touches || is_padded(right)
}
