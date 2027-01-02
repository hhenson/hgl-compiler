//! The same of a dictionary whose entries have parts (TYPE-9): what a cell of its
//! trace gives (TST-5), and what a test records of one.
//!
//! In a change each entry is a change itself, the parts that were published and those
//! that lost their value (TYPE-16c). The names in a text come from a type that
//! generated code writes for it ([`Described`]).

use std::marker::PhantomData;

use super::{DictDelta, Record, changed, dict_literal, holding, members_text, sorted};
use crate::composite::{Described, EntryParts, InPlace, Moved, Names, Told};
use crate::piece::{Cx, Fault, Place};
use crate::replay::Publishes;
use crate::stored::registered;
use crate::table::endpoint::{Dict, Key};
use crate::tolerance::Tolerance;
use crate::types::Value;
use crate::views::{In, Out};

/// What one cell of the trace of such a dictionary publishes, or expects of a result
/// (TST-5).
pub enum EntriesEdit<K, P: EntryParts> {
    /// The dictionary of these entries, each whole.
    Whole(Vec<(K, P::Value)>),
    /// A change.
    Delta(DictDelta<K, P::Change>),
}

registered! {
    [K: 'static + Send + Sync, P: EntryParts] EntriesEdit<K, P> {
        Self::Whole(entries), Self::Delta(delta)
    }
}

impl<K: Key, P: EntryParts> Publishes<Dict<K, InPlace<P>>> for EntriesEdit<K, P> {
    fn publish(
        &self,
        out: &mut Out<'_, Dict<K, InPlace<P>>>,
        at: Place,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        match self {
            Self::Whole(entries) => out.replace_wholes(entries.clone(), at),
            Self::Delta(delta) => out.change(delta.clone(), at),
        }
    }
}

/// An [edit](EntriesEdit) that a result is held to, with the names of its entries `D`.
pub struct EntriesCell<K, P: EntryParts, D> {
    edit: EntriesEdit<K, P>,
    of: PhantomData<fn(D) -> D>,
}

impl<K: Key, P: EntryParts, D: Described> EntriesCell<K, P, D> {
    /// The cell that expects `edit`.
    pub fn new(edit: EntriesEdit<K, P>) -> Self {
        let of = PhantomData;
        Self { edit, of }
    }

    /// Whether it is held to what the dictionary holds, and not to its change.
    pub fn is_whole(&self) -> bool {
        matches!(self.edit, EntriesEdit::Whole(_))
    }

    /// Its text in the message of a comparison that fails.
    pub fn to_text(&self) -> String {
        match &self.edit {
            EntriesEdit::Whole(entries) => wholes_text::<K, P>(entries, D::NAMES),
            EntriesEdit::Delta(delta) => delta_text::<K, P>(delta, D::NAMES),
        }
    }
}

/// What such a dictionary published in one cycle, with the names of its entries `D`.
/// What it holds is left out while an entry has a part with no value: there is no such
/// value to read (TIME-1).
pub struct EntriesRecord<K, P: EntryParts, D> {
    record: Record<DictDelta<K, P::Change>, (K, P::Value)>,
    of: PhantomData<fn(D) -> D>,
}

registered! {
    [K: 'static + Send + Sync, P: EntryParts, D: 'static] EntriesRecord<K, P, D> {
        Self { record, of }
    }
}

// By hand: `derive` would ask that `P` and `D` have them.
impl<K: Clone, P: EntryParts, D> Clone for EntriesRecord<K, P, D> {
    fn clone(&self) -> Self {
        Self {
            record: self.record.clone(),
            of: PhantomData,
        }
    }
}
impl<K, P: EntryParts, D> Default for EntriesRecord<K, P, D> {
    fn default() -> Self {
        Self {
            record: Record::default(),
            of: PhantomData,
        }
    }
}

impl<K: Key, P: EntryParts, D: Described> EntriesRecord<K, P, D> {
    /// The record of what `input` published in this cycle, if it did, with what it
    /// holds where `held` says so.
    pub(crate) fn observe(input: In<'_, Dict<K, InPlace<P>>>, held: bool) -> Option<Self> {
        let record = Record {
            change: input.changes()?,
            held: held.then(|| input.wholes()).flatten(),
        };
        let of = PhantomData;
        Some(Self { record, of })
    }

    /// Whether it is what `cell` expects, as [`SetRecord`](super::SetRecord) has it of
    /// a set, each number of an entry `within` the tolerance (TST-4).
    pub fn meets(&self, cell: &EntriesCell<K, P, D>, within: &mut Tolerance) -> bool {
        match &cell.edit {
            EntriesEdit::Whole(entries) => {
                self.record
                    .holds(entries, within, |seen, expected, within| {
                        seen.near(expected, D::NAMES, within)
                    })
            }
            EntriesEdit::Delta(delta) => self.changed_by(delta, within),
        }
    }

    /// The record without what is held, as [`Record`] has it.
    pub fn change_alone(&self) -> Self {
        Self {
            record: self.record.change_alone(),
            of: PhantomData,
        }
    }

