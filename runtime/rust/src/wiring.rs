//! The wiring of a graph: which nodes there are, and what each one reads.
//!
//! Generated code calls [`Wiring::node`] once for each node, sources first,
//! and [`Wiring::plan`] at the end. Until then nothing is placed: what the
//! graph uses, its order and its layout are known only when it is complete.
//!
//! The nodes of one type lie together, in an array of their own (`KindOf`).
//! What the plan needs without knowing types lies beside them, as numbers. So
//! no node costs an allocation.

use std::any::{Any, TypeId};
use std::cell::Cell;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::marker::PhantomData;
use std::slice;

use crate::memory::{Layout, LayoutId, Link, Node, Off, Records, Room, Stored};
use crate::piece::{Inputs, Piece};
use crate::plan::{self, Plan, Record};

/// The result of a node of a [`Wiring`], to be given to other nodes.
///
/// It says nothing of where the value will lie: that may be the reader's own
/// graph or another one.
pub struct Wire<T> {
    pub(crate) node: NodeId,
    of: PhantomData<fn(T) -> T>,
}

// By hand: `derive` would ask that `T` has them.
impl<T> Clone for Wire<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Wire<T> {}

impl<T> Wire<T> {
    /// The node that gives it, to wake that node by
    /// ([`Instance::wake`](crate::Instance::wake)).
    pub fn node(self) -> NodeId {
        self.node
    }
}

/// A node of one [`Wiring`], by its number in the order of the wiring.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct NodeId {
    /// The number of the wiring's layout, which no other wiring has.
    pub(crate) wiring: LayoutId,
    pub(crate) index: u32,
}

/// In which order the nodes lie in memory. No value, time or failure depends
/// on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Storage {
    /// Each node after the last of its inputs, depth first: the nodes that one
    /// event reaches are neighbours.
    #[default]
    DepthFirst,
    /// In the order of the wiring, to compare with.
    Wired,
}

/// One connection, as the node at one end sees the other: that node's index,
/// and whether the input is passive by declaration.
#[derive(Clone, Copy)]
pub(crate) struct Edge(u32);

impl Edge {
    const PASSIVE: u32 = 1 << 31;

    pub(crate) fn new(node: u32, passive: bool) -> Self {
        assert!(node < Self::PASSIVE, "a graph has fewer than 2^31 nodes");
        Edge(if passive { node | Self::PASSIVE } else { node })
    }

    pub(crate) fn node(self) -> u32 {
        self.0 & !Self::PASSIVE
    }

    pub(crate) fn passive(self) -> bool {
        self.0 & Self::PASSIVE != 0
    }
}

/// A wired node, without its type.
pub(crate) struct Wired {
    /// Its type, as an index into [`Kinds`], and its index among those.
    kind: u32,
    of_kind: u32,
    /// One more than the highest rank it reads, and 0 for a source (TIME-2).
    pub(crate) rank: u32,
    /// Where its inputs begin in [`Graph::edges`]. They end where those of the
    /// next node begin.
    edges: u32,
}

/// The nodes and connections, without their types.
#[derive(Default)]
pub(crate) struct Graph {
    pub(crate) nodes: Vec<Wired>,
    edges: Vec<Edge>,
}

impl Graph {
    /// What a node reads, in the order of its inputs. All of it was wired
    /// before the node.
    pub(crate) fn inputs(&self, node: u32) -> &[Edge] {
        let node = node as usize;
        let begin = self.nodes[node].edges as usize;
        let end = self.nodes.get(node + 1).map(|next| next.edges as usize);
        &self.edges[begin..end.unwrap_or(self.edges.len())]
    }
}

/// Takes the inputs of one node, as [`Inputs::wire`] tells them.
///
/// It is `pub` only because [`Inputs`] names it, as is [`Sources`].
pub struct Edges<'w> {
    wiring: LayoutId,
    graph: &'w mut Graph,
    /// The bits of `Piece::PASSIVE` from this input on.
    passive: u64,
    rank: u32,
}

impl Edges<'_> {
    pub(crate) fn add<T>(&mut self, wire: Wire<T>) {
        let NodeId { wiring, index } = wire.node;
        assert!(
            wiring == self.wiring,
            "a wire of one wiring used in another"
        );
        let rank = self.graph.nodes[index as usize].rank + 1;
        self.rank = self.rank.max(rank);
        self.graph
            .edges
            .push(Edge::new(index, self.passive & 1 != 0));
    }

    pub(crate) fn next_input(&mut self) {
        self.passive >>= 1;
    }
}

/// The nodes of each type.
#[derive(Default)]
pub(crate) struct Kinds {
    all: Vec<Box<dyn Kind>>,
    by_type: HashMap<TypeId, u32, BuildHasherDefault<TypeHasher>>,
}

