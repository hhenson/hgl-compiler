//! #3530. One mux per confirmed session, one ordered writer in each direction.
//! Both ends agree on block size and initial byte window. Each record starts
//! with kind, session, direction-wide serial, channel and a u32 (data length
//! or returned credit), in wire order. A gap or replay is a connection error.
//! The owner reports loss, including a missing final record, via [Mux::broken].
//!
//! Call [Mux::ready] when work arrives. Only a credited channel with room for
//! its turn sees a buffer. A short fill still costs a turn. Close cancels
//! unsent work and follows the frozen prefix. The peer answers with its own
//! close unless already closing. Each end observes termination on receipt.
//!
//! Control gets first choice and reserved bytes, even when data is full.
//! Only records already handed to the writer are irrevocable. Limit consecutive
//! controls while data is ready so even continuous control allows progress.
//!
//! # Wait through the last byte (#3530.3)
//!
//! With prompt polling and drain reports at R bytes per unit time, a credited
//! one-turn message behind k eligible channels finishes within
//! `(Q + k*B + M + C)/R`. Q is the queue limit, B the block limit, M the
//! message size including headers, C the intervening control bytes (at most
//! `(k+1)*control_burst*(HEADER+envelope_bytes)`). Each predecessor can go
//! only once. Use smaller turn sizes when known. No finite time follows
//! during a stall or without credit.
//!
//! For example, at 62,500 bytes/ms with default limits, two bulk senders,
//! twenty 32-byte messages and controls only in the reverse direction, the
//! last small message takes at most (65,536 + 2×16,384 + 20×61)/62,500 ms.

use crate::wire::Reader;
use crate::{ChannelId, Error, ProcessId, SessionId, Time};
use std::collections::{BTreeMap, VecDeque};

/// Encoded bytes of a control or the prefix of a data block.
pub const HEADER: usize = 1 + 8 + 8 + 8 + 4;

const OPEN: u8 = 1;
const DATA: u8 = 2;
const CREDIT: u8 = 3;
const CLOSE: u8 = 4;
const BEAT: u8 = 5;

/// Per-session limits. Counts include both locally and remotely opened channels.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// Simultaneous channels, including closing ones.
    pub channels: usize,
    /// Initial payload credit per channel in each direction.
    pub window: u32,
    /// Maximum bytes per turn including the record header and envelope.
    pub block_bytes: usize,
    /// Extra bytes charged per record for its carrier envelope. Use an upper
    /// bound and release any unused allowance when the actual size is known.
    pub envelope_bytes: usize,
    /// Maximum submitted but undrained bytes, controls included.
    pub queue_bytes: usize,
    /// Part of the queue data may never use.
    pub control_bytes: usize,
    /// Maximum consecutive controls while data competes.
    pub control_burst: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            channels: 1024,
            window: 65536,
            block_bytes: 16384,
            envelope_bytes: 0,
            queue_bytes: 65536,
            control_bytes: 4096,
            control_burst: 8,
        }
    }
}

impl Settings {
    fn header(self) -> usize {
        HEADER.saturating_add(self.envelope_bytes)
    }

    fn payload(self) -> usize {
        self.block_bytes.saturating_sub(self.header())
    }
}

/// Result of filling one channel's borrowed output slice.
pub struct Fill {
    /// Bytes supplied. Zero suspends the channel until another ready signal.
    pub written: usize,
    /// Request a further turn after a nonempty fill.
    pub more: bool,
}

/// A checked record. The caller owns receive storage and reports consumption.
#[derive(Debug, PartialEq, Eq)]
pub enum Event<'a> {
    /// The peer opened a channel.
    Opened(ChannelId),
    /// The next bytes on this channel.
    Data(ChannelId, &'a [u8]),
    /// Credit returned to the local sender.
    Credit(ChannelId),
    /// End of the peer's ordered prefix.
    Closed(ChannelId),
    /// An idle peer sent a sign of life.
    Heartbeat,
}

struct Channel {
    opening: bool,
    wants: bool,
    send: u32,
    // Includes bytes taken but not yet credited back on the wire.
    received: u32,
    pending: u32,
    closing: bool,
    sent_close: bool,
    peer_closed: bool,
}

impl Channel {
    fn new(opening: bool, send: u32) -> Self {
        Self {
            opening,
            wants: false,
            send,
            received: 0,
            pending: 0,
            closing: false,
            sent_close: false,
            peer_closed: false,
        }
    }

    fn eligible(&self) -> bool {
        self.wants && !self.opening && self.send > 0
    }
}

