//! The wiring of references: what each one may name, and the resolvers that
//! follow them.
//!
//! What a reference may name is known when its node is wired: what the node's
//! `ref` parameters may name, and the entries of the dictionaries that it may
//! select from. So a resolver is wired after all of these, and hears of each.
//! See `crate::refs` for what it does then.

use std::any::{Any, TypeId};
use std::cmp::Ordering;
use std::collections::HashSet;

use super::{Edge, Edges, Heard, Hooks, Kind, NodeId, Sources, Wire, Wiring};
use crate::composite::{EntryParts, InPlace};
use crate::memory::{Layout, Link, Off, Records, Room, Stored};
use crate::numbers::ByNumber;
use crate::refs::{
    self, Entries, EntryPartDict, FindKey, Follower, KeyedLink, Name, NamedLink, Ref, Resolver,
    Selected, Source, Translation,
};
use crate::table::endpoint::{Dict, Key};

/// One endpoint, or one dictionary of endpoints, that a reference may name.
#[derive(Clone, Copy)]
pub(super) struct Candidate {
    pub(super) node: u32,
    /// For a dictionary, by its entries, what knows the type of its keys.
    pub(super) keyed: Option<KeyedBy>,
    /// For a leaf of a composite entry, its leaf number in the entry (FN-16, END-10).
    pub(super) leaf: Option<u32>,
    /// The type of the endpoints.
    of: TypeId,
}

/// What wires a dictionary for code that does not know the type of its keys.
#[derive(Clone, Copy)]
pub(super) struct KeyedBy {
    /// Takes it into a graph inside its own. Gives the node of the port.
    pub(super) port: fn(&mut Wiring, NodeId) -> u32,
    /// Finds it as the next input. Gives a `Box<dyn Entries<T>>`, for the type of
    /// its entries (or of leaf `nth` of its composite entries).
    next: fn(&mut Sources<'_>, Option<u32>) -> Box<dyn Any>,
}

impl Candidate {
    /// An endpoint itself.
    fn whole<T: Stored>(node: u32) -> Self {
        let of = TypeId::of::<T>();
        let keyed = None;
        Candidate {
            node,
            keyed,
            leaf: None,
            of,
        }
    }

    /// The entries of a dictionary.
    fn entries<K: Key, T: Stored>(node: u32) -> Self {
        let keyed = KeyedBy {
            port: Wiring::reference_dict::<K, T>,
            next: |from, _| {
                let entries: Box<dyn Entries<T>> = Box::new(from.next::<Dict<K, T>>());
                Box::new(entries)
            },
        };
        Candidate {
            keyed: Some(keyed),
            ..Candidate::whole::<T>(node)
        }
    }

    /// Leaf `nth` of each composite entry of a dictionary (FN-16, END-10).
    fn entry_leaf<K: Key, P: EntryParts, T: Stored>(node: u32, nth: u32) -> Self {
        let keyed = KeyedBy {
            port: Wiring::reference_dict::<K, InPlace<P>>,
            next: |from, nth| {
                let dict = from.next::<Dict<K, InPlace<P>>>();
                let nth = nth.expect("an entry leaf candidate has a leaf number");
                let entries: Box<dyn Entries<T>> = Box::new(EntryPartDict { dict, nth });
                Box::new(entries)
            },
        };
        Candidate {
            keyed: Some(keyed),
            leaf: Some(nth),
            ..Candidate::whole::<T>(node)
        }
    }

    /// What it is told apart by. The node has one output, so this says the type of
    /// its keys too.
    fn identity(&self) -> (u32, Option<u32>, bool, TypeId) {
        (self.node, self.leaf, self.keyed.is_some(), self.of)
    }

