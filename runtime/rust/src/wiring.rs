//! The wiring of a graph: which nodes there are, and what each one reads.
//!
//! Generated code calls [`Wiring::written`] or [`Wiring::lifted`], sources first,
//! and [`Wiring::plan`] at the end. Until then nothing is placed: what the
//! graph uses, its order and its layout are known only when it is complete.
//!
//! The nodes of one type lie together, in an array of their own (`KindOf`).
//! What the plan needs without knowing types lies beside them, as numbers. So
//! no node costs an allocation.
//!
//! A `map` has a graph of its own, which is wired by a [`Wiring`] inside this
//! one (`map`). References and what they may name are wired in `refs`.

use std::any::{Any, TypeId};
use std::cell::Cell;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::marker::PhantomData;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::slice;

use crate::branch::{BranchResult, BranchWires};
use crate::collections::{Collection, EntriesRecord, Held, ListRecord, NullRecord, RecordOf};
use crate::composite::{AtomicRecord, Described, EntryParts, InPlace};
use crate::config::{Settings, StackStart};
use crate::memory::{Called, Layout, LayoutId, Link, Node, Off, Records, Room, Stored};
use crate::piece::{Inputs, Piece};
use crate::plan::{self, Followed, Plan, Record};
use crate::replay::Of;
use crate::store::Store;
use crate::stored::registered;
use crate::table::endpoint::{Dict, Key};

mod branch;
mod capture;
mod connection;
mod folds;
mod lifted;
mod map;
mod members;
mod mesh;
mod parts;
mod reduce;
mod refs;
#[cfg(test)]
mod role_tests;
mod signals;

pub use branch::{Cases, Selector};
pub use capture::Captured;
pub use connection::{Bring, Connection};
use map::Outer;
pub use map::Splits;
pub use mesh::{Asks, Implementations};
pub use parts::PartWires;
pub use reduce::{ReduceStep, Reduction};
use refs::{Candidate, References};
pub use signals::{Reads, Signal};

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

    /// The wire of `node`, which the caller knows to give a `T`.
    pub(crate) fn of_node(node: NodeId) -> Self {
        let of = PhantomData;
        Wire { node, of }
    }
}

/// A node of one [`Wiring`], by its number in the order of the wiring.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct NodeId {
    /// The number of the wiring's layout, which no other wiring has.
    pub(crate) wiring: LayoutId,
    pub(crate) index: u32,
}

impl NodeId {
    /// Its index, for the wiring of that number. Panics if it is of another.
    fn of(self, wiring: LayoutId) -> u32 {
        assert!(
            self.wiring == wiring,
            "a wire of one wiring used in another"
        );
        self.index
    }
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
/// and how the input hears of it.
#[derive(Clone, Copy)]
pub(crate) struct Edge(u32);

impl Edge {
    /// The input is passive by declaration.
    pub(crate) const PASSIVE: u32 = 1 << 31;
    /// It hears also of keys that come or go without a value: a `map` splits
    /// the dictionary (MAP-10), or a reference names an entry of it.
    pub(crate) const KEYS: u32 = 1 << 30;
    /// It reads what a reference names, and not the value of that.
    pub(crate) const NAMES: u32 = 1 << 29;
    /// It hears of single keys of a dictionary around the graph, from the host.
    /// Such an input is passive too.
    pub(crate) const BY_KEY: u32 = 1 << 28;
    const MARKS: u32 = Self::PASSIVE | Self::KEYS | Self::NAMES | Self::BY_KEY;

    /// The connection to `node`, with some of the marks above.
    pub(crate) fn new(node: u32, marks: u32) -> Self {
        // A frame of 4 GiB has no room for more: a node takes 16 bytes.
        assert!(node < Self::BY_KEY, "a graph has fewer than 2^28 nodes");
        Edge(node | marks)
    }

    pub(crate) fn node(self) -> u32 {
        self.0 & !Self::MARKS
    }

    /// The marks alone.
    pub(crate) fn marks(self) -> u32 {
        self.0 & Self::MARKS
    }

    pub(crate) fn keys(self) -> bool {
        self.0 & Self::KEYS != 0
    }

    pub(crate) fn names(self) -> bool {
        self.0 & Self::NAMES != 0
    }

    pub(crate) fn by_key(self) -> bool {
        self.0 & Self::BY_KEY != 0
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
    /// One above its highest input, 0 for a source. A reference follower
    /// shares its producer's rank (TIME-2, TIME-10).
    pub(crate) rank: u32,
    /// Where its inputs begin in [`Graph::edges`]. They end where those of the
    /// next node begin.
    edges: u32,
    /// Which leaf of a composite output it is, from 1 (TYPE-5). It then has the
    /// `kind` and `of_kind` of the node that gives the output, its one input.
    pub(crate) part: Option<NonZeroU32>,
}

/// The nodes and connections, without their types.
#[derive(Default)]
pub(crate) struct Graph {
    pub(crate) nodes: Vec<Wired>,
    /// Captures which can stop hearing their inputs permanently.
    terminal: Vec<u32>,
    /// ERR-8.5, FN-16. The nodes whose readers observe what a reference leads to: a
    /// selection, what follows a `ref` result, a branch, and a port or a capture that
    /// gives one on. Any other node gives an ordinary connection. Rising.
    by_reference: Vec<u32>,
    edges: Vec<Edge>,
    refs: References,
    /// The nodes that are parts of outputs. They have readers and nothing else.
    pub(crate) parts: Vec<u32>,
}

impl Graph {
    /// ERR-8, FN-3. Reserve a retirement bitmap only when a permanent
    /// capture survives pruning.
    pub(crate) fn retired_words(&self, used: &[bool], count: usize) -> u32 {
        if self.terminal.iter().any(|&node| used[node as usize]) {
            (count as u32).div_ceil(64)
        } else {
            0
        }
    }

