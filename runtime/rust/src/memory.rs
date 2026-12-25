//! Values in one block of memory, and the views of them.
//!
//! An instance of a graph keeps the values of its nodes in one block, a
//! `Frame`. A `Layout`, shared by the instances of the graph, says where each
//! value lies: every node after its inputs. To run a node, the engine splits
//! the frame there. All below is shared (`Lower`), the node's own struct is
//! exclusive (`Upper`): what a node reads and what it writes never overlap.
//!
//! The plan of a graph keeps the records of its nodes in a second kind of
//! block, `Records`: one for all its instances, and only
//! read once it is made.
//!
//! This is the only module that may use `unsafe`. It rests on these rules:
//!
//! 1. An `Off<T>` comes from `Layout::place` alone. It is aligned for
//!    `T`, no two values of a layout overlap, and later ones lie higher. A
//!    `Link<T>` comes from an `Off` alone, and names a part of its value.
//! 2. An offset carries the number of its layout, and each use compares it
//!    with the frame's, in every build.
//! 3. A frame exists only once every value of its layout is made. Its
//!    layout cannot change while it lives, as the frame shares it.
//! 4. A value is [`Stored`]: it does not change while it is shared.
//! 5. A record is called at an offset that its own block made for it.
//!
//! Generated code sees [`Stored`], [`stored!`](crate::stored!) and the views of
//! `views.rs`, which need no `unsafe`. The rest is the engine's.

use std::any::type_name;
use std::marker::PhantomData;
use std::mem::{MaybeUninit, needs_drop};
use std::num::{NonZeroU8, NonZeroU32};
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

mod link;
mod records;
#[cfg(test)]
mod tests;

pub use crate::views::{In, NEVER, Out, Stamped, Time};
pub(crate) use link::{Link, Node};
pub(crate) use records::{Called, Records, Room};

/// The alignment of a block, the most that a value in it may need.
const BLOCK_ALIGN: usize = 16;

/// The most bytes a block may have: an offset is 32 bits.
const BLOCK_LIMIT: u64 = 1 << 32;

/// What a use of an offset on a frame of another layout reports.
const OTHER_LAYOUT: &str = "an offset of one layout was used on a frame of another";

/// A type whose values may lie in the block of a graph's instance.
///
/// The engine implements it for its own types. Generated code has it from
/// [`stored!`](crate::stored!), which checks each field.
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
// SAFETY: it holds nothing.
unsafe impl Stored for () {}
// SAFETY: a time and a `Stored` value.
unsafe impl<T: Stored> Stored for Stamped<T> {}

