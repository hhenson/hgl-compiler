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
//!
//! The members of a `map` have a plan of their own, made with the record of
//! the `map`. What such a graph reads of those around comes in at its ports.

use std::any::Any;
use std::panic::resume_unwind;
use std::sync::Arc;

use crate::due::Levels;
use crate::failure::{Failure, Phase, caught};
use crate::flow::{Flow, Job};
use crate::keep::After;
use crate::memory::{
    Called, FrameMut, In, Layout, Link, Node, Off, Records, Room, Stamped, Stored, Time,
};
use crate::numbers::ByNumber;
use crate::piece::{Cx, Fault, Inputs, Piece, Reader, Says};
use crate::store::Entries;
use crate::views::{Evaluation, NEVER, News};
use crate::wakes::Timer;
use crate::wiring::{AnyLink, Edge, Graph, Heard, NodeId, Storage, Wiring};

/// The `seq` of a node that the plan leaves out.
const UNUSED: u32 = u32::MAX;

/// What the instances of a graph share. It does not change.
pub struct Plan {
    pub(crate) layout: Arc<Layout>,
    /// One for each node, added in the order of memory and sorted by `seq`.
    pub(crate) records: Records,
    /// How the due words of a frame lie.
    pub(crate) levels: Levels,
    /// The nodes whose value owns memory, by their place in memory. A frame
    /// that is a copy of another has these alone made anew.
    pub(crate) owners: Box<[u32]>,
    /// The nodes with a `start`, and those called as the graph ends for a
    /// `stop`, its designation stamp or dropped wakes. By `seq`, rising.
    pub(crate) starts: Box<[u32]>,
    pub(crate) stops: Box<[u32]>,
    /// What follows the reference that a node here gives, by `seq`, rising. Where the
    /// graph is in another and fails, `graph::settle` runs them (ERR-8).
    pub(crate) follows: Box<[u32]>,
    /// The nodes that are due when an instance starts, by `seq`, rising.
    pub(crate) begins: Box<[u32]>,
    /// The `seq` of each wired node, or [`UNUSED`].
    seqs: Box<[u32]>,
    /// How many readers of a node, the first ones, hear also of keys without a value
    /// (MAP-10), each with the `seq` of that node, rising. Most nodes have none.
    splitters: Box<[(u32, usize)]>,
    result: Option<AnyLink>,
    /// The readers of each port, in the order in which the ports were wired.
    pub(crate) ports: Box<[Hearers]>,
    /// The node that holds a member's key, if one reads it.
    pub(crate) key: Option<KeyNode>,
    /// Whether a node of it, or of a graph in it, reads how long a cycle takes.
    pub(crate) clocked: bool,
    /// What the wiring put in the store, that of the graphs in it too (FN-9). Each run
    /// begins with a copy.
    pub(crate) globals: Entries,
    pub(crate) services: Box<[crate::services::Service]>,
}

/// Temporary storage for the reader lists of fixed outputs. All nodes
/// share one buffer during planning. The lists end up in the records.
#[derive(Default)]
struct PartReaders {
    ranges: ByNumber<u32, std::ops::Range<usize>>,
    lists: Vec<u32>,
}

impl PartReaders {
    fn of(&self, node: u32) -> Option<&[u32]> {
        self.ranges
            .get(&node)
            .map(|range| &self.lists[range.clone()])
    }
}

/// TIME-2, TIME-3. Depth-first placement sees all readers together.
/// In the record keep a separate list for each leaf that has readers.
/// A seq is below 2^28 (Edge), so UNUSED unambiguously marks these lists.
/// Each group is its one-based leaf number (zero for the whole), length,
/// then the readers. That of the whole is the last one, so a capture can leave it out
/// or name its readers alone (ERR-8).
fn part_readers(graph: &Graph, used: &[bool], seqs: &[u32]) -> PartReaders {
    let mut groups = PartReaders::default();
    if graph.parts.is_empty() {
        return groups;
    }
    let direct = Readers::new(graph, used, false);
    let append = |list: &mut Vec<u32>, node, nth| {
        let start = list.len();
        list.extend([nth, 0]);
        list.extend(direct.woken(node).map(|(reader, _)| seqs[reader as usize]));
        let count = list.len() - start - 2;
        if count == 0 {
            list.truncate(start);
        } else {
            list[start + 1] = count as u32;
        }
    };
    // Wiring::parts adds all leaves of a producer in one call.
    for parts in graph
        .parts
        .chunk_by(|&a, &b| graph.giver(a) == graph.giver(b))
    {
        let giver = graph.giver(parts[0]);
        if !used[giver as usize] {
            continue;
        }
        let list = &mut groups.lists;
        let start = list.len();
        list.push(UNUSED);
        for &part in parts {
            let nth = graph.nodes[part as usize].part.expect("a leaf");
            append(list, part, nth.get());
        }
        append(list, giver, 0);
        groups.ranges.insert(giver, start..list.len());
    }
    groups
}

