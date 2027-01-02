//! A nullable set, dictionary or list that grows, as a connection (TYPE-9, TYPE-14): the
//! same output as that of its V, with a mark that says whether it holds a null.
//!
//! ```text
//! out = null        publish_null       nothing in it, and the mark. It has a value
//! out = {1, 2}      publish_present    the mark goes, and then the write of a V
//! ```
//!
//! So a connection of a V is one of a `V?` as it is, and a child of a null has no value
//! because there is none in the table. What is given after a null starts from nothing.

use super::{DictRecord, ListRecord, Record, SetRecord, holding};
use crate::memory::Stored;
use crate::piece::{Cx, Fault, Place};
use crate::replay::Publishes;
use crate::stored::registered;
use crate::table::endpoint::{Dict, Key};
use crate::table::set::Set;
use crate::types::Value;
use crate::views::{In, Out};

/// An output that can hold a null in place of its value.
pub trait Nullable: Stored + Sized {
    /// Whether it holds a null. Only one that has a value holds anything.
    fn is_null(&self) -> bool;
    /// Takes out all that is in it. It fails after an `invalidate` (END-4).
    #[doc(hidden)]
    fn empty(out: &mut Out<'_, Self>, at: Place) -> Result<(), Fault>;
    /// Sets or takes the mark.
    #[doc(hidden)]
    fn mark(out: &mut Out<'_, Self>, null: bool);
}

impl<T: Nullable> Out<'_, T> {
    /// Publishes a null, also where it holds one (TYPE-15, TIME-7). Each child loses its
    /// value.
    pub fn publish_null(&mut self, at: Place) -> Result<(), Fault> {
        self.note_null();
        T::empty(self, at)?;
        T::mark(self, true);
        self.publish();
        Ok(())
    }

    /// Does the write of a V or of its change. After a null that is one of a V with no
    /// value. An empty V is a tick where the evaluation began with a null, however often it
    /// is written, and is none where it began with an empty V (END-5). A change that leaves
    /// V with no value, such as growing a list with empty slots alone, keeps the held null
    /// (TIME-7, TIME-9).
    pub fn publish_present(
        &mut self,
        write: impl FnOnce(&mut Self) -> Result<(), Fault>,
    ) -> Result<(), Fault> {
        self.note_null();
        let null = self.valid() && self.stored().is_null();
        let saved = self.snapshot_publication();
        if null {
            T::mark(self, false);
        }
        let written = write(self);
        // ERR-5, TIME-7, TIME-9. A write that is refused has changed nothing, and one that
        // leaves V with no value keeps the held null.
        if null && (written.is_err() || !self.valid()) {
            T::mark(self, true);
            self.restore_publication(saved);
        }
        written
    }

    /// Keeps what it held as the evaluation began.
    fn note_null(&mut self) {
        let null = self.valid() && self.stored().is_null();
        self.was_null.get_or_insert(null);
    }

    /// CTRL-13. Takes the mark of `input`, whose content this has a copy of already.
    pub(crate) fn retain_null(&mut self, input: In<'_, T>) {
        let null = input.value().is_some_and(T::is_null);
        if self.stored().is_null() != null {
            T::mark(self, null);
        }
    }
}

impl<T> Out<'_, T> {
    /// END-5. Whether the writes so far made a value of a null, or a null of a value, where
    /// it holds a null now if `null` says so.
    pub(crate) fn null_changed(&self, null: bool) -> bool {
        self.was_null.is_some_and(|before| before != null)
    }
}

impl<T: Nullable> In<'_, T> {
    /// Whether it holds a null, or `None` where it has no value (ERR-12).
    pub fn null(self) -> Option<bool> {
        self.value().map(T::is_null)
    }
}

/// What one cell of the trace of such a connection publishes, or expects of a result
/// (TST-5). `E` is the edit of its V.
#[derive(Clone, Debug)]
pub enum NullEdit<E> {
    /// A null.
    Null,
    /// A value or a change of the V.
    Held(E),
}

registered! {
    [E: Stored] NullEdit<E> { Self::Null, Self::Held(edit) }
}

impl<T: Nullable, E: Publishes<T>> Publishes<T> for NullEdit<E> {
    fn publish(&self, out: &mut Out<'_, T>, at: Place, cx: &mut Cx<'_>) -> Result<(), Fault> {
        match self {
            Self::Null => out.publish_null(at),
            Self::Held(edit) => out.publish_present(|out| edit.publish(out, at, cx)),
        }
    }
}

/// The record of a V, from which that of a `V?` is made.
pub trait RecordOf: Stored + Clone + Default {
    /// The output that it is of.
    type Of: Nullable;

