//! Linear hashing for the engine's table. The common lookup reads one
//! bucket and one slot. Short tags reject collisions in the bucket before
//! fetching a slot. A chain handles overflow, including identical hashes.
//! Each split still moves at most one member per step.

use super::{Blocks, Field, Slot, record};
use crate::stored::registered;

pub(super) const NONE: u32 = u32::MAX;
const SMALL: u32 = 16;
const STEPS: usize = 4;
const PER_BUCKET: u32 = 8;
const INLINE: usize = 12;

// Align only the heap buckets. The pending bucket lives in the collection
// header, which must fit the frame's alignment (engine-core A7).
#[derive(Clone, Default)]
#[repr(align(64))]
struct HeapBucket(Bucket);

const _: () = assert!(size_of::<HeapBucket>() == 64);

// A bucket costs 64 bytes per eight members, plus one u32 link per slot.
// Low bits select the bucket. High bits distinguish its occupants.
#[derive(Clone)]
struct Bucket {
    tags: [u8; INLINE],
    slots: [u32; INLINE],
    overflow: u32,
}

#[inline]
fn tag(hash: u32) -> u8 {
    (hash >> 24) as u8
}

impl Default for Bucket {
    fn default() -> Self {
        Self {
            tags: [0; INLINE],
            slots: [NONE; INLINE],
            overflow: NONE,
        }
    }
}

impl Bucket {
    /// Where the slot stands inline. It compares all of them, as where a loop
    /// would stop is different in each bucket, and a wrong guess costs more.
    #[inline]
    fn place_of(&self, at: u32) -> Option<usize> {
        let mut places = 0_u32;
        for (i, slot) in self.slots.iter().enumerate() {
            places |= u32::from(*slot == at) << i;
        }
        (places != 0).then(|| places.trailing_zeros() as usize)
    }

    #[inline]
    fn insert(&mut self, at: u32, tag: u8, links: &mut Blocks<u32>) {
        record(Field::Index, self);
        if let Some(i) = self.place_of(NONE) {
            self.slots[i] = at;
            self.tags[i] = tag;
        } else {
            links[at] = self.overflow;
            self.overflow = at;
        }
    }

    #[inline]
    fn remove(&mut self, at: u32, links: &mut Blocks<u32>) -> bool {
        if let Some(i) = self.place_of(at) {
            self.slots[i] = NONE;
            return true;
        }
        let mut current = self.overflow;
        let mut previous = NONE;
        while current != NONE {
            let next = links[current];
            if current == at {
                if previous == NONE {
                    self.overflow = next;
                } else {
                    links[previous] = next;
                }
                return true;
            }
            previous = current;
            current = next;
        }
        false
    }

    #[inline]
    fn find(&self, hash: u32, links: &Blocks<u32>, matches: &impl Fn(u32) -> bool) -> Option<u32> {
        record(Field::Index, self);
        // The high bit of each byte that may be a candidate. Compare tags
        // together so that a miss doesn't branch on every occupant in a random
        // bucket. A borrow can also mark the byte after a hit, and the key
        // tells that apart.
        const LOW: u128 = u128::from_ne_bytes([1; 16]) >> (8 * (16 - INLINE));
        // Two reads of memory and no copy, which a wide read would wait for.
        let [a, b, c, d, e, f, g, h, i, j, k, l] = self.tags;
        let first = u64::from_le_bytes([a, b, c, d, e, f, g, h]);
        let tags = u128::from(first) | u128::from(u32::from_le_bytes([i, j, k, l])) << 64;
        let differ = tags ^ (LOW * u128::from(tag(hash)));
        let mut hits = differ.wrapping_sub(LOW) & !differ & (LOW << 7);
        while hits != 0 {
            let i = hits.trailing_zeros() as usize / 8;
            let at = self.slots[i];
            if at != NONE && matches(at) {
                return Some(at);
            }
            hits &= hits - 1; // Clear the lowest set bit.
        }
        let mut at = self.overflow;
        while at != NONE {
            if matches(at) {
                return Some(at);
            }
            record(Field::Index, &links[at]);
            at = links[at];
        }
        None
    }
}

#[derive(Clone, Default)]
pub(super) struct Index {
    heads: Blocks<HeapBucket>,
    links: Blocks<u32>,
    buckets: u32,
    // The unexamined tail of the bucket that is split, while one is. The slots
    // of its members lie far apart, so their hashes are read together as the
    // split begins: one bit for each inline member that goes to the new bucket.
    // Then a step waits for no slot.
    pending: Bucket,
    upper: u16,
    splitting: bool,
    #[cfg(test)]
    pub(super) moves: usize,
}

registered! {
    [] Bucket { Self { tags, slots, overflow } }
}
#[cfg(not(test))]
registered! {
    [] Index { Self { heads, links, buckets, pending, upper, splitting } }
}
#[cfg(test)]
registered! {
    [] Index { Self { heads, links, buckets, pending, upper, splitting, moves } }
}

impl Index {
    /// Forgets the members and keeps the space.
    pub(super) fn clear(&mut self) {
        self.heads.clear();
        self.links.clear();
        self.buckets = 0;
        self.pending = Bucket::default();
        self.splitting = false;
    }