    /// Whether a `Ref<T>` may name it.
    fn is<T: Stored>(&self) -> bool {
        self.of == TypeId::of::<T>()
    }
}

// By hand: two pointers to one function need not be equal.
impl PartialEq for Candidate {
    fn eq(&self, other: &Self) -> bool {
        self.identity() == other.identity()
    }
}
impl Eq for Candidate {}
impl PartialOrd for Candidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Candidate {
    fn cmp(&self, other: &Self) -> Ordering {
        self.identity().cmp(&other.identity())
    }
}

/// What is listed by node. It is only looked up.
type ByNode<T> = ByNumber<u32, T>;

/// What each designation may name, by the node that holds it: a resolver, or a
/// port for one. `None` keeps the number of one that the designation cannot name,
/// as it is of another type: nobody further on may take it for an endpoint.
pub(super) type Leads = ByNode<Vec<Option<Candidate>>>;

/// The port for a designation, by the port for the value of what it designates.
pub(super) type Names = ByNode<u32>;

/// What a graph knows of its references.
#[derive(Default)]
pub(super) struct References {
    /// What the result of a node may name, for each that has candidates.
    results: ByNode<Vec<Option<Candidate>>>,
    pub(super) leads: Leads,
    /// Of a port for what a reference around leads to, the port for its designation.
    pub(super) names: Names,
    /// Ports that stand for a `map` member's split entry, or its designation in a child graph
    /// (MAP-8, TIME-10).
    pub(super) splits: HashSet<u32>,
    /// For a child graph's `Through::Name` split port, the sibling `Through::Whole` value port
    /// so a `Resolver` following it receives active value ticks alongside presence wakes.
    pub(super) split_values: ByNode<u32>,
    /// The resolver of each result that is followed.
    pub(super) follows: ByNode<u32>,
    /// The dictionaries around that are read by key, rising. The place in this
    /// list is the number that the host knows one by.
    pub(super) by_key: Vec<u32>,
}

impl super::Graph {
    /// TIME-10. After liveness and rank are fixed, a resolver used only
    /// for its designation needs no value edges. Restrict this to the
    /// root graph's ordinary endpoints, whose node numbers identify
    /// distinct places. Ports can alias, and entries can expire.
    pub(crate) fn trim_forwarders(&mut self, used: &[bool], results: &[u32]) {
        if self.refs.follows.is_empty() {
            return;
        }
        let mut forward = vec![false; self.nodes.len()];
        for &node in self.refs.follows.values() {
            forward[node as usize] = used[node as usize]
                && self.refs.leads[&node]
                    .iter()
                    .flatten()
                    .all(|c| c.keyed.is_none());
        }
        // The graph reads every part of its result directly (TIME-10).
        for &node in results {
            forward[node as usize] = false;
        }
        for node in crate::plan::numbers(used) {
            for edge in self.inputs(node) {
                if !edge.names() {
                    forward[edge.node() as usize] = false;
                }
            }
        }
        // Compact in place. The first edge carries the producer's request.
        let mut write = 0;
        for (i, &only_name) in forward.iter().enumerate() {
            let start = self.nodes[i].edges as usize;
            let len = if only_name {
                1
            } else {
                self.inputs(i as u32).len()
            };
            self.nodes[i].edges = write as u32;
            if start != write {
                self.edges.copy_within(start..start + len, write);
            }
            write += len;
        }
        self.edges.truncate(write);
    }

    /// The resolver wired to follow this reference, if any.
    pub(crate) fn resolver(&self, node: u32) -> Option<u32> {
        self.refs.follows.get(&node).copied()
    }

    /// Whether `node` is a split entry port (or its designation port in a child graph).
    pub(crate) fn is_split(&self, node: u32) -> bool {
        self.refs.splits.contains(&node)
    }
}

impl References {
    /// TIME-10, FN-16. Give each candidate one number, however many
    /// forwarding paths reach it. A port has its own node in this wiring.
    pub(super) fn may_name(&mut self, node: u32, mut candidates: Vec<Option<Candidate>>) {
        if !candidates.is_empty() {
            candidates.sort_unstable();
            candidates.dedup();
            self.results.insert(node, candidates);
        }
    }