    /// Whether `other`, of another recording, has the same change, each number of an
    /// entry `within` the tolerance (TST-4, TST-16).
    pub fn same_change(&self, other: &Self, within: &mut Tolerance) -> bool {
        self.changed_by(&other.record.change, within)
    }

    fn changed_by(&self, delta: &DictDelta<K, P::Change>, within: &mut Tolerance) -> bool {
        self.record
            .changed_by(delta, within, |seen, expected, within| {
                P::close_change(seen, expected, D::NAMES, within)
            })
    }

    /// The text of a record (`docs/architecture/runner.md`).
    pub fn to_text(&self) -> String {
        let Record { change, held } = &self.record;
        let held = held.as_ref();
        let held = held.map(|held| wholes_text::<K, P>(held, D::NAMES));
        holding(delta_text::<K, P>(change, D::NAMES), held)
    }
}

/// `"VOD": Quote(..)`
fn entry_text<K: Value>(key: &K, entry: &str) -> String {
    let mut text = key.literal();
    text.push_str(": ");
    text.push_str(entry);
    text
}

fn wholes_text<K: Value, P: EntryParts>(entries: &[(K, P::Value)], names: &Names) -> String {
    let entries = entries.iter();
    let texts = entries.map(|(key, whole)| entry_text(key, &whole.told(names)));
    dict_literal(&sorted(texts.collect()))
}

fn delta_text<K: Value, P: EntryParts>(delta: &DictDelta<K, P::Change>, names: &Names) -> String {
    // TYPE-16c. An entry that was given no part is no update.
    let updated = delta.updated.iter().filter_map(|(key, change)| {
        let Moved::Given(text) = P::change_text(change, names) else {
            return None;
        };
        Some(entry_text(key, &text))
    });
    let updated = sorted(updated.collect());
    let updated = (!updated.is_empty()).then(|| dict_literal(&updated));
    let removed = (!delta.removed.is_empty()).then(|| members_text(&delta.removed));
    let properties = changed([("updated", updated), ("removed", removed)]);
    let (key, value) = (K::NAME, names.ty);
    format!("delta<dict<{key}, {value}>>({properties})")
}

