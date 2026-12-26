//! One process pair (#3546). The carrier authenticates the two starts and
//! exchanges [Attempt] records before reporting opens. Drain [Session::poll]
//! after each call. Deliver input through the deadline, tick, then offer
//! writable space, including on connections still negotiating.
//!
//! One link control or one complete mux turn per frame. Link controls use
//! channel and session zero. Mux frames repeat the record's channel and
//! session. The mux block includes the exact frame header (#3530, #3529).
//! Use [Session::prepare] and [Session::written] for partial carrier writes.
//! Only actual progress frees queue space and advances link state (#3528).
//! Keep one unsent handshake record for the link's single choice. Once
//! live, answer repeats only when the mux has no turn ready (#3642).
//!
//! Link decides admission, liveness and retry. Only its Live action creates
//! a mux. Only the matching attempt may use it. Frame and mux errors are
//! connection failures. Channel events borrow the reader until the callback
//! returns. Call [Session::taken] for each consumed Data or Last payload,
//! then [Session::release] once the complete transfer has been consumed.
//! On Aborted discard incomplete assembly and keep completed deliveries.

use crate::link::{self, Action, Attempt, Message};
use crate::{ChannelId, Error, ProcessId, SessionId, Time, frame, mux};
use std::collections::VecDeque;
use std::time::Duration;

/// Limits per pair. Frame limits apply per admitted connection. The mux
/// envelope allowance is set by the session to the frame header length.
#[derive(Clone, Copy, Debug, Default)]
pub struct Settings {
    /// Admission, retry and liveness.
    pub link: link::Settings,
    /// Input assembly and output staging.
    pub frame: frame::Settings,
    /// Channel, credit and queue bounds. Keep `receipt_slots` at zero
    /// because [Session::written] reports local completions.
    pub mux: mux::Settings,
}

/// Why the link ended a channel without an ordered close.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Transport failure.
    Broken,
    /// Link timeout.
    Timeout,
    /// Another connection superseded this one.
    Replaced,
    /// A new peer start was verified.
    Restarted,
    /// Invalid or excessive input.
    Protocol,
}

/// Actions for the carrier and channel owner, in link order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Start this dial, exchanging its encoded attempt record.
    Dial(Attempt),
    /// Channels can now open on this connection.
    Live(Attempt, SessionId),
    /// A channel ended without a close record.
    End(ChannelId, Reason),
    /// The session is retired.
    Dead(Attempt, SessionId),
    /// Close or cancel this attempt.
    Close(Attempt),
    /// A new process identity is required.
    Renew,
}

struct Path {
    attempt: Attempt,
    reader: frame::Reader,
    writer: frame::Writer,
    next: u64,
    control: Option<Message>,
    outstanding: usize,
}

impl Path {
    fn start(
        &mut self,
        now: Time,
        control: Option<Message>,
        session: SessionId,
        bytes: &[u8],
    ) -> Result<(), Error> {
        let (kind, channel) = if control.is_some() {
            (frame::Kind::Control, ChannelId(0))
        } else {
            (frame::Kind::Data, mux::record_channel(bytes)?)
        };
        let head = frame::MessageHead {
            kind,
            session,
            channel,
            sequence: self.next,
        };
        self.next = self
            .next
            .checked_add(1)
            .ok_or(Error::Unexpected("frame sequence exhaustion"))?;
        self.writer.start(now, head, 0, bytes.len() as u32, bytes)?;
        self.control = control;
        Ok(())
    }
}

/// Protocol state for a pair, including the reconnect interval.
pub struct Session {
    settings: Settings,
    local: ProcessId,
    peer: ProcessId,
    link: link::Link,
    paths: Vec<Path>,
    handshake: Option<(Attempt, Message)>,
    mux: Option<mux::Mux>,
    block: Box<[u8]>,
    events: VecDeque<Event>,
}

impl Session {
    /// Start a pair. Both ends agree on the block and credit limits.
    ///
    /// # Errors
    /// Receipt mode, incompatible identities, layer settings or frame and turn sizes.
    pub fn new(local: ProcessId, peer: ProcessId, mut settings: Settings) -> Result<Self, Error> {
        // #3546 uses Mux::drained for each completed write. A receipt-only
        // carrier needs a different progress path (#3530).
        if settings.mux.receipt_slots != 0 {
            return Err(Error::Malformed("session requires local completions"));
        }
        settings.mux.envelope_bytes = frame::HEADER_LEN;
        let link = link::Link::new(local, peer, settings.link)?;
        mux::Mux::new(settings.mux, SessionId(1), local, peer)?;
        let size = settings.mux.block_bytes;
        let payload = size - frame::HEADER_LEN;
        let f = settings.frame;
        if size > f.max_frame_bytes as usize
            || payload > f.max_message_bytes.min(f.max_pending_bytes) as usize
            || f.max_pending_messages == 0
        {
            return Err(Error::Malformed("frame cannot carry mux turn"));
        }
        Ok(Self {
            settings,
            local,
            peer,
            link,
            paths: vec![],
            handshake: None,
            mux: None,
            block: vec![0; payload].into_boxed_slice(),
            events: VecDeque::new(),
        })
    }

