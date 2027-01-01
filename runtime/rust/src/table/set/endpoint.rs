//! A set as the output of a node: what [`Out`] and [`In`] show of the table to
//! generated code. A set has no child endpoints (TIME-9), so only its members
//! are read and written.
//!
//! All edits through one output belong to one evaluation (END-5), which ends with
//! the body on every way out of it (ERR-5).

use super::{KeyChange, Set};
use crate::collections::{Nullable, SetDelta};
use crate::piece::{Fault, Place};
use crate::table::endpoint::Key;
use crate::table::reads::walked;
use crate::table::{Hash, Stored};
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
        table.members().map(move |at| {
            walked();
            table.key(at).clone()
        })
    }
}

impl<K: Stored + Eq + Hash + Default> Out<'_, Set<K>> {
    /// The set, in an evaluation that the first call begins.
    pub(super) fn edit(&mut self) -> &mut Set<K> {
        if self.finish.is_none() {
            let now = self.now();
            self.inside().begin(now);
            self.finish = Some(|set| {
                set.finish();
            });
        }
        self.inside()
    }

    /// Stamps the set with what this evaluation did so far (END-5). A set that is
    /// given what it has is no tick (TIME-7).
    fn settle(&mut self) {
        let was = self.was_valid();
        let table = &self.inside().table;
        let (valid, changed, null) = (!table.invalidated, table.so_far().1, table.null);
        // TYPE-9. An empty set in place of a null is a change, and has no new member.
        let changed = changed || self.null_changed(null);
        if valid && (changed || !was) {
            self.publish();
        } else if !valid && was {
            self.lose_value();
        } else {
            self.take_back();
        }
    }
}

impl<K: Key> Nullable for Set<K> {
    fn is_null(&self) -> bool {
        self.table.null
    }

    fn empty(out: &mut Out<'_, Self>, at: Place) -> Result<(), Fault> {
        let emptied = out.edit().replace(std::iter::empty());
        emptied.map_err(|code| Fault::new(code, at))
    }

    fn mark(out: &mut Out<'_, Self>, null: bool) {
        out.edit().table.null = null;
    }
}

impl<K: Key> Out<'_, Set<K>> {
    /// Publishes the set of these members: `out = {a, b}` (TIME-7). It fails at `at`
    /// after an `invalidate(out)` in the same evaluation (END-4).
    pub fn replace(&mut self, members: Vec<K>, at: Place) -> Result<(), Fault> {
        let written = self.edit().replace(members);
        written.map_err(|code| Fault::new(code, at))?;
        self.settle();
        Ok(())
    }

    /// Publishes a change (TYPE-16). A removal of what is no member is ignored, and
    /// a change of nothing makes only a set with no value tick (END-3).
    pub fn apply(&mut self, delta: SetDelta<K>, at: Place) -> Result<(), Fault> {
        let written = self.edit().apply(delta.added, delta.removed);
        written.map_err(|code| Fault::new(code, at))?;
        self.settle();
        Ok(())
    }
}

impl<K: Key> Out<'_, Set<K>> {
    /// CTRL-13. Copies the set of another output that ticked or lost its value: whole
    /// where that is new to the readers, and otherwise by what its latest evaluation
    /// changed. A tick is one even with the same members.
    pub(crate) fn retain_set(&mut self, input: In<'_, Set<K>>, whole: bool) {
        const FRESH: &str = "nothing invalidated the copy in this evaluation";
        let Some(source) = input.value() else {
            return self.invalidate();
        };
        if whole {
            self.edit().replace(source.members()).expect(FRESH);
            return self.publish();
        }
        let keys = source.keys(self.now());
        let added = keys.latest().filter_map(|change| match change {
            KeyChange::Added(key) => Some(key.clone()),
            KeyChange::Removed(_) => None,
        });
        let removed = keys.latest().filter_map(|change| match change {
            KeyChange::Removed(key) => Some(key.clone()),
            KeyChange::Added(_) => None,
        });
        self.edit().apply(added, removed).expect(FRESH);
        self.publish();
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
        for change in set.keys(self.now()).delta().into_iter().flatten() {
            match change {
                KeyChange::Added(key) => delta.added.push(key.clone()),
                KeyChange::Removed(key) => delta.removed.push(key.clone()),
            }
        }
        Some(delta)
    }
}
