//! The shared book and the independent position of each reader (#3533.1–2).

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound::{Excluded, Unbounded};
use std::rc::Rc;

use super::message::{Change, Header};
use super::{Book, Settings};
use crate::{Error, Time};

/// One dictionary and its bounded set of downstream readers.
pub struct Publisher {
    pub(super) book: Book,
    pub(super) ready: bool,
    stale: bool,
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
            stale: false,
            settings,
            readers: BTreeMap::new(),
        }
    }

    /// Open a distinct binding. The first poll reports publisher freshness.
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
    /// An entry or the resulting dictionary would exceed its limit.
    pub fn change(&mut self, _now: Time, key: &[u8], value: Option<&[u8]>) -> Result<(), Error> {
        self.settings
            .check_size(key.len().saturating_add(value.map_or(0, <[u8]>::len)))?;
        let key = if let Some(value) = value {
            self.settings.check_key(&self.book, key)?;
            let key: Rc<[u8]> = key.into();
            self.book.insert(key.clone(), value.into());
            key
        } else if let Some((key, _)) = self.book.remove_entry(key) {
            key
        } else {
            return Ok(());
        };
        for cursor in self.readers.values_mut() {
            cursor.changed(&key, value.is_some());
        }
        Ok(())
    }

    /// Report loss immediately. Recovery starts a fresh image even if equal.
    pub fn set_stale(&mut self, now: Time, stale: bool) {
        if self.stale == stale {
            return;
        }
        self.stale = stale;
        if stale {
            for cursor in self.readers.values_mut() {
                cursor.status_due = true;
            }
        } else {
            self.reload(now);
        }
    }

    /// Start a new full load for each reader, abandoning any unfinished walk.
    pub fn reload(&mut self, _now: Time) {
        for cursor in self.readers.values_mut() {
            cursor.phase = Phase::Begin(false);
        }
    }

    /// A complete upstream image is now available (#3533.4).
    pub(super) fn replace(&mut self, book: Book, stale: bool) {
        self.ready = true;
        self.book = book;
        self.stale = stale;
        for cursor in self.readers.values_mut() {
            let reuse = matches!(cursor.phase, Phase::Live | Phase::Begin(true));
            cursor.phase = Phase::Begin(reuse);
        }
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
        let change = if cursor.number == 0 || cursor.status_due {
            let stale = cursor.status_due || self.stale;
            cursor.status_due = false;
            Change::Status(stale)
        } else if self.ready {
            let Some(change) = cursor.next(&self.book, self.stale) else {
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

enum Phase {
    Begin(bool), // Can this reader reuse its previous complete book?
    Walk(Option<Rc<[u8]>>),
    CatchUp,
    Live,
}

impl Default for Phase {
    fn default() -> Self {
        Self::Begin(false)
    }
}

#[derive(Default)]
struct Cursor {
    number: u64,
    status_due: bool,
    phase: Phase,
    sent: Book,
    puts: BTreeSet<Rc<[u8]>>,
    removes: BTreeSet<Rc<[u8]>>,
}

impl Cursor {
    fn changed(&mut self, key: &Rc<[u8]>, present: bool) {
        match &self.phase {
            Phase::Begin(_) | Phase::Walk(None) => return,
            Phase::Walk(Some(last)) if key > last => return,
            _ => {}
        }
        if present {
            self.removes.remove(key);
            self.puts.insert(key.clone());
        } else {
            self.puts.remove(key);
            // An addition that never left this process cancels completely.
            if self.sent.contains_key(key) {
                self.removes.insert(key.clone());
            }
        }
    }

    fn begin(&mut self, book: &Book, reuse: bool) {
        self.puts.clear();
        self.removes.clear();
        if reuse {
            for key in self.sent.keys() {
                if !book.contains_key(key) {
                    self.removes.insert(key.clone());
                }
            }
            for (key, value) in book {
                if self.sent.get(key) != Some(value) {
                    self.puts.insert(key.clone());
                }
            }
            self.phase = Phase::CatchUp;
        } else {
            self.sent.clear();
            self.phase = Phase::Walk(None);
        }
    }

    fn next<'a>(&mut self, book: &'a Book, stale: bool) -> Option<Change<'a>> {
        if let Phase::Begin(reuse) = self.phase {
            self.begin(book, reuse);
            return Some(Change::Begin { stale, reuse });
        }
        // Retire old keys before sending new ones so even a full receiver fits.
        if let Some(key) = self.removes.pop_first() {
            self.sent.remove(&key);
            return Some(Change::Remove(key));
        }
        if let Phase::Walk(last) = &mut self.phase {
            let lower = last.as_ref().map_or(Unbounded, Excluded);
            if let Some((key, value)) = book.range::<Rc<[u8]>, _>((lower, Unbounded)).next() {
                *last = Some(key.clone());
                self.sent.insert(key.clone(), value.clone());
                return Some(Change::Put(key, value));
            }
            self.phase = Phase::CatchUp;
        }
        if let Some(key) = self.puts.pop_first() {
            let (key, value) = book.get_key_value(&key)?;
            self.sent.insert(key.clone(), value.clone());
            return Some(Change::Put(key, value));
        }
        if matches!(self.phase, Phase::CatchUp) {
            self.phase = Phase::Live;
            return Some(Change::End);
        }
        None
    }
}
