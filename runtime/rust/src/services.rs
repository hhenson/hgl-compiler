//! Hand-wired services (SVC-4, SVC-5, SVC-23). Post is a connection:
//! feed readers share one wire and subscribe readers follow ordinary weak
//! dictionary designations. Only the other direction needs a book.
//!
//! The books of a root lie in the state of the run, and its nodes reach them
//! during a walk. Member stops during that walk send leaves through the same
//! path as key changes.
//! Stops at graph shutdown have no further cycle and no book (CRUN-6).

use std::any::Any;
use std::marker::PhantomData;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::numbers::ByNumber;
use crate::sched::InstanceId;
use crate::stored::registered;
use crate::wants::Wantable;
use crate::{
    Cx, Dict, Fault, In, NodeDesc, NodeId, Out, Piece, Place, Set, Stored, Time, Wakes, Wire,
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
#[derive(Clone, Copy)]
pub struct Subscription<'s, T> {
    assigned: Wire<Dict<i64, T>>,
    book: usize,
    scope: PhantomData<&'s ()>,
}

impl<T: Stored + Copy + Default> Subscription<'_, T> {
    /// Bring the service into a member, watching only the keys it reads.
    pub fn in_member(self, child: &mut Wiring) -> Self {
        Self {
            assigned: child.outer_dict(self.assigned),
            ..self
        }
    }

    /// Send a key and follow its entry, including one that arrives later
    /// (SVC-37, TIME-10). The resolver owns the watch and weak designation.
    pub fn call(self, graph: &mut Wiring, key: Wire<i64>) -> Wire<T> {
        let result = graph.select(self.assigned, key);
        graph.node::<Client>(Index(self.book), (key,));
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
    pub fn subscription<T: Stored + Copy + Default, R>(
        &mut self,
        assigned: Wire<Dict<i64, T>>,
        clients: impl for<'s> FnOnce(&mut Wiring, Subscription<'s, T>) -> R,
    ) -> (R, Wire<Set<i64>>) {
        let book = self.reserve_book();
        self.service(book, None, assigned, clients)
    }

    /// SVC-23, CSVC-5. The adaptor's output depends on its keys. Give it
    /// the previous cycle's changes before posting to any client.
    pub fn feedback_subscription<T: Stored + Copy + Default, R>(
        &mut self,
        adaptor: impl FnOnce(&mut Wiring, Wire<Set<i64>>) -> Wire<Dict<i64, T>>,
        clients: impl for<'s> FnOnce(&mut Wiring, Subscription<'s, T>) -> R,
    ) -> R {
        let book = self.reserve_book();
        let entry = self.node::<Keys>(Stage::Entry(book), ());
        let assigned = adaptor(self, entry);
        self.service(book, Some(entry), assigned, clients).0
    }

    pub(crate) fn reserve_book(&mut self) -> usize {
        assert!(self.outer.is_none(), "a service is wired at the root");
        let book = self.services.len();
        self.services.push(None);
        book
    }

    fn service<T: Stored + Copy + Default, R>(
        &mut self,
        book: usize,
        entry: Option<Wire<Set<i64>>>,
        assigned: Wire<Dict<i64, T>>,
        clients: impl for<'s> FnOnce(&mut Wiring, Subscription<'s, T>) -> R,
    ) -> (R, Wire<Set<i64>>) {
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
        let keys = self.gather(stage);
        self.services[book] = Some(Service {
            gather: keys.node(),
            entry: entry.map(Wire::node),
            book: || Box::new(Book::<i64>::default()),
        });
        (result, keys)
    }

    /// MESH-3. The same for a mesh, whose host takes the changes itself in
    /// the next cycle. All who ask it from outside are wired.
    pub(crate) fn close_book<K: Wantable>(&mut self, book: usize, host: NodeId) {
        let gather = self.gather(Stage::Close(book)).node();
        self.services[book] = Some(Service {
            gather,
            entry: Some(host),
            book: || Box::new(Book::<K>::default()),
        });
    }

    /// The node that gathers a book, after every node so far.
    fn gather(&mut self, stage: Stage) -> Wire<Set<i64>> {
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
        let keys = self.node::<Keys>(stage, ());
        self.graph.nodes[keys.node().index as usize].rank = rank;
        keys
    }
}

/// The books of a run, which an instance also reaches as it is dropped, without its
/// scheduler. The lock is held only while a book is read or changed.
#[derive(Default)]
pub(crate) struct RunBooks(Mutex<Books>);

impl RunBooks {
    /// A panic in the code of a key does not close the books: the run fails, and its nodes
    /// still stop (CRUN-6).
    pub(crate) fn lock(&self) -> MutexGuard<'_, Books> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Each instance that has services has its own books, and nodes at any depth reach those of
/// the one that is walked.
#[derive(Default)]
pub(crate) struct Books {
    roots: ByNumber<InstanceId, Root>,
    /// Which instance is walked. Between two walks it is none.
    walked: Option<InstanceId>,
}

/// The books of one instance, by the numbers of its services.
pub(crate) struct Root {
    books: Vec<Box<dyn Closes>>,
    /// Whether its last walk waits (TIME-2): the next one goes on with it.
    paused: bool,
}

const HELD: &str = "an instance with services has books until it ends";

impl Books {
    /// The instance `id` has started, with these services.
    pub(crate) fn open(&mut self, id: InstanceId, services: &[Service]) {
        let root = Root {
            books: services.iter().map(|service| (service.book)()).collect(),
            paused: false,
        };
        self.roots.insert(id, root);
    }

