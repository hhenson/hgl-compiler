//! What a run is given: its clock, its log and its store, and whether it is in
//! real time.
//!
//! A run owns one [`Given`], in its [`Sched`](crate::Sched), and every body reaches it
//! through [`Cx`](crate::Cx). A `stop` does too, also where it has no queue any more. It
//! is always shared: a node may hold its clock while it writes a log record, and what
//! changes lies in cells. The engine keeps nothing of the kind in a global.

use std::cell::{Cell, OnceCell, RefCell};
use std::time::{Instant, SystemTime};

use hgl_value_rules::temporal::utc_micros;

use crate::failure::{Failure, Phase, Step, caught};
use crate::log::{Level, LogRecord};
use crate::piece::{Fault, NodeDesc, Place};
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

/// The clock of the computer. A run has it unless it is given another. To make one reads
/// nothing.
#[derive(Default)]
pub struct ComputerClock {
    /// The first time that it was asked for its steady time, which counts from there.
    since: OnceCell<Instant>,
}

impl ComputerClock {
    /// One that was not asked yet.
    pub fn new() -> Self {
        ComputerClock::default()
    }
}

/// So many microseconds. 292,000 years fit.
fn micros(time: std::time::Duration) -> Time {
    time.as_micros().try_into().unwrap_or(Time::MAX)
}

/// TYPE-2. A capability cannot publish an instant outside years 1 to 9999.
pub(crate) fn datetime(time: Time, place: Place) -> Result<Time, Fault> {
    hgl_value_rules::temporal::DateTime::from_micros(time)
        .map(|_| time)
        .ok_or(Fault::new("numeric.out_of_range", place))
}

impl HostClock for ComputerClock {
    fn utc(&self) -> Time {
        utc_micros(SystemTime::now())
    }

    fn steady(&self) -> Time {
        let now = Instant::now();
        micros(now.duration_since(*self.since.get_or_init(|| now)))
    }
}

/// The clock of a run. That of the computer lies here, so that a run which reads none
/// allocates nothing for it.
enum RunClock {
    Computer(ComputerClock),
    Other(Box<dyn HostClock>),
}

impl RunClock {
    fn get(&self) -> &dyn HostClock {
        match self {
            RunClock::Computer(clock) => clock,
            RunClock::Other(clock) => &**clock,
        }
    }
}

/// What a report names where the clock itself panics, outside any node.
pub(crate) const CLOCK: &NodeDesc = &NodeDesc {
    name: "clock",
    at: Place {
        file: "<run>",
        line: 0,
    },
};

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
    clock: RunClock,
    /// Whether it notes when a cycle begins. Where no node reads the time since then, it
    /// does not, and the clock is left alone.
    timed: Cell<bool>,
    /// The steady time at which the last cycle began that it noted.
    began: Cell<Option<Time>>,
    pub(crate) level: Level,
    pub(crate) log: Option<Box<Log>>,
    pub(crate) store: Store,
    /// The root currently walking lends its books to every nested graph.
    pub(crate) services: RefCell<crate::services::Books>,
    /// Each failure as a graph stopped, in their order: see [`stop_failed`](Self::stop_failed).
    stops: RefCell<Vec<Failure>>,
    /// Which of these the run reports, where it reports one of them first.
    leading: Cell<usize>,
    /// What the run did so far.
    #[cfg(any(test, feature = "work-counts"))]
    pub(crate) work: Cell<crate::work::Work>,
}

