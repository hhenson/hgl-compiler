//! Hints for one run or for the members of one host. A timer holds its
//! entry number so that a replacement can unlink it in constant time.
//! Only distinct deadlines enter the indexed heap shared with `pending`.
//! Adding or removing a deadline costs logarithmic time (DESIGN §2).

use std::sync::{Mutex, MutexGuard};

use crate::numbers::ByNumber;
use crate::pending::{Heap, Indexed, settle};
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

/// A timer's stable place, linked by deadline and by owning instance.
struct Entry {
    instance: InstanceId,
    node: u32,
    list: u32,
    prev: u32,
    next: u32,
    owner_prev: u32,
    owner_next: u32,
}

/// A list of hints at one time. When free, first links to the next free list.
struct List {
    first: u32,
    place: u32,
}

impl Indexed for List {
    fn set_place(&mut self, place: u32) {
        self.place = place;
    }
}

/// Kept out of line so hosts keep their frame size.
#[derive(Default)]
struct Owners {
    heads: ByNumber<InstanceId, u32>,
    count: usize,
}

/// The hints of a run, or of the members of one host.
pub(crate) struct Hints {
    times: Heap,
    by_time: ByNumber<Time, u32>,
    owners: Option<Box<Owners>>,
    lists: Vec<List>,
    free_list: u32,
    entries: Vec<Entry>,
    free: u32,
}

registered! {
    [] Hints { Self { times, by_time, owners, lists, free_list, entries, free } }
}

