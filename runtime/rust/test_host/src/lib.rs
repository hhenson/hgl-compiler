//! The host of a generated program's tests: what its `main` calls.
//!
//! It is no stage of the compiler. The hgl-rust target writes one executable
//! for a program, and its driver starts it as the hgraph target's is started
//! (`runtime/hgraph/include/hglrt/host.h`):
//!
//! ```text
//! EXECUTABLE [--record] RESULTS TEST...
//! ```
//!
//! It runs the tests named, in that order, and writes `RESULTS`, a line at a
//! time as it happens, so that a test which ends the process leaves a `start`
//! and nothing after it:
//!
//! ```text
//! start N             the test is about to run
//! eval N STATEMENT    a run begins at STATEMENT
//! cell N TIME TEXT    the run's result published, TIME microseconds after its start
//! ended N             the run stopped normally
//! broke N CODE        the run failed, with its execution code, or `-`
//! passed N            the test ran to its end
//! failed N STATEMENT TEXT  it failed at STATEMENT
//! difference N STATEMENT TEXT  unequal traces (TST-4)
//! unloaded N TEXT     the program has no test of that name
//! ```
//!
//! `N` is the test's position among those named, from 0. The lines of the runs
//! are written with `--record` only. Two things differ from hgraph's host:
//!
//! - `STATEMENT` counts from one in each test. The driver maps it to
//!   the HGL file, line and column, even for statements on the same line
//!   (ERR-1, TST-3).
//! - A test has no time limit here. The driver starts one that has a limit in
//!   a process of its own, and ends that (TST-17).
//!
//! Scalar records use nested text, including quotes on strings. Collections and
//! fixed composites record their change and the value held when readable.
//! Generated tests supply the names of struct fields and composite types.

#![forbid(unsafe_code)]

mod assertions;
mod recordings;

pub use assertions::{Expected, TestFailure, TestResult, Within, holds, holds_in_run};
pub use recordings::{Publication, Recording, input_times};

use std::any::Any;
use std::ffi::OsString;
use std::fs::File;
use std::io::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::process::ExitCode;
use std::sync::Arc;

use hgl_engine::{
    Bounds, ClockSource, Driver, FOREVER, Failure, Failures, Given, Level, LogRecord, NEVER, Next,
    Place, Plan, Run, RunConfig, Said, Settings, StackStart, Stored, Time, Tolerance, Wiring,
};

/// When a simulation starts: the earliest start there is (CRUN-3).
pub const START: Time = NEVER + 1;

const DEFAULT_BOUNDS: Bounds = Bounds {
    start: START,
    end: FOREVER,
};

/// A type of a result that a test records: its values have the text that a record
/// gives them (`docs/architecture/runner.md`). `()` stands for no result.
pub trait Recorded: Stored {
    /// What a cell of a trace written out expects of one publication.
    type Cell: Cell<Of = Self>;

    /// The value as the language writes it.
    fn text(&self) -> String;

    /// Whether `other`, a publication of another recording, is the same change, each
    /// number of it `within` the tolerance (TST-4, TST-16).
    fn agrees(&self, other: &Self, within: &mut Tolerance) -> bool;

    /// A copy for a comparison with another recording: of a collection or a composite, its
    /// change without what it holds.
    fn change_alone(&self) -> Self
    where
        Self: Clone,
    {
        self.clone()
    }

    /// Puts the node after the result that observes it. `held` says in which cycles
    /// the test needs what a collection holds, and not its change alone.
    fn observe(wiring: &mut Wiring, held: Held)
    where
        Self: Clone + Default,
    {
        let _ = held;
        wiring.record_result::<Self>();
    }
}

/// One cell of a trace written out, as an expectation (TST-5).
pub trait Cell {
    /// The type of a result that it is held to.
    type Of: Recorded;

    /// Whether the publication `seen` is what the cell says, each number of it `within`
    /// the tolerance (TST-4).
    fn met_by(&self, seen: &Self::Of, within: &mut Tolerance) -> bool;

    /// The cell as the language writes it.
    fn cell_text(&self) -> String;

    /// Whether it is held to what a collection holds.
    fn holds(&self) -> bool {
        false
    }
}

