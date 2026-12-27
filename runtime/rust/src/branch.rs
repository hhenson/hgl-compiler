//! A temporal switch or if. The host owns the output and one queue of
//! wakes. Only the selected branch has a live frame (CTRL-2, CTRL-13).

use crate::failure::{Failure, Phase, Step};
use crate::flow::{Flow, Job};
use crate::graph::{self, Walked};
use crate::hints::{Hint, Hints};
use crate::memory::{
    Called, Frame, FrameMut, Link, Lower, Node, Off, Out, Slab, Stamped, Stored, Wakes,
};
use crate::numbers::ByNumber;
use crate::outer::{MOST_SPLITS, Parent, Source, Tell, Up};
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
    pub(crate) ports: Box<[(Source, Tell)]>,
    pub(crate) result: Link<V>,
    pub(crate) nested: Box<[Nested]>,
}

/// Each placed host supplies a way to keep its storage between visits.
/// The plan shares the factory. Each instance gets its own saved buffers.
pub(crate) type Nested = Box<dyn Fn() -> Exchange + Send + Sync>;
type Exchange = Box<dyn FnMut(FrameMut<'_>) + Send + Sync>;

/// Bind the typed offset once, whether the nested host is a map or a switch.
pub(crate) fn nested<T: Stored, S: Send + Sync + 'static>(
    at: Off<T>,
    make: impl Fn() -> S + Send + Sync + 'static,
    exchange: fn(&mut T, &mut S),
) -> Nested {
    Box::new(move || {
        let mut saved = make();
        Box::new(move |frame| exchange(frame.split(at).1, &mut saved))
    })
}

/// Leave the selector and wakes in the frame (CTRL-2).
pub(crate) fn nested_switch<V: Stored>(at: Off<Node<V, State>>) -> Nested {
    nested(at, Storage::new, |node, saved| {
        std::mem::swap(&mut node.own.storage, saved)
    })
}

/// The record of a switch. All instances share the plans and their links.
pub(crate) struct Host<K, V> {
    pub(crate) desc: &'static NodeDesc,
    pub(crate) at: Off<Node<V, State>>,
    pub(crate) selector: Link<K>,
    pub(crate) branches: Box<[Branch<K, V>]>,
    pub(crate) omitted_else: bool,
    /// Size of the largest alternative, shared by all instances.
    pub(crate) frame_bytes: u64,
}

/// Reusable host buffers for one branch or one map member. Exchange
/// them only with a fresh frame or one whose stops have finished.
pub(crate) struct Saved(Box<[Exchange]>);

impl Saved {
    pub(crate) fn new(hosts: &[Nested]) -> Self {
        Self(hosts.iter().map(|make| make()).collect())
    }

    pub(crate) fn exchange(&mut self, slab: &mut Slab, slot: u32) {
        if self.0.is_empty() {
            return;
        }
        self.swap(slab.one(slot).0);
    }

    fn swap(&mut self, mut frame: FrameMut<'_>) {
        for swap in &mut self.0 {
            swap(frame.again());
        }
    }
}

/// Capacity that survives an enclosing switch away and back.
struct Storage {
    frame: Option<Frame>,
    unseen: Vec<Option<Source>>,
    /// Nested host buffers have typed offsets specific to their plan.
    /// A scalar arm without a nested host needs no entry.
    saved: ByNumber<usize, Saved>,
    hints: Hints,
    publications: Option<Box<Publications>>,
}

registered! {
    [] Storage { Self { frame, unseen, saved, hints, publications } }
}

impl Storage {
    fn new() -> Self {
        Self {
            frame: None,
            unseen: Vec::new(),
            saved: ByNumber::default(),
            hints: Hints::new(),
            publications: None,
        }
    }
}

/// What one live switch keeps.
pub(crate) struct State {
    storage: Storage,
    /// Selector value and branch index. Two different values can choose
    /// the same default but still require a fresh start (CTRL-2).
    active: Option<(i64, usize)>,
    started_walk: u64,
    walking: bool,
    wakes: Wakes,
    /// Failure of a stop during rollback of a failed start (ERR-17).
    unstopped: Option<Box<Failure>>,
}

registered! {
    [] State { Self { storage, active, started_walk, walking, wakes, unstopped } }
}

impl State {
    fn new() -> Self {
        Self {
            storage: Storage::new(),
            active: None,
            started_walk: 0,
            walking: false,
            wakes: Wakes::new(),
            unstopped: None,
        }
    }
}

/// A fresh graph is on walk zero even if its parent has already walked
/// at this time. Its stops must see the same walk as its runs (END-4).
fn child_walk(up: &Up<'_>, cx: &Cx<'_>) -> u64 {
    if up.started == cx.now() { 0 } else { cx.walk }
}

