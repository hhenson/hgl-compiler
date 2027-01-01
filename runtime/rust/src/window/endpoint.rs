//! Window endpoints in a graph. The stamp wakes readers on every tick,
//! even below the minimum. Only followers see arrivals and departures.

use super::Window;
use crate::composite::Told;
use crate::stored::registered;
use crate::{Fault, In, Out, Place, Stored, Time};

/// What a window that is a part of a composite is to the engine, by count or by
/// duration ([`Rolled`](crate::composite::Rolled)).
pub trait Rolling: Stored + Default + Clone {
    /// What arrives in it.
    type Item: Stored + Default + Told;
    /// Whether what it holds leaves it with time (END-9).
    const TIMED: bool;
    /// What it holds, valid or not.
    #[doc(hidden)]
    fn window(&self) -> &Window<Self::Item>;
    /// The same to write.
    #[doc(hidden)]
    fn window_mut(&mut self) -> &mut Window<Self::Item>;
}

// TYPE-11. Keep the two kinds and their resolved bounds in the wire's
// type. Counts are usize and durations are signed microseconds.
macro_rules! endpoint {
    ($(#[$doc:meta])* $name:ident, $size:ty, $make:ident, $timed:literal) => {
        $(#[$doc])*
        pub struct $name<T: Clone + 'static, const MAX: $size, const MIN: $size = MAX>(Box<Window<T>>);

        registered! {
            @checked [T: Clone + 'static + Send + Sync, const MAX: $size, const MIN: $size]
            $name<T, MAX, MIN> { Self(window) }

            // TIME-1, TIME-9. As a part of a composite it is read from its minimum on.
            fn readable(&self) -> bool {
                self.0.all_valid()
            }
        }

        impl<T: Stored + Default + Told, const MAX: $size, const MIN: $size> Rolling
            for $name<T, MAX, MIN>
        {
            type Item = T;
            const TIMED: bool = $timed;

            fn window(&self) -> &Window<T> {
                &self.0
            }

            fn window_mut(&mut self) -> &mut Window<T> {
                &mut self.0
            }
        }

        impl<T: Clone + 'static, const MAX: $size, const MIN: $size> Clone for $name<T, MAX, MIN> {
            fn clone(&self) -> Self {
                Self(self.0.clone())
            }
        }

        impl<T: Clone + 'static + Send + Sync, const MAX: $size, const MIN: $size>
            crate::mesh::Moving for $name<T, MAX, MIN>
        {
            const SNAPSHOT: Option<fn(&Self, Time) -> Self> =
                Some(|value, _| value.clone());
        }

        impl<T: Clone + 'static, const MAX: $size, const MIN: $size> Default for $name<T, MAX, MIN> {
            fn default() -> Self {
                Self(Box::new(Window::$make(MAX, MIN)))
            }
        }

        impl<T: Clone + 'static, const MAX: $size, const MIN: $size> Out<'_, $name<T, MAX, MIN>> {
            fn ready(&self) -> Option<&Window<T>> {
                self.value().map(|w| w.0.as_ref()).filter(|w| w.all_valid())
            }

            /// TIME-7, END-9. Read the current output, including a write earlier in this cycle.
            pub fn values(&self) -> Option<impl Iterator<Item = &T>> {
                self.ready().map(Window::values)
            }

            /// TIME-7, END-9, ERR-14. Check the current output before a length or indexed read.
            pub fn checked_window(&self, at: Place) -> Result<&Window<T>, Fault> {
                self.ready().ok_or_else(|| unset(at))
            }

            /// ERR-14. A whole read requires the minimum.
            pub fn read(&self, at: Place) -> Result<impl Iterator<Item = &T>, Fault> {
                self.checked_window(at).map(Window::values)
            }

            /// TIME-9. Whether the current output meets its minimum.
            pub fn all_valid(&self) -> bool {
                self.ready().is_some()
            }
        }

        impl<'c, T: Clone + 'static, const MAX: $size, const MIN: $size> In<'c, $name<T, MAX, MIN>> {
            fn ready(self) -> Option<&'c Window<T>> {
                self.value().map(|w| w.0.as_ref()).filter(|w| w.all_valid())
            }

            /// TIME-9, END-9. Do the held arrivals meet the minimum?
            pub fn all_valid(self) -> bool {
                self.ready().is_some()
            }

            /// TYPE-11, END-9. Borrow the values oldest first, only when all valid.
            pub fn values(self) -> Option<impl Iterator<Item = &'c T>> {
                self.ready().map(Window::values)
            }

            /// END-9, ERR-14. Check validity before borrowing the history
            /// for its length or an indexed read (EXPR-7).
            pub fn checked_window(self, at: Place) -> Result<&'c Window<T>, Fault> {
                self.ready().ok_or_else(|| unset(at))
            }

            /// END-9, ERR-14. The checked form of the held list.
            pub fn read(self, at: Place) -> Result<impl Iterator<Item = &'c T>, Fault> {
                self.checked_window(at).map(Window::values)
            }

            /// END-3, END-9. A sample includes this cycle's arrival in
            /// the list but has no delta, even on the first arrival.
            pub fn delta_value(self, at: Place) -> Result<&'c T, Fault> {
                self.arrival().ok_or_else(|| unset(at))
            }

            /// TIME-7, TST-16. What arrived in this cycle. An input passed on and a
            /// recorder both omit a missing arrival.
            pub fn arrival(self) -> Option<&'c T> {
                self.following().and_then(|w| w.arrived(self.now()))
            }

            /// END-9, ERR-14. Only a follower sees the value displaced
            /// or aged out this cycle, even on a simultaneous arrival.
            pub fn removed_value(self, at: Place) -> Result<&'c T, Fault> {
                self.following()
                    .and_then(|w| w.left(self.now()).next())
                    .ok_or_else(|| unset(at))
            }

            fn following(self) -> Option<&'c Window<T>> {
                self.value().filter(|_| !self.first_seen()).map(|w| w.0.as_ref())
            }
        }
    };
}

fn unset(at: Place) -> Fault {
    Fault::new("value.unset_read", at)
}

endpoint! {
    /// TYPE-11. A window bounded by number of arrivals.
    CountWindow, usize, by_count, false
}
endpoint! {
    /// TYPE-11. A window bounded by age in microseconds, made by
    /// [`Wiring::time_window`](crate::Wiring::time_window).
    TimeWindow, Time, by_time, true
}

impl<T: Clone + 'static, const MAX: usize, const MIN: usize> Out<'_, CountWindow<T, MAX, MIN>> {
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

impl<T: Clone + 'static, const MAX: Time, const MIN: Time> Out<'_, TimeWindow<T, MAX, MIN>> {
    /// TIME-7, END-9. A producer that reads its own window must apply
    /// departures before its body and arrivals as each write happens.
    pub fn update_window(&mut self, arrival: Option<T>, wakes: &mut crate::Wakes) {
        if let Some(next) = self.advance(arrival) {
            wakes.at(next);
        } else {
            wakes.clear();
        }
    }

    /// END-5, END-9. A single publication for an arrival, an exit or both.
    pub(super) fn advance(&mut self, arrival: Option<T>) -> Option<Time> {
        let now = self.now();
        let window = self.inside().0.as_mut();
        window.advance(now, arrival);
        let next = window.next_exit();
        self.publish();
        next
    }

    /// END-4. Forget the history, including any departure due now.
    pub(super) fn clear_window(&mut self)
    where
        T: Send + Sync,
    {
        self.invalidate();
        *self.inside().0 = Window::by_time(MAX, MIN);
    }
}
