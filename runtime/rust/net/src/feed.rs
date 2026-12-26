//! Normal subscriptions and numbered calls (hgl-compiler#3532, hgl_std#127,
//! service-network.md, "Normal subscription" and "Request and reply").
//!
//! One [Writer] per selection, one [Reader] per subscribing process. The
//! selection may cover several keys. Sample and publish at cycle boundaries,
//! with all selected keys in one immutable value or change. The type codec
//! owns the contents, including absence, invalidity and structural deltas.
//! [Reader::new] takes replacement changes. Use [Reader::with_delta] when
//! applying a delta needs the previous sample.
//!
//! The owner opens a fresh authenticated [Binding] for an agreed selection
//! and type. Pass the actual source binding with each complete message.
//! Drain [Writer::poll_abort] after inputs, including ticks, even at zero
//! credit. Route each [Abort] over the channel's reserved control path.
//! A leave or replacement during a partial write also requires an abort.
//! After [Reader::aborted], rejoin on a fresh channel if still interested.
//! Give [Writer::poll] the credited block on each data turn. Multiple
//! cycles share a message only when they fit in that block. Thus a lag
//! abort can discard at most one unfinished cycle, while malformed
//! messages are still rejected as a whole.
//!
//! A pending cycle is immutable (#3532, hgl_std#134 review 14313).
//! Later changes cannot outgrow an offer for it. A grant serves the
//! oldest cycle first and any spare room can take further whole cycles
//! in order. Start with one pending cycle. Grant enough room for the
//! oldest cycle every 10 ms and publish one change halfway through each
//! round trip. Each change waits at most 15 ms to write and, with 5 ms
//! one-way delivery, 20 ms to arrive. At other rates the backlog
//! thresholds below still apply.
//!
//! Give each reader graph event its own cycle, polling for its receipt
//! before the next. A missing final
//! message cannot be distinguished from silence here. Report carrier loss,
//! truncation or failed delivery to both ends, including for quiet streams
//! and calls. Never reuse a retired channel.
//!
//! Joins increase within a binding. Cycle numbers start at one (the sample)
//! on each join. Charge each record (tag, length and body) from publication
//! through cumulative receipt, even after handing it to the channel. Reaching
//! any threshold breaks that reader. Age wins ties, then count, then bytes.
//! The reader drains a complete accepted prefix before showing a break.
//! No history crosses a break. Reconnect explicitly with a fresh sample.
//!
//! Each process has one slot, including its last join number until detach.
//! Each peer retains at most one backlog. A current sample is held once
//! per selection on each side and must be smaller than the byte threshold.
//! The owner budgets bindings and messages it has taken from poll separately.
//! The writer alone has an age timer. Receive and call processing is driven
//! by input, with evaluation deadlines kept by the caller (CSVC-17).
//!
//! Each message starts with a tag and a nonzero 64-bit join or call number.
//! A batch carries the first cycle number (64 bits), count (32 bits), then
//! one sample flag, 32-bit length and body per cycle. An acknowledgement
//! carries the last received cycle number. A break carries its reason byte.
//! Calls carry a 32-bit length then the body. All numbers are big-endian.

mod calls;
mod message;
mod reader;
mod writer;

pub use calls::{Calls, Completion, OutcomeUnknown, Request};
pub use message::Message;
pub use reader::{Event, Reader, State};
pub use writer::{Abort, Writer};

use crate::{ChannelId, Error, Grant, ProcessId, SessionId};
use std::rc::Rc;
use std::time::Duration;

/// Immutable content shared across peers and local subscribers.
pub type Bytes = Rc<[u8]>;

/// Identity checked at open and supplied by the owner on ingress.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Binding {
    /// Start of the serving process.
    pub provider: ProcessId,
    /// Authority of this provider for the name.
    pub grant: Grant,
    /// Connection between these two process starts.
    pub session: SessionId,
    /// Selection or request service on that connection.
    pub channel: ChannelId,
}

/// Per-selection thresholds and per-binding admission limits (#3532).
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// Maximum number of subscribing processes.
    pub peers: usize,
    /// Maximum local subscribers to this selection.
    pub subscribers: usize,
    /// Break when this many cycles await receipt, including a sample.
    pub cycles: usize,
    /// Break when this many record bytes await receipt.
    pub bytes: usize,
    /// Break when the oldest outstanding cycle reaches this age.
    pub age: Duration,
    /// Maximum cycles in one message.
    pub batch: u32,
    /// Maximum outstanding calls in each direction.
    pub calls: usize,
    /// Maximum bytes in one question, answer or application error.
    pub call_bytes: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            peers: 32,
            subscribers: 4096,
            cycles: 4096,
            bytes: 16 << 20,
            age: Duration::from_secs(5),
            batch: 64,
            calls: 256,
            call_bytes: 16 << 10,
        }
    }
}

/// Why a reader must start afresh.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Too many outstanding cycles.
    Cycles,
    /// Too many outstanding bytes.
    Bytes,
    /// The oldest receipt is overdue.
    Age,
    /// The connection or binding was lost.
    Lost,
    /// A later cycle arrived before an earlier one.
    Gap,
    /// A message or delta failed validation.
    Invalid,
    /// The service withdrew the selection.
    Withdrawn,
    /// A sequence number cannot advance.
    Exhausted,
}

fn limit(asked: usize, limit: usize) -> Error {
    Error::TooLong {
        asked: asked as u64,
        limit: limit as u64,
    }
}