    /// Notes that the readers of `node` observe what a reference leads to.
    fn mark_reference(&mut self, node: u32) {
        if let Err(at) = self.by_reference.binary_search(&node) {
            self.by_reference.insert(at, node);
        }
    }

    /// Whether the readers of `node` observe what a reference leads to.
    fn is_reference(&self, node: u32) -> bool {
        self.by_reference.binary_search(&node).is_ok()
    }

    /// The node whose output holds what `node` gives: another one where that is a
    /// part (TYPE-5).
    pub(crate) fn giver(&self, node: u32) -> u32 {
        match self.nodes[node as usize].part {
            Some(_) => self.inputs(node)[0].node(),
            None => node,
        }
    }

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
    /// The tail to discard if wiring the inputs panics.
    first: Option<u32>,
    /// The bits of `Piece::PASSIVE` from this input on.
    passive: u64,
    /// Those of `Piece::SWITCHED`. Such an input hears of what it reads also while it is
    /// passive: the node itself finds that this does not wake it.
    switched: u64,
    rank: u32,
    /// What a reference that the node gives may name.
    candidates: Vec<Option<Candidate>>,
    /// Whether the node runs in the first cycle, whatever ticks.
    begins: bool,
}

impl Edges<'_> {
    pub(crate) fn add<T>(&mut self, wire: Wire<T>) {
        self.add_marked(wire.node.of(self.wiring), 0);
    }

    /// The same for an input that hears also of keys without a value (MAP-10).
    pub(crate) fn add_with_keys<T>(&mut self, wire: Wire<T>) {
        self.add_marked(wire.node.of(self.wiring), Edge::KEYS);
    }

    /// Adds the connection of the input at hand.
    fn add_marked(&mut self, node: u32, marks: u32) {
        let passive = self.passive & !self.switched & 1 != 0;
        let passive = if passive { Edge::PASSIVE } else { 0 };
        self.add_edge(Edge::new(node, marks | passive));
    }

    fn add_edge(&mut self, edge: Edge) {
        let rank = self.graph.nodes[edge.node() as usize].rank + 1;
        self.rank = self.rank.max(rank);
        self.graph.edges.push(edge);
    }

    pub(crate) fn next_input(&mut self) {
        self.passive >>= 1;
        self.switched >>= 1;
    }
}

impl Drop for Edges<'_> {
    fn drop(&mut self) {
        if let Some(first) = self.first {
            self.graph.edges.truncate(first as usize);
        }
    }
}

/// The nodes of each type.
#[derive(Default)]
pub(crate) struct Kinds {
    all: Vec<Box<dyn Kind>>,
    by_type: HashMap<TypeId, u32, BuildHasherDefault<TypeHasher>>,
    /// In a branch or its map members. Filled as their records are made.
    nested: Option<branch::NestedHosts>,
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
    /// The nodes of kind `K`, and its number.
    fn of<K: Kind + Default>(&mut self) -> (u32, &mut K) {
        let Kinds { all, by_type, .. } = self;
        let kind = *by_type.entry(TypeId::of::<K>()).or_insert_with(|| {
            all.push(Box::new(K::default()));
            u32::try_from(all.len() - 1).expect("a program has fewer than 2^32 types")
        });
        let nodes: &mut dyn Any = &mut *all[kind as usize];
        (
            kind,
            nodes.downcast_mut().expect("the kind is of this type"),
        )
    }

    /// Only reference producers with a live resolver need its stamp (END-6).
    pub(crate) fn connect_resolvers(&mut self, graph: &Graph, used: &[bool]) {
        for (&source, &resolver) in &graph.refs.follows {
            if used[resolver as usize] {
                let node = &graph.nodes[source as usize];
                self.all[node.kind as usize].followed(node.of_kind, resolver);
            }
        }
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

    /// Finds a placed node's output or resolution links. A type mismatch panics.
    fn links<L: Copy + 'static>(&self, node: &Wired) -> L {
        #[cfg(test)]
        LINKS.update(|links| links + 1);
        let mut found: Option<L> = None;
        let kind = &self.all[node.kind as usize];
        if let Some(part) = node.part {
            kind.parts(node.of_kind, part.get() - 1, &mut |_, link| {
                found = link.downcast_ref::<L>().copied();
            });
        } else {
            kind.link(node.of_kind, &mut found);
        }
        found.expect("a wire has the type of its node's output")
    }

    /// Finds where the result of the graph lies. All its nodes were placed.
    pub(crate) fn result(&self, graph: &Graph, result: &RunResult) -> AnyLink {
        let edges = result.nodes.iter().map(|&node| Edge::new(node, 0));
        let edges: Vec<_> = edges.collect();
        (result.link)(&mut Sources {
            kinds: self,
            graph,
            node: 0,
            edges: edges.iter(),
        })
    }

    /// Makes the record of a node. All that it reads was placed.
    pub(crate) fn record(&self, graph: &Graph, node: u32, readers: Heard<'_>, to: &mut Records) {
        let Wired { kind, of_kind, .. } = graph.nodes[node as usize];
        let edges = graph.inputs(node).iter();
        let mut from = Sources {
            kinds: self,
            graph,
            node,
            edges,
        };
        self.all[kind as usize].record(of_kind, &mut from, readers, to);
    }
}

#[cfg(test)]
thread_local! {
    /// Links bound by this test, including the results of child graphs.
    pub(crate) static LINKS: Cell<usize> = const { Cell::new(0) };
}

