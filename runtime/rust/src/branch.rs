//! A temporal switch or if. The host owns the output and one queue of
//! wakes. Only the selected branch has a live frame (CTRL-2, CTRL-13).

use std::sync::Arc;

use crate::failure::{Failure, Phase, Step};
use crate::flow::{Flow, Job};
use crate::graph::{self, Walked};
use crate::hints::{Hint, Hints};
use crate::memory::{Called, Link, Lower, Node, Off, Out, Slab, Stamped, Stored, Wakes};
use crate::outer::{MOST_SPLITS, Split, Tell, Up};
use crate::piece::{Cx, Fault, NodeDesc};
use crate::plan::Plan;
use crate::publications::Publications;
use crate::sched::InstanceId;
use crate::stored::registered;
use crate::views::{NEVER, News, Time};
use crate::wakes::Found;

/// One fully linked child. A default has no label.
pub(crate) struct Branch<K, V> {
    pub(crate) key: Option<K>,
    pub(crate) plan: Plan,
    pub(crate) ports: Box<[Tell]>,
    pub(crate) result: Link<V>,
}

/// The record of a switch. All instances share the plans and their links.
pub(crate) struct Host<K, V> {
    pub(crate) desc: &'static NodeDesc,
    pub(crate) at: Off<Node<V, State>>,
    pub(crate) selector: Link<K>,
    pub(crate) branches: Box<[Branch<K, V>]>,
    pub(crate) omitted_else: bool,
}

/// What one instance keeps. Each slab uses slot zero only. Its image
/// survives a switch away, but none of the values in the frame does.
pub(crate) struct State {
    slabs: Box<[Option<Slab>]>,
    /// Selector value and branch index. Two different values can choose
    /// the same default but still require a fresh start (CTRL-2).
    active: Option<(i64, usize)>,
    started_walk: u64,
    walking: bool,
    hints: Hints,
    wakes: Wakes,
    publications: Option<Box<Publications>>,
    /// Failure of a stop during rollback of a failed start (ERR-17).
    unstopped: Option<Box<Failure>>,
}

registered! {
    [] State { Self { slabs, active, started_walk, walking, hints, wakes, publications, unstopped } }
}

impl State {
    fn new() -> Self {
        Self {
            slabs: Box::default(),
            active: None,
            started_walk: 0,
            walking: false,
            hints: Hints::new(),
            wakes: Wakes::new(),
            publications: None,
            unstopped: None,
        }
    }
}

/// Branch ports are whole inputs. A split further up still follows its
/// link through this frame to the map that owns it.
fn up<'a>(host: Lower<'a>, cx: &'a Cx<'_>, started: Time, walk: u64, stops: bool) -> Up<'a> {
    let later = started == cx.now() && walk != cx.walk;
    Up {
        host,
        parent: cx.report(),
        splits: &[Split::NONE; MOST_SPLITS],
        slots: &[],
        valid: 0,
        started: if later { -started } else { started },
        stops,
        others: None,
    }
}

/// A hint belongs to the current branch. The queue is emptied on a flip.
fn find(plan: &Plan, slab: &mut Slab, at: Time, hint: Hint) -> Found {
    let mut found = Found::Nothing;
    plan.records
        .call(hint.node, Job::Find(slab.one(0).0, at, &mut found));
    found
}

impl<K: Stored + Copy + Eq + Into<i64>, V: Stored + Copy + Default> Host<K, V> {
    /// ERR-4. Preserve the inner node and prepend this selection.
    fn inside(&self, mut failure: Box<Failure>, key: i64) -> Box<Failure> {
        failure.path.steps.insert(
            0,
            Step {
                node: self.desc,
                key,
            },
        );
        failure
    }

