//! The wiring of a `map`: a graph inside a graph.
//!
//! The graph of a member is wired by a [`Wiring`] of its own. What it reads of
//! the graph around are its *ports*. A port is a node of the inner graph for
//! those that read it: it has a wire, a rank and readers. But it has no place
//! in the frame and no record, since the value lies elsewhere. First come the
//! entries of the split dictionaries, then what [`Wiring::outer`] and its like
//! brought in.
//!
//! The inner plan is made with the record of the host, when the graph around
//! has given all outputs their places. So the way from a port to its value is
//! found once, however many graphs lie between.

use std::any::{Any, TypeId};
use std::cell::Cell;
use std::collections::HashSet;
use std::sync::Arc;

use super::refs::{Leads, Names};
use super::{
    Edge, Heard, Hooks, HostPlace, Hosts, Kind, Kinds, NodeId, PendingHost, Sources, Uses, Wire,
    Wired, Wiring,
};
use crate::flow::{Flow, Job};
use crate::host::{ByKey, Find, Host, Join, State, Template, Wanted, find_split};
use crate::memory::{Called, Layout, LayoutId, Link, Node, Off, Records, Room, Stamped, Stored};
use crate::mesh::Board;
use crate::outer::{MOST_SPLITS, Source, Tell, tell};
use crate::piece::{NodeDesc, Place};
use crate::plan;
use crate::refs::Name;
use crate::table::endpoint::{Dict, Key};

/// What the wiring of a member has of the one around.
pub(crate) struct Outer {
    /// The type of a member's key. Only a map member has one, and can subscribe
    /// by key.
    keys: Option<TypeId>,
    /// The number of that wiring's layout.
    around: LayoutId,
    /// What the references of that wiring may name, while this one is wired.
    pub(super) leads: Leads,
    /// `Graph::by_reference` of that wiring, for as long.
    by_reference: Vec<u32>,
    /// Where that wiring is itself inside another, its ports for designations.
    pub(super) names: Names,
    /// Where that wiring is inside a `map`, its ports that stand for split entries.
    pub(super) splits: HashSet<u32>,
    /// The ports. Those of the splits come first.
    pub(crate) ports: Vec<Port>,
    /// The node that holds the member's key, if a node asked for it.
    pub(crate) key: Option<KeyPort>,
}

/// The node of a member's key, whatever type that has.
#[derive(Clone, Copy)]
pub(crate) struct KeyPort {
    pub(crate) node: u32,
    /// Gives the place of the key, an `Off<Node<K, ()>>`, once it has one.
    pub(crate) at: fn(&mut Kinds) -> Box<dyn Any + Send + Sync>,
}

/// One port.
pub(crate) struct Port {
    /// The node that stands for it in the inner wiring.
    pub(crate) node: u32,
    /// The node around that it leads to.
    around: u32,
    /// The kind of `node`, which is another one for each type.
    kind: u32,
    how: Through,
    /// ERR-8, FN-16. A lead alone is not an input of the captured call.
    explicit: bool,
    /// Whether the graph takes the value, read by a node or not (TIME-2). A `var`
    /// that is only [`held`](Wiring::held) so far is not taken.
    taken: bool,
    lead: Lead,
}

/// What a port gives.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Through {
    /// The member's entry of a dictionary that the host splits.
    Split,
    /// The value.
    Whole,
    /// A dictionary, whose entries a reference in the member may name.
    ByKey,
    /// What a reference names, for a `ref` parameter.
    Name,
}

