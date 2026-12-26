//! Process-local interests survive discovery loss, including the last route.
use super::messages::{Check, Message, Session};
use super::{
    Error, Fence, Grant, Owner, Peer, ProcessId, SessionId, Settings, Time, Traffic, full,
};
use std::collections::BTreeMap;
use std::time::Duration;

/// A local result of handling a locator message.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Notice {
    /// Start serving under this grant.
    Granted(String, Grant),
    /// Another graph answered the challenge.
    Rejected(String, Owner),
    /// End just this service. A higher grant won.
    Retired(String, Owner),
    /// Initial lookup, refreshed snapshot or change of owner.
    Current(String, Option<Owner>),
    /// Only an older grant has reported since restart. Keep watching.
    Stale(String),
}

#[derive(Debug)]
struct Registration {
    address: String,
    grant: Option<Grant>,
    pending: bool,
}

#[derive(Default, Debug)]
struct Interest {
    registration: Option<Registration>,
    watch: bool,
    pending: bool,
    known: Option<Owner>,
    fence: Fence,
}

/// The discovery part of one process start.
#[derive(Debug)]
pub struct Client {
    process: ProcessId,
    settings: Settings,
    names: BTreeMap<String, Interest>,
    session: Option<Session>,
    resume: Option<Time>,
}

impl Client {
    /// Start with no discovery session.
    pub fn new(process: ProcessId, settings: Settings) -> Result<Self, Error> {
        Ok(Self {
            process,
            settings: settings.validate()?,
            names: BTreeMap::new(),
            session: None,
            resume: None,
        })
    }

    /// Use a fresh session. Supply a random delay sampled by the engine.
    pub fn connect(&mut self, now: Time, session: SessionId, delay: Duration) -> Result<(), Error> {
        if self.session.is_some() || delay > self.settings.spread {
            return Err(Error::Unexpected("discovery reconnect"));
        }
        let peer = Peer {
            process: self.process,
            session,
        };
        self.session = Some(Session::new(now, peer, self.settings));
        self.resume = (!delay.is_zero()).then(|| now.after(delay));
        for interest in self.names.values_mut() {
            interest.pending = interest.watch;
            if let Some(r) = &mut interest.registration {
                r.pending = true;
            }
        }
        Ok(())
    }

    /// Is discovery available? Existing services continue either way.
    pub fn connected(&self) -> bool {
        self.session.is_some()
    }

    fn active(&mut self, peer: Peer) -> Result<&mut Session, Error> {
        self.session
            .as_mut()
            .filter(|s| s.peer == peer)
            .ok_or(Error::Unexpected("discovery peer"))
    }

    /// Forget only this discovery session.
    pub fn disconnect(&mut self, _now: Time, peer: Peer) -> Result<(), Error> {
        self.active(peer)?;
        self.session = None;
        self.resume = None;
        Ok(())
    }

    /// Count other traffic, including fragments, in this direction.
    pub fn activity(&mut self, now: Time, peer: Peer, inbound: bool) -> Result<(), Error> {
        self.active(peer)?.activity(now, inbound)
    }

    fn interest(&mut self, name: &str) -> Result<&mut Interest, Error> {
        self.settings.field(name)?;
        if self.names.len() >= self.settings.names && !self.names.contains_key(name) {
            return Err(full(self.names.len() + 1, self.settings.names));
        }
        Ok(self.names.entry(name.to_owned()).or_default())
    }

    /// Claim a name, waiting for discovery if necessary.
    pub fn register(&mut self, _now: Time, name: &str, address: &str) -> Result<(), Error> {
        self.settings.field(address)?;
        let entry = self.interest(name)?;
        if entry.registration.is_some() {
            return Err(Error::Unexpected("duplicate registration"));
        }
        entry.registration = Some(Registration {
            address: address.to_owned(),
            grant: None,
            pending: true,
        });
        Ok(())
    }

    /// Lookup and keep watching. Watch and snapshot are one operation.
    pub fn watch(&mut self, _now: Time, name: &str) -> Result<(), Error> {
        let entry = self.interest(name)?;
        if !entry.watch {
            entry.watch = true;
            entry.pending = true;
        }
        Ok(())
    }

    /// Last known route. During an outage retry only this exact start and grant.
    pub fn known(&self, name: &str) -> Option<&Owner> {
        self.names.get(name)?.known.as_ref()
    }

