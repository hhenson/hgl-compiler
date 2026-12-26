//! The shared book and the independent position of each reader (#3533.1–2).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::Bound::{Excluded, Unbounded};
use std::rc::Rc;

use super::message::{self, Change, Header, Piece};
use super::{Book, Settings};
use crate::{Error, Time};

/// Space for one whole live delta, held until first write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    /// Maximum image record length, before carrier framing.
    pub encoded: u32,
    /// Maximum raw key and value bytes. The image decoder borrows both.
    pub decoded: u32,
}

impl Offer {
    fn charge(self) -> u64 {
        u64::from(self.encoded) + u64::from(self.decoded)
    }

    fn reserve(mut self, settings: Settings) -> Self {
        let spare = u64::from(settings.offer_spare)
            .min(u64::from(settings.delta_bytes).saturating_sub(self.charge()) / 2)
            .min(settings.load_bytes.saturating_sub(self.encoded.into()))
            as u32;
        self.encoded += spare;
        self.decoded += spare;
        self
    }
}

/// One carrier block of an already granted live delta.
pub struct Block {
    /// Reader binding for this transfer.
    pub binding: u64,
    /// Consecutive image record number shared by all its blocks.
    pub number: u64,
    /// Position of the first byte in the encoded delta.
    pub offset: usize,
    /// Total bytes expected before applying the delta.
    pub total: usize,
    /// Contiguous bytes starting at the offset.
    pub bytes: Vec<u8>,
}

// The first write takes ownership of the frozen map in constant time.
// Move a key into sent only once its complete edit has been encoded.
struct Writing {
    reserved: u64,
    base: u64,
    target: u64,
    remaining: Pending,
    total: usize,
    offset: usize,
    piece_offset: usize,
}

impl Writing {
    fn block(
        &mut self,
        header: Header,
        limit: usize,
        mut sent: Option<&mut BTreeSet<Rc<[u8]>>>,
    ) -> Result<Block, Error> {
        let offset = self.offset;
        let limit = limit.min(self.total - offset);
        let mut bytes = Vec::with_capacity(limit);
        let entries = &mut self.remaining.entries;
        if offset < message::DELTA_HEADER {
            let mut window = message::Window::new(&mut bytes, offset, limit);
            header.write_position(&mut window);
            window.delta(self.base, self.target, entries.len());
        }
        while bytes.len() < limit {
            let (key, value) = entries
                .first_key_value()
                .ok_or(Error::Unexpected("short image delta"))?;
            let piece = Piece {
                key: key.clone(),
                value: value.clone(),
            };
            let start = bytes.len();
            let mut window = message::Window::new(&mut bytes, self.piece_offset, limit);
            if !piece.write(&mut window) {
                self.piece_offset += bytes.len() - start;
                break;
            }
            self.piece_offset = 0;
            entries.pop_first();
            if let Some(keys) = sent.as_deref_mut() {
                if piece.value.is_some() {
                    keys.insert(piece.key);
                } else {
                    keys.remove(&piece.key);
                }
            }
        }
        self.offset += bytes.len();
        Ok(Block {
            binding: header.binding,
            number: header.number,
            offset,
            total: self.total,
            bytes,
        })
    }
}

// Keep wide totals while later changes may exceed the offer.
#[derive(Clone, Copy, Default)]
struct Size {
    body: u64,
    raw: u64,
}

impl Size {
    fn edit(key: &[u8], value: Option<&[u8]>, known: bool) -> Self {
        if value.is_none() && !known {
            return Self::default();
        }
        let raw = key.len() as u64 + value.map_or(0, |v| v.len() as u64);
        Self {
            body: raw + if value.is_some() { 9 } else { 5 },
            raw,
        }
    }

    fn limits(self) -> Result<Offer, Error> {
        let encoded = message::DELTA_HEADER as u64 + self.body;
        Ok(Offer {
            encoded: encoded.try_into().map_err(|_| Error::TooLong {
                asked: encoded,
                limit: u32::MAX.into(),
            })?,
            decoded: self.raw as u32,
        })
    }
}

struct Offered {
    limits: Offer,
    // Last fitting cut, retained while the entire newer delta is too big.
    target: u64,
    delta: Pending,
    projected: Size,
    closed: bool,
}

