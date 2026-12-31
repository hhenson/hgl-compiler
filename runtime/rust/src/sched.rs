//! When the next cycle is, and which nodes a cycle wakes: what all instances
//! of a run share.
//!
//! A caller asks [`Sched::next`] for the time of a cycle, tells with
//! [`Sched::begin`] that it runs, and then walks the instances
//! ([`Instance::cycle`]). To choose the time of a cycle no clock is read: the caller
//! gives its time. Only where a node reads how long a cycle takes is the clock of the run
//! read as each begins.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use crate::failure::{Failure, Phase};
use crate::given::Given;
use crate::hints::{Hint, RunHints};
use crate::instance::Instance;
use crate::plan::Plan;
use crate::views::{NEVER, Time};
use crate::wakes::Found;

static IDENTITIES: AtomicU64 = AtomicU64::new(0);

/// The time after every cycle, core's `forever`: 2262-04-11T00:00:00Z.
pub const FOREVER: Time = 9_223_286_400_000_000;

/// CRUN-2, CRUN-3. The exclusive ceiling even without an explicit end.
const LATEST_END: Time = FOREVER - 1;

/// The number of an instance. A run never gives one twice, so what was meant
/// for an instance that ended does not reach the one in its place. The members
/// of a `map` have numbers of their own, which only their host knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InstanceId(pub(crate) u64);

/// Who holds the instances of a run: the run itself, for the one that it has,
/// or a node with graphs inside.
pub trait Instances {
    /// The instance of this number, or `None` if it is held no longer.
    fn instance(&mut self, id: InstanceId) -> Option<&mut Instance>;
}

impl Instances for Instance {
    fn instance(&mut self, id: InstanceId) -> Option<&mut Instance> {
        (self.id() == id).then_some(self)
    }
}

/// What makes the cycles of a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Driver {
    /// Time jumps to the next wake (CRUN-4).
    Simulation,
    /// Time is that of a clock (CRUN-5).
    RealTime {
        /// What the clock says now.
        clock: Time,
        /// Whether a value from outside waits for a cycle.
        arrival: bool,
    },
    /// The caller names the time.
    Step {
        /// The time of the cycle that it wants.
        to: Time,
    },
}

/// What follows in a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// A cycle at this time.
    Cycle(Time),
    /// Nothing until the clock says this, or a value arrives.
    Wait(Time),
    /// No cycle any more.
    End,
    /// No cycle at the time that a [`Driver::Step`] named.
    Refused(Refusal),
}

/// Why a step is refused. Nothing has changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A wake at this earlier time comes first.
    WakeBefore(Time),
    /// The run has come to that time or passed it (CRUN-3).
    Past,
    /// The run ends before (CRUN-2).
    End,
}

/// Chooses the next cycle. `hint` is the earliest time at which a node wakes,
/// `earliest` the first time that a cycle may have (CRUN-3), and `end` the
/// first that none may have (CRUN-2).
fn choose(driver: Driver, hint: Option<Time>, earliest: Time, end: Time) -> Next {
    // Keep FOREVER as the real-time driver's "wait for an arrival" sentinel.
    let limit = end.min(LATEST_END);
    // A wake that is late comes as soon as it can.
    let hint = hint
        .map(|hint| hint.max(earliest))
        .filter(|hint| *hint < limit);
    match driver {
        Driver::Simulation => hint.map_or(Next::End, Next::Cycle),
        Driver::RealTime { clock, arrival } => {
            // A cycle runs once the clock reaches its time (CRUN-5, CSVC-1):
            // an arrival's time is clamped to `earliest` (CRUN-3, CRUN-2), and
            // a scheduled wake at or before it takes precedence (CSVC-1).
            let now = clock.max(earliest);
            match hint {
                Some(hint) if hint <= clock => Next::Cycle(hint),
                // CRUN-2, CRUN-5. Exhausting legal cycle times does not
                // advance the wall clock to an explicit end.
                _ if now >= limit && clock < end && end != FOREVER => Next::Wait(end),
                _ if now >= limit => Next::End,
                _ if arrival && now <= clock => Next::Cycle(now),
                _ if arrival => Next::Wait(now),
                _ => Next::Wait(hint.unwrap_or(end)),
            }
        }
        Driver::Step { to } => match hint {
            _ if to < earliest => Next::Refused(Refusal::Past),
            _ if to >= limit => Next::Refused(Refusal::End),
            Some(hint) if hint < to => Next::Refused(Refusal::WakeBefore(hint)),
            _ => Next::Cycle(to),
        },
    }
}

/// What the instances of a run share: the time, the hints of all wakes, and what the run
/// is given.
pub struct Sched {
    identity: u64,
    hints: OnceLock<Arc<RunHints>>,
    /// How many instances have a number.
    numbered: u64,
    /// The first time that the next cycle may have.
    earliest: Time,
    end: Time,
    /// The cycle that is under way: from [`begin`](Self::begin) until the
    /// caller asks what follows.
    began: Option<Time>,
    given: Given,
}

