//! One connection between two authenticated process starts (hgl-compiler#3528,
//! hgl_std#134 and the 26 December owner decisions on hgl_std#127).
//!
//! The owner drives one Link per pair with monotonic times. Drain [Link::poll]
//! after each event, in order. Process input through the deadline before
//! [Link::tick], and tick before later input.
//! Authenticate both starts before [Link::opened]. A restart is an explicit
//! trusted event, never inferred from a dial. Keep the attempt on every
//! completion, even when a socket handle is reused.
//!
//! The lower identity chooses the first compatible open connection. Report
//! simultaneous opens in dialler then dial number order to break ties.
//! The other side waits even on its own dial. On that same ordered connection:
//!
//! ```text
//! lower                  higher
//!       ---- Choose(s) --->
//!       <--- Accept(s) ----
//!       ---- Confirm(s) --->
//!       <--- Confirmed(s) -  live after the last byte is written
//! live on receipt
//! ```
//!
//! Only [Link::live] authorises data. A later choice is proof that the lower
//! side retired its predecessor. The higher side retires it before accepting.
//! Thus the lower side cannot start a second session while the higher still
//! uses the first. A retry naming a lost session proves that every earlier
//! choice has also ended, even if some choices never reached this side.
//! A retry cannot retire a newer choice. Under hgl_std#134 §3 the first
//! authenticated open or close conveys retirement even after the retry's
//! handshake deadline. Expiry prevents using that connection.
//! The lower side closes competing dials. The higher waits for closure, a
//! confirmation or the fixed handshake timeout. Repeat answers on the same
//! attempt without extending that timeout. Silence ends a half-open winner.
//! Progress assumes eventual timely delivery and timers. The last session
//! number can still be confirmed and used. Once it ends, or a new dial
//! would wrap its counter, close remaining candidates and emit [Action::Renew]
//! once. Wait for a fresh pair of process starts before further admission.
//!
//! Start the first dial immediately. After failure, let pending candidates
//! finish or expire, then sample once for the retry. Delay is relative to
//! the last failure. A new incoming dial can succeed during this interval.
//! Keep only a high-water mark per direction. A dial that arrives behind
//! another from the same start is stale, even if the newer one was refused.
//! Choose, Accept and an authenticated retry each prove the peer knows
//! a session number. Earlier dials are stale even if Confirmed is lost.
//! Sending Choose alone proves nothing about what reached the peer.
//!
//! Report even partial reads and writes on a live connection, including
//! controls. Check [Link::heartbeat_due] before starting a queued heartbeat.
//! Discard stale controls without closing a different connection. Budget
//! `dead_after` above `send_after` plus transit time and the longest loop
//! delay at both ends. The defaults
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
    /// Absolute allowance from dial or accept through confirmation.
    pub handshake: Duration,
    /// Minimum delay before another dial, in milliseconds.
    pub retry_min_ms: u32,
    /// First retry ceiling in milliseconds. Doubles on successive failures.
    pub retry_initial_ms: u32,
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
            handshake: Duration::from_secs(3),
            retry_min_ms: 250,
            retry_initial_ms: 500,
            retry_max_ms: 8000,
            max_connections: 4,
        }
    }
}

/// What the owner must do next. All actions refer to an exact attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Start the connection and send its dial record.
    Dial(Attempt),
    /// Queue this control in order. Report the final byte of the first
    /// Confirmed with [Link::confirmed_written] before sending data.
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    AwaitAccept,
    AwaitConfirm,
    AwaitConfirmed,
    WritingConfirmed,
    Live,
}

#[derive(Clone, Copy, Debug)]
struct Choice {
    path: Candidate,
    phase: Phase,
    heartbeat_pending: bool,
    heard: Time,
    sent: Time,
}

