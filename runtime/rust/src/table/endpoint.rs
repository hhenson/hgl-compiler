//! A dictionary as the output of a node: what [`Out`] and [`In`] show of the
//! table, and what a host and the members' views ask of it.
//!
//! One [`Table`] owns the keys, their slots and what an evaluation changed,
//! whoever writes the entries:
//!
//! - A node writes each as a whole. They lie in the table's slots.
//! - A `map` gives its members' results. They stay in the frames of the members,
//!   in the slot of a slab with the number of the key's, and are not copied.
//!
//! Keys and entries change apart (MAP-10): a key that comes or goes without a
//! value is no tick of the dictionary, but a `map` over it must hear of it.

use std::any::Any;
use std::hash::Hash;

use super::slots::Slots;
use super::{EntryId, HELD, Table, VALID, WAS_VALID, dict};
use crate::keep::After;
use crate::memory::{Link, Slab, Stamped, Stored};
use crate::mesh::SnapshotField;
use crate::outer::Divided;
use crate::stored::registered;
use crate::types::Value;
use crate::views::{Edited, In, News, Out, Time};

#[cfg(test)]
mod tests;

/// Does the same with the table of either store.
macro_rules! each {
    ($dict:expr, $table:ident => $what:expr) => {
        match &$dict.store {
            Store::Own($crate::table::dict::Dict { table: $table }) => $what,
            Store::Members($table, ..) => $what,
        }
    };
}

mod exits;
mod members;
mod parts;
mod positions;
mod writes;

pub use exits::Exits;

/// What may be the key of a dictionary (TYPE-1): a value that lies in a frame,
/// with Rust's own equality and hash. That [`Value::KEY`] holds too is checked
/// where a dictionary is made.
pub trait Key: Stored + Value + Eq + Hash + Default {}
impl<K: Stored + Value + Eq + Hash + Default> Key for K {}

/// A dictionary with keys of `K`, as the output of a node.
///
/// A node writes one with [`Out::set`] and [`Out::remove`]. Where an entry
/// is itself a dictionary, `set` replaces it whole (TYPE-16).
/// [`Wiring::map`](crate::Wiring::map) gives one too.
pub struct Dict<K, V> {
    store: Store<K, V>,
}

enum Store<K, V> {
    Own(dict::Dict<K, V>),
    /// The keys, the frames of a `map`'s members, and where the result lies in
    /// each.
    Members(Table<K>, Slab, Link<V>),
}

registered! {
    [K: Key, V: Stored] Store<K, V> { Self::Own(dict), Self::Members(keys, slab, result) }
}
registered! {
    @checked [K: Key, V: Stored] Dict<K, V> { Self { store } }
    fn keys_at(&self) -> Time {
        each!(self, table => table.keys_changed_at())
    }
    fn invalidate_children(out: &mut Out<'_, Self>) {
        out.edit().table.invalidate_all();
        out.keyed = each!(out.stored(), table => table.so_far()).1;
    }
}

// CTRL-13. A map keeps its frames. Copy only the visible entries into
// an owned dictionary, including keys with no published value.
impl<K: Key, V: Stored + SnapshotField> crate::mesh::Moving for Dict<K, V> {
    const SNAPSHOT: Option<fn(&Self, Time) -> Self> = Some(|source, now| {
        let mut copy = Self::default();
        let dict = copy.own();
        dict.begin(now);
        source.copy_entries(dict, now, true, |to, key, (_, value)| {
            to.set(key, value.snapshot_field());
        });
        dict.finish();
        copy
    });
}

impl<K: Key, V> Default for Dict<K, V> {
    /// A dictionary with no key. It allocates nothing.
    fn default() -> Self {
        Dict {
            store: Store::Own(dict::Dict::default()),
        }
    }
}

impl<K: Key, V: Stored> Dict<K, V> {
    /// MAP-10. A child that has yet to publish still holds its key.
    pub(crate) fn has_keys(&self) -> bool {
        each!(self, table => table.held != 0)
    }

    /// TIME-2, TIME-3. Whether this walk published the entry, which is there. `told` is
    /// what the walk says of the whole dictionary. Without it, as on a first walk, the
    /// stamps alone tell, and this leaves it to them.
    pub(crate) fn ticked(&self, told: Option<News>, entry: EntryId) -> bool {
        told.is_none_or(|news| {
            news == News::Value && self.slots().look(entry.slot).news == News::Value
        })
    }

