//! The keys and deltas of a set or dictionary in the Rust engine.
//! Dictionary slots include the stamped value. Between `begin` and
//! `finish` the caller reports writes, including loss of a value
//! without loss of its key (MAP-10). Readers see the net cycle delta.
//!
//! The public constructor requires a Stored key. The implementation itself
//! needs only ordinary Rust values, so the laws can also exercise String
//! before the engine stores text in frames.
//!
//! A host of members keeps a slot of its own beside each slot here. It may
//! reserve one for a key that is no member yet (`keep`), and readers that do
//! not know the payload see the keys through [`Slots`](slots::Slots).

mod blocks;
pub mod dict;
pub(crate) mod endpoint;
mod index;
#[doc(hidden)]
pub mod reads;
pub mod set;
pub(crate) mod slots;
#[cfg(test)]
mod tests;

use std::hash::{BuildHasher, BuildHasherDefault, Hash};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::numbers::{ByNumber, NumberHasher};
use crate::stored::registered;
use crate::views::{Edited, News, Stamp};
use crate::{NEVER, Stored, Time};
use blocks::Blocks;
use index::{Index, NONE};
use reads::{Field, record};

const HELD: u32 = 1;
const VALID: u32 = 2;
const WAS_HELD: u32 = 4;
const WAS_VALID: u32 = 8;
const WRITTEN: u32 = 16;
// Only a valid entry needs WRITTEN. For an absent key the same bit
// distinguishes a removal from a write barrier alone (END-10, END-11).
const REMOVED: u32 = WRITTEN;
const TOUCHED: u32 = 32;
const INVALIDATED: u32 = 64;
const RETIRED: u32 = 128;
// A retired slot never holds a key. In one that does, the same bit says that
// only keys changed in the entry, which is a dictionary itself (MAP-10).
const KEYED: u32 = RETIRED;
// A host needs the slot, whether its key is a member or not. It stays in the
// index and is not freed.
const KEPT: u32 = 256;
const GENERATION: u32 = 512;
const MARKS: u32 = GENERATION - 1;

/// One word beside each key. The high 23 bits of state are the generation.
/// Free and vacated slots use the hash field as a link in their respective lists.
#[derive(Clone, Copy)]
struct Word {
    state: u32,
    hash: u32,
}

const _: () = assert!(size_of::<Word>() == 8);

impl Word {
    #[inline]
    fn occupied(self) -> bool {
        self.state & (HELD | TOUCHED | KEPT) != 0
    }

    #[inline]
    fn generation(self) -> u32 {
        self.state / GENERATION
    }

    /// END-10. No designation of the slot so far names what it has next. The last
    /// generation may finish its tenure, never wrap.
    #[inline]
    fn end(&mut self) {
        if self.generation() < last_generation() {
            self.state += GENERATION;
        } else {
            self.state |= RETIRED;
        }
    }
}

/// END-10. Moving a table keeps the identity, replacing it never does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct EntryId {
    table: u64,
    pub(crate) slot: u32,
    generation: u32,
}

registered! {
    [] EntryId { Self { table, slot, generation } }
}

/// The last generation of a slot: the next number would be one that it had.
#[inline]
fn last_generation() -> u32 {
    #[cfg(test)]
    return crate::trial::last_generation().min(u32::MAX / GENERATION);
    #[cfg(not(test))]
    (u32::MAX / GENERATION)
}

/// TIME-7, END-5. One slot can change on either plane, both, or neither.
#[derive(Default, Debug, PartialEq, Eq, Clone, Copy)]
pub struct Net {
    /// Number of keys added or removed.
    pub keys: u32,
    /// Number of entries published or lost.
    pub entries: u32,
}

/// What a reader can see of a slot in the net delta (TIME-7).
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Change {
    /// Membership changed. The slot is held for an addition, absent for a removal.
    pub key: bool,
    /// The entry was published if valid, lost otherwise.
    pub entry: bool,
}

#[inline]
fn change(state: u32) -> Change {
    Change {
        key: (state & HELD != 0) != (state & WAS_HELD != 0),
        entry: if state & VALID != 0 {
            state & WRITTEN != 0
        } else {
            state & WAS_VALID != 0
        },
    }
}

/// MAP-10. Whether only keys changed in the entry of a held slot.
#[inline]
fn keyed(state: u32) -> bool {
    state & (HELD | KEYED) == HELD | KEYED
}

/// What the readers of the entry find.
#[inline]
fn news(state: u32) -> News {
    if change(state).entry {
        News::Value
    } else if keyed(state) {
        News::Keys
    } else {
        News::None
    }
}

