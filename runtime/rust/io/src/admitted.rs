//! A graph source for hand-wired runs whose owner handles completions
//! between turns. Only a graph walk can publish the loop's pending batch.

use crate::{Completion, Inbox};
use hgl_engine::{Cx, Fault, NodeDesc, NodeId, Out, Piece, Place, Wiring, stored};
use std::sync::{Arc, Mutex};

/// Completions that have crossed the graph's input boundary (CSVC-1).
#[derive(Clone, Default)]
pub struct Admitted(Arc<Mutex<Vec<Completion>>>);

impl Admitted {
    /// Add a source to this graph. Give its node and inbox to [crate::Loop]
    /// and keep the third result to collect admitted batches.
    pub fn wire(wiring: &mut Wiring) -> (NodeId, Inbox, Self) {
        let inbox = Inbox::default();
        let admitted = Self::default();
        let source = wiring.node::<Source>(Box::new((inbox.clone(), admitted.clone())), ());
        (source.node(), inbox, admitted)
    }

    /// Take all completions delivered since the previous call.
    pub fn take(&self) -> Vec<Completion> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

stored! { struct Source {} }

impl Piece for Source {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "tcp",
        at: Place {
            file: "admitted",
            line: 1,
        },
    };
    const SINK: bool = true;
    type Consts = Box<(Inbox, Admitted)>;
    type In = ();
    type Out = ();

    fn init(_: &Self::Consts) -> Result<Self, Fault> {
        Ok(Self {})
    }

    fn run(
        &mut self,
        c: &Self::Consts,
        (): (),
        _: &mut Out<'_, ()>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let (inbox, admitted) = c.as_ref();
        let batch = inbox.take();
        admitted.0.lock().unwrap().extend(batch);
        Ok(())
    }
}