    /// What `input` published in this cycle, if it did, with what it holds where `held`
    /// says so.
    #[doc(hidden)]
    fn of(input: In<'_, Self::Of>, held: bool) -> Option<Self>;
    /// The V as the language writes it.
    #[doc(hidden)]
    fn type_text() -> String;
    /// The text of the change, and that of what it holds.
    #[doc(hidden)]
    fn texts(&self) -> (String, Option<String>);
}

impl<K: Key> RecordOf for SetRecord<K> {
    type Of = Set<K>;

    fn of(input: In<'_, Set<K>>, held: bool) -> Option<Self> {
        super::Collection::observe(input, held)
    }

    fn type_text() -> String {
        format!("set<{}>", K::NAME)
    }

    fn texts(&self) -> (String, Option<String>) {
        let Record { change, held } = self;
        (
            change.to_text(),
            held.as_ref().map(|held| super::members_text(held)),
        )
    }
}

impl<K: Key, V: Value + Stored> RecordOf for DictRecord<K, V> {
    type Of = Dict<K, V>;

    fn of(input: In<'_, Dict<K, V>>, held: bool) -> Option<Self> {
        super::Collection::observe(input, held)
    }

    fn type_text() -> String {
        format!("dict<{}, {}>", K::NAME, V::NAME)
    }

    fn texts(&self) -> (String, Option<String>) {
        let Record { change, held } = self;
        (
            change.to_text(),
            held.as_ref().map(|held| super::entries_text(held)),
        )
    }
}

impl<V: Value + Stored> RecordOf for ListRecord<V> {
    type Of = Dict<i64, V>;

    fn of(input: In<'_, Dict<i64, V>>, held: bool) -> Option<Self> {
        ListRecord::observe(input, held)
    }

    fn type_text() -> String {
        format!("list<{}>", V::NAME)
    }

    fn texts(&self) -> (String, Option<String>) {
        ListRecord::texts(self)
    }
}

/// What such a connection published in one cycle.
#[derive(Clone, Debug)]
pub struct NullRecord<R> {
    null: bool,
    of: R,
}

registered! {
    [R: Stored] NullRecord<R> { Self { null, of } }
}

impl<R: Default> Default for NullRecord<R> {
    fn default() -> Self {
        Self {
            null: false,
            of: R::default(),
        }
    }
}

impl<R: RecordOf> NullRecord<R> {
    /// The record of what `input` published in this cycle, if it did.
    pub(crate) fn observe(input: In<'_, R::Of>, held: bool) -> Option<Self> {
        let null = input.null()?;
        Some(Self {
            null,
            of: R::of(input, held)?,
        })
    }

    /// The record of the V, where it published no null.
    pub fn present(&self) -> Option<&R> {
        (!self.null).then_some(&self.of)
    }

    /// The same record, with what `of` makes of that of the V.
    pub fn with(&self, of: impl FnOnce(&R) -> R) -> Self {
        Self {
            null: self.null,
            of: of(&self.of),
        }
    }

    /// The text of a record (`docs/architecture/runner.md`).
    pub fn to_text(&self) -> String {
        let (change, held) = self.of.texts();
        nullable_text(&R::type_text(), self.present().map(|_| (change, held)))
    }
}

/// The text of a publication of a `V?`, where `ty` is the V: that of its change and of
/// what it holds, or of a null.
pub(crate) fn nullable_text(ty: &str, of: Option<(String, Option<String>)>) -> String {
    match of {
        Some((change, held)) => holding(format!("delta<{ty}?>(value: {change})"), held),
        None => holding(format!("delta<{ty}?>()"), Some("null".to_owned())),
    }
}

/// What a null does to the readers of a collection, and what comes after it.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::collections::{DictEdit, ListDelta, ListEdit, SetDelta, SetEdit};
    use crate::memory::Stamped;
    use crate::views::{Evaluation, Time};

    const AT: Place = Place {
        file: "m.hgl",
        line: 1,
    };

    /// What a reader records in the cycle at `now`, in which `edit` is published.
    fn cycle<R: RecordOf, E: Publishes<R::Of>>(
        place: &mut Stamped<R::Of>,
        now: Time,
        edit: &NullEdit<E>,
    ) -> String {
        edit.publish(&mut Evaluation::new(place, now), AT, &mut Cx::ending(now))
            .unwrap();
        let record = NullRecord::<R>::observe(In::new(place, now), true);
        record.map_or_else(String::new, |record| record.to_text())
    }