/// A value that publishes whole is its own cell.
macro_rules! own_cell {
    ($ty:ty) => {
        impl Cell for $ty {
            type Of = Self;

            fn met_by(&self, seen: &Self, within: &mut Tolerance) -> bool {
                Recorded::agrees(seen, self, within)
            }

            fn cell_text(&self) -> String {
                Recorded::text(self)
            }
        }
    };
}

use hgl_engine::Key;
use hgl_engine::collections::{
    DictEdit, DictRecord, EntriesCell, EntriesRecord, Held, ListEdit, ListRecord, NullEdit,
    NullRecord, RecordOf, SetEdit, SetRecord,
};
use hgl_engine::composite::{AtomicRecord, Described, EntryParts, PartsOrNull, PartsRecord, Told};
use hgl_engine::types::Value;

/// The scalars that a test records: each `record` and `null` of the engine's `roles!`.
mod scalars {
    use hgl_engine::types::{Member, Str, Value};
    use hgl_value_rules::compare::CmpResult;
    use hgl_value_rules::temporal::{CivilDateTime, Date, DateTime, Duration, Time};

    use super::{Cell, Recorded, Tolerance};

    /// Whether a value that is no [`Value`], and so holds no number, is the one expected.
    fn same<T: PartialEq>(seen: &T, expected: &T, _: &mut Tolerance) -> bool {
        seen == expected
    }

    /// The function for [`Recorded::agrees`] of the type.
    macro_rules! close {
        (CmpResult) => {
            same
        };
        (Member) => {
            same
        };
        ($other:tt) => {
            Value::close
        };
    }

    /// The [`Recorded::text`] of a value of the type.
    macro_rules! text {
        ((), $value:expr) => {
            "()".to_owned()
        };
        // OPS-3, TST-4. The record uses the qualified member spelling.
        (CmpResult, $value:expr) => {
            match $value {
                CmpResult::Less => "CmpResult.less",
                CmpResult::Equivalent => "CmpResult.equivalent",
                CmpResult::Greater => "CmpResult.greater",
                CmpResult::Unordered => "CmpResult.unordered",
            }
            .to_owned()
        };
        // TYPE-7, TST-4. A member is written with its enum's name.
        (Member, $value:expr) => {
            Member::text(*$value).to_owned()
        };
        // TST-4. A record and a failure show the literal, `@2026-11-22T09:30Z`, as
        // hgraph's do. What that is, the engine says for each type, also inside a
        // collection.
        ($other:tt, $value:expr) => {
            Value::literal($value)
        };
    }

    macro_rules! role {
        ($ty:tt record) => {
            own_cell!($ty);
            impl Recorded for $ty {
                type Cell = Self;

                fn text(&self) -> String {
                    text!($ty, self)
                }

                fn agrees(&self, other: &Self, within: &mut Tolerance) -> bool {
                    close!($ty)(self, other, within)
                }
            }
        };
        // TYPE-14, TST-5. The publication stamp distinguishes None from silence.
        ($ty:tt null) => {
            own_cell!(Option<$ty>);
            impl Recorded for Option<$ty> {
                type Cell = Self;

                fn text(&self) -> String {
                    self.as_ref()
                        .map_or_else(|| "null".to_owned(), Recorded::text)
                }

                fn agrees(&self, other: &Self, within: &mut Tolerance) -> bool {
                    match (self, other) {
                        (None, None) => true,
                        (Some(one), Some(other)) => one.agrees(other, within),
                        _ => false,
                    }
                }
            }
        };
        ($ty:tt $other:ident) => {};
    }
    hgl_engine::roles!(role);
}

/// TST-5. The record of a result with parts is its own cell.
macro_rules! recorded_parts {
    ($($record:ident),*) => {$(
        impl<P: EntryParts, D: Described> Recorded for $record<P, D> {
            type Cell = Self;

            fn text(&self) -> String {
                self.to_text()
            }

            // The change of a publication is a cell that expects it.
            fn agrees(&self, other: &Self, within: &mut Tolerance) -> bool {
                self.meets(other, within)
            }

            fn change_alone(&self) -> Self {
                // The method of the record itself.
                $record::change_alone(self)
            }

            // The group of wires already feeds a single recorder (CEVAL-4).
            fn observe(_: &mut Wiring, _: Held) {}
        }

        impl<P: EntryParts, D: Described> Cell for $record<P, D> {
            type Of = Self;

            fn met_by(&self, seen: &Self, within: &mut Tolerance) -> bool {
                seen.meets(self, within)
            }

            fn cell_text(&self) -> String {
                self.to_text()
            }
        }
    )*};
}
// TYPE-9. The second is that of a nullable struct.
recorded_parts!(PartsRecord, PartsOrNull);

