//! A value with its stamp, and the views through which a node reads an input
//! and writes its output. They are references to one value and a time: where
//! the value lies is the business of [`memory`](crate::memory).

use std::any::Any;
use std::ops::{Deref, DerefMut};

use crate::memory::{Link, Stored};
use crate::refs::To;
use crate::stored::registered;

/// A time of the engine, in microseconds. 0 is [`NEVER`].
pub type Time = i64;

/// The time of what has not happened: core's `never`.
pub const NEVER: Time = 0;

/// TIME-7, END-5. Which evaluation a whole write belongs to. A node
/// knows whether it wrote already. A dictionary can interleave edits of
/// many entries, so each entry compares the table's evaluation number.
#[doc(hidden)]
#[derive(Clone, Copy)]
pub enum Write {
    /// First write to the output in this evaluation.
    First,
    /// Another write to this output in the same evaluation.
    Again,
    /// A write to a dictionary entry at this table revision.
    Entry(u64),
}

/// CTRL-13. The low bit says the place was empty before the cycle of
/// this change. Even FOREVER fits with a bit to spare.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub(crate) struct Stamp(Time);

registered! {
    [] Stamp { Self(word) }
}

impl Default for Stamp {
    /// That of a place that never had a value.
    fn default() -> Self {
        Self(NEVER)
    }
}

impl Stamp {
    #[inline]
    fn new(time: Time, held: bool) -> Self {
        Self((time << 1) | Time::from(!held))
    }

    #[inline]
    pub(crate) fn time(self) -> Time {
        // A signed right shift keeps a loss negative, even with the bit set.
        self.0 >> 1
    }

    #[inline]
    fn held(self) -> bool {
        self.0 & 1 == 0
    }

    #[inline]
    pub(crate) fn held_before(self, now: Time) -> bool {
        if self.time().abs() == now {
            self.held()
        } else {
            self.time() > NEVER
        }
    }

    /// A later walk can even lose the first walk's publication. Carry the
    /// same history through both signs of the time (END-4, CTRL-13).
    #[inline]
    pub(crate) fn changed(self, time: Time) -> Self {
        Self::new(time, self.held_before(time.abs()))
    }
}

/// CTRL-13. The leaves of a dictionary's entry on a later walk of one cycle, in their
/// order: `Some` for each that this walk edited. `None` in place of the list where the
/// stamps say as much.
pub(crate) type Edited<'c> = Option<&'c [Option<Stamp>]>;

/// A value and its stamp, the time of its last change of state.
///
/// Above 0, it is valid and was published then. Below 0, it lost its value
/// at that time, negated. At 0, it never had one.
#[repr(C)]
pub struct Stamped<T> {
    stamp: Stamp,
    value: T,
}

registered! {
    [T: Stored] Stamped<T> { Self { stamp, value } }
}

impl Stamped<()> {
    /// The resolver saves only the designation time for the stop hook (END-6).
    pub(crate) fn replace_stamp(&mut self, stamp: Time) {
        self.stamp = self.stamp.changed(stamp);
    }
}

impl<T> Stamped<T> {
    /// Where the value lies in it.
    pub(crate) const VALUE: usize = std::mem::offset_of!(Self, value);

    /// A place that never had a value. Its memory holds `placeholder`, which
    /// no view shows.
    pub const fn never(placeholder: T) -> Self {
        Stamped {
            stamp: Stamp(NEVER),
            value: placeholder,
        }
    }

    /// A place whose value counts from the next change of its stamp.
    pub(crate) fn with(stamp: Stamp, value: T) -> Self {
        Stamped { stamp, value }
    }

    pub(crate) fn stamp(&self) -> Time {
        self.stamp.time()
    }

    /// The stamp with its history, to carry it or to change it.
    pub(crate) fn history(&self) -> &Stamp {
        &self.stamp
    }

    pub(crate) fn history_mut(&mut self) -> &mut Stamp {
        &mut self.stamp
    }

    /// END-6, CTRL-13. The resolver may have moved since the last request.
    /// Lend its time with the request's validity on entry to *this* cycle.
    pub(crate) fn lend_stamp(&mut self, stamp: Time, now: Time) -> Stamp {
        let lent = Stamp::new(stamp, self.stamp.held_before(now));
        std::mem::replace(&mut self.stamp, lent)
    }

    /// Restore both the request time and its original cycle's history.
    pub(crate) fn restore_stamp(&mut self, request: Stamp) {
        self.stamp = request;
    }

    /// What lies there, valid or not. Only the engine sees it.
    pub(crate) fn inside(&self) -> &T {
        &self.value
    }

    pub(crate) fn inside_mut(&mut self) -> &mut T {
        &mut self.value
    }
}

