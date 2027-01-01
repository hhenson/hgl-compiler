//! What reaches a connection: a [`Flow`], and by child a [`Shape`].

use std::cmp::Ordering;
use std::collections::BTreeMap;

use hgl_diagnostics::Location;

use super::{CallId, Id, PASSES};
use crate::work::{Work, note_all};

/// Where a connection that a graph reads comes from, as [`Flow`] tells
/// one from another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    /// What an adaptor reads of an interface it serves: `keys`,
    /// `requests`, or what is sent on a channel (SVC-9, SVC-32).
    Input(Id),
    /// What a call of a service gives (SVC-22).
    Given(CallId),
    /// The outermost temporal child being composed, which is one node
    /// (SVC-39 item 6). What the child reads takes its place once that is
    /// known, so no finished flow holds it.
    Child,
}

/// What makes a temporal child, as a report names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Construct {
    /// A `return` in a branch: what follows the selection is a child too
    /// (CTRL-5, TIME-2).
    Return,
    /// An `if` over a connection.
    If,
    /// A `switch` over a connection.
    Switch,
    /// A `map` of a function.
    Map,
    /// A `reduce` with one.
    Reduce,
    /// A `capture` (ERR-7).
    Capture,
    /// A call of a `dispatch` that selects while the graph runs (GEN-39e).
    Dispatch,
    /// A function given to one that HGL has no graph of.
    Given,
}

/// A temporal child: what makes it, and where that is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Child {
    /// What makes it.
    pub construct: Construct,
    /// Where that is written.
    pub at: Location,
}

/// One order for the children that join the same two connections, so that a
/// report names the same one each time.
impl Ord for Child {
    fn cmp(&self, other: &Self) -> Ordering {
        let key = |child: &Child| (child.construct, child.at.file, child.at.span);
        key(self).cmp(&key(other))
    }
}

impl PartialOrd for Child {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Whether a path is there in each graph the body can build. A condition
/// that is an ordinary value chooses in wiring what is composed (CTRL-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Certainty {
    /// In some, as a value decides that is known only when the graph is
    /// built.
    Possible,
    /// In every one.
    Certain,
}

/// How two flows become one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Join {
    /// Both are composed, and either reaches.
    Both,
    /// One of the two is composed, and which is not known.
    Choice,
}

impl Join {
    fn certainty(self, a: Option<Certainty>, b: Option<Certainty>) -> Option<Certainty> {
        match self {
            Join::Both => a.max(b),
            Join::Choice if a == b => a,
            Join::Choice => Some(Certainty::Possible),
        }
    }

    /// Joins two maps by key. What one of them has not joins as `None`.
    pub(super) fn maps<K: Ord + Copy, V>(
        self,
        a: BTreeMap<K, V>,
        mut b: BTreeMap<K, V>,
        join: impl Fn(Option<V>, Option<V>) -> Option<V>,
    ) -> BTreeMap<K, V> {
        let mut joined = BTreeMap::new();
        for (key, value) in a {
            let other = b.remove(&key);
            joined.extend(join(Some(value), other).map(|value| (key, value)));
        }
        for (key, value) in b {
            joined.extend(join(None, Some(value)).map(|value| (key, value)));
        }
        joined
    }

    pub(super) fn certainties<K: Ord + Copy>(
        self,
        a: BTreeMap<K, Certainty>,
        b: BTreeMap<K, Certainty>,
    ) -> BTreeMap<K, Certainty> {
        self.maps(a, b, |a, b| self.certainty(a, b))
    }

    pub(super) fn flows<K: Ord + Copy>(
        self,
        a: BTreeMap<K, Flow>,
        b: BTreeMap<K, Flow>,
    ) -> BTreeMap<K, Flow> {
        self.maps(a, b, |a, b| {
            Some(self.flow(a.unwrap_or_default(), b.unwrap_or_default()))
        })
    }

    pub(super) fn flow(self, a: Flow, b: Flow) -> Flow {
        Flow(self.maps(a.0, b.0, |a, b| {
            Some(Reach {
                dependence: self.certainty(
                    a.map(|reach| reach.dependence),
                    b.map(|reach| reach.dependence),
                )?,
                step: self.certainty(
                    a.and_then(|reach| reach.step),
                    b.and_then(|reach| reach.step),
                ),
                through: match (a, b) {
                    (Some(a), Some(b)) => a.through_with(b, self),
                    (a, b) => a.or(b)?.through,
                },
            })
        }))
    }

    /// Joins two shapes child by child, as deep as either has children.
    pub(super) fn shape(self, a: Shape, b: Shape) -> Shape {
        match (a, b) {
            (Shape::Leaf(a), Shape::Leaf(b)) => Shape::Leaf(self.flow(a, b)),
            (Shape::Parts(a), Shape::Parts(b)) if a.len() == b.len() => Shape::parts(
                a.into_iter()
                    .zip(b)
                    .map(|(a, b)| self.shape(a, b))
                    .collect(),
            ),
            // The types agree, so this meets no two parts of one value.
            (a @ Shape::Parts(_), b @ Shape::Parts(_)) => {
                Shape::Leaf(self.flow(a.whole(), b.whole()))
            }
            (Shape::Parts(parts), other) => {
                let other = other.part(0);
                Shape::parts(
                    parts
                        .into_iter()
                        .map(|part| self.shape(part, other.clone()))
                        .collect(),
                )
            }
            (other, Shape::Parts(parts)) => {
                let other = other.part(0);
                Shape::parts(
                    parts
                        .into_iter()
                        .map(|part| self.shape(other.clone(), part))
                        .collect(),
                )
            }
            (a, b) => Shape::each(self.shape(a.part(0), b.part(0))),
        }
    }
}

