//! A value with its stamp, and the views through which a node reads an input
//! and writes its output. They are references to one value and a time: where
//! the value lies is the business of [`memory`](crate::memory).

use crate::memory::Stored;
use crate::refs::To;
use crate::stored::registered;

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

registered! {
    [T: Stored] Stamped<T> { Self { stamp, value } }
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

    /// Replaces a reference stamp and returns the previous one (END-6).
    pub(crate) fn replace_stamp(&mut self, stamp: Time) -> Time {
        std::mem::replace(&mut self.stamp, stamp)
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
    started: Time,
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
            started: NEVER,
        }
    }

    /// The view of a place outside, for a reader whose graph started at
    /// `started`. In that cycle it held nothing before, so what is valid is
    /// modified. Later it still counts from there (CTRL-2, END-6).
    pub(crate) fn outside(place: &'c Stamped<T>, now: Time, started: Time) -> Self {
        In {
            started,
            ..In::new(place, now)
        }
    }

    /// The view of an entry that left its dictionary in the cycle at `now`.
    pub(crate) fn gone(now: Time) -> Self {
        In {
            place: None,
            now,
            started: NEVER,
        }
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
        self.last_modified() == Some(self.now)
    }

    /// Whether it lost its value in this cycle, which wakes a reader (END-4).
    pub fn lost(self) -> bool {
        let lost = |place: &Stamped<T>| place.stamp == -self.now;
        self.now > NEVER && self.started != self.now && self.place.is_none_or(lost)
    }

    /// When it was last published, or `None` where it is not valid (END-6). What
    /// was published outside before the reader's graph started counts from that
    /// start on, in later cycles too (CTRL-2).
    pub fn last_modified(self) -> Option<Time> {
        let place = self.place.filter(|place| place.stamp > NEVER)?;
        Some(place.stamp.max(self.started.abs()))
    }

    /// Whether this is outside, and the reader's graph started in this cycle.
    pub(crate) fn first_seen(self) -> bool {
        self.started.abs() == self.now
    }

    /// What lies there, valid or not. Only the engine sees it.
    pub(crate) fn place(self) -> Option<&'c Stamped<T>> {
        self.place
    }

    /// The view that the same reader has of a part.
    pub(crate) fn part<U>(self, part: &'c Stamped<U>) -> In<'c, U> {
        In {
            place: Some(part),
            now: self.now,
            started: self.started,
        }
    }

    /// The time of the cycle, where there is a place.
    pub(crate) fn now(self) -> Time {
        self.now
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

/// A node's view of its output in one evaluation. Only the engine makes it.
///
/// A write stamps the place at once. The view keeps the stamp it found, so
/// that the evaluation as a whole reports its net change (END-5).
pub struct Out<'c, T> {
    place: &'c mut Stamped<T>,
    now: Time,
    entry: Time,
    /// END-6. For a reference the resolver stamps its designation, while
    /// `entry` tracks the request that wakes the resolver.
    pub(crate) last: Time,
    changed: bool,
    /// Whether this evaluation has begun editing a dictionary.
    pub(crate) begun: bool,
    /// What a reference named before the evaluation, once it was given a name in
    /// it. Of any other value nothing is kept.
    pub(crate) named: Option<To>,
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
            last: entry,
            changed: false,
            begun: false,
            named: None,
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
        (self.last > NEVER).then_some(self.last)
    }
}
