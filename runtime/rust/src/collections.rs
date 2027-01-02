//! Sets and dictionaries as ordinary values beside the endpoints that hold them:
//! the changes that a node publishes (TYPE-16), what a cell of a trace gives
//! (TST-5), and what a test records of a result.
//!
//! ```text
//! generated code --[SetDelta, DictDelta]--> Out --> Set, Dict --> In --[delta]--> a node
//! a trace        --[SetEdit, DictEdit]----> a replay
//! a result       --[SetRecord, DictRecord]--> the test host, which holds it to an edit
//! ```
//!
//! Ordinary values keep an index alongside the sequence (`indexed`). For edits and deltas,
//! a list stands for the members or the entries in each. None of them promises an
//! order, so two are compared without one, and a text is sorted. A dictionary whose
//! entries are structs, tuples or lists has forms of its own (`entries`).

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use crate::Outcome;
use crate::memory::Stored;
use crate::piece::{Cx, Fault, Place};
use crate::replay::Publishes;
use crate::stored::registered;
use crate::table::endpoint::{Dict, Key};
use crate::table::set::Set;
use crate::tolerance::Tolerance;
use crate::types::Value;
use crate::views::{In, Out, Time};

mod entries;
mod indexed;
mod listed;
mod nullable;
pub use entries::{EntriesCell, EntriesEdit, EntriesRecord};
pub use indexed::{
    Entries, Indexed, Members, dict, entry, entry_mut, get, get_result, insert_set_member, put, set,
};
pub use listed::{ListDelta, ListEdit, ListRecord};
pub(crate) use nullable::nullable_text;
pub use nullable::{NullEdit, NullRecord, Nullable, RecordOf};

/// `delta<set<K>>` (TYPE-16c).
#[derive(Clone, Debug)]
pub struct SetDelta<K> {
    /// The members that came.
    pub added: Vec<K>,
    /// The members that left.
    pub removed: Vec<K>,
}

registered! {
    [K: 'static + Send + Sync] SetDelta<K> { Self { added, removed } }
}

// By hand, here and below: `derive` would ask that `K` has it.
impl<K> Default for SetDelta<K> {
    fn default() -> Self {
        Self {
            added: Vec::new(),
            removed: Vec::new(),
        }
    }
}

/// OPS-2. Two changes are equal where the same members came and the same left. Neither
/// has an order.
impl<K: Eq + Hash> PartialEq for SetDelta<K> {
    fn eq(&self, other: &Self) -> bool {
        same_members(&self.added, &other.added) && same_members(&self.removed, &other.removed)
    }
}

/// `delta<dict<K, V>>`, for a V that publishes whole (TYPE-16c). Of one whose entries
/// have parts, V is the change of an entry.
#[derive(Clone, Debug)]
pub struct DictDelta<K, V> {
    /// The entries that were published, each with its value.
    pub updated: Vec<(K, V)>,
    /// The keys whose entry lost its value.
    pub removed: Vec<K>,
}

registered! {
    [K: 'static + Send + Sync, V: 'static + Send + Sync] DictDelta<K, V> {
        Self { updated, removed }
    }
}

/// OPS-2. As two changes of a set are, with an equal value for each key.
impl<K: Eq + Hash, V: PartialEq> PartialEq for DictDelta<K, V> {
    fn eq(&self, other: &Self) -> bool {
        same_entries(&self.updated, &other.updated) && same_members(&self.removed, &other.removed)
    }
}

impl<K, V> Default for DictDelta<K, V> {
    fn default() -> Self {
        Self {
            updated: Vec::new(),
            removed: Vec::new(),
        }
    }
}

/// The element of `list` at `index`, which counts from the end where it is below zero
/// (EXPR-7).
pub fn element<T>(list: &[T], index: i64) -> Option<&T> {
    list.get(position(list.len(), index)?)
}

/// As [`element`], as a place to write (EXPR-3).
pub fn element_mut<T>(list: &mut [T], index: i64) -> Option<&mut T> {
    let at = position(list.len(), index)?;
    list.get_mut(at)
}

fn position(length: usize, index: i64) -> Option<usize> {
    let from = if index < 0 { length as i64 } else { 0 };
    usize::try_from(from + index).ok()
}

/// TYPE-16c, EXPR-7. Borrow an updated value directly from a delta.
pub fn delta_entry<'a, K: PartialEq, V>(entries: &'a [(K, V)], key: &K) -> Option<&'a V> {
    let found = entries.iter().find(|(held, _)| held == key);
    found.map(|(_, value)| value)
}

