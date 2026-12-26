//! Receive one publisher and optionally serve its last complete image (#3533.3–5).

use super::message::{Change, Header};
use super::{Book, Publisher, Settings};
use crate::{Error, Time};

/// One checked step, visible before the owner supplies the next record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Publisher freshness, also reported before the first Begin. True means stale.
    Status(bool),
    /// Invalidate raw output. The previous complete image is still readable.
    Begin,
    /// A whole value was supplied.
    Put,
    /// One key was removed.
    Remove,
    /// The staged book became the complete image.
    End,
}

struct Load {
    staged: Book,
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
    incomplete: bool,
    load: Option<Load>,
    cache: Publisher,
}

impl Reader {
    /// Wait for the first binding, without an image.
    #[must_use]
    pub fn new(settings: Settings) -> Self {
        let mut cache = Publisher::new(settings);
        cache.ready = false;
        Self {
            settings,
            binding: None,
            connected: false,
            stale: false,
            number: 0,
            needs_begin: true,
            incomplete: true,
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
        self.incomplete
    }

    /// The last complete image, held across loss and replaced only at End.
    #[must_use]
    pub fn complete(&self) -> Option<&Book> {
        self.cache.ready.then_some(&self.cache.book)
    }

    /// The incomplete working image. A difference load starts from the held book.
    #[must_use]
    pub fn partial(&self) -> Option<&Book> {
        self.load.as_ref().map(|l| &l.staged)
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
        let header = Header::read(&mut bytes)?;
        if Some(header.binding) != self.binding {
            return Ok(None);
        }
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
                if stale {
                    self.stale = true;
                    self.cache.set_stale(now, true);
                }
                Event::Status(stale)
            }
            Change::Begin { stale, reuse } => {
                self.begin(now, stale, reuse)?;
                Event::Begin
            }
            Change::Put(key, value) => {
                self.change(now, key, Some(value))?;
                Event::Put
            }
            Change::Remove(key) => {
                self.change(now, &key, None)?;
                Event::Remove
            }
            Change::End => {
                let load = self.load.take().ok_or(Error::Unexpected("image end"))?;
                self.cache.replace(load.staged, self.stale);
                self.incomplete = false;
                Event::End
            }
        };
        self.number = header.number;
        Ok(Some(event))
    }

    fn begin(&mut self, now: Time, stale: bool, reuse: bool) -> Result<(), Error> {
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
        if reuse && self.needs_begin {
            return Err(Error::Unexpected("new binding needs full image"));
        }
        let staged = if reuse {
            self.complete()
                .ok_or(Error::Unexpected("missing image base"))?
                .clone()
        } else {
            Book::new()
        };
        self.incomplete = true;
        self.needs_begin = false;
        self.load = Some(Load {
            staged,
            idle,
            end,
            resets,
        });
        self.stale = stale;
        if stale || self.cache.ready {
            self.cache.set_stale(now, true);
        }
        Ok(())
    }

    fn change(&mut self, now: Time, key: &[u8], value: Option<&[u8]>) -> Result<(), Error> {
        if let Some(load) = &mut self.load {
            if let Some(value) = value {
                self.settings.check_key(&load.staged, key)?;
                load.staged.insert(key.into(), value.into());
            } else if load.staged.remove(key).is_none() {
                return Err(Error::Unexpected("missing image key"));
            }
            load.idle = now.after(self.settings.idle);
            Ok(())
        } else if !self.needs_begin {
            if value.is_none() && !self.cache.book.contains_key(key) {
                return Err(Error::Unexpected("missing image key"));
            }
            self.cache.change(now, key, value)
        } else {
            Err(Error::Unexpected("missing image begin"))
        }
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
