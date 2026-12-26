//! The keys and deltas of a set or dictionary in the Rust engine.
//! Dictionary slots include the stamped value. Between `begin` and
//! `finish` the caller reports writes, including loss of a value
//! without loss of its key (MAP-10). Readers see the net cycle delta.
//!
//! The public constructor requires a Stored key. The implementation itself
//! needs only ordinary Rust values, so the laws can also exercise String
//! before the engine stores text in frames.

#![forbid(unsafe_code)]

mod blocks;
pub mod dict;
mod index;
#[doc(hidden)]
pub mod reads;
pub mod set;
#[cfg(test)]
mod tests;

use std::hash::{BuildHasher, BuildHasherDefault, Hash};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::numbers::{ByNumber, NumberHasher};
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
const GENERATION: u32 = 256;
const MARKS: u32 = GENERATION - 1;

/// One word beside each key. The high 24 bits of state are the generation.
/// A free slot uses the hash field as the link to the next free slot.
#[derive(Clone, Copy)]
struct Word {
    state: u32,
    hash: u32,
}

const _: () = assert!(size_of::<Word>() == 8);

impl Word {
    fn occupied(self) -> bool {
        self.state & (HELD | TOUCHED) != 0
    }

    fn generation(self) -> u32 {
        self.state / GENERATION
    }
}

/// END-10. Moving a table keeps the identity, replacing it never does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct EntryId {
    table: u64,
    slot: u32,
    generation: u32,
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

fn baseline(state: u32) -> u32 {
    let live = state & (HELD | VALID);
    live | (live << 2)
}

fn adjust(n: &mut u32, old: bool, new: bool) {
    *n = *n - u32::from(old) + u32::from(new);
}

impl Net {
    fn replace(&mut self, before: u32, after: u32) {
        let (old, new) = (change(before), change(after));
        adjust(&mut self.keys, old.key, new.key);
        adjust(&mut self.entries, old.entry, new.entry);
    }
}

/// Most cycles have only one evaluation. A rewalk also needs the net
/// against the end of the preceding walk (#3233).
#[derive(Default)]
struct Later {
    marks: ByNumber<u32, u32>,
    touched: Vec<u32>,
    net: Net,
}

// Place fields read together on an update in one block. Sets use () for
// the payload, which occupies no space.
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
    held: u32,
    valid: u32,
    open: Time,
    keys_at: Time,
    entries_at: Time,
    touched: Vec<u32>,
    net: Net,
    later: Later,
    again: bool,
    wrote: bool,
    invalidated: bool,
}

impl<K: Stored + Eq + Hash + Default> Default for Table<K> {
    fn default() -> Self {
        Self::empty()
    }
}

// Slot numbers and the 24-bit generation are separate (END-10).
fn check_slot(at: u32) {
    assert!(crate::outer::is_slot(at), "table slot limit exceeded");
}

fn hash<K: Hash>(key: &K) -> u32 {
    BuildHasherDefault::<NumberHasher>::default().hash_one(key) as u32
}

/// END-4, END-5. A negative time records loss once. A quiet evaluation
/// leaves the old publication or loss alone, even on a rewalk.
fn settle(stamp: &mut Time, now: Time, valid: bool, changed: bool) {
    if valid && (changed || *stamp <= NEVER) {
        *stamp = now;
    } else if !valid && *stamp > NEVER {
        *stamp = -now;
    }
}

fn published(stamp: Time, now: Time) -> bool {
    now > NEVER && stamp == now
}

