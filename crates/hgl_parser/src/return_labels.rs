//! CTRL-6: the second reading of a `return` before a label on its line.
//!
//! `return case default:` returns the value named `case` and begins the
//! default. With no value there, `case default:` would be a label. The parser
//! takes the value and keeps that label in [`Comparisons`], as it keeps the
//! second reading of GEN-14. This module puts it in the place of the value.
//! No token is parsed again, and every byte keeps its position.

use std::collections::HashMap;

use hgl_source::Span;
use rowan::{GreenNode, NodeOrToken, TextRange};

use crate::event::Event;
use crate::{Comparisons, HasSpan, SyntaxKind as K, SyntaxNode};

/// The events of each label kept, by the significant token of its `case`.
pub(crate) type Labels = HashMap<usize, Vec<Event>>;

impl Comparisons {
    /// The label after `returned`, as it stands with its colon, where
    /// `returned` is a `return` with a second reading.
    pub fn label_after(&self, returned: &SyntaxNode) -> Option<String> {
        if self.2.is_empty() || returned.kind() != K::ReturnStmt {
            return None;
        }
        self.2.get(&returned.first_child()?.span())?;
        let next = returned.parent()?.next_sibling()?;
        let colon = colon_of(&next)?;
        let children = next.children_with_tokens().take(colon + 1);
        Some(children.map(|child| child.to_string()).collect())
    }
}

/// The tree of `root` with each `return` that takes a name of `names` ended
/// before it, and the name begin the next label. `readings` are those of the
/// files and examples in the tree. A name with no second reading changes
/// nothing. No `switch` that holds one of the `return`s stands in another.
pub fn with_returns_ended(
    root: &SyntaxNode,
    readings: &[&Comparisons],
    names: &[Span],
) -> SyntaxNode {
    let mut edits: Vec<(SyntaxNode, GreenNode)> = names
        .iter()
        .filter_map(|name| {
            let label = readings.iter().find_map(|kept| kept.2.get(name))?;
            ended(root, *name, label)
        })
        .collect();
    edits.sort_by_key(|(switch, _)| switch.text_range().start());
    SyntaxNode::new_root(rebuilt(root, &edits))
}

/// The `switch` around the `return` that takes `name`, and what replaces it.
fn ended(root: &SyntaxNode, name: Span, label: &GreenNode) -> Option<(SyntaxNode, GreenNode)> {
    let range = TextRange::new(name.start.into(), name.end.into());
    if !root.text_range().contains_range(range) {
        return None;
    }
    let inner = match root.covering_element(range) {
        NodeOrToken::Node(node) => node,
        NodeOrToken::Token(token) => token.parent()?,
    };
    let returned = inner.ancestors().find(|node| {
        node.kind() == K::ReturnStmt && node.first_child().is_some_and(|value| value.span() == name)
    })?;
    let arm = returned.parent()?;
    let next = arm.next_sibling()?;
    let switch = arm.parent()?;
    let colon = colon_of(&next)?;

    // `return` alone stays in its arm. The space after it goes between the
    // two arms, and the kept label runs from the name to the colon.
    let parts = returned.green().into_owned();
    let mut parts = parts.children().map(|part| part.to_owned());
    let keyword = parts.next()?;
    let space = parts.take_while(|part| part.as_token().is_some());
    let bare = GreenNode::new(returned.green().kind(), [keyword]);
    let arm_green = arm.green().replace_child(returned.index(), bare.into());
    let label = label.children().find_map(|part| part.into_node())?;
    let next_green = next.green().into_owned();
    let next_children: Vec<_> = label
        .children()
        .chain(next_green.children().skip(colon + 1))
        .map(|part| part.to_owned())
        .collect();

    let switch_green = switch.green().into_owned();
    let before = switch_green.children().take(arm.index());
    let after = switch_green.children().skip(next.index() + 1);
    let mut children: Vec<_> = before.map(|part| part.to_owned()).collect();
    children.push(arm_green.into());
    children.extend(space);
    children.push(GreenNode::new(label.kind(), next_children).into());
    children.extend(after.map(|part| part.to_owned()));
    Some((switch, GreenNode::new(switch_green.kind(), children)))
}

/// The position of the colon of the label `arm`.
fn colon_of(arm: &SyntaxNode) -> Option<usize> {
    arm.children_with_tokens()
        .position(|child| child.kind() == K::Colon)
}

/// `node` with each of `edits` in its place. They are in order and apart. One
/// walk makes them all, so that their number does not multiply the work.
fn rebuilt(node: &SyntaxNode, edits: &[(SyntaxNode, GreenNode)]) -> GreenNode {
    if let [(edited, green)] = edits
        && edited == node
    {
        return green.clone();
    }
    let mut rest = edits;
    let mut children = Vec::new();
    for child in node.children_with_tokens() {
        let end = child.text_range().end();
        let inside = rest.partition_point(|(edited, _)| edited.text_range().start() < end);
        let (edits, later) = rest.split_at(inside);
        rest = later;
        children.push(match child {
            NodeOrToken::Node(child) if !edits.is_empty() => rebuilt(&child, edits).into(),
            NodeOrToken::Node(child) => child.green().into_owned().into(),
            NodeOrToken::Token(token) => token.green().to_owned().into(),
        });
    }
    GreenNode::new(node.green().kind(), children)
}
