//! A value with its stamp, and the views through which a node reads an input
//! and writes its output. They are references to one value and a time: where
//! the value lies is the business of [`memory`](crate::memory).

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
}

/// A node's view of an input. Only the engine makes it.
///
/// It says nothing of where the value lies: that may be the reader's own
/// graph or another one.
pub struct In<'c, T> {
    place: &'c Stamped<T>,
    now: Time,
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