    /// TYPE-9, TYPE-15, TIME-9: a null is a value with no child, a second one ticks, and a
    /// change after it is one of a list that has nothing.
    #[test]
    fn a_change_after_a_null_starts_from_nothing() {
        let mut list = Stamped::never(Dict::<i64, i64>::default());
        let mut at = |now, edit| cycle::<ListRecord<i64>, _>(&mut list, now, &edit);
        let whole = |list| NullEdit::Held(ListEdit::Whole(list));
        assert_eq!(
            at(1, whole(vec![1, 2])),
            "delta<list<i64>?>(value: delta<list<i64>>(updated: {0: 1, 1: 2}, size_modified: 2)), \
             holding [1, 2]"
        );
        let null = "delta<list<i64>?>(), holding null";
        assert_eq!(at(2, NullEdit::Null), null);
        assert_eq!(at(3, NullEdit::Null), null);
        let second = ListDelta {
            updated: vec![(1, 7)],
            ..ListDelta::default()
        };
        assert_eq!(
            at(4, NullEdit::Held(ListEdit::Delta(second))),
            "delta<list<i64>?>(value: delta<list<i64>>(updated: {1: 7}, size_modified: 2))"
        );
        assert!(In::new(&list, 4).at_position(1).valid());
        assert!(!In::new(&list, 4).at_position(0).valid());
    }

    /// TIME-7: an empty set after a null is a change, and after an empty set it is none.
    #[test]
    fn an_empty_set_is_no_null() {
        let mut set = Stamped::never(Set::<i64>::default());
        let mut at = |now, edit| cycle::<SetRecord<i64>, _>(&mut set, now, &edit);
        let nothing = || NullEdit::Held(SetEdit::Delta(SetDelta::default()));
        assert_eq!(at(1, NullEdit::Null), "delta<set<i64>?>(), holding null");
        assert_eq!(
            at(2, nothing()),
            "delta<set<i64>?>(value: delta<set<i64>>()), holding {,}"
        );
        assert_eq!(at(3, nothing()), "");
    }
    /// Two empty values written in one evaluation at `now`, and whether that was a tick.
    fn twice<T: Nullable, E: Publishes<T>>(
        place: &mut Stamped<T>,
        now: Time,
        edits: [NullEdit<E>; 2],
    ) -> (bool, Option<bool>) {
        let mut out = Evaluation::new(place, now);
        for edit in edits {
            edit.publish(&mut out, AT, &mut Cx::ending(now)).unwrap();
        }
        drop(out);
        let view = In::new(place, now);
        (view.modified(), view.null())
    }

    /// END-5: the change of an evaluation is against what it began with, and not against its
    /// own write before. From a null, two empty values are one tick. From an empty value, a
    /// null and an empty value are none.
    #[test]
    fn an_evaluation_settles_against_the_null_it_began_with() {
        fn holds<T: Nullable + Default, E: Publishes<T>>(empty: impl Fn() -> E) {
            let mut place = Stamped::never(T::default());
            let held = || NullEdit::Held(empty());
            let place = &mut place;
            twice(place, 1, [NullEdit::<E>::Null, NullEdit::Null]);
            assert_eq!(twice(place, 2, [held(), held()]), (true, Some(false)));
            assert_eq!(twice(place, 3, [held(), held()]), (false, Some(false)));
            assert_eq!(
                twice(place, 4, [NullEdit::Null, held()]),
                (false, Some(false))
            );
            assert_eq!(
                twice(place, 5, [held(), NullEdit::Null]),
                (true, Some(true))
            );
        }
        holds::<Set<i64>, _>(|| SetEdit::Whole(Vec::<i64>::new()));
        holds::<Dict<i64, i64>, _>(|| DictEdit::Whole(Vec::<(i64, i64)>::new()));
        holds::<Dict<i64, i64>, _>(|| ListEdit::Whole(Vec::<i64>::new()));
    }
    /// ERR-5, TYPE-16f: a change that the list cannot take leaves the null that the same
    /// evaluation published before it.
    #[test]
    fn a_refused_change_leaves_the_null() {
        let mut list = Stamped::never(Dict::<i64, i64>::default());
        let whole = NullEdit::Held(ListEdit::Whole(vec![1, 2]));
        cycle::<ListRecord<i64>, _>(&mut list, 1, &whole);
        let before = ListDelta {
            updated: vec![(-1, 7)],
            ..ListDelta::default()
        };
        let mut out = Evaluation::new(&mut list, 2);
        out.publish_null(AT).unwrap();
        let refused =
            NullEdit::Held(ListEdit::Delta(before)).publish(&mut out, AT, &mut Cx::ending(2));
        assert_eq!(refused.unwrap_err().code, "value.index_out_of_range");
        drop(out);
        let view = In::new(&list, 2);
        assert_eq!((view.modified(), view.null()), (true, Some(true)));
    }