/// Finds where the port `nth` leads: asks the graph around for the place, and
/// tells it to the node that stands for the port in the inner one.
type Lead = fn(nth: usize, around: &mut Sources<'_>, inner: &mut Kinds, node: &Wired) -> Led;

/// What the host needs of a port.
struct Led {
    to: To,
    /// What is new there, as a member sees it.
    seen: (Source, Tell),
}

fn seen<T: Stored>(link: Link<T>) -> (Source, Tell) {
    (Source::of(link), tell(link))
}

/// What a port leads to, as the host sees it.
enum To {
    /// The `Find<K>` of its host, which knows the type of its keys.
    Split(Box<dyn Any>),
    Whole(Tell),
    /// A dictionary that is also looked at by key.
    Dict(Tell, Box<dyn Wanted>),
}

fn lead_split<K: Key, V: Stored>(
    nth: usize,
    around: &mut Sources<'_>,
    inner: &mut Kinds,
    node: &Wired,
) -> Led {
    let dict = around.next::<Dict<K, V>>();
    // There are at most `MOST_SPLITS`.
    let entry = dict.entry(nth as u8);
    inner.lead(node, entry);
    Led {
        to: To::Split(Box::new(find_split(dict))),
        seen: seen(entry),
    }
}

/// For what is read by key: a dictionary, or the members of a mesh.
fn lead_by_key<T: Stored>(
    _: usize,
    around: &mut Sources<'_>,
    inner: &mut Kinds,
    node: &Wired,
) -> Led
where
    Link<T>: Wanted,
{
    let dict = around.next::<T>();
    inner.lead(node, dict.inner());
    Led {
        to: To::Dict(tell(dict), Box::new(dict)),
        seen: seen(dict.inner()),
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
        seen: seen(whole.inner()),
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
    fn key<K: Key>(&mut self) -> Box<dyn Any + Send + Sync> {
        let at = self.of::<KeyKind<K>>().1.0;
        Box::new(at.expect("the key was placed"))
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
struct KeyKind<K>(Option<Off<Node<K, ()>>>);

impl<K> Default for KeyKind<K> {
    fn default() -> Self {
        KeyKind(None)
    }
}

impl<K: Key> Kind for KeyKind<K> {
    fn place(&mut self, _: u32, readers: usize, layout: &mut Layout, room: &mut Room) -> Hooks {
        self.0 = Some(layout.place());
        room.add::<KeyRecord<K>>(readers);
        Hooks {
            starts: false,
            stops: false,
        }
    }

    fn link(&self, _: u32, into: &mut dyn Any) {
        if let Some(into) = into.downcast_mut::<Option<Link<K>>>() {
            *into = self.0.map(Off::link);
        }
    }

    fn record(&self, _: u32, _: &mut Sources<'_>, readers: Heard<'_>, to: &mut Records) {
        to.push(
            KeyRecord(self.0.expect("every node was placed")),
            readers.all,
        );
    }
}

/// The record of that node. The host writes the key when the member starts, and
/// it stays the same. So the node is never due.
struct KeyRecord<K>(Off<Node<K, ()>>);

impl<K: Key> Called for KeyRecord<K> {
    fn call<'p>(&'p self, _: &'p [u32], job: Job<'_, '_>) -> Flow<'p> {
        const DESC: &NodeDesc = &NodeDesc {
            name: "key",
            at: Place { file: "", line: 0 },
        };
        match job {
            Job::Init(start) => {
                let (out, own) = (Stamped::never(K::default()), ());
                start.make(self.0, Node { out, own });
            }
            Job::Describe(node) => *node = Some(DESC),
            Job::Start(..)
            | Job::Run(..)
            | Job::Keep(..)
            | Job::Stop(..)
            | Job::Mesh(..)
            | Job::Beyond(..)
            | Job::Find(..) => {}
        }
        Flow::Idle
    }
}

/// The hosts over keys of `K` whose members give a `V`.
struct HostOf<K, V> {
    /// Taken when the record is made, as [`Typed::consts`](super::Typed) is.
    map: Cell<Option<Map>>,
    place: HostPlace<Dict<K, V>, State<K>>,
}

/// A `map` whose members have no plan yet.
struct Map {
    desc: &'static NodeDesc,
    join: Join,
    /// Whether the keys are the positions of a list (MAP-6).
    positional: bool,
    inner: Wiring,
}

impl<K: Key, V: Stored> PendingHost for HostOf<K, V> {
    type Output = Dict<K, V>;
    type State = State<K>;
    type Record = Host<K, V>;
    fn place(&mut self) -> &mut HostPlace<Self::Output, Self::State> {
        &mut self.place
    }
    fn placed(&self) -> &HostPlace<Self::Output, Self::State> {
        &self.place
    }
    fn record(&self, from: &mut Sources<'_>, readers: Heard<'_>, to: &mut Records) {
        let map = self.map.take().expect("a node has one record");
        let at = self.place.at();
        let (template, result) = map.plan(from);
        let host = Host::new(at, result, readers.splitters, template);
        if let Some(hosts) = &from.kinds.nested {
            hosts.borrow_mut().push(host.nested());
        }
        to.push(host, readers.all);
    }
}

impl Map {
    /// Leads each port to its value, and makes the plan of the members. Gives
    /// where a member's result lies too.
    fn plan<K: Key, V: Stored>(self, around: &mut Sources<'_>) -> (Template<K>, Link<V>) {
        let Map {
            desc,
            join,
            positional,
            mut inner,
        } = self;
        let (mut splits, mut wholes, mut ports) = (Vec::new(), Vec::new(), Vec::new());
        let mut by_key = Vec::new();
        let mut sources = Vec::new();
        let outer = inner.outer.as_ref();
        for (nth, port) in outer.iter().flat_map(|outer| &outer.ports).enumerate() {
            let node = &inner.graph.nodes[port.node as usize];
            // Before the lead takes the connection.
            let up = around.next_by_key();
            let Led { to, seen } = (port.lead)(nth, around, &mut inner.kinds, node);
            if inner.kinds.nested.is_some() {
                sources.push(seen.0);
            }
            ports.push(seen.1);
            match to {
                To::Split(find) => {
                    let find = find.downcast::<Find<K>>();
                    splits.push(*find.expect("the split has the keys of the `map`"));
                }
                To::Whole(tell) => wholes.push(tell),
                To::Dict(tell, dict) => {
                    wholes.push(tell);
                    if inner.graph.refs.by_key(port.node).is_some() {
                        by_key.push(ByKey { dict, up });
                    }
                }
            }
        }
        let (plan, nested) = inner.plan_with_hosts();
        let result = plan.result().expect("a member has a result");
        let key = plan.key.as_ref().map(|key| {
            let at = key.at.downcast_ref().expect("the key is of this type");
            *at
        });
        let mut leaves = Vec::new();
        V::parts(result, None, &mut |offset, _| leaves.push(offset));
        let template = Template {
            desc,
            join,
            positional,
            plan: Arc::new(plan),
            nested,
            splits: splits.into(),
            wholes: wholes.into(),
            by_key: by_key.into(),
            ports: ports.into(),
            sources: sources.into(),
            result: tell(result),
            leaves: leaves.into(),
            key,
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
    fn split<K: Key, V: Stored>(&mut self, dict: Wire<Dict<K, V>>) -> Wire<V> {
        let port = self
            .inner
            .port(dict.node, Through::Split, lead_split::<K, V>);
        self.inner.graph.refs.splits.insert(port.node.index);
        port
    }
}

/// The dictionaries that a `map` splits, as the wires of them: a tuple of one to
/// four, with keys of one type (MAP-5). No other type can implement it.
pub trait Splits: sealed::Sealed {
    /// The type of their keys.
    type Key: Key;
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

/// Writes [`Splits`] for a tuple of as many dictionaries as there are names.
macro_rules! splits {
    (@longest $($value:ident:$at:tt)+) => {
        const _: () = assert!([$($at),+].len() == MOST_SPLITS);
        splits! { $($value:$at)+ }
    };
    ($($value:ident:$at:tt)+) => {
        impl<K, $($value),+> sealed::Sealed for ($(Wire<Dict<K, $value>>,)+) {}
        impl<K: Key, $($value: Stored),+> Splits for ($(Wire<Dict<K, $value>>,)+) {
            type Key = K;
            type Entries = ($(Wire<$value>,)+);

            // A tuple is evaluated from left to right.
            fn split(self, to: &mut Ports<'_>) -> Self::Entries {
                ($(to.split(self.$at),)+)
            }
        }
    };
}
splits! { A:0 }
splits! { A:0 B:1 }
splits! { A:0 B:1 C:2 }
splits! { @longest A:0 B:1 C:2 D:3 }

/// How the used nodes of a graph read each of its nodes.
#[derive(Clone, Copy, Default)]
struct Reads {
    any: bool,
    /// Through an input that is not passive.
    active: bool,
    /// Through one that hears also of keys.
    keys: bool,
    /// Through one that hears of single keys, from the host.
    by_key: bool,
}

impl Wiring {
    /// Adds a `map`: a node that holds one member for each key, a graph of its
    /// own (MAP-5). Its result has the result of each member as an entry.
    ///
    /// `splits` are the dictionaries whose keys these are. `join` says which of
    /// the keys count where there are several. A set is given as the dictionary of its
    /// [`members`](Self::members). `inner` wires the graph of a member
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
    ) -> Wire<Dict<S::Key, V>> {
        self.hosted(desc, (join, false), splits, inner)
    }

    /// The same over lists that grow, each the dictionary of its positions, which gives
    /// one (MAP-6). A member that starts or stops changes the size of the result, and that
    /// alone is a tick of a list which has a value (TYPE-16).
    pub fn map_positions<S: Splits<Key = i64>, V: Stored>(
        &mut self,
        desc: &'static NodeDesc,
        join: Join,
        splits: S,
        inner: impl FnOnce(&mut Wiring, S::Entries) -> Wire<V>,
    ) -> Wire<Dict<i64, V>> {
        self.hosted(desc, (join, true), splits, inner)
    }

    fn hosted<S: Splits, V: Stored>(
        &mut self,
        desc: &'static NodeDesc,
        (join, positional): (Join, bool),
        splits: S,
        inner: impl FnOnce(&mut Wiring, S::Entries) -> Wire<V>,
    ) -> Wire<Dict<S::Key, V>> {
        let mut member = self.child(Some(TypeId::of::<S::Key>()));
        let entries = splits.split(&mut Ports { inner: &mut member });
        let split = member.ports().len();
        debug_assert!(split <= MOST_SPLITS);
        let result = inner(&mut member, entries);
        self.finish_child(&mut member);
        // First, as it refuses a wire of another wiring.
        member.result(result);
        let own = |port: &Port| port.node != result.node.index;
        assert!(
            member.ports().iter().all(own),
            "the result of a member is a node of its own graph"
        );

        let rank = self.child_rank(&member);
        let (edges, uses) = member.argument_edges(split, None, |port| self.is_by_key(port));
        let (kind, Hosts(hosts)) = self.kinds.of::<Hosts<HostOf<S::Key, V>>>();
        let of_kind = hosts.len() as u32;
        hosts.push(HostOf {
            map: Cell::new(Some(Map {
                desc,
                join,
                positional,
                inner: member,
            })),
            place: HostPlace::new(uses.stops),
        });
        let host = self.host(kind, of_kind, edges, uses);
        self.graph.nodes[host.node.index as usize].rank = rank;
        host
    }

    /// Begins a member, with the type of its key, or a branch. It borrows the outer graph's reference
    /// candidates and the store shared across the wiring of the run (FN-9).
    pub(super) fn child(&mut self, keys: Option<TypeId>) -> Wiring {
        Wiring {
            storage: self.storage,
            // A branch saves the hosts in each of its members too (CTRL-2).
            kinds: Kinds {
                nested: (keys.is_none() || self.kinds.nested.is_some()).then(Default::default),
                ..Kinds::default()
            },
            outer: Some(Outer {
                keys,
                around: self.layout.id(),
                leads: std::mem::take(&mut self.graph.refs.leads),
                by_reference: std::mem::take(&mut self.graph.by_reference),
                names: std::mem::take(&mut self.graph.refs.names),
                splits: std::mem::take(&mut self.graph.refs.splits),
                ports: Vec::new(),
                key: None,
            }),
            globals: std::mem::take(&mut self.globals),
            ..Wiring::counting(self.settings, self.depth.clone())
        }
    }

    /// Takes back what the child borrowed, and its failure (ERR-17). One in what
    /// follows a selection is left to that ([`Wiring::continues`]).
    pub(super) fn finish_child(&mut self, child: &mut Wiring) {
        let outer = child.outer.as_mut().expect(NO_OUTER);
        self.graph.refs.leads = std::mem::take(&mut outer.leads);
        self.graph.by_reference = std::mem::take(&mut outer.by_reference);
        self.graph.refs.names = std::mem::take(&mut outer.names);
        self.graph.refs.splits = std::mem::take(&mut outer.splits);
        self.globals = std::mem::take(&mut child.globals);
        if let Some(fault) = &child.fault
            && child.late == 0
        {
            self.fail(fault.clone());
        }
    }

    /// TIME-2.3 counts every argument before FN-3 prunes unread ports.
    pub(super) fn child_rank(&self, child: &Wiring) -> u32 {
        child
            .ports()
            .iter()
            .map(|port| self.graph.nodes[port.around as usize].rank + 1)
            .max()
            .unwrap_or(0)
    }

    /// Bind whole inputs in edge order, retaining the views each host needs.
    fn whole_ports<T>(
        &mut self,
        around: &mut Sources<'_>,
        keep: impl Fn(Led, bool) -> T,
    ) -> Box<[T]> {
        let ports = self.outer.as_ref().expect(NO_OUTER);
        ports
            .ports
            .iter()
            .enumerate()
            .map(|(nth, port)| {
                let node = &self.graph.nodes[port.node as usize];
                keep(
                    (port.lead)(nth, around, &mut self.kinds, node),
                    port.explicit,
                )
            })
            .collect()
    }

    /// An ended capture has no child frame, so keep the parent view too.
    pub(super) fn capture_ports(
        &mut self,
        around: &mut Sources<'_>,
    ) -> Box<[(Source, Tell, Option<Tell>)]> {
        self.whole_ports(around, |led, explicit| {
            let (To::Whole(outside) | To::Dict(outside, _)) = led.to else {
                unreachable!("a capture has no splits")
            };
            let (source, inside) = led.seen;
            (source, inside, explicit.then_some(outside))
        })
    }

    /// ERR-8.5. Where those of these `ports` lead that give no reference on.
    pub(super) fn plain_ports(&self, ports: &[(Source, Tell, Option<Tell>)]) -> Box<[Source]> {
        let ports = self.ports().iter().zip(ports);
        let plain = ports.filter(|(port, _)| !self.graph.is_reference(port.node));
        plain.map(|(_, (source, ..))| *source).collect()
    }

    pub(super) fn branch_ports(&mut self, around: &mut Sources<'_>) -> Box<[(Source, Tell)]> {
        self.whole_ports(around, |led, _| led.seen)
    }

    /// RED-2. The two sides of a step of a `reduce`, as entries of `items`. The host
    /// says for each step which ones these are, and for a step above the lowest it
    /// puts the results below in the place of the dictionary.
    pub(super) fn sides<K: Key, V: Stored>(
        &mut self,
        items: Wire<Dict<K, V>>,
    ) -> (Wire<V>, Wire<V>) {
        // RED-2. Both sides of a step are always present; they are not `map` splits.
        (
            self.port(items.node, Through::Split, lead_split::<K, V>),
            self.port(items.node, Through::Split, lead_split::<K, V>),
        )
    }

    /// For the host of these steps: what is new at each port as a step sees it, and
    /// as the host does where that is no side.
    pub(super) fn step_ports(&mut self, around: &mut Sources<'_>) -> Box<[(Option<Tell>, Tell)]> {
        self.whole_ports(around, |led, _| {
            let outside = match led.to {
                To::Split(_) => None,
                // A step selects no key, so it hears of a dictionary as of any value.
                To::Whole(tell) | To::Dict(tell, _) => Some(tell),
            };
            (outside, led.seen.1)
        })
    }

    /// MESH-2. For the members of one implementation, whose host looks for
    /// news once for all of them and is woken by key by no other.
    pub(super) fn mesh_ports(&mut self, around: &mut Sources<'_>) -> crate::mesh::Ports {
        let led = self.whole_ports(around, |led, _| {
            let (outside, dict) = match led.to {
                To::Whole(tell) => (tell, None),
                To::Dict(tell, dict) => (tell, Some(dict)),
                To::Split(_) => unreachable!("a mesh has no splits"),
            };
            let (source, inside) = led.seen;
            let port = crate::mesh::Port {
                outside,
                inside,
                source,
            };
            (port, dict)
        });
        let (mut wholes, mut by_key) = (Vec::new(), Vec::new());
        for ((whole, dict), port) in led.into_iter().zip(self.ports()) {
            wholes.push(whole);
            if self.graph.refs.by_key(port.node).is_some() {
                by_key.extend(dict);
            }
        }
        crate::mesh::Ports {
            wholes: wholes.into(),
            by_key: by_key.into(),
        }
    }

    /// The members of a mesh around, for one who asks it in this graph. It is
    /// no argument of a `capture`: the result of an ask in the part starts no
    /// new one (ERR-8, condition 3).
    pub(super) fn outer_board<K: Key>(&mut self, board: Wire<Board<K>>) -> Wire<Board<K>> {
        self.import(board.node, Through::ByKey, lead_by_key::<Board<K>>, false)
    }

    /// A value of the graph around, for the nodes of a member or branch (CTRL-2). Where
    /// it is what a reference leads to, a `ref` parameter that is given this wire has
    /// that reference (TIME-10).
    ///
    /// Panics if it is of another one, or if this is no such inside.
    pub fn outer<T: Stored>(&mut self, wire: Wire<T>) -> Wire<T> {
        let port = self.port(wire.node, Through::Whole, lead_whole::<T>);
        self.keep_name(wire, port);
        port
    }

    /// As [`outer`](Self::outer), for a `var` that a branch may give another value
    /// before it looks at this one (CTRL-14). The branch takes the value where it
    /// [`reads`](Self::reads) the wire. Without that, the selection does not depend on
    /// it (TIME-2), and it keeps no producer in the graph (FN-3).
    pub fn held<T: Stored>(&mut self, wire: Wire<T>) -> Wire<T> {
        let port = self.import(wire.node, Through::Whole, lead_whole::<T>, true);
        self.keep_name(wire, port);
        port
    }

    /// The branch reads what `wire` gives, whatever comes of that. Only for a wire that
    /// [`held`](Self::held) gave does it say anything new.
    pub fn reads<T>(&mut self, wire: Wire<T>) {
        self.take(wire.node.of(self.layout.id()));
    }

    /// A dictionary of the graph around that the nodes of a member read by key:
    /// for [`select`](Self::select), and for a [`Keyed`](crate::Keyed). A member
    /// wakes for the keys that its references name, and not for the others.
    ///
    /// Panics as [`outer`](Self::outer) does.
    pub fn outer_dict<K: Key, T: Stored>(&mut self, dict: Wire<Dict<K, T>>) -> Wire<Dict<K, T>> {
        self.port(dict.node, Through::ByKey, lead_by_key::<Dict<K, T>>)
    }

    /// TIME-10, FN-16, MAP-8. Where `wire` is what a reference around leads to, or a
    /// split entry of an enclosing `map`, gives `port`, which has its value here, a port
    /// for the designation beside it. That one is no argument of the graph, and goes
    /// where no `ref` parameter reads it.
    fn keep_name<T: Stored>(&mut self, wire: Wire<T>, port: Wire<T>) {
        if self.graph.refs.names.contains_key(&port.node.index) {
            return;
        }
        let outer = self.outer.as_ref().expect(NO_OUTER);
        let around = wire.node.of(outer.around);
        let index = outer.names.get(&around).copied().unwrap_or(around);
        if outer.leads.contains_key(&index) {
            let named = Wire::<T>::of_node(NodeId { index, ..wire.node });
            let name = self.import_name(named, false);
            let names = &mut self.graph.refs.names;
            names.insert(port.node.index, name.node.index);
        } else if outer.splits.contains(&index) {
            let named = NodeId { index, ..wire.node };
            let name = self.import::<T>(named, Through::Name, lead_whole::<T>, false);
            self.graph.refs.splits.insert(name.node.index);
            self.graph
                .refs
                .names
                .insert(port.node.index, name.node.index);
            self.graph
                .refs
                .split_values
                .insert(name.node.index, port.node.index);
        }
    }

    /// A dictionary reached through a reference is an implicit input.
    pub(super) fn reference_dict<K: Key, T: Stored>(&mut self, node: NodeId) -> u32 {
        let port =
            self.import::<Dict<K, T>>(node, Through::ByKey, lead_by_key::<Dict<K, T>>, false);
        port.node.index
    }

    /// What a reference leads to in the graph around, for the `ref` parameters
    /// ([`Named`](crate::Named)) in a member. `wire` is one that
    /// [`follow`](Self::follow), [`select`](Self::select) or this gave there.
    ///
    /// Panics if it is another, or as [`outer`](Self::outer) does. An input that
    /// is no `ref` parameter takes the wire of `outer`: with this one,
    /// [`plan`](Self::plan) panics.
    pub fn outer_ref<T: Stored>(&mut self, wire: Wire<T>) -> Wire<T> {
        self.import_name(wire, true)
    }

    /// The port for the designation that `wire` follows, and those for what it may name.
    /// The graph takes them where the import is `explicit` ([`take`](Self::take)).
    fn import_name<T: Stored>(&mut self, wire: Wire<T>, explicit: bool) -> Wire<T> {
        let outer = self.outer.as_ref().expect(NO_OUTER);
        let around = wire.node.of(outer.around);
        let leads = outer.leads.get(&around);
        let mut leads = leads
            .expect("`outer_ref` takes what follows a reference")
            .clone();
        // What it cannot name has no port.
        for candidate in leads.iter_mut().flatten() {
            let node = NodeId {
                index: candidate.node,
                ..wire.node
            };
            candidate.node = if let Some(dict) = candidate.keyed {
                (dict.port)(self, node)
            } else {
                let port = self.import::<T>(node, Through::Whole, lead_whole::<T>, false);
                port.node.index
            };
            if explicit {
                self.take(candidate.node);
            }
        }
        let lead = lead_whole::<Name<T>>;
        let name = self.import::<Name<T>>(wire.node, Through::Name, lead, explicit);
        if explicit {
            self.take(name.node.index);
        }
        self.graph.refs.leads.insert(name.node.index, leads);
        self.wire(name.node.index)
    }

    /// The key of the member. Panics if this is not the inside of a
    /// [`map`](Self::map), or if its keys are of another type.
    pub fn key<K: Key>(&mut self) -> Wire<K> {
        let outer = self.outer.as_ref().expect(NO_OUTER);
        let keys = outer.keys.expect("only a map member has a key");
        assert!(
            keys == TypeId::of::<K>(),
            "the key has the type of the map's keys"
        );
        if let Some(key) = outer.key {
            return self.wire(key.node);
        }
        let (kind, _) = self.kinds.of::<KeyKind<K>>();
        let key = self.add(kind, 0, [0; 2], |_| {});
        if let Some(outer) = &mut self.outer {
            outer.key = Some(KeyPort {
                node: key.node.index,
                at: Kinds::key::<K>,
            });
        }
        key
    }

    /// The port that leads to a node around. A value that comes in twice has one,
    /// so that the host looks at it once.
    fn port<T: Stored>(&mut self, around: NodeId, how: Through, lead: Lead) -> Wire<T> {
        let port = self.import(around, how, lead, true);
        self.take(port.node.index);
        port
    }

    /// Notes that the graph takes what `node` gives, where that is a port.
    pub(super) fn take(&mut self, node: u32) {
        if let Some(Outer { ports, .. }) = &mut self.outer
            && let Ok(port) = ports.binary_search_by_key(&node, |port| port.node)
        {
            ports[port].taken = true;
        }
    }

    fn import<T: Stored>(
        &mut self,
        around: NodeId,
        how: Through,
        lead: Lead,
        explicit: bool,
    ) -> Wire<T> {
        let outer = self.outer.as_mut().expect(NO_OUTER);
        let around = around.of(outer.around);
        let (kind, PortsOf(ports)) = self.kinds.of::<PortsOf<T>>();
        if how != Through::Split
            && let Some(port) = outer
                .ports
                .iter_mut()
                .find(|port| (port.around, port.kind, port.how) == (around, kind, how))
        {
            // An explicit import can share an earlier reference lead.
            port.explicit |= explicit;
            let node = port.node;
            return self.wire(node);
        }
        let of_kind = ports.len() as u32;
        ports.push(None);
        let wire = self.add(kind, of_kind, [0; 2], |_| {});
        if let Some(outer) = &mut self.outer {
            // An entry that a `map` splits is an ordinary argument of the member.
            if how != Through::Split && outer.by_reference.binary_search(&around).is_ok() {
                self.graph.mark_reference(wire.node.index);
            }
            outer.ports.push(Port {
                node: wire.node.index,
                around,
                kind,
                how,
                explicit,
                taken: false,
                lead,
            });
        }
        wire
    }

    /// Its ports. A graph that is in no other has none.
    pub(crate) fn ports(&self) -> &[Port] {
        self.outer.as_ref().map_or(&[], |outer| &outer.ports)
    }

    /// What it takes of the graph around, as passive inputs of the host, which wake nobody.
    pub(super) fn taken(&self) -> impl Iterator<Item = Edge> {
        self.ports().iter().filter(|port| port.taken).map(|port| {
            let names = if port.how == Through::Name {
                Edge::NAMES
            } else {
                0
            };
            Edge::new(port.around, Edge::PASSIVE | names)
        })
    }

    /// Whether a node of it is a dictionary around, read by key.
    pub(super) fn is_by_key(&self, node: u32) -> bool {
        if !self
            .outer
            .as_ref()
            .is_some_and(|outer| outer.keys.is_some())
        {
            return false;
        }
        let ports = self.ports();
        let port = ports.binary_search_by_key(&node, |port| port.node);
        port.is_ok_and(|port| ports[port].how == Through::ByKey)
    }

    /// What the host of these members reads in the graph around, and how. The
    /// first `split` are dictionaries that it splits. A port after these that no
    /// used node reads goes (FN-3). `by_key` says of a node around whether it is
    /// itself a port that is read by key. Gives too what the used nodes need.
    pub(super) fn edges_around(
        &mut self,
        split: usize,
        by_key: impl Fn(u32) -> bool,
    ) -> (Vec<Edge>, Uses) {
        self.child_edges(split, None, by_key)
    }

    /// FN-3 item 5, TIME-2 item 3. Evaluate all supplied arguments outside
    /// a live map or capture. Only the leading edges bind child ports.
    pub(super) fn argument_edges(
        &mut self,
        split: usize,
        capture: Option<bool>,
        by_key: impl Fn(u32) -> bool,
    ) -> (Vec<Edge>, Uses) {
        let taken: Vec<_> = self.taken().collect();
        let (mut edges, uses) = self.child_edges(split, capture, by_key);
        Self::keep_arguments(&mut edges, taken);
        (edges, uses)
    }

    /// Append missing dependencies without waking the host for them.
    pub(super) fn keep_arguments(edges: &mut Vec<Edge>, taken: Vec<Edge>) {
        if taken.is_empty() {
            return;
        }
        let mut seen: HashSet<_> = edges.iter().map(|e| e.node()).collect();
        edges.extend(taken.into_iter().filter(|edge| seen.insert(edge.node())));
    }

    /// ERR-8. A restartable capture reads every supplied argument
    /// itself while ended, even if no live node in the child reads it.
    pub(super) fn child_edges(
        &mut self,
        split: usize,
        capture: Option<bool>,
        by_key: impl Fn(u32) -> bool,
    ) -> (Vec<Edge>, Uses) {
        let result = self.result.as_ref();
        let results = result.map_or(&[][..], |result| &result.nodes);
        let ends = self.sinks.iter().chain(results).copied();
        let used = plan::used(&self.graph, ends);
        let any = |nodes: &[u32]| nodes.iter().any(|node| used[*node as usize]);
        let uses = Uses {
            sink: !self.sinks.is_empty(),
            stops: any(&self.stops),
            clocked: any(&self.clocked),
        };
        let mut reads = vec![Reads::default(); used.len()];
        // A branch can return a port directly. Its host reads that value
        // even when no node of the child does (CTRL-13).
        for &node in results {
            let reads = &mut reads[node as usize];
            reads.any = true;
            reads.active = true;
            // A capture or a branch can return a whole dictionary port (MAP-10).
            reads.keys = capture.is_some() || result.is_some_and(|result| result.keys);
        }
        for node in plan::numbers(&used) {
            for input in self.graph.inputs(node) {
                let reads = &mut reads[input.node() as usize];
                reads.any = true;
                reads.active |= !input.passive();
                reads.keys |= input.keys();
                reads.by_key |= input.by_key();
            }
        }
        let mut edges = Vec::new();
        let mut nth = 0;
        let ports = self.outer.iter_mut().flat_map(|outer| {
            outer.ports.retain(|port| {
                nth += 1;
                // ERR-8. A lead that nothing reads is no argument.
                (capture == Some(true) && port.explicit)
                    || nth <= split
                    || reads[port.node as usize].any
            });
            &outer.ports
        });
        for (nth, port) in ports.enumerate() {
            let reads = reads[port.node as usize];
            let mut marks = 0;
            if nth < split || reads.keys || reads.by_key {
                marks |= Edge::KEYS;
            }
            if port.how == Through::Name {
                marks |= Edge::NAMES;
            }
            if reads.by_key {
                self.graph.refs.by_key.push(port.node);
            }
            if nth >= split && !reads.active {
                marks |= match (reads.by_key, by_key(port.around)) {
                    // CTRL-2, TIME-3. A branch tracks a passive port's
                    // validity between walks, even on a later flip. The
                    // child's own passive edges still wake no reader.
                    (false, _) if self.kinds.nested.is_some() => 0,
                    (false, _) => Edge::PASSIVE,
                    // The host around wakes this one, for the keys that it wants.
                    (true, true) => Edge::PASSIVE | Edge::BY_KEY,
                    // In the frame of the dictionary, the host is one of its readers.
                    (true, false) => 0,
                };
            }
            edges.push(Edge::new(port.around, marks));
        }
        (edges, uses)
    }
}

/// Why there is nothing around.
const NO_OUTER: &str = "this wiring is not the inside of a `map`";