/// TYPE-9. A nullable set, dictionary or list: a cell is a null, or one of its V.
impl<R: Recorded + RecordOf> Recorded for NullRecord<R>
where
    R::Cell: Stored,
{
    type Cell = NullEdit<R::Cell>;

    fn text(&self) -> String {
        self.to_text()
    }

    // A null is a change as any other, and agrees with a null alone.
    fn agrees(&self, other: &Self, within: &mut Tolerance) -> bool {
        match (self.present(), other.present()) {
            (None, None) => true,
            (Some(one), Some(other)) => one.agrees(other, within),
            _ => false,
        }
    }

    fn change_alone(&self) -> Self {
        self.with(Recorded::change_alone)
    }

    fn observe(wiring: &mut Wiring, held: Held) {
        wiring.record_nullable::<R>(held);
    }
}

impl<C: Cell<Of: RecordOf> + Stored> Cell for NullEdit<C>
where
    C::Of: Recorded<Cell = C>,
{
    type Of = NullRecord<C::Of>;

    fn met_by(&self, seen: &Self::Of, within: &mut Tolerance) -> bool {
        match self {
            Self::Null => seen.present().is_none(),
            Self::Held(cell) => seen.present().is_some_and(|seen| cell.met_by(seen, within)),
        }
    }

    fn cell_text(&self) -> String {
        match self {
            Self::Null => "null".to_owned(),
            Self::Held(cell) => cell.cell_text(),
        }
    }

    fn holds(&self) -> bool {
        matches!(self, Self::Held(cell) if cell.holds())
    }
}

// TYPE-9. One value, told with the names of its parts.
impl<V: Stored + Told + Default, D: Described> Recorded for AtomicRecord<V, D> {
    type Cell = Self;

    fn text(&self) -> String {
        self.to_text()
    }

    fn agrees(&self, other: &Self, within: &mut Tolerance) -> bool {
        self.meets(other, within)
    }

    fn observe(wiring: &mut Wiring, _: Held) {
        wiring.record_atomic::<V, D>();
    }
}

impl<V: Stored + Told + Default, D: Described> Cell for AtomicRecord<V, D> {
    type Of = Self;

    fn met_by(&self, seen: &Self, within: &mut Tolerance) -> bool {
        seen.meets(self, within)
    }

    fn cell_text(&self) -> String {
        self.to_text()
    }
}

/// TST-5. The result is a collection, its record the change with what it holds, and a
/// cell the same edit that a trace gives. How the two are compared is the engine's. The
/// last argument is the method of the wiring that records it.
macro_rules! recorded_collection {
    ([$($of:tt)*] $record:ty, $edit:ty, $($observe:tt)+) => {
        impl<$($of)*> Recorded for $record {
            type Cell = $edit;

            fn text(&self) -> String {
                self.to_text()
            }

            fn agrees(&self, other: &Self, within: &mut Tolerance) -> bool {
                self.same_change(other, within)
            }

            fn change_alone(&self) -> Self {
                // The method of the record itself.
                <$record>::change_alone(self)
            }

            fn observe(wiring: &mut Wiring, held: Held) {
                wiring.$($observe)+(held);
            }
        }

        impl<$($of)*> Cell for $edit {
            type Of = $record;

            fn met_by(&self, seen: &Self::Of, within: &mut Tolerance) -> bool {
                seen.meets(self, within)
            }

            fn cell_text(&self) -> String {
                self.to_text()
            }

            fn holds(&self) -> bool {
                self.is_whole()
            }
        }
    };
}
recorded_collection!([K: Key] SetRecord<K>, SetEdit<K>, record_changes::<hgl_engine::Set<K>>);
recorded_collection!(
    [K: Key, V: Value + Stored + PartialEq]
    DictRecord<K, V>, DictEdit<K, V>, record_changes::<hgl_engine::Dict<K, V>>
);

recorded_collection!(
    [V: Value + Stored + PartialEq]
    ListRecord<V>, ListEdit<V>, record_list::<V>
);