/// A node's view of an input. Only the engine makes it.
///
/// It says nothing of where the value lies: that may be the reader's own
/// graph or another one.
pub struct In<'c, T> {
    /// `None` for the entry of a key that its dictionary has not.
    place: Option<&'c Stamped<T>>,
    /// The time of the cycle. Without a place it is that only where the entry
    /// left in this cycle, negated if it had no value, and `NEVER` where there was
    /// none before either.
    now: Time,
    /// Where the place lies outside the reader's graph, the time when that graph
    /// started: the first that it saw of a value from before (CTRL-2). `NEVER`
    /// for a place in the reader's own graph. Negated when an earlier
    /// walk at the start time could already have given it a value.
    /// Its low bit carries the outside input's history for this cycle,
    /// including where a split port no longer has a place (CTRL-13).
    started: Stamp,
}

// By hand: `derive` would ask that `T` has them.
impl<T> Clone for In<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for In<'_, T> {}

impl<'c, T> In<'c, T> {
    /// The view of `place` in the cycle at `now`, which is above 0.
    pub(crate) fn new(place: &'c Stamped<T>, now: Time) -> Self {
        debug_assert!(now > NEVER, "a cycle's time is above 0");
        In {
            place: Some(place),
            now,
            started: Stamp(NEVER),
        }
    }

    /// The view of a place outside, for a reader whose graph started at
    /// `started`. In that cycle it held nothing before, so what is valid is
    /// modified. Later it still counts from there (CTRL-2, END-6).
    pub(crate) fn outside(place: &'c Stamped<T>, now: Time, started: Time) -> Self {
        In::new(place, now).for_reader(started, place.stamp.held_before(now))
    }

    /// The view of an entry that left its dictionary in the cycle at `now`.
    pub(crate) fn gone(now: Time) -> Self {
        In {
            place: None,
            now,
            started: Stamp(NEVER),
        }
    }

    /// The host supplies the history of a split port, whose place can
    /// be replaced or lost entirely. Whole inputs use their own stamp.
    pub(crate) fn for_reader(mut self, started: Time, before: bool) -> Self {
        self.started = Stamp::new(started, before);
        self
    }

    /// The view of an entry that left in the cycle at `now` and had no value. That is
    /// no loss (END-5), but [news](Self::news) of keys.
    pub(crate) fn left(now: Time) -> Self {
        In::gone(-now)
    }

    /// The view of an entry that is not there and was not before.
    pub(crate) fn absent() -> Self {
        In::gone(NEVER)
    }

    /// The value, or `None` where it is not valid.
    pub fn value(self) -> Option<&'c T> {
        let place = self.place.filter(|place| place.stamp() > NEVER)?;
        Some(&place.value)
    }

    /// Whether it has a value.
    pub fn valid(self) -> bool {
        self.place.is_some_and(|place| place.stamp() > NEVER)
    }

    /// Whether this reader held a value before the cycle's first walk
    /// (CTRL-13). A reader starting in this cycle held nothing (CTRL-2).
    pub fn held_before(self) -> bool {
        if self.started.time() == NEVER {
            self.place
                .is_some_and(|place| place.stamp.held_before(self.now))
        } else {
            !self.first_seen() && self.started.held()
        }
    }

    /// Whether it was published in this cycle, or is new to a graph that
    /// started in it (CTRL-2). The loss of its value is no publication (END-4).
    pub fn modified(self) -> bool {
        self.last_modified() == Some(self.now)
    }

    /// Whether it lost its value in this cycle, which wakes a reader (END-4).
    pub fn lost(self) -> bool {
        let lost = |place: &Stamped<T>| place.stamp() == -self.now;
        self.now > NEVER && self.started.time() != self.now && self.place.is_none_or(lost)
    }

    /// When it was last published, or `None` where it is not valid (END-6). What
    /// was published outside before the reader's graph started counts from that
    /// start on, in later cycles too (CTRL-2).
    pub fn last_modified(self) -> Option<Time> {
        let stamp = self.place?.stamp();
        (stamp > NEVER).then(|| stamp.max(self.started.time().abs()))
    }

    /// Whether this is outside, and the reader's graph started in this cycle.
    pub(crate) fn first_seen(self) -> bool {
        self.started.time().abs() == self.now
    }

    /// What lies there, valid or not. Only the engine sees it.
    pub(crate) fn place(self) -> Option<&'c Stamped<T>> {
        self.place
    }

    /// The view that the same reader has of a part.
    pub(crate) fn part<U>(self, part: &'c Stamped<U>) -> In<'c, U> {
        // A part has its own history, even when its parent is a split.
        In::outside(part, self.now, self.started.time())
    }

    /// The time of the cycle, where there is a place.
    pub(crate) fn now(self) -> Time {
        self.now
    }
}

