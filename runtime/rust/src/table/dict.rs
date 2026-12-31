//! The hand-wired Rust engine's dictionary. One Table owns membership,
//! identity and the deltas of both planes. The slots hold
//! ordinary 3a values, each published as a whole. A mapped member can
//! live without a value (MAP-10). An entry that is a composite is also written by
//! its parts. Other nested endpoint writes belong to 3c.
//! What a node of a graph sees of it is in [`endpoint`](super::endpoint).

use super::{
    EntryId, Field, HELD, INVALIDATED, NEVER, Table, Time, VALID, WRITTEN, hash, record, set::Keys,
};
use crate::composite::{Edits, EntryParts, InPlace};
use crate::memory::Stamped;
use crate::stored::registered;
use crate::types::{Str, Value};
use crate::views::Stamp;
use crate::{FOREVER, Stored};
use std::hash::Hash;

#[cfg(test)]
mod tests;

// A free key slot in Table holds a placeholder. Empty text needs no heap.
impl Default for Str {
    fn default() -> Self {
        Self::from("")
    }
}

/// A dictionary with a table key that also satisfies [`Value::KEY`].
/// V needs no sentinel or default. A published null is a value (TYPE-14).
///
/// TYPE-1. Even a Rust-hashable scalar needs a key hash in its HGL definition.
///
/// ```compile_fail,E0080
/// use hgl_engine::{scalar, stored, table::dict::Dict};
/// stored! {
///     #[derive(Clone, Copy, Default, Eq, PartialEq, Hash)]
///     struct Price { units: i64 }
/// }
/// scalar!(Price, "price", 1, market::Price,
///     |p: Price| p.units as u64, |w| Some(Price { units: w as i64 }),
///     |out: &mut String, p: Price| out.push_str(&p.units.to_string()),
///     None, None, None);
/// let _ = Dict::<Price, i64>::default();
/// ```
pub struct Dict<K, V> {
    pub(super) table: Table<K, Cell<V>>,
}

registered! {
    [K: 'static + Send + Sync, V: 'static + Send + Sync] Dict<K, V> { Self { table } }
}

impl<K: Stored + Value + Eq + Hash + Default, V> Default for Dict<K, V> {
    fn default() -> Self {
        // TYPE-1, TYPE-14. Rust equality and hashing alone do not admit a key.
        const { assert!(K::KEY, "not a dictionary key") };
        Self {
            table: Table::empty(),
        }
    }
}

/// The payload of a dictionary slot. Only the key view exposes its type.
pub struct Cell<V>(Payload<V>);

/// A removed value stays through the cycle, and only VALID permits a read. Its
/// stamp stays while the key is held. For f64 the tag costs 8 B beyond the
/// study in memory-types §3.
enum Payload<V> {
    /// No value since the drain, and the stamp of its loss, or of a slot that
    /// never owned a V.
    Empty(Stamp),
    Full(Stamped<V>),
}

impl<V> Default for Cell<V> {
    fn default() -> Self {
        Cell(Payload::Empty(Stamp::default()))
    }
}

const _: () = assert!(FOREVER <= Time::MAX / 2);

impl<V> Cell<V> {
    fn stamp(&self) -> Stamp {
        match &self.0 {
            Payload::Empty(stamp) => *stamp,
            Payload::Full(entry) => *entry.history(),
        }
    }

    /// The value with its stamp, for a reader in a graph.
    pub(super) fn place(&self) -> Option<&Stamped<V>> {
        match &self.0 {
            Payload::Empty(_) => None,
            Payload::Full(entry) => Some(entry),
        }
    }

    /// Until the evaluation ends the stamp is the one from before (END-6).
    fn put(&mut self, value: V) {
        match &mut self.0 {
            Payload::Empty(stamp) => self.0 = Payload::Full(Stamped::with(*stamp, value)),
            Payload::Full(entry) => *entry.inside_mut() = value,
        }
    }

    fn publish(&mut self, now: Time, valid: bool) {
        let stamp = match &mut self.0 {
            Payload::Empty(stamp) => stamp,
            Payload::Full(entry) => entry.history_mut(),
        };
        record(Field::Stamp, stamp);
        // On a rewalk even a loss can follow a first publication at now.
        *stamp = stamp.changed(if valid { now } else { -now });
    }

    /// The cycle in which the value left is over.
    fn release(&mut self, held: bool) {
        let stamp = if held { self.stamp() } else { Stamp::default() };
        self.0 = Payload::Empty(stamp);
    }
}

/// END-8. A child endpoint, including an unset entry or a missing key.
pub struct Entry<'a, V> {
    stamp: Stamp,
    value: Option<&'a V>,
    now: Time,
}

