//! Hand-wired services (SVC-4, SVC-5, SVC-23). Post is a connection:
//! feed readers share one wire and subscribe readers follow ordinary weak
//! dictionary designations. Only the other direction needs a book.
//!
//! A root owns its books, and its nodes reach them through the state of the run
//! during a walk. Member stops during that walk send leaves through the same
//! path as key changes.
//! Stops at graph shutdown have no further cycle and no book (CRUN-6).

use std::any::Any;
use std::marker::PhantomData;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::numbers::ByNumber;
use crate::stored::registered;
use crate::wants::Wantable;
use crate::{
    Cx, Dict, Fault, In, Key, NodeDesc, NodeId, Out, Piece, Place, Set, Stored, Time, Wakes, Wire,
    Wiring,
};

#[cfg(test)]
mod tests;

/// The adaptor's one assigned connection (SVC-4). No copy or queue per reader.
pub struct Feed<T>(Wire<T>);

impl<T: Stored> Feed<T> {
    /// Post an adaptor's output for all clients of this instance.
    pub fn post(output: Wire<T>) -> Self {
        Self(output)
    }

    /// A client in the same graph.
    pub fn read(&self) -> Wire<T> {
        self.0
    }

    /// Bring the feed into a child. A late member samples it (CTRL-2).
    pub fn in_member(&self, child: &mut Wiring) -> Self {
        Self(child.outer(self.0))
    }
}

/// The assigned dictionary and book number at assembly only. The lifetime
/// keeps calls inside the wiring of the service, before its gather.
pub struct Subscription<'s, K, T> {
    assigned: Wire<Dict<K, T>>,
    book: usize,
    scope: PhantomData<&'s ()>,
}

// By hand: `derive` would ask that `K` and `T` have them, and a text key is not `Copy`.
impl<K, T> Clone for Subscription<'_, K, T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<K, T> Copy for Subscription<'_, K, T> {}

impl<K: Key, T: Stored + Copy + Default> Subscription<'_, K, T> {
    /// Bring the service into a member, watching only the keys it reads.
    pub fn in_member(self, child: &mut Wiring) -> Self {
        Self {
            assigned: child.outer_dict(self.assigned),
            ..self
        }
    }

    /// Send a key and follow its entry, including one that arrives later
    /// (SVC-37, TIME-10). The resolver owns the watch and weak designation.
    pub fn call(self, graph: &mut Wiring, key: Wire<K>) -> Wire<T> {
        let result = graph.select(self.assigned, key);
        graph.node::<Client<K>>(Index(self.book), (key,));
        result
    }
}

/// Root nodes of a service. A feedback has a separate input at the front.
#[derive(Clone, Copy)]
pub(crate) struct Service {
    pub(crate) gather: NodeId,
    pub(crate) entry: Option<NodeId>,
    /// Makes an empty book, with keys of the service's type.
    book: fn() -> Box<dyn Closes>,
}

