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

    /// The binding and number precede every record.
    pub fn write_position(&self, out: &mut Window<'_>) {
        out.write(&self.binding.to_be_bytes());
        out.write(&self.number.to_be_bytes());
    }

    /// Write one previously admitted record.
    pub fn encode(&self, change: Change<Rc<[u8]>>) -> Vec<u8> {
        let mut out = Vec::new();
        let mut writer = Window::new(&mut out, 0, usize::MAX);
        self.write_position(&mut writer);
        match change {
            Change::Delta {
                base,
                target,
                pieces,
            } => {
                writer.delta(base, target, pieces.len());
                for piece in pieces {
                    piece.write(&mut writer);
                }
            }
            Change::Unavailable(stale) => writer.write(&[stale.map_or(10, |s| 11 + u8::from(s))]),
            Change::Status(stale) => writer.write(&[u8::from(stale)]),
            Change::Begin(stale) => writer.write(&[2 + u8::from(stale)]),
            Change::End {
                begin,
                revision,
                last,
            } => {
                // A cut before the last entry cannot turn into an empty End.
                writer.write(&[if last.is_some() { 9 } else { 6 }]);
                writer.write(&begin.to_be_bytes());
                writer.write(&revision.to_be_bytes());
                if let Some(piece) = last {
                    piece.write(&mut writer);
                }
            }
            Change::Piece(piece) => {
                piece.write(&mut writer);
            }
        }
        out
    }
}

/// Encode only the requested byte range of a header or piece. Skipping
/// an already sent key or value takes constant time, regardless of length.
pub(super) struct Window<'a> {
    out: &'a mut Vec<u8>,
    skip: usize,
    limit: usize,
    complete: bool,
}

impl<'a> Window<'a> {
    /// Resume at a field-relative offset, up to a block-wide limit.
    pub fn new(out: &'a mut Vec<u8>, skip: usize, limit: usize) -> Self {
        Self {
            out,
            skip,
            limit,
            complete: true,
        }
    }

    fn write(&mut self, bytes: &[u8]) {
        let skip = self.skip.min(bytes.len());
        self.skip -= skip;
        let bytes = &bytes[skip..];
        let count = bytes.len().min(self.limit - self.out.len());
        self.out.extend_from_slice(&bytes[..count]);
        self.complete &= count == bytes.len();
    }

    /// Write the rest of a live header after the binding and number.
    pub fn delta(&mut self, base: u64, target: u64, count: usize) {
        self.write(&[13]);
        self.write(&base.to_be_bytes());
        self.write(&target.to_be_bytes());
        self.write(&(count as u32).to_be_bytes());
    }
}

impl Piece<Rc<[u8]>> {
    /// Return true once the last byte of this edit fits.
    pub fn write(&self, out: &mut Window<'_>) -> bool {
        if let Some(value) = &self.value {
            out.write(&[7]);
            // Admission already checked the combined length against a u32.
            out.write(&((self.key.len() + value.len()) as u32).to_be_bytes());
        } else {
            out.write(&[8]);
        }
        out.write(&(self.key.len() as u32).to_be_bytes());
        out.write(&self.key);
        if let Some(value) = &self.value {
            out.write(value);
        }
        out.complete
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
