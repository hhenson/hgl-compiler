//! #3533. Keep the source as integer snapshots, independent of the
//! encoded book, the publisher's cursor and its merging of waiting edits.
use super::{
    pipe::Pipe,
    values::{integer, number},
};
use hgl_net::{
    ChannelId, SessionId, Time,
    image::{self, Event},
    mux::{self, Fill, Mux, Offer, Size},
};
use std::collections::BTreeMap;
use std::time::Duration;

type Snapshot = BTreeMap<i64, i64>;

enum Transfer {
    Idle,
    Record(Vec<u8>, usize),
    Delta,
}

pub(super) struct Book {
    history: BTreeMap<u64, Snapshot>,
    publisher: image::Publisher,
    reader: image::Reader,
    binding: u64,
    transfer: Transfer,
    assembly: Vec<u8>,
    stale: bool,
    source_stale: bool,
    began: bool,
    revision: Option<u64>,
}

impl Book {
    pub(super) fn new() -> Self {
        Self::with_settings(image::Settings {
            offer_spare: 32,
            ..Default::default()
        })
    }

    fn with_settings(settings: image::Settings) -> Self {
        Self {
            history: BTreeMap::from([(0, Snapshot::new())]),
            publisher: image::Publisher::new(settings),
            reader: image::Reader::new(settings),
            binding: 0,
            transfer: Transfer::Idle,
            assembly: Vec::new(),
            stale: false,
            source_stale: false,
            began: false,
            revision: None,
        }
    }

    pub(super) fn connect(&mut self, now: Time) {
        self.binding += 1;
        self.reader.connect(now, self.binding).unwrap();
        self.publisher.subscribe(now, self.binding).unwrap();
        self.began = false;
        self.revision = None;
        self.check(now);
    }

    pub(super) fn lost(&mut self, now: Time) {
        self.publisher.unsubscribe(now, self.binding);
        self.reader.lost(now);
        assert!(!self.reader.connected() && self.reader.stale());
        assert_eq!(self.reader.revision(), None);
        self.stale = true;
        self.transfer = Transfer::Idle;
        self.assembly.clear();
    }

    pub(super) fn freshness(&mut self, now: Time, stale: bool) {
        self.source_stale = stale;
        self.publisher.set_stale(now, stale);
    }

    pub(super) fn edit(&mut self, now: Time, changes: &[(i64, Option<i64>)]) {
        let (&previous_revision, last) = self.history.last_key_value().unwrap();
        let mut revision = previous_revision;
        let mut next = last.clone();
        let mut encoded = Vec::new();
        for &(key, value) in changes {
            if let Some(v) = value {
                next.insert(key, v);
            } else if next.remove(&key).is_none() {
                continue;
            }
            revision += 1;
            encoded.push((number(key), value.map(number)));
        }
        if encoded.len() == 1 {
            self.publisher
                .change(now, &encoded[0].0, encoded[0].1.as_deref())
                .unwrap();
        } else {
            self.publisher
                .cycle(now, encoded.iter().map(|(k, v)| (&**k, v.as_deref())))
                .unwrap();
        }
        // No intermediate revision of a multi-key cycle is observable.
        self.history.insert(revision, next);
    }

    pub(super) fn offer(&mut self, now: Time, mux: &mut Mux, id: ChannelId) {
        if !matches!(self.transfer, Transfer::Idle) {
            return;
        }
        let size = if let Some(o) = self.publisher.offer(self.binding).unwrap() {
            self.transfer = Transfer::Delta;
            Size {
                encoded: o.encoded,
                decoded: o.decoded,
            }
        } else if let Some(record) = self.publisher.poll(self.binding).unwrap() {
            let encoded = record.len() as u32;
            self.transfer = Transfer::Record(record, 0);
            Size {
                encoded,
                decoded: encoded,
            }
        } else {
            return;
        };
        mux.offer(now, id, Offer { size, reply: None }).unwrap();
    }

    pub(super) fn fill(&mut self, out: &mut [u8]) -> Fill {
        match &mut self.transfer {
            Transfer::Idle => unreachable!(),
            Transfer::Record(record, at) => {
                let written = out.len().min(record.len() - *at);
                out[..written].copy_from_slice(&record[*at..*at + written]);
                *at += written;
                Fill {
                    written,
                    more: *at != record.len(),
                }
            }
            Transfer::Delta => {
                let block = self.publisher.poll_block(self.binding, out.len()).unwrap();
                let written = block.bytes.len();
                out[..written].copy_from_slice(&block.bytes);
                Fill {
                    written,
                    more: block.offset + written < block.total,
                }
            }
        }
    }

    pub(super) fn released(&mut self) {
        assert!(self.assembly.is_empty());
        self.transfer = Transfer::Idle;
    }

