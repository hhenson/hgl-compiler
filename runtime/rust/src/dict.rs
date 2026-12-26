//! A dictionary with keys of `i64`: a stand-in until the engine's `Table`
//! replaces it. Nothing here promises how a dictionary lies in memory.
//!
//! Its two parts are used apart. [`Keys`] is the table of the keys, by slot,
//! with marks of what changed in this cycle. It is all that a `map` over the
//! dictionary asks for, whatever the entries are. The entries lie in the
//! dictionary itself, or are the results of a `map`'s members, which are not
//! copied ([`Entries`]).
//!
//! Keys and entries change apart (MAP-10): a key that comes or goes without a
//! value is no tick of the dictionary, but a `map` over it must hear of it.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::memory::{Link, Slab, Stamped, Stored};
use crate::numbers::ByNumber;
use crate::outer::is_slot;
use crate::stored::registered;
use crate::views::{In, NEVER, News, Out, Time};

/// The slot holds a key of the dictionary.
const HELD: u8 = 1;
/// It did before this evaluation.
const WAS_HELD: u8 = 2;
/// The entry has a value.
const VALID: u8 = 4;
/// It had one before this evaluation.
const WAS_VALID: u8 = 8;
/// The entry was published in this evaluation.
const WRITTEN: u8 = 16;
/// Only keys changed in the entry, which is a dictionary itself.
const KEYED: u8 = 32;
/// It is in the list of what this evaluation touched.
const TOUCHED: u8 = 64;
/// The slot ran out of generations on an earlier walk in this cycle.
const RETIRED: u8 = 128;

/// Whether these marks are a change that readers of the entries see.
fn ticks(marks: u8) -> bool {
    marks & (VALID | WRITTEN) == VALID | WRITTEN || marks & (WAS_VALID | VALID) == WAS_VALID
}

/// Whether they are a change of the keys, here or in the entry.
fn keyed(marks: u8) -> bool {
    marks & KEYED != 0 || (marks & HELD != 0) != (marks & WAS_HELD != 0)
}

/// What becomes of a slot whose key the dictionary has no more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fate {
    /// The key keeps it.
    Keep,
    /// Another key may have it.
    Free,
    /// No key may ever have it.
    Retire,
}

/// A slot whose generation is this one is not used again: the next number would
/// be one that it had.
pub(crate) fn last_generation() -> u32 {
    #[cfg(test)]
    return crate::trial::last_generation();
    #[cfg(not(test))]
    u32::MAX
}

/// An identity follows a dictionary when it moves. Time cannot identify it:
/// two replacements can be built in the same evaluation (END-10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DictId(u64);

registered! {
    [] DictId { Self(id) }
}

impl DictId {
    fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        // Only uniqueness matters. No ordering between runs is needed.
        let id = NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1));
        Self(id.expect("a process makes fewer than 2^64 dictionaries"))
    }
}

/// One entry of one dictionary, which no later one is equal to (END-10).
///
/// A dictionary may be an entry itself. Then another one may come to lie where it
/// did, and its slots begin at their first generation again. So the generation
/// tells the entries of one dictionary apart, and `dict` the dictionaries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct EntryId {
    dict: DictId,
    pub(crate) slot: u32,
    generation: u32,
}

registered! {
    [] EntryId { Self { dict, slot, generation } }
}

/// The number of the slot after so many others. The last numbers are none: a host
/// has [marks](is_slot) in their place.
fn next_slot(slots: usize) -> u32 {
    let slot = u32::try_from(slots).ok().filter(|slot| is_slot(*slot));
    slot.expect("a dictionary has fewer than 2^32 - 3 keys")
}

/// The keys of a dictionary, each in a slot that it keeps while it is there.
///
/// The cycle marks are cleared at the next time the writer runs
/// ([`begin`](Self::begin)). A cycle costs what it touches.
pub(crate) struct Keys {
    /// The slot of each key. It is only looked up, never walked.
    index: ByNumber<i64, u32>,
    /// The key of each slot, and its marks. Apart they take 9 bytes, together 16.
    keys: Vec<i64>,
    marks: Vec<u8>,
    /// How many entries a slot had that left: see [`EntryId`].
    generations: Vec<u32>,
    touched: Vec<u32>,
    free: Vec<u32>,
    dict: DictId,
    /// Each evaluation of the writer has its own number, even at one time.
    revision: u64,
    /// The time of the evaluation that the marks are of.
    open: Time,
    /// When a key last came or went before that, here or in an entry.
    at: Time,
    /// How many slots are held, and how many entries are valid.
    held: u32,
    valid: u32,
    /// How many slots have marks that tick, and that are a change of keys.
    ticks: u32,
    keyed: u32,
    /// On a second evaluation at one time, the cycle marks above remain
    /// visible to In. A sparse second set describes just this evaluation.
    again: bool,
    later: Later,
}

