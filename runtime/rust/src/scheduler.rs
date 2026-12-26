//! `scheduler`: the timer of a node with any number of wakes (CAP-4, CAP-8).

use crate::pending::Pending;
use crate::piece::{Cx, Fault, Place};
use crate::views::{NEVER, Time};
use crate::wakes::Wakes;

/// What `inject scheduler` gives a node. The node keeps it in its own struct, and
/// gives it to the engine in [`Piece::timer`](crate::Piece::timer).
///
/// A tag is `None` where the call has none, or null. `Some("")` is a tag. HGL's
/// `scheduled()` is [`is_scheduled_now`](Self::is_scheduled_now) (TIME-9).
///
/// It allocates nothing before the first wake is asked for. What it then has it
/// uses again.
#[derive(Default)]
pub struct Scheduler {
    /// The earliest of those pending, and the hint for it. The queue of the run
    /// knows of no other.
    wakes: Wakes,
    /// All of them, once there was one. It is apart, so that a node with a
    /// scheduler stays small.
    pending: Option<Box<Pending>>,
}

impl Scheduler {
    /// No wake.
    pub fn new() -> Self {
        Scheduler::default()
    }

    /// `schedule(scheduler, at, tag: ..)` with a `datetime`. It replaces the pending
    /// wake of the tag. Without a tag, two for one time are one.
    ///
    /// A time that has passed is dropped, and so is the present one, but in
    /// `start` that is the first evaluation. What is pending then stays.
    pub fn at(&mut self, time: Time, tag: Option<&str>) {
        if self.wakes.takes(time) {
            self.pending.get_or_insert_default().ask(time, tag);
            self.settle();
        }
    }

    /// `schedule(scheduler, at, tag: ..)` with a `duration`, for the call at
    /// `place`. It fails where the duration is not above zero, or in `start` below
    /// it (TIME-8).
    pub fn after(
        &mut self,
        delay: Time,
        tag: Option<&str>,
        cx: &Cx<'_>,
        place: Place,
    ) -> Result<(), Fault> {
        let time = self.wakes.time_after(delay, cx.now(), place)?;
        self.at(time, tag);
        Ok(())
    }

    /// `un_schedule(scheduler, tag: ..)`: cancels the pending wake of a tag, or the
    /// earliest one without a tag, if there is one.
    pub fn un_schedule(&mut self, tag: Option<&str>) {
        if let Some(pending) = &mut self.pending {
            pending.cancel(tag);
            self.settle();
        }
    }

    /// `reset(scheduler)`: cancels every pending wake.
    pub fn reset(&mut self) {
        if let Some(pending) = &mut self.pending {
            pending.clear();
            self.settle();
        }
    }

    /// Whether a wake is pending. One that is due in this evaluation is not.
    pub fn is_scheduled(&self) -> bool {
        self.wakes.pending != NEVER
    }

    /// The time of the earliest pending wake, with a tag or without.
    pub fn next_scheduled_time(&self) -> Option<Time> {
        self.is_scheduled().then_some(self.wakes.pending)
    }

    /// Whether a wake is due in this evaluation, also where an input ticked in it.
    /// It stays so until the body ends, whatever that cancels.
    pub fn is_scheduled_now(&self) -> bool {
        self.wakes.delivered()
    }

    /// Before the body: all wakes that are due become the delivered ones, together.
    pub(crate) fn before(&mut self, now: Time) {
        self.wakes.before(now);
        if self.wakes.delivered()
            && let Some(pending) = &mut self.pending
        {
            pending.take_due(now);
            self.settle();
        }
    }

    pub(crate) fn wakes(&mut self) -> &mut Wakes {
        &mut self.wakes
    }

    /// Notes which wake is the earliest now.
    fn settle(&mut self) {
        let first = self.pending.as_ref().and_then(|pending| pending.first());
        self.wakes.pending = first.unwrap_or(NEVER);
    }
}
