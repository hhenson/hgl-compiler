//! Inline mesh selections are plan records, so a pause retains the due
//! bits of the enclosing branch, map and member (MESH-2, MESH-5).
//!
//! [`Wiring::mesh`] puts the joined meshes into the graph of a run, as one
//! node. Its implementations are graphs inside that one and take what they
//! read of it through ports, as the graphs of a `map` do. All other asks are
//! nodes of their own ([`Asks`]).

use std::any::TypeId;
use std::cell::Cell;
use std::marker::PhantomData;
use std::sync::Arc;

use super::{Edge, Heard, HostPlace, Hosts, PendingHost, Sources, Uses, Wire, Wiring};
use crate::flow::{Flow, Job};
use crate::keep::After;
use crate::memory::{Called, FrameMut, Link, Lower, Node, Off, Records, Stamped, Wakes};
use crate::mesh::{
    self, Access, Address, Alias, Asker, Board, Dispatch, InstanceKey, Moving, Ports, Retention,
    Template,
};
use crate::views::News;
use crate::{Cx, Key, NodeDesc, Out, Place, Plan, Stored};

/// Makes the template of an implementation from its plan, once all that it
/// reads of the graph around has a place.
type Finish<K> = Box<dyn FnOnce(Plan, Ports) -> Template<K>>;

/// The implementations of joined meshes, while their host is wired (MESH-8).
pub struct Implementations<'w, K> {
    around: &'w mut Wiring,
    wired: Vec<(Wiring, Finish<K>)>,
    edges: Vec<Edge>,
    uses: Uses,
    rank: u32,
}

impl<K: Key> Implementations<'_, K> {
    /// MESH-2, condition 4. Wires one implementation, once for all of its
    /// members, and gives its number. `build` is given the member's key. It
    /// takes what lies around with [`Wiring::outer`], a `feed` or a service
    /// with their `in_member`, and other members with [`Wiring::ask`].
    /// `circle` gives what a member shows on a circle (MESH-6).
    ///
    /// The result is a V, or what [`Wiring::mesh_alias`] gave for one. Panics
    /// if it is neither, or no node of the implementation's own graph.
    pub fn add<R: Stored, V: Stored>(
        &mut self,
        build: impl FnOnce(&mut Wiring, Wire<K>) -> Wire<R>,
        circle: fn(&K) -> V,
    ) -> usize {
        let mut child = self.around.child(Some(TypeId::of::<K>()));
        let key = child.key();
        let result = build(&mut child, key);
        self.around.finish_child(&mut child);
        child.result(result);
        assert!(
            child
                .ports()
                .iter()
                .all(|port| port.node != result.node.index),
            "the result of a member is a node of its own graph"
        );
        // TIME-2.3, MESH-8. The host comes after all that a member reads.
        self.rank = self.rank.max(self.around.child_rank(&child));
        let (edges, uses) = child.edges_around(0, |_| false);
        // CTRL-2, TIME-3. The host also follows what the members read passively:
        // a value can come and go in two walks at one time. It wakes no member.
        let edges = edges.into_iter();
        self.edges
            .extend(edges.map(|edge| Edge::new(edge.node(), edge.marks() & !Edge::PASSIVE)));
        self.uses.sink |= uses.sink;
        self.uses.clocked |= uses.clocked;
        self.wired.push((
            child,
            Box::new(move |plan, ports| Template::new(plan, ports, circle)),
        ));
        self.wired.len() - 1
    }
}

/// The joined meshes, for those who ask from outside (MESH-3): in the graph of
/// the run, in a branch, in a `capture` and in the members of a `map`. The
/// lifetime keeps the asks inside the wiring of the mesh, before its book.
pub struct Asks<'s, K> {
    board: Wire<Board<K>>,
    book: usize,
    scope: PhantomData<&'s ()>,
}

// By hand: `derive` would ask that `K` has them.
impl<K> Clone for Asks<'_, K> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<K> Copy for Asks<'_, K> {}