    /// Before the next slot is filled. Promote the small scan just once.
    pub(super) fn extend<K, E>(&mut self, slots: &Blocks<Slot<K, E>>) {
        let at = slots.len();
        if at < SMALL {
            return;
        }
        if at == SMALL {
            self.buckets = SMALL / PER_BUCKET;
            for _ in 0..self.buckets {
                self.heads.push(HeapBucket::default());
            }
            for slot in 0..SMALL {
                self.links.push(NONE);
                if slots[slot].word.occupied() {
                    self.insert(slot, slots[slot].word.hash);
                }
            }
        }
        if at.is_multiple_of(PER_BUCKET) {
            self.heads.push(HeapBucket::default());
        }
        self.links.push(NONE);
    }

    /// Where the bucket hasn't split yet, ignore the newest bit.
    #[inline]
    fn bucket(&self, hash: u32) -> u32 {
        let base = 1 << self.buckets.ilog2();
        let low = hash & (base - 1);
        if low < self.buckets - base {
            low | (hash & base)
        } else {
            low
        }
    }

    #[inline]
    pub(super) fn insert(&mut self, at: u32, hash: u32) {
        if self.buckets != 0 {
            self.put(self.bucket(hash), at, tag(hash));
        }
    }

    #[inline]
    fn put(&mut self, bucket: u32, at: u32, tag: u8) {
        self.heads[bucket].0.insert(at, tag, &mut self.links);
        #[cfg(test)]
        {
            self.moves += 1;
        }
    }

    /// Takes one member of the bucket that is split: its slot, its tag and
    /// whether it goes to the new bucket. One of the chain has only a link here,
    /// so its slot is read.
    #[inline]
    fn pop<K, E>(&mut self, slots: &Blocks<Slot<K, E>>, bit: u32) -> Option<(u32, u8, bool)> {
        let bucket = &mut self.pending;
        record(Field::Index, bucket);
        if bucket.overflow != NONE {
            let at = bucket.overflow;
            record(Field::Index, &self.links[at]);
            bucket.overflow = self.links[at];
            let word = &slots[at].word;
            record(Field::Word, word);
            return Some((at, tag(word.hash), word.hash & bit != 0));
        }
        let i = bucket.slots.iter().rposition(|at| *at != NONE)?;
        let at = std::mem::replace(&mut bucket.slots[i], NONE);
        Some((at, bucket.tags[i], self.upper >> i & 1 != 0))
    }

    /// Each step opens one bucket or moves one member. Inserts already
    /// go to their new bucket, even when the split is unfinished.
    #[inline]
    pub(super) fn advance<K, E>(&mut self, slots: &Blocks<Slot<K, E>>) {
        for _ in 0..STEPS {
            if self.splitting {
                // The one that the split opened is the last bucket.
                let new = self.buckets - 1;
                let bit = 1 << new.ilog2();
                if let Some((at, tag, upper)) = self.pop(slots, bit) {
                    self.put(if upper { new } else { new ^ bit }, at, tag);
                } else {
                    self.splitting = false;
                }
            } else if self.buckets < self.heads.len() {
                let bit = 1 << self.buckets.ilog2();
                let source = &mut self.heads[self.buckets ^ bit].0;
                record(Field::Index, source);
                self.pending = std::mem::take(source);
                self.splitting = true;
                self.upper = 0;
                for (i, at) in self.pending.slots.iter().enumerate() {
                    if *at != NONE {
                        let word = &slots[*at].word;
                        record(Field::Word, word);
                        self.upper |= u16::from(word.hash & bit != 0) << i;
                    }
                }
                self.buckets += 1;
            } else {
                break;
            }
        }
    }

    pub(super) fn find<K, E>(
        &self,
        slots: &Blocks<Slot<K, E>>,
        hash: u32,
        matches: impl Fn(&Slot<K, E>) -> bool,
    ) -> Option<u32> {
        let candidate = |at: u32| {
            let slot = &slots[at];
            record(Field::Word, &slot.word);
            slot.word.hash == hash && matches(slot)
        };
        if self.buckets == 0 {
            return (0..slots.len()).find(|&at| slots[at].word.occupied() && candidate(at));
        }
        self.heads[self.bucket(hash)]
            .0
            .find(hash, &self.links, &candidate)
            .or_else(|| {
                let pending = self.splitting.then_some(&self.pending)?;
                pending.find(hash, &self.links, &candidate)
            })
    }

    #[inline]
    pub(super) fn remove(&mut self, at: u32, hash: u32) {
        if self.buckets == 0 {
            return;
        }
        let bucket = self.bucket(hash);
        if !self.heads[bucket].0.remove(at, &mut self.links) {
            assert!(
                self.splitting && self.pending.remove(at, &mut self.links),
                "an occupied slot is in the index"
            );
        }
    }

    #[cfg(test)]
    pub(super) fn capacity(&self) -> usize {
        self.heads.capacity() + self.links.capacity()
    }

    #[cfg(test)]
    pub(super) fn forget_tail(&mut self) {
        self.splitting = false;
    }

    #[cfg(test)]
    pub(super) fn growing(&self) -> bool {
        self.buckets < self.heads.len() || self.splitting
    }
}
