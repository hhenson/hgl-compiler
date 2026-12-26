//! The serving side of #3532. Each process pins its own unacknowledged
//! suffix, sharing the immutable bodies (hgl_std#127 points 10 and 11).

use super::message::{self, ACK, BATCH, BATCH_HEADER, JOIN, LEAVE, RECORD};
use super::{Binding, Bytes, Message, Reason, Settings, limit};
use crate::{Error, ProcessId, Time};
use std::collections::{BTreeMap, VecDeque};

/// An ordered channel abort (#3532.3). Use reserved control capacity even
/// if no more data can be sent. Finish the committed frame, cancel unsent
/// fragments and discard incomplete assembly before delivering the payload.
#[derive(Debug)]
pub struct Abort {
    /// Only this process loses the selection.
    pub process: ProcessId,
    /// Channel to abort.
    pub binding: Binding,
    /// Why the writer stopped this interest.
    pub reason: Reason,
    join: u64,
}

impl Abort {
    /// Carry these bytes with the abort. Deliver them to
    /// [super::Reader::aborted] after all complete messages before it.
    #[must_use]
    pub fn payload(&self) -> [u8; 10] {
        message::abort(self.join, self.reason)
    }
}

/// Current state and the independent interests in one selection.
pub struct Writer {
    settings: Settings,
    // None means a fresh sample would exceed the byte budget. Even a
    // writer with no readers keeps no unbounded snapshot.
    current: Option<Bytes>,
    peers: BTreeMap<ProcessId, Peer>,
}

struct Peer {
    binding: Binding,
    join: u64,
    active: Option<Backlog>,
    broken: Option<Reason>,
}

#[derive(Default)]
struct Backlog {
    pending: VecDeque<(Time, Bytes)>,
    bytes: usize,
    received: u64,
    emitted: u64,
    // Only a single cycle can span turns. A lag abort drops its cursor.
    filling: Option<Message>,
}

impl Backlog {
    fn deadline(&self, settings: Settings) -> Option<Time> {
        self.pending.front().map(|(at, _)| at.after(settings.age))
    }

    fn acknowledge(&mut self, through: u64) -> Result<(), Error> {
        if through > self.emitted {
            return Err(Error::Unexpected("receipt ahead of sent cycles"));
        }
        while self.received < through {
            let (_, body) = self
                .pending
                .pop_front()
                .expect("sent cycles remain until receipt");
            self.bytes -= RECORD + body.len();
            self.received += 1;
        }
        Ok(())
    }

    fn fill(&mut self, join: u64, max: u32, block: &mut [u8]) -> Option<(usize, bool)> {
        // The sent prefix is still in the deque until acknowledged.
        let offset = (self.emitted - self.received) as usize;
        if offset == self.pending.len() {
            return None;
        }
        if block.is_empty() {
            return Some((0, false));
        }
        if let Some(cursor) = &mut self.filling {
            let (used, done) = cursor.fill(block);
            if done {
                self.emitted += 1;
                self.filling = None;
            }
            return Some((used, done));
        }

        // #3532.3,5. An abort discards a whole unfinished message. Add
        // another cycle only if the entire batch can finish this turn.
        let mut room = block.len().saturating_sub(BATCH_HEADER);
        let mut count = 0;
        for (_, body) in self.pending.range(offset..).take(max as usize) {
            let Some(rest) = room.checked_sub(RECORD + body.len()) else {
                break;
            };
            room = rest;
            count += 1;
        }
        let count = count.max(1);
        let mut fields = (self.emitted + 1).to_be_bytes().to_vec();
        fields.extend((count as u32).to_be_bytes());
        let mut out = Message::new(BATCH, join, &fields);
        for (i, (_, body)) in self.pending.range(offset..offset + count).enumerate() {
            out.cycle(self.emitted == 0 && i == 0, body.clone());
        }
        let (used, done) = out.fill(block);
        if done {
            self.emitted += count as u64;
        } else {
            self.filling = Some(out);
        }
        Some((used, done))
    }
}

impl Peer {
    fn stop(&mut self, reason: Reason) {
        if self.active.take().is_some() {
            self.broken = Some(reason);
        }
    }

    fn expire(&mut self, now: Time, settings: Settings) {
        if self
            .active
            .as_ref()
            .and_then(|a| a.deadline(settings))
            .is_some_and(|t| t <= now)
        {
            self.stop(Reason::Age);
        }
    }

    fn push(&mut self, now: Time, bytes: &Bytes, settings: Settings) {
        self.expire(now, settings);
        let Some(a) = &mut self.active else { return };
        let total = a.bytes.saturating_add(RECORD).saturating_add(bytes.len());
        if now.after(settings.age) <= now {
            self.stop(Reason::Age);
        } else if a.pending.len() + 1 >= settings.cycles {
            self.stop(Reason::Cycles);
        } else if total >= settings.bytes || bytes.len() > u32::MAX as usize {
            self.stop(Reason::Bytes);
        } else if a.received.checked_add(a.pending.len() as u64 + 1).is_none() {
            self.stop(Reason::Exhausted);
        } else {
            a.pending.push_back((now, bytes.clone()));
            a.bytes = total;
        }
    }

