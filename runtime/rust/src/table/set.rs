//! The Rust engine's set and the same read-only view of a dictionary's
//! keys (MAP-10). A set has no child endpoints (TIME-9). Only membership
//! matters, so the table's key stamp and slot marks suffice.

use super::{Hash, NEVER, Stored, Table, Time};
use crate::views::Out;

mod endpoint;
#[cfg(test)]
mod tests;

/// A set writer. Bracket each evaluation with `begin` and `finish`, even
/// when the writer runs again at the same time.
pub struct Set<K> {
    table: Table<K>,
}

crate::stored::registered! {
    @checked [K: Stored + Eq + Hash + Default] Set<K> { Self { table } }

    // END-4. The members go with the whole.
    fn invalidate_children(out: &mut Out<'_, Self>) {
        out.edit().invalidate_all();
    }
}

impl<K: Stored + Eq + Hash + Default + Clone> crate::mesh::Moving for Set<K> {
    const SNAPSHOT: Option<fn(&Self, Time) -> Self> = Some(|source, _| Self {
        table: source.table.snapshot(),
    });
}

impl<K: Stored + Eq + Hash + Default> Default for Set<K> {
    fn default() -> Self {
        Self {
            table: Table::default(),
        }
    }
}

impl<K: Eq + Hash + Default> Set<K> {
    /// TIME-7. Start an evaluation, retaining earlier walks of this cycle.
    pub fn begin(&mut self, now: Time) {
        self.table.begin(now);
    }

    fn add(&mut self, members: impl IntoIterator<Item = K>) -> Result<(), &'static str> {
        for key in members {
            self.table.enter(key)?;
        }
        Ok(())
    }

    /// TIME-7. Replace the whole membership, including with the empty set.
    pub fn replace(&mut self, members: impl IntoIterator<Item = K>) -> Result<(), &'static str> {
        self.table.clear()?;
        self.add(members)
    }

    /// Apply a well-formed delta. TYPE-16h assumes disjoint inputs and
    /// ignores removals of members that are absent.
    pub fn apply(
        &mut self,
        added: impl IntoIterator<Item = K>,
        removed: impl IntoIterator<Item = K>,
    ) -> Result<(), &'static str> {
        self.table.write_keys()?;
        for key in removed {
            if let Some(at) = self.table.find(&key) {
                self.table.leave(at);
            }
        }
        self.add(added)
    }

    /// END-4. Lose the value and bar further writes in this evaluation.
    pub fn invalidate(&mut self) {
        self.table.invalidate_all();
    }

    /// Settle the stamp. Return whether this walk alone wakes readers
    /// (publication or loss), even on a second walk at the same time.
    pub fn finish(&mut self) -> bool {
        let before = self.table.keys_at;
        let net = self.table.finish();
        self.table.keys_at != before || (self.table.keys_at > NEVER && net.keys != 0)
    }

    /// Borrow the members and their publication state in this cycle.
    pub fn keys(&self, now: Time) -> Keys<'_, K> {
        self.table.keys(now)
    }
}

impl<K: Eq + Hash + Default, E: Default> Table<K, E> {
    /// MAP-10. Borrow only the key plane, including keys with no entry value.
    pub fn keys(&self, now: Time) -> Keys<'_, K, E> {
        Keys { table: self, now }
    }

    fn key_change(&self, at: u32) -> KeyChange<'_, K> {
        if self.held(at) {
            KeyChange::Added(self.key(at))
        } else {
            KeyChange::Removed(self.key(at))
        }
    }
}

/// A borrowed set. During a write the current value reflects edits so far,
/// while the stamp still describes the preceding publication (END-3, END-6).
/// Read ticks and deltas only after the writer finishes.
pub struct Keys<'a, K, E = ()> {
    table: &'a Table<K, E>,
    now: Time,
}

/// One net change in membership, borrowing the key even on removal.
#[derive(Debug, PartialEq, Eq)]
pub enum KeyChange<'a, K> {
    /// The key became a member.
    Added(&'a K),
    /// The key ceased to be a member.
    Removed(&'a K),
}

impl<'a, K: Eq + Hash + Default, E: Default> Keys<'a, K, E> {
    /// TIME-9. A set can be valid and empty.
    pub fn valid(&self) -> bool {
        if self.table.wrote {
            !self.table.invalidated
        } else {
            self.table.keys_at > NEVER
        }
    }

    /// END-6. The last publication time as of the preceding finish.
    pub fn last_modified(&self) -> Option<Time> {
        let stamp = self.table.keys_at;
        (stamp > NEVER).then_some(stamp)
    }

    /// END-5. Whether this cycle published a set, even an empty one.
    pub fn modified(&self) -> bool {
        super::published(self.table.keys_at, self.now)
    }

    /// END-4. Whether the set lost its value in this cycle.
    pub fn lost(&self) -> bool {
        self.now > NEVER && self.table.keys_at == -self.now
    }

    // `use` ties the iterators to the table borrow, so a temporary view suffices.
    /// Current members in no promised order. Check `valid` to distinguish
    /// a published empty set from the absence of a value.
    pub fn members(&self) -> impl Iterator<Item = &'a K> + use<'a, K, E> {
        let table = self.table;
        table.members().map(move |at| table.key(at))
    }

    /// Whether the set currently holds this key.
    pub fn contains(&self, key: &K) -> bool {
        self.table.find(key).is_some()
    }

    /// TIME-7. Membership before the cycle, including across a rewalk.
    pub fn held_before(&self, key: &K) -> bool {
        self.table.held_before(key, self.now)
    }

    /// END-3, END-5. No delta on silence or loss. A publication can have
    /// an empty delta. Only slots touched in this cycle are visited.
    pub fn delta(&self) -> Option<impl Iterator<Item = KeyChange<'a, K>> + use<'a, K, E>> {
        let table = self.table;
        let slots = table.cycle_slots(self.now, table.keys_at, |change| change.key)?;
        Some(slots.map(move |(at, _)| table.key_change(at)))
    }

    /// Membership changes for a reader that already saw earlier walks of
    /// this cycle. Like the cycle delta, loss reports no removals (END-4).
    pub fn latest(&self) -> impl Iterator<Item = KeyChange<'a, K>> + use<'a, K, E> {
        let table = self.table;
        table
            .latest_slots(self.now, table.keys_at, |change| change.key)
            .map(move |at| table.key_change(at))
    }
}
