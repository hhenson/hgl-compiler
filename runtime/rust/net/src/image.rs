//! A dictionary for readers that need the latest state (hgl_std#127,
//! service-network.md, "Image service", hgl-compiler#3533).
//!
//! The owner supplies canonical key bytes and whole replacement values from
//! the agreed codec. Poll one binding only when it can take a message. A
//! poll fixes one key or marker. Changes after that belong to a later poll.
//! Hold the returned bytes while sending them in blocks.
//!
//! Each binding has one ordered stream. Give a new connection a new, higher
//! binding number, including across publisher restarts. Its consecutive
//! message numbers cover markers too, so End after a hole cannot commit.
//! Report loss even when there is no next message to reveal a missing tail.
//!
//! The first load walks live keys. Behind the cursor, and later in steady
//! state, remember only touched keys. A new key removed before its first
//! send cancels. Replacing an existing key sends one whole value. End is
//! chosen when both the walk and these corrections are exhausted in the
//! same poll. This is the instant whose state the reader will have.
//!
//! A reader can itself publish. It holds the last complete book while the
//! raw image starts over. A relay reload over an intact stream needs only
//! Begin, differences from the reader's known base, and End. A new binding
//! always needs a full image. Only a fresh Begin clears stale. While a
//! replacement is incomplete the relay offers its previous book as stale.
//! Without a complete book it sends status only. A gap, invalid record,
//! reset limit or expired load retires just that binding. The owner then
//! makes a new connection. Neither resets nor repeats extend a deadline.
//!
//! Bounds per binding are one sent book and pending keys from its union
//! with the current book. During a difference load the sender also retains
//! the last complete base for a restart. The receiver holds at most two
//! books. Each has at most `keys` entries of at most `entry_bytes` bytes
//! apiece. A single record adds at most 25 bytes of overhead.

mod message;
mod publisher;
mod reader;

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use crate::Error;
pub use publisher::Publisher;
pub use reader::{Event, Reader};

/// An ordered dictionary of immutable bytes. Cloning a book shares payloads.
pub type Book = BTreeMap<Rc<[u8]>, Rc<[u8]>>;

/// Limits for one image. Choose matching sizes at the two ends.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// Maximum simultaneous downstream bindings.
    pub readers: usize,
    /// Maximum entries in a book.
    pub keys: usize,
    /// Maximum combined key and value length in bytes.
    pub entry_bytes: u32,
    /// Break on this many interrupted loads without an End.
    pub resets: u32,
    /// Maximum time between checked pieces during a load.
    pub idle: Duration,
    /// Maximum time from the first Begin, across resets.
    pub load: Duration,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            readers: 32,
            keys: 4096,
            entry_bytes: 4096,
            resets: 3,
            idle: Duration::from_secs(5),
            load: Duration::from_secs(21),
        }
    }
}

impl Settings {
    fn check_size(self, bytes: usize) -> Result<(), Error> {
        if bytes > self.entry_bytes as usize {
            return Err(Error::TooLong {
                asked: bytes as u64,
                limit: self.entry_bytes.into(),
            });
        }
        Ok(())
    }

    fn check_key(self, book: &Book, key: &[u8]) -> Result<(), Error> {
        if book.len() >= self.keys && !book.contains_key(key) {
            return Err(Error::TooLong {
                asked: book.len() as u64 + 1,
                limit: self.keys as u64,
            });
        }
        Ok(())
    }
}
