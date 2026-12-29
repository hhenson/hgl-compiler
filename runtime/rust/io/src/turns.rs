//! The real-time driver. A turn waits, polls the tasks ready at the start
//! of the pass, then admits input for one walk (DESIGN §14, services A1/A3).

use std::cell::Cell;
use std::io;
use std::num::NonZeroUsize;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hgl_engine::{
    ClockSource, ComputerClock, Driver, FOREVER, HostClock, Next, NodeDesc, NodeId, Run, Time,
};

use crate::{Completion, Deadline, Io, Kind, Op, Refused, sockets};

/// Choices of one run.
#[derive(Clone, Copy)]
pub struct Settings {
    /// Try io_uring by default on Linux.
    pub kind: Kind,
    /// Maximum completions per turn and per cycle.
    pub batch: NonZeroUsize,
    /// Name a poll taking longer than this in the report.
    pub poll_limit: Duration,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            kind: if cfg!(target_os = "linux") {
                Kind::Uring
            } else {
                Kind::Readiness
            },
            batch: NonZeroUsize::new(64).unwrap(),
            poll_limit: Duration::from_millis(1),
        }
    }
}

/// The source's input. Put a clone in a boxed node constant. A plan can be
/// shared, so use a separate inbox for each live run. The mutex allows the
/// constant to be shared as the engine requires. Nothing waits on another
/// thread and no user code runs with the lock held.
#[derive(Clone, Default)]
pub struct Inbox(Arc<Mutex<Vec<Completion>>>);

impl Inbox {
    /// Take the admitted batch from the source's `Piece::run`. The loop
    /// fails if the source leaves a batch in the inbox after its cycle.
    pub fn take(&self) -> Vec<Completion> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

/// A task on this graph thread. Wakes coalesce until the next pass.
#[derive(Clone, Default)]
pub struct Wake(Rc<Cell<bool>>);

impl Wake {
    /// Request one poll. During a pass this always means the following turn.
    pub fn wake(&self) {
        self.0.set(true);
    }
}

/// A task can queue work but cannot wait or drain another batch.
pub struct Submit<'a>(&'a mut dyn Io);

impl Submit<'_> {
    /// Submit a request for a future turn.
    pub fn submit(&mut self, tag: u64, op: Op) -> Result<(), Refused> {
        self.0.submit(tag, op.admit()?);
        Ok(())
    }
}

