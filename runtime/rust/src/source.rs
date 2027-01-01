//! The engine side of `Work::Source` (SOURCE-1 to SOURCE-4). A generated
//! [piece](crate::Piece) holds its state machine and a [`Source`] side by side.
//! The machine runs to a [`Yield`] or the end. The source decides when to
//! publish and when the machine may run again.

use hgl_value_rules::temporal::{DateTime, Duration};

use crate::stored::registered;
use crate::{Cx, Fault, Place, Stored, Time, Wakes};

/// TYPE-16f. The change of a `yield` that names a computed position or field. That is looked
/// up where the change is made, from what the `yield` evaluated, and one that the type does
/// not have fails only the write, which can come later or never (SOURCE-2, SOURCE-3).
pub enum Late<T> {
    /// The type has each of them.
    Fits(T),
    /// It has not. In a box, so that what waits stays small.
    Fails(Box<Fault>),
}

registered! {
    [T: Stored] Late<T> { Self::Fits(change), Self::Fails(fault) }
}

impl<T> Late<T> {
    /// A change, or the failure of the look-up in it.
    pub fn new(change: Result<T, Fault>) -> Self {
        match change {
            Ok(change) => Late::Fits(change),
            Err(fault) => Late::Fails(Box::new(fault)),
        }
    }

    /// Call as the change is written, for the `yield` at `place`. A look-up that failed is a
    /// write that fails, so it is named there and not where the position stands (ERR-17).
    pub fn take(self, place: Place) -> Result<T, Fault> {
        match self {
            Late::Fits(change) => Ok(change),
            Late::Fails(mut fault) => {
                fault.at = place;
                Err(*fault)
            }
        }
    }
}

enum When {
    After(Time),
    At(Time),
}

/// One suspension point. Pass the time expression first and the payload
/// second, so Rust evaluates each once in that order before validation
/// (SOURCE-2). `T` can be a whole value or a change to apply to the output.
pub struct Yield<T> {
    time: When,
    change: T,
    place: Place,
}

impl<T> Yield<T> {
    /// A duration in microseconds relative to this evaluation.
    pub fn after(delay: Time, change: T, place: Place) -> Self {
        Self {
            time: When::After(delay),
            change,
            place,
        }
    }

    /// An absolute datetime in microseconds.
    pub fn at(time: Time, change: T, place: Place) -> Self {
        Self {
            time: When::At(time),
            change,
            place,
        }
    }

    /// SOURCE-2, OPS-10. The sum must fit both i64 and a datetime.
    fn target(&self, now: Time) -> Result<Time, Fault> {
        match self.time {
            When::At(time) => Ok(time),
            When::After(delay) if delay < 0 => {
                Err(Fault::new("yield.negative_duration", self.place))
            }
            When::After(delay) => DateTime::from_micros(now)
                .expect("every cycle is a datetime")
                .plus(Duration::from_micros(delay))
                .map(DateTime::micros)
                .map_err(|error| Fault::new(error.code(), self.place)),
        }
    }
}

/// A source's single wake and the payload that awaits it. Like the machine's
/// locals, these belong to this invocation only (SOURCE-4).
pub struct Source<T> {
    wakes: Wakes,
    pending: Option<(T, Place)>,
}

registered! {
    [T: Stored] Source<T> { Self { wakes, pending } }
}

impl<T> Default for Source<T> {
    fn default() -> Self {
        Self {
            wakes: Wakes::new(),
            pending: None,
        }
    }
}

impl<T> Source<T> {
    /// Call from [`Piece::start`](crate::Piece::start). The body begins in
    /// the first evaluation, even for a member starting mid-cycle (SOURCE-2).
    pub fn start(&mut self, cx: &Cx<'_>) {
        self.wakes.at(cx.now());
    }

    /// The scheduler hook for [`Piece::wakes`](crate::Piece::wakes).
    pub fn wakes(&mut self) -> &mut Wakes {
        &mut self.wakes
    }

    /// Run at the evaluation time `now`. Each `step` resumes just after the
    /// last yield and returns `None` on a bare return or completion (SOURCE-4).
    /// Publish before resuming, even if the next step fails (ERR-8).
    /// A write can itself fail (TIME-7, TYPE-16f). Give the writer the
    /// original yield site (ERR-17) and stop on its first fault (ERR-5).
    pub fn resume(
        &mut self,
        now: Time,
        mut step: impl FnMut() -> Result<Option<Yield<T>>, Fault>,
        mut publish: impl FnMut(T, Place) -> Result<(), Fault>,
    ) -> Result<(), Fault> {
        // A further walk at this time must not advance the body.
        if !self.wakes.delivered() {
            return Ok(());
        }
        // SOURCE-3. Only a future yield crosses evaluations. On its wake
        // its target is now, so the previous time needs no frame slot.
        let mut previous = None;
        if let Some((change, place)) = self.pending.take() {
            publish(change, place)?;
            previous = Some(now);
        }
        while let Some(next) = step()? {
            let target = next.target(now)?;
            if previous.is_some_and(|last| target <= last) {
                return Err(Fault::new("yield.non_increasing_time", next.place));
            }
            // Even a skipped past target counts towards strict ordering.
            previous = Some(target);
            if target > now {
                self.pending = Some((next.change, next.place));
                self.wakes.at(target);
                break;
            }
            if target == now {
                publish(next.change, next.place)?;
            }
        }
        Ok(())
    }
}
