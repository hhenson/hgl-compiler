//! What a run is given: its clock, its log and its store, and whether it is in
//! real time.
//!
//! A run owns one [`Given`], in its [`Sched`](crate::Sched), and every body reaches it
//! through [`Cx`](crate::Cx). A `stop` does too, also where it has no queue any more. It
//! is always shared: a node may hold its clock while it writes a log record, and what
//! changes lies in cells. The engine keeps nothing of the kind in a global.

use std::cell::Cell;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::log::{Level, LogRecord};
use crate::plan::Plan;
use crate::store::Store;
use crate::views::Time;

/// The clock that a run is given (CAP-8). Its times are in microseconds.
pub trait HostClock: Send {
    /// The time in UTC, since 1970. It may be set back.
    fn utc(&self) -> Time;
    /// A time to measure with, since a moment of the clock's own. It does not go back.
    fn steady(&self) -> Time;
}

/// The clock of the computer. A run has it unless it is given another.
pub struct ComputerClock {
    since: Instant,
}

impl ComputerClock {
    /// The steady time counts from now.
    pub fn new() -> Self {
        let since = Instant::now();
        ComputerClock { since }
    }
}

impl Default for ComputerClock {
    fn default() -> Self {
        Self::new()
    }
}

/// So many microseconds. 292,000 years fit.
fn micros(time: std::time::Duration) -> Time {
    time.as_micros().try_into().unwrap_or(Time::MAX)
}

impl HostClock for ComputerClock {
    fn utc(&self) -> Time {
        match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(after) => micros(after),
            Err(before) => -micros(before.duration()),
        }
    }

    fn steady(&self) -> Time {
        micros(self.since.elapsed())
    }
}

/// See the module. It is made for one run.
///
/// ```no_run,standalone_crate
/// use hgl_engine::{Given, Level};
///
/// let given = Given::real_time().log(Level::Warning, |record| {
///     println!("{}: {:?}", record.node.name, record.said);
/// });
/// ```
pub struct Given {
    real_time: bool,
    clock: Box<dyn HostClock>,
    /// The steady time at which the last cycle began. `None` in a run where no node
    /// reads the time since: there the clock is left alone.
    began: Cell<Option<Time>>,
    pub(crate) level: Level,
    pub(crate) log: Option<Box<Log>>,
    pub(crate) store: Store,
}

/// The place for the records of a run.
pub(crate) type Log = dyn Fn(&LogRecord<'_>) + Send;

impl Given {
    /// For a simulation, with the clock of the computer, and a log of the level
    /// `info` that keeps nothing.
    pub fn simulation() -> Self {
        Given {
            real_time: false,
            clock: Box::new(ComputerClock::new()),
            began: Cell::new(None),
            level: Level::Info,
            log: None,
            store: Store::default(),
        }
    }

    /// The same for a run in real time, whose cycles come by a
    /// [`Driver::RealTime`](crate::Driver::RealTime).
    pub fn real_time() -> Self {
        Given {
            real_time: true,
            ..Self::simulation()
        }
    }

    /// With another clock.
    #[must_use]
    pub fn clock(self, clock: impl HostClock + 'static) -> Self {
        let clock = Box::new(clock);
        Given { clock, ..self }
    }

    /// With another level of the log, and a place for the records. One that is below
    /// the level does not come there (CAP-8).
    #[must_use]
    pub fn log(self, level: Level, to: impl Fn(&LogRecord<'_>) + Send + 'static) -> Self {
        let log: Option<Box<Log>> = Some(Box::new(to));
        Given { level, log, ..self }
    }

    /// With the store as the wiring of a plan left it, and nothing else in it (CRUN-7).
    /// [`Run`](crate::Run) does this itself.
    #[must_use]
    pub fn stored(self, plan: &Plan) -> Self {
        let store = Store::new(plan.globals.clone());
        Given { store, ..self }
    }

    /// The time on the wall clock, or `None` in a simulation, where there is none.
    pub(crate) fn wall_clock(&self) -> Option<Time> {
        self.real_time.then(|| self.clock.utc())
    }

    /// From now on it notes when a cycle begins, as a graph that starts asks for that
    /// time. The start of a run is such a time too. In the middle of a cycle it is the
    /// one that was noted, if there is one.
    pub(crate) fn times_cycles(&self, in_cycle: bool) {
        if !in_cycle || self.began.get().is_none() {
            self.began.set(Some(self.clock.steady()));
        }
    }

    /// A cycle begins.
    #[inline]
    pub(crate) fn cycle_begins(&self) {
        if self.began.get().is_some() {
            self.began.set(Some(self.clock.steady()));
        }
    }
}

/// `clock`, as a node reads it (CAP-3): see [`Cx::clock`](crate::Cx::clock).
#[derive(Clone, Copy)]
pub struct Clock<'c> {
    now: Time,
    given: &'c Given,
}

impl<'c> Clock<'c> {
    pub(crate) fn new(now: Time, given: &'c Given) -> Self {
        Clock { now, given }
    }

    /// The time of the cycle: [`Cx::now`](crate::Cx::now).
    pub fn evaluation_time(self) -> Time {
        self.now
    }

    /// The time on the wall clock. In a simulation it is the evaluation time and the
    /// [`cycle_time`](Self::cycle_time) (CAP-8). Each call reads the clock. The node says
    /// so in [`Piece::CLOCKED`](crate::Piece::CLOCKED), or a simulation panics.
    pub fn now(self) -> Time {
        let wall_clock = self.given.wall_clock();
        wall_clock.unwrap_or_else(|| self.now.saturating_add(self.cycle_time()))
    }

    /// How long ago the cycle began, by the clock of the computer. It is never below
    /// zero. In `start` it counts from the start of the run or the cycle that the graph
    /// starts in, and in `stop` from the last cycle.
    ///
    /// Each call reads the clock. The node says so in
    /// [`Piece::CLOCKED`](crate::Piece::CLOCKED), or this panics.
    pub fn cycle_time(self) -> Time {
        let began = self.given.began.get();
        let began = began.expect("a node that reads the time says so in `Piece::CLOCKED`");
        self.given.clock.steady().saturating_sub(began).max(0)
    }

    /// The first time that the next cycle may have.
    pub fn next_cycle_evaluation_time(self) -> Time {
        self.now + 1
    }
}
