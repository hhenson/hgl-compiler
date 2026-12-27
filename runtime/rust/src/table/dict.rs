//! The hand-wired Rust engine's dictionary. One Table owns membership,
//! identity and the deltas of both planes. The slots hold
//! ordinary 3a values, each published as a whole. A mapped member can
//! live without a value (MAP-10). Nested endpoint writes belong to 3c.

use super::{
    EntryId, Field, HELD, INVALIDATED, NEVER, Table, Time, VALID, WRITTEN, hash, record, set::Keys,
};
use crate::types::{Str, Value};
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
    table: Table<K, Cell<V>>,
}

impl<K: Stored + Value + Eq + Hash + Default, V: Value> Default for Dict<K, V> {
    fn default() -> Self {
        // TYPE-1, TYPE-14. Rust equality and hashing alone do not admit a key.
        const { assert!(K::KEY, "not a dictionary key") };
        Self {
            table: Table::empty(),
        }
    }
}

/// The payload of a dictionary slot. Only the key view exposes its type.
pub struct Cell<V> {
    stamp: Stamp,
    // Retain a removed value through the cycle. Only VALID permits a read.
    // Option also represents a slot that has never owned a V. For f64
    // its tag and padding cost 8 B beyond the study in memory-types §3.
    value: Option<V>,
}

impl<V> Default for Cell<V> {
    fn default() -> Self {
        Self {
            stamp: Stamp::default(),
            value: None,
        }
    }
}

// references.md §4.1. The low bit records absence before the cycle.
// Shifting right restores even a negative (loss) time. The engine's
// microsecond range leaves the high bit free for the sign.
#[derive(Default, Clone, Copy)]
struct Stamp(Time);

const _: () = assert!(FOREVER <= Time::MAX / 2);

impl Stamp {
    fn time(self) -> Time {
        self.0 >> 1
    }

    fn held_before(self, now: Time) -> bool {
        let time = self.time();
        if time.abs() == now {
            self.0 & 1 == 0 && time != NEVER
        } else {
            time > NEVER
        }
    }

    fn publish(&mut self, now: Time, valid: bool) {
        // On a rewalk even a loss can follow a first publication at now.
        record(Field::Stamp, self);
        let absent = !self.held_before(now);
        let time = if valid { now } else { -now };
        self.0 = (time << 1) | Time::from(absent);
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
        self.stamp.held_before(self.now)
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
        self.table.begin_with(now, |cell, held| {
            cell.value = None;
            if !held {
                cell.stamp = Stamp::default();
            }
        });
        run(&mut Write {
            dict: self,
            barred: false,
        })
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
            stamp: at.map_or_else(Stamp::default, |at| self.table.slots[at].entry.stamp),
            value: at.and_then(|at| self.value(at)),
            now,
        }
    }

    fn value(&self, at: u32) -> Option<&V> {
        self.table.valid(at).then(|| self.published(at))
    }

    fn published(&self, at: u32) -> &V {
        let value = &self.table.slots[at].entry.value;
        record(Field::Entry, value);
        value.as_ref().unwrap()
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

/// Writes in one evaluation. Only the engine owns the guard, so a writer
/// cannot forget to settle the stamps.
pub struct Write<'a, K: Eq + Hash + Default, V> {
    dict: &'a mut Dict<K, V>,
    barred: bool,
}

impl<K: Eq + Hash + Default, V> Drop for Write<'_, K, V> {
    fn drop(&mut self) {
        let table = &mut self.dict.table;
        let now = table.open;
        table.finish_with(|cell, valid| cell.stamp.publish(now, valid));
    }
}

impl<K: Eq + Hash + Default + Clone, V: Value> Write<'_, K, V> {
    /// END-3. Read the current output. Ticks and deltas are for readers
    /// after the evaluation ends.
    pub fn read(&self) -> &Dict<K, V> {
        self.dict
    }

    fn slot(&mut self, key: K) -> u32 {
        let (at, retired) = self.dict.table.slot(key);
        let slots = &mut self.dict.table.slots;
        if let Some(old) = retired {
            // END-10. New identity on a rewalk, same cycle baseline.
            slots[at].entry.stamp = slots[old].entry.stamp;
        }
        at
    }

    /// MAP-10. Start a member without publishing an entry value.
    pub fn enter(&mut self, key: K) -> Result<(), &'static str> {
        self.dict.table.check_write()?;
        let at = self.slot(key);
        self.dict.table.mark(at, 0, HELD);
        Ok(())
    }

    /// TIME-7. Publish one entry. A removal permits a later write.
    pub fn set(&mut self, key: K, value: V) -> Result<(), &'static str> {
        self.dict.table.check_write()?;
        let at = self.slot(key);
        self.publish(at, value)
    }

    /// END-10, TIME-7. Update an already bound member without hashing.
    /// A removed or foreign member returns false without editing anything.
    pub fn set_at(&mut self, id: EntryId, value: V) -> Result<bool, &'static str> {
        self.dict.table.check_write()?;
        let Some(at) = self.dict.table.resolve(id) else {
            return Ok(false);
        };
        self.publish(at, value)?;
        Ok(true)
    }

    fn publish(&mut self, at: u32, value: V) -> Result<(), &'static str> {
        if self.barred {
            self.dict.table.check_entry(at)?;
        }
        self.dict.table.slots[at].entry.value = Some(value);
        self.dict.table.mark(at, 0, HELD | VALID | WRITTEN);
        Ok(())
    }

    /// END-5. Drop the key as well as its value, if present.
    pub fn remove(&mut self, key: &K) {
        let table = &mut self.dict.table;
        if let Some(at) = table.find(key) {
            table.leave(at);
        }
    }

    /// END-11, END-4. Invalidate only this child. Remember the barrier
    /// even for an absent key, without publishing or adding that key.
    pub fn invalidate_entry(&mut self, key: K) {
        let at = self.slot(key);
        let table = &mut self.dict.table;
        if table.held(at) {
            table.invalidate(at);
        } else {
            let wrote = table.wrote;
            table.mark(at, 0, INVALIDATED);
            table.wrote = wrote;
        }
        self.barred = true;
    }

    /// END-4. Clear both planes and bar writes to the whole or any part.
    pub fn invalidate(&mut self) {
        self.dict.table.invalidate_all();
    }

    // Check the entire write before applying any of it (TIME-7).
    fn check(&self, updates: &[(K, V)]) -> Result<(), &'static str> {
        let table = &self.dict.table;
        table.check_write()?;
        if self.barred {
            for (key, _) in updates {
                if let Some(at) = table.locate(key, hash(key)) {
                    table.check_entry(at)?;
                }
            }
        }
        Ok(())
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
