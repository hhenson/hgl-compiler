//! What lies between a `map` and the graph of its member, where a connection is more
//! than one value: each of these is a node that the program does not write.
//!
//! ```text
//! a set that is split    Wiring::members       the dictionary of its members (MAP-2)
//! an entry with parts    Wiring::entry_parts   a connection for each part (TYPE-5)
//! a result with parts    Wiring::owned_parts   the parts as one output
//! an input given on      Wiring::owned         a copy, as an output of the member
//! nothing                Wiring::silent        an output that never has a value
//! ```
//!
//! The host itself (`map`) then knows dictionaries only, and a result is one output in
//! the member's own frame, which an entry of the `map`'s result is read from.

use std::marker::PhantomData;

use super::parts::Nth;
use super::{PartWires, Wire, Wiring};
use crate::branch::Single;
use crate::collections::DictDelta;
use crate::composite::{EntryParts, Group, InPlace};
use crate::memory::{In, Out, Stamped, Stored};
use crate::piece::{Cx, Fault, NodeDesc, Piece, Place, WithKeys};
use crate::stored::registered;
use crate::table::endpoint::{Dict, Key};
use crate::table::set::Set;
use crate::types::Value;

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

    /// The parts of the member's own entry of a dictionary whose entries have parts, each
    /// a connection that ticks as that part does (TIME-1, TIME-7). One has no value while
    /// there is no entry (MAP-8).
    pub fn entry_parts<P: EntryParts>(&mut self, entry: Wire<InPlace<P>>) -> P::Wires {
        // One node for each leaf, in the order in which `wires` takes them. Those that
        // nothing reads are left out of the plan (FN-3).
        let next = self.graph.nodes.len() as u32;
        P::follow::<P>(self, entry, &mut 0);
        let wiring = self.layout.id();
        P::wires(&mut PartWires { wiring, next })
    }

    /// A connection of any type that never ticks: what a member gives whose function has
    /// no result (MAP-10), or a graph that failed as it was wired (ERR-17).
    pub fn silent<T: Stored + Default>(&mut self) -> Wire<T> {
        self.node::<Silent<T>>((), ())
    }

    /// Adds the node that follows the leaf `nth` of the member's own entry, a `T`.
    pub(crate) fn own_leaf<P: EntryParts, T: Stored + Default + Value>(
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
        let Some(members) = set.value() else {
            out.invalidate();
            return Ok(());
        };
        let Some(delta) = set.delta() else {
            return Ok(());
        };
        let held = |key: &K| out.value().is_some_and(|dict| dict.has(key));
        let mut removed = delta.removed;
        if set.first_seen()
            && let Some(dict) = out.value()
        {
            // CTRL-2. To a graph that started in this cycle every member is new, and its
            // delta names no removal by an earlier walk.
            let keys = dict.entries().map(|(key, _)| key);
            removed.extend(keys.filter(|key| !members.has(key)));
        }
        // END-5. On a later walk of a cycle the delta still names what is there.
        let added = delta.added.into_iter().filter(|key| !held(key));
        let updated = added.map(|key| (key.clone(), key)).collect();
        out.apply(DictDelta { updated, removed }, Self::DESC.at)
    }
}

/// One leaf of the member's own entry ([`Wiring::entry_parts`]). It publishes as that
/// leaf does, so a tick of another part ends here (TIME-1).
struct OwnLeaf<P, T>(PhantomData<Follows<P, T>>);

/// Stands for the types of an entry and of one of its leaves.
type Follows<P, T> = fn((P, T)) -> (P, T);

registered! {
    [P: EntryParts, T: Stored] OwnLeaf<P, T> { Self(of) }
}

impl<P: EntryParts, T: Stored + Default + Value> Piece for OwnLeaf<P, T> {
    const DESC: &'static NodeDesc = &desc("entry part");
    type Consts = Nth;
    type In = (InPlace<P>,);
    type Out = T;

    fn init(_: &Nth) -> Result<Self, Fault> {
        Ok(OwnLeaf(PhantomData))
    }

    fn run(
        &mut self,
        nth: &Nth,
        (entry,): (In<'_, InPlace<P>>,),
        out: &mut Out<'_, T>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let mut nth = nth.0;
        let leaf = entry.value().and_then(|parts| parts.0.leaf(&mut nth));
        let leaf = leaf.map(|leaf| {
            let leaf: &Stamped<T> = leaf
                .downcast_ref()
                .expect("a leaf has the type of its wire");
            entry.part(leaf)
        });
        match leaf.and_then(|leaf| Some((leaf, leaf.value()?))) {
            Some((leaf, value)) if leaf.modified() || !out.valid() => out.write(value.clone()),
            Some(_) => {}
            None if out.valid() => out.invalidate(),
            None => {}
        }
        Ok(())
    }
}

/// The parts of a member's result as one output ([`Wiring::owned_parts`]).
struct Gathered<P>(PhantomData<fn(P) -> P>);

registered! {
    [P: EntryParts] Gathered<P> { Self(of) }
}

impl<P: EntryParts> Piece for Gathered<P> {
    const DESC: &'static NodeDesc = &desc("result");
    type Consts = ();
    type In = (Group<P>,);
    type Out = InPlace<P>;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Gathered(PhantomData))
    }

    fn run(
        &mut self,
        (): &(),
        (parts,): (P::Views<'_>,),
        out: &mut Out<'_, InPlace<P>>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        out.change_parts(P::moved(&parts));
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
