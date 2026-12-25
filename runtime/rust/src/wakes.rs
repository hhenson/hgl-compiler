//! The wake that a node asked for.

use crate::views::{NEVER, Time};

/// The wake of a node that has a timer. It keeps one in its own struct, and gives
/// it to the engine in [`Piece::wakes`](crate::Piece::wakes).
///
/// The body asks for a wake with [`at`](Self::at). The engine does the rest
/// before and after it, so a body cannot forget a step.
#[derive(Default)]
pub struct Wakes {
    /// When the node wakes, or `NEVER`.
    pub(crate) pending: Time,
    /// The time of the hint that counts, or `NEVER`. While a wake is pending, it
    /// is not later than that.
    pub(crate) hint: Time,
    /// Whether a wake is due in the evaluation that runs.
    pub(crate) delivered: bool,
}

/// What a hint finds at its node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Found {
    /// The node wakes at the time of the hint.
    Due,
    /// Its wake moved to this later time, which now needs the hint.
    Later(Time),
    /// Nothing: the wake was cancelled, or an earlier hint has taken over.
    Nothing,
}

impl Wakes {
    /// No wake.
    pub fn new() -> Self {
        Wakes::default()
    }

    /// Asks for a wake at `time`, in place of the one that is pending.
    ///
    /// A time that is not after the cycle gives no wake (CAP-4). In `start`
    /// the time of the start is allowed, and wakes the node in the first
    /// cycle.
    pub fn at(&mut self, time: Time) {
        self.pending = time;
    }

    /// Cancels the pending wake, if there is one. It makes no cycle (CRUN-4).
    pub fn clear(&mut self) {
        self.pending = NEVER;
    }

    /// Whether a wake is due in this evaluation, also where an input ticked in
    /// it. It stays so until the body ends, whatever the body asks for
    /// (CAP-4).
    pub fn delivered(&self) -> bool {
        self.delivered
    }

    /// Before the body: a wake that is due becomes the delivered one.
    pub(crate) fn before(&mut self, now: Time) {
        self.delivered = self.pending != NEVER && self.pending <= now;
        if self.delivered {
            self.pending = NEVER;
            // Its hint was not later, so it is used up.
            self.hint = NEVER;
        }
    }

    /// After the body, or after `start`. A wake before `earliest` is dropped.
    /// Gives the time at which a hint is needed, if there is none so early.
    pub(crate) fn after(&mut self, earliest: Time) -> Option<Time> {
        self.delivered = false;
        if self.pending < earliest {
            self.pending = NEVER;
            return None;
        }
        if self.hint != NEVER && self.hint <= self.pending {
            return None;
        }
        self.hint = self.pending;
        Some(self.pending)
    }

    /// Compares a hint for `at` with the wake.
    pub(crate) fn find(&mut self, at: Time) -> Found {
        if self.hint != at {
            return Found::Nothing;
        }
        if self.pending > at {
            self.hint = self.pending;
            return Found::Later(self.pending);
        }
        if self.pending == NEVER {
            self.hint = NEVER;
            return Found::Nothing;
        }
        Found::Due
    }
}
