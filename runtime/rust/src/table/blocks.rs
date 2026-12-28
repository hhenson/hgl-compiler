//! Slot storage for the engine's table. After 64, each new block is
//! as long as everything before it. Only the directory can move.

use std::ops::{Index, IndexMut};

use crate::stored::registered;

#[derive(Clone)]
pub(super) struct Blocks<T> {
    first: Vec<T>,
    rest: Vec<Vec<T>>,
    len: u32,
}

registered! {
    [T: 'static + Send + Sync] Blocks<T> { Self { first, rest, len } }
}

impl<T> Default for Blocks<T> {
    fn default() -> Self {
        Self {
            first: Vec::new(),
            rest: Vec::new(),
            len: 0,
        }
    }
}

impl<T> Blocks<T> {
    #[inline]
    pub(super) fn len(&self) -> u32 {
        self.len
    }

    pub(super) fn push(&mut self, item: T) {
        let at = self.len;
        if at < 64 {
            self.first.push(item);
        } else {
            let block = place(at).0;
            if block == self.rest.len() {
                // Reserve the address range. Only the slot being added is written.
                self.rest.push(Vec::with_capacity(at as usize));
            }
            self.rest[block].push(item);
        }
        self.len += 1;
    }

    /// Drops the items and keeps the space.
    pub(super) fn clear(&mut self) {
        self.first.clear();
        self.rest.iter_mut().for_each(Vec::clear);
        self.len = 0;
    }

    #[cfg(test)]
    pub(super) fn capacity(&self) -> usize {
        self.first.capacity()
            + self.rest.capacity()
            + self.rest.iter().map(Vec::capacity).sum::<usize>()
    }
}

/// Directory entry zero starts at 64, entry one at 128, and so on.
#[inline]
fn place(at: u32) -> (usize, usize) {
    let bit = at.ilog2();
    ((bit - 6) as usize, (at - (1 << bit)) as usize)
}

impl<T> Index<u32> for Blocks<T> {
    type Output = T;

    #[inline]
    fn index(&self, at: u32) -> &T {
        if at < 64 {
            &self.first[at as usize]
        } else {
            let (block, offset) = place(at);
            &self.rest[block][offset]
        }
    }
}

impl<T> IndexMut<u32> for Blocks<T> {
    #[inline]
    fn index_mut(&mut self, at: u32) -> &mut T {
        if at < 64 {
            &mut self.first[at as usize]
        } else {
            let (block, offset) = place(at);
            &mut self.rest[block][offset]
        }
    }
}
