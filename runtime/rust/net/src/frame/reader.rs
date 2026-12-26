//! Incremental stream input and bounded message assembly for `frame`.

use crate::{Error, Time};

use super::{HEADER_LEN, Header, MessageHead, Settings};

/// One complete message borrowed from the reader's assembly buffer.
#[derive(Debug, PartialEq, Eq)]
pub struct Message<'a> {
    /// The message's validated frame fields.
    pub head: MessageHead,
    /// The assembled payload.
    pub bytes: &'a [u8],
}

struct Assembly {
    head: MessageHead,
    start: usize,
    total: usize,
    received: usize,
}

struct Body {
    slot: usize,
    end: usize,
}

/// A reader of one stream direction, with fixed storage for partial messages.
pub struct Reader {
    settings: Settings,
    arena: Box<[u8]>,
    assemblies: Vec<Assembly>,
    reserved: usize,
    next_sequence: Option<u64>,
    header: [u8; HEADER_LEN],
    header_used: usize,
    body: Option<Body>,
    ready: Option<usize>,
    eof: Option<Result<(), Error>>,
}

impl Reader {
    /// Sets up an empty stream and reserves its assembly storage.
    ///
    /// # Errors
    /// [`Error::Malformed`] if the frame limit cannot hold a header.
    pub fn new(settings: Settings) -> Result<Self, Error> {
        settings.check()?;
        Ok(Self {
            settings,
            arena: vec![0; settings.max_pending_bytes as usize].into_boxed_slice(),
            assemblies: Vec::with_capacity(settings.max_pending_messages),
            reserved: 0,
            next_sequence: Some(0),
            header: [0; HEADER_LEN],
            header_used: 0,
            body: None,
            ready: None,
            eof: None,
        })
    }

    /// Consumes up to one completed message from `input`. Poll for it, then
    /// pass back any unconsumed bytes. Returns zero for empty input or while
    /// a completed message awaits a poll.
    ///
    /// # Errors
    /// A malformed frame, size or slot limit, invalid sequence or range
    /// ends the stream. After EOF, further input is refused.
    pub fn read(&mut self, now: Time, input: &[u8]) -> Result<usize, Error> {
        self.read_with_progress(now, input, |_, _| {})
    }

    /// Consumes input like [`Self::read`] and reports each positive payload
    /// copy with its validated message head and byte count. A partial body
    /// reports progress before the fragment or message completes, so the
    /// caller can return channel byte credit as the assembly fills. Header
    /// bytes and empty payloads do not report progress.
    ///
    /// # Errors
    /// The same errors as [`Self::read`]. A later header in the same input can
    /// fail after earlier progress was reported. Discard any pending credit
    /// from that call when it returns an error ending the stream.
    pub fn read_with_progress(
        &mut self,
        _now: Time,
        input: &[u8],
        progress: impl FnMut(MessageHead, usize),
    ) -> Result<usize, Error> {
        if let Some(eof) = &self.eof {
            return Err(eof
                .clone()
                .err()
                .unwrap_or(Error::Unexpected("input after EOF")));
        }
        match self.consume(input, progress) {
            Ok(used) => Ok(used),
            Err(error) => self.end(Err(error)).map(|()| 0),
        }
    }

