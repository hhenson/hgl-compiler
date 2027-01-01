//! A connection of a `T` seen as one of a `T?` (TYPE-14).
//!
//! A null is a value that a connection publishes, and a connection that has published
//! nothing has no value (TYPE-15). So the `Option` that is carried says the one, and the
//! stamp of the output the other, and neither stands for both.

use std::marker::PhantomData;

use super::{Wire, Wiring};
use crate::memory::{In, Out, Stored};
use crate::piece::{Cx, Fault, NodeDesc, Piece, Place};
use crate::stored::registered;

impl Wiring {
    /// The publications of `of` as those of a nullable, none of them null. Two of one
    /// connection are one (FN-3).
    ///
    /// Panics if the wire is of another `Wiring`.
    pub fn nullable<T: Stored + Default + Clone>(&mut self, of: Wire<T>) -> Wire<Option<T>> {
        let given = self.value_call::<Present<T>, _, 1>("nullable", (), (of,), [of.node], ());
        // TIME-2. It is no step of the program, so its readers are one above the node
        // that gives the value, as those of `of` are.
        let rank = self.graph.nodes[of.node.index as usize].rank;
        self.graph.nodes[given.node.index as usize].rank = rank;
        given
    }
}

/// Gives each value of its input as one that is there.
struct Present<T> {
    of: PhantomData<fn(T) -> T>,
}

registered! {
    [T: Stored] Present<T> { Self { of } }
}

impl<T: Stored + Default + Clone> Piece for Present<T> {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "nullable",
        at: Place {
            file: file!(),
            line: line!(),
        },
    };
    type Consts = ();
    type In = (T,);
    type Out = Option<T>;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Present { of: PhantomData })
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
