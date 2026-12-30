//! Nodes that use what their run is given, the clock, the log and the store: the programs
//! of `given.hgl`, and core's cases of `run_store.hgl`, `capability_members.hgl` and
//! `run_lifecycle.hgl`, with those of `scheduled_wakes.hgl` that need a clock.
//!
//! A row is a text as in [`refs`](super::refs). A bool is 0 or 1 here, and what a case
//! gives as a list or a tuple is a number, which its node explains.
//!
//! No test reads the computer's clock for a time that it compares: a [`Script`] stands in
//! for it. The engine's own tests run the cases too, with walks that are left in the
//! middle.

use std::sync::{Arc, Mutex, MutexGuard};

use hgl_engine::{
    Alarm, Bounds, Cx, Dict, Driver, FOREVER, Failures, Fault, Given, HostClock, In, Join, Level,
    LogRecord, NodeDesc, Out, Piece, Place, RunConfig, Scheduler, Time, Timer, Wire, Wiring,
    stored,
};

use super::members::Act::{Remove, Set};
use super::members::{Act, MAP, Shown, drive_given};
use super::refs::{keyed, row, words};
use super::waits::Ask::{self, After, AfterClock, AtClock, Cancel, Reset};
use super::waits::{asks, waits};

/// A node of these programs.
const fn desc(name: &'static str, line: u32) -> NodeDesc {
    let file = "given.hgl";
    let at = Place { file, line };
    NodeDesc { name, at }
}

// --- What a run is given ---

/// What the clock of a test says, and how often it was asked.
#[derive(Debug, Default)]
pub struct Times {
    pub utc: Time,
    pub steady: Time,
    /// What each question for the steady time adds to it, for the next one.
    pub steps: Time,
    pub utc_reads: usize,
    pub steady_reads: usize,
    /// From the question for the steady time with this number on, the first being 1, it
    /// panics. 0 is never.
    pub broken_from: usize,
}

/// A clock that says what a test wrote. A copy of it is the same clock.
#[derive(Clone, Default)]
pub struct Script(Arc<Mutex<Times>>);

impl Script {
    pub fn new(utc: Time) -> Self {
        let clock = Script::default();
        clock.times().utc = utc;
        clock
    }

    pub fn times(&self) -> MutexGuard<'_, Times> {
        self.0.lock().expect("no test panics with it")
    }
}

impl HostClock for Script {
    fn utc(&self) -> Time {
        let mut times = self.times();
        times.utc_reads += 1;
        times.utc
    }

    fn steady(&self) -> Time {
        let mut times = self.times();
        times.steady_reads += 1;
        let now = times.steady;
        times.steady += times.steps;
        let broken = times.broken_from != 0 && times.steady_reads >= times.broken_from;
        // A test asks the script afterwards.
        drop(times);
        assert!(!broken, "the clock is broken");
        now
    }
}

/// The records of a run, each as `TIME Level node Said(..)`.
#[derive(Clone, Default)]
pub struct Records(Arc<Mutex<Vec<String>>>);

impl Records {
    /// Those since the last call.
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.lock().expect("no test panics with it"))
    }

    /// `given`, with a log that is kept here.
    pub fn of(&self, given: Given, level: Level) -> Given {
        let Records(kept) = self.clone();
        given.log(level, move |record: &LogRecord<'_>| {
            let LogRecord {
                level,
                node,
                time,
                said,
            } = record;
            let text = format!("{time} {level:?} {} {said:?}", node.name);
            kept.lock().expect("no test panics with it").push(text);
        })
    }
}

/// What a run did: its cells, how it ended, and its log.
pub struct Ran {
    pub cells: Vec<String>,
    pub ended: Result<(), Failures>,
    pub records: Vec<String>,
}

impl Ran {
    /// How it failed, as `code, in Phase of node`.
    pub fn failed(&self) -> String {
        let failed = &self.ended.as_ref().expect_err("it fails").first;
        format!(
            "{}, in {:?} of {}",
            failed.code, failed.phase, failed.node.name
        )
    }
}

/// Runs a graph with a clock and the log's level `info`, a simulation or in real time. A
/// wake in real time comes late, and at its own time.
pub fn run_in<T: Shown>(driver: Driver, bounds: Bounds, clock: Script, wiring: Wiring) -> Ran {
    let records = Records::default();
    let given = match driver {
        Driver::RealTime { .. } => Given::real_time(),
        _ => Given::simulation(),
    };
    let given = records.of(given.clock(clock), Level::Info);
    let mut cells = Vec::new();
    let after = |time: Time, result: In<'_, T>| {
        if result.modified() || result.lost() {
            let lost = if result.lost() { "lost " } else { "" };
            cells.push(format!("{time} {lost}{}", T::change(result)));
        }
    };
    let ended = drive_given(bounds, driver, given, wiring, |_| {}, after);
    Ran {
        cells,
        ended,
        records: records.take(),
    }
}

