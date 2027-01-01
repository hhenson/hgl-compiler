//! Which part of a composite an offset of the frame lies in.
//!
//! [`Both`] and [`Row`] hand a request for one part down to the side or the
//! element that has it. A [`Spot`] gives the place of each, and only `memory`
//! can make one. Here the offsets are compared, and no memory is touched.

use std::mem::offset_of;

use super::{Both, Row};
use crate::memory::Spot;

/// The side of a [`Both`] in which an offset of the frame lies.
pub(crate) enum Side<A, B> {
    First(Spot<A>),
    Rest(Spot<B>),
}

impl<T> Spot<T> {
    /// Whether that offset of the frame lies in it.
    pub(crate) fn holds(self, at: u32) -> bool {
        self.within(at).is_some()
    }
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
}

impl<T, const N: usize> Spot<Row<T, N>> {
    /// The element in which that offset of the frame lies: its number and its place.
    pub(crate) fn element(self, at: u32) -> Option<(usize, Spot<T>)> {
        let inside = self.within(at)?.checked_sub(offset_of!(Row<T, N>, 0))?;
        // `None` for an element of no size, which no offset lies in.
        let nth = inside.checked_div(size_of::<T>())?;
        (nth < N).then(|| (nth, self.nth(nth)))
    }
}
