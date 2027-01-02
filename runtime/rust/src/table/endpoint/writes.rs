//! What generated code reads and writes of a dictionary: entries by key, a whole
//! value, a change, and an `invalidate` of one entry. Each write that gives a
//! value after an `invalidate` in the same evaluation fails (END-4, TIME-7).

use super::{Dict, Key, Store};
use crate::collections::{DictDelta, Nullable};
use crate::memory::Stored;
use crate::piece::{Fault, Place};
use crate::table::dict;
use crate::table::reads::walked;
use crate::views::{In, Out, Time};

impl<K: Key, V: Stored> Dict<K, V> {
    /// How many entries it holds (COLL-1). One with no value is none (END-8).
    pub fn size(&self) -> usize {
        each!(self, table => table.valid) as usize
    }

    /// Whether it holds an entry of `key` (COLL-2).
    pub fn has(&self, key: &K) -> bool {
        each!(self, table => table.find(key).is_some_and(|at| table.valid(at)))
    }

    /// The keys of its entries, in no promised order, without those whose entry has no
    /// value (END-8).
    pub fn valid_keys(&self) -> impl Iterator<Item = K> {
        (0..self.slots().count())
            .filter(move |at| self.value(*at).is_some())
            .map(move |at| self.key(at))
    }

    /// Its entries, in no promised order, without those that have no value (END-8).
    pub fn entries(&self) -> impl Iterator<Item = (K, V)>
    where
        V: Clone,
    {
        (0..self.slots().count()).filter_map(move |at| {
            let value = self.value(at)?.clone();
            walked();
            Some((self.key(at), value))
        })
    }
}

impl<K: Key, V: Stored> Nullable for Dict<K, V> {
    fn is_null(&self) -> bool {
        each!(self, table => table.null)
    }

    fn empty(out: &mut Out<'_, Self>, at: Place) -> Result<(), Fault> {
        out.admit(std::iter::empty(), at)?;
        out.edit().table.remove_all();
        Ok(())
    }

    fn mark(out: &mut Out<'_, Self>, null: bool) {
        out.edit().table.null = null;
    }
}

impl<K: Key, V: Stored> Out<'_, Dict<K, V>> {
    /// Refuses, at `at`, a write that gives one of `keys` a value after the
    /// evaluation invalidated the whole or that entry. Nothing is written before.
    pub(super) fn admit<'k>(
        &mut self,
        keys: impl Iterator<Item = &'k K>,
        at: Place,
    ) -> Result<(), Fault> {
        let admitted = self.edit().table.admit(keys);
        admitted.map_err(|code| Fault::new(code, at))
    }

    /// Publishes one entry: `out[key] = value`.
    pub fn put(&mut self, key: K, value: V, at: Place) -> Result<(), Fault> {
        self.admit(std::iter::once(&key), at)?;
        self.set(key, value);
        Ok(())
    }

    /// Publishes the dictionary of these entries, each of them also where it has the
    /// value it had, and removes every other key (TIME-7). Of two with one key the
    /// last counts.
    pub fn replace(&mut self, entries: Vec<(K, V)>, at: Place) -> Result<(), Fault> {
        self.admit(entries.iter().map(|(key, _)| key), at)?;
        let dict = self.edit();
        dict.table.remove_all();
        for (key, value) in entries {
            dict.set_endpoint(key, value);
        }
        self.settle();
        Ok(())
    }

    /// Publishes a change (TYPE-16). It walks over no other entry. A removal of a key
    /// that is not there is ignored, and a change of nothing makes only a dictionary
    /// with no value tick (END-3).
    pub fn apply(&mut self, delta: DictDelta<K, V>, at: Place) -> Result<(), Fault> {
        self.apply_each(
            delta,
            at,
            |_| true,
            |dict, key, value| {
                dict.set_endpoint(key, value);
            },
        )
    }

    /// Publishes a change that has a `C` for an entry. `gives` says whether one gives
    /// the entry a value, which an `invalidate` bars, and `update` writes one.
    pub(super) fn apply_each<C>(
        &mut self,
        delta: DictDelta<K, C>,
        at: Place,
        gives: impl Fn(&C) -> bool,
        update: impl Fn(&mut dict::Dict<K, V>, K, C),
    ) -> Result<(), Fault> {
        let given = delta.updated.iter().filter(|(_, change)| gives(change));
        self.admit(given.map(|(key, _)| key), at)?;
        let dict = self.edit();
        dict.table.wrote = true;
        for key in &delta.removed {
            dict.remove(key);
        }
        for (key, change) in delta.updated {
            update(dict, key, change);
        }
        self.settle();
        Ok(())
    }

    /// Takes the value of one entry away, and leaves its key: `invalidate(out[key])`
    /// (END-11).
    pub fn invalidate_entry(&mut self, key: K) {
        if self.edit().invalidate_entry(key) {
            self.settle();
        }
    }

    /// The value of an entry after the writes so far.
    pub fn entry(&self, key: &K) -> Option<&V> {
        let dict = self.stored();
        dict.value(each!(dict, table => table.find(key))?)
    }

    /// When an entry was last published before this evaluation, or `None` where it
    /// had no value then (END-6).
    pub fn entry_modified(&self, key: &K) -> Option<Time> {
        match &self.stored().store {
            Store::Own(dict) => dict.entry(key, self.now()).last_modified(),
            Store::Members(..) => unreachable!("a node does not write the result of a `map`"),
        }
    }
}

impl<K: Key, V: Stored> In<'_, Dict<K, V>> {
    /// Whether it has a value and each of its keys has one (END-7, TIME-9). A held null
    /// is all valid.
    pub fn all_valid(self) -> bool {
        self.value()
            .is_some_and(|dict| each!(dict, table => table.null || table.valid == table.held))
    }

    /// What it published in this cycle (END-3), or `None` where it did not tick.
    pub fn delta(self) -> Option<DictDelta<K, V>>
    where
        V: Clone,
    {
        if !self.modified() {
            return None;
        }
        let updated = self.updated();
        let updated = updated.filter_map(|(key, entry)| Some((key, entry.value()?.clone())));
        Some(DictDelta {
            updated: updated.collect(),
            removed: self.removed().collect(),
        })
    }
}
