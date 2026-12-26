//! One ordered image record. Borrow the body until all lengths are checked.
//!
//! A binding and sequence (two big-endian u64s, sequence starts at one)
//! precede the tag. Status 0/1 and Begin 2/3 are fresh/stale. End 6 is
//! empty, End 9 includes one final piece. Both name the Begin sequence
//! and sealed revision (two u64s). Sequence coverage includes all markers.
//! Put 7 carries a total byte count, key byte count, key and value.
//! Remove 8 carries a key byte count and key. Counts are big-endian u32s.
//! Unavailable 10/11/12 reports unknown, fresh or stale upstream status
//! while a relay has no complete image to offer. Live tag 13 carries a
//! base and target revision (two u64s), a u32 count and that many Put
//! or Remove bodies in increasing key order. Zero edits have no value tick.

use std::rc::Rc;

use super::Settings;
use crate::Error;

/// Two u64s and a tag, also the size of a Begin or Status.
pub(super) const HEADER: usize = 17;
/// A live Put has two lengths.
pub(super) const PUT_HEADER: usize = HEADER + 8;
/// A removal has just the key length.
pub(super) const REMOVE_HEADER: usize = HEADER + 4;
/// Two revision numbers and an edit count follow the live tag.
pub(super) const DELTA_HEADER: usize = HEADER + 20;
/// End adds the Begin number and the sealed revision. With a final piece
/// its own tag follows those numbers, sharing the ordinary record header.
pub(super) const EMPTY_END: usize = HEADER + 16;
/// How much larger a final piece is than the same piece sent alone.
pub(super) const FINAL_EXTRA: u64 = 17;

/// Byte cost of a Put or Remove, including both lengths for a Put.
pub(super) fn piece_bytes(settings: Settings, key: &[u8], value: Option<&[u8]>) -> u64 {
    settings.record_bytes(key.len() + value.map_or(REMOVE_HEADER, |v| PUT_HEADER + v.len()))
}

/// The ordered stream and position also identify the preceding state.
pub(super) struct Header {
    /// Fresh for each new subscription.
    pub binding: u64,
    /// Consecutive within the subscription.
    pub number: u64,
}

/// One whole value or a removal. The sender shares bytes and the receiver borrows them.
pub(super) struct Piece<T> {
    /// The affected key.
    pub key: T,
    /// None removes the key.
    pub value: Option<T>,
}

/// A final piece and its End travel in one indivisible record.
pub(super) enum Change<T> {
    Delta {
        base: u64,
        target: u64,
        pieces: Vec<Piece<T>>,
    },
    Unavailable(Option<bool>),
    Status(bool),
    Begin(bool),
    Piece(Piece<T>),
    End {
        begin: u64,
        revision: u64,
        last: Option<Piece<T>>,
    },
}

impl Header {
    /// Discard retired bindings as soon as they are identifiable.
    pub fn read(bytes: &mut &[u8], active: Option<u64>) -> Result<Option<Self>, Error> {
        let binding = u64::from_be_bytes(take(bytes)?);
        if Some(binding) != active {
            return Ok(None);
        }
        Ok(Some(Self {
            binding,
            number: u64::from_be_bytes(take(bytes)?),
        }))
    }

    /// Write one previously admitted record.
    pub fn encode(&self, change: Change<Rc<[u8]>>) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(self.binding.to_be_bytes());
        out.extend(self.number.to_be_bytes());
        match change {
            Change::Delta {
                base,
                target,
                pieces,
            } => {
                out.push(13);
                out.extend(base.to_be_bytes());
                out.extend(target.to_be_bytes());
                out.extend((pieces.len() as u32).to_be_bytes());
                for piece in pieces {
                    piece.write(&mut out);
                }
            }
            Change::Unavailable(stale) => out.push(stale.map_or(10, |s| 11 + u8::from(s))),
            Change::Status(stale) => out.push(u8::from(stale)),
            Change::Begin(stale) => out.push(2 + u8::from(stale)),
            Change::End {
                begin,
                revision,
                last,
            } => {
                // A cut before the last entry cannot turn into an empty End.
                out.push(if last.is_some() { 9 } else { 6 });
                out.extend(begin.to_be_bytes());
                out.extend(revision.to_be_bytes());
                if let Some(piece) = last {
                    piece.write(&mut out);
                }
            }
            Change::Piece(piece) => piece.write(&mut out),
        }
        out
    }
}