    // Capture and mesh snapshots share the distinction between an
    // absent key and an existing member without a published value.
    // `write` gives `target` the entry of a key that has a value here, in this slot.
    fn copy_entries(
        &self,
        target: &mut dict::Dict<K, V>,
        now: Time,
        replace: bool,
        write: impl Fn(&mut dict::Dict<K, V>, K, (u32, &V)),
    ) {
        let slots = self.slots();
        if replace {
            target.table.remove_all();
        }
        let mut copy = |at| {
            let entry = slots.look(at);
            if !entry.held {
                target.remove(entry.key);
            } else if let Some(value) = self.value(at) {
                write(target, entry.key.clone(), (at, value));
            } else {
                let slot = target.table.enter(entry.key.clone()).expect("a fresh edit");
                if target.table.valid(slot) {
                    target.table.invalidate(slot);
                }
            }
        };
        if replace {
            for at in 0..slots.count() {
                if slots.look(at).held {
                    copy(at);
                }
            }
        } else {
            for &at in slots.walked(now) {
                copy(at);
            }
        }
    }

    /// The result of a `map` whose members lie in `slab`.
    pub(crate) fn of_members(slab: Slab, result: Link<V>) -> Self {
        const { assert!(K::KEY, "not a dictionary key") };
        Dict {
            store: Store::Members(Table::empty(), slab, result),
        }
    }

    /// The keys and the frames of a `map`'s result, for its host.
    pub(crate) fn members(&mut self) -> (&mut Table<K>, &mut Slab) {
        let Store::Members(keys, slab, _) = &mut self.store else {
            unreachable!("nothing replaces the result of a `map`");
        };
        (keys, slab)
    }

    fn own(&mut self) -> &mut dict::Dict<K, V> {
        let Store::Own(dict) = &mut self.store else {
            unreachable!("a node does not write the result of a `map`");
        };
        dict
    }

    /// Its keys, for a reader that knows nothing of the entries.
    pub(crate) fn slots(&self) -> &dyn Slots<K> {
        each!(self, table => table)
    }

    /// MAP-10, SET-1. Whether its keys have a value, also where no entry has one. The keys
    /// of a published empty dictionary have one too (TIME-9), unlike [`Dict::has_keys`].
    pub(crate) fn keys_valid(&self, now: Time) -> bool {
        each!(self, table => table.keys(now).valid())
    }

    /// What lies in a slot that holds a key. `None` where that has had no value
    /// since the key came, or lost it in an earlier cycle.
    fn place(&self, at: u32) -> Option<&Stamped<V>> {
        match &self.store {
            Store::Own(dict) => dict.table.slots[at].entry.place(),
            Store::Members(_, slab, result) => Some(slab.read(at).output(*result)),
        }
    }

    /// The entry in a slot, if there is such a slot and it has a value.
    pub(crate) fn value(&self, at: u32) -> Option<&V> {
        if each!(self, table => at < table.slots() && table.valid(at)) {
            self.place(at).map(Stamped::inside)
        } else {
            None
        }
    }

    /// What lies at that entry, if it is still there (END-10).
    pub(crate) fn named(&self, entry: EntryId) -> Option<&Stamped<V>> {
        self.place(each!(self, table => table.resolve(entry))?)
    }

    /// The key that `entry` designates, if that entry is still held (END-10).
    pub(crate) fn key_of(&self, entry: EntryId) -> Option<K> {
        let at = each!(self, table => table.resolve(entry))?;
        Some(self.key(at))
    }

    /// The entry that `key` designates now, if the dictionary holds it.
    pub(crate) fn entry_of(&self, key: &K) -> Option<EntryId> {
        let slots = self.slots();
        slots.member(key).map(|slot| slots.entry_id(slot))
    }

    /// The slots that a reader looks at in the cycle at `now`: those touched in
    /// it, or, for one that is new to the dictionary, all.
    fn looked_at(&self, now: Time, all: bool) -> LookedAt<'_, K, V> {
        let touched: &[u32] = each!(self, table => table.touched_at(now));
        LookedAt {
            dict: Some(self),
            all: 0..if all { self.slots().count() } else { 0 },
            touched: if all { [].iter() } else { touched.iter() },
        }
    }

    fn held(&self, at: u32) -> bool {
        each!(self, table => table.held(at))
    }

    /// The leaves that a later walk of this cycle edited in a slot.
    fn edited(&self, at: u32) -> Edited<'_> {
        each!(self, table => table.edited(at))
    }

    fn key(&self, at: u32) -> K {
        each!(self, table => table.key(at)).clone()
    }
}

