//! What generated code reads and writes of a dictionary whose entries have parts,
//! each a struct, a tuple or a list of a fixed length (TYPE-9): one part of an entry,
//! an entry as the change of its parts, and the whole.
//!
//! The entry is an [`InPlace`] in the table, so all that holds of any entry holds of
//! it too (`writes`). Here is what needs its parts.

use super::{Dict, Key, Store};
use crate::collections::DictDelta;
use crate::composite::{EntryParts, InPlace, Seen, Taken};
use crate::piece::{Fault, Place};
use crate::table::EntryId;
use crate::table::reads::walked;
use crate::views::{In, NEVER, News, Out, Time};
use crate::wakes::Wakes;

impl<K: Key, P: EntryParts> Dict<K, InPlace<P>> {
    /// Its entries, each whole, for a reader who sees it as `view`. `None` where one
    /// has a part without a value.
    fn wholes<'c, V>(&'c self, view: In<'c, V>) -> Option<Vec<(K, P::Value)>> {
        let entries = (0..self.slots().count()).filter_map(|at| {
            let entry = self.value(at)?;
            walked();
            let whole = P::read(&P::views(Some(&entry.0), view));
            Some(whole.map(|whole| (self.key(at), whole)))
        });
        entries.collect()
    }

    /// Whether each of its entries can be read whole (TIME-1). It copies no value.
    fn all_whole<'c, V>(&'c self, view: In<'c, V>) -> bool {
        (0..self.slots().count()).all(|at| {
            let Some(entry) = self.value(at) else {
                return true;
            };
            walked();
            P::views(Some(&entry.0), view).complete()
        })
    }

    /// END-9. Each of its entries that has a value, with the time at which the next value
    /// leaves a window in it.
    fn exits(&self) -> impl Iterator<Item = (u32, Time)> {
        (0..self.slots().count()).filter_map(|at| Some((at, self.value(at)?.0.next_exit()?)))
    }
}

impl<K: Key, P: EntryParts> Out<'_, Dict<K, InPlace<P>>> {
    /// [`retain_dict`](Self::retain_dict) for entries with parts, of which each is
    /// published alone (TYPE-9): a later walk gives an entry the parts that it changed.
    pub(crate) fn retain_entries(
        &mut self,
        input: In<'_, Dict<K, InPlace<P>>>,
        ticked: bool,
        replace: bool,
    ) -> News {
        let now = self.now();
        let source = input.delta_source();
        self.retain_by(input, ticked, replace, |to, key, (at, entry)| {
            let mut taken = if replace {
                Taken::whole(now)
            } else {
                Taken::changed(now, source.and_then(|source| source.edited(at)))
            };
            to.change_parts(key, entry.0.passed(&mut taken));
        })
    }

    /// Publishes the parts of one entry that `change` gives, and leaves its others:
    /// `out[key].bid = value` (TIME-7). An entry that was not there has those alone.
    /// A change that gives nothing does nothing where there is no entry, and makes no
    /// dictionary valid.
    pub fn change_entry(&mut self, key: K, change: P::Change, at: Place) -> Result<(), Fault> {
        if P::gives(&change) {
            self.admit(std::iter::once(&key), at)?;
        } else if self.entry(&key).is_none() {
            return Ok(());
        }
        self.edit().change_parts(key, change);
        self.settle();
        Ok(())
    }

    /// [`change_entry`](Self::change_entry) where a window of a duration is in each entry.
    /// What arrives there can be the next to leave (END-9).
    pub fn change_timed_entry(
        &mut self,
        key: K,
        change: P::Change,
        wakes: &mut Wakes,
        at: Place,
    ) -> Result<(), Fault> {
        self.change_entry(key.clone(), change, at)?;
        // An arrival takes no other entry's exit away, so nothing else is looked at.
        let next = self.entry(&key).and_then(|entry| entry.0.next_exit());
        if let Some(next) = next
            && (wakes.pending == NEVER || next < wakes.pending)
        {
            wakes.at(next);
        }
        Ok(())
    }

    /// END-9. Takes what is too old out of the windows in its entries, before the body
    /// reads or writes them, and asks for the next wake. An entry that a value left ticks.
    pub fn expire(&mut self, wakes: &mut Wakes) {
        let now = self.now();
        let dict = self.stored();
        let due = dict.exits().filter(|(_, exit)| *exit <= now);
        let due: Vec<K> = due.map(|(at, _)| dict.key(at)).collect();
        if !due.is_empty() {
            let dict = self.edit();
            for key in due {
                dict.change_parts(key, P::Change::default());
            }
            self.settle();
        }
        self.exits(wakes);
    }

    /// END-9. Asks for a wake when the next value leaves a window in an entry.
    pub fn exits(&self, wakes: &mut Wakes) {
        wakes.exit_at(self.stored().exits().map(|(_, exit)| exit).min());
    }

    /// Publishes a change of the dictionary, in which each entry is a change itself
    /// (TYPE-16c), as [`apply`](Out::apply) does one whose entries are whole.
    pub fn change(&mut self, delta: DictDelta<K, P::Change>, at: Place) -> Result<(), Fault> {
        self.apply_each(delta, at, P::gives, |dict, key, change| {
            dict.change_parts(key, change);
        })
    }

    /// Publishes the dictionary of these plain entries, as [`replace`](Out::replace).
    pub fn replace_wholes(&mut self, entries: Vec<(K, P::Value)>, at: Place) -> Result<(), Fault> {
        let entries = entries.into_iter();
        let entries = entries.map(|(key, whole)| (key, InPlace::of(whole)));
        self.replace(entries.collect(), at)
    }

    /// Its entries after the writes so far, as [`In::wholes`] gives those of an input.
    pub fn wholes(&self) -> Option<Vec<(K, P::Value)>> {
        self.value()?.wholes(In::<()>::gone(self.now()))
    }

    /// The parts of an entry after the writes so far.
    pub fn parts(&self, key: &K) -> P::Views<'_> {
        let dict = self.stored();
        let at = each!(dict, table => table.find(key));
        let parts = at.and_then(|at| dict.value(at)).map(|entry| &entry.0);
        // Each part has a stamp of its own, so the view of the entry only says when.
        P::views(parts, In::<()>::gone(self.now()))
    }
}

