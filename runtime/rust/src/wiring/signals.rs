//! A connection seen as a `signal`: that it ticked, and nothing of what it holds
//! (TYPE-12).
//!
//! ```text
//! Wire<T>                     --[Ticked<T>]--> Wire<Signal>
//! a struct, a tuple, a list   --[Ticked for each part, Joined in pairs]--> Wire<Signal>
//! ```
//!
//! These nodes are no steps of the program: in HGL a `signal` is the connection itself.
//! So each has the rank of what it reads, and a reader of the signal stands where a reader
//! of the connection would (TIME-2).

use std::any::TypeId;
use std::marker::PhantomData;

use super::{Bring, Connection, Wire, Wiring};
use crate::memory::Stored;
use crate::stored::registered;
use crate::{Cx, Fault, In, NodeDesc, Out, Piece, Place};

/// What a connection of a `signal` carries: nothing. Only its stamp says something.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Signal;

registered! {
    [] Signal { Self }
}

impl Wiring {
    /// TYPE-12: the connection `of` as a `signal`. It ticks in each cycle in which `of`
    /// does, with an equal value too, and where a branch samples it (CTRL-2). It is valid
    /// while `of` is. A connection with parts ticks as any of them does, and is valid while
    /// one of them is. A `signal` stays the connection that it is.
    ///
    /// Two of one connection are one node (FN-3). Panics if a wire is of another `Wiring`.
    pub fn signal<C: Connection>(&mut self, of: &C) -> Wire<Signal> {
        let mut parts = Vec::new();
        // In place of each part of this copy stands its signal, whatever type the place
        // has. Only the nodes of it are read.
        of.bring(self, Bring::Signal)
            .nodes(&mut |node| parts.push(Wire::<Signal>::of_node(node)));
        // In pairs, so that a tick of one part of many passes few nodes.
        while parts.len() > 1 {
            let pairs = parts.chunks(2).map(|pair| match *pair {
                [one, other] => self.joined(one, other),
                _ => pair[0],
            });
            parts = pairs.collect();
        }
        // A struct that is not there has no part, and never ticks (TIME-9a.1).
        parts.pop().unwrap_or_else(|| self.silent())
    }

    /// The signal of one wire.
    pub(super) fn ticked<T: Stored>(&mut self, of: Wire<T>) -> Wire<Signal> {
        if TypeId::of::<T>() == TypeId::of::<Signal>() {
            return Wire::of_node(of.node);
        }
        let signal = self.value_call::<Ticked<T>, _, _>("signal", (), (of,), [of.node], ());
        self.beside(signal, &[of.node.index])
    }

    fn joined(&mut self, one: Wire<Signal>, other: Wire<Signal>) -> Wire<Signal> {
        let nodes = [one.node, other.node];
        let signal = self.value_call::<Joined, _, _>("signal", (), (one, other), nodes, ());
        self.beside(signal, &nodes.map(|node| node.index))
    }

    /// TIME-2. Gives `signal` the rank of the highest of the nodes `of`, which it reads. It
    /// was wired after them, so it runs later inside the rank.
    fn beside(&mut self, signal: Wire<Signal>, of: &[u32]) -> Wire<Signal> {
        let ranks = of.iter().map(|&node| self.graph.nodes[node as usize].rank);
        let rank = ranks.max().unwrap_or(0);
        self.graph.nodes[signal.node.index as usize].rank = rank;
        signal
    }
}

/// What a report would say of these nodes, which cannot fail.
const SIGNAL: &NodeDesc = &NodeDesc {
    name: "signal",
    at: Place {
        file: file!(),
        line: line!(),
    },
};

/// See [`Wiring::ticked`].
struct Ticked<T>(PhantomData<fn(T) -> T>);

registered! {
    [T: Stored] Ticked<T> { Self(of) }
}

impl<T: Stored> Piece for Ticked<T> {
    const DESC: &'static NodeDesc = SIGNAL;
    type Consts = ();
    type In = (T,);
    type Out = Signal;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Self(PhantomData))
    }

    fn run(
        &mut self,
        (): &(),
        (of,): (In<'_, T>,),
        out: &mut Out<'_, Signal>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        tell(of.modified(), of.valid(), out);
        Ok(())
    }
}

/// The signal of two parts.
struct Joined;

registered! {
    [] Joined { Self }
}

impl Piece for Joined {
    const DESC: &'static NodeDesc = SIGNAL;
    type Consts = ();
    type In = (Signal, Signal);
    type Out = Signal;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Self)
    }

    fn run(
        &mut self,
        (): &(),
        (one, other): (In<'_, Signal>, In<'_, Signal>),
        out: &mut Out<'_, Signal>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        tell(
            one.modified() || other.modified(),
            one.valid() || other.valid(),
            out,
        );
        Ok(())
    }
}

/// END-4. A loss is no tick. One part that loses its value leaves the whole valid while
/// another has one.
fn tell(ticked: bool, valid: bool, out: &mut Out<'_, Signal>) {
    if ticked {
        out.write(Signal);
    } else if !valid {
        out.invalidate();
    }
}
