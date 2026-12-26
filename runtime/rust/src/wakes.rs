//! When a node wakes by itself: what every kind of timer shares, and the timer
//! of a source.
//!
//! A node has one [`Timer`] at most, as a field of its struct. That is the
//! truth of its wakes. The engine is given it around each body, and keeps a hint
//! of where to look.
//!
//! The steps around a body are `#[inline]`: the record of a node knows which kind
//! it has, so what is left there is a few instructions.

use crate::alarm::Alarm;
use crate::log::Drops;
use crate::piece::{Fault, Place};
use crate::scheduler::Scheduler;
use crate::stored::registered;
use crate::views::{NEVER, Time};

/// In place of the time of a hint: a wake is due in the evaluation that runs.
const DELIVERED: Time = -1;

/// The last `datetime`, 9999-12-31T23:59:59.999999Z (TYPE-2).
const LAST: Time = 253_402_300_799_999_999;

/// The timer of a node, whichever kind it has. A node injects one (TIME-8). It
/// gives this to the engine in [`Piece::timer`](crate::Piece::timer).
pub enum Timer<'n> {
    /// The one wake of a source.
    Wakes(&'n mut Wakes),
    /// `inject scheduler`
    Scheduler(&'n mut Scheduler),
    /// `inject alarm`
    Alarm(&'n mut Alarm),
}

impl<'n> Timer<'n> {
    /// The first of its wakes, with the hint for it. All kinds have that.
    #[inline]
    pub(crate) fn wakes(self) -> &'n mut Wakes {
        match self {
            Timer::Wakes(wakes) => wakes,
            Timer::Scheduler(scheduler) => scheduler.wakes(),
            Timer::Alarm(alarm) => alarm.wakes(),
        }
    }

    /// How many of its wakes were dropped. The time that a source asks for is that of its
    /// `yield`, which has rules of its own.
    pub(crate) fn drops(self) -> Option<&'n Drops> {
        match self {
            Timer::Wakes(_) => None,
            Timer::Scheduler(scheduler) => Some(scheduler.drops()),
            Timer::Alarm(alarm) => Some(alarm.drops()),
        }
    }

    /// Before the body: the wakes that are due become the delivered ones.
    #[inline]
    pub(crate) fn before(self, now: Time) {
        match self {
            Timer::Scheduler(scheduler) => scheduler.before(now),
            Timer::Wakes(_) | Timer::Alarm(_) => self.wakes().before(now),
        }
    }
}

/// The wake of a source, which has one at a time. It keeps this in its own
/// struct, and gives it to the engine in [`Piece::wakes`](crate::Piece::wakes).
///
/// The body asks for a wake with [`at`](Self::at). The engine does the rest
/// before and after it, so a body cannot forget a step.
#[derive(Default)]
pub struct Wakes {
    /// When the node wakes, or `NEVER`.
    pub(crate) pending: Time,
    /// The time of the hint that counts, or `NEVER`. While a wake is pending, it
    /// is not later than that. While a body runs that a wake is due in, it is
    /// [`DELIVERED`]: the hint of that wake is used up.
    hint: Time,
    /// The first time that the body may ask for: that of a start, and in an
    /// evaluation the one after it (CAP-4).
    earliest: Time,
}

registered! {
    [] Wakes { Self { pending, hint, earliest } }
}

/// What a hint finds at its node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Found {
    /// The node wakes at the time of the hint.
    Due,
    /// Its wake moved to this later time, which now needs the hint.
    Later(Time),
    /// Nothing: the wake was cancelled, or an earlier hint has taken over.
    Nothing,
}

impl Wakes {
    /// No wake.
    pub fn new() -> Self {
        Wakes::default()
    }

    /// Asks for a wake at `time`, in place of the one that is pending.
    ///
    /// A time that is not after the cycle is dropped, and what is pending stays
    /// (CAP-4). In `start` the time of the start is allowed, and wakes the node
    /// in the first cycle.
    #[inline]
    pub fn at(&mut self, time: Time) {
        if self.takes(time) {
            self.pending = time;
        }
    }

    /// Cancels the pending wake, if there is one. It makes no cycle (CRUN-4).
    #[inline]
    pub fn clear(&mut self) {
        self.pending = NEVER;
    }

    /// Whether a wake is due in this evaluation, also where an input ticked in
    /// it. It stays so until the body ends, whatever the body asks for
    /// (CAP-4).
    #[inline]
    pub fn delivered(&self) -> bool {
        self.hint == DELIVERED
    }

    /// Whether a wake can still come at `time`. One that cannot is dropped.
    #[inline]
    pub(crate) fn takes(&self, time: Time) -> bool {
        time >= self.earliest
    }

    /// The first time at which a wake can still come.
    #[inline]
    pub(crate) fn earliest(&self) -> Time {
        self.earliest
    }

    /// The time so long after `from`, in a body whose time is `now`. A delay must be
    /// above zero, or in `start` not below it. The operation at `place` fails
    /// otherwise (TIME-8), and where the sum is no `datetime`, as `+` does.
    pub(crate) fn time_after(
        &self,
        delay: Time,
        from: impl FnOnce() -> Time,
        now: Time,
        place: Place,
    ) -> Result<Time, Fault> {
        if delay < self.earliest - now {
            return Err(Fault::new("schedule.non_positive_duration", place));
        }
        // CAP-4. Only a valid request can read the wall clock.
        let time = from().checked_add(delay).filter(|time| *time <= LAST);
        time.ok_or(Fault::new("numeric.out_of_range", place))
    }

    /// Before `start`.
    #[inline]
    pub(crate) fn starts(&mut self, now: Time) {
        self.earliest = now;
    }

    /// Before `stop`. What is pending can still be read. A panic may have left the
    /// mark of a delivery.
    #[inline]
    pub(crate) fn stops(&mut self, now: Time) {
        self.unmark();
        self.earliest = now + 1;
    }

    /// Before the body: a wake that is due becomes the delivered one.
    #[inline]
    pub(crate) fn before(&mut self, now: Time) {
        self.earliest = now + 1;
        if self.pending != NEVER && self.pending <= now {
            self.pending = NEVER;
            // Its hint was not later, so it is used up.
            self.hint = DELIVERED;
        }
    }

    /// After the body, or after `start`. No wake lies before `earliest`. Gives the
    /// time at which a hint is needed, if there is none so early.
    #[inline]
    pub(crate) fn after(&mut self, earliest: Time) -> Option<Time> {
        self.unmark();
        if self.pending < earliest || (self.hint != NEVER && self.hint <= self.pending) {
            return None;
        }
        self.hint = self.pending;
        Some(self.pending)
    }

    /// Takes the mark of a delivery away.
    #[inline]
    fn unmark(&mut self) {
        if self.delivered() {
            self.hint = NEVER;
        }
    }

    /// Compares a hint for `at` with the wake.
    #[inline]
    pub(crate) fn find(&mut self, at: Time) -> Found {
        if self.hint != at {
            return Found::Nothing;
        }
        if self.pending > at {
            self.hint = self.pending;
            return Found::Later(self.pending);
        }
        if self.pending == NEVER {
            self.hint = NEVER;
            return Found::Nothing;
        }
        Found::Due
    }
}
