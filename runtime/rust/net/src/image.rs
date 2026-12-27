//! A dictionary for readers that need the latest state (hgl_std#127,
//! service-network.md, "Image service", hgl-compiler#3533).
//!
//! The owner supplies canonical key bytes and whole replacement values from
//! the agreed codec. A poll fixes a marker, an initial piece or a complete
//! live delta. Hold it until sent or use [`Publisher::poll_block`] to yield
//! between blocks of a live grant.
//!
//! Each binding has one ordered stream. Give a new connection a new, higher
//! binding number, including across publisher restarts. Its consecutive
//! message numbers cover markers too, so End after a hole cannot commit.
//! Report loss even when there is no next message to reveal a missing tail.
//!
//! #3533.1 and comment 189495. A live delta names its exact base and
//! target. It contains one final edit per touched key in key order. An
//! unsent addition followed by removal disappears. [`Reader`] checks the
//! whole delta before publishing it in one step. [`Publisher::change`] is
//! one cycle. Use [`Publisher::cycle`] to keep several edits indivisible.
//!
//! [`Publisher::offer`] reserves the collecting delta with spare space
//! in both representations. Until first write, merge whole cycles while
//! the result fits. The first overflow closes the offer at the preceding
//! revision. All later changes collect relative to that cut, even if they
//! shrink. An empty collecting delta needs no offer. An offered delta that
//! empties spends its grant with a numbered record and no value tick.
//!
//! In the hgl_std#134 §7 trial, a continuously served reader trails by at
//! most two deltas while each change fits the open offer. With repeated
//! overflow, a delta can still be in transit while the publisher has
//! already offered the next delta and is collecting another (#3631).
//!
//! At 5 ms each way with immediate grants and ample credit, 10,000
//! pending keys arrive in one delta after 15 ms plus transfer time.
//! With instant writes, an edit that overflows an offer waits up to
//! 20 ms to write and 5 ms more to arrive. Allow separately for
//! serialization and scheduling. This assumes no refusal, reset or loss.
//!
//! The publisher always holds at most two deltas per reader, one offered
//! or being written and one collecting. They share `delta_bytes`.
//! Count the encoded and raw payload bounds together, including
//! reserved headroom. Each encoded delta is also bounded by
//! `load_bytes`. Excess resets only that binding after its current write.
//! Give the carrier the returned offer limits. When it grants space, poll
//! once for the record or poll blocks through the last byte. The reader
//! buffers contiguous blocks and commits only at the last one. First
//! write freezes the map. Each turn encodes only its requested bytes,
//! including headers. Repeated ranges matching retained bytes are inert.
//!
//! #3533.2. Walk at most the number of keys present at Begin. Sample live
//! values ahead and collapse changes behind the last key. Seal the remaining
//! suffix and corrections at exhaustion or the walk limit. After sending a
//! piece, seal just before a deletion would empty the unread suffix, so the
//! last piece travels with End. The deletion and other later writes
//! collapse relative to the sealed membership and follow End. No sequence
//! of edits can extend either phase indefinitely. Revisions count local
//! book edits, including a relay's reset. The Begin sequence identifies
//! each load on its binding. Each live edit raises the minimum revision
//! the reader will accept at the next End. Across Begin, keep only private
//! evidence of previously observed entries. Each changed or missing key
//! costs a revision. A forward visit proves any skipped earlier key absent,
//! including across resets. The first nonfinal Put also proves a larger
//! key existed. If no known or later key accounts for that suffix, count
//! its insertion and removal. After the last known key, a nonfinal
//! piece proves another edit even if a reset hides it. This could be
//! an equal rewrite. An unchanged reload may repeat a revision.
//! At each Put only `keys - 1` other keys could have remained present.
//! Across resets count forced removals for returning keys and forced
//! reinsertions for unchanged returns. A changed return already costs
//! a Put. These are lower bounds, independent of which key made room.
//! Evidence is bounded by one prior book, the last Put per observed key
//! within the byte cap and two sets of at most `keys - 1` positions.
//!
//! #3533.3–4, hgl_std#127/183185 and /183119. Begin empties the raw value.
//! A fresh Begin also clears stale. A relay serves its complete book stale
//! after loss. Once a new Begin arrives it waits for upstream End before
//! restarting every downstream reader with the entire book. Only the
//! optional [`LastComplete`] view holds old entries across Begin. If the
//! publisher becomes stale with edits pending, a full reload follows the
//! status marker so changes cannot collapse across it (hgl_std#134 §7).
//!
//! The first Begin is due within `begin` of connection acceptance. A
//! relay with no complete image reports Unavailable and updates waiting
//! readers when it learns upstream freshness. The interval then starts
//! only when the relay promises a load with Status.
//! Further status messages cannot extend it. After Begin, a fresh Status
//! is out of phase. On timeout the reader marks the binding stale and
//! disconnected. Retry uses a new binding number.
//!
//! #3533, hgl_std#134 §7. Both ends count image headers and the caller's
//! framing allowance. Reserve the whole walk through End before Begin.
//! If an edit would exceed the reservation, seal just before that edit.
//! Its value waits in the separate bounded set of post-cut changes.
//! Resets share the original byte cap and deadline. The default is 32 MiB
//! at 1 MiB/s plus 5 s slack. Rates are per binding. Reserve enough idle
//! time for every framed piece even if it must carry End. Intervening
//! status and reset records consume the same idle interval. If a change
//! would reach the exclusive idle deadline, seal before that change.
//!
//! A gap, invalid record, reset limit or expired load retires just that
//! binding. Neither resets nor repeats extend a deadline.
//!
//! Each book holds at most `keys` entries of at most `entry_bytes` bytes.
//! A cursor retains one membership set and at most one entry per key in
//! each delta, bounded by the union of the base and target books. During
//! the load the sealed suffix and corrections can instead hold up to
//! `keys` removals and `keys` values. An initial record takes at most
//! 42 + `entry_bytes` bytes. End includes the last piece in the same
//! record (#3533.3). Only an empty load can end without a piece.

