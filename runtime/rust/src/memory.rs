//! Values in one block of memory, and the views of them.
//!
//! An instance of a graph keeps the values of its nodes in one block, a
//! `Frame`. A `Layout`, shared by the instances of the graph, says where each
//! value lies: every node after its inputs. To run a node, the engine splits
//! the frame there. All below is shared (`Lower`), the node's own struct is
//! exclusive (`Upper`): what a node reads and what it writes never overlap.
//!
//! This is the only module that may use `unsafe`. It rests on these rules:
//!
//! 1. An `Off<T>` comes from `Layout::place` alone. It is aligned for
//!    `T`, no two values of a layout overlap, and later ones lie higher.
//! 2. An offset carries the number of its layout, and each use compares it
//!    with the frame's, in every build.
//! 3. A frame exists only once every value of its layout is made. Its
//!    layout cannot change while it lives, as the frame shares it.
//! 4. A value is [`Stored`]: it does not change while it is shared.
//!
//! Generated code sees [`Time`], [`Stored`], [`stored!`](crate::stored),
//! [`Stamped`], [`In`] and [`Out`]. The rest is the engine's.

use std::any::type_name;
use std::marker::PhantomData;
use std::mem::{MaybeUninit, needs_drop};
use std::num::NonZeroU8;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

#[cfg(test)]
mod tests;

/// The alignment of a block, the most that a value in it may need.
const BLOCK_ALIGN: usize = 16;

/// The most bytes a block may have: an offset is 32 bits.
const BLOCK_LIMIT: u64 = 1 << 32;

/// What a use of an offset on a frame of another layout reports.
const OTHER_LAYOUT: &str = "an offset of one layout was used on a frame of another";

/// A time of the engine, in microseconds. 0 is [`NEVER`].
pub type Time = i64;

/// The time of what has not happened: core's `never`.
pub const NEVER: Time = 0;

/// A type whose values may lie in the block of a graph's instance.
///
/// The engine implements it for its own types. Generated code has it from
/// [`stored!`](crate::stored), which checks each field.
///
/// # Safety
///
/// Nothing in the value itself may change through a shared reference: no
/// `Cell`, `Mutex` or atomic among its fields. Behind a pointer that it owns
/// they are allowed. The bounds hold the rest: `'static` refuses a reference
/// that could outlive what it names, `Send` and `Sync` let another thread
/// read a frame.
pub unsafe trait Stored: 'static + Send + Sync {}

// SAFETY: a plain value, with nothing that changes through `&`.
unsafe impl Stored for i64 {}
// SAFETY: as `i64`.
unsafe impl Stored for f64 {}
// SAFETY: as `i64`.
unsafe impl Stored for bool {}
// SAFETY: a time and a `Stored` value.
unsafe impl<T: Stored> Stored for Stamped<T> {}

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
copied!(In<'_, T>, Off<T>, OuterOff<T>);

/// A value and its stamp, the time of its last change of state.
///
/// Above 0, it is valid and was published then. Below 0, it lost its value
/// at that time, negated. At 0, it never had one.
#[repr(C)]
pub struct Stamped<T> {
    stamp: Time,
    value: T,
}

impl<T> Stamped<T> {
    /// A place that never had a value. Its memory holds `placeholder`, which
    /// no view shows.
    pub const fn never(placeholder: T) -> Self {
        Stamped {
            stamp: NEVER,
            value: placeholder,
        }
    }
}

/// A node's view of an input. Only the engine makes it.
pub struct In<'c, T> {
    place: &'c Stamped<T>,
    now: Time,
}

impl<'c, T> In<'c, T> {
    /// The view of `place` in the cycle at `now`, which is above 0.
    pub(crate) fn new(place: &'c Stamped<T>, now: Time) -> Self {
        debug_assert!(now > NEVER, "a cycle's time is above 0");
        In { place, now }
    }