/// Branch ports are whole inputs. A split further up still follows its
/// link through this frame to the map that owns it.
fn up<'a>(
    host: Lower<'a>,
    cx: &'a Cx<'_>,
    started: Time,
    walk: u64,
    stops: bool,
    unseen: &'a [Option<Source>],
) -> Up<'a> {
    let later = started == cx.now() && walk != cx.walk;
    Up {
        host,
        parent: Some(Parent {
            report: cx.report(),
            unseen,
        }),
        splits: &[None; MOST_SPLITS],
        slots: &[],
        valid: 0,
        started: if later { -started } else { started },
        stops,
        mesh: None,
        step: (cx.node, 0),
        others: None,
    }
}

/// A hint belongs to the current branch. The queue is emptied on a flip.
fn find(plan: &Plan, region: &mut Frame, at: Time, hint: Hint) -> Found {
    let mut found = Found::Nothing;
    plan.records
        .call(hint.node, Job::Find(region.write(), at, &mut found));
    found
}

impl<K: Stored + Copy + Eq + Into<i64>, V: Stored + Copy + Default> Host<K, V> {
    /// ERR-4. Preserve the inner node and prepend this selection.
    fn inside(&self, mut failure: Box<Failure>, key: i64) -> Box<Failure> {
        failure.path.steps.insert(
            0,
            Step {
                node: self.desc,
                key: key.to_string().into(),
            },
        );
        failure
    }