impl<'a, V> Entry<'a, V> {
    /// TIME-7. The current value, including edits so far in the writer.
    pub fn value(&self) -> Option<&'a V> {
        self.value
    }

    /// END-6. The publication before the evaluation until it ends.
    pub fn last_modified(&self) -> Option<Time> {
        let time = self.stamp.time();
        (time > NEVER).then_some(time)
    }

    /// END-5. Did this key hold a value before the cycle?
    pub fn held_before(&self) -> bool {
        // An entry that was never there held nothing, also for one who asks
        // before the first cycle.
        self.stamp.time() != NEVER && self.stamp.held_before(self.now)
    }

    /// END-4. A loss in this cycle, including loss by removal.
    pub fn lost(&self) -> bool {
        self.now > NEVER && self.stamp.time() == -self.now
    }
}

/// TYPE-16c. One item of a dictionary publication. Membership is separate.
#[derive(Debug, PartialEq)]
pub enum Change<'a, K, V> {
    /// The final value of the entry, even on an equal write.
    Updated(&'a K, &'a V),
    /// The entry lost its value. Its key may still be held.
    Removed(&'a K),
}

impl<K: Eq + Hash + Default, V> Dict<K, V> {
    /// For the table benchmark. Bytes in the cell and in the full slot
    /// including padding, excluding the index and spare capacity.
    #[doc(hidden)]
    pub const fn slot_bytes() -> (usize, usize) {
        let cell = size_of::<Cell<V>>();
        (cell, size_of::<super::Slot<K, Cell<V>>>())
    }

    /// TIME-7, ERR-5. Run one evaluation. The guard stamps completed writes
    /// on every exit, including an early error or an unwinding panic.
    pub fn evaluate<R>(&mut self, now: Time, run: impl FnOnce(&mut Write<'_, K, V>) -> R) -> R {
        assert!(now <= FOREVER);
        self.begin(now);
        run(&mut Write { dict: self })
    }

    /// The start of an evaluation. [`finish`](Self::finish) ends it.
    pub(super) fn begin(&mut self, now: Time) {
        self.table.begin_with(now, Cell::release);
    }

    pub(super) fn finish(&mut self) {
        let now = self.table.open;
        self.table
            .finish_with(|cell, valid| cell.publish(now, valid));
    }

    fn slot(&mut self, key: K, restoring: bool) -> (u32, Option<u32>) {
        let (at, previous) = self.table.slot(key, restoring);
        let slots = &mut self.table.slots;
        if let Some(old) = previous {
            // END-10. New identity on a rewalk, same cycle baseline. The value
            // that left stays in the old slot until the drain.
            let stamp = slots[old].entry.stamp();
            slots[at].entry = Cell(Payload::Empty(stamp));
        }
        (at, previous)
    }

    fn put(&mut self, at: u32, value: V) {
        self.table.index.advance(&self.table.slots);
        self.table.edit(at, 0, HELD | VALID | WRITTEN).put(value);
    }

    /// TIME-7, TIME-9. A whole record can lose its last field while its
    /// key remains. On a rewalk a new slot still shares the cycle baseline
    /// with the retired entry (CTRL-13, END-10).
    pub(super) fn set_endpoint(&mut self, key: K, mut value: V) -> bool
    where
        V: Stored,
    {
        let (at, previous) = self.slot(key, true);
        let old = &self.table.slots[previous.unwrap_or(at)].entry;
        let write = crate::views::Write::Entry(self.table.revision().1);
        let old = old.place().map(Stamped::inside);
        if self.table.again {
            // CTRL-13. A whole write touches every leaf. Keep the first
            // stamp of each, including those already written by part.
            let visit = self.table.later.visits.entry(at).or_default();
            let start = if previous.is_some() { None } else { old };
            visit.parts = Edits::replacing(start, std::mem::take(&mut visit.parts)).before;
        }
        let valid = value.prepare_write(old, self.table.open, write);
        if valid {
            self.put(at, value);
        } else {
            self.table.index.advance(&self.table.slots);
            self.table.edit(at, VALID | WRITTEN, HELD).put(value);
        }
        valid
    }

    /// Publishes one entry in a dictionary that bars nothing (TIME-7).
    pub(super) fn set(&mut self, key: K, value: V) {
        let (at, _) = self.slot(key, true);
        self.put(at, value);
    }

    /// END-5. Drops the key as well as its value. Gives whether it was there.
    pub(super) fn remove(&mut self, key: &K) -> bool {
        let at = self.table.find(key);
        at.inspect(|at| self.table.leave(*at)).is_some()
    }

    /// END-11, END-4. Invalidates one entry and bars a write of it. Gives whether
    /// the key was there. Where it was not, nothing has changed but the bar.
    pub(super) fn invalidate_entry(&mut self, key: K) -> bool {
        let (at, _) = self.slot(key, false);
        let table = &mut self.table;
        let held = table.held(at);
        if held {
            table.invalidate(at);
        } else {
            let wrote = table.wrote;
            table.mark(at, 0, INVALIDATED);
            table.wrote = wrote;
        }
        table.barred = true;
        held
    }

    /// MAP-10. Membership and its own publication time and delta.
    pub fn keys(&self, now: Time) -> Keys<'_, K, Cell<V>> {
        self.table.keys(now)
    }

