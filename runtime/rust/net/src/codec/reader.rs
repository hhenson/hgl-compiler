//! The input cursor validates a message incrementally and sends borrowed
//! events to the caller's staging area. No input slice survives a call.

use super::{
    Change, Event, Key, Mode, Progress, Scalar, Schema, Target, Type, Workspace, extension, limit,
    next_count,
};
use crate::Error;
use crate::wire;

// A nested member also consumes space in every enclosing key. The longest
// prefix leaves the least room. Check before a target or codec sees the body.
fn key_room(keys: &[Key], maximum: usize, need: usize) -> Result<usize, Error> {
    let used = keys
        .iter()
        .filter(|key| key.collecting)
        .map(|key| key.current.len())
        .max();
    let Some(used) = used else {
        return Ok(usize::MAX);
    };
    limit(used.saturating_add(need), maximum)?;
    Ok(maximum - used)
}

struct Node<'a> {
    ty: Type<'a>,
    mode: Mode,
    next: u32,
    state: State,
}

#[derive(Clone, Copy)]
enum State {
    Start,
    Custom,
    Header(usize),
    Body(usize),
    Marker,
    Index(Change),
    Key(Change),
    End,
}

impl<'a> Node<'a> {
    fn new(ty: Type<'a>, mode: Mode) -> Self {
        Self {
            ty,
            mode,
            next: 0,
            state: State::Start,
        }
    }
}

/// Reads one complete message, in any number of slices. A failure is
/// terminal for this message. Reset both the reader and the staging area
/// before starting another.
pub struct Reader<'a> {
    schema: &'a Schema<'a>,
    work: Workspace<Node<'a>>,
    head: [u8; 8],
    have: usize,
    valid: bool,
}

impl<'a> Reader<'a> {
    /// Prepare the cursor for the given message kind.
    pub fn new(schema: &'a Schema<'a>, mode: Mode) -> Self {
        let mut reader = Self {
            schema,
            work: Workspace::new(schema),
            head: [0; 8],
            have: 0,
            valid: false,
        };
        reader.reset(mode);
        reader
    }

    /// Begin a new message without reallocating the stack.
    pub fn reset(&mut self, mode: Mode) {
        self.work.reset();
        self.work.stack.push(Node::new(self.schema.root, mode));
        self.have = 0;
        self.valid = true;
    }

    /// Require an exact message boundary before publishing the result.
    pub fn finish(&mut self) -> Result<(), Error> {
        if !self.valid {
            return Err(Error::Malformed("failed read"));
        }
        if self.work.stack.is_empty() {
            Ok(())
        } else {
            self.valid = false;
            Err(Error::Short)
        }
    }

    /// Accept the whole fragment. Reject excess bytes even in a later call.
    pub fn read(&mut self, bytes: &[u8], target: &mut dyn Target) -> Result<Progress, Error> {
        if !self.valid {
            return Err(Error::Unexpected("failed read"));
        }
        self.valid = false;
        let settings = self.schema.settings;
        limit(
            self.work.total.saturating_add(bytes.len()),
            settings.message_bytes,
        )?;
        let mut input = bytes;
        while !self.work.stack.is_empty() {
            let i = self.work.stack.len() - 1;
            let node = &mut self.work.stack[i];
            match node.state {
                State::End => {
                    target.event(Event::End)?;
                    self.work.stack.pop();
                }
                State::Key(change) => {
                    self.work.keys[i].finish()?;
                    node.state = State::Marker;
                    if let Type::Dict(_, value) = node.ty
                        && change != Change::Remove
                    {
                        self.work.stack.push(Node::new(*value, change.mode()));
                    }
                }
                _ if input.is_empty() => break,
                State::Start => {
                    target.event(Event::Begin(node.ty, node.mode))?;
                    self.work.keys[i].previous.clear();
                    node.state = if self.schema.lookup(node.ty).is_some() {
                        self.work.scratch.fill(0);
                        State::Custom
                    } else {
                        match node.ty {
                            Type::Bool => State::Header(1),
                            Type::F64 | Type::I64 => State::Header(8),
                            Type::Text | Type::Bytes | Type::Enum(_) => State::Header(4),
                            Type::Named(_) => return Err(Error::Malformed("missing codec")),
                            _ => State::Marker,
                        }
                    };
                }
                State::Custom => {
                    let codec = self
                        .schema
                        .lookup(node.ty)
                        .ok_or(Error::Malformed("codec"))?;
                    let room = key_room(&self.work.keys[..i], settings.key_bytes, 1)?;
                    let part = &input[..room.min(input.len())];
                    let p = extension(part.len(), || {
                        codec.read(node.mode, &mut self.work.scratch, part, target)
                    })?;
                    if p.done {
                        node.state = State::End;
                    } else if p.used == room {
                        return Err(Error::TooLong {
                            asked: (settings.key_bytes as u64).saturating_add(1),
                            limit: settings.key_bytes as u64,
                        });
                    }
                    self.work.record(&input[..p.used], settings)?;
                    input = &input[p.used..];
                }
                State::Marker => {
                    let tag = input[0];
                    self.work.record(&input[..1], settings)?;
                    input = &input[1..];
                    self.marker(tag, target)?;
                }
                State::Body(left) => {
                    let (chunk, rest) = input.split_at(left.min(input.len()));
                    input = rest;
                    let left = left - chunk.len();
                    if node.ty == Type::Text {
                        utf8(chunk, &mut self.head, &mut self.have, left == 0)?;
                    }
                    target.event(Event::Chunk(chunk))?;
                    node.state = if left == 0 {
                        State::End
                    } else {
                        State::Body(left)
                    };
                    self.work.record(chunk, settings)?;
                }
                state @ (State::Header(_) | State::Index(_)) => {
                    let need = if let State::Header(n) = state { n } else { 4 };
                    let (part, rest) = input.split_at((need - self.have).min(input.len()));
                    input = rest;
                    self.work.record(part, settings)?;
                    self.head[self.have..self.have + part.len()].copy_from_slice(part);
                    self.have += part.len();
                    if self.have == need {
                        self.have = 0;
                        let head = self.head;
                        let mut r = wire::Reader::new(&head[..need]);
                        if let State::Index(change) = state {
                            self.slot(r.u32()?, change, target)?;
                        } else {
                            self.header(r, target)?;
                        }
                    }
                }
            }
        }
        if !input.is_empty() {
            return Err(Error::Malformed("trailing bytes"));
        }
        self.valid = true;
        Ok(Progress {
            used: bytes.len(),
            done: self.work.stack.is_empty(),
        })
    }