impl<'c, K: Key, P: EntryParts> In<'c, Dict<K, InPlace<P>>> {
    /// The parts of the entry of a key. Those of a key that is not there have no
    /// value (END-8).
    pub fn parts(self, key: K) -> P::Views<'c> {
        let entry = self.child(key);
        P::views(entry.value().map(|entry| &entry.0), entry)
    }

    /// Its entries, each whole, in no promised order. `None` where it has no value, or
    /// one of them has a part without one (TIME-1).
    pub fn wholes(self) -> Option<Vec<(K, P::Value)>> {
        self.value()?.wholes(self)
    }

    /// Whether it has a value and [`wholes`](Self::wholes) would give one (FN-11, LIFT-11).
    pub fn all_whole(self) -> bool {
        self.value().is_some_and(|dict| dict.all_whole(self))
    }

    /// What it published in this cycle, with what each entry did (END-3, TYPE-16c), or
    /// `None` where it did not tick.
    pub fn changes(self) -> Option<DictDelta<K, P::Change>> {
        if !self.modified() {
            return None;
        }
        let updated = self.updated().filter_map(|(key, entry)| {
            let parts = entry.value().map(|entry| &entry.0);
            let change = P::moved(&P::views(parts, entry));
            // END-9. A value that only left a window is no change of the entry.
            let mut told = !P::TIMED;
            if !told {
                P::visit(&change, 0, &mut |_, _| told = true);
            }
            told.then_some((key, change))
        });
        Some(DictDelta {
            updated: updated.collect(),
            removed: self.removed().collect(),
        })
    }

    /// The entry that a key has now, and its parts where it has a value.
    pub(crate) fn designated(self, key: &K) -> Option<(EntryId, Option<&'c P>)> {
        let dict = self.place()?.inside();
        let at = dict.slots().member(key)?;
        let parts = dict.value(at).map(|entry| &entry.0);
        Some((dict.slots().entry_id(at), parts))
    }
}