impl Sched {
    /// For a simulation whose cycles lie from `start` on and before `end` (CRUN-2).
    /// Panics if one of them is no time of a run (CRUN-3).
    pub fn new(start: Time, end: Time) -> Self {
        Self::with(start, end, Given::simulation())
    }

    /// The same for a run that is given something else.
    pub fn with(start: Time, end: Time, given: Given) -> Self {
        assert!(NEVER < start, "a graph starts at a time above 0");
        assert!(start < FOREVER, "a graph starts before `forever`");
        assert!(end <= FOREVER, "a run ends before `forever`");
        let identity = IDENTITIES
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .expect("scheduler number overflow");
        Sched {
            identity,
            hints: OnceLock::new(),
            numbered: 0,
            earliest: start,
            end,
            began: None,
            given,
        }
    }

    /// What the run is given, for [`Instance::end`].
    pub fn given(&self) -> &Given {
        &self.given
    }

    /// Says that a graph of this plan may start in a cycle to come. Whoever starts one in
    /// the middle of a cycle calls this before that begins: if a node of it reads how long
    /// a cycle takes (CAP-8), the beginning of each cycle is noted from now on. For a
    /// graph that starts between two cycles there is no need to.
    pub fn may_hold(&mut self, plan: &Plan) {
        if plan.clocked {
            self.given.times_cycles();
        }
    }

    /// How many hints it holds. A live timer holds at most one.
    pub fn hints(&self) -> usize {
        self.hints.get().map_or(0, |hints| hints.lock().len())
    }

    /// Identifies the scheduler even before its first hint.
    pub(crate) fn identity(&self) -> u64 {
        self.identity
    }

    /// The number of a new instance.
    pub(crate) fn number(&mut self) -> InstanceId {
        self.numbered += 1;
        InstanceId(self.numbered)
    }

    /// The first cycle for an instance starting at `now`, including one
    /// that joins the cycle already under way (TIME-10, CRUN-3).
    pub(crate) fn first_cycle(&self, now: Time) -> Time {
        if self.began(now) {
            now
        } else {
            now.max(self.earliest)
        }
    }

    /// Whether the cycle at `now` is under way.
    pub(crate) fn began(&self, now: Time) -> bool {
        self.began == Some(now)
    }

    /// A graph of this plan starts now. Between two cycles its start is the time that it
    /// counts from. A cycle that is under way, at whatever time, keeps its own beginning.
    pub(crate) fn starts(&mut self, plan: &Plan) -> Result<(), Failure> {
        if !plan.clocked {
            return Ok(());
        }
        if self.began.is_some() {
            assert!(
                self.given.is_timed(),
                "a graph that reads how long a cycle takes starts in the middle of one: \
                 `Sched::may_hold` was to say so before"
            );
            return Ok(());
        }
        self.given.times_cycles();
        self.given.begins(Phase::Start)
    }

    /// What the nodes of an instance use: the queue, for their wakes, and what the run is
    /// given.
    pub(crate) fn shared(&self) -> (&OnceLock<Arc<RunHints>>, &Given) {
        (&self.hints, &self.given)
    }

    /// What follows. The cycle before is over with this. It changes nothing that a program can see: hints that are
    /// out of date go, and a wake that a node withdrew makes no cycle (CAP-4,
    /// CRUN-4).
    pub fn next(&mut self, held: &mut impl Instances, driver: Driver) -> Next {
        self.began = None;
        let Some(queue) = self.hints.get() else {
            return choose(driver, None, self.earliest, self.end);
        };
        let first = loop {
            // The holder can drop an instance, so call it outside the queue lock.
            let candidate = queue.lock().first();
            let Some((at, hint)) = candidate else {
                break None;
            };
            if find(held, at, hint) == Found::Due {
                break Some(at);
            }
            let mut hints = queue.lock();
            if hints.first() == candidate {
                hints.drop_first();
            }
        };
        choose(driver, first, self.earliest, self.end)
    }

    /// CRUN-2, CRUN-3. The same exclusive ceiling applies to a direct walk.
    pub(crate) fn check_end(&self, now: Time) {
        assert!(
            now < self.end.min(LATEST_END),
            "a cycle lies at the end of the run or after"
        );
    }

