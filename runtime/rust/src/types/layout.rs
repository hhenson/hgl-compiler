//! The engine's boundary layout. All words are little endian. After the
//! fingerprint come the root's fixed words. A string or list uses one word
//! (u32 offset from the start, u32 byte or element count). Its block in the
//! tail holds bytes or the elements' fixed words, followed by their tails.
//! Blocks are in traversal order, padded with zeros to eight bytes. Requiring
//! the next exact offset also rules out overlap, cycles and repeated work.

use std::marker::PhantomData;

use super::{TypeDef, Value};

fn extent<T: Value>(count: usize) -> Option<usize> {
    if T::FIXED == 0 || !T::FIXED.is_multiple_of(8) {
        return None;
    }
    T::FIXED.checked_mul(count)
}

/// Write a complete layout, retaining the buffer's capacity. On failure
/// (including a block outside the u32 address space), discard the contents.
pub fn put<T: Value>(value: &T, bytes: &mut Vec<u8>) -> Option<()> {
    bytes.clear();
    let end = 8usize.checked_add(extent::<T>(1)?)?;
    u32::try_from(end).ok()?;
    bytes.try_reserve(end).ok()?;
    bytes.extend(TypeDef::of::<T>().fingerprint().to_le_bytes());
    bytes.resize(end, 0);
    let mut writer = Writer { bytes, at: 8 };
    if value.write(&mut writer).is_none() || writer.at != end {
        bytes.clear();
        return None;
    }
    Some(())
}

/// A cursor in the fixed part. Reserving an entire list's fixed words first
/// lets each child append to the same buffer, even when it grows.
pub struct Writer<'a> {
    bytes: &'a mut Vec<u8>,
    at: usize,
}

impl Writer<'_> {
    /// Write one scalar word.
    pub fn word(&mut self, word: u64) -> Option<()> {
        let end = self.at.checked_add(8)?;
        self.bytes
            .get_mut(self.at..end)?
            .copy_from_slice(&word.to_le_bytes());
        self.at = end;
        Some(())
    }

    fn block(&mut self, count: usize, size: usize) -> Option<usize> {
        let start = self.bytes.len();
        let end = start.checked_add(size)?.checked_next_multiple_of(8)?;
        u32::try_from(end).ok()?;
        let count = u32::try_from(count).ok()?;
        self.word(start as u64 | (u64::from(count) << 32))?;
        self.bytes.try_reserve(end - start).ok()?;
        self.bytes.resize(end, 0);
        Some(start)
    }

    pub(super) fn string(&mut self, text: &str) -> Option<()> {
        let start = self.block(text.len(), text.len())?;
        self.bytes
            .get_mut(start..start + text.len())?
            .copy_from_slice(text.as_bytes());
        Some(())
    }

    pub(super) fn absent<T: Value>(&mut self) -> Option<()> {
        self.at = self.at.checked_add(extent::<T>(1)?)?;
        (self.at <= self.bytes.len()).then_some(())
    }

    pub(super) fn list<T: Value>(&mut self, values: &[T]) -> Option<()> {
        let size = extent::<T>(values.len())?;
        let start = self.block(values.len(), size)?;
        let mut elements = Writer {
            bytes: self.bytes,
            at: start,
        };
        for value in values {
            value.write(&mut elements)?;
        }
        (elements.at == start + size).then_some(())
    }
}

/// Validate the entire message once, borrowing variable-size data in place.
/// Alignment is relative, so an unaligned slice of a recording works too.
pub fn view<T: Value>(bytes: &[u8]) -> Option<T::View<'_>> {
    u32::try_from(bytes.len()).ok()?;
    let tail = 8usize.checked_add(extent::<T>(1)?)?;
    let mut reader = Reader {
        bytes,
        fixed: bytes.get(..tail)?,
        tail,
    };
    if reader.word()? != TypeDef::of::<T>().fingerprint() {
        return None;
    }
    let value = T::read(&mut reader)?;
    (reader.fixed.is_empty() && reader.tail == bytes.len()).then_some(value)
}

/// Two positions in an immutable layout. Reading a child consumes fixed
/// words in its own block and advances the shared end of the tail.
#[derive(Clone, Copy)]
pub struct Reader<'a> {
    bytes: &'a [u8],
    fixed: &'a [u8],
    tail: usize,
}

impl<'a> Reader<'a> {
    /// Read the next scalar without casting or assuming pointer alignment.
    pub fn word(&mut self) -> Option<u64> {
        let (word, rest) = self.fixed.split_first_chunk::<8>()?;
        self.fixed = rest;
        Some(u64::from_le_bytes(*word))
    }

    pub(super) fn absent<T: Value>(&mut self) -> Option<()> {
        let (empty, rest) = self.fixed.split_at_checked(extent::<T>(1)?)?;
        self.fixed = rest;
        empty.iter().all(|&byte| byte == 0).then_some(())
    }

    fn block(&mut self, stride: usize) -> Option<(&'a [u8], usize)> {
        let descriptor = self.word()?;
        let count = (descriptor >> 32) as usize;
        if descriptor as u32 as usize != self.tail {
            return None;
        }
        let end = self.tail.checked_add(count.checked_mul(stride)?)?;
        let block = self.bytes.get(self.tail..end)?;
        self.tail = end.checked_next_multiple_of(8)?;
        self.bytes
            .get(end..self.tail)?
            .iter()
            .all(|&byte| byte == 0)
            .then_some((block, count))
    }

    pub(super) fn string(&mut self) -> Option<&'a str> {
        str::from_utf8(self.block(1)?.0).ok()
    }

    pub(super) fn list<T: Value>(&mut self) -> Option<ListView<'a, T>> {
        // Even () occupies a word, so a corrupt count cannot start a long
        // loop without the corresponding bytes.
        let (fixed, count) = self.block(extent::<T>(1)?)?;
        let first = Reader { fixed, ..*self };
        let mut check = first;
        for _ in 0..count {
            T::read(&mut check)?;
        }
        if !check.fixed.is_empty() {
            return None;
        }
        self.tail = check.tail;
        Some(ListView {
            first,
            count,
            of: PhantomData,
        })
    }
}

/// A list in the layout. Only the cursor is copied when walking it again.
pub struct ListView<'a, T> {
    first: Reader<'a>,
    count: usize,
    of: PhantomData<T>,
}

impl<'a, T: Value> ListView<'a, T> {
    /// Number of positions.
    pub fn len(&self) -> usize {
        self.count
    }

    /// Whether the list has no positions.
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Walk the checked positions without materialising the list.
    pub fn iter(&self) -> impl Iterator<Item = T::View<'a>> {
        let mut reader = self.first;
        (0..self.count).map_while(move |_| T::read(&mut reader))
    }
}
