//! ERR-8. Only the host's two outputs, its place in the parent's wake queue
//! and the endpoints outside that the result observed (`beyond`) outlive an
//! attempt. A failed part cannot be resumed.

use std::any::Any;

use crate::beyond::{Reach, Seen};
use crate::branch::{BranchResult, Told};
use crate::flow::{Flow, Job};
use crate::graph::{self, Walked};
use crate::hints::Hints;
use crate::keep::Kept;
use crate::memory::{Called, Frame, FrameMut, Lower, Node, Off, Stamped};
use crate::outer::{Source, Tell};
use crate::publications::Publications;
use crate::stored::registered;
use crate::views::{Evaluation, News};
use crate::whole::{self, Whole, find, up};
use crate::{
    CapturedError, Cx, Failure, InstanceId, NEVER, NodeDesc, Out, Phase, Plan, Time, Wakes,
};

pub(crate) struct Host<V: BranchResult> {
    pub(crate) desc: &'static NodeDesc,
    pub(crate) at: Off<Node<V, Node<CapturedError, State>>>,
    pub(crate) restart: bool,
    pub(crate) plan: Plan,
    pub(crate) result: Option<V::Links>,
    pub(crate) ports: Box<[(Source, Tell, Option<Tell>)]>,
    /// Where those ports lead that give no reference on: see [`Reach`].
    pub(crate) plain: Box<[Source]>,
    /// How many readers the error has.
    pub(crate) errors: usize,
    /// Whether the readers of each part of the value have a list of their own, before
    /// that of the error: see `part_readers` of the plan.
    pub(crate) grouped: bool,
    pub(crate) splitters: usize,
}

#[derive(Default)]
pub(crate) struct State {
    live: Option<Box<Part>>,
    wakes: Wakes,
    rollback: Option<Box<Failure>>,
    /// ERR-8.5. What the result of an ended part observed outside it, a
    /// [`BranchResult::Held`], until the result of a new part has a value. `None`
    /// where all of it was the part's own.
    held: Option<Held>,
}

/// It does not name the type of the result, as [`State`] does not.
type Held = Box<dyn Any + Send + Sync>;

