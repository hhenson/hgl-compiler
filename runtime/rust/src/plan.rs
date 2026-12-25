//! The plan of a graph: made once, when its wiring is complete, and shared by
//! all instances.
//!
//! It gives every node that the graph uses two numbers. `seq` is the order in
//! which nodes are evaluated: by rank (TIME-2), and inside a rank in the order
//! of the wiring, which no program may rely on. The other is its place in
//! memory, after all that it reads, so that a frame can be split at it.
//!
//! It is made in two passes over the nodes, in the order of memory. The first
//! places them and counts the bytes of their records. The second makes the
//! records, in one block.

use std::any::Any;
use std::sync::Arc;

use crate::flow::{Flow, Job};
use crate::memory::{
    Called, In, Layout, Link, Node, Off, Out, Records, Room, Stamped, Stored, Time, Wakes,
};
use crate::piece::{Cx, Fault, Inputs, Piece, Reader};
use crate::wiring::{AnyLink, Edge, Graph, NodeId, Storage, Wiring};

/// The `seq` of a node that the plan leaves out.
const UNUSED: u32 = u32::MAX;

/// What the instances of a graph share. It does not change.
pub struct Plan {
    pub(crate) layout: Arc<Layout>,
    /// One for each node, added in the order of memory and sorted by `seq`.
    pub(crate) records: Records,
    /// The nodes with a `start` and those with a `stop`, by `seq`, rising.
    pub(crate) starts: Box<[u32]>,
    pub(crate) stops: Box<[u32]>,
    /// The `seq` of each wired node, or [`UNUSED`].
    seqs: Box<[u32]>,
    result: Option<AnyLink>,
}

impl Plan {
    /// How many nodes it has: those that the graph uses.
    pub fn nodes(&self) -> usize {
        self.records.len()
    }

    /// The bytes of memory that the values of one instance take.
    pub fn frame_bytes(&self) -> u64 {
        self.layout.size()
    }

    /// The `seq` of a node, or `None` if the plan left it out. Panics if it is
    /// a node of another wiring.
    pub(crate) fn seq(&self, node: NodeId) -> Option<u32> {
        assert!(
            node.wiring == self.layout.id(),
            "a node of one wiring used on an instance of another"
        );
        let seq = self.seqs[node.index as usize];
        (seq != UNUSED).then_some(seq)
    }

    /// Where the result of the run lies, or `None` where it has none. Panics
    /// if it is no `T`.
    pub(crate) fn result<T: Stored>(&self) -> Option<Link<T>> {
        let link: &(dyn Any + Send + Sync) = &**self.result.as_ref()?;
        Some(*link.downcast_ref().expect("the result has another type"))
    }
}

/// What the plan keeps of one node.
pub(crate) struct Record<P: Piece> {
    at: Off<Node<P::Out, P>>,
    links: <P::In as Inputs>::Links,
    consts: P::Consts,
}

impl<P: Piece> Record<P> {
    pub(crate) fn new(
        at: Off<Node<P::Out, P>>,
        links: <P::In as Inputs>::Links,
        consts: P::Consts,
    ) -> Self {
        Record { at, links, consts }
    }
}