/// IDX-4, ERR-6. [`get_result`] of what a change of a dictionary updated.
pub fn delta_get_result<K: PartialEq, V: Clone>(entries: &[(K, V)], key: &K) -> Outcome<V> {
    indexed::found(delta_entry(entries, key))
}

/// What one cell of the trace of a set publishes, or expects of a result (TST-5).
#[derive(Clone, Debug)]
pub enum SetEdit<K> {
    /// The set of these members.
    Whole(Vec<K>),
    /// A change.
    Delta(SetDelta<K>),
}

registered! {
    [K: 'static + Send + Sync] SetEdit<K> { Self::Whole(members), Self::Delta(delta) }
}

/// What one cell of the trace of a dictionary publishes, or expects of a result
/// (TST-5).
#[derive(Clone, Debug)]
pub enum DictEdit<K, V> {
    /// The dictionary of these entries.
    Whole(Vec<(K, V)>),
    /// A change.
    Delta(DictDelta<K, V>),
}

registered! {
    [K: 'static + Send + Sync, V: 'static + Send + Sync] DictEdit<K, V> {
        Self::Whole(entries), Self::Delta(delta)
    }
}

impl<K: Key> Publishes<Set<K>> for SetEdit<K> {
    fn publish(&self, out: &mut Out<'_, Set<K>>, at: Place, _: &mut Cx<'_>) -> Result<(), Fault> {
        match self {
            Self::Whole(members) => out.replace(members.clone(), at),
            Self::Delta(delta) => out.apply(delta.clone(), at),
        }
    }
}

impl<K: Key, V: Stored + Clone> Publishes<Dict<K, V>> for DictEdit<K, V> {
    fn publish(
        &self,
        out: &mut Out<'_, Dict<K, V>>,
        at: Place,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        match self {
            Self::Whole(entries) => out.replace(entries.clone(), at),
            Self::Delta(delta) => out.apply(delta.clone(), at),
        }
    }
}

/// What a collection published in one cycle: its change of the type `D`, and the
/// members or the entries `E` that it held after it, where a test [asks](Held) for
/// them.
#[derive(Clone, Debug)]
pub struct Record<D, E> {
    change: D,
    held: Option<Vec<E>>,
}

registered! {
    [D: Stored, E: 'static + Send + Sync] Record<D, E> { Self { change, held } }
}

impl<D: Default, E> Default for Record<D, E> {
    fn default() -> Self {
        Self {
            change: D::default(),
            held: None,
        }
    }
}

/// What a set published in one cycle.
pub type SetRecord<K> = Record<SetDelta<K>, K>;

/// What a dictionary published in one cycle.
pub type DictRecord<K, V> = Record<DictDelta<K, V>, (K, V)>;

impl<D: Clone, E> Record<D, E> {
    /// The record without what is held: all that a comparison of two recordings reads
    /// (TST-16).
    pub fn change_alone(&self) -> Self {
        Self {
            change: self.change.clone(),
            held: None,
        }
    }
}

impl<K: Key> SetRecord<K> {
    /// Whether it is what `cell` expects. TST-5: "A cell written as a `delta<T>` is
    /// compared with the delta its tuple holds, and one written as a T with the value
    /// the result holds". A member is exact (TST-4), so no tolerance is asked.
    pub fn meets(&self, cell: &SetEdit<K>, _: &mut Tolerance) -> bool {
        match cell {
            SetEdit::Whole(members) => {
                let held = self.held.as_ref();
                held.is_some_and(|held| same_members(held, members))
            }
            SetEdit::Delta(delta) => self.change == *delta,
        }
    }

    /// Whether `other`, of another recording, has the same change (TST-4, TST-16).
    pub fn same_change(&self, other: &Self, _: &mut Tolerance) -> bool {
        self.change == other.change
    }

    /// The text of a record (`docs/architecture/runner.md`).
    pub fn to_text(&self) -> String {
        let held = self.held.as_ref().map(|held| members_text(held));
        holding(self.change.to_text(), held)
    }
}

/// TST-5, for a dictionary whose change has a `C` for an entry that holds a `V`.
/// `close` says whether two of them are equal `within` the tolerance (TST-4).
impl<K: Key, V, C> Record<DictDelta<K, C>, (K, V)> {
    /// Whether the dictionary holds these entries, as far as it was asked for them.
    fn holds(&self, entries: &[(K, V)], within: &mut Tolerance, close: Close<V>) -> bool {
        let held = self.held.as_ref();
        held.is_some_and(|held| close_entries(held, entries, within, K::literal, close))
    }

    /// Whether it published this change. The entries come before the keys that went, as on
    /// hgraph: two numbers that are too far apart are named also where these differ too.
    fn changed_by(&self, delta: &DictDelta<K, C>, within: &mut Tolerance, close: Close<C>) -> bool {
        close_entries(
            &self.change.updated,
            &delta.updated,
            within,
            K::literal,
            close,
        ) && same_members(&self.change.removed, &delta.removed)
    }
}

impl<K: Key, V: Value + PartialEq> DictRecord<K, V> {
    /// Whether it is what `cell` expects, as [`SetRecord`] has it of a set, each
    /// number of a value `within` the tolerance (TST-4).
    pub fn meets(&self, cell: &DictEdit<K, V>, within: &mut Tolerance) -> bool {
        match cell {
            DictEdit::Whole(entries) => self.holds(entries, within, V::close),
            DictEdit::Delta(delta) => self.changed_by(delta, within, V::close),
        }
    }

    /// Whether `other`, of another recording, has the same change, each number of a value
    /// `within` the tolerance (TST-4, TST-16).
    pub fn same_change(&self, other: &Self, within: &mut Tolerance) -> bool {
        self.changed_by(&other.change, within, V::close)
    }

    /// The text of a record (`docs/architecture/runner.md`).
    pub fn to_text(&self) -> String {
        let held = self.held.as_ref().map(|held| entries_text(held));
        holding(self.change.to_text(), held)
    }
}

impl<K: Value> SetDelta<K> {
    fn to_text(&self) -> String {
        let added = (!self.added.is_empty()).then(|| members_text(&self.added));
        let removed = (!self.removed.is_empty()).then(|| members_text(&self.removed));
        let properties = changed([("added", added), ("removed", removed)]);
        format!("delta<set<{}>>({properties})", K::NAME)
    }
}

impl<K: Value, V: Value> DictDelta<K, V> {
    fn to_text(&self) -> String {
        let (key, value) = (K::NAME, V::NAME);
        let updated = (!self.updated.is_empty()).then(|| entries_text(&self.updated));
        let removed = (!self.removed.is_empty()).then(|| members_text(&self.removed));
        let properties = changed([("updated", updated), ("removed", removed)]);
        format!("delta<dict<{key}, {value}>>({properties})")
    }
}

impl<K: Value> SetEdit<K> {
    /// Whether it is held to what the set holds, and not to its change.
    pub fn is_whole(&self) -> bool {
        matches!(self, Self::Whole(_))
    }

    /// Its text in the message of a comparison that fails.
    pub fn to_text(&self) -> String {
        match self {
            Self::Whole(members) => members_text(members),
            Self::Delta(delta) => delta.to_text(),
        }
    }
}

impl<K: Value, V: Value> DictEdit<K, V> {
    /// Whether it is held to what the dictionary holds, and not to its change.
    pub fn is_whole(&self) -> bool {
        matches!(self, Self::Whole(_))
    }

    /// Its text in the message of a comparison that fails.
    pub fn to_text(&self) -> String {
        match self {
            Self::Whole(entries) => entries_text(entries),
            Self::Delta(delta) => delta.to_text(),
        }
    }
}

/// In which cycles a record has what the collection holds. That is a copy of the
/// whole, so a test asks for it only where it writes the record out or compares a
/// whole value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Held {
    /// In each one.
    Always,
    /// In those at these times, which rise.
    At(Vec<Time>),
}

registered! {
    [] Held { Self::Always, Self::At(times) }
}

impl Held {
    /// Whether it is asked for in the cycle at `now`.
    pub(crate) fn at(&self, now: Time) -> bool {
        match self {
            Self::Always => true,
            Self::At(times) => times.binary_search(&now).is_ok(),
        }
    }
}

/// Whether two sets have the same members (OPS-2).
pub fn same_members<K: Eq + Hash>(one: &[K], other: &[K]) -> bool {
    one.iter().collect::<HashSet<_>>() == other.iter().collect::<HashSet<_>>()
}

/// Whether two dictionaries have the same keys, each with an equal value (OPS-2).
pub fn same_entries<K: Eq + Hash, V: PartialEq>(one: &[(K, V)], other: &[(K, V)]) -> bool {
    fn by_key<K: Eq + Hash, V>(entries: &[(K, V)]) -> HashMap<&K, &V> {
        entries.iter().map(|(key, value)| (key, value)).collect()
    }
    by_key(one) == by_key(other)
}

/// How two values of one type are held to each other (TST-4): what was published, what
/// is expected, and the tolerance of their numbers.
type Close<V> = fn(&V, &V, &mut Tolerance) -> bool;

/// Whether two dictionaries have the same keys, each with a value that is `close`
/// (TST-4). Of the values that are not, the tolerance keeps the numbers of the first by
/// the `order` of its key.
fn close_entries<K: Eq + Hash, V, O: Ord>(
    seen: &[(K, V)],
    expected: &[(K, V)],
    within: &mut Tolerance,
    order: fn(&K) -> O,
    close: Close<V>,
) -> bool {
    let seen: HashMap<&K, &V> = seen.iter().map(|(key, value)| (key, value)).collect();
    let expected: HashMap<&K, &V> = expected.iter().map(|(key, value)| (key, value)).collect();
    if seen.len() != expected.len() || !seen.keys().all(|key| expected.contains_key(key)) {
        return false;
    }
    let pairs = seen.into_iter().map(|entry| (entry, expected[entry.0]));
    close_pairs(
        pairs,
        within,
        |(key, _)| order(key),
        |(_, value), expected, within| close(value, expected, within),
    )
}

/// Whether each two entries of one key, the one published and what is expected of it, are
/// `close` (TST-4). Of those that are not, the tolerance keeps the numbers of the first by
/// the `order` of its key, which is that of a dictionary's text. Every comparison of
/// dictionaries names its mismatch so.
pub(crate) fn close_pairs<A: Copy, B, O: Ord>(
    pairs: impl IntoIterator<Item = (A, B)>,
    within: &mut Tolerance,
    order: impl Fn(A) -> O,
    close: impl Fn(A, B, &mut Tolerance) -> bool,
) -> bool {
    let mut first = None;
    for (seen, expected) in pairs {
        if close(seen, expected, within) {
            continue;
        }
        let apart = within.take_apart();
        let place = order(seen);
        if first.as_ref().is_none_or(|(before, _)| place < *before) {
            first = Some((place, apart));
        }
    }
    let Some((_, apart)) = first else {
        return true;
    };
    within.put_apart(apart);
    false
}

/// The two values of each key of `one`, in its order: for values that Rust's `==` does
/// not compare as the language does (OPS-2). `None` stands for a key that `other` has not.
/// A key is looked up when its turn comes, so a comparison that fails comes before a later
/// key that is not there (OPS-14). The caller compares the lengths first.
pub fn by_key<'a, K: Eq + Hash, V>(
    one: &'a [(K, V)],
    other: &'a [(K, V)],
) -> impl Iterator<Item = Option<(&'a V, &'a V)>> {
    let found: HashMap<&'a K, &'a V> = other.iter().map(|(key, value)| (key, value)).collect();
    one.iter()
        .map(move |(key, value)| Some((value, *found.get(key)?)))
}