/// The clock of a run in real time for the engine's choice of a cycle: all that is due
/// before the end has come.
pub const LATE: Driver = Driver::RealTime {
    clock: FOREVER,
    arrival: false,
};

/// The bounds of a run that starts with the earliest time, 1, as hgraph's do.
const FROM_1: Bounds = Bounds {
    start: 1,
    end: FOREVER,
};

/// Simulates a program from the earliest time on.
fn simulated<T: Shown>(wire: impl FnOnce(&mut Wiring) -> Wire<T>) -> Ran {
    let mut wiring = Wiring::new();
    let made = wire(&mut wiring);
    wiring.result(made);
    let clock = Script::default();
    // Time goes on between two reads.
    clock.times().steps = 1;
    run_in::<T>(Driver::Simulation, FROM_1, clock, wiring)
}

/// Compares the row of a program that does not fail.
#[track_caller]
fn shows(expected: &str, wire: impl FnOnce(&mut Wiring) -> Wire<i64>) {
    let ran = simulated(wire);
    assert_eq!(ran.ended, Ok(()));
    assert_eq!(ran.cells, cells(expected));
}

/// The cells that a row says.
fn cells(row: &str) -> Vec<String> {
    let cells = words(row).filter(|(_, word)| *word != "_");
    cells.map(|(time, word)| format!("{time} {word}")).collect()
}

/// Compares the row of a program that fails, and how.
#[track_caller]
fn fails(expected: &str, how: &str, wire: impl FnOnce(&mut Wiring) -> Wire<i64>) {
    let ran = simulated(wire);
    assert_eq!((ran.failed(), ran.cells), (how.to_owned(), cells(expected)));
}

// --- The nodes of `given.hgl` ---

node! {
    /// A bit for each property of the clock that is as CAP-8 has it.
    Clocked, 1, {},
    (_x: i64) -> i64,
    |_own, out, cx| {
        let clock = cx.clock();
        let spent = clock.cycle_time();
        let now = clock.now(Self::DESC.at)?;
        let bits = [
            spent >= 0,
            now >= clock.evaluation_time() + spent,
            clock.next_cycle_evaluation_time() == clock.evaluation_time() + 1,
        ];
        out.write(bits.iter().rev().fold(0, |all, bit| 2 * all + i64::from(*bit)));
    }
    const CLOCKED: bool = true;
}

node! {
    /// `put(global_state, "sample", x)`
    Save, 2, {},
    (x: i64) -> i64,
    |_own, out, cx| {
        if let Some(&x) = x.value() {
            cx.global_state().put("sample", x, Self::DESC.at)?;
            out.write(x);
        }
    }
}

node! {
    /// The sample, or -1, when it is asked. It is evaluated after what `after` reads.
    Saved, 3, {},
    (_after: i64, probe: i64) -> i64,
    |_own, out, cx| {
        if probe.modified() {
            let store = cx.global_state();
            let there = store.has("sample", Self::DESC.at)?;
            out.write(if there { store.get("sample", Self::DESC.at)? } else { -1 });
        }
    }
}

node! {
    /// An absent key fails at the read.
    Absent, 4, {},
    (x: i64) -> i64,
    |_own, out, cx| {
        let x = *x.value().expect("it ticks");
        out.write(if x == 0 { cx.global_state().get("nothing", Self::DESC.at)? } else { x });
    }
}