/// A bounded scheduler. Each live channel can hold one ready slot, one open
/// or coalesced credit, and one close. There is one heartbeat per session.
/// Queues hold identifiers only, never application data.
pub struct Mux {
    s: Settings,
    session: SessionId,
    next_local: Option<u64>,
    next_peer: Option<u64>,
    tx: u64,
    rx: u64,
    channels: BTreeMap<ChannelId, Channel>,
    ready: VecDeque<ChannelId>,
    controls: VecDeque<(u8, ChannelId)>,
    streak: usize,
    queued: usize,
    dead: bool,
}

impl Mux {
    /// Start on a fresh session. The lower identity takes odd numbers (#3530.1).
    ///
    /// # Errors
    /// Reject equal identities or limits that cannot admit a block and control.
    pub fn new(
        s: Settings,
        session: SessionId,
        local: ProcessId,
        peer: ProcessId,
    ) -> Result<Self, Error> {
        if local == peer
            || s.channels == 0
            || s.window == 0
            || s.control_burst == 0
            || s.payload() == 0
            || u32::try_from(s.payload()).is_err()
            || s.control_bytes < s.header()
            || s.queue_bytes.saturating_sub(s.control_bytes) < s.block_bytes
        {
            return Err(Error::Malformed("mux settings or identities"));
        }
        let (first, other) = if local < peer { (1, 2) } else { (2, 1) };
        Ok(Self {
            s,
            session,
            next_local: Some(first),
            next_peer: Some(other),
            tx: 0,
            rx: 0,
            channels: BTreeMap::new(),
            ready: VecDeque::new(),
            controls: VecDeque::new(),
            streak: 0,
            queued: 0,
            dead: false,
        })
    }

    fn live(&self) -> Result<(), Error> {
        if self.dead {
            Err(Error::Unexpected("dead session"))
        } else {
            Ok(())
        }
    }

    fn admit(&mut self, id: ChannelId, local: bool) -> Result<(), Error> {
        if self.channels.len() >= self.s.channels {
            return Err(Error::TooLong {
                asked: self.channels.len() as u64 + 1,
                limit: self.s.channels as u64,
            });
        }
        self.channels.insert(id, Channel::new(local, self.s.window));
        Ok(())
    }

    /// Reserve a channel and queue its open ahead of any data.
    ///
    /// # Errors
    /// Dead session, full channel table or exhausted numbers.
    pub fn open(&mut self, _now: Time) -> Result<ChannelId, Error> {
        self.live()?;
        let id = ChannelId(
            self.next_local
                .ok_or(Error::Unexpected("channel exhaustion"))?,
        );
        self.admit(id, true)?;
        self.next_local = id.0.checked_add(2);
        self.controls.push_back((OPEN, id));
        Ok(id)
    }

    fn channel(&mut self, id: ChannelId) -> Result<&mut Channel, Error> {
        self.channels
            .get_mut(&id)
            .ok_or(Error::Unexpected("unknown channel"))
    }

    /// Signal work once. A credit return wakes a blocked sender (#3530.2).
    ///
    /// # Errors
    /// Unknown or closing channel.
    pub fn ready(&mut self, _now: Time, id: ChannelId) -> Result<(), Error> {
        let c = self.channel(id)?;
        if c.closing {
            return Err(Error::Unexpected("closing channel"));
        }
        if !c.wants {
            c.wants = true;
            if c.eligible() {
                self.ready.push_back(id);
            }
        }
        Ok(())
    }

    /// Return credit only for bytes consumed. Coalesce returns until sent.
    ///
    /// # Errors
    /// Unknown channel or more bytes than outstanding.
    pub fn taken(&mut self, _now: Time, id: ChannelId, bytes: usize) -> Result<(), Error> {
        let c = self.channel(id)?;
        if bytes > (c.received - c.pending) as usize {
            return Err(Error::Unexpected("excess consumption"));
        }
        let enqueue = bytes != 0 && c.pending == 0 && !c.closing;
        c.pending += bytes as u32;
        if enqueue {
            self.controls.push_back((CREDIT, id));
        }
        Ok(())
    }

    /// Stop accepting work. Already submitted bytes precede close (#3530.6).
    ///
    /// # Errors
    /// Unknown channel.
    pub fn close(&mut self, _now: Time, id: ChannelId) -> Result<(), Error> {
        let c = self.channel(id)?;
        if !c.closing {
            c.closing = true;
            c.wants = false;
            self.ready.retain(|&other| other != id);
            if self.ready.is_empty() {
                self.streak = 0;
            }
            self.controls.push_back((CLOSE, id));
        }
        Ok(())
    }