/// The text of a change, then `, holding ` and that of what is held, if it is there.
pub(crate) fn holding(change: String, held: Option<String>) -> String {
    match held {
        Some(held) => format!("{change}, holding {held}"),
        None => change,
    }
}

/// The properties of a delta that are there: one that is empty is left out (FMT-5).
pub(crate) fn changed(properties: [(&str, Option<String>); 2]) -> String {
    let text = |(name, text): (&str, Option<String>)| Some(format!("{name}: {}", text?));
    let texts: Vec<_> = properties.into_iter().filter_map(text).collect();
    texts.join(", ")
}

/// Texts in the order of their bytes, as a set and a dictionary promise none.
pub(crate) fn sorted(mut texts: Vec<String>) -> Vec<String> {
    texts.sort_unstable();
    texts
}

/// A set of these texts as a program writes it: `{1, 2}`, `{1,}` or `{,}` (EXPR-9).
pub(crate) fn set_literal(members: &[String]) -> String {
    let comma = if members.len() < 2 { "," } else { "" };
    format!("{{{}{comma}}}", members.join(", "))
}

/// A dictionary of these texts, each `key: value`: `{1: 2}` or `{:}` (EXPR-9).
pub(crate) fn dict_literal(entries: &[String]) -> String {
    if entries.is_empty() {
        return "{:}".to_owned();
    }
    format!("{{{}}}", entries.join(", "))
}

