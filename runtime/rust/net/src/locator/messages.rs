//! Bounded discovery messages and the two ends' common session state.
use super::{Error, Grant, Holder, Owner, Peer, ProcessId, Settings, Time, Traffic};
use crate::wire::{Reader, Writer};
use std::collections::VecDeque;
use std::time::Duration;

#[derive(Clone, Debug)]
pub(super) enum Message {
    Register(String, String, u64, u32, Option<Grant>, String),
    Watch(String),
    Decision(String, u64, Owner, Duration),
    Current(String, Option<Owner>),
    Waiting(String, Holder),
    Full(String, u64),
    Withdrawn(String, u64),
    WatchFull(String),
    WatchWithdrawn(String),
    Expired(String, u64),
}

fn text(r: &mut Reader<'_>, s: Settings) -> Result<String, Error> {
    let value = r.text(s.text)?;
    s.field(value)?;
    Ok(value.to_owned())
}

fn holder(r: &mut Reader<'_>) -> Result<Holder, Error> {
    let process = ProcessId(r.u128()?);
    let start = r.u64()?;
    let grant = Grant(r.u64()?);
    if grant.0 as u32 == 0 || start == 0 {
        return Err(Error::Malformed("grant"));
    }
    Ok(Holder {
        process,
        start,
        grant,
    })
}

fn owner(r: &mut Reader<'_>, s: Settings) -> Result<Owner, Error> {
    let Holder {
        process,
        start,
        grant,
    } = holder(r)?;
    Ok(Owner {
        process,
        start,
        grant,
        address: text(r, s)?,
    })
}

impl Message {
    pub fn watch_name(&self) -> Option<&str> {
        match self {
            Self::Current(n, _) | Self::Waiting(n, _) | Self::WatchWithdrawn(n) => Some(n),
            _ => None,
        }
    }

    fn write(&self, w: &mut Writer) {
        let (tag, name) = match self {
            Self::Register(n, ..) => (2, n),
            Self::Watch(n) => (3, n),
            Self::Decision(n, ..) => (4, n),
            Self::Current(n, Some(_)) => (5, n),
            Self::Current(n, None) => (6, n),
            Self::Full(n, _) => (9, n),
            Self::Withdrawn(n, _) => (10, n),
            Self::WatchFull(n) => (11, n),
            Self::Waiting(n, _) => (12, n),
            Self::Expired(n, _) => (13, n),
            Self::WatchWithdrawn(n) => (14, n),
        };
        w.u8(tag);
        w.bytes(name.as_bytes());
        match self {
            Self::Register(_, address, start, epoch, grant, route) => {
                w.bytes(address.as_bytes());
                w.bytes(route.as_bytes());
                w.u64(*start);
                w.u32(*epoch);
                w.u64(grant.map_or(0, |g| g.0));
            }
            Self::Full(_, start) | Self::Withdrawn(_, start) | Self::Expired(_, start) => {
                w.u64(*start)
            }
            Self::Waiting(_, h) => {
                w.u128(h.process.0);
                w.u64(h.start);
                w.u64(h.grant.0);
            }
            Self::Decision(_, _, o, _) | Self::Current(_, Some(o)) => {
                w.u128(o.process.0);
                w.u64(o.start);
                w.u64(o.grant.0);
                w.bytes(o.address.as_bytes());
                if let Self::Decision(_, start, _, valid) = self {
                    w.u64(*start);
                    w.u64(valid.as_secs());
                    w.u32(valid.subsec_nanos());
                }
            }
            _ => {}
        }
    }

