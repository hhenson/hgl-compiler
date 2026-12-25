//! The wiring of a `map`: a graph inside a graph.
//!
//! The graph of a member is wired by a [`Wiring`] of its own. What it reads of
//! the graph around are its *ports*. A port is a node of the inner graph for
//! those that read it: it has a wire, a rank and readers. But it has no place
//! in the frame and no record, since the value lies elsewhere. First come the
//! entries of the split dictionaries, then what [`Wiring::outer`] brought in.
//!
//! The inner plan is made with the record of the host, when the graph around
//! has given all outputs their places. So the way from a port to its value is
//! found once, however many graphs lie between.

use std::any::Any;
use std::cell::Cell;
use std::sync::Arc;

use super::{Edge, Heard, Hooks, Kind, Kinds, NodeId, Sources, Wire, Wired, Wiring};
use crate::dict::Dict;
use crate::flow::{Flow, Job};
use crate::host::{Find, Host, Join, State, Template, find_split};
use crate::memory::{Called, Layout, LayoutId, Link, Node, Off, Records, Room, Stamped, Stored};
use crate::outer::{MOST_SPLITS, Tell, tell};
use crate::piece::{NodeDesc, Place};
use crate::plan;

/// What the wiring of a member has of the one around.
pub(crate) struct Outer {
    /// The number of that wiring's layout.
    around: LayoutId,
    /// The ports. Those of the splits come first.
    pub(crate) ports: Vec<Port>,
    /// The node that holds the member's key, if a node asked for it.
    pub(crate) key: Option<Wire<i64>>,
}

/// One port.
pub(crate) struct Port {
    /// The node that stands for it in the inner wiring.
    pub(crate) node: u32,
    /// The node around that it leads to.
    around: u32,
    lead: Lead,
}