registered! {
    [] Keys {
        Self {
            index, keys, marks, generations, touched, free, dict, revision,
            open, at, held, valid, ticks, keyed, again, later,
        }
    }
}

#[derive(Default)]
struct Later {
    marks: ByNumber<u32, u8>,
    touched: Vec<u32>,
    ticks: u32,
    keyed: u32,
}

registered! {
    [] Later { Self { marks, touched, ticks, keyed } }
}

/// The two stores issue numbers independently (END-10).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Identity {
    Keys(DictId),
    Table(u64),
}

registered! {
    [] Identity { Self::Keys(id), Self::Table(id) }
}

/// Which dictionary and which evaluation a host has already read (TYPE-16).
#[derive(Clone, Copy, Default)]
pub(crate) struct Seen {
    dict: Option<Identity>,
    revision: u64,
}

// The store tag shares the space of the old Option discriminant in each reader.
const _: () = assert!(size_of::<Seen>() == size_of::<(Option<DictId>, u64)>());

registered! {
    [] Seen { Self { dict, revision } }
}

/// What a dictionary lends a reader after a writer evaluation (TIME-2, TIME-7).
pub(crate) trait Walk {
    /// The store and evaluation, even if the writer was quiet.
    fn stamp(&self) -> Seen;

    /// Slots touched on this walk alone, including key-only edits (MAP-10).
    fn walk_slots(&self, now: Time) -> &[u32];
}

impl Walk for Keys {
    fn stamp(&self) -> Seen {
        Seen {
            dict: Some(Identity::Keys(self.dict)),
            revision: self.revision,
        }
    }

    fn walk_slots(&self, now: Time) -> &[u32] {
        if self.open != now {
            &[]
        } else if self.again {
            &self.later.touched
        } else {
            &self.touched
        }
    }
}

impl<K: Eq + std::hash::Hash + Default, E: Default> Walk for crate::table::Table<K, E> {
    fn stamp(&self) -> Seen {
        let (id, revision) = self.revision();
        Seen {
            dict: Some(Identity::Table(id)),
            revision,
        }
    }

    fn walk_slots(&self, now: Time) -> &[u32] {
        self.latest(now)
    }
}

impl Seen {
    fn replaced_by(&self, current: Self) -> bool {
        self.dict.is_some() && self.dict != current.dict
    }

    /// Check for replacement without consuming this walk (END-10).
    pub(crate) fn replaced(&self, keys: &impl Walk) -> bool {
        self.replaced_by(keys.stamp())
    }

    /// A slot can change in every walk (TIME-2). Only a repeat of the
    /// same evaluation is quiet.
    pub(crate) fn gather<'a>(&mut self, keys: &'a impl Walk, now: Time) -> (bool, &'a [u32]) {
        let current = keys.stamp();
        let replaced = self.replaced_by(current);
        let fresh = replaced || self.revision != current.revision;
        *self = current;
        let slots = if fresh { keys.walk_slots(now) } else { &[] };
        (replaced, slots)
    }
}

/// The live bits become the previous bits at an evaluation boundary.
fn baseline(marks: u8) -> u8 {
    let live = marks & (HELD | VALID);
    live | live << 1
}

fn count(count: &mut u32, was: bool, is: bool) {
    // Wrapping: the step down is an addition too.
    *count = count.wrapping_add(u32::from(is).wrapping_sub(u32::from(was)));
}

impl Keys {
    /// No key. It allocates nothing.
    fn new() -> Self {
        Keys {
            index: ByNumber::default(),
            keys: Vec::new(),
            marks: Vec::new(),
            generations: Vec::new(),
            touched: Vec::new(),
            free: Vec::new(),
            dict: DictId::next(),
            revision: 0,
            open: NEVER,
            at: NEVER,
            held: 0,
            valid: 0,
            ticks: 0,
            keyed: 0,
            again: false,
            later: Later::default(),
        }
    }

    /// CTRL-2. A returning map can touch every slot in one turn.
    /// Vec::reserve takes an additional count. Each slot occurs at most once.
    pub(crate) fn reserve_for_flip(&mut self) {
        self.touched.reserve(self.keys.len() - self.touched.len());
    }