/// The place for the records of a run.
pub(crate) type Log = dyn Fn(&LogRecord<'_>) + Send;

impl Given {
    /// For a simulation, with the clock of the computer, and a log of the level
    /// `info` that keeps nothing.
    pub fn simulation() -> Self {
        Given {
            real_time: false,
            clock: RunClock::Computer(ComputerClock::new()),
            timed: Cell::new(false),
            began: Cell::new(None),
            level: Level::Info,
            log: None,
            store: Store::default(),
            services: Default::default(),
            stops: RefCell::default(),
            leading: Cell::new(0),
            #[cfg(any(test, feature = "work-counts"))]
            work: Cell::default(),
        }
    }

    /// How many failures [`stop_failed`](Self::stop_failed) noted so far.
    pub(crate) fn failed_stops(&self) -> usize {
        self.stops.borrow().len()
    }

    /// ERR-17.6. Notes a failure as a graph stops: of the `stop` of a node, of the key
    /// lookup of a map whose members stop, or of the cleanup of a member of a mesh. The
    /// graphs around it let only the first such failure out.
    pub(crate) fn stop_failed(&self, failure: &Failure) {
        self.stops.borrow_mut().push(failure.clone());
    }

    /// ERR-4. Puts `step` before the paths of those that were noted in the graph that
    /// `step` names: since `before` of them had failed. A host calls it after each call
    /// into a graph of its own, as it adds the step to what the call gave.
    pub(crate) fn stops_inside(&self, before: usize, step: impl FnOnce() -> Step) {
        if self.failed_stops() > before {
            let step = step();
            for failure in &mut self.stops.borrow_mut()[before..] {
                failure.path.steps.insert(0, step.clone());
            }
        }
    }

    /// CRUN-6. Notes that a panic in a `stop` leaves a host before a failure that the host
    /// kept. It came out of a call before which `before` had failed, so it is the first
    /// since then, unless a host further in noted a later one.
    pub(crate) fn stop_leads(&self, before: usize) {
        self.leading.set(self.leading.get().max(before));
    }

    /// The first failure of a `stop` after the one that the run reports.
    pub(crate) fn later_stop(&self) -> Option<Box<Failure>> {
        let stops = self.stops.borrow();
        stops.get(self.leading.get() + 1).cloned().map(Box::new)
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
        let clock = RunClock::Other(Box::new(clock));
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

    /// Can the system interpret this run's absolute deadlines (CRUN-5)?
    pub(crate) fn uses_system_clock(&self) -> bool {
        self.real_time && matches!(self.clock, RunClock::Computer(_))
    }

    /// The time on the wall clock, or `None` in a simulation, where there is none.
    pub(crate) fn wall_clock(&self) -> Option<Time> {
        self.real_time.then(|| self.clock.get().utc())
    }

    /// The default start, before any node can report a clock panic (CRUN-1).
    pub(crate) fn default_start(&self) -> Result<Time, Failure> {
        caught(|| self.wall_clock().unwrap_or(crate::NEVER + 1))
            .map_err(|said| Failure::panicked(said, CLOCK, Phase::Start))
    }

    /// From now on it notes when a cycle begins.
    pub(crate) fn times_cycles(&self) {
        self.timed.set(true);
    }

    /// Whether it knows when the cycle began that is under way, or the last one.
    pub(crate) fn is_timed(&self) -> bool {
        self.timed.get() && self.began.get().is_some()
    }

    /// A cycle begins, or a graph starts between two, which `phase` says. A panic of the
    /// clock is a failure here: the nodes that started have still to stop (CRUN-6).
    #[inline]
    pub(crate) fn begins(&self, phase: Phase) -> Result<(), Failure> {
        if !self.timed.get() {
            return Ok(());
        }
        let now = caught(|| self.clock.get().steady());
        let now = now.map_err(|said| Failure::panicked(said, CLOCK, phase))?;
        self.began.set(Some(now));
        Ok(())
    }
}

/// `clock`, as a node reads it (CAP-3): see [`Cx::clock`](crate::Cx::clock).
#[derive(Clone, Copy)]
pub struct Clock<'c> {
    now: Time,
    /// Whether the node says [`Piece::CLOCKED`](crate::Piece::CLOCKED).
    clocked: bool,
    given: &'c Given,
}

impl<'c> Clock<'c> {
    pub(crate) fn new(now: Time, clocked: bool, given: &'c Given) -> Self {
        Clock {
            now,
            clocked,
            given,
        }
    }

    /// The time of the cycle: [`Cx::now`](crate::Cx::now).
    pub fn evaluation_time(self) -> Time {
        self.now
    }

    /// The time on the wall clock. In a simulation it is the evaluation time and the
    /// [`cycle_time`](Self::cycle_time) (CAP-8). Each call reads the clock. The node says
    /// so in [`Piece::CLOCKED`](crate::Piece::CLOCKED), or this panics.
    /// An estimate outside the datetime range fails at `place` (CAP-3, TYPE-2).
    pub fn now(self, place: Place) -> Result<Time, Fault> {
        self.is_said();
        let wall_clock = self.given.wall_clock();
        let time = wall_clock.unwrap_or_else(|| self.now.saturating_add(self.cycle_time()));
        datetime(time, place)
    }

    /// How long ago the cycle began, by the clock of the computer. It is never below
    /// zero. In `start` it counts from the start of the run or the cycle that the graph
    /// starts in, and in `stop` from the last cycle.
    ///
    /// Each call reads the clock. The node says so in
    /// [`Piece::CLOCKED`](crate::Piece::CLOCKED), or this panics.
    pub fn cycle_time(self) -> Time {
        self.is_said();
        let began = self.given.began.get();
        let began = began.expect("a plan with such a node is timed");
        self.given.clock.get().steady().saturating_sub(began).max(0)
    }

    /// It is the node itself that has to say it, whatever the others of its run say.
    fn is_said(self) {
        assert!(
            self.clocked,
            "a node that reads the time says so in `Piece::CLOCKED`"
        );
    }

    /// The first time that the next cycle may have.
    pub fn next_cycle_evaluation_time(self) -> Time {
        self.now + 1
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{Given, RunClock};
    use crate::common::{START, Ticking, every};
    use crate::{FOREVER, Instance, Sched, Wiring};

    /// TYPE-2, CAP-8. A fraction before the epoch belongs to the preceding microsecond.
    #[test]
    fn utc_floors_before_the_epoch() {
        use std::time::{Duration, UNIX_EPOCH};
        for (nanos, expected) in [(1, -1), (1000, -1), (1001, -2)] {
            assert_eq!(
                super::utc_micros(UNIX_EPOCH - Duration::from_nanos(nanos)),
                expected
            );
        }
    }

    /// The clock that a run has by default is not read either, not even as it is made.
    #[test]
    fn the_clock_of_the_computer_is_left_alone() {
        let unread = |given: &Given| match &given.clock {
            RunClock::Computer(clock) => clock.since.get().is_none(),
            RunClock::Other(_) => false,
        };
        assert!(unread(&Given::simulation()) && unread(&Given::real_time()));
        let mut wiring = Wiring::new();
        let tick = wiring.node::<Ticking>(every(1, 3), ());
        wiring.result(tick);
        let plan = Arc::new(wiring.plan());
        let mut sched = Sched::new(START, FOREVER);
        let mut run = Instance::start(&plan, START, &mut sched).expect("it starts");
        for now in START..START + 5 {
            sched.begin(&mut run, now).expect("no clock is read");
            run.cycle(now, &mut sched).expect("no node fails");
        }
        run.end(sched.given()).expect("it stops");
        assert!(unread(sched.given()));
    }
}
