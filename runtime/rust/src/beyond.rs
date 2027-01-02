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
//! before it, or an entry of a dictionary that a branch or inner `capture` copied.
//! Then [`Reach`] asks the node of that one.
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
    /// Moves one step toward the outside of the graph in `from`, if this endpoint lies
    /// in this graph and observes another endpoint.
    fn step(&self, from: &mut Reach<'_>) -> Beyond<T> {
        let _ = from;
        None
    }
    /// Calls `read` with what this endpoint holds in `from`, if it is there.
    fn read(&self, from: &Reach<'_>, read: &mut dyn FnMut(&T)) {
        let _ = (from, read);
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
}

impl<T: Stored> Endpoint<T> for Link<T> {
    fn again(&self) -> Beyond<T> {
        Some(Box::new(*self))
    }

    fn outward(&self) -> Beyond<T> {
        Some(Box::new(self.outer()?))
    }

    fn step(&self, from: &mut Reach<'_>) -> Beyond<T> {
        if self.levels() != 0 {
            return None;
        }
        let output = self.offset();
        let mut next = None;
        let job = Job::Beyond(from.frame.again(), output, &mut next);
        from.plan.ask(output, job);
        next
    }

    fn read(&self, from: &Reach<'_>, read: &mut dyn FnMut(&T)) {
        if let Some(place) = from.frame.read().stored(*self) {
            read(place.inside());
        }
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

/// An outside entry that already left its dictionary in the failing cycle, before a
/// local dictionary copy could run (ERR-8.1, END-4).
struct Expired;

impl<T: Stored> Endpoint<T> for Expired {
    fn again(&self) -> Beyond<T> {
        Some(Box::new(Expired))
    }

    fn outward(&self) -> Beyond<T> {
        Some(Box::new(Expired))
    }

    fn look<'c>(&self, _: &Seen<'_, 'c>) -> (In<'c, T>, News) {
        (In::absent(), News::None)
    }
}

/// Where an entry of a local dictionary leads outside the graph.
enum Stepped<K, V> {
    /// The outside dictionary and the entry that holds the key there now.
    At(Box<dyn Endpoint<Dict<K, V>>>, EntryId),
    /// The outside dictionary no longer holds the key (ERR-8.1, END-4).
    Expired,
}

/// Moves an entry of a local dictionary to the outside dictionary that it observes, and
/// finds the key's entry there (ERR-8.5, #5501).
fn step_entry<K: Key, V: Stored>(
    dict: &dyn Endpoint<Dict<K, V>>,
    entry: EntryId,
    from: &mut Reach<'_>,
) -> Option<Stepped<K, V>> {
    let mut key = None;
    dict.read(from, &mut |local| key = local.key_of(entry));
    let key = key?;
    let next = dict.step(from);
    let outside = from.resolve(next)?;
    let mut found = None;
    outside.read(from, &mut |target| found = target.entry_of(&key));
    Some(match found {
        Some(entry) => Stepped::At(outside, entry),
        None => Stepped::Expired,
    })
}

/// An entry of a dictionary.
pub(crate) struct Entry<K, V> {
    dict: Box<dyn Endpoint<Dict<K, V>>>,
    entry: EntryId,
}

impl<K: Key, V: Stored> Entry<K, V> {
    /// The entry `entry` of the dictionary at `dict`.
    pub(crate) fn new(dict: Link<Dict<K, V>>, entry: EntryId) -> Self {
        Entry {
            dict: Box::new(dict),
            entry,
        }
    }
}

impl<K: Key, V: Stored> Endpoint<V> for Entry<K, V> {
    fn again(&self) -> Beyond<V> {
        Some(Box::new(Entry {
            dict: self.dict.again()?,
            entry: self.entry,
        }))
    }

    fn outward(&self) -> Beyond<V> {
        Some(Box::new(Entry {
            dict: self.dict.outward()?,
            entry: self.entry,
        }))
    }

    fn step(&self, from: &mut Reach<'_>) -> Beyond<V> {
        Some(match step_entry(self.dict.as_ref(), self.entry, from)? {
            Stepped::At(dict, entry) => Box::new(Entry { dict, entry }),
            Stepped::Expired => Box::new(Expired),
        })
    }

    fn read(&self, from: &Reach<'_>, read: &mut dyn FnMut(&V)) {
        self.dict.read(from, &mut |dict| {
            if let Some(place) = dict.named(self.entry) {
                read(place.inside());
            }
        });
    }