impl<P: Piece> Called for Record<P> {
    fn call<'p>(&'p self, readers: &'p [u32], job: Job<'_, '_>) -> Flow<'p> {
        let Record { at, links, consts } = self;
        let mut changed = false;
        let done = match job {
            Job::Init(start) => P::init(consts).map(|own| {
                let out = Stamped::never(P::Out::default());
                start.make(*at, Node { out, own });
            }),
            Job::Start(frame, cx) => {
                let own = &mut frame.split(*at).1.own(*at).own;
                let done = own.start(consts, cx);
                // The start itself is a time to wake at (CAP-4). In the cycle
                // that is under way it needs no hint: the node is due.
                let now = cx.now();
                let wakes = own.wakes();
                cx.woken = done.is_ok()
                    && cx.in_cycle()
                    && wakes.is_some_and(|wakes| wakes.pending == now);
                if !cx.woken {
                    after(own, &done, now, cx);
                }
                done
            }
            Job::Run(frame, cx) => {
                // All that the node reads lies below it, and only its own
                // struct is exclusive.
                let (lower, upper) = frame.split(*at);
                let inputs = P::In::view(links, Reader::new(&lower, cx.now()));
                let Node { out, own } = upper.own(*at);
                let mut out = Out::new(out, cx.now());
                if let Some(wakes) = own.wakes() {
                    wakes.before(cx.now());
                }
                let done = own.run(consts, inputs, &mut out, cx);
                changed = out.changed();
                after(own, &done, cx.now() + 1, cx);
                done
            }
            Job::Stop(frame, cx) => {
                let (lower, upper) = frame.split(*at);
                let inputs = P::In::view(links, Reader::new(&lower, cx.now()));
                let Node { out, own } = upper.own(*at);
                if let Some(wakes) = own.wakes() {
                    // A panic may have left the mark of a delivery.
                    *wakes = Wakes::new();
                }
                own.stop(consts, inputs, In::new(out, cx.now()), cx)
            }
            Job::Find(frame, hint, found) => {
                if let Some(wakes) = frame.split(*at).1.own(*at).own.wakes() {
                    *found = wakes.find(hint);
                }
                Ok(())
            }
            Job::Describe(node) => {
                *node = Some(P::DESC);
                Ok(())
            }
        };
        match done {
            Err(fault) => Flow::Fail(fault, P::DESC),
            Ok(()) if changed => Flow::Ran(readers),
            Ok(()) => Flow::Idle,
        }
    }
}

/// Settles the wake of a node after its body. One before `earliest` is
/// dropped, and so is any after a failure, which ends the instance.
fn after<P: Piece>(own: &mut P, done: &Result<(), Fault>, earliest: Time, cx: &mut Cx<'_>) {
    let Some(wakes) = own.wakes() else {
        return;
    };
    if done.is_err() {
        *wakes = Wakes::new();
    } else if let Some(at) = wakes.after(earliest) {
        cx.hint(at);
    }
}

/// Makes the plan of a complete wiring.
pub(crate) fn assemble(wiring: Wiring) -> Plan {
    let Wiring {
        mut layout,
        graph,
        mut kinds,
        sinks,
        result,
        storage,
    } = wiring;
    let ends = sinks.into_iter().chain(result.as_ref().map(|r| r.node));
    let used = used(&graph, ends);
    let (seqs, count) = by_rank(&graph, &used);
    let readers = Readers::new(&graph, &used);
    let order = match storage {
        Storage::DepthFirst => depth_first(&graph, &used, &readers, count),
        Storage::Wired => numbers(&used).collect(),
    };

    let (mut starts, mut stops) = (Vec::new(), Vec::new());
    let mut room = Room::default();
    layout.reserve(count);
    for &node in &order {
        let (wired, seq) = (&graph.nodes[node as usize], seqs[node as usize]);
        let woken = readers.woken(node).count();
        let hooks = kinds.place(wired, woken, &mut layout, &mut room);
        if hooks.starts {
            starts.push(seq);
        }
        if hooks.stops {
            stops.push(seq);
        }
    }

    let mut records = Records::new(&room);
    // The place in memory of each node, by its `seq`.
    let mut places = vec![0; count];
    let mut woken = Vec::new();
    for (&node, place) in order.iter().zip(0..) {
        woken.clear();
        woken.extend(readers.woken(node).map(|reader| seqs[reader as usize]));
        kinds.record(&graph, node, &woken, &mut records);
        places[seqs[node as usize] as usize] = place;
    }
    records.sort(&places);

    starts.sort_unstable();
    stops.sort_unstable();
    let result = result.map(|result| {
        let node = &graph.nodes[result.node as usize];
        (result.link)(&kinds, node)
    });
    Plan {
        layout: Arc::new(layout),
        records,
        starts: starts.into(),
        stops: stops.into(),
        seqs: seqs.into(),
        result,
    }
}

/// Which nodes the graph uses: `ends`, and all that they read, directly or
/// through others (FN-3). A passive input is read too.
fn used(graph: &Graph, ends: impl Iterator<Item = u32>) -> Vec<bool> {
    let mut used = vec![false; graph.nodes.len()];
    for end in ends {
        used[end as usize] = true;
    }
    // A node reads only what was wired before it, so one pass back is enough.
    for node in (0..used.len()).rev() {
        if used[node] {
            for input in graph.inputs(node as u32) {
                used[input.node() as usize] = true;
            }
        }
    }
    used
}