    /// END-7, TIME-9. A published empty dictionary is valid.
    pub fn valid(&self) -> bool {
        self.table.entries_valid()
    }

    /// END-6. The time of the most recent retained publication.
    pub fn last_modified(&self) -> Option<Time> {
        let time = self.table.entries_at;
        (time > NEVER).then_some(time)
    }

    /// END-4. Whole loss gives no delta.
    pub fn lost(&self, now: Time) -> bool {
        now > NEVER && self.table.entries_at == -now
    }

    /// END-10. Bind a member once for subsequent writes by identity.
    pub fn id(&self, key: &K) -> Option<EntryId> {
        self.table.find(key).map(|at| self.table.id(at))
    }

    /// END-6, END-8. A removed entry's stamp survives until the drain.
    pub fn entry(&self, key: &K, now: Time) -> Entry<'_, V> {
        let at = self.table.locate(key, hash(key));
        Entry {
            stamp: at.map_or_else(Stamp::default, |at| self.table.slots[at].entry.stamp()),
            value: at.and_then(|at| self.value(at)),
            now,
        }
    }

    fn value(&self, at: u32) -> Option<&V> {
        self.table.valid(at).then(|| self.published(at))
    }

    fn published(&self, at: u32) -> &V {
        let cell = &self.table.slots[at].entry;
        record(Field::Entry, cell);
        cell.place().expect("a valid entry has a value").inside()
    }

    /// TIME-1. Whole reads omit members that hold no value.
    pub fn values(&self) -> impl Iterator<Item = (&K, &V)> {
        self.table
            .members()
            .filter_map(|at| Some((self.table.key(at), self.value(at)?)))
    }

    fn change(&self, at: u32, valid: bool) -> Change<'_, K, V> {
        let key = self.table.key(at);
        if valid {
            Change::Updated(key, self.published(at))
        } else {
            Change::Removed(key)
        }
    }

    /// END-3, END-5. After evaluation, the cycle's net value changes.
    /// A first empty publication gives an empty iterator, silence gives None.
    pub fn delta(&self, now: Time) -> Option<impl Iterator<Item = Change<'_, K, V>>> {
        let slots = self
            .table
            .cycle_slots(now, self.table.entries_at, |change| change.entry)?;
        Some(slots.map(|(at, state)| self.change(at, state & VALID != 0)))
    }

    /// TIME-7. Changes since the previous walk, for a reader that saw it.
    pub fn latest(&self, now: Time) -> impl Iterator<Item = Change<'_, K, V>> {
        self.table
            .latest_slots(now, self.table.entries_at, |change| change.entry)
            .map(|at| self.change(at, self.table.valid(at)))
    }
}

impl<K: Eq + Hash + Default, P: EntryParts> Dict<K, InPlace<P>> {
    /// TIME-7, TYPE-16. Changes the parts of one entry in place. One that has no value
    /// begins without any, so what it held before in this cycle is lost (TYPE-16i). A
    /// change that does nothing makes no entry and marks none.
    pub(super) fn change_parts(&mut self, key: K, change: P::Change) {
        let now = self.table.open;
        let gives = P::gives(&change);
        let found = self.table.find(&key).filter(|&at| self.table.valid(at));
        let mut edits = Edits::default();
        let at = if let Some(at) = found {
            // CTRL-13. A whole write already saved each leaf's initial stamp.
            if self.table.again {
                if let Some(visit) = self.table.later.visits.get_mut(&at) {
                    edits.before = std::mem::take(&mut visit.parts);
                }
                edits.before.resize(P::LEAVES as usize, None);
            }
            let Payload::Full(entry) = &mut self.table.slots[at].entry.0 else {
                unreachable!("a valid entry has a value");
            };
            if !entry.inside_mut().0.change(change, now, &mut edits) {
                if let Some(visit) = self.table.later.visits.get_mut(&at) {
                    visit.parts = edits.before;
                }
                return;
            }
            at
        } else if gives {
            let (at, previous) = self.slot(key, true);
            let old = &self.table.slots[previous.unwrap_or(at)].entry;
            let old = old.place().map(Stamped::inside);
            let mut parts = P::emptied(old.map(|entry| &entry.0), now);
            if self.table.again {
                // A recreated entry replaces all leaves, including the ones
                // that remain absent. Keep their history for later writes.
                let visit = self.table.later.visits.entry(at).or_default();
                let start = if previous.is_some() { None } else { old };
                edits = Edits::replacing(start, std::mem::take(&mut visit.parts));
            }
            parts.change(change, now, &mut edits);
            self.table.slots[at].entry.put(InPlace(parts));
            at
        } else {
            return;
        };
        // END-5. Replace the previous mark even when the entry stays valid.
        let mut state = HELD;
        if edits.valid {
            state |= VALID;
            if edits.written {
                state |= WRITTEN;
            }
        }
        self.table.mark(at, VALID | WRITTEN, state);
        if !edits.before.is_empty() {
            // The cycle and this walk can disagree in either direction.
            let later = &mut self.table.later;
            let visit = later.visits.get_mut(&at).unwrap();
            visit.parts = edits.before;
            if !edits.valid {
                return;
            }
            let old = visit.marks;
            visit.marks = (old & !WRITTEN) | if edits.walk_written { WRITTEN } else { 0 };
            later.net.replace(old, visit.marks);
        }
    }
}

