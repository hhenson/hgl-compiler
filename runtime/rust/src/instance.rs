//! One live copy of a graph: its start, its cycles and its end.

use std::sync::{Arc, Weak};

use crate::due;
use crate::failure::{Failure, Failures};
use crate::flow::Job;
use crate::graph::{self, Walked};
use crate::hints::RunHints;
use crate::memory::{Frame, In, Stored, Time};
use crate::piece::Cx;
use crate::plan::Plan;
use crate::publications::Publications;
use crate::sched::{InstanceId, RunState, Sched, Shared};
use crate::services::OwnBooks;
use crate::wakes::Found;
use crate::wiring::NodeId;

/// A live copy of a graph. A plan can have several at once, and a run too: they
/// share its [`Sched`].
///
/// End it with [`end`](Self::end), also after a cycle that failed. One that is
/// only dropped frees its memory and calls no `stop` of a node.
#[must_use = "an instance that is dropped calls no `stop`"]
pub struct Instance {
    id: InstanceId,
    scheduler: u64,
    hints: Option<Weak<RunHints>>,
    /// The books of its services, if it has some, until it ends.
    books: Option<Arc<OwnBooks>>,
    plan: Arc<Plan>,
    /// Its values, and which nodes are due.
    frame: Frame,
    /// The time of the last cycle, or of the start before the first.
    now: Time,
    /// Which walk at `now` ran last, starting at zero. A wait resumes
    /// that same walk, and a failure ends the instance in it (TIME-2).
    walk: u64,
    completed: bool,
    publications: Publications,
    /// Whether a hint for its first cycle is still pending (TIME-10).
    begins: bool,
    ended: bool,
    /// The nodes that a test woke with [`Instance::wake`], and that did not run since.
    #[cfg(test)]
    by_hand: Vec<u32>,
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
    /// What the wiring put in the store is not put there again: it is the run that
    /// begins with it ([`Given::stored`](crate::Given::stored)).
    ///
    /// Panics if `now` is no time of a run (CRUN-3), and in the middle of a cycle also if
    /// a node reads how long that takes and [`Sched::may_hold`] did not say so before.
    pub fn start(plan: &Arc<Plan>, now: Time, sched: &mut Sched) -> Result<Self, Failures> {
        assert!(
            crate::config::valid_start(now),
            "a graph starts at a time above 0"
        );
        let timed = sched.starts(plan);
        timed.map_err(|first| Failures::new(first, Ok(())))?;
        // TIME-10. An ordinary wire gives its reference on the first possible
        // cycle. Start hooks and their timers still use the requested time.
        let first_cycle = sched.first_cycle(now);
        let mut frame = Frame::empty(plan.frame_bytes());
        graph::make(plan, |inits| {
            frame.make(&plan.layout, first_cycle, |start| inits.run(start))
        })
        .map_err(|first| Failures::new(*first, Ok(())))?;
        let id = sched.number();
        let in_cycle = sched.began(now);
        let (hints, shared) = sched.shared();
        let mut cx = Cx::running(now, id, hints, in_cycle).of(plan, shared);
        if let Err(failed) = graph::start(plan, &mut frame.write(), &mut cx) {
            if let Some(hints) = hints.get() {
                hints.lock().retire(id);
            }
            return Err(failed);
        }
        // Such a node makes that cycle (TIME-10). In the one that is under way it
        // is due, and needs no hint.
        let first = plan.begins.first().filter(|_| !in_cycle);
        if let Some(first) = first {
            cx.node = *first;
            cx.update_hint(None, Some(now));
        }
        let begins = first.is_some();
        if let Some(queue) = hints.get() {
            let mut queue = queue.lock();
            // Hints that share a start deadline may all rearm separately.
            let pending = queue.len();
            queue.reserve_deadlines(pending);
        }
        let books = (!plan.services.is_empty()).then(|| Arc::new(OwnBooks::new(&plan.services)));
        Ok(Instance {
            id,
            scheduler: sched.identity(),
            hints: hints.get().map(Arc::downgrade),
            books,
            plan: Arc::clone(plan),
            frame,
            now,
            walk: 0,
            completed: false,
            publications: Publications::default(),
            begins,
            ended: false,
            #[cfg(test)]
            by_hand: Vec::new(),
        })
    }