impl Wiring {
    /// SVC-23. Wire all clients of one independent dictionary, then gather
    /// their keys for the adaptor to read in this cycle. The first result
    /// is whatever the client wiring returns.
    pub fn subscription<K: Key, T: Stored + Copy + Default, R>(
        &mut self,
        assigned: Wire<Dict<K, T>>,
        clients: impl for<'s> FnOnce(&mut Wiring, Subscription<'s, K, T>) -> R,
    ) -> (R, Wire<Set<K>>) {
        let book = self.reserve_book();
        self.service(book, None, assigned, clients)
    }

    /// SVC-23, CSVC-5. The adaptor's output depends on its keys. Give it
    /// the previous cycle's changes before posting to any client.
    pub fn feedback_subscription<K: Key, T: Stored + Copy + Default, R>(
        &mut self,
        adaptor: impl FnOnce(&mut Wiring, Wire<Set<K>>) -> Wire<Dict<K, T>>,
        clients: impl for<'s> FnOnce(&mut Wiring, Subscription<'s, K, T>) -> R,
    ) -> R {
        let book = self.reserve_book();
        let entry = self.node::<Keys<K>>(Stage::Entry(book), ());
        let assigned = adaptor(self, entry);
        self.service(book, Some(entry), assigned, clients).0
    }

    pub(crate) fn reserve_book(&mut self) -> usize {
        assert!(self.outer.is_none(), "a service is wired at the root");
        let book = self.services.len();
        self.services.push(None);
        book
    }

    fn service<K: Key, T: Stored + Copy + Default, R>(
        &mut self,
        book: usize,
        entry: Option<Wire<Set<K>>>,
        assigned: Wire<Dict<K, T>>,
        clients: impl for<'s> FnOnce(&mut Wiring, Subscription<'s, K, T>) -> R,
    ) -> (R, Wire<Set<K>>) {
        let result = clients(
            self,
            Subscription {
                assigned,
                book,
                scope: PhantomData,
            },
        );
        let stage = if entry.is_some() {
            Stage::Close(book)
        } else {
            Stage::Direct(book)
        };
        let keys = self.gather::<K>(stage);
        self.services[book] = Some(Service {
            gather: keys.node(),
            entry: entry.map(Wire::node),
            book: || Box::new(Book::<K>::default()),
        });
        (result, keys)
    }

    /// MESH-3. The same for a mesh, whose host takes the changes itself in
    /// the next cycle. All who ask it from outside are wired.
    pub(crate) fn close_book<K: Wantable>(&mut self, book: usize, host: NodeId) {
        let gather = self.gather::<K>(Stage::Close(book)).node();
        self.services[book] = Some(Service {
            gather,
            entry: Some(host),
            book: || Box::new(Book::<K>::default()),
        });
    }

    /// The node that gathers a book, after every node so far.
    fn gather<K: Wantable>(&mut self, stage: Stage) -> Wire<Set<K>> {
        // These are ordering dependencies only. In particular, a host
        // with a silent result need not publish to wake the gather.
        let rank = self
            .graph
            .nodes
            .iter()
            .map(|node| node.rank)
            .max()
            .unwrap_or(0)
            + 1;
        let keys = self.node::<Keys<K>>(stage, ());
        self.graph.nodes[keys.node().index as usize].rank = rank;
        keys
    }
}

/// What a use of a journal reports where no mesh walks a member.
pub(crate) const LENT: &str = "a mesh lends its journal to the walk of a member";

/// The books of one instance. It owns them, and the run has them too while it is walked. So
/// the code of a key, which a book calls, may drop any other instance. The lock is there as
/// an instance may go to another thread: nobody ever waits for it.
pub(crate) struct OwnBooks(Mutex<Books>);

impl OwnBooks {
    /// Empty books, one for each of these services.
    pub(crate) fn new(services: &[Service]) -> Self {
        Self(Mutex::new(Books {
            books: services.iter().map(|service| (service.book)()).collect(),
            paused: false,
        }))
    }

    /// A panic in the code of a key does not close the books: the run fails, and its nodes
    /// still stop (CRUN-6).
    pub(crate) fn lock(&self) -> MutexGuard<'_, Books> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What lies in them, by the numbers of the services.
pub(crate) struct Books {
    books: Vec<Box<dyn Closes>>,
    /// Whether the last walk waits (TIME-2): the next one goes on with it.
    pub(crate) paused: bool,
}

impl Books {
    /// Whether a service has changes for the cycle at `now`.
    pub(crate) fn delivers(&self, index: usize, now: Time) -> bool {
        self.books[index].due().is_some_and(|at| at <= now)
    }

    /// The book of a service, which has keys `K`.
    pub(crate) fn of<K: Wantable>(&mut self, index: usize) -> &mut Book<K> {
        let book: &mut dyn Any = &mut *self.books[index];
        book.downcast_mut().expect("a book has keys of one type")
    }