// Of a dictionary whose entries have parts, `D` has the names of these.
recorded_collection!(
    [K: Key, P: EntryParts, D: Described]
    EntriesRecord<K, P, D>, EntriesCell<K, P, D>, record_entries::<K, P, D>
);

/// What a [`Recording`] keeps of each publication.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// Its change alone, for a comparison with another recording (TST-16), or with a trace
    /// written out that has no whole cell. What a collection holds would be a copy of the
    /// whole for each publication.
    Change,
    /// At these times after the start, which rise, what it holds too, and its change alone
    /// at any other: for a trace written out, whose whole cells are at these (TST-5).
    At(&'static [Time]),
    /// What it holds too, for a trace written out whose times only the test knows, and for a
    /// recording that a `let` keeps.
    Whole,
}

impl Kept {
    /// Whether what a publication holds is kept, at `time` after the start.
    fn holds_at(self, time: Time) -> bool {
        match self {
            Self::Change => false,
            Self::At(times) => times.binary_search(&time).is_ok(),
            Self::Whole => true,
        }
    }
}

/// A test of the program.
pub struct Test {
    /// Its full name, `module.path::name` (TST-15).
    pub name: &'static str,
    /// Its body. It ends early with the failure of a run that no statement of
    /// the test expects.
    pub body: fn(&mut Running<'_>) -> TestResult,
}

/// A test as it runs: its body makes its runs through this.
pub struct Running<'h> {
    results: &'h mut Results,
    /// The test's position among those named.
    number: usize,
    /// The statement under way, 0 before the first.
    statement: usize,
    recording: bool,
    /// Taken as the thread's work began. The stack of graph calls is counted from it (FN-3).
    stack: StackStart,
}

/// The results file.
struct Results {
    file: File,
    /// Whether every line so far was written.
    whole: bool,
}