impl<K: Key> Asks<'_, K> {
    /// The same for a graph inside the one that this is of.
    pub fn in_member(self, child: &mut Wiring) -> Self {
        Self {
            board: child.outer_board(self.board),
            ..self
        }
    }

    /// MESH-3. Holds the member of a key, from the next cycle on, and follows
    /// its result. A member that lives already is read at once. The ask holds
    /// its key also where nobody reads the result (condition 5).
    pub fn ask<V: Stored, T: Stored + Default>(
        self,
        graph: &mut Wiring,
        instance: InstanceKey,
        key: Wire<K>,
        project: fn(&V) -> T,
    ) -> Wire<T> {
        let board = self.board.node.of(graph.layout.id());
        // In a `map` the host wakes it for its own member. Elsewhere it is a
        // reader of the board, and looks at its member alone.
        let marks = if graph.is_by_key(board) {
            Edge::PASSIVE | Edge::BY_KEY
        } else {
            0
        };
        let (kind, Hosts(all)) = graph.kinds.of::<Hosts<Outside<K, V, T>>>();
        let index = all.len() as u32;
        all.push(Outside {
            instance,
            book: self.book,
            project,
            place: HostPlace::new(true),
        });
        let wire = graph.add(kind, index, [0; 2], |edges| {
            edges.add(key);
            edges.add_edge(Edge::new(board, marks));
        });
        graph.sinks.push(wire.node.index);
        graph.stops.push(wire.node.index);
        wire
    }
}

/// An ask from outside, before the graph has its places.
struct Outside<K, V, T> {
    instance: InstanceKey,
    book: usize,
    project: fn(&V) -> T,
    place: HostPlace<T, Asker<K>>,
}

impl<K: Key, V: Stored, T: Stored + Default> PendingHost for Outside<K, V, T> {
    type Output = T;
    type State = Asker<K>;
    type Record = mesh::Ask<K, V, T>;
    fn place(&mut self) -> &mut HostPlace<Self::Output, Self::State> {
        &mut self.place
    }
    fn placed(&self) -> &HostPlace<Self::Output, Self::State> {
        &self.place
    }
    fn record(&self, from: &mut Sources<'_>, readers: Heard<'_>, to: &mut Records) {
        let key = from.next();
        // Before the link takes the connection.
        let by_key = from.next_by_key();
        to.push(
            mesh::Ask::<K, V, T> {
                at: self.place.at(),
                key,
                board: from.next(),
                by_key,
                instance: self.instance,
                book: self.book,
                project: self.project,
            },
            readers.all,
        );
    }
}

/// The host of joined meshes, before the graph has its places.
struct Joined<K> {
    select: Dispatch<K>,
    /// Taken when the record is made.
    wired: Cell<Vec<(Wiring, Finish<K>)>>,
    book: usize,
    place: HostPlace<Board<K>, Wakes>,
}

impl<K: Key> PendingHost for Joined<K> {
    type Output = Board<K>;
    type State = Wakes;
    type Record = mesh::Host<K>;
    fn place(&mut self) -> &mut HostPlace<Self::Output, Self::State> {
        &mut self.place
    }
    fn placed(&self) -> &HostPlace<Self::Output, Self::State> {
        &self.place
    }
    fn record(&self, from: &mut Sources<'_>, readers: Heard<'_>, to: &mut Records) {
        // The connections are in the order of the implementations.
        let kinds = self.wired.take().into_iter().map(|(mut child, finish)| {
            let ports = child.mesh_ports(from);
            Arc::new(finish(child.plan(), ports))
        });
        to.push(
            mesh::Host {
                at: self.place.at(),
                select: Arc::clone(&self.select),
                kinds: kinds.collect(),
                book: self.book,
            },
            readers.all,
        );
    }
}

impl Wiring {
    /// MESH-8. One host for all meshes that are joined, with all instances.
    ///
    /// `select` gives the number of the implementation that a key takes
    /// (GEN-40). `implementations` wires these, and `askers` all who ask from
    /// outside. Give the services that the members read from around this: a
    /// member is their client from its start to its stop (MESH-2). The result
    /// is whatever `askers` returns.
    ///
    /// Panics inside another graph: the host is in that of the run.
    pub fn mesh<K: Key, R>(
        &mut self,
        select: impl Fn(InstanceKey, &K) -> usize + Send + Sync + 'static,
        implementations: impl FnOnce(&mut Implementations<'_, K>),
        askers: impl for<'s> FnOnce(&mut Wiring, Asks<'s, K>) -> R,
    ) -> R {
        let book = self.reserve_book();
        let mut all = Implementations {
            around: self,
            wired: Vec::new(),
            edges: Vec::new(),
            uses: Uses {
                stops: true,
                ..Uses::default()
            },
            rank: 0,
        };
        implementations(&mut all);
        let Implementations {
            wired,
            edges,
            uses,
            rank,
            ..
        } = all;
        let (kind, Hosts(hosts)) = self.kinds.of::<Hosts<Joined<K>>>();
        let index = hosts.len() as u32;
        hosts.push(Joined {
            select: Arc::new(select),
            wired: Cell::new(wired),
            book,
            place: HostPlace::new(true),
        });
        let board: Wire<Board<K>> = self.host(kind, index, edges, uses);
        self.graph.nodes[board.node.index as usize].rank = rank;
        let scope = PhantomData;
        let result = askers(self, Asks { board, book, scope });
        self.close_book::<Address<K>>(book, board.node);
        result
    }

