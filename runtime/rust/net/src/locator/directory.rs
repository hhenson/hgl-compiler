//! The directory, its recovery interval and one contest at a time per name.
use super::messages::{Check, Message, Session};
use super::{
    Attempt, Epoch, Error, Grant, History, Owner, Peer, Position, ProcessId, SessionId, Settings,
    Time, Traffic, full,
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The locator's next action.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Action {
    /// End discovery for this epoch. Reserve a higher epoch, recover the
    /// last durable record and reconnect. Running services continue.
    Renew,
    /// Atomically replace the durable record and call [`Locator::persisted`].
    /// No replies are released while an uncommitted revision exists.
    Persist(History),
    /// On the discovery session.
    Session(Traffic),
    /// Ask this exact instance over its authenticated direct route.
    Challenge(Owner, Vec<u8>),
    /// Repeat an outstanding graph check over the reporting session's
    /// control path. Return its answer through [`Locator::answer_on_session`].
    SessionChallenge(Peer, Vec<u8>),
}

#[derive(Debug)]
struct Connection {
    session: Session,
    watches: BTreeSet<String>,
}

#[derive(Debug)]
struct Contest {
    check: Check,
    // The storage barrier may delay dispatch. An unsent check cannot expire.
    expires: Option<Time>,
    retry: Option<Time>,
    repeat: Option<SessionId>,
    sent_on: Option<SessionId>,
}

impl Contest {
    fn dispatch(&mut self, now: Time, settings: Settings) -> bool {
        match self.expires {
            None => {
                self.expires = Some(now.after(settings.check));
                self.retry = Some(now.after(settings.retry));
            }
            Some(end) if now < end && self.retry.is_some_and(|due| now >= due) => {
                self.retry = None;
            }
            Some(_) => return false,
        }
        true
    }
}

#[derive(Debug)]
struct Claim {
    process: ProcessId,
    start: u64,
    address: String,
}

// Only the explicit timer can settle a running contest. Several inputs
// (including disconnects and new claims) may precede it at the same time.
#[derive(Clone, Copy)]
enum Event {
    Input,
    Tick,
}

#[derive(Debug, Default)]
struct Record {
    // The durable holder reserves the slot even before it reports. Only
    // advertise the address once confirmed during this run.
    reported_on: Option<SessionId>,
    route: Option<Owner>,
    waiting: VecDeque<Claim>,
    contest: Option<Contest>,
}

// #3534.3–5. Omit the address, never the durable identity, while a
// report is outstanding. Use the same snapshot on either side of collection.
fn snapshot(name: &str, history: &History, record: Option<&Record>) -> Message {
    match history.current.get(name) {
        Some(None) => Message::WatchWithdrawn(name.to_owned()),
        Some(Some(o)) => match record.and_then(|r| r.route.as_ref()) {
            Some(route) => Message::Current(name.to_owned(), Some(route.clone())),
            None => Message::Waiting(name.to_owned(), o.holder()),
        },
        None => Message::Current(name.to_owned(), None),
    }
}