/// Goes through these slots, each with its dictionary and its marks. Of all slots
/// it gives those that hold a key.
struct LookedAt<'c, K, V> {
    dict: Option<&'c Dict<K, V>>,
    all: std::ops::Range<u32>,
    touched: std::slice::Iter<'c, u32>,
}

impl<'c, K: Key, V: Stored> Iterator for LookedAt<'c, K, V> {
    type Item = (&'c Dict<K, V>, u32, u32);

    fn next(&mut self) -> Option<Self::Item> {
        let dict = self.dict?;
        let marks = |at| each!(dict, table => table.word(at).state);
        if let Some(at) = self.touched.next() {
            return Some((dict, *at, marks(*at)));
        }
        let mut all = self.all.by_ref().map(|at| (dict, at, marks(at)));
        all.find(|(.., state)| state & HELD != 0)
    }
}

impl<K: Key, V: Stored> Divided for Stamped<Dict<K, V>> {
    fn held(&self, at: u32) -> bool {
        self.inside().held(at)
    }

    fn entry(&self, at: u32) -> Option<&(dyn Any + Send + Sync)> {
        self.inside().place(at).map(|place| place as _)
    }

    fn edited(&self, at: u32) -> Edited<'_> {
        self.inside().edited(at)
    }
}

impl<K: Key, V: Stored> Out<'_, Dict<K, V>> {
    /// All edits through one output belong to one evaluation (END-5). It ends
    /// with the [`Evaluation`](crate::views::Evaluation), on every way out of the
    /// body (ERR-5).
    fn edit(&mut self) -> &mut dict::Dict<K, V> {
        if !self.edits() {
            let now = self.now();
            self.inside().own().begin(now);
            self.after =
                Some(const { &After::Finish(|dict: &mut Dict<K, V>| dict.own().finish()) });
        }
        self.inside().own()
    }

    /// Sets the entry of a key: `out[key] = value`.
    pub fn set(&mut self, key: K, value: V) {
        if self.edit().set_endpoint(key, value) {
            self.publish();
        } else {
            self.settle();
        }
    }

    /// Takes a key and its entry out, if it is there: `remove(out, key)`.
    pub fn remove(&mut self, key: K) {
        if self.stored().slots().member(&key).is_some() && self.edit().remove(&key) {
            self.settle();
        }
    }

    /// Takes all keys out, and publishes the empty dictionary: `out = {:}`.
    pub fn clear(&mut self) {
        self.edit().table.remove_all();
        self.settle();
    }

    /// ERR-8. Copy the first result of a part as one replacement. Later
    /// turns visit only the slots edited in this walk. Vacant members
    /// still have keys, including when the last valid member lost its value.
    ///
    /// `ticked` tells a publication from a change of keys alone.
    pub(crate) fn retain_dict(
        &mut self,
        input: In<'_, Dict<K, V>>,
        ticked: bool,
        replace: bool,
    ) -> News
    where
        V: Clone,
    {
        self.retain_by(input, ticked, replace, |to, key, (_, value)| {
            to.set(key, value.clone());
        })
    }

    /// The same, where `write` copies the entry of one key.
    fn retain_by(
        &mut self,
        input: In<'_, Dict<K, V>>,
        ticked: bool,
        replace: bool,
        write: impl Fn(&mut dict::Dict<K, V>, K, (u32, &V)),
    ) -> News {
        let Some(source) = input.delta_source() else {
            return self.lose_dict();
        };
        // CTRL-13. Opening an empty edit would stamp the keys even when
        // neither side holds a key and the selected map has no value.
        if !input.valid() && !source.has_keys() && !self.stored().has_keys() {
            self.lose_value();
            return self.lost_or_keyed();
        }
        let now = self.now();
        source.copy_entries(self.edit(), now, replace, write);
        // ERR-8.5, CTRL-13. Entry into the new part publishes even
        // when both dictionaries are empty and the delta is empty. So does
        // a source that ticks without a change, as a selection in it can.
        if (replace || ticked) && input.valid() {
            self.publish();
            News::Value
        } else if input.valid() {
            self.settle()
        } else {
            // MAP-10. A `map` with no valid member has keys and no value. With no key
            // either it is not the empty dictionary: it never published one, or lost it.
            self.lose_value();
            self.lost_or_keyed()
        }
    }

    /// Takes the value and the keys away (END-4). A `map` over it hears of keys that had
    /// no value too (MAP-10).
    pub(crate) fn lose_dict(&mut self) -> News {
        self.invalidate();
        self.lost_or_keyed()
    }

    /// What the readers find of a dictionary with no value.
    fn lost_or_keyed(&mut self) -> News {
        self.keyed = each!(self.stored(), table => table.so_far()).1;
        if self.changed() {
            News::Value
        } else if self.keyed {
            News::Keys
        } else {
            News::None
        }
    }

    /// Stamps the dictionary with what this evaluation did so far, and gives
    /// what its readers find (MAP-10, END-5).
    pub(crate) fn settle(&mut self) -> News {
        let was = self.was_valid();
        let (valid, (ticks, keyed), null) =
            each!(self.inside(), table => (table.has_value(), table.so_far(), table.null));
        // TYPE-9. An empty dictionary in place of a null is a change, and has no entry.
        let ticks = ticks || self.null_changed(null);
        if valid && (ticks || !was) {
            self.publish();
            News::Value
        } else if !valid && was {
            self.lose_value();
            News::Value
        } else {
            self.take_back();
            // MAP-10. A host that splits it hears of these from the plan.
            self.keyed = keyed;
            if keyed { News::Keys } else { News::None }
        }
    }
}