    /// Take the next action before reporting more input.
    pub fn poll(&mut self) -> Option<Event> {
        self.events.pop_front()
    }

    fn ready_for_input(&self) -> Result<(), Error> {
        if self.events.is_empty() {
            Ok(())
        } else {
            Err(Error::Unexpected("undrained session events"))
        }
    }

    fn path(&self, a: Attempt) -> Result<usize, Error> {
        self.paths
            .iter()
            .position(|p| p.attempt == a)
            .ok_or(Error::Unexpected("inactive connection"))
    }

    fn apply(&mut self, now: Time, reason: Reason) -> Result<(), Error> {
        while let Some(action) = self.link.poll() {
            let event = match action {
                Action::Dial(a) => Event::Dial(a),
                // Leave the request in Link until the writer has no other work.
                Action::Send(_, Message::Heartbeat(_)) => continue,
                Action::Send(a, m) => {
                    // #3528.2, #3642. Link closes a superseded choice before
                    // selecting another. Coalesce repeats on this choice.
                    // A repeated Choose must never displace the Confirmed
                    // whose final byte makes the higher peer live.
                    if !matches!(self.handshake, Some((_, Message::Confirmed(_)))) {
                        self.handshake = Some((a, m));
                    }
                    continue;
                }
                Action::Live(a, id) => {
                    self.mux = Some(mux::Mux::new(self.settings.mux, id, self.local, self.peer)?);
                    Event::Live(a, id)
                }
                Action::Stop(_, _) => {
                    if let Some(mut mux) = self.mux.take() {
                        mux.broken(now, &reason, |id, why| {
                            self.events.push_back(Event::End(id, *why))
                        });
                    }
                    continue;
                }
                Action::Dead(a, id) => Event::Dead(a, id),
                Action::Close(a) => {
                    if self.handshake.is_some_and(|(path, _)| path == a) {
                        self.handshake = None;
                    }
                    self.paths.retain(|p| p.attempt != a);
                    Event::Close(a)
                }
                Action::Renew => Event::Renew,
            };
            self.events.push_back(event);
        }
        Ok(())
    }

    /// Attempt and session currently allowed to carry channel data.
    #[must_use]
    pub fn live(&self) -> Option<(Attempt, SessionId)> {
        self.link.live()
    }

    /// Time to drive the next link timer. Frame and mux have no timers.
    #[must_use]
    pub fn deadline(&self) -> Option<Time> {
        self.link.deadline()
    }

    /// Drive due timers with caller-supplied jitter.
    ///
    /// # Errors
    /// Pending events must be drained first.
    pub fn tick(&mut self, now: Time, sample: u32) -> Result<(), Error> {
        self.ready_for_input()?;
        self.link.tick(now, sample)?;
        self.apply(now, Reason::Timeout)
    }

    /// Report an authenticated incoming connection or completed dial.
    /// Supply the local accept time before authentication. Link already
    /// knows the starting time for its own outgoing dial. Even an expired
    /// retry can retire an earlier choice. Drain the resulting closures
    /// before using any handle (hgl_std#134 §3).
    ///
    /// # Errors
    /// Discard a refused arrival without affecting any existing handle.
    pub fn opened(&mut self, now: Time, a: Attempt, accepted_at: Time) -> Result<(), Error> {
        self.ready_for_input()?;
        self.link.opened(now, a, accepted_at)?;
        // Release superseded paths before allocating their replacements.
        self.apply(now, Reason::Replaced)?;
        if self.events.contains(&Event::Close(a)) {
            return Ok(());
        }
        self.paths.push(Path {
            attempt: a,
            reader: frame::Reader::new(self.settings.frame)?,
            writer: frame::Writer::new(self.settings.frame)?,
            next: 0,
            control: None,
            outstanding: 0,
        });
        Ok(())
    }

    /// Report a failed dial, reset or EOF, including an authenticated
    /// close that arrives before the corresponding open.
    ///
    /// # Errors
    /// Pending events must be drained first.
    pub fn broken(&mut self, now: Time, a: Attempt) -> Result<(), Error> {
        self.ready_for_input()?;
        self.link.broken(now, a)?;
        self.apply(now, Reason::Broken)
    }