#[inline]
fn baseline(state: u32) -> u32 {
    let live = state & (HELD | VALID);
    live | (live << 2)
}

#[inline]
fn adjust(n: &mut u32, old: bool, new: bool) {
    *n = *n - u32::from(old) + u32::from(new);
}

impl Net {
    #[inline]
    fn replace(&mut self, before: u32, after: u32) {
        let (old, new) = (change(before), change(after));
        adjust(&mut self.keys, old.key, new.key);
        adjust(&mut self.entries, old.entry, new.entry);
    }
}

/// Positions in the two touched lists. A cycle position can outlive the
/// walk that found it. NONE fits because each list names a slot at most once.
#[derive(Clone)]
struct Visit {
    cycle: u32,
    walk: u32,
    marks: u32,
    // CTRL-13. Initial stamps of leaves edited on this walk. Of the result of a
    // `map` only which they are: its stamps lie in the members.
    parts: Vec<Option<Stamp>>,
}

impl Default for Visit {
    fn default() -> Self {
        Self {
            cycle: NONE,
            walk: NONE,
            marks: 0,
            parts: Vec::new(),
        }
    }
}

/// Most cycles have only one evaluation. A rewalk also needs the net
/// against the end of the preceding walk (#3233).
#[derive(Clone, Default)]
struct Later {
    visits: ByNumber<u32, Visit>,
    /// Length of the prefix already searched for moved keys.
    indexed: u32,
    touched: Vec<u32>,
    net: Net,
    /// How many entries have a change of their own keys.
    keyed: u32,
}

impl Later {
    #[inline(never)]
    fn edit(&mut self, at: u32, before: u32, clear: u32, set: u32) {
        let visit = self.visits.entry(at).or_default();
        if visit.walk == NONE {
            visit.walk = self.touched.len() as u32;
            self.touched.push(at);
            visit.marks = baseline(before);
        }
        let old = visit.marks;
        visit.marks = (old & !clear) | set;
        self.net.replace(old, visit.marks);
        adjust(&mut self.keyed, keyed(old), keyed(visit.marks));
    }

    fn marks(&self, at: u32) -> u32 {
        self.visits.get(&at).map_or(0, |visit| visit.marks)
    }

    /// END-10, TIME-7. Only a move needs the cycle positions. Cache each
    /// position we pass so all moves together search the list at most once.
    /// A stop without a return needs no index allocation (G2).
    fn relocate(&mut self, cycle: &mut [u32], old: u32, at: u32) {
        let mut visit = self.visits.remove(&old).unwrap_or_default();
        if visit.cycle == NONE {
            loop {
                let nth = self.indexed;
                let slot = &cycle[nth as usize];
                record(Field::Touched, slot);
                self.indexed += 1;
                if *slot == old {
                    visit.cycle = nth;
                    break;
                }
                self.visits.entry(*slot).or_default().cycle = nth;
            }
        }
        let slot = &mut cycle[visit.cycle as usize];
        record(Field::Touched, slot);
        debug_assert_eq!(*slot, old);
        *slot = at;
        if visit.walk != NONE {
            let slot = &mut self.touched[visit.walk as usize];
            record(Field::Touched, slot);
            *slot = at;
            // Only the old slot's tenure ended.
            visit.marks &= !REMOVED;
        }
        self.visits.insert(at, visit);
    }
}

registered! {
    [] Later { Self { visits, indexed, touched, net, keyed } }
}
registered! {
    [] Net { Self { keys, entries } }
}

// Place fields read together on an update in one block. Sets use () for
// the payload, which occupies no space.
#[derive(Clone)]
struct Slot<K, E> {
    word: Word,
    key: K,
    entry: E,
}

/// Keys of one collection. Construct with `Table::<K>::default()`.
pub struct Table<K, E = ()> {
    identity: u64,
    revision: u64,
    slots: Blocks<Slot<K, E>>,
    index: Index,
    free: u32,
    /// How many slots are currently linked on `free`.
    free_count: u32,
    /// Slots whose key has [another](Table::relocate) since this cycle, linked as
    /// the free ones are.
    vacated: u32,
    held: u32,
    valid: u32,
    open: Time,
    keys_at: Time,
    entries_at: Time,
    touched: Vec<u32>,
    net: Net,
    keyed: u32,
    later: Later,
    again: bool,
    wrote: bool,
    invalidated: bool,
    /// Whether this evaluation invalidated an entry, so that a write asks for it.
    barred: bool,
    /// TYPE-9. Whether the nullable that this is holds a null. It has no valid entry then
    /// (a nullable list grown with empty slots alone can still hold those empty positions).
    null: bool,
    /// TYPE-9, TYPE-16e. Whether the nullable held a null before this cycle's first walk,
    /// so leaving null reports list sizes relative to no published positions.
    was_null: bool,
}

