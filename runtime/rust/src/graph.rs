//! The steps of one graph, whoever holds it: the run, or a host. Each works on
//! the graph's plan and its frame, and on nothing else.
//!
//! A panic in a node is caught here, once around each step, and becomes the
//! failure of that node.

use std::any::Any;

use crate::failure::{Failure, Failures, Phase, caught};
use crate::flow::{Flow, Job};
use crate::keep::Kept;
use crate::memory::{FrameMut, Start};
use crate::piece::{Cx, NodeDesc};
use crate::plan::Plan;
use crate::sched::Shared;
use crate::views::Time;

/// How a walk ended that did not fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Walked {
    /// No node is due any more.
    Done,
    /// A node waits. It is due, as all after it that were.
    Waits,
}

/// What the answer tells to a job that wakes nobody.
fn answer(flow: Flow<'_>) -> Result<(), Box<Failure>> {
    match flow {
        Flow::Idle | Flow::Ran(_) | Flow::Keyed(_) => Ok(()),
        Flow::Fail(failure) => Err(failure),
        Flow::Waits => unreachable!("only an evaluation waits"),
    }
}

/// What the plan says of the node that `call` calls.
fn described<'p>(call: impl FnOnce(Job<'_, '_>) -> Flow<'p>) -> &'static NodeDesc {
    let mut node = None;
    call(Job::Describe(&mut node));
    node.expect("every record describes its node")
}

/// What the plan says of the node `seq`.
pub(crate) fn node_of(plan: &Plan, seq: u32) -> &'static NodeDesc {
    described(|job| plan.records.call(seq, job))
}

/// The report of a panic in the node `seq`.
fn panicked(plan: &Plan, said: Box<dyn Any + Send>, seq: u32, phase: Phase) -> Box<Failure> {
    Box::new(Failure::panicked(said, node_of(plan, seq), phase))
}

/// Makes the values of a frame, and knows which one it is at.
pub(crate) struct Inits<'p> {
    plan: &'p Plan,
    making: usize,
}

impl Inits<'_> {
    /// Makes each value that `start` has still to get.
    pub(crate) fn run(&mut self, start: &mut Start<'_>) -> Result<(), Box<Failure>> {
        let plan = self.plan;
        let copied = start.copied();
        let mut init = |node| {
            self.making = node;
            answer(plan.records.call_added(node, Job::Init(start)))
        };
        if copied {
            let mut owners = plan.owners.iter();
            owners.try_for_each(|node| init(*node as usize))
        } else {
            (0..plan.records.len()).try_for_each(init)
        }
    }
}

