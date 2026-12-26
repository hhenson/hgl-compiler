//! Feed envelopes use a tag and big-endian number. Only the small headers
//! are built here. Bodies are shared until the last block (#3532, #127.6).

use super::{Bytes, Reason};
use crate::Error;
use std::collections::VecDeque;

pub(super) const JOIN: u8 = 1;
pub(super) const LEAVE: u8 = 2;
pub(super) const ACK: u8 = 3;
pub(super) const BATCH: u8 = 4;
pub(super) const BREAK: u8 = 5;
pub(super) const ASK: u8 = 6;
pub(super) const ANSWER: u8 = 7;
pub(super) const FAILURE: u8 = 8;
pub(super) const CANCEL: u8 = 9;
pub(super) const RECORD: usize = 5;

const REASONS: &[Reason] = &[
    Reason::Cycles,
    Reason::Bytes,
    Reason::Age,
    Reason::Lost,
    Reason::Gap,
    Reason::Invalid,
    Reason::Withdrawn,
    Reason::Exhausted,
];

/// A single outgoing message. Give it space only when the channel has a turn.
#[derive(Debug)]
pub struct Message {
    parts: VecDeque<Bytes>,
    offset: usize,
    started: bool,
}

impl Message {
    pub(super) fn new(tag: u8, number: u64, suffix: &[u8]) -> Self {
        let mut header = vec![tag];
        header.extend(number.to_be_bytes());
        header.extend(suffix);
        Self {
            parts: VecDeque::from([header.into()]),
            offset: 0,
            started: false,
        }
    }

    pub(super) fn complete(&self) -> bool {
        self.parts.is_empty()
    }

    pub(super) fn partial(&self) -> bool {
        self.started && !self.complete()
    }

    pub(super) fn payload(&mut self, bytes: Bytes) {
        if !bytes.is_empty() {
            self.parts.push_back(bytes);
        }
    }

    pub(super) fn cycle(&mut self, sample: bool, bytes: Bytes) {
        let mut prefix = vec![u8::from(sample)];
        prefix.extend((bytes.len() as u32).to_be_bytes());
        self.parts.push_back(prefix.into());
        self.payload(bytes);
    }

    /// Copy at most a block. Returns (bytes written, message complete).
    pub fn fill(&mut self, out: &mut [u8]) -> (usize, bool) {
        let mut n = 0;
        while let Some(part) = self.parts.front() {
            if n == out.len() {
                break;
            }
            let count = (part.len() - self.offset).min(out.len() - n);
            out[n..n + count].copy_from_slice(&part[self.offset..self.offset + count]);
            self.offset += count;
            n += count;
            if self.offset == part.len() {
                self.parts.pop_front();
                self.offset = 0;
            }
        }
        self.started |= n != 0;
        (n, self.complete())
    }
}

pub(super) fn abort(join: u64, reason: Reason) -> [u8; 10] {
    let mut payload = [0; 10];
    payload[0] = BREAK;
    payload[1..9].copy_from_slice(&join.to_be_bytes());
    payload[9] = REASONS
        .iter()
        .position(|r| *r == reason)
        .expect("every reason has a code") as u8;
    payload
}

pub(super) fn take<const N: usize>(input: &mut &[u8]) -> Result<[u8; N], Error> {
    let (field, rest) = input.split_first_chunk().ok_or(Error::Short)?;
    *input = rest;
    Ok(*field)
}

pub(super) fn header(input: &mut &[u8]) -> Result<(u8, u64), Error> {
    let [tag] = take(input)?;
    let id = u64::from_be_bytes(take(input)?);
    if id == 0 {
        return Err(Error::Malformed("zero feed number"));
    }
    Ok((tag, id))
}

pub(super) fn reason(input: &[u8]) -> Result<Reason, Error> {
    let [code] = input else {
        return Err(Error::Malformed("break"));
    };
    REASONS
        .get(usize::from(*code))
        .copied()
        .ok_or(Error::Malformed("break reason"))
}

pub(super) fn end(input: &[u8]) -> Result<(), Error> {
    if input.is_empty() {
        Ok(())
    } else {
        Err(Error::Malformed("trailing feed bytes"))
    }
}