    fn control(
        &mut self,
        now: Time,
        mut input: &[u8],
        current: Option<&Bytes>,
        settings: Settings,
    ) -> Result<(), Error> {
        let (kind, join) = message::header(&mut input)?;
        if join < self.join {
            return Ok(());
        }
        match kind {
            JOIN | LEAVE => {
                message::end(input)?;
                if join > self.join || kind == LEAVE {
                    // A leave can arrive before its join. Keep the number
                    // even when the peer no longer holds any cycles.
                    self.join = join;
                    // A new join cannot splice its sample into the previous
                    // join's half-written batch. Retire the channel first.
                    if self.active.as_ref().is_some_and(|a| a.filling.is_some()) {
                        self.stop(Reason::Withdrawn);
                        return Ok(());
                    }
                    self.active = (kind == JOIN).then(Backlog::default);
                    if let Some(sample) = current {
                        self.push(now, sample, settings);
                    } else {
                        self.stop(Reason::Bytes);
                    }
                }
            }
            ACK if join == self.join => {
                let through = u64::from_be_bytes(message::take(&mut input)?);
                message::end(input)?;
                if let Some(a) = &mut self.active {
                    a.acknowledge(through)?;
                }
            }
            _ => return Err(Error::Unexpected("feed control")),
        }
        Ok(())
    }
}

fn retainable(settings: Settings, current: Bytes) -> Option<Bytes> {
    (current.len() < settings.bytes && u32::try_from(current.len()).is_ok()).then_some(current)
}

impl Writer {
    /// Start at the given cycle boundary. A zero batch size cannot progress.
    pub fn new(settings: Settings, current: Bytes) -> Result<Self, Error> {
        if settings.batch == 0 {
            return Err(Error::Malformed("zero batch size"));
        }
        Ok(Self {
            settings,
            current: retainable(settings, current),
            peers: BTreeMap::new(),
        })
    }

    /// Register one authenticated channel. Detach the old one before replacing it.
    pub fn attach(
        &mut self,
        _now: Time,
        process: ProcessId,
        binding: Binding,
    ) -> Result<(), Error> {
        if self.peers.contains_key(&process) {
            return Err(Error::Unexpected("duplicate process"));
        }
        if self.peers.len() >= self.settings.peers {
            return Err(limit(self.peers.len() + 1, self.settings.peers));
        }
        self.peers.insert(
            process,
            Peer {
                binding,
                join: 0,
                active: None,
                broken: None,
            },
        );
        Ok(())
    }

    /// Drop all claims of this channel on loss or close.
    pub fn detach(&mut self, _now: Time, process: ProcessId, binding: Binding) {
        if self
            .peers
            .get(&process)
            .is_some_and(|p| p.binding == binding)
        {
            self.peers.remove(&process);
        }
    }

    /// Accept a join, leave or cumulative receipt from this process.
    /// Close the offending channel on an error.
    pub fn receive(
        &mut self,
        now: Time,
        process: ProcessId,
        binding: Binding,
        input: &[u8],
    ) -> Result<(), Error> {
        let peer = self
            .peers
            .get_mut(&process)
            .filter(|p| p.binding == binding)
            .ok_or(Error::Unexpected("feed binding"))?;
        peer.expire(now, self.settings);
        // An incoming control cannot rescind a committed abort.
        if peer.broken.is_some() {
            return Ok(());
        }
        peer.control(now, input, self.current.as_ref(), self.settings)
    }

    /// Commit a whole cycle. New joins sample the result. Existing readers
    /// see just the change, once. A replacement can use the same bytes twice.
    pub fn publish(&mut self, now: Time, current: Bytes, change: Bytes) {
        self.current = retainable(self.settings, current);
        for peer in self.peers.values_mut() {
            peer.push(now, &change, self.settings);
        }
    }

    /// Stop all current interests with an explicit reason.
    pub fn withdraw(&mut self, now: Time) {
        self.tick(now);
        for peer in self.peers.values_mut() {
            peer.stop(Reason::Withdrawn);
        }
    }

    /// A process with an active subscription, even if it is caught up.
    #[must_use]
    pub fn subscribed(&self, process: ProcessId) -> bool {
        self.peers.get(&process).is_some_and(|p| p.active.is_some())
    }

    /// Drain after every input, independently of data credit. An abort
    /// retires this binding. Attach a fresh one before resubscribing.
    pub fn poll_abort(&mut self) -> Option<Abort> {
        let (&process, peer) = self.peers.iter().find(|(_, p)| p.broken.is_some())?;
        let abort = Abort {
            process,
            binding: peer.binding,
            join: peer.join,
            reason: peer.broken?,
        };
        self.peers.remove(&process);
        Some(abort)
    }

    /// Fill at most one message in the credited block. Return the bytes
    /// written and whether the message is complete, or None if idle.
    /// Only a single cycle can span blocks. Resume it on the next turn.
    pub fn poll(&mut self, process: ProcessId, block: &mut [u8]) -> Option<(usize, bool)> {
        let p = self.peers.get_mut(&process)?;
        p.active.as_mut()?.fill(p.join, self.settings.batch, block)
    }

    /// When the first unacknowledged cycle expires.
    #[must_use]
    pub fn deadline(&self) -> Option<Time> {
        self.peers
            .values()
            .filter_map(|p| p.active.as_ref()?.deadline(self.settings))
            .min()
    }

    /// End only those subscriptions whose oldest cycle has expired.
    pub fn tick(&mut self, now: Time) {
        for peer in self.peers.values_mut() {
            peer.expire(now, self.settings);
        }
    }
}