    /// The number in this node's list, before filtering by result type.
    fn number(&self, node: u32, candidate: &Option<Candidate>) -> u32 {
        let index = self.results[&node]
            .binary_search(candidate)
            .expect("a wired candidate");
        u32::try_from(index).expect("fewer than 2^32 distinct candidates")
    }

    /// TIME-10, FN-16. A pick that adds candidates before or after
    /// the input's block needs only the block's starting number.
    fn translation(&self, node: u32, leads: &[Option<Candidate>]) -> Translation {
        let Some(first) = leads.first() else {
            return Translation::Shift(0);
        };
        let start = self.number(node, first);
        if self.results[&node][start as usize..].starts_with(leads) {
            return Translation::Shift(start);
        }
        Translation::Table(leads.iter().map(|lead| self.number(node, lead)).collect())
    }

    /// The number of a dictionary that is read by key, if it is one.
    pub(super) fn by_key(&self, node: u32) -> Option<u32> {
        let nth = self.by_key.binary_search(&node).ok()?;
        Some(nth as u32)
    }
}

impl Edges<'_> {
    /// Adds what a `ref` parameter is given.
    pub(crate) fn add_named<T: Stored>(&mut self, wire: Wire<T>) {
        let value = wire.node.of(self.wiring);
        // In a graph inside another, the designation comes by a port of its own.
        let node = self.graph.refs.names.get(&value).copied().unwrap_or(value);
        if let Some(leads) = self.graph.refs.leads.get(&node) {
            self.candidates.extend(leads);
            self.add_marked(node, Edge::NAMES);
        } else if self.graph.refs.splits.contains(&node) {
            // MAP-8, TIME-10. A split entry has a reference only while its dictionary
            // holds the member's key, and wakes this input on entry arrival or loss.
            // Use the value port as the candidate so a `Resolver` receives active value
            // updates from an enclosing map alongside the name port's presence wakes.
            self.candidates.push(Some(Candidate::whole::<T>(value)));
            self.add_marked(node, Edge::NAMES);
        } else {
            // An ordinary connection. The reference to it is there from the
            // start, and its ticks do not wake the node (TIME-10). If the
            // parameter is passive by declaration, the start does not either
            // (TIME-3), also where the node may switch it: it cannot do that before
            // its first evaluation (TIME-5).
            self.candidates.push(Some(Candidate::whole::<T>(node)));
            self.begins |= self.passive & 1 == 0;
            self.add_edge(Edge::new(node, Edge::PASSIVE));
        }
    }

    /// Adds a dictionary whose entries the node may name.
    pub(crate) fn add_keyed<K: Key, T: Stored>(&mut self, dict: Wire<Dict<K, T>>) {
        let node = dict.node.of(self.wiring);
        self.candidates.push(Some(Candidate::entries::<K, T>(node)));
        self.add(dict);
    }
}

