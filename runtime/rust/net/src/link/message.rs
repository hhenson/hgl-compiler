//! Fixed-size link records. The authenticated connection supplies the attempt
//! for every control after the initial dial (hgl-compiler#3528).

use crate::wire::{Reader, Writer};
use crate::{Error, ProcessId, SessionId};

/// One dial, numbered by its initiator within this pair of process starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attempt {
    /// The dialler.
    pub from: ProcessId,
    /// The intended peer.
    pub to: ProcessId,
    /// Monotonically increasing, starting at one.
    pub number: u64,
    /// The latest session known to have ended, including all earlier choices.
    /// Use `None` before the first session. Session numbers start at one.
    pub replaces: Option<SessionId>,
}

impl Attempt {
    /// The first record on a connection. Zero means no previous session.
    #[must_use]
    pub fn encode(self) -> Vec<u8> {
        let mut w = Writer::new();
        w.u128(self.from.0);
        w.u128(self.to.0);
        w.u64(self.number);
        w.u64(self.replaces.map_or(0, |s| s.0));
        w.finish()
    }

    /// Reads exactly one dial record.
    ///
    /// # Errors
    /// Rejects a short, overlong or invalid record.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let mut r = Reader::new(bytes);
        let from = ProcessId(r.u128()?);
        let to = ProcessId(r.u128()?);
        let number = r.u64()?;
        let prior = r.u64()?;
        r.end()?;
        if number == 0 || from == to {
            return Err(Error::Malformed("dial"));
        }
        Ok(Self {
            from,
            to,
            number,
            replaces: (prior != 0).then_some(SessionId(prior)),
        })
    }
}

/// Control on a particular connection, always naming the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    /// The lower identity selects this connection.
    Choose(SessionId),
    /// The higher identity accepts the choice.
    Accept(SessionId),
    /// The lower identity received the confirmation.
    Confirm(SessionId),
    /// The higher identity acknowledges the confirmation before sending data.
    Confirmed(SessionId),
    /// Idle traffic in either direction.
    Heartbeat(SessionId),
}

impl Message {
    /// One tag and the eight-byte session number.
    #[must_use]
    pub fn encode(self) -> Vec<u8> {
        let (tag, s) = match self {
            Self::Choose(s) => (1, s),
            Self::Accept(s) => (2, s),
            Self::Confirm(s) => (3, s),
            Self::Confirmed(s) => (4, s),
            Self::Heartbeat(s) => (5, s),
        };
        let mut w = Writer::new();
        w.u8(tag);
        w.u64(s.0);
        w.finish()
    }

    /// Reads exactly one control.
    ///
    /// # Errors
    /// Rejects a short or overlong record, zero session or unknown tag.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let mut r = Reader::new(bytes);
        let tag = r.u8()?;
        let s = SessionId(r.u64()?);
        r.end()?;
        if s.0 == 0 {
            return Err(Error::Malformed("session"));
        }
        match tag {
            1 => Ok(Self::Choose(s)),
            2 => Ok(Self::Accept(s)),
            3 => Ok(Self::Confirm(s)),
            4 => Ok(Self::Confirmed(s)),
            5 => Ok(Self::Heartbeat(s)),
            _ => Err(Error::Malformed("link control")),
        }
    }
}
