//! A command's progress, phase by phase (hgl-compiler#1941).
//!
//! `hgl check`, `test`, `build` and `run` go through phases: reading the
//! sources, checking them, lowering, preparing the runtime, generating
//! the target's sources, compiling, linking, then running or testing.
//! The code doing each one says so here, in one line at the place the
//! phase starts or counts something. What becomes of it is the CLI's
//! choice: the CLI installs one [`Sink`] for the process, which draws a
//! live line, prints plain lines or writes JSON events. With no sink
//! installed, as in a library use or the CLI's `--quiet`, every call here
//! does nothing.
//!
//! The reporter is process-wide, as the `log` crate's logger is, so a
//! phase is marked where it happens without a reporter passed down
//! through every function on the way.
//!
//! This module only records and times phases: it prints nothing itself.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// A phase of a command. [`Phase::name`] is its stable name in JSON events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Finding, reading, lexing and parsing the source files.
    Reading,
    /// Analysing the program, and checking its rejection cases.
    Checking,
    /// Lowering the checked program and writing the target's sources in memory.
    Lowering,
    /// Finding the target's runtime library for the toolchain, waiting
    /// for another run that makes it, or building it, once for each.
    Runtime,
    /// Writing the target's sources and build plan into the workspace.
    Generating,
    /// Compiling the target's units.
    Compiling,
    /// Linking executables.
    Linking,
    /// Running an application.
    Running,
    /// Running the selected test cases.
    Testing,
}

impl Phase {
    /// Every phase, in the order a command goes through them.
    pub const ALL: [Phase; 9] = [
        Phase::Reading,
        Phase::Checking,
        Phase::Lowering,
        Phase::Runtime,
        Phase::Generating,
        Phase::Compiling,
        Phase::Linking,
        Phase::Running,
        Phase::Testing,
    ];

    /// The phase's name in JSON events and summaries. These names are
    /// stable: a reader of the events may match on them.
    pub fn name(self) -> &'static str {
        match self {
            Phase::Reading => "reading",
            Phase::Checking => "checking",
            Phase::Lowering => "lowering",
            Phase::Runtime => "runtime",
            Phase::Generating => "generating",
            Phase::Compiling => "compiling",
            Phase::Linking => "linking",
            Phase::Running => "running",
            Phase::Testing => "testing",
        }
    }
}

/// What happened to the phase a [`Status`] describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The phase started.
    Begin,
    /// The phase counted something, or time passed in it.
    Advance,
    /// The phase finished.
    End,
}

impl Step {
    /// The step's stable name in JSON events.
    pub fn name(self) -> &'static str {
        match self {
            Step::Begin => "begin",
            Step::Advance => "advance",
            Step::End => "end",
        }
    }
}

/// A phase as it stands, given to the [`Sink`] at each step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    /// The phase.
    pub phase: Phase,
    /// What happened to it.
    pub step: Step,
    /// How many of its items are done: files read, units compiled,
    /// executables linked, cases run.
    pub done: usize,
    /// How many items it has, where that is known.
    pub total: Option<usize>,
    /// How many items are in progress at once, where that is known.
    pub running: Option<usize>,
    /// The modules the files read declare; for [`Phase::Reading`] only.
    pub modules: Option<usize>,
    /// The time since the phase began.
    pub elapsed: Duration,
}

/// What a command did, given to the [`Sink`] once when it ends.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Source files read, where the command read any.
    pub files: Option<usize>,
    /// Modules those files declare, where they were parsed.
    pub modules: Option<usize>,
    /// Diagnostics reported.
    pub diagnostics: usize,
    /// Units compiled, where the command ran a build.
    pub compiled: Option<usize>,
    /// Units a build found up to date and did not compile again.
    pub reused: Option<usize>,
    /// Whether a whole earlier build was reused, with nothing built.
    pub build_reused: bool,
    /// The time spent in each phase that ran, in the order they first ran.
    pub phases: Vec<(Phase, Duration)>,
    /// The time from the first phase's start to the end.
    pub elapsed: Duration,
}

/// Where progress goes. The CLI installs one with [`install`].
pub trait Sink: Send {
    /// A phase began, advanced or ended.
    fn update(&mut self, status: &Status);
    /// The command ended; `summary` is what it did.
    fn summary(&mut self, summary: &Summary);
    /// What goes before a line that is not the sink's own, to clear one that
    /// the sink draws in place. It is asked once, by [`install`].
    fn line_start(&self) -> &'static str {
        ""
    }
}

/// The phase that is open.
struct Open {
    status: Status,
    started: Instant,
}

/// The reporter's state: the sink, the open phase and the summary so far.
struct State {
    sink: Box<dyn Sink>,
    open: Option<Open>,
    started: Option<Instant>,
    summary: Summary,
}

/// The installed reporter. `OnceLock` is set at most once; a `Mutex`
/// lets the threads of a build share it.
static REPORTER: OnceLock<Mutex<State>> = OnceLock::new();

