//! The arithmetic of blocks: where a value lies in one, and which block of a
//! [`Slab`](crate::memory::Slab) a slot lies in. It touches no memory, so it
//! stands outside `memory`. So does the number that tells layouts apart.

use std::any::type_name;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicU32, Ordering};

/// The number of a layout. No two layouts of a process have the same.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct LayoutId(NonZeroU32);

impl LayoutId {
    /// A number that no layout has had.
    pub(crate) fn next() -> Self {
        // As for dictionary identities, no behaviour depends on a layout's number.
        static USED: AtomicU32 = AtomicU32::new(0);
        let used = USED.try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1));
        let next = used.ok().and_then(|used| NonZeroU32::MIN.checked_add(used));
        LayoutId(next.expect("a process makes fewer than 2^32 layouts"))
    }
}

/// The alignment of a block, the most that a value in it may need.
pub(crate) const BLOCK_ALIGN: usize = 16;

/// The most bytes a block may have: an offset is 32 bits.
const BLOCK_LIMIT: u64 = 1 << 32;

/// The place of `size` bytes, aligned, after the first `used` of a block:
/// where it begins and ends. `None` where it would pass 4 GiB.
pub(crate) fn after(used: u64, size: u64, align: usize) -> Option<(u32, u64)> {
    let at = used.checked_next_multiple_of(align as u64)?;
    let end = at.checked_add(size).filter(|end| *end <= BLOCK_LIMIT)?;
    // It fails for a place of no bytes at 4 GiB.
    Some((u32::try_from(at).ok()?, end))
}

/// Where the next value in a frame begins and ends. Panics if its
/// alignment or the resulting frame size exceeds the block limits.
pub(crate) fn frame_place<T>(used: u64) -> (u32, u64) {
    let (name, align) = (type_name::<T>(), align_of::<T>());
    assert!(
        align <= BLOCK_ALIGN,
        "`{name}` needs {align} bytes of alignment, and a frame has {BLOCK_ALIGN}"
    );
    // A type of no size takes a byte: an offset names one value.
    let size = (size_of::<T>() as u64).max(1);
    let Some((at, end)) = after(used, size, align) else {
        panic!("the layout passes 4 GiB with `{name}`, of {size} bytes");
    };
    (at, end)
}

/// How many slots a block of a slab has at most. The first blocks are smaller:
/// 4, 4, 8, 16 and 32 slots, so that a `map` of a few keys stays small.
const BLOCK_SLOTS: u32 = 64;
const FIRST_SLOTS: u32 = 4;
/// How many blocks lie before the first one of [`BLOCK_SLOTS`].
const SMALL_BLOCKS: u32 = (BLOCK_SLOTS / FIRST_SLOTS).ilog2() + 1;

/// The block that a slot lies in, and its place there.
pub(crate) fn place(slot: u32) -> (u32, u32) {
    if slot >= BLOCK_SLOTS {
        let block = SMALL_BLOCKS + slot / BLOCK_SLOTS - 1;
        (block, slot % BLOCK_SLOTS)
    } else if slot >= FIRST_SLOTS {
        // Each of these begins at a power of two and is as long as all before.
        let begin = 1 << slot.ilog2();
        ((begin / FIRST_SLOTS).ilog2() + 1, slot - begin)
    } else {
        (0, slot)
    }
}

/// How many slots a block has.
pub(crate) fn slots(block: u32) -> u32 {
    if block >= SMALL_BLOCKS {
        BLOCK_SLOTS
    } else {
        FIRST_SLOTS << block.saturating_sub(1)
    }
}

/// The slot that has an address. `blocks` says where each block begins, and a slot
/// takes `stride` bytes.
pub(crate) fn slot_at(
    address: usize,
    blocks: impl Iterator<Item = usize>,
    stride: usize,
) -> Option<u32> {
    let mut first = 0;
    for (begin, block) in blocks.zip(0..) {
        let nth = address.checked_sub(begin).map(|bytes| bytes / stride);
        if let Some(nth) = nth.filter(|nth| *nth < slots(block) as usize) {
            return Some(first + nth as u32);
        }
        first += slots(block);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{frame_place, place, slot_at, slots};

    /// Blocks lie in any order, and none has what lies between them.
    #[test]
    fn an_address_leads_to_its_slot() {
        // Of 4, 4 and 8 slots, each of 16 bytes.
        let at = |address| slot_at(address, [1000, 2000, 400].into_iter(), 16);
        let slots = [1000, 1048, 2000, 400, 512].map(at);
        assert_eq!(slots, [0, 3, 4, 8, 15].map(Some));
        assert_eq!([0, 399, 528, 1064, 2064].map(at), [None; 5]);
    }

    /// Even two zero-sized values get distinct offsets before the next
    /// aligned value.
    #[test]
    fn empty_values_take_a_byte_each() {
        #[repr(align(8))]
        struct Aligned;

        let (first, end) = frame_place::<()>(0);
        let (second, end) = frame_place::<()>(end);
        assert_eq!((first, second, end), (0, 1, 2));
        assert_eq!(frame_place::<Aligned>(end), (8, 9));
    }

    /// The slots lie one after the other, block after block.
    #[test]
    fn each_slot_has_its_place() {
        let mut next = 0;
        for block in 0..9 {
            for nth in 0..slots(block) {
                assert_eq!(place(next), (block, nth));
                next += 1;
            }
        }
        assert_eq!(next, 4 + 4 + 8 + 16 + 32 + 4 * 64);
    }
}
