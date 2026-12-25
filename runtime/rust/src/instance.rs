//! One live copy of a graph: its start, its cycles and its end.

use std::sync::Arc;

use crate::due::Due;
use crate::failure::{Failure, Failures, Phase, caught};
use crate::flow::{Flow, Job};
use crate::memory::{Frame, In, Stored, Time};
use crate::piece::{Cx, NodeDesc};
use crate::plan::Plan;
use crate::sched::{InstanceId, Sched};
use crate::views::NEVER;
use crate::wakes::Found;
use crate::wiring::NodeId;

/// The failure that an answer tells of. The answer is of a job that wakes
/// nobody.
fn failure(flow: Flow<'_>, phase: Phase) -> Result<(), Failure> {
    match flow {
        Flow::Idle | Flow::Ran(_) => Ok(()),
        Flow::Fail(fault, node) => Err(Failure::new(fault, node, phase)),
    }
}

/// A live copy of a graph. A plan can have several at once, and a run too: they
/// share its [`Sched`].
///
/// End it with [`end`](Self::end), also after a cycle that failed. One that is
/// only dropped frees its memory and calls no `stop` of a node.
#[must_use = "an instance that is dropped calls no `stop`"]
pub struct Instance {
    id: InstanceId,
    plan: Arc<Plan>,
    frame: Frame,
    due: Due,
    /// The time of the last cycle, or of the start before the first.
    now: Time,
    /// The nodes with a lower `seq` have started and are not stopped yet.
    started: u32,
    ended: bool,
}

impl Instance {
    /// Starts a graph at `now`: makes the state of every node, then calls each
    /// `start`, by rank.
    ///
    /// If a `start` fails, the nodes that had started are stopped, the last
    /// first. If the state of a node cannot be made, none had started.
    ///
    /// In the middle of a cycle, that is after [`Sched::begin`] with the same
    /// time and before [`Sched::next`], a wake that a `start` asks for at `now`
    /// belongs to that cycle: its node is due at once. The hints of the other
    /// instances are left alone.
    ///
    /// Panics if `now` is no time of a run (CRUN-3).
    pub fn start(plan: &Arc<Plan>, now: Time, sched: &mut Sched) -> Result<Self, Failures> {
        assert!(now > NEVER, "a graph starts at a time above 0");
        let mut making = 0;
        let made = caught(|| {
            Frame::start(&plan.layout, |start| {
                (0..plan.records.len()).try_for_each(|node| {
                    making = node;
                    let flow = plan.records.call_added(node, Job::Init(start));
                    failure(flow, Phase::Init)
                })
            })
        });
        let made = made.unwrap_or_else(|said| {
            let node = described(|job| plan.records.call_added(making, job));
            Err(Failure::panicked(said, node, Phase::Init))
        });
        let frame = made.map_err(|first| Failures::new(first, Ok(())))?;
        let mut instance = Instance {
            id: sched.number(),
            plan: Arc::clone(plan),
            frame,
            due: Due::new(plan.records.len()),
            now,
            started: 0,
            ended: false,
        };
        if let Err(first) = instance.start_nodes(sched) {
            return Err(Failures::new(first, instance.end()));
        }
        Ok(instance)
    }

    /// Calls each `start`, and notes how far it came.
    fn start_nodes(&mut self, sched: &mut Sched) -> Result<(), Failure> {
        let mut cx = Cx::new(self.now, self.id, sched);
        let started = caught(|| {
            for &seq in &self.plan.starts {
                cx.node = seq;
                let flow = self
                    .plan
                    .records
                    .call(seq, Job::Start(&mut self.frame, &mut cx));
                failure(flow, Phase::Start)?;
                if std::mem::take(&mut cx.woken) {
                    self.due.add(seq);
                }
            }
            Ok(())
        });
        let node = cx.node;
        let started = started.unwrap_or_else(|said| Err(self.panicked(said, node, Phase::Start)));
        // A node whose `start` failed has not started, and no later one has.
        self.started = if started.is_ok() { u32::MAX } else { node };
        started
    }

    /// Its number in the run.
    pub fn id(&self) -> InstanceId {
        self.id
    }

    /// Makes a node due: the next walk evaluates it. The walk does not ask
    /// why. A node that the plan left out (FN-3) stays out, and none of an
    /// instance that ended runs again. Panics if it is a node of another
    /// wiring.
    pub fn wake(&mut self, node: NodeId) {
        if let Some(seq) = self.plan.seq(node) {
            self.add_due(seq);
        }
    }