    /// Report a verified change of peer identity.
    ///
    /// # Errors
    /// Equal or repeated identity, or undrained events.
    pub fn restarted(&mut self, now: Time, peer: ProcessId) -> Result<(), Error> {
        self.ready_for_input()?;
        self.link.restarted(now, peer)?;
        self.peer = peer;
        self.apply(now, Reason::Restarted)
    }

    fn channels(&mut self) -> Result<&mut mux::Mux, Error> {
        self.mux
            .as_mut()
            .ok_or(Error::Unexpected("no live session"))
    }

    /// Reserve a channel on the current session.
    ///
    /// # Errors
    /// No live session or no channel available.
    pub fn open(&mut self, now: Time) -> Result<ChannelId, Error> {
        self.channels()?.open(now)
    }

    /// Open a channel for whole-transfer reservations.
    ///
    /// # Errors
    /// No live session, channel slot or room for the offer control.
    pub fn open_sized(&mut self, now: Time) -> Result<ChannelId, Error> {
        self.channels()?.open_sized(now)
    }

    /// Propose or renew a sized transfer. Wait for Granted before sending.
    ///
    /// # Errors
    /// Invalid offer, unavailable reply capacity or inactive channel.
    pub fn offer(&mut self, now: Time, id: ChannelId, offer: mux::Offer) -> Result<(), Error> {
        self.channels()?.offer(now, id, offer)
    }

    /// Release a transfer after consuming its last block.
    ///
    /// # Errors
    /// Inactive channel, incomplete transfer or bytes still outstanding.
    pub fn release(&mut self, now: Time, id: ChannelId) -> Result<(), Error> {
        self.channels()?.release(now, id)
    }

    /// Cancel unsent work and pass the owner's abort payload after the
    /// prefix already committed to the writer.
    ///
    /// # Errors
    /// Inactive channel or insufficient control capacity.
    pub fn abort(
        &mut self,
        now: Time,
        id: ChannelId,
        payload: [u8; mux::ABORT_BYTES],
    ) -> Result<(), Error> {
        self.channels()?.abort(now, id, payload)
    }

    /// Signal work to the scheduler.
    ///
    /// # Errors
    /// Unknown or closing channel, or missing grant.
    pub fn ready(&mut self, now: Time, id: ChannelId) -> Result<(), Error> {
        self.channels()?.ready(now, id)
    }

    /// Reserve turns for periodic, credited blocks on the current session.
    /// Call on an empty writer. [mux::UrgentSlots::admit] returns the bound
    /// from scheduled arrival through the last byte (#3530.3, #3546.3).
    ///
    /// # Errors
    /// No live session, busy writer, invalid limits or insufficient capacity.
    pub fn admit_urgent(
        &mut self,
        slots: mux::UrgentSlots,
        senders: u32,
        period: Duration,
        payload: usize,
    ) -> Result<Duration, Error> {
        slots.admit(self.channels()?, senders, period, payload)
    }

    /// Signal one admitted block in scheduled order. Finish it in one fill.
    ///
    /// # Errors
    /// No reservation, unavailable channel, missing grant or insufficient credit.
    pub fn ready_urgent(&mut self, now: Time, id: ChannelId) -> Result<(), Error> {
        self.channels()?.ready_urgent(now, id)
    }

    /// Return credit for consumed data.
    ///
    /// # Errors
    /// Unknown channel or excess consumption.
    pub fn taken(&mut self, now: Time, id: ChannelId, n: usize) -> Result<(), Error> {
        self.channels()?.taken(now, id, n)
    }

    /// Order a close after the submitted prefix.
    ///
    /// # Errors
    /// Unknown channel.
    pub fn close(&mut self, now: Time, id: ChannelId) -> Result<(), Error> {
        self.channels()?.close(now, id)
    }

