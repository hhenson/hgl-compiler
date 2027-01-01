//! A run of one graph: its instance, and the time of its cycles.
//!
//! It is the holder of the one instance that is not inside another graph. It
//! does nothing that [`Sched`] and [`Instance`] do not: it calls them in order.

use std::sync::Arc;

use crate::config::Bounds;
use crate::failure::{Failure, Failures, Phase};
use crate::given::{CLOCK, Given};
use crate::instance::Instance;
use crate::plan::Plan;
use crate::sched::{Driver, Next, Sched};
use crate::views::Time;

/// Which wall clocks a real-time driver can wait on (CRUN-5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockSource {
    /// The driver uses absolute deadlines on the operating system clock.
    System,
    /// The driver shares the run's clock, including a supplied one.
    Run,
}

/// A run of a graph.
///
/// The caller asks for the [`next`](Self::next) cycle and runs it, until there
/// is none or it fails. It then calls [`end`](Self::end).
///
/// ```no_run,standalone_crate
/// # use std::sync::Arc;
/// use hgl_engine::{Driver, Failures, Next, Plan, Run, Time};
///
/// fn simulate(plan: &Arc<Plan>, start: Time, end: Time) -> Result<(), Failures> {
///     let mut run = Run::start(plan, start, end)?;
///     while let Next::Cycle(now) = run.next(Driver::Simulation) {
///         run.cycle(now)?;
///     }
///     run.finish()
/// }
/// ```
#[must_use = "a run that is dropped calls no `stop`"]
pub struct Run {
    root: Instance,
    sched: Sched,
}

impl Run {
    /// Starts a simulation of a graph at `start`, for cycles from then on and before
    /// `end` (CRUN-2). [`FOREVER`](crate::FOREVER) is no end.
    pub fn start(plan: &Arc<Plan>, start: Time, end: Time) -> Result<Self, Failures> {
        Self::start_with(plan, Bounds { start, end }, Given::simulation())
    }

    /// Starts a run within the bounds of its configuration
    /// ([`RunConfig::bounds`](crate::RunConfig::bounds)), a simulation or one in real time.
    /// Its store holds what the wiring of the graph put there, and nothing else (CRUN-7).
    pub fn start_with(plan: &Arc<Plan>, bounds: Bounds, given: Given) -> Result<Self, Failures> {
        let Bounds { start, end } = bounds;
        let mut sched = Sched::with(start, end, given.stored(plan));
        let root = Instance::start(plan, start, &mut sched)?;
        Ok(Run { root, sched })
    }

    /// The wall clock for the caller of [`Driver::RealTime`] (CRUN-5).
    /// A simulation or an incompatible clock gives no time and reads no
    /// clock. As in a cycle, a clock panic ends the run (CRUN-6).
    pub fn wall_clock(&mut self, source: ClockSource) -> Result<Option<Time>, Failures> {
        use crate::failure::caught;
        if source == ClockSource::System && !self.sched.given().given.uses_system_clock() {
            return Ok(None);
        }
        caught(|| self.sched.given().given.wall_clock()).map_err(|said| {
            let first = Failure::panicked(said, CLOCK, Phase::Run);
            Failures::new(first, self.end())
        })
    }

    /// What follows: see [`Sched::next`]. An ended run stays ended (CRUN-6).
    pub fn next(&mut self, driver: Driver) -> Next {
        if self.root.ended() {
            return Next::End;
        }
        self.sched.next(&mut self.root, driver)
    }

    /// Runs the cycle at `now`. If a node fails, or the clock of the run, the graph is
    /// ended. After the end this does nothing.
    pub fn cycle(&mut self, now: Time) -> Result<(), Failures> {
        if self.root.ended() {
            return Ok(());
        }
        let begun = self.sched.begin(&mut self.root, now);
        let done = begun.and_then(|()| self.root.cycle(now, &mut self.sched));
        done.map_err(|first| {
            let ended = self.end();
            self.failures(first, ended)
        })
    }

    /// Ends the run, and gives the first failure of a `stop`. After a cycle
    /// that failed it does nothing.
    pub fn end(&mut self) -> Result<(), Failure> {
        self.root.end(self.sched.given())
    }

    /// Ends the run as [`end`](Self::end) does, and gives a later failure of a `stop` as
    /// well (ERR-17.6).
    pub fn finish(&mut self) -> Result<(), Failures> {
        self.end().map_err(|first| self.failures(first, Ok(())))
    }

    /// `first`, and the first failure of a `stop` after it. Where `first` is itself that of
    /// a `stop`, the next one may have failed before the end, in the same cycle.
    fn failures(&self, first: Failure, ended: Result<(), Failure>) -> Failures {
        let mut failures = Failures::new(first, ended);
        if failures.first.phase == Phase::Stop
            && let Some(later) = self.sched.given().state.later_stop()
        {
            failures.stop = Some(later);
        }
        failures
    }

    /// How much work the run did since it was made, its end included. Only with the
    /// feature `work-counts`.
    #[cfg(any(test, feature = "work-counts"))]
    pub fn work(&self) -> crate::Work {
        self.sched.given().state.work.get()
    }

    /// The graph, to read its result.
    pub fn root(&self) -> &Instance {
        &self.root
    }

    /// The graph, to wake a node of it.
    pub fn root_mut(&mut self) -> &mut Instance {
        &mut self.root
    }

    /// The hints that wait: see [`Sched::hints`].
    pub fn hints(&self) -> usize {
        self.sched.hints()
    }
}