node! {
    /// The first of two finds, as it stops, what the second put as that stopped.
    Remembers, 5, { first: bool = false },
    (x: i64) -> i64,
    |_own, out, _cx| {
        if let Some(&x) = x.value() {
            out.write(x);
        }
    }
    const STARTS: bool = true;
    const STOPS: bool = true;

    fn start(&mut self, (): &(), cx: &mut Cx<'_>) -> Result<(), Fault> {
        self.first = !cx.global_state().has("started", Self::DESC.at)?;
        cx.global_state().put("started", true, Self::DESC.at)
    }

    fn stop(
        &mut self,
        (): &(),
        (x,): (In<'_, i64>,),
        _: In<'_, i64>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let (store, at) = (cx.global_state(), Self::DESC.at);
        if self.first {
            let last: i64 = store.get("last", at)?;
            let quotient = 1_i64.checked_div(last);
            quotient.ok_or(Fault::new("numeric.division_by_zero", at))?;
        } else if let Some(&x) = x.value() {
            store.put("last", x, at)?;
        }
        Ok(())
    }
}

node! {
    /// Starts with what the wiring put, and adds to it.
    Based, 6, { base: i64 = 0 },
    (x: i64) -> i64,
    |own, out, cx| {
        if let Some(&x) = x.value() {
            let (store, at) = (cx.global_state(), Self::DESC.at);
            store.put("base", own.base + x, at)?;
            out.write(store.get("base", at)?);
        }
    }
    const STARTS: bool = true;

    fn start(&mut self, (): &(), cx: &mut Cx<'_>) -> Result<(), Fault> {
        self.base = cx.global_state().get("base", Self::DESC.at)?;
        Ok(())
    }
}

node! {
    /// Counts the starts, and leaves its own number as it stops.
    Leaves, 7, { nth: i64 = 0 },
    (v: i64) -> i64,
    |own, out, _cx| {
        if let Some(v) = v.value() {
            out.write(v * 10 + own.nth);
        }
    }
    const STARTS: bool = true;
    const STOPS: bool = true;

    fn start(&mut self, (): &(), cx: &mut Cx<'_>) -> Result<(), Fault> {
        let (store, at) = (cx.global_state(), Self::DESC.at);
        let before = if store.has("starts", at)? { store.get("starts", at)? } else { 0 };
        self.nth = before + 1;
        store.put("starts", self.nth, at)
    }

    fn stop(
        &mut self,
        (): &(),
        _: (In<'_, i64>,),
        _: In<'_, i64>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        cx.global_state().put("left", self.nth, Self::DESC.at)
    }
}

node! {
    /// What the last member that stopped left, or -1.
    Left, 8, {},
    (_d: Dict<i64, i64>, probe: i64) -> i64,
    |_own, out, cx| {
        if probe.modified() {
            let store = cx.global_state();
            out.write(if store.has("left", Self::DESC.at)? { store.get("left", Self::DESC.at)? } else { -1 });
        }
    }
}

node! {
    /// A duration above 0, or else a time, on the wall clock.
    Wall, 9, { timer: Scheduler = Scheduler::new() },
    (x: i64) -> i64,
    |own, out, cx| {
        let Some(&value) = x.value() else { return Ok(()) };
        if own.timer.is_scheduled_now() {
            out.write(-value);
        } else if x.modified() {
            if value > 0 {
                own.timer.after(value, Some("a"), true, cx, Self::DESC.at)?;
            } else {
                own.timer.at(cx.now() + value, Some("a"), true, cx, Self::DESC.at)?;
            }
            out.write(value);
        }
    }
    const DROPS: bool = true;

    fn timer(&mut self) -> Option<Timer<'_>> {
        Some(Timer::Scheduler(&mut self.timer))
    }
}

node! {
    /// Each value asks for a time that has passed.
    Drops, 10, { timer: Scheduler = Scheduler::new() },
    (x: i64) -> i64,
    |own, out, cx| {
        if let Some(&x) = x.value() {
            own.timer.at(cx.now() - x, None, false, cx, Self::DESC.at)?;
            out.write(x);
        }
    }
    const DROPS: bool = true;

    fn timer(&mut self) -> Option<Timer<'_>> {
        Some(Timer::Scheduler(&mut self.timer))
    }
}

node! {
    /// The same with an alarm.
    DropsAlarm, 11, { timer: Alarm = Alarm::new() },
    (x: i64) -> i64,
    |own, out, cx| {
        if let Some(&value) = x.value() && x.modified() {
            own.timer.at(cx.now() - value, cx);
            out.write(value);
        }
    }
    const DROPS: bool = true;

    fn timer(&mut self) -> Option<Timer<'_>> {
        Some(Timer::Alarm(&mut self.timer))
    }
}

node! {
    /// One record of each level, and one at that of the log, which it gives.
    Logs, 12, {},
    (_x: i64) -> i64,
    |_own, out, cx| {
        let logger = cx.logger();
        logger.message(Level::Debug, "a debug record");
        logger.message(Level::Info, "an info record");
        logger.message(Level::Warning, "a warning record");
        logger.message(Level::Error, "an error record");
        logger.message(logger.level(), "at the level");
        out.write(logger.level() as i64);
    }
}

node! {
    /// `when { return x }`
    Each, 13, {},
    (x: i64) -> i64,
    |_own, out, _cx| {
        if let Some(&x) = x.value() {
            out.write(x);
        }
    }
}

