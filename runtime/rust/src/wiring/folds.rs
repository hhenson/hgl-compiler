//! The wiring of a `reduce` whose steps are graphs, and of one over a list of a fixed
//! size (RED-2, RED-3, RED-5, RED-9).
//!
//! - Over a dictionary one host has all the steps ([`crate::fold`]), since their number
//!   changes while the program runs.
//! - Over a list of a fixed size each step is a selection of its own in the graph
//!   around, as core writes it (RED-9).

use std::any::TypeId;
use std::cell::Cell;
use std::collections::HashSet;
use std::marker::PhantomData;

use super::reduce::REDUCE;
use super::{Edge, Heard, HostPlace, Hosts, PendingHost, Sources, Wire, Wiring};
use crate::branch::{BranchWires, Single};
use crate::fold::{Host, State};
use crate::memory::{Records, Stored};
use crate::stored::registered;
use crate::table::endpoint::{Dict, Key};
use crate::{Cx, Fault, In, NodeDesc, Out, Piece};

/// In place of the type of a member's key: a step has none.
struct NoKey;

impl Wiring {
    /// Tree reduction over the values of a dictionary (RED-1 to RED-4), where the
    /// function is a graph or a node. `step` wires it once, for all steps: it is given
    /// the wires of the two sides and gives that of the result. It takes other values of
    /// this graph with [`outer`](Self::outer). The function is associative and
    /// commutative, and `zero` counts only while no member is valid (RED-6).
    pub fn reduce_graph<K: Key, V: Single + Clone>(
        &mut self,
        desc: &'static NodeDesc,
        items: Wire<Dict<K, V>>,
        zero: Option<Wire<V>>,
        step: impl FnOnce(&mut Wiring, Wire<V>, Wire<V>) -> Wire<V>,
    ) -> Wire<V> {
        // As the members of a `map`, so that an input that no node of a step hears of
        // does not wake the host (TIME-3).
        let mut child = self.child(Some(TypeId::of::<NoKey>()));
        let (left, right) = child.sides(items);
        let result = step(&mut child, left, right);
        // A side or a connection that is given on as it is (FN-3).
        let result = child.owned(result);
        self.finish_child(&mut child);
        child.result(result);

        let rank = self.child_rank(&child);
        let taken: Vec<_> = child.taken().collect();
        let (mut edges, uses) = child.edges_around(2, |port| self.is_by_key(port));
        // The record reads these after the ports.
        let own = [Some(items.node), zero.map(|zero| zero.node)];
        let own = own.into_iter().flatten();
        edges.extend(own.map(|node| Edge::new(node.of(self.layout.id()), 0)));
        // TIME-2.3, FN-3: the host depends on what the steps take and do not read too.
        let mut seen: HashSet<u32> = edges.iter().map(|edge| edge.node()).collect();
        edges.extend(taken.into_iter().filter(|input| seen.insert(input.node())));
        let (kind, Hosts(hosts)) = self.kinds.of::<Hosts<Pending<K, V>>>();
        let of_kind = hosts.len() as u32;
        hosts.push(Pending {
            desc,
            zero: zero.is_some(),
            child: Cell::new(Some(child)),
            place: HostPlace::new(uses.stops),
            of: PhantomData,
        });
        let host = self.host(kind, of_kind, edges, uses);
        let node = &mut self.graph.nodes[host.node.index as usize];
        node.rank = node.rank.max(rank);
        host
    }

    /// The tree form over a list of a fixed size (RED-3): the members in the order of
    /// their positions, from the first that is valid. `zero` counts only while none is
    /// (RED-2, RED-6), and may never have a value. `step` wires the function for two
    /// connections of this graph, once for each position after the first.
    pub fn reduce_fixed<V: Stored>(
        &mut self,
        desc: &'static NodeDesc,
        items: &[Wire<V>],
        zero: Wire<V>,
        mut step: impl FnMut(&mut Wiring, Wire<V>, Wire<V>) -> Wire<V>,
    ) -> Wire<V>
    where
        Wire<V>: BranchWires,
    {
        let Some((&first, rest)) = items.split_first() else {
            return zero;
        };
        let (mut all, mut any) = (first, self.node::<Present<V>>((), (first,)));
        for &item in rest {
            let side = self.node::<Side<V>>((), (all, item));
            all = self.switch(desc, side, |cases| {
                cases.case(BOTH, |wiring| {
                    let (left, right) = (wiring.outer(all), wiring.outer(item));
                    step(wiring, left, right)
                });
                cases.case(LEFT, |wiring| wiring.outer(all));
                cases.case(RIGHT, |wiring| wiring.outer(item));
            });
            any = self.node::<Either<V>>((), (any, item));
        }
        let any = self.node::<Held<V>>((), (any, zero));
        self.if_else(
            desc,
            any,
            |wiring| wiring.outer(all),
            |wiring| wiring.outer(zero),
        )
    }

    /// The ordered form over a list of a fixed size (RED-5): from `zero`, each valid
    /// member in the order of the positions. Without a valid `zero` there is no result.
    pub fn reduce_fixed_ordered<L: Stored, R: Stored>(
        &mut self,
        desc: &'static NodeDesc,
        items: &[Wire<R>],
        zero: Wire<L>,
        mut step: impl FnMut(&mut Wiring, Wire<L>, Wire<R>) -> Wire<L>,
    ) -> Wire<L>
    where
        Wire<L>: BranchWires,
    {
        let mut all = zero;
        for &item in items {
            let ready = self.node::<Ready<L, R>>((), (all, item));
            all = self.if_else(
                desc,
                ready,
                |wiring| {
                    let (left, right) = (wiring.outer(all), wiring.outer(item));
                    step(wiring, left, right)
                },
                |wiring| wiring.outer(all),
            );
        }
        all
    }

