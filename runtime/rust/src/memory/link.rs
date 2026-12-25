//! What a node has in a frame, and how others find the output in it.
//!
//! An [`Off`] names a whole placed value: it makes the value and gives it to
//! its owner. A [`Link`] names the output inside a node and can only be read
//! ([`Lower::output`](super::Lower::output)). No start takes one, and no split.

use std::marker::PhantomData;
use std::mem::offset_of;

use super::{LayoutId, Off, Stamped, Stored};

/// What a node has in a frame: its output, which others read, and what is its
/// own. The engine places it, so generated code writes no field for the
/// output.
#[repr(C)]
pub(crate) struct Node<T, S> {
    pub(crate) out: Stamped<T>,
    pub(crate) own: S,
}

// SAFETY: two `Stored` values.
unsafe impl<T: Stored, S: Stored> Stored for Node<T, S> {}

/// Where the output of a node lies: a `Stamped<T>` inside its [`Node`].
///
/// It is `pub` in a private module, as the sealed trait `Inputs` names it.
/// Outside the crate nobody can write its name.
pub struct Link<T> {
    pub(super) layout: LayoutId,
    pub(super) at: u32,
    of: PhantomData<fn(T) -> T>,
}

impl<T: Stored, S: Stored> Off<Node<T, S>> {
    /// Where the node's output lies, for its readers.
    pub(crate) fn link(self) -> Link<T> {
        Link {
            layout: self.layout,
            // Inside the node, whose end was checked to be within 4 GiB.
            at: self.at + offset_of!(Node<T, S>, out) as u32,
            of: PhantomData,
        }
    }
}