    /// The grant under which this process is currently serving.
    pub fn serving(&self, name: &str) -> Option<Grant> {
        self.names.get(name)?.registration.as_ref()?.grant
    }

    /// Called by the serving graph on a direct check from the authority.
    /// The graph must still be serving the checked instance.
    pub fn answer(&self, _now: Time, bytes: &[u8]) -> Result<Vec<u8>, Error> {
        let check = Check::read(bytes, false, self.settings)?;
        if check.process != self.process || self.serving(&check.name) != Some(check.grant) {
            return Err(Error::Unexpected("locator challenge"));
        }
        Ok(check.encode(true))
    }

    /// Handle a discovery message and return its local effect exactly once.
    pub fn receive(
        &mut self,
        now: Time,
        peer: Peer,
        bytes: &[u8],
    ) -> Result<Option<Notice>, Error> {
        let Some(message) = self.active(peer)?.read(now, bytes)? else {
            return Ok(None);
        };
        let notice = match message {
            Message::Cancelled(_) => {
                self.active(peer)?.commit();
                return Ok(None);
            }
            Message::Decision(name, owner) => {
                let interest = self
                    .names
                    .get_mut(&name)
                    .ok_or(Error::Unexpected("registration"))?;
                let r = interest
                    .registration
                    .as_mut()
                    .ok_or(Error::Unexpected("decision"))?;
                if owner.process == self.process {
                    if r.address != owner.address
                        || r.grant.is_some()
                        || !interest.fence.accept(owner.process, owner.grant)
                    {
                        return Err(Error::Unexpected("grant"));
                    }
                    r.grant = Some(owner.grant);
                    Notice::Granted(name, owner.grant)
                } else {
                    if r.grant.is_some_and(|g| g >= owner.grant) {
                        return Err(Error::Unexpected("retirement"));
                    }
                    let serving = r.grant.is_some();
                    if !interest.fence.accept(owner.process, owner.grant) {
                        if serving {
                            return Err(Error::Unexpected("obsolete retirement"));
                        }
                        interest.registration = None;
                        self.active(peer)?.commit();
                        return Ok(Some(Notice::Stale(name)));
                    }
                    interest.registration = None;
                    if interest.watch {
                        interest.known = Some(owner.clone());
                    }
                    if serving {
                        Notice::Retired(name, owner)
                    } else {
                        Notice::Rejected(name, owner)
                    }
                }
            }
            Message::Current(name, owner) => {
                let interest = self
                    .names
                    .get_mut(&name)
                    .filter(|i| i.watch)
                    .ok_or(Error::Unexpected("unwatched name"))?;
                if let Some(o) = &owner
                    && !interest.fence.accept(o.process, o.grant)
                {
                    // A recovering directory may not yet have heard our last owner.
                    interest.known = None;
                    Notice::Stale(name)
                } else {
                    interest.known.clone_from(&owner);
                    Notice::Current(name, owner)
                }
            }
            _ => return Err(Error::Unexpected("locator reply")),
        };
        self.active(peer)?.commit();
        Ok(Some(notice))
    }

    /// First replay, retransmission, heartbeat or session expiry.
    pub fn deadline(&self) -> Option<Time> {
        self.resume
            .into_iter()
            .chain(self.session.as_ref().map(Session::deadline))
            .min()
    }

    /// End the random delay. Drain poll for retries and expiry.
    pub fn tick(&mut self, now: Time) {
        if self.resume.is_some_and(|due| now >= due) {
            self.resume = None;
        }
    }

    /// Drain after each input. Replay resumes as acknowledgements make room.
    pub fn poll(&mut self, now: Time) -> Option<Traffic> {
        let session = self.session.as_mut()?;
        if self.resume.is_none() && !session.expired(now) {
            for (name, i) in &mut self.names {
                if !session.room() {
                    break;
                }
                if let Some(r) = &mut i.registration
                    && r.pending
                {
                    session.send(Message::Register(name.clone(), r.address.clone(), r.grant));
                    r.pending = false;
                }
                if session.room() && i.pending {
                    session.send(Message::Watch(name.clone()));
                    i.pending = false;
                }
            }
        }
        let traffic = session.poll(now)?;
        if matches!(traffic, Traffic::Close(_)) {
            self.session = None;
            self.resume = None;
        }
        Some(traffic)
    }
}
