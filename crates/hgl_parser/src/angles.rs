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

/// A probe's significant token range and whether its context admits
/// another expression after a comma (GEN-14).
/// The last flag distinguishes a shorter call from a comparison
/// starting at the same name.
pub(crate) type RangeKey = (usize, usize, bool, bool);

/// Successful probes before event replay.
pub(crate) type Trials = HashMap<RangeKey, Trial>;

/// A comma can belong to this reading or to another undecided run
/// exposed only under this reading (GEN-14, EXPR-9).
pub(crate) struct Trial {
    /// GEN-14c: the name and end of the nested call deciding the closer.
    pub(crate) nested_call: Option<(usize, usize)>,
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

/// Comparison fragments indexed by the run's byte range and comma
/// context. The same bytes may occur in two different trials. The second
/// readings of a `return` before a label are kept here too (CTRL-6).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Comparisons(
    pub(crate) HashMap<(Span, bool), (GreenNode, bool)>,
    // GEN-14c: nested call span to enclosing call span and shorter reading.
    pub(crate) HashMap<Span, (Span, GreenNode)>,
    // CTRL-6: the name a `return` takes to the label it begins without it.
    pub(crate) HashMap<Span, GreenNode>,
);

/// GEN-14: two expressions with the same byte range. The original
/// undecided name may be several operators below the fork.
pub struct Fork {
    /// The smallest enclosing expression in the lossless tree.
    pub constructor: SyntaxNode,
    /// The corresponding expression with the name read as a value, at the
    /// same bytes. A block of several statements around it holds that one
    /// statement alone, after a node that stands for the text before it, and
    /// so does the root: a kept fork keeps no copy of their lists.
    pub comparison: SyntaxNode,
}

impl Comparisons {
    pub(crate) fn build(
        input: &Input<'_>,
        file: FileId,
        limits: Limits,
        trials: Trials,
        labels: crate::return_labels::Labels,
        tree: &GreenNode,
    ) -> Self {
        let mut readings = Self::default();
        let span = |start, end: usize| Span::new(input.span(start).start, input.span(end - 1).end);
        for ((start, end, comma_list, _), trial) in trials {
            let fragment = event::replay(
                input,
                &trial.events,
                limits.tree_depth,
                Some(start),
                file,
                &mut Vec::new(),
            );
            let outer = span(start, end);
            if let Some((name, after)) = trial.nested_call {
                readings.1.insert(span(name, after), (outer, fragment));
            } else {
                readings
                    .0
                    .insert((outer, comma_list), (fragment, trial.may_split()));
            }
        }
        if labels.is_empty() {
            return readings;
        }
        let root = SyntaxNode::new_root(tree.clone());
        for (name, events) in labels {
            let mut reports = Vec::new();
            let fragment = event::replay(
                input,
                &events,
                limits.tree_depth,
                Some(name),
                file,
                &mut reports,
            );
            // CTRL-6: a label deeper than a tree may be is no other reading.
            let name = input.span(name);
            if reports.is_empty()
                && crate::return_labels::fits(&root, name, &fragment, limits.tree_depth)
            {
                readings.2.insert(name, fragment);
            }
        }
        readings
    }

    /// GEN-14c: whether resolving this call's name can change the closer
    /// of the generic argument list around it.
    pub fn decides_closer(&self, run: &SyntaxNode) -> bool {
        // EXPR-16, GEN-3: restrict_runs settles the enclosing call in
        // additive positions, leaving the inner call intact.
        run.kind() == K::TypedConstructor
            && self.1.get(&run.span()).is_some_and(|(outer, _)| {
                run.ancestors()
                    .any(|node| node.kind() == K::UndecidedConstructor && node.span() == *outer)
            })
    }

    fn trial(&self, run: &SyntaxNode) -> Option<&(GreenNode, bool)> {
        let span = run.span();
        match (self.0.get(&(span, false)), self.0.get(&(span, true))) {
            (Some(single), Some(list)) => Some(if in_comma_list(run) { list } else { single }),
            (single, list) => single.or(list),
        }
    }

