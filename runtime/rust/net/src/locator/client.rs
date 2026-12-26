//! Process-local interests survive discovery loss, including the last route.
use super::messages::{Check, Message, Session};
use super::{
    Error, Fence, Grant, Holder, Owner, Peer, Position, ProcessId, SessionId, Settings, Time,
    Traffic, full,
};
use std::collections::{BTreeMap, VecDeque};
use std::ops::Bound::{Excluded, Included, Unbounded};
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
    /// No capacity for this registration. Other requests continue.
    Full(String),
    /// The attempt's epoch ended. Only an explicit new claim can compete.
    Expired(String),
    /// No capacity for this watch on this session. Keep the live binding
    /// and retry the watch on reconnect.
    WatchFull(String),
    /// The saved registration has been withdrawn. Stop this service.
    Withdrawn(String),
    /// The holder has not reported a route. Continue a matching binding.
    /// A different holder breaks the old binding even before a route arrives.
    Waiting(String, Holder),
    /// The watched name was explicitly withdrawn. Its old binding is gone.
    WatchWithdrawn(String),
    /// Reported route, or None for a name never granted. A change breaks
    /// the old binding and discards its payloads before any new delivery.
    Current(String, Option<Owner>),
    /// Only an older grant has reported since restart. Keep watching.
    Stale(String),
}

/// Opaque engine handles waiting for core, bounded per watched name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    /// One queued update.
    Update(u64),
    /// One queued reply.
    Reply(u64),
}

#[derive(Debug)]
struct Registration {
    epoch: Option<u32>,
    address: String,
    route: String,
    grant: Option<Grant>,
    pending: bool,
    sent: Option<Time>,
}

#[derive(Default, Debug)]
struct Interest {
    start: u64,
    registration: Option<Registration>,
    watch: bool,
    pending: bool,
    known: Option<Owner>,
    fence: Fence,
    position: Option<Position>,
    queue: VecDeque<Delivery>,
}

impl Interest {
    fn withdraw(&mut self, run: u32) {
        self.fence.withdraw(run);
        self.install(None);
    }

    // One ordered cut. A handle already taken belongs to core.
    fn install(&mut self, owner: Option<Owner>) {
        if self.known.as_ref().map(Owner::holder) != owner.as_ref().map(Owner::holder) {
            self.queue.clear();
        }
        self.known = owner;
    }
}

/// The discovery part of one process start.
#[derive(Debug)]
pub struct Client {
    process: ProcessId,
    epoch: u32,
    settings: Settings,
    names: BTreeMap<String, Interest>,
    replay_from: String,
    session: Option<Session>,
    resume: Option<Time>,
}

impl Client {
    /// Start with no discovery session.
    pub fn new(process: ProcessId, settings: Settings) -> Result<Self, Error> {
        Ok(Self {
            process,
            epoch: 0,
            settings: settings.validate()?,
            names: BTreeMap::new(),
            replay_from: String::new(),
            session: None,
            resume: None,
        })
    }

