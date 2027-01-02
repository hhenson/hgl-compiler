//! What a run is given: the clock, wakes on the wall clock, the log, the store and the
//! bounds (CAP-3, CAP-4, CAP-6, CAP-8, CRUN-2, CRUN-3, CRUN-7).

use std::sync::Arc;

use hgl_engine::{
    Bounds, ComputerClock, Cx, Driver, FOREVER, Failure, Fault, Given, HostClock, In, Instance,
    InstanceId, Instances, Level, Next, NodeDesc, Out, Phase, Piece, Place, Plan, Run, RunConfig,
    Said, Sched, Scheduler, Time, Timer, Wiring, stored,
};

use crate::common::given::{CASES, LATE, OPENING, Records, Script, built, run_in};
use crate::common::refs::row;
use crate::common::waits::Ask::{self, After, AfterClock, AtClock};
use crate::common::waits::asks;

#[test]
fn the_cases_give_their_rows() {
    crate::run_cases(&CASES);
}

const AT: Place = Place {
    file: "given.hgl",
    line: 90,
};

/// A node of these tests.
const fn desc(name: &'static str) -> NodeDesc {
    NodeDesc { name, at: AT }
}

// --- Wakes on the wall clock ---

/// Runs a script of calls from the evaluation time 1000 on, in a body or in `start`, while
/// the wall clock says `clock`. Gives the times of the wakes, or the code of the failure.
/// Nothing is logged.
fn wakes(driver: Driver, clock: Time, script: &'static [Ask], starts: bool) -> Vec<String> {
    let mut wiring = Wiring::new();
    let made = asks(&mut wiring, script, starts, if starts { "_" } else { "7" });
    wiring.result(made);
    let bounds = Bounds {
        start: 1000,
        end: FOREVER,
    };
    let ran = run_in::<i64>(driver, bounds, Script::new(clock), wiring);
    assert_eq!(ran.records, [""; 0]);
    match ran.ended {
        Err(failed) => vec![failed.first.code.to_owned()],
        Ok(()) => {
            let time = |cell: &String| {
                let after = cell.split(' ').next().expect("a cell has its time");
                let after: Time = after.parse().expect("it is a number");
                (1000 + after).to_string()
            };
            ran.cells.iter().map(time).collect()
        }
    }
}

