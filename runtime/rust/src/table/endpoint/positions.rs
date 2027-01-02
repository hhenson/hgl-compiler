//! A list that grows, as the dictionary of its positions (MAP-6): position `n` is the key
//! `n`, and the keys are always `0..size`. A position without a value is a key without one.
//!
//! Two things are a list's own. A change of size alone is a tick of a list that has a
//! value, where keys alone are none of a dictionary (TYPE-16, MAP-10). And a change says
//! what the size becomes.

use super::{Dict, HELD, Store};
use crate::collections::ListDelta;
use crate::memory::Stored;
use crate::piece::{Fault, Place};
use crate::table::WAS_HELD;
use crate::views::{In, News, Out, Time};

impl<V: Stored> Dict<i64, V> {
    /// How many positions it has, with those that have no value (TIME-1).
    fn length(&self) -> i64 {
        i64::from(each!(self, table => table.held))
    }

    /// The position that `index` names, where one below zero counts from the end
    /// (EXPR-7). It can be one that the list does not have.
    fn counted(&self, index: i64) -> i64 {
        if index < 0 {
            index.saturating_add(self.length())
        } else {
            index
        }
    }

    /// The list as an ordinary value (TIME-1), with `gap` at each position that has no
    /// value. `None` where there is such a position and no `gap`.
    pub fn listed(&self, gap: Option<V>) -> Option<Vec<V>>
    where
        V: Clone,
    {
        let elements = (0..self.length()).map(|position| {
            let at = each!(self, table => table.find(&position))?;
            self.value(at).cloned().or_else(|| gap.clone())
        });
        elements.collect()
    }

    /// The length of that value (COLL-1), without making it. `gaps` says whether a
    /// position without a value has one there.
    pub fn listed_length(&self, gaps: bool) -> Option<usize> {
        let whole = each!(self, table => table.valid == table.held);
        (gaps || whole).then_some(each!(self, table => table.held) as usize)
    }
}

impl<V: Stored> Out<'_, Dict<i64, V>> {
    /// Publishes the list of these elements, each of them also where it has the value it
    /// had (TIME-7).
    pub fn replace_positions(&mut self, elements: Vec<V>, at: Place) -> Result<(), Fault> {
        self.replace((0..).zip(elements).collect(), at)?;
        // A tail that goes can have had no value.
        self.settle_positions();
        Ok(())
    }

    /// Publishes one position: `out[index] = value`. One at the end of the list or past it
    /// extends that, and one before its start fails (IDX-7).
    pub fn put_position(&mut self, index: i64, value: V, at: Place) -> Result<(), Fault> {
        let position = self.stored().counted(index);
        let delta = ListDelta {
            updated: vec![(position, value)],
            ..ListDelta::default()
        };
        self.apply_positions(delta, at)
    }

    /// Takes the value of one position away, and leaves the size: `invalidate(out[index])`
    /// (END-11).
    pub fn invalidate_position(&mut self, index: i64) {
        let position = self.stored().counted(index);
        // END-5. The same evaluation can have changed the size, which is a tick.
        if position >= 0 && self.edit().invalidate_entry(position) {
            self.settle_positions();
        }
    }

    /// When a position was last published before this evaluation, or `None` where it had no
    /// value then (END-6).
    pub fn position_modified(&self, index: i64) -> Option<Time> {
        self.entry_modified(&self.stored().counted(index))
    }

    /// The value at a position after the writes so far: `out[index]`.
    pub fn at_position(&self, index: i64) -> Option<&V> {
        self.entry(&self.stored().counted(index))
    }

    /// Publishes a change of a list (TYPE-16d to TYPE-16h). It fails at `at`, before any
    /// write, for a position that the list cannot have.
    pub fn apply_positions(&mut self, delta: ListDelta<V>, at: Place) -> Result<(), Fault> {
        let size = self.stored().length();
        let last = delta.updated.iter().map(|(position, _)| *position).max();
        let size_after = match delta.size_modified {
            // A count to reduce it by.
            Some(less @ ..0) => size.saturating_add(less).max(0),
            Some(size) => size,
            None => last.map_or(size, |last| size.max(last.saturating_add(1))),
        };
        let updated = delta.updated.iter().map(|(position, _)| position);
        let outside = updated
            .clone()
            .any(|position| !(0..size_after).contains(position));
        if outside || delta.removed.iter().any(|position| *position < 0) {
            return Err(Fault::new("value.index_out_of_range", at));
        }
        self.admit(updated, at)?;
        let dict = self.edit();
        dict.table.wrote = true;
        for position in &delta.removed {
            if let Some(slot) = dict.table.find(position)
                && dict.table.valid(slot)
            {
                dict.table.lost(slot);
            }
        }
        for position in size_after..size {
            dict.remove(&position);
        }
        for position in size..size_after {
            let entered = dict.table.enter(position);
            entered.map_err(|code| Fault::new(code, at))?;
        }
        for (position, value) in delta.updated {
            dict.set_endpoint(position, value);
        }
        self.settle_positions();
        Ok(())
    }

    /// [`settle`](Out::settle) for a list, which a change of its size alone ticks.
    pub(crate) fn settle_positions(&mut self) -> News {
        let news = self.settle();
        if news == News::Keys && self.valid() {
            self.publish();
            return News::Value;
        }
        news
    }
}

impl<'c, V: Stored> In<'c, Dict<i64, V>> {
    /// The size of a list before the cycle and now. To a graph that started in the cycle
    /// it was empty (CTRL-2).
    pub(crate) fn sizes(self) -> (i64, i64) {
        let Some(dict) = self.place().map(|place| place.inside()) else {
            return (0, 0);
        };
        let size = dict.length();
        if self.first_seen() {
            return (0, size);
        }
        let changes = dict
            .looked_at(self.now(), false)
            .map(|(.., marks)| i64::from(marks & WAS_HELD != 0) - i64::from(marks & HELD != 0));
        (size + changes.sum::<i64>(), size)
    }

    /// The child at a position. One that the list does not have gives a view with no
    /// value (TIME-9).
    pub fn at_position(self, index: i64) -> In<'c, V> {
        let dict = self.place().map(|place| place.inside());
        dict.map_or_else(In::absent, |dict| self.child(dict.counted(index)))
    }

    /// What the list published in this cycle (END-3, TYPE-16e), by position, or `None`
    /// where it did not tick.
    pub fn position_delta(self) -> Option<ListDelta<V>>
    where
        V: Clone,
    {
        let delta = self.delta()?;
        let (mut updated, mut removed) = (delta.updated, delta.removed);
        updated.sort_unstable_by_key(|(position, _)| *position);
        removed.sort_unstable();
        let (before, size) = self.sizes();
        // TYPE-16e, item 6. The positions that a shrink drops, also one with no value.
        let lost = removed.partition_point(|position| *position < size);
        if size < before {
            removed.truncate(lost);
            removed.extend(size..before);
        }
        Some(ListDelta {
            updated,
            removed,
            size_modified: (before != size).then_some(size),
        })
    }
}