/// One dictionary and its bounded set of downstream readers.
pub struct Publisher {
    /// A relay publishes the raw book only after End.
    pub(super) book: Book,
    /// A relay without its first End cannot publish an empty book.
    pub(super) ready: bool,
    /// A relay waits for upstream status or loss before its first report.
    pub(super) known: bool,
    stale: bool,
    revision: u64,
    settings: Settings,
    readers: BTreeMap<u64, Cursor>,
}

impl Publisher {
    /// A live, empty dictionary.
    #[must_use]
    pub fn new(settings: Settings) -> Self {
        Self {
            book: Book::new(),
            ready: true,
            known: true,
            stale: false,
            revision: 0,
            settings,
            readers: BTreeMap::new(),
        }
    }

    /// Open a distinct binding. The first poll reports availability.
    ///
    /// # Errors
    /// Refuses duplicate bindings, excess readers or an inadmissible load.
    pub fn subscribe(&mut self, _now: Time, binding: u64) -> Result<(), Error> {
        if self.readers.contains_key(&binding) {
            return Err(Error::Unexpected("duplicate image binding"));
        }
        if self.readers.len() >= self.settings.readers {
            return Err(Error::TooLong {
                asked: self.readers.len() as u64 + 1,
                limit: self.settings.readers as u64,
            });
        }
        self.settings.load_time()?;
        if self.ready {
            Self::admit(&self.book, self.settings, 0)?;
        }
        self.readers.insert(binding, Cursor::default());
        Ok(())
    }

    /// Reserve Begin, every current entry, and End. The final piece shares
    /// its header with End. Recheck at Begin because the book can grow.
    fn admit(book: &Book, settings: Settings, spent: u64) -> Result<u64, Error> {
        let mut total = settings.charge(spent, settings.record_bytes(message::HEADER))?;
        settings.check_idle(settings.record_bytes(message::EMPTY_END))?;
        settings.charge(total, settings.record_bytes(message::EMPTY_END))?;
        total = settings.charge(total, message::FINAL_EXTRA)?;
        for (key, value) in book {
            let cost = message::piece_bytes(settings, key, Some(value));
            settings.check_idle(cost + message::FINAL_EXTRA)?;
            total = settings.charge(total, cost)?;
        }
        Ok(settings.load_bytes - total)
    }

    /// Release all state for one reader.
    pub fn unsubscribe(&mut self, _now: Time, binding: u64) {
        self.readers.remove(&binding);
    }

    /// Replace a whole value or remove it with `None`.
    ///
    /// # Errors
    /// An entry or the dictionary would exceed its limit, or revisions ran out.
    pub fn change(&mut self, _now: Time, key: &[u8], value: Option<&[u8]>) -> Result<(), Error> {
        self.settings
            .check_size(key.len().saturating_add(value.map_or(0, <[u8]>::len)))?;
        if value.is_some() {
            self.settings.check_key(&self.book, key)?;
        } else if !self.book.contains_key(key) {
            return Ok(());
        }
        let revision = self.next_revision()?;
        for cursor in self.readers.values_mut() {
            cursor.before_edit(&self.book, self.revision, self.settings, key, value);
        }
        let key: Rc<[u8]> = key.into();
        if let Some(value) = value {
            self.book.insert(key.clone(), value.into());
        } else {
            self.book.remove(&key);
        }
        self.revision = revision;
        let value = self.book.get(&key);
        for cursor in self.readers.values_mut() {
            cursor.changed(&key, value);
            cursor.commit(revision, self.settings);
        }
        Ok(())
    }

