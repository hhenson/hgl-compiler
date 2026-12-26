//! #3547. A bounded queue at each end and a ledger indexed by planned
//! millisecond at the caller. Only the caller reads the round-trip clock.
use super::traffic::MS;
use std::collections::VecDeque;
use std::io;
use std::time::Duration;

#[derive(Clone, Copy)]
enum Sample {
    Unsent,
    Awaiting,
    Suppressed,
    Answer(Duration),
}

impl Sample {
    fn latency(self) -> Duration {
        match self {
            Self::Answer(d) => d,
            _ => Duration::MAX,
        }
    }
}

pub(super) struct Orders {
    pending: VecDeque<u64>,
    limit: usize,
    outstanding: usize,
    next: usize,
    skipped_limit: usize,
    samples: Vec<Sample>,
    every: usize,
    pub count: usize,
    pub suppressed: usize,
    pub doubled: usize,
    pub out_of_order: usize,
    high: u64,
    pub peak: usize,
}

impl Orders {
    pub fn new(count: usize, limit: usize, every: usize) -> Self {
        Self {
            pending: VecDeque::with_capacity(limit),
            limit,
            outstanding: 0,
            next: 0,
            skipped_limit: 0,
            samples: vec![Sample::Unsent; count],
            every,
            count: 0,
            suppressed: 0,
            doubled: 0,
            out_of_order: 0,
            high: 0,
            peak: 0,
        }
    }

