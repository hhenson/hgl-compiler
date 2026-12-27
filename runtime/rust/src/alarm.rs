//! `alarm`: the cheap timer of a node (CAP-5, TIME-11).

use crate::log::Drops;
use crate::piece::{Cx, Fault, Place};
use crate::stored::registered;
use crate::views::{NEVER, Time};
use crate::wakes::Wakes;

/// What `inject alarm` gives a node: one wake, the earliest that it asked for. The
/// node keeps it in its own struct, and gives it to the engine in
/// [`Piece::timer`](crate::Piece::timer). It allocates nothing.
///
/// HGL's `scheduled()` is not [`is_due`](Self::is_due) alone: an evaluation that
/// an active input woke, by a tick or by a loss, is the input's (TIME-11). So a
/// body asks its active inputs first:
///
/// ```text
/// let input = x.modified() || x.lost();
/// let scheduled = !input && self.alarm.is_due();
/// ```
///
/// One that switches its inputs asks
/// [`Activity::input_woke`](crate::Activity::input_woke) for that.
#[derive(Default)]
pub struct Alarm {
    wakes: Wakes,
    drops: Drops,
}

registered! {
    [] Alarm { Self { wakes, drops } }
}

impl Alarm {
    /// No wake.
    pub fn new() -> Self {
        Alarm::default()
    }

    /// `schedule(alarm, at)` with a `datetime`. The node says that it calls this in
    /// [`Piece::DROPS`](crate::Piece::DROPS), or this panics.
    ///
    /// A time that has passed is dropped, with a warning in the log, and so is the present
    /// one, but in `start` that is the first evaluation.
    pub fn at(&mut self, time: Time, cx: &Cx<'_>) {
        cx.may_drop();
        if self.wakes.takes(time) {
            self.ask(time);
        } else {
            self.drops.add(time, cx);
        }
    }

    /// `schedule(alarm, at)` with a `duration`, for the call at `place`. It fails
    /// where the duration is not above zero, or in `start` below it (TIME-8).
    pub fn after(&mut self, delay: Time, cx: &Cx<'_>, place: Place) -> Result<(), Fault> {
        let now = cx.now();
        let time = self.wakes.time_after(delay, || now, now, place)?;
        self.ask(time);
        Ok(())
    }

    /// The earliest of what was asked for stays.
    fn ask(&mut self, time: Time) {
        let pending = self.wakes.pending;
        if pending == NEVER || time < pending {
            self.wakes.at(time);
        }
    }

    /// Whether it is due in this evaluation, also where an input takes that. It is
    /// not pending any more.
    pub fn is_due(&self) -> bool {
        self.wakes.delivered()
    }

    pub(crate) fn wakes(&mut self) -> &mut Wakes {
        &mut self.wakes
    }

    pub(crate) fn drops(&self) -> &Drops {
        &self.drops
    }
}