/// What a reader finds changed at an input. It is `pub` only because `Endpoint` names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    /// Nothing.
    None,
    /// Only keys came or went that have no value. This wakes a `map` over the
    /// dictionary, and no other reader (MAP-10).
    Keys,
    /// It was published, or lost its value.
    Value,
}

impl<T: Stored> In<'_, T> {
    /// What changed here in this cycle.
    pub(crate) fn news(self) -> News {
        if self.modified() || self.lost() {
            return News::Value;
        }
        let Some(place) = self.place else {
            // It left with its keys: see `left`.
            return if self.now < NEVER {
                News::Keys
            } else {
                News::None
            };
        };
        let keys = place.value.keys_at();
        if keys != NEVER && (keys == self.now || self.first_seen()) {
            News::Keys
        } else {
            News::None
        }
    }
}

// MESH-5, CTRL-13. Only a selected endpoint needs to save the
// displaced value. Erase its type at setup so write stays generic.
struct Retain<'a, T> {
    mesh: &'a dyn crate::mesh::Access,
    /// TYPE-5. Where the output lies, and the offset of the part of it that is the
    /// result. `None` where the result is the whole output.
    part: Option<(Link<T>, u32)>,
    save: fn(&Self, T),
    edit: fn(&Self, &T, Time),
}

/// A node's view of its output in one evaluation. Only the engine makes it.
///
/// A write stamps the place at once. The view keeps the stamp it found, so
/// that the evaluation as a whole reports its net change (END-5). The entries of
/// a dictionary are stamped as the evaluation [ends](Evaluation).
pub struct Out<'c, T> {
    place: &'c mut Stamped<T>,
    now: Time,
    entry: Stamp,
    retain: Option<Retain<'c, T>>,
    /// END-6. For a reference the resolver stamps its designation, while
    /// `entry` tracks the request that wakes the resolver.
    pub(crate) last: Time,
    changed: bool,
    /// Whether the evaluation changed only keys that have no value (MAP-10), where
    /// `changed` says no.
    pub(crate) keyed: bool,
    /// TYPE-9, END-5. Whether a nullable collection held a null as the evaluation began, once
    /// this one wrote to it. Each write settles against that.
    pub(crate) was_null: Option<bool>,
    /// What ends the evaluation of a dictionary, once this one has begun to edit
    /// it.
    pub(crate) finish: Option<fn(&mut T)>,
    /// What a reference named before the evaluation, once it was given a name in
    /// it. Of any other value nothing is kept, nor of a key with an allocation:
    /// an output needs no `drop`.
    pub(crate) named: Option<To<i64>>,
}

/// The output of a node while its body runs. It ends the evaluation on every way
/// out of the body, also in an unwind (ERR-5): only a drop does that.
pub(crate) struct Evaluation<'c, T>(Out<'c, T>);

impl<'c, T> Evaluation<'c, T> {
    /// See [`Out::new`].
    pub(crate) fn new(place: &'c mut Stamped<T>, now: Time) -> Self {
        Evaluation(Out::new(place, now))
    }
}

impl<'c, T> Deref for Evaluation<'c, T> {
    type Target = Out<'c, T>;

    fn deref(&self) -> &Out<'c, T> {
        &self.0
    }
}

impl<T> DerefMut for Evaluation<'_, T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl<T> Drop for Evaluation<'_, T> {
    fn drop(&mut self) {
        if let Some(finish) = self.0.finish {
            finish(&mut self.0.place.value);
        }
    }
}

impl<'c, T> Out<'c, T> {
    /// The view of `place` for one evaluation at `now`, which is above 0.
    pub(crate) fn new(place: &'c mut Stamped<T>, now: Time) -> Self {
        debug_assert!(now > NEVER, "a cycle's time is above 0");
        let entry = place.stamp;
        Out {
            place,
            now,
            entry,
            retain: None,
            last: entry.time(),
            changed: false,
            keyed: false,
            was_null: None,
            finish: None,
            named: None,
        }
    }