/// Hashes a [`TypeId`], which is a hash itself, by taking a part of it. Every
/// node looks its type up, and the standard hash takes a third of the time of
/// the wiring.
#[derive(Default)]
struct TypeHasher(u64);

impl Hasher for TypeHasher {
    fn write(&mut self, bytes: &[u8]) {
        // Not what a `TypeId` calls today, and right if it ever does.
        for byte in bytes {
            self.0 = self.0.rotate_left(8) ^ u64::from(*byte);
        }
    }

    fn write_u64(&mut self, part: u64) {
        self.0 ^= part;
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

impl Kinds {
    /// The nodes of type `P`, and which kind that is.
    fn of<P: Piece>(&mut self) -> (u32, &mut KindOf<P>) {
        let Kinds { all, by_type } = self;
        let kind = *by_type.entry(TypeId::of::<P>()).or_insert_with(|| {
            all.push(Box::new(KindOf::<P>(Vec::new())));
            u32::try_from(all.len() - 1).expect("a program has fewer than 2^32 types")
        });
        let nodes: &mut dyn Any = &mut *all[kind as usize];
        (
            kind,
            nodes.downcast_mut().expect("the kind is of this type"),
        )
    }

    /// Gives `node` its place in the frame, and counts its record.
    pub(crate) fn place(
        &mut self,
        node: &Wired,
        readers: usize,
        layout: &mut Layout,
        room: &mut Room,
    ) -> Hooks {
        self.all[node.kind as usize].place(node.of_kind, readers, layout, room)
    }

    /// Where the output of a placed node lies. Panics if it is no `T`.
    fn link<T: Stored>(&self, node: &Wired) -> Link<T> {
        let mut found: Option<Link<T>> = None;
        self.all[node.kind as usize].link(node.of_kind, &mut found);
        found.expect("a wire has the type of its node's output")
    }

    /// Makes the record of a node. All that it reads was placed.
    pub(crate) fn record(&self, graph: &Graph, node: u32, readers: &[u32], to: &mut Records) {
        let Wired { kind, of_kind, .. } = graph.nodes[node as usize];
        let edges = graph.inputs(node).iter();
        let mut from = Sources {
            kinds: self,
            graph,
            edges,
        };
        self.all[kind as usize].record(of_kind, &mut from, readers, to);
    }
}

/// Finds the places of one node's inputs, one after the other.
pub struct Sources<'w> {
    kinds: &'w Kinds,
    graph: &'w Graph,
    edges: slice::Iter<'w, Edge>,
}

impl Sources<'_> {
    pub(crate) fn next<T: Stored>(&mut self) -> Link<T> {
        let edge = self.edges.next().expect("a node has all its inputs");
        self.kinds.link(&self.graph.nodes[edge.node() as usize])
    }
}

/// Which hooks a node has.
#[derive(Clone, Copy)]
pub(crate) struct Hooks {
    pub(crate) starts: bool,
    pub(crate) stops: bool,
}

/// The nodes of one type, for code that does not know the type.
trait Kind: Any {
    fn place(&mut self, node: u32, readers: usize, layout: &mut Layout, room: &mut Room) -> Hooks;
    /// Sets `into`, if it is an `Option<Link<T>>` for the `T` that they give.
    fn link(&self, node: u32, into: &mut dyn Any);
    fn record(&self, node: u32, from: &mut Sources<'_>, readers: &[u32], to: &mut Records);
}

/// The nodes of type `P`.
struct KindOf<P: Piece>(Vec<Typed<P>>);

/// What only code that knows its type can hold of a node.
struct Typed<P: Piece> {
    /// Taken when the record is made. A `Cell`, as the kinds are shared then:
    /// a node may read one of its own type.
    consts: Cell<Option<P::Consts>>,
    /// Its place, once it has one.
    at: Option<Off<Node<P::Out, P>>>,
}

impl<P: Piece> Kind for KindOf<P> {
    fn place(&mut self, node: u32, readers: usize, layout: &mut Layout, room: &mut Room) -> Hooks {
        self.0[node as usize].at = Some(layout.place());
        room.add::<Record<P>>(readers);
        Hooks {
            starts: P::STARTS,
            stops: P::STOPS,
        }
    }

    fn link(&self, node: u32, into: &mut dyn Any) {
        if let Some(into) = into.downcast_mut::<Option<Link<P::Out>>>() {
            *into = self.0[node as usize].at.map(Off::link);
        }
    }

