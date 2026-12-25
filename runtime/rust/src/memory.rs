//! Values in blocks of memory, and the views of them.
//!
//! An instance of a graph keeps the values of its nodes in one piece of memory,
//! its frame. A `Layout`, shared by the instances of the graph, says where each
//! value lies: every node after its inputs. To run a node, the engine splits the
//! frame there. All below is shared (`Lower`), the node's own struct is
//! exclusive: what a node reads and what it writes never overlap.
//!
//! ```text
//! | time of the start | due words | node | node | ...
//! ```
//!
//! The frame of a graph that is in no other is a `Frame`. The members of a `map`
//! lie in a `Slab`. The rest of the engine sees either as a `FrameMut`. A plan
//! keeps the records of its nodes in a block of a second kind, `Records`.
//!
//! This is the only module that may use `unsafe`. It rests on these rules:
//!
//! 1. An `Off<T>` comes from `Layout::place` alone. It is aligned for `T`, no
//!    two values of a layout overlap, and later ones lie higher. A `Link<T>`
//!    comes from an `Off` alone, and names a part of its value.
//! 2. An offset carries the number of its layout, and each use compares it with
//!    the frame's, in every build.
//! 3. A frame exists only once every value of its layout is made. The layout is
//!    shared, so it does not change. A slab knows which slots are frames.
//! 4. A value is [`Stored`]: it does not change while it is shared.
//! 5. A record is called at an offset that its own block made for it.
//! 6. An exclusive view of a frame comes from an exclusive borrow of what holds
//!    it. The view of a slab's other slots refuses the one that is written.
//!
//! Generated code sees [`Stored`] and the views of `views.rs`. The rest is the
//! engine's.

use std::any::type_name;
use std::marker::PhantomData;
use std::mem::{MaybeUninit, needs_drop};
use std::ptr::NonNull;
use std::slice;
use std::sync::Arc;

mod link;
mod records;
mod slab;
#[cfg(test)]
mod tests;

pub use crate::views::{In, NEVER, Out, Stamped, Time};
pub(crate) use link::{Link, Node, WHOLE};
pub(crate) use records::{Called, Records, Room};
pub(crate) use slab::{Others, Slab};

use crate::dict::Dict;
use crate::host::State;
use crate::outer::Up;
pub(crate) use crate::places::LayoutId;
use crate::places::after;
pub use crate::wakes::Wakes;

/// The alignment of a block, the most that a value in it may need.
const BLOCK_ALIGN: usize = 16;

/// What a use of an offset on a frame of another layout reports.
const OTHER_LAYOUT: &str = "an offset of one layout was used on a frame of another";

/// A type whose values may lie in the block of a graph's instance.
///
/// The engine implements it for its own types. Generated code has it from
/// [`stored!`](crate::stored!), which checks each field.
///
/// # Safety
///
/// - Nothing in the value itself may change through a shared reference: no
///   `Cell`, `Mutex` or atomic among its fields. Behind a pointer that it owns
///   they are allowed.
/// - A type that needs no `drop` owns nothing: no `ManuallyDrop<Box<_>>`. Its
///   values are copied by their bytes for each member of a `map`.
///
/// The bounds hold the rest: `'static` refuses a reference that could outlive
/// what it names, `Send` and `Sync` let another thread read a frame.
pub unsafe trait Stored: 'static + Send + Sync {
    /// When the keys of a dictionary last came or went, also in one of its
    /// entries. `NEVER` for all else.
    #[doc(hidden)]
    fn keys_at(&self) -> Time {
        NEVER
    }
}

