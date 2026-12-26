//! Stream framing (hgl-compiler#3529, hgl_std#134). A writer takes one
//! fragment at a time so its caller can give other messages a turn between
//! fragments. A reader reports checked payload copies as they happen and
//! hands out whole messages in completion order.
//!
//! Version 1 has a fixed big-endian header: version and kind (one byte each),
//! session, channel and sequence (eight each), payload length, offset and
//! whole message length (four each). The range is `[offset, offset + length)`.
//! A zero-length fragment is valid only for an empty message. Data and control
//! are opaque to framing. The caller owns session admission and channel policy.
//!
//! Each stream direction starts sequence numbers at zero and assigns them in
//! first-fragment order without gaps or wrap. A continuation repeats the head
//! and whole length, and starts exactly where that message stopped. This
//! detects replay with just the next sequence and currently reserved slots.
//! A bad frame or incomplete EOF ends the reader. A wholly absent message
//! with no later start or partial body leaves no evidence in the byte stream.
//! Framing has no timer. Calls take the loop's time without reading a clock.

mod reader;

use crate::wire;
use crate::{ChannelId, Error, SessionId, Time};

pub use reader::{Message, Reader};

/// Bytes in every version 1 header, before the fragment payload.
pub const HEADER_LEN: usize = 2 + 3 * size_of::<u64>() + 3 * size_of::<u32>();

const VERSION: u8 = 1;

/// Limits for one direction of a connection. Buffers are reserved at setup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Bytes allowed in a frame, including the header (16 KiB by default).
    pub max_frame_bytes: u32,
    /// Payload bytes allowed in one message (1 MiB by default).
    pub max_message_bytes: u32,
    /// Total whole lengths reserved by the reader (4 MiB by default).
    pub max_pending_bytes: u32,
    /// Number of messages the reader may reserve (64 by default).
    pub max_pending_messages: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            max_frame_bytes: 16 * 1024,
            max_message_bytes: 1024 * 1024,
            max_pending_bytes: 4 * 1024 * 1024,
            max_pending_messages: 64,
        }
    }
}

impl Settings {
    fn check(self) -> Result<(), Error> {
        if (self.max_frame_bytes as usize) < HEADER_LEN {
            return Err(Error::Malformed("frame size setting"));
        }
        Ok(())
    }
}

/// The two payload classes carried by framing. Operation tags go in payloads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    /// An opaque control message.
    Control = 0,
    /// An opaque channel message.
    Data = 1,
}

/// The fields repeated on every fragment of a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MessageHead {
    /// Payload class.
    pub kind: Kind,
    /// Session identity supplied by the caller.
    pub session: SessionId,
    /// Channel identity supplied by the caller.
    pub channel: ChannelId,
    /// Sequence assigned when the first fragment is sent in this direction.
    pub sequence: u64,
}

#[derive(Clone, Copy)]
struct Header {
    message: MessageHead,
    len: u32,
    offset: u32,
    total: u32,
}

impl Header {
    fn decode(bytes: &[u8; HEADER_LEN]) -> Result<Self, Error> {
        let mut input = wire::Reader::new(bytes);
        if input.u8()? != VERSION {
            return Err(Error::Malformed("frame version"));
        }
        let kind = match input.u8()? {
            0 => Kind::Control,
            1 => Kind::Data,
            _ => return Err(Error::Malformed("frame kind")),
        };
        Ok(Self {
            message: MessageHead {
                kind,
                session: SessionId(input.u64()?),
                channel: ChannelId(input.u64()?),
                sequence: input.u64()?,
            },
            len: input.u32()?,
            offset: input.u32()?,
            total: input.u32()?,
        })
    }

    fn encode(self, out: &mut [u8]) {
        // Write into the frame's fixed buffer. The wire writer owns a growing Vec.
        out[0] = VERSION;
        out[1] = self.message.kind as u8;
        out[2..10].copy_from_slice(&self.message.session.0.to_be_bytes());
        out[10..18].copy_from_slice(&self.message.channel.0.to_be_bytes());
        out[18..26].copy_from_slice(&self.message.sequence.to_be_bytes());
        out[26..30].copy_from_slice(&self.len.to_be_bytes());
        out[30..34].copy_from_slice(&self.offset.to_be_bytes());
        out[34..38].copy_from_slice(&self.total.to_be_bytes());
    }

    fn check(self, settings: Settings) -> Result<u32, Error> {
        let frame_bytes = self.len as u64 + HEADER_LEN as u64;
        if frame_bytes > settings.max_frame_bytes.into() {
            return Err(Error::TooLong {
                asked: frame_bytes,
                limit: settings.max_frame_bytes.into(),
            });
        }
        if self.total > settings.max_message_bytes {
            return Err(Error::TooLong {
                asked: self.total.into(),
                limit: settings.max_message_bytes.into(),
            });
        }
        let end = self
            .offset
            .checked_add(self.len)
            .ok_or(Error::Malformed("fragment range"))?;
        if end > self.total || (self.len == 0 && self.total != 0) {
            return Err(Error::Malformed("fragment range"));
        }
        Ok(end)
    }
}

/// An ordered writer with space for one frame, including a partial write.
pub struct Writer {
    settings: Settings,
    frame: Box<[u8]>,
    start: usize,
    end: usize,
}

impl Writer {
    /// Makes a writer and reserves its one frame of storage.
    ///
    /// # Errors
    /// [`Error::Malformed`] if the frame limit cannot hold a header.
    pub fn new(settings: Settings) -> Result<Self, Error> {
        settings.check()?;
        Ok(Self {
            settings,
            frame: vec![0; settings.max_frame_bytes as usize].into_boxed_slice(),
            start: 0,
            end: 0,
        })
    }

    /// Copies one fragment into the writer. The caller assigns sequence
    /// numbers and chooses the next fragment across messages.
    ///
    /// # Errors
    /// [`Error::Unexpected`] while a frame is pending, [`Error::TooLong`] on
    /// either size limit, and [`Error::Malformed`] on an invalid range.
    pub fn start(
        &mut self,
        _now: Time,
        message: MessageHead,
        offset: u32,
        total: u32,
        bytes: &[u8],
    ) -> Result<(), Error> {
        if self.pending_bytes() != 0 {
            return Err(Error::Unexpected("frame while a write is pending"));
        }
        let len = u32::try_from(bytes.len()).map_err(|_| Error::TooLong {
            asked: (bytes.len() as u64).saturating_add(HEADER_LEN as u64),
            limit: self.settings.max_frame_bytes.into(),
        })?;
        let head = Header {
            message,
            len,
            offset,
            total,
        };
        head.check(self.settings)?;
        head.encode(&mut self.frame[..HEADER_LEN]);
        self.end = HEADER_LEN + bytes.len();
        self.frame[HEADER_LEN..self.end].copy_from_slice(bytes);
        self.start = 0;
        Ok(())
    }

    /// Bytes still to copy out before the writer can take another fragment.
    #[must_use]
    pub fn pending_bytes(&self) -> usize {
        self.end - self.start
    }

    /// Copies into the given buffer from the current cursor and returns the
    /// count. The caller keeps those bytes until the carrier accepts them.
    /// An empty buffer or idle writer copies zero bytes.
    pub fn write(&mut self, _now: Time, out: &mut [u8]) -> usize {
        let count = out.len().min(self.pending_bytes());
        let end = self.start + count;
        out[..count].copy_from_slice(&self.frame[self.start..end]);
        self.start = end;
        count
    }
}