    pub fn pending(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn take(&mut self) -> u64 {
        self.pending.pop_front().unwrap()
    }

    pub fn idle(&self) -> bool {
        self.outstanding == 0 && !self.pending()
    }

    pub fn duration(&self) -> Duration {
        MS * self.samples.len() as u32
    }

    // Count submitted orders, excluding warm-up and finish. Both endpoints
    // know this deterministic fault schedule. An omitted echo occupies no
    // reply slot. The order still travels and counts as lost at finish.
    fn suppress(&mut self) -> bool {
        self.count += 1;
        if self.every != 0 && self.count.is_multiple_of(self.every) {
            self.suppressed += 1;
            true
        } else {
            false
        }
    }

    /// Queue the responder's echo. A single read can carry several orders.
    pub fn echo(&mut self, seq: u64) -> io::Result<()> {
        if seq <= self.high {
            return Err(io::Error::other("request repeated or out of order"));
        }
        self.high = seq;
        if !self.suppress() {
            if self.pending.len() == self.limit {
                return Err(io::Error::other("echo window exceeded"));
            }
            self.pending.push_back(seq);
            self.peak = self.peak.max(self.pending.len());
        }
        Ok(())
    }

    // A full window can be observed both on a wake and on the first
    // reply that frees space. Charge each planned instant only once.
    fn skip_at_limit(&mut self, until: usize) {
        let end = until.min(self.samples.len());
        if end > self.next {
            self.skipped_limit += end - self.next;
            self.next = end;
        }
    }

    /// Admit only the current slot. An overdue wake never sends a catch-up
    /// burst. Queued orders count against the same limit as those on TCP.
    pub fn schedule(&mut self, elapsed: Duration) -> Duration {
        let due = elapsed.as_millis() as usize;
        if due >= self.next && due < self.samples.len() {
            if self.outstanding == self.limit || self.pending.len() == self.limit {
                self.skip_at_limit(due + 1);
            } else {
                self.next = due + 1;
                let seq = due as u64 + 1;
                self.pending.push_back(seq);
                self.samples[due] = if self.suppress() {
                    Sample::Suppressed
                } else {
                    self.outstanding += 1;
                    self.peak = self.peak.max(self.outstanding);
                    Sample::Awaiting
                };
            }
        }
        MS * self.next as u32
    }

    /// True only for a first reply to an issued order.
    pub fn answer(&mut self, seq: u64, elapsed: Duration) -> io::Result<bool> {
        let index = seq.checked_sub(1).ok_or(io::ErrorKind::InvalidData)?;
        let index = usize::try_from(index).map_err(|_| io::ErrorKind::InvalidData)?;
        let sample = self
            .samples
            .get_mut(index)
            .ok_or(io::ErrorKind::InvalidData)?;
        match sample {
            Sample::Answer(_) => {
                self.doubled += 1;
                return Ok(false);
            }
            Sample::Awaiting => {}
            _ => return Err(io::Error::other("unexpected echo")),
        }
        if seq < self.high {
            self.out_of_order += 1;
        }
        self.high = self.high.max(seq);
        *sample = Sample::Answer(elapsed - MS * index as u32);
        // Only a full window prevents an earlier planned issue. With free
        // slots a late answer must not suppress another eligible request.
        if self.outstanding == self.limit {
            self.skip_at_limit(elapsed.as_nanos().div_ceil(MS.as_nanos()) as usize);
        }
        self.outstanding -= 1;
        Ok(true)
    }

    /// After the timed interval, rank both actual replies and the complete
    /// schedule. A missing scheduled rank is JSON null, never a finite RTT.
    pub fn summary(&mut self, deadline: Duration) -> serde_json::Value {
        self.samples.sort_unstable_by_key(|s| s.latency());
        let scheduled = self.samples.len();
        let answered = self
            .samples
            .partition_point(|s| s.latency() != Duration::MAX);
        let on_time = self.samples[..answered].partition_point(|s| s.latency() <= deadline);
        let skipped = scheduled - self.count;
        // hgl_std#134, trial on one connection. At least 99.9% of all
        // planned slots must have a first answer by the deadline.
        let misses = scheduled - on_time;
        let pass = scheduled != 0 && misses <= scheduled / 1000;
        let ranks = |n: usize| {
            let us = |p: usize| {
                let i = (n * p).div_ceil(1000).checked_sub(1)?;
                let d = self.samples[i].latency();
                (d != Duration::MAX).then_some(d.as_nanos() as f64 / 1000.)
            };
            serde_json::json!({"p50":us(500),"p99":us(990),"p99.9":us(999),"max":us(1000)})
        };
        serde_json::json!({
            "scheduled":scheduled,"count":self.count,"answered":answered,
            "skipped":skipped,"skipped_limit":self.skipped_limit,"skipped_loop":skipped-self.skipped_limit,
            "lost":self.count-answered,"late":answered-on_time,"misses":misses,
            "on_time":on_time,"pass":pass,
            "doubled":self.doubled,"out_of_order":self.out_of_order,
            "suppressed":self.suppressed,"max_outstanding":self.peak,
            "rtt_us":ranks(answered),"scheduled_us":ranks(scheduled),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reply_crossing_next_slot_only_prevents_issue_at_capacity() {
        for (limit, count) in [(16, 2), (1, 1)] {
            let mut caller = Orders::new(2, limit, 0);
            caller.schedule(Duration::ZERO);
            let first = caller.take();
            let at = Duration::from_micros(1400);
            caller.answer(first, at).unwrap();
            caller.schedule(at);
            assert_eq!(caller.count, count);
            assert_eq!(caller.skipped_limit, 2 - count);
        }
    }

    #[test]
    fn full_window_resumes_at_next_available_slot() {
        let mut caller = Orders::new(18, 16, 0);
        let mut listener = Orders::new(0, 16, 0);
        for slot in 0..17 {
            caller.schedule(MS * slot);
            if caller.pending() {
                listener.echo(caller.take()).unwrap();
            }
        }
        assert_eq!(caller.peak, 16);
        assert_eq!(listener.count, 16);
        for seq in 1..=16 {
            assert_eq!(listener.take(), seq);
            caller.answer(seq, MS * 17).unwrap();
        }
        caller.schedule(MS * 17);
        assert_eq!(caller.take(), 18);
        caller.answer(18, MS * 18).unwrap();
        let stats = caller.summary(MS * 2);
        assert_eq!(stats["skipped"], 1);
        assert_eq!(stats["skipped_limit"], 1);
        assert_eq!(stats["skipped_loop"], 0);
        assert_eq!(stats["late"], 15);
        assert_eq!(stats["lost"], 0);
        assert_eq!(stats["misses"], 16);
        assert_eq!(stats["rtt_us"]["max"], 17000.);
        assert!(stats["scheduled_us"]["max"].is_null());
    }

    #[test]
    fn omissions_skips_and_late_replies_are_disjoint() {
        let mut caller = Orders::new(6, 16, 3);
        let mut listener = Orders::new(0, 16, 3);
        for slot in [0, 1, 3, 4, 5] {
            caller.schedule(MS * slot);
            listener.echo(caller.take()).unwrap();
        }
        assert_eq!(listener.suppressed, 1);
        assert_eq!(listener.pending, [1, 2, 5, 6]);
        for seq in [2, 1, 1, 5, 6] {
            caller.answer(seq, MS * 6).unwrap();
        }
        assert!(caller.idle());
        let stats = caller.summary(MS * 2);
        assert_eq!(stats["count"], 5);
        assert_eq!(stats["skipped"], 1);
        assert_eq!(stats["skipped_limit"], 0);
        assert_eq!(stats["skipped_loop"], 1);
        assert_eq!(stats["answered"], 4);
        assert_eq!(stats["lost"], 1);
        assert_eq!(stats["late"], 2);
        assert_eq!(stats["on_time"], 2);
        assert_eq!(stats["misses"], 4);
        assert_eq!(stats["pass"], false);
        assert_eq!(stats["doubled"], 1);
        assert_eq!(stats["out_of_order"], 1);
        assert_eq!(stats["rtt_us"]["p50"], 2000.);
        assert_eq!(stats["scheduled_us"]["p50"], 5000.);
        assert!(stats["scheduled_us"]["p99.9"].is_null());
    }

    #[test]
    fn skipped_slots_alone_can_fail_the_scheduled_pass_mark() {
        // hgl_std#134. For 100,000 planned slots, 100 misses pass and
        // 101 fail even when every issued order meets the deadline.
        for skipped in [100_usize, 101] {
            let mut caller = Orders::new(100_000, 16, 0);
            for slot in skipped..100_000 {
                let at = MS * slot as u32;
                caller.schedule(at);
                let seq = caller.take();
                caller.answer(seq, at + MS).unwrap();
            }
            let stats = caller.summary(MS);
            assert_eq!(stats["skipped_loop"], skipped);
            assert_eq!(stats["late"], 0);
            assert_eq!(stats["misses"], skipped);
            assert_eq!(stats["pass"], skipped == 100);
        }
    }

    #[test]
    fn full_window_and_late_loop_do_not_double_count_a_gap() {
        let mut caller = Orders::new(7, 1, 0);
        caller.schedule(Duration::ZERO);
        let first = caller.take();
        caller.schedule(MS * 2);
        caller.answer(first, MS * 4).unwrap();
        caller.schedule(MS * 5);
        let second = caller.take();
        caller.answer(second, MS * 6).unwrap();
        // Slots 1–3 were blocked. Slot 4 and the final slot were unvisited.
        let stats = caller.summary(MS * 4);
        assert_eq!(stats["skipped_limit"], 3);
        assert_eq!(stats["skipped_loop"], 2);
        assert_eq!(stats["misses"], 5);
    }

    #[test]
    fn all_omitted_finishes_without_a_finite_rank() {
        let mut caller = Orders::new(1, 1, 1);
        caller.schedule(Duration::ZERO);
        assert!(!caller.idle());
        caller.take();
        assert!(caller.idle());
        let stats = caller.summary(MS);
        assert_eq!(stats["lost"], 1);
        assert_eq!(stats["late"], 0);
        assert!(stats["rtt_us"]["p50"].is_null());
    }
}
