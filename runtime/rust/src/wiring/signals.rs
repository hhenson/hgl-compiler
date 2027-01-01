//! A connection seen as a `signal`: that it ticked, and nothing of what it holds
//! (TYPE-12).
//!
//! ```text
//! Wire<T>                                --[Host, one part]--> Wire<Signal>
//! a struct, a tuple or a list of wires   --[Host, a part for each]--> Wire<Signal>
//! ```
//!
//! The node is no step of the program: in HGL a `signal` is the connection itself. So it
//! has the rank of what it reads, and a reader of the signal stands where a reader of the
//! connection would (TIME-2).

use std::any::TypeId;
use std::collections::HashMap;

use super::{Connection, Edge, Heard, HostPlace, Hosts, PendingHost, Sources, Uses, Wire, Wiring};
use crate::flow::{Flow, Job};
use crate::memory::{Called, Link, Node, Off, Records, Stamped, Stored};
use crate::piece::{NodeDesc, Place, Reader};
use crate::stored::registered;
use crate::views::{Evaluation, News};

/// What a connection of a `signal` carries: nothing. Only its stamp says something.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Signal;

registered! {
    [] Signal { Self }
}

/// What the type of one wire says of it, where the type itself is not known: whether that
/// is a `signal`, and how a node finds the output to ask when it ticked. It is `pub` only
/// because [`Connection`] names it.
#[derive(Clone, Copy)]
pub struct Reads {
    signal: bool,
    link: fn(&mut Sources<'_>) -> Box<dyn Ticks>,
}

impl Reads {
    /// That of a wire of a `T`.
    pub(crate) fn of<T: Stored>() -> Self {
        Reads {
            signal: TypeId::of::<T>() == TypeId::of::<Signal>(),
            link: |from| Box::new(from.next::<T>()),
        }
    }
}

/// An output of any type, as a signal asks it.
trait Ticks: 'static + Send + Sync {
    /// Whether it ticked in this cycle, a sample included (CTRL-2), and whether it is valid.
    fn seen(&self, reader: Reader<'_, '_>) -> (bool, bool);
}

impl<T: Stored> Ticks for Link<T> {
    fn seen(&self, reader: Reader<'_, '_>) -> (bool, bool) {
        let view = reader.view(*self);
        (view.modified(), view.valid())
    }
}

/// The signals of one graph, each by the nodes that it reads (FN-3).
type Signals = HashMap<Vec<u32>, u32>;

impl Wiring {
    /// TYPE-12: the connection `of` as a `signal`. It ticks in each cycle in which `of`
    /// does, with an equal value too, and where a branch samples it (CTRL-2). It is valid
    /// while `of` is. A connection with parts ticks as any of them does, and is valid while
    /// one of them is. A `signal` stays the connection that it is.
    ///
    /// Two of one connection are one node (FN-3). Panics if a wire is of another `Wiring`.
    pub fn signal<C: Connection>(&mut self, of: &C) -> Wire<Signal> {
        let (mut nodes, mut parts) = (Vec::new(), Vec::new());
        of.nodes(&mut |node, reads| {
            nodes.push(node.of(self.layout.id()));
            parts.push(reads);
        });
        match parts.as_slice() {
            // A struct that is not there has no part, and never ticks (TIME-9a.1).
            [] => return self.silent(),
            [reads] if reads.signal => return self.wire(nodes[0]),
            _ => {}
        }
        let kind = TypeId::of::<Signals>();
        let signals = self
            .written
            .entry(kind)
            .or_insert_with(|| Box::new(Signals::new()));
        let signals = signals
            .downcast_mut::<Signals>()
            .expect("the table of signals");
        if let Some(&signal) = signals.get(&nodes) {
            return self.wire(signal);
        }
        let edges = nodes.iter().map(|&node| Edge::new(node, 0)).collect();
        // TIME-2. It is wired after all that it reads, so it runs later inside the rank.
        let ranks = nodes
            .iter()
            .map(|&node| self.graph.nodes[node as usize].rank);
        let rank = ranks.max().unwrap_or(0);
        let (kind, Hosts(hosts)) = self.kinds.of::<Hosts<Pending>>();
        let of_kind = hosts.len() as u32;
        hosts.push(Pending {
            parts,
            place: HostPlace::new(false),
        });
        let signal: Wire<Signal> = self.host(kind, of_kind, edges, Uses::default());
        let index = signal.node.index;
        self.graph.nodes[index as usize].rank = rank;
        let signals = self.written.get_mut(&TypeId::of::<Signals>());
        let signals = signals.and_then(|signals| signals.downcast_mut::<Signals>());
        signals.expect("made above").insert(nodes, index);
        signal
    }
}

/// A signal that waits for the graph to place what it reads.
struct Pending {
    parts: Vec<Reads>,
    place: HostPlace<Signal, ()>,
}

impl PendingHost for Pending {
    type Output = Signal;
    type State = ();
    type Record = Host;

    fn place(&mut self) -> &mut HostPlace<Signal, ()> {
        &mut self.place
    }

    fn placed(&self) -> &HostPlace<Signal, ()> {
        &self.place
    }

    fn record(&self, from: &mut Sources<'_>, readers: Heard<'_>, to: &mut Records) {
        let parts = self.parts.iter().map(|reads| (reads.link)(from)).collect();
        let at = self.place.at();
        to.push(Host { at, parts }, readers.all);
    }
}

/// The record of a signal. It holds no graph, and is made as the hosts are since it alone
/// knows how many connections it reads.
struct Host {
    at: Off<Node<Signal, ()>>,
    parts: Box<[Box<dyn Ticks>]>,
}

/// What a report would say of the node, which cannot fail.
const SIGNAL: &NodeDesc = &NodeDesc {
    name: "signal",
    at: Place {
        file: file!(),
        line: line!(),
    },
};

impl Called for Host {
    fn call<'p>(&'p self, readers: &'p [u32], job: Job<'_, '_>) -> Flow<'p> {
        match job {
            Job::Init(start) => start.make(
                self.at,
                Node {
                    out: Stamped::never(Signal),
                    own: (),
                },
            ),
            Job::Run(frame, cx) => {
                let (lower, Node { out, .. }) = frame.split(self.at);
                let reader = Reader::new(&lower, cx);
                let (mut ticked, mut valid) = (false, false);
                for part in &self.parts {
                    let seen = part.seen(reader);
                    ticked |= seen.0;
                    valid |= seen.1;
                }
                let mut out = Evaluation::new(out, cx.now());
                out.mesh_result(&lower, self.at.link());
                // END-4. A loss is no tick. One part that loses its value leaves the whole
                // valid while another has one.
                if ticked {
                    out.write(Signal);
                } else if !valid {
                    out.invalidate();
                }
                if out.changed() {
                    cx.record(self.at.link(), News::Value);
                    return Flow::Ran(readers);
                }
            }
            // It has no hook and no timer.
            Job::Start(..) | Job::Stop(..) | Job::Find(..) => {}
            Job::Mesh(..) => unreachable!("a signal has no child plan"),
            Job::Describe(node) => *node = Some(SIGNAL),
        }
        Flow::Idle
    }
}
