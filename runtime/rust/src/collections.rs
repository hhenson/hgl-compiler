//! Sets and dictionaries as ordinary values beside the endpoints that hold them:
//! the changes that a node publishes (TYPE-16), what a cell of a trace gives
//! (TST-5), and what a test records of a result.
//!
//! ```text
//! generated code --[SetDelta, DictDelta]--> Out --> Set, Dict --> In --[delta]--> a node
//! a trace        --[SetEdit, DictEdit]----> a replay
//! a result       --[SetRecord, DictRecord]--> the test host
//! ```
//!
//! A list stands for the members or the entries in each. None of them promises an
//! order, so two are compared without one, and a text is sorted.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use crate::memory::Stored;
use crate::piece::{Fault, Place};
use crate::replay::Publishes;
use crate::stored::registered;
use crate::table::endpoint::{Dict, Key};
use crate::table::set::Set;
use crate::types::Value;
use crate::views::{In, Out};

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

/// `delta<dict<K, V>>`, for a V that publishes whole (TYPE-16c).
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

impl<K, V> Default for DictDelta<K, V> {
    fn default() -> Self {
        Self {
            updated: Vec::new(),
            removed: Vec::new(),
        }
    }
}

/// The members `written`, each once: two of one value are one (COLL-7).
pub fn set<K: Eq + Hash + Clone>(written: Vec<K>) -> Vec<K> {
    let mut seen = HashSet::new();
    let fresh = |key: &K| seen.insert(key.clone());
    written.into_iter().filter(fresh).collect()
}

/// The entries `written`, one for each key, with the value written last (COLL-7).
pub fn dict<K: Eq + Hash + Clone, V>(written: Vec<(K, V)>) -> Vec<(K, V)> {
    let mut places = HashMap::new();
    let mut entries: Vec<(K, V)> = Vec::with_capacity(written.len());
    for (key, value) in written {
        let place = *places.entry(key.clone()).or_insert(entries.len());
        match entries.get_mut(place) {
            Some(entry) => entry.1 = value,
            None => entries.push((key, value)),
        }
    }
    entries
}

/// What one cell of the trace of a set publishes (TST-5).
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

/// What one cell of the trace of a dictionary publishes (TST-5).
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
    fn publish(&self, out: &mut Out<'_, Set<K>>, at: Place) -> Result<(), Fault> {
        match self {
            Self::Whole(members) => out.replace(members.clone(), at),
            Self::Delta(delta) => out.apply(delta.clone(), at),
        }
    }
}

impl<K: Key, V: Stored + Clone> Publishes<Dict<K, V>> for DictEdit<K, V> {
    fn publish(&self, out: &mut Out<'_, Dict<K, V>>, at: Place) -> Result<(), Fault> {
        match self {
            Self::Whole(entries) => out.replace(entries.clone(), at),
            Self::Delta(delta) => out.apply(delta.clone(), at),
        }
    }
}

/// What a set published in one cycle: the change, and the members it held after it.
///
/// A cell of an expectation has one of the two (TST-5: "A cell written as a
/// `delta<T>` is compared with the delta its tuple holds, and one written as a T
/// with the value the result holds"). So two records are equal where each part that
/// both have is.
#[derive(Clone, Debug)]
pub struct SetRecord<K> {
    change: Option<SetDelta<K>>,
    held: Option<Vec<K>>,
}