    fn header(&mut self, mut r: wire::Reader<'_>, target: &mut dyn Target) -> Result<(), Error> {
        let depth = self.work.stack.len();
        let node = self.work.stack.last_mut().ok_or(Error::Short)?;
        node.state = State::End;
        let value = match node.ty {
            Type::Bool => Scalar::Bool(match r.u8()? {
                0 => false,
                1 => true,
                _ => return Err(Error::Malformed("bool")),
            }),
            Type::I64 => Scalar::I64(r.i64()?),
            Type::F64 => Scalar::F64(r.f64()?),
            Type::Enum(cases) => {
                let tag = r.u32()?;
                if tag as usize >= cases.len() {
                    return Err(Error::Malformed("enum case"));
                }
                Scalar::Case(tag)
            }
            Type::Text | Type::Bytes => {
                let len = r.u32()? as usize;
                limit(len, self.schema.settings.value_bytes as usize)?;
                key_room(
                    &self.work.keys[..depth],
                    self.schema.settings.key_bytes,
                    len,
                )?;
                limit(
                    self.work.total.saturating_add(len),
                    self.schema.settings.message_bytes,
                )?;
                if len > 0 {
                    node.state = State::Body(len);
                }
                return Ok(());
            }
            _ => return Err(Error::Malformed("header")),
        };
        target.event(Event::Scalar(value))
    }

    fn marker(&mut self, tag: u8, target: &mut dyn Target) -> Result<(), Error> {
        let i = self.work.stack.len() - 1;
        let node = &mut self.work.stack[i];
        let change = match tag {
            0 => {
                if !matches!(node.ty, Type::Set(_) | Type::Dict(..)) {
                    node.ty.end_slots(node.mode, node.next)?;
                }
                node.state = State::End;
                return Ok(());
            }
            1 => Change::Add,
            2 => Change::Change,
            3 => Change::Remove,
            4 => Change::AddDelta,
            _ => return Err(Error::Malformed("entry marker")),
        };
        change.check(node.ty, node.mode)?;
        if let Type::Set(key) | Type::Dict(key, _) = node.ty {
            node.next = next_count(node.next, self.schema.settings.entries)?;
            node.state = State::Key(change);
            target.event(Event::Entry(change))?;
            self.work.keys[i].collecting = true;
            self.work.stack.push(Node::new(*key, Mode::Value));
        } else if node.mode == Mode::Delta {
            node.state = State::Index(change);
        } else {
            let index = node.next;
            self.slot(index, change, target)?;
        }
        Ok(())
    }

    fn slot(&mut self, index: u32, change: Change, target: &mut dyn Target) -> Result<(), Error> {
        let node = self.work.stack.last_mut().ok_or(Error::Short)?;
        let ty = node.ty.slot(node.mode, node.next, index)?;
        node.next = index + 1;
        node.state = State::Marker;
        target.event(Event::Slot(index, change))?;
        if change != Change::Remove {
            self.work.stack.push(Node::new(ty, change.mode()));
        }
        Ok(())
    }
}

// Finish a split character first. Only an incomplete suffix (at most
// three bytes) can remain after validating the rest in one pass.
fn utf8(mut input: &[u8], buf: &mut [u8; 8], have: &mut usize, end: bool) -> Result<(), Error> {
    while *have != 0 && !input.is_empty() {
        buf[*have] = input[0];
        *have += 1;
        input = &input[1..];
        match std::str::from_utf8(&buf[..*have]) {
            Ok(_) => *have = 0,
            Err(e) if e.error_len().is_none() => {}
            Err(_) => return Err(Error::Malformed("text")),
        }
    }
    if let Err(e) = std::str::from_utf8(input) {
        if e.error_len().is_some() {
            return Err(Error::Malformed("text"));
        }
        let tail = &input[e.valid_up_to()..];
        buf[..tail.len()].copy_from_slice(tail);
        *have = tail.len();
    }
    if end && *have != 0 {
        return Err(Error::Malformed("text"));
    }
    Ok(())
}
