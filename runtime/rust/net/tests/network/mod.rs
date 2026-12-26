//! Seeded transport for protocol tests (#3546). One clock for any number
//! of process pairs. Drain events before running timers. Then write up to
//! the space offered for each direction and advance one millisecond.
//! The transport knows authenticated dials and bytes, never session state.

use hgl_net::{ProcessId, Time, link::Attempt};
use std::{collections::VecDeque, time::Duration};

/// Per direction. Delay includes at least one clock step.
#[derive(Clone, Copy)]
pub struct Settings {
    /// Minimum time in flight in milliseconds.
    pub delay: u32,
    /// Additional delay drawn independently for each write, preserving order.
    pub spread: u32,
    /// Maximum bytes sent per millisecond.
    pub rate: usize,
    /// Maximum bytes sent but not yet read.
    pub buffer: usize,
    /// Maximum bytes returned by a single read.
    pub read: usize,
}

/// A notification at one endpoint.
#[derive(Debug)]
pub enum Event {
    /// Authenticated open. The two ends can finish at different times.
    Open(Time),
    /// A prefix of the stream, possibly spanning writes.
    Read(Vec<u8>),
    /// Reset or refused dial.
    Broken,
}

/// One endpoint and the stream flowing towards it.
struct End {
    local: ProcessId,
    remote: ProcessId,
    attempt: Attempt,
    accepted: Time,
    opens: Option<Time>,
    bytes: VecDeque<(Time, u8)>,
    sent: usize,
    broken: bool,
}

/// Simulated sockets. No byte can overtake another on a stream.
pub struct Network {
    settings: Settings,
    seed: u64,
    now: Time,
    ends: Vec<End>,
    dead: Vec<ProcessId>,
    stalled: Vec<(ProcessId, ProcessId)>,
}

impl Network {
    /// Replaying the same inputs with this seed reproduces all choices.
    pub fn new(seed: u64, settings: Settings) -> Self {
        assert!(settings.delay > 0 && settings.read > 0);
        Self {
            settings,
            seed,
            now: Time::default(),
            ends: vec![],
            dead: vec![],
            stalled: vec![],
        }
    }

    /// A deterministic draw for the driver, including link retry jitter.
    pub fn sample(&mut self) -> u32 {
        // SplitMix64 also works when the replay seed is zero.
        self.seed = self.seed.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        (z ^ (z >> 31)) as u32
    }

    fn arrival(&mut self) -> Time {
        let extra = u64::from(self.sample()) % (u64::from(self.settings.spread) + 1);
        self.now.after(Duration::from_millis(
            u64::from(self.settings.delay) + extra,
        ))
    }

    /// Current virtual time.
    pub fn now(&self) -> Time {
        self.now
    }

    /// Refill each direction's throughput allowance.
    pub fn advance(&mut self) {
        self.now = self.now.after(Duration::from_millis(1));
        for end in &mut self.ends {
            end.sent = 0;
        }
    }

    /// Start an authenticated connection. Call twice for crossed dials.
    pub fn dial(&mut self, a: Attempt) {
        let refused = self.dead.contains(&a.to);
        for (local, remote) in [(a.from, a.to), (a.to, a.from)] {
            if self.dead.contains(&local) {
                continue;
            }
            let opens = self.arrival();
            self.ends.push(End {
                local,
                remote,
                attempt: a,
                accepted: self.now,
                opens: Some(opens),
                bytes: VecDeque::new(),
                sent: 0,
                broken: refused,
            });
        }
    }

    /// Reset both endpoints and lose outstanding bytes.
    pub fn reset(&mut self, a: Attempt) {
        for end in self.ends.iter_mut().filter(|end| end.attempt == a) {
            end.broken = true;
        }
    }

    /// Drop a local endpoint. A partition can hide the close from its peer.
    pub fn close(&mut self, local: ProcessId, a: Attempt) {
        self.ends.retain(|e| e.local != local || e.attempt != a);
        self.reset(a);
    }