    /// TIME-7, TIME-9, TYPE-16: growing a nullable list with empty slots alone leaves V with
    /// no value and keeps the published null; resizing to zero publishes a valid empty list.
    #[test]
    fn growing_a_nullable_list_with_gaps_keeps_null() {
        let mut list = Stamped::never(Dict::<i64, i64>::default());
        let resize = |size| {
            NullEdit::Held(ListEdit::Delta(ListDelta {
                size_modified: Some(size),
                ..ListDelta::default()
            }))
        };
        assert_eq!(
            cycle::<ListRecord<i64>, ListEdit<i64>>(&mut list, 1, &NullEdit::Null),
            "delta<list<i64>?>(), holding null"
        );
        // Growing to 1 empty slot keeps the held null with no tick.
        assert_eq!(cycle::<ListRecord<i64>, _>(&mut list, 2, &resize(1)), "");
        let view = In::new(&list, 3);
        assert!(view.valid());
        assert!(view.all_valid());
        assert_eq!(view.null(), Some(true));
        // An empty delta while every slot is still empty keeps the null too.
        let empty = NullEdit::Held(ListEdit::Delta(ListDelta::default()));
        assert_eq!(cycle::<ListRecord<i64>, _>(&mut list, 4, &empty), "");
        assert_eq!(In::new(&list, 4).null(), Some(true));
        // Shrinking to 0 leaves null for a valid empty list; relative to the last
        // published null (0 positions), no tail removal or size change is emitted.
        assert_eq!(
            cycle::<ListRecord<i64>, _>(&mut list, 5, &resize(0)),
            "delta<list<i64>?>(value: delta<list<i64>>()), holding []"
        );
        assert_eq!(In::new(&list, 5).null(), Some(false));
        // Resizing directly from null to zero also publishes a valid empty list.
        let mut zeroed = Stamped::never(Dict::<i64, i64>::default());
        cycle::<ListRecord<i64>, ListEdit<i64>>(&mut zeroed, 1, &NullEdit::Null);
        assert_eq!(
            cycle::<ListRecord<i64>, _>(&mut zeroed, 2, &resize(0)),
            "delta<list<i64>?>(value: delta<list<i64>>()), holding []"
        );
        assert_eq!(In::new(&zeroed, 2).null(), Some(false));
        // Leaving null after gap-only growth preserves the full size in the emitted delta
        // so a relay that only observed null reaches the same length.
        let mut source = Stamped::never(Dict::<i64, i64>::default());
        let mut relay = Stamped::never(Dict::<i64, i64>::default());
        cycle::<ListRecord<i64>, ListEdit<i64>>(&mut source, 1, &NullEdit::Null);
        cycle::<ListRecord<i64>, ListEdit<i64>>(&mut relay, 1, &NullEdit::Null);
        assert_eq!(cycle::<ListRecord<i64>, _>(&mut source, 2, &resize(3)), "");
        assert_eq!(In::new(&source, 2).position_delta(), None);
        let first = NullEdit::Held(ListEdit::Delta(ListDelta {
            updated: vec![(0, 7)],
            ..ListDelta::default()
        }));
        assert_eq!(
            cycle::<ListRecord<i64>, _>(&mut source, 3, &first),
            "delta<list<i64>?>(value: delta<list<i64>>(updated: {0: 7}, size_modified: 3))"
        );
        let emitted = In::new(&source, 3).position_delta().unwrap();
        assert_eq!(emitted.size_modified, Some(3));
        let forwarded = NullEdit::Held(ListEdit::Delta(emitted));
        assert_eq!(
            cycle::<ListRecord<i64>, _>(&mut relay, 3, &forwarded),
            "delta<list<i64>?>(value: delta<list<i64>>(updated: {0: 7}, size_modified: 3))"
        );
        let (src, dst) = (In::new(&source, 3), In::new(&relay, 3));
        assert_eq!(src.null(), Some(false));
        assert_eq!(dst.null(), Some(false));
        assert_eq!(src.value().unwrap().listed_length(true), Some(3));
        assert_eq!(dst.value().unwrap().listed_length(true), Some(3));
        assert_eq!(dst.at_position(0).value(), Some(&7));
        assert!(!dst.at_position(1).valid());
        assert!(!dst.at_position(2).valid());
        // Within one evaluation, null followed by gap-only growth still ticks with null.
        let mut same = Stamped::never(Dict::<i64, i64>::default());
        {
            let mut out = Evaluation::new(&mut same, 1);
            out.publish_null(AT).unwrap();
            resize(1).publish(&mut out, AT, &mut Cx::ending(1)).unwrap();
        }
        let view = In::new(&same, 1);
        assert_eq!((view.modified(), view.null()), (true, Some(true)));
        // After an explicit invalidation, gap-only growth does not resurrect a stale null.
        Evaluation::new(&mut same, 2).invalidate();
        assert_eq!(cycle::<ListRecord<i64>, _>(&mut same, 3, &resize(1)), "");
        assert!(!In::new(&same, 3).valid());
    }