    /// Publish a cycle of replacements and removals as one indivisible
    /// change. Each distinct edit costs one revision. Only the last value
    /// for a repeated key is retained.
    ///
    /// # Errors
    /// An entry, the touched keys, the resulting book or the revision
    /// would exceed its limit. No part of the cycle is applied on error.
    pub fn cycle<'a>(
        &mut self,
        _now: Time,
        changes: impl IntoIterator<Item = (&'a [u8], Option<&'a [u8]>)>,
    ) -> Result<(), Error> {
        let mut entries = BTreeMap::new();
        for (key, value) in changes {
            self.settings
                .check_size(key.len().saturating_add(value.map_or(0, <[u8]>::len)))?;
            entries.insert(key, value);
            if entries.len() > self.settings.keys.saturating_mul(2) {
                return Err(Error::Unexpected("image cycle size"));
            }
        }
        let pieces: Vec<_> = entries
            .into_iter()
            .filter(|(key, value)| value.is_some() || self.book.contains_key(*key))
            .map(|(key, value)| Piece { key, value })
            .collect();
        self.apply_delta(&pieces)
    }

    // Keys are unique in both a local cycle and a checked wire delta. An interrupted downstream
    // walk may seal before it, never between two edits of the same cut.
    pub(super) fn apply_delta(&mut self, pieces: &[Piece<&[u8]>]) -> Result<(), Error> {
        if pieces.is_empty() {
            return Ok(());
        }
        let mut count = self.book.len();
        for piece in pieces {
            let known = self.book.contains_key(piece.key);
            if piece.value.is_some() {
                count += usize::from(!known);
            } else if known {
                count -= 1;
            } else {
                return Err(Error::Unexpected("missing image key"));
            }
        }
        if count > self.settings.keys {
            return Err(Error::TooLong {
                asked: count as u64,
                limit: self.settings.keys as u64,
            });
        }
        let revision = self
            .revision
            .checked_add(pieces.len() as u64)
            .ok_or(Error::Unexpected("image revisions exhausted"))?;
        for cursor in self.readers.values_mut() {
            cursor.seal_walk(&self.book, self.revision);
        }
        for put in [false, true] {
            for piece in pieces.iter().filter(|p| p.value.is_some() == put) {
                let key: Rc<[u8]> = piece.key.into();
                let value: Option<Rc<[u8]>> = piece.value.map(Into::into);
                if let Some(v) = &value {
                    self.book.insert(key.clone(), v.clone());
                } else {
                    self.book.remove(&key);
                }
                for cursor in self.readers.values_mut() {
                    cursor.changed(&key, value.as_ref());
                }
            }
        }
        self.revision = revision;
        for cursor in self.readers.values_mut() {
            cursor.commit(revision, self.settings);
        }
        Ok(())
    }

    /// Report loss immediately. Recovery starts a fresh image even if equal.
    pub fn set_stale(&mut self, now: Time, stale: bool) {
        self.known = true;
        if self.stale == stale {
            return;
        }
        self.stale = stale;
        if stale {
            for cursor in self.readers.values_mut() {
                // hgl_std#134 §7. Never combine edits across freshness.
                // With unsent edits, follow the marker with a full reset.
                if cursor.offered.is_some()
                    || !cursor.pending.entries.is_empty()
                    || matches!(cursor.phase, Phase::Finish { .. })
                {
                    cursor.restart();
                }
                cursor.status_due = true;
            }
        } else {
            self.reload(now);
        }
    }

    /// Start a new full load for each reader, abandoning any unfinished walk.
    pub fn reload(&mut self, _now: Time) {
        for cursor in self.readers.values_mut() {
            cursor.restart();
        }
    }

    fn next_revision(&self) -> Result<u64, Error> {
        self.revision
            .checked_add(1)
            .ok_or(Error::Unexpected("image revisions exhausted"))
    }

    /// Begin invalidates the raw book immediately (#3533.3, hgl_std#127/183185).
    pub(super) fn begin(&mut self, now: Time, stale: bool) -> Result<Book, Error> {
        // The relay's local revision accounts for every cleared key.
        self.revision = self
            .revision
            .checked_add((self.book.len() as u64).max(1))
            .ok_or(Error::Unexpected("image revisions exhausted"))?;
        let previous = std::mem::take(&mut self.book);
        self.ready = false;
        self.reload(now);
        if stale {
            self.set_stale(now, true);
        }
        Ok(previous)
    }

    /// Only a complete upstream image can start a downstream walk (#3533.4).
    pub(super) fn finish(&mut self, stale: bool) {
        self.ready = true;
        self.stale = stale;
    }

    /// Reserve one live delta without encoding. Repeat to get the same
    /// limits until the carrier grants space, then call [Self::poll] at
    /// first write. On refusal retry the same offer or close the binding.
    /// Returns `None` for markers, initial pieces or an idle binding.
    ///
    /// # Errors
    /// Unknown binding, exhausted sequence or an offer larger than a u32.
    pub fn offer(&mut self, binding: u64) -> Result<Option<Offer>, Error> {
        let cursor = self
            .readers
            .get_mut(&binding)
            .ok_or(Error::Unexpected("image binding"))?;
        if let Some(offered) = &cursor.offered {
            return Ok(Some(offered.limits));
        }
        if cursor.writing.is_some() || cursor.status_due || !matches!(cursor.phase, Phase::Live) {
            return Ok(None);
        }
        if cursor.pending.entries.is_empty() {
            return Ok(None);
        }
        if cursor.number == u64::MAX {
            return Err(Error::Unexpected("image sequence exhausted"));
        }
        let projected = cursor.pending.size;
        let limits = projected.limits()?.reserve(self.settings);
        cursor.offered = Some(Offered {
            limits,
            target: self.revision,
            delta: std::mem::take(&mut cursor.pending),
            projected,
            closed: false,
        });
        Ok(Some(limits))
    }

    /// Spend a grant on the first block, then yield between blocks. The
    /// caller schedules other bindings before requesting the next block.
    ///
    /// # Errors
    /// Zero block size, missing offer, or errors from [Self::poll].
    pub fn poll_block(&mut self, binding: u64, limit: usize) -> Result<Block, Error> {
        if limit == 0 {
            return Err(Error::Unexpected("empty image block"));
        }
        let cursor = self
            .readers
            .get_mut(&binding)
            .ok_or(Error::Unexpected("image binding"))?;
        if cursor.writing.is_none() {
            let offer = cursor
                .offered
                .as_ref()
                .ok_or(Error::Unexpected("missing image offer"))?;
            let size = offer.delta.size.limits()?;
            if size.encoded > offer.limits.encoded || size.decoded > offer.limits.decoded {
                return Err(Error::Unexpected("image offer exceeded"));
            }
            let offer = cursor
                .offered
                .take()
                .ok_or(Error::Unexpected("missing image offer"))?;
            // offer() already checked that another sequence number is available.
            cursor.number += 1;
            cursor.writing = Some(Writing {
                reserved: offer.limits.charge(),
                base: std::mem::replace(&mut cursor.base, offer.target),
                target: offer.target,
                remaining: offer.delta,
                total: size.encoded as usize,
                offset: 0,
                piece_offset: 0,
            });
        }
        let writing = cursor
            .writing
            .as_mut()
            .ok_or(Error::Unexpected("missing image delta"))?;
        let sent = matches!(cursor.phase, Phase::Live).then_some(&mut cursor.sent);
        let block = writing.block(
            Header {
                binding,
                number: cursor.number,
            },
            limit,
            sent,
        )?;
        if writing.offset == writing.total {
            cursor.writing = None;
        }
        Ok(block)
    }

    /// Take a marker, an initial piece or a complete live delta with space to write it.
    /// With a live offer, this consumes its grant and always writes a record.
    ///
    /// # Errors
    /// Unknown binding, exhausted sequence or load above its byte cap.
    /// An error retires the binding. Reopen on a new binding.
    pub fn poll(&mut self, binding: u64) -> Result<Option<Vec<u8>>, Error> {
        let result = self.poll_record(binding);
        if result.is_err() {
            self.readers.remove(&binding);
        }
        result
    }

    fn poll_record(&mut self, binding: u64) -> Result<Option<Vec<u8>>, Error> {
        let cursor = self
            .readers
            .get_mut(&binding)
            .ok_or(Error::Unexpected("image binding"))?;

        if cursor.writing.is_some() {
            return Err(Error::Unexpected("unfinished image blocks"));
        }
        if cursor.offered.is_some() {
            return self
                .poll_block(binding, usize::MAX)
                .map(|block| Some(block.bytes));
        }
        let number = cursor
            .number
            .checked_add(1)
            .ok_or(Error::Unexpected("image sequence exhausted"))?;
        let change = if !self.ready && cursor.availability != Availability::Promised {
            let stale = self.known.then_some(self.stale);
            if cursor.availability == Availability::Unavailable(stale) {
                return Ok(None);
            }
            cursor.availability = Availability::Unavailable(stale);
            cursor.status_due = false;
            Change::Unavailable(stale)
        } else if cursor.availability != Availability::Promised || cursor.status_due {
            cursor.availability = Availability::Promised;
            let stale = cursor.status_due || self.stale;
            cursor.status_due = false;
            Change::Status(stale)
        } else if self.ready {
            if matches!(cursor.phase, Phase::Begin) {
                cursor.room = Self::admit(&self.book, self.settings, cursor.spent)?;
            }
            if matches!(cursor.phase, Phase::Live) {
                cursor.pending.size.limits()?;
            }
            let Some(change) = cursor.next(&self.book, self.stale, number, self.revision) else {
                return Ok(None);
            };
            change
        } else {
            return Ok(None);
        };
        let starting = matches!(change, Change::Begin(_));
        let ending = matches!(change, Change::End { .. });
        let status = matches!(change, Change::Status(_));
        let record = Header { binding, number }.encode(change);
        if starting || cursor.spent != 0 {
            let cost = self.settings.record_bytes(record.len());
            if status && matches!(cursor.phase, Phase::Walk { .. }) {
                let reserved = self.settings.load_bytes - cursor.room;
                let revised = self.settings.charge(reserved, cost)?;
                cursor.room = self.settings.load_bytes - revised;
            }
            let spent = self.settings.charge(cursor.spent, cost)?;
            if cursor.spent != 0 && (status || starting) {
                cursor.markers += cost;
                if let Phase::Walk { last, .. } = &cursor.phase {
                    cursor.check_next(self.settings, &self.book, last.as_deref())?;
                }
            } else {
                self.settings
                    .check_idle(cursor.markers.saturating_add(cost))?;
                cursor.markers = 0;
            }
            cursor.spent = if ending { 0 } else { spent };
        }
        cursor.number = number;
        Ok(Some(record))
    }

    /// Only the receiving end times a load.
    #[must_use]
    pub fn deadline(&self) -> Option<Time> {
        None
    }

    /// No timed work on the publishing end.
    pub fn tick(&mut self, _now: Time) {}
}