    /// After a branch has stopped its map, only allocation capacity survives
    /// (CTRL-2). Even the same key in the same slot has a new identity (END-10).
    pub(crate) fn reset(&mut self) {
        use std::mem::take;

        self.index.clear();
        self.keys.clear();
        self.marks.clear();
        self.generations.clear();
        self.touched.clear();
        self.free.clear();
        self.later.marks.clear();
        self.later.touched.clear();
        // Move the empty containers into a fresh table, including its new DictId.
        *self = Self {
            index: take(&mut self.index),
            keys: take(&mut self.keys),
            marks: take(&mut self.marks),
            generations: take(&mut self.generations),
            touched: take(&mut self.touched),
            free: take(&mut self.free),
            later: Later {
                marks: take(&mut self.later.marks),
                touched: take(&mut self.later.touched),
                ..Later::default()
            },
            ..Self::new()
        };
    }

    /// Begin once per writer evaluation. Only a new cycle releases slots
    /// and clears the cycle delta (TIME-7). A later walk starts with the
    /// membership and validity that the previous walk left.
    pub(crate) fn begin(&mut self, now: Time, mut fate: impl FnMut(u32) -> Fate) {
        self.revision = self
            .revision
            .checked_add(1)
            .expect("dictionary revision overflow");
        if self.open == now {
            // END-10: a later evaluation cannot restore a saved designation.
            let previous = if self.again {
                &self.later.touched
            } else {
                &self.touched
            };
            for &at in previous {
                let marks = self.latest(at);
                if marks & (HELD | WAS_HELD) == WAS_HELD {
                    let generation = &mut self.generations[at as usize];
                    if *generation < last_generation() {
                        *generation += 1;
                    } else {
                        self.marks[at as usize] |= RETIRED;
                        let key = &self.keys[at as usize];
                        if fate(at) != Fate::Keep && self.index.get(key) == Some(&at) {
                            self.index.remove(key);
                        }
                    }
                }
            }
            self.again = true;
            self.later.marks.clear();
            self.later.touched.clear();
            (self.later.ticks, self.later.keyed) = (0, 0);
            return;
        }
        self.at = self.at();
        self.open = now;
        (self.ticks, self.keyed) = (0, 0);
        while let Some(at) = self.touched.pop() {
            let last = self.latest(at);
            let left = last & (HELD | WAS_HELD) == WAS_HELD;
            let (key, marks) = (&self.keys[at as usize], &mut self.marks[at as usize]);
            let retired = *marks & RETIRED != 0;
            *marks = baseline(*marks);
            if *marks & HELD != 0 {
                continue;
            }
            let mut fate = fate(at);
            if retired && fate == Fate::Free {
                fate = Fate::Retire;
            }
            // One that left and was set again in one evaluation has never left
            // (END-5), so it is only now that its entry is over.
            if left {
                let generation = &mut self.generations[at as usize];
                if *generation < last_generation() {
                    *generation += 1;
                } else if fate == Fate::Free {
                    fate = Fate::Retire;
                }
            }
            // Its key may have another slot by now: see `renew`.
            if fate != Fate::Keep && self.index.get(key) == Some(&at) {
                self.index.remove(key);
            }
            if fate == Fate::Free {
                self.free.push(at);
            }
        }
        self.again = false;
    }

    /// Marks of the most recent evaluation alone (MAP-10).
    fn latest(&self, at: u32) -> u8 {
        if self.again {
            self.later.marks.get(&at).copied().unwrap_or(0)
        } else {
            self.marks[at as usize]
        }
    }

    /// Changes the marks of a slot and what is counted of them.
    fn mark(&mut self, at: u32, to: impl Fn(u8) -> u8) {
        let marks = &mut self.marks[at as usize];
        let before = *marks;
        if before & TOUCHED == 0 {
            self.touched.push(at);
        }
        let after = to(before) | TOUCHED;
        *marks = after;
        if self.again {
            let later = &mut self.later;
            let marks = later.marks.entry(at).or_insert_with(|| {
                later.touched.push(at);
                baseline(before)
            });
            let old = *marks;
            *marks = to(old);
            count(&mut later.ticks, ticks(old), ticks(*marks));
            count(&mut later.keyed, keyed(old), keyed(*marks));
        }
        count(&mut self.held, before & HELD != 0, after & HELD != 0);
        count(&mut self.valid, before & VALID != 0, after & VALID != 0);
        count(&mut self.ticks, ticks(before), ticks(after));
        count(&mut self.keyed, keyed(before), keyed(after));
    }