registered! {
    [K: 'static + Send + Sync, E: 'static + Send + Sync] Table<K, E> {
        Self {
            identity, revision, slots, index, free, free_count, vacated, held, valid, open,
            keys_at, entries_at, touched, net, keyed, later, again, wrote, invalidated, barred,
            null, was_null,
        }
    }
}

impl<K: Stored + Eq + Hash + Default> Default for Table<K> {
    fn default() -> Self {
        Self::empty()
    }
}

/// The most slots a table can hold: all numbers below [`LEFT`](crate::outer::LEFT), or
/// fewer where a test sets a smaller limit.
#[inline]
fn max_slots() -> u32 {
    #[cfg(test)]
    return crate::trial::max_slots().min(crate::outer::LEFT);
    #[cfg(not(test))]
    crate::outer::LEFT
}

// Slot numbers and the 23-bit generation are separate (END-10).
#[inline]
fn check_slot(at: u32) {
    assert!(
        at < max_slots() && crate::outer::is_slot(at),
        "table slot limit exceeded"
    );
}

fn hash<K: Hash>(key: &K) -> u32 {
    BuildHasherDefault::<NumberHasher>::default().hash_one(key) as u32
}

/// END-4, END-5. A negative time records loss once. A quiet evaluation
/// leaves the old publication or loss alone, even on a rewalk.
#[inline]
fn settle(stamp: &mut Time, now: Time, valid: bool, changed: bool) {
    if valid && (changed || *stamp <= NEVER) {
        *stamp = now;
    } else if !valid && *stamp > NEVER {
        *stamp = -now;
    }
}

#[inline]
fn published(stamp: Time, now: Time) -> bool {
    now > NEVER && stamp == now
}

/// An identity that no table of this process has had. Uniqueness alone matters,
/// so no ordering between tables is needed.
fn next_identity() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1));
    id.expect("table identity exhausted")
}

impl<K: Eq + Hash + Default, E: Default> Table<K, E> {
    fn empty() -> Self {
        Self {
            identity: next_identity(),
            revision: 0,
            slots: Blocks::default(),
            index: Index::default(),
            free: NONE,
            free_count: 0,
            vacated: NONE,
            held: 0,
            valid: 0,
            open: NEVER,
            keys_at: NEVER,
            entries_at: NEVER,
            touched: Vec::new(),
            net: Net::default(),
            keyed: 0,
            later: Later::default(),
            again: false,
            wrote: false,
            invalidated: false,
            barred: false,
            null: false,
            was_null: false,
        }
    }

    // CTRL-13. A snapshot must answer membership and delta queries
    // exactly as the original did, including removals and later walks.
    // It has its own identity so designations cannot cross tables.
    fn snapshot(&self) -> Self
    where
        K: Clone,
        E: Clone,
    {
        Self {
            identity: next_identity(),
            revision: self.revision,
            slots: self.slots.clone(),
            index: self.index.clone(),
            free: self.free,
            free_count: self.free_count,
            vacated: self.vacated,
            held: self.held,
            valid: self.valid,
            open: self.open,
            keys_at: self.keys_at,
            entries_at: self.entries_at,
            touched: self.touched.clone(),
            net: self.net,
            keyed: self.keyed,
            later: self.later.clone(),
            again: self.again,
            wrote: self.wrote,
            invalidated: self.invalidated,
            barred: self.barred,
            null: self.null,
            was_null: self.was_null,
        }
    }

    /// TIME-7. Start once when the writer runs. Clear only changed slots,
    /// and keep the cycle marks across evaluations at the same time.
    pub fn begin(&mut self, now: Time) {
        self.begin_with(now, |_, _| {});
    }

    fn begin_with(&mut self, now: Time, release: impl FnMut(&mut E, bool)) {
        assert!(now > NEVER && now >= self.open);
        self.revision = self
            .revision
            .checked_add(1)
            .expect("table revision exhausted");
        self.again = self.open == now;
        if !self.again {
            self.drain(release);
            self.open = now;
            self.was_null = self.null;
        } else {
            for at in &self.later.touched {
                record(Field::Touched, at);
                let visit = self.later.visits.get_mut(at).unwrap();
                visit.walk = NONE;
                visit.marks = 0;
                visit.parts.clear();
            }
            self.later.touched.clear();
        }
        (self.later.net, self.later.keyed) = (Net::default(), 0);
        self.wrote = false;
        self.invalidated = false;
        self.barred = false;
    }

