//! The output cursor owns only source handles and the unfinished primitive.

use super::{
    Change, Mode, Progress, Scalar, Schema, Type, Workspace, custom_len, extension, limit,
    next_count,
};
use crate::Error;
use std::any::Any;

/// A slot or keyed entry. A removal and a set member carry no payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry<K, S> {
    /// Index, dictionary key or set member.
    pub key: K,
    /// Insert, modify or remove.
    pub change: Change,
    /// Pinned until the entry has been written.
    pub payload: Option<S>,
}

impl<K, S> Entry<K, S> {
    /// Check the marker and payload before either measuring or writing.
    pub(super) fn check(&self, ty: Type<'_>, mode: Mode) -> Result<(), Error> {
        self.change.check(ty, mode)?;
        let needs = !matches!(ty, Type::Set(_)) && self.change != Change::Remove;
        if self.payload.is_some() != needs {
            return Err(Error::Malformed(match ty {
                Type::Set(_) | Type::Dict(..) => "entry payload",
                _ => "slot payload",
            }));
        }
        Ok(())
    }
}

/// A cheap, stable handle to typed data. Cloning a key must retain it
/// independently of edits to the collection. Freeze delta handles before
/// transfer. For a live dictionary, pin just the selected entry at each
/// call to [Self::next]. Later edits to it belong in the next delta.
pub trait Source: Clone {
    /// Read a leaf. Repeated calls on the same handle must agree.
    fn scalar(&self) -> Result<Scalar<'_>, Error> {
        Err(Error::Malformed("scalar source"))
    }

    /// Next field or list slot at or after `from`. Optional uses slot zero.
    fn slot(&self, _from: u32) -> Result<Option<Entry<u32, Self>>, Error> {
        Err(Error::Malformed("slot source"))
    }

    /// First entry strictly after the previous key in encoded byte order.
    /// None for the previous key means the start of the collection.
    fn next(&self, _after: Option<&Self>) -> Result<Option<Entry<Self, Self>>, Error> {
        Err(Error::Malformed("key source"))
    }

    /// The complete entry has left the cursor, even on an exact block boundary.
    fn completed(&self, _key: &Self) {}

    /// Borrow the local value for a codec in the table.
    fn custom(&self) -> Result<&dyn Any, Error> {
        Err(Error::Malformed("custom source"))
    }
}

struct Node<'a, S> {
    ty: Type<'a>,
    mode: Mode,
    source: S,
    state: State<S>,
    next: u32,
    last: Option<S>,
}

enum State<S> {
    Start,
    Custom(Option<usize>),
    Body { offset: usize, length: usize },
    Next,
    Key(Mode, Option<S>),
    Report,
    End,
}

impl<'a, S> Node<'a, S> {
    fn new(ty: Type<'a>, mode: Mode, source: S) -> Self {
        Self {
            ty,
            mode,
            source,
            state: State::Start,
            next: 0,
            last: None,
        }
    }
}

/// A resumable writer. Reuse one per concurrent message.
pub struct Writer<'a, S> {
    schema: &'a Schema<'a>,
    work: Workspace<Node<'a, S>>,
    // The suffix starting at pos is still to be written.
    head: [u8; 8],
    pos: usize,
    active: bool,
}

impl<'a, S: Source> Writer<'a, S> {
    /// Allocate the stack once.
    pub fn new(schema: &'a Schema<'a>) -> Self {
        Self {
            schema,
            work: Workspace::new(schema),
            head: [0; 8],
            pos: 8,
            active: false,
        }
    }

    /// Start or restart a full value, discarding any unfinished message.
    pub fn start(&mut self, value: S) {
        self.begin(value, Mode::Value);
    }

    /// Move pending changes into this cursor. The caller can immediately
    /// collect the next batch in the vacated slot.
    pub fn take_delta(&mut self, pending: &mut Option<S>) -> Result<(), Error> {
        if self.active {
            return Err(Error::Unexpected("unfinished write"));
        }
        self.begin(
            pending.take().ok_or(Error::Unexpected("no delta"))?,
            Mode::Delta,
        );
        Ok(())
    }