    /// Begins the cycle at `now`: makes each node due whose wake has come. The
    /// caller then walks the instances. Panics if a cycle may not be then.
    ///
    /// It fails where the clock of the run panics. The caller then ends all that it holds,
    /// as after a cycle that failed, and runs no other.
    #[inline]
    pub fn begin(&mut self, held: &mut impl Instances, now: Time) -> Result<(), Failure> {
        assert!(self.earliest <= now, "a cycle lies before the last one");
        self.check_end(now);
        self.earliest = now + 1;
        self.began = Some(now);
        self.given.begins(Phase::Run)?;
        let Some(queue) = self.hints.get() else {
            return Ok(());
        };
        loop {
            let due = queue.lock().pop_due(now);
            let Some((at, hint)) = due else {
                break;
            };
            if let Some(instance) = held.instance(hint.instance)
                && instance.find(at, hint.node) == Found::Due
            {
                instance.add_due(hint.node);
            }
        }
        Ok(())
    }
}

/// What a hint finds. An instance that ended, or is gone, has no wake.
fn find(held: &mut impl Instances, at: Time, hint: Hint) -> Found {
    let instance = held.instance(hint.instance);
    instance.map_or(Found::Nothing, |instance| instance.find(at, hint.node))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{Driver, FOREVER, Next, Refusal, choose};
    use crate::common::{Every, Ticking};
    use crate::{Bounds, Given, Run, Time, Wiring};

    fn real_time(clock: Time, arrival: bool) -> Driver {
        Driver::RealTime { clock, arrival }
    }

    /// CRUN-4, CRUN-2.
    #[test]
    fn a_simulation_goes_to_the_first_wake() {
        let next = |hint| choose(Driver::Simulation, hint, 11, 100);
        assert_eq!(next(Some(50)), Next::Cycle(50));
        assert_eq!(next(Some(99)), Next::Cycle(99));
        assert_eq!(next(Some(100)), Next::End);
        assert_eq!(next(None), Next::End);
    }

    /// CRUN-5: a wake runs at its own time, at once where that has passed.
    #[test]
    fn a_late_clock_runs_a_wake_at_its_time() {
        assert_eq!(
            choose(real_time(70, false), Some(50), 11, 100),
            Next::Cycle(50)
        );
        assert_eq!(
            choose(real_time(50, false), Some(50), 11, 100),
            Next::Cycle(50)
        );
        assert_eq!(
            choose(real_time(49, false), Some(50), 11, 100),
            Next::Wait(50)
        );
        // Past the end too, as the wake lies before it.
        assert_eq!(
            choose(real_time(200, false), Some(50), 11, 100),
            Next::Cycle(50)
        );
    }

    /// CRUN-3, CRUN-5, CSVC-1: the clock has not moved since the last cycle at
    /// 10, or went back. Both a scheduled wake and an arrival wait for the
    /// clock to reach `earliest`.
    #[test]
    fn a_cycle_is_a_step_after_the_last() {
        for clock in [3, 10] {
            assert_eq!(
                choose(real_time(clock, false), Some(11), 11, 100),
                Next::Wait(11)
            );
            assert_eq!(
                choose(real_time(clock, true), None, 11, 100),
                Next::Wait(11)
            );
            assert_eq!(
                choose(real_time(clock, true), Some(11), 11, 100),
                Next::Wait(11)
            );
            assert_eq!(
                choose(real_time(clock, false), Some(12), 11, 100),
                Next::Wait(12)
            );
            assert_eq!(
                choose(real_time(clock, true), Some(12), 11, 100),
                Next::Wait(11)
            );
        }
        assert_eq!(
            choose(real_time(11, false), Some(11), 11, 100),
            Next::Cycle(11)
        );
        assert_eq!(choose(real_time(11, true), None, 11, 100), Next::Cycle(11));
        assert_eq!(
            choose(real_time(11, true), Some(11), 11, 100),
            Next::Cycle(11)
        );
        // No wake is before the last cycle. If one were, it would not go back.
        assert_eq!(
            choose(Driver::Simulation, Some(4), 11, 100),
            Next::Cycle(11)
        );
    }

    /// CRUN-5, CSVC-1: a run with a future `start` waits for the clock to reach
    /// it, also when an arrival is pending.
    #[test]
    fn real_time_waits_for_a_future_start() {
        assert_eq!(
            choose(real_time(1000, false), Some(2000), 2000, FOREVER),
            Next::Wait(2000)
        );
        assert_eq!(
            choose(real_time(1999, false), Some(2000), 2000, FOREVER),
            Next::Wait(2000)
        );
        assert_eq!(
            choose(real_time(2000, false), Some(2000), 2000, FOREVER),
            Next::Cycle(2000)
        );
        assert_eq!(
            choose(real_time(1000, true), Some(2000), 2000, FOREVER),
            Next::Wait(2000)
        );
        assert_eq!(
            choose(real_time(1000, true), None, 2000, FOREVER),
            Next::Wait(2000)
        );
        assert_eq!(
            choose(real_time(2000, true), Some(2000), 2000, FOREVER),
            Next::Cycle(2000)
        );
        assert_eq!(
            choose(real_time(2000, true), None, 2000, FOREVER),
            Next::Cycle(2000)
        );

        let mut wiring = Wiring::new();
        let every = Every {
            first: 0,
            gap: 1,
            times: 1,
        };
        let tick = wiring.node::<Ticking>(every, ());
        wiring.result(tick);
        let plan = Arc::new(wiring.plan());
        let bounds = Bounds {
            start: 2000,
            end: FOREVER,
        };
        let mut run = Run::start_with(&plan, bounds, Given::real_time()).expect("it starts");
        assert_eq!(run.next(real_time(1000, false)), Next::Wait(2000));
        assert_eq!(run.next(real_time(2000, false)), Next::Cycle(2000));
        run.cycle(2000).expect("no node fails");
        assert_eq!(run.next(real_time(2000, false)), Next::Wait(FOREVER));
        run.end().expect("it stops");
    }

    /// CRUN-5, CRUN-3: a 1 us self-rescheduling chain waits for the clock to
    /// advance between cycles instead of running at simulation speed.
    #[test]
    fn real_time_waits_between_one_microsecond_wakes() {
        let mut wiring = Wiring::new();
        let every = Every {
            first: 0,
            gap: 1,
            times: 3,
        };
        let tick = wiring.node::<Ticking>(every, ());
        wiring.result(tick);
        let plan = Arc::new(wiring.plan());
        let bounds = Bounds {
            start: 1000,
            end: 1_001_000,
        };
        let mut run = Run::start_with(&plan, bounds, Given::real_time()).expect("it starts");
        assert_eq!(run.next(real_time(1000, false)), Next::Cycle(1000));
        run.cycle(1000).expect("no node fails");
        // The cycle finished within the same microsecond: `earliest` is 1001,
        // matching the next hint, so it must wait for the clock to reach 1001.
        assert_eq!(run.next(real_time(1000, false)), Next::Wait(1001));
        assert_eq!(run.next(real_time(1001, false)), Next::Cycle(1001));
        run.cycle(1001).expect("no node fails");
        assert_eq!(run.next(real_time(1001, false)), Next::Wait(1002));
        assert_eq!(run.next(real_time(1002, false)), Next::Cycle(1002));
        run.cycle(1002).expect("no node fails");
        assert_eq!(run.next(real_time(1002, false)), Next::Wait(1_001_000));
        assert_eq!(run.next(real_time(1_001_000, false)), Next::End);
        run.end().expect("it stops");
    }

    #[test]
    fn an_arrival_makes_a_cycle_at_the_clock() {
        // It came before the wake at 50, and after it.
        assert_eq!(
            choose(real_time(40, true), Some(50), 11, 100),
            Next::Cycle(40)
        );
        assert_eq!(
            choose(real_time(60, true), Some(50), 11, 100),
            Next::Cycle(50)
        );
        assert_eq!(choose(real_time(60, true), None, 51, 100), Next::Cycle(60));
    }

    /// CRUN-2.
    #[test]
    fn real_time_ends_at_its_end() {
        for arrival in [false, true] {
            assert_eq!(
                choose(real_time(10, arrival), None, 100, 100),
                Next::Wait(100)
            );
            assert_eq!(
                choose(real_time(110, arrival), Some(99), 90, 100),
                Next::Cycle(99)
            );
            assert_eq!(choose(real_time(100, arrival), None, 11, 100), Next::End);
            assert_eq!(
                choose(real_time(100, arrival), Some(100), 11, 100),
                Next::End
            );
            assert_eq!(
                choose(real_time(99, arrival), None, 100, 100),
                Next::Wait(100)
            );
            assert_eq!(
                choose(real_time(99, arrival), Some(100), 100, 100),
                Next::Wait(100)
            );
        }
        assert_eq!(choose(real_time(99, true), None, 11, 100), Next::Cycle(99));
        // There is no wake before the end, so the end is what to wait for.
        assert_eq!(
            choose(real_time(60, false), Some(100), 11, 100),
            Next::Wait(100)
        );
        assert_eq!(
            choose(real_time(60, false), None, 11, FOREVER),
            Next::Wait(FOREVER)
        );
    }

    #[test]
    fn a_step_passes_no_wake() {
        let step = |to, hint| choose(Driver::Step { to }, hint, 11, 100);
        assert_eq!(step(50, Some(49)), Next::Refused(Refusal::WakeBefore(49)));
        assert_eq!(step(50, Some(50)), Next::Cycle(50));
        assert_eq!(step(50, Some(51)), Next::Cycle(50));
        assert_eq!(step(11, None), Next::Cycle(11));
        assert_eq!(step(10, None), Next::Refused(Refusal::Past));
        assert_eq!(step(100, None), Next::Refused(Refusal::End));
    }
}