    /// Wire one implementation once. Its members share the plan, including
    /// its key node, but have separate frames (MESH-4).
    pub fn mesh_plan<K: Key, V: Stored>(
        build: impl FnOnce(&mut Wiring, Wire<K>) -> Wire<V>,
    ) -> Plan {
        let mut globals = crate::Store::default();
        let mut plan = Self::mesh_member(&mut globals, build);
        plan.globals = globals.into_entries();
        plan
    }

    pub(crate) fn mesh_member<K: Key, V: Stored>(
        globals: &mut crate::Store,
        build: impl FnOnce(&mut Wiring, Wire<K>) -> Wire<V>,
    ) -> Plan {
        let mut wiring = Wiring::new().child(Some(TypeId::of::<K>()));
        std::mem::swap(globals, &mut wiring.globals);
        let key = wiring.key();
        let result = build(&mut wiring, key);
        wiring.result(result);
        std::mem::swap(globals, &mut wiring.globals);
        wiring.plan()
    }

    /// MESH-5. Ask for a result of type V. The projection reads the value
    /// in the selected frame. Only its output has to live in this frame.
    pub fn ask<K: Key, V: Stored, T: Stored + Default>(
        &mut self,
        instance: InstanceKey,
        key: Wire<K>,
        project: fn(&V) -> T,
    ) -> Wire<T> {
        self.selection(
            instance,
            key,
            None,
            Arc::new(move |value, _, _| project(value)),
        )
    }

    /// MESH-5. Use as the result of a mesh plan registered for V.
    /// A chain forwards one designation, even for non-Clone values.
    pub fn mesh_alias<K: Key, V: Stored>(
        &mut self,
        instance: InstanceKey,
        key: Wire<K>,
    ) -> Wire<Alias<V>> {
        let wire = self.selection(
            instance,
            key,
            None,
            Arc::new(|_: &V, _, source| Alias(source, std::marker::PhantomData)),
        );
        self.mesh_aliases.push(wire.node.index);
        wire
    }

    /// CTRL-13. On a move, also borrow the previously designated
    /// endpoint as it was before this turn, even if it publishes
    /// again or loses its last reader during the move. Whole outputs
    /// need no clone. Dictionary entries can implement `Clone` or be
    /// [`Fields`](crate::Fields) records with cloneable leaves. A map
    /// copies the previous entries while keeping its member frames live.
    pub fn ask_moving<K: Key, V: Moving, T: Stored + Default>(
        &mut self,
        instance: InstanceKey,
        key: Wire<K>,
        project: fn(&V, Option<&V>) -> T,
    ) -> Wire<T> {
        self.selection(
            instance,
            key,
            Some(Retention::of::<V>()),
            Arc::new(move |value, previous, _| project(value, previous)),
        )
    }

    fn selection<K: Key, V: Stored, T: Stored + Default>(
        &mut self,
        instance: InstanceKey,
        key: Wire<K>,
        moving: Option<Retention>,
        project: Projection<V, T>,
    ) -> Wire<T> {
        let (kind, Hosts(all)) = self.kinds.of::<Hosts<Selection<K, V, T>>>();
        let index = all.len() as u32;
        all.push(Selection {
            instance,
            moving,
            project,
            place: HostPlace::new(true),
            key: std::marker::PhantomData,
        });
        let wire = self.add(kind, index, [0; 2], |edges| edges.add(key));
        self.stops.push(wire.node.index);
        wire
    }
}

// A stop releases the hold even when a map retains the slot's values
// until the next cycle. Each new branch entry gets its own identity.

/// The number that its first ask gave it, while it holds a member.
struct SelectionState(Option<usize>);
crate::stored::registered! { [] SelectionState { Self(place) } }