    /// The slot of `key`. It takes one where the key has none, which makes it
    /// no key of the dictionary yet.
    pub(crate) fn slot(&mut self, key: i64) -> u32 {
        *self.index.entry(key).or_insert_with(|| {
            if let Some(at) = self.free.pop() {
                self.keys[at as usize] = key;
                self.marks[at as usize] = 0;
                return at;
            }
            let at = next_slot(self.keys.len());
            self.keys.push(key);
            self.marks.push(0);
            self.generations.push(0);
            at
        })
    }

    /// Gives the key of a slot another one. The old one goes free as any other
    /// does, if it was [touched](Self::touch).
    pub(crate) fn renew(&mut self, at: u32) -> u32 {
        let key = self.key(at);
        self.index.remove(&key);
        self.slot(key)
    }

    /// The slot that `key` has, whether it is a key of the dictionary or not.
    pub(crate) fn find(&self, key: i64) -> Option<u32> {
        self.index.get(&key).copied()
    }

    /// Lets the next [`begin`](Self::begin) ask for the fate of a slot.
    pub(crate) fn touch(&mut self, at: u32) {
        self.mark(at, |marks| marks);
    }

    /// Makes the key of a slot one of the dictionary.
    pub(crate) fn enter(&mut self, at: u32) {
        self.mark(at, |marks| marks | HELD);
    }

    /// The same, with an entry that is published.
    fn set(&mut self, at: u32) {
        self.mark(at, |marks| marks | HELD | VALID | WRITTEN);
    }

    /// Takes it out, and its entry with it.
    pub(crate) fn leave(&mut self, at: u32) {
        self.mark(at, |marks| marks & !(HELD | VALID | WRITTEN | KEYED));
    }

    /// Notes what happened to the entry of a slot, which now is valid or not.
    pub(crate) fn note(&mut self, at: u32, news: News, valid: bool) {
        let to = |marks: u8| match (news, valid) {
            (News::None, _) => marks,
            (News::Keys, _) => marks | KEYED,
            (News::Value, true) => marks | VALID | WRITTEN,
            (News::Value, false) => marks & !(VALID | WRITTEN),
        };
        self.mark(at, to);
    }

    pub(crate) fn key(&self, at: u32) -> i64 {
        self.keys[at as usize]
    }

    pub(crate) fn held(&self, at: u32) -> bool {
        self.marks[at as usize] & HELD != 0
    }

    /// Whether this walk started the member of this slot.
    pub(crate) fn entered(&self, at: u32) -> bool {
        self.latest(at) & (HELD | WAS_HELD) == HELD
    }

    /// The entry in a slot that holds a key.
    pub(crate) fn id(&self, at: u32) -> EntryId {
        EntryId {
            dict: self.dict,
            slot: at,
            generation: self.generations[at as usize],
        }
    }

    /// Whether that entry is still there. It may be one of an earlier dictionary,
    /// which had more slots.
    pub(crate) fn holds(&self, entry: EntryId) -> bool {
        entry.dict == self.dict
            && entry.slot < self.slots()
            && self.held(entry.slot)
            && self.id(entry.slot) == entry
    }

    /// The slots that the evaluation at `now` touched: none if there was none.
    pub(crate) fn touched(&self, now: Time) -> &[u32] {
        if self.open == now { &self.touched } else { &[] }
    }

    /// Whether the evaluation at `now` did to a slot what one who selects its key
    /// hears of: the key came or went, or its entry was published or lost.
    pub(crate) fn is_news(&self, at: u32, now: Time) -> bool {
        let marks = self.latest(at);
        self.open == now && (ticks(marks) || keyed(marks))
    }

    /// How many slots there are, held or not.
    pub(crate) fn slots(&self) -> u32 {
        self.keys.len() as u32
    }

    /// When a key last came or went, here or in an entry.
    pub(crate) fn at(&self) -> Time {
        if self.keyed > 0 { self.open } else { self.at }
    }

    /// Whether the entry of a slot has a value.
    pub(crate) fn has_value(&self, at: u32) -> bool {
        self.marks[at as usize] & VALID != 0
    }

    /// What this evaluation did to the entry of a slot that holds a key.
    pub(crate) fn news(&self, at: u32) -> News {
        let marks = self.latest(at);
        if ticks(marks) {
            News::Value
        } else if marks & KEYED != 0 {
            News::Keys
        } else {
            News::None
        }
    }

    /// The slots that a reader looks at in the cycle at `now`: those touched in
    /// it, or, for one that is new to the dictionary, all that hold a key.
    pub(crate) fn looked_at(&self, now: Time, all: bool) -> impl Iterator<Item = u32> {
        let (slots, touched) = if all {
            (0..self.slots(), &[][..])
        } else {
            (0..0, self.touched(now))
        };
        // A slot that is free still names the key that it had.
        let slots = slots.filter(|at| self.held(*at));
        slots.chain(touched.iter().copied())
    }

