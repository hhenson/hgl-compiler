//! The directory, its recovery interval and one contest at a time per name.
use super::messages::{Check, Message, Session};
use super::{
    Attempt, Error, Grant, History, Owner, Peer, ProcessId, SessionId, Settings, Time, Traffic,
    full,
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The locator's next action.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Action {
    /// Atomically replace the durable record and call [`Locator::persisted`].
    /// No replies are released while an uncommitted revision exists.
    Persist(History),
    /// On the discovery session.
    Session(Traffic),
    /// Ask this exact instance over its authenticated direct route.
    Challenge(Owner, Vec<u8>),
}

#[derive(Debug)]
struct Connection {
    session: Session,
    watches: BTreeSet<String>,
}

#[derive(Debug)]
struct Contest {
    check: Check,
    expires: Time,
    send: Option<Time>,
    repeated: bool,
}

#[derive(Debug)]
struct Claim {
    process: ProcessId,
    start: u64,
    address: String,
}

#[derive(Debug, Default)]
struct Record {
    // The durable holder reserves the slot even before it reports. Only
    // advertise the address once confirmed during this run.
    reported_on: Option<SessionId>,
    waiting: VecDeque<Claim>,
    contest: Option<Contest>,
}

/// One authority for a set of names. Supply increasing times.
#[derive(Debug)]
pub struct Locator {
    settings: Settings,
    epoch: u32,
    history: History,
    saved: u64,
    saving: Option<(Grant, u64)>,
    nonce: u64,
    collecting: Option<Time>,
    connections: BTreeMap<ProcessId, Connection>,
    names: BTreeMap<String, Record>,
}

impl Locator {
    /// Start a **new** authority. Use [`Self::recover`] on every restart.
    /// The caller reserves the upper 32 bits for this start (#3534.4).
    /// The lower 32 bits run from one through `u32::MAX`, without wrapping.
    pub fn new(now: Time, epoch: u32, settings: Settings) -> Result<Self, Error> {
        Ok(Self {
            settings: settings.validate()?,
            epoch,
            history: History::empty(epoch, settings),
            saved: 0,
            saving: None,
            nonce: 0,
            collecting: (!settings.collect.is_zero()).then(|| now.after(settings.collect)),
            connections: BTreeMap::new(),
            names: BTreeMap::new(),
        })
    }

    /// Start with an empty live directory and the last committed history.
    /// The engine has fenced the previous writer and reserved a higher epoch.
    pub fn recover(
        now: Time,
        epoch: u32,
        settings: Settings,
        history: History,
    ) -> Result<Self, Error> {
        history.validate(epoch, settings)?;
        let mut locator = Self::new(now, epoch, settings)?;
        locator.history.current = history.current;
        locator.history.attempts = history.attempts;
        for (name, holder) in &locator.history.current {
            if holder.is_some() {
                locator.names.insert(name.clone(), Record::default());
            }
        }
        Ok(locator)
    }

    /// Inspect the live directory, including staged changes. Publish only
    /// actions from poll, after the storage barrier.
    pub fn owner(&self, name: &str) -> Option<&Owner> {
        self.names.get(name)?.reported_on?;
        self.holder(name)
    }

    fn holder(&self, name: &str) -> Option<&Owner> {
        self.history.current.get(name)?.as_ref()
    }

    /// Acknowledge a successful atomic write. Stale receipts cannot release
    /// decisions staged since that snapshot. Serialize writes in the engine.
    pub fn persisted(&mut self, _now: Time, high: Grant, revision: u64) -> Result<(), Error> {
        if self.saving != Some((high, revision)) {
            return Err(Error::Unexpected("locator storage receipt"));
        }
        self.saved = revision;
        self.saving = None;
        Ok(())
    }

