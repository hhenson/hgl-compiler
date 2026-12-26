//! Receive one publisher and optionally relay complete images (#3533.3–5).

use std::rc::Rc;

use super::message::{Change, Header, Piece};
use super::{Book, Publisher, Settings};
use crate::{Error, Time};

/// One affected key. Equal replacements are visible as puts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    /// Read the new whole value from [`Reader::value`].
    Put(Rc<[u8]>),
    /// The key is no longer present.
    Remove(Rc<[u8]>),
}

/// One checked step, visible before the owner supplies the next record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// No image is available. The upstream stale flag may still be unknown.
    Unavailable(Option<bool>),
    /// Publisher freshness, also reported before the first Begin. True means stale.
    Status(bool),
    /// The raw dictionary has been emptied. Each returning entry is new.
    Begin,
    /// A single entry has changed.
    Change(Edit),
    /// The final edit, if any, and completion are visible together.
    End(Option<Edit>),
}

/// Before the first Begin, only explicit unavailability suspends the timer.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Start {
    Awaiting(Time),
    Unavailable,
    Started,
}

struct Load {
    begin: u64,
    pieces: u64,
    bytes: u64,
    resets: u32,
    idle: Time,
    end: Time,
}

/// Starts connecting. The flags describe the upstream subscription. The
/// optional downstream readers are independent, including during recovery.
pub struct Reader {
    settings: Settings,
    binding: Option<u64>,
    connected: bool,
    stale: bool,
    number: u64,
    start: Start,
    minimum_revision: u64,
    // Evidence from earlier loads on this binding, never exposed as raw output.
    unseen: Book,
    end_revision: Option<u64>,
    load: Option<Load>,
    cache: Publisher,
}

impl Reader {
    /// Wait for the first binding, without an image.
    #[must_use]
    pub fn new(settings: Settings) -> Self {
        let mut cache = Publisher::new(settings);
        cache.ready = false;
        cache.known = false;
        Self {
            settings,
            binding: None,
            connected: false,
            stale: false,
            number: 0,
            start: Start::Unavailable,
            minimum_revision: 0,
            unseen: Book::new(),
            end_revision: None,
            load: None,
            cache,
        }
    }

    /// Whether the binding is up, independently of the publisher's freshness.
    #[must_use]
    pub fn connected(&self) -> bool {
        self.connected
    }

    /// Whether the copy may be out of date.
    #[must_use]
    pub fn stale(&self) -> bool {
        self.stale
    }

    /// True until End, including after an interrupted load.
    #[must_use]
    pub fn initialising(&self) -> bool {
        !self.cache.ready
    }

    /// Raw value, empty at Begin and populated one record at a time.
    #[must_use]
    pub fn value(&self) -> &Book {
        &self.cache.book
    }

    /// The current value only when complete. See [`LastComplete`] for a held view.
    #[must_use]
    pub fn complete(&self) -> Option<&Book> {
        self.cache.ready.then_some(self.value())
    }

    /// The revision sealed by the last End on this binding. Live updates
    /// follow that cut without changing the recorded revision.
    #[must_use]
    pub fn end_revision(&self) -> Option<u64> {
        self.end_revision
    }

    /// Accept a fresh upstream binding.
    ///
    /// # Errors
    /// Already connected, an old binding number or an invalid transfer rate.
    pub fn connect(&mut self, now: Time, binding: u64) -> Result<(), Error> {
        if self.connected || self.binding.is_some_and(|old| binding <= old) {
            return Err(Error::Unexpected("image connection"));
        }
        self.settings.load_time()?;
        self.connected = true;
        self.binding = Some(binding);
        self.number = 0;
        self.end_revision = None;
        self.minimum_revision = 0;
        self.start = Start::Awaiting(now.after(self.settings.begin));
        Ok(())
    }

    /// Retire the binding. An interrupted load stays incomplete.
    pub fn lost(&mut self, now: Time) {
        self.connected = false;
        self.unseen.clear();
        self.load = None;
        self.start = Start::Unavailable;
        self.stale = true;
        self.cache.set_stale(now, true);
    }

