//! #3530. One mux per confirmed session, one ordered writer in each direction.
//! Both ends agree on block, channel and initial byte window limits.
//! Carrier envelopes reduce only local send capacity. Each record starts
//! with kind, session, direction-wide serial, channel and a u32 (data length
//! or returned credit), in wire order. A gap or replay is a connection error.
//! The owner reports loss, including a missing final record, via [Mux::broken].
//!
//! OPEN reserves a local slot. Only ACCEPT commits the remote slot. Crossed
//! opens at capacity can both be refused without disturbing a live channel.
//! A raw stream reserves its byte window twice (encoded and decoded bytes
//! are identical). Use [Mux::open_sized] for transfers requiring assembly.
//! Each record is one outer message. Call [Mux::taken] after checking and
//! copying its payload, without waiting for the whole transfer.
//!
//! A sized channel has one active transfer in either direction. After
//! [Event::Accepted], propose an [Offer] and await [Event::Granted]. Renew
//! between blocks if the source grows. [Event::Last] ends the transfer.
//! [Mux::release] returns the slot and enables any pre-reserved reply.
//! [Mux::abort] ends the channel and discards incomplete assembly. The
//! owner keeps completed deliveries and enforces the decoded size limit.
//! A completed slot remains charged until release even after both closes.
//!
//! Call [Mux::ready] when work arrives. Only a credited channel with room for
//! its turn sees a buffer. A short fill still costs a turn. Close cancels
//! unsent work and follows the frozen prefix. The peer answers with its own
//! close unless already closing. Each end observes termination on receipt.
//!
//! By default report bounded local completions with [Mux::drained]. For a
//! receipt-only carrier set [Settings::receipt_slots] on both ends, use
//! [Mux::receive_with_receipts] and call [Mux::request_progress] when
//! blocked. Each query and answer has a dedicated entry in both directions.
//! Report actual write progress with [Mux::cancel_heartbeat] and the end of
//! all current writes with [Mux::writer_idle]. Neither releases receipt charges.
//!
//! Control gets first choice and reserved bytes, even when data is full.
//! Only records already handed to the writer are irrevocable. While ordinary
//! data waits, urgent turns do not restart the control burst. This keeps the
//! same control bound even when urgent traffic breaks up a run of controls.
//!
//! # Wait through the last byte (#3530.3)
//!
//! Timing starts on entry into the eligible queue, after OPEN acceptance,
//! any size grant and sufficient credit. A ready signal alone can precede
//! these by arbitrarily long. With prompt polling and drain reports at R
//! bytes per unit time, a one-turn message behind k eligible channels
//! finishes within `(Q + k*B + M + C)/R`. Q is the queue limit, B the
//! block limit, M the message size including headers. C covers intervening
//! control bytes, at most `(k+1)*control_burst*(HEADER+12+envelope_bytes)`
//! because the largest control is a size offer. Each predecessor can go
//! only once. Use smaller turn sizes when known. No finite time follows
//! during a stall or without credit. The byte bound assumes bounded local
//! completion. For cumulative receipts include progress traffic and receipt
//! delay. For ordinary turns also include any intervening urgent traffic.
//! [UrgentSlots::admit] reserves queue bytes and turns for [Mux::ready_urgent].
//! If K earlier blocks share one slot, allow (K+1) full turnovers plus one
//! drain from the scheduled arrival through the last byte.
//!
//! For example, at 62,500 bytes/ms with default limits, two bulk senders,
//! twenty 32-byte messages and controls only in the reverse direction, the
//! last small message takes at most (65,536 + 2×16,384 + 20×61)/62,500 ms.

use crate::wire::Reader;
use crate::{ChannelId, Error, ProcessId, SessionId, Time};
use std::collections::{BTreeMap, VecDeque};

/// Fixed record prefix. Offers append three u32 fields. Data and abort append bytes.
pub const HEADER: usize = 1 + 8 + 8 + 8 + 4;

/// Opaque bytes carried by an abort (#3532). Their meaning belongs to its owner.
pub const ABORT_BYTES: usize = 10;

fn prefix(r: &mut Reader<'_>) -> Result<(u8, SessionId, u64, ChannelId), Error> {
    Ok((r.u8()?, SessionId(r.u64()?), r.u64()?, ChannelId(r.u64()?)))
}