// SAFETY: a plain value, with nothing that changes through `&`.
unsafe impl Stored for i64 {}
// SAFETY: as `i64`.
unsafe impl Stored for f64 {}
// SAFETY: as `i64`.
unsafe impl Stored for bool {}
// SAFETY: it holds nothing.
unsafe impl Stored for () {}
// SAFETY: a time and a `Stored` value.
unsafe impl<T: Stored> Stored for Stamped<T> {}
// SAFETY: collections and a slab, which change only through `&mut`.
unsafe impl<V: Stored> Stored for Dict<V> {
    fn keys_at(&self) -> Time {
        self.keys.at()
    }
}
// SAFETY: as `Dict`.
unsafe impl Stored for State {}
// SAFETY: two times and a mark.
unsafe impl Stored for Wakes {}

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
copied!(Off<T>, Link<T>);

/// Where a `T` lies in the frames of one layout.
///
/// `fn(T) -> T` makes the type invariant: no coercion changes `T`.
pub(crate) struct Off<T> {
    layout: LayoutId,
    at: u32,
    of: PhantomData<fn(T) -> T>,
}

/// A value of a block that needs a `drop`: where it lies, and its `drop`.
struct Dropped {
    at: u32,
    drop: unsafe fn(*mut u8),
}

impl Dropped {
    /// The entry of a `T` at `at`, if a `T` needs one.
    fn of<T>(at: u32) -> Option<Self> {
        let drop = drop_value::<T>;
        needs_drop::<T>().then_some(Dropped { at, drop })
    }
}

/// Drops the `T` at `at`. Safe where one lies there that nothing uses again.
unsafe fn drop_value<T>(at: *mut u8) {
    // SAFETY: the caller's promise is what `drop_in_place` asks for.
    unsafe { at.cast::<T>().drop_in_place() }
}

/// The bytes of the time of the start. The due words follow.
const STARTED: u64 = size_of::<Time>() as u64;

/// The places of the values in the frames of one graph.
pub(crate) struct Layout {
    id: LayoutId,
    /// How many due words a frame has.
    words: u32,
    /// The bytes used, at most 4 GiB.
    size: u64,
    /// The offset of each value, rising.
    places: Vec<u32>,
    /// The values that need a `drop`, in the same order.
    drops: Vec<Dropped>,
}

impl Layout {
    /// A layout with no value.
    pub(crate) fn new() -> Self {
        Layout {
            id: LayoutId::next(),
            words: 0,
            size: STARTED,
            places: Vec::new(),
            drops: Vec::new(),
        }
    }

    pub(crate) fn id(&self) -> LayoutId {
        self.id
    }

    /// The bytes of a frame.
    pub(crate) fn size(&self) -> u64 {
        self.size
    }

    /// Gives the frames so many due words, and has room for so many values.
    /// Panics if there is a value already.
    pub(crate) fn begin(&mut self, words: u32, values: usize) {
        assert!(
            self.places.is_empty(),
            "the due words lie before all values"
        );
        self.words = words;
        self.size = STARTED + u64::from(words) * size_of::<u64>() as u64;
        self.places.reserve_exact(values);
    }

    /// Gives a `T` the next aligned place. Panics, and changes nothing, if `T`
    /// needs more alignment than a frame has or the layout would pass 4 GiB.
    pub(crate) fn place<T: Stored>(&mut self) -> Off<T> {
        let (name, align) = (type_name::<T>(), align_of::<T>());
        assert!(
            align <= BLOCK_ALIGN,
            "`{name}` needs {align} bytes of alignment, and a frame has {BLOCK_ALIGN}"
        );
        // A type of no size takes a byte: an offset names one value.
        let size = (size_of::<T>() as u64).max(1);
        let Some((at, end)) = after(self.size, size, align) else {
            panic!("the layout passes 4 GiB with `{name}`, of {size} bytes");
        };
        self.size = end;
        self.places.push(at);
        self.drops.extend(Dropped::of::<T>(at));
        Off {
            layout: self.id,
            at,
            of: PhantomData,
        }
    }

    /// The values that need a `drop`, by their numbers in the order of the
    /// places: those that are still to be made in a copy.
    pub(crate) fn owners(&self) -> Box<[u32]> {
        let number = |dropped: &Dropped| self.places.partition_point(|at| *at < dropped.at) as u32;
        self.drops.iter().map(number).collect()
    }
}

