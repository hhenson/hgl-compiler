//! #3530, hgl_std#134 review 14137. One assembly slot per sized channel.
//! Reserve both representations before granting a turn. A request holds the
//! reverse reservation from offer through reply release. Crossed offers can
//! both be refused. A sender can grow an offer between blocks, retaining the
//! checked prefix, but never increase a promised reply cap.

use super::{Channel, ChannelId, Error, Event, Mux, Opening, Reader, Time};
use super::{DATA, GRANT, HEADER, LAST, OFFER, REFUSE, RELEASE};

/// Upper bounds supplied before encoding. Both representations may coexist.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    /// Maximum bytes on the wire, excluding record headers.
    pub encoded: u32,
    /// Maximum space for the decoded value.
    pub decoded: u32,
}

impl Size {
    fn bytes(self) -> u64 {
        u64::from(self.encoded) + u64::from(self.decoded)
    }

    fn fits(self, limit: Self) -> bool {
        self.encoded <= limit.encoded && self.decoded <= limit.decoded
    }
}

/// One opaque transfer, optionally with space promised for one reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    /// The whole transfer, including any prefix already sent.
    pub size: Size,
    /// Caller-provided reply cap, fixed before request admission.
    pub reply: Option<Size>,
}

impl Offer {
    /// Three further u32 fields after the normal control prefix.
    pub(super) const EXTRA: usize = 12;

    fn valid(self) -> bool {
        self.size.encoded > 0 && self.reply.is_none_or(|s| s.encoded > 0)
    }

    /// Check the entire record before changing reservations.
    pub(super) fn parse(mut r: Reader<'_>) -> Result<Self, Error> {
        let size = Size {
            encoded: r.u32()?,
            decoded: r.u32()?,
        };
        let reply = Size {
            encoded: r.u32()?,
            decoded: r.u32()?,
        };
        r.end()?;
        let offer = Self {
            size,
            reply: (reply.bytes() != 0).then_some(reply),
        };
        if !offer.valid() {
            return Err(Error::Malformed("size offer"));
        }
        Ok(offer)
    }

    fn write(self, out: &mut [u8]) -> u32 {
        let reply = self.reply.unwrap_or(Size {
            encoded: 0,
            decoded: 0,
        });
        let fields = [self.size.decoded, reply.encoded, reply.decoded];
        // Borrow the extension as three fixed-width big-endian fields.
        let (words, _) = out[HEADER..].as_chunks_mut::<4>();
        for (dst, n) in words.iter_mut().zip(fields) {
            *dst = n.to_be_bytes();
        }
        self.size.encoded
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    Sending,
    Receiving,
    Sent,
    Complete,
    Releasing,
}

/// Accounting only. The owner holds the actual assembly and enforces the
/// decoded limit when asking its decoder to materialize a value.
#[derive(Default)]
pub(super) struct Slot {
    phase: Phase,
    current: Option<Offer>,
    used: u32,
    replying: bool,
    pending: Option<Offer>,
    submitted: bool,
    decision: Option<u8>,
}

impl Slot {
    /// An outgoing request reserves its reply even before the peer responds.
    pub(super) fn reserved(&self) -> u64 {
        let Some(o) = self.pending.or(self.current) else {
            return 0;
        };
        match self.phase {
            Phase::Receiving | Phase::Complete | Phase::Releasing => o.size.bytes(),
            _ => o.reply.map_or(0, Size::bytes),
        }
    }

    /// The owner still holds the completed delivery, even after peer close.
    pub(super) fn complete(&self) -> bool {
        self.phase == Phase::Complete
    }

    fn allows(&self, offer: Offer, direction: Phase) -> bool {
        self.pending.is_none()
            && (self.phase == Phase::Idle
                || (self.phase == direction
                    && !self.replying
                    && self.current.is_some_and(|old| {
                        old.reply == offer.reply
                            && (self.used == 0 || old.size.fits(offer.size))
                            && self.used < offer.size.encoded
                    })))
    }

    /// Withdraw an uncommitted offer. A submitted one may still get a response.
    pub(super) fn cancel_unsubmitted(&mut self) {
        if !self.submitted {
            self.pending = None;
        }
    }

    /// Only a granted slot with space can request another block.
    pub(super) fn can_send(&self) -> Result<(), Error> {
        if self.phase != Phase::Sending || self.pending.is_some() || self.remaining() == 0 {
            return Err(Error::Unexpected("transfer needs a grant"));
        }
        Ok(())
    }

    /// Maximum bytes available to this turn, before applying byte credit.
    pub(super) fn remaining(&self) -> u32 {
        self.current.map_or(0, |o| o.size.encoded - self.used)
    }

    /// Mark final data explicitly. A nonfinal fill may exhaust the offer.
    pub(super) fn write(&mut self, n: u32, more: bool) -> Result<u8, Error> {
        if n == 0 {
            return Ok(DATA);
        }
        if self.replying && more && n == self.remaining() {
            return Err(Error::Unexpected("reply exceeds cap"));
        }
        self.used += n;
        if !more {
            self.phase = Phase::Sent;
        }
        Ok(if more { DATA } else { LAST })
    }