/// The numbers of the used nodes, rising.
fn numbers(used: &[bool]) -> impl DoubleEndedIterator<Item = u32> {
    let numbered = used.iter().enumerate();
    numbered.filter_map(|(node, used)| used.then_some(node as u32))
}

/// The `seq` of each node, and how many are used. Lower ranks come first
/// (TIME-2), and inside a rank the order is that of the wiring.
fn by_rank(graph: &Graph, used: &[bool]) -> (Vec<u32>, usize) {
    // How many nodes each rank has, then the next `seq` in it.
    let mut ranks: Vec<u32> = Vec::new();
    for node in numbers(used) {
        let rank = graph.nodes[node as usize].rank as usize;
        if ranks.len() <= rank {
            ranks.resize(rank + 1, 0);
        }
        ranks[rank] += 1;
    }
    let count = running_sum(&mut ranks);
    let mut seqs = vec![UNUSED; used.len()];
    for node in numbers(used) {
        let next = &mut ranks[graph.nodes[node as usize].rank as usize];
        seqs[node as usize] = *next;
        *next += 1;
    }
    (seqs, count as usize)
}

/// Replaces each count by the sum of those before it. Gives the whole sum.
fn running_sum(counts: &mut [u32]) -> u32 {
    let mut sum = 0;
    for count in counts {
        sum += std::mem::replace(count, sum);
    }
    sum
}

/// The connections as their sources see them.
struct Readers {
    /// Where the readers of each node begin in `edges`, and one end more.
    first: Vec<u32>,
    /// The readers of one node lie together, in the order of the wiring.
    edges: Vec<Edge>,
}

impl Readers {
    fn new(graph: &Graph, used: &[bool]) -> Self {
        // One entry more than nodes, for the end of the last.
        let mut first = vec![0; used.len() + 1];
        for node in numbers(used) {
            for input in graph.inputs(node) {
                first[input.node() as usize] += 1;
            }
        }
        let count = running_sum(&mut first);
        let mut edges = vec![Edge::new(0, false); count as usize];
        for node in numbers(used) {
            for input in graph.inputs(node) {
                let next = &mut first[input.node() as usize];
                edges[*next as usize] = Edge::new(node, input.passive());
                *next += 1;
            }
        }
        // Each entry now is the end of its node: where the next one begins.
        first.rotate_right(1);
        first[0] = 0;
        Readers { first, edges }
    }

    /// Every connection to the output of `node`.
    fn of(&self, node: u32) -> &[Edge] {
        let node = node as usize;
        &self.edges[self.first[node] as usize..self.first[node + 1] as usize]
    }

    /// The nodes that a tick of `node` wakes, each once: those that read it
    /// through an input that is not passive (END-11).
    fn woken(&self, node: u32) -> impl Iterator<Item = u32> {
        let active = self.of(node).iter().filter(|edge| !edge.passive());
        let mut last = None;
        active.filter_map(move |edge| {
            // What one node reads twice, it finds here twice in a row.
            let reader = Some(edge.node());
            if last == reader {
                return None;
            }
            last = reader;
            reader
        })
    }
}

/// The used nodes, each after the last of its inputs, depth first.
fn depth_first(graph: &Graph, used: &[bool], readers: &Readers, count: usize) -> Vec<u32> {
    // How many inputs of each node have no place yet.
    let mut waits: Vec<u32> = vec![0; used.len()];
    // The nodes that can be placed, the next one last.
    let mut ready = Vec::new();
    for node in numbers(used).rev() {
        let inputs = graph.inputs(node).len() as u32;
        waits[node as usize] = inputs;
        if inputs == 0 {
            ready.push(node);
        }
    }
    let mut order = Vec::with_capacity(count);
    while let Some(node) = ready.pop() {
        order.push(node);
        for reader in readers.of(node).iter().rev() {
            let reader = reader.node();
            let waits = &mut waits[reader as usize];
            *waits -= 1;
            if *waits == 0 {
                ready.push(reader);
            }
        }
    }
    order
}