// A block is made of `u128`, for its alignment.
const _: () = assert!(align_of::<u128>() == BLOCK_ALIGN);

/// Memory for frames or records. It frees the memory and drops no value.
///
/// It holds the `Box` as a pointer: a `Box` claims its bytes as its own alone,
/// and here the views of a split share them.
struct Block {
    bytes: Bytes,
    units: usize,
}

impl Block {
    /// Memory of `size` bytes, with no value in it.
    fn new(size: u64) -> Self {
        let units = size.div_ceil(size_of::<u128>() as u64);
        let units = usize::try_from(units).expect("the address space holds a block");
        let made: &mut [MaybeUninit<u128>] = Box::leak(Box::new_uninit_slice(units));
        let bytes = Bytes(NonNull::from(made).cast());
        Block { bytes, units }
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        let units = self.bytes.0.cast::<MaybeUninit<u128>>().as_ptr();
        // SAFETY: it comes from a `Box` of so many, in `new`, and goes back once.
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(units, self.units)) });
    }
}

/// Where a frame or a block begins: an address and no reference, for the same
/// reason.
#[derive(Clone, Copy)]
struct Bytes(NonNull<u8>);

// SAFETY: an address. Each use of it says why it may read or write there. What
// lies there is `Stored` or `Called`, so `Send` and `Sync`.
unsafe impl Send for Bytes {}
// SAFETY: as for `Send`.
unsafe impl Sync for Bytes {}

impl Bytes {
    /// The byte at an offset.
    fn at(self, at: u32) -> *mut u8 {
        self.0.as_ptr().wrapping_add(at as usize)
    }

    /// Drops the values of `drops`, last first. If a `drop` panics, the rest
    /// is leaked. Safe where each is a place here whose value is made and
    /// nothing uses again.
    unsafe fn drop_values(self, drops: &[Dropped]) {
        for dropped in drops.iter().rev() {
            // SAFETY: the caller's promise. `drop` is that of the type that
            // was given this place, and each place is met once.
            unsafe { (dropped.drop)(self.at(dropped.at)) }
        }
    }
}

/// A frame whose values are being made. It counts them, and drops exactly those
/// if the start does not end well.
pub(crate) struct Start<'a> {
    bytes: Bytes,
    layout: &'a Layout,
    /// Whether the frame is a copy of an image. Then only the values that need
    /// a `drop` are made, and counted.
    copied: bool,
    /// How many are made: the first ones.
    made: usize,
    /// Whether the frame is whole and owns its values itself.
    whole: bool,
}

