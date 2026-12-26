//! The directory, its recovery interval and one contest at a time per name.
use super::messages::{Check, Message, Session};
use super::{Error, Grant, Owner, Peer, ProcessId, SessionId, Settings, Time, Traffic, full};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The locator's next action.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Action {
    /// On the discovery session.
    Session(Traffic),
    /// Ask this exact instance over its authenticated direct route.
    Challenge(Owner, Vec<u8>),
}

#[derive(Clone, Debug)]
struct Connection {
    session: Session,
    watches: BTreeSet<String>,
}

#[derive(Clone, Debug)]
struct Contest {
    check: Check,
    expires: Time,
    send: Option<Time>,
    repeated: bool,
}

#[derive(Clone, Debug, Default)]
struct Record {
    owner: Option<Owner>,
    // A returning owner learns of retirement from its report. Sending an
    // unsolicited decision before that report would retire it twice.
    reported_on: Option<SessionId>,
    waiting: VecDeque<(ProcessId, String)>,
    contest: Option<Contest>,
}

/// One authority for a set of names. Supply increasing times.
#[derive(Debug)]
pub struct Locator {
    settings: Settings,
    epoch: u32,
    counter: u32,
    nonce: u64,
    collecting: Option<Time>,
    connections: BTreeMap<ProcessId, Connection>,
    names: BTreeMap<String, Record>,
}

impl Locator {
    /// Start empty in a fresh, externally reserved, strictly increasing epoch.
    /// The caller reserves the upper 32 bits for this start (#3534.4).
    /// The lower 32 bits run from one through `u32::MAX`, without wrapping.
    pub fn new(now: Time, epoch: u32, settings: Settings) -> Result<Self, Error> {
        Ok(Self {
            settings: settings.validate()?,
            epoch,
            counter: 0,
            nonce: 0,
            collecting: (!settings.collect.is_zero()).then(|| now.after(settings.collect)),
            connections: BTreeMap::new(),
            names: BTreeMap::new(),
        })
    }

    /// Inspect the directory including provisional reports during collection.
    pub fn owner(&self, name: &str) -> Option<&Owner> {
        self.names.get(name)?.owner.as_ref()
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
        for record in self.names.values_mut() {
            if record
                .waiting
                .front()
                .is_some_and(|(p, _)| *p == peer.process)
            {
                record.contest = None;
            }
            record.waiting.retain(|(p, _)| *p != peer.process);
        }
        self.tick(now)
    }

