//! The window's queue. Blocks are small rings. Only the two ends can
//! be partially full. Reuse both the blocks and their links so growing
//! the queue never copies a directory or moves earlier values.

use std::collections::{LinkedList, VecDeque};

const BLOCK: usize = 64;
type Blocks<T> = LinkedList<VecDeque<T>>;

// Moving the link itself avoids freeing a node and allocating another.
// Splitting after the first link only visits that link.
fn transfer<T>(from: &mut Blocks<T>, to: &mut Blocks<T>) {
    let rest = from.split_off(1);
    to.append(from);
    *from = rest;
}

#[derive(Clone)]
pub(super) struct Ring<T> {
    capacity: usize,
    active: Blocks<T>,
    free: Blocks<T>,
    // This cycle's departures occupy whole blocks followed by a prefix
    // of the first active block. Readers borrow them in place.
    retired: Blocks<T>,
    prefix: usize,
    len: usize,
}

impl<T> Ring<T> {
    pub(super) fn new(limit: usize) -> Self {
        Self {
            // A small window fits in one ring with room for a departure.
            capacity: limit.saturating_add(1).min(BLOCK),
            active: LinkedList::new(),
            free: LinkedList::new(),
            retired: LinkedList::new(),
            prefix: 0,
            len: 0,
        }
    }

    pub(super) fn len(&self) -> usize {
        self.len
    }

    pub(super) fn first(&self) -> Option<&T> {
        self.active.front()?.get(self.prefix)
    }

    pub(super) fn last(&self) -> Option<&T> {
        if self.len == 0 {
            None
        } else {
            self.active.back()?.back()
        }
    }

    pub(super) fn last_mut(&mut self) -> Option<&mut T> {
        if self.len == 0 {
            None
        } else {
            self.active.back_mut()?.back_mut()
        }
    }

    pub(super) fn held(&self) -> impl Iterator<Item = &T> {
        self.active.iter().flatten().skip(self.prefix)
    }

    pub(super) fn left(&self) -> impl Iterator<Item = &T> {
        self.retired
            .iter()
            .flatten()
            .chain(self.active.iter().flatten().take(self.prefix))
    }

    pub(super) fn push(&mut self, value: T) {
        // With n held, the next arrival can coexist with all n (even
        // departures) and up to BLOCK - 1 vacant slots at the front.
        // A single deque wraps into its own vacant slots until n == BLOCK.
        let n = self.len + 1;
        let needed = if n < BLOCK { 1 } else { n.div_ceil(BLOCK) + 1 };
        if self.active.len() + self.retired.len() + self.free.len() < needed {
            self.free.push_back(VecDeque::with_capacity(self.capacity));
        }
        if self.active.back().is_none_or(|block| block.len() == BLOCK) {
            transfer(&mut self.free, &mut self.active);
        }
        self.active.back_mut().unwrap().push_back(value);
        self.len = n;
    }

    pub(super) fn remove_first(&mut self) {
        self.len -= 1;
        self.prefix += 1;
        let front = self.active.front().unwrap();
        // Keep a short last block in place for a simultaneous arrival.
        if self.prefix == front.len() && (self.active.len() > 1 || self.prefix == BLOCK) {
            transfer(&mut self.active, &mut self.retired);
            self.prefix = 0;
        }
    }

    pub(super) fn recycle(&mut self) {
        for block in &mut self.retired {
            block.clear();
        }
        self.free.append(&mut self.retired);
        if self.prefix != 0 {
            self.active.front_mut().unwrap().drain(..self.prefix);
            self.prefix = 0;
        }
    }
}

/// END-9. A burst adds at most one fixed block at each arrival. Check
/// the sizes as well as the allocation counts in tests/window.rs.
#[test]
fn bounded_blocks_stay_with_the_window() {
    use super::Window;

    let mut small = Window::by_count(1, 1);
    small.advance(1, Some(1_i64));
    assert_eq!(small.ring.active.front().unwrap().capacity(), 2);

    let mut w = Window::by_time(1024, 0);
    let mut count = 0;
    for t in 1..=1025 {
        w.advance(t, Some(t));
        let blocks = w.ring.active.iter().chain(&w.ring.free);
        assert!(blocks.clone().all(|b| b.capacity() == BLOCK));
        let current = blocks.count();
        assert!((count..=count + 1).contains(&current));
        count = current;
    }
    w.advance(3000, None);
    w.advance(3001, None);
    assert!(w.is_empty());
    assert_eq!(w.ring.free.len() + w.ring.active.len(), count);
}