    /// TYPE-14: a connection of a `T` where one of a `T?` is taken. It is never null.
    pub fn nullable<T: Stored + Clone + Default>(&mut self, wire: Wire<T>) -> Wire<Option<T>> {
        self.node::<Widened<T>>((), (wire,))
    }

    /// The value of a connection that can be null. A null leaves it without one, as a loss
    /// does: a `zero` that is null counts as none given (RED-8), and what a test proved to
    /// be there is gone once it is not (ERR-12). Two of one connection are one node (FN-3).
    pub fn present<T: Stored + Clone + Default>(&mut self, wire: Wire<Option<T>>) -> Wire<T> {
        self.value_call::<Payload<T>, _, _>("present", (), (wire,), [wire.node], ())
    }
}

/// A host waiting for the graph around to place its inputs.
struct Pending<K, V> {
    desc: &'static NodeDesc,
    /// Whether a `zero` follows the dictionary among the inputs.
    zero: bool,
    child: Cell<Option<Wiring>>,
    place: HostPlace<V, State<V>>,
    /// The type of the keys.
    of: PhantomData<fn(K) -> K>,
}

impl<K: Key, V: Stored + Clone + Default> PendingHost for Pending<K, V> {
    type Output = V;
    type State = State<V>;
    type Record = Host<K, V>;

    fn place(&mut self) -> &mut HostPlace<V, State<V>> {
        &mut self.place
    }

    fn placed(&self) -> &HostPlace<V, State<V>> {
        &self.place
    }

    fn record(&self, from: &mut Sources<'_>, readers: Heard<'_>, to: &mut Records) {
        let mut child = self.child.take().expect("a node has one record");
        // In the order of the connections.
        let ports = child.step_ports(from);
        let items = from.next::<Dict<K, V>>();
        let zero = self.zero.then(|| from.next::<V>());
        let plan = child.plan();
        let result = plan.result::<V>().expect("a step has a result");
        let host = Host::<K, V> {
            desc: self.desc,
            at: self.place.at(),
            items,
            zero,
            plan,
            ports,
            result,
        };
        to.push(host, readers.all);
    }
}

/// What a step of the tree form has (RED-2). The labels of its selection.
const BOTH: i64 = 0;
/// What is accumulated alone.
const LEFT: i64 = 1;
/// The member alone, or neither.
const RIGHT: i64 = 2;

/// Writes a node that says something of its inputs each time one of them ticks or loses
/// its value, as the nodes of core's own `reduce` do.
macro_rules! says {
    ($($(#[$doc:meta])* $name:ident<$($of:ident),*>: ($($input:ident: $ty:ty),*) -> $out:ty = $says:expr;)*) => {$(
        $(#[$doc])*
        struct $name<$($of),*>(PhantomData<fn(($($of,)*)) -> ($($of,)*)>);

        registered! {
            [$($of: Stored),*] $name<$($of),*> { Self(of) }
        }

        impl<$($of: Stored),*> Piece for $name<$($of),*> {
            const DESC: &'static NodeDesc = REDUCE;
            type Consts = ();
            type In = ($($ty,)*);
            type Out = $out;

            fn init((): &()) -> Result<Self, Fault> {
                Ok(Self(PhantomData))
            }

            fn run(
                &mut self,
                (): &(),
                ($($input,)*): ($(In<'_, $ty>,)*),
                out: &mut Out<'_, $out>,
                _: &mut Cx<'_>,
            ) -> Result<(), Fault> {
                out.write($says);
                Ok(())
            }
        }
    )*};
}

says! {
    /// Whether the first member is valid.
    Present<V>: (first: V) -> bool = first.valid();
    /// Whether a member up to this one is.
    Either<V>: (before: bool, member: V) -> bool =
        before.value() == Some(&true) || member.valid();
    /// The same at the end. The `zero` wakes it where no member ever had a value.
    Held<V>: (any: bool, _zero: V) -> bool = any.value() == Some(&true);
    /// Which sides of a step of the tree have a value.
    Side<V>: (left: V, right: V) -> i64 = match (left.valid(), right.valid()) {
        (true, true) => BOTH,
        (true, false) => LEFT,
        (false, _) => RIGHT,
    };
    /// Whether a step of the ordered form runs.
    Ready<L, R>: (left: L, right: R) -> bool = left.valid() && right.valid();
}

/// See [`Wiring::nullable`].
struct Widened<T>(PhantomData<fn(T) -> T>);

/// See [`Wiring::present`].
struct Payload<T>(PhantomData<fn(T) -> T>);

registered! {
    [T: Stored] Widened<T> { Self(of) }
}
registered! {
    [T: Stored] Payload<T> { Self(of) }
}

impl<T: Stored + Clone + Default> Piece for Widened<T> {
    const DESC: &'static NodeDesc = REDUCE;
    type Consts = ();
    type In = (T,);
    type Out = Option<T>;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Self(PhantomData))
    }

    fn run(
        &mut self,
        (): &(),
        (value,): (In<'_, T>,),
        out: &mut Out<'_, Option<T>>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        match value.value() {
            Some(value) => out.write(Some(value.clone())),
            None => out.invalidate(),
        }
        Ok(())
    }
}

impl<T: Stored + Clone + Default> Piece for Payload<T> {
    const DESC: &'static NodeDesc = REDUCE;
    type Consts = ();
    type In = (Option<T>,);
    type Out = T;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Self(PhantomData))
    }

    fn run(
        &mut self,
        (): &(),
        (value,): (In<'_, Option<T>>,),
        out: &mut Out<'_, T>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        match value.value() {
            Some(Some(value)) => out.write(value.clone()),
            Some(None) | None => out.invalidate(),
        }
        Ok(())
    }
}