    /// A walk of the instance `id` begins. Gives whether it goes on with one that waits.
    pub(crate) fn enter(&mut self, id: InstanceId) -> bool {
        self.walked = Some(id);
        self.roots.get(&id).expect(HELD).paused
    }

    /// That walk is over, and `paused` says whether it waits.
    pub(crate) fn leave(&mut self, paused: bool) {
        let id = self.walked.take().expect("a walk has begun");
        self.roots.get_mut(&id).expect(HELD).paused = paused;
    }

    /// The instance `id` ends or is dropped. Gives its books, to drop once the lock is free.
    #[must_use]
    pub(crate) fn close(&mut self, id: InstanceId) -> Option<Root> {
        self.roots.remove(&id)
    }

    /// How many instances have books.
    #[cfg(test)]
    pub(crate) fn roots(&self) -> usize {
        self.roots.len()
    }

    /// Whether a service of the walked instance has changes for the cycle at `now`.
    pub(crate) fn delivers(&mut self, index: usize, now: Time) -> bool {
        let due = self.book(index).and_then(|book| book.due());
        due.is_some_and(|at| at <= now)
    }

    /// The book of a service, or `None` outside a walk, so also as the run ends (CRUN-6).
    fn book(&mut self, index: usize) -> Option<&mut (dyn Closes + 'static)> {
        let root = self.roots.get_mut(&self.walked?)?;
        root.books.get_mut(index).map(|book| &mut **book)
    }

    /// The same, as one with keys `K`.
    pub(crate) fn of<K: Wantable>(&mut self, index: usize) -> Option<&mut Book<K>> {
        let book: &mut dyn Any = self.book(index)?;
        Some(book.downcast_mut().expect("a book has keys of one type"))
    }
}

/// A book, for code that does not know the type of its keys.
trait Closes: Any + Send + Sync {
    /// When its changes go to the adaptor or the mesh.
    fn due(&self) -> Option<Time>;
    /// CSVC-5. Gathers a cycle. What changed in it, if anything, goes out at `at`.
    fn close(&mut self, at: Time) -> Option<Time>;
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
}

impl Book<i64> {
    fn publish(&mut self, out: &mut Out<'_, Set<i64>>) -> Result<(), Fault> {
        if out.valid() && self.touched.is_empty() {
            return Ok(());
        }
        let now = out.now();
        let set = out.inside();
        set.begin(now);
        let keys = self.touched.iter().copied();
        let added = keys.clone().filter(|k| self.counts[k].held != 0);
        let removed = keys.filter(|k| self.counts[k].held == 0);
        set.apply(added, removed)
            .map_err(|code| Fault::new(code, Keys::DESC.at))?;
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

struct Client {
    held: Option<i64>,
}
registered! { [] Client { Self { held } } }

/// SVC-9. A client of a book leaves the key that it held, and joins the next
/// one. After the run there is no cycle to tell of it, and no book.
pub(crate) fn send<K: Wantable>(book: usize, held: &mut Option<K>, next: Option<K>, cx: &Cx<'_>) {
    if next == *held {
        return;
    }
    if let Some(mut books) = cx.state().books()
        && let Some(book) = books.of::<K>(book)
    {
        if let Some(old) = held {
            book.change(old, false);
        }
        if let Some(new) = &next {
            book.change(new, true);
        }
    }
    *held = next;
}

impl Piece for Client {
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
    type In = (i64,);
    type Out = ();

    fn init(_: &Index) -> Result<Self, Fault> {
        Ok(Self { held: None })
    }

    fn run(
        &mut self,
        index: &Index,
        (key,): (In<'_, i64>,),
        _: &mut Out<'_, ()>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        // CSVC-29. Invalidity leaves the key even without a new value.
        send(index.0, &mut self.held, key.value().copied(), cx);
        Ok(())
    }

    fn stop(
        &mut self,
        index: &Index,
        _: (In<'_, i64>,),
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

struct Keys {
    wakes: Wakes,
}
registered! { [] Keys { Self { wakes } } }

impl Piece for Keys {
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
    type Out = Set<i64>;

    fn init(_: &Stage) -> Result<Self, Fault> {
        Ok(Self {
            wakes: Wakes::new(),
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
        out: &mut Out<'_, Set<i64>>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        const OPEN: &str = "a walk reaches the books of its root";
        let mut books = cx.state().books().expect(OPEN);
        match *stage {
            Stage::Direct(i) => {
                let book = books.of::<i64>(i).expect(OPEN);
                book.gather();
                book.publish(out)
            }
            Stage::Entry(i) => books.of::<i64>(i).expect(OPEN).publish(out),
            Stage::Close(i) => {
                // CSVC-5. Keep a single net delta, including on a rewalk.
                match books.book(i).expect(OPEN).close(cx.now() + 1) {
                    Some(at) => self.wakes.at(at),
                    None => self.wakes.clear(),
                }
                Ok(())
            }
        }
    }
}
