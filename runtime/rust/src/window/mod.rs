//! Rolling windows in the Rust engine (TYPE-11, END-9). [`CountWindow`]
//! and [`TimeWindow`] connect nodes in a graph. Only the storage layer
//! lends raw values below the minimum.

mod endpoint;
mod ring;
#[cfg(test)]
mod tests;
mod timed;

use crate::types::Value;
use crate::{FOREVER, NEVER, Time};
pub use endpoint::{CountWindow, TimeWindow};
use ring::Ring;

#[derive(Clone)]
enum Bounds {
    Count { max: usize, min: usize },
    Duration { max: Time, min: Time },
}

/// A window of ordinary values. The bounds are the resolved constants
/// of TYPE-11. Times and durations are in microseconds (CRUN-3).
#[derive(Clone)]
pub struct Window<T: Value> {
    bounds: Bounds,
    ring: Ring<(Time, T)>,
    now: Time,
    modified: Option<Time>,
}

impl<T: Value> Window<T> {
    /// Keep the last `max` arrivals. Requires `1 <= min <= max`.
    pub fn by_count(max: usize, min: usize) -> Self {
        assert!((1..=max).contains(&min));
        Self::new(Bounds::Count { max, min })
    }

    /// Hold each arrival through age `max`. Requires a positive maximum
    /// and `0 <= min <= max`.
    pub fn by_time(max: Time, min: Time) -> Self {
        assert!(max > 0 && (0..=max).contains(&min));
        Self::new(Bounds::Duration { max, min })
    }

    fn new(bounds: Bounds) -> Self {
        // CRUN-3, TYPE-11. Even at one arrival every microsecond the
        // inclusive duration can hold at most max + 1 arrivals.
        let limit = match bounds {
            Bounds::Count { max, .. } => max,
            Bounds::Duration { max, .. } => {
                usize::try_from(max).unwrap_or(usize::MAX).saturating_add(1)
            }
        };
        Self {
            bounds,
            ring: Ring::new(limit),
            now: NEVER,
            modified: None,
        }
    }

    /// Advance to an evaluation time, with or without a write (TIME-7).
    /// Times must be nondecreasing. END-5, TYPE-11: further writes at
    /// the same time replace that cycle's one arrival. A call with no
    /// write preserves it, so exits can be requested before the write.
    pub fn advance(&mut self, now: Time, arrival: Option<T>) {
        assert!(now >= self.now && now > NEVER && now < FOREVER);
        if now != self.now {
            self.ring.recycle();
            self.now = now;
            while let Some(exit) = self.next_exit().filter(|&exit| exit <= now) {
                self.ring.remove_first();
                self.modified = Some(exit);
            }
        }
        if let Some(value) = arrival {
            if let Some((at, last)) = self.ring.last_mut()
                && *at == now
            {
                *last = value;
                return;
            }
            if let Bounds::Count { max, .. } = self.bounds
                && self.len() == max
            {
                self.ring.remove_first();
            }
            self.ring.push((now, value));
            self.modified = Some(now);
        }
    }

    /// END-9, CRUN-3. The first possible exit is one step past the
    /// inclusive maximum. No cycle can run at or beyond `forever`.
    pub fn next_exit(&self) -> Option<Time> {
        let Bounds::Duration { max, .. } = self.bounds else {
            return None;
        };
        let at = self.ring.first()?.0;
        at.checked_add(max)?.checked_add(1).filter(|&t| t < FOREVER)
    }

    /// END-6, END-9. The latest arrival or actual exit, even across a gap in calls.
    pub fn last_modified(&self) -> Option<Time> {
        self.modified
    }

    /// END-9. Once valid, a window stays valid even when emptied by exits.
    pub fn valid(&self) -> bool {
        self.modified.is_some()
    }

    /// TIME-9, TYPE-11, END-9. For a duration the minimum tests the span of the
    /// arrivals still held. Time passing alone cannot make it ready.
    pub fn all_valid(&self) -> bool {
        match self.bounds {
            Bounds::Count { min, .. } => self.len() >= min,
            Bounds::Duration { min, .. } => self
                .ring
                .first()
                .zip(self.ring.last())
                .is_some_and(|(first, last)| last.0 - first.0 >= min),
        }
    }

    /// How many values are held, excluding this cycle's departures.
    pub fn len(&self) -> usize {
        self.ring.len()
    }

    /// Whether no values are held.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The oldest value still held.
    pub fn first(&self) -> Option<&T> {
        self.ring.first().map(|(_, value)| value)
    }

    /// The newest value still held.
    pub fn last(&self) -> Option<&T> {
        self.ring.last().map(|(_, value)| value)
    }

    /// EXPR-7, END-9. Read a position counted from the oldest arrival.
    /// The newest is available directly, even for a multi-block history.
    pub fn get(&self, index: usize) -> Option<&T> {
        if index >= self.len() {
            None
        } else if index + 1 == self.len() {
            self.last()
        } else {
            self.values().nth(index)
        }
    }

    /// TYPE-11. Borrow the held values in arrival order.
    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.ring.held().map(|(_, value)| value)
    }

    /// END-3, TYPE-16. Only an arrival gives a delta. For nullable T
    /// a null arrival is `Some(&None)`.
    pub fn arrived(&self, now: Time) -> Option<&T> {
        let (at, value) = self.ring.last()?;
        (*at == now && self.now == now).then_some(value)
    }

    /// END-9. Departures observed by this advance, oldest first. When
    /// called at every deadline there is at most one. A caller skipping
    /// unread deadlines can drain several in one advance.
    pub fn left(&self, now: Time) -> impl Iterator<Item = &T> {
        (now == self.now)
            .then(|| self.ring.left())
            .into_iter()
            .flatten()
            .map(|(_, value)| value)
    }
}
