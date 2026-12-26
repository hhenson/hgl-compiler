//! The shared book and the independent position of each reader (#3533.1–2).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::Bound::{Excluded, Unbounded};
use std::rc::Rc;

use super::message::{Change, Header, Piece};
use super::{Book, Settings};
use crate::{Error, Time};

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
    /// Refuses duplicate bindings and readers beyond the configured count.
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
        self.readers.insert(binding, Cursor::default());
        Ok(())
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
        let revision = self.next_revision()?;
        let key = if let Some(value) = value {
            self.settings.check_key(&self.book, key)?;
            let key: Rc<[u8]> = key.into();
            self.book.insert(key.clone(), value.into());
            key
        } else if let Some(key) = self.remove(key) {
            key
        } else {
            return Ok(());
        };
        self.revision = revision;
        let value = self.book.get(&key);
        for cursor in self.readers.values_mut() {
            cursor.changed(&key, value);
        }
        Ok(())
    }

    fn remove(&mut self, key: &[u8]) -> Option<Rc<[u8]>> {
        // #3533.2–3. Only the greatest key can be the entire unread suffix.
        // Seal before its removal for readers that have seen a piece.
        let mut tail = self.book.iter().rev();
        let (end, value) = tail.next()?;
        if end.as_ref() == key {
            let previous = tail.next().map(|(key, _)| key);
            for cursor in self.readers.values_mut() {
                if let Phase::Walk {
                    begin,
                    last: Some(last),
                    ..
                } = &cursor.phase
                    && last < end
                    && previous.is_none_or(|key| key <= last)
                {
                    cursor.pending.record(end, Some(value), false);
                    cursor.seal(&self.book, *begin, self.revision);
                }
            }
        }
        self.book.remove_entry(key).map(|(key, _)| key)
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
                if !cursor.pending.turns.is_empty() || matches!(cursor.phase, Phase::Finish { .. })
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
    pub(super) fn begin(&mut self, now: Time, stale: bool) -> Result<(), Error> {
        self.revision = self.next_revision()?;
        self.book.clear();
        self.ready = false;
        self.reload(now);
        if stale {
            self.set_stale(now, true);
        }
        Ok(())
    }

    /// Only a complete upstream image can start a downstream walk (#3533.4).
    pub(super) fn finish(&mut self, stale: bool) {
        self.ready = true;
        self.stale = stale;
    }

    /// Take one marker or one immutable entry when this binding has room.
    ///
    /// # Errors
    /// Unknown binding or exhausted message numbers. Reopen on a new binding.
    pub fn poll(&mut self, binding: u64) -> Result<Option<Vec<u8>>, Error> {
        let cursor = self
            .readers
            .get_mut(&binding)
            .ok_or(Error::Unexpected("image binding"))?;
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
        cursor.number = number;
        Ok(Some(Header { binding, number }.encode(change)))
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
    fn record(&mut self, key: &Rc<[u8]>, value: Option<&Rc<[u8]>>, known: bool) {
        if !known && value.is_none() {
            if self.entries.remove(key).is_some() {
                self.turns.retain(|k| k != key);
            }
        } else if self.entries.insert(key.clone(), value.cloned()).is_none() {
            self.turns.push_back(key.clone());
        }
    }

    fn take(&mut self, at: usize) -> Option<Piece<Rc<[u8]>>> {
        let key = self.turns.remove(at)?;
        let value = self.entries.remove(&key)?;
        Some(Piece { key, value })
    }

    fn live(&mut self, sent: &mut BTreeSet<Rc<[u8]>>, limit: usize) -> Option<Piece<Rc<[u8]>>> {
        // An addition can need a slot held by a retiring key. Let one
        // removal go first, keeping the addition at the head of the queue.
        let at = if sent.len() == limit && !sent.contains(self.turns.front()?) {
            self.turns
                .iter()
                .position(|k| matches!(self.entries.get(k), Some(None)))?
        } else {
            0
        };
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
    availability: Availability,
    phase: Phase,
    // Membership after all fixed records, including any sealed corrections.
    sent: BTreeSet<Rc<[u8]>>,
    pending: Pending,
}

impl Cursor {
    fn restart(&mut self) {
        self.phase = Phase::Begin;
        self.sent.clear();
        self.pending = Pending::default();
    }

    fn changed(&mut self, key: &Rc<[u8]>, value: Option<&Rc<[u8]>>) {
        match &self.phase {
            Phase::Begin | Phase::Walk { last: None, .. } => return,
            Phase::Walk {
                last: Some(last), ..
            } if key > last => return,
            _ => {}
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
            Phase::Live => return self.pending.live(&mut self.sent, limit).map(Change::Piece),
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