impl<'a> Start<'a> {
    /// Makes a frame at `bytes` that starts at `now`: `inits` makes each value,
    /// in order. This panics if it leaves one out. With an `image`, the bytes of
    /// another frame of this layout, only the values that need a `drop` are left
    /// to make. If it fails or panics, those made so far are dropped, last first.
    ///
    /// Safe where `layout.size` bytes are there, aligned as a block, and nothing
    /// else uses them.
    unsafe fn frame<E>(
        bytes: Bytes,
        layout: &'a Layout,
        image: Option<&Block>,
        now: Time,
        inits: impl FnOnce(&mut Start<'a>) -> Result<(), E>,
    ) -> Result<(), E> {
        // SAFETY: the caller's promise, and an image has as many bytes. The
        // head lies before all places, and its words are aligned.
        unsafe {
            if let Some(image) = image {
                let (image, size) = (image.bytes.at(0), layout.size as usize);
                bytes.at(0).copy_from_nonoverlapping(image, size);
            }
            bytes.at(0).cast::<Time>().write(now);
            words(bytes).write_bytes(0, layout.words as usize);
        }
        let mut start = Start {
            bytes,
            layout,
            copied: image.is_some(),
            made: 0,
            whole: false,
        };
        inits(&mut start)?;
        let (places, drops) = (layout.places.len(), layout.drops.len());
        let (all, made) = (if start.copied { drops } else { places }, start.made);
        assert!(made == all, "a start made {made} of {all} values");
        start.whole = true;
        Ok(())
    }

    /// Whether only [`Layout::owners`] are still to be made.
    pub(crate) fn copied(&self) -> bool {
        self.copied
    }

    /// Makes the next value of the layout. Panics if `at` is of another
    /// layout, or not the next place in it.
    pub(crate) fn make<T: Stored>(&mut self, at: Off<T>, value: T) {
        assert!(at.layout == self.layout.id, "{OTHER_LAYOUT}");
        let next = if self.copied {
            self.layout.drops.get(self.made).map(|dropped| dropped.at)
        } else {
            self.layout.places.get(self.made).copied()
        };
        assert!(
            next == Some(at.at),
            "a start makes each value once, in order"
        );
        // SAFETY: the offset is of this layout, so its place is inside the
        // frame, aligned for `T` and `T`'s alone. No value is there yet: what an
        // image left there is another frame's.
        unsafe { self.bytes.at(at.at).cast::<T>().write(value) }
        self.made += 1;
    }
}

impl Drop for Start<'_> {
    fn drop(&mut self) {
        if self.whole {
            return;
        }
        let Layout { places, drops, .. } = self.layout;
        let made = if self.copied {
            self.made
        } else {
            // Those below the first place that `make` did not reach.
            places.get(self.made).map_or(drops.len(), |next| {
                drops.partition_point(|dropped| dropped.at < *next)
            })
        };
        // SAFETY: `make` made these, and no view of them was given.
        unsafe { self.bytes.drop_values(&drops[..made]) }
    }
}

/// The values of a graph that is in no other, all of them made.
pub(crate) struct Frame {
    block: Block,
    layout: Arc<Layout>,
}

impl Frame {
    /// Makes a frame: see [`Start::frame`].
    pub(crate) fn start<E>(
        layout: &Arc<Layout>,
        now: Time,
        inits: impl FnOnce(&mut Start<'_>) -> Result<(), E>,
    ) -> Result<Frame, E> {
        let block = Block::new(layout.size);
        // SAFETY: a new block of that size.
        unsafe { Start::frame(block.bytes, layout, None, now, inits)? }
        let layout = Arc::clone(layout);
        Ok(Frame { block, layout })
    }

    /// The exclusive view of all of it.
    pub(crate) fn write(&mut self) -> FrameMut<'_> {
        FrameMut::new(self.block.bytes, &self.layout)
    }

    /// A shared view of the whole frame, between evaluations.
    pub(crate) fn read(&self) -> Lower<'_> {
        Lower::whole(self.block.bytes, &self.layout)
    }

    /// Its due words.
    pub(crate) fn due(&self) -> &[u64] {
        // SAFETY: they lie in every frame, and it is borrowed.
        unsafe { slice::from_raw_parts(words(self.block.bytes), self.layout.words as usize) }
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        // SAFETY: a frame has all its values, and no view outlives it.
        unsafe { self.block.bytes.drop_values(&self.layout.drops) }
    }
}

/// Where the due words of the frame at `bytes` begin.
fn words(bytes: Bytes) -> *mut u64 {
    bytes.at(STARTED as u32).cast()
}

/// The exclusive view of one frame, wherever that lies.
pub(crate) struct FrameMut<'c> {
    bytes: Bytes,
    layout: &'c Layout,
    /// What its nodes see of the graphs around, if there are any.
    up: Option<&'c Up<'c>>,
    of: PhantomData<&'c mut u8>,
}

impl<'c> FrameMut<'c> {
    /// The frame at `bytes`, which the caller holds as exclusive for `'c`.
    fn new(bytes: Bytes, layout: &'c Layout) -> Self {
        FrameMut {
            bytes,
            layout,
            up: None,
            of: PhantomData,
        }
    }

