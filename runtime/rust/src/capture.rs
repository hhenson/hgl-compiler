//! ERR-8. Only the host's two outputs and its place in the parent's
//! wake queue outlive an attempt. A failed part cannot be resumed.

use crate::flow::{Flow, Job};
use crate::graph::{self, Walked};
use crate::hints::Hints;
use crate::memory::{Called, Frame, Link, Lower, Node, Off, Stamped};
use crate::outer::{Source, Tell};
use crate::publications::Publications;
use crate::stored::registered;
use crate::views::{Evaluation, News};
use crate::whole::{self, Whole, find, up};
use crate::{
    Cx, Dict, Failure, Fault, In, InstanceId, Key, NEVER, NodeDesc, Out, Phase, Plan, Stored, Time,
    Wakes,
};

/// An evaluation failure with its original site, member path and time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapturedError {
    /// The node and operation that failed.
    pub failure: Box<Failure>,
    /// The cycle of the failure, even when sampled by a later part.
    pub evaluation_time: Time,
}

registered! {
    [] CapturedError { Self { failure, evaluation_time } }
}

impl Default for CapturedError {
    fn default() -> Self {
        const EMPTY: &NodeDesc = &NodeDesc {
            name: "",
            at: crate::Place { file: "", line: 0 },
        };
        Self {
            failure: Box::new(Failure::new(Fault::new("", EMPTY.at), EMPTY, Phase::Run)),
            evaluation_time: NEVER,
        }
    }
}

/// A result that a capture can retain independently of its child frame.
pub trait CaptureValue: Stored + Default {
    /// Copy a publication to the host. `ticked` says that its value changed, and
    /// not only keys. Return whether keys alone changed.
    #[doc(hidden)]
    fn retain(input: In<'_, Self>, ticked: bool, out: &mut Out<'_, Self>, replace: bool) -> bool;
}

impl<T: Stored + Default + Clone> CaptureValue for T {
    fn retain(input: In<'_, Self>, _: bool, out: &mut Out<'_, Self>, _: bool) -> bool {
        if let Some(value) = input.value() {
            out.write(value.clone());
        } else {
            out.invalidate();
        }
        false
    }
}

impl<K: Key, V: Stored + Clone> CaptureValue for Dict<K, V> {
    fn retain(input: In<'_, Self>, ticked: bool, out: &mut Out<'_, Self>, replace: bool) -> bool {
        out.retain_dict(input, ticked, replace) == News::Keys
    }
}

pub(crate) struct Host<V> {
    pub(crate) desc: &'static NodeDesc,
    pub(crate) at: Off<Node<V, Node<CapturedError, State>>>,
    pub(crate) restart: bool,
    pub(crate) plan: Plan,
    pub(crate) result: Option<Link<V>>,
    pub(crate) ports: Box<[(Source, Tell, Option<Tell>)]>,
    pub(crate) errors: usize,
    pub(crate) splitters: usize,
}

#[derive(Default)]
pub(crate) struct State {
    live: Option<Box<Part>>,
    wakes: Wakes,
    rollback: Option<Box<Failure>>,
}

registered! {
    [] State { Self { live, wakes, rollback } }
}

struct Part {
    frame: Frame,
    hints: Hints,
    started_walk: u64,
    unseen: Vec<Option<Source>>,
    walking: bool,
    publications: Option<Box<Publications>>,
    // A successor must first produce a value, even if it already has keys.
    replacing: bool,
    copied: bool,
}

impl<V: CaptureValue> Host<V> {
    fn start(
        &self,
        host: Lower<'_>,
        state: &mut State,
        cx: &Cx<'_>,
        replacing: bool,
    ) -> Result<(), Box<Failure>> {
        let plan = &self.plan;
        let mut frame = Frame::empty(plan.frame_bytes());
        let started = if replacing { cx.now() } else { host.started() };
        graph::make(plan, |inits| {
            frame.make(&plan.layout, started, |s| inits.run(s))
        })?;
        let mut hints = Hints::new();
        let up = up(host, cx, started, cx.walk, false, &[]);
        let mut child = Cx::new(cx.now(), InstanceId(0), &mut hints, true).of(plan, cx.given());
        if let Err(failed) = graph::start(plan, &mut frame.write().inside(&up), &mut child) {
            state.rollback = failed.stop;
            return Err(Box::new(failed.first));
        }
        state.live = Some(Box::new(Part {
            frame,
            hints,
            started_walk: cx.walk,
            unseen: vec![None; self.ports.len()],
            walking: false,
            publications: None,
            replacing,
            copied: false,
        }));
        Ok(())
    }

    fn stop(&self, host: Lower<'_>, state: &mut State, cx: &Cx<'_>) -> Result<(), Box<Failure>> {
        state.wakes.clear();
        let Some(mut part) = state.live.take() else {
            return state.rollback.take().map_or(Ok(()), Err);
        };
        whole::end(
            &self.plan,
            &mut part.frame,
            host,
            cx,
            part.started_walk,
            &part.unseen,
        )
        .map_err(Box::new)
    }

