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
#[derive(Default)]
#[repr(align(64))]
struct HeapBucket(Bucket);

const _: () = assert!(size_of::<HeapBucket>() == 64);

// A bucket costs 64 bytes per eight members, plus one u32 link per slot.
// Low bits select the bucket. High bits distinguish its occupants.
struct Bucket {
    tags: [u8; INLINE],
    slots: [u32; INLINE],
    overflow: u32,
}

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
    fn insert(&mut self, at: u32, hash: u32, links: &mut Blocks<u32>) {
        record(Field::Index, self);
        if let Some(i) = self.slots.iter().position(|&slot| slot == NONE) {
            self.slots[i] = at;
            self.tags[i] = tag(hash);
        } else {
            links[at] = self.overflow;
            self.overflow = at;
        }
    }

    fn pop(&mut self, links: &Blocks<u32>) -> Option<u32> {
        record(Field::Index, self);
        if self.overflow != NONE {
            let at = self.overflow;
            record(Field::Index, &links[at]);
            self.overflow = links[at];
            return Some(at);
        }
        let at = self.slots.iter_mut().rev().find(|at| **at != NONE)?;
        Some(std::mem::replace(at, NONE))
    }

    fn remove(&mut self, at: u32, links: &mut Blocks<u32>) -> bool {
        if let Some(i) = self.slots.iter().position(|&slot| slot == at) {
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

    fn find(&self, hash: u32, links: &Blocks<u32>, matches: &impl Fn(u32) -> bool) -> Option<u32> {
        record(Field::Index, self);
        // One bit per candidate. Compare tags together so that a
        // miss doesn't branch on every occupant in a random bucket.
        let mut hits = 0_u16;
        for (i, &byte) in self.tags.iter().enumerate() {
            hits |= u16::from(byte == tag(hash)) << i;
        }
        while hits != 0 {
            let i = hits.trailing_zeros() as usize;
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

#[derive(Default)]
pub(super) struct Index {
    heads: Blocks<HeapBucket>,
    links: Blocks<u32>,
    buckets: u32,
    // The unexamined tail of the bucket currently being split.
    pending: Option<Bucket>,
    #[cfg(test)]
    pub(super) moves: usize,
}

registered! {
    [] Bucket { Self { tags, slots, overflow } }
}
#[cfg(not(test))]
registered! {
    [] Index { Self { heads, links, buckets, pending } }
}
#[cfg(test)]
registered! {
    [] Index { Self { heads, links, buckets, pending, moves } }
}

impl Index {
    /// Forgets the members and keeps the space.
    pub(super) fn clear(&mut self) {
        self.heads.clear();
        self.links.clear();
        self.buckets = 0;
        self.pending = None;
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
    fn bucket(&self, hash: u32) -> u32 {
        let base = 1 << self.buckets.ilog2();
        let low = hash & (base - 1);
        if low < self.buckets - base {
            low | (hash & base)
        } else {
            low
        }
    }

    pub(super) fn insert(&mut self, at: u32, hash: u32) {
        if self.buckets != 0 {
            let bucket = self.bucket(hash);
            self.heads[bucket].0.insert(at, hash, &mut self.links);
            #[cfg(test)]
            {
                self.moves += 1;
            }
        }
    }

    /// Each step opens one bucket or moves one member. Inserts already
    /// go to their new bucket, even when the split is unfinished.
    pub(super) fn advance<K, E>(&mut self, slots: &Blocks<Slot<K, E>>) {
        for _ in 0..STEPS {
            if let Some(pending) = &mut self.pending {
                if let Some(at) = pending.pop(&self.links) {
                    record(Field::Word, &slots[at].word);
                    self.insert(at, slots[at].word.hash);
                } else {
                    self.pending = None;
                }
            } else if self.buckets < self.heads.len() {
                let split = self.buckets ^ (1 << self.buckets.ilog2());
                let source = &mut self.heads[split].0;
                record(Field::Index, source);
                self.pending = Some(std::mem::take(source));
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
        matches: impl Fn(u32) -> bool,
    ) -> Option<u32> {
        let candidate = |at: u32| {
            record(Field::Word, &slots[at].word);
            slots[at].word.hash == hash && matches(at)
        };
        if self.buckets == 0 {
            return (0..slots.len()).find(|&at| slots[at].word.occupied() && candidate(at));
        }
        self.heads[self.bucket(hash)]
            .0
            .find(hash, &self.links, &candidate)
            .or_else(|| self.pending.as_ref()?.find(hash, &self.links, &candidate))
    }

    pub(super) fn remove(&mut self, at: u32, hash: u32) {
        if self.buckets == 0 {
            return;
        }
        let bucket = self.bucket(hash);
        if !self.heads[bucket].0.remove(at, &mut self.links) {
            assert!(
                self.pending
                    .as_mut()
                    .is_some_and(|pending| pending.remove(at, &mut self.links)),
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
        self.pending = None;
    }

    #[cfg(test)]
    pub(super) fn growing(&self) -> bool {
        self.buckets < self.heads.len() || self.pending.is_some()
    }
}