    /// Whether a dictionary with these keys is valid: with a valid entry, or
    /// with no key (MAP-10, TIME-9).
    fn valid(&self) -> bool {
        self.valid > 0 || self.held == 0
    }
}

/// Where the entries lie, by the slot of their key.
pub(crate) enum Entries<V> {
    /// In the dictionary.
    Own(Vec<Stamped<V>>),
    /// In the frames of a `map`'s members: the output at the link in each.
    Members(Slab, Link<V>),
}

registered! {
    [V: Stored] Entries<V> { Self::Own(entries), Self::Members(slab, result) }
}

/// A dictionary with keys of `i64`, as the output of a node.
///
/// A node writes one with [`Out::set`] and [`Out::remove`]. Where an entry
/// is itself a dictionary, `set` replaces it whole (TYPE-16).
/// [`Wiring::map`](crate::Wiring::map) gives one too.
pub struct Dict<V> {
    pub(crate) keys: Keys,
    pub(crate) entries: Entries<V>,
}

registered! {
    [V: Stored] Dict<V> { Self { keys, entries } }
    fn keys_at(&self) -> Time {
        self.keys.at()
    }
}

impl<V> Dict<V> {
    /// The result of a `map` whose members lie in `slab`.
    pub(crate) fn of_members(slab: Slab, result: Link<V>) -> Self {
        Dict {
            keys: Keys::new(),
            entries: Entries::Members(slab, result),
        }
    }
}

impl<V> Default for Dict<V> {
    /// A dictionary with no key.
    fn default() -> Self {
        Dict {
            keys: Keys::new(),
            entries: Entries::Own(Vec::new()),
        }
    }
}

impl<V: Stored> Dict<V> {
    /// The entry in a slot that holds a key.
    pub(crate) fn entry(&self, slot: u32) -> &Stamped<V> {
        match &self.entries {
            Entries::Own(entries) => &entries[slot as usize],
            Entries::Members(slab, result) => slab.read(slot).output(*result),
        }
    }

    /// What lies at that entry, if it is still there.
    pub(crate) fn named(&self, entry: EntryId) -> Option<&Stamped<V>> {
        self.keys.holds(entry).then(|| self.entry(entry.slot))
    }

    /// The keys, and the entries that a node writes.
    fn own(&mut self) -> (&mut Keys, &mut Vec<Stamped<V>>) {
        match &mut self.entries {
            Entries::Own(entries) => (&mut self.keys, entries),
            Entries::Members(..) => unreachable!("a node does not write the result of a `map`"),
        }
    }
}

impl<V: Stored> Out<'_, Dict<V>> {
    /// All set/remove calls through one output belong to one evaluation (END-5).
    fn begin_dict(&mut self) {
        if !std::mem::replace(&mut self.begun, true) {
            let now = self.now();
            self.inside().keys.begin(now, |_| Fate::Free);
        }
    }

    /// Sets the entry of a key: `out[key] = value`.
    pub fn set(&mut self, key: i64, value: V) {
        let now = self.now();
        self.begin_dict();
        let (keys, entries) = self.inside().own();
        let at = keys.slot(key);
        keys.set(at);
        if let Some(entry) = entries.get_mut(at as usize) {
            Out::new(entry, now).write(value);
        } else {
            let mut entry = Stamped::never(value);
            Out::new(&mut entry, now).publish();
            entries.push(entry);
        }
        self.settle();
    }

    /// Takes a key and its entry out, if it is there: `remove(out, key)`.
    pub fn remove(&mut self, key: i64) {
        let now = self.now();
        self.begin_dict();
        let (keys, entries) = self.inside().own();
        if let Some(at) = keys.find(key).filter(|at| keys.held(*at)) {
            keys.leave(at);
            Out::new(&mut entries[at as usize], now).invalidate();
            self.settle();
        }
    }

    /// Takes all keys out, and publishes the empty dictionary: `out = {:}`.
    pub fn clear(&mut self) {
        self.begin_dict();
        for at in 0..self.inside().keys.slots() {
            let keys = &self.inside().keys;
            if keys.held(at) {
                let key = keys.key(at);
                self.remove(key);
            }
        }
        self.settle();
    }

    /// Stamps the dictionary with what this evaluation did so far, and gives
    /// what its readers find (MAP-10, END-5).
    pub(crate) fn settle(&mut self) -> News {
        let was = self.was_valid();
        let keys = &self.inside().keys;
        let valid = keys.valid();
        let (ticks, keyed) = if keys.again {
            (keys.later.ticks > 0, keys.later.keyed > 0)
        } else {
            (keys.ticks > 0, keys.keyed > 0)
        };
        if valid && (ticks || !was) {
            self.publish();
            News::Value
        } else if !valid && was {
            self.invalidate();
            News::Value
        } else {
            self.take_back();
            if keyed { News::Keys } else { News::None }
        }
    }
}