/// The nodes that hear of an output, by `seq`. Those that hear of the same lie
/// together.
#[derive(Clone, Copy)]
pub(crate) struct Heard<'a> {
    pub(crate) all: &'a [u32],
    /// Whether `all` has a list for each part of the output in place of the readers
    /// alone: see `part_readers`. The counts below are of readers, and no places in it.
    pub(crate) grouped: bool,
    /// How many, the first ones, hear also of keys that come or go without a
    /// value.
    pub(crate) splitters: usize,
    /// How many, the first ones, hear of the value.
    pub(crate) values: usize,
    /// Where those begin that hear of what a reference names. They are the last
    /// ones, and the first of them may hear of the value too.
    pub(crate) names: usize,
    /// How many hear of what a reference names and not of the value.
    pub(crate) only_names: usize,
}

/// Finds the places of one node's inputs, one after the other.
pub struct Sources<'w> {
    kinds: &'w Kinds,
    graph: &'w Graph,
    /// The node itself. Nothing asks for it where these are of a graph's result.
    node: u32,
    edges: slice::Iter<'w, Edge>,
}

impl Sources<'_> {
    pub(crate) fn next<T: Stored>(&mut self) -> Link<T> {
        let node = self.next_edge().node();
        self.link(node)
    }

    fn next_edge(&mut self) -> Edge {
        *self.edges.next().expect("a node has all its inputs")
    }

    fn link<T: Stored>(&self, node: u32) -> Link<T> {
        self.kinds.links(&self.graph.nodes[node as usize])
    }
}

/// Which hooks a node has.
#[derive(Clone, Copy)]
pub(crate) struct Hooks {
    pub(crate) starts: bool,
    /// Also where it has no `stop`, and may tell of wakes that were dropped.
    pub(crate) stops: bool,
}

/// What a host inherits from the used nodes of its child graphs.
#[derive(Default)]
struct Uses {
    sink: bool,
    stops: bool,
    clocked: bool,
}

/// Maps and switches have a single output and no start hook. Their
/// records differ, but placement and output linking are the same.
struct HostPlace<V, S> {
    stops: bool,
    at: Option<Off<Node<V, S>>>,
}

impl<V: Stored, S: Stored> HostPlace<V, S> {
    fn new(stops: bool) -> Self {
        Self { stops, at: None }
    }

    fn reserve<R: Called>(
        &mut self,
        readers: usize,
        layout: &mut Layout,
        room: &mut Room,
    ) -> Hooks {
        self.at = Some(layout.place());
        room.add::<R>(readers);
        Hooks {
            starts: false,
            stops: self.stops,
        }
    }

    fn link(&self, into: &mut dyn Any) {
        if let Some(into) = into.downcast_mut::<Option<Link<V>>>() {
            *into = self.at.map(Off::link);
        }
    }

    fn at(&self) -> Off<Node<V, S>> {
        self.at.expect("every node was placed")
    }
}

/// Each host kind supplies its own record and the place in which
/// the enclosing graph sees its result.
trait PendingHost: 'static {
    type Output: Stored;
    type State: Stored;
    type Record: Called;
    fn place(&mut self) -> &mut HostPlace<Self::Output, Self::State>;
    fn placed(&self) -> &HostPlace<Self::Output, Self::State>;
    fn record(&self, from: &mut Sources<'_>, readers: Heard<'_>, to: &mut Records);
}

struct Hosts<H>(Vec<H>);
impl<H> Default for Hosts<H> {
    fn default() -> Self {
        Self(Vec::new())
    }
}
impl<H: PendingHost> Kind for Hosts<H> {
    fn place(&mut self, node: u32, readers: usize, layout: &mut Layout, room: &mut Room) -> Hooks {
        self.0[node as usize]
            .place()
            .reserve::<H::Record>(readers, layout, room)
    }
    fn link(&self, node: u32, into: &mut dyn Any) {
        self.0[node as usize].placed().link(into);
    }
    fn parts(&self, node: u32, nth: u32, show: &mut dyn FnMut(u32, &dyn Any)) {
        if let Some(at) = self.0[node as usize].placed().at {
            H::Output::parts(at.link(), Some(nth), show);
        }
    }
    fn record(&self, node: u32, from: &mut Sources<'_>, readers: Heard<'_>, to: &mut Records) {
        self.0[node as usize].record(from, readers, to);
    }
}

/// The nodes of one type, for code that does not know the type.
trait Kind: Any {
    /// A piece reads its resolver's stamp. A port has no body to read it.
    fn followed(&mut self, _: u32, _: u32) {}

    fn place(&mut self, node: u32, readers: usize, layout: &mut Layout, room: &mut Room) -> Hooks;
    /// Sets the output link, or both resolution links for a followed producer.
    fn link(&self, node: u32, into: &mut dyn Any);
    /// Shows the parts of the output, if it has any: see [`Stored::parts`].
    fn parts(&self, _: u32, _: u32, _: &mut dyn FnMut(u32, &dyn Any)) {}
    fn record(&self, node: u32, from: &mut Sources<'_>, readers: Heard<'_>, to: &mut Records);
}

/// The nodes of type `P`.
struct KindOf<P: Piece>(Vec<Typed<P>>);

// By hand: `derive` would ask that `P` has it.
impl<P: Piece> Default for KindOf<P> {
    fn default() -> Self {
        KindOf(Vec::new())
    }
}

/// What only code that knows its type can hold of a node.
struct Typed<P: Piece> {
    /// Taken when the record is made. A `Cell`, as the kinds are shared then:
    /// a node may read one of its own type.
    consts: Cell<Option<P::Consts>>,
    /// Where the last resolved designation is held, if followed.
    resolver: Option<u32>,
    /// Its place, once it has one.
    at: Option<Off<Node<P::Out, P>>>,
}

impl<P: Piece> Kind for KindOf<P> {
    fn followed(&mut self, node: u32, resolver: u32) {
        self.0[node as usize].resolver = Some(resolver);
    }

