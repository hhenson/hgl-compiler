//! #3533. Keep the source as integer snapshots, independent of the
//! encoded book, the publisher's cursor and its merging of waiting edits.
use super::values::{integer, number};
use hgl_net::{
    ChannelId, Time,
    image::{self, Event},
    mux::{Fill, Mux, Offer, Size},
};
use std::collections::BTreeMap;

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
        let settings = image::Settings {
            offer_spare: 32,
            ..Default::default()
        };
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
