//! Lower the two parser roots of a GEN-14 fork. A common subtree at
//! the same written occurrence keeps its origin and use, including a
//! nested selection. Only changed nodes need additional origins.

use std::collections::{HashMap, HashSet};

use hgl_parser::{Comparisons, Fork, HasSpan, SyntaxKind, SyntaxNode};
use hgl_source::Span;

use super::{Lower, Origin, OriginId, TokenRole, TokenSite, form_of, tokens};
use crate::body::owner::ComparisonOrder;
use crate::body::terms::{Arm, Head, Input, Match, Primitive, StaticChoice, Term, TermId, Use};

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

/// GEN-14: a whole entry replaced by several comparison entries.
struct Split {
    run: SyntaxNode,
    entries: Vec<SyntaxNode>,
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
    // Entry choices share the outermost list's allowance.
    in_list: bool,
    splits: HashMap<SyntaxNode, Split>,
    // Enclosing alternatives can share the same written entry.
    chosen: HashMap<OriginId, Input>,
    overlapping: HashSet<Span>,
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
            in_list: false,
            splits: HashMap::new(),
            chosen: HashMap::new(),
            overlapping: HashSet::new(),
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
            if let Some((entry, split)) = self.split(node, &fork) {
                self.splits.insert(entry, split);
                return;
            }
            self.forks
                .entry(fork.constructor)
                .or_default()
                .push((node.clone(), fork.comparison));
        }
    }

    /// Split only when both readings keep the same enclosing form.
    /// A group becoming a tuple needs both complete roots.
    fn split(&mut self, run: &SyntaxNode, fork: &Fork) -> Option<(SyntaxNode, Split)> {
        if fork.constructor.kind() != fork.comparison.kind()
            || self.overlapping.contains(&run.span())
        {
            return None;
        }
        let list = comma_list(&fork.constructor)?;
        let entry = run
            .ancestors()
            .find(|node| node.parent().as_ref() == Some(&list))?;
        // The parser splices at the same child index, including trivia.
        let compared = comma_list(&fork.comparison)?;
        let end = entry.span().end;
        let entries: Vec<_> = compared
            .children_with_tokens()
            .skip(entry.index())
            .filter_map(|element| element.into_node())
            .take_while(|node| node.span().end <= end)
            .collect();
        // A second run reaching this list in either arm shares the
        // entry. Keep both choices on the enclosing expression.
        let other = [(&entry, &fork.constructor)]
            .into_iter()
            .chain(entries.iter().map(|entry| (entry, &fork.comparison)))
            .find_map(|(entry, slot)| {
                entry.descendants().find(|node| {
                    node.kind() == SyntaxKind::UndecidedConstructor
                        && node != run
                        && opens_onto(node, entry)
                        && self
                            .trials
                            .fork(node)
                            .is_some_and(|other| other.constructor == *slot)
                })
            });
        if let Some(other) = other {
            self.overlapping.extend([run.span(), other.span()]);
            return None;
        }
        if entries.len() < 2 || entries.last()?.span().end != end {
            return None;
        }
        let run = run.clone();
        Some((entry, Split { run, entries }))
    }
}

fn comma_list(slot: &SyntaxNode) -> Option<SyntaxNode> {
    match slot.kind() {
        SyntaxKind::TupleExpr | SyntaxKind::SequenceExpr | SyntaxKind::SetExpr => {
            Some(slot.clone())
        }
        _ => slot
            .children()
            .find(|child| child.kind() == SyntaxKind::ArgList),
    }
}