/// How one source reaches a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Reach {
    /// With a call of a service as a step, from its argument to its
    /// result (SVC-23 item 1).
    dependence: Certainty,
    /// A step for cycle detection (SVC-39 item 2). A service call adds
    /// none through it.
    step: Option<Certainty>,
    /// The child that makes the step, where no path of connections does
    /// without it (SVC-39 item 6).
    through: Option<Child>,
}

impl Reach {
    /// The child that makes the step where this and `other` become one by
    /// `join`. `None` is before any child, as a path that needs none is told
    /// before one that does.
    fn through_with(self, other: Reach, join: Join) -> Option<Child> {
        match (self.step, other.step) {
            (Some(_), None) => self.through,
            (None, Some(_)) => other.through,
            // Both are there, and the step is as certain as the surer one.
            (a, b) if join == Join::Both && a > b => self.through,
            (a, b) if join == Join::Both && a < b => other.through,
            _ => self.through.min(other.through),
        }
    }
}

/// The sources that reach a connection.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Flow(BTreeMap<Source, Reach>);

impl Flow {
    /// What reaches a connection that is `source`.
    pub(super) fn of(source: Source) -> Flow {
        Flow(BTreeMap::from([(
            source,
            Reach {
                dependence: Certainty::Certain,
                step: Some(Certainty::Certain),
                through: None,
            },
        )]))
    }

    /// What reaches all that `child` gives and sends, until what it reads is
    /// known ([`Flow::close`]).
    pub(super) fn inside(child: Child) -> Flow {
        let mut flow = Flow::of(Source::Child);
        flow.name_child(child);
        flow
    }

    /// Names the open child `child`, where it reaches this.
    pub(super) fn name_child(&mut self, child: Child) {
        if let Some(reach) = self.0.get_mut(&Source::Child) {
            reach.through = Some(child);
        }
    }

    /// Whether the connection depends on `source` (SVC-23 item 1): a call
    /// of a `subscribe`, `request` or mesh in the body is a step, from its
    /// argument to its result. `None` where no path leads from it.
    pub fn depends(&self, source: Source) -> Option<Certainty> {
        self.0.get(&source).map(|reach| reach.dependence)
    }

    /// Whether a path of connections in this graph alone leads from
    /// `source` (SVC-39 item 2). A service called on the way is none: what
    /// it is sent is in [`Summary::sends`](super::Summary::sends), and
    /// what it gives is a source.
    pub fn step(&self, source: Source) -> Option<Certainty> {
        self.0.get(&source).and_then(|reach| reach.step)
    }

    /// The temporal child that makes [`Flow::step`] of `source`, where no
    /// path does without it (SVC-39 item 6).
    pub fn through(&self, source: Source) -> Option<Child> {
        self.0.get(&source).and_then(|reach| reach.through)
    }

    /// The sources, in one order.
    pub fn sources(&self) -> impl Iterator<Item = Source> {
        self.0.keys().copied()
    }

    /// True where nothing reaches it.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Adds what `other` has, as [`Join::Both`] joins the two: both are
    /// composed.
    pub(super) fn add(&mut self, other: &Flow) {
        note_all(Work::AddedSource, other.0.len());
        for (&source, &reach) in &other.0 {
            let known = self.0.entry(source).or_insert(reach);
            known.through = known.through_with(reach, Join::Both);
            known.dependence = known.dependence.max(reach.dependence);
            known.step = known.step.max(reach.step);
        }
    }

    pub(super) fn with(mut self, other: &Flow) -> Flow {
        self.add(other);
        self
    }

    /// The flow where it is not known that it is composed.
    pub(super) fn possible(self) -> Flow {
        Join::Choice.flow(self, Flow::default())
    }

    /// A timing dependence without a step for cycle detection (SVC-23).
    pub(super) fn dependence_only(mut self) -> Flow {
        for reach in self.0.values_mut() {
            reach.step = None;
            reach.through = None;
        }
        self
    }

    pub(super) fn without_child(mut self) -> Flow {
        self.0.remove(&Source::Child);
        self
    }

    /// Puts what the child `reads` in the place of [`Source::Child`].
    pub(super) fn close(mut self, reads: &Flow) -> Flow {
        let Some(child) = self.0.remove(&Source::Child) else {
            return self;
        };
        let read = reads.clone().without_child().0.into_iter();
        let read = read.map(|(source, reach)| {
            let step = child.step.zip(reach.step).map(|(a, b)| a.min(b));
            let dependence = child.dependence.min(reach.dependence);
            let reach = Reach {
                dependence,
                step,
                through: step.and(child.through),
            };
            (source, reach)
        });
        let read = Flow(read.collect());
        self.with(&read)
    }
}