    /// Check a received range independently of the channel's byte window.
    pub(super) fn read(&mut self, n: u32, last: bool) -> Result<(), Error> {
        if self.phase != Phase::Receiving
            || self.decision.is_some()
            || n > self.remaining()
            || (self.replying && !last && n == self.remaining())
        {
            return Err(Error::Unexpected("unreserved data"));
        }
        self.used += n;
        if last {
            self.phase = Phase::Complete;
        }
        Ok(())
    }

    fn released(&mut self, direction: Phase) {
        self.used = 0;
        self.current = self
            .current
            .and_then(|o| o.reply)
            .map(|size| Offer { size, reply: None });
        self.replying = self.current.is_some();
        self.phase = if self.replying {
            direction
        } else {
            Phase::Idle
        };
    }

    /// Apply the local decision only as the control enters the ordered writer.
    pub(super) fn control(&mut self, kind: u8, out: &mut [u8]) -> Result<u32, Error> {
        match kind {
            OFFER => {
                let offer = self.pending.ok_or(Error::Unexpected("missing offer"))?;
                self.submitted = true;
                return Ok(offer.write(out));
            }
            RELEASE => self.released(Phase::Sending),
            _ => self.decision = None,
        }
        Ok(0)
    }

    /// Match a peer decision to the single outstanding offer or final block.
    pub(super) fn response(&mut self, id: ChannelId, kind: u8) -> Result<Event<'static>, Error> {
        if kind == RELEASE {
            if self.phase != Phase::Sent {
                return Err(Error::Unexpected("early release"));
            }
            self.released(Phase::Receiving);
            return Ok(Event::Released(id));
        }
        if !self.submitted {
            return Err(Error::Unexpected("unsolicited size decision"));
        }
        self.submitted = false;
        let offer = self.pending.take();
        if kind == GRANT {
            self.current = offer;
            self.phase = Phase::Sending;
            Ok(Event::Granted(id))
        } else {
            Ok(Event::Refused(id))
        }
    }
}

impl Channel {
    /// Size controls never apply to raw streams.
    pub(super) fn slot_mut(&mut self) -> Result<&mut Slot, Error> {
        self.slot.as_mut().ok_or(Error::Unexpected("raw channel"))
    }
}

impl Mux {
    /// Propose a whole transfer or renew its upper bounds between turns.
    /// Wait for [Event::Granted] before signalling readiness again. If the
    /// source grows while blocked, renew before encoding beyond either bound.
    /// Before the first byte a new offer can replace either bound. With a
    /// committed prefix both bounds can only grow. The reply cap is fixed.
    ///
    /// # Errors
    /// Inactive channel, invalid size or state, or unavailable reply space.
    pub fn offer(&mut self, _now: Time, id: ChannelId, offer: Offer) -> Result<(), Error> {
        let free = self.s.receive_bytes - self.reserved();
        let limit = self.s.reply_limit;
        let c = self.channel(id)?;
        if c.opening != Opening::Open || c.closing || !offer.valid() {
            return Err(Error::Unexpected("inactive channel or invalid offer"));
        }
        let slot = c.slot_mut()?;
        if !slot.allows(offer, Phase::Sending)
            || offer
                .reply
                .is_some_and(|r| !r.fits(limit) || r.bytes() > free + slot.reserved())
        {
            return Err(Error::Unexpected("offer or reply capacity"));
        }
        slot.pending = Some(offer);
        c.wants = false;
        self.withdraw(id);
        self.controls.push_back((OFFER, id));
        Ok(())
    }

    /// Decide on the reserved control path even with no data credit.
    pub(super) fn receive_offer(
        &mut self,
        id: ChannelId,
        offer: Offer,
    ) -> Result<Event<'static>, Error> {
        let free = self.s.receive_bytes - self.reserved();
        let limit = self.s.reply_limit;
        let c = self.peer_channel(id)?;
        let closing = c.closing;
        let slot = c.slot_mut()?;
        if closing {
            return Ok(Event::Declined(id));
        }
        if slot.decision.is_some() {
            return Err(Error::Unexpected("overlapping size offers"));
        }
        let decision = if slot.allows(offer, Phase::Receiving)
            && offer.size.bytes() <= free + slot.reserved()
            && offer.reply.is_none_or(|r| r.fits(limit))
        {
            slot.current = Some(offer);
            slot.phase = Phase::Receiving;
            GRANT
        } else {
            REFUSE
        };
        slot.decision = Some(decision);
        self.controls.push_back((decision, id));
        Ok(if decision == GRANT {
            Event::Offered(id, offer)
        } else {
            Event::Declined(id)
        })
    }

    /// Release the complete assembly after the owner consumes it. A promised
    /// reply becomes sendable when this control is submitted. On a closing
    /// channel release is local and never queues a reply after close.
    ///
    /// # Errors
    /// Missing or unfinished transfer, or unconsumed data.
    pub fn release(&mut self, _now: Time, id: ChannelId) -> Result<(), Error> {
        let c = self.channel(id)?;
        if c.pending != c.received {
            return Err(Error::Unexpected("busy slot"));
        }
        if !c.holds_delivery() {
            return Err(Error::Unexpected("incomplete transfer"));
        }
        if c.closing {
            *c.slot_mut()? = Slot::default();
            if c.sent_close && c.peer_closed {
                self.channels.remove(&id);
            }
        } else {
            c.slot_mut()?.phase = Phase::Releasing;
            self.controls.push_back((RELEASE, id));
        }
        Ok(())
    }
}