    fn drain(&mut self, mut release: impl FnMut(&mut E, bool)) {
        self.later.touched.clear();
        self.later.indexed = 0;
        for slot in &self.touched {
            record(Field::Touched, slot);
            let at = *slot;
            if !self.later.visits.is_empty() {
                self.later.visits.remove(&at);
            }
            let slot = &mut self.slots[at];
            let word = &mut slot.word;
            record(Field::Word, word);
            if word.state & VALID == 0 {
                release(&mut slot.entry, word.state & HELD != 0);
            }
            if word.state & HELD != 0 {
                word.state = (word.state & (!MARKS | KEPT)) | baseline(word.state);
            } else if word.state & KEPT != 0 {
                word.state &= !MARKS | KEPT | RETIRED;
            } else if word.occupied() {
                self.index.remove(at, word.hash);
                slot.key = K::default();
                word.state &= !MARKS | RETIRED;
                if word.state & RETIRED == 0 {
                    word.hash = self.free;
                    self.free = at;
                    self.free_count += 1;
                }
            }
        }
        self.touched.clear();
        let mut at = std::mem::replace(&mut self.vacated, NONE);
        while at != NONE {
            let slot = &mut self.slots[at];
            release(&mut slot.entry, false);
            slot.key = K::default();
            let next = slot.word.hash;
            if slot.word.state & RETIRED == 0 {
                slot.word.hash = self.free;
                self.free = at;
                self.free_count += 1;
            }
            at = next;
        }
        (self.net, self.keyed) = (Net::default(), 0);
    }

    /// END-10. Only a removal that survives this evaluation ends a target.
    /// Returns this evaluation's net counts, including on a rewalk.
    pub fn finish(&mut self) -> Net {
        self.finish_with(|_, _| {})
    }

    // Give the entry owner its stamp work on the same pass as END-10.
    fn finish_with(&mut self, mut publish: impl FnMut(&mut E, bool)) -> Net {
        let (touched, net) = if self.again {
            (&self.later.touched, self.later.net)
        } else {
            (&self.touched, self.net)
        };
        for slot in touched {
            record(Field::Touched, slot);
            let at = *slot;
            let slot = &mut self.slots[at];
            let word = &mut slot.word;
            record(Field::Word, word);
            let state = if self.again {
                self.later.visits[&at].marks
            } else {
                word.state
            };
            if change(state).entry {
                publish(&mut slot.entry, state & VALID != 0);
            }
            word.state &= !INVALIDATED;
            // Use this walk's marks. A previous walk may have already
            // ended the target whose key is still indexed for the delta.
            if state & (HELD | REMOVED) == REMOVED {
                word.end();
            }
        }
        if self.wrote {
            let live = !self.invalidated;
            settle(&mut self.keys_at, self.open, live, net.keys != 0);
            // MAP-10, TIME-9. A published empty dictionary is valid.
            let valid = self.entries_valid();
            settle(&mut self.entries_at, self.open, valid, net.entries != 0);
        }
        net
    }

    fn entries_valid(&self) -> bool {
        if self.wrote {
            self.has_value()
        } else {
            self.entries_at > NEVER
        }
    }

    fn mark(&mut self, at: u32, clear: u32, set: u32) {
        self.index.advance(&self.slots);
        self.edit(at, clear, set);
    }

    /// Changes the marks of a slot, and gives what the owner of the entries has
    /// there, so that a write finds the slot once.
    fn edit(&mut self, at: u32, clear: u32, set: u32) -> &mut E {
        self.wrote = true;
        let slot = &mut self.slots[at];
        record(Field::Word, &slot.word);
        let before = slot.word.state;
        let after = (before & !clear) | set | TOUCHED;
        slot.word.state = after;
        if before & TOUCHED == 0 {
            self.touched.push(at);
        }
        adjust(&mut self.held, before & HELD != 0, after & HELD != 0);
        adjust(&mut self.valid, before & VALID != 0, after & VALID != 0);
        self.net.replace(before, after);
        adjust(&mut self.keyed, keyed(before), keyed(after));
        if self.again {
            self.later.edit(at, before, clear, set);
        }
        &mut slot.entry
    }

    fn locate(&self, key: &K, hash: u32) -> Option<u32> {
        self.index.find(&self.slots, hash, |slot| {
            record(Field::Key, &slot.key);
            slot.key == *key
        })
    }

    /// The current slot, including one whose entry has no value (MAP-10).
    pub fn find(&self, key: &K) -> Option<u32> {
        self.locate(key, hash(key)).filter(|&at| self.held(at))
    }

    /// TIME-7. A removed key is still indexed until the cycle drains.
    /// At a later time with no writer yet, the held bit is the baseline.
    fn held_before(&self, key: &K, now: Time) -> bool {
        let mark = if self.open == now { WAS_HELD } else { HELD };
        self.locate(key, hash(key))
            .is_some_and(|at| self.word(at).state & mark != 0)
    }