#[derive(Default)]
enum Phase {
    #[default]
    Begin,
    Walk {
        begin: u64,
        remaining: usize,
        last: Option<Rc<[u8]>>,
    },
    Finish {
        begin: u64,
        revision: u64,
        corrections: Pending,
    },
    Live,
}

/// Walk corrections retain their turn across rewrites. Live deltas
/// use map order directly, with no second queue to drain at first write.
#[derive(Default)]
struct Pending {
    entries: BTreeMap<Rc<[u8]>, Option<Rc<[u8]>>>,
    size: Size,
    turns: VecDeque<Rc<[u8]>>,
}

impl Pending {
    fn discard(&mut self, key: &Rc<[u8]>) {
        if self.entries.remove(key).is_some() {
            self.turns.retain(|k| k != key);
        }
    }

    fn record(&mut self, key: &Rc<[u8]>, value: Option<&Rc<[u8]>>, known: bool, walking: bool) {
        let old = self
            .entries
            .get(key)
            .map_or_else(Size::default, |v| Size::edit(key, v.as_deref(), true));
        let new = Size::edit(key, value.map(AsRef::as_ref), known);
        self.size.raw = self.size.raw - old.raw + new.raw;
        self.size.body = self.size.body - old.body + new.body;
        if !known && value.is_none() {
            self.discard(key);
        } else if self.entries.insert(key.clone(), value.cloned()).is_none() && walking {
            self.turns.push_back(key.clone());
        }
    }