/// Read the channel to put on the outer message for a [Mux::poll] record
/// (#3546). A heartbeat uses channel zero. Only [Mux::receive] validates
/// incoming traffic and changes session state.
///
/// # Errors
/// [Error::Short] for any incomplete fixed prefix.
pub fn record_channel(record: &[u8]) -> Result<ChannelId, Error> {
    let mut r = Reader::new(record);
    let (_, _, _, id) = prefix(&mut r)?;
    r.u32()?;
    Ok(id)
}

const OPEN: u8 = 1;
const DATA: u8 = 2;
const CREDIT: u8 = 3;
const CLOSE: u8 = 4;
const BEAT: u8 = 5;
const ACCEPT: u8 = 6;
const REJECT: u8 = 7;
const ABORT: u8 = 8;
const SIZED: u8 = 9;
const OFFER: u8 = 10;
const GRANT: u8 = 11;
const REFUSE: u8 = 12;
const LAST: u8 = 13;
const RELEASE: u8 = 14;

fn control_extra(kind: u8) -> usize {
    match kind {
        progress::QUERY | progress::ANSWER => 8,
        OFFER => Offer::EXTRA,
        ABORT => ABORT_BYTES,
        _ => 0,
    }
}

mod urgent;
use urgent::Urgent;
pub use urgent::UrgentSlots;
mod progress;
use progress::Progress;
mod transfer;
use transfer::Slot;
pub use transfer::{Offer, Size};

/// Per-session limits. Counts include both locally and remotely opened channels.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// Simultaneous channels, including closing ones.
    pub channels: usize,
    /// Total receive reservations for encoded and decoded bytes, replies included.
    pub receive_bytes: u64,
    /// Maximum encoded and decoded sizes of one reserved reply.
    pub reply_limit: Size,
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
    /// Maximum controls before a waiting ordinary turn, or before an
    /// urgent turn when only urgent data competes.
    pub control_burst: usize,
    /// Zero for local drain. For cumulative receipts divide control_bytes
    /// among this many slots, reserving two for progress (8 for 4 KiB).
    pub receipt_slots: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            channels: 1024,
            receive_bytes: 64 << 20,
            reply_limit: Size {
                encoded: 16384,
                decoded: 65536,
            },
            window: 65536,
            block_bytes: 16384,
            envelope_bytes: 0,
            queue_bytes: 65536,
            control_bytes: 4096,
            control_burst: 8,
            receipt_slots: 0,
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

    fn fits_control(self, extra: usize) -> bool {
        self.control_bytes >= self.header().saturating_add(extra) && self.payload() >= extra
    }
}

/// Result of filling one channel's borrowed output slice.
pub struct Fill {
    /// Bytes supplied. Zero suspends the channel until another ready signal.
    pub written: usize,
    /// Request a further turn after a nonempty fill. On a sized channel,
    /// false terminates the transfer and true may require a renewed offer.
    pub more: bool,
}