    /// Attach one authenticated process. Close its previous session first.
    pub fn connect(&mut self, now: Time, peer: Peer) -> Result<(), Error> {
        if self.connections.contains_key(&peer.process) {
            return Err(Error::Unexpected("second discovery session"));
        }
        if self.connections.len() >= self.settings.peers {
            return Err(full(self.connections.len() + 1, self.settings.peers));
        }
        self.connections.insert(
            peer.process,
            Connection {
                session: Session::new(now, peer, self.settings),
                watches: BTreeSet::new(),
            },
        );
        Ok(())
    }

    fn connection(&mut self, peer: Peer) -> Result<&mut Connection, Error> {
        self.connections
            .get_mut(&peer.process)
            .filter(|c| c.session.peer == peer)
            .ok_or(Error::Unexpected("discovery peer"))
    }

    /// Count other traffic, including fragments, in this direction.
    pub fn activity(&mut self, now: Time, peer: Peer, inbound: bool) -> Result<(), Error> {
        self.connection(peer)?.session.activity(now, inbound)
    }

    /// Forget a session's watches and pending claims. Its grants survive.
    pub fn disconnect(&mut self, now: Time, peer: Peer) -> Result<(), Error> {
        self.connection(peer)?;
        self.connections.remove(&peer.process);
        self.names.retain(|name, r| {
            if r.waiting.front().is_some_and(|c| c.process == peer.process) {
                r.contest = None;
            }
            r.waiting.retain(|c| c.process != peer.process);
            !r.waiting.is_empty() || self.history.current.get(name).is_some_and(Option::is_some)
        });
        self.tick(now)
    }

    /// Handle discovery bytes. Also check the engine's issuance evidence for
    /// reports from earlier epochs, including those already superseded.
    pub fn receive(
        &mut self,
        now: Time,
        peer: Peer,
        bytes: &[u8],
        verify: impl FnOnce(&str, &Owner) -> bool,
    ) -> Result<(), Error> {
        let Some(message) = self.connection(peer)?.session.read(now, bytes)? else {
            return Ok(());
        };
        match message {
            Message::Watch(name) => {
                let limit = self.settings.names;
                let collecting = self.collecting.is_some();
                let current = self.owner(&name).cloned();
                let c = self.connection(peer)?;
                if c.watches.len() >= limit && !c.watches.contains(&name) {
                    c.session.send(Message::WatchFull(name));
                } else if c.watches.insert(name.clone()) && !collecting {
                    c.session.send(Message::Current(name, current));
                }
            }
            Message::Register(name, address, start, Some(grant)) => {
                let report = Owner {
                    process: peer.process,
                    start,
                    address,
                    grant,
                };
                if grant.0 as u32 == 0 || grant > self.history.high {
                    return Err(Error::Unexpected("unissued grant"));
                }
                if !self.history.issued(&name, &report)
                    || (grant.0 >> 32 < u64::from(self.epoch) && !verify(&name, &report))
                {
                    return Err(Error::Unexpected("unverified grant"));
                }
                if self.holder(&name) == Some(&report) {
                    self.announce(&name, peer.session);
                } else {
                    self.decision(now, peer.process, &name, start);
                }
            }
            Message::Register(name, address, start, None) => {
                self.claim(now, peer, &name, start, address)?;
            }
            _ => return Err(Error::Unexpected("locator request")),
        }
        // A capacity refusal is an ordered result, not a gap. Later reports
        // and watches on the session must be able to progress (#3534.3,5).
        self.connection(peer)?.session.commit();
        Ok(())
    }

    fn claim(
        &mut self,
        now: Time,
        peer: Peer,
        name: &str,
        start: u64,
        address: String,
    ) -> Result<(), Error> {
        let process = peer.process;
        let key = (name.to_owned(), process, start);
        if let Some(attempt) = self.history.attempts.get(&key) {
            if attempt.address != address {
                return Err(Error::Unexpected("changed locator attempt"));
            }
            if self
                .holder(name)
                .is_some_and(|o| Some(o.grant) == attempt.grant)
            {
                self.announce(name, peer.session);
            }
            // Recheck against the current winner. Never repeat a decided contest.
            self.decision(now, process, name, start);
            return Ok(());
        }
        if !self.names.contains_key(name) && self.names.len() >= self.settings.names {
            self.connection(peer)?
                .session
                .send(Message::Full(name.to_owned(), start));
            return Ok(());
        }
        let record = self.names.entry(name.to_owned()).or_default();
        if let Some(c) = record.waiting.iter().find(|c| c.process == process) {
            if c.start != start || c.address != address {
                return Err(Error::Unexpected("changed locator attempt"));
            }
        } else {
            record.waiting.push_back(Claim {
                process,
                start,
                address,
            });
        }
        if self.collecting.is_none() {
            self.advance(now, name)?;
        }
        Ok(())
    }

