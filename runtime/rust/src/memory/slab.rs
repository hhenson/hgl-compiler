//! The frames of the members of one host: equal frames, in blocks that never move.
//!
//! The first member is made value by value. Its bytes, before any `start`, are
//! the image: a later member copies them and makes only the values that own
//! memory. By [`Stored`](super::Stored) a value without a `drop` owns nothing.

use std::sync::Arc;

use super::{Block, Bytes, FrameMut, Layout, Lower, Start};
use crate::views::Time;

/// Frames of one layout, each in a slot. A slot holds a frame or nothing.
pub(crate) struct Slab {
    layout: Arc<Layout>,
    /// The bytes of the first member as it was made. None of them is a value.
    image: Option<Block>,
    blocks: Vec<Block>,
    /// Whether a slot holds a frame, for each slot of the blocks.
    made: Vec<bool>,
}

impl Slab {
    /// A slab with no slot. It allocates nothing.
    pub(crate) fn new(layout: Arc<Layout>) -> Self {
        Slab {
            layout,
            image: None,
            blocks: Vec::new(),
            made: Vec::new(),
        }
    }

    /// The bytes from one slot to the next.
    pub(crate) fn stride(&self) -> u64 {
        self.layout.size.next_multiple_of(super::BLOCK_ALIGN as u64)
    }

    /// How many blocks there are, and the slots of them all.
    pub(crate) fn extent(&self) -> (u32, u32) {
        (self.blocks.len() as u32, self.made.len() as u32)
    }

    /// How many slots the block of that number has, or would have.
    pub(crate) fn slots_in_block(&self, block: u32) -> u32 {
        self.layout.slots.of(block)
    }

    /// Where a slot begins. Panics if no block has it.
    fn bytes(&self, slot: u32) -> Bytes {
        let slots = self.layout.slots;
        let (block, nth) = slots.place(slot);
        assert!(nth < slots.of(block), "a slot lies in its block");
        let begin = self.blocks[block as usize].bytes;
        // SAFETY: the block was made with a stride for each of its slots.
        Bytes(unsafe { begin.0.add(nth as usize * self.stride() as usize) })
    }

    /// Whether a slot holds a frame.
    pub(crate) fn holds(&self, slot: u32) -> bool {
        self.made.get(slot as usize).is_some_and(|made| *made)
    }

    /// Where the frame of a slot [lies](Lower::place), if a block has the slot.
    pub(crate) fn address(&self, slot: u32) -> Option<usize> {
        ((slot as usize) < self.made.len()).then(|| self.bytes(slot).0.addr().get())
    }

    /// Makes a frame that starts at `now` in a slot, in any order of the slots: see
    /// [`Start::frame`]. If it fails, the slot holds nothing. Panics if it holds a frame already.
    pub(crate) fn start<E>(
        &mut self,
        slot: u32,
        now: Time,
        inits: impl FnOnce(&mut Start<'_>) -> Result<(), E>,
    ) -> Result<(), E> {
        assert!(!self.holds(slot), "a slot holds one frame");
        while self.made.len() <= slot as usize {
            let slots = self.slots_in_block(self.blocks.len() as u32);
            let block = Block::new(self.stride() * u64::from(slots));
            self.blocks.push(block);
            self.made.resize(self.made.len() + slots as usize, false);
        }
        let (bytes, image) = (self.bytes(slot), self.image.as_ref());
        // SAFETY: a slot has room for a frame and is aligned as its block. It
        // holds none, so nothing uses its bytes.
        unsafe { Start::frame(bytes, &self.layout, image, now, inits)? }
        self.made[slot as usize] = true;
        if self.image.is_none() {
            let (image, size) = (Block::new(self.layout.size), self.layout.size as usize);
            let (from, to) = (bytes.at(0), image.bytes.at(0));
            // SAFETY: two blocks, each with that many bytes.
            unsafe { from.copy_to_nonoverlapping(to, size) }
            self.image = Some(image);
        }
        Ok(())
    }

    /// Drops the values of a slot. Panics if it holds none.
    pub(crate) fn clear(&mut self, slot: u32) {
        assert!(self.holds(slot), "the slot holds no frame");
        // First: if a `drop` panics, none is dropped twice.
        self.made[slot as usize] = false;
        // SAFETY: its values were made, and no view of them outlives `&mut self`.
        unsafe { self.bytes(slot).drop_values(&self.layout.drops) }
    }

    /// One slot to write, and all others to read. Panics if the slot holds no frame.
    pub(crate) fn one(&mut self, slot: u32) -> (FrameMut<'_>, Others<'_>) {
        assert!(self.holds(slot), "the slot holds no frame");
        // Both keep the exclusive borrow of the slab that this took.
        let slab = &*self;
        let frame = FrameMut::new(slab.bytes(slot), &slab.layout, None);
        (frame, Others { slab, but: slot })
    }

    /// A shared view of the frame in a slot. Panics if it holds none.
    pub(crate) fn read(&self, slot: u32) -> Lower<'_> {
        assert!(self.holds(slot), "the slot holds no frame");
        Lower::whole(self.bytes(slot), &self.layout, None)
    }
}

impl Drop for Slab {
    fn drop(&mut self) {
        for slot in 0..self.made.len() as u32 {
            if self.holds(slot) {
                self.clear(slot);
            }
        }
    }
}

/// The frames of a slab while one of them is written: all but that one.
#[derive(Clone, Copy)]
pub(crate) struct Others<'c> {
    slab: &'c Slab,
    but: u32,
}

impl<'c> Others<'c> {
    /// The frame of another member. Panics if it is the one that is written.
    pub(crate) fn read(self, slot: u32) -> Lower<'c> {
        assert!(slot != self.but, "no member reads the frame that runs");
        self.slab.read(slot)
    }
}