    fn read(tag: u8, r: &mut Reader<'_>, s: Settings) -> Result<Self, Error> {
        let name = text(r, s)?;
        Ok(match tag {
            2 => {
                let address = text(r, s)?;
                let route = text(r, s)?;
                let start = r.u64()?;
                if start == 0 {
                    return Err(Error::Malformed("implementation start"));
                }
                let epoch = r.u32()?;
                let grant = r.u64()?;
                Self::Register(
                    name,
                    address,
                    start,
                    epoch,
                    (grant != 0).then_some(Grant(grant)),
                    route,
                )
            }
            3 => Self::Watch(name),
            4 => {
                let holder = owner(r, s)?;
                let start = r.u64()?;
                let secs = r.u64()?;
                let nanos = r.u32()?;
                if nanos >= 1_000_000_000 {
                    return Err(Error::Malformed("activation interval"));
                }
                Self::Decision(name, start, holder, Duration::new(secs, nanos))
            }
            5 => Self::Current(name, Some(owner(r, s)?)),
            6 => Self::Current(name, None),
            9 => Self::Full(name, r.u64()?),
            10 => Self::Withdrawn(name, r.u64()?),
            11 => Self::WatchFull(name),
            12 => Self::Waiting(name, holder(r)?),
            13 => Self::Expired(name, r.u64()?),
            14 => Self::WatchWithdrawn(name),
            _ => return Err(Error::Malformed("locator message")),
        })
    }
}

/// Checks travel independently to the service, even during discovery loss.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Check {
    pub epoch: u32,
    pub nonce: u64,
    pub name: String,
    pub process: ProcessId,
    pub start: u64,
    pub grant: Grant,
}

impl Check {
    pub fn encode(&self, reply: bool) -> Vec<u8> {
        let mut w = Writer::new();
        w.u8(if reply { 8 } else { 7 });
        w.u32(self.epoch);
        w.u64(self.nonce);
        w.bytes(self.name.as_bytes());
        w.u128(self.process.0);
        w.u64(self.start);
        w.u64(self.grant.0);
        w.finish()
    }

    pub fn read(bytes: &[u8], reply: bool, s: Settings) -> Result<Self, Error> {
        let mut r = Reader::new(bytes);
        if r.u8()? != if reply { 8 } else { 7 } {
            return Err(Error::Malformed("locator check"));
        }
        let check = Self {
            epoch: r.u32()?,
            nonce: r.u64()?,
            name: text(&mut r, s)?,
            process: ProcessId(r.u128()?),
            start: r.u64()?,
            grant: Grant(r.u64()?),
        };
        r.end()?;
        Ok(check)
    }
}

#[derive(Clone, Debug)]
struct Pending {
    seq: u64,
    revision: u64,
    message: Message,
    retry: Option<Time>,
    break_at: Option<Time>,
}

#[derive(Clone, Debug)]
pub(super) struct Session {
    pub peer: Peer,
    run: u32,
    pub closing: bool,
    settings: Settings,
    queue: VecDeque<Pending>,
    sent: u64,
    received: u64,
    // A cumulative ACK covers the exact watch position at its sequence.
    // Zero means that no snapshot has crossed this session yet.
    sent_revision: u64,
    applied_revision: u64,
    ack: bool,
    beat: Time,
    dead: Time,
}

impl Session {
    pub fn new(now: Time, peer: Peer, settings: Settings, run: u32) -> Self {
        Self {
            peer,
            run,
            settings,
            queue: VecDeque::new(),
            sent: 0,
            received: 0,
            sent_revision: 0,
            applied_revision: 0,
            ack: false,
            closing: false,
            beat: now.after(settings.heartbeat),
            dead: now.after(settings.dead),
        }
    }

    fn expiry(&self) -> Time {
        self.queue
            .front()
            .and_then(|p| p.break_at)
            .map_or(self.dead, |end| end.min(self.dead))
    }

    pub fn expired(&self, now: Time) -> bool {
        // Polling between inputs at D must leave the remaining peers open.
        self.closing || now > self.expiry()
    }

    pub fn tick(&mut self, now: Time) {
        self.closing |= now >= self.expiry();
    }

    pub fn activity(&mut self, now: Time, inbound: bool) -> Result<(), Error> {
        // #134 §3. At equality inbound progress counts until tick retires
        // the session. Sending alone must never extend the receive deadline.
        if self.expired(now) {
            return Err(Error::Unexpected("closed discovery session"));
        }
        if inbound {
            self.dead = now.after(self.settings.dead);
        } else {
            self.beat = now.after(self.settings.heartbeat);
        }
        Ok(())
    }

    pub fn room(&self) -> bool {
        self.queue.len() < self.settings.window && !self.closing
    }