/// What a test sees of a dictionary of quotes.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::composites::{Quote, quote};
    use crate::composite::{Both, Kind, Leaf, Row, lost};
    use crate::memory::Stamped;
    use crate::views::{Evaluation, Time};

    const AT: Place = Place {
        file: "m.hgl",
        line: 1,
    };
    const NUMBER: Names = Names {
        ty: "i64",
        kind: Kind::Scalar,
        parts: &[],
    };

    struct Quotes;
    impl Described for Quotes {
        const NAMES: &'static Names = &Names {
            ty: "m::Quote",
            kind: Kind::Struct,
            parts: &[("bid", NUMBER), ("ask", NUMBER)],
        };
    }

    type Book = Dict<i64, InPlace<Quote>>;
    type Seen = EntriesRecord<i64, Quote, Quotes>;

    fn change(bid: Moved<i64>, ask: Moved<i64>) -> <Quote as EntryParts>::Change {
        let rest = Both {
            first: ask,
            rest: (),
        };
        Both { first: bid, rest }
    }

    fn published(place: &mut Stamped<Book>, now: Time, edit: &EntriesEdit<i64, Quote>) -> Seen {
        edit.publish(&mut Evaluation::new(place, now), AT, &mut Cx::ending(now))
            .unwrap();
        Seen::observe(In::new(place, now), true).expect("it ticked")
    }

    /// TST-5, TYPE-16c, TIME-1: a cell gives whole entries or parts of them, and a
    /// result is held to the one or the other. An entry with a part that has no value
    /// leaves what is held out.
    #[test]
    fn a_trace_gives_and_expects_parts() {
        let mut place = Stamped::never(Book::default());
        let whole =
            |bid| -> EntriesEdit<i64, Quote> { EntriesEdit::Whole(vec![(1, quote(bid, 9))]) };
        let seen = published(&mut place, 1, &whole(1));
        assert_eq!(
            seen.to_text(),
            "delta<dict<i64, m::Quote>>(updated: {1: delta<m::Quote>(bid: 1, ask: 9)}), \
             holding {1: m::Quote(bid: 1, ask: 9)}"
        );
        assert!(seen.meets(&EntriesCell::new(whole(1)), &mut Tolerance::default()));
        assert!(!seen.meets(&EntriesCell::new(whole(2)), &mut Tolerance::default()));
        let bid = |key| -> EntriesEdit<i64, Quote> {
            EntriesEdit::Delta(DictDelta {
                updated: vec![(key, change(Moved::Given(2), Moved::Kept))],
                removed: vec![],
            })
        };
        let seen = published(&mut place, 2, &bid(1));
        assert!(seen.meets(&EntriesCell::new(bid(1)), &mut Tolerance::default()));
        assert!(seen.meets(&EntriesCell::new(whole(2)), &mut Tolerance::default()));
        assert_eq!(
            EntriesCell::<_, _, Quotes>::new(bid(1)).to_text(),
            "delta<dict<i64, m::Quote>>(updated: {1: delta<m::Quote>(bid: 2)})"
        );
        let seen = published(&mut place, 3, &bid(5));
        assert!(!seen.to_text().contains("holding"), "{}", seen.to_text());
        assert!(!seen.meets(&EntriesCell::new(whole(2)), &mut Tolerance::default()));
    }

    /// TST-5, COLL-2: a dictionary that a test binds to a name is published, and a result is
    /// held to it, by the expression that generated code has for it.
    #[test]
    fn a_dictionary_of_value_code_is_given_and_expected_whole() {
        let bound = crate::collections::dict(vec![(1, quote(1, 3)), (2, quote(4, 9))]);
        let whole = || -> EntriesEdit<i64, Quote> { EntriesEdit::Whole(bound.clone().into_vec()) };
        let mut place = Stamped::never(Book::default());
        let seen = published(&mut place, 1, &whole());
        assert!(seen.meets(&EntriesCell::new(whole()), &mut Tolerance::default()));
        assert_eq!(
            seen.to_text(),
            "delta<dict<i64, m::Quote>>(updated: {1: delta<m::Quote>(bid: 1, ask: 3), \
             2: delta<m::Quote>(bid: 4, ask: 9)}), \
             holding {1: m::Quote(bid: 1, ask: 3), 2: m::Quote(bid: 4, ask: 9)}"
        );
    }

    /// TYPE-16c, TYPE-16i: a change has the value of a part that it gives, and the place
    /// of each that it takes away.
    #[test]
    fn a_change_says_what_became_of_a_part() {
        let moved = change(Moved::Given(2), Moved::Lost);
        assert_eq!(moved.first.update(), Some(2));
        assert_eq!(moved.rest.first.update(), None);
        assert_eq!(lost::<Quote>(&moved), [1]);
        let kept = change(Moved::Kept, Moved::Kept);
        assert_eq!(kept.first.update(), None);
        assert!(lost::<Quote>(&kept).is_empty());
        let row = Row([Moved::Lost, Moved::Given(5), Moved::Lost]);
        assert_eq!(lost::<Row<Leaf<i64>, 3>>(&row), [0, 2]);
    }

    /// TYPE-16c, TYPE-16i: what each kind of composite says of a part that it was
    /// given, of one that it lost and of one that is as it was.
    #[test]
    fn a_change_has_a_text_for_each_kind() {
        let names = Quotes::NAMES;
        let text = |bid, ask| <Quote as EntryParts>::change_text(&change(bid, ask), names);
        let given = |text: &str| Moved::Given(text.to_owned());
        assert_eq!(
            text(Moved::Given(1), Moved::Lost),
            given("delta<m::Quote>(bid: 1, removed: {\"ask\",})")
        );
        assert_eq!(text(Moved::Kept, Moved::Lost), Moved::Lost);
        // TST-16. At the root a remaining bid keeps this result valid.
        let lost = change(Moved::Kept, Moved::Lost);
        let record = crate::composite::PartsRecord::<Quote, Quotes>::delta(lost);
        assert_eq!(record.to_text(), r#"delta<m::Quote>(removed: {"ask",})"#);
        assert_eq!(text(Moved::Kept, Moved::Kept), Moved::Kept);
        let pair = Names {
            ty: "tuple<i64, i64>",
            kind: Kind::Tuple,
            parts: &[("", NUMBER), ("", NUMBER)],
        };
        // TYPE-16d, TYPE-16i. A change takes a part away by its place.
        let mut taken = change(Moved::Given(1), Moved::Kept);
        <Quote as EntryParts>::take_part(&mut taken, 1);
        assert_eq!(taken, change(Moved::Given(1), Moved::Lost));
        // FMT-5. An empty tuple expectation omits the all-null update.
        assert_eq!(
            <Quote as EntryParts>::describe_change(
                &change(Moved::Kept, Moved::Kept),
                &pair,
                true,
                &[]
            ),
            given("delta<tuple<i64, i64>>()")
        );
        assert_eq!(quote(1, 2).told(&pair), "(1, 2)");
        assert_eq!(
            <Quote as EntryParts>::change_text(&change(Moved::Lost, Moved::Given(2)), &pair),
            given("delta<tuple<i64, i64>>(updated: (null, 2), removed: {0,})")
        );
        type Three = Row<Leaf<i64>, 3>;
        let list = Names {
            ty: "list<i64, 3>",
            kind: Kind::List,
            parts: &[("", NUMBER)],
        };
        assert_eq!(Row([1_i64, 2, 3]).told(&list), "[1, 2, 3]");
        assert_eq!(
            <Three as EntryParts>::change_text(
                &Row([Moved::Kept, Moved::Given(5), Moved::Lost]),
                &list
            ),
            given("delta<list<i64, 3>>(updated: {1: 5}, removed: {2,})")
        );
    }
}