    /// Takes the completed message, releasing its slot for reuse when the
    /// borrow ends. Its bytes can be used until the next mutable reader call.
    pub fn poll(&mut self) -> Option<Message<'_>> {
        let slot = self.ready.take()?;
        let msg = self.assemblies.remove(slot);
        self.reserved -= msg.total;
        Some(Message {
            head: msg.head,
            bytes: &self.arena[msg.start..msg.start + msg.total],
        })
    }

    /// Reports EOF after all available input has been consumed. Any completed
    /// message can still be polled after a clean EOF.
    ///
    /// # Errors
    /// [`Error::Short`] if there is a partial frame or unfinished message,
    /// or the error that already ended this reader.
    pub fn finish(&mut self, _now: Time) -> Result<(), Error> {
        if let Some(eof) = &self.eof {
            return eof.clone();
        }
        if self.header_used != 0 || self.assemblies.len() != usize::from(self.ready.is_some()) {
            return self.end(Err(Error::Short));
        }
        self.end(Ok(()))
    }

    fn end(&mut self, result: Result<(), Error>) -> Result<(), Error> {
        if result.is_err() {
            self.assemblies.clear();
            self.reserved = 0;
            self.ready = None;
            self.body = None;
        }
        self.eof = Some(result.clone());
        result
    }

    fn consume(
        &mut self,
        mut input: &[u8],
        mut progress: impl FnMut(MessageHead, usize),
    ) -> Result<usize, Error> {
        let len = input.len();
        while self.ready.is_none() && !input.is_empty() {
            if self.body.is_none() {
                let take = (HEADER_LEN - self.header_used).min(input.len());
                let end = self.header_used + take;
                self.header[self.header_used..end].copy_from_slice(&input[..take]);
                self.header_used = end;
                input = &input[take..];
                if end < HEADER_LEN {
                    break;
                }
                self.body = Some(self.admit(Header::decode(&self.header)?)?);
            }

            // Taking the body out lets us update the slot and put the cursor
            // back only if this fragment still has bytes to receive.
            if let Some(body) = self.body.take() {
                let msg = &mut self.assemblies[body.slot];
                let take = (body.end - msg.received).min(input.len());
                let start = msg.start + msg.received;
                self.arena[start..start + take].copy_from_slice(&input[..take]);
                input = &input[take..];
                msg.received += take;
                if msg.received < body.end {
                    self.body = Some(body);
                } else {
                    self.header_used = 0;
                    if msg.received == msg.total {
                        self.ready = Some(body.slot);
                    }
                }
                if take != 0 {
                    progress(msg.head, take);
                }
            }
        }
        Ok(len - input.len())
    }

    fn admit(&mut self, head: Header) -> Result<Body, Error> {
        let end = head.check(self.settings)? as usize;
        let slot = if head.offset == 0 {
            self.reserve(head)?
        } else {
            self.assemblies
                .iter()
                .position(|msg| {
                    msg.head == head.message
                        && msg.total == head.total as usize
                        && msg.received == head.offset as usize
                })
                .ok_or(Error::Malformed("fragment continuation"))?
        };
        Ok(Body { slot, end })
    }

    fn reserve(&mut self, head: Header) -> Result<usize, Error> {
        if Some(head.message.sequence) != self.next_sequence {
            return Err(Error::Malformed("message sequence"));
        }
        let slot = self.assemblies.len();
        if slot == self.settings.max_pending_messages {
            return Err(Error::TooLong {
                asked: slot as u64 + 1,
                limit: slot as u64,
            });
        }
        let total = head.total as usize;
        if total > self.arena.len() - self.reserved {
            return Err(Error::TooLong {
                asked: self.reserved as u64 + head.total as u64,
                limit: self.settings.max_pending_bytes.into(),
            });
        }

        let tail = self
            .assemblies
            .last()
            .map_or(0, |msg| msg.start + msg.total);
        let start = if total > self.arena.len() - tail {
            self.compact();
            self.reserved
        } else {
            tail
        };
        self.assemblies.push(Assembly {
            head: head.message,
            start,
            total,
            received: 0,
        });
        self.reserved += total;
        self.next_sequence = head.message.sequence.checked_add(1);
        Ok(slot)
    }

    fn compact(&mut self) {
        // Slots stay in arena order. Move only received bytes towards the
        // front, leaving room for the rest of each message's reservation.
        let mut tail = 0;
        for msg in &mut self.assemblies {
            self.arena
                .copy_within(msg.start..msg.start + msg.received, tail);
            msg.start = tail;
            tail += msg.total;
        }
    }
}