registered! {
    [] State { Self { live, wakes, rollback, held } }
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

impl<V: BranchResult> Host<V> {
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
        let mut child = Cx::new(cx.now(), InstanceId(0), &mut hints, true).of(plan, cx.shared());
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
        told: &mut Told,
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
                let Some(result) = &self.result else {
                    return;
                };
                let (happened, valid) = V::told(result, gave);
                // ERR-8.5. What an ended part gave stays until the new one has a value.
                if happened && (!part.replacing || valid) {
                    let gave = gave.entering(!part.copied);
                    V::retain(result, &gave, self.at.link(), out, told);
                    part.copied = true;
                    part.replacing = false;
                }
            },
        )
    }

    fn next(&self, part: &mut Part) -> Time {
        part.hints
            .first_wake(|at, hint| find(&self.plan, &mut part.frame, at, hint))
            .unwrap_or(NEVER)
    }

    /// Whether this turn starts a new part. `failed` is the time of the last failure.
    fn restarts(&self, host: &Lower<'_>, failed: Time, cx: &Cx<'_>) -> bool {
        let now = cx.now();
        // As for a switched input, filter before entering the body.
        // Neither an input loss nor a key-only change restarts a part.
        // ERR-8.3. Further walks at the failure time are the same cycle.
        self.restart
            && failed != now
            && self
                .ports
                .iter()
                .filter_map(|(_, _, tell)| tell.as_ref())
                .any(|tell| {
                    let (news, valid, _) = tell(host, now, cx.report());
                    news == News::Value && valid
                })
    }

    /// Walks the part that lives, if any, and copies what its result gave. Where that has
    /// no value yet or the part has ended, the value goes on with what the result before
    /// observed outside its part (ERR-8.5).
    fn turn(
        &self,
        host: Lower<'_>,
        state: &mut State,
        cx: &Cx<'_>,
        out: &mut Out<'_, V>,
        told: &mut Told,
    ) -> Result<Walked, Box<Failure>> {
        let mut walked = Ok(Walked::Done);
        if let Some(part) = &mut state.live {
            walked = self.walk(host, part, cx, out, told);
            match &walked {
                Ok(Walked::Waits) => return walked,
                Err(failure) if escapes(failure) => return walked,
                _ if part.replacing => {}
                Ok(Walked::Done) => state.held = None,
                Err(_) => state.held = self.reach(host, part),
            }
        }
        let held = state.held.as_ref();
        if let Some(held) = held.and_then(|held| held.downcast_ref::<V::Held>()) {
            V::follow(held, &Seen::new(&host, cx), self.at.link(), out, told);
        }
        walked
    }

    /// What the result of `part` observes outside it, if anything.
    fn reach(&self, host: Lower<'_>, part: &mut Part) -> Option<Held> {
        let up = whole::around(host);
        let mut from = Reach::new(&self.plan, part.frame.write().inside(&up), &self.plain);
        let held: Held = Box::new(V::reach(self.result.as_ref()?, &mut from));
        from.found.then_some(held)
    }

    fn run<'p>(
        &self,
        host: Lower<'_>,
        node: &mut Node<V, Node<CapturedError, State>>,
        cx: &mut Cx<'_>,
        readers: &'p [u32],
        kept: Option<&Kept>,
    ) -> Flow<'p> {
        let now = cx.now();
        let Node {
            out: error,
            own: state,
        } = &mut node.own;
        if state.live.is_none() {
            if self.restarts(&host, error.stamp(), cx) {
                if let Err(failure) = self.start(host, state, cx, true) {
                    return Flow::Fail(failure);
                }
            } else if state.held.is_none() {
                return Flow::Idle;
            }
        }
        if state.live.as_ref().is_some_and(|part| !part.walking) {
            state.wakes.before(now);
        }
        let mut told = Told::touching(cx.report().is_some());
        let walked = {
            let after = kept.and_then(|kept| kept.after(self.at.link()));
            let mut out = Evaluation::with(&mut node.out, now, after.as_ref());
            self.turn(host, state, cx, &mut out, &mut told)
        };
        let news = told.news;
        if V::PARTS {
            cx.record_parts(&told.parts);
            // TIME-3. `notify` wakes the readers of these parts alone.
            cx.parts = told.touched;
        } else if news != News::None {
            cx.record(self.at.link(), news);
        }
        let mut failed = false;
        match walked {
            Ok(Walked::Waits) => return Flow::Waits,
            Ok(Walked::Done) => {
                if let Some(part) = &mut state.live {
                    state.wakes.pending = self.next(part);
                }
            }
            Err(failure) => {
                if escapes(&failure) {
                    return Flow::Fail(failure);
                }
                // ERR-8. A failed stop escapes without publishing an error.
                if let Err(failure) = self.stop(host, state, cx) {
                    return Flow::Fail(failure);
                }
                let after = kept.and_then(|kept| kept.after(self.at.second()));
                Out::with(error, now, after.as_ref()).write(CapturedError::caught(failure, now));
                cx.record(self.at.second(), News::Value);
                failed = true;
            }
        }
        state.wakes.after(now + 1, cx);
        match self.hearing(readers, news, failed) {
            [] => Flow::Idle,
            heard => Flow::Ran(heard),
        }
    }

    /// One entry of the host in the walk of the graph around.
    fn enter<'p>(
        &self,
        mut frame: FrameMut<'_>,
        readers: &'p [u32],
        cx: &mut Cx<'_>,
        kept: Option<&Kept>,
    ) -> Flow<'p> {
        let (host, node) = frame.again().split(self.at);
        let flow = self.run(host, node, cx, readers, kept);
        let State { live, held, .. } = &node.own.own;
        if !self.restart && live.is_none() && held.is_none() {
            cx.retire(frame.due());
        }
        flow
    }

    /// ERR-8, TIME-3. The readers of the value that hear such news, and those of the
    /// error where the part `failed`.
    fn hearing<'p>(&self, readers: &'p [u32], news: News, failed: bool) -> &'p [u32] {
        if self.grouped {
            // The list of the error has two numbers before its readers, and is left out
            // where it has none. Parts have no keys.
            let errors = readers.len() - self.errors;
            let values = if self.errors == 0 { errors } else { errors - 2 };
            return match (news, failed) {
                (News::None | News::Keys, false) => &[],
                (News::None | News::Keys, true) => &readers[errors..],
                (News::Value, false) => &readers[..values],
                (News::Value, true) => readers,
            };
        }
        let first = if failed { 0 } else { self.errors };
        let end = match news {
            News::None => self.errors,
            News::Keys => self.errors + self.splitters,
            News::Value => readers.len(),
        };
        &readers[first..end]
    }
}

/// ERR-8. Whether the failure leaves the `capture`: one of a hook, or a panic.
fn escapes(failure: &Failure) -> bool {
    failure.phase != Phase::Run || failure.code == Failure::PANIC
}

impl<V: BranchResult> Called for Host<V> {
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
            Job::Run(frame, cx) => return self.enter(frame, readers, cx, None),
            Job::Keep(frame, cx, kept) => return self.enter(frame, readers, cx, Some(kept)),
            Job::Stop(frame, cx) => {
                let (host, node) = frame.split(self.at);
                if let Err(failure) = self.stop(host, &mut node.own.own, cx) {
                    return Flow::Fail(failure);
                }
            }
            Job::Mesh(frame, way) => {
                let state = &mut frame.split(self.at).1.own.own;
                let part = state.live.as_mut().expect("a live selection");
                way.down(&self.plan, part.frame.write());
            }
            Job::Find(frame, hint, found) => {
                *found = frame.split(self.at).1.own.own.wakes.find(hint)
            }
            Job::Beyond(frame, output, into) => {
                let (host, node) = frame.split(self.at);
                let State { live, held, .. } = &mut node.own.own;
                let at = self.at.link();
                if let Some(part) = live.as_mut().filter(|part| !part.replacing) {
                    if let Some(result) = &self.result {
                        let up = whole::around(host);
                        let mut from =
                            Reach::new(&self.plan, part.frame.write().inside(&up), &self.plain);
                        V::seek(result, &mut from, at, output, into);
                    }
                } else if let Some(held) = held
                    .as_ref()
                    .and_then(|held| held.downcast_ref::<V::Held>())
                {
                    V::give(held, at, output, into);
                }
            }
            Job::Describe(desc) => *desc = Some(self.desc),
        }
        Flow::Idle
    }
}

#[cfg(test)]
mod tests;