    /// Its number in the run.
    pub fn id(&self) -> InstanceId {
        self.id
    }

    /// Makes a node due: the next walk evaluates it. The walk does not ask
    /// why, but a node with a [`Piece::activity`](crate::Piece::activity) does:
    /// this alone does not run its body. A node that the plan left out (FN-3)
    /// stays out, and none of an instance that ended runs again. Panics if it
    /// is a node of another wiring.
    pub fn wake(&mut self, node: NodeId) {
        if let Some(seq) = self.plan.seq(node) {
            #[cfg(test)]
            self.by_hand.push(seq);
            self.add_due(seq);
        }
    }

    pub(crate) fn add_due(&mut self, seq: u32) {
        if !self.ended {
            self.plan.levels.add(self.frame.write().due(), seq);
        }
    }

    /// Whether the graph has stopped (CRUN-6).
    pub(crate) fn ended(&self) -> bool {
        self.ended
    }

    /// Whether a node is due.
    pub fn is_due(&self) -> bool {
        !due::is_empty(self.frame.due())
    }

    /// Compares the hint of a node for `at` with its wake.
    pub(crate) fn find(&mut self, at: Time, seq: u32) -> Found {
        let mut found = Found::Nothing;
        if self.begins && !self.ended && at == self.now {
            return Found::Due;
        }
        if !self.ended {
            let job = Job::Find(self.frame.write(), at, &mut found);
            self.plan.records.call(seq, job);
        }
        found
    }

    /// Walks the graph at `now`: evaluates the nodes that are due, by rank,
    /// and with them each node that reads a value which ticks or is lost
    /// (TIME-2, TIME-3, END-4).
    ///
    /// After the end this does nothing (CRUN-6).
    /// An instance may be walked more than once at one `now`: a walk begins
    /// with what is due and nothing else, resets nothing and clears nothing
    /// up. Panics if `now` lies before the last walk, or is no time of a run
    /// (CRUN-3), or if it is given a different scheduler than at start.
    ///
    /// A walk may end though a node [is due](Self::is_due) still: that one
    /// waits for another graph of the run. The caller walks the instance again
    /// at the same `now`. No program can cause this yet (#3022).
    ///
    /// The first failure ends the walk. The caller then calls
    /// [`end`](Self::end). A panic in a node is caught here, once for the
    /// whole walk, and is a failure of that node.
    pub fn cycle(&mut self, now: Time, sched: &mut Sched) -> Result<(), Failure> {
        // CRUN-6. Leave the final result at the time of its last walk.
        if self.ended {
            return Ok(());
        }
        assert!(now >= self.now, "a cycle lies before the last one");
        assert_eq!(
            self.scheduler,
            sched.identity(),
            "an instance uses its own scheduler"
        );
        let (hints, shared) = sched.shared();
        sched.check_end(now);
        if now != self.now {
            self.walk = 0;
        } else if self.completed {
            self.walk = self.walk.checked_add(1).expect("walk number overflow");
        }
        self.completed = false;
        self.now = now;
        self.begins = false;
        self.enter_services(now, &shared.state);
        let mut cx = Cx::running(now, self.id, hints, true).of(&self.plan, shared);
        cx.walk = self.walk;
        if self.walk != 0 {
            cx.publications = Some(&mut self.publications);
        }
        #[cfg(test)]
        std::mem::swap(&mut cx.by_hand, &mut self.by_hand);
        let walked = graph::walk(&self.plan, &mut self.frame.write(), &mut cx);
        if let Some(books) = &self.books {
            shared.state.leave();
            books.lock().paused = matches!(walked, Ok(Walked::Waits));
        }
        // Those that the walk did not reach wait for the next one.
        #[cfg(test)]
        std::mem::swap(&mut cx.by_hand, &mut self.by_hand);
        if self.hints.is_none() {
            self.hints = hints.get().map(Arc::downgrade);
        }
        match walked {
            Ok(Walked::Done) => {
                self.completed = true;
                self.publications.clear();
                Ok(())
            }
            Ok(Walked::Waits) => Ok(()),
            Err(failure) => Err(*failure),
        }
    }