/// None of these promises an order of the keys.
impl<'c, K: Key, V: Stored> In<'c, Dict<K, V>> {
    /// The keys whose entry was published in this cycle, with the entry
    /// (TIME-7). For a graph that started in it, all that are valid.
    pub fn updated(self) -> impl Iterator<Item = (K, In<'c, V>)> {
        self.looked_at().filter_map(move |(dict, at, state)| {
            // CTRL-13, TIME-7. A loss on a later walk can stamp an entry
            // even though the field came and went within this cycle.
            if state & HELD == 0 || (!self.first_seen() && !super::change(state).entry) {
                return None;
            }
            let entry = self.part(dict.place(at)?);
            entry.modified().then(|| (dict.key(at), entry))
        })
    }

    /// The keys whose entry had a value before this cycle and has none now:
    /// the key left, or only the value (MAP-10).
    pub fn removed(self) -> impl Iterator<Item = K> {
        let first = self.first_seen();
        self.looked_at().filter_map(move |(dict, at, state)| {
            let lost = !first && state & (WAS_VALID | VALID) == WAS_VALID;
            lost.then(|| dict.key(at))
        })
    }

    /// END-4. A whole loss hides the delta on every walk of the cycle.
    /// A map can lose its last value while retaining keys (MAP-10), so
    /// readers and reductions still need its entry losses.
    pub(crate) fn delta_source(self) -> Option<&'c Dict<K, V>> {
        let dict = self.place()?.inside();
        // A capture copies mapped entries into owned slots. A whole
        // invalidation retires all keys, a mapped loss leaves some held.
        (self.valid() || matches!(dict.store, Store::Members(..)) || dict.has_keys())
            .then_some(dict)
    }

    /// The slots to look at. Without a dictionary there is none.
    fn looked_at(self) -> LookedAt<'c, K, V> {
        let (now, all) = (self.now(), self.first_seen());
        self.delta_source().map_or(
            LookedAt {
                dict: None,
                all: 0..0,
                touched: [].iter(),
            },
            |dict| dict.looked_at(now, all),
        )
    }

    /// The entry of a key, or `None` where the dictionary has not the key. An
    /// entry may be there and not be valid.
    pub fn get(self, key: K) -> Option<In<'c, V>> {
        let dict = self.place()?.inside();
        let at = each!(dict, table => table.find(&key))?;
        let entry = dict.place(at);
        Some(entry.map_or_else(In::absent, |entry| self.part(entry)))
    }

    /// The keys, also those whose entry has no value.
    pub fn keys(self) -> impl Iterator<Item = K> {
        let dict = self.place().map(Stamped::inside);
        dict.into_iter().flat_map(|dict| {
            let held = (0..dict.slots().count()).filter(|at| dict.held(*at));
            held.map(|at| dict.key(at))
        })
    }
}

impl<V: Stored> Out<'_, Dict<i64, V>> {
    /// Publish the positions of a tuple or list for indexed readers (FN-16).
    /// One evaluation preserves the identities of positions that remain,
    /// and ends the designations of a dropped tail (END-5, END-10).
    pub fn positions(&mut self, values: impl IntoIterator<Item = V>) {
        self.clear();
        for (position, value) in (0_i64..).zip(values) {
            self.set(position, value);
        }
    }
}

impl<'c, K: Key, V: Stored> In<'c, Dict<K, V>> {
    /// Read a child in a node (IDX-6). Both a missing key and a key with
    /// no value give an invalid view. Use `get` to distinguish membership.
    pub fn child(self, key: K) -> In<'c, V> {
        self.get(key).unwrap_or_else(In::absent)
    }
}
