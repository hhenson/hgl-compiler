//! How a reader finds what the last evaluation of a table did, slot by slot,
//! whatever the table holds beside its keys: a `map` over a dictionary asks for
//! its keys, and does not know the type of the entries.

use std::hash::Hash;

use super::{EntryId, HELD, Table, VALID, change, keyed, news};
use crate::stored::registered;
use crate::views::{News, Time};

/// Which table and which evaluation a reader has already read (TYPE-16). No
/// table has the identity 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Seen {
    table: u64,
    revision: u64,
}

registered! {
    [] Seen { Self { table, revision } }
}

impl Seen {
    #[inline]
    fn replaced_by(self, current: Self) -> bool {
        self.table != 0 && self.table != current.table
    }

    /// Check for replacement without consuming this walk (END-10).
    #[cfg(test)]
    pub(crate) fn replaced<K>(self, keys: &(impl Slots<K> + ?Sized)) -> bool {
        self.replaced_by(keys.stamp())
    }

    /// A slot can change in every walk (TIME-2). Only a repeat of the
    /// same evaluation is quiet.
    pub(crate) fn gather<'a, K>(
        &mut self,
        keys: &'a (impl Slots<K> + ?Sized),
        now: Time,
    ) -> (bool, &'a [u32]) {
        let current = keys.stamp();
        let replaced = self.replaced_by(current);
        let fresh = replaced || self.revision != current.revision;
        *self = current;
        let slots = if fresh { keys.walked(now) } else { &[] };
        (replaced, slots)
    }
}

/// What a reader finds in one slot after the latest evaluation.
pub(crate) struct Look<'a, K> {
    /// The key, also of a slot whose key left in this cycle.
    pub(crate) key: &'a K,
    /// Whether it is a member, and whether its entry has a value.
    pub(crate) held: bool,
    pub(crate) valid: bool,
    /// What the evaluation did to the entry.
    pub(crate) news: News,
}

/// The keys of a table of any payload (MAP-10). A host asks once for all that it
/// needs of a slot, as each call goes through a table of functions.
pub(crate) trait Slots<K>: Send + Sync {
    /// The table and its evaluation, even if the writer was quiet.
    fn stamp(&self) -> Seen;
    /// Slots touched on this walk alone, including key-only edits (MAP-10).
    fn walked(&self, now: Time) -> &[u32];
    /// How many slots there are, held or not.
    fn count(&self) -> u32;
    /// What a slot has.
    fn look(&self, at: u32) -> Look<'_, K>;
    /// The slot of a member.
    fn member(&self, key: &K) -> Option<u32>;
    /// The same, or that of a key that left in this cycle.
    fn indexed(&self, key: &K) -> Option<u32>;
    /// Whether the evaluation at `now` did to a slot what one who selects its key
    /// hears of: the key came or went, or its entry was published or lost.
    fn is_news(&self, at: u32, now: Time) -> bool;
    /// The entry in a slot that holds a key, and whether it is still there.
    fn entry_id(&self, at: u32) -> EntryId;
    /// See [`entry_id`](Self::entry_id).
    fn holds(&self, entry: EntryId) -> bool;
}

impl<K, E> Slots<K> for Table<K, E>
where
    K: Eq + Hash + Default + Send + Sync,
    E: Default + Send + Sync,
{
    fn stamp(&self) -> Seen {
        let (table, revision) = self.revision();
        Seen { table, revision }
    }

    fn walked(&self, now: Time) -> &[u32] {
        self.latest(now)
    }

    fn count(&self) -> u32 {
        self.slots()
    }

    fn look(&self, at: u32) -> Look<'_, K> {
        let slot = &self.slots[at];
        let state = slot.word.state;
        Look {
            key: &slot.key,
            held: state & HELD != 0,
            valid: state & VALID != 0,
            news: news(self.latest_of(at, state)),
        }
    }

    fn member(&self, key: &K) -> Option<u32> {
        self.find(key)
    }

    fn indexed(&self, key: &K) -> Option<u32> {
        self.locate(key, super::hash(key))
    }

    fn is_news(&self, at: u32, now: Time) -> bool {
        let state = self.latest_state(at);
        let delta = change(state);
        self.open == now && (delta.key || delta.entry || keyed(state))
    }

    fn entry_id(&self, at: u32) -> EntryId {
        self.id(at)
    }

    fn holds(&self, entry: EntryId) -> bool {
        self.resolve(entry).is_some()
    }
}