    /// When the first Begin, next piece or completed image is due.
    #[must_use]
    pub fn deadline(&self) -> Option<Time> {
        match self.start {
            Start::Awaiting(deadline) => Some(deadline),
            Start::Unavailable => None,
            Start::Started => self.load.as_ref().map(|load| load.idle.min(load.end)),
        }
    }

    /// Check the load against the supplied clock.
    ///
    /// # Errors
    /// Expiry retires the binding and signals the need to reconnect.
    pub fn tick(&mut self, now: Time) -> Result<(), Error> {
        if self.deadline().is_some_and(|deadline| now >= deadline) {
            self.lost(now);
            return Err(Error::Unexpected("image timeout"));
        }
        Ok(())
    }

    /// Apply one complete message. Repeats and retired traffic give `None`.
    ///
    /// # Errors
    /// Malformed data, a gap, timeout or excessive resets retire this binding.
    pub fn receive(&mut self, now: Time, bytes: &[u8]) -> Result<Option<Event>, Error> {
        if !self.connected {
            return Ok(None);
        }
        self.tick(now)?;
        let result = self.accept(now, bytes);
        if result.is_err() {
            self.lost(now);
        }
        result
    }

    fn accept(&mut self, now: Time, mut bytes: &[u8]) -> Result<Option<Event>, Error> {
        let cost = self.settings.record_bytes(bytes.len());
        let Some(header) = Header::read(&mut bytes, self.binding)? else {
            return Ok(None);
        };
        if header.number == 0 {
            return Err(Error::Malformed("image sequence"));
        }
        if header.number <= self.number {
            return Ok(None);
        }
        // Strictly greater above, so the difference cannot underflow.
        if header.number - self.number != 1 {
            return Err(Error::Unexpected("image gap"));
        }
        let change = Change::read(bytes, self.settings)?;
        if let Some(load) = &mut self.load {
            load.bytes = self.settings.charge(load.bytes, cost)?;
        }
        if (self.number == 0 || self.start == Start::Unavailable)
            && !matches!(change, Change::Status(_) | Change::Unavailable(_))
        {
            return Err(Error::Unexpected("missing image status"));
        }
        let event = match change {
            Change::Unavailable(stale) => {
                // A late withdrawal cannot cancel an outstanding promise.
                if self.number != 0 && self.start != Start::Unavailable {
                    return Err(Error::Unexpected("image unavailable"));
                }
                self.start = Start::Unavailable;
                if let Some(stale) = stale {
                    self.status(now, stale);
                }
                Event::Unavailable(stale)
            }
            Change::Status(stale) => {
                // A fresh Status promises the first Begin. Once started,
                // only a fresh Begin can restore a stale image (#3533.3).
                if !stale && self.start == Start::Started {
                    return Err(Error::Unexpected("fresh image status"));
                }
                if self.start == Start::Unavailable {
                    self.start = Start::Awaiting(now.after(self.settings.begin));
                }
                self.status(now, stale);
                Event::Status(stale)
            }
            Change::Begin(stale) => {
                self.begin(now, stale, header.number, cost)?;
                Event::Begin
            }
            Change::Piece(piece) => Event::Change(self.change(now, piece)?),
            Change::End {
                begin,
                revision,
                last,
            } => {
                let load = self.load.as_ref().ok_or(Error::Unexpected("image end"))?;
                if begin != load.begin || (last.is_none() && load.pieces != 0) {
                    return Err(Error::Unexpected("image end"));
                }
                // Every old key still unseen after the final piece was
                // removed. Prove those edits before exposing the last one.
                let mut floor = self.minimum_revision;
                let mut missing = self.unseen.len() as u64;
                if let Some(piece) = &last {
                    floor = self.after_piece(piece)?;
                    missing -= u64::from(self.unseen.contains_key(piece.key));
                }
                if revision < floor || revision - floor < missing {
                    return Err(Error::Unexpected("image end"));
                }
                let edit = last.map(|piece| self.change(now, piece)).transpose()?;
                self.load = None;
                self.unseen.clear();
                self.end_revision = Some(revision);
                self.minimum_revision = revision;
                self.cache.finish(self.stale);
                Event::End(edit)
            }
        };
        self.number = header.number;
        Ok(Some(event))
    }