// --- The programs of `given.hgl`, with the inputs of its tests ---

/// A node of one input over a row.
fn over<P: Piece<Consts = (), In = (i64,), Out = i64>>(wiring: &mut Wiring, x: &str) -> Wire<i64> {
    let x = row(wiring, x);
    wiring.node::<P>((), (x,))
}

pub fn clocked(wiring: &mut Wiring, x: &str) -> Wire<i64> {
    over::<Clocked>(wiring, x)
}

pub fn stored_sample(wiring: &mut Wiring, x: &str, probe: &str) -> Wire<i64> {
    let (x, probe) = (row(wiring, x), row(wiring, probe));
    let saved = wiring.node::<Save>((), (x,));
    wiring.node::<Saved>((), (saved, probe))
}

pub fn absent(wiring: &mut Wiring, x: &str) -> Wire<i64> {
    over::<Absent>(wiring, x)
}

pub fn two_stops(wiring: &mut Wiring, x: &str) -> Wire<i64> {
    let inner = over::<Remembers>(wiring, x);
    wiring.node::<Remembers>((), (inner,))
}

pub fn built(wiring: &mut Wiring, x: &str) -> Wire<i64> {
    put_base(wiring);
    over::<Based>(wiring, x)
}

/// `put(global_state, "base", 100)`, where a graph is built.
fn put_base(wiring: &Wiring) {
    let put = wiring.global_state().put("base", 100_i64, Based::DESC.at);
    put.expect("the key has no type yet");
}

pub fn stored_by_members(wiring: &mut Wiring) -> Wire<i64> {
    let d: [&[Act]; 6] = [
        &[Set(1, 1)],
        &[Set(2, 2)],
        &[Remove(1)],
        &[],
        &[Set(1, 3)],
        &[Remove(1)],
    ];
    let (d, probe) = (keyed(wiring, &d), row(wiring, "1 2 _ 3 _ _ 4"));
    let made = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
        inner.node::<Leaves>((), (v,))
    });
    wiring.node::<Left>((), (made, probe))
}

pub fn wall(wiring: &mut Wiring, x: &str) -> Wire<i64> {
    over::<Wall>(wiring, x)
}

pub fn drops(wiring: &mut Wiring, x: &str) -> Wire<i64> {
    over::<Drops>(wiring, x)
}

pub fn drops_alarm(wiring: &mut Wiring, x: &str) -> Wire<i64> {
    over::<DropsAlarm>(wiring, x)
}

pub fn drops_in_members(wiring: &mut Wiring) -> Wire<Dict<i64, i64>> {
    let d: [&[Act]; 4] = [
        &[Set(1, 1), Set(2, 1)],
        &[Set(1, 2)],
        &[Remove(1)],
        &[Set(1, 3)],
    ];
    let d = keyed(wiring, &d);
    wiring.map(MAP, Join::Inner, (d,), |inner, (x,)| {
        inner.node::<Drops>((), (x,))
    })
}

pub fn logs(wiring: &mut Wiring, x: &str) -> Wire<i64> {
    over::<Logs>(wiring, x)
}

pub fn each(wiring: &mut Wiring, x: &str) -> Wire<i64> {
    over::<Each>(wiring, x)
}

/// 2026-01-05T09:30:00Z
pub const OPENING: Time = 1_767_605_400_000_000;

/// core's `latest_end`
const LATEST_END: Time = FOREVER - 1;

/// The configurations of the tests of `each`, by name, with their row and what they give:
/// cells, or a code.
pub const BOUNDS: [(&str, RunConfig, &str, Result<&str, &str>); 10] = {
    const fn config(start: Option<Time>, end: Option<Time>, length: Option<Time>) -> RunConfig {
        RunConfig { start, end, length }
    }
    const O: Option<Time> = Some(OPENING);
    const L: Option<Time> = Some(LATEST_END);
    let minute = Some(OPENING - 60_000_000);
    let early = Some(LATEST_END - 2);
    let refused = Err("run.bounds");
    let both = Err("run.end_and_length");
    [
        (
            "bounds_length",
            config(None, None, Some(3)),
            "1 2 _ 4",
            Ok("1 2"),
        ),
        (
            "bounds_start_and_end",
            config(O, Some(OPENING + 2), None),
            "1 2 3",
            Ok("1 2"),
        ),
        ("bounds_nothing", config(None, None, Some(0)), "1", Ok("")),
        (
            "bounds_end_before_start",
            config(O, minute, None),
            "1",
            Ok(""),
        ),
        ("bounds_negative", config(None, None, Some(-1)), "1", Ok("")),
        ("bounds_both", config(None, L, Some(2)), "1", both),
        ("bounds_never", config(Some(0), None, None), "1", refused),
        (
            "bounds_forever",
            config(None, Some(FOREVER), None),
            "1",
            refused,
        ),
        (
            "bounds_past_the_end",
            config(L, None, Some(1)),
            "1",
            refused,
        ),
        (
            "bounds_last",
            config(early, None, Some(2)),
            "1 2 3",
            Ok("1 2"),
        ),
    ]
};

