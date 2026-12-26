//! A queue of hints: at which times a node may have to wake. The run has one,
//! and each host has one for its members.
//!
//! A hint is no wake. It says where to look: the truth is what its node holds
//! ([`Wakes`](crate::Wakes)). So a wake that is cancelled or moves later
//! touches no hint, and [`Sched`](crate::Sched) checks a hint when it comes
//! first.
//!
//! Hints of one time are a list, and only the times are ordered. So a burst of
//! many hints at one time costs the same for each. What is freed is used
//! again: once the queue has grown, it allocates nothing.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::numbers::ByNumber;
use crate::sched::InstanceId;
use crate::stored::registered;
use crate::views::Time;
use crate::wakes::Found;

/// Where to look: a node of an instance, by its `seq`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Hint {
    pub(crate) instance: InstanceId,
    pub(crate) node: u32,
}

/// No entry follows.
const NONE: u32 = u32::MAX;

/// A hint in a list, or a free place in the list of those.
struct Entry {
    hint: Hint,
    next: u32,
}

/// The hints of a run, or of the members of one host.
pub(crate) struct Hints {
    /// The times that have a hint, each once, the first on top.
    times: BinaryHeap<Reverse<Time>>,
    /// The first entry of each of these times. It is only looked up and never
    /// walked.
    lists: ByNumber<Time, u32>,
    /// The time looked up last, with its first entry. Most hints of a burst
    /// find it here.
    last: Option<(Time, u32)>,
    entries: Vec<Entry>,
    /// The first free entry.
    free: u32,
    count: usize,
}

registered! {
    [] Hints { Self { times, lists, last, entries, free, count } }
}

impl Hints {
    pub(crate) fn new() -> Self {
        Hints {
            times: BinaryHeap::new(),
            lists: ByNumber::default(),
            last: None,
            entries: Vec::new(),
            free: NONE,
            count: 0,
        }
    }

    /// How many it holds, with those that turn out to be out of date.
    pub(crate) fn len(&self) -> usize {
        self.count
    }

    /// CTRL-2, TIME-11. A fresh start can arm a timer for the first time.
    /// Each start hook and each first evaluation can push a hint. Moving
    /// a wake earlier leaves the old hint queued until its time comes first.
    pub(crate) fn reserve_for_flip(&mut self, nodes: usize, starts: usize, frames: usize) {
        let hints = (nodes + starts) * frames;
        // The free list already covers any unused entries. Each reserve
        // takes an additional count relative to its container's length.
        self.entries
            .reserve(hints.saturating_sub(self.entries.len()));
        self.times.reserve(hints.saturating_sub(self.times.len()));
        // Removing deadlines one by one can leave deleted buckets. Draining
        // the empty index restores their capacity before reserve can grow it.
        if self.lists.is_empty() && self.lists.capacity() < hints {
            drop(self.lists.drain());
        }
        self.lists.reserve(hints.saturating_sub(self.lists.len()));
    }

    /// The first entry of `at`, if that time has a hint.
    fn list(&mut self, at: Time) -> Option<u32> {
        if let Some((time, first)) = self.last
            && time == at
        {
            return Some(first);
        }
        let first = *self.lists.get(&at)?;
        self.last = Some((at, first));
        Some(first)
    }

    /// Adds a hint.
    pub(crate) fn push(&mut self, at: Time, hint: Hint) {
        let entry = Entry { hint, next: NONE };
        let new = if self.free == NONE {
            self.entries.push(entry);
            u32::try_from(self.entries.len() - 1).expect("a run has fewer than 2^32 hints")
        } else {
            let new = self.free;
            self.free = std::mem::replace(&mut self.entries[new as usize], entry).next;
            new
        };
        self.count += 1;
        if let Some(first) = self.list(at) {
            // Second in its list, so that the first stays where it is known.
            let after = std::mem::replace(&mut self.entries[first as usize].next, new);
            self.entries[new as usize].next = after;
        } else {
            self.times.push(Reverse(at));
            self.lists.insert(at, new);
            self.last = Some((at, new));
        }
    }

