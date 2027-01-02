//! Structs, tuples and lists of a fixed length, with their parts in place
//! (TYPE-5, TIME-7, TIME-9).
//!
//! A composite is written as a list of its parts: [`Both`] is one part and the
//! rest, and `()` ends it. A list of a fixed length is a [`Row`]. The same two
//! types hold a plain value, the parts of an output, a node's views of an input
//! and the connections of a graph:
//!
//! ```text
//! struct Quote { bid: f64, ask: f64 }
//! plain value     Both<f64, Both<f64, ()>>
//! output          InPlace<Both<Leaf<f64>, Both<Leaf<f64>, ()>>>
//! input           Group<Both<Leaf<f64>, Both<Leaf<f64>, ()>>>
//! ```
//!
//! An output has a stamp for the whole and one for each [`Leaf`]. A reader of a
//! part has a link to the part itself ([`Wiring::parts`](crate::Wiring::parts)),
//! so nothing is copied and there is no node between. An input holds a link for
//! each leaf, since the parts of a connection may come from several nodes.
//!
//! A whole write ticks every part. A node editing individual parts uses
//! [`Editing`] to keep their history for one evaluation (TIME-7, END-5).

use std::any::Any;
use std::marker::PhantomData;

use crate::memory::{Link, Spot, Stamped, Stored};
use crate::piece::Reader;
use crate::stored::registered;
use crate::views::{In, NEVER, Out, Stamp, Time, Write};
use crate::wiring::{Edges, PartWires, Sources, Wire};

mod entries;
mod forms;
mod nullable;
mod rolled;
mod route;
mod told;
pub use entries::{Described, Edits, EntryParts, Kind, Moved, Names, Taken, lost};
pub use forms::{Form, engine, ordinary};
pub use nullable::{
    NullChange, OrNull, PartsOrNull, all_valid_or_null, forwarded_or_null, given_or_null, is_null,
    null, present, present_forwarded, read_or_null,
};
pub use rolled::Rolled;
pub(crate) use route::Side;
pub use told::{AtomicRecord, Told};

/// FN-3, RUN-4. Give a graph temporary heap storage. Build the wires in
/// this separate frame so an unoptimised caller does not reserve space
/// for every array it passes to a single call.
#[inline(never)]
pub fn stored<T>(make: impl FnOnce() -> T) -> Box<T> {
    Box::new(make())
}

/// A part that readers can have: a value with its stamp.
pub type Leaf<T> = Stamped<T>;

/// One part of a composite, and those after it. As a key it is compared part by part
/// (COLL-11).
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct Both<A, B> {
    /// The part.
    pub first: A,
    /// The parts after it, `()` for none.
    pub rest: B,
}

registered! {
    [A: Stored, B: Stored] Both<A, B> { Self { first, rest } }
}

/// The elements of a list of a fixed length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row<T, const N: usize>(pub [T; N]);

registered! {
    [T: Stored, const N: usize] Row<T, N> { Self(parts) }
}

// By hand: an array has it only up to 32 elements.
impl<T: Default, const N: usize> Default for Row<T, N> {
    fn default() -> Self {
        Row(std::array::from_fn(|_| T::default()))
    }
}

/// The type of an output whose parts lie in place.
pub struct InPlace<P>(pub(crate) P);

registered! {
    @checked [P: Placed] InPlace<P> { Self(parts) }

    // TIME-7, CTRL-13. A whole write publishes every part. Each keeps its own
    // history of the cycle.
    fn prepare_write(&mut self, previous: Option<&Self>, now: Time, _: Write) -> bool {
        self.0.carry(previous.map(|whole| &whole.0), now);
        true
    }

    fn remember_parts(previous: Option<&Self>, edits: &mut Edits) {
        edits.before.resize(P::LEAVES as usize, None);
        P::remember(previous.map(|whole| &whole.0), edits);
    }

    fn parts(whole: Link<Self>, nth: Option<u32>, show: &mut dyn FnMut(u32, &dyn Any)) {
        P::leaves(whole.inside().parts(), nth, show);
    }

    fn into_part(mut self, whole: Link<Self>, part: u32) -> Option<Box<dyn Any + Send + Sync>> {
        self.0.take_leaf(whole.inside().parts(), part)
    }

    // END-4, END-11. The parts go with the whole.
    fn invalidate_children(out: &mut Out<'_, Self>) {
        if out.valid() {
            // This is the whole-only path. Nodes with individual writes
            // also clear the whole through Editing, one leaf at a time.
            let now = out.now();
            let lost = out.was_valid() || out.last == -now;
            // CTRL-13. Transfer even non-cloneable leaves to a moving reader.
            // Carry their cycle baselines into the empty replacement.
            let value = out.inside_saving(|current| {
                let old = std::mem::take(current);
                current.0.carry(Some(&old.0), now);
                old
            });
            value.0.lose(now, lost);
        }
    }
}

// CTRL-13. Whole replacements transfer ownership without copying any leaves.
impl<P: Placed> crate::mesh::Moving for InPlace<P> {}

/// CTRL-13. Editable parts can preserve their values and full stamp history
/// for a moving reader before the first in-place change.
#[doc(hidden)]
pub trait SnapshotParts: Placed {
    /// Copy the current leaves without publishing them.
    fn snapshot_parts(&self) -> Self;
    /// Copy the value of the leaf at the offset `part` alone, where it has one. `at` is
    /// where these parts lie.
    fn snapshot_part(&self, at: Spot<Self>, part: u32) -> Option<Box<dyn Any + Send + Sync>>;
}

impl<T: Stored + Default + crate::mesh::SnapshotField> SnapshotParts for Stamped<T> {
    fn snapshot_parts(&self) -> Self {
        Stamped::with(*self.history(), self.inside().snapshot_field())
    }

    fn snapshot_part(&self, at: Spot<Self>, part: u32) -> Option<Box<dyn Any + Send + Sync>> {
        let held = at.link().offset() == part && self.stamp() > NEVER;
        held.then(|| Box::new(self.inside().snapshot_field()) as _)
    }
}

