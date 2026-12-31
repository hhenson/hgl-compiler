//! The parts of a composite output as connections of their own (TYPE-5).
//!
//! A part has a number among the nodes, so that it is given on, compared and
//! read as any connection is. It gets no record, no place and no `seq`: the plan
//! counts its readers as those of the node that gives it, and its link leads
//! into the output of that node.

use std::num::NonZeroU32;

use super::{Edge, NodeId, Wire, Wired, Wiring};
use crate::composite::{InPlace, Placed};
use crate::memory::LayoutId;

/// The connections of one output's leaves, in order. It is `pub` only because
/// [`Placed`] names it.
pub struct PartWires {
    wiring: LayoutId,
    next: u32,
}

impl PartWires {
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
