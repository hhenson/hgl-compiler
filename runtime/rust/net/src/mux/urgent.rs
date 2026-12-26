//! Admission for periodic, credited one-block messages (#3530.3,
//! hgl_std#134 review 14225 and #3538 review 14293). Only the channel numbers
//! wait here. Reserve room for each slot before allowing bulk to compete.
//! If the carrier cannot bound turnover it cannot promise a last-byte time.

use super::{ChannelId, Error, Mux, Opening, Time};
use std::collections::VecDeque;
use std::time::Duration;

/// Prearranged capacity for one group of periodic senders. A slot is
/// occupied until the owner can submit the next block on it.
#[derive(Clone, Copy, Debug)]
pub struct UrgentSlots {
    /// Dedicated slots. One shared slot by default.
    pub count: u32,
    /// Upper bound on a full queue drain at the guaranteed byte rate.
    pub drain: Duration,
    /// Additional scheduling, encoding, submission and receipt delay (J).
    pub extra: Duration,
}

impl Default for UrgentSlots {
    fn default() -> Self {
        // hgl_std#134: 84 KiB at 4 KiB/ms, no extra delay in the model.
        Self {
            count: 1,
            drain: Duration::from_millis(21),
            extra: Duration::ZERO,
        }
    }
}

impl UrgentSlots {
    /// Reserve up to one slot per sender, each holding at most `payload`
    /// bytes plus headers, on an empty writer. Bulk and ordinary controls
    /// cannot spend this space. Call
    /// [Mux::ready_urgent] in due order for the admitted traffic.
    ///
    /// Admit one burst of credited senders per period, no older backlog.
    /// Return the bound from scheduled arrival to the last byte. Even if
    /// all slots are busy at arrival, each group of count senders starts
    /// within one more turnover. The final block can face a full drain.
    /// Reserve these slots for the oldest waiting messages. Recheck
    /// separately that the byte load fits and that credit returns in time.
    ///
    /// # Errors
    /// Invalid budget, busy or already configured mux, insufficient room
    /// for the slots alongside a bulk block, or insufficient turnover.
    pub fn admit(
        self,
        mux: &mut Mux,
        senders: u32,
        period: Duration,
        payload: usize,
    ) -> Result<Duration, Error> {
        mux.live()?;
        if mux.queued != 0 || mux.urgent.count != 0 {
            return Err(Error::Unexpected("urgent reservation in use"));
        }
        let bad = Error::Malformed("urgent slot budget");
        if senders == 0 || self.count == 0 || self.drain.is_zero() {
            return Err(bad);
        }
        let wait = self
            .drain
            .checked_add(self.extra)
            .and_then(|t| t.checked_mul(senders.div_ceil(self.count)))
            .ok_or_else(|| bad.clone())?;
        if wait > period {
            return Err(Error::Unexpected("urgent slot overcommit"));
        }
        let bound = wait.checked_add(self.drain).ok_or_else(|| bad.clone())?;
        let s = mux.s;
        if payload == 0
            || payload > s.payload().min(s.window as usize)
            || senders as usize > s.channels
        {
            return Err(bad);
        }
        let count = self.count.min(senders) as usize;
        let size = s.header() + payload;
        if count > (s.queue_bytes - s.control_bytes - s.block_bytes) / size {
            return Err(Error::Unexpected("urgent queue capacity"));
        }
        mux.urgent.count = count;
        mux.urgent.size = size;
        mux.urgent.senders = senders as usize;
        Ok(bound)
    }
}

/// The committed part of each slot already counts towards queued bytes.
/// Its absolute end includes the envelope. Hold the remainder even when
/// only part of the slot was filled or the writer drained a prefix.
#[derive(Default)]
pub(super) struct Urgent {
    count: usize,
    size: usize,
    senders: usize,
    pub(super) pending: VecDeque<ChannelId>,
    flight: VecDeque<(u128, usize)>,
}

impl Urgent {
    /// Return the reserved bytes still outside the charged prefix.
    pub(super) fn reserve(&mut self, retired: u128) -> usize {
        while self.flight.front().is_some_and(|&(end, _)| end <= retired) {
            self.flight.pop_front();
        }
        let charged: usize = self
            .flight
            .iter()
            .map(|&(end, n)| (end - retired).min(n as u128) as usize)
            .sum();
        self.count * self.size - charged
    }

    /// A free slot always has room for one turn before the next bulk turn.
    pub(super) fn next(&self) -> Option<(ChannelId, usize)> {
        if self.flight.len() == self.count {
            return None;
        }
        self.pending.front().map(|&id| (id, self.size))
    }

    /// Keep the slot through the last byte or its cumulative receipt.
    pub(super) fn submitted(&mut self, end: u128, bytes: usize) {
        self.flight.push_back((end, bytes));
    }
}

impl Mux {
    /// Queue one admitted, credited block for the next dedicated slot.
    /// Call in scheduled order at the admitted rate, with credit for the
    /// reserved payload. Each nonempty fill must finish in one turn. The
    /// source retains the actual message until then.
    ///
    /// # Errors
    /// No reservation, unopened or busy channel, missing grant or credit.
    pub fn ready_urgent(&mut self, _now: Time, id: ChannelId) -> Result<(), Error> {
        let payload = self
            .urgent
            .size
            .checked_sub(self.s.header())
            .ok_or(Error::Unexpected("no urgent reservation"))?;
        if self.urgent.pending.len() >= self.urgent.senders {
            return Err(Error::Unexpected("urgent backlog"));
        }
        let c = self.channel(id)?;
        if c.opening != Opening::Open || c.closing || c.wants || (c.send as usize) < payload {
            return Err(Error::Unexpected("urgent channel unavailable"));
        }
        if let Some(slot) = &c.slot {
            slot.can_send()?;
        }
        c.wants = true;
        self.urgent.pending.push_back(id);
        Ok(())
    }
}
