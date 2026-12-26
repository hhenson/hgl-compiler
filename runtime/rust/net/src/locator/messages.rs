//! Bounded discovery messages and the two ends' common session state.
use super::{Error, Grant, Owner, Peer, ProcessId, Settings, Time, Traffic};
use crate::wire::{Reader, Writer};
use std::collections::VecDeque;

#[derive(Clone, Debug)]
pub(super) enum Message {
    Register(String, String, Option<Grant>),
    Watch(String),
    Decision(String, Owner),
    Current(String, Option<Owner>),
    Cancelled(String),
}

fn text(r: &mut Reader<'_>, s: Settings) -> Result<String, Error> {
    let value = r.text(s.text)?;
    s.field(value)?;
    Ok(value.to_owned())
}

fn owner(r: &mut Reader<'_>, s: Settings) -> Result<Owner, Error> {
    let process = ProcessId(r.u128()?);
    let grant = Grant(r.u64()?);
    if grant.0 == 0 {
        return Err(Error::Malformed("grant"));
    }
    Ok(Owner {
        process,
        grant,
        address: text(r, s)?,
    })
}

impl Message {
    fn write(&self, w: &mut Writer) {
        let (tag, name) = match self {
            Self::Register(n, ..) => (2, n),
            Self::Watch(n) => (3, n),
            Self::Decision(n, _) => (4, n),
            Self::Current(n, Some(_)) => (5, n),
            Self::Current(n, None) => (6, n),
            Self::Cancelled(n) => (9, n),
        };
        w.u8(tag);
        w.bytes(name.as_bytes());
        match self {
            Self::Register(_, address, grant) => {
                w.bytes(address.as_bytes());
                w.u64(grant.map_or(0, |g| g.0));
            }
            Self::Decision(_, o) | Self::Current(_, Some(o)) => {
                w.u128(o.process.0);
                w.u64(o.grant.0);
                w.bytes(o.address.as_bytes());
            }
            _ => {}
        }
    }

    fn read(tag: u8, r: &mut Reader<'_>, s: Settings) -> Result<Self, Error> {
        let name = text(r, s)?;
        Ok(match tag {
            2 => {
                let address = text(r, s)?;
                let grant = r.u64()?;
                Self::Register(name, address, (grant != 0).then_some(Grant(grant)))
            }
            3 => Self::Watch(name),
            4 => Self::Decision(name, owner(r, s)?),
            5 => Self::Current(name, Some(owner(r, s)?)),
            6 => Self::Current(name, None),
            9 => Self::Cancelled(name),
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
            grant: Grant(r.u64()?),
        };
        r.end()?;
        Ok(check)
    }
}

#[derive(Clone, Debug)]
struct Pending {
    seq: u64,
    message: Message,
    retry: Option<Time>,
}

#[derive(Clone, Debug)]
pub(super) struct Session {
    pub peer: Peer,
    pub closing: bool,
    settings: Settings,
    queue: VecDeque<Pending>,
    sent: u64,
    received: u64,
    ack: bool,
    beat: Time,
    dead: Time,
}

impl Session {
    pub fn new(now: Time, peer: Peer, settings: Settings) -> Self {
        Self {
            peer,
            settings,
            queue: VecDeque::new(),
            sent: 0,
            received: 0,
            ack: false,
            closing: false,
            beat: now.after(settings.heartbeat),
            dead: now.after(settings.dead),
        }
    }

    pub fn expired(&self, now: Time) -> bool {
        self.closing || now >= self.dead
    }

    pub fn activity(&mut self, now: Time, inbound: bool) -> Result<(), Error> {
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

    // If the grant reply was lost, fill its slot without activating the
    // retired owner. If just its ack was lost, the receiver already skipped
    // past this slot. Either way the new decision must follow in order.
    pub fn retire(&mut self, name: &str, old: &Owner, next: &Owner) {
        for pending in &mut self.queue {
            if matches!(&pending.message,Message::Decision(n,o) if n == name && o == old) {
                pending.message = Message::Cancelled(name.to_owned());
                pending.retry = pending.retry.map(|_| Time::default());
            }
        }
        self.send(Message::Decision(name.to_owned(), next.clone()));
    }

    pub fn send(&mut self, message: Message) {
        let Some(seq) = self.sent.checked_add(1).filter(|_| self.room()) else {
            self.closing = true;
            return;
        };
        self.sent = seq;
        self.queue.push_back(Pending {
            seq,
            message,
            retry: None,
        });
    }

    pub fn deadline(&self) -> Time {
        self.queue
            .iter()
            .filter_map(|p| p.retry)
            .fold(self.dead.min(self.beat), Time::min)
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
        w.u64(self.received);
        if let Some(p) = next {
            w.u64(p.seq);
            p.message.write(&mut w);
            p.retry = Some(now.after(self.settings.retry));
        } else {
            w.u64(0);
            w.u8(u8::from(self.ack));
        }
        self.ack = false;
        self.beat = now.after(self.settings.heartbeat);
        Some(Traffic::Send(self.peer, w.finish()))
    }

    /// Only advance the receive cursor once the caller accepts this message.
    pub fn read(&mut self, now: Time, bytes: &[u8]) -> Result<Option<Message>, Error> {
        let mut r = Reader::new(bytes);
        if r.u128()? != self.peer.process.0 || r.u64()? != self.peer.session.0 {
            return Err(Error::Unexpected("discovery session"));
        }
        let ack = r.u64()?;
        let seq = r.u64()?;
        let tag = r.u8()?;
        let message = match (seq, tag) {
            (0, 0 | 1) => None,
            (0, _) | (_, 0 | 1) => return Err(Error::Malformed("discovery sequence")),
            _ => Some(Message::read(tag, &mut r, self.settings)?),
        };
        r.end()?;
        if ack > self.sent || self.queue.iter().any(|p| p.seq <= ack && p.retry.is_none()) {
            return Err(Error::Unexpected("discovery acknowledgement"));
        }
        self.activity(now, true)?;
        while self.queue.front().is_some_and(|p| p.seq <= ack) {
            self.queue.pop_front();
        }
        if seq != 0 && self.received.checked_add(1) != Some(seq) {
            self.ack = true;
            return Ok(None);
        }
        Ok(message)
    }

    pub fn commit(&mut self) {
        self.received += 1;
        self.ack = true;
    }
}