    fn take(&mut self, at: usize) -> Option<Piece<Rc<[u8]>>> {
        let key = self.turns.remove(at)?;
        let value = self.entries.remove(&key)?;
        Some(Piece { key, value })
    }
}

// What this reader has heard. A fresh indication can replace unknown
// while waiting, but only Status promises a Begin.
#[derive(Default, PartialEq, Eq)]
enum Availability {
    #[default]
    New,
    Unavailable(Option<bool>),
    Promised,
}

#[derive(Default)]
struct Cursor {
    number: u64,
    status_due: bool,
    // Bytes already emitted since the first Begin, across resets.
    spent: u64,
    // Framed markers since the first Begin or most recent checked piece.
    markers: u64,
    // Spare bytes after reserving all emitted and projected pieces.
    room: u64,
    availability: Availability,
    phase: Phase,
    base: u64,
    offered: Option<Offered>,
    writing: Option<Writing>,
    // Membership after all fixed records, including any sealed corrections.
    sent: BTreeSet<Rc<[u8]>>,
    pending: Pending,
}

impl Cursor {
    fn restart(&mut self) {
        // An outstanding offer still precedes the boundary.
        self.phase = Phase::Begin;
        self.sent.clear();
        self.pending = Pending::default();
    }

    // Reserve the next coverage even if it has to carry End. A reset
    // or status can be followed by another marker, but never buys time.
    fn check_next(
        &self,
        settings: Settings,
        book: &Book,
        after: Option<&[u8]>,
    ) -> Result<(), Error> {
        let lower = after.map_or(Unbounded, Excluded);
        let bytes = book
            .range::<[u8], _>((lower, Unbounded))
            .next()
            .map_or_else(
                || settings.record_bytes(message::EMPTY_END),
                |(key, value)| {
                    message::piece_bytes(settings, key, Some(value)) + message::FINAL_EXTRA
                },
            );
        settings.check_idle(self.markers.saturating_add(bytes))
    }