/// Visit only lists whose leaf changed. A whole write wakes every list.
pub(crate) fn notify(
    readers: &[u32],
    touched: Option<&crate::composite::Touched>,
    mut wake: impl FnMut(&[u32]),
) {
    let Some((&UNUSED, mut groups)) = readers.split_first() else {
        return wake(readers);
    };
    while let [nth, count, rest @ ..] = groups {
        let (list, next) = rest.split_at(*count as usize);
        if *nth == 0 || touched.is_none_or(|set| set.has(*nth as usize - 1)) {
            wake(list);
        }
        groups = next;
    }
}

/// The nodes that hear what happens at one port, by `seq`.
pub(crate) struct Hearers {
    all: Box<[u32]>,
    /// How many of them, the first ones, hear also of keys without a value.
    splitters: usize,
    /// How many of them, the first ones, hear of the value.
    values: usize,
    /// Where those begin that hear of a split entry's designation (MAP-8, TIME-10).
    names: usize,
    /// Whether any reader (active or passive) observes this port's designation
    /// via `Edge::NAMES` (MAP-8, TIME-10).
    reads_names: bool,
}

impl Hearers {
    /// Those that such news wakes.
    pub(crate) fn hearing(&self, news: News) -> &[u32] {
        match news {
            News::None => &[],
            News::Keys => &self.all[..self.splitters],
            News::Value => &self.all[..self.values],
        }
    }

    /// Those that a change of a split entry's presence wakes (MAP-8, TIME-10).
    pub(crate) fn named(&self) -> &[u32] {
        &self.all[self.names..]
    }

    /// Whether any reader (active or passive) observes a split entry's presence
    /// at this port (MAP-8, TIME-10).
    pub(crate) fn reads_names(&self) -> bool {
        self.reads_names
    }

    /// Whether any reader hears of `news`, or of a split designation change when `named`.
    pub(crate) fn hears(&self, news: News, named: bool) -> bool {
        !self.hearing(news).is_empty() || (named && !self.named().is_empty())
    }

    /// Calls `wake` with each reader slice woken by `news` and `named`.
    pub(crate) fn wake(&self, news: News, named: bool, mut wake: impl FnMut(&[u32])) {
        if !named {
            let readers = self.hearing(news);
            if !readers.is_empty() {
                wake(readers);
            }
            return;
        }
        match news {
            News::None => {
                if !self.named().is_empty() {
                    wake(self.named());
                }
            }
            News::Keys => {
                if self.splitters > 0 {
                    wake(&self.all[..self.splitters]);
                }
                if !self.named().is_empty() {
                    wake(self.named());
                }
            }
            News::Value => {
                if !self.all.is_empty() {
                    wake(&self.all);
                }
            }
        }
    }
}

/// Where a member's key lies, and who reads it.
pub(crate) struct KeyNode {
    /// An `Off<Node<K, ()>>`: the host knows the type of its keys.
    pub(crate) at: Box<dyn Any + Send + Sync>,
    pub(crate) readers: Box<[u32]>,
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

    /// Calls the node whose output lies at that offset of the frame.
    pub(crate) fn ask(&self, output: u32, job: Job<'_, '_>) {
        // The records were added in the order of memory.
        self.records.call_added(self.layout.number(output), job);
    }

    /// How many of the readers of the node at `seq`, the first ones, hear also of keys
    /// that come or go without a value.
    pub(crate) fn splitters(&self, seq: u32) -> usize {
        let found = self.splitters.binary_search_by_key(&seq, |(seq, _)| *seq);
        found.map_or(0, |at| self.splitters[at].1)
    }