impl Keys {
    /// The keys of the dictionary, in no promised order.
    fn all(&self) -> impl Iterator<Item = i64> {
        let held = (0..self.slots()).filter(|at| self.held(*at));
        held.map(|at| self.key(at))
    }
}

/// None of these promises an order of the keys.
impl<'c, V: Stored> In<'c, Dict<V>> {
    /// The keys whose entry was published in this cycle, with the entry
    /// (TIME-7). For a graph that started in it, all that are valid.
    pub fn updated(self) -> impl Iterator<Item = (i64, In<'c, V>)> {
        self.looked_at().filter_map(move |(dict, at)| {
            if !dict.keys.held(at) {
                return None;
            }
            let entry = self.part(dict.entry(at));
            let updated = entry.valid() && entry.modified();
            updated.then(|| (dict.keys.key(at), entry))
        })
    }

    /// The keys whose entry had a value before this cycle and has none now:
    /// the key left, or only the value (MAP-10).
    pub fn removed(self) -> impl Iterator<Item = i64> {
        let first = self.first_seen();
        self.looked_at().filter_map(move |(dict, at)| {
            let keys = &dict.keys;
            if first || keys.marks[at as usize] & (WAS_VALID | VALID) != WAS_VALID {
                return None;
            }
            // END-5, MAP-10. On a later walk the key may have a new slot
            // (renew or generation exhaustion). Its value decides the delta.
            let key = keys.key(at);
            let restored = keys.again && keys.find(key).is_some_and(|slot| keys.has_value(slot));
            (!restored).then_some(key)
        })
    }

    /// The slots to look at, with their dictionary.
    fn looked_at(self) -> impl Iterator<Item = (&'c Dict<V>, u32)> {
        let (now, all) = (self.now(), self.first_seen());
        let dict = self.place().map(Stamped::inside);
        dict.into_iter()
            .flat_map(move |dict| dict.keys.looked_at(now, all).map(move |at| (dict, at)))
    }

    /// The entry of a key, or `None` where the dictionary has not the key. An
    /// entry may be there and not be valid.
    pub fn get(self, key: i64) -> Option<In<'c, V>> {
        let dict = self.place()?.inside();
        let at = dict.keys.find(key).filter(|at| dict.keys.held(*at))?;
        Some(self.part(dict.entry(at)))
    }

    /// The keys, also those whose entry has no value.
    pub fn keys(self) -> impl Iterator<Item = i64> {
        let dict = self.place().map(Stamped::inside);
        dict.into_iter().flat_map(|dict| dict.keys.all())
    }
}

#[cfg(test)]
mod tests {
    use super::{Dict, next_slot};
    use crate::memory::Stamped;
    use crate::outer::{ABSENT, GONE, LEFT};
    use crate::views::{In, News, Out, Time};

