//! The configuration of a run, and the bounds that it gives (CRUN-2, CRUN-3).
//!
//! It is checked before anything else of a run: before the arguments of the entry and the
//! wiring (CRUN-1). So it needs no plan.

use crate::failure::{Failure, Phase};
use crate::given::Given;
use crate::piece::{Fault, NodeDesc, Place};
use crate::sched::FOREVER;
use crate::views::{NEVER, Time};

/// `RunConfig`: what a run is told of its bounds. What it is not told is `None`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunConfig {
    /// The first time that a cycle may have.
    pub start: Option<Time>,
    /// The first time after that which none may have.
    pub end: Option<Time>,
    /// The end, as a time after the start.
    pub length: Option<Time>,
}

/// The bounds of a run: its cycles lie from `start` on and before `end`. A run whose end
/// is not after its start has none, and starts and stops its nodes all the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    /// The time at which its nodes start.
    pub start: Time,
    /// [`FOREVER`] where it has no end.
    pub end: Time,
}

/// TYPE-2, CRUN-3: a start is a datetime after never. The cycle ceiling
/// limits evaluation, including when a graph starts later than that.
pub(crate) fn valid_start(start: Time) -> bool {
    start > NEVER && hgl_value_rules::temporal::DateTime::from_micros(start).is_some()
}

impl RunConfig {
    /// The bounds of a run that is given `given`, or the failure of the configuration or clock.
    ///
    /// Without a start it has the earliest there is, and in real time the present one, for
    /// which this reads the clock. CRUN-3 bounds the start from below and a supplied
    /// end from above. A start at or after the cycle ceiling admits no cycles.
    pub fn bounds(self, given: &Given) -> Result<Bounds, Failure> {
        const RUN: &NodeDesc = &NodeDesc {
            name: "run",
            at: Place {
                file: "<run>",
                line: 0,
            },
        };
        let fail = |code| Failure::new(Fault::new(code, RUN.at), RUN, Phase::Start);
        let bounds = || fail("run.bounds");
        // TYPE-2: the first datetime, in microseconds from the epoch.
        const FIRST: Time = -62_135_596_800_000_000;
        if self.end.is_some() && self.length.is_some() {
            return Err(fail("run.end_and_length"));
        }
        let start = match self.start {
            Some(start) => start,
            None => given.default_start()?,
        };
        if !valid_start(start) {
            return Err(bounds());
        }
        let end = match self.length {
            Some(length) => Some(start.checked_add(length).ok_or_else(bounds)?),
            None => self.end,
        };
        if end.is_some_and(|end| !(FIRST..FOREVER).contains(&end)) {
            return Err(bounds());
        }
        let end = end.unwrap_or(FOREVER);
        Ok(Bounds { start, end })
    }
}