    fn stop(&self, host: Lower<'_>, own: &mut State, cx: &Cx<'_>) -> Result<(), Box<Failure>> {
        let Some((key, index)) = own.active.take() else {
            return own.unstopped.take().map_or(Ok(()), Err);
        };
        let branch = &self.branches[index];
        let region = own.storage.frame.as_mut().expect("the branch is live");
        let up = up(
            host,
            cx,
            region.read().started(),
            own.started_walk,
            true,
            &own.storage.unseen,
        );
        let mut frame = region.write().inside(&up);
        let stopped = graph::end(
            &branch.plan,
            &mut frame,
            cx.now(),
            child_walk(&up, cx),
            u32::MAX,
            cx.given(),
        );
        // A failed stop ends the run (ERR-8). Only save buffers for reuse
        // after every stop completed successfully.
        if stopped.is_ok()
            && let Some(saved) = own.storage.saved.get_mut(&index)
        {
            saved.swap(region.write());
        }
        // Scalar results were copied. No reader needs the old frame (CTRL-13).
        region.clear();
        while own.storage.hints.len() != 0 {
            own.storage.hints.drop_first();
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
        let branch = &self.branches[index];
        let plan = &branch.plan;
        // CTRL-2, CTRL-13. Stops and the scalar copy release every reader
        // before this start. One region fits every arm, with no saved image.
        let region = own
            .storage
            .frame
            .get_or_insert_with(|| Frame::empty(self.frame_bytes));
        own.storage.unseen.resize(branch.ports.len(), None);
        graph::make(plan, |inits| {
            region.make(&plan.layout, cx.now(), |start| inits.run(start))
        })
        .map_err(|failure| self.inside(failure, key))?;
        if !branch.nested.is_empty() {
            own.storage
                .saved
                .entry(index)
                .or_insert_with(|| Saved::new(&branch.nested))
                .swap(region.write());
        }
        let up = up(host, cx, cx.now(), cx.walk, false, &[]);
        let mut frame = region.write().inside(&up);
        own.storage
            .hints
            .reserve_for_flip(plan.nodes(), plan.starts.len(), 1);
        let mut child =
            Cx::new(cx.now(), InstanceId(0), &mut own.storage.hints, true).of(plan, cx.given());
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
        let Storage {
            frame,
            unseen,
            hints,
            publications,
            ..
        } = &mut own.storage;
        let region = frame.as_mut().expect("the branch is live");
        let mut up = up(
            host,
            cx,
            region.read().started(),
            own.started_walk,
            false,
            &[],
        );
        let first = up.started == now;
        if !own.walking {
            while let Some(hint) = hints.take_due(now, |at, hint| find(plan, region, at, hint)) {
                plan.levels.add(region.write().due(), hint.node);
            }
        }
        let mut child = Cx::new(now, InstanceId(0), hints, true).of(plan, cx.given());
        child.walk = child_walk(&up, cx);
        if child.walk != 0 {
            let all = publications.get_or_insert_with(Box::default);
            if !own.walking {
                all.clear();
            }
            child.publications = Some(all);
        }
        if !own.walking {
            let mut frame = region.write().inside(&up);
            for (port, (source, tell)) in ports.iter().enumerate() {
                let (news, valid) = tell(&frame.read(), now, child.report());
                if first {
                    unseen[port] = (!valid).then_some(*source);
                } else if valid || news == News::Value {
                    // A passive input may have returned without waking us.
                    // A reported loss proves it held a value (END-5, TIME-3).
                    unseen[port] = None;
                }
                for &reader in plan.ports[port].hearing(news) {
                    plan.levels.add(frame.due(), reader);
                }
            }
        }
        up.parent = Some(Parent {
            report: cx.report(),
            unseen,
        });
        let mut frame = region.write().inside(&up);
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
            own.wakes.pending = hints
                .first_wake(|at, hint| find(plan, region, at, hint))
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
                own.wakes.after(cx.now() + 1, cx);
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
            Job::Mesh(frame, path) => {
                let own = &mut frame.split(self.at).1.own;
                let (_, index) = own.active.expect("a live selection");
                let region = own.storage.frame.as_mut().expect("live branch");
                crate::mesh::wake(&self.branches[index].plan, region.write(), &path[1..]);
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

    /// END-10, TIME-7. Neither the cycle nor a later walk leaves marks
    /// for a new map, even when it starts at the same time with the same key.
    #[test]
    fn stopped_map_forgets_both_walks() {
        use crate::table::Table;
        use crate::table::slots::{Seen, Slots};
        use crate::views::{NEVER, News};

        let mut keys = Table::<i64>::default();
        keys.begin(10);
        let slot = keys.reserve(7);
        keys.join(slot);
        let old = keys.id(slot);
        keys.finish();
        keys.begin(10);
        keys.note(slot, News::Value, true);
        let mut seen = Seen::default();
        assert_eq!(seen.gather(&keys, 10).1, [slot]);

        keys.reset();
        assert!(seen.replaced(&keys));
        let stamp = keys.keys_changed_at();
        assert_eq!((keys.slots(), stamp, keys.find(&7)), (0, NEVER, None));
        assert!(keys.changes(10).next().is_none());
        assert!(seen.gather(&keys, 10).1.is_empty());
        keys.begin(10);
        assert_eq!(keys.reserve(7), slot);
        keys.join(slot);
        assert!(keys.resolve(old).is_none());
        assert!(keys.entered(slot));
        assert!(!keys.valid(slot));
        assert_eq!(keys.look(slot).news, News::None);
    }

    /// CTRL-2, END-10. The inner selection and its enclosing subscription
    /// both end on the flip. Only the new key can wake the new resolver.
    #[test]
    fn subscriptions_follow_the_new_member() {
        use crate::common::keyed::Counted;
        use crate::common::members::{Act::Set, INNER, OUTER, Row, dict, drive};
        use crate::{In, Join};

        let mut w = Wiring::new();
        let side = w.replay(vec![(0, true), (1, false), (3, true), (6, false)]);
        let who = dict(&mut w, vec![(0, vec![Set(1, 1)]), (2, vec![Set(1, 2)])]);
        let book = dict(
            &mut w,
            vec![
                (0, vec![Set(1, 7), Set(2, 8)]),
                (4, vec![Set(1, 9)]),
                (5, vec![Set(2, 10)]),
            ],
        );
        let result = w.if_then(branches::IF, side, |a| {
            let who = a.outer(who);
            let book = a.outer(book);
            let totals = a.map(OUTER, Join::Inner, (who,), |m, (number,)| {
                let book = m.outer_dict(book);
                let row = m.node::<Row>((), (number,));
                let counts = m.map(INNER, Join::Inner, (row,), |n, (key,)| {
                    let book = n.outer_dict(book);
                    let price = n.select(book, key);
                    n.node::<Counted>((), (price,))
                });
                m.node::<branches::Total>((), (counts,))
            });
            a.node::<branches::Total>((), (totals,))
        });
        w.result(result);
        let mut observed = Vec::new();
        drive(
            w,
            |_| {
                trial::counts();
            },
            |_, result: In<'_, i64>| {
                observed.push((
                    trial::wanted(),
                    trial::counts().resolved,
                    result.value().copied(),
                ));
            },
        )
        .unwrap();
        assert_eq!(
            observed,
            [
                (2, 1, Some(1)),
                (0, 0, None),
                (0, 0, None),
                (2, 1, Some(1)),
                (2, 0, Some(1)),
                (2, 1, Some(2)),
                (0, 0, None),
            ]
        );
        assert_eq!(trial::wanted(), 0);
    }

    /// CTRL-2, CTRL-13. No pause can start the child a second time,
    /// lose a sample, or let the old branch finish another evaluation.
    #[test]
    fn paused_branches() {
        let (seeds, steps) = if cfg!(miri) { (1, 25) } else { (40, 500) };
        for seed in 0..seeds {
            let _waits = trial::wait_one_in(Some(2), seed);
            branches::random(seed, steps);
        }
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