/// A task report (services §4). The supplied sink runs on the graph thread.
#[derive(Debug, PartialEq, Eq)]
pub enum Report {
    /// The elapsed time exceeded the run's budget.
    Slow(&'static NodeDesc, Duration),
    /// The task panicked and was retired.
    Panicked(&'static NodeDesc),
}

type Poll = dyn FnMut(&Wake, &mut Submit<'_>);
struct Task {
    node: &'static NodeDesc,
    wake: Wake,
    ready: bool,
    poll: Box<Poll>,
}

/// The part of a run that does I/O. Drop it and [`Run::end`] when stopping
/// early. On a normal end the loop calls `end` itself (CRUN-6).
pub struct Loop<'a> {
    run: &'a mut Run,
    io: Option<Box<dyn Io>>,
    kind: Kind,
    slow_polls: usize,
    report: Box<dyn FnMut(Report)>,
    input: NodeId,
    inbox: Inbox,
    pending: Vec<Completion>,
    settings: Settings,
    tasks: Vec<Task>,
    meter: Box<dyn HostClock>,
}

impl<'a> Loop<'a> {
    /// After the nodes start, open sockets for a real-time run only (SVC-28).
    /// Kernel timers require the default system clock (CRUN-5). For a
    /// supplied clock use [`Self::with_io`] with waits on that same clock.
    pub fn new(
        run: &'a mut Run,
        input: NodeId,
        inbox: Inbox,
        settings: Settings,
    ) -> io::Result<Self> {
        if run
            .wall_clock(ClockSource::System)
            .map_err(io::Error::other)?
            .is_none()
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "system timers require the default real-time clock. Use Loop::with_io for a supplied clock",
            ));
        }
        Self::open(
            run,
            input,
            inbox,
            settings,
            || sockets(settings.kind),
            ComputerClock::new(),
        )
    }

    /// Supply an I/O script and a clock to time task polls. The run's own
    /// clock still determines all evaluation times.
    pub fn with_io(
        run: &'a mut Run,
        input: NodeId,
        inbox: Inbox,
        settings: Settings,
        open: impl FnOnce() -> io::Result<Box<dyn Io>>,
        meter: impl HostClock + 'static,
    ) -> io::Result<Self> {
        clock(run)?;
        Self::open(run, input, inbox, settings, open, meter)
    }

    fn open(
        run: &'a mut Run,
        input: NodeId,
        inbox: Inbox,
        settings: Settings,
        open: impl FnOnce() -> io::Result<Box<dyn Io>>,
        meter: impl HostClock + 'static,
    ) -> io::Result<Self> {
        // CRUN-6: the graph has already started, but there is no Loop yet
        // to handle a failed callback in turn().
        let mut fail = |error| {
            drop(inbox.take());
            stop_after(run, error)
        };
        let io = guarded("I/O opener", open).map_err(&mut fail)?;
        let kind = guarded("Io::kind", || Ok(io.kind())).map_err(fail)?;
        Ok(Self {
            run,
            input,
            inbox,
            settings,
            kind,
            io: Some(io),
            slow_polls: 0,
            report: Box::new(|_| {}),
            tasks: Vec::new(),
            pending: Vec::new(),
            meter: Box::new(meter),
        })
    }

    /// Which implementation this run took, including any fallback.
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// During the run, why the requested implementation was unavailable.
    pub fn fallback(&self) -> Option<&io::Error> {
        self.io.as_ref()?.fallback()
    }

    /// Supply the nonblocking sink for named task reports. With no sink
    /// the loop counts slow polls and writes nothing, as for the engine log.
    pub fn report_to(&mut self, sink: impl FnMut(Report) + 'static) {
        self.report = Box::new(sink);
    }

    /// How many task polls exceeded the configured budget.
    pub fn slow_polls(&self) -> usize {
        self.slow_polls
    }

    /// Queue an operation before or between turns. Panics after the end.
    /// Admission disables SO_LINGER. Leave this option alone on any other
    /// handle while the socket is lent, including during shutdown.
    pub fn submit(&mut self, tag: u64, op: Op) -> Result<(), Refused> {
        Submit(self.io.as_deref_mut().expect("loop ended")).submit(tag, op)
    }

    /// Register a nonblocking task, ready once now and again when woken.
    pub fn spawn(
        &mut self,
        node: &'static NodeDesc,
        poll: impl FnMut(&Wake, &mut Submit<'_>) + 'static,
    ) -> Wake {
        let wake = Wake::default();
        wake.wake();
        self.tasks.push(Task {
            node,
            wake: wake.clone(),
            ready: false,
            poll: Box::new(poll),
        });
        wake
    }

    /// One wait and at most one cycle. A wait can return without a cycle,
    /// e.g. on an interrupt or when only a task is ready. An error stops
    /// the graph. Socket errors are inputs, not errors of the loop.
    pub fn turn(&mut self) -> io::Result<Next> {
        self.turn_for(Duration::MAX)
    }

    /// As [Self::turn], but also wake for an owner timer. The delay is
    /// translated to the run's wall clock for this wait only. Check the
    /// owner's monotonic clock again on return, including after clock jumps.
    /// An owner wake alone does not admit input or schedule a graph cycle.
    pub fn turn_for(&mut self, delay: Duration) -> io::Result<Next> {
        if self.io.is_none() {
            return Ok(Next::End);
        }
        let result = self.step(delay);
        if matches!(result, Ok(Next::End) | Err(_)) {
            self.tasks.clear();
            self.pending.clear();
            // CRUN-6: a failed walk may never have reached the source.
            // The plan can outlive this run and start another one.
            drop(self.inbox.take());
            self.io = None;
            return match result {
                Err(error) => Err(stop_after(self.run, error)),
                Ok(end) => self.run.end().map(|()| end).map_err(io::Error::other),
            };
        }
        result
    }

    fn next(&mut self, clock: Time) -> Next {
        self.run.next(Driver::RealTime {
            clock,
            arrival: !self.pending.is_empty(),
        })
    }

    fn step(&mut self, delay: Duration) -> io::Result<Next> {
        let now = clock(self.run)?;
        let deadline = match self.next(now) {
            Next::End => return Ok(Next::End),
            _ if self.tasks.iter().any(|task| task.wake.0.get()) => Deadline::Now,
            Next::Cycle(_) => Deadline::Now,
            Next::Wait(FOREVER) => Deadline::Never,
            Next::Wait(at) => Deadline::At(at),
            Next::Refused(_) => unreachable!("only a step can be refused"),
        };

        let deadline = earlier(now, deadline, delay);
        let room = self.settings.batch.get() - self.pending.len();
        let io = self.io.as_mut().unwrap();
        guarded("Io::wait", || io.wait(deadline, room, &mut self.pending))?;
        // CRUN-6: a meter or reporting sink failure ends the run. Only
        // the inner boundary in poll_tasks retires a single task.
        catch_unwind(AssertUnwindSafe(|| self.poll_tasks()))
            .map_err(|_| io::Error::other("task meter or report sink panicked"))?;

        // Re-read after both the wait and the pass. CRUN-2, CRUN-3, CRUN-5, CSVC-1:
        // a due hint wins, and an early arrival stays private until admitted.
        let now = clock(self.run)?;
        let next = self.next(now);
        if let Next::Cycle(at) = next {
            let admitted = !self.pending.is_empty();
            if admitted {
                self.inbox.0.lock().unwrap().append(&mut self.pending);
                self.run.root_mut().wake(self.input);
            }
            self.run.cycle(at).map_err(io::Error::other)?;
            // CSVC-1: a switched input can filter a manual wake (TIME-3).
            // Fail this turn before another wait or a second admission.
            if admitted && !self.inbox.0.lock().unwrap().is_empty() {
                return Err(io::Error::other("I/O source did not take its batch"));
            }
        }
        Ok(next)
    }

    fn poll_tasks(&mut self) {
        // Snapshot every flag before the first poll, including cross-wakes.
        for task in &mut self.tasks {
            task.ready = task.wake.0.replace(false);
        }
        let mut submit = Submit(self.io.as_deref_mut().unwrap());
        self.tasks.retain_mut(|task| {
            if !task.ready {
                return true;
            }
            let start = self.meter.steady();
            // A panicking task is removed, never resumed (services §4).
            let result = catch_unwind(AssertUnwindSafe(|| (task.poll)(&task.wake, &mut submit)));
            let elapsed = Duration::from_micros(self.meter.steady().abs_diff(start));
            if elapsed > self.settings.poll_limit {
                self.slow_polls += 1;
                (self.report)(Report::Slow(task.node, elapsed));
            }
            if result.is_err() {
                (self.report)(Report::Panicked(task.node));
            }
            result.is_ok()
        });
    }
}