/// Operators, suffixes and arrow bodies let a comma reach this list.
/// A run inside a call's own arguments belongs to another list.
fn opens_onto(run: &SyntaxNode, entry: &SyntaxNode) -> bool {
    use SyntaxKind as K;
    let mut slot = run.clone();
    while slot != *entry {
        let Some(parent) = slot.parent() else {
            return false;
        };
        let open = match parent.kind() {
            K::BinaryExpr
            | K::IsExpr
            | K::UnaryExpr
            | K::ArrowBody
            | K::FnExpr
            | K::Arg
            | K::PackSpreadArg => true,
            K::CallExpr | K::IndexExpr | K::SliceExpr | K::MemberExpr => {
                parent.first_child().as_ref() == Some(&slot)
            }
            _ => false,
        };
        if !open {
            return false;
        }
        slot = parent;
    }
    true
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
        let outermost = self.angles.pending.is_empty() && !self.angles.in_list;
        if outermost {
            let written = self.body.origin(at).written_node_count as usize;
            self.angles.remaining = Some(Allowance::new(written));
        }
        let others = std::slice::from_ref(&other);
        let Some(shared) = self.reserve_alternate(node, others) else {
            return self.dispatch(node);
        };
        let term = self.reserve(at);
        self.angles.pending.push(run.span());
        let constructor = self.lower(node);
        let guard = self.angles.guards[&run.span()];
        let lambdas = self.lambdas_around(&run, node);
        let scope = self.body.origin(at).enclosing_scope;
        let order = self.alternate(node, others, scope, shared);
        let comparison = self.lower(&other);
        self.angles.pending.pop();
        if outermost && self.angles.remaining.is_none() {
            self.body.limited_choices.push(term);
        }
        self.body.comparisons.push((term, order));
        self.choose(term, &run, (guard, lambdas), constructor, comparison);
        Use { term, at }
    }

    /// FN-10: a comma can end an arrow before the guard in one arm.
    fn lambdas_around(&self, run: &SyntaxNode, slot: &SyntaxNode) -> Box<[TermId]> {
        run.ancestors()
            .take_while(|parent| parent != slot)
            .filter(|parent| parent.kind() == SyntaxKind::FnExpr)
            .filter_map(|parent| self.uses[self.origin(&parent).index()].map(|used| used.term))
            .collect()
    }

    fn choose(
        &mut self,
        term: TermId,
        run: &SyntaxNode,
        (guard, lambdas): (Use, Box<[TermId]>),
        constructor: Use,
        comparison: Use,
    ) {
        let at = self.origin(run);
        self.set(
            term,
            Term::Select {
                subject: None,
                arms: vec![
                    Arm {
                        test: Match::Static(StaticChoice::Constructor { guard, lambdas }),
                        body: constructor,
                        at,
                    },
                    Arm {
                        test: Match::Static(StaticChoice::Comparison),
                        body: comparison,
                        at: comparison.at,
                    },
                ],
            },
        );
    }

    /// GEN-14: independent entries draw on the same allowance, even
    /// when no choice stands on the list itself.
    pub(super) fn entries(
        &mut self,
        term: TermId,
        entries: &[SyntaxNode],
        read: fn(&mut Self, &SyntaxNode) -> Input,
    ) -> Vec<Input> {
        let outermost = self.angles.pending.is_empty()
            && !self.angles.in_list
            && entries
                .iter()
                .any(|entry| self.angles.splits.contains_key(entry));
        if outermost {
            let written = self
                .body
                .origin(self.body.term_site(term))
                .written_node_count;
            self.angles.remaining = Some(Allowance::new(written as usize));
            self.angles.in_list = true;
        }
        let inputs = entries
            .iter()
            .map(|entry| self.entry(entry, read))
            .collect();
        if outermost {
            self.angles.in_list = false;
            if self.angles.remaining.is_none() {
                self.body.limited_choices.push(term);
            }
        }
        inputs
    }

    fn entry(&mut self, entry: &SyntaxNode, read: fn(&mut Self, &SyntaxNode) -> Input) -> Input {
        let Some(Split { run, entries }) = self.angles.splits.remove(entry) else {
            return read(self, entry);
        };
        let at = self.origin(entry);
        if let Some(made) = self.angles.chosen.get(&at) {
            return made.clone();
        }
        let Some(shared) = self.reserve_alternate(entry, &entries) else {
            return read(self, entry);
        };
        let term = self.reserve(at);
        self.angles.pending.push(run.span());
        let constructor = read(self, entry);
        let guard = self.angles.guards[&run.span()];
        let list = entry.parent().expect("an entry of a list");
        let lambdas = self.lambdas_around(&run, &list);
        let scope = self.body.origin(self.origin(&list)).enclosing_scope;
        let mut order = self.alternate(entry, &entries, scope, shared);
        let compared = entries[0].parent().expect("an entry of a list");
        let within = entry.span();
        order.separators = tokens(&compared)
            .filter(|token| token.span().start >= within.start && token.span().end <= within.end)
            .map(|token| {
                (
                    TokenRole::of(token.kind(), list.kind()),
                    TokenSite::of(&token),
                )
            })
            .collect();
        let inputs = entries.iter().map(|entry| read(self, entry)).collect();
        self.angles.pending.pop();
        let first = self.origin(&entries[0]);
        let several = self.reserve(first);
        self.set(
            several,
            Term::Apply {
                head: Head::Primitive(Primitive::Entries),
                inputs,
            },
        );
        self.body.comparisons.push((term, order));
        let comparison = Use {
            term: several,
            at: first,
        };
        self.choose(term, &run, (guard, lambdas), constructor.value, comparison);
        let made = Input {
            value: Use { term, at },
            ..constructor
        };
        self.angles.chosen.insert(at, made.clone());
        made
    }

    /// Index the comparison in its own preorder. Reuse a node only
    /// when its entire subtree agrees. Equal spans alone do not imply
    /// the same grouping or comma ownership (EXPR-1, EXPR-2).
    fn reserve_alternate(
        &mut self,
        slot: &SyntaxNode,
        others: &[SyntaxNode],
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
        let nodes = others.iter().flat_map(SyntaxNode::descendants);
        for (offset, node) in nodes.enumerate() {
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
        others: &[SyntaxNode],
        scope: Option<OriginId>,
        shared: Vec<Option<OriginId>>,
    ) -> ComparisonOrder {
        let mut order = ComparisonOrder::default();
        let first = self.body.origin(self.origin(slot)).source_order;
        let mut runs = Vec::new();
        // As in Builder::walk, measure subtrees on leave. Counting
        // descendants separately at each changed ancestor repeats work.
        let mut offset = 0;
        let mut shared = shared.into_iter();
        let mut starts: Vec<Option<(usize, u32)>> = Vec::new();
        for event in others.iter().flat_map(SyntaxNode::preorder) {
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
                let inherited = if starts.is_empty() {
                    scope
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
                    source_order: first + offset,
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
