//! Linear hashing for the engine's table. Each new slot pays for a bucket
//! and a link. Split buckets in order, one link at a time, so even a single
//! chain of colliding hashes cannot force a large move.

use super::{Blocks, Word};

pub(super) const NONE: u32 = u32::MAX;
const SMALL: u32 = 16;
const STEPS: usize = 4;

struct Cell {
    head: u32,
    next: u32,
}

pub(super) struct Index {
    cells: Blocks<Cell>,
    buckets: u32,
    // The unexamined tail of the chain currently being split.
    pending: u32,
    #[cfg(test)]
    pub(super) moves: usize,
}

impl Default for Index {
    fn default() -> Self {
        Self {
            cells: Blocks::default(),
            buckets: 0,
            pending: NONE,
            #[cfg(test)]
            moves: 0,
        }
    }
}

impl Index {
    /// Before the next slot is filled. Promote the small scan just once.
    pub(super) fn extend(&mut self, words: &Blocks<Word>) {
        let at = words.len();
        if at < SMALL {
            return;
        }
        if at == SMALL {
            self.buckets = SMALL;
            for _ in 0..SMALL {
                self.cells.push(Cell {
                    head: NONE,
                    next: NONE,
                });
            }
            for slot in 0..SMALL {
                if words[slot].occupied() {
                    self.link(slot, words[slot].hash);
                }
            }
        }
        self.cells.push(Cell {
            head: NONE,
            next: NONE,
        });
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

    fn link(&mut self, at: u32, hash: u32) {
        let bucket = self.bucket(hash);
        self.cells[at].next = self.cells[bucket].head;
        self.cells[bucket].head = at;
        #[cfg(test)]
        {
            self.moves += 1;
        }
    }

    pub(super) fn insert(&mut self, at: u32, hash: u32) {
        if self.buckets != 0 {
            self.link(at, hash);
        }
    }

    /// Each step opens one bucket or moves one link. Inserts already
    /// go to their new bucket, even when the split is unfinished.
    pub(super) fn advance(&mut self, words: &Blocks<Word>) {
        for _ in 0..STEPS {
            if self.pending != NONE {
                let at = self.pending;
                self.pending = self.cells[at].next;
                self.link(at, words[at].hash);
            } else if self.buckets < self.cells.len() {
                let split = self.buckets ^ (1 << self.buckets.ilog2());
                self.pending = std::mem::replace(&mut self.cells[split].head, NONE);
                self.buckets += 1;
            } else {
                break;
            }
        }
    }

    pub(super) fn find(
        &self,
        words: &Blocks<Word>,
        hash: u32,
        matches: impl Fn(u32) -> bool,
    ) -> Option<u32> {
        if self.buckets == 0 {
            return (0..words.len())
                .find(|&at| words[at].occupied() && words[at].hash == hash && matches(at));
        }
        for mut at in [self.cells[self.bucket(hash)].head, self.pending] {
            while at != NONE {
                if words[at].hash == hash && matches(at) {
                    return Some(at);
                }
                at = self.cells[at].next;
            }
        }
        None
    }

    pub(super) fn remove(&mut self, at: u32, hash: u32) {
        if self.buckets == 0 {
            return;
        }
        let bucket = self.bucket(hash);
        for pending in [false, true] {
            let mut current = if pending {
                self.pending
            } else {
                self.cells[bucket].head
            };
            let mut previous = NONE;
            while current != NONE {
                let next = self.cells[current].next;
                if current == at {
                    if previous != NONE {
                        self.cells[previous].next = next;
                    } else if pending {
                        self.pending = next;
                    } else {
                        self.cells[bucket].head = next;
                    }
                    return;
                }
                previous = current;
                current = next;
            }
        }
        unreachable!("an occupied slot is in the index")
    }

    #[cfg(test)]
    pub(super) fn capacity(&self) -> usize {
        self.cells.capacity()
    }

    #[cfg(test)]
    pub(super) fn forget_tail(&mut self) {
        self.pending = NONE;
    }

    #[cfg(test)]
    pub(super) fn growing(&self) -> bool {
        self.buckets < self.cells.len() || self.pending != NONE
    }
}
