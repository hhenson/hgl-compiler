//! GEN-14: the second tree of an undecided construction. The comparison
//! probe leaves expression events up to the closing parenthesis. Finish
//! that fork with the pending operators and list from the constructor
//! tree. Both roots then occupy exactly the same slot. The file itself
//! remains lossless and contains each token only once.

use std::collections::HashMap;

use hgl_source::{FileId, Span};
use rowan::{GreenNode, NodeOrToken};

use crate::event::{self, Event};
use crate::grammar::expressions::binary_tier;
use crate::input::Input;
use crate::{HasSpan, Limits, SyntaxKind as K, SyntaxNode};

/// A probe's significant token range.
pub(crate) type RangeKey = (usize, usize);

/// Successful probes before event replay.
pub(crate) type Trials = HashMap<RangeKey, Trial>;

/// A comma can belong to this reading or to another undecided run
/// exposed only under this reading (GEN-14, EXPR-9).
pub(crate) struct Trial {
    pub(crate) events: Vec<Event>,
    pub(crate) split: bool,
    /// Runs exposed by this comparison at the same delimiter level.
    pub(crate) nested: Vec<Split>,
}

/// Where to restrict a comma once a pair delimiter is known (EXPR-9).
pub(crate) enum Split {
    /// Local opening event of a constructor whose comparison splits.
    Here(usize),
    /// A trial that can expose another run with a comma.
    Nested(RangeKey),
}

impl Trial {
    pub(crate) fn may_split(&self) -> bool {
        self.split || !self.nested.is_empty()
    }
}

/// Comparison fragments indexed by the original run's byte range.
/// Nested choices use the same table under either reading.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Comparisons(pub(crate) HashMap<Span, (GreenNode, bool)>);

/// GEN-14: two expressions with the same byte range. The original
/// undecided name may be several operators below the fork.
pub struct Fork {
    /// The smallest enclosing expression in the lossless tree.
    pub constructor: SyntaxNode,
    /// The corresponding expression with the name read as a value.
    pub comparison: SyntaxNode,
}

impl Comparisons {
    pub(crate) fn build(input: &Input<'_>, file: FileId, limits: Limits, trials: Trials) -> Self {
        Self(
            trials
                .into_iter()
                .map(|((start, end), trial)| {
                    let span = Span::new(input.span(start).start, input.span(end - 1).end);
                    let fragment = event::replay(
                        input,
                        &trial.events,
                        limits.tree_depth,
                        Some(start),
                        file,
                        &mut Vec::new(),
                    );
                    (span, (fragment, trial.may_split()))
                })
                .collect(),
        )
    }

    /// Finish the retained trial for an undecided node. No token is
    /// parsed again. Rowan shares the unchanged children of each fork.
    pub fn fork(&self, run: &SyntaxNode) -> Option<Fork> {
        let (mut fragment, may_split) = self.0.get(&run.span())?.clone();
        let split = fragment
            .children()
            .filter(|child| child.as_node().is_some())
            .count()
            > 1;
        let mut slot = run.clone();
        while let Some(parent) = slot.parent() {
            let left = parent.kind() != K::UnaryExpr && parent.first_child()? == slot;
            let tier = match parent.kind() {
                K::BinaryExpr => precedence(&parent)?,
                K::UnaryExpr => u8::MAX,
                K::CallExpr | K::MemberExpr | K::IndexExpr if left => u8::MAX,
                _ => break,
            };
            // A suffix continues the last operand. A prefix or pending
            // left operand belongs to the first expression at a comma.
            let list = SyntaxNode::new_root(fragment.clone());
            let edge = if left {
                list.last_child()?
            } else {
                list.first_child()?
            };
            let mut operand = edge.clone();
            while let Some(inner) = precedence(&operand) {
                // EXPR-1: at equal precedence the earlier operator wins.
                if tier < inner || left && tier == inner {
                    break;
                }
                operand = if left {
                    operand.last_child()?
                } else {
                    operand.first_child()?
                };
            }
            if operand == edge && !may_split {
                break;
            }
            let joined = parent
                .green()
                .replace_child(slot.index(), operand.green().to_owned().into());
            fragment = replace(&operand, joined)?;
            slot = parent;
        }

        // FN-10: the first expression stays in the arrow body.
        // Following entries belong to the list outside the function.
        while may_split
            && slot
                .parent()
                .is_some_and(|node| node.kind() == K::ArrowBody)
        {
            let arrow = slot.parent()?;
            let lambda = arrow.parent()?;
            if lambda.kind() != K::FnExpr {
                return None;
            }
            let first = SyntaxNode::new_root(fragment).first_child()?;
            let body = arrow
                .green()
                .replace_child(slot.index(), first.green().to_owned().into());
            fragment = replace(
                &first,
                lambda.green().replace_child(arrow.index(), body.into()),
            )?;
            slot = lambda;
        }
        let alternate = if split {
            let (outer, replacement) = split_list(&slot, fragment)?;
            slot = outer;
            replacement
        } else {
            fragment.children().next()?.into_node()?.to_owned()
        };
        // Retain the original ancestors for byte positions, including
        // when the expression is inside a runnable comment (SDOC-9).
        let mut path = Vec::new();
        for node in slot.ancestors() {
            if node.parent().is_some() {
                path.push(node.index());
            }
        }
        let mut comparison = SyntaxNode::new_root(replace(&slot, alternate)?);
        for index in path.into_iter().rev() {
            comparison = comparison.children_with_tokens().nth(index)?.into_node()?;
        }
        // GEN-14: a nested trial can still expose a comma after this
        // choice. Carry both roots to its list so the builder visits
        // the nested selection under the comparison arm.
        if may_split && !split {
            let levels = match slot.parent()?.kind() {
                K::Arg | K::PackSpreadArg => 3,
                K::ExprStmt => 2,
                K::TupleExpr | K::ParenExpr | K::SequenceExpr | K::SetExpr => 1,
                _ => return None,
            };
            for _ in 0..levels {
                slot = slot.parent()?;
                comparison = comparison.parent()?;
            }
        }
        debug_assert_eq!(slot.span(), comparison.span());
        Some(Fork {
            constructor: slot,
            comparison,
        })
    }
}