    fn record(&self, node: u32, from: &mut Sources<'_>, readers: &[u32], to: &mut Records) {
        let node = &self.0[node as usize];
        let at = node.at.expect("every node was placed");
        let consts = node.consts.take().expect("a node has one record");
        let links = P::In::link(from);
        to.push(Record::<P>::new(at, links, consts), readers);
    }
}

/// Where the result of the run lies, as an `Any` that holds a `Link<T>`.
pub(crate) type AnyLink = Box<dyn Any + Send + Sync>;

/// The output that is the result of the run: its node, and what finds its
/// place.
pub(crate) struct RunResult {
    pub(crate) node: u32,
    pub(crate) link: fn(&Kinds, &Wired) -> AnyLink,
}

/// A graph being wired.
///
/// ```no_run,standalone_crate
/// #![forbid(unsafe_code)]
/// use hgl_engine::{Cx, Fault, In, NodeDesc, Out, Piece, Place, Wiring, stored};
///
/// stored! {
///     /// Counts how often its input ticks.
///     struct Count { seen: i64 }
/// }
///
/// impl Piece for Count {
///     const DESC: &'static NodeDesc = &NodeDesc {
///         name: "count",
///         at: Place { file: "count.hgl", line: 1 },
///     };
///     type Consts = ();
///     type In = (f64,);
///     type Out = i64;
///
///     fn init(_: &()) -> Result<Self, Fault> {
///         Ok(Count { seen: 0 })
///     }
///
///     fn run(
///         &mut self,
///         _: &(),
///         (value,): (In<'_, f64>,),
///         out: &mut Out<'_, i64>,
///         _: &mut Cx<'_>,
///     ) -> Result<(), Fault> {
///         if value.modified() {
///             self.seen += 1;
///             out.write(self.seen);
///         }
///         Ok(())
///     }
/// }
///
/// fn wire<P: Piece<Consts = (), In = (), Out = f64>>() {
///     let mut wiring = Wiring::new();
///     let price = wiring.node::<P>((), ());
///     let seen = wiring.node::<Count>((), (price,));
///     wiring.result(seen);
///     let _plan = wiring.plan();
/// }
/// ```
pub struct Wiring {
    /// The layout of the graph's frames. It is empty until the plan is made.
    pub(crate) layout: Layout,
    pub(crate) graph: Graph,
    pub(crate) kinds: Kinds,
    /// The nodes that stay though nothing reads them.
    pub(crate) sinks: Vec<u32>,
    pub(crate) result: Option<RunResult>,
    pub(crate) storage: Storage,
}

impl Default for Wiring {
    fn default() -> Self {
        Self::new()
    }
}

impl Wiring {
    /// A graph with no node.
    pub fn new() -> Self {
        Wiring {
            layout: Layout::new(),
            graph: Graph::default(),
            kinds: Kinds::default(),
            sinks: Vec::new(),
            result: None,
            storage: Storage::default(),
        }
    }

    /// Adds a node with its `const` arguments and what it reads. Panics if a
    /// wire is of another `Wiring`.
    pub fn node<P: Piece>(
        &mut self,
        consts: P::Consts,
        inputs: <P::In as Inputs>::Wires,
    ) -> Wire<P::Out> {
        let first = u32::try_from(self.graph.edges.len()).expect("fewer than 2^32 connections");
        let mut edges = Edges {
            wiring: self.layout.id(),
            graph: &mut self.graph,
            passive: P::PASSIVE,
            rank: 0,
        };
        P::In::wire(inputs, &mut edges);
        let rank = edges.rank;
        let (kind, KindOf(nodes)) = self.kinds.of::<P>();
        let of_kind = nodes.len() as u32;
        nodes.push(Typed {
            consts: Cell::new(Some(consts)),
            at: None,
        });
        // A number that is too high fails when the node is read or planned.
        let index = self.graph.nodes.len() as u32;
        self.graph.nodes.push(Wired {
            kind,
            of_kind,
            rank,
            edges: first,
        });
        if P::SINK {
            self.sinks.push(index);
        }
        Wire {
            node: NodeId {
                wiring: self.layout.id(),
                index,
            },
            of: PhantomData,
        }
    }

    /// Makes `wire` the result of the run. Panics if there is one, or if the
    /// wire is of another `Wiring`.
    pub fn result<T: Stored>(&mut self, wire: Wire<T>) {
        let NodeId { wiring, index } = wire.node;
        assert!(
            wiring == self.layout.id(),
            "a wire of one wiring used in another"
        );
        assert!(self.result.is_none(), "a run has one result");
        self.result = Some(RunResult {
            node: index,
            link: |kinds, node| Box::new(kinds.link::<T>(node)),
        });
    }

    /// Sets the order of the nodes in memory. It is for a comparison: nothing
    /// that a program can see depends on it.
    pub fn store(&mut self, storage: Storage) {
        self.storage = storage;
    }

    /// Ends the wiring. A node whose output reaches no sink and not the
    /// result is left out (FN-3): it has no record, no memory and no hook.
    pub fn plan(self) -> Plan {
        plan::assemble(self)
    }
}
