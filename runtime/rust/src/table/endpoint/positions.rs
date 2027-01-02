//! A list that grows, as the dictionary of its positions (MAP-6): position `n` is the key
//! `n`, and the keys are always `0..size`. A position without a value is a key without one.
//!
//! Two things are a list's own. A change of size alone is a tick of a list that has a
//! value, where keys alone are none of a dictionary (TYPE-16, MAP-10). And a change says
//! what the size becomes.

use super::{Dict, HELD, Store};
use crate::collections::ListDelta;
use crate::error::CapturedError;
use crate::memory::Stored;
use crate::piece::{Fault, Place};
use crate::table::WAS_HELD;
use crate::types::Str;
use crate::views::{In, News, Out, Time};

/// Local diagnostic (ERR-1, uncoded execution failure): growing past the table's slot limit
/// fails cleanly without allocating gaps or panicking. The specification catalogues no
/// execution code for this engine limit, so the local failure carries no code and satisfies
/// no coded expectation.
fn table_slot_limit(at: Place) -> Fault {
    CapturedError::made(Str::from("the list exceeds the table slot limit"), None).raised_at(at)
}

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
        let entries: Vec<_> = (0_i64..).zip(elements).collect();
        self.admit(entries.iter().map(|(key, _)| key), at)?;
        let size = self.stored().length();
        let after = i64::try_from(entries.len()).unwrap_or(i64::MAX);
        if !self.edit().table.can_grow_positions(size, after) {
            return Err(table_slot_limit(at));
        }
        self.replace(entries, at)?;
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
    /// write, for a position that the list cannot have or a size past the table's slot
    /// capacity.
    pub fn apply_positions(&mut self, delta: ListDelta<V>, at: Place) -> Result<(), Fault> {
        let size = self.stored().length();
        let last = delta.updated.iter().map(|(position, _)| *position).max();
        let size_after: i128 = match delta.size_modified {
            // A count to reduce it by.
            Some(less @ ..0) => i128::from(size.saturating_add(less).max(0)),
            Some(size) => i128::from(size),
            None => last.map_or(i128::from(size), |last| {
                i128::from(size).max(i128::from(last) + 1)
            }),
        };
        let updated = delta.updated.iter().map(|(position, _)| position);
        let outside = updated
            .clone()
            .any(|position| !(0..size_after).contains(&i128::from(*position)));
        if outside || delta.removed.iter().any(|position| *position < 0) {
            return Err(Fault::new("value.index_out_of_range", at));
        }
        self.admit(updated, at)?;
        let dict = self.edit();
        let size_after = i64::try_from(size_after)
            .ok()
            .filter(|&after| dict.table.can_grow_positions(size, after))
            .ok_or_else(|| table_slot_limit(at))?;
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
    /// it was empty (CTRL-2), and a nullable list leaving a held null starts from no
    /// published positions even if gap-only growth left empty slots behind the null
    /// (TIME-9, TYPE-16e).
    pub(crate) fn sizes(self) -> (i64, i64) {
        let Some(dict) = self.place().map(|place| place.inside()) else {
            return (0, 0);
        };
        let size = dict.length();
        let left_null =
            each!(dict, table => table.open == self.now() && table.was_null && !table.null);
        if self.first_seen() || left_null {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::Stamped;
    use crate::outer::LEFT;
    use crate::views::Evaluation;

    const AT: Place = Place {
        file: "m.hgl",
        line: 1,
    };

    /// Local diagnostic (ERR-1, uncoded execution failure), TYPE-16e, TYPE-16f, TIME-7:
    /// writing past the table's slot limit fails with a local uncoded error before
    /// allocating gap entries or panicking, leaving the list unchanged.
    #[test]
    fn a_write_past_the_table_slot_limit_fails_without_allocating_gaps() {
        let mut list = Stamped::never(Dict::<i64, i64>::default());
        for index in [i64::from(u32::MAX), i64::from(LEFT), i64::MAX] {
            let err = Evaluation::new(&mut list, 1)
                .put_position(index, 7, AT)
                .unwrap_err();
            assert_eq!((err.reported_code(), err.at), (None, AT));
            assert!(!In::new(&list, 1).valid());
            assert_eq!(list.inside().slots().count(), 0);
        }
        let grow = ListDelta {
            size_modified: Some(i64::from(u32::MAX) + 1),
            ..ListDelta::default()
        };
        let err = Evaluation::new(&mut list, 2)
            .apply_positions(grow, AT)
            .unwrap_err();
        assert_eq!((err.reported_code(), err.at), (None, AT));
        assert_eq!(list.inside().slots().count(), 0);

        // An existing list stays intact after a refused growth, while bounds and
        // invalidation checks still run first.
        Evaluation::new(&mut list, 3)
            .put_position(0, 10, AT)
            .unwrap();
        let err = Evaluation::new(&mut list, 4)
            .put_position(i64::from(u32::MAX), 7, AT)
            .unwrap_err();
        assert_eq!(err.reported_code(), None);
        assert_eq!(
            In::new(&list, 4).value().unwrap().listed(None),
            Some(vec![10])
        );
        assert!(!In::new(&list, 4).modified());

        let contradicted = ListDelta {
            updated: vec![(i64::from(u32::MAX), 7)],
            size_modified: Some(0),
            ..ListDelta::default()
        };
        let err = Evaluation::new(&mut list, 5)
            .apply_positions(contradicted, AT)
            .unwrap_err();
        assert_eq!(err.reported_code(), Some("value.index_out_of_range"));

        let mut out = Evaluation::new(&mut list, 6);
        out.invalidate();
        let err = out.put_position(i64::from(u32::MAX), 7, AT).unwrap_err();
        assert_eq!(err.reported_code(), Some("value.write_after_invalidate"));
    }

    /// END-10: retired slots reduce remaining slot capacity, while non-retired slots
    /// dropped in the same cycle can still be reused.
    #[test]
    fn retired_slots_count_against_list_growth_capacity() {
        let _slots = crate::trial::allow_slots(3);
        let mut list = Stamped::never(Dict::<i64, i64>::default());
        Evaluation::new(&mut list, 1)
            .replace_positions(vec![1, 2, 3], AT)
            .unwrap();
        // Same-cycle shrink and regrow reuses the non-retired slots.
        {
            let mut out = Evaluation::new(&mut list, 2);
            let shrink = ListDelta {
                size_modified: Some(0),
                ..ListDelta::default()
            };
            out.apply_positions(shrink, AT).unwrap();
            let regrow = ListDelta {
                size_modified: Some(3),
                updated: vec![(2, 9)],
                ..ListDelta::default()
            };
            out.apply_positions(regrow, AT).unwrap();
        }
        assert_eq!(In::new(&list, 2).at_position(2).value(), Some(&9));

        // With 1 retired slot out of 3, only 2 positions fit.
        let _generations = crate::trial::allow_generations(0);
        let mut retired = Stamped::never(Dict::<i64, i64>::default());
        Evaluation::new(&mut retired, 1)
            .replace_positions(vec![1], AT)
            .unwrap();
        Evaluation::new(&mut retired, 2)
            .replace_positions(vec![], AT)
            .unwrap();
        let err = Evaluation::new(&mut retired, 3)
            .put_position(2, 7, AT)
            .unwrap_err();
        assert_eq!(err.reported_code(), None);
        assert_eq!(retired.inside().slots().count(), 1);
        Evaluation::new(&mut retired, 3)
            .put_position(1, 7, AT)
            .unwrap();
        assert_eq!(In::new(&retired, 3).at_position(1).value(), Some(&7));
    }
}