type Projection<V, T> = Arc<dyn Fn(&V, Option<&V>, u32) -> T + Send + Sync>;
struct Selection<K, V, T> {
    instance: InstanceKey,
    moving: Option<Retention>,
    project: Projection<V, T>,
    place: HostPlace<T, SelectionState>,
    key: std::marker::PhantomData<K>,
}
impl<K: Key, V: Stored, T: Stored + Default> PendingHost for Selection<K, V, T> {
    type Output = T;
    type State = SelectionState;
    type Record = Ask<K, V, T>;
    fn place(&mut self) -> &mut HostPlace<Self::Output, Self::State> {
        &mut self.place
    }
    fn placed(&self) -> &HostPlace<Self::Output, Self::State> {
        &self.place
    }
    fn record(&self, from: &mut Sources<'_>, readers: Heard<'_>, to: &mut Records) {
        to.push(
            Ask::<K, V, T> {
                at: self.place.at(),
                key: from.next(),
                instance: self.instance,
                moving: self.moving,
                project: self.project.clone(),
            },
            readers.all,
        );
    }
}

struct Ask<K, V, T> {
    at: Off<Node<T, SelectionState>>,
    key: Link<K>,
    instance: InstanceKey,
    moving: Option<Retention>,
    project: Projection<V, T>,
}

/// The mesh whose member a node is in, seen from below that node.
fn around<'c>(lower: &Lower<'c>) -> Option<&'c dyn Access> {
    let mut up = lower.up?;
    while up.mesh.is_none() {
        up = up.host.up?;
    }
    up.mesh
}

impl<K: Key, V: Stored, T: Stored + Default> Ask<K, V, T> {
    fn run<'p>(
        &self,
        frame: FrameMut<'_>,
        readers: &'p [u32],
        cx: &mut Cx<'_>,
        after: Option<&After<T>>,
    ) -> Flow<'p> {
        let (lower, Node { out, own }) = frame.split(self.at);
        let now = cx.now();
        let mut out = Out::with(out, now, after);
        if let Some(key) = lower.input(self.key, now).value() {
            let mut path = vec![(cx.node, 0)];
            let mut up = lower.up.expect("an inline ask has a member");
            while up.mesh.is_none() {
                path.push(up.step);
                up = up.host.up.expect("an inline ask has a member");
            }
            path.reverse();
            let Some(read) = up.mesh.unwrap().ask(
                cx.given(),
                self.instance,
                key,
                path,
                &mut own.0,
                self.moving,
            ) else {
                return Flow::Waits;
            };
            if !read.changed {
                return Flow::Idle;
            }
            if let Some(value) = read.value {
                out.write((self.project)(
                    value.downcast_ref().expect("mesh result type"),
                    read.previous
                        .map(|v| v.downcast_ref().expect("previous result type")),
                    read.source,
                ));
            } else {
                out.invalidate()
            }
        } else {
            own.leave(&lower, cx);
            out.invalidate();
        }
        if !out.changed() {
            return Flow::Idle;
        }
        cx.record(self.at.link(), News::Value);
        Flow::Ran(readers)
    }
}

impl SelectionState {
    /// Lets go of the member. Where the one around ends too there is no walk of a
    /// mesh, and nobody to tell: it lets go of all that it held.
    fn leave(&mut self, lower: &Lower<'_>, cx: &Cx<'_>) {
        if let Some(place) = self.0.take()
            && let Some(mesh) = around(lower)
        {
            mesh.depart(cx.given(), place);
        }
    }
}

impl<K: Key, V: Stored, T: Stored + Default> Called for Ask<K, V, T> {
    fn call<'p>(&'p self, readers: &'p [u32], job: Job<'_, '_>) -> Flow<'p> {
        const DESC: &NodeDesc = &NodeDesc {
            name: "mesh ask",
            at: Place { file: "", line: 0 },
        };
        match job {
            Job::Init(start) => start.make(
                self.at,
                Node {
                    out: Stamped::never(T::default()),
                    own: SelectionState(None),
                },
            ),
            Job::Describe(node) => *node = Some(DESC),
            Job::Stop(frame, cx) => {
                let (lower, node) = frame.split(self.at);
                node.own.leave(&lower, cx);
            }
            Job::Run(frame, cx) => return self.run(frame, readers, cx, None),
            Job::Keep(frame, cx, kept) => {
                return self.run(frame, readers, cx, kept.at(self.at.link()));
            }
            Job::Start(..) | Job::Find(..) | Job::Mesh(..) => {}
        }
        Flow::Idle
    }
}
