//! Lower the two parser roots of a GEN-14 fork. A common subtree at
//! the same written occurrence keeps its origin and use, including a
//! nested selection. Only changed nodes need additional origins.

use std::collections::HashMap;

use hgl_parser::{Comparisons, HasSpan, SyntaxKind, SyntaxNode};
use hgl_source::Span;

use super::{Lower, Origin, OriginId, TokenRole, TokenSite, form_of, tokens};
use crate::body::terms::{Arm, Match, StaticChoice, Term, TermId, Use};

/// Scratch for one owner's forks. The guard belongs to the run even
/// when both arms occupy a surrounding operator or invocation.
pub(super) struct Angles<'a> {
    trials: &'a Comparisons,
    /// Outer choices already made on this path through a shared slot.
    pending: Vec<Span>,
    /// Remaining alternate nodes for the outermost fork. None means
    /// the whole expression must be rejected, whichever arm wins.
    remaining: Option<usize>,
    forks: HashMap<SyntaxNode, Vec<(SyntaxNode, SyntaxNode)>>,
    pub(super) guards: HashMap<Span, Use>,
    pub(super) names: HashMap<Span, TermId>,
    pub(super) active: bool,
}

impl<'a> Angles<'a> {
    pub(super) fn new(nodes: &[SyntaxNode], trials: &'a Comparisons) -> Self {
        let mut angles = Self {
            trials,
            pending: Vec::new(),
            remaining: None,
            forks: HashMap::new(),
            guards: HashMap::new(),
            names: HashMap::new(),
            active: false,
        };
        for node in nodes.iter().rev() {
            angles.add(node);
        }
        angles
    }

    fn add(&mut self, node: &SyntaxNode) {
        if node.kind() == SyntaxKind::UndecidedConstructor
            && !self.pending.contains(&node.span())
            && let Some(fork) = self.trials.fork(node)
        {
            self.active = true;
            self.forks
                .entry(fork.constructor)
                .or_default()
                .push((node.clone(), fork.comparison));
        }
    }
}

impl Lower<'_> {
    /// GEN-14: fork at the enclosing slot the parser selected. More than
    /// one name can change the same call's arity.
    pub(super) fn reading(&mut self, node: &SyntaxNode) -> Use {
        let Some((run, other)) = self.angles.forks.get_mut(node).and_then(Vec::pop) else {
            return self.dispatch(node);
        };
        let at = self.origin(node);
        // GEN-14: overlapping choices can have exponentially many
        // distinct roots. Charge each alternate preorder before either
        // child recurses, even when some of its nodes will be shared.
        if self.angles.pending.is_empty() {
            let written = self.body.origin(at).written_node_count as usize;
            self.angles.remaining = Some(10_000 + 16 * written);
        }
        self.angles.remaining = self
            .angles
            .remaining
            .and_then(|left| left.checked_sub(other.descendants().take(left + 1).count()));
        if self.angles.remaining.is_none() {
            return self.dispatch(node);
        }
        let term = self.reserve(at);
        self.angles.pending.push(run.span());
        let constructor = self.lower(node);
        let guard = self.angles.guards[&run.span()];
        let order = self.alternate(node, &other);
        let comparison = self.lower(&other);
        self.angles.pending.pop();
        if self.angles.pending.is_empty() && self.angles.remaining.is_none() {
            self.body.limited_choices.push(term);
        }
        self.body.comparisons.push((term, order));
        self.set(
            term,
            Term::Select {
                subject: None,
                arms: vec![
                    Arm {
                        test: Match::Static(StaticChoice::Constructor(guard)),
                        body: constructor,
                        at: self.origin(&run),
                    },
                    Arm {
                        test: Match::Static(StaticChoice::Comparison),
                        body: comparison,
                        at: comparison.at,
                    },
                ],
            },
        );
        Use { term, at }
    }

    /// Index the comparison in its own preorder. Reuse a node only
    /// when its entire subtree agrees. Equal spans alone do not imply
    /// the same grouping or comma ownership (EXPR-1, EXPR-2).
    fn alternate(&mut self, slot: &SyntaxNode, other: &SyntaxNode) -> Vec<OriginId> {
        let key = |node: &SyntaxNode| (node.kind(), node.span());
        let common: HashMap<_, _> = slot
            .descendants()
            .filter_map(|node| Some((key(&node), (self.index.get(&node).copied()?, node))))
            .collect();
        let mut order = Vec::new();
        let base = self.body.origin(self.origin(slot)).clone();
        let mut runs = Vec::new();
        for node in other.descendants() {
            if node.kind() == SyntaxKind::UndecidedConstructor {
                runs.push(node.clone());
            }
            let at = if let Some((id, original)) = common.get(&key(&node))
                && original.green() == node.green()
            {
                *id
            } else {
                let id = OriginId(self.body.origins.len() as u32);
                let form = form_of(&node);
                // As in Builder::walk, the first scope wins. FN-10
                // can put a new arrow inside an unscoped default.
                let inherited = if node == *other {
                    base.enclosing_scope
                } else {
                    self.body
                        .origin(self.origin(&node.parent().unwrap()))
                        .enclosing_scope
                };
                let enclosing_scope = if inherited == Some(self.body.at) && form.is_scope() {
                    Some(id)
                } else {
                    inherited
                };
                self.body.origins.push(Origin {
                    form,
                    span: node.span(),
                    tokens: tokens(&node)
                        .map(|token| {
                            (
                                TokenRole::of(token.kind(), node.kind()),
                                TokenSite::of(&token),
                            )
                        })
                        .collect(),
                    written_node_count: node.descendants().count() as u32,
                    source_order: base.source_order + order.len() as u32,
                    wrapped: None,
                    has_configuration: false,
                    arguments: None,
                    application: None,
                    enclosing_scope,
                    written: true,
                });
                self.uses.resize(self.body.origins.len(), None);
                id
            };
            if node.kind() == SyntaxKind::ArgList
                && let Some(parent) = node.parent()
            {
                let application = self.origin(&parent);
                self.body.origins[application.index()].arguments = Some(at);
                self.body.origins[at.index()].application = Some(application);
            }
            self.index.insert(node, at);
            order.push(at);
        }
        if self.angles.remaining.is_some() {
            for run in runs.iter().rev() {
                self.angles.add(run);
            }
        }
        order
    }
}
