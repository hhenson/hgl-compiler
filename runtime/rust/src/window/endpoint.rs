//! A tick-count window in the graph. The ordinary output stamp wakes
//! readers on each arrival, even before they can read the whole list.

use super::{Value, Window};
use crate::stored::registered;
use crate::{In, Out};

/// TYPE-11. The resolved bounds are part of the wire's type. A box keeps
/// the graph frame small regardless of the size of the ring.
pub struct CountWindow<T: Value, const MAX: usize, const MIN: usize = MAX>(Box<Window<T>>);

registered! {
    [T: Value + Send + Sync, const MAX: usize, const MIN: usize]
    CountWindow<T, MAX, MIN> { Self(window) }
}

impl<T: Value, const MAX: usize, const MIN: usize> Default for CountWindow<T, MAX, MIN> {
    fn default() -> Self {
        Self(Box::new(Window::by_count(MAX, MIN)))
    }
}

impl<T: Value, const MAX: usize, const MIN: usize> Out<'_, CountWindow<T, MAX, MIN>> {
    /// END-5, END-9. Publish one arrival. A rewrite in this cycle replaces
    /// the arrival in place, before the engine wakes the readers.
    pub fn arrive(&mut self, value: T) {
        let now = self.now();
        let valid = self.valid();
        let window = self.inside().0.as_mut();
        // END-4. Invalidation hid the old history. Never bring it back.
        if !valid && window.valid() {
            *window = Window::by_count(MAX, MIN);
        }
        window.advance(now, Some(value));
        self.publish();
    }
}

impl<'c, T: Value, const MAX: usize, const MIN: usize> In<'c, CountWindow<T, MAX, MIN>> {
    fn ready(self) -> Option<&'c Window<T>> {
        self.value().map(|w| w.0.as_ref()).filter(|w| w.all_valid())
    }

    /// TIME-9, END-9. Has the window reached its minimum count?
    pub fn all_valid(self) -> bool {
        self.ready().is_some()
    }

    /// TYPE-11, END-9. Borrow the values oldest first, only when all valid.
    pub fn values(self) -> Option<impl Iterator<Item = &'c T>> {
        self.ready().map(Window::values)
    }
}