    /// Queue one idle heartbeat when requested by the connection owner.
    ///
    /// # Errors
    /// The session has ended.
    pub fn heartbeat(&mut self, _now: Time) -> Result<(), Error> {
        self.live()?;
        let beat = (BEAT, ChannelId(0));
        if !self.controls.contains(&beat) {
            self.controls.push_back(beat);
        }
        Ok(())
    }

    /// Bytes charged to the writer, including partially written records.
    #[must_use]
    pub fn queued(&self) -> usize {
        self.queued
    }

    /// Release exactly the completed part of the ordered prefix, including
    /// the envelope. Without bounded write completions use peer receipts.
    ///
    /// # Errors
    /// More bytes than submitted.
    pub fn drained(&mut self, _now: Time, bytes: usize) -> Result<(), Error> {
        self.queued = self
            .queued
            .checked_sub(bytes)
            .ok_or(Error::Unexpected("excess drain"))?;
        Ok(())
    }

    fn control(&mut self, kind: u8, id: ChannelId) -> Result<u32, Error> {
        if kind == BEAT {
            return Ok(0);
        }
        let c = self.channel(id)?;
        match kind {
            OPEN => {
                c.opening = false;
                if c.eligible() {
                    self.ready.push_back(id);
                }
            }
            CREDIT => {
                let n = std::mem::take(&mut c.pending);
                c.received -= n;
                return Ok(n);
            }
            CLOSE => {
                c.sent_close = true;
                if c.peer_closed {
                    self.channels.remove(&id);
                }
            }
            _ => return Err(Error::Unexpected("control")),
        }
        Ok(0)
    }

    /// Submit one complete record in `out[..n]`. The owner adds its envelope
    /// and preserves submission order. Both count towards [Self::queued].
    /// Poll until None, then resume on work, credit or drain. Provide a full
    /// block for data. No bytes are requested while the writer is full.
    ///
    /// # Errors
    /// Short output, invalid fill, dead session or exhausted serial.
    pub fn poll(
        &mut self,
        _now: Time,
        out: &mut [u8],
        mut fill: impl FnMut(ChannelId, &mut [u8]) -> Fill,
    ) -> Result<Option<usize>, Error> {
        self.live()?;
        let room = self.s.queue_bytes - self.queued;
        while !self.ready.is_empty() || !self.controls.is_empty() {
            let serial = self
                .tx
                .checked_add(1)
                .ok_or(Error::Unexpected("serial exhaustion"))?;
            if room < self.s.header() {
                return Ok(None);
            }
            if out.len() < HEADER {
                return Err(Error::Short);
            }
            if let Some(&(kind, id)) = self.controls.front()
                && (self.ready.is_empty() || self.streak < self.s.control_burst)
            {
                self.controls.pop_front();
                if !self.ready.is_empty() {
                    self.streak += 1;
                }
                let value = self.control(kind, id)?;
                return Ok(Some(self.submit(out, serial, kind, id, value)));
            }
            if room < self.s.block_bytes + self.s.control_bytes {
                return Ok(None);
            }
            let Some(&id) = self.ready.front() else {
                return Ok(None);
            };
            let max = (self.channel(id)?.send as usize).min(self.s.payload());
            let buf = out.get_mut(HEADER..HEADER + max).ok_or(Error::Short)?;
            let Fill { written, more } = fill(id, buf);
            if written > max {
                return Err(Error::Unexpected("excess fill"));
            }
            self.ready.pop_front();
            self.streak = 0;
            let c = self.channel(id)?;
            c.wants = written > 0 && more;
            if written == 0 {
                continue;
            }
            c.send -= written as u32;
            if c.eligible() {
                self.ready.push_back(id);
            }
            return Ok(Some(self.submit(out, serial, DATA, id, written as u32)));
        }
        Ok(None)
    }

    // Write the fixed prefix in place, leaving the borrowed payload untouched.
    fn submit(
        &mut self,
        out: &mut [u8],
        serial: u64,
        kind: u8,
        id: ChannelId,
        value: u32,
    ) -> usize {
        out[0] = kind;
        out[1..9].copy_from_slice(&self.session.0.to_be_bytes());
        out[9..17].copy_from_slice(&serial.to_be_bytes());
        out[17..25].copy_from_slice(&id.0.to_be_bytes());
        out[25..HEADER].copy_from_slice(&value.to_be_bytes());
        self.tx = serial;
        let size = if kind == DATA {
            HEADER + value as usize
        } else {
            HEADER
        };
        self.queued += size + self.s.envelope_bytes;
        size
    }