    /// MESH-5. A mesh lends its journal to all graphs in a member while it walks
    /// that one. It lies after the books of the services, whose numbers stay. So
    /// a run without a mesh has no place for it.
    pub(crate) fn lend(&mut self, journal: Box<dyn Closes>) {
        #[cfg(test)]
        crate::trial::count(|counts| counts.mesh += 1);
        self.books.push(journal);
    }

    /// The journal that was lent. Panics if there is none of that type.
    pub(crate) fn lent<J: Closes>(&mut self) -> &mut J {
        let last: &mut dyn Any = &mut **self.books.last_mut().expect(LENT);
        last.downcast_mut().expect(LENT)
    }

    /// Ends [`lend`](Self::lend).
    pub(crate) fn give_back<J: Closes>(&mut self) -> Box<J> {
        let last: Box<dyn Any> = self.books.pop().expect(LENT);
        last.downcast().expect(LENT)
    }
}

/// A book, for code that does not know the type of its keys. One that is
/// [lent](Books::lend) has no changes to send out.
pub(crate) trait Closes: Any + Send + Sync {
    /// When its changes go to the adaptor or the mesh.
    fn due(&self) -> Option<Time> {
        None
    }
    /// CSVC-5. Gathers a cycle. What changed in it, if anything, goes out at `at`.
    fn close(&mut self, _at: Time) -> Option<Time> {
        None
    }
}

impl<K: Wantable> Closes for Book<K> {
    fn due(&self) -> Option<Time> {
        self.due
    }

    fn close(&mut self, at: Time) -> Option<Time> {
        self.gather();
        self.due = (!self.touched.is_empty()).then_some(at);
        self.due
    }
}

// SVC-9, CSVC-6. Keep the previous membership until gather. Only the touched keys
// need visiting, even after a cycle which touched every key.
#[derive(Default)]
struct Count {
    held: usize,
    before: Option<bool>,
}

#[derive(Default)]
pub(crate) struct Book<K> {
    counts: ByNumber<K, Count>,
    touched: Vec<K>,
    due: Option<Time>,
}

impl<K: Wantable> Book<K> {
    /// A client joins or leaves a key (SVC-9).
    pub(crate) fn change(&mut self, key: &K, join: bool) {
        let count = self.counts.entry(key.clone()).or_default();
        if count.before.is_none() {
            count.before = Some(count.held != 0);
            self.touched.push(key.clone());
        }
        if join {
            count.held += 1;
        } else {
            count.held = count.held.checked_sub(1).expect("a client leaves once");
        }
    }

    // A handoff between clients cannot remove and add the same key.
    // Keep only crossings of zero for the set writer or the feedback.
    fn gather(&mut self) {
        self.touched.retain(|key| {
            let count = self.counts.get_mut(key).expect("touched key");
            if count.before != Some(count.held != 0) {
                return true;
            }
            count.before = None;
            if count.held == 0 {
                self.counts.remove(key);
            }
            false
        });
    }

    /// MESH-3, SVC-23. Tells of each key that got its first client or lost its
    /// last one, once the cycle for that has come.
    pub(crate) fn deliver(&mut self, now: Time, mut each: impl FnMut(K, bool)) {
        if self.due.is_none_or(|at| at > now) {
            return;
        }
        self.due = None;
        for key in self.touched.drain(..) {
            let count = self.counts.get_mut(&key).expect("a changed key");
            count.before = None;
            let held = count.held != 0;
            if !held {
                self.counts.remove(&key);
            }
            each(key, held);
        }
    }

