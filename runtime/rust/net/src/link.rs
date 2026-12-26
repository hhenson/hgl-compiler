//! One connection between two authenticated process starts (hgl-compiler#3528,
//! hgl_std#134 and the 26 December owner decisions on hgl_std#127).
//!
//! The owner drives one Link per pair with monotonic times. Drain [Link::poll]
//! after each event, in order. Run due [Link::tick] calls before late input.
//! Authenticate both starts before [Link::opened]. A restart is an explicit
//! trusted event, never inferred from a dial. Keep the attempt on every
//! completion, even when a socket handle is reused.
//!
//! The lower identity chooses the first open connection and keeps its choice.
//! The other side waits even on its own dial. On that same ordered connection:
//!
//! ```text
//! lower                  higher
//!       ---- Choose(s) --->
//!       <--- Confirm(s) ---
//!       ---- Commit(s) --->   (before any data in this direction)
//! live                     live on receipt
//! ```
//!
//! Only [Link::live] authorises data. A later choice is proof that the lower
//! side retired its predecessor. The higher side retires it before confirming.
//! Thus the lower side cannot start a second session while the higher still
//! uses the first. A fresh dial naming a lost session retires only that session.
//! The lower side closes competing dials. The higher waits for closure, a
//! choice or the fixed handshake timeout. Lost steps, including a lost commit,
//! cannot keep a handshake alive. Silence eventually ends a half-open winner.
//! Progress assumes eventual timely delivery and timers, and fresh identities
//! before counters wrap.
//!
//! Report even partial reads and writes. Budget dead_after above send_after
//! plus the longest loop delay at BOTH ends and transit time. The defaults
//! allow 80 ms of computation and 20 ms of other work at each end and 50 ms
//! transit (250 ms total), with additional margin for delays. The same rules
//! apply on every carrier.

mod message;
pub use message::{Attempt, Message};

use crate::{Error, ProcessId, SessionId, Time};
use std::collections::VecDeque;
use std::time::Duration;

/// Local bounds and times. The defaults are prototype settings.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// Heartbeat after this much outbound silence.
    pub send_after: Duration,
    /// Retire after this much inbound silence.
    pub dead_after: Duration,
    /// Absolute allowance from dial or admission through confirmation.
    pub handshake: Duration,
    /// Minimum delay before another dial, in milliseconds.
    pub retry_min_ms: u32,
    /// Maximum delay before another dial, in milliseconds.
    pub retry_max_ms: u32,
    /// Connections including the winner and outstanding dials. At least two.
    pub max_connections: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            send_after: Duration::from_secs(2),
            dead_after: Duration::from_millis(6250),
            handshake: Duration::from_secs(5),
            retry_min_ms: 100,
            retry_max_ms: 1000,
            max_connections: 4,
        }
    }
}

/// What the owner must do next. All actions refer to an exact attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Start the connection and send its dial record.
    Dial(Attempt),
    /// Queue this control in order before later data.
    Send(Attempt, Message),
    /// Data may now pass on this connection and session only.
    Live(Attempt, SessionId),
    /// Stop accepting or sending data immediately.
    Stop(Attempt, SessionId),
    /// Mark that session dead.
    Dead(Attempt, SessionId),
    /// Close the connection or cancel the dial.
    Close(Attempt),
    /// The counter space is spent. Obtain a fresh process identity.
    Renew,
}

#[derive(Clone, Copy, Debug)]
struct Candidate {
    attempt: Attempt,
    expires: Time,
    dialing: bool,
}

#[derive(Clone, Copy, Debug)]
struct Choice {
    path: Candidate,
    live: bool,
    heard: Time,
    sent: Time,
}

#[derive(Clone, Copy, Debug)]
enum Retry {
    At(Time),
    Sample(Time),
    Exhausted,
}

/// The decision for one pair. A single slot holds the only possible winner.
/// A bounded set of other dials can wait for the decision or for closure.
#[derive(Clone, Debug)]
pub struct Link {
    local: ProcessId,
    peer: ProcessId,
    settings: Settings,
    outgoing: u64,
    incoming: u64,
    session: SessionId,
    waiting: Vec<Candidate>,
    choice: Option<Choice>,
    retry: Retry,
    actions: VecDeque<Action>,
}

impl Link {
    /// The first dial is due immediately. Either peer can also accept first.
    ///
    /// # Errors
    /// Rejects identical starts or settings that cannot make progress.
    pub fn new(local: ProcessId, peer: ProcessId, settings: Settings) -> Result<Self, Error> {
        if local == peer
            || settings.send_after.is_zero()
            || settings.dead_after <= settings.send_after
            || settings.handshake.is_zero()
            || settings.retry_min_ms == 0
            || settings.retry_min_ms > settings.retry_max_ms
            || settings.max_connections < 2
        {
            return Err(Error::Malformed("link settings or identities"));
        }
        Ok(Self {
            local,
            peer,
            settings,
            outgoing: 0,
            incoming: 0,
            session: SessionId(0),
            waiting: Vec::new(),
            choice: None,
            retry: Retry::At(Time::default()),
            actions: VecDeque::new(),
        })
    }