/// Finds where the port `nth` leads: asks the graph around for the place, and
/// tells it to the node that stands for the port in the inner one.
type Lead = fn(nth: usize, around: &mut Sources<'_>, inner: &mut Kinds, node: &Wired) -> Led;

/// What the host needs of a port.
struct Led {
    to: To,
    /// What is new there, as a member sees it.
    seen: Tell,
}

/// What a port leads to, as the host sees it.
enum To {
    Split(Find),
    Whole(Tell),
}

fn lead_split<V: Stored>(
    nth: usize,
    around: &mut Sources<'_>,
    inner: &mut Kinds,
    node: &Wired,
) -> Led {
    let dict = around.next::<Dict<V>>();
    // There are at most `MOST_SPLITS`.
    let entry = dict.entry(nth as u8);
    inner.lead(node, entry);
    Led {
        to: To::Split(find_split(dict)),
        seen: tell(entry),
    }
}

fn lead_whole<T: Stored>(
    _: usize,
    around: &mut Sources<'_>,
    inner: &mut Kinds,
    node: &Wired,
) -> Led {
    let whole = around.next::<T>();
    inner.lead(node, whole.inner());
    Led {
        to: To::Whole(tell(whole)),
        seen: tell(whole.inner()),
    }
}

impl Kinds {
    /// Tells the port `node` where it leads.
    fn lead<T: Stored>(&mut self, node: &Wired, to: Link<T>) {
        let ports: &mut dyn Any = &mut *self.all[node.kind as usize];
        let PortsOf(ports) = ports.downcast_mut().expect("the port is of this type");
        ports[node.of_kind as usize] = Some(to);
    }

    /// Where the key of a member lies. Panics if no node holds it.
    pub(crate) fn key(&mut self) -> Off<Node<i64, ()>> {
        self.of::<KeyKind>().1.0.expect("the key was placed")
    }
}

/// The ports that lead to a `T`, each with its link once that is known.
struct PortsOf<T>(Vec<Option<Link<T>>>);

impl<T> Default for PortsOf<T> {
    fn default() -> Self {
        PortsOf(Vec::new())
    }
}

/// Why a port has neither a place nor a record.
const NO_NODE: &str = "a port is not placed: its value lies in a graph around";

impl<T: Stored> Kind for PortsOf<T> {
    fn place(&mut self, _: u32, _: usize, _: &mut Layout, _: &mut Room) -> Hooks {
        unreachable!("{NO_NODE}")
    }

    fn link(&self, node: u32, into: &mut dyn Any) {
        if let Some(into) = into.downcast_mut::<Option<Link<T>>>() {
            *into = self.0[node as usize];
        }
    }

    fn record(&self, _: u32, _: &mut Sources<'_>, _: Heard<'_>, _: &mut Records) {
        unreachable!("{NO_NODE}")
    }
}

/// The node that holds the key of a member, once it is placed. A graph has at
/// most one.
#[derive(Default)]
pub(crate) struct KeyKind(Option<Off<Node<i64, ()>>>);

impl Kind for KeyKind {
    fn place(&mut self, _: u32, readers: usize, layout: &mut Layout, room: &mut Room) -> Hooks {
        self.0 = Some(layout.place());
        room.add::<Key>(readers);
        Hooks {
            starts: false,
            stops: false,
        }
    }

    fn link(&self, _: u32, into: &mut dyn Any) {
        if let Some(into) = into.downcast_mut::<Option<Link<i64>>>() {
            *into = self.0.map(Off::link);
        }
    }

    fn record(&self, _: u32, _: &mut Sources<'_>, readers: Heard<'_>, to: &mut Records) {
        to.push(Key(self.0.expect("every node was placed")), readers.all);
    }
}

/// The record of that node. The host writes the key when the member starts, and
/// it stays the same. So the node is never due.
struct Key(Off<Node<i64, ()>>);

impl Called for Key {
    fn call<'p>(&'p self, _: &'p [u32], job: Job<'_, '_>) -> Flow<'p> {
        const DESC: &NodeDesc = &NodeDesc {
            name: "key",
            at: Place { file: "", line: 0 },
        };
        match job {
            Job::Init(start) => {
                let (out, own) = (Stamped::never(0), ());
                start.make(self.0, Node { out, own });
            }
            Job::Describe(node) => *node = Some(DESC),
            Job::Start(..) | Job::Run(..) | Job::Stop(..) | Job::Find(..) => {}
        }
        Flow::Idle
    }
}

/// The hosts whose members give a `V`.
struct HostsOf<V>(Vec<HostOf<V>>);

struct HostOf<V> {
    /// Taken when the record is made, as [`Typed::consts`](super::Typed) is.
    map: Cell<Option<Map>>,
    stops: bool,
    /// Its place, once it has one.
    at: Option<Off<Node<Dict<V>, State>>>,
}

/// A `map` whose members have no plan yet.
struct Map {
    desc: &'static NodeDesc,
    join: Join,
    inner: Wiring,
}

impl<V> Default for HostsOf<V> {
    fn default() -> Self {
        HostsOf(Vec::new())
    }
}

impl<V: Stored> Kind for HostsOf<V> {
    fn place(&mut self, node: u32, readers: usize, layout: &mut Layout, room: &mut Room) -> Hooks {
        let host = &mut self.0[node as usize];
        host.at = Some(layout.place());
        room.add::<Host<V>>(readers);
        Hooks {
            starts: false,
            stops: host.stops,
        }
    }

    fn link(&self, node: u32, into: &mut dyn Any) {
        if let Some(into) = into.downcast_mut::<Option<Link<Dict<V>>>>() {
            *into = self.0[node as usize].at.map(Off::link);
        }
    }

    fn record(&self, node: u32, from: &mut Sources<'_>, readers: Heard<'_>, to: &mut Records) {
        let host = &self.0[node as usize];
        let map = host.map.take().expect("a node has one record");
        let at = host.at.expect("every node was placed");
        let (template, result) = map.plan(from);
        let host = Host::new(at, result, readers.splitters, template);
        to.push(host, readers.all);
    }
}

impl Map {
    /// Leads each port to its value, and makes the plan of the members. Gives
    /// where a member's result lies too.
    fn plan<V: Stored>(self, around: &mut Sources<'_>) -> (Template, Link<V>) {
        let Map {
            desc,
            join,
            mut inner,
        } = self;
        let (mut splits, mut wholes, mut ports) = (Vec::new(), Vec::new(), Vec::new());
        let outer = inner.outer.as_ref();
        for (nth, port) in outer.iter().flat_map(|outer| &outer.ports).enumerate() {
            let node = &inner.graph.nodes[port.node as usize];
            let Led { to, seen } = (port.lead)(nth, around, &mut inner.kinds, node);
            ports.push(seen);
            match to {
                To::Split(find) => splits.push(find),
                To::Whole(tell) => wholes.push(tell),
            }
        }
        let plan = inner.plan();
        let result = plan.result().expect("a member has a result");
        let template = Template {
            desc,
            join,
            plan: Arc::new(plan),
            splits: splits.into(),
            wholes: wholes.into(),
            ports: ports.into(),
            result: tell(result),
        };
        (template, result)
    }
}

/// Takes the dictionaries that a `map` splits.
///
/// It is `pub` only because [`Splits`] names it.
pub struct Ports<'w> {
    inner: &'w mut Wiring,
}