/// What reaches a connection, and each child of it that is selected by
/// structure (EXPR-7).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Shape {
    /// The same reaches the whole and every child.
    Leaf(Flow),
    /// The fields of a struct, or the elements of a tuple or a fixed list.
    Parts(Vec<Shape>),
    /// A fixed list whose elements are all this, their number apart.
    Each(Box<Shape>),
}

impl Default for Shape {
    fn default() -> Shape {
        Shape::Leaf(Flow::default())
    }
}

impl Shape {
    /// The shape of `parts`. One that a leaf says is that leaf, so that
    /// two equal shapes are written one way.
    pub(super) fn parts(parts: Vec<Shape>) -> Shape {
        match parts.first() {
            None => Shape::default(),
            Some(first @ Shape::Leaf(_)) if parts.iter().all(|part| part == first) => first.clone(),
            Some(_) => Shape::Parts(parts),
        }
    }

    pub(super) fn each(element: Shape) -> Shape {
        match element {
            leaf @ Shape::Leaf(_) => leaf,
            element => Shape::Each(Box::new(element)),
        }
    }

    /// What reaches the whole: what reaches any child.
    pub(super) fn whole(&self) -> Flow {
        match self {
            Shape::Leaf(flow) => flow.clone(),
            Shape::Each(element) => element.whole(),
            Shape::Parts(parts) => {
                let mut whole = Flow::default();
                parts.iter().for_each(|part| whole.add(&part.whole()));
                whole
            }
        }
    }

    /// The child at `index`.
    pub(super) fn part(&self, index: usize) -> Shape {
        match self {
            Shape::Leaf(_) => self.clone(),
            Shape::Each(element) => (**element).clone(),
            Shape::Parts(parts) => parts.get(index).cloned().unwrap_or_default(),
        }
    }

    /// One child, where which one is not known.
    pub(super) fn some_part(&self) -> Shape {
        match self {
            Shape::Parts(parts) => parts
                .iter()
                .cloned()
                .reduce(|a, b| Join::Choice.shape(a, b))
                .unwrap_or_default(),
            _ => self.part(0),
        }
    }

    /// The shape with `child` in the place of the one at `index`, of
    /// `count`. Past [`PASSES`] children that are not told apart it is not
    /// said which one it is.
    pub(super) fn with_part(self, index: usize, count: usize, child: Shape) -> Shape {
        if count as u64 > PASSES && !matches!(self, Shape::Parts(_)) {
            return self.with_some_part(&mut |_| child.clone());
        }
        let mut parts = match self {
            Shape::Parts(parts) => parts,
            other => vec![other.part(0); count],
        };
        if let Some(part) = parts.get_mut(index) {
            *part = child;
        }
        Shape::parts(parts)
    }

    /// The shape with one of its children changed, where which one is not
    /// known: each is what it was or what `change` makes of it.
    pub(super) fn with_some_part(self, change: &mut dyn FnMut(Shape) -> Shape) -> Shape {
        let mut either = |part: Shape| Join::Choice.shape(part.clone(), change(part));
        match self {
            Shape::Parts(parts) => Shape::parts(parts.into_iter().map(either).collect()),
            other => Shape::each(either(other.part(0))),
        }
    }

    pub(super) fn map(self, change: &dyn Fn(Flow) -> Flow) -> Shape {
        match self {
            Shape::Leaf(flow) => Shape::Leaf(change(flow)),
            Shape::Each(element) => Shape::each(element.map(change)),
            Shape::Parts(parts) => {
                Shape::parts(parts.into_iter().map(|part| part.map(change)).collect())
            }
        }
    }

    /// The shape with `flow` reaching each child too.
    pub(super) fn gated(self, flow: &Flow) -> Shape {
        if flow.is_empty() {
            return self;
        }
        self.map(&|child| child.with(flow))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::counted;

    /// EXPR-7: a child that nothing reaches adds nothing to the whole, and
    /// costs nothing however much the children before it have.
    #[test]
    fn empty_children_add_no_source() {
        for count in [32, 64] {
            let given = (0..count).map(|call| Shape::Leaf(Flow::of(Source::Given(CallId(call)))));
            let empty = std::iter::repeat_n(Shape::default(), count);
            let shape = Shape::parts(given.chain(empty).collect());
            let (whole, added) = counted(Work::AddedSource, || shape.whole());
            assert_eq!(added, count);
            assert_eq!(whole.sources().count(), count);
            for source in whole.sources() {
                assert_eq!(whole.depends(source), Some(Certainty::Certain));
                assert_eq!(whole.step(source), Some(Certainty::Certain));
            }
            assert!(shape.part(2 * count - 1).whole().is_empty());
        }
        let source = Source::Given(CallId(0));
        let chosen = Join::Choice.flow(Flow::of(source), Flow::default());
        assert_eq!(chosen.step(source), Some(Certainty::Possible));
    }
}
