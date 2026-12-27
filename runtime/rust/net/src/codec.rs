//! A described value or delta in bounded blocks (hgl-compiler#3531,
//! hgl_std#127 and #134). No clock or transport state is needed.
//!
//! At open, exchange [fingerprints](Schema::fingerprint). Only a mismatch
//! calls for the [descriptors](Schema::descriptor). Compare structure in
//! declaration order, including every codec's byte format. Describe HGL
//! structs with [Type::QualifiedStruct]. Module and type names travel at
//! open only (hgl_std#127, 190475). Release numbers never travel. Even an
//! extra optional field is a difference (190556). A match never waives
//! validation of a message.
//!
//! # Wire formats
//!
//! The caller supplies [Mode] and the exact message boundary. Integers,
//! binary64 bits, u32 enum indices and u32 byte lengths are big-endian.
//! A bool occupies one byte (0 or 1). Text is UTF-8. A scalar delta is
//! a replacement. A custom codec owns the whole representation of its
//! type and must provide a unique encoding for each key.
//!
//! Composites are sequences of entries ending in byte 0. Each entry
//! starts with its [Change] byte. A full value uses 1 throughout. Slots
//! in structs and fixed lists are consecutive in declaration order.
//! Optionals have zero or one slot. A delta gives each affected slot's
//! u32 index in increasing order. Sets and dictionaries always send the
//! whole key, in strictly increasing lexicographic order of encoded bytes.
//! Sets use only add and remove. Removals and set members have no payload.
//! Keys and members cannot be nullable (TYPE-14) or contain f64 (TYPE-1).
//! Dictionaries, structs, lists and optionals use default format 2 for
//! the new marker 4. Other default codecs still use format 1.
//! [Change::Add] carries a whole value. [Change::AddDelta] inserts a child
//! with its initial delta, so a new quote can have a bid before it has an
//! ask (TYPE-16c, END-3, END-5). [Change::Change] updates an existing child.
//! The caller checks membership against its base before applying changes.
//!
//! # Pausing and storage
//!
//! The smallest write is one byte. A typical block is 16 KiB. A live
//! source pins a key and its value when [Source::next] supplies the entry
//! marker. It records edits from then on, even before [Source::completed].
//! Each frozen batch moves separately into [Writer::take_delta].
//! [Schema::encoded_len] measures a frozen value or batch before writing.
//! A live walk can change size and remains subject to [Settings::message_bytes].
//!
//! Each cursor reserves one stack slot per level of the local type (at
//! most [Settings::depth]), two [Settings::key_bytes] buffers per level
//! that can hold a map or set, one [Settings::scratch_bytes] area and
//! eight bytes for a partial primitive. The writer holds source handles
//! on the stack. The reader retains no input slices. Caller-owned source
//! data, staged results and application codecs have their own budgets.
//! Stage events until [Reader::finish] succeeds. Discard a failed message
//! and use [ReadError] to locate the failure, even after resetting the cursor.
//! Delivery order and replay detection belong to the caller.

// A safe extension can still index past its block. The cursor must be
// able to turn that panic into a terminal error even outside the engine.
#[cfg(panic = "abort")]
compile_error!("hgl_net needs `panic = \"unwind\"` to report codec panics as errors");

mod reader;
mod schema;
mod size;
mod writer;

pub use reader::{ReadError, Reader};
pub use schema::{Difference, Schema, Type};
pub use writer::{Entry, Source, Writer};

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

fn next_count(count: u32, max: u32) -> Result<u32, Error> {
    if count >= max {
        Err(Error::TooLong {
            asked: u64::from(count) + 1,
            limit: max.into(),
        })
    } else {
        Ok(count + 1)
    }
}

/// The interpretation of a whole message or a nested payload.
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
    /// Exact nonzero byte count for a frozen item, without encoding it.
    /// Return the same size on repeated calls. The default keeps streaming
    /// available but makes [Schema::encoded_len] reject the missing size.
    fn encoded_len(&self, _mode: Mode, _value: &dyn Any) -> Result<Option<usize>, Error> {
        Ok(None)
    }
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

/// Kind of a collection entry. A full collection uses only Add.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
#[repr(u8)]
pub enum Change {
    /// Insert a whole value.
    Add = 1,
    /// Apply a nested delta.
    Change = 2,
    /// Remove without a payload.
    Remove = 3,
    /// Insert a child with its own initial delta (TYPE-16c, END-3, END-5).
    AddDelta = 4,
}

impl Change {
    fn mode(self) -> Mode {
        match self {
            Self::Change | Self::AddDelta => Mode::Delta,
            Self::Add | Self::Remove => Mode::Value,
        }
    }

    fn check(self, ty: Type<'_>, mode: Mode) -> Result<(), Error> {
        if (mode == Mode::Value && self != Self::Add)
            || (matches!(ty, Type::Set(_)) && self.mode() == Mode::Delta)
        {
            return Err(Error::Malformed("change"));
        }
        Ok(())
    }
}

