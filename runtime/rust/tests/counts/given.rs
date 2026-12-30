//! The counts of what a run is given: how often the clock is read, and what the log, the
//! store and the wakes of a node allocate.

use std::cell::Cell;
use std::hint::black_box;
use std::sync::Arc;

use hgl_engine::{
    Alarm, Bounds, Cx, FOREVER, Fault, Given, In, Join, Level, NodeDesc, Out, Piece, Place, Plan,
    Run, Scheduler, Timer, Wiring, stored,
};

use super::common::given::{Clocked as Gives, Script};
use super::common::members::{Act, MAP, dict};
use super::common::{START, Ticking, every};
use super::{NOTHING, counted, walk};

/// What a [`Uses`] does each time that it is evaluated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Use {
    /// It reads the two times that need no clock.
    Times,
    /// It holds [`HELD`] wakes, half of them on the wall clock, and moves one of each
    /// kind.
    Wakes,
    Logs,
    Drops,
    Stores,
}
const ALL: [Use; 5] = [Use::Times, Use::Wakes, Use::Logs, Use::Drops, Use::Stores];

const HELD: i64 = if cfg!(miri) { 10 } else { 1000 };

/// So far away that no run comes there.
const FAR: i64 = 1 << 40;

thread_local! {
    /// How often the calls of the nodes allocated, but for those that make the first wake or
    /// the first value of a key.
    static MADE: Cell<u64> = const { Cell::new(0) };
}

const fn desc(name: &'static str, line: u32) -> NodeDesc {
    let file = "counts.hgl";
    let at = Place { file, line };
    NodeDesc { name, at }
}

stored! {
    /// Its number in [`ALL`].
    struct How { how: i64 }
}

stored! {
    struct Uses { scheduler: Scheduler, count: i64 }
}
impl Uses {
    fn act(&mut self, how: Use, cx: &Cx<'_>) -> Result<(), Fault> {
        let at = Self::DESC.at;
        match how {
            Use::Times => {
                let clock = cx.clock();
                assert!(clock.next_cycle_evaluation_time() > clock.evaluation_time());
            }
            Use::Wakes => {
                self.scheduler.after(FAR, Some("0"), true, cx, at)?;
                self.scheduler.after(FAR, Some("1"), false, cx, at)?;
            }
            Use::Logs => cx.logger().message(Level::Error, "a record"),
            Use::Drops => self.scheduler.at(cx.now(), Some("a"), false, cx, at)?,
            Use::Stores => {
                let store = cx.global_state();
                store.put("count", self.count, at)?;
                assert!(store.has("count", at)? && !store.has("another", at)?);
                assert_eq!(store.get("count", at), Ok(self.count));
            }
        }
        Ok(())
    }
}
impl Piece for Uses {
    const DESC: &'static NodeDesc = &desc("uses", 3);
    const SINK: bool = true;
    const DROPS: bool = true;
    type Consts = How;
    type In = (i64,);
    type Out = ();

    fn init(_: &How) -> Result<Self, Fault> {
        let scheduler = Scheduler::new();
        Ok(Uses {
            scheduler,
            count: 0,
        })
    }

    fn timer(&mut self) -> Option<Timer<'_>> {
        Some(Timer::Scheduler(&mut self.scheduler))
    }

    fn run(
        &mut self,
        how: &How,
        _: (In<'_, i64>,),
        _: &mut Out<'_, ()>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let how = ALL[how.how as usize];
        self.count += 1;
        if self.count == 1 && how == Use::Wakes {
            for held in 0..HELD {
                let (tag, on_wall_clock) = (format!("{held}"), held % 2 == 0);
                let after = FAR + held / 2;
                self.scheduler
                    .after(after, Some(&tag), on_wall_clock, cx, Self::DESC.at)?;
            }
        }
        let (done, made) = counted(|| self.act(how, cx));
        if self.count > 1 || !matches!(how, Use::Wakes | Use::Stores) {
            MADE.set(MADE.get() + made.allocations);
        }
        done
    }
}

stored! {
    /// Asks its alarm for times, one of them past.
    struct UsesAlarm { alarm: Alarm }
}
impl Piece for UsesAlarm {
    const DESC: &'static NodeDesc = &desc("uses_alarm", 4);
    const SINK: bool = true;
    const DROPS: bool = true;
    type Consts = ();
    type In = (i64,);
    type Out = ();

    fn init((): &()) -> Result<Self, Fault> {
        let alarm = Alarm::new();
        Ok(UsesAlarm { alarm })
    }

    fn timer(&mut self) -> Option<Timer<'_>> {
        Some(Timer::Alarm(&mut self.alarm))
    }

    fn run(
        &mut self,
        (): &(),
        _: (In<'_, i64>,),
        _: &mut Out<'_, ()>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let ((), made) = counted(|| {
            for after in [5, 3, 9, 0] {
                self.alarm.at(cx.now() + after, cx);
            }
        });
        MADE.set(MADE.get() + made.allocations);
        Ok(())
    }
}

stored! {
    /// Reads how long the cycle takes, so many times.
    struct Clocked {}
}
impl Piece for Clocked {
    const DESC: &'static NodeDesc = &desc("clocked", 5);
    const SINK: bool = true;
    const CLOCKED: bool = true;
    type Consts = i64;
    type In = (i64,);
    type Out = ();

    fn init(_: &i64) -> Result<Self, Fault> {
        Ok(Clocked {})
    }

    fn run(
        &mut self,
        times: &i64,
        _: (In<'_, i64>,),
        _: &mut Out<'_, ()>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        for _ in 0..*times {
            black_box(cx.clock().now(Self::DESC.at)?);
        }
        Ok(())
    }
}