// --- The nodes of core's cases ---

node! {
    /// Stores a list, and then changes its own. 1 where the stored one stays.
    Snapshot, 20, {},
    (value: i64) -> i64,
    |_own, out, cx| {
        let value = *value.value().expect("it ticks");
        let (store, at) = (cx.global_state(), Self::DESC.at);
        let mut entries = vec![value];
        store.put("snapshot", entries.clone(), at)?;
        entries.push(99);
        let saved: Vec<i64> = store.get("snapshot", at)?;
        out.write(i64::from(saved == [value]));
    }
}

/// The value of a row that stands for null.
const NULL: i64 = -1;

/// `i64?`
fn nullable(value: In<'_, i64>) -> Option<i64> {
    value.value().copied().filter(|value| *value != NULL)
}

node! {
    /// What the key had before: 0 for nothing, 1 for null, 2 for a number.
    ReadsBefore, 21, {},
    (value: i64) -> i64,
    |_own, out, cx| {
        let (store, at) = (cx.global_state(), Self::DESC.at);
        let mut previous = 0;
        if store.has("previous", at)? {
            previous = 1 + i64::from(store.get::<Option<i64>>("previous", at)?.is_some());
        }
        store.put("previous", nullable(value), at)?;
        out.write(previous);
    }
}

node! {
    /// 1 where an absent key fails, and a stored null does not.
    StoredNull, 22, {},
    (value: i64) -> i64,
    |_own, out, cx| {
        let (store, at) = (cx.global_state(), Self::DESC.at);
        let missing = store.get::<Option<i64>>("absent nullable", at);
        store.put("nullable", nullable(value), at)?;
        let saved = store.get::<Option<i64>>("nullable", at);
        out.write(i64::from(missing.is_err() && saved == Ok(None)));
    }
}

node! {
    /// `let prior: i64? = get<i64>(global_state, "first integer")`
    FirstInteger, 23, {},
    (value: i64) -> i64,
    |_own, out, cx| {
        let value = *value.value().expect("it ticks");
        let (store, at) = (cx.global_state(), Self::DESC.at);
        let prior = store.get::<i64>("first integer", at).ok();
        if !store.has("first integer", at)? {
            store.put("first integer", value, at)?;
        }
        out.write(prior.unwrap_or(NULL));
    }
}

node! {
    /// A sink that stores each update.
    WritesOnUpdate, 24, {},
    (update: i64) -> (),
    |_own, _out, cx| {
        let update = *update.value().expect("it ticks");
        cx.global_state().put("last update", update, Self::DESC.at)?;
    }
    const SINK: bool = true;
}

node! {
    /// The last update, or 0.
    ReadsOnSample, 25, {},
    (_sample: i64) -> i64,
    |_own, out, cx| {
        out.write(cx.global_state().get("last update", Self::DESC.at).unwrap_or(0));
    }
}

node! {
    /// Whether an earlier tick of this run put the key. Then it divides.
    EarlierTick, 26, {},
    (divisor: i64) -> i64,
    |_own, out, cx| {
        let (store, at) = (cx.global_state(), Self::DESC.at);
        let earlier = store.has("seen a tick", at)?;
        store.put("seen a tick", true, at)?;
        if divisor.value() == Some(&0) {
            return Err(Fault::new("numeric.division_by_zero", at));
        }
        out.write(earlier.into());
    }
}

node! {
    /// The evaluation time, since [`OPENING`], as `start` finds it.
    TimeInStart, 27, { opening: Time = 0 },
    (_value: i64) -> i64,
    |own, out, _cx| {
        out.write(own.opening - OPENING);
    }
    const STARTS: bool = true;

    fn start(&mut self, (): &(), cx: &mut Cx<'_>) -> Result<(), Fault> {
        self.opening = cx.clock().evaluation_time();
        Ok(())
    }
}

