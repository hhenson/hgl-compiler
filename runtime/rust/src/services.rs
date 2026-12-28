//! Hand-wired services (SVC-4, SVC-5, SVC-23). Post is a connection:
//! feed readers share one wire and subscribe readers follow ordinary weak
//! dictionary designations. Only the other direction needs a book.
//!
//! A root lends its books to the scheduler during a walk. Member stops
//! during that walk send leaves through the same path as key changes.
//! Stops at graph shutdown have no further cycle and no book (CRUN-6).

use std::marker::PhantomData;

use crate::numbers::ByNumber;
use crate::stored::registered;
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

    fn reserve_book(&mut self) -> usize {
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
        let stage = if entry.is_some() {
            Stage::Close(book)
        } else {
            Stage::Direct(book)
        };
        let keys = self.node::<Keys>(stage, ());
        self.graph.nodes[keys.node().index as usize].rank = rank;
        self.services[book] = Some(Service {
            gather: keys.node(),
            entry: entry.map(Wire::node),
        });
        (result, keys)
    }
}

#[derive(Default)]
pub(crate) struct Books {
    books: Vec<Book>,
    pub(crate) paused: bool,
}

impl Books {
    pub(crate) fn new(count: usize) -> Self {
        Self {
            books: (0..count).map(|_| Book::default()).collect(),
            paused: false,
        }
    }

    pub(crate) fn delivers(&self, index: usize, now: Time) -> bool {
        self.books[index].due.is_some_and(|at| at <= now)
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
struct Book {
    counts: ByNumber<i64, Count>,
    touched: Vec<i64>,
    due: Option<Time>,
}

impl Book {
    fn change(&mut self, key: i64, join: bool) {
        let count = self.counts.entry(key).or_default();
        if count.before.is_none() {
            count.before = Some(count.held != 0);
            self.touched.push(key);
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

impl Client {
    fn send(&mut self, index: &Index, next: Option<i64>, cx: &Cx<'_>) {
        if next == self.held {
            return;
        }
        let mut services = cx.given().services.borrow_mut();
        if let Some(book) = services.books.get_mut(index.0) {
            if let Some(old) = self.held {
                book.change(old, false);
            }
            if let Some(new) = next {
                book.change(new, true);
            }
        }
        self.held = next;
    }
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
        self.send(index, key.value().copied(), cx);
        Ok(())
    }

    fn stop(
        &mut self,
        index: &Index,
        _: (In<'_, i64>,),
        _: In<'_, ()>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        self.send(index, None, cx);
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
        let mut services = cx.given().services.borrow_mut();
        match *stage {
            Stage::Direct(i) => {
                let book = &mut services.books[i];
                book.gather();
                book.publish(out)
            }
            Stage::Entry(i) => services.books[i].publish(out),
            Stage::Close(i) => {
                let book = &mut services.books[i];
                book.gather();
                // CSVC-5. Keep a single net delta, including on a rewalk.
                if book.touched.is_empty() {
                    book.due = None;
                    self.wakes.clear();
                } else {
                    let at = cx.now() + 1;
                    book.due = Some(at);
                    self.wakes.at(at);
                }
                Ok(())
            }
        }
    }
}
