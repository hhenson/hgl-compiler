//! Lower the two parser roots of a GEN-14 fork. A common subtree at
//! the same written occurrence keeps its origin and use, including a
//! nested selection. Only changed nodes need additional origins.

use std::collections::HashMap;

use hgl_parser::{Comparisons, HasSpan, SyntaxKind, SyntaxNode};
use hgl_source::Span;

use super::{Lower, Origin, OriginId, TokenRole, TokenSite, form_of, tokens};
use crate::body::owner::ComparisonOrder;
use crate::body::terms::{Arm, Match, StaticChoice, Term, TermId, Use};

/// GEN-14: retained origins and work have separate bounds. Nested
/// calls can visit a shared expression once per delimiter level. A
/// chain of overlapping choices cannot visit it once per combination.
struct Allowance {
    origins: usize,
    visits: usize,
}

impl Allowance {
    fn new(written: usize) -> Self {
        Self {
            origins: 10_000 + 16 * written,
            visits: 10_000 + hgl_parser::Limits::DEFAULT.nesting * written,
        }
    }
}

/// Scratch for one owner's forks. The guard belongs to the run even
/// when both arms occupy a surrounding operator or invocation.
pub(super) struct Angles<'a> {
    trials: &'a Comparisons,
    /// Outer choices already made on this path through a shared slot.
    pending: Vec<Span>,
    /// Remaining alternate nodes for the outermost fork. None means
    /// the whole expression must be rejected, whichever arm wins.
    remaining: Option<Allowance>,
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
        // distinct roots. Reserve the alternate before either child
        // recurses, charging shared subtrees by reference.
        if self.angles.pending.is_empty() {
            let written = self.body.origin(at).written_node_count as usize;
            self.angles.remaining = Some(Allowance::new(written));
        }
        let Some(shared) = self.reserve_alternate(node, &other) else {
            return self.dispatch(node);
        };
        let term = self.reserve(at);
        self.angles.pending.push(run.span());
        let constructor = self.lower(node);
        let guard = self.angles.guards[&run.span()];
        // FN-10: the same guard can be inside an arrow in one
        // reading and after its terminating comma in another.
        let lambdas = run
            .ancestors()
            .take_while(|parent| parent != node)
            .filter(|parent| parent.kind() == SyntaxKind::FnExpr)
            .filter_map(|parent| self.uses[self.origin(&parent).index()].map(|used| used.term))
            .collect();
        let order = self.alternate(node, &other, shared);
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
                        test: Match::Static(StaticChoice::Constructor { guard, lambdas }),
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
    fn reserve_alternate(
        &mut self,
        slot: &SyntaxNode,
        other: &SyntaxNode,
    ) -> Option<Vec<Option<OriginId>>> {
        let mut left = self.angles.remaining.take()?;
        // Charge the larger preorder. Each side takes a fixed number
        // of passes, including indexing and recording the alternate.
        let written = self.body.origin(self.origin(slot)).written_node_count as usize;
        left.visits = left.visits.checked_sub(written)?;
        let key = |node: &SyntaxNode| (node.kind(), node.span());
        let common: HashMap<_, _> = slot
            .descendants()
            .filter_map(|node| Some((key(&node), (self.index.get(&node).copied()?, node))))
            .collect();
        let mut shared = Vec::new();
        let mut end = 0;
        let mut next = None;
        for (offset, node) in other.descendants().enumerate() {
            if offset >= written {
                left.visits = left.visits.checked_sub(1)?;
            }
            let origin = common
                .get(&key(&node))
                // A matching parent already compared every child.
                .filter(|(_, original)| {
                    offset < end
                        || std::ptr::eq(original.green(), node.green())
                        || original.green() == node.green()
                })
                .map(|(id, _)| *id);
            // Charge each new node, each reference to an unchanged
            // subtree and each break in its stored preorder.
            if offset >= end || origin.is_none() || origin != next {
                left.origins = left.origins.checked_sub(1)?;
            }
            if offset >= end
                && let Some(id) = origin
            {
                end = offset + self.body.origin(id).written_node_count as usize;
            }
            next = origin.map(|id| OriginId(id.0 + 1));
            shared.push(origin);
        }
        self.angles.remaining = Some(left);
        Some(shared)
    }

    fn alternate(
        &mut self,
        slot: &SyntaxNode,
        other: &SyntaxNode,
        shared: Vec<Option<OriginId>>,
    ) -> ComparisonOrder {
        let mut order = ComparisonOrder::default();
        let base = self.body.origin(self.origin(slot)).clone();
        let mut runs = Vec::new();
        // As in Builder::walk, measure subtrees on leave. Counting
        // descendants separately at each changed ancestor repeats work.
        let mut offset = 0;
        let mut shared = shared.into_iter();
        let mut starts: Vec<Option<(usize, u32)>> = Vec::new();
        for event in other.preorder() {
            let rowan::WalkEvent::Enter(node) = event else {
                if let Some((at, start)) = starts.pop().unwrap() {
                    self.body.origins[at].written_node_count = offset - start;
                }
                continue;
            };
            let shared = shared.next().unwrap();
            if node.kind() == SyntaxKind::UndecidedConstructor {
                runs.push(node.clone());
            }
            let at = if let Some(id) = shared {
                id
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
                    written_node_count: 0,
                    source_order: base.source_order + offset,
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
            starts.push(shared.is_none().then_some((at.index(), offset)));
            offset += 1;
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

/// GEN-14: each of many independent choices keeps its other reading at its
/// own bytes, and no copy of the statements around it.
#[test]
fn independent_choices_keep_no_copy_of_their_block() {
    use std::fmt::Write;

    use crate::body::test_inputs;

    for calls in [32, 64] {
        let mut text = String::from(
            "module m\nconst fn id<const N: i64>(x: i64) -> i64 => x\n\
             const fn f(v0: i64) -> i64 {\n",
        );
        for call in 1..=calls {
            writeln!(text, "    let v{call} = id<1>(v{})", call - 1).unwrap();
        }
        writeln!(text, "    return v{calls}\n}}").unwrap();
        let mut sources = hgl_source::SourceMap::new();
        let file = test_inputs::parsed(&mut sources, "m.hgl", &text);
        let nodes: Vec<SyntaxNode> = file.root.descendants().collect();
        let angles = Angles::new(&nodes, &file.comparisons);
        let mut starts = Vec::new();
        // The entries of each list that a kept tree holds, by where the list
        // is in memory.
        let mut lists: HashMap<usize, usize> = HashMap::new();
        for (constructor, forks) in &angles.forks {
            for (_, comparison) in forks {
                let span = comparison.span();
                assert_eq!(constructor.span(), span);
                let written = &text[span.start as usize..span.end as usize];
                assert_eq!(comparison.text().to_string(), written);
                assert!(written.starts_with("id<1>("), "{written}");
                starts.push(span.start);
                for around in comparison.ancestors() {
                    if around.kind() == SyntaxKind::Block || around.parent().is_none() {
                        let entries = around
                            .children()
                            .filter(|entry| entry.kind() != SyntaxKind::Error)
                            .count();
                        lists.insert(std::ptr::from_ref(around.green()).addr(), entries);
                    }
                }
            }
        }
        starts.sort_unstable();
        starts.dedup();
        assert_eq!(starts.len(), calls, "a decision for each call");
        let entries: usize = lists.values().sum();
        assert!(entries <= 2 * calls, "{entries} entries for {calls} calls");

        let store = test_inputs::store(&text);
        let body = store.owners.last().unwrap();
        assert_eq!(body.comparisons.len(), calls);
        assert!(body.limited_choices.is_empty());
    }
}