/// Writes in one evaluation. Only the engine owns the guard, so a writer
/// cannot forget to settle the stamps.
pub struct Write<'a, K: Eq + Hash + Default, V> {
    dict: &'a mut Dict<K, V>,
}

impl<K: Eq + Hash + Default, V> Drop for Write<'_, K, V> {
    fn drop(&mut self) {
        self.dict.finish();
    }
}

impl<K: Eq + Hash + Default + Clone, V: Value> Write<'_, K, V> {
    /// END-3. Read the current output. Ticks and deltas are for readers
    /// after the evaluation ends.
    pub fn read(&self) -> &Dict<K, V> {
        self.dict
    }

    /// MAP-10. Start a member without publishing an entry value.
    pub fn enter(&mut self, key: K) -> Result<(), &'static str> {
        self.dict.table.check_write()?;
        let (at, _) = self.dict.slot(key, true);
        self.dict.table.mark(at, 0, HELD);
        Ok(())
    }

    /// TIME-7. Publish one entry. A removal permits a later write.
    pub fn set(&mut self, key: K, value: V) -> Result<(), &'static str> {
        // Reject a barred write before moving a removed entry.
        self.dict.table.admit(std::iter::once(&key))?;
        self.dict.set(key, value);
        Ok(())
    }

    /// END-10, TIME-7. Update an already bound member without hashing.
    /// A removed or foreign member returns false without editing anything.
    pub fn set_at(&mut self, id: EntryId, value: V) -> Result<bool, &'static str> {
        self.dict.table.check_write()?;
        let Some(at) = self.dict.table.resolve(id) else {
            return Ok(false);
        };
        if self.dict.table.barred {
            self.dict.table.check_entry(at)?;
        }
        self.dict.put(at, value);
        Ok(true)
    }

    /// END-5. Drop the key as well as its value, if present.
    pub fn remove(&mut self, key: &K) {
        self.dict.remove(key);
    }

    /// END-11, END-4. Invalidate only this child. Remember the barrier
    /// even for an absent key, without publishing or adding that key.
    pub fn invalidate_entry(&mut self, key: K) {
        self.dict.invalidate_entry(key);
    }

    /// END-4. Clear both planes and bar writes to the whole or any part.
    pub fn invalidate(&mut self) {
        self.dict.table.invalidate_all();
    }

    // Check the entire write before applying any of it (TIME-7).
    fn check(&self, updates: &[(K, V)]) -> Result<(), &'static str> {
        self.dict.table.admit(updates.iter().map(|(key, _)| key))
    }

    fn update(&mut self, updates: &[(K, V)]) -> Result<(), &'static str> {
        for (key, value) in updates {
            self.set(key.clone(), value.clone())?;
        }
        Ok(())
    }

    /// TIME-7. Publish every supplied entry and remove all omitted keys.
    pub fn replace(&mut self, values: &[(K, V)]) -> Result<(), &'static str> {
        self.check(values)?;
        self.dict.table.clear()?;
        self.update(values)
    }

    /// TYPE-16h. Apply a well-formed delta with disjoint updates and
    /// removals. Even an ignored removal can publish the first empty value.
    pub fn apply(&mut self, updates: &[(K, V)], removed: &[K]) -> Result<(), &'static str> {
        self.check(updates)?;
        self.dict.table.write_keys()?;
        for key in removed {
            self.remove(key);
        }
        self.update(updates)
    }
}