/// A scalar from a source. Text and binary data stay borrowed across copies.
#[derive(Debug, Clone, Copy)]
pub enum Scalar<'a> {
    /// A boolean.
    Bool(bool),
    /// A signed integer.
    I64(i64),
    /// A binary64 number.
    F64(f64),
    /// UTF-8 text.
    Text(&'a str),
    /// A binary string.
    Bytes(&'a [u8]),
    /// An enum case by declaration index.
    Case(u32),
}

/// One step in a depth-first traversal. Each node, including a leaf, has
/// a Begin and End. Entries contain a key then any payload, slots only a
/// payload. Absent optionals are empty. String chunks may split UTF-8.
#[derive(Debug)]
pub enum Event<'a> {
    /// Enter a typed node.
    Begin(Type<'a>, Mode),
    /// A number, boolean or enum case.
    Scalar(Scalar<'a>),
    /// Part of a string. The entire text is valid UTF-8 by End.
    Chunk(&'a [u8]),
    /// A value supplied by a registered codec.
    Custom(&'a dyn Any),
    /// A field, list index or optional payload (index zero).
    Slot(u32, Change),
    /// A set member or dictionary entry.
    Entry(Change),
    /// Leave this node.
    End,
}

impl<'a> Type<'a> {
    fn width(self) -> u32 {
        match self {
            Self::Struct(fields) | Self::QualifiedStruct { fields, .. } => fields.len() as u32,
            Self::Optional(_) => 1,
            Self::List(n, _) => n,
            _ => 0,
        }
    }

    fn slot(self, mode: Mode, next: u32, index: u32) -> Result<Self, Error> {
        if index < next || index >= self.width() || (mode == Mode::Value && next != index) {
            return Err(Error::Malformed("field index"));
        }
        match self {
            Self::Struct(fields) | Self::QualifiedStruct { fields, .. } => {
                Ok(fields[index as usize].1)
            }
            Self::List(_, ty) | Self::Optional(ty) => Ok(*ty),
            _ => Err(Error::Malformed("field")),
        }
    }

    fn end_slots(self, mode: Mode, next: u32) -> Result<(), Error> {
        if mode == Mode::Value && next != self.width() && !matches!(self, Type::Optional(_)) {
            return Err(Error::Malformed("missing field"));
        }
        Ok(())
    }
}

// Keep the two encodings needed for strict ordering at each open map.
// While a key itself contains a map, its bytes count for both.
struct Key {
    previous: Vec<u8>,
    current: Vec<u8>,
    collecting: bool,
}

impl Key {
    fn finish(&mut self) -> Result<(), Error> {
        if self.current <= self.previous {
            return Err(Error::Malformed("key order"));
        }
        std::mem::swap(&mut self.previous, &mut self.current);
        self.current.clear();
        self.collecting = false;
        Ok(())
    }
}

// The stack and key buffers survive reset. Clearing a Vec keeps its capacity.
struct Workspace<F> {
    stack: Vec<F>,
    keys: Vec<Key>,
    scratch: Vec<u8>,
    total: usize,
}

impl<F> Workspace<F> {
    fn new(schema: &Schema<'_>) -> Self {
        let settings = schema.settings;
        let keys = schema
            .keyed
            .iter()
            .map(|&keyed| {
                let n = if keyed { settings.key_bytes } else { 0 };
                Key {
                    previous: Vec::with_capacity(n),
                    current: Vec::with_capacity(n),
                    collecting: false,
                }
            })
            .collect();
        Self {
            stack: Vec::with_capacity(schema.keyed.len()),
            keys,
            scratch: vec![0; settings.scratch_bytes],
            total: 0,
        }
    }

    fn reset(&mut self) {
        self.stack.clear();
        self.total = 0;
        for key in &mut self.keys {
            key.previous.clear();
            key.current.clear();
            key.collecting = false;
        }
    }

    fn record(&mut self, bytes: &[u8], settings: Settings) -> Result<(), Error> {
        for key in &mut self.keys[..self.stack.len()] {
            if key.collecting {
                limit(
                    key.current.len().saturating_add(bytes.len()),
                    settings.key_bytes,
                )?;
                key.current.extend_from_slice(bytes);
            }
        }
        self.total += bytes.len();
        Ok(())
    }
}

fn codec_call<T>(call: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
    // A codec indexing beyond its slice can unwind. Both cursors become
    // unusable on error until reset, including the codec's scratch bytes.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(call))
        .map_err(|_| Error::Malformed("codec panic"))?
}

fn custom_len(codec: &dyn Codec, mode: Mode, source: &impl Source) -> Result<Option<usize>, Error> {
    let value = source.custom()?;
    match codec_call(|| codec.encoded_len(mode, value))? {
        Some(0) => Err(Error::Malformed("codec size")),
        size => Ok(size),
    }
}

fn extension(n: usize, call: impl FnOnce() -> Result<Progress, Error>) -> Result<Progress, Error> {
    let step = codec_call(call)?;
    if step.used == 0 || step.used > n || (!step.done && step.used != n) {
        return Err(Error::Malformed("codec progress"));
    }
    Ok(step)
}