impl SnapshotParts for () {
    fn snapshot_parts(&self) {}

    fn snapshot_part(&self, _: Spot<Self>, _: u32) -> Option<Box<dyn Any + Send + Sync>> {
        None
    }
}

impl<A: SnapshotParts, B: SnapshotParts> SnapshotParts for Both<A, B> {
    fn snapshot_parts(&self) -> Self {
        Both {
            first: self.first.snapshot_parts(),
            rest: self.rest.snapshot_parts(),
        }
    }

    fn snapshot_part(&self, at: Spot<Self>, part: u32) -> Option<Box<dyn Any + Send + Sync>> {
        match at.side(part) {
            Side::First(at) => self.first.snapshot_part(at, part),
            Side::Rest(at) => self.rest.snapshot_part(at, part),
        }
    }
}

impl<P: SnapshotParts, const N: usize> SnapshotParts for Row<P, N> {
    fn snapshot_parts(&self) -> Self {
        Row(self.0.each_ref().map(SnapshotParts::snapshot_parts))
    }

    fn snapshot_part(&self, at: Spot<Self>, part: u32) -> Option<Box<dyn Any + Send + Sync>> {
        let (nth, at) = at.element(part)?;
        self.0[nth].snapshot_part(at, part)
    }
}

impl<P: SnapshotParts> Out<'_, InPlace<P>> {
    /// CTRL-13. Only an edit of a retained result needs the copy. Where that is one
    /// leaf, the others are not copied.
    pub(crate) fn editing_parts(&mut self) -> &mut P {
        let whole = self.inside_saving_parts(
            |old| InPlace(old.0.snapshot_parts()),
            |old, whole, part| old.0.snapshot_part(whole.inside().parts(), part),
        );
        &mut whole.0
    }
}

impl<P: Placed> InPlace<P> {
    /// The parts of `value`, to be written in one evaluation.
    pub fn of(value: P::Value) -> Self {
        InPlace(P::of(value))
    }
}

impl<P: Placed> Default for InPlace<P> {
    fn default() -> Self {
        InPlace(P::never())
    }
}

/// Publications and losses still standing in this evaluation, one bit per
/// leaf. Never stored in the frame.
#[derive(Default)]
pub(crate) struct Touched {
    /// Those of the leaves up to the generated type limit, with no allocation.
    first: [u64; 16],
    /// Those after them, as far as one was touched: a shape wired by hand can be longer.
    more: Vec<u64>,
}

impl Touched {
    pub(crate) fn set(&mut self, index: usize, changed: bool) {
        let bit = 1 << (index % 64);
        let at = index / 64;
        let word = if at < self.first.len() {
            &mut self.first[at]
        } else {
            let at = at - self.first.len();
            if self.more.len() <= at {
                self.more.resize(at + 1, 0);
            }
            &mut self.more[at]
        };
        if changed {
            *word |= bit;
        } else {
            *word &= !bit;
        }
    }

    pub(crate) fn has(&self, index: usize) -> bool {
        let at = index / 64;
        let word = match at.checked_sub(self.first.len()) {
            None => self.first[at],
            Some(at) => self.more.get(at).copied().unwrap_or(0),
        };
        word & (1 << (index % 64)) != 0
    }

    /// Whether it has any leaf.
    fn any(&self) -> bool {
        self.first.iter().chain(&self.more).any(|word| *word != 0)
    }
}

/// A fixed output during one evaluation. Each leaf saves its old stamp on
/// first use so computed indices can alias (TIME-7, END-5).
pub struct Editing<'a, 'c, P, const N: usize> {
    output: &'a mut Out<'c, InPlace<P>>,
    before: [Option<Stamp>; N],
    touched: &'a mut Touched,
    cleared: Touched,
}

impl<'c, P: EntryParts> Out<'c, InPlace<P>> {
    /// Begin editing the N leaves of this output. Generated shapes have
    /// at most 1024 leaves.
    pub fn edit_parts<'a, const N: usize>(
        &'a mut self,
        cx: &'a mut crate::Cx<'_>,
    ) -> Editing<'a, 'c, P, N> {
        assert!(N == P::LEAVES as usize && N <= 1024);
        Editing {
            output: self,
            before: [None; N],
            cleared: Touched::default(),
            touched: cx.parts.insert(Touched::default()),
        }
    }

    /// TIME-7, END-4. Applies what a composite given on did, in one evaluation: the whole
    /// ticks where a part is published or lost, and has a value while one of them has.
    /// It tells `cx` which parts those are (TIME-3). An evaluation calls it once.
    pub(crate) fn change_parts(&mut self, change: P::Change, cx: &mut crate::Cx<'_>) {
        let now = self.now();
        let mut edits = Edits {
            fixed: Some((None, cx.parts.insert(Touched::default()))),
            ..Edits::default()
        };
        if !self.editing_parts().change(change, now, &mut edits) {
            return;
        }
        if edits.valid {
            self.publish();
        } else {
            self.lose_value();
        }
    }
}