    fn begin(&mut self, value: S, mode: Mode) {
        self.work.reset();
        self.work
            .stack
            .push(Node::new(self.schema.root, mode, value));
        self.pos = 8;
        self.active = true;
    }

    /// Fill a nonempty block, stopping at its end or the message boundary.
    /// On error discard this message and start again.
    pub fn write(&mut self, block: &mut [u8]) -> Result<Progress, Error> {
        if !self.active || block.is_empty() {
            return Err(Error::Unexpected("write"));
        }
        self.active = false;
        let settings = self.schema.settings;
        let mut used = 0;
        loop {
            let depth = self.work.stack.len();
            let Some(node) = self.work.stack.last_mut() else {
                return Ok(Progress { used, done: true });
            };
            // Finish an entry on the last byte, but never fetch its
            // successor before the caller has supplied space for it.
            if self.pos == 8 {
                match &mut node.state {
                    State::End => {
                        self.work.stack.pop();
                        continue;
                    }
                    State::Key(mode, payload) => {
                        self.work.keys[depth - 1].finish()?;
                        let child = match (node.ty, payload.take()) {
                            (Type::Dict(_, ty), Some(value)) => Some(Node::new(*ty, *mode, value)),
                            _ => None,
                        };
                        node.state = State::Report;
                        if let Some(child) = child {
                            self.work.stack.push(child);
                        }
                        continue;
                    }
                    State::Report => {
                        if let Some(key) = &node.last {
                            node.source.completed(key);
                        }
                        node.state = State::Next;
                        continue;
                    }
                    _ => {}
                }
            }
            if used == block.len() {
                self.active = true;
                return Ok(Progress { used, done: false });
            }
            let remaining = settings.message_bytes - self.work.total;
            if remaining == 0 {
                return Err(Error::TooLong {
                    asked: (self.work.total as u64).saturating_add(1),
                    limit: settings.message_bytes as u64,
                });
            }
            let end = block.len().min(used.saturating_add(remaining));
            let out = &mut block[used..end];
            let n = if self.pos < 8 {
                let n = copy(&self.head[self.pos..], out);
                self.pos += n;
                n
            } else {
                match &mut node.state {
                    State::Start => {
                        self.start_node()?;
                        continue;
                    }
                    State::Next => {
                        self.entry()?;
                        continue;
                    }
                    State::Custom(left) => {
                        let codec = self
                            .schema
                            .lookup(node.ty)
                            .ok_or(Error::Malformed("codec"))?;
                        let value = node.source.custom()?;
                        // Bound the slice itself so even a broken codec
                        // cannot touch the next item's reserved bytes.
                        let n = out.len().min(left.unwrap_or(usize::MAX));
                        let out = &mut out[..n];
                        let p = extension(out.len(), || match node.mode {
                            Mode::Value => codec.write(value, &mut self.work.scratch, out),
                            Mode::Delta => codec.delta(value, &mut self.work.scratch, out),
                        })?;
                        if let Some(left) = left {
                            *left -= p.used;
                            if p.done != (*left == 0) {
                                return Err(Error::Malformed("codec size"));
                            }
                        }
                        if p.done {
                            node.state = State::End;
                        }
                        p.used
                    }
                    State::Body { offset, length } => {
                        let bytes = string(node.ty, node.source.scalar()?)?;
                        if bytes.len() != *length {
                            return Err(Error::Malformed("changed string"));
                        }
                        let rest = bytes
                            .get(*offset..)
                            .ok_or(Error::Malformed("changed string"))?;
                        let n = copy(rest, out);
                        *offset += n;
                        if *offset == bytes.len() {
                            node.state = State::End;
                        }
                        n
                    }
                    _ => return Err(Error::Unexpected("write state")),
                }
            };
            self.work.record(&out[..n], settings)?;
            used += n;
        }
    }

