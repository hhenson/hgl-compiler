//! Who serves a name (hgl-compiler#3534, hgl_std#127 and #134).
//!
//! The engine supplies authenticated process starts and fresh sessions. Open
//! both ends with the same [`Peer`], drain `poll(now)` after each input, and
//! call `tick` at the deadline. A close discards that session's traffic. The
//! next session repeats registrations and lookups and takes a new snapshot
//! of each watch. Each explicit registration starts a new implementation.
//! Automatic retries keep its number within that process and name.
//!
//! A restart forgets live sessions and routes. Its caller reserves a strictly
//! increasing epoch. This keeps even a grant issued after recovery
//! above a missing owner's number. During collection we reconcile verified
//! reports against [`History`] first and hold fresh claims and watch snapshots.
//! The engine reserves [`Epoch`] in durable storage and passes its number
//! to clients at session setup. Apply [`Action::Persist`] via [`History::commit`]
//! before acknowledging it. Continue polling during storage. A check already
//! sent against a durable holder can retry while a save is pending. New
//! checks and session traffic wait for the commit. Each takeover pins the
//! claimant, check nonce and previous holder until commit or epoch revocation.
//! At [`Action::Renew`] or restart reserve a higher
//! epoch, recover from the last commit and reconnect discovery. This revokes
//! abandoned attempts. An unacknowledged current grant is still recoverable
//! by both starts. A retired attempt cannot open a new contest.
//! No decision or watch change escapes ahead of its durable record. A partitioned
//! owner can still serve old callers until they learn of a higher grant.
//! A retired report alone never supplies a route, even during collection.
//! [`Notice::Waiting`] identifies a durable holder that has yet to report.
//! Only a binding matching both starts and grant keeps its route and queue.
//! A withdrawal breaks the binding and fences earlier grants, even if
//! it was the first snapshot. A name never granted has an empty
//! [`Notice::Current`]. A report after a snapshot advances the
//! same watch sequence even if the durable identity did not change.
//! The engine owns authentication, prior-grant verification and transport
//! of direct checks.
//! Use [`Fence`] at receivers. This alone cannot serialise external effects.
//!
//! The liveness check goes to the durable challenge address even without a
//! published caller route. A report during the check also triggers a repeat
//! on that session with the same nonce and deadline. Only the exact live
//! graph answers. It may prove presence while its committed grant is in
//! flight, but cannot serve before activation. A heartbeat cannot answer it. Only a
//! matched answer through expiry wins. The check starts on first dispatch.
//! At equal times drain after each input, then tick once after all peers'
//! progress and answers. The writer epoch has an exclusive cutoff. Once tick
//! expires a check or a session, late input cannot revive it. Claims queue in
//! arrival order and each gets its own check. Losing the locator never stops
//! a service (owner, hgl_std#127, 26 Dec).
//!
//! A grant reply permits **starting** only before the earliest possible
//! takeover. The locator gives at most one check interval, shortened to
//! the remaining time of any check already running. The client measures
//! it from sending the request, which precedes the decision. An expired
//! reply triggers a recheck of the same attempt. This needs elapsed time
//! advancing at the same rate (including pauses). Clock origins can differ.
//! Keep the check interval across restarts. A running service never needs
//! to renew this permission to continue.
//!
//! Authenticate each complete frame, including its [`Position`]. The durable
//! epoch also numbers the run. Watch revisions start at one per run and
//! advance on owner and route changes, independently of storage receipts.
//! Discovery messages have per-session sequence numbers and cumulative
//! acknowledgements. Retry gaps in order. A change of owner breaks the old
//! binding and drops its pending deliveries together with the cached route.
//! A slow reader exhausting its window or missing the ack deadline
//! loses just that session and must take a new snapshot. Names are bounded
//! for the lifetime of each part. Settings are prototype values.

mod client;
mod directory;
mod history;
mod messages;

use crate::{Error, Grant, ProcessId, SessionId, Time};
pub use client::{Client, Delivery, Notice};
pub use directory::{Action, Locator};
pub use history::{Attempt, Epoch, History};
use std::time::Duration;