/// The `main` of a program's tests. The status is 0 once the results are
/// written, whatever they say, and 2 where the command line is not the one
/// above or the results cannot be written.
pub fn main(tests: &[Test]) -> ExitCode {
    // FN-3, RUN-4. Give generated wiring a known stack on every host.
    // A scoped thread can borrow the test table until it joins.
    let result = std::thread::scope(|scope| {
        let worker = std::thread::Builder::new()
            .stack_size(Settings::default().host_stack_bytes)
            .spawn_scoped(scope, || run(std::env::args_os().skip(1), tests))
            .map_err(|error| format!("cannot start the test thread: {error}"))?;
        worker.join().unwrap_or_else(|panic| resume_unwind(panic))
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => {
            eprintln!("{reason}");
            ExitCode::from(2)
        }
    }
}

/// Runs the tests that `arguments` name, those after the executable's own.
fn run(mut arguments: impl Iterator<Item = OsString>, tests: &[Test]) -> Result<(), String> {
    // FN-3, RUN-4. Before a test's body takes any of the stack.
    let stack = StackStart::here();
    let mut path = arguments.next();
    let recording = path.as_ref().is_some_and(|first| first == "--record");
    if recording {
        path = arguments.next();
    }
    let path = path.ok_or("usage: EXECUTABLE [--record] RESULTS TEST...")?;
    let unwritten = || format!("the results file {} cannot be written", path.display());
    let mut results = Results {
        file: File::create(&path).map_err(|error| format!("{}: {error}", unwritten()))?,
        whole: true,
    };
    for (number, name) in arguments.enumerate() {
        results.say(&format!("start {number}"));
        let Some(test) = tests.iter().find(|test| name == test.name) else {
            let said = format!("the program has no test `{}`", name.display());
            results.say(&format!("unloaded {number} {}", escaped(&said)));
            continue;
        };
        let mut running = Running {
            results: &mut results,
            number,
            statement: 0,
            recording,
            stack,
        };
        // The engine reports a panic of a node as a failure. This is for one
        // in the test's own code or its wiring: the tests after it still run.
        // What the test had is dropped, so no half-made value is seen again.
        let ended = catch_unwind(AssertUnwindSafe(|| (test.body)(&mut running)));
        let statement = running.statement;
        results.say(&match ended {
            Ok(Ok(())) => format!("passed {number}"),
            Ok(Err(TestFailure::Difference(said))) => {
                format!("difference {number} {statement} {}", escaped(&said))
            }
            Ok(Err(failures)) => format!(
                "failed {number} {statement} {}",
                escaped(&failures.to_string())
            ),
            Err(said) => format!(
                "failed {number} {statement} panicked: {}",
                escaped(panic_text(&*said))
            ),
        });
    }
    if results.whole {
        Ok(())
    } else {
        Err(unwritten())
    }
}

impl Results {
    /// Writes `line` at once, so that it is there however the process ends.
    fn say(&mut self, line: &str) {
        self.whole &= self.file.write_all(format!("{line}\n").as_bytes()).is_ok();
    }
}

impl Running<'_> {
    /// Runs the `eval` numbered `statement` in this test (CEVAL-1).
    /// It simulates the graph that `wire` wires from [`START`] until nothing
    /// is due before the exclusive end. `T` is the type of its result, and
    /// `()` where it has none. Panics where the result is of another type.
    pub fn eval<T: Recorded + Clone + Default>(
        &mut self,
        statement: usize,
        wire: impl FnOnce(&mut Wiring),
    ) -> TestResult {
        self.evaluate::<T>(statement, None, None, wire)
    }

    /// CEVAL-1, TST-4: check the bounds before wiring and the trace only
    /// after a successful run. Record even a run whose assertion fails.
    pub fn evaluate<T: Recorded + Clone + Default>(
        &mut self,
        statement: usize,
        config: Option<(RunConfig, Place)>,
        expected: Option<Expected<'_, T::Cell>>,
        wire: impl FnOnce(&mut Wiring),
    ) -> TestResult {
        self.evaluate_in::<T>(Mode::Simulated, statement, config, expected, wire)
    }

    /// RUN-3, TST-17: the same in real time, for the `run` of an integration test. Its
    /// cycles come by the clock of the computer (CRUN-5), and it ends by that.
    pub fn run<T: Recorded + Clone + Default>(
        &mut self,
        statement: usize,
        config: Option<(RunConfig, Place)>,
        expected: Option<Expected<'_, T::Cell>>,
        wire: impl FnOnce(&mut Wiring),
    ) -> TestResult {
        self.evaluate_in::<T>(Mode::Real, statement, config, expected, wire)
    }

    /// TST-16, CEVAL-5. Makes the run of an `eval` whose recording the test reads later, or
    /// compares with what it works out after the run (EXPR-2, EXPR-13). `kept` says how much
    /// of each publication is needed. `wire` is told when the run starts, for the instants
    /// of its traces (TST-7).
    pub fn keep<T: Recorded + Clone + Default>(
        &mut self,
        statement: usize,
        config: Option<(RunConfig, Place)>,
        kept: Kept,
        wire: impl FnOnce(&mut Wiring, Time),
    ) -> Result<Recording<T>, TestFailure> {
        self.keep_in(Mode::Simulated, (statement, config), kept, wire)
    }

    /// The same in real time, as [`run`](Self::run) has it.
    pub fn keep_run<T: Recorded + Clone + Default>(
        &mut self,
        statement: usize,
        config: Option<(RunConfig, Place)>,
        kept: Kept,
        wire: impl FnOnce(&mut Wiring, Time),
    ) -> Result<Recording<T>, TestFailure> {
        self.keep_in(Mode::Real, (statement, config), kept, wire)
    }

    fn keep_in<T: Recorded + Clone + Default>(
        &mut self,
        mode: Mode,
        run: (usize, Option<(RunConfig, Place)>),
        kept: Kept,
        wire: impl FnOnce(&mut Wiring, Time),
    ) -> Result<Recording<T>, TestFailure> {
        let mut cells = Vec::new();
        // A run that is written out observes what is held, whatever is kept of it.
        let keep = |time: Time, value: &T| {
            let value = if kept.holds_at(time) {
                value.clone()
            } else {
                value.change_alone()
            };
            cells.push((time, value));
        };
        let whole = match kept {
            Kept::Change => Some(Vec::new()),
            Kept::At(times) => Some(times.to_vec()),
            Kept::Whole => None,
        };
        let start = self.observe::<T>(mode, run, whole, wire, keep)?;
        Ok(Recording { start, cells })
    }

    fn evaluate_in<T: Recorded + Clone + Default>(
        &mut self,
        mode: Mode,
        statement: usize,
        config: Option<(RunConfig, Place)>,
        mut expected: Option<Expected<'_, T::Cell>>,
        wire: impl FnOnce(&mut Wiring),
    ) -> TestResult {
        let cells = expected.as_ref().map_or(&[][..], |trace| trace.cells);
        let whole = cells.iter().filter(|(_, cell)| cell.holds());
        let whole: Vec<Time> = whole.map(|(time, _)| *time).collect();
        let mut tolerance = expected
            .as_ref()
            .map_or_else(Tolerance::default, Expected::tolerance);
        let mut mismatch = None;
        let compare = |time: Time, value: &T| {
            if mismatch.is_none()
                && let Some(trace) = &mut expected
            {
                mismatch = trace.compare(time, value, &mut tolerance);
            }
        };
        let wire = |wiring: &mut Wiring, _: Time| wire(wiring);
        self.observe::<T>(mode, (statement, config), Some(whole), wire, compare)?;
        match expected {
            Some(trace) => {
                Within::check(trace.within.as_ref())?;
                trace.finish(mismatch)
            }
            None => Ok(()),
        }
    }

    /// Makes the run and its record, and gives `seen` each publication with its time after
    /// the start. What a collection holds is copied at the times `whole`, or at each
    /// one. Gives the start of the run.
    fn observe<T: Recorded + Clone + Default>(
        &mut self,
        mode: Mode,
        (statement, config): (usize, Option<(RunConfig, Place)>),
        whole: Option<Vec<Time>>,
        wire: impl FnOnce(&mut Wiring, Time),
        mut seen: impl FnMut(Time, &T),
    ) -> Result<Time, TestFailure> {
        self.statement = statement;
        self.record("eval", &statement.to_string());
        let simulate = |bounds: Bounds| {
            // FN-3, RUN-4. `main` gives its thread the stack that these say, and the
            // test's body may already use some of it.
            let mut wiring = Wiring::on_stack(Settings::default(), self.stack);
            wire(&mut wiring, bounds.start);
            // TIME-9a.2: a graph whose construction failed has no cycle.
            if let Some(failure) = wiring.failure() {
                return Err(single(failure));
            }
            // A copy of a whole collection is made only where it is written or compared.
            let held = match whole {
                Some(whole) if !self.recording => {
                    Held::At(whole.iter().map(|time| bounds.start + time).collect())
                }
                _ => Held::Always,
            };
            T::observe(&mut wiring, held);
            run_with(mode, &Arc::new(wiring.plan()), bounds, |time, run| {
                if let Some(value) = publication::<T>(run) {
                    if self.recording {
                        self.record("cell", &format!("{time} {}", escaped(&value.text())));
                    }
                    seen(time, value);
                }
            })?;
            Ok(bounds.start)
        };
        // Close the eval before the host reports the original panic for the test.
        let ended = catch_unwind(AssertUnwindSafe(|| {
            run_bounds(mode, config).and_then(simulate)
        }));
        let ended = ended.unwrap_or_else(|panic| {
            self.record("broke", "-");
            resume_unwind(panic)
        });
        match &ended {
            Ok(_) => self.record("ended", ""),
            // A panic has no execution code.
            Err(failures) if failures.first.code == Failure::PANIC => self.record("broke", "-"),
            Err(failures) => {
                let code = failures.first.reported_code();
                self.record("broke", code.unwrap_or("-"));
            }
        }
        ended.map_err(TestFailure::Run)
    }

    /// Writes a line of the run under way, where runs are recorded.
    fn record(&mut self, what: &str, rest: &str) {
        if self.recording {
            let gap = if rest.is_empty() { "" } else { " " };
            let number = self.number;
            self.results.say(&format!("{what} {number}{gap}{rest}"));
        }
    }
}