    fn decision(&mut self, now: Time, process: ProcessId, name: &str, start: u64) {
        // Activation is bounded by the earliest possible replacement, even
        // if the implementation retries during an existing contest.
        let valid = self
            .names
            .get(name)
            .and_then(|r| r.contest.as_ref())
            .map_or_else(
                || now.after(self.settings.check).since(now),
                |c| c.expires.since(now),
            );
        let message = match self.holder(name) {
            Some(o) => Message::Decision(name.to_owned(), start, o.clone(), valid),
            None => Message::Withdrawn(name.to_owned(), start),
        };
        if let Some(c) = self.connections.get_mut(&process) {
            c.session.send(message);
        }
    }

    fn announce(&mut self, name: &str, session: SessionId) {
        let record = self.names.entry(name.to_owned()).or_default();
        let first = record.reported_on.replace(session).is_none();
        if first && self.collecting.is_none() {
            let owner = self.holder(name).cloned();
            for c in self
                .connections
                .values_mut()
                .filter(|c| c.watches.contains(name))
            {
                c.session
                    .send(Message::Current(name.to_owned(), owner.clone()));
            }
        }
    }

    fn complete(&mut self, now: Time, name: &str, win: bool) -> Result<(), Error> {
        let Some(r) = self.names.get_mut(name) else {
            return Ok(());
        };
        let Some(c) = r.waiting.front() else {
            return Ok(());
        };
        if self.history.attempts.len() >= self.settings.attempts
            || (win
                && !self.history.current.contains_key(name)
                && self.history.current.len() >= self.settings.names)
        {
            if let Some(conn) = self.connections.get_mut(&c.process) {
                conn.session.send(Message::Full(name.to_owned(), c.start));
            }
            r.waiting.pop_front();
            r.contest = None;
            return Ok(());
        }
        let grant = if win {
            if self.history.high.0 as u32 == u32::MAX {
                return Err(Error::Unexpected("renew locator epoch"));
            }
            Some(Grant(self.history.high.0 + 1))
        } else {
            None
        };
        let revision = self
            .history
            .revision
            .checked_add(1)
            .ok_or(Error::Unexpected("renew locator epoch"))?;
        let Some(c) = r.waiting.pop_front() else {
            return Ok(());
        };
        r.contest = None;
        self.history.revision = revision;
        self.history.attempts.insert(
            (name.to_owned(), c.process, c.start),
            Attempt {
                address: c.address.clone(),
                grant,
            },
        );
        if let Some(grant) = grant {
            self.history.high = grant;
            let owner = Owner {
                process: c.process,
                start: c.start,
                address: c.address,
                grant,
            };
            let old = self
                .history
                .current
                .insert(name.to_owned(), Some(owner))
                .flatten();
            let previous = r.reported_on.take();
            if let Some(old) = old
                && self
                    .connections
                    .get(&old.process)
                    .is_some_and(|conn| Some(conn.session.peer.session) == previous)
            {
                self.decision(now, old.process, name, old.start);
            }
            if let Some(conn) = self.connections.get(&c.process) {
                self.announce(name, conn.session.peer.session);
            }
        }
        self.decision(now, c.process, name, c.start);
        Ok(())
    }

