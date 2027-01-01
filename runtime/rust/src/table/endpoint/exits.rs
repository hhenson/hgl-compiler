//! When values leave the windows in the entries of a dictionary (END-9): one wake serves
//! them all, and each exit looks at the entries that it concerns alone.
//!
//! [`Exits`] has the next exit of each entry, by time. An entry is noted where a write
//! changed it. One that left, lost its value or was written anew can have an older note: it
//! is dropped when it comes first, as the entry then says another time.

use std::collections::BTreeSet;

use super::{Dict, Key};
use crate::collections::DictDelta;
use crate::composite::{EntryParts, InPlace};
use crate::piece::{Fault, Place};
use crate::stored::registered;
use crate::table::reads::walked;
use crate::views::{Out, Time};
use crate::wakes::Wakes;

/// The wake of a node that gives a dictionary with windows of a duration in its entries. It
/// is a field of the node, which lends it to each write.
#[derive(Default)]
pub struct Exits {
    pub(crate) wakes: Wakes,
    /// The time of an exit and the slot of its entry.
    due: BTreeSet<(Time, u32)>,
}

registered! {
    [] Exits { Self { wakes, due } }
}

impl Exits {
    /// No exit.
    pub fn new() -> Self {
        Self::default()
    }

    /// What the node gives the engine in [`Piece::wakes`](crate::Piece::wakes).
    pub fn wakes(&mut self) -> &mut Wakes {
        &mut self.wakes
    }

    /// Whether an exit is due in this evaluation.
    pub fn delivered(&self) -> bool {
        self.wakes.delivered()
    }
}

impl<K: Key, P: EntryParts> Dict<K, InPlace<P>> {
    /// When the next value leaves a window in the entry of a slot, if it has a value.
    fn exit_of(&self, at: u32) -> Option<Time> {
        walked();
        self.value(at)?.0.next_exit()
    }
}

impl<K: Key, P: EntryParts> Out<'_, Dict<K, InPlace<P>>> {
    /// [`change_entry`](Self::change_entry) where a window of a duration is in each entry.
    /// What arrives there can be the next to leave.
    pub fn change_timed_entry(
        &mut self,
        key: K,
        change: P::Change,
        at: Place,
        exits: &mut Exits,
    ) -> Result<(), Fault> {
        self.change_entry(key.clone(), change, at)?;
        self.note(&key, exits);
        self.exits(exits);
        Ok(())
    }

    /// The same of [`change`](Self::change).
    pub fn change_timed(
        &mut self,
        delta: DictDelta<K, P::Change>,
        at: Place,
        exits: &mut Exits,
    ) -> Result<(), Fault> {
        let keys: Vec<K> = delta.updated.iter().map(|(key, _)| key.clone()).collect();
        self.change(delta, at)?;
        for key in &keys {
            self.note(key, exits);
        }
        self.exits(exits);
        Ok(())
    }

    /// Takes what is too old out of the windows in its entries, before the body reads or
    /// writes them, and asks for the next wake. An entry that a value left ticks.
    pub fn expire(&mut self, exits: &mut Exits) {
        let now = self.now();
        let dict = self.stored();
        let mut keys = Vec::new();
        while let Some(&(time, at)) = exits.due.first()
            && time <= now
        {
            exits.due.pop_first();
            if dict.exit_of(at) == Some(time) {
                keys.push(dict.key(at));
            }
        }
        if !keys.is_empty() {
            let dict = self.edit();
            for key in &keys {
                dict.change_parts(key.clone(), P::Change::default());
            }
            self.settle();
            for key in &keys {
                self.note(key, exits);
            }
        }
        self.exits(exits);
    }

    /// Asks for a wake at the first exit that is still to come, also after entries left.
    pub fn exits(&self, exits: &mut Exits) {
        let dict = self.stored();
        while let Some(&(time, at)) = exits.due.first()
            && dict.exit_of(at) != Some(time)
        {
            exits.due.pop_first();
        }
        let next = exits.due.first().map(|&(time, _)| time);
        exits.wakes.exit_at(next);
    }

    /// Notes the next exit of the entry of `key`, which a write changed.
    fn note(&self, key: &K, exits: &mut Exits) {
        let dict = self.stored();
        if let Some(at) = dict.slots().member(key)
            && let Some(time) = dict.exit_of(at)
        {
            exits.due.insert((time, at));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::composite::{Moved, Rolled};
    use crate::memory::Stamped;
    use crate::views::{Evaluation, In, NEVER};
    use crate::window::TimeWindow;

    const AT: Place = Place {
        file: "m.hgl",
        line: 1,
    };

    type Windows = Dict<i64, InPlace<Rolled<TimeWindow<i64, 100, 0>>>>;

    /// A dictionary in which the entry of each key from 1 to `count` got a value at the time
    /// of its number, so that it leaves 101 later.
    fn staggered(count: i64) -> (Stamped<Windows>, Exits) {
        let mut place = Stamped::never(Windows::default());
        let mut exits = Exits::new();
        for key in 1..=count {
            let mut out = Evaluation::new(&mut place, key);
            out.expire(&mut exits);
            out.change_timed_entry(key, Moved::Given(key), AT, &mut exits)
                .unwrap();
        }
        (place, exits)
    }

    /// END-9. Each wake changes one entry of many, and looks at no other but the next.
    #[test]
    fn an_exit_looks_at_its_own_entry() {
        const COUNT: i64 = 64;
        let (mut place, mut exits) = staggered(COUNT);
        crate::trial::counts();
        for key in 1..=COUNT {
            let now = key + 101;
            assert_eq!(exits.wakes.pending, now);
            Evaluation::new(&mut place, now).expire(&mut exits);
            let updated: Vec<_> = In::new(&place, now).updated().map(|(key, _)| key).collect();
            assert_eq!(updated, [key]);
        }
        assert_eq!(exits.wakes.pending, NEVER);
        let visits = crate::trial::counts().walked;
        assert!(visits <= 4 * COUNT as usize, "{visits} visits");
    }

    /// END-9, END-11. An entry that left or lost its value wakes the node no more, and one
    /// that comes back has the exit of its new value.
    #[test]
    fn an_entry_takes_its_exit_with_it() {
        let (mut place, mut exits) = staggered(3);
        let mut out = Evaluation::new(&mut place, 4);
        out.remove(1);
        out.exits(&mut exits);
        assert_eq!(exits.wakes.pending, 103);
        out.invalidate_entry(2);
        out.exits(&mut exits);
        assert_eq!(exits.wakes.pending, 104);
        drop(out);
        let mut out = Evaluation::new(&mut place, 5);
        let updated = vec![(1, Moved::Given(7)), (3, Moved::Given(8))];
        let removed = Vec::new();
        out.change_timed(DictDelta { updated, removed }, AT, &mut exits)
            .unwrap();
        assert_eq!(exits.wakes.pending, 104);
        out.remove(3);
        out.exits(&mut exits);
        assert_eq!(exits.wakes.pending, 106);
    }
}