    /// Take the next action. Drain before reporting another event.
    pub fn poll(&mut self) -> Option<Action> {
        self.actions.pop_front()
    }

    // At most one event's output can accumulate, even under hostile input.
    fn ready(&self) -> Result<(), Error> {
        if self.actions.is_empty() {
            Ok(())
        } else {
            Err(Error::Unexpected("undrained link actions"))
        }
    }

    /// The connection and session currently allowed to carry data.
    #[must_use]
    pub fn live(&self) -> Option<(Attempt, SessionId)> {
        self.choice
            .filter(|c| c.live)
            .map(|c| (c.path.attempt, self.session))
    }

    fn retire(&mut self, now: Time) {
        if let Some(c) = self.choice.take() {
            let a = c.path.attempt;
            if c.live {
                self.actions.push_back(Action::Stop(a, self.session));
                self.actions.push_back(Action::Dead(a, self.session));
            }
            self.actions.push_back(Action::Close(a));
            self.retry = Retry::Sample(now);
        }
    }

    fn close_others(&mut self) {
        for path in self.waiting.drain(..) {
            self.actions.push_back(Action::Close(path.attempt));
        }
    }

    /// The owner learned a new peer start. End everything of the old one.
    ///
    /// # Errors
    /// Rejects a repeated or local identity and undrained actions.
    pub fn restarted(&mut self, now: Time, peer: ProcessId) -> Result<(), Error> {
        self.ready()?;
        if peer == self.local || peer == self.peer {
            return Err(Error::Unexpected("peer start"));
        }
        self.retire(now);
        self.close_others();
        self.peer = peer;
        self.outgoing = 0;
        self.incoming = 0;
        self.session = SessionId(0);
        self.retry = Retry::Sample(now);
        Ok(())
    }

    /// Admit an authenticated incoming dial or complete our outgoing one.
    ///
    /// # Errors
    /// Refuse stale, duplicate, misdirected or excess admissions and undrained
    /// actions. Discard the refused arrival, leaving existing handles alone.
    pub fn opened(&mut self, now: Time, a: Attempt) -> Result<(), Error> {
        self.ready()?;
        let path = if a.from == self.local {
            let index = self
                .waiting
                .iter()
                .position(|p| p.dialing && p.attempt == a && now < p.expires)
                .ok_or(Error::Unexpected("dial completion"))?;
            self.waiting.remove(index)
        } else {
            if a.from != self.peer || a.to != self.local || a.number <= self.incoming {
                return Err(Error::Unexpected("dial"));
            }
            self.incoming = a.number;
            if a.replaces == Some(self.session) {
                self.retire(now);
            }
            if self.waiting.len() + usize::from(self.choice.is_some())
                >= self.settings.max_connections
            {
                return Err(Error::Unexpected("connection limit"));
            }
            Candidate {
                attempt: a,
                expires: now.after(self.settings.handshake),
                dialing: false,
            }
        };
        let path = Candidate {
            dialing: false,
            ..path
        };
        if self.local > self.peer {
            self.waiting.push(path);
        } else if self.choice.is_some() {
            self.actions.push_back(Action::Close(a));
        } else if let Some(next) = self.session.0.checked_add(1) {
            self.close_others();
            self.select(now, path, SessionId(next), Message::Choose(SessionId(next)));
        } else {
            self.actions.push_back(Action::Close(a));
            self.exhausted();
        }
        Ok(())
    }

    fn select(&mut self, now: Time, path: Candidate, s: SessionId, m: Message) {
        self.session = s;
        self.choice = Some(Choice {
            path,
            live: false,
            sent: now,
            heard: now,
        });
        self.actions.push_back(Action::Send(path.attempt, m));
    }

    /// Process a complete control on its original connection.
    ///
    /// # Errors
    /// Rejects stale, repeated or out-of-order controls and undrained actions.
    pub fn receive(&mut self, now: Time, a: Attempt, m: Message) -> Result<(), Error> {
        self.ready()?;
        if let Message::Choose(s) = m {
            if self.local < self.peer || s <= self.session {
                return Err(Error::Unexpected("choice"));
            }
            let index = self
                .waiting
                .iter()
                .position(|p| !p.dialing && p.attempt == a && now < p.expires)
                .ok_or(Error::Unexpected("choice connection"))?;
            let path = self.waiting.remove(index);
            self.retire(now);
            self.select(now, path, s, Message::Confirm(s));
            return Ok(());
        }
        let c = self
            .choice
            .as_mut()
            .filter(|c| c.path.attempt == a)
            .ok_or(Error::Unexpected("connection"))?;
        if c.live {
            if m != Message::Heartbeat(self.session) {
                return Err(Error::Unexpected("live control"));
            }
        } else {
            if now >= c.path.expires {
                return Err(Error::Unexpected("late confirmation"));
            }
            if self.local < self.peer && m == Message::Confirm(self.session) {
                self.actions
                    .push_back(Action::Send(a, Message::Commit(self.session)));
                c.sent = now;
            } else if self.local < self.peer || m != Message::Commit(self.session) {
                return Err(Error::Unexpected("confirmation"));
            }
            c.live = true;
            self.actions.push_back(Action::Live(a, self.session));
        }
        c.heard = now;
        Ok(())
    }