    /// The same frame, whose nodes see `up` around it.
    pub(crate) fn inside(self, up: &'c Up<'c>) -> Self {
        FrameMut {
            up: Some(up),
            ..self
        }
    }

    /// The same view, for a shorter time.
    pub(crate) fn again(&mut self) -> FrameMut<'_> {
        FrameMut {
            up: self.up,
            ..FrameMut::new(self.bytes, self.layout)
        }
    }

    /// When its instance started.
    pub(crate) fn started(&self) -> Time {
        // SAFETY: every frame begins with it, and this view is of a frame.
        unsafe { self.bytes.at(0).cast::<Time>().read() }
    }

    /// Its due words.
    pub(crate) fn due(&mut self) -> &mut [u64] {
        // SAFETY: they lie before all places, and `self` is exclusive.
        unsafe { slice::from_raw_parts_mut(words(self.bytes), self.layout.words as usize) }
    }

    /// A shared view of the whole frame, between evaluations.
    pub(crate) fn read(&self) -> Lower<'_> {
        Lower {
            up: self.up,
            ..Lower::whole(self.bytes, self.layout)
        }
    }

    /// Splits the frame at a node: all that lies below it, shared, and its own
    /// struct, exclusive. Panics if `node` is of another layout.
    pub(crate) fn split<T: Stored>(self, node: Off<T>) -> (Lower<'c>, &'c mut T) {
        assert!(node.layout == self.layout.id, "{OTHER_LAYOUT}");
        let lower = Lower {
            end: u64::from(node.at),
            up: self.up,
            ..Lower::whole(self.bytes, self.layout)
        };
        // SAFETY: a made `T` lies there, as in `Lower::output`. This uses up the
        // frame's exclusive view, and the `Lower` gives nothing from there on.
        (lower, unsafe { &mut *self.bytes.at(node.at).cast::<T>() })
    }
}

/// The part of a frame below a split, shared.
#[derive(Clone, Copy)]
pub(crate) struct Lower<'c> {
    bytes: Bytes,
    /// The frame's layout, here so that a read does not fetch it.
    layout: LayoutId,
    /// Values at this offset and above are not seen.
    end: u64,
    /// What a node of this frame sees of the graphs around.
    pub(crate) up: Option<&'c Up<'c>>,
    of: PhantomData<&'c u8>,
}

impl<'c> Lower<'c> {
    /// All of the frame at `bytes`, which the caller holds for `'c`.
    fn whole(bytes: Bytes, layout: &Layout) -> Self {
        Lower {
            bytes,
            layout: layout.id,
            end: layout.size,
            up: None,
            of: PhantomData,
        }
    }

    /// The output that `link` names in this frame, whatever its level. Panics
    /// if `link` is of another layout, or not below the split.
    pub(crate) fn output<T: Stored>(&self, link: Link<T>) -> &'c Stamped<T> {
        assert!(link.layout == self.layout, "{OTHER_LAYOUT}");
        assert!(
            u64::from(link.at) < self.end,
            "a read at or above the split"
        );
        // SAFETY: the link is of the frame's layout, so the made output of a
        // node lies there. The node begins there or lower, so below the split,
        // where another value begins: the output ends below it too. What is
        // written during `'c` is at the split.
        unsafe { &*self.bytes.at(link.at).cast::<Stamped<T>>() }
    }

    /// The value at `off`. Panics if `off` is of another layout, or not below
    /// the split.
    #[cfg(test)]
    pub(crate) fn at<T: Stored>(&self, off: Off<T>) -> &'c T {
        assert!(off.layout == self.layout, "{OTHER_LAYOUT}");
        assert!(u64::from(off.at) < self.end, "a read at or above the split");
        // SAFETY: as in `output`, for a whole value.
        unsafe { &*self.bytes.at(off.at).cast::<T>() }
    }
}
