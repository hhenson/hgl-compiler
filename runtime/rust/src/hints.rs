//! Hints for one run or for the members of one host. A timer holds its
//! entry number so that a replacement can unlink it in constant time.
//! Distinct deadlines are leaves of a compressed binary radix tree. Removing
//! a leaf splices out its parent without walking or rebalancing the tree.

use std::sync::{Mutex, MutexGuard};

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
    at: Time,
    first: u32,
    parent: u32,
}

/// An internal node splits at the highest differing bit of its deadlines.
struct Split {
    children: [u32; 2],
    parent: u32,
    bit: u32,
}

/// The high bit of a tree link identifies a deadline list.
const LEAF: u32 = 1 << 31;

fn side(at: Time, bit: u32) -> usize {
    // Flip the sign bit so left always means earlier, even for signed times.
    ((((at as u64) ^ (1 << 63)) >> bit) & 1) as usize
}

/// Kept out of line so hosts keep their frame size.
#[derive(Default)]
struct Owners {
    heads: ByNumber<InstanceId, u32>,
    count: usize,
}

/// The hints of a run, or of the members of one host.
pub(crate) struct Hints {
    splits: Vec<Split>,
    root: u32,
    free_split: u32,
    owners: Option<Box<Owners>>,
    lists: Vec<List>,
    free_list: u32,
    entries: Vec<Entry>,
    free: u32,
}

registered! {
    [] Hints { Self { splits, root, free_split, owners, lists, free_list, entries, free } }
}