/// Simulates a graph from [`START`] until nothing is due before `latest_end`.
/// After each cycle, even one that failed, `cycled` gets the time since
/// the start and the run with its publications ([`published`]).
pub fn simulate(plan: &Arc<Plan>, cycled: impl FnMut(Time, &Run)) -> Result<(), Failures> {
    run_with(Mode::Simulated, plan, DEFAULT_BOUNDS, cycled)
}

/// ERR-17.5: a configuration fails at its eval, even when the record
/// belongs to an enclosing assertion.
fn run_bounds(mode: Mode, config: Option<(RunConfig, Place)>) -> Result<Bounds, Failures> {
    let Some((config, at)) = config else {
        return match mode {
            Mode::Simulated => Ok(DEFAULT_BOUNDS),
            // CRUN-1: it starts at the present time.
            Mode::Real => RunConfig::default().bounds(&mode.given()).map_err(single),
        };
    };
    config
        .bounds(&mode.given())
        .map_err(|failure| single(Failure { at, ..failure }))
}

fn single(first: Failure) -> Failures {
    Failures { first, stop: None }
}

/// What makes the cycles of a run (RUN-3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// Time jumps to the next wake.
    Simulated,
    /// A wake waits for the clock of the computer.
    Real,
}

impl Mode {
    fn given(self) -> Given {
        let given = match self {
            Mode::Simulated => Given::simulation(),
            Mode::Real => Given::real_time(),
        };
        given.log(Level::Info, |record| eprintln!("{}", log_line(record)))
    }
}