impl<P: EntryParts, const N: usize> Editing<'_, '_, P, N> {
    /// TIME-7. Reads see all writes so far.
    pub fn parts(&self) -> P::Views<'_> {
        P::views(
            Some(&self.output.stored().0),
            In::<()>::gone(self.output.now()),
        )
    }

    /// END-11. Remember explicit invalidations, even of absent fields.
    pub fn clear(&mut self, change: P::Change) {
        P::visit(&change, 0, &mut |index, given| {
            assert!(!given, "invalidate only removes");
            self.cleared.set(index, true);
        });
        self.apply(change);
    }

    /// TIME-7, END-4. Computed indices can resolve to the same place.
    /// Reject the entire write before it restores any invalidated leaf.
    pub fn publish(&mut self, change: P::Change, at: crate::Place) -> Result<(), crate::Fault> {
        if self.cleared.any() {
            let mut denied = false;
            P::visit(&change, 0, &mut |index, given| {
                denied |= given && self.cleared.has(index);
            });
            if denied {
                return Err(crate::Fault::new("value.write_after_invalidate", at));
            }
        }
        self.apply(change);
        Ok(())
    }

    /// END-9. Takes what is too old out of the windows among the parts, before the body
    /// reads or writes them. The whole ticks where a value left one.
    pub fn expire(&mut self) {
        self.apply(P::Change::default());
    }

    /// END-9. Asks for a wake when the next value leaves a window among the parts.
    pub fn exits(&self, wakes: &mut crate::Wakes) {
        wakes.exit_at(self.output.stored().0.next_exit());
    }

    /// END-4, END-5. Losing a part publishes a change while any part
    /// remains. Losing the last one invalidates the whole.
    fn apply(&mut self, change: P::Change) {
        let now = self.output.now();
        let mut edits = Edits {
            fixed: Some((Some(&mut self.before), self.touched)),
            ..Edits::default()
        };
        self.output.editing_parts().change(change, now, &mut edits);
        if !edits.valid {
            self.output.lose_value();
        } else if self.touched.any() {
            self.output.publish();
        } else {
            self.output.take_back();
        }
    }
}

/// A composite as the type of one input. It is wired with the connections of
/// its parts and seen as their views. There is no value of this type.
pub struct Group<P>(PhantomData<fn(P) -> P>);

/// What the parts of a composite are to the engine: a [`Leaf`], a [`Rolled`] window, a
/// [`Both`], a [`Row`], or `()`.
pub trait Placed: Stored + Sized {
    /// How many leaves it has.
    const LEAVES: u32;
    /// The same parts as a plain value.
    type Value;
    /// The connections of its parts in a graph.
    type Wires: Copy;
    /// Where the parts of an input lie.
    #[doc(hidden)]
    type Links: 'static + Send + Sync;
    /// A node's views of the parts of an input.
    type Views<'c>: Seen;

    /// Parts that never had a value.
    #[doc(hidden)]
    fn never() -> Self;
    /// The parts of `value`, not yet published.
    #[doc(hidden)]
    fn of(value: Self::Value) -> Self;
    /// Publishes each part at `now`, with the history of the one before.
    #[doc(hidden)]
    fn carry(&mut self, previous: Option<&Self>, now: Time);
    /// CTRL-13. Save each leaf's stamp on its first write in this walk.
    #[doc(hidden)]
    fn remember(previous: Option<&Self>, edits: &mut Edits);
    /// Takes the value of each part away at `now`. Without `lost` they had none
    /// before the evaluation, and nothing has happened to them (END-5).
    #[doc(hidden)]
    fn lose(&mut self, now: Time, lost: bool);
    /// CTRL-13. Moves the value out of the leaf at the offset `part`, where it has one.
    /// `at` is where these parts lie.
    #[doc(hidden)]
    fn take_leaf(&mut self, at: Spot<Self>, part: u32) -> Option<Box<dyn Any + Send + Sync>>;
    /// Shows one leaf by index or all in order, with offset and link.
    #[doc(hidden)]
    fn leaves(at: Spot<Self>, nth: Option<u32>, show: &mut dyn FnMut(u32, &dyn Any));
    /// The connections of the leaves, each the next one in order.
    #[doc(hidden)]
    fn wires(next: &mut PartWires) -> Self::Wires;