// Rowan's replace_with requires equal kinds. Replace at the parent
// because the two readings can differ at the root (GEN-14).
fn replace(node: &SyntaxNode, replacement: GreenNode) -> Option<GreenNode> {
    let parent = node.parent()?;
    Some(
        parent.replace_with(
            parent
                .green()
                .replace_child(node.index(), replacement.into()),
        ),
    )
}

fn precedence(node: &SyntaxNode) -> Option<u8> {
    if node.kind() != K::BinaryExpr {
        return None;
    }
    node.children_with_tokens()
        .filter_map(|element| element.into_token())
        .find_map(|token| binary_tier(token.kind()))
}

/// EXPR-1, EXPR-2, EXPR-8, EXPR-9: commas in the comparison fork
/// belong to the enclosing list. Only its first entry inherits a
/// written label or spread. A group becomes a tuple.
fn split_list(slot: &SyntaxNode, fragment: GreenNode) -> Option<(SyntaxNode, GreenNode)> {
    let parent = slot.parent()?;
    if parent.kind() == K::ExprStmt {
        // CTRL-10, EXPR-9: the single tail becomes set entries.
        let block = parent.parent()?;
        let entries = block.green().splice_children(
            parent.index()..=parent.index(),
            fragment.children().map(|child| child.to_owned()),
        );
        let set = GreenNode::new(
            rowan::SyntaxKind(K::SetExpr.to_raw()),
            entries.children().map(|child| child.to_owned()),
        );
        return Some((block, set));
    }
    if matches!(parent.kind(), K::Arg | K::PackSpreadArg) {
        let list = parent.parent()?;
        let call = list.parent()?;
        let mut first = true;
        let entries = fragment.children().map(|element| match element {
            NodeOrToken::Token(token) => token.to_owned().into(),
            NodeOrToken::Node(expr) => {
                let entry = if first {
                    first = false;
                    parent
                        .green()
                        .replace_child(slot.index(), expr.to_owned().into())
                } else {
                    GreenNode::new(rowan::SyntaxKind(K::Arg.to_raw()), [expr.to_owned().into()])
                };
                entry.into()
            }
        });
        let args = list
            .green()
            .splice_children(parent.index()..=parent.index(), entries);
        let replacement = call.green().replace_child(list.index(), args.into());
        return Some((call, replacement));
    }
    let mut replacement = parent.green().splice_children(
        slot.index()..=slot.index(),
        fragment.children().map(|child| child.to_owned()),
    );
    match parent.kind() {
        K::ParenExpr => {
            replacement = GreenNode::new(
                rowan::SyntaxKind(K::TupleExpr.to_raw()),
                replacement.children().map(|child| child.to_owned()),
            )
        }
        K::TupleExpr | K::SequenceExpr | K::SetExpr => {}
        _ => return None,
    }
    Some((parent, replacement))
}
