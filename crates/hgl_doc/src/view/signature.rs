//! Projects SDOC-4 signature text and reference sites from the original
//! parsed header. The documentation stage supplies the links it can render.

use std::collections::HashSet;

use hgl_parser::{HasSpan, SyntaxElement, SyntaxKind, SyntaxNode};
use hgl_source::Span;

use super::line_endings;

/// A written signature, with binding sites already excluded from linking.
pub(crate) type WrittenSignature = Vec<SignaturePart>;

/// One plain stretch of a signature or a name that can link (SDOC-4).
pub(crate) enum SignaturePart {
    /// Text to show as written.
    Text(String),
    /// A name that may resolve in the declaration's source scope.
    Reference {
        /// The lookup spelling, without trivia.
        name: String,
        /// The original spelling and trivia.
        text: String,
    },
}

/// Takes the written header and its initializers (SDOC-4). Callable and
/// test bodies, member lists, and the attached comment are separate.
pub(super) fn read(node: &SyntaxNode, binding: Span) -> WrittenSignature {
    let before_body = matches!(
        node.kind(),
        SyntaxKind::FnDecl | SyntaxKind::NativeFnDecl | SyntaxKind::TestDecl
    );
    let before_members = matches!(
        node.kind(),
        SyntaxKind::StructDecl | SyntaxKind::EnumDecl | SyntaxKind::NativeTypeDecl
    );
    let header: Vec<_> = node
        .children_with_tokens()
        .skip_while(|element| element.kind().is_trivia())
        .take_while(|element| {
            !(before_body
                && matches!(
                    element.kind(),
                    SyntaxKind::ArrowBody | SyntaxKind::Block | SyntaxKind::NativeContractBody
                )
                || before_members && element.kind() == SyntaxKind::LBrace)
        })
        .collect();
    let Some(first) = header.first() else {
        return Vec::new();
    };
    let start = u32::from(first.text_range().start());
    let end = u32::from(header.last().unwrap().text_range().end());
    let mut text = String::new();
    for element in &header {
        match element {
            SyntaxElement::Node(node) => text.push_str(&node.text().to_string()),
            SyntaxElement::Token(token) => text.push_str(token.text()),
        }
    }
    let nodes = || {
        header
            .iter()
            .filter_map(|element| element.as_node())
            .flat_map(SyntaxNode::descendants)
    };
    let mut anonymous = anonymous_bindings(nodes());
    anonymous.extend(comprehension_bindings(nodes()));
    // EXPR-17: the colon after a loop form's iterable separates it from
    // the entry; it labels no name.
    let separators = loop_separators(nodes());
    let locals = local_bindings(nodes());
    // Follow the existing lossless tokens up to the end of the header.
    let tokens: Vec<_> = std::iter::successors(node.first_token(), |token| token.next_token())
        .skip_while(|token| token.span().start < start)
        .take_while(|token| token.span().start < end)
        .filter(|token| !token.kind().is_trivia())
        .collect();
    let mut parts = Vec::new();
    let mut rendered = 0;
    let mut index = 0;
    while index < tokens.len() {
        let first = &tokens[index];
        if first.kind() != SyntaxKind::Ident {
            index += 1;
            continue;
        }
        let mut last = first;
        let mut name = first.text().to_string();
        let mut after = index + 1;
        while after + 1 < tokens.len()
            && matches!(
                tokens[after].kind(),
                SyntaxKind::ColonColon | SyntaxKind::Dot
            )
            && tokens[after + 1].kind() == SyntaxKind::Ident
        {
            name.push_str(tokens[after].text());
            last = &tokens[after + 1];
            name.push_str(last.text());
            after += 2;
        }
        let bound = first.span() == binding
            || locals.contains(first.text())
            || anonymous.iter().any(|(bound, scope)| {
                bound == first.text()
                    && scope.start <= first.span().start
                    && first.span().end <= scope.end
            })
            || tokens.get(after).is_some_and(|token| {
                token.kind() == SyntaxKind::Colon && !separators.contains(&token.span().start)
            })
            || index
                .checked_sub(1)
                .is_some_and(|before| tokens[before].kind() == SyntaxKind::Dot);
        if !bound {
            let from = (first.span().start - start) as usize;
            let to = (last.span().end - start) as usize;
            let plain = &text[rendered..from];
            let plain = if rendered == 0 {
                plain.trim_start()
            } else {
                plain
            };
            if !plain.is_empty() {
                parts.push(SignaturePart::Text(line_endings(plain)));
            }
            parts.push(SignaturePart::Reference {
                name,
                text: line_endings(&text[from..to]),
            });
            rendered = to;
        }
        index = after;
    }
    let remaining = &text[rendered..];
    let remaining = if rendered == 0 {
        remaining.trim()
    } else {
        remaining.trim_end()
    };
    if !remaining.is_empty() {
        parts.push(SignaturePart::Text(line_endings(remaining)));
    }
    parts
}