node! {
    /// The evaluation time, since [`OPENING`].
    TimeOfInput, 28, {},
    (_value: i64) -> i64,
    |_own, out, cx| {
        out.write(cx.clock().evaluation_time() - OPENING);
    }
}

node! {
    /// Whether two nodes read one instant.
    Same, 29, {},
    (first: i64, second: i64) -> i64,
    |_own, out, _cx| {
        out.write(i64::from(first.value() == second.value()));
    }
}

node! {
    /// `10 * is_scheduled`, and the next time since [`OPENING`].
    PendingWakes, 30, { timer: Scheduler = Scheduler::new() },
    (value: i64) -> i64,
    |own, out, _cx| {
        if value.modified() {
            let next = own.timer.next_scheduled_time().map_or(0, |time| time - OPENING);
            out.write(10 * i64::from(own.timer.is_scheduled()) + next);
        }
    }
    const STARTS: bool = true;

    fn timer(&mut self) -> Option<Timer<'_>> {
        Some(Timer::Scheduler(&mut self.timer))
    }

    fn start(&mut self, (): &(), cx: &mut Cx<'_>) -> Result<(), Fault> {
        self.timer.after(1, Some("first"), false, cx, Self::DESC.at)?;
        self.timer.after(3, Some("second"), false, cx, Self::DESC.at)
    }
}

node! {
    /// core's `clock_properties`: a bit for each entry of its list.
    ClockProperties, 31, {},
    (_value: i64) -> i64,
    |_own, out, cx| {
        let clock = cx.clock();
        let opening = clock.evaluation_time();
        let spent = clock.cycle_time();
        let now = clock.now(Self::DESC.at)?;
        let next = clock.next_cycle_evaluation_time();
        let bits = [
            opening == clock.evaluation_time(),
            spent >= 0,
            now >= opening + spent,
            next == opening + 1,
        ];
        out.write(bits.iter().rev().fold(0, |all, bit| 2 * all + i64::from(*bit)));
    }
    const CLOCKED: bool = true;
}

node! {
    /// core's `logged_at_every_level`. It gives its input.
    LoggedAtEveryLevel, 32, {},
    (value: i64) -> i64,
    |_own, out, cx| {
        let logger = cx.logger();
        logger.message(Level::Debug, "debug record");
        logger.message(Level::Info, "info record");
        logger.message(Level::Warning, "warning record");
        logger.message(Level::Error, "error record");
        logger.message(Level::Info, "record at a given level");
        out.write(*value.value().expect("it ticks"));
    }
}

node! {
    /// core's `logger_level_is_declared`
    LoggerLevelIsDeclared, 33, {},
    (_value: i64) -> i64,
    |_own, out, cx| {
        let number = cx.logger().level() as i64;
        out.write(i64::from((0..=3).contains(&number)));
    }
}

node! {
    /// core's `logged_at_the_current_level`. It gives its input.
    LoggedAtTheCurrentLevel, 34, {},
    (value: i64) -> i64,
    |_own, out, cx| {
        let logger = cx.logger();
        logger.message(logger.level(), "record at the logger's level");
        out.write(*value.value().expect("it ticks"));
    }
}

// --- Cases ---

/// All cases, by name. They hold also where a walk is left in the middle.
pub const CASES: [(&str, fn()); 8] = [
    ("the clock", clocks),
    ("the store", stores),
    ("the store of a wiring", stores_of_wiring),
    ("core's store", core_stores),
    ("core's members of capabilities", core_members),
    ("core's life of a run", core_lifecycle),
    ("wakes that are dropped", dropped),
    ("bounds", bounds),
];

fn clocks() {
    shows("7 _ 7", |w| clocked(w, "1 _ 2"));
    shows("3 -1 _ 1 0 2 _ -2", |w| wall(w, "3 -1 _ _ 0 2"));
}

fn stores() {
    shows("-1 7 _ 9", |w| stored_sample(w, "_ 7 9 _", "1 2 _ 3"));
    shows("1 _ 7 _ 8", |w| stored_sample(w, "1 7 _ 8", "1 _ 2 _ 3"));
    let missing = "value.missing_key, in Run of Absent";
    fails("1", missing, |w| absent(w, "1 0"));
    shows("7", |w| two_stops(w, "7"));
    let division = "numeric.division_by_zero, in Stop of Remembers";
    fails("7 0", division, |w| two_stops(w, "7 0"));
    shows("-1 -1 _ 1 _ _ 3", stored_by_members);
}