    /// GEN-14: the whole entry a comma can reach in a call or aggregate
    /// without changing the enclosing form. A nested trial can expose it.
    pub fn splitting_entry(&self, run: &SyntaxNode) -> Option<SyntaxNode> {
        if self.decides_closer(run) || !self.trial(run)?.1 {
            return None;
        }
        let slot = comma_operand(run);
        let parent = slot.parent()?;
        match parent.kind() {
            K::Arg | K::PackSpreadArg => Some(parent),
            K::TupleExpr | K::SequenceExpr | K::SetExpr => Some(slot),
            _ => None,
        }
    }

    /// GEN-14: return only the written entry and the list fragment that
    /// replaces it, including its own commas. The fragment can still be
    /// one entry when a nested trial is what exposes the comma.
    /// `None` where an operator stands around a bare lambda, `[!fn(x) => ...]`,
    /// which FN-10 refuses: only an argument has a label or spread to keep.
    pub fn entry_fork(&self, run: &SyntaxNode) -> Option<(SyntaxNode, SyntaxNode)> {
        let entry = self.splitting_entry(run)?;
        let (slot, fragment, _) = self.join(run)?;
        let list = entry.parent()?;
        let local = if slot == entry {
            GreenNode::new(
                list.green().kind(),
                fragment.children().map(|child| child.to_owned()),
            )
        } else if matches!(entry.kind(), K::Arg | K::PackSpreadArg)
            && slot.parent().as_ref() == Some(&entry)
        {
            argument_entries(&entry, &slot, fragment)
        } else {
            return None;
        };
        let comparison = positioned(local, entry.span().start);
        debug_assert_eq!(comparison.span(), entry.span());
        Some((entry, comparison))
    }

