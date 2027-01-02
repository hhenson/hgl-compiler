//! What the nodes of a nested graph see of the graphs around it.
//!
//! A member of a host is never given an address outside its own frame. While
//! the host walks it, an [`Up`] on the stack says what lies around: what the
//! host itself sees, the dictionaries that it splits, and where this member's
//! key is in them. A [`Link`] then says how many hosts up it leads.

use std::any::Any;

use crate::memory::{Link, Lower, Stamped, Stored};
use crate::publications::Report;
use crate::table::endpoint::{Dict, Key};
use crate::table::slots::Slots;
use crate::views::{Edited, In, NEVER, News, Time};

/// In a host's list of slots: the dictionary has not the key.
pub(crate) const ABSENT: u32 = u32::MAX;
/// It lost the key in the cycle of the host's last turn, and with it a value.
pub(crate) const GONE: u32 = u32::MAX - 1;
/// It lost the key in that cycle, and the entry had no value. None is lost (END-5),
/// but whoever hears of keys hears of that (MAP-10).
pub(crate) const LEFT: u32 = u32::MAX - 2;

/// Whether this is a slot, and none of the marks above.
pub(crate) fn is_slot(slot: u32) -> bool {
    slot < LEFT
}

/// The identity of a port's source, relative to the reader. Two enclosing
/// frames can have the same offset, and a split has no offset of its own.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Source {
    levels: u8,
    split: Option<u8>,
    offset: u32,
}

impl Source {
    pub(crate) fn of<T: Stored>(link: Link<T>) -> Self {
        Self {
            levels: link.levels(),
            split: link.split(),
            offset: link.offset(),
        }
    }
}

/// What the reader needs from earlier walks at the same time.
#[derive(Clone, Copy)]
pub(crate) struct Parent<'c> {
    pub(crate) report: Option<Report<'c>>,
    /// Ports that never held a value since branch or member entry (CTRL-2).
    pub(crate) unseen: &'c [Option<Source>],
}

/// What a member sees of its host.
pub(crate) struct Up<'c> {
    /// What the host sees in its own graph, and above.
    pub(crate) host: Lower<'c>,
    /// Publications in the enclosing frame on a further walk.
    pub(crate) parent: Option<Parent<'c>>,
    pub(crate) splits: &'c Splits<'c>,
    /// The slot of this member's key in each of these, or [`ABSENT`], [`GONE`] or
    /// [`LEFT`].
    pub(crate) slots: &'c [u32],
    /// One bit per split at the last turn, then one per split before
    /// the first walk of this cycle (CTRL-13). Branches have no splits.
    pub(crate) valid: u8,
    /// One bit per split whose entry arrived or was replaced in this cycle (MAP-8, TIME-10).
    pub(crate) arrived: u8,
    /// When the member started, negated on further walks at its start time.
    pub(crate) started: Time,
    /// Whether it stops. Its host may not have seen yet what happened to the
    /// dictionaries in this cycle.
    pub(crate) stops: bool,
}

/// A dictionary that a host splits, as its members see it. A reader knows the
/// type of its entry, and not that of the keys.
pub(crate) trait Divided: Send + Sync {
    /// Whether the slot holds a key.
    fn held(&self, at: u32) -> bool;
    /// The `Stamped<_>` in a slot that does, if it has one.
    fn entry(&self, at: u32) -> Option<&(dyn Any + Send + Sync)>;
    /// CTRL-13. The leaves of that entry which a later walk of this cycle edited.
    fn edited(&self, _: u32) -> Edited<'_> {
        None
    }
    /// MESH-5. The mesh itself, which its members have as their first split.
    fn mesh(&self) -> Option<&dyn crate::mesh::Access> {
        None
    }
}

pub(crate) use crate::roles::MOST_SPLITS;

/// Those of one host. It is `None` where one was an entry itself and has left,
/// and past their count.
pub(crate) type Splits<'c> = [Option<&'c dyn Divided>; MOST_SPLITS];

/// The same, as the host that splits it finds it at its turn: with the keys, of
/// `K`. It is one pointer, so that a turn copies nothing.
pub(crate) trait Split<K>: Divided {
    fn keys(&self) -> &dyn Slots<K>;
    /// Whether the dictionary now holds a value or a key.
    fn has_value_or_keys(&self) -> bool;
}