/// CAP-4: what is due on the wall clock already comes as soon as it can. Nothing comes
/// before its time there, or before the next cycle.
#[test]
fn a_wake_on_the_wall_clock_comes_at_its_time_there() {
    let not_positive = "schedule.non_positive_duration";
    let in_a_body: [(&'static [Ask], Time, &str); 6] = [
        (&[AfterClock(10, None)], 1500, "1510"),
        (&[After(10, None)], 1500, "1010"),
        (&[AfterClock(10, None)], 990, "1010"),
        (&[AtClock(200, None)], 1500, "1500"),
        (&[AtClock(600, None)], 1500, "1600"),
        (&[AfterClock(0, None)], 1500, not_positive),
    ];
    for (script, clock, expected) in in_a_body {
        assert_eq!(wakes(LATE, clock, script, false), [expected], "{script:?}");
    }
    let in_start: [(&'static [Ask], Time, &str); 5] = [
        (&[AfterClock(0, None)], 1003, "1003"),
        (&[AtClock(0, None)], 1003, "1003"),
        (&[AfterClock(0, None)], 1000, "1000"),
        (&[AtClock(0, None)], 1000, "1000"),
        (&[AfterClock(-1, None)], 1003, not_positive),
    ];
    for (script, clock, expected) in in_start {
        assert_eq!(wakes(LATE, clock, script, true), [expected], "{script:?}");
    }
}

/// TIME-8 checks evaluation time before applying the wall clock.
#[test]
fn stale_wall_wakes_warn_without_another_tick() {
    let requests: &[(&'static [Ask], bool)] = &[
        (&[AtClock(-5, None)], false),
        (&[AtClock(0, None)], false),
        (&[AtClock(-1, None)], true),
    ];
    for &(script, starts) in requests {
        let mut wiring = Wiring::new();
        let made = asks(&mut wiring, script, starts, if starts { "_" } else { "7" });
        wiring.result(made);
        let bounds = Bounds {
            start: 1000,
            end: FOREVER,
        };
        let ran = run_in::<i64>(LATE, bounds, Script::new(1500), wiring);
        assert_eq!(ran.ended, Ok(()));
        assert!(ran.cells.is_empty());
        assert_eq!(ran.records.len(), 1);
    }
}

/// CAP-4: the option is no part of the tag.
#[test]
fn a_wake_replaces_that_of_its_tag_on_either_clock() {
    let scripts: [(&'static [Ask], &str); 2] = [
        (&[AfterClock(10, Some("a")), After(10, Some("a"))], "1010"),
        (&[After(10, Some("a")), AfterClock(10, Some("a"))], "1510"),
    ];
    for (script, expected) in scripts {
        assert_eq!(wakes(LATE, 1500, script, false), [expected]);
        // CAP-8: in a simulation the option says nothing, whatever the time is.
        assert_eq!(wakes(Driver::Simulation, 1500, script, false), ["1010"]);
    }
}

/// CAP-4, TYPE-2: a wake after the last `datetime`, by the wall clock.
#[test]
fn a_duration_on_the_wall_clock_is_checked_from_there() {
    let script = &[AfterClock(1, None)];
    let last: Time = 253_402_300_799_999_999;
    let code = "numeric.out_of_range";
    assert_eq!(wakes(LATE, last, script, false), [code]);
    // It is a `datetime` still, and lies after the end of every run.
    assert_eq!(wakes(LATE, last - 1, script, false), [""; 0]);
}

/// TYPE-2, CAP-3, CAP-4, CAP-8. Neither a read nor a dated wall wake
/// can expose an instant outside the datetime domain.
#[test]
fn wall_clock_estimates_must_be_datetimes() {
    const FIRST: Time = -62_135_596_800_000_000;
    const LAST: Time = 253_402_300_799_999_999;
    let script = &[AtClock(1, None)];
    for utc in [FIRST - 1, LAST + 10] {
        assert_eq!(wakes(LATE, utc, script, false), ["numeric.out_of_range"]);
        let mut wiring = Wiring::new();
        let x = row(&mut wiring, "1");
        wiring.node::<Reads>((), (x,));
        let given = Given::real_time().clock(Script::new(utc));
        let bounds = Bounds {
            start: START,
            end: FOREVER,
        };
        let result = Run::start_with(&Arc::new(wiring.plan()), bounds, given);
        let failed = result.err().expect("the read in start fails").first;
        assert_eq!(failed.code, "numeric.out_of_range");
        assert_eq!(failed.phase, Phase::Start);
    }
    assert_eq!(wakes(LATE, FIRST, script, false), ["1001"]);
    assert!(wakes(LATE, LAST, script, false).is_empty());
}

const START: Time = 1000;

fn given_run(plan: &Arc<Plan>, given: Given) -> Run {
    let bounds = Bounds {
        start: START,
        end: FOREVER,
    };
    Run::start_with(plan, bounds, given).expect("it starts")
}

// --- The clock ---

stored! {
    /// Gives what it reads of its clock, `now` and then `cycle_time`, as text in its log.
    struct Reads {}
}
impl Reads {
    fn tell(cx: &Cx<'_>) -> Result<(), Fault> {
        let clock = cx.clock();
        let [now, spent] = [clock.now(Self::DESC.at)?, clock.cycle_time()];
        let next = clock.next_cycle_evaluation_time() - clock.evaluation_time();
        let text = format!("now {now}, spent {spent}, next {next}");
        cx.logger().message(Level::Info, &text);
        Ok(())
    }
}
impl Piece for Reads {
    const DESC: &'static NodeDesc = &desc("reads");
    const SINK: bool = true;
    const STARTS: bool = true;
    const STOPS: bool = true;
    const CLOCKED: bool = true;
    type Consts = ();
    type In = (i64,);
    type Out = ();

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Reads {})
    }

    fn start(&mut self, (): &(), cx: &mut Cx<'_>) -> Result<(), Fault> {
        Self::tell(cx)
    }

    fn run(
        &mut self,
        (): &(),
        _: (In<'_, i64>,),
        _: &mut Out<'_, ()>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        Self::tell(cx)
    }

    fn stop(
        &mut self,
        (): &(),
        _: (In<'_, i64>,),
        _: In<'_, ()>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        Self::tell(cx)
    }
}

/// What [`Reads`] tells in a run of two cycles. Each question for the steady time adds
/// `steps` to it.
fn told(given: Given, steps: Time) -> Vec<String> {
    let clock = Script::new(5000);
    clock.times().steps = steps;
    let mut wiring = Wiring::new();
    let x = row(&mut wiring, "1 2");
    wiring.node::<Reads>((), (x,));
    let records = Records::default();
    let given = records.of(given.clock(clock.clone()), Level::Info);
    let mut run = given_run(&Arc::new(wiring.plan()), given);
    for now in [START, START + 1] {
        // What happens between two cycles is no part of either, also a clock set back.
        clock.times().steady += 100;
        clock.times().utc -= 1500;
        run.cycle(now).expect("no node fails");
    }
    run.end().expect("it stops");
    let texts = records.take().into_iter();
    texts.map(|text| text.replace("Info reads ", "")).collect()
}

/// CAP-8: `now` is the evaluation time and what the cycle took in a simulation, and the
/// time of the wall clock in real time.
#[test]
fn a_clock_tells_the_time_of_its_run() {
    // The cycle begins at one reading. `now` is the next of a simulation, and
    // `cycle_time` the one after that.
    let expected = [
        "1000 Text(\"now 1003, spent 6, next 1\")",
        "1000 Text(\"now 1003, spent 6, next 1\")",
        "1001 Text(\"now 1004, spent 6, next 1\")",
        "1001 Text(\"now 1010, spent 12, next 1\")",
    ];
    assert_eq!(told(Given::simulation(), 3), expected);
    let expected = [
        "1000 Text(\"now 5000, spent 3, next 1\")",
        "1000 Text(\"now 3500, spent 3, next 1\")",
        "1001 Text(\"now 2000, spent 3, next 1\")",
        "1001 Text(\"now 2000, spent 6, next 1\")",
    ];
    assert_eq!(told(Given::real_time(), 3), expected);
}

/// CAP-8: also where a clock that should not go back does.
#[test]
fn a_cycle_time_is_never_below_zero() {
    for given in [Given::simulation(), Given::real_time()] {
        let told = told(given, -7);
        assert_eq!(told.len(), 4);
        assert!(told.iter().all(|text| text.contains("spent 0")), "{told:?}");
    }
}

/// It reads the clock of the computer, and so is no part of the usual tests: run it with
/// `--ignored`. How fast the computer is does not matter.
#[test]
#[ignore = "reads the clock of the computer"]
fn the_clock_of_the_computer_does_not_go_back() {
    let clock = ComputerClock::new();
    let first = clock.steady();
    assert!(first >= 0 && clock.steady() >= first);
    if !cfg!(miri) {
        // After the opening of the tests, and in microseconds: before the year 9999.
        let utc = clock.utc();
        assert!(OPENING / 2 < utc && utc < 253_402_300_800_000_000);
    }
}

// --- What a node does not say that it does ---

/// Writes a node that does what its type does not tell of, by its `const`: it reads `now`
/// (0) or `cycle_time` (1), or asks for a wake that has passed (2) or has not (3).
macro_rules! untold {
    ($name:ident, $stops:literal) => {
        stored! {
            struct $name { timer: Scheduler }
        }
        impl Piece for $name {
            const DESC: &'static NodeDesc = &desc("untold");
            const SINK: bool = true;
            const STOPS: bool = $stops;
            type Consts = i64;
            type In = (i64,);
            type Out = ();

            fn init(_: &i64) -> Result<Self, Fault> {
                let timer = Scheduler::new();
                Ok($name { timer })
            }

            fn timer(&mut self) -> Option<Timer<'_>> {
                Some(Timer::Scheduler(&mut self.timer))
            }

            fn run(
                &mut self,
                what: &i64,
                _: (In<'_, i64>,),
                _: &mut Out<'_, ()>,
                cx: &mut Cx<'_>,
            ) -> Result<(), Fault> {
                match what {
                    0 => assert!(cx.clock().now(Self::DESC.at)? > 0),
                    1 => assert!(cx.clock().cycle_time() >= 0),
                    2 => self.timer.at(cx.now(), None, false, cx, Self::DESC.at)?,
                    _ => self
                        .timer
                        .at(cx.now() + 1, None, false, cx, Self::DESC.at)?,
                }
                Ok(())
            }
        }
    };
}
untold!(Untold, false);
// It is called as the graph ends, as a node that may drop a wake is.
untold!(UntoldWithStop, true);

/// Runs one cycle of a graph with this node, and with others that tell of all that it does
/// not, before it and after it. Gives what it panics with.
fn untold<P: Piece<Consts = i64, In = (i64,), Out = ()>>(
    what: i64,
    others: bool,
    given: Given,
) -> String {
    let mut wiring = Wiring::new();
    let x = row(&mut wiring, "1");
    let others = |wiring: &mut Wiring| {
        if others {
            wiring.node::<Reads>((), (x,));
            wiring.node::<Ends>(Ending { how: 0 }, (x,));
        }
    };
    others(&mut wiring);
    wiring.node::<P>(what, (x,));
    others(&mut wiring);
    let given = given.clock(Script::new(START));
    let mut run = given_run(&Arc::new(wiring.plan()), given);
    let failed = run.cycle(START).expect_err("it panics").first;
    let found = (failed.node.name, failed.code, failed.phase);
    assert_eq!(found, ("untold", Failure::PANIC, Phase::Run));
    failed.panic.expect("it says why")
}

/// It is a fault of the emitter, and no wrong answer. What another node of the run says is
/// not said by this one, nor is it said by a `stop`.
#[test]
fn a_node_says_what_it_reads_and_what_it_may_drop() {
    for (what, name) in [
        (0, "`Piece::CLOCKED`"),
        (1, "`Piece::CLOCKED`"),
        (2, "`Piece::DROPS`"),
        (3, "`Piece::DROPS`"),
    ] {
        for others in [false, true] {
            for given in [Given::simulation, Given::real_time] {
                let said = [
                    untold::<Untold>(what, others, given()),
                    untold::<UntoldWithStop>(what, others, given()),
                ];
                assert!(said.iter().all(|said| said.ends_with(name)), "{said:?}");
            }
        }
    }
}

// --- A clock that breaks, and parts that start later ---

/// CRUN-6: a panic of the clock as a cycle begins fails the run, and its nodes stop.
#[test]
fn a_clock_that_breaks_as_a_cycle_begins_stops_the_nodes() {
    let mut wiring = Wiring::new();
    let x = row(&mut wiring, "1");
    wiring.node::<Ends>(Ending { how: 0 }, (x,));
    // It reads the clock in its `start` twice, after the start of the run. The fourth is
    // that of the cycle.
    wiring.node::<Reads>((), (x,));
    let clock = Script::new(START);
    clock.times().broken_from = 4;
    let records = Records::default();
    let given = records.of(Given::simulation().clock(clock.clone()), Level::Info);
    let mut run = given_run(&Arc::new(wiring.plan()), given);
    records.take();
    assert_eq!(run.next(Driver::Simulation), Next::Cycle(START));
    let failed = run.cycle(START).expect_err("the clock is broken");
    let first = failed.first;
    let found = (first.node.name, first.code, first.phase);
    assert_eq!(found, ("clock", Failure::PANIC, Phase::Run));
    assert_eq!(first.panic.as_deref(), Some("the clock is broken"));
    // `Reads` asks the clock in its `stop` too, and fails there.
    let stop = failed.stop.expect("a stop fails");
    assert_eq!((stop.node.name, stop.phase), ("reads", Phase::Stop));
    let stops = [
        "1000 Error ends Text(\"stops\")",
        "1000 Info ends MoreDropped(1)",
    ];
    assert_eq!(records.take(), stops);
    assert_eq!(run.end(), Ok(()));
}

/// The same at the start of a run: no node has started.
#[test]
fn a_clock_that_breaks_at_the_start_fails_the_run() {
    let mut wiring = Wiring::new();
    let x = row(&mut wiring, "1");
    wiring.node::<Reads>((), (x,));
    let clock = Script::new(START);
    clock.times().broken_from = 1;
    let given = Given::simulation().clock(clock);
    let bounds = Bounds {
        start: START,
        end: FOREVER,
    };
    let started = Run::start_with(&Arc::new(wiring.plan()), bounds, given);
    let failed = started.err().expect("the clock is broken");
    let found = (failed.first.node.name, failed.first.phase);
    assert_eq!((found, failed.stop), (("clock", Phase::Start), None));
}

/// The instances of a run whose holder the test plays.
struct Parts(Vec<Instance>);

impl Instances for Parts {
    fn instance(&mut self, id: InstanceId) -> Option<&mut Instance> {
        self.0.iter_mut().find(|part| part.id() == id)
    }
}

/// Starts a run with a graph that reads no clock, begins its cycle at the steady time 10,
/// and starts another graph at 17 which does, for the evaluation time `at`. The holder says
/// before the cycle that it may, or not. If it starts for this cycle, it is walked at 20.
/// Gives the records of that graph, and what is needed to go on.
fn a_part_joins(says: bool, at: Time) -> (Vec<String>, Sched, Parts, Script, Records) {
    let mut wiring = Wiring::new();
    let x = row(&mut wiring, "1 2");
    wiring.result(x);
    let first = Arc::new(wiring.plan());
    let mut wiring = Wiring::new();
    let x = row(&mut wiring, "1 2");
    wiring.node::<Reads>((), (x,));
    let clocked = Arc::new(wiring.plan());

    let (clock, records) = (Script::new(START), Records::default());
    let given = records.of(Given::simulation().clock(clock.clone()), Level::Info);
    let mut sched = Sched::with(START, FOREVER, given);
    let mut parts = Parts(vec![
        Instance::start(&first, START, &mut sched).expect("it starts"),
    ]);
    if says {
        sched.may_hold(&clocked);
    }
    clock.times().steady = 10;
    sched.begin(&mut parts, START).expect("the clock is right");
    parts.0[0].cycle(START, &mut sched).expect("no node fails");
    clock.times().steady = 17;
    let part = Instance::start(&clocked, at, &mut sched).expect("it starts");
    parts.0.push(part);
    clock.times().steady = 20;
    if at == START {
        parts.0[1].cycle(at, &mut sched).expect("no node fails");
    }
    (records.take(), sched, parts, clock, records)
}

/// CAP-8: the time counts from where the cycle began, also in a graph that starts in the
/// middle of it.
#[test]
fn a_part_that_joins_a_cycle_counts_from_its_beginning() {
    let (told, mut sched, mut parts, clock, records) = a_part_joins(true, START);
    let expected = [
        "1000 Info reads Text(\"now 1007, spent 7, next 1\")",
        "1000 Info reads Text(\"now 1010, spent 10, next 1\")",
    ];
    assert_eq!(told, expected);
    // The next cycle has a beginning of its own.
    let next = sched.next(&mut parts, Driver::Simulation);
    assert_eq!(next, Next::Cycle(START + 1));
    clock.times().steady = 100;
    sched
        .begin(&mut parts, START + 1)
        .expect("the clock is right");
    clock.times().steady = 105;
    for part in &mut parts.0 {
        part.cycle(START + 1, &mut sched).expect("no node fails");
    }
    let told = records.take();
    assert_eq!(
        told,
        ["1001 Info reads Text(\"now 1006, spent 5, next 1\")"]
    );
    for part in &mut parts.0 {
        part.end(sched.given()).expect("it stops");
    }
}

/// A graph that starts for a later time leaves the beginning of the cycle that is under way
/// as it is.
#[test]
fn a_part_for_a_later_time_keeps_the_beginning_of_the_cycle() {
    let (told, mut sched, mut parts, clock, records) = a_part_joins(true, START + 5);
    assert_eq!(
        told,
        ["1005 Info reads Text(\"now 1012, spent 7, next 1\")"]
    );
    // Another that joins the cycle finds the beginning at 10.
    let mut wiring = Wiring::new();
    let x = row(&mut wiring, "1");
    wiring.node::<Reads>((), (x,));
    let plan = Arc::new(wiring.plan());
    let part = Instance::start(&plan, START, &mut sched).expect("it starts");
    parts.0.push(part);
    assert_eq!(
        records.take(),
        ["1000 Info reads Text(\"now 1010, spent 10, next 1\")"]
    );
    // One that starts between two cycles counts from its start.
    sched.next(&mut parts, Driver::Simulation);
    clock.times().steady = 50;
    clock.times().steps = 1;
    let part = Instance::start(&plan, START + 6, &mut sched).expect("it starts");
    parts.0.push(part);
    assert_eq!(
        records.take(),
        ["1006 Info reads Text(\"now 1007, spent 2, next 1\")"]
    );
    for part in &mut parts.0 {
        part.end(sched.given()).expect("it stops");
    }
}

/// A holder that did not say so would get a wrong time.
#[test]
#[should_panic = "`Sched::may_hold` was to say so before"]
fn a_part_that_joins_a_cycle_was_told_of_before() {
    a_part_joins(false, START);
}

// --- The log ---

/// How the node [`Ends`] ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum How {
    Well,
    RunFails,
    RunPanics,
    StopFails,
    StopPanics,
}

stored! {
    struct Ending { how: i64 }
}

stored! {
    /// Drops two wakes in `start` and one in its body, and says that it stops.
    struct Ends { timer: Scheduler }
}
impl Ends {
    fn ends(ending: &Ending, fails: How, panics: How) -> Result<(), Fault> {
        assert!(ending.how != panics as i64, "told to panic");
        if ending.how == fails as i64 {
            return Err(Fault::new("test.told", AT));
        }
        Ok(())
    }
}
impl Piece for Ends {
    const DESC: &'static NodeDesc = &desc("ends");
    const SINK: bool = true;
    const STARTS: bool = true;
    const STOPS: bool = true;
    const DROPS: bool = true;
    type Consts = Ending;
    type In = (i64,);
    type Out = ();

    fn init(_: &Ending) -> Result<Self, Fault> {
        let timer = Scheduler::new();
        Ok(Ends { timer })
    }

    fn timer(&mut self) -> Option<Timer<'_>> {
        Some(Timer::Scheduler(&mut self.timer))
    }

    fn start(&mut self, _: &Ending, cx: &mut Cx<'_>) -> Result<(), Fault> {
        self.timer
            .at(cx.now() - 1, None, false, cx, Self::DESC.at)?;
        self.timer
            .at(cx.now() - 2, Some("a"), false, cx, Self::DESC.at)?;
        Ok(())
    }

    fn run(
        &mut self,
        ending: &Ending,
        _: (In<'_, i64>,),
        _: &mut Out<'_, ()>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        self.timer.at(cx.now(), None, false, cx, Self::DESC.at)?;
        Self::ends(ending, How::RunFails, How::RunPanics)
    }

    fn stop(
        &mut self,
        ending: &Ending,
        _: (In<'_, i64>,),
        _: In<'_, ()>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        cx.logger().message(Level::Error, "stops");
        Self::ends(ending, How::StopFails, How::StopPanics)
    }
}

/// How the end of a run of [`Ends`] fails whose log panics at the count of the wakes that
/// were dropped.
fn ends_with_a_broken_log(how: How) -> Failure {
    let mut wiring = Wiring::new();
    let x = row(&mut wiring, "1");
    wiring.node::<Ends>(Ending { how: how as i64 }, (x,));
    let given = Given::simulation().log(Level::Info, |record| {
        assert!(
            !matches!(record.said, Said::MoreDropped(_)),
            "the log is full"
        );
    });
    let mut run = given_run(&Arc::new(wiring.plan()), given);
    run.cycle(START).expect("no node fails");
    run.end().expect_err("the log panics")
}

/// CRUN-6: a log that panics after a `stop` does not hide how that failed.
#[test]
fn a_log_that_panics_does_not_hide_the_failure_of_a_stop() {
    let how = |how| {
        let failed = ends_with_a_broken_log(how);
        assert_eq!((failed.node.name, failed.phase), ("ends", Phase::Stop));
        (failed.code, failed.panic)
    };
    let panics = |said: &str| (Failure::PANIC, Some(said.to_owned()));
    assert_eq!(how(How::StopFails), ("test.told", None));
    assert_eq!(how(How::StopPanics), panics("told to panic"));
    assert_eq!(how(How::Well), panics("the log is full"));
}

/// The records of a run of [`Ends`], down to a level, and how it failed.
fn records_of(how: How, level: Level) -> (Vec<String>, Option<(&'static str, Phase)>) {
    let mut wiring = Wiring::new();
    let x = row(&mut wiring, "1");
    wiring.node::<Ends>(Ending { how: how as i64 }, (x,));
    let records = Records::default();
    let given = records.of(Given::simulation(), level);
    let mut run = given_run(&Arc::new(wiring.plan()), given);
    let ran = run.cycle(START).map_err(|failed| failed.first);
    let ended = ran.and_then(|()| run.end());
    let failed = ended.err().map(|failed| (failed.code, failed.phase));
    (records.take(), failed)
}

/// CAP-4: the count comes after the `stop`, however the run and the `stop` end. A drop is
/// never a failure.
#[test]
fn the_count_of_dropped_wakes_is_logged_however_a_node_ends() {
    let expected = [
        "1000 Warning ends Dropped(999)",
        "1000 Error ends Text(\"stops\")",
        "1000 Info ends MoreDropped(2)",
    ];
    for (how, failed) in [
        (How::Well, None),
        (How::RunFails, Some(("test.told", Phase::Run))),
        (How::RunPanics, Some((Failure::PANIC, Phase::Run))),
        (How::StopFails, Some(("test.told", Phase::Stop))),
        (How::StopPanics, Some((Failure::PANIC, Phase::Stop))),
    ] {
        let (records, ended) = records_of(how, Level::Debug);
        assert_eq!(
            (&*records, ended),
            (&expected.map(String::from)[..], failed)
        );
    }
}

/// CAP-8: a record below the level of the log does not come to the caller.
#[test]
fn a_log_has_the_records_from_its_level_on() {
    for (level, count) in [
        (Level::Debug, 3),
        (Level::Info, 3),
        (Level::Warning, 2),
        (Level::Error, 1),
    ] {
        assert_eq!(records_of(How::Well, level).0.len(), count, "{level:?}");
    }
}

/// core's `log_levels_are_ordered_as_declared`
#[test]
fn the_levels_rise_in_the_order_of_core() {
    let levels = [Level::Debug, Level::Info, Level::Warning, Level::Error];
    assert!(levels.is_sorted());
    assert_eq!(levels.map(|level| level as i64), [0, 1, 2, 3]);
}

// --- The store ---

/// CAP-6, CRUN-8, TIME-12, ERR-17: only the run can use its output key.
#[test]
fn the_run_owns_its_output_key() {
    let wiring = Wiring::new();
    let store = wiring.global_state();
    let reserved = Fault::new("store.reserved_key", AT);
    assert_eq!(store.put("run.output", 1_i64, AT), Err(reserved.clone()));
    assert_eq!(store.get::<i64>("run.output", AT), Err(reserved.clone()));
    assert_eq!(store.has("run.output", AT), Err(reserved));

    assert_eq!(store.has("run.output.extra", AT), Ok(false));
    assert_eq!(store.put("run.output.extra", 2_i64, AT), Ok(()));
    assert_eq!(store.has("run.output.extra", AT), Ok(true));
    assert_eq!(store.get("run.output.extra", AT), Ok(2_i64));
}

/// CAP-6: the first `get` or `put` of a key binds its type, a `get` that fails too. A `has`
/// binds nothing. A call that fails changes nothing.
#[test]
fn the_first_use_of_a_key_binds_its_type() {
    let wiring = Wiring::new();
    let store = wiring.global_state();
    let failed = |code| Fault::new(code, AT);
    assert_eq!(store.has("a", AT), Ok(false));
    assert_eq!(store.get::<i64>("a", AT), Err(failed("value.missing_key")));
    assert_eq!(store.has("a", AT), Ok(false));
    assert_eq!(store.put("a", true, AT), Err(failed("store.key_type")));
    assert_eq!(store.get::<bool>("a", AT), Err(failed("store.key_type")));
    // The nullable type is another one.
    let null = None::<i64>;
    assert_eq!(store.put("a", null, AT), Err(failed("store.key_type")));
    assert_eq!(store.has("a", AT), Ok(false));
    assert_eq!(store.put("a", 7_i64, AT), Ok(()));
    assert_eq!(
        store.put("a", "text".to_owned(), AT),
        Err(failed("store.key_type"))
    );
    assert_eq!(
        (store.has("a", AT), store.get("a", AT)),
        (Ok(true), Ok(7_i64))
    );
    // `has` on a key that it was asked for before.
    assert_eq!(store.has("b", AT), Ok(false));
    assert_eq!(store.put("b", null, AT), Ok(()));
    assert_eq!(
        (store.has("b", AT), store.get("b", AT)),
        (Ok(true), Ok(null))
    );
}

/// CRUN-7: each run of a plan begins with what its wiring put, and nothing of another run,
/// also while that goes on.
#[test]
fn each_run_begins_with_the_store_of_the_wiring() {
    let mut wiring = Wiring::new();
    let made = built(&mut wiring, "1 2");
    wiring.result(made);
    let plan = Arc::new(wiring.plan());
    let mut runs: Vec<Run> = (0..2)
        .map(|_| given_run(&plan, Given::simulation()))
        .collect();
    for (now, expected) in [(START, 101), (START + 1, 102)] {
        for run in &mut runs {
            run.cycle(now).expect("no node fails");
            let result = run.root().result::<i64>().expect("it has a result");
            assert_eq!(result.value(), Some(&expected));
        }
    }
    runs.iter_mut().for_each(|run| run.end().expect("it stops"));
    let mut last = given_run(&plan, Given::simulation());
    last.cycle(START).expect("no node fails");
    let result = last.root().result::<i64>().expect("it has a result");
    assert_eq!(result.value(), Some(&101));
    last.end().expect("it stops");
}

// --- The bounds ---

/// CRUN-2: without a start, a run in real time starts at the present, and its length
/// counts from there.
#[test]
fn a_run_in_real_time_starts_at_the_present() {
    let clock = Script::new(OPENING);
    let given = || Given::real_time().clock(clock.clone());
    let length = Some(5);
    let config = RunConfig {
        length,
        ..RunConfig::default()
    };
    let bounds = |start, end| Ok(Bounds { start, end });
    assert_eq!(config.bounds(&given()), bounds(OPENING, OPENING + 5));
    let none = RunConfig::default();
    assert_eq!(none.bounds(&given()), bounds(OPENING, FOREVER));
    assert_eq!(clock.times().utc_reads, 2);
    // A start that it is given needs no clock, and nor does a simulation.
    let start = Some(77);
    let config = RunConfig { start, ..config };
    assert_eq!(config.bounds(&given()), bounds(77, 82));
    let simulation = Given::simulation().clock(clock.clone());
    assert_eq!(none.bounds(&simulation), bounds(1, FOREVER));
    assert_eq!(clock.times().utc_reads, 2);
    // A clock that is wrong gives no bounds that are.
    clock.times().utc = -1;
    assert_eq!(none.bounds(&given()).unwrap_err().code, "run.bounds");
}

/// CRUN-3: the least and the greatest that are right, and those beyond them.
#[test]
fn start_is_above_never_and_end_is_below_forever() {
    let refused = Err("run.bounds");
    let gives = |start, end, length| {
        let config = RunConfig { start, end, length };
        let bounds = config
            .bounds(&Given::simulation())
            .map_err(|failure| failure.code);
        bounds.map(|bounds| (bounds.start, bounds.end))
    };
    let last = FOREVER - 1;
    assert_eq!(gives(Some(1), None, None), Ok((1, FOREVER)));
    assert_eq!(gives(Some(-1), None, None), refused);
    assert_eq!(gives(Some(Time::MAX), None, None), refused);
    assert_eq!(gives(Some(last), None, None), Ok((last, FOREVER)));
    assert_eq!(gives(Some(FOREVER), None, None), Ok((FOREVER, FOREVER)));
    assert_eq!(gives(Some(5), Some(last), None), Ok((5, last)));
    assert_eq!(gives(Some(5), None, Some(last - 5)), Ok((5, last)));
    assert_eq!(gives(Some(5), None, Some(last - 4)), refused);
    assert_eq!(gives(Some(5), None, Some(Time::MAX)), refused);
}

/// RUN-4, RUN-5, CRUN-3: the end or the cycle ceiling excludes a replay
/// due at startup. Nodes still start and stop at the requested time.
#[test]
fn a_run_without_time_starts_and_stops_its_nodes() {
    let mut wiring = Wiring::new();
    let x = row(&mut wiring, "1");
    wiring.node::<Ends>(Ending { how: 0 }, (x,));
    let plan = Arc::new(wiring.plan());
    let ended = [START, START - 1, -5].map(|end| (START, Some(end)));
    // The exclusive ceiling, forever and 2300-01-01 UTC.
    let late = [FOREVER - 1, FOREVER, 10_413_792_000_000_000].map(|start| (start, None));
    for (start, end) in ended.into_iter().chain(late) {
        let records = Records::default();
        let given = records.of(Given::simulation(), Level::Info);
        let bounds = RunConfig {
            start: Some(start),
            end,
            length: None,
        }
        .bounds(&given)
        .unwrap();
        let mut run = Run::start_with(&plan, bounds, given).expect("it starts");
        assert_eq!(run.next(Driver::Simulation), Next::End);
        run.end().expect("it stops");
        let expected = [
            format!("{start} Warning ends Dropped({})", start - 1),
            format!("{start} Error ends Text(\"stops\")"),
            format!("{start} Info ends MoreDropped(1)"),
        ];
        assert_eq!(records.take(), expected);
    }
}

/// A run with all that it is given goes to another thread.
#[test]
fn a_run_goes_to_another_thread() {
    fn goes<T: Send>() {}
    goes::<Run>();
    goes::<Plan>();
}

/// A log that panics is a panic of the node that wrote, and the run ends.
#[test]
fn a_log_that_panics_ends_the_run() {
    let mut wiring = Wiring::new();
    let x = row(&mut wiring, "1 2");
    wiring.node::<Reads>((), (x,));
    let given = Given::simulation().clock(Script::new(START));
    let given = given.log(Level::Info, |record| {
        assert!(record.time == START, "the log is full");
    });
    let mut run = given_run(&Arc::new(wiring.plan()), given);
    run.cycle(START).expect("no node fails");
    let failed = run.cycle(START + 1).expect_err("the log panics").first;
    assert_eq!((failed.node.name, failed.phase), ("reads", Phase::Run));
    assert_eq!(failed.panic.as_deref(), Some("the log is full"));
}

/// CRUN-2, CRUN-6. Neither a caller nor a driver can restart the clock.
#[test]
fn ended_run_ignores_every_driver() {
    for fail in [false, true] {
        let mut wiring = Wiring::new();
        let x = row(&mut wiring, "1");
        wiring.node::<Reads>((), (x,));
        let clock = Script::new(START);
        let given = Given::real_time().clock(clock.clone());
        let mut run = given_run(&Arc::new(wiring.plan()), given);
        if fail {
            let next = clock.times().steady_reads + 1;
            clock.times().broken_from = next;
            run.cycle(START).unwrap_err();
        } else {
            run.end().unwrap();
        }
        for driver in [
            Driver::Simulation,
            Driver::Step { to: START + 1 },
            Driver::RealTime {
                clock: START,
                arrival: false,
            },
            Driver::RealTime {
                clock: START,
                arrival: true,
            },
        ] {
            assert_eq!(run.next(driver), Next::End);
        }
        let before = clock.times().steady_reads;
        run.cycle(START + 1).unwrap();
        assert_eq!(clock.times().steady_reads, before);
    }
}

/// CRUN-6, END-4. Both kinds of final change remain observable after end.
#[test]
fn ended_instance_keeps_the_last_result() {
    for lost in [false, true] {
        let mut wiring = Wiring::new();
        let x = row(&mut wiring, "1 null");
        wiring.result(x);
        let mut sched = Sched::new(10, 20);
        let mut part = Instance::start(&Arc::new(wiring.plan()), 10, &mut sched).unwrap();
        for now in 10..=10 + i64::from(lost) {
            sched.begin(&mut part, now).unwrap();
            part.cycle(now, &mut sched).unwrap();
        }
        part.end(sched.given()).unwrap();
        for now in [12, 13] {
            let result = part.result::<i64>().unwrap();
            assert_eq!((result.modified(), result.lost()), (!lost, lost));
            part.cycle(now, &mut sched).unwrap();
        }
    }
}

/// CRUN-1, CRUN-6. The default start reads UTC before any node exists.
#[test]
fn bounds_catch_a_broken_wall_clock() {
    struct Broken;
    impl HostClock for Broken {
        fn utc(&self) -> Time {
            panic!("broken UTC")
        }
        fn steady(&self) -> Time {
            unreachable!()
        }
    }
    let given = Given::real_time().clock(Broken);
    let failure = RunConfig::default().bounds(&given).unwrap_err();
    assert_eq!(
        (failure.node.name, failure.phase, failure.code),
        ("clock", Phase::Start, Failure::PANIC)
    );
    assert_eq!(failure.panic.as_deref(), Some("broken UTC"));
}

/// CRUN-2, CRUN-3, TYPE-2. A negative length can give an empty run only
/// where its end is still a datetime.
#[test]
fn bounds_check_the_first_datetime() {
    const FIRST: Time = -62_135_596_800_000_000;
    let bounds = |length| {
        RunConfig {
            start: Some(1),
            length: Some(length),
            end: None,
        }
        .bounds(&Given::simulation())
        .map_err(|failure| failure.code)
    };
    assert_eq!(bounds(FIRST - 1).unwrap().end, FIRST);
    assert_eq!(bounds(FIRST - 2), Err("run.bounds"));
    assert_eq!(bounds(Time::MIN), Err("run.bounds"));
}

/// CAP-4, TIME-8. A rejected delay never samples UTC. An accepted one
/// samples it once, including zero in start.
#[test]
fn a_wall_delay_is_checked_before_reading_utc() {
    let cases: &[(bool, &'static [Ask], usize)] = &[
        (true, &[AfterClock(-1, None)], 0),
        (false, &[AfterClock(0, None)], 0),
        (true, &[AfterClock(0, None)], 1),
        (false, &[AfterClock(1, None)], 1),
    ];
    for &(starts, script, reads) in cases {
        let mut wiring = Wiring::new();
        let made = asks(&mut wiring, script, starts, "7");
        wiring.result(made);
        let clock = Script::new(START);
        let bounds = Bounds {
            start: START,
            end: FOREVER,
        };
        let ran = run_in::<i64>(LATE, bounds, clock.clone(), wiring);
        if reads == 0 {
            let failure = ran.ended.unwrap_err().first;
            assert_eq!(failure.code, "schedule.non_positive_duration");
            assert_eq!(
                failure.phase,
                if starts { Phase::Start } else { Phase::Run }
            );
        } else {
            ran.ended.unwrap();
        }
        assert_eq!(clock.times().utc_reads, reads, "{script:?}");
    }
}