registered! {
    [K: 'static + Send + Sync] SetRecord<K> { Self { change, held } }
}

impl<K> Default for SetRecord<K> {
    fn default() -> Self {
        Self {
            change: None,
            held: None,
        }
    }
}

impl<K> SetRecord<K> {
    /// A cell that expects this change.
    pub fn delta(change: SetDelta<K>) -> Self {
        Self {
            change: Some(change),
            held: None,
        }
    }

    /// A cell that expects these members.
    pub fn whole(members: Vec<K>) -> Self {
        Self {
            change: None,
            held: Some(members),
        }
    }
}

impl<K: Eq + Hash> PartialEq for SetRecord<K> {
    fn eq(&self, other: &Self) -> bool {
        let change = |one: &SetDelta<K>, other: &SetDelta<K>| {
            same_members(&one.added, &other.added) && same_members(&one.removed, &other.removed)
        };
        agree(&self.change, &other.change, change)
            && agree(&self.held, &other.held, |one, other| {
                same_members(one, other)
            })
    }
}

impl<K: Value> SetRecord<K> {
    /// The text of a record (`docs/architecture/runner.md`).
    pub fn to_text(&self) -> String {
        let change = self.change.as_ref().map(|change| {
            format!(
                "delta<set<{}>>(added: {}, removed: {})",
                K::NAME,
                members_text(&change.added),
                members_text(&change.removed)
            )
        });
        joined(change, self.held.as_ref().map(|held| members_text(held)))
    }
}

/// What a dictionary published in one cycle, as [`SetRecord`] has it of a set.
#[derive(Clone, Debug)]
pub struct DictRecord<K, V> {
    change: Option<DictDelta<K, V>>,
    held: Option<Vec<(K, V)>>,
}

registered! {
    [K: 'static + Send + Sync, V: 'static + Send + Sync] DictRecord<K, V> {
        Self { change, held }
    }
}

impl<K, V> Default for DictRecord<K, V> {
    fn default() -> Self {
        Self {
            change: None,
            held: None,
        }
    }
}

impl<K, V> DictRecord<K, V> {
    /// A cell that expects this change.
    pub fn delta(change: DictDelta<K, V>) -> Self {
        Self {
            change: Some(change),
            held: None,
        }
    }

    /// A cell that expects these entries.
    pub fn whole(entries: Vec<(K, V)>) -> Self {
        Self {
            change: None,
            held: Some(entries),
        }
    }
}

impl<K: Eq + Hash, V: PartialEq> PartialEq for DictRecord<K, V> {
    fn eq(&self, other: &Self) -> bool {
        let change = |one: &DictDelta<K, V>, other: &DictDelta<K, V>| {
            same_entries(&one.updated, &other.updated) && same_members(&one.removed, &other.removed)
        };
        agree(&self.change, &other.change, change)
            && agree(&self.held, &other.held, |one, other| {
                same_entries(one, other)
            })
    }
}

impl<K: Value, V: Value> DictRecord<K, V> {
    /// The text of a record (`docs/architecture/runner.md`).
    pub fn to_text(&self) -> String {
        let change = self.change.as_ref().map(|change| {
            format!(
                "delta<dict<{}, {}>>(updated: {}, removed: {})",
                K::NAME,
                V::NAME,
                entries_text(&change.updated),
                members_text(&change.removed)
            )
        });
        joined(change, self.held.as_ref().map(|held| entries_text(held)))
    }
}

/// Whether the parts that both have are the same.
fn agree<T>(one: &Option<T>, other: &Option<T>, same: impl Fn(&T, &T) -> bool) -> bool {
    match (one, other) {
        (Some(one), Some(other)) => same(one, other),
        _ => true,
    }
}

fn same_members<K: Eq + Hash>(one: &[K], other: &[K]) -> bool {
    one.iter().collect::<HashSet<_>>() == other.iter().collect::<HashSet<_>>()
}

fn same_entries<K: Eq + Hash, V: PartialEq>(one: &[(K, V)], other: &[(K, V)]) -> bool {
    fn by_key<K: Eq + Hash, V>(entries: &[(K, V)]) -> HashMap<&K, &V> {
        entries.iter().map(|(key, value)| (key, value)).collect()
    }
    by_key(one) == by_key(other)
}

/// The change, `, holding ` and the value held, or the one of the two that is there.
fn joined(change: Option<String>, held: Option<String>) -> String {
    match (change, held) {
        (Some(change), Some(held)) => format!("{change}, holding {held}"),
        (one, other) => one.or(other).unwrap_or_default(),
    }
}

/// Texts in the order of their bytes, as a set and a dictionary promise none.
fn listed(mut texts: Vec<String>) -> String {
    texts.sort_unstable();
    format!("[{}]", texts.join(", "))
}

fn members_text<K: Value>(members: &[K]) -> String {
    let text = |member: &K| {
        let mut out = String::new();
        member.write_text(&mut out, true);
        out
    };
    listed(members.iter().map(text).collect())
}

fn entries_text<K: Value, V: Value>(entries: &[(K, V)]) -> String {
    let text = |(key, value): &(K, V)| {
        let mut out = String::new();
        key.write_text(&mut out, true);
        out.push_str(": ");
        value.write_text(&mut out, true);
        out
    };
    listed(entries.iter().map(text).collect())
}

/// A set or a dictionary: what its trace gives and what is recorded of it.
pub trait Collection: Stored + Default {
    /// What one cell of its trace publishes.
    type Edit: Publishes<Self>;
    /// What a test records of one publication.
    type Record: Stored + Clone + Default;

    /// The record of what `input` published in this cycle, if it did.
    #[doc(hidden)]
    fn observe(input: In<'_, Self>) -> Option<Self::Record>;
}

impl<K: Key> Collection for Set<K> {
    type Edit = SetEdit<K>;
    type Record = SetRecord<K>;

    fn observe(input: In<'_, Self>) -> Option<SetRecord<K>> {
        Some(SetRecord {
            change: Some(input.delta()?),
            held: input.value().map(|set| set.members().collect()),
        })
    }
}

impl<K: Key, V: Stored + Clone> Collection for Dict<K, V> {
    type Edit = DictEdit<K, V>;
    type Record = DictRecord<K, V>;

    fn observe(input: In<'_, Self>) -> Option<DictRecord<K, V>> {
        Some(DictRecord {
            change: Some(input.delta()?),
            held: input.value().map(|dict| dict.entries().collect()),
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
    use crate::views::{Evaluation, Time};

    const AT: Place = Place {
        file: "m.hgl",
        line: 1,
    };
    const BARRED: &str = "value.write_after_invalidate";

    type Book = Dict<i64, i64>;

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
        let seen = Book::observe(In::new(place, now));
        (
            ended,
            seen.map_or_else(|| "_".into(), |seen| seen.to_text()),
        )
    }

    fn change(updated: &[(i64, i64)], removed: &[i64]) -> DictDelta<i64, i64> {
        DictDelta {
            updated: updated.to_vec(),
            removed: removed.to_vec(),
        }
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
            "delta<dict<i64, i64>>(updated: [], removed: []), holding []"
        );
        assert_eq!(text(place, 2, |out| out.apply(change(&[], &[7]), AT)), "_");
        assert_eq!(
            text(place, 3, |out| out.replace(vec![(1, 10), (2, 20)], AT)),
            "delta<dict<i64, i64>>(updated: [1: 10, 2: 20], removed: []), holding [1: 10, 2: 20]"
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
            "delta<dict<i64, i64>>(updated: [1: 11], removed: []), holding [1: 11, 2: 20]"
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
            "delta<dict<i64, i64>>(updated: [2: 20], removed: [1]), holding [2: 20]"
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
            "delta<dict<i64, i64>>(updated: [2: 21], removed: [1]), holding [2: 21]"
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
            "delta<dict<i64, i64>>(updated: [1: 12], removed: []), holding [1: 12]"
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
            let seen = Set::observe(In::new(&place, now));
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
            "delta<set<str>>(added: [], removed: []), holding []"
        );
        assert_eq!(
            cycle(2, &|out| out.apply(delta(&["b", "a"], &[]), AT)),
            "delta<set<str>>(added: [\"a\", \"b\"], removed: []), holding [\"a\", \"b\"]"
        );
        assert_eq!(cycle(3, &|out| out.apply(delta(&["a"], &["c"]), AT)), "_");
        assert_eq!(
            cycle(4, &|out| out.replace(vec!["b".into(), "a".into()], AT)),
            "_"
        );
        assert_eq!(
            cycle(5, &|out| out.replace(vec!["c".into(), "a".into()], AT)),
            "delta<set<str>>(added: [\"c\"], removed: [\"b\"]), holding [\"a\", \"c\"]"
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
            "delta<set<str>>(added: [\"a\"], removed: []), holding [\"a\"]"
        );
    }

    /// G3, G4: an update of one entry visits as many touched slots at 10 entries as
    /// at 100,000, for the writer and for one who reads the change.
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
            let delta = In::new(&place, 3).delta().unwrap();
            assert_eq!((delta.updated.len(), delta.removed.len()), (2, 1));
            counts().touches
        };
        let few = cost(10);
        assert!(few > 0);
        let many = if cfg!(miri) { 1_000 } else { 100_000 };
        assert_eq!(cost(many), few);
    }

    /// COLL-7, TST-5. Two of one value are one, the last value of a key counts, and
    /// the parts that both records have decide.
    #[test]
    fn literals_and_records() {
        assert_eq!(set(vec![2, 1, 2]), [2, 1]);
        assert_eq!(
            dict(vec![(1, 'a'), (2, 'b'), (1, 'c')]),
            [(1, 'c'), (2, 'b')]
        );
        let seen = DictRecord {
            change: Some(change(&[(1, 10)], &[2])),
            held: Some(vec![(3, 30), (1, 10)]),
        };
        assert!(seen == DictRecord::whole(vec![(1, 10), (3, 30)]));
        assert!(seen != DictRecord::whole(vec![(1, 10)]));
        assert!(seen == DictRecord::delta(change(&[(1, 10)], &[2])));
        assert!(seen != DictRecord::delta(change(&[(1, 10)], &[])));
    }
}