    /// A hint of the earliest time.
    pub(crate) fn first(&mut self) -> Option<(Time, Hint)> {
        let Reverse(at) = *self.times.peek()?;
        let first = self.list(at).expect("each time has a list");
        Some((at, self.entries[first as usize].hint))
    }

    /// The first time at which a node wakes. `find` compares a hint with the
    /// wake of its node. Hints that are out of date go.
    pub(crate) fn first_wake(&mut self, mut find: impl FnMut(Time, Hint) -> Found) -> Option<Time> {
        while let Some((at, hint)) = self.first() {
            match find(at, hint) {
                Found::Due => return Some(at),
                Found::Later(later) => {
                    self.drop_first();
                    self.push(later, hint);
                }
                Found::Nothing => self.drop_first(),
            }
        }
        None
    }

    /// Takes a hint whose node wakes at `now` or before, or gives `None` where
    /// no more do.
    #[inline]
    pub(crate) fn take_due(
        &mut self,
        now: Time,
        mut find: impl FnMut(Time, Hint) -> Found,
    ) -> Option<Hint> {
        while let Some((at, hint)) = self.first()
            && at <= now
        {
            self.drop_first();
            match find(at, hint) {
                Found::Due => return Some(hint),
                Found::Later(later) => self.push(later, hint),
                Found::Nothing => {}
            }
        }
        None
    }

    /// Takes away the hint that [`first`](Self::first) gives.
    #[inline]
    pub(crate) fn drop_first(&mut self) {
        let Some(&Reverse(at)) = self.times.peek() else {
            return;
        };
        let first = self.list(at).expect("each time has a list");
        let second = self.entries[first as usize].next;
        let freed = if second == NONE {
            self.times.pop();
            self.lists.remove(&at);
            self.last = None;
            first
        } else {
            // The second moves into the place of the first.
            let Entry { hint, next } = self.entries[second as usize];
            self.entries[first as usize] = Entry { hint, next };
            second
        };
        self.entries[freed as usize].next = self.free;
        self.free = freed;
        self.count -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::{Hint, Hints};
    use crate::sched::InstanceId;
    use crate::views::Time;

    fn hint(node: u32) -> Hint {
        let instance = InstanceId(1);
        Hint { instance, node }
    }

    /// Takes all, in the order of the times and then of the nodes: inside one
    /// time the queue promises no order.
    fn all(hints: &mut Hints) -> Vec<(Time, u32)> {
        let mut all = Vec::new();
        while let Some((at, hint)) = hints.first() {
            hints.drop_first();
            all.push((at, hint.node));
        }
        assert!(all.is_sorted_by_key(|(at, _)| *at));
        all.sort_unstable();
        all
    }

    #[test]
    fn hints_come_by_their_time() {
        let mut hints = Hints::new();
        hints.drop_first();
        assert_eq!(hints.first(), None);
        // Three times, in turn, and each hint is told apart by its node.
        let made: Vec<_> = (0..30)
            .map(|node| (Time::from(node % 3) * 10 + 5, node))
            .collect();
        for (at, node) in made.iter().rev() {
            hints.push(*at, hint(*node));
        }
        assert_eq!(hints.len(), 30);
        let mut expected = made;
        expected.sort_unstable();
        assert_eq!(all(&mut hints), expected);
        assert_eq!(hints.len(), 0);
    }

    #[test]
    fn a_place_is_used_again() {
        let mut hints = Hints::new();
        hints.push(1, hint(0));
        for at in 1..1000 {
            hints.push(at, hint(1));
            hints.push(at, hint(2));
            hints.push(at + 1, hint(3));
            hints.drop_first();
            hints.drop_first();
            hints.drop_first();
        }
        assert_eq!(hints.entries.len(), 4);
        assert_eq!(all(&mut hints), [(1000, 3)]);
    }

    /// A hint that is added while those of its time are taken.
    #[test]
    fn a_hint_joins_a_time_that_is_being_taken() {
        let mut hints = Hints::new();
        hints.push(7, hint(1));
        hints.push(7, hint(2));
        hints.drop_first();
        hints.push(9, hint(3));
        hints.push(7, hint(4));
        let taken = all(&mut hints);
        assert_eq!(taken.len(), 3);
        assert_eq!(taken[1..], [(7, 4), (9, 3)]);
    }
}
