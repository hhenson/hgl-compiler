//! What the engine asks of a node, and what it hears back. Both are the
//! engine's own: generated code sees neither.

use std::any::Any;

use crate::failure::Failure;
use crate::keep::Kept;
use crate::memory::{FrameMut, Start};
use crate::mesh::Way;
use crate::piece::{Cx, NodeDesc};
use crate::views::Time;
use crate::wakes::Found;

/// What a record is called to do. A frame is always one of its own plan.
pub(crate) enum Job<'a, 'r> {
    /// Make the node's struct.
    Init(&'a mut Start<'r>),
    /// Call its `start`.
    Start(FrameMut<'a>, &'a mut Cx<'r>),
    /// Evaluate it.
    Run(FrameMut<'a>, &'a mut Cx<'r>),
    /// The same for the one node that gives a member's result, where a reader in
    /// its mesh wants the value that goes (CTRL-13). Only a mesh's host asks it.
    Keep(FrameMut<'a>, &'a mut Cx<'r>, &'a Kept),
    /// Call its `stop`.
    Stop(FrameMut<'a>, &'a mut Cx<'r>),
    /// Compare its wake with a hint for that time.
    Find(FrameMut<'a>, Time, &'a mut Found),
    /// Follow the remaining steps to a nested mesh selection (MESH-5). Only a
    /// mesh's host asks it.
    Mesh(FrameMut<'a>, &'a mut Way),
    /// Say what its output at that offset of the frame observes, or the leaf of it there: a
    /// [`Beyond`](crate::beyond::Beyond) of the type that lies there (ERR-8.5). A node
    /// whose output is its own says nothing.
    Beyond(FrameMut<'a>, u32, &'a mut dyn Any),
    /// Say which node it is.
    Describe(&'a mut Option<&'static NodeDesc>),
}

/// The answer of a node. A `match` on it names every case, with no `_`.
pub(crate) enum Flow<'p> {
    /// It is done, and there is nothing to tell its readers.
    Idle,
    /// It was evaluated, and its output was published or lost its value. These
    /// readers are now due.
    Ran(&'p [u32]),
    /// It was evaluated, and only keys of its dictionary came or went that have no value
    /// (MAP-10). Of these readers those are now due that the plan knows to hear of it.
    Keyed(&'p [u32]),
    /// It failed, or a node in a graph that it holds did.
    Fail(Box<Failure>),
    /// It cannot go on yet: a node in it needs a member of a graph around that
    /// comes later (#3022). It stays due, and is called again in this cycle.
    Waits,
}