    pub(crate) fn mesh_result(&mut self, lower: &crate::memory::Lower<'c>, link: Link<T>)
    where
        T: Stored,
    {
        if self.entry.time() > NEVER
            && let Some(mesh) = lower.up.and_then(|up| up.mesh)
            && let Some(result) = mesh.retained()
        {
            if result == link.offset() {
                self.retain = Some(Retain {
                    mesh,
                    part: None,
                    save: |keep, old| keep.mesh.save(Box::new(old)),
                    edit: |keep, old, stamp| keep.mesh.before_edit(old, stamp),
                });
            } else if link.inside().holds(result) {
                self.retain = Some(Retain {
                    mesh,
                    part: Some((link, result)),
                    save: |keep, old| {
                        let part = keep.part.and_then(|(at, part)| old.into_part(at, part));
                        if let Some(old) = part {
                            keep.mesh.save(old);
                        }
                    },
                    // An output with parts is edited through `save_part`.
                    edit: |_, _, _| {},
                });
            }
        }
    }

    /// Publishes `value` (TIME-9). The last write of an evaluation counts,
    /// and is one change (TIME-7).
    ///
    /// The generated code, not this, refuses a write after `invalidate` (TIME-7).
    pub fn write(&mut self, mut value: T)
    where
        T: Stored,
    {
        let write = if self.changed() {
            Write::Again
        } else {
            Write::First
        };
        if value.prepare_write(self.previous(), self.now, write) {
            self.publish();
        } else {
            self.invalidate();
        }
        // It would end the evaluation of the value that goes. A later edit begins
        // one of this value.
        self.finish = None;
        if let Some(keep) = self.retain.take() {
            (keep.save)(&keep, std::mem::replace(&mut self.place.value, value));
        } else {
            self.place.value = value;
        }
    }

    /// Takes the value away (END-4). Where the place was not valid before
    /// the evaluation, nothing has happened and it keeps its earlier stamp
    /// (END-5).
    pub fn invalidate(&mut self)
    where
        T: Stored,
    {
        T::invalidate_children(self);
        self.lose_value();
    }

    /// MAP-10. Losing the last valid member leaves the keys alone.
    pub(crate) fn lose_value(&mut self) {
        if self.was_valid() {
            self.place.stamp = self.entry.changed(-self.now);
            self.changed = true;
        } else {
            self.take_back();
        }
    }

    /// Whether the evaluation so far published a value or lost the one from
    /// before, which wakes the readers (TIME-3, END-4, END-5). The stamp
    /// alone does not tell: a graph may be walked twice at one time.
    pub(crate) fn changed(&self) -> bool {
        self.changed
    }

    /// The time of the evaluation.
    pub(crate) fn now(&self) -> Time {
        self.now
    }

    /// Reads the stored value regardless of validity without starting an edit.
    pub(crate) fn stored(&self) -> &T {
        self.place.inside()
    }

    /// CTRL-13. An edit that knows how to preserve the old value can do so
    /// here, even when the output type alone cannot supply a snapshot.
    pub(crate) fn inside_saving(&mut self, save: impl FnOnce(&mut T) -> T) -> &mut T {
        if let Some(keep) = self.retain.take() {
            (keep.save)(&keep, save(&mut self.place.value));
        }
        &mut self.place.value
    }

    /// CTRL-13, TYPE-5. Where one part of the output is the retained result, `copy`
    /// saves that part alone before an edit. It is given where the output lies and the
    /// offset of the part.
    pub(crate) fn save_part(
        &mut self,
        copy: impl FnOnce(&T, Link<T>, u32) -> Option<Box<dyn Any + Send + Sync>>,
    ) {
        if let Some(keep) = self.retain.take_if(|keep| keep.part.is_some())
            && let Some((at, part)) = keep.part
            && let Some(old) = copy(&self.place.value, at, part)
        {
            keep.mesh.save(old);
        }
    }

    /// What lies there, valid or not. Only the engine sees it.
    pub(crate) fn inside(&mut self) -> &mut T {
        // The first mutable access starts an in-place edit. A silent
        // evaluation never gets here, and a whole write moves instead.
        if let Some(keep) = self.retain.take() {
            (keep.edit)(&keep, &self.place.value, self.entry.time());
        }
        &mut self.place.value
    }

    /// CTRL-13. A loss on an earlier walk still carries this cycle's
    /// history. An older loss has no children to carry forward.
    pub(crate) fn previous(&self) -> Option<&T> {
        (self.valid() || self.place.stamp() == -self.now).then_some(self.place.inside())
    }

    /// Whether it was valid before the evaluation.
    pub(crate) fn was_valid(&self) -> bool {
        self.entry.time() > NEVER
    }

    /// Publishes what lies there, as changed in place.
    pub(crate) fn publish(&mut self) {
        self.place.stamp = self.entry.changed(self.now);
        self.changed = true;
    }

    /// Takes a publication of this evaluation back: nothing has changed after
    /// all (END-5).
    pub(crate) fn take_back(&mut self) {
        self.place.stamp = self.entry;
        self.changed = false;
    }

    /// The value after the writes so far, or `None` where it is not valid.
    pub fn value(&self) -> Option<&T> {
        self.valid().then_some(&self.place.value)
    }

    /// Whether it has a value after the writes so far.
    pub fn valid(&self) -> bool {
        self.place.stamp() > NEVER
    }

    /// When it was last published before this evaluation, or `None` where it
    /// was not valid then (END-6).
    pub fn last_modified(&self) -> Option<Time> {
        (self.last > NEVER).then_some(self.last)
    }
}
