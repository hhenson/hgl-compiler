//! What the result of a graph observes outside that graph (ERR-8.5).
//!
//! The host of a `capture` has a copy of its part's result. A part ends, and its
//! frame goes, but an endpoint outside it that the result observed is still there.
//! So as the part ends the host asks its graph for these endpoints, and goes on
//! copying from them:
//!
//! ```text
//! a leaf of the result --[Reach]--> Beyond: an output or an entry outside the part
//! each later turn      --[Endpoint::look]--> what that published or lost
//! ```
//!
//! A node answers for its own output with `Job::Beyond`. A resolver says what it
//! designates, and a selection or an inner `capture` asks the graph that it holds.
//! Any other node has an output of its own, which is gone with the part. An answer may
//! name another output of the same graph, as where a branch gives what was selected
//! before it. Then [`Reach`] asks the node of that one.
//!
//! An ordinary argument that the part gives straight back is observed through no
//! reference, so `.value` keeps what it held of that (ERR-8.5). The wiring knows which
//! arguments these are. One that a branch or a `ref` result leads to is another matter.

use std::any::Any;

use crate::composite::{EntryParts, InPlace};
use crate::flow::Job;
use crate::memory::{FrameMut, Link, Lower, Stamped, Stored};
use crate::outer::Source;
use crate::piece::Cx;
use crate::plan::Plan;
use crate::publications::Report;
use crate::refs::Entries;
use crate::table::EntryId;
use crate::table::endpoint::{Dict, Key};
use crate::views::{In, News, Time};

/// An endpoint that outlasts the graph whose result observed it, or `None` where that
/// was one of the graph's own.
pub type Beyond<T> = Option<Box<dyn Endpoint<T>>>;

/// An endpoint of a `T`, as one graph finds it. It is `pub` only because `BranchResult`
/// names it, as are the other types here.
pub trait Endpoint<T>: Send + Sync {
    /// The same one.
    fn again(&self) -> Beyond<T>;
    /// The same one as the graph around finds it, or `None` if it lies in this graph.
    fn outward(&self) -> Beyond<T>;
    /// Where it lies in the frame, if it is an output of this graph.
    fn here(&self) -> Option<u32> {
        None
    }
    /// What it holds, and what happened to it on this walk. An entry that has left
    /// holds nothing, whatever its key has later (END-10).
    fn look<'c>(&self, seen: &Seen<'_, 'c>) -> (In<'c, T>, News);
}

/// What a host sees of its own graph and those around in one turn.
pub struct Seen<'a, 'c> {
    lower: &'a Lower<'c>,
    now: Time,
    report: Option<Report<'a>>,
}

impl<'a, 'c> Seen<'a, 'c> {
    pub(crate) fn new(lower: &'a Lower<'c>, cx: &'a Cx<'_>) -> Self {
        Seen {
            lower,
            now: cx.now(),
            report: cx.report(),
        }
    }

    pub(crate) fn now(&self) -> Time {
        self.now
    }

    /// The entry, if it is still there, and whether this walk published it (TIME-3).
    fn entry<K: Key, V: Stored>(
        &self,
        dict: Link<Dict<K, V>>,
        entry: EntryId,
    ) -> Option<(&'c Stamped<V>, bool)> {
        let place = dict.target(self.lower, self.now, entry)?;
        let published = self
            .report
            .is_none_or(|report| dict.published(self.lower, self.now, entry, report));
        Some((place, published))
    }
}

impl<T: Stored> Endpoint<T> for Link<T> {
    fn again(&self) -> Beyond<T> {
        Some(Box::new(*self))
    }

    fn outward(&self) -> Beyond<T> {
        Some(Box::new(self.outer()?))
    }

    fn here(&self) -> Option<u32> {
        (self.levels() == 0).then(|| self.offset())
    }

    fn look<'c>(&self, seen: &Seen<'_, 'c>) -> (In<'c, T>, News) {
        let input = seen.lower.input(*self, seen.now);
        let news = match seen.report {
            Some(report) => seen.lower.publication(*self, report),
            None => input.news(),
        };
        (input, news)
    }
}

/// An entry of a dictionary.
pub(crate) struct Entry<K, V> {
    pub(crate) dict: Link<Dict<K, V>>,
    pub(crate) entry: EntryId,
}