    fn stop(&self, host: Lower<'_>, own: &mut State, cx: &Cx<'_>) -> Result<(), Box<Failure>> {
        let Some((key, index)) = own.active.take() else {
            return own.unstopped.take().map_or(Ok(()), Err);
        };
        let plan = &self.branches[index].plan;
        let slab = own.slabs[index].as_mut().expect("the branch is live");
        let up = up(host, cx, slab.read(0).started(), own.started_walk, true);
        let mut frame = slab.one(0).0.inside(&up);
        let stopped = graph::end(plan, &mut frame, cx.now(), cx.walk, u32::MAX, cx.given());
        // Scalar results were copied. No reader needs the old frame (CTRL-13).
        slab.clear(0);
        while own.hints.len() != 0 {
            own.hints.drop_first();
        }
        stopped.map_err(|failure| self.inside(Box::new(failure), key))
    }

    /// Stops before starting, even where the same default is chosen again.
    fn select(&self, host: Lower<'_>, own: &mut State, cx: &Cx<'_>) -> Result<(), Box<Failure>> {
        let value = host.input(self.selector, cx.now()).value().copied();
        if value.map(Into::into) == own.active.map(|(key, _)| key) {
            return Ok(());
        }
        self.stop(host, own, cx)?;
        let Some(value) = value else {
            return Ok(());
        };
        let index = self
            .branches
            .iter()
            .position(|b| b.key == Some(value))
            .or_else(|| self.branches.iter().position(|b| b.key.is_none()));
        let Some(index) = index else {
            if self.omitted_else {
                return Ok(());
            }
            // CTRL-6. This is a failure at the switch itself.
            let fault = Fault::new("switch.unmatched", self.desc.at);
            return Err(Box::new(Failure::new(fault, self.desc, Phase::Run)));
        };
        let key = value.into();
        let plan = &self.branches[index].plan;
        if own.slabs.is_empty() {
            own.slabs = self.branches.iter().map(|_| None).collect();
        }
        let slab = own.slabs[index].get_or_insert_with(|| Slab::new(Arc::clone(&plan.layout)));
        graph::make(plan, |inits| {
            slab.start(0, cx.now(), |start| inits.run(start))
        })
        .map_err(|failure| self.inside(failure, key))?;
        let up = up(host, cx, cx.now(), cx.walk, false);
        let mut frame = slab.one(0).0.inside(&up);
        let mut child = Cx::new(cx.now(), InstanceId(0), &mut own.hints, true).of(plan, cx.given());
        if let Err(failed) = graph::start(plan, &mut frame, &mut child) {
            own.unstopped = failed.stop.map(|failure| self.inside(failure, key));
            return Err(self.inside(Box::new(failed.first), key));
        }
        own.active = Some((key, index));
        own.started_walk = cx.walk;
        Ok(())
    }

    /// Gather only once across pauses. On a fresh start use the child's
    /// view of every valid input, including held values (CTRL-2). On a
    /// later walk at one time only new publications wake the child (TIME-3).
    fn walk(
        &self,
        host: Lower<'_>,
        own: &mut State,
        out: &mut Out<'_, V>,
        cx: &Cx<'_>,
    ) -> Result<Walked, Box<Failure>> {
        let now = cx.now();
        if !own.walking {
            own.wakes.before(now);
            self.select(host, own, cx)?;
        }
        let Some((key, index)) = own.active else {
            out.invalidate();
            own.wakes.pending = NEVER;
            return Ok(Walked::Done);
        };
        let Branch {
            plan,
            ports,
            result,
            ..
        } = &self.branches[index];
        let slab = own.slabs[index].as_mut().expect("the branch is live");
        let up = up(host, cx, slab.read(0).started(), own.started_walk, false);
        let first = up.started == now;
        if !own.walking {
            while let Some(hint) = own
                .hints
                .take_due(now, |at, hint| find(plan, slab, at, hint))
            {
                plan.levels.add(slab.one(0).0.due(), hint.node);
            }
        }
        let mut child = Cx::new(now, InstanceId(0), &mut own.hints, true).of(plan, cx.given());
        // A newly started graph is on its first walk even when the parent
        // has already completed a walk at this time.
        if !first && cx.walk != 0 {
            child.walk = cx.walk;
            let all = own.publications.get_or_insert_with(Box::default);
            if !own.walking {
                all.clear();
            }
            child.publications = Some(all);
        }
        let mut frame = slab.one(0).0.inside(&up);
        if !own.walking {
            for (port, tell) in ports.iter().enumerate() {
                let (news, _) = tell(&frame.read(), now, child.report());
                for &reader in plan.ports[port].hearing(news) {
                    plan.levels.add(frame.due(), reader);
                }
            }
        }
        let walked = graph::walk(plan, &mut frame, &mut child);
        own.walking = matches!(walked, Ok(Walked::Waits));
        if !own.walking {
            // CTRL-13. Entry and a simultaneous publication are one tick.
            let lower = frame.read();
            let input = lower.input(*result, now);
            let news = child
                .report()
                .map_or_else(|| input.news(), |r| lower.publication(*result, r));
            if first || news == News::Value {
                match input.value() {
                    Some(value) => out.write(*value),
                    None => out.invalidate(),
                }
            }
            own.wakes.pending = own
                .hints
                .first_wake(|at, hint| find(plan, slab, at, hint))
                .unwrap_or(NEVER);
        }
        walked.map_err(|failure| self.inside(failure, key))
    }
}