fn members_text<K: Value>(members: &[K]) -> String {
    set_literal(&sorted(members.iter().map(K::literal).collect()))
}

fn entries_text<K: Value, V: Value>(entries: &[(K, V)]) -> String {
    let text = |(key, value): &(K, V)| {
        let mut out = key.literal();
        out.push_str(": ");
        value.write_literal(&mut out);
        out
    };
    dict_literal(&sorted(entries.iter().map(text).collect()))
}

/// A set or a dictionary: what its trace gives and what is recorded of it.
pub trait Collection: Stored + Default {
    /// What one cell of its trace publishes.
    type Edit: Publishes<Self>;
    /// What a test records of one publication.
    type Record: Stored + Clone + Default;

    /// The record of what `input` published in this cycle, if it did, with what it
    /// holds where `held` says so.
    #[doc(hidden)]
    fn observe(input: In<'_, Self>, held: bool) -> Option<Self::Record>;
}

impl<K: Key> Collection for Set<K> {
    type Edit = SetEdit<K>;
    type Record = SetRecord<K>;

    fn observe(input: In<'_, Self>, held: bool) -> Option<SetRecord<K>> {
        let whole = input.value().filter(|_| held);
        Some(Record {
            change: input.delta()?,
            held: whole.map(|set| set.members().collect()),
        })
    }
}

impl<K: Key, V: Stored + Clone> Collection for Dict<K, V> {
    type Edit = DictEdit<K, V>;
    type Record = DictRecord<K, V>;