impl Choice {
    fn expires(self, settings: Settings) -> Time {
        if self.phase == Phase::Live {
            self.heard.after(settings.dead_after)
        } else {
            self.path.expires
        }
    }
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
    // Highest session the peer has named, retained across connection loss.
    peer_session: Option<SessionId>,
    waiting: Vec<Candidate>,
    choice: Option<Choice>,
    retry: Retry,
    ceiling_ms: u32,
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
            || settings.retry_min_ms > settings.retry_initial_ms
            || settings.retry_initial_ms > settings.retry_max_ms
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
            peer_session: None,
            waiting: Vec::new(),
            choice: None,
            retry: Retry::At(Time::default()),
            ceiling_ms: settings.retry_initial_ms,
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
            .filter(|c| c.phase == Phase::Live)
            .map(|c| (c.path.attempt, self.session))
    }

    fn retire(&mut self, now: Time) {
        if let Some(c) = self.choice.take() {
            let a = c.path.attempt;
            if c.phase == Phase::Live {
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
        self.ceiling_ms = self.settings.retry_initial_ms;
        self.outgoing = 0;
        self.incoming = 0;
        self.session = SessionId(0);
        self.peer_session = None;
        self.retry = Retry::Sample(now);
        Ok(())
    }

    /// Admit an authenticated incoming dial or complete our outgoing one.
    /// Supply the original local accept time, before authentication. For
    /// an outgoing connection the stored dial time takes precedence.
    /// Drain actions on success. If an expired retry retired a choice,
    /// its teardown is followed by [Action::Close] for the expired arrival.
    ///
    /// # Errors
    /// Refuse stale, duplicate, misdirected or excess admissions, arrivals
    /// after renewal was requested and undrained actions. Discard the refused
    /// arrival, leaving existing handles alone.
    pub fn opened(&mut self, now: Time, a: Attempt, accepted_at: Time) -> Result<(), Error> {
        self.ready()?;
        let path = if a.from == self.local {
            let index = self
                .waiting
                .iter()
                .position(|p| p.dialing && p.attempt == a && now <= p.expires)
                .ok_or(Error::Unexpected("dial completion"))?;
            self.waiting.remove(index)
        } else {
            let expires = accepted_at.after(self.settings.handshake);
            if accepted_at > now {
                return Err(Error::Unexpected("accept time"));
            }
            if !self.observe_dial(now, a) {
                return Err(Error::Unexpected("dial"));
            }
            if self.sessions_spent() {
                self.actions.push_back(Action::Close(a));
                self.exhausted();
                return Ok(());
            }
            if now > expires {
                // Errors leave no new actions to drain. When the old path
                // ended, return both closures in order to the owner.
                if self.actions.is_empty() {
                    return Err(Error::Unexpected("accept time"));
                }
                self.actions.push_back(Action::Close(a));
                return Ok(());
            }
            if self.waiting.len() + usize::from(self.choice.is_some())
                >= self.settings.max_connections
            {
                return Err(Error::Unexpected("connection limit"));
            }
            Candidate {
                attempt: a,
                expires,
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
            self.select(now, path, SessionId(next));
        } else {
            self.actions.push_back(Action::Close(a));
            self.exhausted();
        }
        Ok(())
    }

    // Learn the peer's retirement even if the authenticated connection
    // closes before admission or there is no room to keep it.
    fn observe_dial(&mut self, now: Time, a: Attempt) -> bool {
        // Option orders None before Some. Only the lower identity can
        // have issued a number this side hasn't seen yet.
        if matches!(self.retry, Retry::Exhausted)
            || a.from != self.peer
            || a.to != self.local
            || a.number <= self.incoming
            || a.replaces == Some(SessionId(0))
            || a.replaces < self.peer_session
            || (self.local < self.peer && a.replaces > Some(self.session))
        {
            return false;
        }
        self.incoming = a.number;
        self.peer_session = a.replaces;
        // hgl_std#134 §3. L retires each choice before issuing the next.
        // Drop the choice itself so neither a delayed Confirm nor a final
        // byte completion can activate it or close the successor.
        if a.replaces >= Some(self.session) {
            self.retire(now);
        }
        true
    }

    fn select(&mut self, now: Time, path: Candidate, s: SessionId) {
        let (phase, m) = if self.local < self.peer {
            (Phase::AwaitAccept, Message::Choose(s))
        } else {
            (Phase::AwaitConfirm, Message::Accept(s))
        };
        self.session = s;
        self.choice = Some(Choice {
            path,
            phase,
            heartbeat_pending: false,
            sent: now,
            heard: now,
        });
        self.actions.push_back(Action::Send(path.attempt, m));
    }

    /// Process a complete control on its original connection.
    ///
    /// # Errors
    /// Rejects stale or out-of-order controls and undrained actions.
    pub fn receive(&mut self, now: Time, a: Attempt, m: Message) -> Result<(), Error> {
        self.ready()?;
        let lower = self.local < self.peer;
        if let Message::Choose(s) = m
            && !lower
            && s > self.session
            && Some(s) > self.peer_session
        {
            let index = self
                .waiting
                .iter()
                .position(|p| !p.dialing && p.attempt == a && now <= p.expires)
                .ok_or(Error::Unexpected("choice connection"))?;
            let path = self.waiting.remove(index);
            self.retire(now);
            self.peer_session = Some(s);
            self.select(now, path, s);
            return Ok(());
        }
        let c = self
            .choice
            .as_mut()
            .filter(|c| c.path.attempt == a && now <= c.expires(self.settings))
            .ok_or(Error::Unexpected("late or unrelated control"))?;
        let s = self.session;
        let was_live = c.phase == Phase::Live;
        // Repeat a lost answer only for this exact choice. Never roll back
        // the phase, reopen the session or extend the negotiation deadline.
        match m {
            Message::Choose(id) if !lower && id == s => {
                self.actions.push_back(Action::Send(a, Message::Accept(s)));
            }
            Message::Accept(id) if lower && id == s => {
                self.peer_session = Some(s);
                self.actions.push_back(Action::Send(a, Message::Confirm(s)));
                if !was_live {
                    c.phase = Phase::AwaitConfirmed;
                }
            }
            Message::Confirm(id) if !lower && id == s => {
                if c.phase == Phase::WritingConfirmed {
                    // One answer is already on its way. Do not queue a
                    // second copy or cancel any later attempts.
                    return Ok(());
                }
                self.actions
                    .push_back(Action::Send(a, Message::Confirmed(s)));
                if !was_live {
                    c.phase = Phase::WritingConfirmed;
                    self.close_others();
                    return Ok(());
                }
            }
            Message::Confirmed(id)
                if lower && id == s && (c.phase == Phase::AwaitConfirmed || was_live) =>
            {
                if !was_live {
                    self.activate(now);
                    return Ok(());
                }
            }
            Message::Heartbeat(id) if was_live && id == s => {}
            _ => return Err(Error::Unexpected("link control")),
        }
        c.heard = now;
        Ok(())
    }

    /// The carrier wrote the final byte of the initial Confirmed record.
    /// Report partial progress separately with [Link::sent].
    ///
    /// # Errors
    /// Rejects stale, late or unrelated completions and undrained actions.
    pub fn confirmed_written(&mut self, now: Time, a: Attempt, s: SessionId) -> Result<(), Error> {
        self.ready()?;
        if self.session != s
            || !self.choice.is_some_and(|c| {
                c.path.attempt == a && c.phase == Phase::WritingConfirmed && now <= c.path.expires
            })
        {
            return Err(Error::Unexpected("confirmation write"));
        }
        self.activate(now);
        Ok(())
    }

    fn activate(&mut self, now: Time) {
        if let Some(c) = &mut self.choice {
            c.phase = Phase::Live;
            c.sent = now;
            c.heard = now;
            self.ceiling_ms = self.settings.retry_initial_ms;
            self.actions
                .push_back(Action::Live(c.path.attempt, self.session));
        }
    }

    /// Some bytes arrived, even part of a long message. Only the live
    /// connection has a sliding silence timer.
    ///
    /// # Errors
    /// Rejects unrelated traffic or undrained actions.
    pub fn received(&mut self, now: Time, a: Attempt) -> Result<(), Error> {
        self.activity(now, a)?.heard = now;
        Ok(())
    }

    /// Recheck immediately before the first byte of a queued heartbeat.
    /// A write in the meantime cancels the request.
    #[must_use]
    pub fn heartbeat_due(&self, now: Time, a: Attempt) -> bool {
        self.choice.is_some_and(|c| {
            // At equality the read that keeps this connection alive can
            // still arrive before tick. Match the write completion rule.
            c.path.attempt == a && c.heartbeat_pending && now <= c.expires(self.settings)
        })
    }

    /// Some bytes went out. Queuing alone does not restart the send timer.
    ///
    /// # Errors
    /// Rejects unrelated traffic or undrained actions.
    pub fn sent(&mut self, now: Time, a: Attempt) -> Result<(), Error> {
        // A partial write cannot move the absolute handshake deadline.
        if self.choice.is_some_and(|c| {
            c.phase == Phase::WritingConfirmed && c.path.attempt == a && now <= c.path.expires
        }) {
            return self.ready();
        }
        let c = self.activity(now, a)?;
        c.sent = now;
        c.heartbeat_pending = false;
        Ok(())
    }

    fn activity(&mut self, now: Time, a: Attempt) -> Result<&mut Choice, Error> {
        self.ready()?;
        self.choice
            .as_mut()
            .filter(|c| {
                c.phase == Phase::Live && c.path.attempt == a && now <= c.expires(self.settings)
            })
            .ok_or(Error::Unexpected("traffic"))
    }

    /// A dial failed or a connection broke. Report even an authenticated
    /// close that overtakes the open notification for the same attempt.
    ///
    /// # Errors
    /// Rejects undrained actions.
    pub fn broken(&mut self, now: Time, a: Attempt) -> Result<(), Error> {
        self.ready()?;
        self.observe_dial(now, a);
        if self.choice.is_some_and(|c| c.path.attempt == a) {
            self.retire(now);
        } else if let Some(i) = self.waiting.iter().position(|p| p.attempt == a) {
            self.waiting.remove(i);
            self.actions.push_back(Action::Close(a));
            self.retry = Retry::Sample(now);
        }
        if self.sessions_spent() {
            self.exhausted();
        }
        Ok(())
    }

    /// Next timer to run, including a request to sample the retry delay.
    #[must_use]
    pub fn deadline(&self) -> Option<Time> {
        let other = self.waiting.iter().map(|p| p.expires).min();
        if let Some(c) = self.choice {
            let mut due = c.expires(self.settings);
            if c.phase == Phase::Live && !c.heartbeat_pending {
                due = due.min(c.sent.after(self.settings.send_after));
            }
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
            if now >= c.expires(self.settings) {
                self.retire(now);
            } else if c.phase == Phase::Live
                && !c.heartbeat_pending
                && now >= c.sent.after(self.settings.send_after)
            {
                self.actions.push_back(Action::Send(
                    c.path.attempt,
                    Message::Heartbeat(self.session),
                ));
                c.heartbeat_pending = true;
            }
        }
        if self.sessions_spent() {
            self.exhausted();
        } else if self.choice.is_none() && self.waiting.is_empty() {
            self.retry(now, sample);
        }
        Ok(())
    }

    fn retry(&mut self, now: Time, sample: u32) {
        if let Retry::Sample(start) = self.retry {
            let width = self.ceiling_ms - self.settings.retry_min_ms + 1;
            self.ceiling_ms = self
                .ceiling_ms
                .saturating_mul(2)
                .min(self.settings.retry_max_ms);
            // The high half of the product maps all 32 bits into the range.
            let ms = u64::from(self.settings.retry_min_ms)
                + ((u64::from(sample) * u64::from(width)) >> 32);
            self.retry = Retry::At(start.after(Duration::from_millis(ms)));
        }
        if matches!(self.retry, Retry::At(t) if now >= t) {
            let Some(number) = self.outgoing.checked_add(1) else {
                self.exhausted();
                return;
            };
            self.outgoing = number;
            let a = Attempt {
                from: self.local,
                to: self.peer,
                number,
                replaces: self.latest_session(),
            };
            self.waiting.push(Candidate {
                attempt: a,
                expires: now.after(self.settings.handshake),
                dialing: true,
            });
            self.actions.push_back(Action::Dial(a));
        }
    }

    // An authenticated retry may name a session we never saw chosen.
    fn latest_session(&self) -> Option<SessionId> {
        (self.session.0 != 0)
            .then_some(self.session)
            .max(self.peer_session)
    }

    fn sessions_spent(&self) -> bool {
        self.choice.is_none() && self.latest_session() == Some(SessionId(u64::MAX))
    }

    fn exhausted(&mut self) {
        if matches!(self.retry, Retry::Exhausted) {
            return;
        }
        self.close_others();
        self.retry = Retry::Exhausted;
        self.actions.push_back(Action::Renew);
    }
}

// Only the peer can send a maximum session in one step. Seed the local
// counters here to exercise their last valid values without a test API.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_local_session_cannot_start_another_dial() {
        let mut l = Link::new(ProcessId(1), ProcessId(2), Settings::default()).unwrap();
        let now = Time::default();
        l.session = SessionId(u64::MAX - 1);
        l.tick(now, 0).unwrap();
        let Some(Action::Dial(a)) = l.poll() else {
            panic!("missing dial")
        };
        l.opened(now, a, now).unwrap();
        assert_eq!(
            l.poll(),
            Some(Action::Send(a, Message::Choose(SessionId(u64::MAX))))
        );
        l.broken(now, a).unwrap();
        assert_eq!(l.poll(), Some(Action::Close(a)));
        assert_eq!(l.poll(), Some(Action::Renew));
        assert_eq!(l.deadline(), None);
    }

    #[test]
    fn dial_exhaustion_survives_late_arrivals_and_failures() {
        let mut l = Link::new(ProcessId(1), ProcessId(2), Settings::default()).unwrap();
        l.outgoing = u64::MAX;
        let now = Time::default();
        l.tick(now, 0).unwrap();
        assert_eq!(l.poll(), Some(Action::Renew));
        let a = Attempt {
            from: l.peer,
            to: l.local,
            number: 1,
            replaces: None,
        };
        assert!(l.opened(now, a, now).is_err());
        l.broken(now, a).unwrap();
        l.tick(now, 0).unwrap();
        assert_eq!(l.poll(), None);
        assert_eq!(l.deadline(), None);
    }
}