/// FN-9: once, whether the graph is that of a member or not, and in each run anew.
fn stores_of_wiring() {
    shows("101 102", |w| built(w, "1 2"));
    // In the wiring of a member. The second member finds what the first one left: a start
    // puts nothing there again.
    let ran = simulated(|w| {
        let who = keyed(w, &[&[Set(1, 1)], &[Remove(1)], &[Set(2, 2)]]);
        let made = w.map(MAP, Join::Inner, (who,), |inner, (v,)| {
            put_base(inner);
            inner.node::<Based>((), (v,))
        });
        assert_eq!(w.global_state().get("base", Based::DESC.at), Ok(100_i64));
        made
    });
    assert_eq!(ran.ended, Ok(()));
    assert_eq!(ran.cells, ["0 {1: 101}", "1 {} -1", "2 {2: 103}"]);
}

fn core_stores() {
    // `an_ordered_reader_sees_the_latest_store_write`
    shows("-1 7 _ 9", |w| stored_sample(w, "_ 7 9 _", "1 1 _ 1"));
    // `a_store_write_retains_the_value_at_the_write`
    shows("1 1", |w| over::<Snapshot>(w, "7 8"));
    // `a_stored_null_is_distinct_from_an_absent_key`
    shows("0 1 2", |w| over::<ReadsBefore>(w, "-1 7 0"));
    // `a_store_write_does_not_wake_a_reader`
    shows("0 _ 7 _ 8", |w| {
        over_sink(w, "_ 7 _ 8 _");
        over::<ReadsOnSample>(w, "1 _ 1 _ 1")
    });
    // `a_written_null_is_a_success`
    shows("1 0", |w| over::<StoredNull>(w, "-1 7"));
    // `a_nullable_place_preserves_the_store_type`
    shows("-1 0 0", |w| over::<FirstInteger>(w, "0 7 8"));
}

fn over_sink(wiring: &mut Wiring, update: &str) {
    let update = row(wiring, update);
    wiring.node::<WritesOnUpdate>((), (update,));
}

/// The row of a graph that starts at [`OPENING`].
#[track_caller]
fn opens(expected: &str, wire: impl FnOnce(&mut Wiring) -> Wire<i64>) {
    let mut wiring = Wiring::new();
    let made = wire(&mut wiring);
    wiring.result(made);
    let bounds = Bounds {
        start: OPENING,
        end: FOREVER,
    };
    let ran = run_in::<i64>(Driver::Simulation, bounds, Script::default(), wiring);
    assert_eq!((ran.cells, ran.ended), (cells(expected), Ok(())));
}