/// The laws of an entry that is written by its parts.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::composites::{Quote, quote};
    use crate::composite::{Both, Moved};
    use crate::memory::Stamped;
    use crate::views::{Evaluation, Time};

    const AT: Place = Place {
        file: "m.hgl",
        line: 1,
    };

    type Book = Dict<i64, InPlace<Quote>>;
    type Change = <Quote as EntryParts>::Change;
    /// The entries that were published, and the keys that lost their value.
    type Seen = (Vec<(i64, Change)>, Vec<i64>);

    fn change(bid: Moved<i64>, ask: Moved<i64>) -> Change {
        let rest = Both {
            first: ask,
            rest: (),
        };
        Both { first: bid, rest }
    }

    fn bid(value: i64) -> Change {
        change(Moved::Given(value), Moved::Kept)
    }

    /// Runs one evaluation at `now`, and gives what its readers find changed.
    fn cycle(
        place: &mut Stamped<Book>,
        now: Time,
        acts: impl FnOnce(&mut Out<'_, Book>) -> Result<(), Fault>,
    ) -> Option<Seen> {
        acts(&mut Evaluation::new(place, now)).unwrap();
        let changes = In::new(place, now).changes()?;
        Some((changes.updated, changes.removed))
    }

    fn whole(out: &mut Out<'_, Book>, key: i64, values: (i64, i64)) -> Result<(), Fault> {
        out.put(key, InPlace::of(quote(values.0, values.1)), AT)
    }

    /// TIME-1, TIME-7, TYPE-16c: a write of one part publishes that part alone, and
    /// the others keep their value and their time.
    #[test]
    fn a_part_ticks_alone() {
        let mut place = Stamped::never(Book::default());
        let given = change(Moved::Given(1), Moved::Given(3));
        assert_eq!(
            cycle(&mut place, 1, |out| whole(out, 7, (1, 3))),
            Some((vec![(7, given)], vec![]))
        );
        assert_eq!(
            cycle(&mut place, 2, |out| out.change_entry(7, bid(2), AT)),
            Some((vec![(7, bid(2))], vec![]))
        );
        let view = In::new(&place, 2);
        let parts = view.parts(7);
        assert_eq!(parts.first.last_modified(), Some(2));
        assert_eq!(parts.rest.first.last_modified(), Some(1));
        assert!(view.child(7).modified());
        assert_eq!(view.wholes(), Some(vec![(7, quote(2, 3))]));
        assert!(view.all_whole());
        assert!(!view.parts(8).first.valid());
    }

    /// TIME-1, TIME-9, END-7: an entry given in part has a value, and no whole.
    #[test]
    fn an_entry_can_be_there_in_part() {
        let mut place = Stamped::never(Book::default());
        let seen = cycle(&mut place, 1, |out| {
            out.change_entry(7, bid(1), AT)?;
            assert_eq!(out.parts(&7).first.value(), Some(&1));
            assert_eq!(out.parts(&7).rest.first.value(), None);
            Ok(())
        });
        assert_eq!(seen, Some((vec![(7, bid(1))], vec![])));
        let view = In::new(&place, 1);
        assert!(view.child(7).valid());
        assert!(view.all_valid());
        assert_eq!(view.wholes(), None);
        assert!(!view.all_whole());
    }

    /// TIME-7, TYPE-16i: an entry that is removed and given again in part has lost the
    /// parts that it is not given. One that is given again whole has lost none.
    #[test]
    fn an_entry_removed_and_given_again_starts_empty() {
        let mut place = Stamped::never(Book::default());
        cycle(&mut place, 1, |out| whole(out, 7, (1, 3)));
        let removed = || DictDelta {
            updated: vec![],
            removed: vec![7],
        };
        let seen = cycle(&mut place, 2, |out| {
            out.change(removed(), AT)?;
            assert!(!out.parts(&7).first.valid());
            out.change_entry(7, bid(5), AT)
        });
        let lost = change(Moved::Given(5), Moved::Lost);
        assert_eq!(seen, Some((vec![(7, lost)], vec![])));
        let seen = cycle(&mut place, 3, |out| {
            out.change(removed(), AT)?;
            whole(out, 7, (5, 6))
        });
        let given = change(Moved::Given(5), Moved::Given(6));
        assert_eq!(seen, Some((vec![(7, given)], vec![])));
        let seen = cycle(&mut place, 4, |out| out.change(removed(), AT));
        assert_eq!(seen, Some((vec![], vec![7])));
        // What it held in an earlier cycle is no loss of this one.
        let seen = cycle(&mut place, 5, |out| out.change_entry(7, bid(8), AT));
        assert_eq!(seen, Some((vec![(7, bid(8))], vec![])));
    }

    /// END-5, CTRL-13, TIME-7. The key was absent at the start of the
    /// second walk. Its delta must still remove an ask held before the cycle.
    #[test]
    fn a_recreated_entry_keeps_the_cycle_loss() {
        for whole_write in [false, true] {
            for held in [false, true] {
                let mut place = Stamped::never(Book::default());
                cycle(&mut place, 1, |out| {
                    if held {
                        whole(out, 7, (1, 3))
                    } else {
                        out.change_entry(7, bid(1), AT)
                    }
                });
                let removed = cycle(&mut place, 2, |out| {
                    out.remove(7);
                    Ok(())
                });
                assert_eq!(removed, Some((vec![], vec![7])));
                let seen = cycle(&mut place, 2, |out| {
                    if whole_write {
                        whole(out, 7, (1, 9))?;
                    } else {
                        out.change_entry(7, bid(1), AT)?;
                        out.change_entry(7, change(Moved::Kept, Moved::Given(9)), AT)?;
                    }
                    out.change_entry(7, change(Moved::Kept, Moved::Lost), AT)
                });
                let ask = if held { Moved::Lost } else { Moved::Kept };
                let expected = change(Moved::Given(1), ask);
                assert_eq!(seen, Some((vec![(7, expected)], vec![])));
                let parts = In::new(&place, 2).parts(7);
                assert_eq!(parts.rest.first.lost(), held);
                assert!(!parts.rest.first.valid());
            }
        }
    }

    /// TIME-7, TYPE-16h, END-5: a change that names nothing makes no entry and no tick
    /// of a dictionary that has a value. A part that comes and goes with its entry in
    /// one evaluation has not happened.
    #[test]
    fn a_change_of_nothing_is_no_tick() {
        let mut place = Stamped::never(Book::default());
        cycle(&mut place, 1, |out| whole(out, 7, (1, 3)));
        let nothing = || change(Moved::Kept, Moved::Kept);
        for key in [7, 8] {
            let now = key + 1;
            let seen = cycle(&mut place, now, |out| out.change_entry(key, nothing(), AT));
            assert_eq!(seen, None);
        }
        assert_eq!(In::new(&place, 9).keys().count(), 1);
        let seen = cycle(&mut place, 10, |out| {
            out.change_entry(8, bid(1), AT)?;
            out.change(
                DictDelta {
                    updated: vec![],
                    removed: vec![8],
                },
                AT,
            )
        });
        assert_eq!(seen, None);
    }

    /// END-5, TIME-7. A temporary ask leaves the bid and entry stamps alone.
    /// An equal bid written before the cancellation still counts.
    #[test]
    fn a_temporary_part_leaves_no_change() {
        let mut place = Stamped::never(Book::default());
        cycle(&mut place, 1, |out| out.change_entry(7, bid(1), AT));
        let cancel = |out: &mut Out<'_, Book>| {
            out.change_entry(7, change(Moved::Kept, Moved::Given(9)), AT)?;
            out.change_entry(7, change(Moved::Kept, Moved::Lost), AT)
        };
        assert_eq!(cycle(&mut place, 2, cancel), None);
        let view = In::new(&place, 2);
        assert_eq!(view.last_modified(), Some(1));
        assert_eq!(view.child(7).last_modified(), Some(1));
        let parts = view.parts(7);
        assert_eq!(parts.first.value(), Some(&1));
        assert!(!parts.rest.first.lost());
        assert!(!crate::composite::modified(&parts));
        let seen = cycle(&mut place, 3, |out| {
            out.change_entry(7, bid(1), AT)?;
            cancel(out)
        });
        assert_eq!(seen, Some((vec![(7, bid(1))], vec![])));

        // CTRL-13. The earlier walk's bid is no write of this walk.
        let mut out = Evaluation::new(&mut place, 3);
        cancel(&mut out).unwrap();
        assert!(!out.changed());
        assert!(!out.parts(&7).rest.first.lost());
    }

    /// CTRL-13, END-5. A later walk loses the ask seen by the preceding
    /// walk. Only a surviving bid write updates the entry for the cycle.
    #[test]
    fn a_loss_can_count_for_the_walk_alone() {
        for write_whole in [false, true] {
            loss_on_rewalk(write_whole);
        }
    }

    fn loss_on_rewalk(write_whole: bool) {
        let mut place = Stamped::never(Book::default());
        cycle(&mut place, 1, |out| out.change_entry(7, bid(1), AT));
        cycle(&mut place, 2, |out| {
            out.change_entry(7, change(Moved::Kept, Moved::Given(9)), AT)
        });
        let seen = cycle(&mut place, 2, |out| {
            if write_whole {
                whole(out, 7, (1, 9))?;
            }
            out.change_entry(7, change(Moved::Kept, Moved::Lost), AT)?;
            assert!(out.changed());
            Ok(())
        });
        // TIME-7. The equal bid in a whole write still publishes.
        let updated = if write_whole {
            vec![(7, bid(1))]
        } else {
            vec![]
        };
        assert_eq!(seen, Some((updated, vec![])));
        let parts = In::new(&place, 2).parts(7);
        assert!(parts.rest.first.lost());
        assert!(crate::composite::modified(&parts));

        // Cancelling a temporary ask on a third walk preserves that loss.
        let mut out = Evaluation::new(&mut place, 2);
        out.change_entry(7, change(Moved::Kept, Moved::Given(9)), AT)
            .unwrap();
        out.change_entry(7, change(Moved::Kept, Moved::Lost), AT)
            .unwrap();
        assert!(!out.changed());
        assert!(out.parts(&7).rest.first.lost());
    }

    /// CTRL-13, END-5. Whole writes must keep the walk's initial absence,
    /// even after a part edit. Only the bid survives.
    #[test]
    fn whole_writes_keep_the_first_part_baseline() {
        let mut place = Stamped::never(Book::default());
        cycle(&mut place, 1, |out| out.change_entry(7, bid(1), AT));
        let seen = cycle(&mut place, 1, |out| {
            out.change_entry(7, change(Moved::Kept, Moved::Given(8)), AT)?;
            whole(out, 7, (1, 9))?;
            whole(out, 7, (1, 10))?;
            out.change_entry(7, change(Moved::Kept, Moved::Lost), AT)
        });
        assert_eq!(seen, Some((vec![(7, bid(1))], vec![])));
        assert!(!In::new(&place, 1).parts(7).rest.first.lost());
    }

    /// CTRL-13, TYPE-9: the copy of a branch's result is given in each walk the parts that
    /// this walk changed, and not one of an earlier walk at the same time again. An entry
    /// written whole gives each.
    #[test]
    fn a_copy_takes_the_parts_of_each_walk() {
        let mut source = Stamped::never(Book::default());
        let mut copy = Stamped::never(Book::default());
        // Which leaves the copy's last walk edited, and what it holds.
        let mut copied = |source: &Stamped<Book>, now, entering| {
            Evaluation::new(&mut copy, now).retain_entries(In::new(source, now), true, entering);
            let book = copy.inside();
            let edited = book.edited(book.slots().member(&7).unwrap());
            let edited =
                edited.map(|leaves| leaves.iter().map(Option::is_some).collect::<Vec<_>>());
            (edited, In::new(&copy, now).wholes().unwrap())
        };
        cycle(&mut source, 1, |out| whole(out, 7, (1, 3)));
        let holds = |bid, ask| vec![(7, quote(bid, ask))];
        assert_eq!(copied(&source, 1, true), (None, holds(1, 3)));
        cycle(&mut source, 2, |out| out.change_entry(7, bid(2), AT));
        assert_eq!(copied(&source, 2, false), (None, holds(2, 3)));
        cycle(&mut source, 2, |out| {
            out.change_entry(7, change(Moved::Kept, Moved::Given(4)), AT)
        });
        let ask = Some(vec![false, true]);
        assert_eq!(copied(&source, 2, false), (ask, holds(2, 4)));
        cycle(&mut source, 2, |out| whole(out, 7, (5, 6)));
        let both = Some(vec![true, true]);
        assert_eq!(copied(&source, 2, false), (both, holds(5, 6)));
    }

    /// CTRL-13: a second walk at one time reports against what was held before the
    /// cycle, and a part given in either walk is published.
    #[test]
    fn a_later_walk_adds_to_the_first() {
        let mut place = Stamped::never(Book::default());
        cycle(&mut place, 1, |out| whole(out, 7, (1, 3)));
        cycle(&mut place, 2, |out| out.change_entry(7, bid(2), AT));
        let ask = change(Moved::Kept, Moved::Given(4));
        let seen = cycle(&mut place, 2, |out| out.change_entry(7, ask, AT));
        let both = change(Moved::Given(2), Moved::Given(4));
        assert_eq!(seen, Some((vec![(7, both)], vec![])));
    }

    /// END-4, END-11, TIME-7: an entry that was invalidated takes no part, and a change
    /// that gives it none is no error. In a later cycle it starts empty.
    #[test]
    fn an_invalidated_entry_takes_no_part() {
        let mut place = Stamped::never(Book::default());
        cycle(&mut place, 1, |out| whole(out, 7, (1, 3)));
        let mut out = Evaluation::new(&mut place, 2);
        out.invalidate_entry(7);
        let refused = out.change_entry(7, bid(2), AT).unwrap_err();
        assert_eq!(refused.code, "value.write_after_invalidate");
        out.change_entry(7, change(Moved::Kept, Moved::Lost), AT)
            .unwrap();
        drop(out);
        assert!(!In::new(&place, 2).parts(7).first.valid());
        let seen = cycle(&mut place, 3, |out| out.change_entry(7, bid(2), AT));
        assert_eq!(seen, Some((vec![(7, bid(2))], vec![])));
    }
}