impl Sources<'_> {
    /// Where the next input, a `ref` parameter, is found.
    pub(crate) fn named<T: Stored>(&mut self) -> NamedLink<T> {
        let edge = self.next_edge();
        let node = edge.node();
        let refs = &self.graph.refs;
        if let Some(leads) = refs.leads.get(&node) {
            let indices = refs.translation(self.node, leads);
            #[cfg(test)]
            if let Translation::Table(numbers) = &indices {
                crate::trial::count(|counts| counts.translations += numbers.len());
            }
            NamedLink::Forward {
                cell: self.link(node),
                indices,
            }
        } else if refs.splits.contains(&node) {
            let value = refs.split_values.get(&node).copied().unwrap_or(node);
            let at = refs.number(self.node, &Some(Candidate::whole::<T>(value)));
            NamedLink::Split {
                at,
                link: self.link(node),
            }
        } else {
            let at = refs.number(self.node, &Some(Candidate::whole::<T>(node)));
            NamedLink::Direct(at)
        }
    }

    /// Where the next input is found, if it is a dictionary with entries to name.
    pub(crate) fn keyed<K: Key, T: Stored>(&mut self) -> KeyedLink<K, T> {
        let node = self.next_edge().node();
        let base = self
            .graph
            .refs
            .number(self.node, &Some(Candidate::entries::<K, T>(node)));
        KeyedLink {
            base,
            dict: self.link(node),
        }
    }

    /// Whether the next input hears of single keys, from the host: then the number
    /// of the dictionary there.
    pub(super) fn next_by_key(&self) -> Option<u32> {
        let edge = self.edges.as_slice().first()?;
        let number = || self.graph.refs.by_key(edge.node());
        edge.by_key().then(number)?
    }

    /// What the resolver at hand may be told to follow.
    fn candidates<T: Stored>(&mut self) -> Box<[refs::Candidate<T>]> {
        if self.edges.len() == 0 {
            return Box::default();
        }
        let leads = &self.graph.refs.leads[&self.node];
        let candidates = leads.iter().map(|candidate| {
            let Some(candidate) = candidate else {
                return refs::Candidate::Other;
            };
            let by_key = self.next_by_key();
            let Some(dict) = candidate.keyed else {
                return refs::Candidate::At(self.next());
            };
            let entries = (dict.next)(self, candidate.leaf).downcast::<Box<dyn Entries<T>>>();
            let entries = entries.expect("a candidate has entries of its type");
            refs::Candidate::Dict(*entries, by_key)
        });
        candidates.collect()
    }
}

/// The resolvers of the references to a `T`.
struct ResolversOf<T: Stored>(Vec<ResolverOf<T>>);

struct ResolverOf<T: Stored> {
    /// Finds its source as the next input, if that is a key and not a reference.
    key: Option<fn(&mut Sources<'_>) -> FindKey>,
    /// Its place, once it has one.
    at: Option<Off<crate::memory::Node<T, Follower<T>>>>,
}

impl<T: Stored> Default for ResolversOf<T> {
    fn default() -> Self {
        ResolversOf(Vec::new())
    }
}

impl<T: Selected> Kind for ResolversOf<T> {
    fn place(&mut self, node: u32, readers: usize, layout: &mut Layout, room: &mut Room) -> Hooks {
        self.0[node as usize].at = Some(layout.place());
        room.add::<Resolver<T>>(readers);
        Hooks {
            starts: false,
            stops: false,
        }
    }

    /// It has two outputs, of two types.
    fn link(&self, node: u32, into: &mut dyn Any) {
        let at = self.0[node as usize].at;
        if let Some(into) = into.downcast_mut::<Option<Link<T>>>() {
            *into = at.map(Off::link);
        } else if let Some(into) = into.downcast_mut::<Option<Link<Name<T>>>>() {
            *into = at.map(|at| at.second());
        } else if let Some(into) = into.downcast_mut::<Option<(Link<()>, Link<()>)>>() {
            *into = at.map(Off::resolution);
        }
    }

    fn record(&self, node: u32, from: &mut Sources<'_>, readers: Heard<'_>, to: &mut Records) {
        let ResolverOf { key, at } = self.0[node as usize];
        let source = if let Some(key) = key {
            Source::Key(key(from))
        } else {
            Source::Named(from.next())
        };
        let resolver = Resolver {
            at: at.expect("every node was placed"),
            source,
            candidates: from.candidates(),
            values: readers.values,
            names: readers.names,
        };
        to.push(resolver, readers.all);
    }
}

impl Wiring {
    /// What the reference `wire` leads to, as an ordinary connection: its readers
    /// observe the endpoint that the node names (TIME-10).
    ///
    /// Panics if the wire is of another `Wiring`.
    pub fn follow<T: Selected>(&mut self, wire: Wire<Ref<T>>) -> Wire<T> {
        let source = wire.node.of(self.layout.id());
        if let Some(known) = self.graph.refs.follows.get(&source) {
            return self.wire(*known);
        }
        let candidates = self.graph.refs.results.get(&source);
        // Without any, it can only name nothing.
        let candidates = candidates.cloned().unwrap_or_default();
        let resolver = self.resolver(wire.node, candidates, None);
        let refs = &mut self.graph.refs;
        refs.follows.insert(source, resolver.node.index);
        resolver
    }

