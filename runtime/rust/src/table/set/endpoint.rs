//! A set as the output of a node: what [`Out`] and [`In`] show of the table to
//! generated code. A set has no child endpoints (TIME-9), so only its members
//! are read and written.
//!
//! All edits through one output belong to one evaluation (END-5), which ends with
//! the body on every way out of it (ERR-5).

use super::Set;
use crate::collections::SetDelta;
use crate::piece::{Fault, Place};
use crate::table::endpoint::Key;
use crate::table::{Hash, Stored, Table};
use crate::views::{In, Out};

impl<K: Key> Set<K> {
    /// How many members it has (COLL-1).
    pub fn size(&self) -> usize {
        self.table.held as usize
    }

    /// Whether `key` is a member (COLL-3).
    pub fn has(&self, key: &K) -> bool {
        self.table.find(key).is_some()
    }

    /// Its members, in no promised order.
    pub fn members(&self) -> impl Iterator<Item = K> {
        let table = &self.table;
        table.members().map(move |at| table.key(at).clone())
    }
}

impl<K: Stored + Eq + Hash + Default> Out<'_, Set<K>> {
    /// The table, in an evaluation that the first call begins.
    pub(super) fn edit(&mut self) -> &mut Table<K> {
        if self.finish.is_none() {
            let now = self.now();
            self.inside().table.begin(now);
            self.finish = Some(|set| {
                set.table.finish();
            });
        }
        &mut self.inside().table
    }

    /// Stamps the set with what this evaluation did so far (END-5). A set that is
    /// given what it has is no tick (TIME-7).
    fn settle(&mut self) {
        let was = self.was_valid();
        let table = &self.inside().table;
        let (valid, changed) = (!table.invalidated, table.so_far().1);
        if valid && (changed || !was) {
            self.publish();
        } else if !valid && was {
            self.lose_value();
        } else {
            self.take_back();
        }
    }
}

impl<K: Key> Out<'_, Set<K>> {
    /// Publishes the set of these members: `out = {a, b}` (TIME-7). It fails at `at`
    /// after an `invalidate(out)` in the same evaluation (END-4).
    pub fn replace(&mut self, members: Vec<K>, at: Place) -> Result<(), Fault> {
        let fails = |code| Fault::new(code, at);
        let table = self.edit();
        table.clear().map_err(fails)?;
        for key in members {
            table.enter(key).map_err(fails)?;
        }
        self.settle();
        Ok(())
    }

    /// Publishes a change (TYPE-16). A removal of what is no member is ignored, and
    /// a change of nothing makes only a set with no value tick (END-3).
    pub fn apply(&mut self, delta: SetDelta<K>, at: Place) -> Result<(), Fault> {
        let fails = |code| Fault::new(code, at);
        let table = self.edit();
        table.write_keys().map_err(fails)?;
        for key in delta.removed {
            if let Some(slot) = table.find(&key) {
                table.leave(slot);
            }
        }
        for key in delta.added {
            table.enter(key).map_err(fails)?;
        }
        self.settle();
        Ok(())
    }
}

impl<K: Key> In<'_, Set<K>> {
    /// What it published in this cycle (END-3), or `None` where it did not tick. For
    /// a graph that started in it, all members are added (CTRL-2).
    pub fn delta(self) -> Option<SetDelta<K>> {
        let set = self.value().filter(|_| self.modified())?;
        let mut delta = SetDelta::default();
        if self.first_seen() {
            delta.added = set.members().collect();
            return Some(delta);
        }
        let table = &set.table;
        for (at, _) in table.changes(self.now()).filter(|(_, change)| change.key) {
            let to = if table.held(at) {
                &mut delta.added
            } else {
                &mut delta.removed
            };
            to.push(table.key(at).clone());
        }
        Some(delta)
    }
}