    /// Consume at most one message. Pass the remainder back after polling.
    ///
    /// # Errors
    /// Inactive path, undrained events or bad input. A protocol error retires
    /// only its own path. Discard the remainder on that connection.
    pub fn read(
        &mut self,
        now: Time,
        a: Attempt,
        input: &[u8],
        receive: impl FnOnce(mux::Event<'_>),
    ) -> Result<usize, Error> {
        self.ready_for_input()?;
        let i = self.path(a)?;
        let result = self.consume(now, i, input, receive);
        if result.is_err() {
            self.link.broken(now, a)?;
            self.apply(now, Reason::Protocol)?;
        } else {
            self.apply(now, Reason::Replaced)?;
        }
        result
    }

    fn consume(
        &mut self,
        now: Time,
        i: usize,
        input: &[u8],
        receive: impl FnOnce(mux::Event<'_>),
    ) -> Result<usize, Error> {
        let p = &mut self.paths[i];
        let a = p.attempt;
        let live = self.link.live().filter(|&(path, _)| path == a);
        if !input.is_empty() && live.is_some() {
            self.link.received(now, a)?;
        }
        let n = p.reader.read(now, input)?;
        if let Some(msg) = p.reader.poll() {
            match msg.head.kind {
                frame::Kind::Control
                    if msg.head.session == SessionId(0) && msg.head.channel == ChannelId(0) =>
                {
                    self.link.receive(now, a, Message::decode(msg.bytes)?)?;
                }
                frame::Kind::Data if live == Some((a, msg.head.session)) => {
                    if mux::record_channel(msg.bytes)? != msg.head.channel {
                        return Err(Error::Malformed("record channel"));
                    }
                    receive(
                        self.mux
                            .as_mut()
                            .ok_or(Error::Unexpected("missing mux"))?
                            .receive(now, msg.bytes)?,
                    );
                }
                _ => return Err(Error::Unexpected("frame session")),
            }
        }
        Ok(n)
    }

    /// Commit a prefix into space guaranteed by the carrier. Repeat until
    /// space runs out or this returns zero. No fill happens without space.
    ///
    /// # Errors
    /// Inactive path, undrained events, exhausted sequence or invalid fill.
    pub fn write(
        &mut self,
        now: Time,
        a: Attempt,
        out: &mut [u8],
        fill: impl FnMut(ChannelId, &mut [u8]) -> mux::Fill,
    ) -> Result<usize, Error> {
        let n = self.prepare(now, a, out, fill)?;
        if n != 0 {
            self.written(now, a, n)?;
        }
        Ok(n)
    }

    /// Stage one frame prefix for a carrier that may stall or write less.
    /// Retain the returned bytes in order until [Self::written] accounts
    /// for all of them or the connection closes.
    ///
    /// # Errors
    /// As for [Self::write], or a previous prefix is still outstanding.
    pub fn prepare(
        &mut self,
        now: Time,
        a: Attempt,
        out: &mut [u8],
        mut fill: impl FnMut(ChannelId, &mut [u8]) -> mux::Fill,
    ) -> Result<usize, Error> {
        self.ready_for_input()?;
        let i = self.path(a)?;
        if out.is_empty() {
            return Ok(0);
        }
        let live = self.live().filter(|&(path, _)| path == a);
        let p = &mut self.paths[i];
        if p.outstanding != 0 {
            return Err(Error::Unexpected("outstanding write"));
        }
        if p.writer.pending_bytes() == 0 {
            // #3546.3, #3642. On a live stream, retries can use idle
            // space but cannot add a burst ahead of an admitted turn.
            let reply = self.handshake.filter(|&(path, _)| path == a);
            if let Some((_, session)) = live {
                let mux = self.mux.as_mut().ok_or(Error::Unexpected("missing mux"))?;
                let mut size = mux.poll(now, &mut self.block, &mut fill)?;
                if size.is_none() && reply.is_none() && self.link.heartbeat_due(now, a) {
                    mux.heartbeat(now)?;
                    size = mux.poll(now, &mut self.block, fill)?;
                }
                if let Some(n) = size {
                    p.start(now, None, session, &self.block[..n])?;
                }
            }
            if p.writer.pending_bytes() == 0
                && let Some((_, m)) = reply
            {
                p.start(now, Some(m), SessionId(0), &m.encode())?;
                self.handshake = None;
            }
        }
        p.outstanding = p.writer.write(now, out);
        Ok(p.outstanding)
    }

    /// Report actual progress on a staged prefix. Only the last byte of
    /// the initial Confirmed frame activates the higher peer (#3528.2).
    /// Drain [Self::poll] before preparing more, including after [Self::write].
    ///
    /// # Errors
    /// Stale connection, undrained events, late or excessive completion.
    pub fn written(&mut self, now: Time, a: Attempt, n: usize) -> Result<(), Error> {
        self.ready_for_input()?;
        let i = self.path(a)?;
        let p = &mut self.paths[i];
        if n == 0 {
            return Ok(());
        }
        p.outstanding = p
            .outstanding
            .checked_sub(n)
            .ok_or(Error::Unexpected("excess write"))?;
        if self.link.live().is_some_and(|(path, _)| path == a) {
            self.link.sent(now, a)?;
            let is_mux = p.control.is_none();
            let mux = self.channels()?;
            mux.cancel_heartbeat(now);
            if is_mux {
                mux.drained(now, n)?;
            }
        } else if let Some(Message::Confirmed(id)) = p.control {
            self.link.sent(now, a)?;
            if p.outstanding == 0 && p.writer.pending_bytes() == 0 {
                self.link.confirmed_written(now, a, id)?;
                self.apply(now, Reason::Replaced)?;
            }
        }
        Ok(())
    }
}