    /// Use a fresh session, its authenticated locator epoch and a random delay.
    pub fn connect(
        &mut self,
        now: Time,
        session: SessionId,
        epoch: u32,
        delay: Duration,
    ) -> Result<(), Error> {
        if self.session.is_some() || epoch < self.epoch || delay > self.settings.spread {
            return Err(Error::Unexpected("discovery reconnect"));
        }
        let peer = Peer {
            process: self.process,
            session,
        };
        self.session = Some(Session::new(now, peer, self.settings, epoch));
        self.epoch = epoch;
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

    /// Claim a name. The address is saved for challenges and is also the
    /// first advertised route. Only the latter may change under this grant.
    pub fn register(&mut self, _now: Time, name: &str, address: &str) -> Result<(), Error> {
        self.settings.field(address)?;
        let entry = self.interest(name)?;
        if entry.registration.is_some() {
            return Err(Error::Unexpected("duplicate registration"));
        }
        entry.start = entry
            .start
            .checked_add(1)
            .ok_or(Error::Unexpected("renew process start"))?;
        entry.registration = Some(Registration {
            epoch: None,
            address: address.to_owned(),
            route: address.to_owned(),
            grant: None,
            pending: true,
            sent: None,
        });
        Ok(())
    }

    /// Report a new caller route for a running service, even across an
    /// outage. The durable address for direct challenges stays fixed.
    pub fn report_route(&mut self, _now: Time, name: &str, route: &str) -> Result<(), Error> {
        self.settings.field(route)?;
        let r = self
            .interest_mut(name)?
            .registration
            .as_mut()
            .filter(|r| r.grant.is_some())
            .ok_or(Error::Unexpected("no running service"))?;
        if r.route != route {
            r.route = route.to_owned();
            r.pending = true;
        }
        Ok(())
    }

    /// Latest applied snapshot or change for this name, across reconnects.
    pub fn position(&self, name: &str) -> Option<Position> {
        self.names.get(name)?.position
    }

    /// Lookup and keep watching. Watch and snapshot are one operation.
    /// A full session reports [`Notice::WatchFull`]. The next session
    /// replays all interests, starting at the last refused name.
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

    /// Queue only for the current binding, including both starts and address.
    pub fn enqueue(
        &mut self,
        _now: Time,
        name: &str,
        owner: &Owner,
        item: Delivery,
    ) -> Result<(), Error> {
        let i = self
            .names
            .get_mut(name)
            .filter(|i| i.known.as_ref() == Some(owner))
            .ok_or(Error::Unexpected("retired route"))?;
        if i.queue.len() >= self.settings.deliveries {
            return Err(full(i.queue.len() + 1, self.settings.deliveries));
        }
        i.queue.push_back(item);
        Ok(())
    }

    /// Transfer the next handle to core. A route change drops the untaken suffix.
    pub fn take(&mut self, _now: Time, name: &str) -> Option<Delivery> {
        self.names.get_mut(name)?.queue.pop_front()
    }

    /// The grant under which this process is currently serving.
    pub fn serving(&self, name: &str) -> Option<Grant> {
        self.names.get(name)?.registration.as_ref()?.grant
    }

    /// Called by the live graph on an authenticated check from the authority.
    /// The check can overtake the committed grant reply. The exact graph
    /// may prove presence while it waits, without starting service.
    pub fn answer(&self, _now: Time, bytes: &[u8]) -> Result<Vec<u8>, Error> {
        let check = Check::read(bytes, false, self.settings)?;
        self.graph_answer(check)
    }

    /// Called by the serving graph for a check on its authenticated
    /// discovery session. A registration report itself never answers.
    pub fn answer_on_session(
        &mut self,
        now: Time,
        peer: Peer,
        bytes: &[u8],
    ) -> Result<Vec<u8>, Error> {
        let check = Check::read(bytes, false, self.settings)?;
        if check.epoch != self.epoch {
            return Err(Error::Unexpected("challenge run"));
        }
        self.activity(now, peer, true)?;
        self.graph_answer(check)
    }

    fn graph_answer(&self, check: Check) -> Result<Vec<u8>, Error> {
        let i = self
            .names
            .get(&check.name)
            .ok_or(Error::Unexpected("locator challenge"))?;
        let matches_grant = i.registration.as_ref().is_some_and(|r| match r.grant {
            Some(grant) => grant == check.grant,
            None => r.epoch.is_some_and(|run| {
                // A watch may already have observed our own grant. Check
                // the fence without advancing it on a liveness probe.
                run <= check.epoch
                    && u64::from(run) == check.grant.0 >> 32
                    && check.grant.0 as u32 != 0
                    && i.fence.clone().accepts_holder(Holder {
                        process: check.process,
                        start: check.start,
                        grant: check.grant,
                    })
            }),
        });
        if check.process != self.process
            || check.epoch < self.epoch
            || i.start != check.start
            || !matches_grant
        {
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
        let Some((message, revision)) = self.active(peer)?.read(now, bytes)? else {
            return Ok(None);
        };
        let position = Position {
            run: self.epoch,
            revision,
        };
        let watch = message.watch_name().map(str::to_owned);
        if let Some(name) = &watch
            && self.position(name).is_some_and(|old| old > position)
        {
            return Err(Error::Unexpected("regressing watch position"));
        }
        let result = self.apply(now, message)?;
        if let Some(name) = watch {
            self.watched(&name)?.position = Some(position);
        }
        self.active(peer)?.commit(revision);
        Ok(result)
    }

    fn apply(&mut self, now: Time, message: Message) -> Result<Option<Notice>, Error> {
        let run = self.epoch;
        let withdrawn = matches!(message, Message::Withdrawn(..));
        let expired = matches!(message, Message::Expired(..));
        let notice = match message {
            Message::WatchFull(name) => {
                self.watched(&name)?;
                // The session's watch slots stay full until disconnect.
                // Rotate replay so a full prefix cannot starve this name.
                self.replay_from.clone_from(&name);
                Notice::WatchFull(name)
            }
            Message::Withdrawn(name, start)
            | Message::Full(name, start)
            | Message::Expired(name, start) => {
                let i = self.interest_mut(&name)?;
                if i.start != start || i.registration.is_none() {
                    return Ok(None);
                }
                if withdrawn {
                    i.registration = None;
                    i.withdraw(run);
                    Notice::Withdrawn(name)
                } else {
                    if i.registration.as_ref().is_some_and(|r| r.grant.is_some()) {
                        return Err(Error::Unexpected("refusal of running service"));
                    }
                    i.registration = None;
                    if expired {
                        Notice::Expired(name)
                    } else {
                        Notice::Full(name)
                    }
                }
            }
            Message::Decision(name, start, owner, valid) => {
                let process = self.process;
                let i = self.interest_mut(&name)?;
                // A recheck and the unsolicited retirement can cross.
                if i.start != start || i.registration.is_none() {
                    return Ok(None);
                }
                let r = i
                    .registration
                    .as_mut()
                    .ok_or(Error::Unexpected("decision"))?;
                if owner.process == process && owner.start == start {
                    if r.address != owner.address || r.grant.is_some() {
                        return Err(Error::Unexpected("grant"));
                    }
                    let sent = r.sent.ok_or(Error::Unexpected("unsolicited grant"))?;
                    if now >= sent.after(valid) {
                        // Received after the offer could have been superseded.
                        // Retry the same attempt. Only a new check may activate it.
                        r.pending = true;
                        return Ok(None);
                    }
                    if !i.fence.accepts_holder(owner.holder()) {
                        return Err(Error::Unexpected("obsolete grant"));
                    }
                    r.grant = Some(owner.grant);
                    if i.known
                        .as_ref()
                        .is_some_and(|o| o.holder() != owner.holder())
                    {
                        i.install(None);
                    }
                    Notice::Granted(name, owner.grant)
                } else {
                    if r.grant.is_some_and(|g| g >= owner.grant) {
                        return Err(Error::Unexpected("retirement"));
                    }
                    let serving = r.grant.is_some();
                    if !i.fence.accepts_holder(owner.holder()) {
                        return Err(Error::Unexpected("obsolete decision"));
                    }
                    i.registration = None;
                    // A saved decision may identify a holder that has yet to
                    // report after restart. Only a watch supplies a live route.
                    if i.known
                        .as_ref()
                        .is_some_and(|o| o.holder() != owner.holder())
                    {
                        i.install(None);
                    }
                    if serving {
                        Notice::Retired(name, owner)
                    } else {
                        Notice::Rejected(name, owner)
                    }
                }
            }
            Message::WatchWithdrawn(name) => {
                self.watched(&name)?.withdraw(run);
                Notice::WatchWithdrawn(name)
            }
            Message::Waiting(name, holder) => {
                let i = self.watched(&name)?;
                if !i.fence.accepts_holder(holder) {
                    i.install(None);
                    Notice::Stale(name)
                } else {
                    if i.known.as_ref().is_some_and(|o| o.holder() != holder) {
                        i.install(None);
                    }
                    Notice::Waiting(name, holder)
                }
            }
            Message::Current(name, owner) => {
                let i = self.watched(&name)?;
                // A previously granted name has a durable record even if
                // withdrawn. "Never granted" here means history regressed.
                if owner.as_ref().map_or(i.fence.has_history(), |o| {
                    !i.fence.accepts_holder(o.holder())
                }) {
                    i.install(None);
                    Notice::Stale(name)
                } else {
                    i.install(owner.clone());
                    Notice::Current(name, owner)
                }
            }
            _ => return Err(Error::Unexpected("locator reply")),
        };
        Ok(Some(notice))
    }

    fn watched(&mut self, name: &str) -> Result<&mut Interest, Error> {
        self.names
            .get_mut(name)
            .filter(|i| i.watch)
            .ok_or(Error::Unexpected("unwatched name"))
    }

    fn interest_mut(&mut self, name: &str) -> Result<&mut Interest, Error> {
        self.names
            .get_mut(name)
            .ok_or(Error::Unexpected("unknown interest"))
    }

    /// First replay, retransmission, heartbeat or session expiry.
    pub fn deadline(&self) -> Option<Time> {
        self.resume
            .into_iter()
            .chain(self.session.as_ref().and_then(|s| s.deadline(false)))
            .min()
    }

    /// End the random delay. Drain poll for retries and expiry.
    pub fn tick(&mut self, now: Time) {
        if let Some(session) = &mut self.session {
            session.tick(now);
        }
        if self.resume.is_some_and(|due| now >= due) {
            self.resume = None;
        }
    }

    /// Drain after each input. Replay resumes as acknowledgements make room.
    pub fn poll(&mut self, now: Time) -> Option<Traffic> {
        let session = self.session.as_mut()?;
        if self.resume.is_none() && !session.expired(now) {
            // Walk from the last refusal to the end, then wrap once.
            // The empty initial cursor sorts before every valid name.
            let start = self.replay_from.as_str();
            'replay: for range in [(Included(start), Unbounded), (Unbounded, Excluded(start))] {
                for (name, i) in self.names.range_mut::<str, _>(range) {
                    if !session.room() {
                        break 'replay;
                    }
                    if let Some(r) = &mut i.registration
                        && r.pending
                    {
                        session.send(Message::Register(
                            name.clone(),
                            r.address.clone(),
                            i.start,
                            *r.epoch.get_or_insert(self.epoch),
                            r.grant,
                            r.route.clone(),
                        ));
                        r.sent = Some(now);
                        r.pending = false;
                    }
                    if session.room() && i.pending {
                        session.send(Message::Watch(name.clone()));
                        i.pending = false;
                    }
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
