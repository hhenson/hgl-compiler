//! The protocol between two processes that share HGL services
//! (`hgl_std#127`; the design is `docs/design/service-network.md` there).
//!
//! This crate only decides. It opens no socket, reads no clock and starts no
//! thread. Its owner, the engine's loop, tells a part what happened and when,
//! then does what the part asks for. So a test can run any order of messages,
//! losses and restarts on a time of its own.
//!
//! # Layers
//!
//! Each layer has one job. It can be understood, used and tested without those
//! above it, and it does not name them. `hgl_source_checks` holds the table.
//!
//! | Layer | Its one job | Knows |
//! | --- | --- | --- |
//! | [`wire`] | A number, bytes or text in a message | nothing |
//! | [`frame`] | Where a message begins and ends in a stream of bytes | `wire` |
//! | [`link`] | Exactly one live connection between two processes | `wire` |
//! | [`mux`] | Many channels on one connection, with fair turns and a short queue | `wire` |
//! | [`codec`] | A value or a delta of a described type as bytes | `wire` |
//! | [`feed`] | Every change of a subscription, in order | `codec` |
//! | [`image`] | The current state, with what is pending collapsed | `codec` |
//! | [`locator`] | Who serves a name | `wire` |
//! | [`session`] | Channels between two processes | `frame`, `link`, `mux` |
//!
//! `feed` and `image` hand bytes to a channel and do not know what carries it.
//! `mux` carries bytes and does not know what they mean. One part above all of
//! them joins them for a process. It comes last and holds no rule of its own.
//!
//! # Parts
//!
//! Every part has the same shape:
//!
//! - a method for each thing that can happen, which takes [`Time`] as `now`,
//! - `poll`, which gives the next thing to do, until it gives `None`,
//! - `deadline`, the time at which `tick(now)` is due if nothing else happens.
//!
//! Rules for all of them:
//!
//! - What the other side sends is never trusted. It gives an [`Error`], never a
//!   panic, and it never makes a part reserve more than its settings allow.
//! - The same calls give the same answers. No random number is made here: a
//!   part that needs one is given it.
//! - Every limit is a field of the part's settings, with a default.

pub mod codec;
pub mod feed;
pub mod frame;
pub mod image;
pub mod link;
pub mod locator;
pub mod mux;
pub mod session;
pub mod wire;

use std::time::Duration;

/// A time on the owner's monotonic clock, from any fixed start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Time(pub Duration);

impl Time {
    /// The time `wait` after this one. It stays at the last time there is.
    #[must_use]
    pub fn after(self, wait: Duration) -> Self {
        Self(self.0.saturating_add(wait))
    }

    /// How long ago `earlier` was. Zero when it was not earlier.
    #[must_use]
    pub fn since(self, earlier: Self) -> Duration {
        self.0.saturating_sub(earlier.0)
    }
}

/// One start of a process. A restarted process has another one. Of two
/// processes that dial each other, the one with the lower identity decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProcessId(pub u128);

/// One agreed connection between two processes. It is never used again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SessionId(pub u64);

/// One service or caller on a session. It is never used again on that session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChannelId(pub u64);

/// The number under which the locator gave a name to its owner. A later owner
/// of the name has a higher one, so a receiver can refuse the earlier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Grant(pub u64);

/// What is wrong with something that the other side sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The bytes end before the value does.
    Short,
    /// A length or a count is above its limit.
    TooLong {
        /// What the bytes ask for.
        asked: u64,
        /// What is allowed.
        limit: u64,
    },
    /// The bytes cannot be read as what they should be. The text names it.
    Malformed(&'static str),
    /// The message is well formed and does not belong here now.
    Unexpected(&'static str),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Short => f.write_str("the bytes end before the value does"),
            Self::TooLong { asked, limit } => write!(f, "{asked} is above the limit of {limit}"),
            Self::Malformed(what) => write!(f, "malformed {what}"),
            Self::Unexpected(what) => write!(f, "unexpected {what}"),
        }
    }
}

impl std::error::Error for Error {}
