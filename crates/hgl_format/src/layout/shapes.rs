//! Questions about a node that decide between its forms.

use hgl_parser::SyntaxKind::*;
use hgl_parser::{SyntaxElement, SyntaxNode};

use super::Layout;
use super::blocks::item_count;
use crate::source::parts;

fn last_part(node: &SyntaxNode) -> Option<SyntaxElement> {
    parts(node).pop()
}

impl Layout {
    /// True for an only argument that shares the brackets around it: a list
    /// of several items, a call with several arguments, or a block.
    pub(super) fn shares_brackets(&self, item: &SyntaxElement) -> bool {
        let Some(node) = item.as_node() else {
            return false;
        };
        let ends_so = || last_part(node).is_some_and(|last| self.shares_brackets(&last));
        match node.kind() {
            Block | ListComprehension | PackComprehension => true,
            ArgList | KeyedExpr | OperatorConfig | SequenceExpr | SetExpr | TupleExpr => {
                let mut items = node.children();
                match (items.next(), items.next()) {
                    (None, _) => false,
                    (Some(_), Some(_)) => true,
                    (Some(only), None) => has_last_comma(node) || self.takes_lines(&only),
                }
            }
            Arg | CallExpr | ConfigArg | DeltaConstructor | EvalExpr | PackSpreadArg | RunExpr
            | SequencePair | TypeCall | TypedConstructor | UndecidedConstructor => ends_so(),
            FnExpr => last_part(node).is_some_and(|last| last.kind() == Block),
            _ => false,
        }
    }

    /// True where `node` holds something that is over several lines whatever
    /// the width: a block, or a list with a comma after the last item.
    fn takes_lines(&self, node: &SyntaxNode) -> bool {
        node.descendants().any(|inner| match inner.kind() {
            ArgList | KeyedExpr | SequenceExpr => has_last_comma(&inner),
            Block => {
                let parts = parts(&inner);
                let open = self.source.first(&parts[0]);
                let close = self.source.last(&parts[parts.len() - 1]);
                self.is_over_lines(open, close, item_count(&parts) - 2)
            }
            _ => false,
        })
    }

    /// True where `item` ends in brackets that hold something. They can take
    /// lines of their own while the line that they end stays.
    pub(super) fn ends_in_brackets(&self, item: &SyntaxElement) -> bool {
        let Some(node) = item.as_node() else {
            return false;
        };
        let last = || last_part(node);
        match node.kind() {
            Block => true,
            ArgList | ConstraintSet | KeyedExpr | ListComprehension | OperatorConfig
            | PackComprehension | SequenceExpr | SetExpr | TupleExpr => {
                node.children().next().is_some()
            }
            ParenExpr => self.is_block_in_brackets(item),
            BinaryExpr => last().is_some_and(|last| self.is_block_in_brackets(&last)),
            CallExpr | ConstraintRelation | DeltaConstructor | EvalExpr | RunExpr | TypeCall
            | TypedConstructor | UndecidedConstructor => {
                last().is_some_and(|last| self.ends_in_brackets(&last))
            }
            FnExpr => last().is_some_and(|last| last.kind() == Block),
            _ => false,
        }
    }

    /// `({ … })`
    pub(super) fn is_block_in_brackets(&self, item: &SyntaxElement) -> bool {
        item.as_node().is_some_and(|node| {
            let mut inside = node.children().map(|inner| inner.kind());
            node.kind() == ParenExpr && inside.next() == Some(Block) && inside.next().is_none()
        })
    }

    /// True for an argument that is a function or a block, or ends in one.
    pub(super) fn ends_in_block(&self, item: &SyntaxElement) -> bool {
        item.as_node().is_some_and(|node| match node.kind() {
            Block | PackComprehension => true,
            // The value of `fn(x) => …` may stand on a line of its own.
            ArrowBody => last_part(node).is_some_and(|value| {
                let first = self.source.first(&value);
                !self.source.tokens[first].written.starts_line()
            }),
            Arg | FnExpr | PackSpreadArg => {
                last_part(node).is_some_and(|last| self.ends_in_block(&last))
            }
            _ => false,
        })
    }

    /// True for a name or a literal of one line, with no label. Lines are
    /// filled with these.
    pub(super) fn is_name_or_literal(&self, item: &SyntaxElement) -> bool {
        let Some(node) = item.as_node() else {
            // An imported name is a word with no node of its own.
            return matches!(item.kind(), Ident | Placeholder);
        };
        let all = || {
            let mut parts = parts(node).into_iter();
            parts.all(|part| part.as_node().is_none() || self.is_name_or_literal(&part))
        };
        match node.kind() {
            Hole | ImpliedMember | NameExpr | QualifiedName | ScalarType => true,
            Literal => !node.text().to_string().contains(['\n', '\r']),
            Arg => !has_label(item) && all(),
            MemberExpr | NamedType | UnaryExpr => all(),
            _ => false,
        }
    }
}

/// True for a list with a comma after its last item. The comma of `{x,}` and
/// `(x,)` is part of the value and does not count.
pub(super) fn has_last_comma(node: &SyntaxNode) -> bool {
    let parts = parts(node);
    let ends_so = parts.len() > 3 && parts[parts.len() - 2].kind() == Comma;
    let is_part = matches!(node.kind(), SetExpr | TupleExpr) && parts.len() == 4;
    ends_so && !is_part
}

/// True for `name: value`, a parameter and `key: value`. A list of these has
/// a line for each where it does not fit.
pub(super) fn has_label(item: &SyntaxElement) -> bool {
    match item.kind() {
        ConfigArg | Param | SequencePair => true,
        Arg => item
            .as_node()
            .is_some_and(|arg| parts(arg).iter().any(|part| part.kind() == Colon)),
        _ => false,
    }
}
