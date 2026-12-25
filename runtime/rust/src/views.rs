//! A value with its stamp, and the views through which a node reads an input
//! and writes its output. They are references to one value and a time: where
//! the value lies is the business of [`memory`](crate::memory).

use crate::memory::Stored;

/// A time of the engine, in microseconds. 0 is [`NEVER`].
pub type Time = i64;

/// The time of what has not happened: core's `never`.
pub const NEVER: Time = 0;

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

    pub(crate) fn stamp(&self) -> Time {
        self.stamp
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
    /// The time of the cycle and how the reader stands to the place, in one
    /// word, since every input has one:
    ///
    /// | place | `tick` | |
    /// | --- | --- | --- |
    /// | some | the time | It has read there before |
    /// | some | the time, negated | Its graph started in this cycle |
    /// | none | above 0 | The entry left in this cycle |
    /// | none | 0 | There was none before either |
    tick: Time,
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
        let place = Some(place);
        In { place, tick: now }
    }

    /// The view of a reader whose graph started in this cycle. It held nothing
    /// before, so what is valid is modified (CTRL-2).
    pub(crate) fn first(place: &'c Stamped<T>, now: Time) -> Self {
        debug_assert!(now > NEVER, "a cycle's time is above 0");
        let place = Some(place);
        In { place, tick: -now }
    }

    /// The view of an entry that left its dictionary in the cycle at `now`.
    pub(crate) fn gone(now: Time) -> Self {
        In {
            place: None,
            tick: now,
        }
    }

    /// The view of an entry that is not there and was not before.
    pub(crate) fn absent() -> Self {
        In::gone(NEVER)
    }

    /// The value, or `None` where it is not valid.
    pub fn value(self) -> Option<&'c T> {
        let place = self.place.filter(|place| place.stamp > NEVER)?;
        Some(&place.value)
    }

    /// Whether it has a value.
    pub fn valid(self) -> bool {
        self.place.is_some_and(|place| place.stamp > NEVER)
    }

    /// Whether it was published in this cycle, or is new to a graph that
    /// started in it (CTRL-2). The loss of its value is no publication (END-4).
    pub fn modified(self) -> bool {
        let first = self.first_seen();
        self.place
            .is_some_and(|place| place.stamp == self.tick || (first && place.stamp > NEVER))
    }

    /// Whether it lost its value in this cycle, which wakes a reader (END-4).
    pub fn lost(self) -> bool {
        self.tick > NEVER && self.place.is_none_or(|place| place.stamp == -self.tick)
    }

    /// When it was last published, or `None` where it is not valid (END-6). For
    /// a graph that started in this cycle, that is this cycle.
    pub fn last_modified(self) -> Option<Time> {
        let first = self.first_seen().then_some(-self.tick);
        let place = self.place.filter(|place| place.stamp > NEVER)?;
        Some(first.unwrap_or(place.stamp))
    }

    /// Whether the reader's graph started in this cycle.
    pub(crate) fn first_seen(self) -> bool {
        self.tick < NEVER
    }

    /// What lies there, valid or not. Only the engine sees it.
    pub(crate) fn place(self) -> Option<&'c Stamped<T>> {
        self.place
    }

    /// The view that the same reader has of a part.
    pub(crate) fn part<U>(self, part: &'c Stamped<U>) -> In<'c, U> {
        let place = Some(part);
        In {
            place,
            tick: self.tick,
        }
    }

    /// The time of the cycle, where there is a place.
    pub(crate) fn now(self) -> Time {
        self.tick.abs()
    }
}

/// What a reader finds changed at an input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum News {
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
        let keys = self.place.map_or(NEVER, |place| place.value.keys_at());
        if keys != NEVER && (keys == self.tick || self.first_seen()) {
            News::Keys
        } else {
            News::None
        }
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
    changed: bool,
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
            changed: false,
        }
    }

    /// Publishes `value` (TIME-9). The last write of an evaluation counts,
    /// and is one change (TIME-7).
    ///
    /// The generated code, not this, refuses a write after `invalidate` (TIME-7).
    pub fn write(&mut self, value: T) {
        self.place.stamp = self.now;
        self.place.value = value;
        self.changed = true;
    }

    /// Takes the value away (END-4). Where the place was not valid before
    /// the evaluation, nothing has happened and it keeps its earlier stamp
    /// (END-5).
    pub fn invalidate(&mut self) {
        let had_value = self.entry > NEVER;
        self.place.stamp = if had_value { -self.now } else { self.entry };
        self.changed = had_value;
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

    /// What lies there, valid or not. Only the engine sees it.
    pub(crate) fn inside(&mut self) -> &mut T {
        &mut self.place.value
    }

    /// Whether it was valid before the evaluation.
    pub(crate) fn was_valid(&self) -> bool {
        self.entry > NEVER
    }

    /// Publishes what lies there, as changed in place.
    pub(crate) fn publish(&mut self) {
        self.place.stamp = self.now;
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
        self.place.stamp > NEVER
    }

    /// When it was last published before this evaluation, or `None` where it
    /// was not valid then (END-6).
    pub fn last_modified(&self) -> Option<Time> {
        (self.entry > NEVER).then_some(self.entry)
    }
}