/// The installed sink's [`Sink::line_start`]. It is apart from [`REPORTER`],
/// whose lock a sink holds while it writes, perhaps to a stalled reader.
static LINE_START: OnceLock<&'static str> = OnceLock::new();

/// Installs `sink` as the process's progress reporter. Only the first
/// call has an effect.
pub fn install(sink: Box<dyn Sink>) {
    let line_start = sink.line_start();
    if REPORTER.set(Mutex::new(State::new(sink))).is_ok() {
        let _ = LINE_START.set(line_start);
    }
}

/// What [`crate::notice`] writes before its line, with no lock taken: empty
/// where no sink is installed, or the sink draws nothing in place.
pub(crate) fn line_start() -> &'static str {
    LINE_START.get().copied().unwrap_or_default()
}

/// Whether a reporter is installed: work done only to report progress
/// can be skipped when none is.
pub fn active() -> bool {
    REPORTER.get().is_some()
}

/// Runs `change` on the reporter's state when one is installed. A panic
/// on another thread while it held the lock leaves the state usable.
fn with(change: impl FnOnce(&mut State)) {
    if let Some(state) = REPORTER.get() {
        change(
            &mut state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
    }
}

/// Begins `phase`, ending the phase that is open. Nothing happens when
/// `phase` is already the open one.
pub fn begin(phase: Phase) {
    with(|state| state.begin(phase, None));
}

/// Begins `phase` with `total` items to do, or gives the open `phase`
/// that total.
pub fn begin_counted(phase: Phase, total: usize) {
    with(|state| state.begin(phase, Some(total)));
}

/// Says that `done` of the open `phase`'s items are done and `running`
/// are in progress. Nothing happens when another phase is open.
pub fn advance(phase: Phase, done: usize, running: Option<usize>) {
    with(|state| {
        state.advance(phase, |status| {
            status.done = done;
            status.running = running;
        })
    });
}

/// Adds `more` to the items of the open `phase` that are done.
pub fn advance_by(phase: Phase, more: usize) {
    with(|state| state.advance(phase, |status| status.done += more));
}

/// Tells the sink how the open phase stands, so that a live display can
/// show its time passing. Returns whether a reporter is installed.
pub fn tick() -> bool {
    with(State::tick);
    active()
}

/// Ends the open phase, before what the command prints of its result.
pub fn end() {
    with(State::end);
}

/// Says that `files` source files were read, before they are parsed.
pub fn read(files: usize) {
    with(|state| state.read(files, None));
}

/// Says that `files` source files were read and parsed, declaring
/// `modules` modules. Reading is over: checking begins.
pub fn parsed(files: usize, modules: usize) {
    with(|state| {
        state.read(files, Some(modules));
        state.begin(Phase::Checking, None);
    });
}

/// Counts `count` diagnostics reported. The open phase ends first, so
/// that they are printed after its line.
pub fn diagnostics(count: usize) {
    with(|state| {
        state.end();
        state.summary.diagnostics += count;
    });
}

/// Counts a build's units: `compiled` compiled, `reused` up to date,
/// where the build knew how many were.
pub fn units(compiled: usize, reused: Option<usize>) {
    with(|state| {
        let summary = &mut state.summary;
        *summary.compiled.get_or_insert(0) += compiled;
        if let Some(reused) = reused {
            *summary.reused.get_or_insert(0) += reused;
        }
    });
}

/// Says that a whole earlier build was reused and nothing was built.
pub fn build_reused() {
    with(|state| state.summary.build_reused = true);
}

/// Ends the open phase and gives the sink the summary, where any phase
/// ran. Called when the command has finished; a second call does nothing.
pub fn finish() {
    with(State::finish);
}

impl State {
    fn new(sink: Box<dyn Sink>) -> Self {
        Self {
            sink,
            open: None,
            started: None,
            summary: Summary::default(),
        }
    }

    /// The open phase's status, when it is `phase`.
    fn open_as(&mut self, phase: Phase) -> Option<&mut Status> {
        self.open
            .as_mut()
            .map(|open| &mut open.status)
            .filter(|status| status.phase == phase)
    }

    fn begin(&mut self, phase: Phase, total: Option<usize>) {
        if let Some(status) = self.open_as(phase) {
            status.total = total.or(status.total);
            return;
        }
        self.end();
        let now = Instant::now();
        self.started.get_or_insert(now);
        let status = Status {
            phase,
            step: Step::Begin,
            done: 0,
            total,
            running: None,
            modules: None,
            elapsed: Duration::ZERO,
        };
        self.sink.update(&status);
        self.open = Some(Open {
            status,
            started: now,
        });
    }

    fn advance(&mut self, phase: Phase, change: impl FnOnce(&mut Status)) {
        if let Some(status) = self.open_as(phase) {
            change(status);
            self.tick();
        }
    }

    /// Tells the sink how the open phase stands now.
    fn tick(&mut self) {
        if let Some(open) = &mut self.open {
            open.status.step = Step::Advance;
            open.status.elapsed = open.started.elapsed();
            self.sink.update(&open.status);
        }
    }

    fn read(&mut self, files: usize, modules: Option<usize>) {
        if let Some(status) = self.open_as(Phase::Reading) {
            status.done = files;
            status.total = Some(files);
            status.modules = modules.or(status.modules);
        }
        self.summary.files = Some(files);
        self.summary.modules = modules.or(self.summary.modules);
    }

    /// Ends the open phase, if any, and adds its time to the summary.
    fn end(&mut self) {
        let Some(mut open) = self.open.take() else {
            return;
        };
        open.status.step = Step::End;
        open.status.elapsed = open.started.elapsed();
        // Nothing is in progress in a phase that has ended.
        open.status.running = None;
        self.sink.update(&open.status);
        let phases = &mut self.summary.phases;
        match phases
            .iter_mut()
            .find(|(phase, _)| *phase == open.status.phase)
        {
            Some((_, spent)) => *spent += open.status.elapsed,
            None => phases.push((open.status.phase, open.status.elapsed)),
        }
    }

    fn finish(&mut self) {
        self.end();
        let Some(started) = self.started.take() else {
            return;
        };
        let mut summary = std::mem::take(&mut self.summary);
        summary.elapsed = started.elapsed();
        self.sink.summary(&summary);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    /// A sink that keeps what it is given, shared with the test.
    #[derive(Clone, Default)]
    struct Kept(Arc<Mutex<(Vec<Status>, Vec<Summary>)>>);

    impl Sink for Kept {
        fn update(&mut self, status: &Status) {
            self.0.lock().unwrap().0.push(status.clone());
        }
        fn summary(&mut self, summary: &Summary) {
            self.0.lock().unwrap().1.push(summary.clone());
        }
    }

    fn steps(kept: &Kept) -> Vec<(Phase, Step, usize, Option<usize>)> {
        kept.0
            .lock()
            .unwrap()
            .0
            .iter()
            .map(|status| (status.phase, status.step, status.done, status.total))
            .collect()
    }

    #[test]
    fn a_phase_ends_when_the_next_begins_and_reading_gives_way_to_checking() {
        let kept = Kept::default();
        let mut state = State::new(Box::new(kept.clone()));
        state.begin(Phase::Reading, None);
        state.begin(Phase::Reading, None);
        state.read(3, Some(2));
        state.begin(Phase::Checking, None);
        state.begin(Phase::Compiling, Some(2));
        state.advance(Phase::Compiling, |status| status.done = 1);
        // Another phase's count is not this one's.
        state.advance(Phase::Linking, |status| status.done = 9);
        state.finish();
        use Phase::*;
        use Step::*;
        assert_eq!(
            steps(&kept),
            [
                (Reading, Begin, 0, None),
                (Reading, End, 3, Some(3)),
                (Checking, Begin, 0, None),
                (Checking, End, 0, None),
                (Compiling, Begin, 0, Some(2)),
                (Compiling, Advance, 1, Some(2)),
                (Compiling, End, 1, Some(2)),
            ]
        );
        let summaries = &kept.0.lock().unwrap().1;
        let [summary] = summaries.as_slice() else {
            panic!("one summary: {summaries:?}");
        };
        assert_eq!((summary.files, summary.modules), (Some(3), Some(2)));
        let phases: Vec<_> = summary.phases.iter().map(|(phase, _)| *phase).collect();
        assert_eq!(phases, [Reading, Checking, Compiling]);
    }

    #[test]
    fn a_phase_that_runs_twice_is_timed_once_in_the_summary() {
        let kept = Kept::default();
        let mut state = State::new(Box::new(kept.clone()));
        state.begin(Phase::Reading, None);
        state.begin(Phase::Checking, None);
        state.begin(Phase::Reading, None);
        state.finish();
        let summaries = &kept.0.lock().unwrap().1;
        let phases: Vec<_> = summaries[0]
            .phases
            .iter()
            .map(|(phase, _)| *phase)
            .collect();
        assert_eq!(phases, [Phase::Reading, Phase::Checking]);
    }

    #[test]
    fn nothing_is_running_in_a_phase_that_has_ended() {
        let kept = Kept::default();
        let mut state = State::new(Box::new(kept.clone()));
        state.begin(Phase::Compiling, Some(1));
        state.advance(Phase::Compiling, |status| {
            status.done = 1;
            status.running = Some(1);
        });
        state.end();
        let running: Vec<_> = kept
            .0
            .lock()
            .unwrap()
            .0
            .iter()
            .map(|status| status.running)
            .collect();
        assert_eq!(running, [None, Some(1), None]);
    }

    #[test]
    fn a_command_that_began_no_phase_has_no_summary() {
        let kept = Kept::default();
        let mut state = State::new(Box::new(kept.clone()));
        state.finish();
        assert!(kept.0.lock().unwrap().1.is_empty());
    }
}
