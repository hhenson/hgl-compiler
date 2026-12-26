//! The shared book and the independent position of each reader (#3533.1–2).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::Bound::{Excluded, Unbounded};
use std::rc::Rc;

use super::message::{self, Change, Header, Piece};
use super::{Book, Settings};
use crate::{Error, Time};

/// Space for one post-End edit, held until the next write on this binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    /// Maximum image record length, before carrier framing.
    pub encoded: u32,
    /// Maximum raw key and value bytes. The image decoder borrows both.
    pub decoded: u32,
}

impl Offer {
    fn new(bytes: usize, put: bool) -> Result<Self, Error> {
        let header = if put {
            message::PUT_HEADER
        } else {
            message::REMOVE_HEADER
        };
        let encoded = bytes as u64 + header as u64;
        Ok(Self {
            encoded: encoded.try_into().map_err(|_| Error::TooLong {
                asked: encoded,
                limit: u32::MAX.into(),
            })?,
            decoded: bytes as u32,
        })
    }

    fn fits(self, key: &[u8], value: Option<&[u8]>) -> bool {
        let bytes = key.len() + value.map_or(0, <[u8]>::len);
        Self::new(bytes, value.is_some())
            .is_ok_and(|size| size.encoded <= self.encoded && size.decoded <= self.decoded)
    }
}

struct Offered {
    limits: Offer,
    // An existing key keeps its last fitting edit. For a new key we
    // reserve a whole entry and can choose the oldest survivor at grant.
    piece: Option<Piece<Rc<[u8]>>>,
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
        settings.charge(total, settings.record_bytes(message::EMPTY_END))?;
        total = settings.charge(total, message::FINAL_EXTRA)?;
        for (key, value) in book {
            total = settings.charge(total, message::piece_bytes(settings, key, Some(value)))?;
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
                    || !cursor.pending.turns.is_empty()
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
        if cursor.status_due || !matches!(cursor.phase, Phase::Live) {
            return Ok(None);
        }
        let Some(at) = cursor.pending.next_live(&cursor.sent, self.settings.keys) else {
            return Ok(None);
        };
        if cursor.number == u64::MAX {
            return Err(Error::Unexpected("image sequence exhausted"));
        }
        let (key, value) = cursor
            .pending
            .turns
            .get(at)
            .and_then(|key| cursor.pending.entries.get_key_value(key))
            .ok_or(Error::Unexpected("missing image turn"))?;
        let offered = if cursor.sent.contains(key) {
            let bytes = key.len() + value.as_ref().map_or(0, |v| v.len());
            let limits = Offer::new(bytes, value.is_some())?;
            Offered {
                limits,
                piece: cursor.pending.send(at, &mut cursor.sent),
            }
        } else {
            Offered {
                limits: Offer::new(self.settings.entry_bytes as usize, true)?,
                piece: None,
            }
        };
        let limits = offered.limits;
        cursor.offered = Some(offered);
        Ok(Some(limits))
    }

    /// Take one marker or one immutable entry when this binding has room.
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