    fn place(&mut self, node: u32, readers: usize, layout: &mut Layout, room: &mut Room) -> Hooks {
        let node = &mut self.0[node as usize];
        node.at = Some(layout.place());
        if node.resolver.is_some() {
            room.add::<Followed<P>>(readers);
        } else {
            room.add::<Record<P>>(readers);
        }
        Hooks {
            starts: P::STARTS,
            stops: P::STOPS || P::DROPS,
        }
    }

    fn link(&self, node: u32, into: &mut dyn Any) {
        if let Some(into) = into.downcast_mut::<Option<Link<P::Out>>>() {
            *into = self.0[node as usize].at.map(Off::link);
        }
    }

    fn parts(&self, node: u32, nth: u32, show: &mut dyn FnMut(u32, &dyn Any)) {
        if let Some(at) = self.0[node as usize].at {
            <P::Out as Stored>::parts(at.link(), Some(nth), show);
        }
    }

    fn record(&self, node: u32, from: &mut Sources<'_>, readers: Heard<'_>, to: &mut Records) {
        let node = &self.0[node as usize];
        let at = node.at.expect("every node was placed");
        let consts = node.consts.take().expect("a node has one record");
        let links = P::In::link(from);
        let record = Record::<P>::new(at, links, consts);
        if let Some(resolver) = node.resolver {
            let resolution = from.kinds.links(&from.graph.nodes[resolver as usize]);
            let followed = Followed { record, resolution };
            to.push(followed, readers.all);
        } else {
            to.push(record, readers.all);
        }
    }
}

/// Where the result of the run lies, as an `Any` that holds a `Link<T>`.
pub(crate) type AnyLink = Box<dyn Any + Send + Sync>;

/// The output that is the result of the run: its node, and what finds its
/// place. That of a branch can have parts, each of a node of its own (CTRL-13).
pub(crate) struct RunResult {
    pub(crate) nodes: Vec<u32>,
    pub(crate) ty: TypeId,
    /// Gives a `Link<T>`, or the links of the parts.
    link: fn(&mut Sources<'_>) -> AnyLink,
    /// The host of the graph passes on keys that come or go without a value (MAP-10).
    pub(crate) keys: bool,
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
    /// The engine's tuning figures. Child wiring has the same.
    settings: Settings,
    /// FN-3. Active graph calls, shared with child wiring.
    depth: Rc<GraphDepth>,
    /// The layout of the graph's frames. It is empty until the plan is made.
    pub(crate) layout: Layout,
    pub(crate) graph: Graph,
    pub(crate) kinds: Kinds,
    /// FN-3: the first node of each lifted call, used only while wiring.
    lifted: HashMap<lifted::Call, u32>,
    /// FN-3: a table of scalar bindings for each generated piece type.
    written: HashMap<TypeId, Box<dyn Any>>,
    /// The first part of each composite output that was taken apart (TYPE-5).
    parts: HashMap<u32, u32>,
    /// The nodes that stay though nothing reads them.
    pub(crate) sinks: Vec<u32>,
    pub(crate) result: Option<RunResult>,
    pub(crate) storage: Storage,
    /// The nodes that are called as the graph ends. A `map` whose members use one of them
    /// is too.
    stops: Vec<u32>,
    /// In the same way, those that read how long a cycle takes.
    pub(crate) clocked: Vec<u32>,
    /// The nodes that run in the first cycle, whatever ticks.
    pub(crate) begins: Vec<u32>,
    /// What it has of the wiring around, if it is that of a `map`'s members.
    pub(crate) outer: Option<Outer>,
    /// What the calls so far put in the store of the run. While the graph of a member is
    /// wired, that one has it.
    pub(crate) globals: Store,
    /// A slot is reserved while its clients are wired.
    pub(crate) services: Vec<Option<crate::services::Service>>,
    /// The first failure of its construction (TIME-9a).
    pub(crate) fault: Option<crate::Fault>,
    /// How many of the selections around it what is wired now follows (CTRL-5).
    pub(crate) follows: u32,
    /// CTRL-5. The nearest enclosing selection whose continuation already
    /// failed in another branch, in the same units as `follows`.
    skip_from: u32,
    /// How many selections the first failure follows (CTRL-5).
    pub(crate) late: u32,
    /// CTRL-5, FN-3. The selections around this branch, the innermost last.
    selections: Vec<branch::Chosen>,
}

/// FN-3. The most graph calls wired one inside another, as on hgraph
/// (`graph_depth_limit` of `hglrt/composing.h`).
const GRAPH_DEPTH_LIMIT: usize = 512;

/// FN-3. Large fixed lists can use the stack long before the count runs out.
/// Measure from the host's [`StackStart`] where it gave one, and otherwise from the
/// first active call, including any intervening branch frames.
#[derive(Default)]
struct GraphDepth {
    active: Cell<usize>,
    base: Cell<usize>,
    /// Whether `base` is the mark that the host gave.
    given: bool,
}

/// FN-3. Leaving the call block releases its slot on every exit.
struct GraphCall(Rc<GraphDepth>);

impl Drop for GraphCall {
    fn drop(&mut self) {
        self.0.active.set(self.0.active.get() - 1);
    }
}

impl Default for Wiring {
    fn default() -> Self {
        Self::new()
    }
}

impl Wiring {
    /// A graph with no node, at the default [`Settings`] but for the stack: nothing
    /// says how large that of this thread is, so calls of graphs may use 1 MiB (FN-3).
    /// A host that makes its thread with a larger one says so to [`Wiring::with`].
    pub fn new() -> Self {
        Self::with(Settings::for_any_thread())
    }