    fn walk(
        &self,
        host: Lower<'_>,
        part: &mut Part,
        cx: &Cx<'_>,
        out: &mut Out<'_, V>,
        news: &mut News,
    ) -> Result<Walked, Box<Failure>> {
        let child = Whole {
            region: &mut part.frame,
            hints: &mut part.hints,
            publications: &mut part.publications,
            unseen: &mut part.unseen,
            started_walk: part.started_walk,
            walking: &mut part.walking,
        };
        child.walk(
            &self.plan,
            host,
            cx,
            self.ports.iter().map(|(source, tell, _)| (*source, tell)),
            |gave| {
                let Some(result) = self.result else {
                    return;
                };
                let (input, event) = gave.of(result);
                if event != News::None && (!part.replacing || input.valid()) {
                    let keys = V::retain(input, event == News::Value, out, !part.copied);
                    part.copied = true;
                    part.replacing = false;
                    if out.changed() {
                        *news = News::Value;
                    } else if keys {
                        *news = News::Keys;
                    }
                }
            },
        )
    }

    fn next(&self, part: &mut Part) -> Time {
        part.hints
            .first_wake(|at, hint| find(&self.plan, &mut part.frame, at, hint))
            .unwrap_or(NEVER)
    }

    fn run<'p>(
        &self,
        host: Lower<'_>,
        node: &mut Node<V, Node<CapturedError, State>>,
        cx: &mut Cx<'_>,
        readers: &'p [u32],
    ) -> Flow<'p> {
        let now = cx.now();
        let Node {
            out: error,
            own: state,
        } = &mut node.own;
        if state.live.is_none() {
            // As for a switched input, filter before entering the body.
            // Neither an input loss nor a key-only change restarts a part.
            // ERR-8.3. Further walks at the failure time are the same cycle.
            if !self.restart
                || error.stamp() == now
                || !self
                    .ports
                    .iter()
                    .filter_map(|(_, _, tell)| tell.as_ref())
                    .any(|tell| tell(&host, now, cx.report()) == (News::Value, true))
            {
                return Flow::Idle;
            }
            if let Err(failure) = self.start(host, state, cx, true) {
                return Flow::Fail(failure);
            }
        }
        let part = state.live.as_mut().expect("the part started");
        if !part.walking {
            state.wakes.before(now);
        }
        let mut news = News::None;
        let walked = {
            let mut out = Evaluation::new(&mut node.out, now);
            out.mesh_result(&host, self.at.link());
            self.walk(host, part, cx, &mut out, &mut news)
        };
        if news != News::None {
            cx.record(self.at.link(), news);
        }
        let mut first = self.errors;
        match walked {
            Ok(Walked::Waits) => return Flow::Waits,
            Ok(Walked::Done) => state.wakes.pending = self.next(part),
            Err(failure) => {
                if failure.phase != Phase::Run || failure.code == Failure::PANIC {
                    return Flow::Fail(failure);
                }
                // ERR-8. A failed stop escapes without publishing an error.
                if let Err(failure) = self.stop(host, state, cx) {
                    return Flow::Fail(failure);
                }
                let mut error = Out::new(error, now);
                error.mesh_result(&host, self.at.second());
                error.write(CapturedError {
                    failure,
                    evaluation_time: now,
                });
                cx.record(self.at.second(), News::Value);
                first = 0;
            }
        }
        state.wakes.after(now + 1, cx);
        let end = match news {
            News::None => self.errors,
            News::Keys => self.errors + self.splitters,
            News::Value => readers.len(),
        };
        if end == first {
            Flow::Idle
        } else {
            Flow::Ran(&readers[first..end])
        }
    }
}

impl<V: CaptureValue> Called for Host<V> {
    fn call<'p>(&'p self, readers: &'p [u32], job: Job<'_, '_>) -> Flow<'p> {
        match job {
            Job::Init(start) => start.make(
                self.at,
                Node {
                    out: Stamped::never(V::default()),
                    own: Node {
                        out: Stamped::never(CapturedError::default()),
                        own: State::default(),
                    },
                },
            ),
            Job::Start(frame, cx) => {
                let (host, node) = frame.split(self.at);
                let state = &mut node.own.own;
                if let Err(failure) = self.start(host, state, cx, false) {
                    cx.rollback = state.rollback.take();
                    return Flow::Fail(failure);
                }
                let part = state.live.as_mut().expect("the first part started");
                let now = cx.now();
                state.wakes.pending = if crate::due::is_empty(part.frame.due()) {
                    self.next(part)
                } else {
                    now
                };
                if cx.in_cycle && state.wakes.pending == now {
                    cx.woken = true;
                } else {
                    state.wakes.after(now, cx);
                }
            }
            Job::Run(mut frame, cx) => {
                let (host, node) = frame.again().split(self.at);
                let flow = self.run(host, node, cx, readers);
                if !self.restart && node.own.own.live.is_none() {
                    cx.retire(frame.due());
                }
                return flow;
            }
            Job::Stop(frame, cx) => {
                let (host, node) = frame.split(self.at);
                if let Err(failure) = self.stop(host, &mut node.own.own, cx) {
                    return Flow::Fail(failure);
                }
            }
            Job::Mesh(frame, path) => {
                let state = &mut frame.split(self.at).1.own.own;
                let part = state.live.as_mut().expect("a live selection");
                crate::mesh::wake(&self.plan, part.frame.write(), &path[1..]);
            }
            Job::Find(frame, hint, found) => {
                *found = frame.split(self.at).1.own.own.wakes.find(hint)
            }
            Job::Describe(desc) => *desc = Some(self.desc),
        }
        Flow::Idle
    }
}

#[cfg(test)]
mod tests;
