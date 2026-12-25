//! What the engine asks of a node, and what it hears back. Both are the
//! engine's own: generated code sees neither.

use crate::memory::{Frame, Start};
use crate::piece::{Cx, Fault, NodeDesc};
use crate::views::Time;
use crate::wakes::Found;

/// What a record is called to do. A frame is always one of its own plan.
pub(crate) enum Job<'a, 'r> {
    /// Make the node's struct.
    Init(&'a mut Start),
    /// Call its `start`.
    Start(&'a mut Frame, &'a mut Cx<'r>),
    /// Evaluate it.
    Run(&'a mut Frame, &'a mut Cx<'r>),
    /// Call its `stop`.
    Stop(&'a mut Frame, &'a mut Cx<'r>),
    /// Compare its wake with a hint for that time.
    Find(&'a mut Frame, Time, &'a mut Found),
    /// Say which node it is.
    Describe(&'a mut Option<&'static NodeDesc>),
}

/// The answer of a node.
///
/// A `match` on it names every case, with no `_`: a `mesh` will add one, for
/// a node that waits for another member (#3022).
pub(crate) enum Flow<'p> {
    /// It is done, and there is nothing to tell its readers.
    Idle,
    /// It was evaluated, and its output was published or lost its value. These
    /// readers are now due.
    Ran(&'p [u32]),
    /// It failed.
    Fail(Fault, &'static NodeDesc),
}