    fn observe(input: In<'_, Self>, held: bool) -> Option<DictRecord<K, V>> {
        let whole = input.value().filter(|_| held);
        Some(Record {
            change: input.delta()?,
            held: whole.map(|dict| dict.entries().collect()),
        })
    }
}

/// The laws of an output on what generated code calls, and what a change costs.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::Stamped;
    use crate::trial::counts;
    use crate::types::Str;
    use crate::views::Evaluation;

    const AT: Place = Place {
        file: "m.hgl",
        line: 1,
    };
    const BARRED: &str = "value.write_after_invalidate";

    type Book = Dict<i64, i64>;

    /// TST-4, LEX-12: members and entries are literals, in the order of the bytes of
    /// those. `:` comes before `Z`, so a whole minute is after its first second.
    #[test]
    fn temporal_members_are_in_the_order_of_their_literals() {
        use hgl_value_rules::temporal::DateTime;
        let [minute, second] = [0, 1_000_000].map(|at| DateTime::from_micros(at).unwrap());
        let members = "{@1970-01-01T00:00:01Z, @1970-01-01T00:00Z}";
        assert_eq!(SetEdit::Whole(vec![minute, second]).to_text(), members);
        let delta = DictDelta {
            updated: vec![(1, minute)],
            removed: vec![],
        };
        assert_eq!(
            DictEdit::Delta(delta).to_text(),
            "delta<dict<i64, datetime>>(updated: {1: @1970-01-01T00:00Z})"
        );
        let list = ListEdit::Whole(vec![minute]);
        assert_eq!(list.to_text(), "[@1970-01-01T00:00Z]");
    }

