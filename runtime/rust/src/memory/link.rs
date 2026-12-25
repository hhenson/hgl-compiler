//! What a node has in a frame, and how others find the output in it.
//!
//! An [`Off`] names a whole placed value: it makes the value and gives it to its
//! owner. A [`Link`] names the output inside a node and can only be read
//! ([`Lower::input`](super::Lower::input)). It may lead out of the reader's
//! graph: so many hosts up, and there to an output, or through a dictionary that
//! the host splits to the entry of the member's key.

use std::marker::PhantomData;
use std::mem::offset_of;

use super::{Dict, LayoutId, Off, Stamped, Stored};

/// What a node has in a frame: its output, which others read, and its own.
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
pub struct Link<T> {
    pub(super) layout: LayoutId,
    pub(super) at: u32,
    /// How many hosts up it leads, 0 for an output of the reader's own graph.
    pub(crate) levels: u8,
    /// Which split of that host it goes through, or [`WHOLE`].
    pub(crate) split: u8,
    of: PhantomData<fn(T) -> T>,
}

/// The split of a [`Link`] that names an output and no entry.
pub(crate) const WHOLE: u8 = u8::MAX;

impl<T: Stored> Link<T> {
    /// The same place, for a reader in a graph inside this one.
    pub(crate) fn inner(self) -> Self {
        let levels = self.levels.checked_add(1);
        let levels = levels.expect("a graph lies in fewer than 256 others");
        Link { levels, ..self }
    }
}

impl<V: Stored> Link<Dict<V>> {
    /// The entry of a member's key, for a reader in the member. The host finds
    /// the dictionary itself, so the link does not say where it lies.
    pub(crate) fn entry(self, split: u8) -> Link<V> {
        assert!(split != WHOLE, "a host has fewer than 255 splits");
        Link {
            layout: self.layout,
            at: self.at,
            levels: 1,
            split,
            of: PhantomData,
        }
    }
}

impl<T: Stored, S: Stored> Off<Node<T, S>> {
    /// Where the node's output lies, for its readers.
    pub(crate) fn link(self) -> Link<T> {
        Link {
            layout: self.layout,
            // Inside the node, whose end was checked to be within 4 GiB.
            at: self.at + offset_of!(Node<T, S>, out) as u32,
            levels: 0,
            split: WHOLE,
            of: PhantomData,
        }
    }
}