    /// CSVC-11, TIME-7h, TYPE-16e: 2,000 resizes `1, 2, 3, ..., 1, 2` on a nullable growing
    /// list drop positions >= 1 (shrinking to 1 and regrowing to 2 with a gap at 1). In one
    /// evaluation, `[size_modified: 1, size_modified: 2]` matches all 2,000 offers, whereas
    /// `size_modified: 2` alone wrongly retains position 1.
    #[test]
    fn repeated_positive_resizes_drop_shrunk_positions_and_keep_null() {
        let resize = |size| {
            NullEdit::Held(ListEdit::Delta(ListDelta {
                size_modified: Some(size),
                ..ListDelta::default()
            }))
        };
        let offers: Vec<_> = (0_i64..2_000)
            .map(|value| resize(1 + (value % 3)))
            .collect();
        let pair = [resize(1), resize(2)];
        let apply_batch = |initial: NullEdit<ListEdit<i64>>, batch: &[NullEdit<ListEdit<i64>>]| {
            let mut list = Stamped::never(Dict::<i64, i64>::default());
            cycle::<ListRecord<i64>, _>(&mut list, 1, &initial);
            {
                let mut out = Evaluation::new(&mut list, 2);
                for offer in batch {
                    offer.publish(&mut out, AT, &mut Cx::ending(2)).unwrap();
                }
            }
            let view = In::new(&list, 2);
            let record = NullRecord::<ListRecord<i64>>::observe(view, true)
                .map_or_else(String::new, |r| r.to_text());
            (
                view.valid(),
                view.null(),
                view.value().and_then(|d| d.listed_length(true)),
                view.at_position(0).value().copied(),
                view.at_position(1).value().copied(),
                record,
            )
        };

        // Starting from [10, 20, 30]: all 2,000 offers and [1, 2] both drop positions 1 and 2,
        // leaving [10, _]; `size_modified: 2` alone leaves [10, 20].
        let three = NullEdit::Held(ListEdit::Whole(vec![10, 20, 30]));
        let from_three_all = apply_batch(three.clone(), &offers);
        let from_three_pair = apply_batch(three.clone(), &pair);
        assert_eq!(from_three_all, from_three_pair);
        assert_eq!(
            from_three_all,
            (
                true,
                Some(false),
                Some(2),
                Some(10),
                None,
                "delta<list<i64>?>(value: delta<list<i64>>(removed: {1, 2}, size_modified: 2))"
                    .to_owned(),
            )
        );
        let from_three_one = apply_batch(three, &[resize(2)]);
        assert_eq!(from_three_one.4, Some(20));

        // Starting from [_, 20]: shrinking to 1 drops the only valid element, leaving the list
        // invalid with length 2 and no tick; `size_modified: 2` alone keeps it valid.
        let second_only = NullEdit::Held(ListEdit::Delta(ListDelta {
            updated: vec![(1, 20)],
            size_modified: Some(2),
            ..ListDelta::default()
        }));
        let from_second_all = apply_batch(second_only.clone(), &offers);
        let from_second_pair = apply_batch(second_only.clone(), &pair);
        assert_eq!(from_second_all, from_second_pair);
        assert_eq!(
            from_second_all,
            (false, None, None, None, None, String::new())
        );
        let from_second_one = apply_batch(second_only, &[resize(2)]);
        assert!(from_second_one.0);
        assert_eq!(from_second_one.4, Some(20));

        // Starting from null: positive gap-only resizes keep null with no tick.
        let from_null_all = apply_batch(NullEdit::Null, &offers);
        let from_null_pair = apply_batch(NullEdit::Null, &pair);
        assert_eq!(from_null_all, from_null_pair);
        assert_eq!(
            from_null_all,
            (true, Some(true), Some(2), None, None, String::new())
        );

        // Starting from []: growing with gaps invalidates the list with no tick.
        let empty = NullEdit::Held(ListEdit::Whole(Vec::new()));
        let from_empty_all = apply_batch(empty.clone(), &offers);
        let from_empty_pair = apply_batch(empty, &pair);
        assert_eq!(from_empty_all, from_empty_pair);
        assert_eq!(
            from_empty_all,
            (false, None, None, None, None, String::new())
        );
    }
}