    /// Keep a direction open without delivering bytes or close notifications.
    pub fn stall(&mut self, from: ProcessId, to: ProcessId) {
        if !self.stalled.contains(&(from, to)) {
            self.stalled.push((from, to));
        }
    }

    /// Resume all stalled directions, including any held bytes.
    pub fn heal(&mut self) {
        self.stalled.clear();
    }

    /// The peer gets no immediate death notification.
    pub fn kill(&mut self, local: ProcessId) {
        self.dead.push(local);
        self.ends.retain(|e| e.local != local);
    }

    /// Discard old sockets. The driver supplies a fresh identity and reports
    /// its verified change to surviving peers.
    pub fn restart(&mut self, old: ProcessId, new: ProcessId) {
        assert_ne!(old, new);
        self.ends.retain(|e| e.local != old && e.remote != old);
        self.dead.retain(|&p| p != old);
    }

    /// Return one due completion. Simultaneous opens follow link's tie order.
    pub fn poll(&mut self) -> Option<(ProcessId, Attempt, Event)> {
        let index = self
            .ends
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                if self.stalled.contains(&(e.remote, e.local)) {
                    return false;
                }
                e.broken
                    || e.opens.map_or_else(
                        || e.bytes.front().is_some_and(|&(time, _)| time <= self.now),
                        |time| time <= self.now,
                    )
            })
            .min_by_key(|(_, e)| (e.attempt.from, e.attempt.number))
            .map(|(i, _)| i)?;
        let limit = 1 + self.sample() as usize % self.settings.read;
        let e = &mut self.ends[index];
        let (local, a) = (e.local, e.attempt);
        let event = if e.broken {
            self.ends.remove(index);
            Event::Broken
        } else if e.opens.take().is_some() {
            Event::Open(e.accepted)
        } else {
            let mut bytes = Vec::new();
            while bytes.len() < limit && e.bytes.front().is_some_and(|&(time, _)| time <= self.now)
            {
                bytes.push(e.bytes.pop_front().unwrap().1);
            }
            Event::Read(bytes)
        };
        Some((local, a, event))
    }

    /// Number of complete connections once open and close events settle.
    pub fn connections(&self) -> usize {
        assert!(self.ends.iter().all(|e| !e.broken && e.opens.is_none()));
        assert!(self.ends.len().is_multiple_of(2));
        self.ends.len() / 2
    }

    /// Connections with space to accept a write this tick.
    pub fn writable(&self) -> Vec<(ProcessId, Attempt, usize)> {
        self.ends
            .iter()
            .filter_map(|e| {
                if e.opens.is_some() || e.broken {
                    return None;
                }
                let target = self
                    .ends
                    .iter()
                    .find(|p| p.local == e.remote && p.attempt == e.attempt)?;
                let space =
                    (self.settings.rate - e.sent).min(self.settings.buffer - target.bytes.len());
                (space > 0).then_some((e.local, e.attempt, space))
            })
            .collect()
    }

    /// Commit up to the offered space. The flight queue also models the
    /// socket buffer, so backpressure persists through a stall.
    pub fn send(&mut self, from: ProcessId, a: Attempt, bytes: &[u8]) {
        let arrival = self.arrival();
        let source = self
            .ends
            .iter_mut()
            .find(|e| e.local == from && e.attempt == a)
            .unwrap();
        source.sent += bytes.len();
        assert!(source.sent <= self.settings.rate);
        let target = self
            .ends
            .iter_mut()
            .find(|e| e.local != from && e.attempt == a)
            .unwrap();
        assert!(target.bytes.len() + bytes.len() <= self.settings.buffer);
        let due = target
            .bytes
            .back()
            .map_or(arrival, |&(last, _)| last.max(arrival));
        target.bytes.extend(bytes.iter().map(|&b| (due, b)));
    }
}
