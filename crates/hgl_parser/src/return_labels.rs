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

/// What a `return` with a second reading stands before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelAfter {
    /// The label after it, as it stands with its colon.
    pub text: String,
    /// Where that colon ends.
    pub end: u32,
    /// The outermost `switch` or anonymous function around the `return`.
    pub within: Span,
}

impl Comparisons {
    /// What follows `returned`, where it is a `return` with a second reading.
    pub fn label_after(&self, returned: &SyntaxNode) -> Option<LabelAfter> {
        if self.2.is_empty() || returned.kind() != K::ReturnStmt {
            return None;
        }
        self.2.get(&returned.first_child()?.span())?;
        let next = returned.parent()?.next_sibling()?;
        let colon = colon_of(&next)?;
        let parts: Vec<_> = next.children_with_tokens().take(colon + 1).collect();
        let around = returned.ancestors();
        let within = around
            .filter(|node| matches!(node.kind(), K::SwitchStmt | K::FnExpr))
            .last()?;
        Some(LabelAfter {
            text: parts.iter().map(|part| part.to_string()).collect(),
            end: parts.last()?.text_range().end().into(),
            within: within.span(),
        })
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

/// A `return` that ends before its name.
struct Ended {
    returned: SyntaxNode,
    /// The arm whose label the name begins.
    next: SyntaxNode,
    /// That label, from the name to its colon.
    label: GreenNode,
}

/// The tree of `root` with each `return` that takes a name of `names` ended
/// before it, and the name begin the next label. `readings` are those of the
/// files and examples in the tree. A name with no second reading changes
/// nothing.
pub fn with_returns_ended(
    root: &SyntaxNode,
    readings: &[&Comparisons],
    names: &[Span],
) -> SyntaxNode {
    let mut names = names.to_vec();
    names.sort_unstable();
    names.dedup();
    SyntaxNode::new_root(ended_in(root, 0, readings, &names))
}

/// [`with_returns_ended`] for a tree whose text begins at byte `base` of the
/// file, and `names` in order.
fn ended_in(
    root: &SyntaxNode,
    base: u32,
    readings: &[&Comparisons],
    mut names: &[Span],
) -> GreenNode {
    let mut all = Vec::new();
    while let Some((&name, later)) = names.split_first() {
        names = later;
        let Some((returned, next, colon)) = label_of(root, base, name) else {
            continue;
        };
        let Some(label) = readings.iter().find_map(|kept| kept.2.get(&name)) else {
            continue;
        };
        // An anonymous function in the label can hold others. The label kept
        // takes the place of the one written, so they end in the one kept.
        let inner = later.partition_point(|later| later.start < colon);
        let (inner, later) = later.split_at(inner);
        names = later;
        let label = ended_in(
            &SyntaxNode::new_root(label.clone()),
            name.start,
            readings,
            inner,
        );
        let label = label.children().find_map(|part| part.into_node());
        all.push(Ended {
            returned,
            next,
            label: label.expect("a fragment holds its label").to_owned(),
        });
    }
    rebuilt(root, &all)
}

/// The `return` of `root` that takes the name at `name`, the arm after it, and
/// where the colon of that arm's label ends in the file.
fn label_of(root: &SyntaxNode, base: u32, name: Span) -> Option<(SyntaxNode, SyntaxNode, u32)> {
    let place = Span::new(name.start.checked_sub(base)?, name.end.checked_sub(base)?);
    let returned = returned_at(root, place)?;
    let next = returned.parent()?.next_sibling()?;
    let colon = next.children_with_tokens().nth(colon_of(&next)?)?;
    let end = base + u32::from(colon.text_range().end());
    Some((returned, next, end))
}

/// The position of the colon of the label `arm`.
fn colon_of(arm: &SyntaxNode) -> Option<usize> {
    arm.children_with_tokens()
        .position(|child| child.kind() == K::Colon)
}

/// `node` with the `return`s of `ended`, which are in it and in order. None is in
/// a label that the name of another begins anew.
fn rebuilt(node: &SyntaxNode, ended: &[Ended]) -> GreenNode {
    GreenNode::new(node.green().kind(), children_from(node, 0, ended))
}

/// The children of `node` from position `first`, with the `return`s of
/// `ended`. One walk makes all of them, so that their number does not multiply
/// the work.
fn children_from(
    node: &SyntaxNode,
    first: usize,
    ended: &[Ended],
) -> Vec<NodeOrToken<GreenNode, GreenToken>> {
    let mut rest = ended;
    let mut children = Vec::new();
    // The `return` whose name has begun the next label: the label kept holds
    // all up to that label's colon.
    let mut begun: Option<&Ended> = None;
    for child in node.children_with_tokens().skip(first) {
        let end = child.text_range().end();
        let count = rest.partition_point(|ended| ended.returned.text_range().start() < end);
        let (inside, later) = rest.split_at(count);
        rest = later;
        let child = match child {
            NodeOrToken::Node(child) => child,
            NodeOrToken::Token(token) => {
                if begun.is_none() {
                    children.push(token.green().to_owned().into());
                }
                continue;
            }
        };
        if let [ended] = inside
            && ended.returned == child
        {
            // `return` alone stays in its arm.
            let keyword = child.first_token().expect("`return` has its keyword");
            let keyword = keyword.green().to_owned().into();
            children.push(GreenNode::new(child.green().kind(), [keyword]).into());
            continue;
        }
        if let Some(before) = begun.take() {
            debug_assert_eq!(before.next, child);
            let label = &before.label;
            let mut arm: Vec<_> = label.children().map(|part| part.to_owned()).collect();
            let colon = colon_of(&child).expect("a label has its colon");
            arm.extend(children_from(&child, colon + 1, inside));
            children.push(GreenNode::new(label.kind(), arm).into());
        } else if inside.is_empty() {
            children.push(child.green().to_owned().into());
        } else {
            children.push(rebuilt(&child, inside).into());
        }
        if let Some(last) = inside.last()
            && last.returned.parent().as_ref() == Some(&child)
        {
            // The space between `return` and the name stands between the arms.
            let parts = last.returned.children_with_tokens().skip(1);
            let space = parts.map_while(|part| part.into_token());
            children.extend(space.map(|token| token.green().to_owned().into()));
            begun = Some(last);
        }
    }
    children
}
