//! #3530. A bounded stream in one direction. W107 has no frame API.
//! One test-only length byte delimits each mux record. A read can stop
//! anywhere in a record, span many records or make no progress at all.
use hgl_net::{
    ChannelId, ProcessId, SessionId, Time,
    mux::{self, Event, Fill, Mux},
};

pub(super) const SERVER: ProcessId = ProcessId(1);
pub(super) const CLIENT: ProcessId = ProcessId(2);
pub(super) const PAYLOAD: usize = 96;
const BLOCK: usize = 1 + mux::HEADER + PAYLOAD;
const QUEUE: usize = 4 * BLOCK;

pub(super) struct Pipe {
    pub(super) mux: Mux,
    bytes: Vec<u8>,
    read: usize,
}

impl Pipe {
    pub(super) fn new(session: SessionId, server: bool, window: u32) -> Self {
        let settings = mux::Settings {
            window,
            envelope_bytes: 1,
            block_bytes: BLOCK,
            queue_bytes: QUEUE,
            control_bytes: BLOCK,
            ..Default::default()
        };
        let (a, b) = if server {
            (SERVER, CLIENT)
        } else {
            (CLIENT, SERVER)
        };
        Self {
            mux: Mux::new(settings, session, a, b).unwrap(),
            bytes: Vec::new(),
            read: 0,
        }
    }

    pub(super) fn submit(&mut self, now: Time, mut fill: impl FnMut(ChannelId, &mut [u8]) -> Fill) {
        let mut record = [0; BLOCK];
        while let Some(n) = self.mux.poll(now, &mut record, &mut fill).unwrap() {
            assert!(n < BLOCK);
            self.bytes.push(n as u8);
            self.bytes.extend_from_slice(&record[..n]);
            assert_eq!(self.mux.queued(), self.bytes.len() - self.read);
            assert!(self.mux.queued() <= QUEUE);
        }
    }

    pub(super) fn read(&mut self, now: Time, limit: usize) -> Vec<Vec<u8>> {
        let n = limit.min(self.bytes.len() - self.read);
        self.mux.drained(now, n).unwrap();
        self.read += n;
        let mut records = Vec::new();
        let mut start = 0;
        while start < self.read {
            let end = start + 1 + self.bytes[start] as usize;
            if end > self.read {
                break;
            }
            records.push(self.bytes[start + 1..end].to_vec());
            start = end;
        }
        self.bytes.drain(..start);
        self.read -= start;
        assert_eq!(self.mux.queued(), self.bytes.len() - self.read);
        records
    }

    pub(super) fn idle(&self) -> bool {
        self.bytes.is_empty()
    }

    pub(super) fn open(
        &mut self,
        back: &mut Self,
        now: Time,
        count: usize,
        sized: bool,
    ) -> Vec<ChannelId> {
        let mut ids = Vec::new();
        for i in 0..count {
            let id = if sized && i == count - 1 {
                self.mux.open_sized(now)
            } else {
                self.mux.open(now)
            }
            .unwrap();
            ids.push(id);
        }
        self.submit(now, |_, _| unreachable!());
        let opens = self.read(now, usize::MAX);
        assert_eq!(opens.len(), count);
        for (&id, bytes) in ids.iter().zip(opens) {
            assert_eq!(back.mux.receive(now, &bytes), Ok(Event::Opened(id)));
        }
        back.submit(now, |_, _| unreachable!());
        let accepts = back.read(now, usize::MAX);
        assert_eq!(accepts.len(), count);
        for (&id, bytes) in ids.iter().zip(accepts) {
            assert_eq!(self.mux.receive(now, &bytes), Ok(Event::Accepted(id)));
        }
        ids
    }
}