impl<K: Key, V: Stored> Endpoint<V> for Entry<K, V> {
    fn again(&self) -> Beyond<V> {
        let Entry { dict, entry } = *self;
        Some(Box::new(Entry { dict, entry }))
    }

    fn outward(&self) -> Beyond<V> {
        let (dict, entry) = (self.dict.outer()?, self.entry);
        Some(Box::new(Entry { dict, entry }))
    }

    fn look<'c>(&self, seen: &Seen<'_, 'c>) -> (In<'c, V>, News) {
        let Some((place, published)) = seen.entry(self.dict, self.entry) else {
            return (In::absent(), News::None);
        };
        let input = In::new(place, seen.now);
        let news = if published { input.news() } else { News::None };
        (input, news)
    }
}

/// The leaf `nth` of an entry whose parts change apart. It has news only on a walk that
/// edited that leaf: its stamp does not say which walk of the cycle did (TIME-3).
pub(crate) struct EntryPart<K, P> {
    pub(crate) dict: Link<Dict<K, InPlace<P>>>,
    pub(crate) entry: EntryId,
    pub(crate) nth: u32,
}

impl<K: Key, P: EntryParts> EntryPart<K, P> {
    /// Whether this walk edited the leaf, if it edited the entry.
    fn edited(&self, seen: &Seen<'_, '_>) -> bool {
        let dict = seen.lower.input(self.dict, seen.now).place();
        seen.report.is_none()
            || dict.is_some_and(|dict| dict.inside().edited_leaf(self.entry, self.nth))
    }
}

impl<K: Key, P: EntryParts, T: Stored> Endpoint<T> for EntryPart<K, P> {
    fn again(&self) -> Beyond<T> {
        let EntryPart { dict, entry, nth } = *self;
        Some(Box::new(EntryPart { dict, entry, nth }))
    }

    fn outward(&self) -> Beyond<T> {
        let (dict, entry, nth) = (self.dict.outer()?, self.entry, self.nth);
        Some(Box::new(EntryPart { dict, entry, nth }))
    }

    fn look<'c>(&self, seen: &Seen<'_, 'c>) -> (In<'c, T>, News) {
        let found = seen.entry(self.dict, self.entry);
        let leaf = found.and_then(|(place, published)| {
            let mut nth = self.nth;
            let parts = In::new(place, seen.now).value()?;
            let leaf: &Stamped<T> = parts.0.leaf(&mut nth)?.downcast_ref()?;
            Some((In::new(leaf, seen.now), published && self.edited(seen)))
        });
        match leaf {
            Some((input, true)) => (input, input.news()),
            Some((input, false)) => (input, News::None),
            None => (In::absent(), News::None),
        }
    }
}

/// Asks a graph that is about to end for what its result observes outside it.
pub struct Reach<'a> {
    plan: &'a Plan,
    frame: FrameMut<'a>,
    /// The arguments that are no reference. None for a branch: it selects what it gives.
    plain: &'a [Source],
    /// Whether any leaf so far observes an endpoint outside.
    pub(crate) found: bool,
}

impl<'a> Reach<'a> {
    pub(crate) fn new(plan: &'a Plan, frame: FrameMut<'a>, plain: &'a [Source]) -> Self {
        Reach {
            plan,
            frame,
            plain,
            found: false,
        }
    }

    /// What a leaf of the result observes, which the graph has at `link`, as its host
    /// finds it. Each step leads to a node that lies before the last one, so they end.
    pub(crate) fn of<T: Stored>(&mut self, link: Link<T>) -> Beyond<T> {
        #[cfg(test)]
        crate::trial::count(|counts| counts.reached += 1);
        if self.plain.contains(&Source::of(link)) {
            return None;
        }
        let mut next = link.again();
        loop {
            let endpoint = next?;
            if let Some(outside) = endpoint.outward() {
                self.found = true;
                return Some(outside);
            }
            let output = endpoint.here()?;
            next = None;
            let job = Job::Beyond(self.frame.again(), output, &mut next);
            self.plan.ask(output, job);
        }
    }
}

/// Answers `Job::Beyond`, if who asks wants a `T`.
pub(crate) fn tell<T: 'static>(found: Beyond<T>, into: &mut dyn Any) {
    if let Some(into) = into.downcast_mut::<Beyond<T>>() {
        *into = found;
    }
}