impl Piece<Rc<[u8]>> {
    fn write(self, out: &mut Vec<u8>) {
        if let Some(value) = &self.value {
            out.push(7);
            // Admission already checked the combined length against a u32.
            out.extend(((self.key.len() + value.len()) as u32).to_be_bytes());
        } else {
            out.push(8);
        }
        out.extend((self.key.len() as u32).to_be_bytes());
        out.extend_from_slice(&self.key);
        if let Some(value) = self.value {
            out.extend_from_slice(&value);
        }
    }
}

fn take<const N: usize>(bytes: &mut &[u8]) -> Result<[u8; N], Error> {
    let (head, tail) = bytes.split_first_chunk().ok_or(Error::Short)?;
    *bytes = tail;
    Ok(*head)
}

impl<'a> Piece<&'a [u8]> {
    fn read(tag: u8, bytes: &mut &'a [u8], settings: Settings) -> Result<Self, Error> {
        if !matches!(tag, 7 | 8) {
            return Err(Error::Malformed("image piece"));
        }
        let len = u32::from_be_bytes(take(bytes)?) as usize;
        settings.check_size(len)?;
        let key = if tag == 7 {
            u32::from_be_bytes(take(bytes)?) as usize
        } else {
            len
        };
        if bytes.len() < len {
            return Err(Error::Short);
        }
        if key > len {
            return Err(Error::Malformed("image entry"));
        }
        let (entry, rest) = bytes.split_at(len);
        *bytes = rest;
        let (key, value) = entry.split_at(key);
        Ok(Self {
            key,
            value: (tag == 7).then_some(value),
        })
    }
}

impl<'a> Change<&'a [u8]> {
    /// Validate the complete body before applying any part of it.
    pub fn read(mut bytes: &'a [u8], settings: Settings) -> Result<Self, Error> {
        let [tag] = take(&mut bytes)?;
        let change = match tag {
            13 => {
                let mut charge = bytes.len() as u64 + HEADER as u64;
                if charge > settings.load_bytes.min(settings.delta_bytes.into()) {
                    return Err(Error::Malformed("image delta size"));
                }
                let base = u64::from_be_bytes(take(&mut bytes)?);
                let target = u64::from_be_bytes(take(&mut bytes)?);
                let count = u32::from_be_bytes(take(&mut bytes)?) as usize;
                if count > settings.keys.saturating_mul(2) {
                    return Err(Error::Malformed("image delta count"));
                }
                let mut pieces: Vec<Piece<&[u8]>> = Vec::new();
                for _ in 0..count {
                    let [tag] = take(&mut bytes)?;
                    let piece = Piece::read(tag, &mut bytes, settings)?;
                    if pieces.last().is_some_and(|p| p.key >= piece.key) {
                        return Err(Error::Malformed("image delta order"));
                    }
                    charge += piece.key.len() as u64 + piece.value.map_or(0, |v| v.len() as u64);
                    if charge > settings.delta_bytes.into() {
                        return Err(Error::Malformed("image delta size"));
                    }
                    pieces.push(piece);
                }
                Ok(Self::Delta {
                    base,
                    target,
                    pieces,
                })
            }
            10..=12 if bytes.is_empty() => Ok(Self::Unavailable((tag != 10).then_some(tag == 12))),
            0..=1 if bytes.is_empty() => Ok(Self::Status(tag == 1)),
            2..=3 if bytes.is_empty() => Ok(Self::Begin(tag == 3)),
            6 | 9 => {
                let begin = u64::from_be_bytes(take(&mut bytes)?);
                let revision = u64::from_be_bytes(take(&mut bytes)?);
                let last = if tag == 9 {
                    let [piece] = take(&mut bytes)?;
                    Some(Piece::read(piece, &mut bytes, settings)?)
                } else if bytes.is_empty() {
                    None
                } else {
                    return Err(Error::Malformed("image end"));
                };
                Ok(Self::End {
                    begin,
                    revision,
                    last,
                })
            }
            7 | 8 => Ok(Self::Piece(Piece::read(tag, &mut bytes, settings)?)),
            _ => Err(Error::Malformed("image marker")),
        }?;
        if !bytes.is_empty() {
            return Err(Error::Malformed("image entry"));
        }
        Ok(change)
    }
}