    /// What one evaluation does.
    type Acts<'a, T> = &'a dyn Fn(&mut Out<'_, T>) -> Result<(), Fault>;

    /// Runs one evaluation of a dictionary at `now`, and gives the text of what its
    /// readers find.
    fn cycle(
        place: &mut Stamped<Book>,
        now: Time,
        acts: impl FnOnce(&mut Out<'_, Book>) -> Result<(), Fault>,
    ) -> (Result<(), &'static str>, String) {
        let ended = acts(&mut Evaluation::new(place, now)).map_err(|fault| fault.code);
        let seen = Book::observe(In::new(place, now), true);
        (
            ended,
            seen.map_or_else(|| "_".into(), |seen| seen.to_text()),
        )
    }

    fn change<K: Clone, V: Clone>(updated: &[(K, V)], removed: &[K]) -> DictDelta<K, V> {
        DictDelta {
            updated: updated.to_vec(),
            removed: removed.to_vec(),
        }
    }

    /// OPS-14: the values of a key come before a later key that is not there.
    #[test]
    fn the_values_of_a_key_come_before_a_later_missing_key() {
        let one = [("a", 1), ("b", 2), ("c", 3)];
        let other = [("c", 30), ("x", 20), ("a", 10)];
        let pairs: Vec<_> = by_key(&one, &other).collect();
        assert_eq!(pairs, [Some((&1, &10)), None, Some((&3, &30))]);
    }

    /// COLL-8, COLL-11. Insertion keeps the first equal value and an older snapshot.
    #[test]
    fn insertion_keeps_the_first_member_and_its_snapshot() {
        #[derive(Clone)]
        struct Quote {
            id: i64,
            price: i64,
        }
        impl PartialEq for Quote {
            fn eq(&self, other: &Self) -> bool {
                self.id == other.id
            }
        }

        impl Eq for Quote {}
        impl Hash for Quote {
            fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
                self.id.hash(state);
            }
        }
        let mut values = set(vec![Quote { id: 1, price: 10 }]);
        let snapshot = values.clone();
        let storage = values.as_ptr();
        insert_set_member(&mut values, Quote { id: 1, price: 20 });
        insert_set_member(&mut values, Quote { id: 2, price: 30 });
        assert_eq!(
            values.iter().map(|quote| quote.price).collect::<Vec<_>>(),
            [10, 30]
        );
        assert_eq!(values.as_ptr(), storage);
        assert_eq!(snapshot.len(), 1);
        assert_eq!(snapshot[0].price, 10);

        // An atomic list is held as its ordinary payload.
        let mut whole = set(vec![vec![1, 2]]);
        insert_set_member(&mut whole, vec![1, 2]);
        insert_set_member(&mut whole, vec![3]);
        assert_eq!(whole.into_vec(), [vec![1, 2], vec![3]]);
    }

    /// S1 to S4, TIME-7, END-5: a whole write, a change, a removal and a write after
    /// it are one net change of the evaluation.
    #[test]
    fn a_dictionary_publishes_its_net_change() {
        let mut place = Stamped::never(Book::default());
        let place = &mut place;
        let text =
            |place: &mut Stamped<Book>, now, acts: fn(&mut Out<'_, Book>) -> Result<(), Fault>| {
                let (ended, text) = cycle(place, now, acts);
                assert_eq!(ended, Ok(()));
                text
            };
        assert_eq!(
            text(place, 1, |out| out.apply(change(&[], &[7]), AT)),
            "delta<dict<i64, i64>>(), holding {:}"
        );
        assert_eq!(text(place, 2, |out| out.apply(change(&[], &[7]), AT)), "_");
        assert_eq!(
            text(place, 3, |out| out.replace(vec![(1, 10), (2, 20)], AT)),
            "delta<dict<i64, i64>>(updated: {1: 10, 2: 20}), holding {1: 10, 2: 20}"
        );
        assert_eq!(
            text(place, 4, |out| {
                out.apply(change(&[], &[1]), AT)?;
                assert_eq!(out.entry(&1), None);
                out.put(1, 11, AT)?;
                assert_eq!(out.entry(&1), Some(&11));
                assert_eq!(out.entry_modified(&1), Some(3));
                Ok(())
            }),
            "delta<dict<i64, i64>>(updated: {1: 11}), holding {1: 11, 2: 20}"
        );
        assert_eq!(
            text(place, 5, |out| {
                out.put(3, 30, AT)?;
                assert_eq!(out.entry_modified(&3), None);
                out.apply(change(&[], &[3]), AT)
            }),
            "_"
        );
        assert_eq!(
            text(place, 6, |out| out.replace(vec![(2, 20)], AT)),
            "delta<dict<i64, i64>>(updated: {2: 20}, removed: {1,}), holding {2: 20}"
        );
    }

    /// S5, S6, END-4, END-11, ERR-5: an entry that was invalidated takes no value in
    /// the same evaluation, another one does, and what was written stands.
    #[test]
    fn an_invalidated_entry_takes_no_value() {
        let mut place = Stamped::never(Book::default());
        let place = &mut place;
        let (ended, _) = cycle(place, 1, |out| out.replace(vec![(1, 10), (2, 20)], AT));
        assert_eq!(ended, Ok(()));
        let (ended, text) = cycle(place, 2, |out| {
            out.invalidate_entry(1);
            out.put(2, 21, AT)?;
            out.put(1, 11, AT)
        });
        assert_eq!(ended, Err(BARRED));
        assert_eq!(
            text,
            "delta<dict<i64, i64>>(updated: {2: 21}, removed: {1,}), holding {2: 21}"
        );
        assert!(!In::new(place, 2).all_valid());
        let (ended, _) = cycle(place, 3, |out| {
            out.invalidate();
            out.apply(DictDelta::default(), AT)
        });
        assert_eq!(ended, Err(BARRED));
        assert!(In::new(place, 3).lost());
        let (ended, text) = cycle(place, 4, |out| out.put(1, 12, AT));
        assert_eq!(ended, Ok(()));
        assert_eq!(
            text,
            "delta<dict<i64, i64>>(updated: {1: 12}), holding {1: 12}"
        );
    }

    /// END-5. An `invalidate` of a key that is not there makes no empty dictionary.
    #[test]
    fn an_invalidate_of_nothing_is_no_publication() {
        let mut place = Stamped::never(Book::default());
        let (_, text) = cycle(&mut place, 1, |out| {
            out.invalidate_entry(1);
            Ok(())
        });
        assert_eq!(text, "_");
        assert!(!In::new(&place, 1).valid());
    }

    /// TIME-7, END-5: a set given what it has is no tick, and one with no value that
    /// gains and loses a member is valid and empty.
    #[test]
    fn a_set_publishes_what_changed() {
        let mut place = Stamped::never(Set::<Str>::default());
        let mut cycle = |now, acts: Acts<'_, Set<Str>>| {
            acts(&mut Evaluation::new(&mut place, now)).unwrap();
            let seen = Set::observe(In::new(&place, now), true);
            seen.map_or_else(|| "_".to_owned(), |seen| seen.to_text())
        };
        let delta = |added: &[&str], removed: &[&str]| SetDelta {
            added: added.iter().map(|text| Str::from(*text)).collect(),
            removed: removed.iter().map(|text| Str::from(*text)).collect(),
        };
        assert_eq!(
            cycle(1, &|out| {
                out.apply(delta(&["a"], &[]), AT)?;
                out.apply(delta(&[], &["a"]), AT)
            }),
            "delta<set<str>>(), holding {,}"
        );
        assert_eq!(
            cycle(2, &|out| out.apply(delta(&["b", "a"], &[]), AT)),
            "delta<set<str>>(added: {\"a\", \"b\"}), holding {\"a\", \"b\"}"
        );
        assert_eq!(cycle(3, &|out| out.apply(delta(&["a"], &["c"]), AT)), "_");
        assert_eq!(
            cycle(4, &|out| out.replace(vec!["b".into(), "a".into()], AT)),
            "_"
        );
        assert_eq!(
            cycle(5, &|out| out.replace(vec!["c".into(), "a".into()], AT)),
            "delta<set<str>>(added: {\"c\",}, removed: {\"b\",}), holding {\"a\", \"c\"}"
        );
        assert_eq!(
            cycle(6, &|out| {
                out.invalidate();
                Ok(())
            }),
            "_"
        );
        assert_eq!(
            cycle(7, &|out| out.replace(vec!["a".into()], AT)),
            "delta<set<str>>(added: {\"a\",}), holding {\"a\",}"
        );
    }