    /// The `seq` of the node that holds the output at `offset`. It looks through
    /// them all: the host of a mesh asks once, as it is made.
    pub(crate) fn holder(&self, offset: u32) -> u32 {
        let seq = self.records.number(self.layout.number(offset));
        seq.expect("every record has its place in the order") as u32
    }

    /// A mesh result may instead be a designation of another member.
    pub(crate) fn result_is<T: Stored>(&self) -> bool {
        self.result
            .as_ref()
            .is_some_and(|link| link.is::<Link<T>>())
    }

    /// Whether the graph has a result. That of a captured sink has none (ERR-7).
    pub(crate) fn has_result(&self) -> bool {
        self.result.is_some()
    }

    /// Takes where the result of a branch lies: see `BranchResult::Links`.
    pub(crate) fn take_result<L: 'static>(&mut self) -> L {
        let links: Box<dyn Any> = self.result.take().expect("a branch has a result");
        *links.downcast().expect("the result has another type")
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

/// Only a followed reference needs links to its resolver (END-6).
pub(crate) struct Followed<P: Piece> {
    /// The piece that requests an endpoint.
    pub(crate) record: Record<P>,
    /// The stamp of the designation and the one prepared for the stop hook.
    pub(crate) resolution: (Link<()>, Link<()>),
}

impl<P: Piece> Called for Followed<P> {
    fn call<'p>(&'p self, readers: &'p [u32], job: Job<'_, '_>) -> Flow<'p> {
        self.record.perform(readers, job, Some(self.resolution))
    }
}

impl<P: Piece> Called for Record<P> {
    fn call<'p>(&'p self, readers: &'p [u32], job: Job<'_, '_>) -> Flow<'p> {
        self.perform(readers, job, None)
    }
}

impl<P: Piece> Record<P> {
    fn perform<'p>(
        &'p self,
        readers: &'p [u32],
        job: Job<'_, '_>,
        resolution: Option<(Link<()>, Link<()>)>,
    ) -> Flow<'p> {
        let Record { at, links, consts } = self;
        let mut phase = Phase::Run;
        let done = match job {
            Job::Init(start) => {
                phase = Phase::Init;
                P::init(consts).map(|mut own| {
                    crate::Activity::starts::<P>(own.activity());
                    let out = Stamped::never(P::Out::default());
                    start.make(*at, Node { out, own });
                })
            }
            Job::Start(frame, cx) => {
                let own = &mut frame.split(*at).1.own;
                phase = Phase::Start;
                cx.says = Says::of::<P>();
                let now = cx.now();
                if let Some(timer) = own.timer() {
                    timer.wakes().starts(now);
                }
                let done = own.start(consts, cx);
                // The start itself is a time to wake at (CAP-4). In the cycle
                // that is under way it needs no hint: the node is due.
                let first = own.timer().map_or(NEVER, |timer| timer.wakes().pending);
                cx.woken = done.is_ok() && cx.in_cycle && first == now;
                if !cx.woken {
                    after(own, &done, now, cx);
                }
                done
            }
            Job::Run(frame, cx) => return self.run(readers, (frame, cx), resolution, None),
            Job::Stop(frame, cx) => {
                phase = Phase::Stop;
                // ERR-5, END-6. The resolver prepared this stamp before the hook.
                let resolved = resolution.map(|(_, stop)| frame.read().output(stop).stamp());
                cx.says = Says::of::<P>();
                let (lower, Node { out, own }) = frame.split(*at);
                if let Some(timer) = own.timer() {
                    timer.wakes().stops(cx.now());
                }
                if let Some(activity) = own.activity() {
                    activity.stops();
                }
                // END-6, TIME-10. Show the final designation time to the hook.
                // The request is exclusively borrowed until its stamp is restored,
                // including when the hook panics.
                let request = resolved.map(|stamp| out.lend_stamp(stamp, cx.now()));
                let stopped = caught(|| {
                    if !P::STOPS {
                        return Ok(());
                    }
                    let inputs = P::In::view(links, Reader::new(&lower, cx));
                    own.stop(consts, inputs, In::new(out, cx.now()), cx)
                });
                if let Some(stamp) = request {
                    out.restore_stamp(stamp);
                }
                // Also where that failed or panicked. What the log does then does not
                // hide it: the first failure is the one to report.
                let drops = own.timer().and_then(Timer::drops);
                let told = drops.map_or(Ok(()), |drops| caught(|| drops.tell(cx)));
                let done = stopped.unwrap_or_else(|said| resume_unwind(said));
                if done.is_ok() {
                    told.unwrap_or_else(|said| resume_unwind(said));
                }
                done
            }
            Job::Find(frame, hint, found) => {
                if let Some(timer) = frame.split(*at).1.own.timer() {
                    *found = timer.wakes().find(hint);
                }
                Ok(())
            }
            Job::Keep(frame, cx, kept) => {
                let then = kept.after(at.link());
                return self.run(readers, (frame, cx), resolution, then.as_ref());
            }
            Job::Mesh(..) => unreachable!("a piece has no child plan"),
            Job::Beyond(frame, _, into) => {
                frame.split(*at).1.own.beyond(consts, links, into);
                Ok(())
            }
            Job::Describe(node) => {
                *node = Some(P::DESC);
                Ok(())
            }
        };
        match done {
            Err(fault) => Flow::Fail(Box::new(Failure::new(fault, P::DESC, phase))),
            Ok(()) => Flow::Idle,
        }
    }

    /// Evaluates the node. Only for a [`Job::Keep`] there is a `then`.
    #[inline]
    fn run<'p>(
        &'p self,
        readers: &'p [u32],
        (frame, cx): (FrameMut<'_>, &mut Cx<'_>),
        resolution: Option<(Link<()>, Link<()>)>,
        then: Option<&After<'_, P::Out>>,
    ) -> Flow<'p> {
        let Record { at, links, consts } = self;
        // END-6, TIME-10. The resolver runs later. Read its previous
        // stamp before splitting the frame for this evaluation.
        let resolved = resolution.map(|(name, _)| frame.read().output(name).stamp());
        cx.says = Says::of::<P>();
        let (lower, Node { out, own }) = frame.split(*at);
        #[cfg(test)]
        let by_hand = cx.woken_by_hand();
        let reader = Reader::new(&lower, cx);
        let inputs = P::In::view(links, reader);
        if let Some(timer) = own.timer() {
            timer.before(cx.now());
        }
        #[cfg(test)]
        crate::trial::was_woken(by_hand, P::DESC, P::SWITCHED != 0, || {
            let active = crate::activity::initial::<P>();
            P::In::woke(links, &inputs, reader, active) || is_due(own)
        });
        if let Some(activity) = own.activity() {
            let input_woke = P::In::woke(links, &inputs, reader, activity.active());
            activity.before(input_woke);
            // A tick of a passive input alone (TIME-3). Nothing has changed: a
            // wake that is pending has its hint still.
            if !input_woke && !is_due(own) {
                cx.count(|work| work.filtered += 1);
                return Flow::Idle;
            }
        }
        let mut out = Evaluation::with(out, cx.now(), then);
        if let Some(stamp) = resolved {
            out.last = stamp;
        }
        let done = own.run(consts, inputs, &mut out, cx);
        let changed = out.changed();
        let keyed = !changed && out.keyed;
        if changed {
            cx.record(at.link(), News::Value);
        } else if keyed {
            cx.record(at.link(), News::Keys);
        }
        after(own, &done, cx.now() + 1, cx);
        match done {
            Err(fault) => Flow::Fail(Box::new(Failure::new(fault, P::DESC, Phase::Run))),
            Ok(()) if changed => Flow::Ran(readers),
            Ok(()) if keyed => Flow::Keyed(readers),
            Ok(()) => Flow::Idle,
        }
    }
}