    /// The value, or `None` where it is not valid.
    pub fn value(self) -> Option<&'c T> {
        self.valid().then_some(&self.place.value)
    }

    /// Whether it has a value.
    pub fn valid(self) -> bool {
        self.place.stamp > NEVER
    }

    /// Whether it was published in this cycle. The loss of its value is no
    /// publication (END-4).
    pub fn modified(self) -> bool {
        self.place.stamp == self.now
    }

    /// Whether it lost its value in this cycle, which wakes a reader (END-4).
    pub fn lost(self) -> bool {
        self.place.stamp == -self.now
    }

    /// When it was last published, or `None` where it is not valid (END-6).
    pub fn last_modified(self) -> Option<Time> {
        self.valid().then_some(self.place.stamp)
    }
}

/// A node's view of its output in one evaluation. Only the engine makes it.
///
/// A write stamps the place at once. The view keeps the stamp it found, so
/// that the evaluation as a whole reports its net change (END-5).
pub struct Out<'c, T> {
    place: &'c mut Stamped<T>,
    now: Time,
    entry: Time,
}

impl<'c, T> Out<'c, T> {
    /// The view of `place` for one evaluation at `now`, which is above 0.
    pub(crate) fn new(place: &'c mut Stamped<T>, now: Time) -> Self {
        debug_assert!(now > NEVER, "a cycle's time is above 0");
        let entry = place.stamp;
        Out { place, now, entry }
    }

    /// Publishes `value` (TIME-9). The last write of an evaluation counts,
    /// and is one change (TIME-7).
    ///
    /// The generated code, not this, refuses a write after `invalidate` (TIME-7).
    pub fn write(&mut self, value: T) {
        self.place.stamp = self.now;
        self.place.value = value;
    }

    /// Takes the value away (END-4). Where the place was not valid before
    /// the evaluation, nothing has happened and it keeps its earlier stamp
    /// (END-5).
    pub fn invalidate(&mut self) {
        let had_value = self.entry > NEVER;
        self.place.stamp = if had_value { -self.now } else { self.entry };
    }

    /// The value after the writes so far, or `None` where it is not valid.
    pub fn value(&self) -> Option<&T> {
        self.valid().then_some(&self.place.value)
    }

    /// Whether it has a value after the writes so far.
    pub fn valid(&self) -> bool {
        self.place.stamp > NEVER
    }

    /// When it was last published before this evaluation, or `None` where it
    /// was not valid then (END-6).
    pub fn last_modified(&self) -> Option<Time> {
        (self.entry > NEVER).then_some(self.entry)
    }
}

/// The number of a layout. No two layouts of a process have the same.
#[derive(Clone, Copy, PartialEq, Eq)]
struct LayoutId(u32);

impl LayoutId {
    /// A number that no layout has had.
    fn next() -> Self {
        // The engine's one global. No behaviour depends on a layout's number.
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let used = NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1));
        LayoutId(used.expect("a process makes fewer than 2^32 layouts"))
    }
}

/// Where a `T` lies in the frames of one layout.
///
/// `fn(T) -> T` makes the type invariant: no coercion changes `T`.
pub(crate) struct Off<T> {
    layout: LayoutId,
    at: u32,
    of: PhantomData<fn(T) -> T>,
}

impl<T: Stored> Off<T> {
    /// The same place, for a reader in a graph `levels` below, 1 or more.
    pub(crate) fn outer(self, levels: NonZeroU8) -> OuterOff<T> {
        OuterOff { levels, off: self }
    }
}

/// Where a `T` lies in the frame of a host, 1 or more levels up. It is a
/// type of its own, so that it cannot be used on the reader's own frame.
pub(crate) struct OuterOff<T> {
    levels: NonZeroU8,
    off: Off<T>,
}

/// One value of a layout: where it lies, and how to drop it if it needs that.
struct Placed {
    at: u32,
    drop: Option<unsafe fn(*mut u8)>,
}

/// Drops the `T` at `at`. Safe where one lies there that nothing uses again.
unsafe fn drop_value<T>(at: *mut u8) {
    // SAFETY: the caller's promise is what `drop_in_place` asks for.
    unsafe { at.cast::<T>().drop_in_place() }
}

/// The places of the values in the frames of one graph.
pub(crate) struct Layout {
    id: LayoutId,
    /// The bytes used, at most [`BLOCK_LIMIT`].
    size: u64,
    /// In the order of their offsets.
    places: Vec<Placed>,
}