impl Ports<'_> {
    fn split<V: Stored>(&mut self, dict: Wire<Dict<V>>) -> Wire<V> {
        self.inner.port(dict.node, lead_split::<V>)
    }
}

/// The dictionaries that a `map` splits, as the wires of them: a tuple of one
/// or two. No other type can implement it.
pub trait Splits: sealed::Sealed {
    /// The wires of a member's own entries, in the same order.
    type Entries;

    /// Tells the wiring of each dictionary.
    #[doc(hidden)]
    fn split(self, to: &mut Ports<'_>) -> Self::Entries;
}

/// What keeps other crates from implementing [`Splits`].
mod sealed {
    pub trait Sealed {}
}

impl<A> sealed::Sealed for (Wire<Dict<A>>,) {}
impl<A: Stored> Splits for (Wire<Dict<A>>,) {
    type Entries = (Wire<A>,);

    fn split(self, to: &mut Ports<'_>) -> Self::Entries {
        (to.split(self.0),)
    }
}

impl<A, B> sealed::Sealed for (Wire<Dict<A>>, Wire<Dict<B>>) {}
impl<A: Stored, B: Stored> Splits for (Wire<Dict<A>>, Wire<Dict<B>>) {
    type Entries = (Wire<A>, Wire<B>);

    fn split(self, to: &mut Ports<'_>) -> Self::Entries {
        (to.split(self.0), to.split(self.1))
    }
}

/// How the used nodes of a graph read each of its nodes.
#[derive(Clone, Copy, Default)]
struct Reads {
    any: bool,
    /// Through an input that is not passive.
    active: bool,
    /// Through one that hears also of keys.
    keys: bool,
}

impl Wiring {
    /// Adds a `map`: a node that holds one member for each key, a graph of its
    /// own (MAP-5). Its result has the result of each member as an entry.
    ///
    /// `splits` are the dictionaries whose keys these are. `join` says which of
    /// the keys count where there are two. `inner` wires the graph of a member
    /// once, for all of them: it is given the wires of the member's own
    /// entries, and gives that of the member's result. It takes other values of
    /// this graph with [`outer`](Self::outer), and the member's key with
    /// [`key`](Self::key). `desc` is the `map` itself, for reports.
    ///
    /// Panics if a wire is of another `Wiring`, or if the result of a member is
    /// not a node of its own graph.
    pub fn map<S: Splits, V: Stored>(
        &mut self,
        desc: &'static NodeDesc,
        join: Join,
        splits: S,
        inner: impl FnOnce(&mut Wiring, S::Entries) -> Wire<V>,
    ) -> Wire<Dict<V>> {
        let mut member = Wiring {
            storage: self.storage,
            outer: Some(Outer {
                around: self.layout.id(),
                ports: Vec::new(),
                key: None,
            }),
            ..Wiring::new()
        };
        let entries = splits.split(&mut Ports { inner: &mut member });
        let split = member.ports().len();
        debug_assert!(split <= MOST_SPLITS);
        let result = inner(&mut member, entries);
        // First, as it refuses a wire of another wiring.
        member.result(result);
        let own = |port: &Port| port.node != result.node.index;
        assert!(
            member.ports().iter().all(own),
            "the result of a member is a node of its own graph"
        );

        let sink = !member.sinks.is_empty();
        let (edges, stops) = member.edges_around(split);
        let (kind, HostsOf(hosts)) = self.kinds.of::<HostsOf<V>>();
        let of_kind = hosts.len() as u32;
        hosts.push(HostOf {
            map: Cell::new(Some(Map {
                desc,
                join,
                inner: member,
            })),
            stops,
            at: None,
        });
        let wire = self.add(kind, of_kind, 0, |to| {
            edges.into_iter().for_each(|edge| to.add_edge(edge));
        });
        if sink {
            self.sinks.push(wire.node.index);
        }
        if stops {
            self.stops.push(wire.node.index);
        }
        wire
    }

