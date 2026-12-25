//! One live copy of a graph: its start, its cycles and its stop.

use std::error::Error;
use std::fmt;
use std::sync::Arc;

use crate::due::Due;
use crate::flow::{Flow, Job};
use crate::memory::{Frame, In, NEVER, Stored, Time};
use crate::piece::{Cx, Fault, NodeDesc};
use crate::plan::Plan;
use crate::wiring::NodeId;

/// What a node was doing when it failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Making its state.
    Init,
    /// Its `start`.
    Start,
    /// An evaluation.
    Run,
    /// Its `stop`.
    Stop,
}

/// The failure of a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failure {
    /// What failed, and where.
    pub fault: Fault,
    /// The node.
    pub node: &'static NodeDesc,
    /// What it was doing.
    pub phase: Phase,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Fault { code, at } = self.fault;
        let phase = match self.phase {
            Phase::Init => "init",
            Phase::Start => "start",
            Phase::Run => "run",
            Phase::Stop => "stop",
        };
        let node = self.node.name;
        write!(f, "{}:{}: {code}, in {phase} of `{node}`", at.file, at.line)
    }
}

impl Error for Failure {}

/// The failure that an answer tells of. The answer is of a job that wakes
/// nobody.
fn failure(flow: Flow<'_>, phase: Phase) -> Result<(), Failure> {
    match flow {
        Flow::Idle | Flow::Ran(_) => Ok(()),
        Flow::Fail(fault, node) => Err(Failure { fault, node, phase }),
    }
}

/// A live copy of a graph. A plan can have several at once.
///
/// End it with [`stop`](Self::stop), also after a cycle that failed. One that
/// is only dropped frees its memory and calls no `stop` of a node.
#[must_use = "an instance that is dropped calls no `stop`"]
pub struct Instance {
    plan: Arc<Plan>,
    frame: Frame,
    due: Due,
    /// The time of the last cycle, or of the start before the first.
    now: Time,
}

impl Instance {
    /// Starts a graph at `now`, which is above 0: makes the state of every
    /// node, then calls each `start`, by rank.
    ///
    /// If a `start` fails, the nodes that had started are stopped, the last
    /// first, and its failure is returned. If the state of a node cannot be
    /// made, none had started.
    pub fn start(plan: &Arc<Plan>, now: Time) -> Result<Self, Failure> {
        assert!(now > NEVER, "a graph starts at a time above 0");
        let frame = Frame::start(&plan.layout, |start| {
            (0..plan.records.len()).try_for_each(|node| {
                let flow = plan.records.call_added(node, Job::Init(start));
                failure(flow, Phase::Init)
            })
        })?;
        let mut instance = Instance {
            plan: Arc::clone(plan),
            frame,
            due: Due::new(plan.records.len()),
            now,
        };
        for &seq in &plan.starts {
            let job = Job::Start(&mut instance.frame, &mut Cx::new(now));
            if let Err(failed) = failure(plan.records.call(seq, job), Phase::Start) {
                // The failure to report is the first one, so not one of these.
                let _ = instance.stop_below(seq);
                return Err(failed);
            }
        }
        Ok(instance)
    }

    /// Makes a node due: the next walk evaluates it. The walk does not ask
    /// why. A node that the plan left out (FN-3) stays out. Panics if it is a
    /// node of another wiring.
    pub fn wake(&mut self, node: NodeId) {
        if let Some(seq) = self.plan.seq(node) {
            self.due.add(seq);
        }
    }

    /// Walks the graph at `now`: evaluates the nodes that are due, by rank,
    /// and with them each node that reads a value which ticks or is lost
    /// (TIME-2, TIME-3, END-4).
    ///
    /// An instance may be walked more than once at one `now`: a walk begins
    /// with what is due and nothing else, resets nothing and clears nothing
    /// up. Panics if `now` lies before the last walk.
    ///
    /// The first failure ends the walk, and what was due after it stays so.
    pub fn cycle(&mut self, now: Time) -> Result<(), Failure> {
        assert!(now >= self.now, "a cycle lies before the last one");
        self.now = now;
        let mut cx = Cx::new(now);
        while let Some(seq) = self.due.take() {
            let job = Job::Run(&mut self.frame, &mut cx);
            match self.plan.records.call(seq, job) {
                Flow::Idle => {}
                Flow::Ran(readers) => {
                    for &reader in readers {
                        self.due.add(reader);
                    }
                }
                Flow::Fail(fault, node) => {
                    let phase = Phase::Run;
                    return Err(Failure { fault, node, phase });
                }
            }
        }
        Ok(())
    }

    /// The result of the run as the last cycle left it, or `None` where the
    /// graph has none. Panics if it is no `T`.
    pub fn result<T: Stored>(&self) -> Option<In<'_, T>> {
        let link = self.plan.result()?;
        Some(In::new(self.frame.read().output(link), self.now))
    }

    /// Stops the graph: calls each `stop`, the highest rank first. They read
    /// the time of the last cycle. One that fails does not keep the others
    /// from stopping, and the first failure is returned.
    pub fn stop(mut self) -> Result<(), Failure> {
        self.stop_below(u32::MAX)
    }

    /// Stops the nodes with a `seq` below `end`.
    fn stop_below(&mut self, end: u32) -> Result<(), Failure> {
        let mut first = Ok(());
        let stops = &self.plan.stops;
        let started = stops.partition_point(|seq| *seq < end);
        for &seq in stops[..started].iter().rev() {
            let job = Job::Stop(&mut self.frame, &mut Cx::new(self.now));
            let stopped = failure(self.plan.records.call(seq, job), Phase::Stop);
            first = first.and(stopped);
        }
        first
    }
}