impl Layout {
    /// A layout with no value.
    pub(crate) fn new() -> Self {
        Layout {
            id: LayoutId::next(),
            size: 0,
            places: Vec::new(),
        }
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
        let at = self.size.checked_next_multiple_of(align as u64);
        let end = at.and_then(|at| at.checked_add(size));
        let (Some(at), Some(end @ ..=BLOCK_LIMIT)) = (at, end) else {
            panic!("the layout passes 4 GiB with `{name}`, of {size} bytes");
        };
        let at = u32::try_from(at).expect("it lies below the end, so below 4 GiB");
        self.size = end;
        let drop = needs_drop::<T>().then_some(drop_value::<T> as unsafe fn(_));
        self.places.push(Placed { at, drop });
        Off {
            layout: self.id,
            at,
            of: PhantomData,
        }
    }
}

// A block is made of `u128`, for its alignment.
const _: () = assert!(align_of::<u128>() == BLOCK_ALIGN);

/// The memory of one frame. It frees the memory and drops no value.
///
/// It holds the `Box` as a pointer: a `Box` claims its bytes as its own alone,
/// and here the views of a split share them.
struct Block(NonNull<[MaybeUninit<u128>]>);

impl Block {
    /// Memory for the values of `layout`, none of them made.
    fn new(layout: &Layout) -> Self {
        let units = layout.size.div_ceil(size_of::<u128>() as u64);
        let units = usize::try_from(units).expect("the address space holds a frame");
        Block(NonNull::from(Box::leak(Box::new_uninit_slice(units))))
    }

    /// The byte at an offset. It is inside the block for an offset of the
    /// layout that the block was made for.
    fn at(&self, at: u32) -> *mut u8 {
        self.0.as_ptr().cast::<u8>().wrapping_add(at as usize)
    }

    /// Drops the values at `places`, last first. If a `drop` panics, the rest
    /// is leaked. Safe where they are places of the block's layout whose
    /// values are made and nothing uses again.
    unsafe fn drop_values(&self, places: &[Placed]) {
        for placed in places.iter().rev() {
            if let Some(drop) = placed.drop {
                // SAFETY: the caller's promise. `drop` is that of the type
                // that was given this place, and each place is met once.
                unsafe { drop(self.at(placed.at)) }
            }
        }
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        // SAFETY: it comes from a `Box`, in `new`, and is given back once.
        drop(unsafe { Box::from_raw(self.0.as_ptr()) });
    }
}

/// A frame whose values are being made. It counts them, and drops exactly
/// those if the start does not end well.
pub(crate) struct Start {
    /// `None` once the frame is whole and has taken it.
    block: Option<Block>,
    layout: Arc<Layout>,
    /// How many are made: the first ones of the layout.
    made: usize,
}

impl Start {
    /// Makes the next value of the layout. Panics if `at` is of another
    /// layout, or not the next place in it.
    pub(crate) fn make<T: Stored>(&mut self, at: Off<T>, value: T) {
        assert!(at.layout == self.layout.id, "{OTHER_LAYOUT}");
        let next = self.layout.places.get(self.made).map(|next| next.at);
        assert!(
            next == Some(at.at),
            "a start makes each value once, in order"
        );
        let block = self.block.as_ref().expect("the start has not ended");
        // SAFETY: the offset is of this layout, so its place is inside the
        // block, aligned for `T` and `T`'s alone. No value is there yet.
        unsafe { block.at(at.at).cast::<T>().write(value) }
        self.made += 1;
    }
}

impl Drop for Start {
    fn drop(&mut self) {
        if let Some(block) = &self.block {
            // SAFETY: `make` counted these, and no view of them was given.
            unsafe { block.drop_values(&self.layout.places[..self.made]) }
        }
    }
}

/// The values of one instance of a graph, all of them made.
///
/// There is no copy of a frame by its bytes: two frames would own one value.
pub(crate) struct Frame {
    block: Block,
    layout: Arc<Layout>,
}

// SAFETY: a frame owns its values, and each is `Send`.
unsafe impl Send for Frame {}
// SAFETY: a shared frame gives shared references, and each value is `Sync`.
unsafe impl Sync for Frame {}