    // The next four are those of an input: see `Inputs`.
    #[doc(hidden)]
    fn wire(wires: Self::Wires, to: &mut Edges<'_>);
    #[doc(hidden)]
    fn link(from: &mut Sources<'_>) -> Self::Links;
    #[doc(hidden)]
    fn view<'c>(links: &Self::Links, reader: Reader<'_, 'c>) -> Self::Views<'c>;
    #[doc(hidden)]
    fn woke(links: &Self::Links, views: &Self::Views<'_>, reader: Reader<'_, '_>) -> bool;
}

impl<T: Stored + Default> Placed for Stamped<T> {
    const LEAVES: u32 = 1;
    type Value = T;
    type Wires = Wire<T>;
    type Links = Link<T>;
    type Views<'c> = In<'c, T>;

    fn never() -> Self {
        Stamped::never(T::default())
    }

    fn of(value: T) -> Self {
        Stamped::never(value)
    }

    fn carry(&mut self, previous: Option<&Self>, now: Time) {
        let before = previous.map_or_else(Stamp::default, |part| *part.history());
        *self.history_mut() = before.changed(now);
    }

    fn remember(previous: Option<&Self>, edits: &mut Edits) {
        edits.remember(previous.map_or_else(Stamp::default, |part| *part.history()));
    }

    fn lose(&mut self, now: Time, lost: bool) {
        *self.history_mut() = if lost {
            self.history().changed(-now)
        } else {
            Stamp::default()
        };
    }

    fn take_leaf(&mut self, at: Spot<Self>, part: u32) -> Option<Box<dyn Any + Send + Sync>> {
        let held = at.link().offset() == part && self.stamp() > NEVER;
        held.then(|| Box::new(std::mem::take(self.inside_mut())) as _)
    }

    fn leaves(at: Spot<Self>, nth: Option<u32>, show: &mut dyn FnMut(u32, &dyn Any)) {
        debug_assert!(nth.is_none_or(|i| i == 0));
        let link = at.link();
        show(link.offset(), &link);
    }

    fn wires(next: &mut PartWires) -> Wire<T> {
        next.next()
    }

    fn wire(wire: Wire<T>, to: &mut Edges<'_>) {
        to.add(wire);
    }

    fn link(from: &mut Sources<'_>) -> Link<T> {
        from.next()
    }

    fn view<'c>(link: &Link<T>, reader: Reader<'_, 'c>) -> In<'c, T> {
        reader.view(*link)
    }

    fn woke(link: &Link<T>, view: &In<'_, T>, reader: Reader<'_, '_>) -> bool {
        reader.woke(*link, *view)
    }
}

/// The end of the parts.
impl Placed for () {
    const LEAVES: u32 = 0;
    type Value = ();
    type Wires = ();
    type Links = ();
    type Views<'c> = ();

    fn never() -> Self {}

    fn of((): ()) -> Self {}

    fn carry(&mut self, _: Option<&Self>, _: Time) {}

    fn remember(_: Option<&Self>, _: &mut Edits) {}

    fn lose(&mut self, _: Time, _: bool) {}

    fn take_leaf(&mut self, _: Spot<Self>, _: u32) -> Option<Box<dyn Any + Send + Sync>> {
        None
    }

    fn leaves(_: Spot<Self>, _: Option<u32>, _: &mut dyn FnMut(u32, &dyn Any)) {}

    fn wires(_: &mut PartWires) -> Self::Wires {}

    fn wire((): (), _: &mut Edges<'_>) {}

    fn link(_: &mut Sources<'_>) -> Self::Links {}

    fn view<'c>((): &(), _: Reader<'_, 'c>) -> Self::Views<'c> {}

    fn woke((): &(), (): &(), _: Reader<'_, '_>) -> bool {
        false
    }
}

impl<A: Placed, B: Placed> Placed for Both<A, B> {
    const LEAVES: u32 = A::LEAVES + B::LEAVES;
    type Value = Both<A::Value, B::Value>;
    type Wires = Both<A::Wires, B::Wires>;
    type Links = Both<A::Links, B::Links>;
    type Views<'c> = Both<A::Views<'c>, B::Views<'c>>;

    fn never() -> Self {
        Both {
            first: A::never(),
            rest: B::never(),
        }
    }

    fn of(value: Self::Value) -> Self {
        Both {
            first: A::of(value.first),
            rest: B::of(value.rest),
        }
    }

    fn carry(&mut self, previous: Option<&Self>, now: Time) {
        self.first.carry(previous.map(|both| &both.first), now);
        self.rest.carry(previous.map(|both| &both.rest), now);
    }

    fn remember(previous: Option<&Self>, edits: &mut Edits) {
        A::remember(previous.map(|both| &both.first), edits);
        B::remember(previous.map(|both| &both.rest), edits);
    }

    fn lose(&mut self, now: Time, lost: bool) {
        self.first.lose(now, lost);
        self.rest.lose(now, lost);
    }

    fn take_leaf(&mut self, at: Spot<Self>, part: u32) -> Option<Box<dyn Any + Send + Sync>> {
        match at.side(part) {
            Side::First(at) => self.first.take_leaf(at, part),
            Side::Rest(at) => self.rest.take_leaf(at, part),
        }
    }

    fn leaves(at: Spot<Self>, nth: Option<u32>, show: &mut dyn FnMut(u32, &dyn Any)) {
        if nth.is_none_or(|i| i < A::LEAVES) {
            A::leaves(at.first(), nth, show);
        }
        if nth.is_none_or(|i| i >= A::LEAVES) {
            B::leaves(at.rest(), nth.map(|i| i - A::LEAVES), show);
        }
    }

    fn wires(next: &mut PartWires) -> Self::Wires {
        Both {
            first: A::wires(next),
            rest: B::wires(next),
        }
    }

    fn wire(wires: Self::Wires, to: &mut Edges<'_>) {
        A::wire(wires.first, to);
        B::wire(wires.rest, to);
    }

    fn link(from: &mut Sources<'_>) -> Self::Links {
        Both {
            first: A::link(from),
            rest: B::link(from),
        }
    }

    fn view<'c>(links: &Self::Links, reader: Reader<'_, 'c>) -> Self::Views<'c> {
        Both {
            first: A::view(&links.first, reader),
            rest: B::view(&links.rest, reader),
        }
    }

    fn woke(links: &Self::Links, views: &Self::Views<'_>, reader: Reader<'_, '_>) -> bool {
        A::woke(&links.first, &views.first, reader) || B::woke(&links.rest, &views.rest, reader)
    }
}

impl<P: Placed, const N: usize> Placed for Row<P, N> {
    const LEAVES: u32 = P::LEAVES * N as u32;
    type Value = Row<P::Value, N>;
    type Wires = [P::Wires; N];
    type Links = [P::Links; N];
    type Views<'c> = [P::Views<'c>; N];

    fn never() -> Self {
        Row(std::array::from_fn(|_| P::never()))
    }

    fn of(value: Self::Value) -> Self {
        Row(value.0.map(P::of))
    }

    fn carry(&mut self, previous: Option<&Self>, now: Time) {
        for (nth, part) in self.0.iter_mut().enumerate() {
            part.carry(previous.map(|row| &row.0[nth]), now);
        }
    }

    fn remember(previous: Option<&Self>, edits: &mut Edits) {
        for nth in 0..N {
            P::remember(previous.map(|row| &row.0[nth]), edits);
        }
    }

    fn lose(&mut self, now: Time, lost: bool) {
        for part in &mut self.0 {
            part.lose(now, lost);
        }
    }

    fn take_leaf(&mut self, at: Spot<Self>, part: u32) -> Option<Box<dyn Any + Send + Sync>> {
        let (nth, at) = at.element(part)?;
        self.0[nth].take_leaf(at, part)
    }

    fn leaves(at: Spot<Self>, nth: Option<u32>, show: &mut dyn FnMut(u32, &dyn Any)) {
        if let Some(i) = nth {
            // TYPE-9. Each element has the same number of leaves.
            P::leaves(at.nth((i / P::LEAVES) as usize), Some(i % P::LEAVES), show);
        } else {
            for i in 0..N {
                P::leaves(at.nth(i), None, show);
            }
        }
    }

    fn wires(next: &mut PartWires) -> Self::Wires {
        std::array::from_fn(|_| P::wires(next))
    }

    fn wire(wires: Self::Wires, to: &mut Edges<'_>) {
        for wire in wires {
            P::wire(wire, to);
        }
    }

    fn link(from: &mut Sources<'_>) -> Self::Links {
        std::array::from_fn(|_| P::link(from))
    }

    fn view<'c>(links: &Self::Links, reader: Reader<'_, 'c>) -> Self::Views<'c> {
        std::array::from_fn(|nth| P::view(&links[nth], reader))
    }

    fn woke(links: &Self::Links, views: &Self::Views<'_>, reader: Reader<'_, '_>) -> bool {
        let mut parts = links.iter().zip(views);
        parts.any(|(links, views)| P::woke(links, views, reader))
    }
}

/// What a node asks of an input, whether that has parts or not (TIME-9).
pub trait Seen: Copy {
    /// Whether it has a value: of a composite, whether any part has.
    fn valid(&self) -> bool;
    /// END-3, END-4: a change publishes only while the endpoint is valid.
    fn modified(&self) -> bool {
        self.changed() && self.valid()
    }
    /// A publication or loss at any depth, including the last loss of
    /// an inner composite whose parent still has a value.
    fn changed(&self) -> bool;
    /// Whether each part has a value by its own `valid`, one level deep. An optional
    /// one is not asked.
    fn all_valid(&self) -> bool;
    /// TIME-9. Whether `all_valid` of the parent holds as far as this part goes.
    #[doc(hidden)]
    fn admitted(&self) -> bool {
        self.valid()
    }
    /// TIME-1. Whether it can be read whole: it is valid, and so is each part at any
    /// depth but an optional one.
    #[doc(hidden)]
    fn complete(&self) -> bool {
        self.admitted()
    }
    /// The same of the parts after another one, which need not be valid themselves.
    #[doc(hidden)]
    fn rest_complete(&self) -> bool {
        self.complete()
    }
}

impl<T: Stored> Seen for In<'_, T> {
    fn valid(&self) -> bool {
        In::valid(*self)
    }

    fn modified(&self) -> bool {
        In::modified(*self)
    }

    fn changed(&self) -> bool {
        In::modified(*self) || In::lost(*self)
    }

    // END-9. That of a window asks for its minimum, and its parent's only for a value.
    fn all_valid(&self) -> bool {
        In::value(*self).is_some_and(T::readable)
    }

    fn admitted(&self) -> bool {
        T::OPTIONAL || In::valid(*self)
    }

    fn complete(&self) -> bool {
        In::value(*self).map_or(T::OPTIONAL, T::readable)
    }
}

/// The end of the parts asks for nothing and has nothing.
impl Seen for () {
    fn valid(&self) -> bool {
        false
    }

    fn changed(&self) -> bool {
        false
    }

    fn all_valid(&self) -> bool {
        true
    }

    fn complete(&self) -> bool {
        true
    }
}

impl<A: Seen, B: Seen> Seen for Both<A, B> {
    fn valid(&self) -> bool {
        self.first.valid() || self.rest.valid()
    }

    fn changed(&self) -> bool {
        self.first.changed() || self.rest.changed()
    }

    fn all_valid(&self) -> bool {
        self.first.admitted() && self.rest.all_valid()
    }

    fn complete(&self) -> bool {
        self.rest_complete() && self.valid()
    }

    fn rest_complete(&self) -> bool {
        self.first.complete() && self.rest.rest_complete()
    }
}

impl<A: Seen, const N: usize> Seen for [A; N] {
    fn valid(&self) -> bool {
        self.iter().any(A::valid)
    }

    fn changed(&self) -> bool {
        self.iter().any(A::changed)
    }

    fn all_valid(&self) -> bool {
        self.iter().all(A::admitted)
    }

    fn complete(&self) -> bool {
        self.iter().all(A::complete) && self.valid()
    }
}

/// `valid(input)` (TIME-9).
pub fn valid(input: &impl Seen) -> bool {
    input.valid()
}

/// `modified(input)` (TIME-9).
pub fn modified(input: &impl Seen) -> bool {
    input.modified()
}

/// `all_valid(input)` (TIME-9). That of one that is not valid is false, also where each
/// of its parts is optional.
pub fn all_valid(input: &impl Seen) -> bool {
    input.all_valid() && input.valid()
}

/// TIME-1, TIME-9. The read of `part`, a nullable part of `parent`. One that is not valid
/// is null where `all_valid` of the parent admits it, and `None` where nothing does. This is
/// for a read that a guard admits: any other takes the value of the part alone.
pub fn optional<T: Stored + Clone>(
    parent: &impl Seen,
    part: In<'_, Option<T>>,
) -> Option<Option<T>> {
    let held = part.value().cloned();
    held.or_else(|| all_valid(parent).then_some(None))
}

/// EXPR-7. The element at `index`, from the end where that is below zero, or
/// `None` where the list has none there.
pub fn position<T: Copy>(parts: &[T], index: i64) -> Option<T> {
    parts.get(place_of(parts.len(), index)?).copied()
}

/// The first `N` elements of an ordinary list, for a local of a fixed length. Panics
/// if it has fewer.
pub fn row<T: Clone, const N: usize>(list: &[T]) -> Row<T, N> {
    Row(std::array::from_fn(|nth| list[nth].clone()))
}

/// EXPR-17. The connections that the passes of a loop gave, as those of a list of this
/// length. Panics if there are not as many.
pub fn collected<T, const N: usize>(parts: Vec<T>) -> [T; N] {
    let parts = <[T; N]>::try_from(parts).ok();
    parts.expect("the loop has a pass for each position")
}

/// EXPR-7. The place of `index` in a list of this length, counted in the same way.
pub fn place_of(length: usize, index: i64) -> Option<usize> {
    let at = if index < 0 {
        index.checked_add(i64::try_from(length).ok()?)?
    } else {
        index
    };
    usize::try_from(at).ok().filter(|at| *at < length)
}

/// TYPE-16f. The place of `position` in the change of a tuple or a list of this length, or
/// `None` where it has none there. It counts from the start alone.
pub fn slot(length: usize, position: i64) -> Option<usize> {
    usize::try_from(position).ok().filter(|at| *at < length)
}

/// END-3. What an input of these parts published in this cycle, or `None` where it
/// published nothing: no part changed, or none has a value any more.
pub fn delta<P: EntryParts>(input: &P::Views<'_>) -> Option<P::Change> {
    modified(input).then(|| P::moved(input))
}

registered! {
    [T: Stored] Moved<T> { Self::Kept, Self::Given(value), Self::Lost }
}

/// TST-5, TST-16. A publication of a fixed composite has a change and, when
/// every leaf is valid, a whole value. An expectation has just one of the two.
pub struct PartsRecord<P: EntryParts, D> {
    change: Option<P::Change>,
    held: Option<P::Value>,
    // TYPE-16i. A silent leaf can be held or absent in a partial result.
    valid: Vec<bool>,
    names: PhantomData<fn(D) -> D>,
}

registered! {
    [P: EntryParts, D: Described] PartsRecord<P, D> { Self { change, held, valid, names } }
}

// Deriving these would require the descriptors themselves to be Clone and Default.
impl<P: EntryParts, D> Clone for PartsRecord<P, D> {
    fn clone(&self) -> Self {
        Self {
            change: self.change.clone(),
            held: self.held.clone(),
            valid: self.valid.clone(),
            names: PhantomData,
        }
    }
}

impl<P: EntryParts, D> Default for PartsRecord<P, D> {
    fn default() -> Self {
        Self {
            change: None,
            held: None,
            valid: Vec::new(),
            names: PhantomData,
        }
    }
}

impl<P: EntryParts, D: Described> PartsRecord<P, D> {
    /// Record the leaf stamps while the cycle's views are available (TST-16).
    fn observed(parts: &P::Views<'_>) -> Self {
        let held = P::read(parts);
        let change = P::moved(parts);
        // TYPE-16i. An optional part can lose its value while the whole keeps one.
        let mut partial = held.is_none();
        P::visit(&change, 0, &mut |_, given| partial |= !given);
        let valid = if partial {
            let mut bits = Vec::with_capacity(P::LEAVES as usize);
            P::validity(parts, &mut bits);
            bits
        } else {
            Vec::new()
        };
        Self {
            change: Some(change),
            held,
            valid,
            names: PhantomData,
        }
    }

    /// Expect the value held at the end of the cycle.
    pub fn whole(value: P::Value) -> Self {
        Self {
            held: Some(value),
            ..Self::default()
        }
    }

    /// Expect the exact change in this cycle.
    pub fn delta(change: P::Change) -> Self {
        Self {
            change: Some(change),
            ..Self::default()
        }
    }

    /// The publication without the whole value: all that a comparison of two recordings
    /// reads (TST-16).
    pub fn change_alone(&self) -> Self {
        Self {
            change: self.change.clone(),
            held: None,
            valid: self.valid.clone(),
            names: PhantomData,
        }
    }

    /// Whether the publication meets the written expectation, each number `within`
    /// the tolerance (TST-4).
    pub fn meets(&self, expected: &Self, within: &mut crate::Tolerance) -> bool {
        if let Some(change) = &expected.change {
            let seen = self.change.as_ref();
            seen.is_some_and(|seen| P::close_change(seen, change, D::NAMES, within))
        } else if let Some(held) = &expected.held {
            let seen = self.held.as_ref();
            seen.is_some_and(|seen| seen.near(held, D::NAMES, within))
        } else {
            self.held.is_none()
        }
    }

    /// The trace text, omitting a whole that cannot be read (TIME-1).
    pub fn to_text(&self) -> String {
        match self.texts() {
            (Some(change), held) => crate::collections::holding(change, held),
            (None, held) => held.unwrap_or_default(),
        }
    }

    /// The text of the change, and that of the whole, where each is there.
    fn texts(&self) -> (Option<String>, Option<String>) {
        let held = self.held.as_ref().map(|value| value.told(D::NAMES));
        let change = self.change.as_ref().map(|change| {
            match P::describe_change(change, D::NAMES, true, &self.valid) {
                Moved::Given(text) => text,
                _ => format!("delta<{}>()", D::NAMES.ty),
            }
        });
        (change, held)
    }

    /// CEVAL-4. Observe all the result wires together at recorder rank.
    pub fn record(wiring: &mut crate::Wiring, wires: P::Wires) {
        record::<Self>(wiring, wires);
    }
}

/// The record of a result that has parts, made of the views of these.
trait Observed: Stored + Default {
    /// The parts of the result.
    type Parts: Placed;

    /// What they published in this cycle (TST-16).
    fn observed(views: &<Self::Parts as Placed>::Views<'_>) -> Self;
}

impl<P: EntryParts, D: Described> Observed for PartsRecord<P, D> {
    type Parts = P;

    fn observed(views: &P::Views<'_>) -> Self {
        Self::observed(views)
    }
}

/// Adds the node that records the parts `wires` as an `R`, and gives that as the result.
fn record<R: Observed>(wiring: &mut crate::Wiring, wires: <R::Parts as Placed>::Wires) {
    let result = wiring.node::<RecordParts<R>>((), (wires,));
    wiring.result(result);
}

struct RecordParts<R>(PhantomData<fn(R) -> R>);

registered! {
    [R: 'static] RecordParts<R> { Self(marker) }
}

impl<R: Observed> crate::Piece for RecordParts<R> {
    const DESC: &'static crate::NodeDesc = &crate::NodeDesc {
        name: "record",
        at: crate::Place {
            file: file!(),
            line: line!(),
        },
    };
    type Consts = ();
    type In = (Group<R::Parts>,);
    type Out = R;

    fn init(_: &()) -> Result<Self, crate::Fault> {
        Ok(Self(PhantomData))
    }

    fn run(
        &mut self,
        _: &(),
        (parts,): (<R::Parts as Placed>::Views<'_>,),
        out: &mut Out<'_, R>,
        _: &mut crate::Cx<'_>,
    ) -> Result<(), crate::Fault> {
        if parts.modified() {
            out.write(R::observed(&parts));
        }
        Ok(())
    }
}

/// The parts go with the whole on each walk of a cycle.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::composites::{Quote, quote};

    type Place = Stamped<InPlace<Quote>>;

    /// CTRL-13. Member 1 edits both fields before the reader moves to 2.
    /// The previous quote had a bid and no ask.
    #[test]
    fn moving_reader_keeps_the_quote_before_edits() {
        use crate::common::composites::PartialQuote;
        use crate::mesh::{InstanceKey, moving_reader};

        let id = InstanceKey::default();
        let mut host = moving_reader(|_: &InPlace<Quote>, old| {
            old.map_or(0, |q| {
                assert_eq!(q.0.first.stamp(), 1);
                assert_eq!(q.0.rest.first.stamp(), crate::NEVER);
                *q.0.first.inside()
            })
        });
        for updates in [vec![(0, 3_i64), (1, 30)], vec![(0, 5)]] {
            host.wire(
                |w, _| {
                    let bid = w.replay(updates);
                    w.node::<PartialQuote>((), (bid,))
                },
                |_| InPlace::default(),
            );
        }
        host.cycle(1).unwrap();
        assert_eq!(host.cycle(2).unwrap().retained, 1);
        assert_eq!(host.read::<i64>(id, &0), Some((2, Some(&3))));
        let (_, current) = host.read::<InPlace<Quote>>(id, &1).unwrap();
        let parts = &current.unwrap().0;
        assert_eq!(*parts.first.inside(), 30);
        assert_eq!(parts.rest.first.stamp(), 2);
        host.end().unwrap();
    }

    /// Writes a quote, takes it away, or both, in one evaluation at `now`.
    fn evaluate(place: &mut Place, now: Time, writes: bool, invalidates: bool) {
        let mut out = Out::new(place, now);
        if writes {
            out.write(InPlace::of(quote(1, 2)));
        }
        if invalidates {
            out.invalidate();
        }
    }

    /// What the reader of the whole and that of each part find at `now`: whether it
    /// has a value, whether it lost one, and whether it held one before the cycle.
    fn seen(place: &Place, now: Time) -> [bool; 3] {
        fn of<T>(view: In<'_, T>) -> [bool; 3] {
            [view.valid(), view.lost(), view.held_before()]
        }
        let whole = of(In::new(place, now));
        let parts = &place.inside().0;
        assert_eq!(of(In::new(&parts.first, now)), whole);
        assert_eq!(of(In::new(&parts.rest.first, now)), whole);
        whole
    }

    /// END-3, END-4: the last loss of an inner list still changes its
    /// enclosing struct, even when the remaining field is silent.
    #[test]
    fn a_loss_ticks_only_the_parents_that_stay_valid() {
        let mut place = Stamped::never(8_i64);
        Out::new(&mut place, 1).write(8);
        let held = In::new(&place, 2);
        let lost = In::gone(2);
        assert!(!modified(&[lost]));
        assert!(modified(&[held, lost]));
        let pair = Both {
            first: held,
            rest: Both {
                first: [lost],
                rest: (),
            },
        };
        assert!(modified(&pair));
        assert!(!modified(&[held, In::absent()]));
    }

    /// TYPE-16i, TST-16. The same loss either updates the inner tuple or
    /// removes it, depending on whether its quiet sibling still holds a value.
    #[test]
    fn a_nested_loss_keeps_a_valid_child() {
        const NUMBER: Names = Names {
            ty: "i64",
            kind: Kind::Scalar,
            parts: &[],
        };
        const PAIR: Names = Names {
            ty: "tuple<i64, i64>",
            kind: Kind::Tuple,
            parts: &[("", NUMBER), ("", NUMBER)],
        };
        struct Pairs;
        impl Described for Pairs {
            const NAMES: &'static Names = &Names {
                ty: "list<tuple<i64, i64>, 2>",
                kind: Kind::List,
                parts: &[("", PAIR)],
            };
        }
        type Record = PartsRecord<Row<Quote, 2>, Pairs>;
        let mut bid = Stamped::never(0_i64);
        let mut ask = Stamped::never(0_i64);
        Out::new(&mut bid, 1).write(1);
        Out::new(&mut ask, 1).write(2);
        Out::new(&mut bid, 2).invalidate();
        let lost = In::new(&bid, 2);
        let held = In::new(&ask, 2);
        let pair = |first, second| Both {
            first,
            rest: Both {
                first: second,
                rest: (),
            },
        };
        let quiet = pair(held, held);
        let partial = Record::observed(&[quiet, pair(lost, held)]);
        // FMT-5. A tuple with only removals has no updated property.
        assert_eq!(
            partial.to_text(),
            "delta<list<tuple<i64, i64>, 2>>(updated: {1: delta<tuple<i64, i64>>(removed: {0,})})"
        );
        let removed = Record::observed(&[quiet, pair(lost, In::absent())]);
        assert_eq!(
            removed.to_text(),
            "delta<list<tuple<i64, i64>, 2>>(removed: {1,})"
        );
    }

    /// TIME-7, END-4. An invalidation also guards an absent field.
    /// Reject a whole write before it can change even the first field.
    #[test]
    fn a_cleared_ask_blocks_replacement_but_allows_a_bid() {
        let mut place = Place::never(InPlace::default());
        let mut cx = crate::Cx::ending(1);
        let mut out = Out::new(&mut place, 1);
        let mut edit = out.edit_parts::<2>(&mut cx);
        let at = crate::Place {
            file: file!(),
            line: line!(),
        };
        edit.clear(Both {
            first: Moved::Kept,
            rest: Both {
                first: Moved::Lost,
                rest: (),
            },
        });
        let change = Quote::given(quote(3, 4));
        assert_eq!(
            edit.publish(change, at).unwrap_err().code,
            "value.write_after_invalidate"
        );
        assert!(!valid(&edit.parts()));
        edit.publish(
            Both {
                first: Moved::Given(5),
                rest: Both::default(),
            },
            at,
        )
        .unwrap();
        assert_eq!(edit.parts().first.value(), Some(&5));
        assert!(!edit.parts().rest.first.valid());
    }

    /// END-5, CTRL-13. A walk can lose an earlier walk's field. Giving
    /// and clearing the same absent field on a third walk adds no news.
    #[test]
    fn cancellation_restores_the_previous_walks_loss() {
        let mut place = Place::never(InPlace::default());
        evaluate(&mut place, 1, true, false);
        let mut cx = crate::Cx::ending(1);
        let clear = || Both {
            first: Moved::Lost,
            rest: Both::default(),
        };
        Out::new(&mut place, 1)
            .edit_parts::<2>(&mut cx)
            .clear(clear());
        let mut out = Out::new(&mut place, 1);
        let mut edit = out.edit_parts::<2>(&mut cx);
        edit.apply(Both {
            first: Moved::Given(7),
            rest: Both::default(),
        });
        edit.clear(clear());
        assert!(edit.parts().first.lost());
        assert!(!edit.parts().rest.first.lost());
        assert!(!out.changed());
        assert!(!cx.parts.unwrap().has(0));
    }

    /// END-3, TYPE-16i. A part with parts that lost its last value takes all of itself away
    /// where the change is applied, also what the input never held. A part that keeps a
    /// value loses only what it lost.
    #[test]
    fn a_lost_part_takes_what_it_never_held() {
        // `struct Tagged { pair: Quote, tag: i64 }`
        type Tagged = Both<Quote, Both<Leaf<i64>, ()>>;
        type Change = <Tagged as EntryParts>::Change;
        const AT: crate::Place = crate::Place {
            file: "m.hgl",
            line: 1,
        };
        let change = |bid, ask, tag| -> Change {
            let rest = Both {
                first: ask,
                rest: (),
            };
            let pair = Both { first: bid, rest };
            let rest = Both {
                first: tag,
                rest: (),
            };
            Both { first: pair, rest }
        };
        let write = |place: &mut Stamped<InPlace<Tagged>>, now, change| {
            let mut cx = crate::Cx::ending(now);
            let mut out = Out::new(place, now);
            let mut edit = out.edit_parts::<3>(&mut cx);
            edit.publish(change, AT).unwrap();
            let parts = edit.parts();
            let held = [parts.first.first.valid(), parts.first.rest.first.valid()];
            (
                held,
                delta::<Tagged>(&parts).unwrap(),
                Tagged::forwarded(&parts),
            )
        };
        let given = |value: i64| Moved::Given(value);
        let (kept, lost) = (|| Moved::Kept, || Moved::Lost);
        let mut input = Stamped::never(InPlace::default());
        let mut output = Stamped::never(InPlace::default());
        write(&mut input, 1, change(given(1), kept(), given(3)));
        write(&mut output, 1, change(given(1), given(2), given(3)));
        let pair = change(lost(), kept(), kept());
        let (_, passed, forwarded) = write(&mut input, 2, pair);
        let whole = change(lost(), lost(), kept());
        assert_eq!((&passed, &forwarded), (&whole, &whole));
        assert_eq!(write(&mut output, 2, passed).0, [false, false]);

        write(&mut input, 3, change(given(1), given(2), kept()));
        let one = change(lost(), kept(), kept());
        let seen = write(&mut input, 4, one.clone());
        assert_eq!(seen, ([false, true], one.clone(), one));
    }

    /// END-4, END-5, CTRL-13. A second walk can lose what the first one gave.
    #[test]
    fn a_later_walk_takes_the_parts_away() {
        let mut place = Place::never(InPlace::default());
        evaluate(&mut place, 1, true, false);
        assert_eq!(seen(&place, 1), [true, false, false]);
        evaluate(&mut place, 1, false, true);
        assert_eq!(seen(&place, 1), [false, true, false]);
    }

    /// END-5. What one evaluation gives and takes away has not happened.
    #[test]
    fn a_value_of_one_evaluation_alone_is_no_loss() {
        let mut place = Place::never(InPlace::default());
        evaluate(&mut place, 1, true, true);
        assert_eq!(seen(&place, 1), [false, false, false]);
    }

    /// CTRL-13. A loss of the first walk stands after a second one that gives and
    /// takes away.
    #[test]
    fn an_earlier_loss_stands() {
        let mut place = Place::never(InPlace::default());
        evaluate(&mut place, 1, true, false);
        evaluate(&mut place, 2, false, true);
        assert_eq!(seen(&place, 2), [false, true, true]);
        evaluate(&mut place, 2, true, true);
        assert_eq!(seen(&place, 2), [false, true, true]);
    }
}

/// TYPE-5, TYPE-9. Planning all positions visits one link per request,
/// including rows of nested pairs. Selection uses the same leaf order.
#[cfg(test)]
#[test]
fn indexed_row_leaves() {
    use crate::memory::{Layout, Node};
    type Pair = Both<Leaf<i64>, Leaf<i64>>;
    type List = Row<Pair, 128>;
    let mut layout = Layout::new(crate::Settings::default());
    let at = layout.place::<Node<InPlace<List>, ()>>().link();
    let list = List::of(Row(std::array::from_fn(|i| Both {
        first: 2 * i as i64,
        rest: 2 * i as i64 + 1,
    })));
    let mut offsets = Vec::new();
    InPlace::parts(at, None, &mut |offset, _| offsets.push(offset));
    assert_eq!(offsets.len(), 256);
    let mut visits = 0;
    for i in 0..256 {
        InPlace::parts(at, Some(i), &mut |offset, _| {
            visits += 1;
            assert_eq!(offset, offsets[i as usize]);
        });
        let leaf = list.leaf(i).unwrap().downcast_ref::<Leaf<i64>>().unwrap();
        assert_eq!(*leaf.inside(), i as i64);
    }
    assert_eq!(visits, 256);
}
