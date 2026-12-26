//! One process pair (#3546). The carrier authenticates the two starts and
//! exchanges [Attempt] records before reporting opens. Drain [Session::poll]
//! after each call. Deliver input through the deadline, tick, then offer
//! writable space, including on connections still negotiating.
//!
//! One link control or one complete mux turn per frame. Channel zero carries
//! the opaque record. Link controls precede mux traffic. The mux block size
//! includes the exact frame header, so no turn needs a second envelope.
//! A write commits to a carrier with bounded completion. Its outstanding
//! storage and transit delay belong to the carrier's budget.
//!
//! Link decides admission, liveness and retry. Only its Live action creates
//! a mux. Only the matching attempt may use it. Frame and mux errors are
//! connection failures. Channel events borrow the reader until the callback
//! returns. Return credit with [Session::taken] after consuming the bytes.

use crate::link::{self, Action, Attempt, Message};
use crate::{ChannelId, Error, ProcessId, SessionId, Time, frame, mux};
use std::collections::VecDeque;

/// Limits per pair. Frame limits apply per admitted connection. The mux
/// envelope allowance is set by the session to the frame header length.
#[derive(Clone, Copy, Debug, Default)]
pub struct Settings {
    /// Admission, retry and liveness.
    pub link: link::Settings,
    /// Input assembly and output staging.
    pub frame: frame::Settings,
    /// Channel, credit and queue bounds.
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
    writing_mux: bool,
}

impl Path {
    fn start(
        &mut self,
        now: Time,
        kind: frame::Kind,
        session: SessionId,
        bytes: &[u8],
    ) -> Result<(), Error> {
        let head = frame::MessageHead {
            kind,
            session,
            channel: ChannelId(0),
            sequence: self.next,
        };
        self.next = self
            .next
            .checked_add(1)
            .ok_or(Error::Unexpected("frame sequence exhaustion"))?;
        self.writer.start(now, head, 0, bytes.len() as u32, bytes)?;
        self.writing_mux = kind == frame::Kind::Data;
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
    controls: VecDeque<(Attempt, Message)>,
    mux: Option<mux::Mux>,
    block: Box<[u8]>,
    events: VecDeque<Event>,
}

impl Session {
    /// Start a pair. Both ends agree on the block and credit limits.
    ///
    /// # Errors
    /// Incompatible identities, layer settings or frame and turn sizes.
    pub fn new(local: ProcessId, peer: ProcessId, mut settings: Settings) -> Result<Self, Error> {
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
            controls: VecDeque::new(),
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
                    self.controls.push_back((a, m));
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
                    self.controls.retain(|&(path, _)| path != a);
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
    ///
    /// # Errors
    /// Discard a refused arrival without affecting any existing handle.
    pub fn opened(&mut self, now: Time, a: Attempt) -> Result<(), Error> {
        self.ready_for_input()?;
        self.link.opened(now, a)?;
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
            writing_mux: false,
        });
        Ok(())
    }

    /// Report a failed dial, reset or EOF.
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

    /// Signal work to the scheduler.
    ///
    /// # Errors
    /// Unknown or closing channel.
    pub fn ready(&mut self, now: Time, id: ChannelId) -> Result<(), Error> {
        self.channels()?.ready(now, id)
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
            if msg.head.channel != ChannelId(0) {
                return Err(Error::Malformed("record channel"));
            }
            match msg.head.kind {
                frame::Kind::Control if msg.head.session == SessionId(0) => {
                    let control = Message::decode(msg.bytes)?;
                    // Bound replies when a peer repeats controls into a stalled writer.
                    if self.controls.len()
                        >= self.settings.mux.control_bytes / (frame::HEADER_LEN + 9)
                    {
                        return Err(Error::Unexpected("link control backlog"));
                    }
                    self.link.receive(now, a, control)?;
                }
                frame::Kind::Data if live == Some((a, msg.head.session)) => {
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
        mut fill: impl FnMut(ChannelId, &mut [u8]) -> mux::Fill,
    ) -> Result<usize, Error> {
        self.ready_for_input()?;
        let i = self.path(a)?;
        if out.is_empty() {
            return Ok(0);
        }
        let live = self.live().filter(|&(path, _)| path == a);
        let p = &mut self.paths[i];
        if p.writer.pending_bytes() == 0 {
            if let Some(&(path, m)) = self.controls.front()
                && path == a
            {
                self.controls.pop_front();
                p.start(now, frame::Kind::Control, SessionId(0), &m.encode())?;
            } else if let Some((_, session)) = live {
                let mux = self.mux.as_mut().ok_or(Error::Unexpected("missing mux"))?;
                let mut size = mux.poll(now, &mut self.block, &mut fill)?;
                if size.is_none() && self.link.heartbeat_due(now, a) {
                    mux.heartbeat(now)?;
                    size = mux.poll(now, &mut self.block, fill)?;
                }
                if let Some(n) = size {
                    p.start(now, frame::Kind::Data, session, &self.block[..n])?;
                }
            }
        }
        let n = p.writer.write(now, out);
        if n != 0 && live.is_some() {
            self.link.sent(now, a)?;
            if p.writing_mux {
                self.channels()?.drained(now, n)?;
            }
        }
        Ok(n)
    }
}