/// Limits and timings for both ends of discovery.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// Distinct names per directory, watcher or client.
    pub names: usize,
    /// Concurrent processes, also bounding claimants per name.
    pub peers: usize,
    /// Retained attempt outcomes across all names and process starts.
    /// At capacity refuse new outcomes until the next epoch reclaims them.
    pub attempts: usize,
    /// Duration of the locator writer's fixed attempt epoch.
    pub attempt_lifetime: Duration,
    /// Unacknowledged messages per direction and session.
    pub window: usize,
    /// Local deliveries waiting for core per watched name.
    pub deliveries: usize,
    /// UTF-8 bytes in one service name or advertised endpoint.
    pub text: u32,
    /// Time to collect reports before new grants.
    pub collect: Duration,
    /// Upper bound on the caller-sampled delay before replay.
    pub spread: Duration,
    /// Silence before sending a heartbeat.
    pub heartbeat: Duration,
    /// Inbound silence before closing the discovery session.
    pub dead: Duration,
    /// Retry interval for discovery messages and the second direct check.
    pub retry: Duration,
    /// Maximum time to answer the direct check.
    pub check: Duration,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            names: 256,
            peers: 32,
            attempts: 16384,
            attempt_lifetime: Duration::from_secs(86400),
            window: 512,
            deliveries: 64,
            text: 512,
            collect: Duration::from_secs(20),
            spread: Duration::from_secs(2),
            heartbeat: Duration::from_secs(2),
            dead: Duration::from_millis(6250),
            retry: Duration::from_millis(500),
            check: Duration::from_secs(1),
        }
    }
}

impl Settings {
    fn validate(self) -> Result<Self, Error> {
        if self.window == 0
            || self.attempt_lifetime.is_zero()
            || self.retry.is_zero()
            || self.check.is_zero()
            || self.heartbeat.is_zero()
            || self.dead <= self.heartbeat
        {
            return Err(Error::Malformed("locator settings"));
        }
        Ok(self)
    }

    fn field(self, value: &str) -> Result<(), Error> {
        if value.is_empty() {
            return Err(Error::Malformed("empty locator field"));
        }
        if value.len() > self.text as usize {
            return Err(full(value.len(), self.text as usize));
        }
        Ok(())
    }
}

fn full(asked: usize, limit: usize) -> Error {
    Error::TooLong {
        asked: asked as u64,
        limit: limit as u64,
    }
}

/// Authenticated discovery session, unique even across restarts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Peer {
    /// The client process start.
    pub process: ProcessId,
    /// The agreed session with the locator.
    pub session: SessionId,
}

/// A watch position (#3534, hgl_std#134 §8). Compare the run first.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Position {
    /// The durably reserved locator start.
    pub run: u32,
    /// Directory revision within that run, starting at one.
    pub revision: u64,
}

/// Durable identity of one service, independent of discovery of its route.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Holder {
    /// Serving process start.
    pub process: ProcessId,
    /// Implementation start within the process and name.
    pub start: u64,
    /// Number assigned to that implementation.
    pub grant: Grant,
}

/// One service instance. The address is a direct route to that process.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Owner {
    /// The serving process start.
    pub process: ProcessId,
    /// Implementation start within the process and name.
    pub start: u64,
    /// The locator's never-reused number.
    pub grant: Grant,
    /// The advertised route in a watch. In grant records, decisions and
    /// direct checks this is the saved challenge address, never a lookup.
    pub address: String,
}

impl Owner {
    /// Match a binding without disclosing its route to a new caller.
    pub fn holder(&self) -> Holder {
        Holder {
            process: self.process,
            start: self.start,
            grant: self.grant,
        }
    }
}

/// Highest verified grant and process for one name. Keep across reconnects.
#[derive(Clone, Debug, Default)]
pub struct Fence {
    highest: Option<(Grant, ProcessId)>,
    start: Option<u64>,
    withdrawn_through: Option<Grant>,
}

impl Fence {
    fn withdraw(&mut self, run: u32) {
        // Withdrawal is offline, before this run. Every prior grant is
        // below its reserved base, even when we never saw the holder.
        // A replacement issued in this run starts strictly above it.
        let base = Grant(u64::from(run) << 32);
        self.withdrawn_through = Some(self.highest.map_or(base, |(g, _)| base.max(g)));
    }

    fn has_history(&self) -> bool {
        self.highest.is_some() || self.withdrawn_through.is_some()
    }

    /// Observe an authenticated binding. Reject regressions and impostors.
    pub fn accept(&mut self, process: ProcessId, grant: Grant) -> bool {
        if grant.0 == 0
            || self.withdrawn_through.is_some_and(|last| grant <= last)
            || self
                .highest
                .is_some_and(|(g, p)| grant < g || (grant == g && process != p))
        {
            return false;
        }
        if self.highest != Some((grant, process)) {
            self.start = None;
        }
        self.highest = Some((grant, process));
        true
    }

    fn accepts_holder(&mut self, holder: Holder) -> bool {
        if !self.accept(holder.process, holder.grant)
            || self.start.is_some_and(|start| start != holder.start)
        {
            return false;
        }
        self.start = Some(holder.start);
        true
    }
}

/// What to do next on a discovery session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Traffic {
    /// Send one complete message.
    Send(Peer, Vec<u8>),
    /// Stop using this session and close it.
    Close(Peer),
}
