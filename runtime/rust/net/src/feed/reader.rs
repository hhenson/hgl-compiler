//! Local fan-out and ordered breaks for #3532 (SVC-37, hgl_std#134).
//! A late reader samples the last delivered cycle, then joins the same
//! delivery stream as its neighbours. No queue is needed per subscriber.

use super::message::{self, ACK, BATCH, BREAK, JOIN, LEAVE, RECORD};
use super::{Binding, Bytes, Message, Reason, Settings, limit};
use crate::{Error, Time};
use std::collections::{BTreeSet, VecDeque};

/// Observable state at the last graph event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Awaiting a sample.
    Connecting,
    /// The writer accepted this interest.
    Connected,
    /// Changes may have been missed. The reason stays until restart.
    Broken(Reason),
}

/// One action for the owner. Fan out each graph event to [Reader::subscribers].
#[derive(Debug)]
pub enum Event {
    /// Submit a control message on this binding.
    Send(Message),
    /// A transition occupies its own cycle.
    State(State),
    /// The first value of a join.
    Sample(Bytes),
    /// Exactly one later writer cycle.
    Change(Bytes),
}

/// One shared interest in a selection on this process.
pub struct Reader {
    settings: Settings,
    binding: Binding,
    apply: fn(&Bytes, &Bytes) -> Result<Bytes, Error>,
    subscribers: BTreeSet<u64>,
    join: u64,
    state: State,
    control: Option<Message>,
    current: Option<Bytes>,
    pending: VecDeque<Bytes>,
    bytes: usize,
    accepted: u64,
    closing: Option<Reason>,
}

impl Reader {
    /// Each change replaces the value in full.
    #[must_use]
    pub fn new(settings: Settings, binding: Binding) -> Self {
        Self::with_delta(settings, binding, |_, next| Ok(next.clone()))
    }

    /// Supply a bounded, checked delta application for late local samples.
    #[must_use]
    pub fn with_delta(
        settings: Settings,
        binding: Binding,
        apply: fn(&Bytes, &Bytes) -> Result<Bytes, Error>,
    ) -> Self {
        Self {
            settings,
            binding,
            apply,
            subscribers: BTreeSet::new(),
            join: 0,
            state: State::Connecting,
            control: None,
            current: None,
            pending: VecDeque::new(),
            bytes: 0,
            accepted: 0,
            closing: None,
        }
    }