impl Frame {
    /// Makes a frame. `inits` makes each value of `layout`, in its order, and
    /// this panics if it leaves one out.
    ///
    /// If it fails or panics, the values made so far are dropped, last first.
    /// If one of them panics during a panic, the process ends, as ever.
    pub(crate) fn start<E>(
        layout: &Arc<Layout>,
        inits: impl FnOnce(&mut Start) -> Result<(), E>,
    ) -> Result<Frame, E> {
        let mut start = Start {
            block: Some(Block::new(layout)),
            layout: Arc::clone(layout),
            made: 0,
        };
        inits(&mut start)?;
        let (made, all) = (start.made, start.layout.places.len());
        assert!(made == all, "a start made {made} of {all} values");
        let block = start.block.take().expect("only this takes it");
        let layout = Arc::clone(&start.layout);
        Ok(Frame { block, layout })
    }

    /// Splits the frame at a node: all that lies below it, and its struct.
    /// Panics if `node` is of another layout.
    pub(crate) fn split<T: Stored>(&mut self, node: Off<T>) -> (Lower<'_>, Upper<'_>) {
        assert!(node.layout == self.layout.id, "{OTHER_LAYOUT}");
        // Both keep the exclusive borrow of the frame that this took.
        let frame = &*self;
        let node = node.at;
        (frame.below(u64::from(node)), Upper { frame, node })
    }

    /// A shared view of the whole frame, between evaluations.
    pub(crate) fn read(&self) -> Lower<'_> {
        self.below(self.layout.size)
    }

    /// A shared view of the values that lie below `end`.
    fn below(&self, end: u64) -> Lower<'_> {
        Lower {
            frame: self,
            layout: self.layout.id,
            end,
            host: None,
        }
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        // SAFETY: a frame has all its values, and no view outlives it.
        unsafe { self.block.drop_values(&self.layout.places) }
    }
}

/// The part of a frame below a split, shared.
#[derive(Clone, Copy)]
pub(crate) struct Lower<'c> {
    frame: &'c Frame,
    /// The frame's layout, here so that a read does not fetch it.
    layout: LayoutId,
    /// Values at this offset and above are not seen.
    end: u64,
    /// What the node that holds this graph sees of its own.
    host: Option<&'c Lower<'c>>,
}

impl<'c> Lower<'c> {
    /// This view, in a graph held by a node that sees `host`.
    pub(crate) fn held_by(mut self, host: &'c Lower<'c>) -> Self {
        self.host = Some(host);
        self
    }

    /// The value at `off`. Panics if `off` is of another layout, or not below
    /// the split.
    pub(crate) fn at<T: Stored>(&self, off: Off<T>) -> &'c T {
        assert!(off.layout == self.layout, "{OTHER_LAYOUT}");
        assert!(u64::from(off.at) < self.end, "a read at or above the split");
        // SAFETY: the offset is of the frame's layout, so a made `T` lies
        // there. It starts below the split, where another value starts, so
        // it ends below it too. What is written during `'c` is at the split.
        unsafe { &*self.frame.block.at(off.at).cast::<T>() }
    }

    /// The value at `off` in the frame of a host. Panics if there is no host
    /// so many levels up, or as [`at`](Self::at) does.
    pub(crate) fn at_host<T: Stored>(&self, off: OuterOff<T>) -> &'c T {
        let mut view = self;
        for _ in 0..off.levels.get() {
            view = view.host.expect("there is no host so many levels up");
        }
        view.at(off.off)
    }
}

/// The node's struct at a split, exclusive. It is not `Clone`.
pub(crate) struct Upper<'c> {
    frame: &'c Frame,
    node: u32,
}

impl<'c> Upper<'c> {
    /// The node's own struct. Panics if `node` is not the offset that the
    /// frame was split at.
    pub(crate) fn own<T: Stored>(self, node: Off<T>) -> &'c mut T {
        assert!(node.layout == self.frame.layout.id, "{OTHER_LAYOUT}");
        assert!(node.at == self.node, "a node may take its own struct only");
        // SAFETY: a made `T` lies there, as in `Lower::at`. The split holds
        // the frame's exclusive borrow for `'c` and made one `Upper`, which
        // this uses up. Its `Lower` gives nothing at the split or above.
        unsafe { &mut *self.frame.block.at(node.at).cast::<T>() }
    }
}
