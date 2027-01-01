//! The arithmetic of blocks: where a value lies in one, and which block of a
//! [`Slab`](crate::memory::Slab) a slot lies in. It touches no memory, so it
//! stands outside `memory`. So do the number that tells layouts apart and the macro that
//! makes an offset `Copy`.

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

/// `Clone` and `Copy`, whatever `T` is: `derive` would ask that `T` has them.
macro_rules! copied {
    ($($name:ty),*) => {$(
        impl<T> Clone for $name {
            fn clone(&self) -> Self {
                *self
            }
        }
        impl<T> Copy for $name {}
    )*};
}
pub(crate) use copied;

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

/// How many slots the blocks of a slab have, each figure as its power of two. The
/// first two blocks are equal, and each later one is twice as long, up to the most.
#[derive(Clone, Copy)]
pub(crate) struct Slots {
    first: u8,
    most: u8,
}

impl Slots {
    /// Panics if a figure is no power of two, or the first is above the most.
    pub(crate) fn new(first: u32, most: u32) -> Self {
        assert!(
            first.is_power_of_two() && most.is_power_of_two() && first <= most,
            "a slab cannot have blocks of {first} to {most} slots: \
             both are powers of two, the first no more than the other"
        );
        Slots {
            first: first.ilog2() as u8,
            most: most.ilog2() as u8,
        }
    }

    /// How many blocks lie before the first one of the most slots.
    fn small(self) -> u32 {
        u32::from(self.most - self.first) + 1
    }

    /// The block that a slot lies in, and its place there.
    pub(crate) fn place(self, slot: u32) -> (u32, u32) {
        let most = 1_u32 << self.most;
        if slot >= most {
            // At least one block of the most slots is passed, so this cannot overflow.
            let block = self.small() + ((slot >> self.most) - 1);
            (block, slot & (most - 1))
        } else if slot >= 1_u32 << self.first {
            // Each of these begins at a power of two and is as long as all before.
            let power = slot.ilog2();
            let block = power - u32::from(self.first) + 1;
            (block, slot - (1_u32 << power))
        } else {
            (0, slot)
        }
    }

    /// How many slots a block has.
    pub(crate) fn of(self, block: u32) -> u32 {
        if block >= self.small() {
            1_u32 << self.most
        } else {
            1_u32 << (u32::from(self.first) + block.saturating_sub(1))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Slots, frame_place};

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
        for (first, most, blocks) in [
            (4, 64, [4, 4, 8, 16, 32, 64, 64]),
            (1, 4, [1, 1, 2, 4, 4, 4, 4]),
            (8, 8, [8; 7]),
            (1, 1, [1; 7]),
        ] {
            let slots = Slots::new(first, most);
            let mut next = 0;
            for (block, count) in (0..).zip(blocks) {
                assert_eq!(slots.of(block), count, "block {block}, {first} to {most}");
                for nth in 0..count {
                    assert_eq!(slots.place(next), (block, nth));
                    next += 1;
                }
            }
        }
    }

    /// The last slot there can be has a place at the least figures too.
    #[test]
    fn the_last_slot_has_a_place() {
        assert_eq!(Slots::new(1, 1).place(u32::MAX), (u32::MAX, 0));
        assert_eq!(Slots::new(4, 64).place(u32::MAX), ((1 << 26) + 3, 63));
    }

    #[test]
    #[should_panic(expected = "blocks of 3 to 64 slots")]
    fn a_block_has_a_power_of_two_of_slots() {
        Slots::new(3, 64);
    }

    #[test]
    #[should_panic(expected = "blocks of 8 to 4 slots")]
    fn the_first_block_has_no_more_slots_than_the_most() {
        Slots::new(8, 4);
    }
}