/// Those of `capability_members.hgl`, but for the two that need a branch or a list. The
/// one on how levels are declared is in `tests/graph/given.rs`.
fn core_members() {
    // `a_record_at_each_level_changes_no_publication`
    shows("1 _ 2 2", |w| over::<LoggedAtEveryLevel>(w, "1 _ 2 2"));
    // `the_logger_level_is_one_of_the_levels`
    shows("1 _ 1", |w| over::<LoggerLevelIsDeclared>(w, "1 _ 2"));
    shows("3 _ 4", |w| over::<LoggedAtTheCurrentLevel>(w, "3 _ 4"));
    // `the_clock_properties_follow_their_definitions`
    shows("15 _ 15", |w| over::<ClockProperties>(w, "1 _ 2"));
    // `the_evaluation_time_is_one_instant_for_a_cycle`
    opens("1 _ 1", |w| {
        let (left, right) = (
            over::<TimeOfInput>(w, "1 _ 2"),
            over::<TimeOfInput>(w, "3 _ 4"),
        );
        w.node::<Same>((), (left, right))
    });
    opens("0 _ 2", |w| over::<TimeOfInput>(w, "1 _ 2"));
    opens("_ 0", |w| over::<TimeInStart>(w, "_ 1"));
    // `a_scheduler_reports_its_earliest_pending_wake`
    opens("11 _ 13 _ 0", |w| over::<PendingWakes>(w, "1 _ 2 _ 3"));
    // `scheduler_operations_change_the_pending_wakes`
    let changes: [(&str, &[Time], &'static [Ask]); 5] = [
        (
            "_ 11 _ 10",
            &[1, 3],
            &[After(1, Some("early")), After(3, Some("late"))],
        ),
        (
            "_ _ _ 10",
            &[3],
            &[After(1, None), After(3, Some("late")), Cancel(None)],
        ),
        (
            "_ _ 11 10",
            &[2, 3],
            &[
                After(1, Some("early")),
                After(3, Some("late")),
                After(2, Some("early")),
            ],
        ),
        (
            "_ _ _ 10",
            &[3],
            &[
                After(1, Some("early")),
                After(3, Some("late")),
                Cancel(Some("early")),
            ],
        ),
        (
            "_",
            &[],
            &[After(1, Some("early")), After(3, Some("late")), Reset],
        ),
    ];
    for (expected, cycles, script) in changes {
        waits(expected, cycles, |w| asks(w, script, true, "_"));
    }
    // Of `scheduled_wakes.hgl`: `the_clock_reports_the_time_of_each_input` and
    // `the_wall_clock_option_changes_nothing_in_simulation`
    opens("0 _ 2", |w| over::<TimeOfInput>(w, "10 _ 20"));
    let script = &[AfterClock(1, Some("early")), AtClock(3, Some("late"))];
    waits("_ 11 _ 10", &[1, 3], |w| asks(w, script, true, "_"));
}

/// Those of `run_lifecycle.hgl` that this slice makes possible.
fn core_lifecycle() {
    // `a_simulation_runs_from_start_up_to_end` and `a_run_length_counts_from_its_start`
    let config = |end, length| RunConfig {
        start: Some(OPENING),
        end,
        length,
    };
    for (config, x, expected) in [
        (config(Some(OPENING + 3), None), "10 _ 20 30", "10 _ 20"),
        (config(None, Some(1)), "10 20", "10"),
        (config(None, Some(0)), "10", ""),
    ] {
        let bounds = config.bounds(&Given::simulation()).expect("they are right");
        assert_eq!(bounds.start, OPENING);
        let mut wiring = Wiring::new();
        let made = each(&mut wiring, x);
        wiring.result(made);
        let ran = run_in::<i64>(Driver::Simulation, bounds, Script::default(), wiring);
        assert_eq!((ran.cells, ran.ended), (cells(expected), Ok(())));
    }
    // `the_first_node_to_start_is_the_last_to_stop`
    shows("7", |w| two_stops(w, "7"));
    let division = "numeric.division_by_zero, in Stop of Remembers";
    fails("0", division, |w| two_stops(w, "0"));
    // `a_failed_run_leaves_no_store_for_the_next_run`
    let division = "numeric.division_by_zero, in Run of EarlierTick";
    fails("0", division, |w| over::<EarlierTick>(w, "1 0"));
    shows("0 1", |w| over::<EarlierTick>(w, "1 1"));
}

/// CAP-4, CAP-5: the records that hgraph logs for the same programs.
fn dropped() {
    let logged = |wire: fn(&mut Wiring) -> Wire<i64>| {
        let ran = simulated(wire);
        assert_eq!(ran.ended, Ok(()));
        ran.records
    };
    let first = ["1 Warning Drops Dropped(0)", "3 Info Drops MoreDropped(2)"];
    assert_eq!(logged(|w| drops(w, "1 0 2")), first);
    let first = first.map(|record| record.replace("Drops ", "DropsAlarm "));
    assert_eq!(logged(|w| drops_alarm(w, "1 0 2")), first);
    let once = ["1 Warning Drops Dropped(0)"];
    assert_eq!(logged(|w| drops(w, "1")), once);

    let ran = simulated(drops_in_members);
    assert_eq!(ran.ended, Ok(()));
    let cells = ["0 {1: 1, 2: 1}", "1 {1: 2}", "2 {} -1", "3 {1: 3}"];
    assert_eq!(ran.cells, cells);
    let records = [
        "1 Warning Drops Dropped(0)",
        "1 Warning Drops Dropped(0)",
        "3 Info Drops MoreDropped(1)",
        // The member is new, so it warns again.
        "4 Warning Drops Dropped(1)",
    ];
    assert_eq!(ran.records, records);

    let said = |level: &str, text: &str| format!("1 {level} Logs Text({text:?})");
    let records = [
        said("Info", "an info record"),
        said("Warning", "a warning record"),
        said("Error", "an error record"),
        said("Info", "at the level"),
    ];
    assert_eq!(logged(|w| logs(w, "1")), records);
}

fn bounds() {
    for (name, config, x, expected) in BOUNDS {
        let bounds = config
            .bounds(&Given::simulation())
            .map_err(|failure| failure.code);
        let gives = bounds.map(|bounds| {
            let mut wiring = Wiring::new();
            let made = each(&mut wiring, x);
            wiring.result(made);
            let ran = run_in::<i64>(Driver::Simulation, bounds, Script::default(), wiring);
            assert_eq!(ran.ended, Ok(()), "{name}");
            ran.cells
        });
        assert_eq!(gives, expected.map(cells), "{name}");
    }
}
