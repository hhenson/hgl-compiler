//! Request/reply (#3532.6). Use one endpoint per authenticated binding.
//! The sender takes each question once, in number order. Replies may come
//! back in any order. Closing retires all unanswered numbers. A caller
//! cannot tell from a loss whether the service acted.

use super::message::{self, ANSWER, ASK, CANCEL, FAILURE};
use super::{Binding, Bytes, Message, Settings, limit};
use crate::{Error, Time};
use std::collections::{BTreeSet, VecDeque};

/// Deliver once to the service.
#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    /// New work for the service.
    Ask {
        /// Unique within this direction of the binding.
        number: u64,
        /// Checked length, opaque application content.
        body: Bytes,
    },
    /// A caller no longer wants the answer.
    Cancel(u64),
}

/// The caller lost contact. The service may have done the work (#3532.6).
/// The caller owns its original evaluation deadline throughout. No retry
/// or timer is started here, even if that deadline is still in the future.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutcomeUnknown {
    /// The unanswered request on this binding.
    pub number: u64,
}

impl std::fmt::Display for OutcomeUnknown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "request {} lost, whether the service did the work is unknown",
            self.number
        )
    }
}

impl std::error::Error for OutcomeUnknown {}

/// A terminal result for the caller.
#[derive(Debug, PartialEq, Eq)]
pub enum Completion {
    /// Number and answer.
    Answer(u64, Bytes),
    /// Number and application error.
    Error(u64, Bytes),
    /// No answer was received before the binding ended.
    Lost(OutcomeUnknown),
    /// The caller cancelled this number.
    Cancelled(u64),
    /// The caller's evaluation-time deadline passed.
    Timeout(u64),
}

/// Both directions of a request service. Create a new instance on rebind.
pub struct Calls {
    settings: Settings,
    binding: Binding,
    issued: u64,
    seen: u64,
    pending: BTreeSet<u64>,
    serving: BTreeSet<u64>,
    ready: VecDeque<Completion>,
    closed: bool,
}

impl Calls {
    /// No numbers have been used on this new channel.
    #[must_use]
    pub fn new(settings: Settings, binding: Binding) -> Self {
        Self {
            settings,
            binding,
            issued: 0,
            seen: 0,
            pending: BTreeSet::new(),
            serving: BTreeSet::new(),
            ready: VecDeque::new(),
            closed: false,
        }
    }

    fn check(&self, len: usize) -> Result<(), Error> {
        let max = self.settings.call_bytes.min(u32::MAX as usize);
        if self.closed {
            Err(Error::Unexpected("closed calls"))
        } else if len > max {
            Err(limit(len, max))
        } else {
            Ok(())
        }
    }

    fn send(kind: u8, number: u64, body: Bytes) -> Message {
        let mut message = Message::new(kind, number, &(body.len() as u32).to_be_bytes());
        message.payload(body);
        message
    }

    /// Reserve a result slot and take the only outgoing copy of the request.
    pub fn ask(&mut self, _now: Time, body: Bytes) -> Result<(u64, Message), Error> {
        self.check(body.len())?;
        let used = self.pending.len() + self.ready.len();
        if used >= self.settings.calls {
            return Err(limit(used + 1, self.settings.calls));
        }
        self.issued = self
            .issued
            .checked_add(1)
            .ok_or(Error::Unexpected("request numbers exhausted"))?;
        self.pending.insert(self.issued);
        Ok((self.issued, Self::send(ASK, self.issued, body)))
    }

    /// CSVC-17, 25–27, 35. In one evaluation cycle submit cancellations
    /// first, then incoming replies, then timeouts. Forward the returned
    /// message if the channel remains open.
    pub fn cancel(&mut self, _now: Time, number: u64) -> Option<Message> {
        self.retire(number, Completion::Cancelled(number))
    }

    /// An evaluation-time expiry cannot overtake an accepted reply.
    pub fn timeout(&mut self, _now: Time, number: u64) -> Option<Message> {
        self.retire(number, Completion::Timeout(number))
    }

    fn retire(&mut self, number: u64, result: Completion) -> Option<Message> {
        if !self.pending.remove(&number) {
            return None;
        }
        self.ready.push_back(result);
        Some(Self::send(CANCEL, number, Bytes::default()))
    }

    /// Complete an admitted question once, with an answer or an error.
    pub fn answer(
        &mut self,
        _now: Time,
        number: u64,
        result: Result<Bytes, Bytes>,
    ) -> Result<Message, Error> {
        let (tag, bytes) = match result {
            Ok(b) => (ANSWER, b),
            Err(b) => (FAILURE, b),
        };
        self.check(bytes.len())?;
        if !self.serving.remove(&number) {
            return Err(Error::Unexpected("unknown request"));
        }
        Ok(Self::send(tag, number, bytes))
    }

    /// Return new work once. Stage replies for poll. Close the binding at
    /// both ends on a protocol error or failed admission.
    pub fn receive(
        &mut self,
        _now: Time,
        binding: Binding,
        mut input: &[u8],
    ) -> Result<Option<Request>, Error> {
        if self.binding != binding {
            return Err(Error::Unexpected("call binding"));
        }
        let (tag, number) = message::header(&mut input)?;
        let len = u32::from_be_bytes(message::take(&mut input)?) as usize;
        self.check(len)?;
        let (body, rest) = input.split_at_checked(len).ok_or(Error::Short)?;
        message::end(rest)?;
        match tag {
            ASK => {
                if number <= self.seen {
                    return Ok(None);
                }
                if number != self.seen + 1 {
                    return Err(Error::Unexpected("request gap"));
                }
                if self.serving.len() >= self.settings.calls {
                    return Err(limit(self.serving.len() + 1, self.settings.calls));
                }
                self.seen = number;
                self.serving.insert(number);
                Ok(Some(Request::Ask {
                    number,
                    body: body.into(),
                }))
            }
            CANCEL if number <= self.seen && body.is_empty() => Ok(self
                .serving
                .remove(&number)
                .then_some(Request::Cancel(number))),
            ANSWER | FAILURE if number <= self.issued => {
                if self.pending.remove(&number) {
                    self.ready.push_back(if tag == ANSWER {
                        Completion::Answer(number, body.into())
                    } else {
                        Completion::Error(number, body.into())
                    });
                }
                Ok(None)
            }
            _ => Err(Error::Unexpected("call message")),
        }
    }

    /// End each unresolved call once. Accepted replies still win (CSVC-17).
    pub fn lost(&mut self, _now: Time, binding: Binding) {
        if self.binding == binding {
            self.closed = true;
            self.serving.clear();
            self.ready.extend(
                std::mem::take(&mut self.pending)
                    .into_iter()
                    .map(|number| Completion::Lost(OutcomeUnknown { number })),
            );
        }
    }

    /// Take one final result, releasing its reserved slot.
    pub fn poll(&mut self) -> Option<Completion> {
        self.ready.pop_front()
    }
}