/// A plan with a tick at each microsecond, for the nodes that `wire` adds.
fn ticked(wire: impl FnOnce(&mut Wiring, hgl_engine::Wire<i64>)) -> Arc<Plan> {
    let mut wiring = Wiring::new();
    let tick = wiring.node::<Ticking>(every(1, i64::MAX), ());
    wire(&mut wiring, tick);
    Arc::new(wiring.plan())
}

fn using(how: Use) -> Arc<Plan> {
    let how = ALL.iter().position(|one| *one == how).expect("it is one");
    ticked(|wiring, tick| {
        wiring.node::<Uses>(How { how: how as i64 }, (tick,));
    })
}

/// How often a run with so many cycles reads its clock, of either time.
fn reads(plan: &Arc<Plan>, given: Given, cycles: i64) -> (usize, usize) {
    let clock = Script::new(START);
    let mut run = start(plan, given.clock(clock.clone()));
    walk(&mut run, cycles);
    run.end().expect("it stops");
    let times = clock.times();
    (times.utc_reads, times.steady_reads)
}

fn start(plan: &Arc<Plan>, given: Given) -> Run {
    let bounds = Bounds {
        start: START,
        end: FOREVER,
    };
    Run::start_with(plan, bounds, given).expect("it starts")
}

const CYCLES: i64 = if cfg!(miri) { 20 } else { 1000 };

/// Gate: where no node reads how long a cycle takes, nothing else does. One that nothing
/// uses is out of the graph (FN-3), and reads nothing.
#[test]
fn a_simulation_reads_no_clock_that_no_node_reads() {
    let unused = ticked(|wiring, tick| {
        wiring.node::<Uses>(How { how: 0 }, (tick,));
        wiring.node::<Gives>((), (tick,));
        let d = dict(wiring, vec![(0, vec![Act::Set(1, 1)])]);
        wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
            // A sink in a member keeps its `map`, and this one is none.
            inner.node::<Gives>((), (v,))
        });
    });
    assert_eq!(reads(&unused, Given::simulation(), CYCLES), (0, 0));
    // One in a member whose `map` is used, and no other node of it.
    let unused = ticked(|wiring, tick| {
        wiring.node::<Uses>(How { how: 0 }, (tick,));
        let d = dict(wiring, vec![(0, vec![Act::Set(1, 1)])]);
        let made = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
            inner.node::<Gives>((), (v,));
            inner.node::<super::common::Step>(0, (v,))
        });
        wiring.result(made);
    });
    assert_eq!(reads(&unused, Given::simulation(), CYCLES), (0, 0));
    for how in ALL {
        assert_eq!(reads(&using(how), Given::simulation(), CYCLES), (0, 0));
    }
    // One for the start, and one for each cycle and each time that a node reads.
    let cycles = CYCLES as usize;
    for times in [0, 3] {
        let clocked = ticked(|wiring, tick| {
            wiring.node::<Clocked>(times, (tick,));
        });
        let expected = 1 + cycles * (1 + times as usize);
        assert_eq!(reads(&clocked, Given::simulation(), CYCLES), (0, expected));
        let real = (cycles * times as usize, 1 + cycles);
        assert_eq!(reads(&clocked, Given::real_time(), CYCLES), real);
    }
    // In a member too, which starts in the first cycle and is woken once.
    let member = ticked(|wiring, tick| {
        wiring.node::<Uses>(How { how: 0 }, (tick,));
        let d = dict(wiring, vec![(0, vec![Act::Set(1, 1)])]);
        wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
            inner.node::<Clocked>(1, (v,));
            inner.node::<super::common::Step>(0, (v,))
        });
    });
    let expected = (0, 1 + cycles + 1);
    assert_eq!(reads(&member, Given::simulation(), CYCLES), expected);
}

/// Gate: one read for a request on the wall clock, and none for one that is not.
#[test]
fn a_request_on_the_wall_clock_reads_it_once() {
    let held = (HELD / 2) as usize;
    let expected = (held + CYCLES as usize, 0);
    assert_eq!(
        reads(&using(Use::Wakes), Given::real_time(), CYCLES),
        expected
    );
}

/// Gate: such a wake has no hint of its own kind.
#[test]
fn wakes_on_the_wall_clock_share_the_one_hint_of_their_node() {
    for given in [Given::simulation(), Given::real_time()] {
        let given = given.clock(Script::new(START + 7));
        let mut run = start(&using(Use::Wakes), given);
        // That of the source alone.
        walk(&mut run, 1);
        for _ in 0..CYCLES {
            assert_eq!(run.hints(), 2);
            walk(&mut run, 1);
        }
        run.end().expect("it stops");
    }
}

/// Gate: a record, a wake that is dropped, and a value of a key that has one.
#[test]
fn a_record_a_drop_and_a_value_allocate_nothing() {
    for plan in ALL.map(using).into_iter().chain([ticked(|wiring, tick| {
        wiring.node::<UsesAlarm>((), (tick,));
    })]) {
        // The first run on a thread makes what the nodes note.
        for _ in 0..2 {
            let given = Given::simulation().log(Level::Debug, |record| {
                assert!(record.time > START);
            });
            let mut run = start(&plan, given);
            MADE.set(0);
            walk(&mut run, 2);
            let ((), made) = counted(|| walk(&mut run, CYCLES));
            let (ended, told) = counted(|| run.end());
            ended.expect("it stops");
            assert_eq!((MADE.get(), made, told), (0, NOTHING, NOTHING));
        }
    }
}

/// Gate.
#[test]
fn a_timer_is_small() {
    assert!(size_of::<Scheduler>() <= 40);
    assert!(size_of::<Alarm>() <= 32);
}
