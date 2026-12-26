//! The part of discovery that survives loss of the locator. The engine
//! stores this bounded snapshot atomically, outside the deciding layer.
use super::messages::Check;
use super::{Error, Grant, Owner, ProcessId, Settings, Time};
use std::collections::BTreeMap;
use std::time::Duration;

/// The single writer's durable reservation, also used for claim attempts.
/// The deadline is on that writer's monotonic clock. Each restart fences
/// the old writer by reserving a higher number, regardless of time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Epoch {
    /// Upper 32 bits of every new grant.
    pub number: u32,
    /// Exclusive storage cutoff, fixed at reservation.
    pub until: Time,
}

impl Epoch {
    /// Replace the reservation atomically in the engine's durable store.
    /// Reserve before admitting sessions or reclaiming old attempts.
    pub fn reserve(
        now: Time,
        number: u32,
        settings: Settings,
        slot: &mut Option<Self>,
    ) -> Result<Self, Error> {
        let until = now.after(settings.attempt_lifetime);
        if slot.is_some_and(|previous| number <= previous.number) || until <= now {
            return Err(Error::Unexpected("locator epoch reservation"));
        }
        let next = Self { number, until };
        *slot = Some(next);
        Ok(next)
    }

    pub(super) fn valid(self, now: Time) -> Result<(), Error> {
        if now >= self.until {
            return Err(Error::Unexpected("expired locator epoch"));
        }
        Ok(())
    }
}

/// A completed attempt. Its key binds the name and both starts across sessions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempt {
    /// The address originally requested.
    pub address: String,
    /// The grant issued for this attempt, or None for a rejected claim.
    pub grant: Option<Grant>,
    /// Direct check authorising a takeover in this epoch, if any.
    pub nonce: Option<u64>,
}

/// Single-writer record saved before publishing decisions (#3534.4).
/// Retain all outcomes through the epoch. Only the durable holders need
/// their attempts after its revocation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct History {
    /// Reservation required at the instant the storage write commits.
    pub epoch: Epoch,
    /// Highest allocated number, or the reserved base of this run.
    pub high: Grant,
    /// This run's commit number, paired with the epoch in `high`.
    pub revision: u64,
    /// Minimum time allowed for takeover, including across restart.
    pub check: Duration,
    /// Last holder with its fixed challenge address. The caller route is
    /// learned separately in each run. None records explicit withdrawal.
    pub current: BTreeMap<String, Option<Owner>>,
    /// A result per (name, process start, implementation start).
    pub attempts: BTreeMap<(String, ProcessId, u64), Attempt>,
    // One frozen precondition per pending takeover. Only the writer can
    // create it, by consuming the active contest. Never stored on disk.
    pub(super) pending: Vec<(Check, Owner)>,
}

impl History {
    /// Apply a Persist inside the same transaction as reading the current
    /// reservation and the commit time. A delayed write cannot outlive
    /// either the fixed cutoff or revocation by a newer writer.
    pub fn commit(
        mut self,
        now: Time,
        reserved: Epoch,
        slot: &mut Option<Self>,
    ) -> Result<(), Error> {
        reserved.valid(now)?;
        let pending = std::mem::take(&mut self.pending);
        if self.epoch != reserved {
            return Err(Error::Unexpected("superseded locator write"));
        }
        if let Some(old) = slot.as_ref() {
            if old == &self {
                return Ok(());
            }
            if (old.epoch.number, old.revision) >= (self.epoch.number, self.revision) {
                return Err(Error::Unexpected("superseded locator write"));
            }
        }
        // #134 §8. A timeout authorises only this attempt against this
        // exact durable holder. Recheck inside the storage transaction.
        for (check, winner) in pending {
            let current = slot
                .as_ref()
                .and_then(|old| old.current.get(&check.name))
                .and_then(Option::as_ref);
            let key = (check.name.clone(), winner.process, winner.start);
            if check.epoch != reserved.number
                || !current.is_some_and(|o| {
                    (o.process, o.start, o.grant) == (check.process, check.start, check.grant)
                })
                || self.current.get(&check.name).and_then(Option::as_ref) != Some(&winner)
                || !self.attempts.get(&key).is_some_and(|a| {
                    a.nonce == Some(check.nonce)
                        && a.grant == Some(winner.grant)
                        && a.address == winner.address
                })
            {
                return Err(Error::Unexpected("stale locator takeover"));
            }
        }
        *slot = Some(self);
        Ok(())
    }

    /// Mark a fenced implementation withdrawn in offline storage. The engine
    /// must exclude the old writer and outstanding starts, then atomically
    /// save this record before recovery. Keep the original attempt result.
    pub fn withdraw(&mut self, name: &str, expected: &Owner) -> Result<(), Error> {
        let current = self
            .current
            .get_mut(name)
            .filter(|o| o.as_ref() == Some(expected))
            .ok_or(Error::Unexpected("withdrawal of another holder"))?;
        self.revision = self
            .revision
            .checked_add(1)
            .ok_or(Error::Unexpected("renew locator epoch"))?;
        *current = None;
        Ok(())
    }

    /// Initialise a new writer's record or a buffer for reading a committed
    /// record. Restore every public field before recovery from storage.
    pub fn empty(epoch: Epoch, s: Settings) -> Self {
        Self {
            epoch,
            high: Grant(u64::from(epoch.number) << 32),
            revision: 0,
            check: s.check,
            current: BTreeMap::new(),
            attempts: BTreeMap::new(),
            pending: Vec::new(),
        }
    }

    pub(super) fn validate(&self, epoch: u32, s: Settings) -> Result<(), Error> {
        if !self.pending.is_empty()
            || self.high.0 >> 32 != u64::from(self.epoch.number)
            || self.epoch.number >= epoch
            || self.check != s.check
            || self.current.len() > s.names
            || self.attempts.len() > s.attempts
        {
            return Err(Error::Unexpected("locator recovery bounds"));
        }
        for ((name, _, start), result) in &self.attempts {
            s.field(name)?;
            s.field(&result.address)?;
            if *start == 0
                || result.grant.is_some_and(|g| {
                    g > self.high
                        || g.0 as u32 == 0
                        || self
                            .current
                            .get(name)
                            .is_none_or(|holder| holder.as_ref().is_some_and(|o| o.grant < g))
                })
            {
                return Err(Error::Unexpected("stored attempt"));
            }
        }
        for (name, owner) in &self.current {
            s.field(name)?;
            if let Some(o) = owner
                && !self.issued(name, o)
            {
                return Err(Error::Unexpected("stored holder"));
            }
        }
        Ok(())
    }

    pub(super) fn issued(&self, name: &str, o: &Owner) -> bool {
        self.attempts
            .get(&(name.to_owned(), o.process, o.start))
            .is_some_and(|a| a.grant == Some(o.grant) && a.address == o.address)
    }
}