/// Makes a frame: `start` finds its place, and runs the [`Inits`] there.
pub(crate) fn make<R>(
    plan: &Plan,
    start: impl FnOnce(&mut Inits<'_>) -> Result<R, Box<Failure>>,
) -> Result<R, Box<Failure>> {
    let mut inits = Inits { plan, making: 0 };
    caught(|| start(&mut inits)).unwrap_or_else(|said| {
        let node = described(|job| plan.records.call_added(inits.making, job));
        Err(Box::new(Failure::panicked(said, node, Phase::Init)))
    })
}

/// Calls each `start`, by rank, and makes the nodes due that run in the first
/// cycle whatever ticks (TIME-10). If one fails, the nodes that had started are
/// stopped, the last first. The one that failed has not started.
pub(crate) fn start(
    plan: &Plan,
    frame: &mut FrameMut<'_>,
    cx: &mut Cx<'_>,
) -> Result<(), Failures> {
    let started = caught(|| {
        for &seq in &plan.starts {
            cx.node = seq;
            answer(plan.records.call(seq, Job::Start(frame.again(), cx)))?;
            if std::mem::take(&mut cx.woken) {
                plan.levels.add(frame.due(), seq);
            }
        }
        for &seq in &plan.begins {
            plan.levels.add(frame.due(), seq);
        }
        Ok(())
    });
    let node = cx.node;
    let started = started.unwrap_or_else(|said| Err(panicked(plan, said, node, Phase::Start)));
    started.map_err(|first| {
        let ended = end(plan, frame, cx.now(), cx.walk, node, cx.shared());
        let mut failures = Failures::new(*first, ended);
        if let Some(stop) = cx.rollback.take() {
            failures.stop = Some(stop);
        }
        failures
    })
}

/// Evaluates the nodes that are due, by rank, and with them each node that
/// reads a value which ticks or is lost (TIME-2, TIME-3, END-4).
///
/// It begins with what is due and nothing else, resets nothing and clears
/// nothing up. So a frame may be walked more than once at one time.
pub(crate) fn walk(
    plan: &Plan,
    frame: &mut FrameMut<'_>,
    cx: &mut Cx<'_>,
) -> Result<Walked, Box<Failure>> {
    walk_by(plan, frame, cx, |seq, frame, cx| {
        plan.records.call(seq, Job::Run(frame, cx))
    })
}

/// The same for a member of a mesh whose result `node` gives: `kept` gets the
/// value that goes (CTRL-13). A walk of its own, so that no other one asks.
pub(crate) fn walk_keeping(
    plan: &Plan,
    frame: &mut FrameMut<'_>,
    cx: &mut Cx<'_>,
    (node, kept): (u32, &Kept),
) -> Result<Walked, Box<Failure>> {
    walk_by(plan, frame, cx, |seq, frame, cx| {
        let job = if seq == node {
            Job::Keep(frame, cx, kept)
        } else {
            Job::Run(frame, cx)
        };
        plan.records.call(seq, job)
    })
}

/// The walk, with what evaluates a node. Each caller gets code of its own.
#[inline]
fn walk_by<'p, 'r>(
    plan: &'p Plan,
    frame: &mut FrameMut<'_>,
    cx: &mut Cx<'r>,
    run: impl for<'a> Fn(u32, FrameMut<'a>, &'a mut Cx<'r>) -> Flow<'p>,
) -> Result<Walked, Box<Failure>> {
    let walked = caught(|| {
        while let Some(seq) = plan.levels.take(frame.due()) {
            // For a hint that the node needs, and for the report of a panic.
            cx.node = seq;
            #[cfg(test)]
            if crate::trial::waits() {
                plan.levels.add(frame.due(), seq);
                return Ok(Walked::Waits);
            }
            cx.count(|work| work.evaluated += 1);
            cx.parts = None;
            match run(seq, frame.again(), &mut *cx) {
                Flow::Idle => {}
                Flow::Ran(readers) => {
                    let due = frame.due();
                    crate::plan::notify(readers, cx.parts.as_ref(), |list| {
                        for &reader in list {
                            plan.levels.add(due, reader);
                        }
                    });
                }
                Flow::Keyed(readers) => {
                    for &reader in &readers[..plan.splitters(seq)] {
                        plan.levels.add(frame.due(), reader);
                    }
                }
                Flow::Fail(failure) => return Err(failure),
                Flow::Waits => {
                    plan.levels.add(frame.due(), seq);
                    return Ok(Walked::Waits);
                }
            }
        }
        Ok(Walked::Done)
    });
    walked.unwrap_or_else(|said| Err(panicked(plan, said, cx.node, Phase::Run)))
}

/// ERR-8, TIME-10. What a node wrote before a failure stands, and so does what it named. But
/// whoever follows a reference runs after the node that gives it, which the walk that failed
/// did not come to. So these run now, for the result that a `capture` goes on with. No reader
/// is woken. A run that fails has no such result, and its graph is left as it is.
///
/// One that ran already, or whose node named nothing, finds what it had. `d[key]` in a graph
/// is no reference that a node gave, so a key that the walk did not come to selects nothing.
#[cold]
pub(crate) fn settle(plan: &Plan, frame: &mut FrameMut<'_>, cx: &mut Cx<'_>) {
    let failed = cx.node;
    for &seq in &plan.follows {
        cx.node = seq;
        // It cannot fail, and the failure of the walk is the one to report.
        plan.records.call(seq, Job::Run(frame.again(), cx));
    }
    cx.node = failed;
}

/// Ends a graph: nothing in it is due any more, and the nodes that started,
/// those with a `seq` below `started`, are stopped, the last first (CRUN-6).
///
/// A `stop` that fails or panics does not keep the others from stopping. The
/// first of these failures is returned. A `stop` can use what the run is given, but it
/// has no queue: no wake comes any more.
pub(crate) fn end(
    plan: &Plan,
    frame: &mut FrameMut<'_>,
    now: Time,
    walk: u64,
    started: u32,
    shared: &Shared,
) -> Result<(), Failure> {
    #[cfg(test)]
    let before = crate::trial::before_end(frame.due());
    crate::due::end(frame.due());
    #[cfg(test)]
    if let Some(before) = before {
        crate::trial::after_end(before, frame.due());
    }
    let started = plan.stops.partition_point(|seq| *seq < started);
    let mut cx = Cx::ending(now).of(plan, shared);
    cx.walk = walk;
    let mut first = Ok(());
    for &seq in plan.stops[..started].iter().rev() {
        cx.node = seq;
        let failed = shared.state.failed_stops();
        let stop = || answer(plan.records.call(seq, Job::Stop(frame.again(), &mut cx)));
        let stopped = caught(stop)
            .unwrap_or_else(|said| Err(panicked(plan, said, seq, Phase::Stop)))
            .map_err(|failure| *failure);
        // A failure from a graph inside the node is counted there.
        if let Err(failure) = &stopped
            && shared.state.failed_stops() == failed
        {
            shared.state.stop_failed(failure);
        }
        first = first.and(stopped);
    }
    first
}