    // #3533.2–3. Charge only the change in the projected transfer. Ahead
    // of the cursor it replaces a walk entry, behind it a correction.
    fn before_edit(
        &mut self,
        book: &Book,
        revision: u64,
        settings: Settings,
        key: &[u8],
        value: Option<&[u8]>,
    ) {
        let Phase::Walk { last, .. } = &self.phase else {
            return;
        };
        let ahead = last.as_ref().is_none_or(|k| key > k.as_ref());
        let put = |v: &[u8]| message::piece_bytes(settings, key, Some(v));
        let (old, cost) = if ahead {
            (book.get(key).map_or(0, |v| put(v)), value.map_or(0, put))
        } else {
            let prior = self
                .pending
                .entries
                .get(key)
                .map_or(0, |v| message::piece_bytes(settings, key, v.as_deref()));
            let next = if value.is_some() || self.sent.contains(key) {
                message::piece_bytes(settings, key, value)
            } else {
                0 // An unsent addition has cancelled.
            };
            (prior, next)
        };
        let available = self.room + old;
        // A deletion must not leave a previously sent piece without its
        // completion tick. Seal before it takes the last unread key.
        let lower = last.as_ref().map_or(Unbounded, Excluded);
        let suffix = book.range::<Rc<[u8]>, _>((lower, Unbounded));
        let last_unread =
            ahead && value.is_none() && last.is_some() && suffix.clone().nth(1).is_none();
        // Removing the next key can bring a larger one into this idle window.
        let mut unread = suffix;
        let fits = if self.markers == 0
            || (ahead && unread.next().is_some_and(|(k, _)| key > k.as_ref()))
        {
            // A smaller key must go first and will refresh idle.
            cost + message::FINAL_EXTRA <= settings.idle_limit()
        } else if ahead && value.is_none() {
            self.check_next(settings, book, Some(key)).is_ok()
        } else {
            // A correction can also go first if the walk seals here.
            self.markers.saturating_add(cost + message::FINAL_EXTRA) <= settings.idle_limit()
        };
        if cost <= available && fits && !last_unread {
            self.room = available - cost;
            return;
        }
        self.seal_walk(book, revision);
    }

    fn seal_walk(&mut self, book: &Book, revision: u64) {
        let Phase::Walk { begin, last, .. } = &self.phase else {
            return;
        };
        let lower = last.as_ref().map_or(Unbounded, Excluded);
        for (k, v) in book.range::<Rc<[u8]>, _>((lower, Unbounded)) {
            self.pending.record(k, Some(v), false, true);
        }
        self.seal(book, *begin, revision);
    }

