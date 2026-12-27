//! Optional #3547 experiment with one order in flight. Each interval uses
//! one local clock. Neither role subtracts a peer's timestamp from its own.
use serde_json::{Value, json};
use std::time::{Duration, Instant};

pub(super) struct Probe {
    pub echo_first: bool,
    // The caller observes the credit before the reply in the baseline.
    // The listener observes the request before filling the echo.
    start: Option<Instant>,
    gaps: Vec<Duration>,
    read_again: bool,
    polled: bool,
    split: usize,
    waits: usize,
    sent: Option<Instant>,
    planned_to_fill: Vec<Duration>,
    fill_to_echo: Vec<Duration>,
}

impl Probe {
    pub fn new(count: usize, caller: bool, echo_first: bool) -> Self {
        let requests = if caller { count } else { 0 };
        Self {
            echo_first,
            start: None,
            gaps: Vec::with_capacity(count),
            read_again: false,
            polled: false,
            split: 0,
            waits: 0,
            sent: None,
            planned_to_fill: Vec::with_capacity(requests),
            fill_to_echo: Vec::with_capacity(requests),
        }
    }

    pub fn start(&mut self, now: Instant) {
        self.start = Some(now);
        self.read_again = false;
        self.polled = false;
    }

    pub fn next_read(&mut self) {
        self.read_again = true;
    }

    pub fn poll(&mut self) {
        self.polled = true;
    }

    pub fn request(&mut self, planned: Instant, now: Instant) {
        self.sent = Some(now);
        self.planned_to_fill.push(now - planned);
    }

    pub fn finish(&mut self, now: Instant) {
        if let Some(sent) = self.sent.take() {
            self.fill_to_echo.push(now - sent);
        }
        if let Some(start) = self.start.take() {
            self.gaps.push(now - start);
            self.split += usize::from(self.read_again);
            self.waits += usize::from(self.polled);
        }
    }

    pub fn report(&mut self, caller: bool) -> Value {
        if caller {
            json!({
                "planned_to_fill_us": ranks(&mut self.planned_to_fill),
                "fill_to_echo_us": ranks(&mut self.fill_to_echo),
                "credit_to_echo_us": ranks(&mut self.gaps),
                "another_read": self.split, "polled": self.waits
            })
        } else {
            json!({"request_to_echo_fill_us": ranks(&mut self.gaps)})
        }
    }
}

fn ranks(samples: &mut [Duration]) -> Value {
    samples.sort_unstable();
    let n = samples.len();
    if n == 0 {
        return Value::Null;
    }
    let us = |p: usize| samples[(n * p).div_ceil(100) - 1].as_nanos() as f64 / 1000.;
    json!({"count": n, "p50": us(50), "p99": us(99)})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_count_reads_and_polls_between_credit_and_echo() {
        let t = Instant::now();
        let us = Duration::from_micros;
        let mut p = Probe::new(3, true, false);
        for i in 0..3 {
            p.request(t, t + us(4));
            p.next_read();
            p.poll();
            p.start(t + us(20));
            if i != 0 {
                p.next_read();
            }
            if i == 2 {
                p.poll();
            }
            p.finish(t + us(21 + i));
        }
        let report = p.report(true);
        assert_eq!(report["planned_to_fill_us"]["p50"], 4.);
        assert_eq!(report["fill_to_echo_us"]["p50"], 18.);
        assert_eq!(report["credit_to_echo_us"]["p50"], 2.);
        assert_eq!(report["another_read"], 2);
        assert_eq!(report["polled"], 1);
    }
}