    /// Some bytes arrived, even part of a long message. Only the live
    /// connection has a sliding silence timer.
    ///
    /// # Errors
    /// Rejects unrelated traffic or undrained actions.
    pub fn received(&mut self, now: Time, a: Attempt) -> Result<(), Error> {
        self.activity(a)?.heard = now;
        Ok(())
    }

    /// Some bytes went out. A queued control already counts as a send.
    ///
    /// # Errors
    /// Rejects unrelated traffic or undrained actions.
    pub fn sent(&mut self, now: Time, a: Attempt) -> Result<(), Error> {
        self.activity(a)?.sent = now;
        Ok(())
    }

    fn activity(&mut self, a: Attempt) -> Result<&mut Choice, Error> {
        self.ready()?;
        self.choice
            .as_mut()
            .filter(|c| c.live && c.path.attempt == a)
            .ok_or(Error::Unexpected("traffic"))
    }

    /// A dial failed or a connection broke. Late completions do nothing.
    ///
    /// # Errors
    /// Rejects undrained actions.
    pub fn broken(&mut self, now: Time, a: Attempt) -> Result<(), Error> {
        self.ready()?;
        if self.choice.is_some_and(|c| c.path.attempt == a) {
            self.retire(now);
        } else if let Some(i) = self.waiting.iter().position(|p| p.attempt == a) {
            self.waiting.remove(i);
            self.actions.push_back(Action::Close(a));
            self.retry = Retry::Sample(now);
        }
        Ok(())
    }

    /// Next timer to run, including a request to sample the retry delay.
    #[must_use]
    pub fn deadline(&self) -> Option<Time> {
        let other = self.waiting.iter().map(|p| p.expires).min();
        if let Some(c) = self.choice {
            let due = if c.live {
                c.sent
                    .after(self.settings.send_after)
                    .min(c.heard.after(self.settings.dead_after))
            } else {
                c.path.expires
            };
            Some(other.map_or(due, |t| t.min(due)))
        } else if other.is_some() {
            other
        } else {
            match self.retry {
                Retry::At(t) | Retry::Sample(t) => Some(t),
                Retry::Exhausted => None,
            }
        }
    }

    /// Run due timers. Supply a fresh uniform sample for retry jitter.
    ///
    /// # Errors
    /// Rejects undrained actions.
    pub fn tick(&mut self, now: Time, sample: u32) -> Result<(), Error> {
        self.ready()?;
        self.waiting.retain(|p| {
            if now < p.expires {
                return true;
            }
            self.actions.push_back(Action::Close(p.attempt));
            self.retry = Retry::Sample(now);
            false
        });
        if let Some(c) = &mut self.choice {
            if if c.live {
                now >= c.heard.after(self.settings.dead_after)
            } else {
                now >= c.path.expires
            } {
                self.retire(now);
            } else if c.live && now >= c.sent.after(self.settings.send_after) {
                self.actions.push_back(Action::Send(
                    c.path.attempt,
                    Message::Heartbeat(self.session),
                ));
                c.sent = now;
            }
        }
        if self.choice.is_none() && self.waiting.is_empty() {
            self.retry(now, sample);
        }
        Ok(())
    }

    fn retry(&mut self, now: Time, sample: u32) {
        if let Retry::Sample(start) = self.retry {
            let width = self.settings.retry_max_ms - self.settings.retry_min_ms + 1;
            // The high half of the product maps all 32 bits into the range.
            let ms = u64::from(self.settings.retry_min_ms)
                + ((u64::from(sample) * u64::from(width)) >> 32);
            self.retry = Retry::At(start.after(Duration::from_millis(ms)));
        }
        if matches!(self.retry,Retry::At(t) if now >= t) {
            let Some(number) = self.outgoing.checked_add(1) else {
                self.exhausted();
                return;
            };
            self.outgoing = number;
            let a = Attempt {
                from: self.local,
                to: self.peer,
                number,
                replaces: (self.session.0 != 0).then_some(self.session),
            };
            self.waiting.push(Candidate {
                attempt: a,
                expires: now.after(self.settings.handshake),
                dialing: true,
            });
            self.actions.push_back(Action::Dial(a));
        }
    }

    fn exhausted(&mut self) {
        self.retry = Retry::Exhausted;
        self.actions.push_back(Action::Renew);
    }
}
