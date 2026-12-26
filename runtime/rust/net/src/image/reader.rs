//! Receive one publisher and optionally relay complete images (#3533.3–5).

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use super::message::{Change, Header, Piece};
use super::{Block, Book, Offer, Publisher, Settings};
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
    /// Several live keys committed together, in increasing key order.
    Delta(Vec<Edit>),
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
    capacity: Capacity,
    // A first nonfinal Put proved a larger key existed. Keep this
    // lower bound over resets until an actual larger key accounts for it.
    suffix_after: Option<Rc<[u8]>>,
    // Once the walk exhausts the known keys, a nonfinal piece proves
    // at least one more edit, even if a reset hides the next piece.
    progress_after: Option<u64>,
}

// #3533.2. A Put proves that its key occupied one slot at that instant.
// A key retained between two Puts needs a slot at every intervening Put.
// Number only Puts, with zero for the book before the first Begin.
#[derive(Default)]
struct Capacity {
    puts: u64,
    last: BTreeMap<Rc<[u8]>, u64>,
    all: Slots,
    unchanged: Slots,
}

// Each slot records the last Put at which it was occupied by another
// key. Gaps arrive in order of their end. Assigning the latest available
// slot leaves earlier slots free for longer gaps (interval scheduling).
#[derive(Default)]
struct Slots(BTreeSet<u64>);

impl Slots {
    fn displaced(&mut self, previous: u64, now: u64, slots: usize) -> u64 {
        if previous + 1 == now {
            return 0;
        }
        if let Some(&end) = self.0.range(..=previous).next_back() {
            self.0.remove(&end);
        } else if self.0.len() >= slots {
            return 1;
        }
        // Only the intervening Puts need a slot. Each gap ends once.
        self.0.insert(now - 1);
        0
    }
}

impl Capacity {
    fn put(&mut self, key: Rc<[u8]>, old: Option<&[u8]>, value: &[u8], limit: usize) -> u64 {
        // Bounded by the consecutive record number, including across resets.
        self.puts += 1;
        let previous = self.last.insert(key, self.puts);
        if previous.is_none() && old.is_none() {
            return 1;
        }
        let previous = previous.unwrap_or(0);
        let slots = limit.saturating_sub(1);
        // Every forced displacement costs a removal. A changed value
        // already pays for a Put. Count unavoidable restorations among
        // unchanged returns separately, since any key could have left.
        let removal = self.all.displaced(previous, self.puts, slots);
        let put = if old == Some(value) {
            self.unchanged.displaced(previous, self.puts, slots)
        } else {
            1
        };
        removal + put
    }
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
    partial: Option<(usize, Vec<u8>)>,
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
            partial: None,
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