    pub(super) fn data(&mut self, now: Time, bytes: &[u8], last: bool) {
        self.assembly.extend_from_slice(bytes);
        if last {
            let event = self.reader.receive(now, &self.assembly).unwrap();
            self.assembly.clear();
            match event {
                Some(Event::Status(stale)) => {
                    assert_eq!(stale, self.source_stale);
                    self.stale |= stale;
                }
                Some(Event::Begin) => {
                    assert!(self.reader.initialising() && self.reader.value().is_empty());
                    self.stale = self.source_stale;
                    self.began = true;
                    self.revision = None;
                }
                Some(Event::End(_)) => {
                    assert!(self.began && self.revision.is_none());
                    self.revision = Some(self.reader.end_revision().unwrap());
                }
                Some(Event::Change(_)) if self.revision.is_none() => assert!(self.began),
                Some(Event::Unavailable(_)) => unreachable!(),
                _ => {
                    // Even an offered delta that cancels advances the cut.
                    let next = self.reader.revision().unwrap();
                    assert!(next > self.revision.unwrap());
                    self.revision = Some(next);
                }
            }
        }
        self.check(now);
    }

    fn decoded(&self) -> Snapshot {
        self.reader
            .complete()
            .unwrap()
            .iter()
            .map(|(k, v)| (integer(k), integer(v)))
            .collect()
    }

    pub(super) fn check(&mut self, now: Time) {
        self.reader.tick(now).unwrap();
        assert!(self.reader.connected());
        assert_eq!(self.reader.stale(), self.stale);
        assert_eq!(self.reader.revision(), self.revision);
        if let Some(rev) = self.revision {
            assert_eq!(self.decoded(), self.history[&rev], "impossible image");
        } else if self.began {
            assert!(self.reader.complete().is_none());
        }
    }

    pub(super) fn caught_up(&self) {
        assert!(matches!(self.transfer, Transfer::Idle) && self.revision.is_some());
        assert_eq!(self.stale, self.source_stale);
        assert_eq!(&self.decoded(), self.history.last_key_value().unwrap().1);
    }
}

// #3595.5, hgl_std#134 §7. The two-delta limit always applies at the
// publisher. It bounds reader lag only when changes fit the open offer.
// Model immediate grants with 5 ms each way. Use a credited raw channel
// for the records so a new offer need not wait for a sized slot's release.
pub(super) fn overflow(edits: &[u64]) {
    // One i64 pair needs 37 + 9 + 16 encoded bytes and 16 raw. Allow
    // exactly one offered delta (one spare byte per limit) and one waiting.
    let mut book = Book::with_settings(image::Settings {
        offer_spare: 1,
        delta_bytes: (63 + 17) + (62 + 16),
        ..Default::default()
    });
    let start = Time::default();
    for value in 1..=80 {
        book.edit(start, &[(0, Some(value))]);
    }
    book.connect(start);
    while let Some(record) = book.publisher.poll(book.binding).unwrap() {
        book.data(start, &record, true);
    }
    assert_eq!(book.reader.revision(), Some(80));

    let mut pipe = Pipe::new(SessionId(1), true, super::WINDOW);
    let mut peer = Pipe::new(SessionId(1), false, super::WINDOW);
    let id = pipe.open(&mut peer, start, 1, false)[0];
    let mut grant = None;
    let mut arrival = None;
    let mut writes = Vec::new();
    let mut deliveries = Vec::new();
    for ms in 0..=36 {
        let now = start.after(Duration::from_millis(ms));
        if edits.contains(&ms) {
            book.edit(now, &[(ms as i64 + 1, Some(1))]);
        }
        if grant == Some(ms) {
            pipe.mux.ready(now, id).unwrap();
            pipe.submit(now, |_, out| {
                let record = book.publisher.poll(book.binding).unwrap().unwrap();
                assert_eq!(record.len(), 62);
                out[..record.len()].copy_from_slice(&record);
                Fill {
                    written: record.len(),
                    more: false,
                }
            });
            assert!(ms - edits[writes.len()] <= 20);
            writes.push(ms);
            grant = None;
            arrival = Some(ms + 5);
        }
        // At 10 ms this offers 82 while 81 is still in the stream.
        if grant.is_none()
            && let Some(o) = book.publisher.offer(book.binding).unwrap()
        {
            assert_eq!((o.encoded, o.decoded), (63, 17));
            grant = Some(ms + 10);
        }
        if arrival == Some(ms) {
            let records = pipe.read(now, usize::MAX);
            assert_eq!(records.len(), 1);
            let mux::Event::Data(channel, data) = peer.mux.receive(now, &records[0]).unwrap()
            else {
                unreachable!()
            };
            assert_eq!(channel, id);
            book.data(now, data, true);
            peer.mux.taken(now, id, data.len()).unwrap();
            assert!(ms - edits[deliveries.len()] <= 25);
            deliveries.push(ms);
            arrival = None;
        }
        if edits == [0, 1, 11] && (11..=14).contains(&ms) {
            assert_eq!(book.reader.revision(), Some(80));
            assert_eq!(book.history.last_key_value().unwrap().0, &83);
            assert!(!pipe.idle());
            assert_eq!((arrival, grant), (Some(15), Some(20)));
        }
        book.check(now);
        assert_eq!(book.reader.revision(), Some(80 + deliveries.len() as u64));
    }
    assert_eq!(deliveries.len(), edits.len());
    if edits == [0, 1, 11] {
        assert_eq!(writes, [10, 20, 30]);
        assert_eq!(deliveries, [15, 25, 35]);
    }
    book.caught_up();
}