    fn look<'c>(&self, seen: &Seen<'_, 'c>) -> (In<'c, V>, News) {
        let (dict_in, dict_news) = self.dict.look(seen);
        let Some(dict) = dict_in.place().map(Stamped::inside) else {
            return (In::absent(), News::None);
        };
        let Some(place) = dict.named(self.entry) else {
            return (In::absent(), News::None);
        };
        let told = seen.report.map(|_| dict_news);
        let published = dict.ticked(told, self.entry);
        let input = In::new(place, seen.now);
        let news = if published { input.news() } else { News::None };
        (input, news)
    }
}

/// The leaf `nth` of an entry whose parts change apart. It has news only on a walk that
/// edited that leaf: its stamp does not say which walk of the cycle did (TIME-3).
pub(crate) struct EntryPart<K, P> {
    dict: Box<dyn Endpoint<Dict<K, InPlace<P>>>>,
    entry: EntryId,
    nth: u32,
}

impl<K: Key, P: EntryParts> EntryPart<K, P> {
    /// The leaf `nth` of `entry` in the dictionary at `dict`.
    pub(crate) fn new(dict: Link<Dict<K, InPlace<P>>>, entry: EntryId, nth: u32) -> Self {
        EntryPart {
            dict: Box::new(dict),
            entry,
            nth,
        }
    }
}

impl<K: Key, P: EntryParts, T: Stored> Endpoint<T> for EntryPart<K, P> {
    fn again(&self) -> Beyond<T> {
        Some(Box::new(EntryPart {
            dict: self.dict.again()?,
            entry: self.entry,
            nth: self.nth,
        }))
    }

    fn outward(&self) -> Beyond<T> {
        Some(Box::new(EntryPart {
            dict: self.dict.outward()?,
            entry: self.entry,
            nth: self.nth,
        }))
    }

    fn step(&self, from: &mut Reach<'_>) -> Beyond<T> {
        Some(match step_entry(self.dict.as_ref(), self.entry, from)? {
            Stepped::At(dict, entry) => Box::new(EntryPart {
                dict,
                entry,
                nth: self.nth,
            }),
            Stepped::Expired => Box::new(Expired),
        })
    }

    fn read(&self, from: &Reach<'_>, read: &mut dyn FnMut(&T)) {
        self.dict.read(from, &mut |dict| {
            if let Some(place) = dict.named(self.entry)
                && place.stamp() > crate::NEVER
            {
                let mut nth = self.nth;
                if let Some(leaf) = place
                    .inside()
                    .0
                    .leaf(&mut nth)
                    .and_then(|leaf| leaf.downcast_ref::<Stamped<T>>())
                {
                    read(leaf.inside());
                }
            }
        });
    }

    fn look<'c>(&self, seen: &Seen<'_, 'c>) -> (In<'c, T>, News) {
        let (dict_in, dict_news) = self.dict.look(seen);
        let leaf = dict_in
            .place()
            .and_then(|stamped| stamped.inside().named(self.entry))
            .and_then(|place| {
                let mut nth = self.nth;
                let parts = In::new(place, seen.now).value()?;
                let leaf: &Stamped<T> = parts.0.leaf(&mut nth)?.downcast_ref()?;
                Some(In::new(leaf, seen.now))
            });
        let Some(input) = leaf else {
            return (In::absent(), News::None);
        };
        let told = seen.report.map(|_| dict_news);
        let ticked = dict_in.leaf_ticked(told, self.entry, self.nth);
        (input, if ticked { input.news() } else { News::None })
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

    /// Follows `next` inside this graph until it names an endpoint outside it. Each step
    /// leads to a node that lies before the last one, so they end. The returned endpoint
    /// is still relative to this graph's frame.
    fn resolve<T: Stored>(&mut self, mut next: Beyond<T>) -> Beyond<T> {
        loop {
            let endpoint = next?;
            if endpoint.outward().is_some() {
                return Some(endpoint);
            }
            next = endpoint.step(self);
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
        let outside = self.resolve(link.again())?.outward()?;
        self.found = true;
        Some(outside)
    }
}

/// Answers `Job::Beyond`, if who asks wants a `T`.
pub(crate) fn tell<T: 'static>(found: Beyond<T>, into: &mut dyn Any) {
    if let Some(into) = into.downcast_mut::<Beyond<T>>() {
        *into = found;
    }
}