    fn changed(&mut self, key: &Rc<[u8]>, value: Option<&Rc<[u8]>>) {
        match &self.phase {
            Phase::Begin | Phase::Walk { last: None, .. } => return,
            Phase::Walk {
                last: Some(last), ..
            } if key > last => return,
            _ => {}
        }
        // While a delta is being written, membership is split between
        // completed edits in sent and the still-frozen tail of that delta.
        let known = self
            .writing
            .as_ref()
            .and_then(|w| w.remaining.entries.get(key))
            .map_or_else(|| self.sent.contains(key), Option::is_some);
        if let Some(offer) = &mut self.offered {
            // Measure the whole base-to-current delta. The pending map
            // itself starts at the last fitting target, not at the base.
            let first = offer.delta.entries.get(key);
            if !offer.closed {
                let old = self
                    .pending
                    .entries
                    .get(key)
                    .or(first)
                    .map_or_else(Size::default, |v| Size::edit(key, v.as_deref(), known));
                let new = Size::edit(key, value.map(AsRef::as_ref), known);
                offer.projected.body = offer.projected.body - old.body + new.body;
                offer.projected.raw = offer.projected.raw - old.raw + new.raw;
            }
            self.pending
                .record(key, value, first.map_or(known, Option::is_some), false);
        } else {
            self.pending
                .record(key, value, known, matches!(self.phase, Phase::Walk { .. }));
        }
    }

    // #3533/189495. The first non-fitting cycle closes the offer for
    // good. Even a later shrink belongs to the collecting delta.
    fn commit(&mut self, revision: u64, settings: Settings) {
        if !matches!(self.phase, Phase::Live | Phase::Finish { .. }) {
            return;
        }
        if let Some(offer) = &mut self.offered
            && !offer.closed
        {
            if offer.projected.limits().is_ok_and(|size| {
                size.encoded <= offer.limits.encoded && size.decoded <= offer.limits.decoded
            }) {
                for (key, value) in std::mem::take(&mut self.pending).entries {
                    offer
                        .delta
                        .record(&key, value.as_ref(), self.sent.contains(&key), false);
                }
                offer.target = revision;
                return;
            }
            offer.closed = true;
        }
        if self.pending.entries.is_empty() {
            return;
        }
        let reserved = self.offered.as_ref().map_or(0, |o| o.limits.charge())
            + self.writing.as_ref().map_or(0, |w| w.reserved);
        if !self.pending.size.limits().is_ok_and(|size| {
            u64::from(size.encoded) <= settings.load_bytes
                && reserved + size.charge() <= u64::from(settings.delta_bytes)
        }) {
            self.restart();
        }
    }

    fn delta(&mut self, delta: Pending, target: u64) -> Change<Rc<[u8]>> {
        let base = std::mem::replace(&mut self.base, target);
        let pieces = delta
            .entries
            .into_iter()
            .map(|(key, value)| {
                if !matches!(self.phase, Phase::Live) {
                    // A reset already discarded this generation's membership.
                    return Piece { key, value };
                }
                if value.is_some() {
                    self.sent.insert(key.clone());
                } else {
                    self.sent.remove(&key);
                }
                Piece { key, value }
            })
            .collect();
        Change::Delta {
            base,
            target,
            pieces,
        }
    }

    fn seal(&mut self, book: &Book, begin: u64, revision: u64) {
        // Make space before applying additions to a full dictionary.
        let entries = &self.pending.entries;
        self.pending
            .turns
            .make_contiguous()
            .sort_by_key(|k| matches!(entries.get(k), Some(Some(_))));
        self.sent = book.keys().cloned().collect();
        self.phase = Phase::Finish {
            begin,
            revision,
            // Move the batch out, leaving an empty one for later writes.
            corrections: std::mem::take(&mut self.pending),
        };
    }