    /// A graph with no node, at these settings, as are the graphs wired inside it.
    /// Panics if the slots of a slab's blocks are no powers of two, or the first
    /// block has more than the most.
    ///
    /// The stack is counted from the first graph call. A host that may use much of it
    /// before that gives its start to [`Wiring::on_stack`].
    ///
    /// ```standalone_crate
    /// #![forbid(unsafe_code)]
    /// use hgl_engine::{Settings, Wiring};
    ///
    /// // A `map` of thousands of keys, and deep graphs.
    /// let settings = Settings {
    ///     slab_first_slots: 1024,
    ///     slab_block_slots: 1024,
    ///     host_stack_bytes: 32 * 1024 * 1024,
    /// };
    /// let host = std::thread::Builder::new().stack_size(settings.host_stack_bytes);
    /// let wired = host.spawn(move || {
    ///     let mut wiring = Wiring::with(settings);
    ///     let x = wiring.replay::<i64>(vec![(0, 1), (2, 2)]);
    ///     wiring.result(x);
    ///     let _plan = wiring.plan();
    /// });
    /// wired.unwrap().join().unwrap();
    /// ```
    pub fn with(settings: Settings) -> Self {
        Self::counting(settings, Rc::default())
    }

    /// A graph with no node, at these settings, whose calls `depth` counts: a counter
    /// of its own, or that of the graph around it.
    fn counting(settings: Settings, depth: Rc<GraphDepth>) -> Self {
        Wiring {
            settings,
            depth,
            layout: Layout::new(settings),
            graph: Graph::default(),
            kinds: Kinds::default(),
            lifted: HashMap::new(),
            written: HashMap::new(),
            parts: HashMap::new(),
            sinks: Vec::new(),
            result: None,
            storage: Storage::default(),
            stops: Vec::new(),
            clocked: Vec::new(),
            begins: Vec::new(),
            outer: None,
            globals: Store::default(),
            services: Vec::new(),
            fault: None,
            follows: 0,
            skip_from: u32::MAX,
            late: 0,
            selections: Vec::new(),
        }
    }

    /// As [`Wiring::with`], on the thread where `start` was taken. What the thread uses
    /// from that mark to the first graph call counts against the half that calls may use
    /// (FN-3, RUN-4). The frames above the mark do not.
    pub fn on_stack(settings: Settings, start: StackStart) -> Self {
        let depth = GraphDepth {
            active: Cell::new(0),
            base: Cell::new(start.address),
            given: true,
        };
        Self::counting(settings, Rc::new(depth))
    }

    /// FN-3, RUN-4. Check before taking the next graph's stack frame.
    /// Keep the returned guard until the call finishes. However few the calls,
    /// they may use half of [`Settings::host_stack_bytes`], as on hgraph. The
    /// other half is for the next graph's frame, the run and the cleanup.
    #[inline(never)]
    pub fn enter_graph(&mut self, at: crate::Place) -> Option<impl Drop + use<>> {
        // Keep the probe in its own frame so each call measures the same
        // point, whichever direction the stack grows. No pointer is dereferenced.
        let marker = 0_u8;
        let here = std::ptr::from_ref(&marker).addr();
        let active = self.depth.active.get();
        if active == 0 && !self.depth.given {
            self.depth.base.set(here);
        }
        // Miri allocates each local variable at an independent address rather than
        // on a contiguous stack, so only the call-depth bound applies there.
        let used = if cfg!(miri) {
            0
        } else {
            self.depth.base.get().abs_diff(here)
        };
        if active >= GRAPH_DEPTH_LIMIT || used >= self.settings.host_stack_bytes / 2 {
            self.fail(crate::Fault::new("graph.depth_limit", at));
            return None;
        }
        self.depth.active.set(active + 1);
        // The guard owns a share of the counter so the call can borrow wiring.
        Some(GraphCall(self.depth.clone()))
    }

    /// Adds a node with its `const` arguments and what it reads. Panics if a
    /// wire is of another `Wiring`.
    pub fn node<P: Piece>(
        &mut self,
        consts: P::Consts,
        inputs: <P::In as Inputs>::Wires,
    ) -> Wire<P::Out> {
        let wire = self.add_with_kind(
            [P::PASSIVE, P::SWITCHED],
            |edges| P::In::wire(inputs, edges),
            |kinds| {
                let (kind, KindOf(nodes)) = kinds.of::<KindOf<P>>();
                let of_kind = nodes.len() as u32;
                nodes.push(Typed {
                    consts: Cell::new(Some(consts)),
                    resolver: None,
                    at: None,
                });
                (kind, of_kind)
            },
        );
        if P::SINK {
            self.sinks.push(wire.node.index);
        }
        if P::STOPS || P::DROPS {
            self.stops.push(wire.node.index);
        }
        if P::CLOCKED {
            self.clocked.push(wire.node.index);
        }
        wire
    }

    /// Collect storage exchanges for the hosts that survive pruning (FN-3).
    fn plan_with_hosts(self) -> (Plan, Box<[crate::branch::Nested]>) {
        let hosts = self.kinds.nested.clone();
        let plan = self.plan();
        let nested = hosts
            .map(|h| h.take().into_boxed_slice())
            .unwrap_or_default();
        (plan, nested)
    }

    /// Install the inputs in record order. A sink in any child keeps the
    /// whole host, even if nothing reads its output (FN-3).
    fn host<T>(&mut self, kind: u32, index: u32, edges: Vec<Edge>, uses: Uses) -> Wire<T> {
        let wire = self.add(kind, index, [0; 2], |to| {
            edges.into_iter().for_each(|edge| to.add_edge(edge));
        });
        let node = wire.node.index;
        if uses.sink {
            self.sinks.push(node);
        }
        if uses.stops {
            self.stops.push(node);
        }
        if uses.clocked {
            self.clocked.push(node);
        }
        wire
    }