    fn status(&mut self, now: Time, stale: bool) {
        self.cache.known = true;
        if stale {
            self.stale = true;
            self.cache.set_stale(now, true);
        }
    }

    fn begin(&mut self, now: Time, stale: bool, begin: u64, cost: u64) -> Result<(), Error> {
        let mut idle = now.after(self.settings.idle);
        let mut end = now.after(self.settings.load_time()?);
        let mut bytes = self.settings.charge(0, cost)?;
        let mut resets = 0;
        if let Some(load) = self.load.take() {
            resets = load.resets.saturating_add(1);
            if resets >= self.settings.resets {
                return Err(Error::Unexpected("too many image resets"));
            }
            idle = load.idle;
            end = load.end;
            bytes = load.bytes;
        }
        let mut previous = self.cache.begin(now, stale)?;
        if self.start == Start::Started {
            self.unseen.append(&mut previous);
        }
        self.start = Start::Started;
        self.load = Some(Load {
            begin,
            pieces: 0,
            bytes,
            idle,
            end,
            resets,
        });
        self.stale = stale;
        Ok(())
    }

    fn after_piece(&self, piece: &Piece<&[u8]>) -> Result<u64, Error> {
        // Each old key may return unchanged once per reload. A live edit,
        // a correction or a new or different entry always costs a revision.
        if self.load.is_some()
            && self
                .unseen
                .get(piece.key)
                .is_some_and(|old| Some(old.as_ref()) == piece.value)
        {
            return Ok(self.minimum_revision);
        }
        self.minimum_revision
            .checked_add(1)
            .ok_or(Error::Unexpected("image revision overflow"))
    }

    fn change(&mut self, now: Time, piece: Piece<&[u8]>) -> Result<Edit, Error> {
        let Piece { key, value } = piece;
        if self.start != Start::Started {
            return Err(Error::Unexpected("missing image begin"));
        }
        if value.is_none() && !self.cache.book.contains_key(key) {
            return Err(Error::Unexpected("missing image key"));
        }
        let floor = self.after_piece(&piece)?;
        self.cache.change(now, key, value)?;
        self.minimum_revision = floor;
        self.unseen.remove(key);
        if let Some(load) = &mut self.load {
            // Bounded by the consecutive message number after Begin.
            load.pieces += 1;
            load.idle = now.after(self.settings.idle);
        }
        Ok(if value.is_some() {
            Edit::Put(key.into())
        } else {
            Edit::Remove(key.into())
        })
    }

    /// Attach a downstream reader. With no complete image, it waits for one.
    ///
    /// # Errors
    /// See [`Publisher::subscribe`].
    pub fn subscribe(&mut self, now: Time, binding: u64) -> Result<(), Error> {
        self.cache.subscribe(now, binding)
    }

    /// Drop one downstream reader without disturbing the others.
    pub fn unsubscribe(&mut self, now: Time, binding: u64) {
        self.cache.unsubscribe(now, binding);
    }

    /// Take one downstream message from the complete cache.
    ///
    /// # Errors
    /// See [`Publisher::poll`].
    pub fn poll(&mut self, binding: u64) -> Result<Option<Vec<u8>>, Error> {
        self.cache.poll(binding)
    }
}

/// Optional screen view (hgl_std#127, #3533.3). Observe after each event.
/// The reader's flags still apply, including while this view holds old data.
#[derive(Default)]
pub struct LastComplete(Option<Book>);

impl LastComplete {
    /// Follow completed values and live changes. Across a reload, hold the
    /// last complete dictionary. The copy shares all key and value bytes.
    pub fn observe(&mut self, reader: &Reader) -> Option<&Book> {
        if let Some(book) = reader.complete() {
            self.0 = Some(book.clone());
        }
        self.0.as_ref()
    }
}