impl<K: Key, V: Stored> Split<K> for Stamped<Dict<K, V>> {
    fn keys(&self) -> &dyn Slots<K> {
        self.inside().slots()
    }

    fn has_value_or_keys(&self) -> bool {
        // CTRL-2, END-4. A loss before entry stays out of sight on every gather.
        // MAP-10. A key can be held even when the dictionary is invalid.
        self.stamp() > NEVER || self.inside().has_keys()
    }
}

impl<'c> Lower<'c> {
    /// The view of the input that `link` names, here or further up. Panics if
    /// there is no such output, or not below the split of its frame.
    pub(crate) fn input<T: Stored>(&self, link: Link<T>, now: Time) -> In<'c, T> {
        if link.levels() == 0 {
            return In::new(self.output(link), now);
        }
        self.outer(link, now)
    }

    /// Where `link` lies, here or further up, with no view of the cycle's time.
    pub(crate) fn stored<T: Stored>(&self, link: Link<T>) -> Option<&'c Stamped<T>> {
        if link.levels() == 0 {
            return Some(self.output(link));
        }
        const NO_HOST: &str = "there is no host so many levels up";
        let mut up = self.up.expect(NO_HOST);
        for _ in 1..link.levels() {
            up = up.host.up.expect(NO_HOST);
        }
        let Some(split) = link.split() else {
            return Some(up.host.output(link));
        };
        let split = usize::from(split);
        let slot = up.slots[split];
        if !is_slot(slot) {
            return None;
        }
        let dict = up.splits[split].filter(|dict| !up.stops || dict.held(slot))?;
        let entry = dict.entry(slot)?;
        Some(entry.downcast_ref().expect("the split is of this type"))
    }

    /// Walks to the report of the frame that owns `link`, stopping at the member's own
    /// report for a split port.
    fn report_for<'a, T: Stored>(&'a self, link: Link<T>, mut report: Report<'a>) -> Report<'a> {
        // Follow the same path as the input. A split port belongs to the
        // member. A whole input was written in the frame above it.
        let mut frame = *self;
        let steps = if link.split().is_some() {
            link.levels().saturating_sub(1)
        } else {
            link.levels()
        };
        for _ in 0..steps {
            let up = frame.up.expect("a port has an enclosing frame");
            report = up
                .parent
                .and_then(|p| p.report)
                .expect("the walk has a report");
            frame = up.host;
        }
        report
    }

    /// What the input published on a particular walk at this time.
    pub(crate) fn publication<'a, T: Stored>(&'a self, link: Link<T>, report: Report<'a>) -> News {
        let report = self.report_for(link, report);
        if let Some(split) = link.split()
            && link.levels() > 0
        {
            return report.split(split);
        }
        report.output(link)
    }

    /// CTRL-13. Which leaves of the entry that `link` names were edited on a later walk of
    /// this cycle. `None` also where the link is of no entry.
    pub(crate) fn edited<T: Stored>(&self, link: Link<T>) -> Edited<'c> {
        let split = usize::from(link.split()?);
        let mut up = self.up?;
        for _ in 1..link.levels() {
            up = up.host.up?;
        }
        let slot = Some(up.slots[split]).filter(|slot| is_slot(*slot))?;
        up.splits[split]?.edited(slot)
    }

    /// Walks `link.levels()` enclosing frames, returning the owning host's [`Up`], the
    /// reader's own start time, and whether an enclosing frame at `now` kept `link` unseen
    /// on a later walk of its start cycle (CTRL-2, END-4).
    fn resolve_outer<T: Stored>(&self, link: Link<T>, now: Time) -> (&'c Up<'c>, Time, bool) {
        const NO_HOST: &str = "there is no host so many levels up";
        let mut up = self.up.expect(NO_HOST);
        // CTRL-2, END-4. Keep the reader's start, but a loss unseen by
        // an enclosing graph is unseen by its members too. Each graph
        // names the same source relative to its own frame.
        let reader_started = up.started;
        let mut unseen = false;
        let mut source = Source::of(link);
        loop {
            if reader_started == -now
                && up.started.abs() == now
                && up.parent.is_some_and(|p| p.unseen.contains(&Some(source)))
            {
                unseen = true;
            }
            if source.levels == 1 {
                return (up, reader_started, unseen);
            }
            source.levels -= 1;
            up = up.host.up.expect(NO_HOST);
        }
    }

    /// MAP-8, TIME-10. Whether a split entry is present, arrived (or was first seen) in this
    /// cycle, or left in this cycle, independent of whether the entry holds a value.
    pub(crate) fn split_presence<T: Stored>(&self, link: Link<T>, now: Time) -> (bool, bool, bool) {
        let Some(split) = link.split() else {
            unreachable!("only a split port has split presence");
        };
        let (up, reader_started, saw_unseen) = self.resolve_outer(link, now);
        let split = usize::from(split);
        let slot = up.slots[split];
        let present =
            is_slot(slot) && up.splits[split].is_some_and(|dict| !up.stops || dict.held(slot));
        let arrived = up.arrived & (1 << split) != 0;
        let first = reader_started.abs() == now;
        if present {
            (true, arrived || first, false)
        } else {
            let lost = ((slot == GONE && !saw_unseen) || slot == LEFT) && reader_started != now;
            (false, false, lost)
        }
    }

    /// MAP-8, TIME-10. Whether a split entry arrived or left on this walk of the cycle.
    pub(crate) fn split_named<'a, T: Stored>(&'a self, link: Link<T>, report: Report<'a>) -> bool {
        let Some(split) = link.split() else {
            return false;
        };
        if link.levels() == 0 {
            return false;
        }
        self.report_for(link, report).split_name(split)
    }

    /// The view of an input outside the reader's graph.
    // Not in line: most readers have no such input, and their code stays short.
    #[inline(never)]
    fn outer<T: Stored>(&self, link: Link<T>, now: Time) -> In<'c, T> {
        let (up, reader_started, unseen) = self.resolve_outer(link, now);
        let started = if unseen { now } else { reader_started };
        let Some(split) = link.split() else {
            return In::outside(up.host.output(link), now, started);
        };
        let split = usize::from(split);
        // CTRL-2, CTRL-13. On a later walk at its start time the reader
        // can lose a value, yet it held nothing before the cycle.
        let first = started == now;
        let before = started.abs() != now && up.valid & 1 << (MOST_SPLITS + split) != 0;
        let view = |input: In<'c, T>| input.for_reader(started, before);
        let left = if first { In::absent() } else { In::gone(now) };
        let slot = match up.slots[split] {
            ABSENT => return view(In::absent()),
            GONE => return view(left),
            LEFT if first => return view(In::absent()),
            LEFT => return view(In::left(now)),
            slot => slot,
        };
        let dict = up.splits[split];
        let Some(dict) = dict.filter(|dict| !up.stops || dict.held(slot)) else {
            // The host stopped before gather. Loss depends on the previous
            // walk, even when the whole dictionary disappeared (END-5).
            let valid = up.valid & 1 << split != 0;
            return view(if valid { left } else { In::absent() });
        };
        // An entry that has no value lies nowhere.
        let Some(entry) = dict.entry(slot) else {
            return view(In::absent());
        };
        let entry: &'c Stamped<T> = entry.downcast_ref().expect("the split is of this type");
        view(In::new(entry, now))
    }
}

/// Tells what is new at an input whose type is not known here, whether it is
/// valid, and whether its split entry's designation changed (MAP-8, TIME-10).
/// The view is that of the graph that the [`Lower`] is of.
pub(crate) type Tell =
    Box<dyn Fn(&Lower<'_>, Time, Option<Report<'_>>) -> (News, bool, bool) + Send + Sync>;

/// Makes the [`Tell`] of a link.
pub(crate) fn tell<T: Stored>(link: Link<T>) -> Tell {
    Box::new(move |lower, now, report| {
        let input = lower.input(link, now);
        let news = report.map_or_else(|| input.news(), |report| lower.publication(link, report));
        let named = if link.split().is_some() {
            report.map_or_else(
                || {
                    let (_, modified, lost) = lower.split_presence(link, now);
                    modified || lost
                },
                |report| lower.split_named(link, report),
            )
        } else {
            false
        };
        (news, input.valid(), named)
    })
}