    /// SVC-23. A gather runs after its hosts even when a member left
    /// without changing the host's result. A wait resumes the same due set.
    fn enter_services(&mut self, now: Time, state: &RunState) {
        let Some(own) = self.books.clone() else {
            return;
        };
        let books = own.lock();
        if !books.paused {
            for index in 0..self.plan.services.len() {
                let service = self.plan.services[index];
                if let Some(entry) = service.entry
                    && books.delivers(index, now)
                {
                    self.wake(entry);
                }
                self.wake(service.gather);
            }
        }
        drop(books);
        state.enter(own);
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
    ///   pending hints are removed.
    /// - Every node that started is stopped, the last first, also the one that
    ///   failed (CRUN-6). They read the time of the last cycle. A `stop` that
    ///   fails or panics does not keep the others from stopping.
    /// - The values stay as they are until the instance is dropped.
    ///
    /// `shared` is what its own [`Sched`] shares ([`Sched::given`]): a `stop` may log, read
    /// the clock and use the store (CAP-6), and its failure is noted there (ERR-17.6). It
    /// gets no queue and no other instance.
    ///
    /// The first failure of a `stop` is returned: it fails the run, also where
    /// the failure before it was captured. A second call does nothing. Panics if `shared`
    /// is that of another scheduler than at start, and has then ended nothing.
    pub fn end(&mut self, shared: &Shared) -> Result<(), Failure> {
        if self.ended {
            return Ok(());
        }
        assert_eq!(
            self.scheduler, shared.identity,
            "an instance uses its own scheduler"
        );
        self.ended = true;
        self.retire_hints();
        // CRUN-6. No cycle comes any more in which a key could reach an adaptor.
        self.books = None;
        let frame = &mut self.frame.write();
        graph::end(&self.plan, frame, self.now, self.walk, u32::MAX, shared)
    }

    fn retire_hints(&self) {
        if let Some(hints) = self.hints.as_ref().and_then(Weak::upgrade) {
            hints.lock().retire(self.id);
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        if !self.ended {
            self.retire_hints();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::common::START;
    use crate::common::refs::{keyed, row};
    use crate::{FOREVER, Instance, Sched, Wiring};

    /// CRUN-6. An instance that is only dropped leaves no books behind, as one that ends.
    /// It may go while a book of another one is in use, as from the code of a key there.
    #[test]
    fn an_instance_goes_with_its_books_alone() {
        let mut wiring = Wiring::new();
        let assigned = keyed(&mut wiring, &[]);
        let key = row(&mut wiring, "7");
        let ((), keys) = wiring.subscription(assigned, |w, service| {
            service.call(w, key);
        });
        wiring.result(keys);
        let plan = Arc::new(wiring.plan());
        let mut sched = Sched::new(START, FOREVER);
        let mut start = || Instance::start(&plan, START, &mut sched).expect("it starts");
        let (walked, dropped, mut ended) = (start(), start(), start());
        let books = |part: &Instance| Arc::clone(part.books.as_ref().expect("it has some"));
        let left = [&dropped, &ended].map(|part| Arc::downgrade(&books(part)));
        let state = &sched.given().state;
        state.enter(books(&walked));
        let used = state.in_books(|_| drop(dropped));
        state.leave();
        assert!(used.is_some() && state.in_books(|_| ()).is_none());
        ended.end(sched.given()).expect("it stops");
        assert!(left.iter().all(|books| books.upgrade().is_none()));
    }
}