impl Hints {
    pub(crate) fn new() -> Self {
        Hints {
            splits: Vec::new(),
            root: NONE,
            free_split: NONE,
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
    pub(crate) fn reserve_for_flip(&mut self, nodes: usize, frames: usize) {
        let hints = nodes * frames;
        self.entries
            .reserve(hints.saturating_sub(self.entries.len()));
        self.reserve_deadlines(hints);
        // A branch can first ask for a wake on return, once all held inputs
        // look new together. Reserve the owner index with the deadline index.
        if hints != 0 {
            let heads = &mut self.owners.get_or_insert_with(Box::default).heads;
            if heads.is_empty() && heads.capacity() < frames {
                drop(heads.drain());
            }
            heads.reserve(frames.saturating_sub(heads.len()));
        }
    }

    /// Reserve for the case where every hint has its own deadline.
    pub(crate) fn reserve_deadlines(&mut self, hints: usize) {
        let splits = hints.saturating_sub(1);
        self.splits
            .reserve(splits.saturating_sub(self.splits.len()));
        self.lists.reserve(hints.saturating_sub(self.lists.len()));
    }

    /// Find a leaf, following deadline bits or taking the earliest child.
    fn leaf(&self, at: Option<Time>) -> Option<u32> {
        let mut link = self.root;
        if link == NONE {
            return None;
        }
        while link < LEAF {
            let split = &self.splits[link as usize];
            link = split.children[at.map_or(0, |at| side(at, split.bit))];
        }
        Some(link ^ LEAF)
    }

    fn set_parent(&mut self, link: u32, parent: u32) {
        if link < LEAF {
            self.splits[link as usize].parent = parent;
        } else {
            self.lists[(link ^ LEAF) as usize].parent = parent;
        }
    }

    fn replace_child(&mut self, parent: u32, old: u32, new: u32) {
        if parent == NONE {
            self.root = new;
        } else {
            let children = &mut self.splits[parent as usize].children;
            let index = usize::from(children[1] == old);
            debug_assert_eq!(children[index], old);
            children[index] = new;
        }
        self.set_parent(new, parent);
    }

    /// Create the deadline only for its first hint.
    fn list(&mut self, at: Time) -> u32 {
        let leaf = self.leaf(Some(at));
        if let Some(list) = leaf
            && self.lists[list as usize].at == at
        {
            return list;
        }

        let value = List {
            at,
            first: NONE,
            parent: NONE,
        };
        let list = if self.free_list == NONE {
            assert!(self.lists.len() < (LEAF - 1) as usize, "too many deadlines");
            let index = self.lists.len() as u32;
            self.lists.push(value);
            index
        } else {
            let index = self.free_list;
            self.free_list = std::mem::replace(&mut self.lists[index as usize], value).first;
            index
        };
        let link = list | LEAF;
        let Some(leaf) = leaf else {
            self.root = link;
            return list;
        };

        let different = (at ^ self.lists[leaf as usize].at) as u64;
        let bit = Time::BITS - 1 - different.leading_zeros();
        let mut parent = NONE;
        let mut sibling = self.root;
        // Find the first link below the new branch bit.
        while sibling < LEAF {
            let split = &self.splits[sibling as usize];
            if split.bit <= bit {
                break;
            }
            parent = sibling;
            sibling = split.children[side(at, split.bit)];
        }
        let mut children = [sibling; 2];
        children[side(at, bit)] = link;
        let value = Split {
            children,
            parent,
            bit,
        };
        let branch = if self.free_split == NONE {
            let index = self.splits.len() as u32;
            self.splits.push(value);
            index
        } else {
            let index = self.free_split;
            self.free_split = std::mem::replace(&mut self.splits[index as usize], value).parent;
            index
        };
        self.replace_child(parent, sibling, branch);
        self.set_parent(sibling, branch);
        self.set_parent(link, branch);
        list
    }

    /// An empty deadline and its parent both leave the tree. Its sibling
    /// takes the parent's place with a fixed number of link updates.
    fn remove_list(&mut self, list: u32) {
        let group = &mut self.lists[list as usize];
        group.first = std::mem::replace(&mut self.free_list, list);
        let parent = group.parent;
        if parent == NONE {
            self.root = NONE;
            return;
        }
        let split = &mut self.splits[parent as usize];
        let sibling = split.children[usize::from(split.children[0] == (list | LEAF))];
        let grandparent = split.parent;
        split.parent = std::mem::replace(&mut self.free_split, parent);
        self.replace_child(grandparent, parent, sibling);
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
            if at == Some(self.lists[entry.list as usize].at) {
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
            *owners
                .heads
                .get_mut(&instance)
                .expect("a live owner has a head") = owner_next;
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
            self.remove_list(list);
        }
    }

    /// A hint of the earliest time.
    pub(crate) fn first(&self) -> Option<(Time, Hint)> {
        let list = &self.lists[self.leaf(None)? as usize];
        let first = list.first;
        let Entry { instance, node, .. } = self.entries[first as usize];
        Some((list.at, Hint { instance, node }))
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
        let list = &self.lists[self.leaf(None)? as usize];
        let at = list.at;
        if at > now {
            return None;
        }
        let first = list.first;
        let Entry { instance, node, .. } = self.entries[first as usize];
        self.remove(first);
        Some((at, Hint { instance, node }))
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
        if let Some(list) = self.leaf(None) {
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
    /// deadline. Removing the last splices the deadline out of the tree.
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
        assert_eq!(hints.first(), None);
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

    /// CRUN-6. Retiring the earliest deadline changes only local tree links,
    /// even when there are many unrelated deadlines at distinct times.
    #[test]
    fn retirement_splices_only_the_local_branches() {
        let size = if cfg!(miri) { 32 } else { 1024 };
        for count in [2, size] {
            let mut hints = Hints::new();
            let retiring = InstanceId(2);
            hints.push(
                0,
                Hint {
                    instance: retiring,
                    node: 0,
                },
            );
            for node in (1..=count).rev() {
                hints.push(Time::from(node), hint(node));
            }
            let links = |split: &super::Split| (split.children, split.parent);
            let before: Vec<_> = hints.splits.iter().map(links).collect();
            hints.retire(retiring);
            let changed = hints
                .splits
                .iter()
                .map(links)
                .zip(before)
                .filter(|(a, b)| a != b);
            assert!(changed.count() <= 3);
            assert_eq!(hints.first(), Some((1, hint(1))));
            let expected: Vec<_> = (1..=count).map(|node| (Time::from(node), node)).collect();
            assert_eq!(all(&mut hints), expected);
        }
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