/// A checked record. The caller owns receive storage and reports consumption.
#[derive(Debug, PartialEq, Eq)]
pub enum Event<'a> {
    /// The peer opened a channel.
    Opened(ChannelId),
    /// Our open has been accepted. Pending work can now compete.
    Accepted(ChannelId),
    /// This open was refused on this end or by the peer. The number is spent.
    Rejected(ChannelId),
    /// Discard partial assembly, keep complete deliveries and pass the opaque
    /// payload to the channel owner.
    Aborted(ChannelId, [u8; ABORT_BYTES]),
    /// Space reserved locally. Limit the decoder to the offered decoded bytes.
    Offered(ChannelId, Offer),
    /// The peer's offer was declined. Do not allocate any assembly.
    Declined(ChannelId),
    /// The peer reserved space and the owner can signal readiness.
    Granted(ChannelId),
    /// Space was refused. Reoffer a smaller change or abort.
    Refused(ChannelId),
    /// Last payload of a sized transfer. Release its slot after consumption.
    Last(ChannelId, &'a [u8]),
    /// The peer released a complete transfer.
    Released(ChannelId),
    /// The next bytes on this channel.
    Data(ChannelId, &'a [u8]),
    /// Credit returned to the local sender.
    Credit(ChannelId),
    /// End of the peer's ordered prefix.
    Closed(ChannelId),
    /// An idle peer sent a sign of life.
    Heartbeat,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Opening {
    Local,
    Awaiting,
    Remote,
    Open,
}

struct Channel {
    opening: Opening,
    slot: Option<Slot>,
    abort: Option<[u8; ABORT_BYTES]>,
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
    fn new(local: bool, send: u32, sized: bool) -> Self {
        Self {
            opening: if local {
                Opening::Local
            } else {
                Opening::Remote
            },
            slot: sized.then(Slot::default),
            abort: None,
            wants: false,
            send,
            received: 0,
            pending: 0,
            closing: false,
            sent_close: false,
            peer_closed: false,
        }
    }

    fn holds_delivery(&self) -> bool {
        self.slot.as_ref().is_some_and(Slot::complete)
    }

    fn eligible(&self) -> bool {
        self.wants && self.opening == Opening::Open && self.send > 0
    }
}

/// A bounded scheduler. Per channel there is at most one ready entry,
/// one of each pending control and one additional refusal slot. Repeated
/// credit returns coalesce. There is one pending heartbeat per session.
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
    progress: Progress,
    urgent: Urgent,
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
        Progress::check(s)?;
        if local == peer
            || s.channels == 0
            || s.window == 0
            || s.control_burst == 0
            || s.payload() == 0
            || u32::try_from(s.block_bytes.saturating_sub(HEADER)).is_err()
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
            progress: Progress::default(),
            urgent: Urgent::default(),
        })
    }

    fn live(&self) -> Result<(), Error> {
        if self.dead {
            Err(Error::Unexpected("dead session"))
        } else {
            Ok(())
        }
    }

    /// Bytes held for incoming data and promised replies on this session.
    #[must_use]
    pub fn reserved(&self) -> u64 {
        self.channels
            .values()
            .filter(|c| !c.peer_closed || c.holds_delivery())
            .map(|c| {
                c.slot
                    .as_ref()
                    .map_or(2 * u64::from(self.s.window), Slot::reserved)
            })
            .sum()
    }

    fn admit(&mut self, id: ChannelId, local: bool, sized: bool) -> bool {
        let space = if sized {
            self.s.fits_control(Offer::EXTRA)
        } else {
            self.s.receive_bytes - self.reserved() >= 2 * u64::from(self.s.window)
        };
        if self.channels.len() == self.s.channels || !space {
            return false;
        }
        self.channels
            .insert(id, Channel::new(local, self.s.window, sized));
        true
    }

    /// Reserve a raw byte channel and queue its open.
    ///
    /// # Errors
    /// Dead session, full table, insufficient receive budget or exhausted numbers.
    pub fn open(&mut self, _now: Time) -> Result<ChannelId, Error> {
        self.start(false)
    }

    /// Open a channel requiring explicit whole-transfer reservations.
    ///
    /// # Errors
    /// As for [Self::open], or the largest offer cannot fit a control turn.
    pub fn open_sized(&mut self, _now: Time) -> Result<ChannelId, Error> {
        self.start(true)
    }

    fn start(&mut self, sized: bool) -> Result<ChannelId, Error> {
        self.live()?;
        let id = ChannelId(
            self.next_local
                .ok_or(Error::Unexpected("channel exhaustion"))?,
        );
        if !self.admit(id, true, sized) {
            return Err(Error::Unexpected("channel capacity"));
        }
        self.next_local = id.0.checked_add(2);
        self.controls
            .push_back((if sized { SIZED } else { OPEN }, id));
        Ok(id)
    }

    fn incoming(&mut self, id: ChannelId, sized: bool) -> Result<Event<'static>, Error> {
        let event = if self.admit(id, false, sized) {
            self.controls.push_back((ACCEPT, id));
            Event::Opened(id)
        } else {
            // A well-behaved peer cannot have more outstanding opens than slots.
            if self
                .controls
                .iter()
                .filter(|&&(kind, _)| kind == REJECT)
                .count()
                >= self.s.channels
            {
                return Err(Error::Unexpected("too many outstanding opens"));
            }
            self.controls.push_back((REJECT, id));
            Event::Rejected(id)
        };
        self.next_peer = id.0.checked_add(2);
        Ok(event)
    }

    fn channel(&mut self, id: ChannelId) -> Result<&mut Channel, Error> {
        self.channels
            .get_mut(&id)
            .ok_or(Error::Unexpected("unknown channel"))
    }

    /// Signal work once. A credit return wakes a blocked sender (#3530.2).
    ///
    /// # Errors
    /// Unknown or closing channel, or a missing size grant.
    pub fn ready(&mut self, _now: Time, id: ChannelId) -> Result<(), Error> {
        let c = self.channel(id)?;
        if c.closing {
            return Err(Error::Unexpected("closing channel"));
        }
        if let Some(slot) = &c.slot {
            slot.can_send()?;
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
        self.stop(id, None)
    }

    /// Drop unsent fragments and end after the committed prefix, even at zero
    /// credit. The peer discards incomplete work and acknowledges with close.
    /// The first queued payload wins. Allow HEADER + ABORT_BYTES plus the
    /// envelope in both the block and the reserved control budget.
    ///
    /// # Errors
    /// Insufficient control capacity, unknown channel or already closed.
    pub fn abort(
        &mut self,
        _now: Time,
        id: ChannelId,
        payload: [u8; ABORT_BYTES],
    ) -> Result<(), Error> {
        if !self.s.fits_control(ABORT_BYTES) {
            return Err(Error::Unexpected("abort capacity"));
        }
        self.stop(id, Some(payload))
    }

    fn withdraw(&mut self, id: ChannelId) {
        self.ready.retain(|&other| other != id);
        self.urgent.pending.retain(|&other| other != id);
        if self.ready.is_empty() && self.urgent.pending.is_empty() {
            self.streak = 0;
        }
    }

    fn stop(&mut self, id: ChannelId, abort: Option<[u8; ABORT_BYTES]>) -> Result<(), Error> {
        let c = self.channel(id)?;
        if abort.is_some() && c.sent_close {
            return Err(Error::Unexpected("already closed"));
        }
        if !c.closing || (abort.is_some() && c.abort.is_none()) {
            c.closing = true;
            c.abort = abort;
            c.wants = false;
            let open = c.opening == Opening::Open;
            if let Some(slot) = &mut c.slot {
                slot.cancel_unsubmitted();
                self.controls.retain(|&entry| entry != (OFFER, id));
            }
            self.withdraw(id);
            if open {
                if abort.is_some() {
                    self.controls.retain(|&entry| entry != (CLOSE, id));
                }
                self.controls
                    .push_back((if abort.is_some() { ABORT } else { CLOSE }, id));
            }
        }
        Ok(())
    }

    /// Queue one idle heartbeat when requested by the connection owner.
    /// It stays retractable until the ordered writer has no earlier bytes.
    /// If all ordinary receipt slots are charged, the next idle record is
    /// a progress query. As with any write, cancel the pending beat on progress.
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

    /// Retract an unsubmitted heartbeat on actual write progress (#3546.5).
    /// Drain accounting may be delayed, so the owner reports this separately.
    pub fn cancel_heartbeat(&mut self, _now: Time) {
        self.controls.retain(|&(kind, _)| kind != BEAT);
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
    /// More bytes than submitted or the session uses cumulative receipts.
    pub fn drained(&mut self, _now: Time, bytes: usize) -> Result<(), Error> {
        if self.s.receipt_slots != 0 {
            return Err(Error::Unexpected("receipt drain"));
        }
        self.queued = self
            .queued
            .checked_sub(bytes)
            .ok_or(Error::Unexpected("excess drain"))?;
        self.progress.retired += bytes as u128;
        Ok(())
    }

    fn accepted(&mut self, id: ChannelId) -> Result<(), Error> {
        let c = self.channel(id)?;
        c.opening = Opening::Open;
        if c.closing {
            let kind = if c.abort.is_some() { ABORT } else { CLOSE };
            self.controls.push_back((kind, id));
        } else if c.eligible() {
            self.ready.push_back(id);
        }
        Ok(())
    }

    fn control(&mut self, kind: u8, id: ChannelId, out: &mut [u8]) -> Result<u32, Error> {
        if kind == BEAT || kind == REJECT {
            return Ok(0);
        }
        let c = self.channel(id)?;
        match kind {
            OPEN | SIZED => c.opening = Opening::Awaiting,
            ACCEPT => self.accepted(id)?,
            OFFER | GRANT | REFUSE | RELEASE => return c.slot_mut()?.control(kind, out),
            CREDIT => {
                let n = std::mem::take(&mut c.pending);
                c.received -= n;
                return Ok(n);
            }
            CLOSE | ABORT => {
                if let Some(payload) = c.abort {
                    out[HEADER..HEADER + ABORT_BYTES].copy_from_slice(&payload);
                }
                c.sent_close = true;
                if c.peer_closed && !c.holds_delivery() {
                    self.channels.remove(&id);
                }
                return Ok(control_extra(kind) as u32);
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
        let free = room - self.urgent.reserve(self.progress.retired);
        let bulk_fits =
            free + self.progress.occupied(self.s) >= self.s.block_bytes + self.s.control_bytes;
        let busy = self.queued != 0 && (self.s.receipt_slots == 0 || self.progress.writer_busy);
        // With every ordinary entry charged, use the reserved query as
        // idle traffic. Its answer also makes space for the next heartbeat.
        let probe = !busy
            && !self.progress.available(self.s.receipt_slots)
            && self.controls.contains(&(BEAT, ChannelId(0)));
        loop {
            let urgent = self.urgent.next();
            let data_waiting = urgent.is_some() || !self.ready.is_empty();
            let data_fits = urgent.is_some() || (bulk_fits && !self.ready.is_empty());
            // Progress bypasses a blocked offer. Charge its turn whenever
            // there is room for data so a stream of queries cannot starve it.
            if (!data_fits || self.streak < self.s.control_burst)
                && let Some(n) = self.poll_progress(out, probe)?
            {
                if data_fits {
                    self.streak += 1;
                }
                return Ok(Some(n));
            }
            if !data_waiting && self.controls.is_empty() {
                return Ok(None);
            }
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
            // #3546.5. An older write can still reset the silence timer.
            // Pass the single pending beat so it never blocks other controls.
            if busy && self.controls.front() == Some(&(BEAT, ChannelId(0))) {
                self.controls.rotate_left(1);
            }
            if let Some(&(kind, id)) = self.controls.front()
                && self.progress.available(self.s.receipt_slots)
                && (kind != BEAT || !busy)
                && (!data_waiting || self.streak < self.s.control_burst)
                && free >= self.s.header().saturating_add(control_extra(kind))
            {
                let extra = control_extra(kind);
                if out.len() < HEADER + extra {
                    return Err(Error::Short);
                }
                self.controls.pop_front();
                if data_waiting {
                    self.streak += 1;
                }
                let value = self.control(kind, id, out)?;
                let n = self.submit(out, serial, kind, id, value);
                if self.s.receipt_slots != 0 {
                    self.progress.submitted(self.queued);
                }
                return Ok(Some(n));
            }
            if !data_fits {
                return Ok(None);
            }
            let (id, payload) = if let Some((id, size)) = urgent {
                (id, size - self.s.header())
            } else if let Some(&id) = self.ready.front() {
                (id, self.s.payload())
            } else {
                return Ok(None);
            };
            let c = self.channel(id)?;
            let max = (c.send as usize).min(payload);
            let max = match &c.slot {
                Some(slot) => max.min(slot.remaining() as usize),
                None => max,
            };
            let buf = out.get_mut(HEADER..HEADER + max).ok_or(Error::Short)?;
            let Fill { written, more } = fill(id, buf);
            if written > max || (urgent.is_some() && written > 0 && more) {
                return Err(Error::Unexpected("excess fill"));
            }
            let kind = if let Some(slot) = &mut c.slot {
                slot.write(written as u32, more)?
            } else {
                DATA
            };
            c.wants =
                written > 0 && more && c.slot.as_ref().is_none_or(|slot| slot.remaining() > 0);
            c.send -= written as u32;
            let rotate = c.eligible();
            if urgent.is_some() {
                self.urgent.pending.pop_front();
            } else {
                self.ready.pop_front();
            }
            if urgent.is_none() || self.ready.is_empty() {
                self.streak = 0;
            }
            if written == 0 {
                continue;
            }
            if rotate {
                self.ready.push_back(id);
            }
            let n = self.submit(out, serial, kind, id, written as u32);
            if urgent.is_some() {
                self.urgent.submitted(
                    self.progress.retired + self.queued as u128,
                    n + self.s.envelope_bytes,
                );
            }
            return Ok(Some(n));
        }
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
        let size = HEADER
            + match kind {
                DATA | LAST => value as usize,
                _ => control_extra(kind),
            };
        self.queued += size + self.s.envelope_bytes;
        self.progress.writer_busy = self.s.receipt_slots != 0;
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
        let (kind, session, serial, id) = prefix(&mut r)?;
        if session != self.session || Some(serial) != self.rx.checked_add(1) {
            return Err(Error::Unexpected("session or serial"));
        }
        let event = if matches!(kind, DATA | LAST) {
            let data = r.bytes((self.s.block_bytes - HEADER) as u32)?;
            r.end()?;
            let window = self.s.window;
            let c = self.peer_channel(id)?;
            if data.is_empty() || data.len() > (window - c.received) as usize {
                return Err(Error::Unexpected("empty data or exceeded credit"));
            }
            if let Some(slot) = &mut c.slot {
                slot.read(data.len() as u32, kind == LAST)?;
            } else if kind == LAST {
                return Err(Error::Unexpected("unsized final data"));
            }
            c.received += data.len() as u32;
            if kind == LAST {
                Event::Last(id, data)
            } else {
                Event::Data(id, data)
            }
        } else if matches!(kind, CLOSE | ABORT) {
            let extra = control_extra(kind);
            let bytes = r.bytes(extra.min(self.s.block_bytes - HEADER) as u32)?;
            r.end()?;
            let end = if kind == ABORT {
                let payload = bytes
                    .try_into()
                    .map_err(|_| Error::Malformed("abort payload"))?;
                Event::Aborted(id, payload)
            } else {
                Event::Closed(id)
            };
            self.peer_channel(id)?.peer_closed = true;
            self.close(now, id)?;
            let c = self.channel(id)?;
            if c.sent_close && !c.holds_delivery() {
                self.channels.remove(&id);
            }
            end
        } else if kind == OFFER {
            let offer = Offer::parse(r)?;
            self.receive_offer(id, offer)?
        } else {
            let value = r.u32()?;
            r.end()?;
            match kind {
                OPEN | SIZED if value == 0 && Some(id.0) == self.next_peer => {
                    self.incoming(id, kind == SIZED)?
                }
                ACCEPT | REJECT if value == 0 && self.channel(id)?.opening == Opening::Awaiting => {
                    if kind == ACCEPT {
                        self.accepted(id)?;
                        Event::Accepted(id)
                    } else {
                        self.channels.remove(&id);
                        Event::Rejected(id)
                    }
                }
                GRANT | REFUSE | RELEASE if value == 0 => {
                    self.peer_channel(id)?.slot_mut()?.response(id, kind)?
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
                BEAT if id.0 == 0 && value == 0 => Event::Heartbeat,
                _ => return Err(Error::Malformed("mux control")),
            }
        };
        self.rx = serial;
        Ok(event)
    }

    fn peer_channel(&mut self, id: ChannelId) -> Result<&mut Channel, Error> {
        let c = self.channel(id)?;
        if c.opening != Opening::Open || c.peer_closed {
            return Err(Error::Unexpected("inactive channel"));
        }
        Ok(c)
    }

    /// Stop all work. End each still-live channel once in number order with
    /// the owner's reason. Discard any queued writer prefix on this session.
    pub fn broken<R>(&mut self, _now: Time, reason: &R, mut end: impl FnMut(ChannelId, &R)) {
        self.dead = true;
        self.progress = Progress::default();
        self.urgent = Urgent::default();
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
            assert_eq!(record_channel(&out), Ok(id));
            assert_eq!(b.receive(now, &out), Ok(Event::Opened(id)));
            assert_eq!(b.next_peer, None);
            a.heartbeat(now).unwrap();
            assert!(a.poll(now, &mut out, |_, _| panic!()).is_err());
            out[9..17].fill(0);
            assert!(b.receive(now, &out).is_err());
        }
    }
}
