//! When values leave the windows in the entries of a dictionary (END-9): one wake serves
//! them all, and each exit looks at the entries that it concerns alone.
//!
//! [`Exits`] has the next exit of each entry, by time, and no other: a write of an entry
//! replaces its exit, and an entry that leaves or loses its value takes it along. So each
//! write of such a dictionary has a form here, which is given the exits.

use std::collections::BTreeSet;

use super::{Dict, Key};
use crate::collections::DictDelta;
use crate::composite::{EntryParts, InPlace};
use crate::piece::{Fault, Place};
use crate::stored::registered;
use crate::table::reads::walked;
use crate::views::{NEVER, Out, Time};
use crate::wakes::Wakes;

/// The wake of a node that gives a dictionary with windows of a duration in its entries. It
/// is a field of the node, which lends it to each write.
#[derive(Default)]
pub struct Exits {
    pub(crate) wakes: Wakes,
    /// The time of an exit and the slot of its entry.
    due: BTreeSet<(Time, u32)>,
    /// The time that is in `due` for each slot, or `NEVER`.
    noted: Vec<Time>,
}

registered! {
    [] Exits { Self { wakes, due, noted } }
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

    /// Notes the next exit of the entry in a slot, in place of the one before.
    fn set(&mut self, at: u32, next: Option<Time>) {
        let slot = at as usize;
        if self.noted.len() <= slot {
            self.noted.resize(slot + 1, NEVER);
        }
        let before = std::mem::replace(&mut self.noted[slot], next.unwrap_or(NEVER));
        if before != NEVER {
            self.due.remove(&(before, at));
        }
        if let Some(next) = next {
            self.due.insert((next, at));
        }
    }

    /// Asks for a wake at the first exit.
    fn wake(&mut self) {
        let next = self.due.first().map(|&(time, _)| time);
        self.wakes.exit_at(next);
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
        exits.wake();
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
        // A key that leaves and comes back in one change has another slot.
        let slots = self.stored().slots();
        let left: Vec<u32> = (delta.removed.iter())
            .filter_map(|key| slots.member(key))
            .collect();
        self.change(delta, at)?;
        for at in left {
            exits.set(at, None);
        }
        for key in &keys {
            self.note(key, exits);
        }
        exits.wake();
        Ok(())
    }

    /// The same of [`invalidate`](Out::invalidate): every entry goes.
    pub fn invalidate_timed(&mut self, exits: &mut Exits) {
        self.invalidate();
        exits.due.clear();
        exits.noted.clear();
        exits.wake();
    }

    /// The same of [`invalidate_entry`](Self::invalidate_entry).
    pub fn invalidate_timed_entry(&mut self, key: K, exits: &mut Exits) {
        let at = self.stored().slots().member(&key);
        self.invalidate_entry(key);
        if let Some(at) = at {
            exits.set(at, None);
        }
        exits.wake();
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
            exits.set(at, None);
            keys.push(dict.key(at));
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
        exits.wake();
    }

    /// Notes the next exit of the entry of `key`, which a write changed.
    fn note(&self, key: &K, exits: &mut Exits) {
        let dict = self.stored();
        if let Some(at) = dict.slots().member(key) {
            exits.set(at, dict.exit_of(at));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::composite::{Moved, Rolled};
    use crate::memory::Stamped;
    use crate::views::{Evaluation, In};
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

    /// END-9. Each wake changes one entry of many, and looks at no other.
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
        assert!(visits <= 2 * COUNT as usize, "{visits} visits");
    }

    /// END-9, END-11. An entry that left or lost its value wakes the node no more, and one
    /// that comes back has the exit of its new value.
    #[test]
    fn an_entry_takes_its_exit_with_it() {
        let (mut place, mut exits) = staggered(3);
        let removes = |key| DictDelta {
            updated: Vec::new(),
            removed: vec![key],
        };
        let mut out = Evaluation::new(&mut place, 4);
        out.change_timed(removes(1), AT, &mut exits).unwrap();
        assert_eq!(exits.wakes.pending, 103);
        out.invalidate_timed_entry(2, &mut exits);
        assert_eq!(exits.wakes.pending, 104);
        drop(out);
        let mut out = Evaluation::new(&mut place, 5);
        let delta = DictDelta {
            updated: vec![(1, Moved::Given(7)), (3, Moved::Given(8))],
            removed: Vec::new(),
        };
        out.change_timed(delta, AT, &mut exits).unwrap();
        assert_eq!(exits.wakes.pending, 104);
        out.change_timed(removes(3), AT, &mut exits).unwrap();
        assert_eq!(exits.wakes.pending, 106);
        out.invalidate_timed(&mut exits);
        assert_eq!(exits.wakes.pending, NEVER);
        assert!(exits.due.is_empty());
    }

    /// END-9, END-11. An entry that comes and goes before another one's exit leaves nothing
    /// behind, whether it loses its value or its key. That exit looks at its own entry.
    #[test]
    fn a_superseded_exit_is_not_kept() {
        for invalidates in [false, true] {
            let (mut place, mut exits) = staggered(1);
            for now in 2..=101 {
                let mut out = Evaluation::new(&mut place, now);
                out.expire(&mut exits);
                if now % 2 == 0 {
                    out.change_timed_entry(2, Moved::Given(now), AT, &mut exits)
                        .unwrap();
                } else if invalidates {
                    out.invalidate_timed_entry(2, &mut exits);
                } else {
                    let (updated, removed) = (Vec::new(), vec![2]);
                    out.change_timed(DictDelta { updated, removed }, AT, &mut exits)
                        .unwrap();
                }
                assert!(exits.due.len() <= 2);
                assert_eq!(exits.wakes.pending, 102);
            }
            assert_eq!(exits.due.len(), 1);
            crate::trial::counts();
            Evaluation::new(&mut place, 102).expire(&mut exits);
            assert!(crate::trial::counts().walked <= 2);
            assert!(exits.due.is_empty());
        }
    }
}