mod message;
mod publisher;
mod reader;

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use crate::Error;
pub use publisher::{Block, Offer, Publisher};
pub use reader::{Edit, Event, LastComplete, Reader};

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
    /// Maximum wait for the first Begin of a promised image.
    pub begin: Duration,
    /// Maximum time between checked pieces during a load.
    pub idle: Duration,
    /// Combined byte allowance from the first Begin through End, including resets.
    pub load_bytes: u64,
    /// Combined encoded and raw byte budget for both live deltas per reader.
    pub delta_bytes: u32,
    /// Extra encoded and raw bytes to request when first offering a delta.
    pub offer_spare: u32,
    /// Additional bytes to budget for the carrier around each image record.
    pub framing_bytes: u32,
    /// Sustained transfer rate admitted for this binding, in bytes per second.
    pub bytes_per_second: u64,
    /// Extra time beyond the transfer allowance at the admitted rate.
    pub slack: Duration,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            readers: 32,
            keys: 4096,
            entry_bytes: 4096,
            resets: 3,
            begin: Duration::from_secs(5),
            idle: Duration::from_secs(5),
            load_bytes: 32 << 20,
            delta_bytes: 16 << 20,
            offer_spare: 256,
            framing_bytes: 0,
            bytes_per_second: 1 << 20,
            slack: Duration::from_secs(5),
        }
    }
}

impl Settings {
    /// Total time for an admitted load (hgl_std#134 §7). Round up to a
    /// nanosecond so the last fraction of a byte gets its full allowance.
    ///
    /// # Errors
    /// A zero rate cannot deliver an image.
    pub fn load_time(self) -> Result<Duration, Error> {
        let rate = self.bytes_per_second;
        if rate == 0 {
            return Err(Error::Malformed("image rate"));
        }
        let nanos = (u128::from(self.load_bytes % rate) * 1_000_000_000).div_ceil(u128::from(rate));
        Ok(Duration::from_secs(self.load_bytes / rate)
            .saturating_add(Duration::from_nanos(nanos as u64))
            .saturating_add(self.slack))
    }

    // A complete piece must arrive strictly before the idle deadline.
    fn idle_limit(self) -> u64 {
        let nanos = self.idle.as_nanos().saturating_sub(1);
        (nanos.saturating_mul(self.bytes_per_second.into()) / 1_000_000_000).min(u64::MAX.into())
            as u64
    }

    fn check_idle(self, asked: u64) -> Result<(), Error> {
        let limit = self.idle_limit();
        if asked > limit {
            return Err(Error::TooLong { asked, limit });
        }
        Ok(())
    }

    fn record_bytes(self, len: usize) -> u64 {
        len as u64 + u64::from(self.framing_bytes)
    }

    fn charge(self, spent: u64, bytes: u64) -> Result<u64, Error> {
        if bytes > self.load_bytes.saturating_sub(spent) {
            return Err(Error::TooLong {
                asked: spent.saturating_add(bytes),
                limit: self.load_bytes,
            });
        }
        Ok(spent + bytes)
    }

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