    /// Consume one complete record, borrowing its payload directly.
    ///
    /// # Errors
    /// Reject malformed, stale, out-of-order or over-budget records before
    /// changing state. The owner must break a faulty connection.
    pub fn receive<'a>(&mut self, now: Time, bytes: &'a [u8]) -> Result<Event<'a>, Error> {
        self.live()?;
        let mut r = Reader::new(bytes);
        let kind = r.u8()?;
        let session = SessionId(r.u64()?);
        let serial = r.u64()?;
        let id = ChannelId(r.u64()?);
        if session != self.session || Some(serial) != self.rx.checked_add(1) {
            return Err(Error::Unexpected("session or serial"));
        }
        let event = if kind == DATA {
            let data = r.bytes(self.s.payload() as u32)?;
            r.end()?;
            let window = self.s.window;
            let c = self.peer_channel(id)?;
            if data.is_empty() || data.len() > (window - c.received) as usize {
                return Err(Error::Unexpected("empty data or exceeded credit"));
            }
            c.received += data.len() as u32;
            Event::Data(id, data)
        } else {
            let value = r.u32()?;
            r.end()?;
            match kind {
                OPEN if value == 0 && Some(id.0) == self.next_peer => {
                    self.admit(id, false)?;
                    self.next_peer = id.0.checked_add(2);
                    Event::Opened(id)
                }
                CREDIT => {
                    let window = self.s.window;
                    let c = self.peer_channel(id)?;
                    if value == 0 || value > window - c.send {
                        return Err(Error::Unexpected("excess or empty credit"));
                    }
                    let wake = c.send == 0 && c.wants;
                    c.send += value;
                    if wake {
                        self.ready.push_back(id);
                    }
                    Event::Credit(id)
                }
                CLOSE if value == 0 => {
                    self.peer_channel(id)?.peer_closed = true;
                    self.close(now, id)?;
                    if self.channel(id)?.sent_close {
                        self.channels.remove(&id);
                    }
                    Event::Closed(id)
                }
                BEAT if id.0 == 0 && value == 0 => Event::Heartbeat,
                _ => return Err(Error::Malformed("mux control")),
            }
        };
        self.rx = serial;
        Ok(event)
    }

    fn peer_channel(&mut self, id: ChannelId) -> Result<&mut Channel, Error> {
        let c = self.channel(id)?;
        if c.opening || c.peer_closed {
            return Err(Error::Unexpected("inactive channel"));
        }
        Ok(c)
    }

    /// Stop all work. End each still-live channel once in number order with
    /// the owner's reason. Discard any queued writer prefix on this session.
    pub fn broken<R>(&mut self, _now: Time, reason: &R, mut end: impl FnMut(ChannelId, &R)) {
        self.dead = true;
        self.ready.clear();
        self.controls.clear();
        self.queued = 0;
        for (id, c) in std::mem::take(&mut self.channels) {
            if !c.peer_closed {
                end(id, reason);
            }
        }
    }

    /// There are no mux timers. The connection owner requests idle heartbeats.
    #[must_use]
    pub fn deadline(&self) -> Option<Time> {
        None
    }

    /// Advancing time alone does not change credit or readiness.
    pub fn tick(&mut self, _now: Time) {}
}

#[cfg(test)]
mod tests {
    //! Reach the last legal number without opening billions of channels.
    use super::*;

    // #3530.1. Exhaustion never wraps into a new or previously used number.
    #[test]
    fn exhaustion_stops_both_ends_before_wrap() {
        let make = |a, b| {
            Mux::new(
                Settings::default(),
                SessionId(1),
                ProcessId(a),
                ProcessId(b),
            )
            .unwrap()
        };
        for (local, peer, last) in [(1, 2, u64::MAX), (2, 1, u64::MAX - 1)] {
            let mut a = make(local, peer);
            let mut b = make(peer, local);
            a.next_local = Some(last);
            b.next_peer = Some(last);
            a.tx = u64::MAX - 1;
            b.rx = u64::MAX - 1;
            let now = Time::default();
            let id = a.open(now).unwrap();
            assert_eq!(id, ChannelId(last));
            assert!(a.open(now).is_err());
            let mut out = [0; HEADER];
            assert_eq!(a.poll(now, &mut out, |_, _| panic!()), Ok(Some(HEADER)));
            assert_eq!(b.receive(now, &out), Ok(Event::Opened(id)));
            assert_eq!(b.next_peer, None);
            a.heartbeat(now).unwrap();
            assert!(a.poll(now, &mut out, |_, _| panic!()).is_err());
            out[9..17].fill(0);
            assert!(b.receive(now, &out).is_err());
        }
    }
}