impl<K: Eq + Hash + Default, E: Default> Table<K, E> {
    fn empty() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        // Uniqueness alone matters. No ordering between tables is needed.
        let id = NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1));
        Self {
            identity: id.expect("table identity exhausted"),
            revision: 0,
            slots: Blocks::default(),
            index: Index::default(),
            free: NONE,
            held: 0,
            valid: 0,
            open: NEVER,
            keys_at: NEVER,
            entries_at: NEVER,
            touched: Vec::new(),
            net: Net::default(),
            later: Later::default(),
            again: false,
            wrote: false,
            invalidated: false,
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
        }
        for at in self.later.touched.drain(..) {
            self.later.marks.remove(&at);
        }
        self.later.net = Net::default();
        self.wrote = false;
        self.invalidated = false;
    }

    fn drain(&mut self, mut release: impl FnMut(&mut E, bool)) {
        for slot in &self.touched {
            record(Field::Touched, slot);
            let at = *slot;
            let slot = &mut self.slots[at];
            let word = &mut slot.word;
            record(Field::Word, word);
            if word.state & VALID == 0 {
                release(&mut slot.entry, word.state & HELD != 0);
            }
            if word.state & HELD != 0 {
                word.state = (word.state & !MARKS) | baseline(word.state);
            } else if word.occupied() {
                self.index.remove(at, word.hash);
                slot.key = K::default();
                word.state &= !MARKS | RETIRED;
                if word.state & RETIRED == 0 {
                    word.hash = self.free;
                    self.free = at;
                }
            }
        }
        self.touched.clear();
        self.net = Net::default();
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
                self.later.marks[&at]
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
                // The last generation may finish its tenure, never wrap.
                if let Some(next) = word.state.checked_add(GENERATION) {
                    word.state = next;
                } else {
                    word.state |= RETIRED;
                }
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
            !self.invalidated && (self.valid != 0 || self.held == 0)
        } else {
            self.entries_at > NEVER
        }
    }

    fn mark(&mut self, at: u32, clear: u32, set: u32) {
        self.index.advance(&self.slots);
        self.edit(at, clear, set);
    }

    fn edit(&mut self, at: u32, clear: u32, set: u32) {
        self.wrote = true;
        let before = self.word(at).state;
        if before & TOUCHED == 0 {
            self.touched.push(at);
        }
        let after = (before & !clear) | set | TOUCHED;
        self.slots[at].word.state = after;
        adjust(&mut self.held, before & HELD != 0, after & HELD != 0);
        adjust(&mut self.valid, before & VALID != 0, after & VALID != 0);
        self.net.replace(before, after);
        if self.again {
            let later = &mut self.later;
            let marks = later.marks.entry(at).or_insert_with(|| {
                later.touched.push(at);
                baseline(before)
            });
            let old = *marks;
            *marks = (old & !clear) | set;
            later.net.replace(old, *marks);
        }
    }

    fn locate(&self, key: &K, hash: u32) -> Option<u32> {
        self.index.find(&self.slots, hash, |at| self.key(at) == key)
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
            self.free = self.slots[at].word.hash;
            self.slots[at].word.hash = hash;
            self.slots[at].key = key;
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
        let (at, _) = self.slot(key);
        self.mark(at, 0, HELD);
        Ok(at)
    }

    // Reserve without changing membership. A dictionary can check an
    // invalidation before restoring the key, and carry the stamp across
    // a retired slot. The caller must mark a newly reserved slot.
    fn slot(&mut self, key: K) -> (u32, Option<u32>) {
        let hash = hash(&key);
        match self.locate(&key, hash) {
            None => (self.allocate(key, hash), None),
            Some(at) if self.word(at).state & RETIRED == 0 => (at, None),
            Some(old) => {
                // A rewalk restored an exhausted key. Carry its cycle
                // baseline to the new slot so the delta names it once.
                self.index.remove(old, hash);
                let was = self.slots[old].word.state & (WAS_HELD | WAS_VALID);
                self.slots[old].word.state &= !MARKS | RETIRED;
                self.slots[old].key = K::default();
                let at = self.allocate(key, hash);
                self.slots[at].word.state |= was;
                (at, Some(old))
            }
        }
    }

    /// Remove a held key. The key stays readable for the cycle delta (END-5).
    pub fn leave(&mut self, at: u32) {
        assert!(self.held(at));
        self.mark(at, HELD | VALID, REMOVED);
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
                self.edit(at, HELD | VALID, REMOVED);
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

    // Delta readers need both the marks and the final validity.
    fn touched_states(&self, now: Time) -> impl Iterator<Item = (u32, u32)> + '_ {
        let slots = if self.open == now {
            &self.touched[..]
        } else {
            &[]
        };
        slots.iter().map(|slot| {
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
            self.later.marks.get(&at).copied().unwrap_or(0)
        } else {
            self.slots[at].word.state
        };
        change(state)
    }
}

/// For the table benchmark only. Give Dict the same work without timing
/// the graph loop. The benchmark crate cannot construct an Out.
#[doc(hidden)]
pub fn dict_step(
    place: &mut crate::memory::Stamped<crate::Dict<i64>>,
    now: Time,
    remove: Option<i64>,
    key: i64,
) {
    let mut out = crate::Out::new(place, now);
    if let Some(old) = remove {
        out.remove(old);
    }
    out.set(key, now);
}