    fn allocate(&mut self, key: K, hash: u32) -> u32 {
        let at = if self.free != NONE {
            let at = self.free;
            let slot = &mut self.slots[at];
            self.free = std::mem::replace(&mut slot.word.hash, hash);
            self.free_count -= 1;
            slot.key = key;
            at
        } else {
            let at = self.slots.len();
            check_slot(at);
            self.index.extend(&self.slots);
            self.slots.push(Slot {
                word: Word { state: 0, hash },
                key,
                entry: E::default(),
            });
            at
        };
        self.index.insert(at, hash);
        at
    }

    /// Add or restore a member. A new member has no value until `written`.
    pub fn enter(&mut self, key: K) -> Result<u32, &'static str> {
        self.check_write()?;
        let (at, _) = self.slot(key, false);
        self.mark(at, 0, HELD);
        Ok(at)
    }

    // Only a returning dictionary entry needs the old payload. A removal
    // in this very walk has not ended the target yet (END-10).
    fn slot(&mut self, key: K, preserve: bool) -> (u32, Option<u32>) {
        let hash = hash(&key);
        let Some(at) = self.locate(&key, hash) else {
            return (self.allocate(key, hash), None);
        };
        let state = self.word(at).state;
        let ended = preserve
            && self.again
            && state & (HELD | REMOVED) == REMOVED
            && self.latest_of(at, state) & REMOVED == 0;
        // TYPE-25.4,5: keys that are equal can hold other values. One held
        // before this cycle stays the key where it comes back. Any other that
        // left has gone, and the key that comes now is held.
        let kept = state & (HELD | WAS_HELD) != 0;
        if ended || state & (HELD | RETIRED) == RETIRED {
            let key = if kept {
                std::mem::replace(&mut self.slots[at].key, key)
            } else {
                key
            };
            (self.relocate(at, key), Some(at))
        } else {
            if !kept {
                self.slots[at].key = key;
            }
            (at, None)
        }
    }

    /// Gives the key of a slot that holds none another slot. What lies in the old
    /// one stays until the cycle is over, as nothing is freed inside a cycle, and
    /// no key takes that one before. The cycle's changes and those of the walk
    /// name the key once, in its new slot (TIME-7, END-5).
    fn relocate(&mut self, old: u32, key: K) -> u32 {
        debug_assert!(!self.held(old));
        let word = &mut self.slots[old].word;
        let hash = word.hash;
        let was = word.state & (WAS_HELD | WAS_VALID | TOUCHED | INVALIDATED);
        self.index.remove(old, hash);
        word.state &= !MARKS | RETIRED;
        let at = self.allocate(key, hash);
        self.slots[at].word.state |= was;
        if was & TOUCHED != 0 {
            self.later.relocate(&mut self.touched, old, at);
        }
        self.vacate(old);
        at
    }

    /// Notes a slot that the drain gives back.
    fn vacate(&mut self, at: u32) {
        self.slots[at].word.hash = std::mem::replace(&mut self.vacated, at);
    }

    /// Whether the slot has had its last key (END-10).
    pub(crate) fn retired(&self, at: u32) -> bool {
        self.word(at).state & (HELD | RETIRED) == RETIRED
    }

    /// Reserves a slot for a key that need not be a member, until the host
    /// [releases](Self::release) it.
    pub(crate) fn reserve(&mut self, key: K) -> u32 {
        let hash = hash(&key);
        let at = self.locate(&key, hash);
        self.keep(at, hash, || key)
    }

    /// What a host that hears of a key does: gives the slot that this has. Where a
    /// dictionary has the key (`held`), it [reserves](Self::reserve) that, or one
    /// where the key has none. It asks the index once.
    pub(crate) fn follow(&mut self, key: &K, held: bool) -> Option<u32>
    where
        K: Clone,
    {
        let hash = hash(key);
        let at = self.locate(key, hash);
        if held {
            Some(self.keep(at, hash, || key.clone()))
        } else {
            at
        }
    }

    fn keep(&mut self, at: Option<u32>, hash: u32, key: impl FnOnce() -> K) -> u32 {
        let at = at.unwrap_or_else(|| {
            // As in `mark`: a host can reserve many before it marks one.
            self.index.advance(&self.slots);
            self.allocate(key(), hash)
        });
        // Also one that is in the index already. The host may have released it
        // earlier in this cycle, and then only the drain takes it out.
        self.slots[at].word.state |= KEPT;
        at
    }

    /// Another slot for a key that comes back while something of the member that
    /// it had, or the last generation, is still in this one (END-10). A host asks
    /// for it before it starts the new member (#3022). The old slot is no longer
    /// kept.
    pub(crate) fn renew(&mut self, old: u32) -> u32
    where
        K: Clone,
    {
        // The key left in this same evaluation, whose end finds the new slot.
        if self.latest_state(old) & (HELD | REMOVED) == REMOVED {
            self.slots[old].word.end();
        }
        let at = self.relocate(old, self.key(old).clone());
        self.slots[at].word.state |= KEPT;
        at
    }

    /// The host needs the slot no more. If its key is no member then, the next
    /// cycle frees it.
    pub(crate) fn release(&mut self, at: u32) {
        if self.word(at).state & KEPT == 0 {
            return;
        }
        self.slots[at].word.state &= !KEPT;
        // This is no write of the collection.
        let wrote = self.wrote;
        self.mark(at, 0, 0);
        self.wrote = wrote;
    }

    /// Makes the key of a reserved slot a member (MAP-10).
    pub(crate) fn join(&mut self, at: u32) {
        self.mark(at, 0, HELD);
    }

    /// What happened to the entry of a member, which now is valid or not. The
    /// entry itself lies in the member's frame.
    pub(crate) fn note(&mut self, at: u32, news: News, valid: bool) {
        match (news, valid) {
            (News::None, _) => {}
            (News::Keys, _) => self.mark(at, 0, KEYED),
            (News::Value, true) => self.mark(at, 0, VALID | WRITTEN),
            (News::Value, false) => self.mark(at, VALID | WRITTEN, 0),
        }
    }

    /// CTRL-13. Which leaves of that entry the walk edited, once it is [noted](Self::note).
    /// In the first walk of a cycle the stamps say so.
    pub(crate) fn note_parts(&mut self, at: u32, edited: impl Iterator<Item = bool>) {
        if self.again
            && let Some(visit) = self.later.visits.get_mut(&at)
        {
            visit.parts.clear();
            let edited = edited.map(|edited| edited.then(Stamp::default));
            visit.parts.extend(edited);
        }
    }

    /// The leaves that a later walk of this cycle edited in a slot.
    pub(crate) fn edited(&self, at: u32) -> Edited<'_> {
        let visit = self.again.then(|| self.later.visits.get(&at)).flatten();
        let parts = visit.map(|visit| visit.parts.as_slice());
        parts.filter(|parts| !parts.is_empty())
    }

    /// CTRL-2. A returning map can touch every slot in one turn.
    pub(crate) fn reserve_for_flip(&mut self) {
        // It takes an additional count. Each slot occurs at most once.
        let slots = self.slots.len() as usize;
        self.touched.reserve(slots - self.touched.len());
    }

    /// CTRL-2, END-10. After a branch has stopped its map only allocated space
    /// survives. Even the same key in the same slot has a new identity.
    pub(crate) fn reset(&mut self) {
        use std::mem::take;

        let mut empty = Self::empty();
        self.slots.clear();
        self.index.clear();
        self.touched.clear();
        self.later.visits.clear();
        self.later.touched.clear();
        empty.slots = take(&mut self.slots);
        empty.index = take(&mut self.index);
        empty.touched = take(&mut self.touched);
        empty.later.visits = take(&mut self.later.visits);
        empty.later.touched = take(&mut self.later.touched);
        *self = empty;
    }

    /// The marks of the latest evaluation alone.
    fn latest_state(&self, at: u32) -> u32 {
        self.latest_of(at, self.word(at).state)
    }

    /// The same, where the marks of the slot are known.
    #[inline]
    fn latest_of(&self, at: u32, state: u32) -> u32 {
        if self.again {
            self.later.marks(at)
        } else {
            state
        }
    }

    /// Whether the latest evaluation made the key of the slot a member.
    pub(crate) fn entered(&self, at: u32) -> bool {
        self.latest_state(at) & (HELD | WAS_HELD) == HELD
    }

    /// How many members or entries the slot has had before this one.
    pub(crate) fn generation(&self, at: u32) -> u32 {
        self.word(at).generation()
    }

    /// How many slots there are, held or not.
    pub(crate) fn slots(&self) -> u32 {
        self.slots.len()
    }

    /// A host publishes also where no key came: an empty collection is a value
    /// (TIME-9).
    pub(crate) fn publish(&mut self) {
        self.wrote = true;
    }

    /// What this evaluation has changed so far: of the entries, and of keys
    /// alone, here or in an entry (MAP-10).
    fn so_far(&self) -> (bool, bool) {
        let (net, keyed) = if self.again {
            (self.later.net, self.later.keyed)
        } else {
            (self.net, self.keyed)
        };
        (net.entries != 0, net.keys != 0 || keyed != 0)
    }

    /// TIME-9, MAP-10. Whether the edits so far leave a value: a held null, a valid entry,
    /// or no key at all.
    fn has_value(&self) -> bool {
        !self.invalidated && (self.null || self.valid != 0 || self.held == 0)
    }

    /// How many slots this table can hold at most, bounded by the reserved slot marks and
    /// the block allocator's address space.
    pub(crate) fn slot_limit(&self) -> u32 {
        let bytes = isize::MAX as usize / size_of::<Slot<K, E>>();
        max_slots().min(u32::try_from(bytes).unwrap_or(u32::MAX))
    }

    /// How many more slots [`allocate`](Self::allocate) can hand out before hitting the slot
    /// limit.
    pub(crate) fn available_slots(&self) -> u32 {
        self.slot_limit()
            .saturating_sub(self.slots.len())
            .saturating_add(self.free_count)
    }

    /// When a key last came or went, here or in an entry. Only two answers
    /// matter to a reader: never, and in this cycle.
    pub(crate) fn keys_changed_at(&self) -> Time {
        if self.net.keys != 0 || self.keyed != 0 {
            self.open
        } else if self.keys_at == self.open {
            // The first publication of an empty set changed no key.
            -self.open
        } else {
            self.keys_at
        }
    }

    /// Remove a held key. The key stays readable for the cycle delta (END-5).
    pub fn leave(&mut self, at: u32) {
        assert!(self.held(at));
        self.mark(at, HELD | VALID | KEYED, REMOVED);
    }

    /// Report a publication by slot. TIME-7 forbids restoring a value after
    /// explicit invalidation in this evaluation.
    pub fn written(&mut self, at: u32) -> Result<(), &'static str> {
        self.check_write()?;
        self.check_entry(at)?;
        assert!(self.held(at));
        self.mark(at, 0, VALID | WRITTEN);
        Ok(())
    }

    /// MAP-10. The entry lost its value but the member remains.
    pub fn lost(&mut self, at: u32) {
        assert!(self.held(at));
        self.mark(at, VALID | WRITTEN, 0);
    }

    /// END-4. An explicit invalidation also bars a later write.
    pub fn invalidate(&mut self, at: u32) {
        assert!(self.held(at));
        self.mark(at, VALID | WRITTEN, INVALIDATED);
    }

    fn check_entry(&self, at: u32) -> Result<(), &'static str> {
        if self.word(at).state & INVALIDATED != 0 {
            Err("value.write_after_invalidate")
        } else {
            Ok(())
        }
    }

    fn check_write(&self) -> Result<(), &'static str> {
        if self.invalidated {
            Err("value.write_after_invalidate")
        } else {
            Ok(())
        }
    }

    /// TIME-7. Checks a whole write that gives each of `keys` a value, before any of
    /// it is applied. Without an invalidated entry it looks no key up.
    fn admit<'k>(&self, keys: impl Iterator<Item = &'k K>) -> Result<(), &'static str>
    where
        K: 'k,
    {
        self.check_write()?;
        if self.barred {
            for key in keys {
                if let Some(at) = self.locate(key, hash(key)) {
                    self.check_entry(at)?;
                }
            }
        }
        Ok(())
    }

    /// TYPE-16h, END-3. Even a delta with no effective edits gives the
    /// set a value, so check and record it before touching any slot.
    fn write_keys(&mut self) -> Result<(), &'static str> {
        self.check_write()?;
        self.wrote = true;
        Ok(())
    }

    fn remove_all(&mut self) {
        self.index.advance(&self.slots);
        for at in 0..self.slots.len() {
            if self.held(at) {
                self.edit(at, HELD | VALID | KEYED, REMOVED);
            }
        }
        self.wrote = true;
    }

    /// Start a whole write (TIME-7). Follow with `enter` for each key
    /// and `written` for each entry. Omitted keys remain removed.
    pub fn clear(&mut self) -> Result<(), &'static str> {
        self.check_write()?;
        self.remove_all();
        Ok(())
    }

    /// END-4. Invalidate the collection and all its entries.
    pub fn invalidate_all(&mut self) {
        self.remove_all();
        self.invalidated = true;
        self.null = false;
    }

    /// The key at a held slot or one removed in this cycle.
    pub fn key(&self, at: u32) -> &K {
        record(Field::Key, &self.slots[at].key);
        &self.slots[at].key
    }

    fn word(&self, at: u32) -> Word {
        record(Field::Word, &self.slots[at].word);
        self.slots[at].word
    }

    /// Whether the slot is a current member.
    pub fn held(&self, at: u32) -> bool {
        self.word(at).state & HELD != 0
    }

    /// Whether the slot currently has a value.
    pub fn valid(&self, at: u32) -> bool {
        self.word(at).state & VALID != 0
    }

    /// Current members, in no promised order.
    pub fn members(&self) -> impl Iterator<Item = u32> + '_ {
        (0..self.slots.len()).filter(|&at| self.held(at))
    }

    /// END-10. A designation of a held entry.
    pub fn id(&self, slot: u32) -> EntryId {
        assert!(self.held(slot));
        EntryId {
            table: self.identity,
            slot,
            generation: self.word(slot).generation(),
        }
    }

    /// END-10. Resolve a designation only while its original key remains.
    pub fn resolve(&self, id: EntryId) -> Option<u32> {
        if id.table != self.identity {
            return None;
        }
        let word = self.word(id.slot);
        (word.state & HELD != 0 && word.generation() == id.generation).then_some(id.slot)
    }

    /// Table and evaluation identity for a reader avoiding repeated delivery.
    pub fn revision(&self) -> (u64, u64) {
        (self.identity, self.revision)
    }

    /// Signed publication times of the set and dictionary respectively.
    pub fn stamps(&self) -> (Time, Time) {
        (self.keys_at, self.entries_at)
    }

    /// TIME-7. The cycle's net counts, even after a second evaluation.
    pub fn net(&self, now: Time) -> Net {
        if self.open == now {
            self.net
        } else {
            Net::default()
        }
    }

    /// TIME-7. Visit just the cycle's changes. Readers of an invalidated
    /// collection see the loss through its stamp and read no delta (END-4).
    pub fn changes(&self, now: Time) -> impl Iterator<Item = (u32, Change)> + '_ {
        self.touched_states(now).filter_map(|(at, state)| {
            let delta = change(state);
            (delta.key || delta.entry).then_some((at, delta))
        })
    }

    /// The slots that the cycle at `now` touched: none if there was none.
    fn touched_at(&self, now: Time) -> &[u32] {
        if self.open == now { &self.touched } else { &[] }
    }

    // Delta readers need both the marks and the final validity.
    fn touched_states(&self, now: Time) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.touched_at(now).iter().map(|slot| {
            record(Field::Touched, slot);
            (*slot, self.word(*slot).state)
        })
    }

    // END-3, END-4, MAP-10. Each view supplies its plane's publication
    // stamp and decides which changes to include. Some(empty) is a tick.
    fn cycle_slots(
        &self,
        now: Time,
        stamp: Time,
        include: impl Fn(Change) -> bool,
    ) -> Option<impl Iterator<Item = (u32, u32)>> {
        published(stamp, now).then(|| {
            self.touched_states(now)
                .filter(move |&(_, state)| include(change(state)))
        })
    }

    // Apply the same publication gate to the most recent walk alone.
    fn latest_slots(
        &self,
        now: Time,
        stamp: Time,
        include: impl Fn(Change) -> bool,
    ) -> impl Iterator<Item = u32> {
        let slots = if published(stamp, now) {
            self.latest(now)
        } else {
            &[]
        };
        slots
            .iter()
            .copied()
            .filter(move |&at| include(self.latest_change(at, now)))
    }

    /// Slots touched by the latest evaluation alone (#3233).
    pub fn latest(&self, now: Time) -> &[u32] {
        if self.open != now {
            &[]
        } else if self.again {
            &self.later.touched
        } else {
            &self.touched
        }
    }

    /// TIME-7. What this walk alone changed at a slot, for a reader that
    /// has already seen the earlier walks of the same cycle.
    pub fn latest_change(&self, at: u32, now: Time) -> Change {
        let state = if self.open != now {
            0
        } else if self.again {
            self.later.marks(at)
        } else {
            self.slots[at].word.state
        };
        change(state)
    }
}

impl<E: Default> Table<i64, E> {
    /// Whether entering every position in `start..end` fits within the table's slot limit
    /// without panicking.
    pub(crate) fn can_grow_positions(&self, start: i64, end: i64) -> bool {
        if end <= start {
            return true;
        }
        let limit = self.slot_limit();
        if end > i64::from(limit) {
            return false;
        }
        let needed = (end - start) as u64;
        let available = u64::from(self.available_slots());
        if needed <= available {
            return true;
        }
        if needed > available + self.touched.len() as u64 {
            return false;
        }
        let reusable = self
            .touched
            .iter()
            .filter(|&&at| {
                !self.held(at) && !self.retired(at) && (start..end).contains(self.key(at))
            })
            .count() as u64;
        needed <= available + reusable
    }
}
