//! A set as the output of a node: what [`Out`] and [`In`] show of the table to
//! generated code. A set has no child endpoints (TIME-9), so only its members
//! are read and written.
//!
//! All edits through one output belong to one evaluation (END-5), which ends with
//! the body on every way out of it (ERR-5).

use super::{KeyChange, Set};
use crate::collections::{Nullable, SetDelta};
use crate::keep::After;
use crate::memory::Stamped;
use crate::piece::{Fault, Place};
use crate::table::endpoint::{Dict, Key};
use crate::table::reads::walked;
use crate::table::slots::Seen;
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
        if !self.edits() {
            let now = self.now();
            self.inside().begin(now);
            self.after = Some(
                const {
                    &After::Finish(|set: &mut Set<K>| {
                        set.finish();
                    })
                },
            );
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

impl<K: Key> Out<'_, Set<K>> {
    /// SET-1. Does what the latest evaluation of a dictionary did to its keys, those of
    /// entries with no value among them (MAP-10). A change of a value alone is no tick.
    ///
    /// A graph may be walked again at one time. What an earlier walk did is here already,
    /// so only the latest counts, and not the net change of the cycle (CTRL-13). `seen` is
    /// what the reader has read: of another dictionary in the same place it takes the keys
    /// as they are (TYPE-16, END-10).
    pub(crate) fn follow_keys<V: Stored>(&mut self, input: In<'_, Dict<K, V>>, seen: &mut Seen) {
        const FRESH: &str = "nothing invalidated the keys in this evaluation";
        let now = self.now();
        let dict = input.place().map(Stamped::inside);
        let Some(dict) = dict.filter(|dict| input.valid() || dict.keys_valid(now)) else {
            *seen = Seen::default();
            return self.invalidate();
        };
        let keys = dict.slots();
        let (replaced, touched) = seen.gather(keys, now);
        // CTRL-2. So does a reader that is new to the dictionary.
        let whole = replaced || input.first_seen() || !self.valid();
        let table = &mut self.edit().table;
        // A dictionary with no key gives the empty set, which has a value (TIME-9).
        table.write_keys().expect(FRESH);
        let count = if whole { keys.count() } else { 0 };
        let walked: &[u32] = if whole { &[] } else { touched };
        for at in (0..count).chain(walked.iter().copied()) {
            let look = keys.look(at);
            if look.held {
                if table.find(look.key).is_none() {
                    table.enter(look.key.clone()).expect(FRESH);
                }
            } else if !whole && let Some(own) = table.find(look.key) {
                table.leave(own);
            }
        }
        if whole {
            for own in 0..table.slots() {
                if table.held(own) && keys.member(table.key(own)).is_none() {
                    table.leave(own);
                }
            }
        }
        self.settle();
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

/// What a set of keys holds and publishes after each walk of a dictionary.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::{Evaluation, Time};

    type Book = Stamped<Dict<i64, i64>>;
    /// The set, and what its node has read.
    type Keys = (Stamped<Set<i64>>, Seen);

    fn made() -> (Book, Keys) {
        let (book, keys) = (Dict::default(), Set::default());
        (
            Stamped::never(book),
            (Stamped::never(keys), Seen::default()),
        )
    }

    /// One walk at `now` of a dictionary, edited by `edit`, and of its keys after it. Gives
    /// the members that came and those that left, in order, or `None` for no tick.
    fn walk(
        (book, (keys, seen)): &mut (Book, Keys),
        now: Time,
        edit: impl FnOnce(&mut Out<'_, Dict<i64, i64>>),
    ) -> Option<(Vec<i64>, Vec<i64>)> {
        edit(&mut Evaluation::new(book, now));
        Evaluation::new(keys, now).follow_keys(In::new(book, now), seen);
        let mut delta = In::new(keys, now).delta()?;
        delta.added.sort_unstable();
        delta.removed.sort_unstable();
        Some((delta.added, delta.removed))
    }

    /// SET-1, TIME-7: an entry that leaves and comes back in one cycle is no change, nor is
    /// a new value of one.
    #[test]
    fn only_a_change_of_membership_ticks() {
        let mut of = made();
        assert_eq!(walk(&mut of, 1, |_| {}), None);
        assert!(!In::new(&of.1.0, 1).valid());
        let came = walk(&mut of, 2, |out| {
            out.set(1, 10);
            out.set(2, 20);
        });
        assert_eq!(came, Some((vec![1, 2], vec![])));
        assert_eq!(walk(&mut of, 3, |out| out.set(1, 11)), None);
        let back = walk(&mut of, 4, |out| {
            out.remove(1);
            out.set(1, 12);
        });
        assert_eq!(back, None);
        let moved = walk(&mut of, 5, |out| {
            out.remove(1);
            out.set(3, 30);
        });
        assert_eq!(moved, Some((vec![3], vec![1])));
    }

    /// TIME-9, END-4: the keys of an empty dictionary are a value, and go with the whole.
    #[test]
    fn they_have_a_value_while_the_dictionary_has() {
        let mut of = made();
        assert_eq!(walk(&mut of, 1, |out| out.clear()), Some((vec![], vec![])));
        assert_eq!(
            walk(&mut of, 2, |out| out.set(1, 10)),
            Some((vec![1], vec![]))
        );
        assert_eq!(walk(&mut of, 3, |out| out.invalidate()), None);
        assert!(In::new(&of.1.0, 3).lost());
        assert_eq!(
            walk(&mut of, 4, |out| out.set(1, 10)),
            Some((vec![1], vec![]))
        );
    }

    /// CTRL-13, TIME-2: a second walk takes back a member that the first one added.
    #[test]
    fn a_later_walk_counts_alone() {
        let mut of = made();
        walk(&mut of, 1, |out| out.set(1, 10));
        walk(&mut of, 2, |out| out.set(2, 20));
        walk(&mut of, 2, |out| out.remove(2));
        let held: Vec<_> = of.1.0.inside().members().collect();
        assert_eq!(held, [1]);
    }
}