impl Hints {
    pub(crate) fn new() -> Self {
        Hints {
            times: Heap::new(),
            by_time: ByNumber::default(),
            owners: None,
            lists: Vec::new(),
            free_list: NONE,
            entries: Vec::new(),
            free: NONE,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.owners.as_ref().map_or(0, |owners| owners.count)
    }

    /// CTRL-2, TIME-11. A start and its first evaluation share one entry.
    pub(crate) fn reserve_for_flip(&mut self, nodes: usize, starts: usize, frames: usize) {
        let hints = nodes * frames;
        self.entries
            .reserve(hints.saturating_sub(self.entries.len()));
        self.times.reserve(hints.saturating_sub(self.times.len()));
        self.lists.reserve(hints.saturating_sub(self.lists.len()));
        // A branch can first ask for a wake on return, once all held inputs
        // look new together. Reserve the owner index with the deadline index.
        if hints != 0 {
            let heads = &mut self.owners.get_or_insert_with(Box::default).heads;
            if heads.is_empty() && heads.capacity() < frames {
                drop(heads.drain());
            }
            heads.reserve(frames.saturating_sub(heads.len()));
        }
        // Replacing a start deadline on the first walk can leave a deleted
        // bucket. Budget both insertions only in the time index. Draining
        // an empty index recovers deleted buckets before reserve can grow it.
        let insertions = (nodes + starts) * frames;
        if self.by_time.is_empty() && self.by_time.capacity() < insertions {
            drop(self.by_time.drain());
        }
        self.by_time
            .reserve(insertions.saturating_sub(self.by_time.len()));
    }

    /// Create the deadline only for its first hint.
    fn list(&mut self, at: Time) -> u32 {
        if let Some(&list) = self.by_time.get(&at) {
            return list;
        }
        let list = if self.free_list == NONE {
            let index = self.lists.len() as u32;
            self.lists.push(List {
                first: NONE,
                place: 0,
            });
            index
        } else {
            let index = self.free_list;
            self.free_list = std::mem::replace(&mut self.lists[index as usize].first, NONE);
            index
        };
        self.by_time.insert(at, list);
        let place = self.times.len();
        self.times.push((at, list));
        settle(&mut self.times, &mut self.lists, place);
        list
    }

    /// Adds a hint, returning the number held by its timer.
    fn push(&mut self, at: Time, hint: Hint) -> u32 {
        let list = self.list(at);
        let first = &mut self.lists[list as usize].first;
        // Keep the first hint in place while the rest of a burst joins it.
        let next = if *first == NONE {
            NONE
        } else {
            self.entries[*first as usize].next
        };
        let owners = self.owners.get_or_insert_with(Box::default);
        let owner_next = owners.heads.get(&hint.instance).copied().unwrap_or(NONE);
        let entry = Entry {
            instance: hint.instance,
            node: hint.node,
            list,
            prev: *first,
            next,
            owner_prev: NONE,
            owner_next,
        };
        let new = if self.free == NONE {
            let index = u32::try_from(self.entries.len())
                .ok()
                .filter(|i| *i != NONE)
                .expect("a run has fewer than 2^32 hints");
            self.entries.push(entry);
            index
        } else {
            let new = self.free;
            self.free = std::mem::replace(&mut self.entries[new as usize], entry).next;
            new
        };
        owners.heads.insert(hint.instance, new);
        if owner_next != NONE {
            self.entries[owner_next as usize].owner_prev = new;
        }
        owners.count += 1;
        if *first == NONE {
            *first = new;
        } else {
            self.entries[*first as usize].next = new;
        }
        if next != NONE {
            self.entries[next as usize].prev = new;
        }
        new
    }

    /// Move or cancel an outstanding hint. No other timer's number changes.
    pub(crate) fn update(&mut self, old: Option<u32>, at: Option<Time>, hint: Hint) -> Option<u32> {
        if let Some(index) = old {
            let entry = &self.entries[index as usize];
            debug_assert_eq!((entry.instance, entry.node), (hint.instance, hint.node));
            let place = self.lists[entry.list as usize].place;
            if at == Some(self.times[place as usize].0) {
                return old;
            }
            self.remove(index);
        }
        at.map(|time| self.push(time, hint))
    }

    /// Unlinks only the hints of the instance that is retiring.
    pub(crate) fn retire(&mut self, instance: InstanceId) {
        while let Some(index) = self
            .owners
            .as_ref()
            .and_then(|owners| owners.heads.get(&instance).copied())
        {
            self.remove(index);
        }
    }

    fn remove(&mut self, index: u32) {
        let Entry {
            instance,
            prev,
            next,
            list,
            owner_prev,
            owner_next,
            ..
        } = self.entries[index as usize];
        let owners = self.owners.as_mut().expect("a live hint has an owner");
        if owner_prev != NONE {
            self.entries[owner_prev as usize].owner_next = owner_next;
        } else if owner_next == NONE {
            owners.heads.remove(&instance);
        } else {
            owners.heads.insert(instance, owner_next);
        }
        if owner_next != NONE {
            self.entries[owner_next as usize].owner_prev = owner_prev;
        }
        self.entries[index as usize].next = std::mem::replace(&mut self.free, index);
        owners.count -= 1;
        let group = &mut self.lists[list as usize];
        if prev == NONE {
            group.first = next;
        } else {
            self.entries[prev as usize].next = next;
        }
        if next != NONE {
            self.entries[next as usize].prev = prev;
        }
        if group.first == NONE {
            group.first = std::mem::replace(&mut self.free_list, list);
            let place = group.place as usize;
            let (at, _) = self.times.swap_remove(place);
            self.by_time.remove(&at);
            if place < self.times.len() {
                settle(&mut self.times, &mut self.lists, place);
            }
        }
    }

    /// A hint of the earliest time.
    pub(crate) fn first(&self) -> Option<(Time, Hint)> {
        let &(at, list) = self.times.first()?;
        let first = self.lists[list as usize].first;
        let Entry { instance, node, .. } = self.entries[first as usize];
        Some((at, Hint { instance, node }))
    }

    /// A stopped instance or a retired member has no wake.
    pub(crate) fn first_wake(&mut self, mut find: impl FnMut(Time, Hint) -> Found) -> Option<Time> {
        while let Some((at, hint)) = self.first() {
            if find(at, hint) == Found::Due {
                return Some(at);
            }
            self.drop_first();
        }
        None
    }

    /// Pops the earliest entry if its deadline is at or before now.
    pub(crate) fn pop_due(&mut self, now: Time) -> Option<(Time, Hint)> {
        let (at, hint) = self.first()?;
        if at > now {
            return None;
        }
        self.drop_first();
        Some((at, hint))
    }

    /// Takes a hint whose node wakes at or before now.
    #[inline]
    pub(crate) fn take_due(
        &mut self,
        now: Time,
        mut find: impl FnMut(Time, Hint) -> Found,
    ) -> Option<Hint> {
        while let Some((at, hint)) = self.pop_due(now) {
            if find(at, hint) == Found::Due {
                return Some(hint);
            }
        }
        None
    }

    /// Takes away the hint that [`first`](Self::first) gives.
    #[inline]
    pub(crate) fn drop_first(&mut self) {
        if let Some(&(_, list)) = self.times.first() {
            self.remove(self.lists[list as usize].first);
        }
    }
}

/// The run queue can be reached by an instance ending without its scheduler.
/// The lock is held only during queue operations.
pub(crate) struct RunHints(Mutex<Hints>);

impl RunHints {
    pub(crate) fn new() -> Self {
        Self(Mutex::new(Hints::new()))
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, Hints> {
        self.0.lock().expect("the run's hint queue is intact")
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

    /// CAP-4, CRUN-4. Move the middle, head and tail of a shared
    /// deadline. Removing the last also repairs a non-root heap position.
    #[test]
    fn replacements_preserve_other_timers() {
        let mut hints = Hints::new();
        let mut ids = [None; 48];
        let mut expected = [None; 48];
        for round in 0..40 {
            for i in 0..48 {
                let node = (i * 17 + round) % 48;
                let time = (i % 5 != 0).then_some(((i + round) % 11 + 1) as Time);
                ids[node] = hints.update(ids[node], time, hint(node as u32));
                expected[node] = time;
                assert_eq!(
                    hints.first().map(|x| x.0),
                    expected.iter().flatten().copied().min()
                );
            }
        }
        let mut sorted: Vec<_> = expected
            .into_iter()
            .enumerate()
            .filter_map(|(node, time)| Some((time?, node as u32)))
            .collect();
        sorted.sort_unstable();
        assert_eq!(all(&mut hints), sorted);
        assert!(hints.times.is_empty() && hints.by_time.is_empty());
        assert!(hints.entries.len() <= ids.len());
        assert!(hints.lists.len() <= 11);
    }

    /// CRUN-4. Retirement reuses storage even with an earlier wake and
    /// leaves the other owner's hints at shared deadlines intact.
    #[test]
    fn retiring_an_owner_reuses_entries() {
        let mut hints = Hints::new();
        let first = hints.push(10, hint(0));
        hints.push(40, hint(1));
        for generation in 2..1000 {
            let instance = InstanceId(generation);
            let retired = Hint { instance, node: 2 };
            hints.push(40, retired);
            hints.push(30, Hint { instance, node: 3 });
            hints.retire(instance);
            assert_eq!(hints.len(), 2);
        }
        assert_eq!(hints.entries.len(), 4);
        assert_eq!(hints.lists.len(), 3);
        assert_eq!(hints.update(Some(first), None, hint(0)), None);
        assert_eq!(all(&mut hints), [(40, 1)]);
        assert!(hints.owners.unwrap().heads.is_empty());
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
