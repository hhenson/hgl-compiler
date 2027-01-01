//! The parts of a composite output as connections of their own (TYPE-5).
//!
//! A part has a number among the nodes, so that it is given on, compared and
//! read as any connection is. It gets no record, no place and no `seq`: the plan
//! keeps its readers together in the record of its producer, and its link leads
//! into the output of that node.
//!
//! The parts of an entry of a dictionary change apart, so each that is read is
//! followed by a node of its own ([`EntryLeaf`]), whose readers wake for it alone. The
//! parts of what a branch gives do so too ([`PartLeaf`]).

use std::any::Any;
use std::marker::PhantomData;
use std::num::NonZeroU32;

use super::{Edge, NodeId, Wire, Wired, Wiring};
use crate::activity::Activity;
use crate::beyond::{self, Endpoint, EntryPart};
use crate::composite::{EntryParts, InPlace, Placed};
use crate::memory::{In, LayoutId, Link, NEVER, Out, Stamped, Stored};
use crate::piece::{Cx, Fault, NodeDesc, Piece, Place};
use crate::stored::registered;
use crate::table::EntryId;
use crate::table::endpoint::{Dict, Key};

/// The connections of one output's leaves, in order. It is `pub` only because
/// [`Placed`] names it.
pub struct PartWires {
    wiring: LayoutId,
    next: u32,
}

impl PartWires {
    /// Those of the nodes from `next` on, one for each leaf.
    pub(super) fn of(wiring: LayoutId, next: u32) -> Self {
        PartWires { wiring, next }
    }

    /// The next leaf, which the caller knows to hold a `T`.
    pub(crate) fn next<T>(&mut self) -> Wire<T> {
        let index = self.next;
        self.next += 1;
        Wire::of_node(NodeId {
            wiring: self.wiring,
            index,
        })
    }
}

impl Wiring {
    /// The parts of the output `whole`, each a connection of its own. They are
    /// the same ones each time, so equal calls on them are one node (FN-3).
    ///
    /// Panics if the wire is of another `Wiring`. It has to come from a node of
    /// this graph: one from a graph around it is taken apart there.
    pub fn parts<P: Placed>(&mut self, whole: Wire<InPlace<P>>) -> P::Wires {
        let wiring = self.layout.id();
        let giver = whole.node.of(wiring);
        let first = if let Some(first) = self.parts.get(&giver) {
            *first
        } else {
            let first = self.graph.nodes.len() as u32;
            for nth in 1..=P::LEAVES {
                self.part(giver, NonZeroU32::new(nth));
            }
            self.parts.insert(giver, first);
            first
        };
        P::wires(&mut PartWires {
            wiring,
            next: first,
        })
    }

    /// `d[key]` for a dictionary whose entries have parts: each part of the entry that
    /// the key has, whichever that is in each cycle, as a connection. One has no value
    /// while there is no such entry, or none in it (TIME-10, END-8). It ticks as that
    /// part does, and with what it holds where the key names another entry.
    ///
    /// Panics if a wire is of another `Wiring`.
    pub fn select_parts<K: Key, P: EntryParts>(
        &mut self,
        dict: Wire<Dict<K, InPlace<P>>>,
        key: Wire<K>,
    ) -> P::Wires {
        // One node for each leaf, in the order in which `wires` takes them. Those that
        // nothing reads are left out of the plan (FN-3).
        let next = self.graph.nodes.len() as u32;
        P::select::<K, P>(self, (dict, key), &mut 0);
        let wiring = self.layout.id();
        P::wires(&mut PartWires { wiring, next })
    }

    /// Adds the node that follows the leaf `nth` of an entry, a `T`.
    pub(crate) fn entry_leaf<K: Key, P: EntryParts, T: Stored + Default + Clone>(
        &mut self,
        on: (Wire<Dict<K, InPlace<P>>>, Wire<K>),
        nth: u32,
    ) {
        self.node::<EntryLeaf<K, P, T>>(Nth(nth), on);
    }

    /// TIME-3. The branch host records changed leaf offsets on later walks but
    /// leaves `cx.parts` unset, so `notify` wakes every leaf's reader list.
    /// `PartLeaf` filters those wakes before they reach this leaf's consumers.
    /// The host of a `capture` sets it, so only the leaves that changed are woken.
    pub(crate) fn follow_part<T: Stored + Default + Clone>(&mut self, part: Wire<T>) -> Wire<T> {
        let leaf = self.node::<PartLeaf<T>>((), (part,));
        // TIME-2. It is no step of the program: its readers are one above the node that
        // gives the part, as those of `part` are. It was wired after that one, so it runs
        // later inside the rank.
        let rank = self.graph.nodes[part.node.index as usize].rank;
        self.graph.nodes[leaf.node.index as usize].rank = rank;
        leaf
    }