/// CRUN-6: after unwinding, the caller only tears down the backend and graph.
fn guarded<T>(name: &str, callback: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    catch_unwind(AssertUnwindSafe(callback)).map_err(|payload| {
        // A Rust panic can carry a string literal or a formatted String.
        let message = payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("non-string panic payload");
        io::Error::other(format!("{name} panicked: {message}"))
    })?
}

/// Keep the original cause even where stopping after it fails (CRUN-6).
fn stop_after(run: &mut Run, error: io::Error) -> io::Error {
    match run.end() {
        Ok(()) => error,
        Err(stop) => io::Error::other(format!("{error}\n{stop}")),
    }
}

fn clock(run: &mut Run) -> io::Result<Time> {
    run.wall_clock(ClockSource::Run)
        .map_err(io::Error::other)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "I/O requires a real-time run"))
}

fn earlier(now: Time, graph: Deadline, delay: Duration) -> Deadline {
    if delay.is_zero() {
        return Deadline::Now;
    }
    // Round up so a positive sub-microsecond remainder still sleeps.
    let Ok(us) = Time::try_from(delay.as_nanos().div_ceil(1000)) else {
        return graph;
    };
    let Some(at) = now.checked_add(us) else {
        return graph;
    };
    match graph {
        Deadline::Never => Deadline::At(at),
        Deadline::At(t) => Deadline::At(t.min(at)),
        Deadline::Now => Deadline::Now,
    }
}