/// Whether a wake of the node's timer is due in the evaluation that runs.
fn is_due<P: Piece>(own: &mut P) -> bool {
    let timer = own.timer();
    timer.is_some_and(|timer| timer.wakes().delivered())
}

/// CAP-4. Settle the timer's one hint after a successful body or start.
/// A failure ends the instance.
fn after<P: Piece>(own: &mut P, done: &Result<(), Fault>, earliest: Time, cx: &mut Cx<'_>) {
    if done.is_ok()
        && let Some(timer) = own.timer()
    {
        timer.wakes().after(earliest, cx);
    }
}

/// Makes the plan of a complete wiring.
pub(crate) fn assemble(wiring: Wiring) -> Plan {
    let Wiring {
        mut layout,
        mut graph,
        mut kinds,
        sinks,
        result,
        storage,
        outer,
        begins,
        clocked,
        globals,
        services,
        ..
    } = wiring;
    let results = result.as_ref().map_or(&[][..], |result| &result.nodes);
    let ends = sinks.into_iter().chain(results.iter().copied());
    let mut used = used(&graph, ends);
    if outer.is_none() {
        graph.trim_forwarders(&used, results);
    }
    kinds.connect_resolvers(&graph, &used);
    let ports = outer.as_ref().map_or(&[][..], |outer| &outer.ports);
    // They have readers and nothing else.
    for port in ports {
        used[port.node as usize] = false;
    }
    // Nor has a part of an output a place: it lies in the node that gives it.
    for &part in &graph.parts {
        used[part as usize] = false;
    }
    let clocked = clocked.iter().any(|node| used[*node as usize]);
    let (seqs, count) = by_rank(&graph, &used);
    let readers = Readers::new(&graph, &used, true);
    let parts = part_readers(&graph, &used, &seqs);
    let order = match storage {
        Storage::DepthFirst => depth_first(&graph, &used, &readers, count),
        Storage::Wired => numbers(&used).collect(),
    };

    let (mut starts, mut stops, mut follows) = (Vec::new(), Vec::new(), Vec::new());
    let mut room = Room::default();
    let levels = Levels::new(count);
    layout.begin(levels.words() + graph.retired_words(&used, count), count);
    for &node in &order {
        let (wired, seq) = (&graph.nodes[node as usize], seqs[node as usize]);
        let woken = parts
            .of(node)
            .map_or_else(|| readers.woken(node).count(), <[u32]>::len);
        let hooks = kinds.place(wired, woken, &mut layout, &mut room);
        let resolver = graph.resolver(node).filter(|node| used[*node as usize]);
        let resolver = resolver.map(|node| seqs[node as usize]);
        follows.extend(resolver);
        if hooks.starts {
            starts.push(seq);
        }
        if hooks.stops {
            stops.push(seq);
            // ERR-5, TIME-10. Stops run in reverse rank order, so a live
            // resolver can prepare the producer's final designation first.
            stops.extend(resolver);
        }
    }

    let mut records = Records::new(&room);
    // The place in memory of each node, by its `seq`.
    let mut places = vec![0; count];
    let (mut woken, mut splitters) = (Vec::new(), Vec::new());
    for (&node, place) in order.iter().zip(0..) {
        let mut heard = readers.hear(node, &seqs, &mut woken);
        if let Some(lists) = parts.of(node) {
            heard.all = lists;
            heard.grouped = true;
        } else if heard.splitters > 0 {
            splitters.push((seqs[node as usize], heard.splitters));
        }
        kinds.record(&graph, node, heard, &mut records);
        places[seqs[node as usize] as usize] = place;
    }
    records.sort(&places);
    splitters.sort_unstable();

    starts.sort_unstable();
    stops.sort_unstable();
    follows.sort_unstable();
    let result = result.map(|result| kinds.result(&graph, &result));
    let ports = ports.iter().map(|port| {
        let Heard {
            all,
            splitters,
            values,
            names,
            ..
        } = readers.hear(port.node, &seqs, &mut woken);
        let all: Box<[u32]> = all.into();
        // A `Through::Name` port carries the designation itself as its value, so
        // `News::Value` wakes all its readers. Only a split port keeps value ticks
        // apart from designation changes (MAP-8, TIME-10).
        let (values, names) = if graph.is_split(port.node) {
            (values, names)
        } else {
            (all.len(), all.len())
        };
        let reads_names = readers.of(port.node).iter().any(|edge| edge.names());
        Hearers {
            all,
            splitters,
            values,
            names,
            reads_names,
        }
    });
    let ports = ports.collect();
    let key = outer.as_ref().and_then(|outer| outer.key);
    let key = key.filter(|key| used[key.node as usize]);
    let key = key.map(|key| KeyNode {
        at: (key.at)(&mut kinds),
        readers: readers.hear(key.node, &seqs, &mut woken).all.into(),
    });
    let begins = begins.iter().map(|node| seqs[*node as usize]);
    let mut begins: Vec<u32> = begins.filter(|seq| *seq != UNUSED).collect();
    begins.sort_unstable();
    Plan {
        begins: begins.into(),
        owners: layout.owners(),
        layout: Arc::new(layout),
        records,
        levels,
        starts: starts.into(),
        stops: stops.into(),
        follows: follows.into(),
        seqs: seqs.into(),
        splitters: splitters.into(),
        result,
        ports,
        key,
        clocked,
        globals: globals.into_entries(),
        services: services
            .into_iter()
            .map(|s| s.expect("finished service"))
            .collect(),
    }
}