    /// `d[key]`: the entry that the key has in the dictionary, whichever that is
    /// in each cycle, and nothing while it has none (TIME-10).
    ///
    /// Panics if a wire is of another `Wiring`.
    pub fn select<K: Key, T: Selected>(&mut self, dict: Wire<Dict<K, T>>, key: Wire<K>) -> Wire<T> {
        let dict = dict.node.of(self.layout.id());
        let candidates = vec![Some(Candidate::entries::<K, T>(dict))];
        let find: fn(&mut Sources<'_>) -> FindKey = |from| refs::find_key(from.next::<K>());
        let resolver = self.resolver(key.node, candidates, Some(find));
        // It designates something from the first cycle on, if only nothing.
        self.begins.push(resolver.node.index);
        resolver
    }

    /// Leaf `nth` of `d[key]` for a dictionary whose entries have parts, as a resolver
    /// so a `ref` parameter can sample and keep that entry's leaf across key changes
    /// (FN-16, END-10, TIME-10).
    pub(crate) fn select_leaf<K: Key, P: EntryParts, T: Selected>(
        &mut self,
        (dict, key): (Wire<Dict<K, InPlace<P>>>, Wire<K>),
        nth: u32,
    ) -> Wire<T> {
        let dict = dict.node.of(self.layout.id());
        let candidates = vec![Some(Candidate::entry_leaf::<K, P, T>(dict, nth))];
        let find: fn(&mut Sources<'_>) -> FindKey = |from| refs::find_key(from.next::<K>());
        let resolver = self.resolver(key.node, candidates, Some(find));
        self.begins.push(resolver.node.index);
        resolver
    }

    fn resolver<T: Selected>(
        &mut self,
        source: NodeId,
        mut candidates: Vec<Option<Candidate>>,
        key: Option<fn(&mut Sources<'_>) -> FindKey>,
    ) -> Wire<T> {
        let source = source.of(self.layout.id());
        for candidate in &mut candidates {
            *candidate = candidate.filter(Candidate::is::<T>);
        }
        let mut edges = vec![Edge::new(source, 0)];
        for candidate in candidates.iter().flatten() {
            let marks = match candidate.keyed {
                None => 0,
                Some(_) if self.is_by_key(candidate.node) => Edge::PASSIVE | Edge::BY_KEY,
                // An entry may come or go without a value.
                Some(_) => Edge::KEYS,
            };
            edges.push(Edge::new(candidate.node, marks));
        }
        let (kind, ResolversOf(resolvers)) = self.kinds.of::<ResolversOf<T>>();
        let of_kind = resolvers.len() as u32;
        resolvers.push(ResolverOf { key, at: None });
        let wire = self.add(kind, of_kind, [0; 2], |to| {
            edges.into_iter().for_each(|edge| to.add_edge(edge));
            // TIME-2, TIME-10. A selection produces a designation itself.
            // Following a ref just completes its producer. Wiring order
            // puts this record after its inputs within their highest rank.
            if key.is_none() {
                to.rank -= 1;
            }
        });
        self.graph.refs.leads.insert(wire.node.index, candidates);
        self.graph.mark_reference(wire.node.index);
        wire
    }
}

/// Reference wiring and first delivery in the engine.
#[cfg(test)]
mod tests {
    use crate::common::refs::{FirstName, Pick, Twelfth, row, shows};
    use crate::{Driver, Instance, Next, Sched, Wiring};
    use std::sync::Arc;

    /// TIME-10, TIME-3. The start hint arrives late. This also exercises
    /// the engine's check of what woke the node.
    #[test]
    fn early_start_delivers_the_first_name() {
        let mut wiring = Wiring::new();
        let x = row(&mut wiring, "_");
        let seen = wiring.node::<FirstName>((), (x,));
        wiring.result(seen);
        let mut sched = Sched::new(100, 200);
        let mut part = Instance::start(&Arc::new(wiring.plan()), 50, &mut sched).unwrap();
        assert_eq!(sched.next(&mut part, Driver::Simulation), Next::Cycle(100));
        sched.begin(&mut part, 100).unwrap();
        part.cycle(100, &mut sched).unwrap();
        assert_eq!(part.result::<bool>().unwrap().value(), Some(&true));
        assert_eq!(sched.next(&mut part, Driver::Simulation), Next::End);
        part.end(sched.given()).unwrap();
    }

    /// TIME-10. A saved designation stays on the original source when the
    /// first pick changes. Its value ticks need only the final resolver.
    #[test]
    fn a_chain_of_distinct_candidates_only_follows_values_at_the_end() {
        for descending in [false, true] {
            crate::trial::counts();
            shows("1 _ 3", |w| {
                // Prewire all sources so each new candidate sorts either
                // before all earlier candidates or after them.
                let mut sources: Vec<_> = (0..=128)
                    .map(|i| {
                        let first = if descending { 128 } else { 0 };
                        row(w, if i == first { "1 _ 3" } else { "7" })
                    })
                    .collect();
                if descending {
                    sources.reverse();
                }
                let mut x = sources[0];
                for (i, &other) in sources[1..].iter().enumerate() {
                    let f = row(w, if i == 0 { "0 1" } else { "0" });
                    let named = w.node::<Pick>((), (f, x, other));
                    x = w.follow(named);
                }
                x
            });
            let counts = crate::trial::counts();
            assert_eq!(counts.translations, 0, "descending={descending}");
            // Initial names, one changed designation and one value tick.
            assert_eq!(counts.resolved, 128 + 1 + 1);
        }
    }

    /// TIME-10, FN-16. Inserting a middle candidate leaves the first
    /// number alone and moves the second. A single shift cannot do both.
    #[test]
    fn interleaved_candidates_keep_their_translation() {
        crate::trial::counts();
        shows("1 3", |w| {
            let first = row(w, "1");
            let middle = row(w, "2");
            let last = row(w, "3");
            let flag = row(w, "0 1");
            let named = w.node::<Pick>((), (flag, first, last));
            let either = w.follow(named);
            let keep = row(w, "0 0");
            let named = w.node::<Pick>((), (keep, either, middle));
            w.follow(named)
        });
        assert_eq!(crate::trial::counts().translations, 2);
    }

    /// TIME-10, FN-16. Check each layer before building the next, so a
    /// regression fails before allocating the exponentially many paths.
    fn diamond(wide: bool) {
        shows("42 43", |w| {
            let mut x = row(w, "42 43");
            let f = row(w, "1 0");
            for _ in 0..if wide { 9 } else { 33 } {
                let named = if wide {
                    w.node::<Twelfth>((), (x, x, x, x, x, x, x, x, x, x, x, x))
                } else {
                    w.node::<Pick>((), (f, x, x))
                };
                x = w.follow(named);
                let node = x.node().index;
                assert_eq!(w.graph.refs.leads[&node].len(), 1);
                assert_eq!(w.graph.inputs(node).len(), 2);
            }
            x
        });
    }

    #[test]
    fn binary_diamond_has_one_candidate() {
        diamond(false);
    }

    #[test]
    fn twelve_to_the_ninth_paths_need_no_u32_count() {
        assert!(12_u64.pow(9) > u64::from(u32::MAX));
        diamond(true);
    }
}