    /// G3, G4: an update of one entry visits as many touched slots at 10 entries as
    /// at 100,000, for the writer and for a recorder of the change, and neither walks
    /// over the whole. A recorder of what is held does.
    #[test]
    fn an_update_costs_the_same_at_any_size() {
        let cost = |entries: i64| {
            let mut place = Stamped::never(Book::default());
            let filled = (0..entries).map(|key| (key, key)).collect();
            let mut out = Evaluation::new(&mut place, 1);
            out.replace(filled, AT).unwrap();
            drop(out);
            // The next evaluation drains what the first one touched.
            Evaluation::new(&mut place, 2).put(0, 1, AT).unwrap();
            counts();
            let mut out = Evaluation::new(&mut place, 3);
            out.put(3, 7, AT).unwrap();
            out.apply(change(&[(4, 8)], &[5]), AT).unwrap();
            drop(out);
            let seen = Book::observe(In::new(&place, 3), false).unwrap();
            assert!(seen.meets(
                &DictEdit::Delta(change(&[(3, 7), (4, 8)], &[5])),
                &mut Tolerance::default()
            ));
            let updated = counts();
            assert_eq!(updated.walked, 0);
            Book::observe(In::new(&place, 3), true).unwrap();
            // One key has left.
            assert_eq!(counts().walked, entries as usize - 1);
            updated.touches
        };
        let few = cost(10);
        assert!(few > 0);
        let many = if cfg!(miri) { 1_000 } else { 100_000 };
        assert_eq!(cost(many), few);
    }

    /// COLL-7. Two of one value are one, and the last value of a key counts.
    #[test]
    fn a_literal_has_each_key_once() {
        assert_eq!(set(vec![2, 1, 2]).into_vec(), [2, 1]);
        assert_eq!(
            dict(vec![(1, 'a'), (2, 'b'), (1, 'c')]).into_vec(),
            [(1, 'c'), (2, 'b')]
        );
    }

    /// EXPR-3, EXPR-7. A part of an ordinary value is found in place, by an index from
    /// either end or by its key.
    #[test]
    fn a_part_is_a_place() {
        let mut rows = dict(vec![(1, vec![10, 20]), (2, vec![])]);
        *element_mut(entry_mut(&mut rows, &1).unwrap(), -1).unwrap() = 21;
        assert_eq!(entry(&rows, &1), Some(&vec![10, 21]));
        assert_eq!(element(&rows[0].1, 0), Some(&10));
        for outside in [2, -3, i64::MIN, i64::MAX] {
            assert_eq!(element(&rows[0].1, outside), None);
        }
        assert_eq!(entry(&rows, &3), None);
        assert!(entry_mut(&mut rows, &3).is_none());
    }

