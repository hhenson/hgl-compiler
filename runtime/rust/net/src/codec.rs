//! A described value or delta in bounded blocks (hgl-compiler#3531,
//! hgl_std#127 and #134). No clock or transport state is needed.
//!
//! At open, exchange [fingerprints](Schema::fingerprint). Only a mismatch
//! calls for the [descriptors](Schema::descriptor). Compare structure in
//! declaration order, including every codec's byte format. There are no
//! release numbers or nominal struct names. Even an extra optional field
//! is a difference. A match never waives validation of a message.

mod schema;

pub use schema::{Difference, Schema, Type};

use crate::Error;
use std::any::Any;

/// Local budgets. Only the type and codec format participate in compatibility.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    /// Largest canonical descriptor, in bytes.
    pub descriptor_bytes: u32,
    /// Maximum number of nested types including the root.
    pub depth: usize,
    /// Maximum bytes per string or binary value.
    pub value_bytes: u32,
    /// Maximum encoded bytes in one key or set member.
    pub key_bytes: usize,
    /// Maximum elements per collection.
    pub entries: u32,
    /// Maximum total bytes per message, including custom codecs.
    pub message_bytes: usize,
    /// Scratch bytes for one active custom codec.
    pub scratch_bytes: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            descriptor_bytes: 64 << 10,
            depth: 32,
            value_bytes: 16 << 20,
            key_bytes: 4096,
            entries: 1_000_000,
            message_bytes: 64 << 20,
            scratch_bytes: 64,
        }
    }
}

fn limit(asked: usize, maximum: usize) -> Result<(), Error> {
    if asked > maximum {
        Err(Error::TooLong {
            asked: asked as u64,
            limit: maximum as u64,
        })
    } else {
        Ok(())
    }
}

/// A complete item or the beginning of a nested one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// A whole value.
    Value,
    /// Changes against an earlier value.
    Delta,
}

/// Progress within the supplied slice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    /// Bytes consumed or written.
    pub used: usize,
    /// True at the end of this item.
    pub done: bool,
}

/// Extension point for a self-delimiting representation. State starts
/// zeroed for each item. A call must finish or consume the whole nonempty
/// slice. The local value is the application's own type, downcast by the
/// codec. Report a decoded value to the target only after validating it.
pub trait Codec {
    /// Stable wire name, distinct from the reserved default "hgl".
    fn name(&self) -> &str;
    /// Changes only when the bytes change.
    fn format(&self) -> u32;
    /// Write some of a value.
    fn write(&self, value: &dyn Any, state: &mut [u8], out: &mut [u8]) -> Result<Progress, Error>;
    /// Write some of a change. By default a change replaces the value.
    fn delta(&self, value: &dyn Any, state: &mut [u8], out: &mut [u8]) -> Result<Progress, Error> {
        self.write(value, state, out)
    }
    /// Read part of one value or change.
    fn read(
        &self,
        mode: Mode,
        state: &mut [u8],
        input: &[u8],
        target: &mut dyn Target,
    ) -> Result<Progress, Error>;
}

/// Staging area owned by the caller. Publish only after the complete
/// message passes validation. On any error discard the staged changes.
pub trait Target {
    /// Receive one borrowed item before its storage is reused.
    fn event(&mut self, event: Event<'_>) -> Result<(), Error>;
}

/// One step in a depth-first traversal of the described data.
pub enum Event<'a> {
    /// A value supplied by a registered codec.
    Custom(&'a dyn Any),
}