/// A log record as the host writes it to the standard error stream, apart from the results:
/// what a program logs is no part of a run's output (CAP-2). The time is in microseconds from
/// 1970.
fn log_line(record: &LogRecord<'_>) -> String {
    let level = match record.level {
        Level::Debug => "debug",
        Level::Info => "info",
        Level::Warning => "warning",
        Level::Error => "error",
    };
    let said = match record.said {
        Said::Text(text) => escaped(text),
        // CAP-4, TIME-8.
        Said::Dropped(time) => format!("dropped a wake asked for at {time}us"),
        Said::MoreDropped(more) => format!("dropped {more} more wakes"),
    };
    format!("{}us {level} {}: {said}", record.time, record.node.name)
}

/// The longest sleep of a run in real time. Its clock can be set while it waits (CRUN-5).
const NAP: std::time::Duration = std::time::Duration::from_millis(50);

/// Runs `plan` by the clock of the computer, and sleeps until each wake in real time.
fn run_with(
    mode: Mode,
    plan: &Arc<Plan>,
    bounds: Bounds,
    cycled: impl FnMut(Time, &Run),
) -> Result<(), Failures> {
    let given = (mode.given(), ClockSource::System);
    drive(given, std::thread::sleep, plan, bounds, cycled)
}

/// Makes the cycles of a run, by the clock that `source` takes from what it is `given`.
/// `wait` lets at most so much time pass: a test gives one that moves its own clock.
fn drive(
    (given, source): (Given, ClockSource),
    mut wait: impl FnMut(std::time::Duration),
    plan: &Arc<Plan>,
    bounds: Bounds,
    mut cycled: impl FnMut(Time, &Run),
) -> Result<(), Failures> {
    let mut run = Run::start_with(plan, bounds, given)?;
    loop {
        let clock = run.wall_clock(source)?;
        let driver = clock.map_or(Driver::Simulation, |clock| Driver::RealTime {
            clock,
            arrival: false,
        });
        match run.next(driver) {
            Next::Cycle(now) => {
                let done = run.cycle(now);
                cycled(now - bounds.start, &run);
                done?;
            }
            Next::Wait(until) => {
                let left = until.saturating_sub(clock.unwrap_or(until));
                let left = std::time::Duration::from_micros(u64::try_from(left).unwrap_or(0));
                wait(left.min(NAP));
            }
            Next::End | Next::Refused(_) => break,
        }
    }
    run.finish()
}

/// The text of what the graph's result, a `T`, published in the cycle that just
/// ran, if it published. A graph with no result publishes nothing. Panics where
/// the result is of another type.
pub fn published<T: Recorded>(run: &Run) -> Option<String> {
    publication::<T>(run).map(T::text)
}

fn publication<T: Recorded>(run: &Run) -> Option<&T> {
    let result = run.root().result::<T>()?;
    result.modified().then(|| result.value())?
}

/// `text` on one line, as the driver reads it back, and as a cell of a record is.
pub fn escaped(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

/// What a panic said, where it said a text.
fn panic_text(said: &(dyn Any + Send)) -> &str {
    said.downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| said.downcast_ref::<&str>().copied())
        .unwrap_or("it gave no text")
}

#[cfg(test)]
mod tests;