    /// Adds a node of a kind, which has it as `of_kind`. The two sets are its
    /// `PASSIVE` and its `SWITCHED`. `wire` tells what it reads.
    fn add<T>(
        &mut self,
        kind: u32,
        of_kind: u32,
        masks: [u64; 2],
        wire: impl FnOnce(&mut Edges<'_>),
    ) -> Wire<T> {
        self.add_with_kind(masks, wire, |_| (kind, of_kind))
    }

    /// Wires the inputs before registering the node in its kind.
    fn add_with_kind<T>(
        &mut self,
        [passive, switched]: [u64; 2],
        wire: impl FnOnce(&mut Edges<'_>),
        register: impl FnOnce(&mut Kinds) -> (u32, u32),
    ) -> Wire<T> {
        let first = u32::try_from(self.graph.edges.len()).expect("fewer than 2^32 connections");
        let mut edges = Edges {
            wiring: self.layout.id(),
            graph: &mut self.graph,
            first: Some(first),
            passive,
            switched,
            rank: 0,
            candidates: Vec::new(),
            begins: false,
        };
        wire(&mut edges);
        let (kind, of_kind) = register(&mut self.kinds);
        let rank = edges.rank;
        let candidates = std::mem::take(&mut edges.candidates);
        let begins = edges.begins;
        edges.first = None;
        drop(edges);
        // A number that is too high fails when the node is read or planned.
        let index = self.graph.nodes.len() as u32;
        if begins {
            self.begins.push(index);
        }
        self.graph.refs.may_name(index, candidates);
        self.graph.nodes.push(Wired {
            kind,
            of_kind,
            rank,
            edges: first,
            part: None,
        });
        self.wire(index)
    }

    /// The wire of one of its nodes, which gives a `T`.
    fn wire<T>(&self, index: u32) -> Wire<T> {
        let wiring = self.layout.id();
        Wire {
            node: NodeId { wiring, index },
            of: PhantomData,
        }
    }

    /// Makes `wire` the result of the run. Panics if there is one, or if the
    /// wire is of another `Wiring`.
    pub fn result<T: Stored>(&mut self, wire: Wire<T>) {
        let node = wire.node.of(self.layout.id());
        assert!(self.result.is_none(), "a run has one result");
        self.result = Some(RunResult {
            nodes: vec![node],
            ty: TypeId::of::<T>(),
            link: |from| Box::new(from.next::<T>()),
            keys: false,
        });
    }

    /// The same for a branch, whose result is that of one node or has parts.
    fn branch_result<W: BranchWires>(&mut self, wires: W) {
        assert!(self.result.is_none(), "a branch has one result");
        let mut nodes = Vec::new();
        wires.nodes(&mut |node, _| nodes.push(node.of(self.layout.id())));
        self.result = Some(RunResult {
            nodes,
            ty: TypeId::of::<W::Out>(),
            link: |from| Box::new(W::Out::link(from)),
            keys: W::Out::KEYS,
        });
    }

    /// CEVAL-4, CEVAL-6. Observe the result through a dependent node, at
    /// the recorder's place in the schedule. Panics if the result has another type.
    pub fn record_result<T: Stored + Clone + Default>(&mut self) {
        if let Some(input) = self.observed::<T>() {
            let recorded = self.node::<RecordResult<T, ()>>((), (input,));
            self.result(recorded);
        }
    }

    /// The same for a set or a dictionary. What is recorded is its change, and what it
    /// holds after that in the cycles that `held` asks for (TST-5).
    pub fn record_changes<T: Collection>(&mut self, held: Held) {
        if let Some(input) = self.observed::<T>() {
            let recorded = self.node::<RecordResult<T, Held>>(held, (input,));
            self.result(recorded);
        }
    }

    /// The same for a dictionary whose entries have parts, with the names `D` of these.
    pub fn record_entries<K: Key, P: EntryParts, D: Described>(&mut self, held: Held) {
        if let Some(input) = self.observed::<Dict<K, InPlace<P>>>() {
            let held = HeldParts::<D>(held, PhantomData);
            type Recorder<K, P, D> = RecordResult<Dict<K, InPlace<P>>, HeldParts<D>>;
            let recorded = self.node::<Recorder<K, P, D>>(held, (input,));
            self.result(recorded);
        }
    }

    /// The same for a list that grows, which is the dictionary of its positions.
    pub fn record_list<V: Stored + Clone>(&mut self, held: Held) {
        if let Some(input) = self.observed::<Dict<i64, V>>() {
            let held = HeldList(held);
            let recorded = self.node::<RecordResult<Dict<i64, V>, HeldList>>(held, (input,));
            self.result(recorded);
        }
    }

    /// The same for a nullable set, dictionary or list, where `R` is the record of its V.
    pub fn record_nullable<R: RecordOf>(&mut self, held: Held) {
        if let Some(input) = self.observed::<R::Of>() {
            let held = HeldOrNull::<R>(held, PhantomData);
            let recorded = self.node::<RecordResult<R::Of, HeldOrNull<R>>>(held, (input,));
            self.result(recorded);
        }
    }

    /// The same for an `atomic` composite (TYPE-9), with the names `D` of its parts.
    pub fn record_atomic<V: Stored + Clone + Default, D: Described>(&mut self) {
        if let Some(input) = self.observed::<V>() {
            let names = AtomicNames::<D>(PhantomData);
            let recorded = self.node::<RecordResult<V, AtomicNames<D>>>(names, (input,));
            self.result(recorded);
        }
    }

    /// Takes the result, for a node that records it.
    fn observed<T: Stored>(&mut self) -> Option<Wire<T>> {
        let result = self.result.take()?;
        assert!(
            result.ty == TypeId::of::<T>(),
            "the result has another type"
        );
        Some(self.wire(result.nodes[0]))
    }

    /// Sets the order of the nodes in memory. It is for a comparison: nothing
    /// that a program can see depends on it. The `map`s that are wired after
    /// this have the same for their members.
    pub fn store(&mut self, storage: Storage) {
        self.storage = storage;
    }

    /// `global_state` in a graph: the store as the wiring leaves it to the run (FN-9). It
    /// holds what earlier calls put there, those of a graph around or of a member too.
    /// Each run of the plan begins with a copy of it, before any node starts.
    pub fn global_state(&self) -> &Store {
        &self.globals
    }

    /// Ends the wiring. A node whose output reaches no sink and not the
    /// result is left out (FN-3): it has no record, no memory and no hook.
    /// Panics if its construction failed ([`failure`](Self::failure)).
    pub fn plan(mut self) -> Plan {
        if let Some(failure) = self.failure() {
            panic!("a graph that failed has no plan: {failure}");
        }
        // Release the sharing tables before allocating the plan.
        self.lifted = HashMap::new();
        self.written = HashMap::new();
        self.parts = HashMap::new();
        plan::assemble(self)
    }
}

/// What a recorder takes of a result, a `T`, in one cycle.
trait Observes<T>: Stored {
    type Record: Stored + Default;

    /// The record of the cycle at `now`, if there is one.
    fn observe(&self, input: crate::In<'_, T>, now: crate::Time) -> Option<Self::Record>;
}

// The value itself, which publishes whole.
impl<T: Stored + Clone + Default> Observes<T> for () {
    type Record = T;

    fn observe(&self, input: crate::In<'_, T>, _: crate::Time) -> Option<T> {
        input.value().cloned()
    }
}

impl<T: Collection> Observes<T> for Held {
    type Record = T::Record;

    fn observe(&self, input: crate::In<'_, T>, now: crate::Time) -> Option<T::Record> {
        T::observe(input, self.at(now))
    }
}

/// [`Held`], for a list that grows.
struct HeldList(Held);

registered! {
    [] HeldList { Self(held) }
}

impl<V: Stored + Clone> Observes<Dict<i64, V>> for HeldList {
    type Record = ListRecord<V>;

    fn observe(
        &self,
        input: crate::In<'_, Dict<i64, V>>,
        now: crate::Time,
    ) -> Option<Self::Record> {
        ListRecord::observe(input, self.0.at(now))
    }
}

/// [`Held`], for a nullable whose V has the record `R`.
struct HeldOrNull<R>(Held, PhantomData<fn(R) -> R>);

registered! {
    [R: 'static] HeldOrNull<R> { Self(held, of) }
}

impl<R: RecordOf> Observes<R::Of> for HeldOrNull<R> {
    type Record = NullRecord<R>;

    fn observe(&self, input: crate::In<'_, R::Of>, now: crate::Time) -> Option<Self::Record> {
        NullRecord::observe(input, self.0.at(now))
    }
}

/// [`Held`], for a dictionary whose entries have the names `D`.
struct HeldParts<D>(Held, PhantomData<fn(D) -> D>);

registered! {
    [D: 'static] HeldParts<D> { Self(held, of) }
}

impl<K: Key, P: EntryParts, D: Described> Observes<Dict<K, InPlace<P>>> for HeldParts<D> {
    type Record = EntriesRecord<K, P, D>;

    fn observe(
        &self,
        input: crate::In<'_, Dict<K, InPlace<P>>>,
        now: crate::Time,
    ) -> Option<Self::Record> {
        EntriesRecord::observe(input, self.0.at(now))
    }
}

/// The one value of an `atomic` composite, whose parts have the names `D`.
struct AtomicNames<D>(PhantomData<fn(D) -> D>);

registered! {
    [D: 'static] AtomicNames<D> { Self(of) }
}

impl<V: Stored + Clone + Default, D: Described> Observes<V> for AtomicNames<D> {
    type Record = AtomicRecord<V, D>;

    fn observe(&self, input: crate::In<'_, V>, _: crate::Time) -> Option<Self::Record> {
        let value = input.value().filter(|_| input.modified())?;
        Some(AtomicRecord::new(value.clone()))
    }
}

/// The result observed at recorder rank, even if a later node fails.
struct RecordResult<T, O> {
    of: PhantomData<Of<T, O>>,
}

registered! {
    [T: Stored, O: Stored] RecordResult<T, O> { Self { of } }
}

impl<T: Stored, O: Observes<T>> Piece for RecordResult<T, O> {
    const DESC: &'static crate::NodeDesc = &crate::NodeDesc {
        name: "record",
        at: crate::Place {
            file: file!(),
            line: line!(),
        },
    };
    type Consts = O;
    type In = (T,);
    type Out = O::Record;

    fn init(_: &O) -> Result<Self, crate::Fault> {
        Ok(Self { of: PhantomData })
    }

    fn run(
        &mut self,
        observes: &O,
        (input,): (crate::In<'_, T>,),
        output: &mut crate::Out<'_, O::Record>,
        cx: &mut crate::Cx<'_>,
    ) -> Result<(), crate::Fault> {
        if let Some(record) = observes.observe(input, cx.now()) {
            output.write(record);
        }
        Ok(())
    }
}

/// FN-3, RUN-4. A branch inherits the calls that are still being wired.
#[test]
fn a_child_shares_the_graph_call_bound() {
    let at = crate::Place {
        file: "m.hgl",
        line: 3,
    };
    let mut root = Wiring::new();
    let calls: Vec<_> = (0..GRAPH_DEPTH_LIMIT)
        .map(|_| root.enter_graph(at).unwrap())
        .collect();
    let mut child = root.child(None);
    assert!(child.enter_graph(at).is_none());
    root.finish_child(&mut child);
    let failure = root.failure().unwrap();
    assert_eq!(failure.code, "graph.depth_limit");
    assert_eq!(failure.phase, crate::Phase::Build);
    assert_eq!(failure.at, at);
    drop(calls);
    assert_eq!(root.depth.active.get(), 0);
}

/// FN-3, RUN-4. Graph calls may use half of the stack of the settings and no more, in a
/// child too. The place of the first call is moved, as if so many bytes lay between.
// Miri gives each local variable an independent address rather than a contiguous stack, so
// byte distance between frames is not meaningful there.
#[cfg(not(miri))]
#[test]
fn half_the_host_stack_bounds_graph_calls() {
    let at = crate::Place {
        file: "m.hgl",
        line: 3,
    };
    let host_stack_bytes = 4 * 1024 * 1024;
    // Calls from one frame measure nearly the same point.
    let (half, near) = (host_stack_bytes / 2, 16 * 1024);
    let mut root = Wiring::with(Settings {
        host_stack_bytes,
        ..Settings::default()
    });
    let _first = root.enter_graph(at).unwrap();
    let base = root.depth.base.get();
    root.depth.base.set(base + half - near);
    assert!(root.enter_graph(at).is_some());
    let mut child = root.child(None);
    assert!(child.enter_graph(at).is_some());
    assert!(child.failure().is_none());
    root.depth.base.set(base + half + near);
    assert!(child.enter_graph(at).is_none());
    root.finish_child(&mut child);
    assert_eq!(root.failure().unwrap().code, "graph.depth_limit");
    assert!(root.enter_graph(at).is_none());
}

/// FN-3, RUN-4. Where the host gives a mark, what it used from there to the first
/// graph counts, in a child too. Without one, only the calls themselves do.
// Miri gives each local variable an independent address rather than a contiguous stack, so
// byte distance between frames is not meaningful there.
#[cfg(not(miri))]
#[test]
fn the_stack_in_use_before_the_first_graph_counts() {
    #[inline(never)]
    fn failed(mut wiring: Wiring, in_child: bool) -> Option<&'static str> {
        let frame = [0_u8; 3 * 1024 * 1024];
        std::hint::black_box(&frame);
        let at = crate::Place {
            file: "m.hgl",
            line: 3,
        };
        if in_child {
            let mut child = wiring.child(None);
            drop(child.enter_graph(at));
            wiring.finish_child(&mut child);
        } else {
            drop(wiring.enter_graph(at));
        }
        // The frame stays in use until here.
        std::hint::black_box(&frame);
        wiring.failure().map(|failure| failure.code)
    }
    let settings = |host_stack_bytes| Settings {
        host_stack_bytes,
        ..Settings::default()
    };
    // The thread has at least what each of the settings says, so none can end it.
    let thread = std::thread::Builder::new().stack_size(16 * 1024 * 1024);
    let wired = thread.spawn(move || {
        let start = StackStart::here();
        let (small, large) = (settings(4 * 1024 * 1024), settings(16 * 1024 * 1024));
        let limit = Some("graph.depth_limit");
        for in_child in [false, true] {
            assert_eq!(failed(Wiring::on_stack(small, start), in_child), limit);
            assert_eq!(failed(Wiring::on_stack(large, start), in_child), None);
            assert_eq!(failed(Wiring::with(small), in_child), None);
        }
    });
    wired.unwrap().join().unwrap();
}

/// FN-3, RUN-4. Wiring that is told no stack may use 1 MiB, half of that of a thread as
/// Rust makes it. Where each call takes 256 KiB, one inside three others is wired, and
/// calls without end fail before the stack ends.
// Miri gives each local variable an independent address rather than a contiguous stack, so
// byte distance between frames is not meaningful there.
#[cfg(not(miri))]
#[test]
fn large_frames_may_use_half_of_a_default_stack() {
    fn nest(wiring: &mut Wiring, calls: usize) {
        let frame = [0_u8; 256 * 1024];
        std::hint::black_box(&frame);
        let at = crate::Place {
            file: "m.hgl",
            line: 3,
        };
        if calls > 0
            && let Some(_graph) = wiring.enter_graph(at)
        {
            nest(wiring, calls - 1);
        }
    }
    for (calls, code) in [(4, None), (usize::MAX, Some("graph.depth_limit"))] {
        let thread = std::thread::Builder::new().stack_size(2 * 1024 * 1024);
        let wired = thread.spawn(move || {
            let mut wiring = Wiring::new();
            nest(&mut wiring, calls);
            wiring.failure().map(|failure| failure.code)
        });
        assert_eq!(wired.unwrap().join().unwrap(), code, "{calls} calls");
    }
}

// TST-16. A trace records only an arrival, even when the window also loses a value.
struct Arrival<T>(PhantomData<fn(T) -> T>);
registered! { [T: Stored] Arrival<T> { Self(of) } }

macro_rules! arrivals {
    ($method:ident, $window:ident, $size:ty) => {
        impl<T: Stored + Clone + Default, const MAX: $size, const MIN: $size>
            Observes<crate::window::$window<T, MAX, MIN>> for Arrival<T>
        {
            type Record = T;

            fn observe(
                &self,
                input: crate::In<'_, crate::window::$window<T, MAX, MIN>>,
                _: crate::Time,
            ) -> Option<T> {
                input.arrival().cloned()
            }
        }

        impl Wiring {
            /// TST-16. Project a window onto the trace of its arrivals.
            pub fn $method<T: Stored + Clone + Default, const MAX: $size, const MIN: $size>(
                &mut self,
                window: Wire<crate::window::$window<T, MAX, MIN>>,
            ) -> Wire<T> {
                self.node::<RecordResult<crate::window::$window<T, MAX, MIN>, Arrival<T>>>(
                    Arrival(PhantomData),
                    (window,),
                )
            }
        }
    };
}
arrivals!(count_arrivals, CountWindow, usize);
arrivals!(time_arrivals, TimeWindow, crate::Time);