impl<K: Stored + Copy + Eq + Into<i64>, V: Stored + Copy + Default> Called for Host<K, V> {
    fn call<'p>(&'p self, readers: &'p [u32], job: Job<'_, '_>) -> Flow<'p> {
        match job {
            Job::Init(start) => start.make(
                self.at,
                Node {
                    out: Stamped::never(V::default()),
                    own: State::new(),
                },
            ),
            Job::Start(..) => {}
            Job::Run(frame, cx) => {
                let (host, Node { out, own }) = frame.split(self.at);
                let mut out = Out::new(out, cx.now());
                let walked = self.walk(host, own, &mut out, cx);
                if out.changed() {
                    cx.record(self.at.link(), News::Value);
                }
                match walked {
                    Ok(Walked::Waits) => return Flow::Waits,
                    Err(failure) => return Flow::Fail(failure),
                    Ok(Walked::Done) => {}
                }
                if let Some(at) = own.wakes.after(cx.now() + 1) {
                    cx.hint(at);
                }
                if out.changed() {
                    return Flow::Ran(readers);
                }
            }
            Job::Stop(frame, cx) => {
                let (host, node) = frame.split(self.at);
                if let Err(failure) = self.stop(host, &mut node.own, cx) {
                    return Flow::Fail(failure);
                }
            }
            Job::Find(frame, hint, found) => {
                *found = frame.split(self.at).1.own.wakes.find(hint);
            }
            Job::Describe(node) => *node = Some(self.desc),
        }
        Flow::Idle
    }
}

#[cfg(test)]
mod tests {
    use crate::common::branches;
    use crate::{Wiring, trial, wiring::LINKS};

    /// CTRL-2, CTRL-13. No pause can start the child a second time,
    /// lose a sample, or let the old branch finish another evaluation.
    #[test]
    fn paused_branches() {
        let (seeds, steps) = if cfg!(miri) { (1, 25) } else { (40, 500) };
        for seed in 0..seeds {
            trial::wait_one_in(Some(2), seed);
            branches::random(seed, steps);
        }
        trial::wait_one_in(None, 0);
    }

    /// All outer links are bound once in the plan, never on a start (CTRL-2).
    #[test]
    fn starts_bind_no_links() {
        use crate::{Driver, FOREVER, Next, Run};
        use std::sync::Arc;
        let mut w = Wiring::new();
        let result = branches::counter(&mut w);
        w.result(result);
        LINKS.take();
        let plan = Arc::new(w.plan());
        assert!(LINKS.take() > 0);
        let mut run = Run::start(&plan, 1, FOREVER).unwrap();
        while let Next::Cycle(now) = run.next(Driver::Simulation) {
            run.cycle(now).unwrap();
        }
        run.end().unwrap();
        assert_eq!(LINKS.take(), 0);
    }
}
