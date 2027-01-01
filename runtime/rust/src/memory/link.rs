//! What a node has in a frame, and how others find the output in it.
//! An `Off` owns a placed value. A `Link` reads a node output through
//! [`Lower::input`](super::Lower::input), here or in an enclosing graph.

use std::{marker::PhantomData, mem::offset_of};

use super::{LayoutId, Off, Stamped, Stored};
use crate::composite::{Both, InPlace, Rolled, Row};
use crate::table::endpoint::{Dict, Key};

/// What a node has in a frame: its output, which others read, and its own.
#[repr(C)]
pub(crate) struct Node<T, S> {
    pub(crate) out: Stamped<T>,
    pub(crate) own: S,
}

crate::stored::registered! {
    [T: Stored, S: Stored] Node<T, S> { Self { out, own } }
}

/// A `Stamped<T>` inside a node. The sealed trait `Inputs` names this type.
pub struct Link<T> {
    /// `None` for an entry, which lies at no place of a frame.
    pub(super) layout: Option<LayoutId>,
    pub(super) at: u32,
    levels: u8,
    split: Option<u8>,
    of: PhantomData<fn(T) -> T>,
}

impl<T: Stored> Link<T> {
    fn new(layout: Option<LayoutId>, at: u32, levels: u8, split: Option<u8>) -> Self {
        Link {
            layout,
            at,
            levels,
            split,
            of: PhantomData,
        }
    }

    /// Identifies an output within its frame, for recording notifications.
    pub(crate) fn offset(self) -> u32 {
        self.at
    }

    /// How many hosts up it leads, 0 for an output of the reader's own graph.
    pub(crate) fn levels(self) -> u8 {
        self.levels
    }

    /// Which split of that host it goes through, if it is that of an entry.
    pub(crate) fn split(self) -> Option<u8> {
        self.split
    }

    /// The value of the output, beside its stamp.
    pub(crate) fn inside(self) -> Spot<T> {
        let value = self.at + Stamped::<T>::VALUE as u32;
        let link = Link::new(self.layout, value, self.levels, self.split);
        Spot(link, PhantomData)
    }

    /// The same place, for a reader in a graph inside this one.
    pub(crate) fn inner(self) -> Self {
        let levels = self.levels.checked_add(1);
        let levels = levels.expect("a graph lies in fewer than 256 others");
        Link { levels, ..self }
    }

    /// The same place, for a reader in the graph around this one. `None` if it lies in
    /// this one.
    pub(crate) fn outer(self) -> Option<Self> {
        let levels = self.levels.checked_sub(1)?;
        Some(Link { levels, ..self })
    }
}

impl<K: Key, V: Stored> Link<Dict<K, V>> {
    /// The entry of a member's key, for a reader in the member. The host finds
    /// the dictionary itself, so the link does not say where it lies.
    pub(crate) fn entry(self, split: u8) -> Link<V> {
        Link::new(None, 0, 1, Some(split))
    }
}

impl<T: Stored, S: Stored> Off<Node<T, S>> {
    /// Where the node's output lies, for its readers.
    pub(crate) fn link(self) -> Link<T> {
        let at = self.at + offset_of!(Node<T, S>, out) as u32;
        Link::new(Some(self.layout), at, 0, None)
    }
}

impl<T: Stored, U: Stored, S: Stored> Off<Node<T, Node<U, S>>> {
    /// The second output of a capture or resolver.
    pub(crate) fn second(self) -> Link<U> {
        let at = self.at + offset_of!(Node<T, Node<U, S>>, own.out) as u32;
        Link::new(Some(self.layout), at, 0, None)
    }
}

type ResolverNode<T, U, S> = Node<T, Node<U, Node<(), S>>>;
impl<T: Stored, U: Stored, S: Stored> Off<ResolverNode<T, U, S>> {
    /// The stamps of the resolver's designation and for the producer's stop. A
    /// `Stamped` begins with its stamp, so one of `()` lies there too.
    pub(crate) fn resolution(self) -> (Link<()>, Link<()>) {
        let stop = self.at + offset_of!(ResolverNode<T, U, S>, own.own.out) as u32;
        let stamp = |at| Link::new(Some(self.layout), at, 0, None);
        (stamp(self.second().at), stamp(stop))
    }
}

/// Where a `T` lies inside an output: its value or a part of that (TYPE-5).
pub struct Spot<T>(Link<()>, PhantomData<fn(T) -> T>);

impl<T> Spot<T> {
    /// A field of it, whose offset the caller has from the type of `T`.
    fn field<U>(self, offset: usize) -> Spot<U> {
        let at = self.0.at + offset as u32;
        Spot(Link { at, ..self.0 }, PhantomData)
    }

    /// Whether that offset of the frame lies in it.
    pub(crate) fn holds(self, at: u32) -> bool {
        let inside = at.checked_sub(self.0.at);
        inside.is_some_and(|inside| (inside as usize) < size_of::<T>())
    }
}

impl<P> Spot<InPlace<P>> {
    pub(crate) fn parts(self) -> Spot<P> {
        self.field(offset_of!(InPlace<P>, 0))
    }
}

impl<W> Spot<Rolled<W>> {
    pub(crate) fn window(self) -> Spot<Stamped<W>> {
        self.field(offset_of!(Rolled<W>, 0))
    }
}

/// The side of a [`Both`] in which an offset of the frame lies.
pub(crate) enum Side<A, B> {
    First(Spot<A>),
    Rest(Spot<B>),
}

impl<A, B> Spot<Both<A, B>> {
    /// The side in which that offset lies, for a caller who knows that one has it.
    pub(crate) fn side(self, at: u32) -> Side<A, B> {
        if self.first().holds(at) {
            Side::First(self.first())
        } else {
            Side::Rest(self.rest())
        }
    }

    pub(crate) fn first(self) -> Spot<A> {
        self.field(offset_of!(Both<A, B>, first))
    }

    pub(crate) fn rest(self) -> Spot<B> {
        self.field(offset_of!(Both<A, B>, rest))
    }
}

impl<T, const N: usize> Spot<Row<T, N>> {
    pub(crate) fn nth(self, nth: usize) -> Spot<T> {
        assert!(nth < N, "a row has no such element");
        self.field(offset_of!(Row<T, N>, 0) + nth * size_of::<T>())
    }

    /// The element in which that offset of the frame lies: its number and its place.
    pub(crate) fn element(self, at: u32) -> Option<(usize, Spot<T>)> {
        let inside = at.checked_sub(self.0.at + offset_of!(Row<T, N>, 0) as u32)?;
        let nth = (inside as usize).checked_div(size_of::<T>())?;
        (nth < N).then(|| (nth, self.nth(nth)))
    }
}

impl<T: Stored> Spot<Stamped<T>> {
    /// The part as an output of its own.
    pub(crate) fn link(self) -> Link<T> {
        let Spot(at, _) = self;
        Link::new(at.layout, at.at, at.levels, at.split)
    }
}
