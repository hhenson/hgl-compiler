//! #3530, hgl_std#134 review 14225. When the carrier cannot report
//! bounded writes, two control entries in each direction are exclusively
//! for progress. The other entries may all hold offers at once.
//!
//! QUERY names the last answer received (zero initially). ANSWER names
//! the query's serial. Ordered delivery makes each a cumulative receipt.
//! Each side has at most one unanswered query and one answer to send.
//! A new query proves the previous answer arrived, freeing the answer slot.
//! The last answer may remain charged indefinitely without blocking its
//! owner's next query. No progress message spends channel byte credit.

use super::{ChannelId, Error, Event, HEADER, Mux, Reader, Settings, Time, prefix};
use std::collections::VecDeque;

pub(super) const QUERY: u8 = 15;
pub(super) const ANSWER: u8 = 16;

/// Absolute end offsets include envelopes. At most u64::MAX records, each
/// at most usize::MAX bytes, fit in u128 on the supported targets.
#[derive(Default)]
pub(super) struct Progress {
    pub(super) retired: u128,
    pub(super) writer_busy: bool,
    ordinary: VecDeque<u128>,
    wanted: bool,
    query: Option<(u64, u128)>,
    answer: Option<(u64, u128)>,
    reply_to: Option<u64>,
    last_answer: u64,
}

impl Progress {
    pub(super) fn check(s: Settings) -> Result<(), Error> {
        if s.receipt_slots != 0
            && (s.receipt_slots < 3
                || s.control_bytes / s.receipt_slots
                    < s.header().saturating_add(super::Offer::EXTRA)
                || s.payload() < 8)
        {
            return Err(Error::Malformed("receipt slot budget"));
        }
        Ok(())
    }

    /// Data leaves the full control budget free. Ordinary control uses at
    /// most N-2 slots of at most control_bytes/N each, including envelopes.
    pub(super) fn available(&self, slots: usize) -> bool {
        slots == 0 || self.ordinary.len() < slots - 2
    }

    pub(super) fn submitted(&mut self, queued: usize) {
        self.ordinary.push_back(self.retired + queued as u128);
    }

    /// Do not subtract a charged progress entry from the data budget a
    /// second time. The last answer can outlive all other traffic.
    pub(super) fn occupied(&self, settings: Settings) -> usize {
        let count = [self.query, self.answer]
            .into_iter()
            .flatten()
            .filter(|&(_, end)| end > self.retired)
            .count();
        count * (settings.header() + 8)
    }

    fn release(&mut self, end: u128, queued: &mut usize) {
        // A crossed answer may already have retired more than this prefix.
        if end > self.retired {
            *queued -= (end - self.retired) as usize;
            self.retired = end;
            while self.ordinary.front().is_some_and(|&n| n <= end) {
                self.ordinary.pop_front();
            }
        }
    }
}

impl Mux {
    /// Report that all submitted records have left the ordered writer. In
    /// receipt mode this lets the next idle heartbeat take a turn while the
    /// bytes remain charged until confirmed. Call [Self::cancel_heartbeat]
    /// on any actual write, including partial progress, before polling again.
    ///
    /// # Errors
    /// Dead session or local-drain mode.
    pub fn writer_idle(&mut self, _now: Time) -> Result<(), Error> {
        self.live()?;
        if self.s.receipt_slots == 0 {
            return Err(Error::Unexpected("local drain"));
        }
        self.progress.writer_busy = false;
        Ok(())
    }

    /// Ask for a cumulative receipt, including when all ordinary controls
    /// are blocked. Coalesce requests until the peer answers. Call when
    /// stalled or when a final prefix needs confirmation.
    ///
    /// # Errors
    /// Dead session or local-drain mode.
    pub fn request_progress(&mut self, _now: Time) -> Result<(), Error> {
        self.live()?;
        if self.s.receipt_slots == 0 {
            return Err(Error::Unexpected("local drain"));
        }
        self.progress.wanted = self.progress.query.is_none();
        Ok(())
    }

    /// Use the two dedicated slots before visiting possibly blocked offers.
    pub(super) fn poll_progress(
        &mut self,
        out: &mut [u8],
        probe: bool,
    ) -> Result<Option<usize>, Error> {
        let (kind, refers) = if let Some(q) = self.progress.reply_to {
            (ANSWER, q)
        } else if self.progress.wanted || (probe && self.progress.query.is_none()) {
            (QUERY, self.progress.last_answer)
        } else {
            return Ok(None);
        };
        let serial = self
            .tx
            .checked_add(1)
            .ok_or(Error::Unexpected("serial exhaustion"))?;
        if out.len() < HEADER + 8 {
            return Err(Error::Short);
        }
        out[HEADER..HEADER + 8].copy_from_slice(&refers.to_be_bytes());
        let n = self.submit(out, serial, kind, ChannelId(0), 8);
        let mark = Some((serial, self.progress.retired + self.queued as u128));
        if kind == ANSWER {
            self.progress.reply_to = None;
            self.progress.answer = mark;
        } else {
            self.progress.wanted = false;
            self.progress.query = mark;
        }
        Ok(Some(n))
    }

    /// Receive on a carrier using cumulative receipts. Progress is internal
    /// and gives None. All other records give the usual [Event].
    ///
    /// # Errors
    /// As for [Self::receive], or a stale or unsolicited progress record.
    pub fn receive_with_receipts<'a>(
        &mut self,
        now: Time,
        bytes: &'a [u8],
    ) -> Result<Option<Event<'a>>, Error> {
        self.live()?;
        if self.s.receipt_slots == 0 {
            return Err(Error::Unexpected("local drain"));
        }
        let mut r = Reader::new(bytes);
        let (kind, session, serial, id) = prefix(&mut r)?;
        if !matches!(kind, QUERY | ANSWER) {
            return self.receive(now, bytes).map(Some);
        }
        if session != self.session
            || Some(serial) != self.rx.checked_add(1)
            || id != ChannelId(0)
            || r.u32()? != 8
        {
            return Err(Error::Unexpected("progress header"));
        }
        let refers = r.u64()?;
        r.end()?;
        let p = &mut self.progress;
        if kind == QUERY {
            if p.reply_to.is_some() || p.answer.map_or(0, |a| a.0) != refers {
                return Err(Error::Unexpected("progress query"));
            }
            if let Some((_, end)) = p.answer.take() {
                p.release(end, &mut self.queued);
            }
            p.reply_to = Some(serial);
        } else {
            let Some((q, end)) = p.query else {
                return Err(Error::Unexpected("unsolicited receipt"));
            };
            if q != refers {
                return Err(Error::Unexpected("wrong receipt"));
            }
            p.query = None;
            p.last_answer = serial;
            p.release(end, &mut self.queued);
        }
        self.rx = serial;
        Ok(None)
    }
}