    pub(crate) fn add_due(&mut self, seq: u32) {
        if !self.ended {
            self.due.add(seq);
        }
    }

    /// Whether a node is due.
    pub fn is_due(&self) -> bool {
        !self.due.is_empty()
    }

    /// Compares the hint of a node for `at` with its wake.
    pub(crate) fn find(&mut self, at: Time, seq: u32) -> Found {
        let mut found = Found::Nothing;
        if !self.ended {
            let job = Job::Find(&mut self.frame, at, &mut found);
            self.plan.records.call(seq, job);
        }
        found
    }

    /// Walks the graph at `now`: evaluates the nodes that are due, by rank,
    /// and with them each node that reads a value which ticks or is lost
    /// (TIME-2, TIME-3, END-4).
    ///
    /// An instance may be walked more than once at one `now`: a walk begins
    /// with what is due and nothing else, resets nothing and clears nothing
    /// up. Panics if `now` lies before the last walk.
    ///
    /// The first failure ends the walk. The caller then calls
    /// [`end`](Self::end). A panic in a node is caught here, once for the
    /// whole walk, and is a failure of that node.
    pub fn cycle(&mut self, now: Time, sched: &mut Sched) -> Result<(), Failure> {
        assert!(now >= self.now, "a cycle lies before the last one");
        self.now = now;
        let mut cx = Cx::new(now, self.id, sched);
        let walked = caught(|| self.walk(&mut cx));
        walked.unwrap_or_else(|said| Err(self.panicked(said, cx.node, Phase::Run)))
    }

    fn walk(&mut self, cx: &mut Cx<'_>) -> Result<(), Failure> {
        while let Some(seq) = self.due.take() {
            // For a hint that the node needs, and for the report of a panic.
            cx.node = seq;
            match self.plan.records.call(seq, Job::Run(&mut self.frame, cx)) {
                Flow::Idle => {}
                Flow::Ran(readers) => {
                    for &reader in readers {
                        self.due.add(reader);
                    }
                }
                Flow::Fail(fault, node) => return Err(Failure::new(fault, node, Phase::Run)),
            }
        }
        Ok(())
    }

    /// The report of a panic in the node `seq`.
    fn panicked(&self, said: Box<dyn std::any::Any + Send>, seq: u32, phase: Phase) -> Failure {
        let node = described(|job| self.plan.records.call(seq, job));
        Failure::panicked(said, node, phase)
    }

    /// The result of the run as the last cycle left it, or `None` where the
    /// graph has none. It can be read after the end too. Panics if it is no
    /// `T`.
    pub fn result<T: Stored>(&self) -> Option<In<'_, T>> {
        let link = self.plan.result()?;
        Some(In::new(self.frame.read().output(link), self.now))
    }

    /// Ends this instance, and nothing else of its run. The end of a run calls
    /// it, and so does whoever holds an instance that failed (ERR-8).
    ///
    /// - No node of it is evaluated again, in this cycle neither, and its
    ///   pending wakes are gone. A hint that is still in the queue finds an
    ///   instance that has ended, and makes no cycle.
    /// - Every node that started is stopped, the last first, also the one that
    ///   failed (CRUN-6). They read the time of the last cycle. A `stop` that
    ///   fails or panics does not keep the others from stopping.
    /// - The values stay as they are until the instance is dropped.
    ///
    /// The first failure of a `stop` is returned: it fails the run, also where
    /// the failure before it was captured. A second call does nothing.
    pub fn end(&mut self) -> Result<(), Failure> {
        self.ended = true;
        self.due.clear();
        let started = std::mem::take(&mut self.started);
        let stops = &self.plan.stops;
        let started = stops.partition_point(|seq| *seq < started);
        let mut cx = Cx::ending(self.now);
        let mut first = Ok(());
        for &seq in stops[..started].iter().rev() {
            let job = Job::Stop(&mut self.frame, &mut cx);
            let stopped = caught(|| failure(self.plan.records.call(seq, job), Phase::Stop));
            let stopped = stopped.unwrap_or_else(|said| Err(self.panicked(said, seq, Phase::Stop)));
            first = first.and(stopped);
        }
        first
    }
}

/// What the plan says of the node that `call` calls.
fn described<'p>(call: impl FnOnce(Job<'_, '_>) -> Flow<'p>) -> &'static NodeDesc {
    let mut node = None;
    call(Job::Describe(&mut node));
    node.expect("every record describes its node")
}
