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
use crate::views::{In, News, Out};

impl<V: Stored> Out<'_, Dict<i64, V>> {
    /// Publishes a change of a list (TYPE-16d to TYPE-16h). It fails at `at`, before any
    /// write, for a position that the list cannot have.
    pub(crate) fn apply_positions(&mut self, delta: ListDelta<V>, at: Place) -> Result<(), Fault> {
        let size = i64::from(each!(self.stored(), table => table.held));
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

impl<V: Stored> In<'_, Dict<i64, V>> {
    /// The size of a list before the cycle and now. To a graph that started in the cycle
    /// it was empty (CTRL-2).
    pub(crate) fn sizes(self) -> (i64, i64) {
        let Some(dict) = self.place().map(|place| place.inside()) else {
            return (0, 0);
        };
        let size = i64::from(each!(dict, table => table.held));
        if self.first_seen() {
            return (0, size);
        }
        let changes = dict
            .looked_at(self.now(), false)
            .map(|(.., marks)| i64::from(marks & WAS_HELD != 0) - i64::from(marks & HELD != 0));
        (size + changes.sum::<i64>(), size)
    }

    /// The elements of a list in their order, or `None` where one has no value (TIME-1).
    pub(crate) fn elements(self) -> Option<Vec<V>>
    where
        V: Clone,
    {
        let size = self.sizes().1;
        let elements = (0..size).map(|position| self.child(position).value().cloned());
        self.valid().then(|| elements.collect())?
    }
}
