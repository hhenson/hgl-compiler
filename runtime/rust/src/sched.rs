//! When the next cycle is, and which nodes a cycle wakes: what all instances
//! of a run share.
//!
//! A caller asks [`Sched::next`] for the time of a cycle, tells with
//! [`Sched::begin`] that it runs, and then walks the instances
//! ([`Instance::cycle`]). No clock is read here: the caller gives its time.

use crate::hints::{Hint, Hints};
use crate::instance::Instance;
use crate::views::{NEVER, Time};
use crate::wakes::Found;

/// The time after every cycle, core's `forever`: 2262-04-11T00:00:00Z.
pub const FOREVER: Time = 9_223_286_400_000_000;

/// The number of an instance. A run never gives one twice, so what was meant
/// for an instance that ended does not reach the one in its place.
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
    // A wake that is late comes as soon as it can.
    let hint = hint
        .map(|hint| hint.max(earliest))
        .filter(|hint| *hint < end);
    match driver {
        Driver::Simulation => hint.map_or(Next::End, Next::Cycle),
        Driver::RealTime { clock, arrival } => {
            let now = clock.max(earliest);
            match hint {
                Some(hint) if hint <= now => Next::Cycle(hint),
                _ if now >= end => Next::End,
                _ if arrival => Next::Cycle(now),
                _ => Next::Wait(hint.unwrap_or(end)),
            }
        }
        Driver::Step { to } => match hint {
            _ if to < earliest => Next::Refused(Refusal::Past),
            _ if to >= end => Next::Refused(Refusal::End),
            Some(hint) if hint < to => Next::Refused(Refusal::WakeBefore(hint)),
            _ => Next::Cycle(to),
        },
    }
}

/// What the instances of a run share: the time, and the hints of all wakes.
pub struct Sched {
    hints: Hints,
    /// How many instances have a number.
    numbered: u64,
    /// The first time that the next cycle may have.
    earliest: Time,
    end: Time,
    /// The cycle that is under way: from [`begin`](Self::begin) until the
    /// caller asks what follows.
    began: Option<Time>,
}

impl Sched {
    /// For a run whose cycles lie from `start` on and before `end` (CRUN-2).
    /// Panics if one of them is no time of a run (CRUN-3).
    pub fn new(start: Time, end: Time) -> Self {
        assert!(NEVER < start, "a graph starts at a time above 0");
        assert!(end <= FOREVER, "a run ends before `forever`");
        Sched {
            hints: Hints::new(),
            numbered: 0,
            earliest: start,
            end,
            began: None,
        }
    }

    /// How many hints it holds. A node has at most one that counts. One that
    /// is out of date is still held here until its time comes.
    pub fn hints(&self) -> usize {
        self.hints.len()
    }

    /// The number of a new instance.
    pub(crate) fn number(&mut self) -> InstanceId {
        self.numbered += 1;
        InstanceId(self.numbered)
    }

    /// Whether the cycle at `now` is under way.
    pub(crate) fn began(&self, now: Time) -> bool {
        self.began == Some(now)
    }

    pub(crate) fn hint(&mut self, at: Time, hint: Hint) {
        self.hints.push(at, hint);
    }

    /// What follows. The cycle before is over with this. It changes nothing that a program can see: hints that are
    /// out of date go, and a wake that a node withdrew makes no cycle (CAP-4,
    /// CRUN-4).
    pub fn next(&mut self, held: &mut impl Instances, driver: Driver) -> Next {
        self.began = None;
        let hint = self.first_wake(held);
        choose(driver, hint, self.earliest, self.end)
    }

    /// The earliest time at which a node wakes.
    fn first_wake(&mut self, held: &mut impl Instances) -> Option<Time> {
        while let Some((at, hint)) = self.hints.first() {
            match find(held, at, hint) {
                Found::Due => return Some(at),
                Found::Later(later) => {
                    self.hints.drop_first();
                    self.hints.push(later, hint);
                }
                Found::Nothing => self.hints.drop_first(),
            }
        }
        None
    }

    /// Begins the cycle at `now`: makes each node due whose wake has come. The
    /// caller then walks the instances. Panics if a cycle may not be then.
    pub fn begin(&mut self, held: &mut impl Instances, now: Time) {
        assert!(self.earliest <= now, "a cycle lies before the last one");
        assert!(
            now < self.end,
            "a cycle lies at the end of the run or after"
        );
        self.earliest = now + 1;
        self.began = Some(now);
        while let Some((at, hint)) = self.hints.first()
            && at <= now
        {
            self.hints.drop_first();
            match find(held, at, hint) {
                Found::Due => {
                    if let Some(instance) = held.instance(hint.instance) {
                        instance.add_due(hint.node);
                    }
                }
                Found::Later(later) => self.hints.push(later, hint),
                Found::Nothing => {}
            }
        }
    }
}

/// What a hint finds. An instance that ended, or is gone, has no wake.
fn find(held: &mut impl Instances, at: Time, hint: Hint) -> Found {
    let instance = held.instance(hint.instance);
    instance.map_or(Found::Nothing, |instance| instance.find(at, hint.node))
}

#[cfg(test)]
mod tests {
    use super::{Driver, FOREVER, Next, Refusal, choose};
    use crate::views::Time;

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

    /// CRUN-3: the clock has not moved since the last cycle at 10, or went
    /// back.
    #[test]
    fn a_cycle_is_a_step_after_the_last() {
        for clock in [3, 10] {
            assert_eq!(
                choose(real_time(clock, false), Some(11), 11, 100),
                Next::Cycle(11)
            );
            assert_eq!(
                choose(real_time(clock, true), None, 11, 100),
                Next::Cycle(11)
            );
            assert_eq!(
                choose(real_time(clock, false), Some(12), 11, 100),
                Next::Wait(12)
            );
        }
        // No wake is before the last cycle. If one were, it would not go back.
        assert_eq!(
            choose(Driver::Simulation, Some(4), 11, 100),
            Next::Cycle(11)
        );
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
            assert_eq!(choose(real_time(100, arrival), None, 11, 100), Next::End);
            assert_eq!(
                choose(real_time(100, arrival), Some(100), 11, 100),
                Next::End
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