    fn advance(&mut self, now: Time, name: &str) -> Result<(), Error> {
        loop {
            let Some(r) = self.names.get_mut(name) else {
                return Ok(());
            };
            let Some(c) = r.waiting.front() else {
                if self.holder(name).is_none() {
                    self.names.remove(name);
                }
                return Ok(());
            };
            if !self
                .connections
                .get(&c.process)
                .is_some_and(|x| !x.session.expired(now))
            {
                r.waiting.pop_front();
                r.contest = None;
                continue;
            }
            if let Some(contest) = &r.contest {
                if now < contest.expires {
                    return Ok(());
                }
            } else if let Some(o) = self.history.current.get(name).and_then(Option::as_ref) {
                self.nonce = self
                    .nonce
                    .checked_add(1)
                    .ok_or(Error::Unexpected("renew locator epoch"))?;
                r.contest = Some(Contest {
                    check: Check {
                        epoch: self.epoch,
                        nonce: self.nonce,
                        name: name.to_owned(),
                        process: o.process,
                        start: o.start,
                        grant: o.grant,
                    },
                    expires: now.after(self.settings.check),
                    send: Some(now),
                    repeated: false,
                });
                return Ok(());
            }
            self.complete(now, name, true)?;
        }
    }

    /// Only the directly authenticated graph can answer the exact challenge.
    pub fn answer(&mut self, now: Time, from: ProcessId, bytes: &[u8]) -> Result<(), Error> {
        let check = Check::read(bytes, true, self.settings)?;
        if from != check.process
            || !self
                .names
                .get(&check.name)
                .and_then(|r| r.contest.as_ref())
                .is_some_and(|c| c.check == check && now < c.expires)
        {
            return Err(Error::Unexpected("locator answer"));
        }
        self.complete(now, &check.name, false)?;
        self.advance(now, &check.name)
    }

    /// Earliest collection, check, retry or heartbeat timer.
    pub fn deadline(&self) -> Option<Time> {
        self.collecting
            .into_iter()
            .chain(self.connections.values().map(|c| c.session.deadline()))
            .chain(
                self.names
                    .values()
                    .filter_map(|r| r.contest.as_ref())
                    .map(|c| c.send.unwrap_or(c.expires).min(c.expires)),
            )
            .min()
    }

    /// End collection, publish the snapshot, and settle expired contests.
    pub fn tick(&mut self, now: Time) -> Result<(), Error> {
        if let Some(until) = self.collecting {
            if now < until {
                return Ok(());
            }
            self.collecting = None;
            for c in self.connections.values_mut() {
                for name in &c.watches {
                    let holder = self
                        .names
                        .get(name)
                        .and_then(|r| r.reported_on)
                        .and_then(|_| self.history.current.get(name).cloned().flatten());
                    c.session.send(Message::Current(name.clone(), holder));
                }
            }
        }
        let work: Vec<_> = self
            .names
            .iter()
            .filter(|(_, r)| !r.waiting.is_empty())
            .map(|(n, _)| n.clone())
            .collect();
        for name in work {
            self.advance(now, &name)?;
        }
        Ok(())
    }

    /// Drain actions after each input. One write can be outstanding.
    /// On storage failure retry the returned snapshot or recover from disk.
    pub fn poll(&mut self, now: Time) -> Result<Option<Action>, Error> {
        if self.saving.is_some() {
            return Ok(None);
        }
        if self.saved != self.history.revision {
            self.saving = Some((self.history.high, self.history.revision));
            return Ok(Some(Action::Persist(self.history.clone())));
        }
        for (name, r) in &mut self.names {
            if let Some(c) = &mut r.contest
                && c.send.is_some_and(|due| now >= due)
                && now < c.expires
                && let Some(Some(o)) = self.history.current.get(name)
            {
                c.send = (!c.repeated).then(|| now.after(self.settings.retry));
                c.repeated = true;
                return Ok(Some(Action::Challenge(o.clone(), c.check.encode(false))));
            }
        }
        let traffic = self
            .connections
            .values_mut()
            .find_map(|c| c.session.poll(now));
        if let Some(Traffic::Close(peer)) = traffic {
            self.disconnect(now, peer)?;
        }
        Ok(traffic.map(Action::Session))
    }
}
