//! The part of discovery that survives loss of the locator. The engine
//! stores this bounded snapshot atomically, outside the deciding layer.
use super::{Error, Grant, Owner, ProcessId, Settings};
use std::collections::BTreeMap;
use std::time::Duration;

/// A completed attempt. Its key binds the name and both starts across sessions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempt {
    /// The address originally requested.
    pub address: String,
    /// The grant issued for this attempt, or None for a rejected claim.
    pub grant: Option<Grant>,
}

/// Single-writer record saved before publishing decisions (#3534.4).
/// Retain all outcomes while the corresponding process can reconnect.
/// At capacity refuse fresh attempts. Reclaim entries only after permanently
/// fencing that process start and retaining any current grant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct History {
    /// Highest allocated number, or the reserved base of this run.
    pub high: Grant,
    /// This run's commit number, paired with the epoch in `high`.
    pub revision: u64,
    /// Minimum time allowed for takeover, including across restart.
    pub check: Duration,
    /// Last holder of each name. None records explicit withdrawal.
    pub current: BTreeMap<String, Option<Owner>>,
    /// A result per (name, process start, implementation start).
    pub attempts: BTreeMap<(String, ProcessId, u64), Attempt>,
}

impl History {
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

    pub(super) fn empty(epoch: u32, s: Settings) -> Self {
        Self {
            high: Grant(u64::from(epoch) << 32),
            revision: 0,
            check: s.check,
            current: BTreeMap::new(),
            attempts: BTreeMap::new(),
        }
    }

    pub(super) fn validate(&self, epoch: u32, s: Settings) -> Result<(), Error> {
        if self.high.0 >> 32 >= u64::from(epoch)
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
