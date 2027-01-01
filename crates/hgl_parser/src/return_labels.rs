//! CTRL-6: the second reading of a `return` before a label on its line.
//!
//! `return case default:` returns the value named `case` and begins the
//! default. With no value there, `case default:` would be a label. The parser
//! takes the value and keeps that label in [`Comparisons`], as it keeps the
//! second reading of GEN-14. This module puts it in the place of the value.
//! No token is parsed again, and every byte keeps its position.

use std::collections::HashMap;

use hgl_source::Span;
use rowan::{GreenNode, GreenToken, NodeOrToken, TextRange, WalkEvent};

use crate::event::Event;
use crate::{Comparisons, HasSpan, SyntaxKind as K, SyntaxNode};

/// The events of each label kept, by the significant token of its `case`.
pub(crate) type Labels = HashMap<usize, Vec<Event>>;

impl Comparisons {
    /// The label after `returned`, as it stands with its colon, where that is
    /// a `return` with a second reading.
    pub fn label_after(&self, returned: &SyntaxNode) -> Option<String> {
        if self.2.is_empty() || returned.kind() != K::ReturnStmt {
            return None;
        }
        self.2.get(&returned.first_child()?.span())?;
        let next = returned.parent()?.next_sibling()?;
        let label = next.children_with_tokens().take(colon_of(&next)? + 1);
        Some(label.map(|part| part.to_string()).collect())
    }
}

/// Whether the label in `fragment`, which the name at `name` would begin,
/// stands in the tree of `root` at most `limit` nodes deep
/// ([`crate::Limits::tree_depth`]).
pub(crate) fn fits(root: &SyntaxNode, name: Span, fragment: &GreenNode, limit: usize) -> bool {
    let Some(arm) = returned_at(root, name).and_then(|returned| returned.parent()) else {
        return false;
    };
    // The fragment's own root stands where the `switch` does.
    let around = arm.ancestors().count() - 1;
    let mut depth = 0;
    let mut height = 0;
    for event in SyntaxNode::new_root(fragment.clone()).preorder() {
        match event {
            WalkEvent::Enter(_) => {
                depth += 1;
                height = height.max(depth);
            }
            WalkEvent::Leave(_) => depth -= 1,
        }
    }
    around + height - 1 <= limit
}

/// The `return` of `root` that takes the name at `name`.
fn returned_at(root: &SyntaxNode, name: Span) -> Option<SyntaxNode> {
    let range = TextRange::new(name.start.into(), name.end.into());
    if !root.text_range().contains_range(range) {
        return None;
    }
    let inner = match root.covering_element(range) {
        NodeOrToken::Node(node) => node,
        NodeOrToken::Token(token) => token.parent()?,
    };
    inner.ancestors().find(|node| {
        node.kind() == K::ReturnStmt && node.first_child().is_some_and(|value| value.span() == name)
    })
}

/// The tree of `root` with the `return` that takes the name at `name` ended
/// before it, and the name begin the next label. `readings` are those of the
/// files and examples in the tree. A name with no second reading changes
/// nothing.
///
/// One `return` at a time: the label kept is within the depth limit in the tree
/// that was parsed, and not in one that has another ended too.
pub fn with_return_ended(root: &SyntaxNode, readings: &[&Comparisons], name: Span) -> SyntaxNode {
    ended(root, readings, name).map_or_else(|| root.clone(), SyntaxNode::new_root)
}

fn ended(root: &SyntaxNode, readings: &[&Comparisons], name: Span) -> Option<GreenNode> {
    let fragment = readings.iter().find_map(|kept| kept.2.get(&name))?;
    let label = fragment.children().find_map(|part| part.into_node())?;
    let returned = returned_at(root, name)?;
    let arm = returned.parent()?;
    let next = arm.next_sibling()?;
    let colon = colon_of(&next)?;

    // `return` alone stays in its arm.
    let keyword = returned.first_token()?.green().to_owned().into();
    let bare = GreenNode::new(returned.green().kind(), [keyword]);
    let bare = arm.green().replace_child(returned.index(), bare.into());
    let mut parts: Vec<NodeOrToken<GreenNode, GreenToken>> = vec![bare.into()];
    // The space between `return` and the name stands between the arms.
    let space = returned.children_with_tokens().skip(1);
    let space = space.map_while(|part| part.into_token());
    parts.extend(space.map(|token| NodeOrToken::Token(token.green().to_owned())));
    // The label kept holds all up to the colon of the one written.
    let mut begun: Vec<NodeOrToken<GreenNode, GreenToken>> = Vec::new();
    begun.extend(label.children().map(|part| part.to_owned()));
    for part in next.children_with_tokens().skip(colon + 1) {
        begun.push(match part {
            NodeOrToken::Node(node) => node.green().to_owned().into(),
            NodeOrToken::Token(token) => token.green().to_owned().into(),
        });
    }
    parts.push(GreenNode::new(label.kind(), begun).into());

    let switch = arm.parent()?;
    let arms = arm.index()..=next.index();
    Some(switch.replace_with(switch.green().splice_children(arms, parts)))
}

/// The position of the colon of the label `arm`.
fn colon_of(arm: &SyntaxNode) -> Option<usize> {
    arm.children_with_tokens()
        .position(|child| child.kind() == K::Colon)
}