/// Which nodes the graph uses: `ends`, and all that they read, directly or
/// through others (FN-3). A passive input is read too.
pub(crate) fn used(graph: &Graph, ends: impl Iterator<Item = u32>) -> Vec<bool> {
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
pub(crate) fn numbers(used: &[bool]) -> impl DoubleEndedIterator<Item = u32> {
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
    fn new(graph: &Graph, used: &[bool], together: bool) -> Self {
        let source = |input: &Edge| {
            if together {
                graph.giver(input.node())
            } else {
                input.node()
            }
        };
        // One entry more than nodes, for the end of the last.
        let mut first = vec![0; used.len() + 1];
        for node in numbers(used) {
            for input in graph.inputs(node) {
                first[source(input) as usize] += 1;
            }
        }
        let count = running_sum(&mut first);
        let mut edges = vec![Edge::new(0, 0); count as usize];
        for node in numbers(used) {
            for input in graph.inputs(node) {
                let next = &mut first[source(input) as usize];
                edges[*next as usize] = Edge::new(node, input.marks());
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
    /// through an input that is not passive (TIME-3). With each comes what it
    /// hears of.
    fn woken(&self, node: u32) -> impl Iterator<Item = (u32, Hears)> {
        let mut edges = self.of(node);
        std::iter::from_fn(move || {
            loop {
                // What one node reads twice lies here twice in a row.
                let reader = edges.first()?.node();
                let (mut keys, mut value, mut name) = (false, false, false);
                while let Some((edge, rest)) = edges.split_first()
                    && edge.node() == reader
                {
                    keys |= !edge.passive() && edge.keys();
                    value |= !edge.passive() && !edge.names();
                    name |= !edge.passive() && edge.names();
                    edges = rest;
                }
                // One that hears of keys is told of the value alone, and not when
                // only what a reference names changes. No node does both today, as
                // no reference is to a dictionary. With those to come (4e.3 of
                // PLAN.md) a host can split what a reference leads to and pass on
                // its name: then this needs a kind for it.
                match (keys, value, name) {
                    (_, false, false) => {}
                    (true, ..) => return Some((reader, Hears::Keys)),
                    (_, true, false) => return Some((reader, Hears::Value)),
                    (_, true, true) => return Some((reader, Hears::Both)),
                    (_, false, true) => return Some((reader, Hears::Name)),
                }
            }
        })
    }

    /// The same nodes by `seq`, in the order of [`Hears`]. They are written into
    /// `woken`.
    fn hear<'w>(&self, node: u32, seqs: &[u32], woken: &'w mut Vec<u32>) -> Heard<'w> {
        woken.clear();
        // Where the nodes of each kind end, but for the last kind.
        let mut ends = [0; Hears::Name as usize];
        for (reader, hears) in self.woken(node) {
            let mut at = woken.len();
            woken.push(seqs[reader as usize]);
            // Each kind after its own gives its first place for its next one.
            for end in ends[hears as usize..].iter_mut().rev() {
                woken.swap(*end, at);
                at = *end;
                *end += 1;
            }
        }
        let [splitters, names, values] = ends;
        Heard {
            only_names: woken.len() - values,
            all: woken,
            grouped: false,
            splitters,
            values,
            names,
        }
    }
}

/// What a reader hears of at an output.
#[derive(Clone, Copy)]
enum Hears {
    /// The value, and also keys that come or go without one.
    Keys,
    /// The value.
    Value,
    /// The value, and what a reference names.
    Both,
    /// What a reference names, and not the value of that.
    Name,
}

/// The used nodes, each after the last of its inputs, depth first.
fn depth_first(graph: &Graph, used: &[bool], readers: &Readers, count: usize) -> Vec<u32> {
    // How many inputs of each node have no place yet.
    let mut waits: Vec<u32> = vec![0; used.len()];
    // The nodes that can be placed, the next one last.
    let mut ready = Vec::new();
    for node in numbers(used).rev() {
        // A port has its place elsewhere, and none waits for it.
        let inputs = graph.inputs(node).iter();
        let inputs = inputs.filter(|input| used[graph.giver(input.node()) as usize]);
        let inputs = inputs.count() as u32;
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