        let number = cursor
            .number
            .checked_add(1)
            .ok_or(Error::Unexpected("image sequence exhausted"))?;
        let change = if let Some(offered) = cursor.offered.take() {
            // A reset has already saved the old turn, even on a cold relay.
            let piece = offered
                .piece
                .or_else(|| cursor.pending.send(0, &mut cursor.sent));
            piece.map_or(Change::Empty, Change::Piece)
        } else if !self.ready && cursor.availability != Availability::Promised {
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
            let Some(change) = cursor.next(
                &self.book,
                self.stale,
                number,
                self.revision,
                self.settings.keys,
            ) else {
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

/// A rewrite keeps its turn. A cancelled addition also gives up its turn,
/// so churn cannot leave an unbounded queue of obsolete keys.
#[derive(Default)]
struct Pending {
    entries: BTreeMap<Rc<[u8]>, Option<Rc<[u8]>>>,
    turns: VecDeque<Rc<[u8]>>,
}

impl Pending {
    fn discard(&mut self, key: &Rc<[u8]>) {
        if self.entries.remove(key).is_some() {
            self.turns.retain(|k| k != key);
        }
    }

    fn record(&mut self, key: &Rc<[u8]>, value: Option<&Rc<[u8]>>, known: bool) {
        if !known && value.is_none() {
            self.discard(key);
        } else if self.entries.insert(key.clone(), value.cloned()).is_none() {
            self.turns.push_back(key.clone());
        }
    }

    fn take(&mut self, at: usize) -> Option<Piece<Rc<[u8]>>> {
        let key = self.turns.remove(at)?;
        let value = self.entries.remove(&key)?;
        Some(Piece { key, value })
    }

    fn next_live(&self, sent: &BTreeSet<Rc<[u8]>>, limit: usize) -> Option<usize> {
        // An addition can need a slot held by a retiring key. Let one
        // removal go first, keeping the addition at the head of the queue.
        let first = self.turns.front()?;
        if sent.len() == limit && !sent.contains(first) {
            self.turns
                .iter()
                .position(|k| matches!(self.entries.get(k), Some(None)))
        } else {
            Some(0)
        }
    }

    fn send(&mut self, at: usize, sent: &mut BTreeSet<Rc<[u8]>>) -> Option<Piece<Rc<[u8]>>> {
        let piece = self.take(at)?;
        if piece.value.is_some() {
            sent.insert(piece.key.clone());
        } else {
            sent.remove(&piece.key);
        }
        Some(piece)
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
    // Spare bytes after reserving all emitted and projected pieces.
    room: u64,
    availability: Availability,
    phase: Phase,
    offered: Option<Offered>,
    // Membership after all fixed records, including any sealed corrections.
    sent: BTreeSet<Rc<[u8]>>,
    pending: Pending,
}

impl Cursor {
    fn restart(&mut self) {
        // The accepted turn precedes the boundary. Do not merge a later
        // generation or freshness change into its grant.
        if let Some(offered) = &mut self.offered
            && offered.piece.is_none()
        {
            offered.piece = self.pending.take(0);
        }
        self.phase = Phase::Begin;
        self.sent.clear();
        self.pending = Pending::default();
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
        let Phase::Walk { begin, last, .. } = &self.phase else {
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
        let mut suffix = book.range::<Rc<[u8]>, _>((lower, Unbounded));
        let last_unread =
            ahead && value.is_none() && last.is_some() && suffix.clone().nth(1).is_none();
        if cost <= available && !last_unread {
            self.room = available - cost;
            return;
        }
        for (k, v) in &mut suffix {
            self.pending.record(k, Some(v), false);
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
        // #3533, hgl_std#134 review 14313. A larger replacement waits
        // behind the offer. If it shrinks again, fold it back into this turn.
        if let Some(offered) = &mut self.offered
            && let Some(piece) = &mut offered.piece
            && piece.key == *key
            && offered.limits.fits(key, value.map(AsRef::as_ref))
        {
            piece.value = value.cloned();
            if value.is_some() {
                self.sent.insert(key.clone());
            } else {
                self.sent.remove(key);
            }
            self.pending.discard(key);
            return;
        }
        self.pending.record(key, value, self.sent.contains(key));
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
        limit: usize,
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
                let at = self.pending.next_live(&self.sent, limit)?;
                return self.pending.send(at, &mut self.sent).map(Change::Piece);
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
                self.pending.record(key, Some(value), false);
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
        self.phase = Phase::Live;
        Some(end)
    }
}

// #3533.1. The bound concerns retained state even when nobody polls.
#[cfg(test)]
mod tests {
    use super::*;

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
            assert_eq!(c.pending.turns.len(), 3);
            for (key, value) in &c.pending.entries {
                assert_eq!(value.as_ref(), source.book.get(key));
                assert!(value.is_some() || c.sent.contains(key));
            }
            source.change(now, &key, None).unwrap();
        }
        let c = &source.readers[&1];
        assert_eq!(c.pending.entries.len(), 2);
        assert_eq!(c.pending.turns.len(), 2);
    }
}
