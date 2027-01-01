//! A connection of any type as a branch takes it from the graph around (CTRL-7).
//!
//! That of a composite is one of each part, and all of them come in: which part the
//! branch reads makes no difference to when the selection runs (TIME-2).

use super::{NodeId, Wire, Wiring};
use crate::composite::Both;
use crate::memory::Stored;
use crate::shape::StructWire;

/// How a connection comes into a branch. It is `pub` only because [`Connection`]
/// names it.
#[derive(Clone, Copy)]
pub enum Bring {
    /// As [`Wiring::outer`] does.
    Outer,
    /// As [`Wiring::held`] does.
    Held,
    /// It does not come in: its signal stands in its place, for [`Wiring::signal`].
    Signal,
}

impl Bring {
    /// The wire inside that gives the `T` of the one outside.
    pub(crate) fn wire<T: Stored>(self, wiring: &mut Wiring, node: NodeId) -> NodeId {
        let wire = Wire::<T>::of_node(node);
        match self {
            Bring::Outer => wiring.outer(wire).node,
            Bring::Held => wiring.held(wire).node,
            Bring::Signal => wiring.ticked(wire).node,
        }
    }
}

/// What generated code has for a connection: a wire, a [`StructWire`], or the
/// connections of the parts of a tuple or of a list of a fixed length.
pub trait Connection: Sized {
    /// The same connection inside a branch.
    #[doc(hidden)]
    fn bring(&self, wiring: &mut Wiring, how: Bring) -> Self;
    /// The node of each part.
    #[doc(hidden)]
    fn nodes(&self, each: &mut dyn FnMut(NodeId));
}

impl<T: Stored> Connection for Wire<T> {
    fn bring(&self, wiring: &mut Wiring, how: Bring) -> Self {
        Wire::of_node(how.wire::<T>(wiring, self.node))
    }

    fn nodes(&self, each: &mut dyn FnMut(NodeId)) {
        each(self.node);
    }
}

impl Connection for StructWire {
    fn bring(&self, wiring: &mut Wiring, how: Bring) -> Self {
        self.brought(wiring, how)
    }

    fn nodes(&self, each: &mut dyn FnMut(NodeId)) {
        self.each_node(each);
    }
}

/// The end of the parts.
impl Connection for () {
    fn bring(&self, _: &mut Wiring, _: Bring) -> Self {}

    fn nodes(&self, _: &mut dyn FnMut(NodeId)) {}
}

impl<A: Connection, B: Connection> Connection for Both<A, B> {
    fn bring(&self, wiring: &mut Wiring, how: Bring) -> Self {
        Both {
            first: self.first.bring(wiring, how),
            rest: self.rest.bring(wiring, how),
        }
    }

    fn nodes(&self, each: &mut dyn FnMut(NodeId)) {
        self.first.nodes(each);
        self.rest.nodes(each);
    }
}

impl<C: Connection, const N: usize> Connection for [C; N] {
    fn bring(&self, wiring: &mut Wiring, how: Bring) -> Self {
        std::array::from_fn(|nth| self[nth].bring(wiring, how))
    }

    fn nodes(&self, each: &mut dyn FnMut(NodeId)) {
        self.iter().for_each(|part| part.nodes(each));
    }
}

impl Wiring {
    /// [`outer`](Self::outer) for a connection that may have parts: each comes in.
    pub fn outer_whole<C: Connection>(&mut self, of: &C) -> C {
        of.bring(self, Bring::Outer)
    }

    /// [`held`](Self::held) for such a connection.
    pub fn held_whole<C: Connection>(&mut self, of: &C) -> C {
        of.bring(self, Bring::Held)
    }

    /// [`reads`](Self::reads) for such a connection.
    pub fn reads_whole<C: Connection>(&mut self, of: &C) {
        of.nodes(&mut |node| self.take(node.of(self.layout.id())));
    }
}
