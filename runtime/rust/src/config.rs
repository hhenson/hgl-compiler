//! The configuration of a run, and the bounds that it gives (CRUN-2, CRUN-3).
//!
//! It is checked before anything else of a run: before the arguments of the entry and the
//! wiring (CRUN-1). So it needs no plan.
//!
//! The engine's tuning figures stand here too, in [`Settings`].

use std::marker::PhantomData;

use crate::failure::{Failure, Phase};
use crate::given::Given;
use crate::piece::{Fault, NodeDesc, Place};
use crate::sched::FOREVER;
use crate::views::{NEVER, Time};

/// The engine's tuning figures. They decide how much memory a graph takes at a time and
/// how deep its calls may nest, and no value or time of a graph that is built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The slots in the first block of a slab, which holds the frames of a host's
    /// members. The second block has as many, and each later one twice as many as the
    /// one before, up to `slab_block_slots`. A power of two.
    pub slab_first_slots: u32,
    /// The most slots in a block of a slab. A power of two, and no less than the first.
    pub slab_block_slots: u32,
    /// The stack of the thread that wires and runs a graph (FN-3, RUN-4). Calls of
    /// graphs may use half of it, and the other half is left to run what was built.
    /// Whoever makes the thread gives it this much.
    pub host_stack_bytes: usize,
}

impl Default for Settings {
    /// Blocks of 4, 4, 8, 16, 32 and then 64 slots, so that a `map` of a few keys stays
    /// small, and a stack of 16 MiB.
    fn default() -> Self {
        Settings {
            slab_first_slots: 4,
            slab_block_slots: 64,
            host_stack_bytes: 16 * 1024 * 1024,
        }
    }
}

impl Settings {
    /// The default, for a thread whose stack nobody gave: that of a thread as Rust makes
    /// it, 2 MiB. So calls of graphs may use 1 MiB.
    pub(crate) fn for_any_thread() -> Self {
        Settings {
            host_stack_bytes: 2 * 1024 * 1024,
            ..Settings::default()
        }
    }
}

/// A mark near the start of a thread's stack (FN-3, RUN-4). Whoever makes the thread takes
/// it first thing there, and gives it to [`crate::Wiring::on_stack`], so that what the
/// thread uses from there on counts when a graph is wired. The frames above the mark do not
/// count: hgraph asks the system for the bounds of the stack, and this does not.
#[derive(Clone, Copy, Debug)]
pub struct StackStart {
    /// An address, which is only measured from and never read through.
    pub(crate) address: usize,
    /// A raw pointer is not `Send`, so neither is this: it says nothing of another thread.
    _of_thread: PhantomData<*const ()>,
}

impl StackStart {
    /// Marks the place in the stack where this is called, and not where the stack begins.
    #[inline(never)]
    pub fn here() -> Self {
        let marker = 0_u8;
        StackStart {
            address: std::ptr::from_ref(&marker).addr(),
            _of_thread: PhantomData,
        }
    }
}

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