/// EXPR-3, CTRL-12 and FN-19: read each binding pattern from its
/// syntax node, including both dictionary iteration names. Conservatively
/// leave these local spellings plain throughout the retained header.
fn local_bindings(nodes: impl Iterator<Item = SyntaxNode>) -> HashSet<String> {
    let mut bindings = HashSet::new();
    for node in nodes.filter(|node| {
        matches!(
            node.kind(),
            SyntaxKind::LocalDecl | SyntaxKind::ForStmt | SyntaxKind::PackComprehension
        )
    }) {
        let tokens: Vec<_> = node
            .children_with_tokens()
            .filter_map(|element| element.into_token())
            .collect();
        // Only a ForStmt's pattern has a direct comma; expressions of
        // its iterable and body are child nodes, not tokens of the pattern.
        let count = if node.kind() == SyntaxKind::ForStmt
            && tokens.iter().any(|token| token.kind() == SyntaxKind::Comma)
        {
            2
        } else {
            1
        };
        for name in tokens
            .iter()
            .filter(|token| token.kind() == SyntaxKind::Ident)
            .take(count)
        {
            bindings.insert(name.text().to_string());
        }
    }
    bindings
}

/// FN-14: anonymous parameters bind their name and uses within their body,
/// including captured uses in nested functions, but not later expressions.
fn anonymous_bindings(nodes: impl Iterator<Item = SyntaxNode>) -> Vec<(String, Span)> {
    let mut bindings = Vec::new();
    for function in nodes.filter(|node| node.kind() == SyntaxKind::FnExpr) {
        let body = function
            .children()
            .find(|node| matches!(node.kind(), SyntaxKind::ArrowBody | SyntaxKind::Block));
        let parameters = function
            .children()
            .find(|node| node.kind() == SyntaxKind::ParamList);
        for parameter in parameters
            .into_iter()
            .flat_map(|list| list.children())
            .filter(|node| node.kind() == SyntaxKind::LambdaParam)
        {
            let Some(name) = parameter
                .children_with_tokens()
                .filter_map(|element| element.into_token())
                .find(|token| token.kind() == SyntaxKind::Ident)
            else {
                continue;
            };
            bindings.push((name.text().to_string(), name.span()));
            if let Some(body) = &body {
                bindings.push((name.text().to_string(), body.span()));
            }
        }
    }
    bindings
}

/// EXPR-17, CTRL-12: a list's loop form binds its one or two names in
/// its entry only, not in its iterable: `[for key, table in (table): table]`
/// still refers to a `table` of the module in the parentheses.
fn comprehension_bindings(nodes: impl Iterator<Item = SyntaxNode>) -> Vec<(String, Span)> {
    let mut bindings = Vec::new();
    for node in nodes.filter(|node| node.kind() == SyntaxKind::ListComprehension) {
        let tokens: Vec<_> = node
            .children_with_tokens()
            .filter_map(|element| element.into_token())
            .collect();
        // The pattern's names are the identifiers before `in`, and the
        // entry is what follows the colon, to the node's end.
        let Some(colon) = tokens
            .iter()
            .find(|token| token.kind() == SyntaxKind::Colon)
        else {
            continue;
        };
        let entry = Span::new(colon.span().end, node.span().end);
        let count = if tokens.iter().any(|token| token.kind() == SyntaxKind::Comma) {
            2
        } else {
            1
        };
        for name in tokens
            .iter()
            .filter(|token| token.kind() == SyntaxKind::Ident)
            .take(count)
        {
            bindings.push((name.text().to_string(), name.span()));
            bindings.push((name.text().to_string(), entry));
        }
    }
    bindings
}

/// The start of the colon each list's loop form puts between its iterable
/// and its entry.
fn loop_separators(nodes: impl Iterator<Item = SyntaxNode>) -> Vec<u32> {
    nodes
        .filter(|node| node.kind() == SyntaxKind::ListComprehension)
        .filter_map(|node| {
            node.children_with_tokens()
                .filter_map(|element| element.into_token())
                .find(|token| token.kind() == SyntaxKind::Colon)
        })
        .map(|colon| colon.span().start)
        .collect()
}
