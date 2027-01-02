//! What lies between a `map` and the graph of its member, where a connection is more
//! than one value, and core's `keys`: each of these is a node that the program does not
//! write.
//!
//! ```text
//! a set that is split    Wiring::members       the dictionary of its members (MAP-2)
//! `keys(dictionary)`     Wiring::keys          the set of its keys (SET-1)
//! an entry with parts    Wiring::entry_parts   a connection for each part (TYPE-5)
//! a result with parts    Wiring::owned_parts   the parts as one output
//! an input given on      Wiring::owned         a copy, as an output of the member
//! nothing                Wiring::silent        an output that never has a value
//! ```
//!
//! The host itself (`map`) then knows dictionaries only, and a result is one output in
//! the member's own frame, which an entry of the `map`'s result is read from.

use std::any::TypeId;
use std::marker::PhantomData;

use super::parts::Nth;
use super::{PartWires, Wire, Wiring};
use crate::branch::Single;
use crate::composite::{EntryParts, InPlace};
use crate::memory::{In, Out, Stamped, Stored};
use crate::piece::{ByLeaf, Cx, Fault, NodeDesc, Piece, Place, Published, WithKeys};
use crate::stored::registered;
use crate::table::endpoint::{Dict, Key};
use crate::table::set::Set;
use crate::table::slots::Seen;
use crate::views::Edited;

/// A node of this file, for reports.
const fn desc(name: &'static str) -> NodeDesc {
    let (file, line) = (file!(), line!());
    let at = Place { file, line };
    NodeDesc { name, at }
}

impl Wiring {
    /// MAP-2. A set as the dictionary that has each member as the entry of its own
    /// key, for a [`map`](Self::map) that splits it or that is given it as its `keys`. An
    /// entry ticks as the member enters, and not where it stays.
    pub fn members<K: Key>(&mut self, set: Wire<Set<K>>) -> Wire<Dict<K, K>> {
        self.node::<Members<K>>((), (set,))
    }

    /// SET-1. The keys of a dictionary as a set, core's `keys(dictionary)`. It ticks as a key
    /// comes or goes, also one whose entry has no value (MAP-10), and not with a value.
    pub fn keys<K: Key, V: Stored>(&mut self, dict: Wire<Dict<K, V>>) -> Wire<Set<K>> {
        self.written::<KeySet<K, V>, 1, 0>((), (dict,), [dict.node()], [])
    }

    /// The parts of the member's own entry of a dictionary whose entries have parts, each
    /// a connection that ticks as that part does (TIME-1, TIME-7). One has no value while
    /// there is no entry (MAP-8).
    pub fn entry_parts<P: EntryParts>(&mut self, entry: Wire<InPlace<P>>) -> P::Wires {
        // One node for each leaf, in the order in which `wires` takes them. Those that
        // nothing reads are left out of the plan (FN-3).
        let next = self.graph.nodes.len() as u32;
        P::follow::<P>(self, entry, &mut 0);
        P::wires(&mut PartWires::of(self.layout.id(), next))
    }

    /// MAP-7: what `pass` wires for each position of a list of a fixed size, in their
    /// order. It is wiring and no node: each pass is in this graph.
    pub fn each_position<T, const N: usize>(
        &mut self,
        mut pass: impl FnMut(&mut Wiring, usize) -> T,
    ) -> [T; N] {
        std::array::from_fn(|position| pass(self, position))
    }

    /// A connection of any type that never ticks: what a member gives whose function has
    /// no result (MAP-10), a graph that failed as it was wired (ERR-17), or an input that
    /// is left out (UNIT-8). A graph has one of each type, so that equal calls which leave
    /// out the same input are one (FN-3).
    pub fn silent<T: Stored + Default>(&mut self) -> Wire<T> {
        self.shared(TypeId::of::<Silent<T>>(), (), Self::silent_input)
    }

    /// The same for an input of an `eval` whose trace gives it nothing (TST-5). Each is a
    /// connection of its own, as any two inputs are.
    pub fn silent_input<T: Stored + Default>(&mut self) -> Wire<T> {
        self.node::<Silent<T>>((), ())
    }

    /// The one such connection of this graph, for what stands beside a connection that lacks
    /// it: two equal calls that are given it stay one node (FN-3).
    pub(crate) fn shared_silent<T: Stored + Default>(&mut self) -> Wire<T> {
        self.written::<Silent<T>, 0, 0>((), (), [], [])
    }

    /// Adds the node that follows the leaf `nth` of the member's own entry, a `T`.
    pub(crate) fn own_leaf<P: EntryParts, T: Stored + Default + Clone>(
        &mut self,
        entry: Wire<InPlace<P>>,
        nth: u32,
    ) {
        self.node::<OwnLeaf<P, T>>(Nth(nth), (entry,));
    }

    /// What a member gives that has parts, each from any node: one output of its own
    /// graph, which [`map`](Self::map) asks for. Its parts tick and lose their values as
    /// those given do (TIME-7, MAP-10).
    pub fn owned_parts<P: EntryParts>(&mut self, parts: P::Wires) -> Wire<InPlace<P>> {
        self.node::<Gathered<P>>((), (parts,))
    }

    /// What a member gives, as a node of its own graph, which [`map`](Self::map) asks
    /// for: `wire` itself, or a copy of an input that the member gives on as it is.
    /// The copy loses its value where the input does (MAP-10).
    pub fn owned<T: Single>(&mut self, wire: Wire<T>) -> Wire<T> {
        let ports = self.ports();
        match ports.binary_search_by_key(&wire.node.index, |port| port.node) {
            Ok(_) => self.node::<Copied<T>>((), (wire,)),
            Err(_) => wire,
        }
    }
}