    fn next(
        &mut self,
        book: &Book,
        stale: bool,
        number: u64,
        revision: u64,
    ) -> Option<Change<Rc<[u8]>>> {
        match &mut self.phase {
            Phase::Begin => {
                self.phase = Phase::Walk {
                    begin: number,
                    remaining: book.len(),
                    last: None,
                };
                return Some(Change::Begin(stale));
            }
            Phase::Live => {
                if self.pending.entries.is_empty() {
                    return None;
                }
                let delta = std::mem::take(&mut self.pending);
                return Some(self.delta(delta, revision));
            }
            _ => {}
        }
        let mut piece = None;
        if let Phase::Walk {
            begin,
            remaining,
            last,
        } = &mut self.phase
        {
            let lower = last.as_ref().map_or(Unbounded, Excluded);
            let mut ahead = book.range::<Rc<[u8]>, _>((lower, Unbounded)).peekable();
            if *remaining > 0
                && let Some((key, value)) = ahead.next()
            {
                *remaining -= 1;
                self.sent.insert(key.clone());
                let current = Piece {
                    key: key.clone(),
                    value: Some(value.clone()),
                };
                if *remaining > 0 && ahead.peek().is_some() {
                    *last = Some(key.clone());
                    return Some(Change::Piece(current));
                }
                piece = Some(current);
            }

            // #3533.2. Seal at this poll. An increasing tail cannot extend
            // the walk. Include its values at the same cut as corrections.
            for (key, value) in ahead {
                self.pending.record(key, Some(value), false, true);
            }
            let begin = *begin;
            self.seal(book, begin, revision);
        }
        let Phase::Finish {
            begin,
            revision,
            corrections,
        } = &mut self.phase
        else {
            return None;
        };
        let last = piece.or_else(|| corrections.take(0));
        if !corrections.turns.is_empty() {
            return last.map(Change::Piece);
        }
        let end = Change::End {
            begin: *begin,
            revision: *revision,
            last,
        };
        self.base = *revision;
        self.phase = Phase::Live;
        Some(end)
    }
}

// #3533.1. The bound concerns retained state even when nobody polls.
#[cfg(test)]
mod tests {
    use super::*;

    // #3533/189495, hgl_std#134 §4. Inspect the encoder's remaining
    // work at each rotation, independently of the returned block length.
    #[test]
    fn encoding_stops_at_each_rotation() {
        let now = Time::default();
        let mut source = Publisher::new(Settings {
            keys: 10_000,
            ..Settings::default()
        });
        source.subscribe(now, 1).unwrap();
        while source.poll(1).unwrap().is_some() {}
        for key in 0..10_000_u16 {
            source.change(now, &key.to_be_bytes(), Some(b"x")).unwrap();
        }
        source.offer(1).unwrap().unwrap();
        let mut encoded = 0;
        while encoded < 120_037 {
            let block = source.poll_block(1, 16_384).unwrap();
            assert_eq!(block.offset, encoded);
            assert_eq!(block.total, 120_037);
            encoded = (encoded + 16_384).min(block.total);
            assert_eq!(block.offset + block.bytes.len(), encoded);
            let writing = &source.readers[&1].writing;
            if encoded == block.total {
                assert!(writing.is_none());
            } else {
                let writer = writing.as_ref().unwrap();
                let body = encoded - message::DELTA_HEADER;
                assert_eq!(writer.remaining.entries.len(), 10_000 - body / 12);
                assert_eq!(writer.piece_offset, body % 12);
            }
        }
    }

    #[test]
    fn pending_keys_stay_in_the_union_during_churn() {
        let now = Time::default();
        let mut source = Publisher::new(Settings {
            keys: 2,
            ..Settings::default()
        });
        source.subscribe(now, 1).unwrap();
        source.change(now, b"a", Some(b"old")).unwrap();
        source.change(now, b"b", Some(b"first")).unwrap();
        while source.poll(1).unwrap().is_some() {}
        source.change(now, b"a", None).unwrap();
        for i in 0..10_000_u32 {
            let key = i.to_be_bytes();
            source.change(now, &key, Some(&key)).unwrap();
            source.change(now, b"b", Some(&key)).unwrap();
            let c = &source.readers[&1];
            assert_eq!(c.pending.entries.len(), 3);
            assert!(c.pending.turns.is_empty());
            for (key, value) in &c.pending.entries {
                assert_eq!(value.as_ref(), source.book.get(key));
                assert!(value.is_some() || c.sent.contains(key));
            }
            source.change(now, &key, None).unwrap();
        }
        let c = &source.readers[&1];
        assert_eq!(c.pending.entries.len(), 2);
        assert!(c.pending.turns.is_empty());
    }
}
