//! One ordered image record. Borrow the body until all lengths are checked.
//!
//! A binding and sequence (two big-endian u64s, sequence starts at one)
//! precede the tag. Status 0/1 and Begin 2/3 are fresh/stale. Begin 4/5
//! reuses the held image. End is 6. Put 7 carries a total byte count, a
//! key byte count, key and value. Remove 8 carries a key count and key.
//! Counts are big-endian u32s.

use super::Settings;
use crate::Error;

/// The two numbers identify both the stream and the exact preceding state.
pub(super) struct Header {
    /// Fresh for each new subscription.
    pub binding: u64,
    /// Consecutive within the subscription.
    pub number: u64,
}

/// A change replaces the whole value, including any missing fields.
pub(super) enum Change<'a> {
    Status(bool),
    Begin { stale: bool, reuse: bool },
    Put(&'a [u8], &'a [u8]),
    Remove(std::rc::Rc<[u8]>),
    End,
}

impl Header {
    /// Take the stream identity and position from the front.
    pub fn read(bytes: &mut &[u8]) -> Result<Self, Error> {
        Ok(Self {
            binding: u64::from_be_bytes(take(bytes)?),
            number: u64::from_be_bytes(take(bytes)?),
        })
    }

    /// Write one previously admitted record.
    pub fn encode(&self, change: Change<'_>) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(self.binding.to_be_bytes());
        out.extend(self.number.to_be_bytes());
        match change {
            Change::Status(stale) => out.push(u8::from(stale)),
            Change::Begin { stale, reuse } => out.push(2 + u8::from(stale) + 2 * u8::from(reuse)),
            Change::End => out.push(6),
            Change::Put(key, value) => {
                out.push(7);
                // Admission already checked the combined length against a u32.
                out.extend(((key.len() + value.len()) as u32).to_be_bytes());
                out.extend((key.len() as u32).to_be_bytes());
                out.extend_from_slice(key);
                out.extend(value);
            }
            Change::Remove(key) => {
                out.push(8);
                out.extend((key.len() as u32).to_be_bytes());
                out.extend_from_slice(&key);
            }
        }
        out
    }
}

fn take<const N: usize>(bytes: &mut &[u8]) -> Result<[u8; N], Error> {
    let (head, tail) = bytes.split_first_chunk().ok_or(Error::Short)?;
    *bytes = tail;
    Ok(*head)
}

impl<'a> Change<'a> {
    /// Validate the complete body before applying any part of it.
    pub fn read(mut bytes: &'a [u8], settings: Settings) -> Result<Self, Error> {
        let [tag] = take(&mut bytes)?;
        match tag {
            0..=1 if bytes.is_empty() => Ok(Self::Status(tag == 1)),
            2..=5 if bytes.is_empty() => Ok(Self::Begin {
                stale: tag & 1 != 0,
                reuse: tag >= 4,
            }),
            6 if bytes.is_empty() => Ok(Self::End),
            7 | 8 => {
                let len = u32::from_be_bytes(take(&mut bytes)?) as usize;
                settings.check_size(len)?;
                let key = if tag == 7 {
                    u32::from_be_bytes(take(&mut bytes)?) as usize
                } else {
                    len
                };
                if bytes.len() < len {
                    return Err(Error::Short);
                }
                if bytes.len() != len || key > len {
                    return Err(Error::Malformed("image entry"));
                }
                let (key, value) = bytes.split_at(key);
                Ok(if tag == 7 {
                    Self::Put(key, value)
                } else {
                    Self::Remove(key.into())
                })
            }
            _ => Err(Error::Malformed("image marker")),
        }
    }
}