    pub fn watch(&mut self, revision: u64, message: Message) {
        self.sent_revision = revision;
        self.send(message);
    }

    pub fn send(&mut self, message: Message) {
        let Some(seq) = self.sent.checked_add(1).filter(|_| self.room()) else {
            self.closing = true;
            return;
        };
        self.sent = seq;
        self.queue.push_back(Pending {
            seq,
            revision: self.sent_revision,
            message,
            retry: None,
            break_at: None,
        });
    }

    pub fn deadline(&self, blocked: bool) -> Option<Time> {
        if self.closing {
            return None;
        }
        if blocked {
            return Some(self.expiry());
        }
        Some(
            self.queue
                .iter()
                .filter_map(|p| p.retry)
                .fold(self.expiry().min(self.beat), Time::min),
        )
    }

    pub fn poll(&mut self, now: Time) -> Option<Traffic> {
        if self.expired(now) {
            return Some(Traffic::Close(self.peer));
        }
        let next = self
            .queue
            .iter_mut()
            .find(|p| p.retry.is_none_or(|due| now >= due));
        if next.is_none() && !self.ack && now < self.beat {
            return None;
        }
        let mut w = Writer::new();
        w.u128(self.peer.process.0);
        w.u64(self.peer.session.0);
        w.u32(self.run);
        w.u64(self.received);
        w.u64(self.applied_revision);
        if let Some(p) = next {
            w.u64(p.seq);
            w.u64(p.revision);
            p.message.write(&mut w);
            // Even a lost final change must break discovery if unrelated
            // traffic keeps the heartbeat alive but no ack ever arrives.
            p.break_at
                .get_or_insert_with(|| now.after(self.settings.dead));
            p.retry = Some(now.after(self.settings.retry));
        } else {
            w.u64(0);
            w.u64(self.sent_revision);
            w.u8(u8::from(self.ack));
        }
        self.ack = false;
        self.beat = now.after(self.settings.heartbeat);
        Some(Traffic::Send(self.peer, w.finish()))
    }

    /// Only advance the receive cursor once the caller accepts this message.
    pub fn read(&mut self, now: Time, bytes: &[u8]) -> Result<Option<(Message, u64)>, Error> {
        let mut r = Reader::new(bytes);
        if r.u128()? != self.peer.process.0 || r.u64()? != self.peer.session.0 {
            return Err(Error::Unexpected("discovery session"));
        }
        // Fence the entire frame before activity, ACK removal or delivery.
        let run = r.u32()?;
        if run < self.run {
            return Ok(None);
        }
        if run != self.run {
            return Err(Error::Unexpected("locator run"));
        }
        let ack = r.u64()?;
        let ack_revision = r.u64()?;
        let seq = r.u64()?;
        let revision = r.u64()?;
        let tag = r.u8()?;
        let message = match (seq, tag) {
            (0, 0 | 1) => None,
            (0, _) | (_, 0 | 1) => return Err(Error::Malformed("discovery sequence")),
            _ => Some(Message::read(tag, &mut r, self.settings)?),
        };
        r.end()?;
        if ack > self.sent
            || self.queue.iter().any(|p| {
                (p.seq <= ack && p.retry.is_none()) || (p.seq == ack && p.revision != ack_revision)
            })
        {
            return Err(Error::Unexpected("discovery acknowledgement"));
        }
        if seq != 0 && self.received.checked_add(1) == Some(seq) {
            let watch = message.as_ref().and_then(Message::watch_name).is_some();
            if revision < self.applied_revision
                || (watch && revision == 0)
                || (!watch && revision != self.applied_revision)
            {
                return Err(Error::Unexpected("watch revision"));
            }
        }
        self.activity(now, true)?;
        while self.queue.front().is_some_and(|p| p.seq <= ack) {
            self.queue.pop_front();
        }
        if seq != 0 && self.received.checked_add(1) != Some(seq) {
            self.ack = true;
            return Ok(None);
        }
        Ok(message.map(|m| (m, revision)))
    }

    pub fn commit(&mut self, revision: u64) {
        self.received += 1;
        self.applied_revision = revision;
        self.ack = true;
    }
}