/// One authority for a set of names. Supply increasing times.
#[derive(Debug)]
pub struct Locator {
    settings: Settings,
    renewing: bool,
    previous_high: Option<Grant>,
    history: History,
    watch_revision: u64,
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
    pub fn new(now: Time, epoch: Epoch, settings: Settings) -> Result<Self, Error> {
        epoch.valid(now)?;
        Ok(Self {
            settings: settings.validate()?,
            renewing: false,
            previous_high: None,
            history: History::empty(epoch, settings),
            watch_revision: 1,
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
        epoch: Epoch,
        settings: Settings,
        history: History,
    ) -> Result<Self, Error> {
        history.validate(epoch.number, settings)?;
        let mut locator = Self::new(now, epoch, settings)?;
        locator.previous_high = Some(history.high);
        locator.history.current = history.current;
        // Reserving a higher epoch durably revokes even lost attempts.
        // Preserve exact recovery of a live but unacknowledged grant.
        for (name, holder) in &locator.history.current {
            if let Some(o) = holder {
                locator.history.attempts.insert(
                    (name.clone(), o.process, o.start),
                    Attempt {
                        address: o.address.clone(),
                        grant: Some(o.grant),
                        nonce: None,
                    },
                );
                locator.names.insert(name.clone(), Record::default());
            }
        }
        Ok(locator)
    }

    /// Advertise this number during authenticated session setup.
    pub fn epoch(&self) -> u32 {
        self.history.epoch.number
    }

    /// Current snapshot position, independent of the storage write number.
    pub fn position(&self) -> Position {
        Position {
            run: self.epoch(),
            revision: self.watch_revision,
        }
    }

    /// Inspect the live directory, including staged changes. Publish only
    /// actions from poll, after the storage barrier.
    pub fn owner(&self, name: &str) -> Option<&Owner> {
        self.names.get(name)?.route.as_ref()
    }

    fn holder(&self, name: &str) -> Option<&Owner> {
        self.history.current.get(name)?.as_ref()
    }

    /// Acknowledge a successful atomic write. Stale receipts cannot release
    /// decisions staged since that snapshot. Serialize writes in the engine.
    pub fn persisted(&mut self, now: Time, high: Grant, revision: u64) -> Result<(), Error> {
        self.history.epoch.valid(now)?;
        if self.saving != Some((high, revision)) {
            return Err(Error::Unexpected("locator storage receipt"));
        }
        self.saved = revision;
        self.saving = None;
        Ok(())
    }

    /// Attach one authenticated process. Close its previous session first.
    pub fn connect(&mut self, now: Time, peer: Peer) -> Result<(), Error> {
        self.history.epoch.valid(now)?;
        if self.connections.contains_key(&peer.process) {
            return Err(Error::Unexpected("second discovery session"));
        }
        if self.connections.len() >= self.settings.peers {
            return Err(full(self.connections.len() + 1, self.settings.peers));
        }
        self.connections.insert(
            peer.process,
            Connection {
                session: Session::new(now, peer, self.settings, self.history.epoch.number),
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
        self.history.epoch.valid(now)?;
        self.connection(peer)?.session.activity(now, inbound)
    }

    /// Forget a session's watches and pending claims. Its grants survive.
    pub fn disconnect(&mut self, now: Time, peer: Peer) -> Result<(), Error> {
        self.connection(peer)?;
        self.connections.remove(&peer.process);
        let mut released = Vec::new();
        self.names.retain(|name, r| {
            if r.waiting.front().is_some_and(|c| c.process == peer.process) {
                r.contest = None;
                if r.waiting.len() > 1 {
                    released.push(name.clone());
                }
            }
            r.waiting.retain(|c| c.process != peer.process);
            !r.waiting.is_empty() || self.history.current.get(name).is_some_and(Option::is_some)
        });
        if self.collecting.is_none() && now < self.history.epoch.until {
            for name in released {
                self.advance(now, &name, Event::Input)?;
            }
        }
        Ok(())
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
        self.history.epoch.valid(now)?;
        let Some((message, revision)) = self.connection(peer)?.session.read(now, bytes)? else {
            return Ok(());
        };
        match message {
            Message::Watch(name) => {
                let limit = self.settings.names;
                let collecting = self.collecting.is_some();
                let current = snapshot(&name, &self.history, self.names.get(&name));
                let position = self.watch_revision;
                let c = self.connection(peer)?;
                if c.watches.len() >= limit && !c.watches.contains(&name) {
                    c.session.send(Message::WatchFull(name));
                } else if c.watches.insert(name.clone()) && !collecting {
                    c.session.watch(position, current);
                }
            }
            Message::Register(name, address, start, _, Some(grant), route) => {
                let report = Owner {
                    process: peer.process,
                    start,
                    address,
                    grant,
                };
                if grant.0 as u32 == 0 || grant > self.history.high {
                    return Err(Error::Unexpected("unissued grant"));
                }
                let issued = if grant.0 >> 32 == u64::from(self.history.epoch.number) {
                    self.history.issued(&name, &report)
                } else {
                    self.previous_high.is_some_and(|high| grant <= high) && verify(&name, &report)
                };
                if !issued {
                    return Err(Error::Unexpected("unverified grant"));
                }
                if self.holder(&name) == Some(&report) {
                    self.announce(&name, peer.session, Some(route))?;
                } else if self.holder(&name).is_some_and(|o| grant >= o.grant) {
                    return Err(Error::Unexpected("conflicting grant"));
                } else {
                    self.decision(now, peer.process, &name, start);
                }
            }
            Message::Register(name, address, start, attempt_epoch, None, route) => {
                if address != route {
                    return Err(Error::Unexpected("initial locator route"));
                }
                if attempt_epoch > self.history.epoch.number {
                    return Err(Error::Unexpected("future attempt epoch"));
                }
                if attempt_epoch != self.history.epoch.number
                    && !self
                        .holder(&name)
                        .is_some_and(|o| o.process == peer.process && o.start == start)
                {
                    // Never challenge on a revoked attempt. Identify the
                    // replacement if there is one, otherwise signal expiry.
                    if self.holder(&name).is_some() {
                        self.decision(now, peer.process, &name, start);
                    } else {
                        self.connection(peer)?
                            .session
                            .send(Message::Expired(name, start));
                    }
                } else {
                    self.claim(now, peer, &name, start, address)?;
                }
            }
            _ => return Err(Error::Unexpected("locator request")),
        }
        // A capacity refusal is an ordered result, not a gap. Later reports
        // and watches on the session must be able to progress (#3534.3,5).
        self.connection(peer)?.session.commit(revision);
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
                && self
                    .names
                    .get(name)
                    .is_none_or(|r| r.reported_on != Some(peer.session))
            {
                // A lost grant reply leaves the holder with only its two
                // starts. On a new session this exact replay is a report,
                // including for a challenge in flight (#134 §8).
                self.announce(name, peer.session, Some(address))?;
            }
            // Recheck against the current winner. Never repeat a decided contest.
            self.decision(now, process, name, start);
            return Ok(());
        }
        if self.history.attempts.len() >= self.settings.attempts
            || (!self.names.contains_key(name) && self.names.len() >= self.settings.names)
        {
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
            self.advance(now, name, Event::Input)?;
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
            .and_then(|c| c.expires)
            .map_or_else(
                || now.after(self.settings.check).since(now),
                |end| end.since(now),
            );
        let message = match self.holder(name) {
            Some(o) => Message::Decision(name.to_owned(), start, o.clone(), valid),
            None => Message::Withdrawn(name.to_owned(), start),
        };
        if let Some(c) = self.connections.get_mut(&process) {
            c.session.send(message);
        }
    }

    fn announce(
        &mut self,
        name: &str,
        session: SessionId,
        route: Option<String>,
    ) -> Result<(), Error> {
        let mut owner = self
            .holder(name)
            .cloned()
            .ok_or(Error::Unexpected("missing locator holder"))?;
        let report = route.is_some();
        if let Some(address) = route {
            owner.address = address;
        }
        let record = self.names.entry(name.to_owned()).or_default();
        record.reported_on = Some(session);
        if report
            && let Some(c) = &mut record.contest
            && c.sent_on != Some(session)
        {
            c.repeat = Some(session);
        }
        if record.route.as_ref() == Some(&owner) {
            return Ok(());
        }
        self.watch_revision = self
            .watch_revision
            .checked_add(1)
            .ok_or(Error::Unexpected("renew locator epoch"))?;
        record.route = Some(owner.clone());
        if self.collecting.is_none() {
            for c in self
                .connections
                .values_mut()
                .filter(|c| c.watches.contains(name))
            {
                c.session.watch(
                    self.watch_revision,
                    Message::Current(name.to_owned(), Some(owner.clone())),
                );
            }
        }
        Ok(())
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
        let challenge = r.contest.take().filter(|_| win).map(|c| c.check);
        self.history.revision = revision;
        self.history.attempts.insert(
            (name.to_owned(), c.process, c.start),
            Attempt {
                address: c.address.clone(),
                grant,
                nonce: challenge.as_ref().map(|c| c.nonce),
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
            if let Some(check) = challenge {
                self.history.pending.push((check, owner.clone()));
            }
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
                self.announce(name, conn.session.peer.session, None)?;
            }
        }
        self.decision(now, c.process, name, c.start);
        Ok(())
    }

    fn advance(&mut self, now: Time, name: &str, event: Event) -> Result<(), Error> {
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
            // An earlier claim may have used the last outcome slot while
            // this one waited. Refuse it before issuing another check.
            if self.history.attempts.len() >= self.settings.attempts {
                self.complete(now, name, false)?;
                continue;
            }
            if let Some(contest) = &r.contest {
                if matches!(event, Event::Input) || contest.expires.is_none_or(|end| now < end) {
                    return Ok(());
                }
            } else if let Some(o) = self.history.current.get(name).and_then(Option::as_ref) {
                self.nonce = self
                    .nonce
                    .checked_add(1)
                    .ok_or(Error::Unexpected("renew locator epoch"))?;
                r.contest = Some(Contest {
                    check: Check {
                        epoch: self.history.epoch.number,
                        nonce: self.nonce,
                        name: name.to_owned(),
                        process: o.process,
                        start: o.start,
                        grant: o.grant,
                    },
                    expires: None,
                    retry: None,
                    repeat: None,
                    sent_on: None,
                });
                return Ok(());
            }
            self.complete(now, name, true)?;
        }
    }

    /// Only the directly authenticated graph can answer the exact challenge.
    pub fn answer(&mut self, now: Time, from: ProcessId, bytes: &[u8]) -> Result<(), Error> {
        self.accept_answer(now, from, None, bytes)
    }

    /// An answer over the reporting session must match the repeat sent
    /// there. Either path settles the same contest at most once.
    pub fn answer_on_session(&mut self, now: Time, peer: Peer, bytes: &[u8]) -> Result<(), Error> {
        self.accept_answer(now, peer.process, Some(peer), bytes)
    }

    fn accept_answer(
        &mut self,
        now: Time,
        from: ProcessId,
        peer: Option<Peer>,
        bytes: &[u8],
    ) -> Result<(), Error> {
        self.history.epoch.valid(now)?;
        let check = Check::read(bytes, true, self.settings)?;
        if from != check.process
            || !self
                .names
                .get(&check.name)
                .and_then(|r| r.contest.as_ref())
                .is_some_and(|c| {
                    c.check == check
                        && c.expires.is_some_and(|end| now <= end)
                        && peer.is_none_or(|p| c.sent_on == Some(p.session))
                })
        {
            return Err(Error::Unexpected("locator answer"));
        }
        if let Some(p) = peer {
            self.activity(now, p, true)?;
        }
        self.complete(now, &check.name, false)?;
        self.advance(now, &check.name, Event::Input)
    }

    /// Earliest collection, check, retry, heartbeat or epoch timer.
    pub fn deadline(&self) -> Option<Time> {
        if self.renewing {
            return None;
        }
        // Saving holds session traffic and new checks. Already dispatched
        // checks retain both their retry and their answer deadline.
        let blocked = self.saved != self.history.revision;
        self.collecting
            .into_iter()
            .chain([self.history.epoch.until])
            .chain(
                self.connections
                    .values()
                    .filter_map(|c| c.session.deadline(blocked)),
            )
            .chain(
                self.names
                    .values()
                    .filter_map(|r| r.contest.as_ref())
                    .flat_map(|c| c.expires.into_iter().chain(c.retry)),
            )
            .min()
    }

    /// End collection, publish the snapshot, and settle expired contests.
    pub fn tick(&mut self, now: Time) -> Result<(), Error> {
        if now >= self.history.epoch.until {
            return Ok(());
        }
        for c in self.connections.values_mut() {
            c.session.tick(now);
        }
        if let Some(until) = self.collecting {
            if now < until {
                return Ok(());
            }
            self.collecting = None;
            for c in self.connections.values_mut() {
                for name in &c.watches {
                    c.session.watch(
                        self.watch_revision,
                        snapshot(name, &self.history, self.names.get(name)),
                    );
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
            self.advance(now, &name, Event::Tick)?;
        }
        Ok(())
    }

    /// Drain actions after each input. One write can be outstanding.
    /// On storage failure retry the returned snapshot or recover from disk.
    pub fn poll(&mut self, now: Time) -> Result<Option<Action>, Error> {
        if now >= self.history.epoch.until {
            return Ok((!std::mem::replace(&mut self.renewing, true)).then_some(Action::Renew));
        }
        if self.saving.is_none() && self.saved != self.history.revision {
            self.saving = Some((self.history.high, self.history.revision));
            // Further decisions wait for the next write. A second contest
            // for this name cannot dispatch until this write commits.
            let save = self.history.clone();
            self.history.pending.clear();
            return Ok(Some(Action::Persist(save)));
        }
        for (name, r) in &mut self.names {
            if let Some(c) = &mut r.contest
                // A retry repeats only a previously published check of
                // a durable holder. A change of holder replaces the contest.
                && (self.saving.is_none() || c.expires.is_some())
                && let Some(Some(o)) = self.history.current.get(name)
                && c.dispatch(now, self.settings)
            {
                return Ok(Some(Action::Challenge(o.clone(), c.check.encode(false))));
            }
            // This repeat bypasses the discovery message queue just like
            // the direct retry. A report cannot restart the timer.
            if let Some(c) = &mut r.contest
                && c.expires.is_some_and(|end| now <= end)
                && let Some(session) = c.repeat.take()
                && let Some(conn) = self.connections.get_mut(&c.check.process)
                && conn.session.peer.session == session
                && !conn.session.expired(now)
            {
                c.sent_on = Some(session);
                conn.session.activity(now, false)?;
                return Ok(Some(Action::SessionChallenge(
                    conn.session.peer,
                    c.check.encode(false),
                )));
            }
        }
        if self.saving.is_some() {
            return Ok(None);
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