    /// CSVC-6. Writes the net changes to the set that the adaptor reads.
    fn publish(&mut self, out: &mut Out<'_, Set<K>>) -> Result<(), Fault> {
        if out.valid() && self.touched.is_empty() {
            return Ok(());
        }
        let now = out.now();
        let set = out.inside();
        set.begin(now);
        let keys = self.touched.iter();
        let added = keys.clone().filter(|k| self.counts[*k].held != 0);
        let removed = keys.filter(|k| self.counts[*k].held == 0);
        set.apply(added.cloned(), removed.cloned())
            .map_err(|code| Fault::new(code, Keys::<K>::DESC.at))?;
        if set.finish() {
            out.publish();
        }
        for key in self.touched.drain(..) {
            let count = self.counts.get_mut(&key).expect("published key");
            count.before = None;
            if count.held == 0 {
                self.counts.remove(&key);
            }
        }
        self.due = None;
        Ok(())
    }
}

struct Index(usize);
registered! { [] Index { Self(index) } }

struct Client<K> {
    held: Option<K>,
}
registered! { [K: Key] Client<K> { Self { held } } }

/// SVC-9. A client of a book leaves the key that it held, and joins the next
/// one. After the run there is no cycle to tell of it, and no book.
pub(crate) fn send<K: Wantable>(book: usize, held: &mut Option<K>, next: Option<K>, cx: &Cx<'_>) {
    if next == *held {
        return;
    }
    cx.state().in_books(|books| {
        let book = books.of::<K>(book);
        if let Some(old) = &*held {
            book.change(old, false);
        }
        if let Some(new) = &next {
            book.change(new, true);
        }
    });
    *held = next;
}

impl<K: Key> Piece for Client<K> {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "subscribe",
        at: Place {
            file: file!(),
            line: line!(),
        },
    };
    const SINK: bool = true;
    const STOPS: bool = true;
    type Consts = Index;
    type In = (K,);
    type Out = ();

    fn init(_: &Index) -> Result<Self, Fault> {
        Ok(Self { held: None })
    }

    fn run(
        &mut self,
        index: &Index,
        (key,): (In<'_, K>,),
        _: &mut Out<'_, ()>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        // CSVC-29. Invalidity leaves the key even without a new value.
        send(index.0, &mut self.held, key.value().cloned(), cx);
        Ok(())
    }

    fn stop(
        &mut self,
        index: &Index,
        _: (In<'_, K>,),
        _: In<'_, ()>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        send(index.0, &mut self.held, None, cx);
        Ok(())
    }
}

enum Stage {
    Direct(usize),
    Entry(usize),
    Close(usize),
}
registered! { [] Stage { Self::Direct(index), Self::Entry(index), Self::Close(index) } }

struct Keys<K> {
    wakes: Wakes,
    of: PhantomData<fn(K) -> K>,
}
registered! { [K: Wantable] Keys<K> { Self { wakes, of } } }

impl<K: Wantable> Piece for Keys<K> {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "keys",
        at: Place {
            file: file!(),
            line: line!(),
        },
    };
    const STARTS: bool = true;
    const SINK: bool = true;
    type Consts = Stage;
    type In = ();
    type Out = Set<K>;

    fn init(_: &Stage) -> Result<Self, Fault> {
        Ok(Self {
            wakes: Wakes::new(),
            of: PhantomData,
        })
    }

    fn wakes(&mut self) -> Option<&mut Wakes> {
        Some(&mut self.wakes)
    }

    fn start(&mut self, stage: &Stage, cx: &mut Cx<'_>) -> Result<(), Fault> {
        // CSVC-24. Even a service without clients has a valid empty set.
        if !matches!(stage, Stage::Close(_)) {
            self.wakes.at(cx.now());
        }
        Ok(())
    }

    fn run(
        &mut self,
        stage: &Stage,
        (): (),
        out: &mut Out<'_, Set<K>>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let gathered = cx.state().in_books(|books| match *stage {
            Stage::Direct(i) => {
                let book = books.of::<K>(i);
                book.gather();
                book.publish(out)
            }
            Stage::Entry(i) => books.of::<K>(i).publish(out),
            Stage::Close(i) => {
                // CSVC-5. Keep a single net delta, including on a rewalk.
                match books.books[i].close(cx.now() + 1) {
                    Some(at) => self.wakes.at(at),
                    None => self.wakes.clear(),
                }
                Ok(())
            }
        });
        gathered.expect("a walk has the books of its instance")
    }
}