    /// The subscriber ids for this delivery, in deterministic order.
    pub fn subscribers(&self) -> impl Iterator<Item = u64> + '_ {
        self.subscribers.iter().copied()
    }

    /// Current connection state, also available to late observers.
    #[must_use]
    pub fn state(&self) -> State {
        self.state
    }

    fn start(&mut self, binding: Binding) -> Result<(), Error> {
        self.join = self
            .join
            .checked_add(1)
            .ok_or(Error::Unexpected("join exhausted"))?;
        self.binding = binding;
        self.state = State::Connecting;
        self.accepted = 0;
        self.current = None;
        self.control = Some(Message::new(JOIN, self.join, &[]));
        Ok(())
    }

    /// Join locally. Deliver the returned sample only to this newcomer
    /// (SVC-37). Only the first subscriber sends a join.
    pub fn subscribe(&mut self, _now: Time, id: u64) -> Result<Option<Bytes>, Error> {
        if self.subscribers.contains(&id) {
            return Err(Error::Unexpected("duplicate subscriber"));
        }
        if self.subscribers.len() >= self.settings.subscribers {
            return Err(limit(self.subscribers.len() + 1, self.settings.subscribers));
        }
        if self.subscribers.is_empty() {
            self.start(self.binding)?;
        }
        self.subscribers.insert(id);
        Ok(self.current.clone())
    }

    /// The last leave cancels the whole interest, including queued work.
    pub fn leave(&mut self, _now: Time, id: u64) {
        if self.subscribers.remove(&id) && self.subscribers.is_empty() {
            self.pending.clear();
            self.bytes = 0;
            self.current = None;
            self.closing = None;
            self.control = Some(Message::new(LEAVE, self.join, &[]));
        }
    }

    /// After observing a break, resample all remaining interests together.
    pub fn restart(&mut self, _now: Time, binding: Binding) -> Result<(), Error> {
        if !matches!(self.state, State::Broken(_)) || self.subscribers.is_empty() {
            return Err(Error::Unexpected(
                "restart before break or without interest",
            ));
        }
        self.start(binding)
    }

    fn stop(&mut self, reason: Reason) {
        self.closing.get_or_insert(reason);
        self.control = None;
    }

    /// End the binding once. Already accepted cycles come before the break.
    pub fn lost(&mut self, _now: Time, binding: Binding) {
        if binding == self.binding
            && !self.subscribers.is_empty()
            && !matches!(self.state, State::Broken(_))
        {
            self.stop(Reason::Lost);
        }
    }

    /// The channel discarded its partial assembly and delivered the reserved
    /// abort. If it crossed a new join, that join also lost the channel.
    pub fn aborted(&mut self, now: Time, binding: Binding, payload: &[u8]) -> Result<(), Error> {
        let result = if payload.first() == Some(&BREAK) {
            self.receive(now, binding, payload)
        } else {
            Err(Error::Malformed("feed abort"))
        };
        // Preserve an accepted reason. A retired join's reason is ignored.
        self.lost(now, binding);
        result
    }

    /// Check an entire message before admitting any of its cycles.
    pub fn receive(&mut self, _now: Time, binding: Binding, input: &[u8]) -> Result<(), Error> {
        if binding != self.binding {
            return Err(Error::Unexpected("feed binding"));
        }
        if self.closing.is_some()
            || matches!(self.state, State::Broken(_))
            || self.subscribers.is_empty()
        {
            return Ok(());
        }
        let result = self.admit(input);
        if result.is_err() {
            self.stop(Reason::Invalid);
        }
        result
    }

    fn admit(&mut self, mut input: &[u8]) -> Result<(), Error> {
        let (kind, join) = message::header(&mut input)?;
        if join < self.join {
            return Ok(());
        }
        if join != self.join {
            return Err(Error::Unexpected("future join"));
        }
        if kind == BREAK {
            self.stop(message::reason(input)?);
            return Ok(());
        }
        if kind != BATCH {
            return Err(Error::Unexpected("feed data"));
        }
        let first = u64::from_be_bytes(message::take(&mut input)?);
        let count = u32::from_be_bytes(message::take(&mut input)?);
        if count == 0 || first == 0 {
            return Err(Error::Malformed("empty batch or zero cycle"));
        }
        if count > self.settings.batch {
            return Err(limit(count as usize, self.settings.batch as usize));
        }
        let last = first
            .checked_add(u64::from(count - 1))
            .ok_or(Error::Malformed("cycle range"))?;
        // Validate even a repeated or out-of-order batch. Stage borrowed
        // slices only, bounded by the smaller of the batch and cycle limits.
        if count as usize >= self.settings.cycles {
            self.stop(Reason::Cycles);
            return Err(limit(
                count as usize,
                self.settings.cycles.saturating_sub(1),
            ));
        }
        if input.len() >= self.settings.bytes {
            self.stop(Reason::Bytes);
            return Err(limit(input.len(), self.settings.bytes.saturating_sub(1)));
        }
        let size = input.len();
        let mut batch = Vec::new();
        for number in first..=last {
            let [sample] = message::take(&mut input)?;
            if sample != u8::from(number == 1) {
                return Err(Error::Malformed("sample position"));
            }
            let size = u32::from_be_bytes(message::take(&mut input)?) as usize;
            let (body, rest) = input.split_at_checked(size).ok_or(Error::Short)?;
            batch.push(body);
            input = rest;
        }
        message::end(input)?;
        if last <= self.accepted {
            return Ok(());
        }
        if first != self.accepted + 1 {
            self.stop(Reason::Gap);
            return Err(Error::Unexpected("cycle gap or overlap"));
        }
        let cycles = self.pending.len().saturating_add(count as usize);
        let bytes = self.bytes.saturating_add(size);
        if cycles >= self.settings.cycles {
            self.stop(Reason::Cycles);
            return Err(limit(cycles, self.settings.cycles.saturating_sub(1)));
        }
        if bytes >= self.settings.bytes {
            self.stop(Reason::Bytes);
            return Err(limit(bytes, self.settings.bytes.saturating_sub(1)));
        }
        self.pending.extend(batch.into_iter().map(Bytes::from));
        self.bytes = bytes;
        self.accepted = last;
        Ok(())
    }

    /// Deliver one event. Poll again for its receipt before the next graph
    /// cycle. Even a loss with a full backlog has a reserved break event.
    pub fn poll(&mut self) -> Option<Event> {
        if let Some(m) = self.control.take() {
            return Some(Event::Send(m));
        }
        if !self.pending.is_empty() && self.state == State::Connecting {
            self.state = State::Connected;
            return Some(Event::State(self.state));
        }
        if let Some(body) = self.pending.pop_front() {
            self.bytes -= RECORD + body.len();
            let event = if let Some(previous) = &self.current {
                match (self.apply)(previous, &body) {
                    Ok(next) if next.len() < self.settings.bytes => {
                        self.current = Some(next);
                        Event::Change(body)
                    }
                    result => {
                        self.pending.clear();
                        self.bytes = 0;
                        self.closing = Some(if result.is_err() {
                            Reason::Invalid
                        } else {
                            Reason::Bytes
                        });
                        return self.finish();
                    }
                }
            } else {
                self.current = Some(body.clone());
                Event::Sample(body)
            };
            if self.closing.is_none() {
                // #3532.3. A later accepted cycle may still fail to apply.
                let delivered = self.accepted - self.pending.len() as u64;
                self.control = Some(Message::new(ACK, self.join, &delivered.to_be_bytes()));
            }
            return Some(event);
        }
        self.finish()
    }

    fn finish(&mut self) -> Option<Event> {
        self.state = State::Broken(self.closing.take()?);
        self.current = None;
        Some(Event::State(self.state))
    }
}