    fn start_node(&mut self) -> Result<(), Error> {
        let i = self.work.stack.len() - 1;
        if i > 0 && matches!(self.work.stack[i - 1].state, State::Key(..)) {
            self.work.keys[i - 1].collecting = true;
        }
        let node = &mut self.work.stack[i];
        if let Some(codec) = self.schema.lookup(node.ty) {
            self.work.scratch.fill(0);
            node.state = State::Custom(custom_len(codec, node.mode, &node.source)?);
            return Ok(());
        }
        node.state = State::End;
        match node.ty {
            Type::Struct(_)
            | Type::QualifiedStruct { .. }
            | Type::List(..)
            | Type::Optional(_)
            | Type::Set(_)
            | Type::Dict(..) => {
                self.work.keys[i].previous.clear();
                node.state = State::Next;
            }
            ty => match (ty, node.source.scalar()?) {
                (Type::Bool, Scalar::Bool(b)) => {
                    self.head[7] = u8::from(b);
                    self.pos = 7;
                }
                (Type::I64, Scalar::I64(v)) => {
                    self.head = v.to_be_bytes();
                    self.pos = 0;
                }
                (Type::F64, Scalar::F64(v)) => {
                    self.head = v.to_be_bytes();
                    self.pos = 0;
                }
                (Type::Enum(cases), Scalar::Case(v)) if (v as usize) < cases.len() => {
                    self.head[4..].copy_from_slice(&v.to_be_bytes());
                    self.pos = 4;
                }
                (Type::Text | Type::Bytes, value) => {
                    let n = string(ty, value)?.len();
                    limit(n, self.schema.settings.value_bytes as usize)?;
                    self.head[4..].copy_from_slice(&(n as u32).to_be_bytes());
                    self.pos = 4;
                    if n > 0 {
                        node.state = State::Body {
                            offset: 0,
                            length: n,
                        };
                    }
                }
                _ => return Err(Error::Malformed("source type")),
            },
        }
        Ok(())
    }

    fn entry(&mut self) -> Result<(), Error> {
        let i = self.work.stack.len() - 1;
        let node = &mut self.work.stack[i];
        self.pos = 7;
        self.head[7] = 0;
        node.state = State::End;
        if let Type::Set(key) | Type::Dict(key, _) = node.ty {
            let Some(entry) = node.source.next(node.last.as_ref())? else {
                return Ok(());
            };
            entry.check(node.ty, node.mode)?;
            node.next = next_count(node.next, self.schema.settings.entries)?;
            node.last = Some(entry.key.clone());
            node.state = State::Key(entry.change.mode(), entry.payload);
            // The marker is outside the key. Emit it before collecting.
            self.head[7] = entry.change as u8;
            self.work
                .stack
                .push(Node::new(*key, Mode::Value, entry.key));
        } else {
            let Some(entry) = node.source.slot(node.next)? else {
                return node.ty.end_slots(node.mode, node.next);
            };
            entry.check(node.ty, node.mode)?;
            let ty = node.ty.slot(node.mode, node.next, entry.key)?;
            node.next = entry.key + 1;
            node.state = State::Next;
            if node.mode == Mode::Delta {
                self.pos = 3;
                self.head[4..].copy_from_slice(&entry.key.to_be_bytes());
            }
            self.head[self.pos] = entry.change as u8;
            if let Some(payload) = entry.payload {
                self.work
                    .stack
                    .push(Node::new(ty, entry.change.mode(), payload));
            }
        }
        Ok(())
    }
}

fn copy(from: &[u8], to: &mut [u8]) -> usize {
    let n = from.len().min(to.len());
    to[..n].copy_from_slice(&from[..n]);
    n
}

fn string<'a>(ty: Type<'_>, scalar: Scalar<'a>) -> Result<&'a [u8], Error> {
    match (ty, scalar) {
        (Type::Text, Scalar::Text(s)) => Ok(s.as_bytes()),
        (Type::Bytes, Scalar::Bytes(b)) => Ok(b),
        _ => Err(Error::Malformed("string source")),
    }
}