    /// Complete the operators and arrows before deciding whether to
    /// materialize the surrounding expression or just the local entries.
    fn join(&self, run: &SyntaxNode) -> Option<(SyntaxNode, GreenNode, bool)> {
        let (mut slot, mut fragment, mut may_split) = if self.decides_closer(run) {
            let (outer, fragment) = self.1.get(&run.span())?;
            let slot = run.ancestors().find(|node| node.span() == *outer)?;
            (slot, fragment.clone(), false)
        } else {
            if run.kind() != K::UndecidedConstructor {
                return None;
            }
            let (fragment, split) = self.trial(run)?;
            (run.clone(), fragment.clone(), *split)
        };
        if in_slice_part(run) {
            if is_split(&fragment) {
                return None;
            }
            // EXPR-35: no nested run may split a second `::` here.
            may_split = false;
        }
        while let Some(parent) = slot.parent() {
            let left = parent.kind() != K::UnaryExpr && parent.first_child()? == slot;
            let tier = match parent.kind() {
                K::BinaryExpr | K::IsExpr => precedence(&parent)?,
                K::UnaryExpr => u8::MAX,
                K::CallExpr | K::MemberExpr | K::IndexExpr | K::SliceExpr if left => u8::MAX,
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
        Some((slot, fragment, may_split))
    }

    /// Finish the retained trial for an undecided node. No token is
    /// parsed again. Rowan shares the unchanged children of each fork.
    pub fn fork(&self, run: &SyntaxNode) -> Option<Fork> {
        let (mut slot, fragment, may_split) = self.join(run)?;
        let split = is_split(&fragment);
        let in_slice = in_slice_part(run);
        let alternate = if split {
            let (outer, replacement) = split_list(&slot, fragment)?;
            slot = outer;
            replacement
        } else {
            fragment.children().next()?.into_node()?.to_owned()
        };
        // GEN-14, EXPR-35: a nested trial can still expose a comma or a
        // slice `::` after this choice. Carry both roots to its enclosing
        // list or index so the builder visits the nested selection under
        // the comparison arm.
        let levels = if may_split && !split {
            match slot.parent()?.kind() {
                K::Arg | K::PackSpreadArg => 3,
                K::ExprStmt => 2,
                K::TupleExpr | K::ParenExpr | K::SequenceExpr | K::SetExpr | K::IndexExpr => 1,
                _ => return None,
            }
        } else {
            0
        };
        let mut comparison = placed(&slot, alternate, levels)?;
        // GEN-14, EXPR-35: once a `SliceExpr` stands at this bracket level,
        // upgrade any directly splitting run at the same delimiter level to
        // `TypedConstructor` so a second `::` cannot split while legal
        // non-splitting comparisons remain available.
        if in_slice || comparison.kind() == K::SliceExpr {
            let at_slice_root = comparison.kind() == K::SliceExpr;
            if let Some(restricted) = self.restrict_slice_splits(&comparison, at_slice_root) {
                comparison = placed(&comparison, restricted, levels)?;
            }
        }
        for _ in 0..levels {
            slot = slot.parent()?;
            comparison = comparison.parent()?;
        }
        debug_assert_eq!(slot.span(), comparison.span());
        Some(Fork {
            constructor: slot,
            comparison,
        })
    }

    /// True when `run`'s non-list comparison trial splits into multiple
    /// expressions (for example `a<b::c>(d)` into `a<b` and `c>(d)`).
    fn trial_splits(&self, run: &SyntaxNode) -> bool {
        self.0
            .get(&(run.span(), false))
            .is_some_and(|(fragment, _)| is_split(fragment))
    }

    /// EXPR-35, GEN-14: upgrade directly splitting `UndecidedConstructor`s
    /// at the current slice bracket level to `TypedConstructor`, leaving
    /// inner delimiters and non-splitting runs untouched.
    fn restrict_slice_splits(&self, node: &SyntaxNode, at_slice_root: bool) -> Option<GreenNode> {
        let first_child = node.first_child();
        let mut changed = false;
        let mut children = Vec::new();
        for element in node.children_with_tokens() {
            match element {
                NodeOrToken::Token(token) => children.push(token.green().to_owned().into()),
                NodeOrToken::Node(child) => {
                    let is_first = first_child.as_ref() == Some(&child);
                    let stay_in_level = match node.kind() {
                        K::SliceExpr if at_slice_root => !is_first,
                        K::BinaryExpr | K::UnaryExpr | K::ArrowBody => true,
                        K::FnExpr => child.kind() == K::ArrowBody,
                        K::IsExpr | K::CallExpr | K::IndexExpr | K::SliceExpr | K::MemberExpr => {
                            is_first
                        }
                        _ => false,
                    };
                    let next = if !stay_in_level {
                        None
                    } else if child.kind() == K::UndecidedConstructor {
                        self.trial_splits(&child).then(|| {
                            GreenNode::new(
                                rowan::SyntaxKind(K::TypedConstructor.to_raw()),
                                child.green().children().map(|item| item.to_owned()),
                            )
                        })
                    } else {
                        self.restrict_slice_splits(&child, false)
                    };
                    if let Some(replacement) = next {
                        changed = true;
                        children.push(replacement.into());
                    } else {
                        children.push(child.green().to_owned().into());
                    }
                }
            }
        }
        changed.then(|| GreenNode::new(node.green().kind(), children))
    }
}

/// True when a comparison fragment holds more than one top-level expression.
fn is_split(fragment: &GreenNode) -> bool {
    fragment
        .children()
        .filter(|child| child.as_node().is_some())
        .count()
        > 1
}

/// EXPR-35: true when `run` stands directly in the begin, end, or step of
/// an enclosing `SliceExpr` at its own delimiter level.
fn in_slice_part(run: &SyntaxNode) -> bool {
    let mut slot = run.clone();
    while let Some(parent) = slot.parent() {
        match parent.kind() {
            K::BinaryExpr | K::UnaryExpr | K::ArrowBody => {}
            K::FnExpr if slot.kind() == K::ArrowBody => {}
            K::IsExpr | K::CallExpr | K::IndexExpr | K::MemberExpr
                if parent.first_child().as_ref() == Some(&slot) => {}
            K::SliceExpr => {
                if parent.first_child().as_ref() != Some(&slot) {
                    return true;
                }
            }
            _ => return false,
        }
        slot = parent;
    }
    false
}

/// FN-10: operators and arrow bodies inherit their delimiter. A suffix
/// continues its base, but its own arguments have a different delimiter.
fn comma_operand(run: &SyntaxNode) -> SyntaxNode {
    let mut slot = run.clone();
    while let Some(parent) = slot.parent() {
        match parent.kind() {
            K::BinaryExpr | K::IsExpr | K::UnaryExpr | K::ArrowBody | K::FnExpr => {}
            K::CallExpr | K::IndexExpr | K::SliceExpr | K::MemberExpr => {
                if parent.first_child().as_ref() != Some(&slot) {
                    break;
                }
            }
            _ => break,
        }
        slot = parent;
    }
    slot
}

/// Only needed when two probes retained different contexts for the same run.
fn in_comma_list(run: &SyntaxNode) -> bool {
    let Some(parent) = comma_operand(run).parent() else {
        return false;
    };
    match parent.kind() {
        K::Arg | K::PackSpreadArg => parent
            .parent()
            .and_then(|list| list.parent())
            .is_some_and(|call| call.kind() != K::DeltaConstructor),
        K::TupleExpr | K::ParenExpr | K::SequenceExpr | K::SetExpr | K::SequencePair => true,
        // EXPR-9, CTRL-10: a single tail can also read as a set.
        K::ExprStmt => parent
            .parent()
            .is_some_and(|block| block.kind() == K::Block && block.children().count() == 1),
        _ => false,
    }
}

/// Rowan derives byte offsets from preceding siblings. Only the last
/// child of this detached root belongs to the comparison.
fn positioned(fragment: GreenNode, start: u32) -> SyntaxNode {
    let children = [blank(start).into(), fragment.into()];
    let root = GreenNode::new(rowan::SyntaxKind(K::Fragment.to_raw()), children);
    SyntaxNode::new_root(root).last_child().unwrap()
}

/// `replacement` in the place of `node`, at the same byte position and under
/// the same kinds of ancestors, including when the expression is inside a
/// runnable comment (SDOC-9).
///
/// A tree keeps every child of every ancestor alive, so a block of `n`
/// statements would be copied for each of its forks. A block that holds more
/// than one node, and the root, keep the way to `node` alone. The nearest
/// `whole` ancestors keep all their children.
fn placed(node: &SyntaxNode, replacement: GreenNode, whole: usize) -> Option<SyntaxNode> {
    node.parent()?;
    let mut green = replacement;
    // Where each node on the way stands among its parent's children.
    let mut path = Vec::new();
    let mut slot = node.clone();
    let mut above = 0;
    while let Some(parent) = slot.parent() {
        above += 1;
        let list = parent.kind() == K::Block || parent.parent().is_none();
        // One statement alone can be the entries of a set (CTRL-10), so a
        // block of one keeps its form.
        if above > whole && list && parent.children().nth(1).is_some() {
            let before = slot.span().start - parent.span().start;
            path.push(1);
            green = GreenNode::new(parent.green().kind(), [blank(before).into(), green.into()]);
        } else {
            path.push(slot.index());
            green = parent.green().replace_child(slot.index(), green.into());
        }
        slot = parent;
    }
    let mut found = SyntaxNode::new_root(green);
    for index in path.into_iter().rev() {
        found = found.children_with_tokens().nth(index)?.into_node()?;
    }
    Some(found)
}

/// A node over `length` bytes of blank text. Its parts double in length and
/// share their halves, so it takes a few nodes however long it is.
fn blank(length: u32) -> GreenNode {
    use std::sync::LazyLock;

    static PADDING: LazyLock<Vec<GreenNode>> = LazyLock::new(|| {
        let kind = rowan::SyntaxKind(K::Error.to_raw());
        let space = rowan::GreenToken::new(rowan::SyntaxKind(K::Whitespace.to_raw()), " ");
        let mut sizes = vec![GreenNode::new(kind, [space.into()])];
        for bit in 1..u32::BITS as usize {
            let half = &sizes[bit - 1];
            let pair = [half.clone().into(), half.clone().into()];
            sizes.push(GreenNode::new(kind, pair));
        }
        sizes
    });
    let mut children = Vec::new();
    let mut remaining = length;
    while remaining != 0 {
        children.push(PADDING[remaining.trailing_zeros() as usize].clone().into());
        remaining &= remaining - 1;
    }
    GreenNode::new(rowan::SyntaxKind(K::Error.to_raw()), children)
}

#[test]
fn blank_text_has_its_length() {
    for length in [0, 1, 2, 3, 300, 65_537] {
        let node = SyntaxNode::new_root(blank(length));
        assert_eq!(node.span(), Span::new(0, length));
        assert!(node.children().count() <= 32);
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
    if !matches!(node.kind(), K::BinaryExpr | K::IsExpr) {
        return None;
    }
    node.children_with_tokens()
        .filter_map(|element| element.into_token())
        .find_map(|token| {
            // EXPR-21: the contextual operator has the tier of `<`.
            if token.kind() == K::Ident && token.text() == "in" {
                binary_tier(K::Lt)
            } else {
                binary_tier(token.kind())
            }
        })
}

/// EXPR-2: only the first comparison inherits a label or spread.
fn argument_entries(parent: &SyntaxNode, slot: &SyntaxNode, fragment: GreenNode) -> GreenNode {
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
    GreenNode::new(rowan::SyntaxKind(K::ArgList.to_raw()), entries)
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
        let entries = argument_entries(&parent, slot, fragment);
        let args = list.green().splice_children(
            parent.index()..=parent.index(),
            entries.children().map(|child| child.to_owned()),
        );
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
        K::IndexExpr => {
            replacement = GreenNode::new(
                rowan::SyntaxKind(K::SliceExpr.to_raw()),
                replacement.children().map(|child| child.to_owned()),
            )
        }
        K::TupleExpr | K::SequenceExpr | K::SetExpr => {}
        _ => return None,
    }
    Some((parent, replacement))
}

/// What `text` parses to as statements, its first matching run and
/// what the lexer and the parser reported.
#[cfg(test)]
fn first_run(
    text: &str,
    matches: impl Fn(&Comparisons, &SyntaxNode) -> bool,
) -> (crate::Parse, SyntaxNode, hgl_diagnostics::Diagnostics) {
    let mut sources = hgl_source::SourceMap::new();
    let file = sources.add("angles.hgl", text).unwrap();
    let mut diagnostics = hgl_diagnostics::Diagnostics::new();
    let tokens = hgl_lexer::lex(&sources, file, &mut diagnostics);
    let parsed = crate::parse(
        &sources,
        file,
        &tokens,
        crate::Entry::Statements,
        Limits::default(),
        &mut diagnostics,
    );
    let run = parsed
        .syntax()
        .descendants()
        .find(|node| matches(&parsed.comparisons, node))
        .unwrap();
    (parsed, run, diagnostics)
}

/// GEN-14c, LEX-27: the two calls occupy the same bytes as the
/// comparison. Its left operand stops before the second greater-than.
#[test]
fn the_inner_name_can_leave_the_second_closer_for_a_comparison() {
    let (parsed, run, diagnostics) =
        first_run("let x = f<n<3>() >(y)\n", Comparisons::decides_closer);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert_eq!(run.to_string(), "n<3>()");
    let fork = parsed.comparisons.fork(&run).unwrap();
    assert_eq!(fork.constructor.to_string(), "f<n<3>() >(y)");
    assert_eq!(fork.comparison.kind(), K::BinaryExpr);
    assert_eq!(
        fork.comparison.first_child().unwrap().to_string(),
        "f<n<3>()"
    );
}

/// GEN-14, CTRL-10, EXPR-9: the brace probe reads a list before
/// the second statement establishes that the braces hold a block.
#[test]
fn list_probe_and_block_keep_distinct_comparison_trials() {
    let (parsed, run, diagnostics) = first_run("let x = { a<b<c,d>(e)>(f)\ntrue }\n", |_, node| {
        node.kind() == K::UndecidedConstructor
    });
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let trials = &parsed.comparisons;
    assert!(trials.0[&(run.span(), true)].1);
    assert!(!trials.0[&(run.span(), false)].1);
    let fork = trials.fork(&run).unwrap();
    assert_eq!(fork.constructor, run);
    assert!(
        fork.comparison
            .descendants()
            .any(|n| n.kind() == K::TypedConstructor)
    );
}

/// FN-10: an operator around a bare lambda is refused, and is no argument
/// that the split entries can be wrapped in, under one operator or several.
#[test]
fn an_operator_around_a_lambda_is_no_argument() {
    let entry = |text: &str| {
        let (parsed, run, diagnostics) =
            first_run(text, |_, node| node.kind() == K::UndecidedConstructor);
        let fork = parsed.comparisons.entry_fork(&run);
        (diagnostics.is_empty(), fork.map(|(_, list)| list.kind()))
    };
    for operand in ["!", "!!", "1 + "] {
        let text = format!("let x = [{operand}fn(x: i64) => a<b, c>(d)]\n");
        assert_eq!(entry(&text), (false, None), "{text}");
    }
    let bare = "let x = [fn(x: i64) => a<b, c>(d)]\n";
    assert_eq!(entry(bare), (true, Some(K::SequenceExpr)));
    let argument = "f(fn(x: i64) => a<b, c>(d))\n";
    assert_eq!(entry(argument), (true, Some(K::ArgList)));
}