/// A set as the dictionary of its members ([`Wiring::members`]).
struct Members<K>(PhantomData<fn(K) -> K>);

registered! {
    [K: Key] Members<K> { Self(of) }
}

impl<K: Key> Piece for Members<K> {
    const DESC: &'static NodeDesc = &desc("members");
    type Consts = ();
    type In = (Set<K>,);
    type Out = Dict<K, K>;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Members(PhantomData))
    }

    fn run(
        &mut self,
        (): &(),
        (set,): (In<'_, Set<K>>,),
        out: &mut Out<'_, Dict<K, K>>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        out.follow_members(set);
        Ok(())
    }
}

/// The keys of a dictionary ([`Wiring::keys`]).
struct KeySet<K, V> {
    /// A dictionary can be replaced by another in the same place.
    seen: Seen,
    of: PhantomData<Follows<K, V>>,
}

registered! {
    [K: Key, V: Stored] KeySet<K, V> { Self { seen, of } }
}

impl<K: Key, V: Stored> Piece for KeySet<K, V> {
    const DESC: &'static NodeDesc = &desc("keys");
    type Consts = ();
    type In = (WithKeys<Dict<K, V>>,);
    type Out = Set<K>;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(KeySet {
            seen: Seen::default(),
            of: PhantomData,
        })
    }

    fn run(
        &mut self,
        (): &(),
        (dict,): (In<'_, Dict<K, V>>,),
        out: &mut Out<'_, Set<K>>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        out.follow_keys(dict, &mut self.seen);
        Ok(())
    }
}

/// One leaf of the member's own entry ([`Wiring::entry_parts`]). It publishes as that
/// leaf does, so a tick of another part ends here (TIME-1), also on another walk at the
/// same time (TIME-3).
struct OwnLeaf<P, T>(PhantomData<Follows<P, T>>);

/// Stands for the types of a node: an entry and one of its leaves, or a key and its entry.
type Follows<P, T> = fn((P, T)) -> (P, T);

registered! {
    [P: EntryParts, T: Stored] OwnLeaf<P, T> { Self(of) }
}

impl<P: EntryParts, T: Stored + Default + Clone> Piece for OwnLeaf<P, T> {
    const DESC: &'static NodeDesc = &desc("entry part");
    type Consts = Nth;
    type In = (ByLeaf<P>,);
    type Out = T;

    fn init(_: &Nth) -> Result<Self, Fault> {
        Ok(OwnLeaf(PhantomData))
    }

    fn run(
        &mut self,
        nth: &Nth,
        ((entry, edited),): ((In<'_, InPlace<P>>, Edited<'_>),),
        out: &mut Out<'_, T>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let mut nth = nth.0;
        let edited = edited.is_none_or(|leaves| leaves[nth as usize].is_some());
        let leaf = entry.value().and_then(|parts| parts.0.leaf(&mut nth));
        let leaf = leaf.map(|leaf| {
            let leaf: &Stamped<T> = leaf
                .downcast_ref()
                .expect("a leaf has the type of its wire");
            entry.part(leaf)
        });
        match leaf.and_then(|leaf| Some((leaf, leaf.value()?))) {
            Some((leaf, value)) if (edited && leaf.modified()) || !out.valid() => {
                out.write(value.clone());
            }
            Some(_) => {}
            None if out.valid() => out.invalidate(),
            None => {}
        }
        Ok(())
    }
}

/// The parts of a member's result as one output ([`Wiring::owned_parts`]). It publishes
/// those alone that were published or lost on this walk (TIME-3).
struct Gathered<P>(PhantomData<fn(P) -> P>);

registered! {
    [P: EntryParts] Gathered<P> { Self(of) }
}

impl<P: EntryParts> Piece for Gathered<P> {
    const DESC: &'static NodeDesc = &desc("result");
    type Consts = ();
    type In = (Published<P>,);
    type Out = InPlace<P>;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Gathered(PhantomData))
    }

    fn run(
        &mut self,
        (): &(),
        (change,): (P::Change,),
        out: &mut Out<'_, InPlace<P>>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        out.change_parts(change, cx);
        Ok(())
    }
}

/// A node that is never due ([`Wiring::silent`]).
struct Silent<T>(PhantomData<fn(T) -> T>);

registered! {
    [T: Stored] Silent<T> { Self(of) }
}

impl<T: Stored + Default> Piece for Silent<T> {
    const DESC: &'static NodeDesc = &desc("silent");
    type Consts = ();
    type In = ();
    type Out = T;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Silent(PhantomData))
    }

    fn run(&mut self, (): &(), (): (), _: &mut Out<'_, T>, _: &mut Cx<'_>) -> Result<(), Fault> {
        Ok(())
    }
}

/// Gives on what its input holds ([`Wiring::owned`]), and nothing while that is
/// invalid, as an entry is whose dictionary lacks the key (MAP-8).
struct Copied<T>(PhantomData<fn(T) -> T>);

registered! {
    [T: Stored] Copied<T> { Self(of) }
}

impl<T: Single> Piece for Copied<T> {
    const DESC: &'static NodeDesc = &desc("copied");
    type Consts = ();
    type In = (WithKeys<T>,);
    type Out = T;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Copied(PhantomData))
    }

    fn run(
        &mut self,
        (): &(),
        (input,): (In<'_, T>,),
        out: &mut Out<'_, T>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        // A collection is copied whole where the copy holds nothing of it yet.
        let whole = input.first_seen() || !out.valid();
        T::copy(input, input.modified(), whole, out);
        Ok(())
    }
}