    /// Adds the leaf `nth` of what `giver` gives.
    fn part(&mut self, giver: u32, nth: Option<NonZeroU32>) {
        let Wired { kind, of_kind, .. } = self.graph.nodes[giver as usize];
        let part: Wire<()> = self.add(kind, of_kind, [0; 2], |to| {
            to.add_edge(Edge::new(giver, 0));
            // TIME-2. Its readers are one above the node itself.
            to.rank -= 1;
        });
        self.graph.nodes[part.node.index as usize].part = nth;
        self.graph.parts.push(part.node.index);
    }
}

/// The number of a leaf among those of its entry.
pub(super) struct Nth(pub(super) u32);

registered! {
    [] Nth { Self(nth) }
}

/// Stands for the types of a dictionary's keys, its entries and one of their leaves.
type Follows<K, P, T> = fn((K, P, T)) -> (K, P, T);

/// One leaf of the entry that a key has. It publishes as that leaf does, so a tick of
/// another part or of another entry ends here (TIME-1, TIME-10).
struct EntryLeaf<K, P, T> {
    /// The entry that it followed last.
    had: Option<EntryId>,
    seen: crate::table::slots::Seen,
    of: PhantomData<Follows<K, P, T>>,
}

registered! {
    [K: Key, P: EntryParts, T: Stored] EntryLeaf<K, P, T> { Self { had, seen, of } }
}

impl<K: Key, P: EntryParts, T: Stored + Default + Clone> Piece for EntryLeaf<K, P, T> {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "entry part",
        at: Place {
            file: file!(),
            line: line!(),
        },
    };
    type Consts = Nth;
    type In = (Dict<K, InPlace<P>>, K);
    type Out = T;

    fn init(_: &Nth) -> Result<Self, Fault> {
        Ok(EntryLeaf {
            had: None,
            seen: Default::default(),
            of: PhantomData,
        })
    }

    fn run(
        &mut self,
        nth: &Nth,
        (dict, key): (In<'_, Dict<K, InPlace<P>>>, In<'_, K>),
        out: &mut Out<'_, T>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let entry = key.value().and_then(|key| dict.designated(key));
        let now = entry.map(|(entry, _)| entry);
        let moved = std::mem::replace(&mut self.had, now) != now;
        // TIME-3, TIME-10. A key tick can re-read the same evaluation.
        // A different evaluation at this time can publish a sibling alone.
        let published = dict.value().is_some_and(|dict| {
            let current = dict.slots().stamp();
            let fresh = std::mem::replace(&mut self.seen, current) != current;
            fresh && now.is_some_and(|entry| dict.touched_leaf(entry, nth.0))
        });
        let leaf = entry.and_then(|(_, parts)| parts?.leaf(nth.0));
        let leaf: Option<&Stamped<T>> = leaf.map(|leaf| {
            leaf.downcast_ref()
                .expect("a leaf has the type of its wire")
        });
        match leaf.filter(|leaf| leaf.stamp() > NEVER) {
            // CTRL-13. An endpoint that is new to the readers ticks with what it holds.
            Some(leaf) if moved || (published && leaf.stamp() == cx.now()) || !out.valid() => {
                out.write(leaf.inside().clone());
            }
            Some(_) => {}
            None if out.valid() => out.invalidate(),
            None => {}
        }
        Ok(())
    }

    fn beyond(
        &self,
        nth: &Nth,
        (dict, _): &(Link<Dict<K, InPlace<P>>>, Link<K>),
        into: &mut dyn Any,
    ) {
        if let Some(entry) = self.had {
            let (dict, nth) = (*dict, nth.0);
            beyond::tell::<T>(Some(Box::new(EntryPart { dict, entry, nth })), into);
        }
    }
}

/// One part of an output whose parts change apart. The engine asks before the body
/// whether this part woke it, as for a node that switches its input, and drops what
/// another part did (TIME-3).
struct PartLeaf<T> {
    activity: Activity,
    of: PhantomData<fn(T) -> T>,
}

registered! {
    [T: Stored] PartLeaf<T> { Self { activity, of } }
}

impl<T: Stored + Default + Clone> Piece for PartLeaf<T> {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "part",
        at: Place {
            file: file!(),
            line: line!(),
        },
    };
    const SWITCHED: u64 = 1;
    type Consts = ();
    type In = (T,);
    type Out = T;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(PartLeaf {
            activity: Activity::new(),
            of: PhantomData,
        })
    }

    fn run(
        &mut self,
        (): &(),
        (part,): (In<'_, T>,),
        out: &mut Out<'_, T>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        match part.value() {
            Some(value) => out.write(value.clone()),
            None => out.invalidate(),
        }
        Ok(())
    }

    fn activity(&mut self) -> Option<&mut Activity> {
        Some(&mut self.activity)
    }

    fn beyond(&self, (): &(), (part,): &(Link<T>,), into: &mut dyn Any) {
        beyond::tell(part.again(), into);
    }
}