    /// END-8. A key whose entry lost its value is not among those of the value.
    #[test]
    fn the_keys_of_a_value_have_values() {
        let mut place = Stamped::never(Book::default());
        let (ended, _) = cycle(&mut place, 1, |out| {
            out.replace(vec![(1, 10), (2, 20)], AT)?;
            out.invalidate_entry(1);
            Ok(())
        });
        assert_eq!(ended, Ok(()));
        let held = In::new(&place, 1).value().unwrap().valid_keys();
        assert_eq!(held.collect::<Vec<_>>(), [2]);
    }

    /// OPS-2. Neither a set nor a dictionary has an order.
    #[test]
    fn members_and_entries_are_compared_without_an_order() {
        assert!(same_members(&[1, 2], &[2, 1]));
        assert!(!same_members(&[1, 2], &[1, 3]));
        assert!(same_entries(&[(1, 'a'), (2, 'b')], &[(2, 'b'), (1, 'a')]));
        assert!(!same_entries(&[(1, 'a')], &[(1, 'b')]));
        assert!(
            by_key(&[(1, 'a'), (2, 'b')], &[(2, 'c'), (1, 'd')])
                .eq([Some((&'a', &'d')), Some((&'b', &'c')),])
        );
        let whole = change(&[(1, 10), (2, 20)], &[3, 4]);
        assert_eq!(whole, change(&[(2, 20), (1, 10)], &[4, 3]));
        assert_ne!(whole, change(&[(1, 10), (2, 20)], &[3]));
        assert!(by_key(&[(1, 'a')], &[(2, 'a')]).eq([None]));
    }

    /// TST-4. Of the values that are not close, the one whose key has the first text is
    /// named, where that key is the start of another too.
    #[test]
    fn the_first_key_by_its_text_is_named() {
        fn apart<K: Key>(seen: &[(K, f64)], expected: &[(K, f64)]) -> Option<(String, String)> {
            let seen = DictRecord {
                change: change(seen, &[]),
                held: None,
            };
            let mut half = Tolerance::new(0.5, 0.0);
            assert!(!seen.meets(&DictEdit::Delta(change(expected, &[])), &mut half));
            half.take_apart()
        }

        let named = apart(&[(10, 2.0), (1, 1.0)], &[(10, 3.0), (1, 4.0)]);
        assert_eq!(named, Some(("1.0".into(), "4.0".into())));

        // LEX-12. The text of a key is its literal: `09:30:01Z` is before `09:30Z`.
        let at = |micros| hgl_value_rules::temporal::DateTime::from_micros(micros).unwrap();
        let (opening, later) = (at(34_200_000_000), at(34_201_000_000));
        let named = apart(
            &[(opening, 1.0), (later, 2.0)],
            &[(opening, 4.0), (later, 5.0)],
        );
        assert_eq!(named, Some(("2.0".into(), "5.0".into())));
    }

    /// TST-4. Two numbers that are too far apart are named, as hgraph does, also where a
    /// key went that the cell does not take away. That key alone names none.
    #[test]
    fn the_numbers_are_named_before_a_removed_key() {
        let seen = DictRecord {
            change: change(&[(1, 3.0)], &[2]),
            held: None,
        };
        let apart = |expected: f64| {
            let mut half = Tolerance::new(0.5, 0.0);
            let cell = DictEdit::Delta(change(&[(1, expected)], &[]));
            assert!(!seen.meets(&cell, &mut half));
            half.take_apart()
        };
        assert_eq!(apart(5.0), Some(("3.0".into(), "5.0".into())));
        assert_eq!(apart(3.5), None);
    }

    /// TST-5. A whole cell is held to what the result holds, and a delta to its change.
    /// A record without what is held meets no whole cell.
    #[test]
    fn a_record_meets_a_cell() {
        let mut seen = DictRecord {
            change: change(&[(1, 10)], &[2]),
            held: Some(vec![(3, 30), (1, 10)]),
        };
        let whole = |entries: &[(i64, i64)]| DictEdit::Whole(entries.to_vec());
        assert!(seen.meets(&whole(&[(1, 10), (3, 30)]), &mut Tolerance::default()));
        assert!(!seen.meets(&whole(&[(1, 10)]), &mut Tolerance::default()));
        assert!(seen.meets(
            &DictEdit::Delta(change(&[(1, 10)], &[2])),
            &mut Tolerance::default()
        ));
        assert!(!seen.meets(
            &DictEdit::Delta(change(&[(1, 10)], &[])),
            &mut Tolerance::default()
        ));
        let alone = seen.change_alone();
        assert!(alone.same_change(&seen, &mut Tolerance::default()));
        seen = alone;
        assert!(!seen.meets(&whole(&[(1, 10), (3, 30)]), &mut Tolerance::default()));
        assert_eq!(
            [1, 2].map(|now| Held::At(vec![2, 5]).at(now)),
            [false, true]
        );
    }
}