    /// What one evaluation does.
    type Acts<'a> = &'a dyn Fn(&mut Out<'_, Dict<i64>>);

    /// Runs an evaluation, and gives what its readers find: whether the
    /// dictionary ticked, what is new in it, and what left.
    fn at(
        place: &mut Stamped<Dict<i64>>,
        now: Time,
        acts: Acts<'_>,
    ) -> (News, Vec<(i64, i64)>, Vec<i64>) {
        acts(&mut Out::new(place, now));
        let view = In::new(place, now);
        let mut updated: Vec<_> = view
            .updated()
            .filter_map(|(key, entry)| Some((key, *entry.value()?)))
            .collect();
        let mut removed: Vec<_> = view.removed().collect();
        updated.sort_unstable();
        removed.sort_unstable();
        (view.news(), updated, removed)
    }

    /// TIME-7, END-5: the net change of an evaluation.
    #[test]
    fn an_evaluation_reports_its_net_change() {
        let mut place = Stamped::never(Dict::default());
        let place = &mut place;
        let made = at(place, 1, &|out| {
            out.set(1, 10);
            out.set(2, 20);
            out.set(1, 11);
        });
        assert_eq!(made, (News::Value, vec![(1, 11), (2, 20)], vec![]));
        // Added and removed again: nothing happened.
        let made = at(place, 2, &|out| {
            out.set(3, 30);
            out.remove(3);
            out.remove(4);
        });
        assert_eq!(made, (News::None, vec![], vec![]));
        assert_eq!(In::new(place, 2).last_modified(), Some(1));
        // Removed and restored.
        let made = at(place, 3, &|out| {
            out.remove(1);
            out.set(1, 12);
        });
        assert_eq!(made, (News::Value, vec![(1, 12)], vec![]));
        let made = at(place, 4, &|out| out.remove(1));
        assert_eq!(made, (News::Value, vec![], vec![1]));
        assert!(In::new(place, 4).get(1).is_none());
        // A cycle without an evaluation.
        assert_eq!(at(place, 5, &|_| {}), (News::None, vec![], vec![]));
    }

    /// TIME-9: with no key it is valid, once it was published.
    #[test]
    fn an_empty_dictionary_is_valid() {
        let mut place = Stamped::never(Dict::default());
        let place = &mut place;
        assert!(!In::new(place, 1).valid());
        let made = at(place, 1, &|out| out.clear());
        assert_eq!(made, (News::Value, vec![], vec![]));
        let made = at(place, 2, &|out| out.set(7, 1));
        assert_eq!(made, (News::Value, vec![(7, 1)], vec![]));
        let made = at(place, 3, &|out| out.clear());
        assert_eq!(made, (News::Value, vec![], vec![7]));
        assert!(In::new(place, 3).valid());
        assert_eq!(In::new(place, 3).keys().count(), 0);
        // Its slot is used again.
        at(place, 4, &|out| out.set(8, 1));
        assert_eq!(place.inside().keys.slots(), 1);
    }

    /// CTRL-2: to a graph that starts now, all entries are new.
    #[test]
    fn a_new_reader_finds_all_entries_new() {
        let mut place = Stamped::never(Dict::default());
        at(&mut place, 1, &|out| {
            out.set(1, 10);
            out.set(2, 20);
        });
        at(&mut place, 2, &|out| out.remove(2));
        let view = In::outside(&place, 2, 2);
        let updated: Vec<_> = view.updated().map(|(key, _)| key).collect();
        assert_eq!((updated, view.removed().count()), (vec![1], 0));
        let entry = view.get(1).expect("the key is there");
        assert_eq!((entry.modified(), entry.last_modified()), (true, Some(2)));
    }

    /// END-10, END-5: the generation of a slot goes up when its key has left, and
    /// not when an evaluation removes the key and sets it again.
    #[test]
    fn an_entry_that_left_is_never_met_again() {
        let mut place = Stamped::never(Dict::default());
        let place = &mut place;
        at(place, 1, &|out| out.set(1, 10));
        let entry = place.inside().keys.id(0);
        let saved = |place: &Stamped<Dict<i64>>| place.inside().named(entry).is_some();
        assert!(saved(place));
        at(place, 2, &|out| {
            out.remove(1);
            out.set(1, 11);
        });
        at(place, 3, &|out| out.set(1, 12));
        assert!(saved(place));
        at(place, 4, &|out| out.remove(1));
        assert!(!saved(place));
        // Another key has the slot, and then the same one.
        at(place, 5, &|out| out.set(2, 20));
        assert!(!saved(place));
        at(place, 6, &|out| out.remove(2));
        at(place, 7, &|out| out.set(1, 13));
        assert!(!saved(place));
        let keys = &place.inside().keys;
        assert_eq!((keys.slots(), keys.generations[0]), (1, 2));
    }

    /// END-10: nor is it met in a later dictionary in the same place, which may have
    /// fewer slots.
    #[test]
    fn an_entry_of_an_earlier_dictionary_is_never_met() {
        let mut place = Stamped::never(Dict::default());
        at(&mut place, 1, &|out| {
            out.set(1, 10);
            out.set(2, 20);
        });
        at(&mut place, 2, &|out| out.set(1, 11));
        let saved = [0, 1].map(|slot| place.inside().keys.id(slot));
        assert!(saved.iter().all(|id| place.inside().named(*id).is_some()));
        place = Stamped::never(Dict::default());
        let met = |place: &Stamped<Dict<i64>>| {
            let mut saved = saved.iter();
            saved.any(|id| place.inside().named(*id).is_some())
        };
        assert!(!met(&place));
        // Both were first written at time 1.
        at(&mut place, 1, &|out| out.set(1, 10));
        assert!(!met(&place));
        let now = place.inside().keys.id(0);
        assert_eq!(
            (now.slot, now.generation),
            (saved[0].slot, saved[0].generation)
        );
        assert_ne!(now, saved[0]);
    }

    /// END-10. Force the two independent counters to have issued the same
    /// number. Switching stores must still deliver the new walk.
    #[test]
    fn gather_distinguishes_the_two_identity_spaces() {
        let mut table = crate::table::Table::<i64>::default();
        table.begin(10);
        table.enter(2).unwrap();
        table.finish();
        let mut keys = super::Keys::new();
        keys.dict = super::DictId(table.revision().0);
        keys.begin(10, |_| super::Fate::Free);
        let slot = keys.slot(1);
        keys.enter(slot);

        let mut reader = super::Seen::default();
        let (replaced, first) = reader.gather(&keys, 10);
        assert!(!replaced && std::ptr::eq(first, keys.touched(10)));
        let (replaced, second) = reader.gather(&table, 10);
        assert!(replaced && std::ptr::eq(second, table.latest(10)));
        assert_eq!(reader.gather(&table, 10), (false, &[][..]));
    }

    /// TIME-7, MAP-10. Walks have independent notifications even while
    /// the cycle retains earlier publications and key changes.
    #[test]
    fn a_later_quiet_walk_does_not_repeat_keys() {
        let mut place = Stamped::never(Dict::<i64>::default());
        let mut out = Out::new(&mut place, 10);
        let keys = &mut out.inside().keys;
        keys.begin(10, |_| super::Fate::Free);
        let slot = keys.slot(1);
        keys.enter(slot);
        assert_eq!(out.settle(), News::Keys);
        let mut out = Out::new(&mut place, 10);
        out.inside().keys.begin(10, |_| super::Fate::Free);
        assert_eq!(out.settle(), News::None);
        assert_eq!(In::new(&place, 10).news(), News::Keys);

        at(&mut place, 11, &|out| out.set(1, 10));
        let change = at(&mut place, 11, &|out| out.set(2, 20));
        assert_eq!(change, (News::Value, vec![(1, 10), (2, 20)], vec![]));
    }

    /// END-10. A slot exhausted during a rewalk stays retired when
    /// the next cycle releases the other slots.
    #[test]
    fn a_rewalk_cannot_reuse_an_exhausted_slot() {
        let _generations = crate::trial::allow_generations(1);
        let mut place = Stamped::never(Dict::default());
        for _ in 0..2 {
            at(&mut place, 1, &|out| out.set(1, 10));
            at(&mut place, 1, &|out| out.remove(1));
        }
        at(&mut place, 1, &|out| out.set(1, 11));
        at(&mut place, 2, &|out| out.set(2, 12));
        assert_eq!(place.inside().keys.slots(), 3);
    }

    /// The numbers from [`LEFT`] on are no slots.
    #[test]
    fn a_mark_is_the_number_of_no_slot() {
        assert_eq!(next_slot(0), 0);
        assert_eq!(next_slot(LEFT as usize - 1), LEFT - 1);
        for slots in [LEFT, GONE, ABSENT] {
            let made = std::panic::catch_unwind(|| next_slot(slots as usize));
            assert!(made.is_err(), "{slots}");
        }
    }

    /// A slot that had all its generations goes to no other key.
    #[test]
    fn a_slot_at_its_last_generation_is_not_used_again() {
        let _generations = crate::trial::allow_generations(1);
        let mut place = Stamped::never(Dict::default());
        for time in 0..4 {
            at(&mut place, 2 * time + 1, &|out| out.set(1, 10));
            at(&mut place, 2 * time + 2, &|out| out.remove(1));
        }
        // Two entries each.
        assert_eq!(place.inside().keys.slots(), 2);
    }

    /// A key that comes back may get another slot. The one that it had is free
    /// and still names it.
    #[test]
    fn a_free_slot_is_not_looked_at() {
        let mut place = Stamped::never(Dict::default());
        at(&mut place, 1, &|out| {
            out.set(1, 10);
            out.set(2, 20);
        });
        at(&mut place, 2, &|out| {
            out.remove(1);
            out.remove(2);
        });
        // Both slots are free. Whichever this takes, one of the two keys has its
        // old one beside it when it comes next.
        at(&mut place, 3, &|out| out.set(1, 11));
        at(&mut place, 4, &|out| out.remove(1));
        at(&mut place, 5, &|out| out.set(2, 21));
        let keys = &place.inside().keys;
        let all: Vec<_> = keys.looked_at(5, true).map(|at| keys.key(at)).collect();
        assert_eq!((all, keys.slots()), (vec![2], 2));
    }
}