    /// Process discovery bytes on the authenticated session. The engine
    /// verifies that a previous epoch actually issued the grant for this
    /// identity, name and address. A reserved range may have unused numbers.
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
                    return Err(full(c.watches.len() + 1, limit));
                }
                if c.watches.insert(name.clone()) && !collecting {
                    c.session.send(Message::Current(name, current));
                }
            }
            Message::Register(name, address, grant) => {
                let process = peer.process;
                if !self.names.contains_key(&name) && self.names.len() >= self.settings.names {
                    return Err(full(self.names.len() + 1, self.settings.names));
                }
                let current = self.owner(&name).cloned();
                if let Some(grant) = grant {
                    // #3534.4. No range issues its zero counter. Neither a
                    // report nor its verifier may advance our own counter.
                    if grant.0 as u32 == 0 || grant > self.high_water() {
                        return Err(Error::Unexpected("unissued grant"));
                    }
                    let report = Owner {
                        process,
                        grant,
                        address,
                    };
                    if current.as_ref() == Some(&report) {
                        // A renewal never answers an outstanding challenge.
                        self.names.entry(name.clone()).or_default().reported_on =
                            Some(peer.session);
                    } else if current.as_ref().is_some_and(|o| o.grant > grant) {
                        self.decision(process, &name);
                    } else if grant.0 >> 32 == u64::from(self.epoch)
                        || current.as_ref().is_some_and(|o| o.grant == grant)
                        || !verify(&name, &report)
                    {
                        return Err(Error::Unexpected("unverified grant"));
                    } else {
                        self.install(&name, report);
                    }
                } else if current.is_some_and(|o| o.process == process) {
                    self.names.entry(name.clone()).or_default().reported_on = Some(peer.session);
                    self.decision(process, &name);
                } else {
                    let record = self.names.entry(name.clone()).or_default();
                    // At most one entry per connected process.
                    if !record.waiting.iter().any(|(p, _)| *p == process) {
                        record.waiting.push_back((process, address));
                    }
                }
                if self.collecting.is_none() {
                    self.advance(now, &name)?;
                }
            }
            _ => return Err(Error::Unexpected("locator request")),
        }
        self.connection(peer)?.session.commit();
        Ok(())
    }

    fn high_water(&self) -> Grant {
        Grant((u64::from(self.epoch) << 32) | u64::from(self.counter))
    }

    fn decision(&mut self, process: ProcessId, name: &str) {
        if let Some(c) = self.connections.get_mut(&process)
            && let Some(owner) = self.names.get(name).and_then(|r| r.owner.clone())
        {
            c.session.send(Message::Decision(name.to_owned(), owner));
        }
    }

    fn install(&mut self, name: &str, owner: Owner) {
        let record = self.names.entry(name.to_owned()).or_default();
        record.contest = None;
        record.waiting.retain(|(p, _)| *p != owner.process);
        let previous = record.reported_on;
        record.reported_on = self
            .connections
            .get(&owner.process)
            .map(|c| c.session.peer.session);
        if let Some(old) = record.owner.replace(owner.clone())
            && let Some(c) = self.connections.get_mut(&old.process)
            && Some(c.session.peer.session) == previous
        {
            c.session.retire(name, &old, &owner);
        }
        if self.collecting.is_none() {
            for c in self
                .connections
                .values_mut()
                .filter(|c| c.watches.contains(name))
            {
                c.session
                    .send(Message::Current(name.to_owned(), Some(owner.clone())));
            }
        }
    }

    // Finish at most one takeover, then check its winner for the next claim.
    fn advance(&mut self, now: Time, name: &str) -> Result<(), Error> {
        loop {
            let Some(record) = self.names.get_mut(name) else {
                return Ok(());
            };
            let Some((process, address)) = record.waiting.front() else {
                return Ok(());
            };
            if !self
                .connections
                .get(process)
                .is_some_and(|c| !c.session.expired(now))
            {
                record.waiting.pop_front();
                record.contest = None;
                continue;
            }
            if let Some(contest) = &record.contest {
                if now < contest.expires {
                    return Ok(());
                }
            } else if let Some(owner) = &record.owner {
                self.nonce = self
                    .nonce
                    .checked_add(1)
                    .ok_or(Error::Unexpected("renew locator epoch"))?;
                record.contest = Some(Contest {
                    check: Check {
                        epoch: self.epoch,
                        nonce: self.nonce,
                        name: name.to_owned(),
                        process: owner.process,
                        grant: owner.grant,
                    },
                    expires: now.after(self.settings.check),
                    send: Some(now),
                    repeated: false,
                });
                return Ok(());
            }
            self.counter = self
                .counter
                .checked_add(1)
                .ok_or(Error::Unexpected("renew locator epoch"))?;
            let owner = Owner {
                process: *process,
                address: address.clone(),
                grant: self.high_water(),
            };
            self.install(name, owner.clone());
            self.decision(owner.process, name);
        }
    }

    /// Only the directly authenticated graph can answer the exact challenge.
    pub fn answer(&mut self, now: Time, from: ProcessId, bytes: &[u8]) -> Result<(), Error> {
        let check = Check::read(bytes, true, self.settings)?;
        let record = self
            .names
            .get_mut(&check.name)
            .filter(|r| {
                from == check.process
                    && r.contest
                        .as_ref()
                        .is_some_and(|c| c.check == check && now < c.expires)
            })
            .ok_or(Error::Unexpected("locator answer"))?;
        record.contest = None;
        if let Some((process, _)) = record.waiting.pop_front() {
            self.decision(process, &check.name);
        }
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
    /// Number exhaustion requires a new authority epoch.
    pub fn tick(&mut self, now: Time) -> Result<(), Error> {
        if let Some(until) = self.collecting {
            if now < until {
                return Ok(());
            }
            self.collecting = None;
            for c in self.connections.values_mut() {
                for name in &c.watches {
                    let owner = self.names.get(name).and_then(|r| r.owner.clone());
                    c.session.send(Message::Current(name.clone(), owner));
                }
            }
        }
        let work: Vec<_> = self
            .names
            .iter()
            .filter(|(_, r)| !r.waiting.is_empty())
            .map(|(name, _)| name.clone())
            .collect();
        for name in work {
            self.advance(now, &name)?;
        }
        Ok(())
    }

    /// Drain actions after each input. Close removes the session immediately.
    pub fn poll(&mut self, now: Time) -> Result<Option<Action>, Error> {
        for r in self.names.values_mut() {
            if let (Some(owner), Some(c)) = (&r.owner, &mut r.contest)
                && c.send.is_some_and(|due| now >= due)
                && now < c.expires
            {
                c.send = (!c.repeated).then(|| now.after(self.settings.retry));
                c.repeated = true;
                return Ok(Some(Action::Challenge(
                    owner.clone(),
                    c.check.encode(false),
                )));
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
