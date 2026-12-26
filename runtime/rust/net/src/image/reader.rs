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
    /// Publisher freshness, also reported before the first Begin. True means stale.
    Status(bool),
    /// The raw dictionary has been emptied. Each returning entry is new.
    Begin,
    /// A single entry has changed.
    Change(Edit),
    /// The final edit, if any, and completion are visible together.
    End(Option<Edit>),
}

struct Load {
    begin: u64,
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
    needs_begin: bool,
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
            needs_begin: true,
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
    /// Already connected or an old binding number.
    pub fn connect(&mut self, _now: Time, binding: u64) -> Result<(), Error> {
        if self.connected || self.binding.is_some_and(|old| binding <= old) {
            return Err(Error::Unexpected("image connection"));
        }
        self.connected = true;
        self.binding = Some(binding);
        self.number = 0;
        self.end_revision = None;
        Ok(())
    }

    /// Retire the binding. An interrupted load stays incomplete.
    pub fn lost(&mut self, now: Time) {
        self.connected = false;
        self.load = None;
        self.needs_begin = true;
        self.stale = true;
        self.cache.set_stale(now, true);
    }

    /// The earlier of the idle and total load deadlines.
    #[must_use]
    pub fn deadline(&self) -> Option<Time> {
        self.load
            .as_ref()
            .map(|load| load.idle.min(load.end))
            .filter(|_| self.connected)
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
        if self.number == 0 && !matches!(change, Change::Status(_)) {
            return Err(Error::Unexpected("missing image status"));
        }
        let event = match change {
            Change::Status(stale) => {
                self.cache.known = true;
                if stale {
                    self.stale = true;
                    self.cache.set_stale(now, true);
                }
                Event::Status(stale)
            }
            Change::Begin(stale) => {
                self.begin(now, stale, header.number)?;
                Event::Begin
            }
            Change::Piece(piece) => Event::Change(self.change(now, piece)?),
            Change::End {
                begin,
                revision,
                last,
            } => {
                let load = self.load.take().ok_or(Error::Unexpected("image end"))?;
                if begin != load.begin || self.end_revision.is_some_and(|old| revision < old) {
                    return Err(Error::Unexpected("image end"));
                }
                let edit = last.map(|piece| self.change(now, piece)).transpose()?;
                self.end_revision = Some(revision);
                self.cache.finish(self.stale);
                Event::End(edit)
            }
        };
        self.number = header.number;
        Ok(Some(event))
    }

    fn begin(&mut self, now: Time, stale: bool, begin: u64) -> Result<(), Error> {
        let mut idle = now.after(self.settings.idle);
        let mut end = now.after(self.settings.load);
        let mut resets = 0;
        if let Some(load) = self.load.take() {
            resets = load.resets.saturating_add(1);
            if resets >= self.settings.resets {
                return Err(Error::Unexpected("too many image resets"));
            }
            idle = load.idle;
            end = load.end;
        }
        self.cache.begin(now, stale)?;
        self.needs_begin = false;
        self.load = Some(Load {
            begin,
            idle,
            end,
            resets,
        });
        self.stale = stale;
        Ok(())
    }

    fn change(&mut self, now: Time, Piece { key, value }: Piece<&[u8]>) -> Result<Edit, Error> {
        if self.needs_begin {
            return Err(Error::Unexpected("missing image begin"));
        }
        if value.is_none() && !self.cache.book.contains_key(key) {
            return Err(Error::Unexpected("missing image key"));
        }
        self.cache.change(now, key, value)?;
        if let Some(load) = &mut self.load {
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