crate::stored! {
    /// The wake of a node that has a timer. It keeps one in its own struct,
    /// and gives it to the engine in [`Piece::wakes`](crate::Piece::wakes).
    ///
    /// The body asks for a wake with [`at`](Self::at). The engine does the
    /// rest before and after it, so a body cannot forget a step.
    #[derive(Default)]
    pub struct Wakes {
        /// When the node wakes, or `NEVER`.
        pub(crate) pending: i64,
        /// The time of the hint that counts, or `NEVER`. While a wake is
        /// pending, it is not later than that.
        pub(crate) hint: i64,
        /// Whether a wake is due in the evaluation that runs.
        pub(crate) delivered: bool,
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
copied!(Off<T>, Link<T>, OuterOff<T>);

/// The number of a layout. No two layouts of a process have the same.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct LayoutId(NonZeroU32);

impl LayoutId {
    /// A number that no layout has had.
    fn next() -> Self {
        // The engine's one global. No behaviour depends on a layout's number.
        static USED: AtomicU32 = AtomicU32::new(0);
        let used = USED.try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1));
        let next = used.ok().and_then(|used| NonZeroU32::MIN.checked_add(used));
        LayoutId(next.expect("a process makes fewer than 2^32 layouts"))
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

#[cfg_attr(not(test), expect(dead_code, reason = "a nested graph is its user"))]
impl<T: Stored> Off<T> {
    /// The same place, for a reader in a graph `levels` below, 1 or more.
    pub(crate) fn outer(self, levels: NonZeroU8) -> OuterOff<T> {
        OuterOff { levels, off: self }
    }
}

/// Where a `T` lies in the frame of a host, 1 or more levels up. It is a
/// type of its own, so that it cannot be used on the reader's own frame.
#[cfg_attr(not(test), expect(dead_code, reason = "a nested graph is its user"))]
pub(crate) struct OuterOff<T> {
    levels: NonZeroU8,
    off: Off<T>,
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

/// The places of the values in the frames of one graph.
pub(crate) struct Layout {
    id: LayoutId,
    /// The bytes used, at most [`BLOCK_LIMIT`].
    size: u64,
    /// The offset of each value, rising.
    places: Vec<u32>,
    /// The values that need a `drop`, in the same order. Few do, so the
    /// others pay nothing for it.
    drops: Vec<Dropped>,
}

/// The place of `size` bytes, aligned, after the first `used` of a block:
/// where it begins and ends. `None` where it would pass 4 GiB.
fn after(used: u64, size: u64, align: usize) -> Option<(u32, u64)> {
    let at = used.checked_next_multiple_of(align as u64)?;
    let end = at.checked_add(size).filter(|end| *end <= BLOCK_LIMIT)?;
    // It fails for a place of no bytes at 4 GiB.
    Some((u32::try_from(at).ok()?, end))
}

impl Layout {
    /// A layout with no value.
    pub(crate) fn new() -> Self {
        Layout {
            id: LayoutId::next(),
            size: 0,
            places: Vec::new(),
            drops: Vec::new(),
        }
    }

    /// Its number.
    pub(crate) fn id(&self) -> LayoutId {
        self.id
    }

    /// The bytes of a frame.
    pub(crate) fn size(&self) -> u64 {
        self.size
    }

    /// Makes room for the places of `values` more values, and no more.
    pub(crate) fn reserve(&mut self, values: usize) {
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
}

// A block is made of `u128`, for its alignment.
const _: () = assert!(align_of::<u128>() == BLOCK_ALIGN);

/// The memory of one frame, or of the records of a plan. It frees the memory and drops no value.
///
/// It holds the `Box` as a pointer: a `Box` claims its bytes as its own alone,
/// and here the views of a split share them.
struct Block(NonNull<[MaybeUninit<u128>]>);

impl Block {
    /// Memory of `size` bytes, with no value in it.
    fn new(size: u64) -> Self {
        let units = size.div_ceil(size_of::<u128>() as u64);
        let units = usize::try_from(units).expect("the address space holds a block");
        Block(NonNull::from(Box::leak(Box::new_uninit_slice(units))))
    }

    /// The byte at an offset. It is inside the block for an offset below the
    /// size that the block was made with.
    fn at(&self, at: u32) -> *mut u8 {
        self.0.as_ptr().cast::<u8>().wrapping_add(at as usize)
    }

    /// Drops the values of `drops`, last first. If a `drop` panics, the rest
    /// is leaked. Safe where each is a place of this block whose value is
    /// made and nothing uses again.
    unsafe fn drop_values(&self, drops: &[Dropped]) {
        for dropped in drops.iter().rev() {
            // SAFETY: the caller's promise. `drop` is that of the type that
            // was given this place, and each place is met once.
            unsafe { (dropped.drop)(self.at(dropped.at)) }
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
        let next = self.layout.places.get(self.made).copied();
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
            let Layout { places, drops, .. } = &*self.layout;
            // The first place that `make` did not reach. All of them are made
            // where there is none.
            let made = places.get(self.made).map_or(drops.len(), |next| {
                drops.partition_point(|dropped| dropped.at < *next)
            });
            // SAFETY: `make` made these, and no view of them was given.
            unsafe { block.drop_values(&drops[..made]) }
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
            block: Some(Block::new(layout.size)),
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
        unsafe { self.block.drop_values(&self.layout.drops) }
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
    #[cfg_attr(not(test), expect(dead_code, reason = "a nested graph is its user"))]
    host: Option<&'c Lower<'c>>,
}

impl<'c> Lower<'c> {
    /// The output that `link` names. Panics if `link` is of another layout, or
    /// not below the split.
    pub(crate) fn output<T: Stored>(&self, link: Link<T>) -> &'c Stamped<T> {
        assert!(link.layout == self.layout, "{OTHER_LAYOUT}");
        assert!(
            u64::from(link.at) < self.end,
            "a read at or above the split"
        );
        // SAFETY: the link is of the frame's layout, so the made output of a
        // node lies there. The node begins there or lower, so below the
        // split, where another value begins: the output ends below it too.
        // What is written during `'c` is at the split.
        unsafe { &*self.frame.block.at(link.at).cast::<Stamped<T>>() }
    }
}

#[cfg_attr(not(test), expect(dead_code, reason = "a nested graph is its user"))]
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
        // SAFETY: as in `output`, for a whole value.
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
        // SAFETY: a made `T` lies there, as in `Lower::output`. The split holds
        // the frame's exclusive borrow for `'c` and made one `Upper`, which
        // this uses up. Its `Lower` gives nothing at the split or above.
        unsafe { &mut *self.frame.block.at(node.at).cast::<T>() }
    }
}