    /// Revision of the complete current book after End and any live deltas.
    #[must_use]
    pub fn revision(&self) -> Option<u64> {
        (self.start == Start::Started && self.load.is_none()).then_some(self.minimum_revision)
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
        self.partial = None;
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

    /// Collect one live block. Only the last contiguous block may produce
    /// a change. A retired binding or repeated complete record is ignored.
    ///
    /// # Errors
    /// A gap, a size violation or a malformed delta retires this binding.
    pub fn receive_block(&mut self, now: Time, block: Block) -> Result<Option<Event>, Error> {
        if !self.connected || Some(block.binding) != self.binding || block.number <= self.number {
            return Ok(None);
        }
        let result = self.collect(now, block);
        if result.is_err() {
            self.lost(now);
        }
        result
    }

    fn collect(&mut self, now: Time, block: Block) -> Result<Option<Event>, Error> {
        self.tick(now)?;
        if self.revision().is_none()
            || block.number - self.number != 1
            || block.total as u64 > self.settings.load_bytes
            || block.total > self.settings.delta_bytes as usize
            || block.bytes.is_empty()
            || block.bytes.len() > block.total.saturating_sub(block.offset)
        {
            return Err(Error::Unexpected("image block"));
        }
        let (total, bytes) = self
            .partial
            .get_or_insert_with(|| (block.total, Vec::new()));
        if *total == block.total
            && block.offset < bytes.len()
            && bytes.get(block.offset..block.offset + block.bytes.len()) == Some(&block.bytes[..])
        {
            return Ok(None);
        }
        if *total != block.total || bytes.len() != block.offset {
            return Err(Error::Unexpected("image block gap"));
        }
        bytes.extend_from_slice(&block.bytes);
        if bytes.len() != *total {
            return Ok(None);
        }
        let bytes = std::mem::take(bytes);
        self.partial = None;
        if bytes.get(..8) != Some(&block.binding.to_be_bytes()[..])
            || bytes.get(8..16) != Some(&block.number.to_be_bytes()[..])
            || bytes.get(16) != Some(&13)
        {
            return Err(Error::Unexpected("image block header"));
        }
        self.accept(now, &bytes)
    }

    /// Apply one complete message. Repeats, retired traffic and empty
    /// live deltas give `None`.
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
        if self.partial.is_some() || header.number - self.number != 1 {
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
            Change::Delta {
                base,
                target,
                pieces,
            } => {
                if self.revision() != Some(base)
                    || target <= base
                    || target - base < pieces.len() as u64
                {
                    return Err(Error::Unexpected("image delta revision"));
                }
                if pieces.is_empty() {
                    if target - base < 2 {
                        return Err(Error::Unexpected("empty image delta"));
                    }
                    self.minimum_revision = target;
                    self.number = header.number;
                    return Ok(None);
                }
                self.apply_delta(&pieces, target)?
            }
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
            Change::Piece(piece) => {
                if self.load.is_none() {
                    return Err(Error::Unexpected("missing image begin"));
                }
                Event::Change(self.change(now, piece, None)?)
            }
            Change::End {
                begin,
                revision,
                last,
            } => {
                let load = self.load.as_ref().ok_or(Error::Unexpected("image end"))?;
                if begin != load.begin || (last.is_none() && load.pieces != 0) {
                    return Err(Error::Unexpected("image end"));
                }
                let edit = if let Some(piece) = last {
                    Some(self.change(now, piece, Some(revision))?)
                } else {
                    self.check_cut(revision)?;
                    None
                };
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

    fn apply_delta(&mut self, pieces: &[Piece<&[u8]>], target: u64) -> Result<Event, Error> {
        self.cache.apply_delta(pieces)?;
        let edits: Vec<_> = pieces
            .iter()
            .map(|piece| {
                if piece.value.is_some() {
                    Edit::Put(piece.key.into())
                } else {
                    Edit::Remove(piece.key.into())
                }
            })
            .collect();
        self.minimum_revision = target;
        Ok(match edits.as_slice() {
            [edit] => Event::Change(edit.clone()),
            _ => Event::Delta(edits),
        })
    }

    fn status(&mut self, now: Time, stale: bool) {
        self.cache.known = true;
        if stale {
            self.stale = true;
            self.cache.set_stale(now, true);
        }
    }

    fn begin(&mut self, now: Time, stale: bool, begin: u64, cost: u64) -> Result<(), Error> {
        let load = if let Some(mut load) = self.load.take() {
            load.resets = load.resets.saturating_add(1);
            if load.resets >= self.settings.resets {
                return Err(Error::Unexpected("too many image resets"));
            }
            // Keep the first load's deadlines, byte count and capacity evidence.
            load.begin = begin;
            load.pieces = 0;
            load
        } else {
            Load {
                begin,
                pieces: 0,
                bytes: self.settings.charge(0, cost)?,
                idle: now.after(self.settings.idle),
                end: now.after(self.settings.load_time()?),
                resets: 0,
                capacity: Capacity::default(),
                suffix_after: None,
                progress_after: None,
            }
        };
        let mut previous = self.cache.begin(now, stale)?;
        if self.start == Start::Started {
            self.unseen.append(&mut previous);
        }
        self.start = Start::Started;
        self.load = Some(load);
        self.stale = stale;
        Ok(())
    }

    fn check_cut(&self, revision: u64) -> Result<(), Error> {
        // Each old key still unseen at End needs a removal. A suffix
        // with no known or subsequently observed member also needed
        // both an insertion and a removal before this cut.
        let load = self.load.as_ref().ok_or(Error::Unexpected("image end"))?;
        let missing = self.unseen.len() as u64 + if load.suffix_after.is_some() { 2 } else { 0 };
        if revision < self.minimum_revision
            || revision - self.minimum_revision < missing
            || load.progress_after.is_some_and(|floor| revision <= floor)
        {
            return Err(Error::Unexpected("image end"));
        }
        Ok(())
    }

    fn change(&mut self, now: Time, piece: Piece<&[u8]>, end: Option<u64>) -> Result<Edit, Error> {
        let Piece { key, value } = piece;
        if self.start != Start::Started {
            return Err(Error::Unexpected("missing image begin"));
        }
        if value.is_some() {
            self.settings.check_key(&self.cache.book, key)?;
        } else if !self.cache.book.contains_key(key) {
            return Err(Error::Unexpected("missing image key"));
        }
        // Update private evidence first. A failed check retires this
        // binding before either the reader or its clients see the edit.
        // A forward visit proves every smaller unvisited key was absent.
        // Corrections behind the cursor have no such unseen keys left.
        if value.is_some()
            && let Some(load) = &mut self.load
        {
            while self
                .unseen
                .first_key_value()
                .is_some_and(|(old, _)| old.as_ref() < key)
            {
                if let Some((missing, _)) = self.unseen.pop_first() {
                    load.capacity.last.remove(&missing);
                    self.minimum_revision = self
                        .minimum_revision
                        .checked_add(1)
                        .ok_or(Error::Unexpected("image revision overflow"))?;
                }
            }
        }
        let old = self.unseen.remove(key);
        let key: Rc<[u8]> = key.into();
        let cost = match (&mut self.load, value) {
            (Some(load), Some(value)) => {
                if load.suffix_after.as_ref().is_some_and(|prior| key > *prior) {
                    load.suffix_after = None;
                }
                // No corrections can precede the first walk entry. If
                // it is not final, there must be another key above it.
                if load.pieces == 0 && end.is_none() && self.unseen.is_empty() {
                    load.suffix_after.get_or_insert_with(|| key.clone());
                }
                load.capacity
                    .put(key.clone(), old.as_deref(), value, self.settings.keys)
            }
            (Some(load), None) => {
                load.capacity.last.remove(&key);
                1
            }
            (None, _) => 1,
        };
        self.minimum_revision = self
            .minimum_revision
            .checked_add(cost)
            .ok_or(Error::Unexpected("image revision overflow"))?;
        if let Some(revision) = end {
            self.check_cut(revision)?;
        }
        self.cache.change(now, &key, value)?;
        if let Some(load) = &mut self.load {
            if end.is_none() && self.unseen.is_empty() {
                // A pending correction can be an equal rewrite. Check this
                // bound separately so observing it later counts only once.
                load.progress_after = Some(self.minimum_revision);
            }
            // Bounded by the consecutive message number after Begin.
            load.pieces += 1;
            load.idle = now.after(self.settings.idle);
        }
        Ok(if value.is_some() {
            Edit::Put(key)
        } else {
            Edit::Remove(key)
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

    /// Reserve a live downstream delta until the next write.
    ///
    /// # Errors
    /// See [`Publisher::offer`].
    pub fn offer(&mut self, binding: u64) -> Result<Option<Offer>, Error> {
        self.cache.offer(binding)
    }

    /// Write one block of a live downstream grant.
    ///
    /// # Errors
    /// See [`Publisher::poll_block`].
    pub fn poll_block(&mut self, binding: u64, limit: usize) -> Result<Block, Error> {
        self.cache.poll_block(binding, limit)
    }

    /// Take one downstream message, consuming any live grant.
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

#[cfg(test)]
mod tests {
    use super::Slots;

    // #3533.2. Compare the online lower bound with every possible subset
    // of retained keys for six Puts. Zero denotes a key in the prior book.
    #[test]
    fn displacement_count_matches_the_best_retained_subset() {
        for mut order in 0..720 {
            // Put number n can have its previous observation at 0..n.
            let previous = [1, 2, 3, 4, 5, 6].map(|n| {
                let start = order % n;
                order /= n;
                start
            });
            for limit in 0..=3 {
                let mut slots = Slots::default();
                let mut displaced = 0;
                for (i, &start) in previous.iter().enumerate() {
                    displaced += slots.displaced(start, i as u64 + 1, limit);
                }
                let mut best = 0;
                for subset in 0_u32..64 {
                    let mut occupied = [0; 6];
                    for (i, &start) in previous.iter().enumerate() {
                        if subset & (1 << i) != 0 {
                            for count in &mut occupied[start as usize..i] {
                                *count += 1;
                            }
                        }
                    }
                    if occupied.iter().all(|&count| count <= limit) {
                        best = best.max(subset.count_ones());
                    }
                }
                assert_eq!(displaced, 6 - u64::from(best), "{previous:?} {limit}");
            }
        }
    }
}