    /// A value of the graph around, for the nodes of a member (CTRL-2). `wire`
    /// is one of the [`Wiring`] whose [`map`](Self::map) this is the inside of.
    ///
    /// Panics if it is of another one, or if this is no such inside.
    pub fn outer<T: Stored>(&mut self, wire: Wire<T>) -> Wire<T> {
        self.port(wire.node, lead_whole::<T>)
    }

    /// The key of the member. Panics if this is not the inside of a
    /// [`map`](Self::map).
    pub fn key(&mut self) -> Wire<i64> {
        let outer = self.outer.as_ref().expect(NO_OUTER);
        if let Some(key) = outer.key {
            return key;
        }
        let (kind, _) = self.kinds.of::<KeyKind>();
        let key = self.add(kind, 0, 0, |_| {});
        if let Some(outer) = &mut self.outer {
            outer.key = Some(key);
        }
        key
    }

    /// Adds the port that leads to a node around.
    fn port<T: Stored>(&mut self, around: NodeId, lead: Lead) -> Wire<T> {
        let outer = self.outer.as_ref().expect(NO_OUTER);
        let around = around.of(outer.around);
        let (kind, PortsOf(ports)) = self.kinds.of::<PortsOf<T>>();
        let of_kind = ports.len() as u32;
        ports.push(None);
        let wire = self.add(kind, of_kind, 0, |_| {});
        if let Some(outer) = &mut self.outer {
            outer.ports.push(Port {
                node: wire.node.index,
                around,
                lead,
            });
        }
        wire
    }

    /// Its ports. A graph that is in no other has none.
    pub(crate) fn ports(&self) -> &[Port] {
        self.outer.as_ref().map_or(&[], |outer| &outer.ports)
    }

    /// What the host of these members reads in the graph around, and how. The
    /// first `split` are dictionaries that it splits. A port after these that no
    /// used node reads goes (FN-3). Gives too whether a used node has a `stop`.
    fn edges_around(&mut self, split: usize) -> (Vec<Edge>, bool) {
        let result = self.result.as_ref().map(|result| result.node);
        let ends = self.sinks.iter().copied().chain(result);
        let used = plan::used(&self.graph, ends);
        let stops = self.stops.iter().any(|node| used[*node as usize]);
        let mut reads = vec![Reads::default(); used.len()];
        for node in plan::numbers(&used) {
            for input in self.graph.inputs(node) {
                let Reads { any, active, keys } = &mut reads[input.node() as usize];
                *any = true;
                *active |= !input.passive();
                *keys |= input.keys();
            }
        }
        let mut edges = Vec::new();
        let mut nth = 0;
        let ports = self.outer.iter_mut().flat_map(|outer| {
            outer.ports.retain(|port| {
                nth += 1;
                nth <= split || reads[port.node as usize].any
            });
            &outer.ports
        });
        for (nth, port) in ports.enumerate() {
            let Reads { active, keys, .. } = reads[port.node as usize];
            // What only passive inputs read in a member wakes none (TIME-3).
            let passive = nth >= split && !active;
            let keys = nth < split || keys;
            let marks = if passive { Edge::PASSIVE } else { 0 } | if keys { Edge::KEYS } else { 0 };
            edges.push(Edge::new(port.around, marks));
        }
        (edges, stops)
    }
}

const NO_OUTER: &str = "this wiring is not the inside of a `map`";
