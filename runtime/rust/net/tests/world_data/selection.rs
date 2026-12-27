//! #3532, SVC-37. Compare each graph cycle with the source, including a
//! late subscriber's full sample after applying a structural delta.
use super::{
    pipe::{CLIENT, SERVER},
    values::{self, Prices},
};
use hgl_net::{
    ChannelId, Grant, SessionId, Time,
    feed::{self, Event, Reason, State},
    mux::{Fill, Mux},
};
use std::collections::VecDeque;

pub(super) struct Selection {
    binding: feed::Binding,
    writer: feed::Writer,
    reader: feed::Reader,
    partial: Vec<u8>,
    controls: VecDeque<feed::Message>,
    expected: VecDeque<(Prices, Option<feed::Bytes>)>,
    connected: bool,
    sampled: bool,
    held: usize,
    limits: feed::Settings,
    pending_cycles: usize,
    pending_bytes: usize,
    pub(super) paused: bool,
    pub(super) broken: Option<Reason>,
}

fn binding(session: SessionId, channel: ChannelId) -> feed::Binding {
    feed::Binding {
        provider: SERVER,
        grant: Grant(1),
        session,
        channel,
    }
}

impl Selection {
    pub(super) fn new(
        now: Time,
        session: SessionId,
        channel: ChannelId,
        settings: feed::Settings,
    ) -> Self {
        let binding = binding(session, channel);
        let mut reader = feed::Reader::with_delta(settings, binding, values::apply);
        assert_eq!(reader.subscribe(now, 1), Ok(None));
        let writer = feed::Writer::new(settings, values::sample([0; 2])).unwrap();
        Self {
            binding,
            writer,
            reader,
            partial: Vec::new(),
            controls: VecDeque::new(),
            expected: VecDeque::new(),
            connected: false,
            sampled: false,
            held: 0,
            limits: settings,
            pending_cycles: 0,
            pending_bytes: 0,
            paused: false,
            broken: None,
        }
    }

    pub(super) fn join(
        &mut self,
        now: Time,
        session: SessionId,
        channel: ChannelId,
        prices: Prices,
    ) {
        if self.broken.take().is_some() {
            self.binding = binding(session, channel);
            self.reader.restart(now, self.binding).unwrap();
        }
        assert_eq!(self.reader.state(), State::Connecting);
        self.writer.attach(now, CLIENT, self.binding).unwrap();
        self.expected.push_back((prices, None));
        self.poll(now);
    }

    pub(super) fn channel(&self) -> ChannelId {
        self.binding.channel
    }

    pub(super) fn publish(&mut self, now: Time, prices: Prices, mask: u8) {
        let delta = values::change(prices, mask);
        self.writer
            .publish(now, values::sample(prices), delta.clone());
        if self.broken.is_none() {
            self.expected.push_back((prices, Some(delta)));
        }
    }

    pub(super) fn check_limit(&mut self, now: Time, mux: &mut Mux, reason: Option<Reason>) {
        self.writer.tick(now);
        let abort = self.writer.poll_abort();
        assert_eq!(
            abort.as_ref().map(|a| a.reason),
            reason,
            "wrong lag boundary"
        );
        if let Some(a) = abort {
            assert_eq!(a.binding, self.binding);
            mux.abort(now, self.channel(), a.payload()).unwrap();
        } else if self.broken.is_none() {
            assert!(self.writer.subscribed(CLIENT));
            mux.ready(now, self.channel()).unwrap();
        }
    }

    // A raw mux turn carries a final-fragment flag followed by feed bytes.
    pub(super) fn fill(&mut self, out: &mut [u8]) -> Fill {
        if out.len() == 1 {
            out[0] = 0;
            return Fill {
                written: 1,
                more: true,
            };
        }
        match self.writer.poll(CLIENT, &mut out[1..]) {
            None => Fill {
                written: 0,
                more: false,
            },
            Some((n, done)) => {
                out[0] = u8::from(done);
                Fill {
                    written: n + 1,
                    more: true,
                }
            }
        }
    }

    pub(super) fn data(&mut self, now: Time, data: &[u8]) {
        self.held += data.len();
        assert!(self.held <= super::WINDOW as usize);
        self.partial.extend_from_slice(&data[1..]);
        if data[0] == 1 {
            // #3532.5. Count complete batches independently of graph polls.
            // Even on abort the whole admitted prefix must still arrive.
            let count = u32::from_be_bytes(self.partial[17..21].try_into().unwrap());
            self.pending_cycles += count as usize;
            self.pending_bytes += self.partial.len() - 21;
            assert!(count <= self.limits.batch);
            assert!(self.pending_cycles < self.limits.cycles);
            assert!(self.pending_bytes < self.limits.bytes);
            self.reader
                .receive(now, self.binding, &self.partial)
                .unwrap();
            self.partial.clear();
        }
    }

    pub(super) fn consume(&mut self, now: Time, back: &mut Mux) {
        if self.paused || self.broken.is_some() {
            return;
        }
        if self.held > 0 {
            back.taken(now, self.channel(), self.held).unwrap();
            self.held = 0;
        }
        self.poll(now);
        if !self.controls.is_empty() {
            back.ready(now, self.channel()).unwrap();
        }
    }

    pub(super) fn control(&mut self, out: &mut [u8]) -> Fill {
        // All controls fit a block. Wait for more credit if the window
        // ends short of the longest (a cumulative receipt).
        if out.len() < 17 {
            return Fill {
                written: 0,
                more: false,
            };
        }
        let (written, done) = self.controls.pop_front().unwrap().fill(out);
        assert!(done);
        Fill {
            written,
            more: !self.controls.is_empty(),
        }
    }

    pub(super) fn receive(&mut self, now: Time, bytes: &[u8]) {
        self.writer
            .receive(now, CLIENT, self.binding, bytes)
            .unwrap();
    }

    fn poll(&mut self, now: Time) {
        while let Some(event) = self.reader.poll() {
            match event {
                Event::Send(control) => self.controls.push_back(control),
                Event::State(State::Connected) => {
                    assert!(!self.connected);
                    self.connected = true;
                }
                Event::State(State::Broken(reason)) => {
                    assert_eq!(self.pending_cycles, 0, "break overtook a cycle");
                    assert!(self.broken.replace(reason).is_none());
                }
                Event::State(State::Connecting) => unreachable!(),
                Event::Sample(_) | Event::Change(_) => {
                    self.pending_cycles -= 1;
                    assert!(self.connected && self.broken.is_none());
                    let (prices, delta) = self.expected.pop_front().expect("extra cycle");
                    match event {
                        Event::Sample(bytes) => {
                            self.pending_bytes -= 5 + bytes.len();
                            assert!(!self.sampled && delta.is_none());
                            assert_eq!(values::prices(&bytes), prices);
                            self.sampled = true;
                        }
                        Event::Change(bytes) => {
                            self.pending_bytes -= 5 + bytes.len();
                            assert!(self.sampled);
                            assert_eq!(Some(bytes), delta, "wrong change or cycle boundary");
                        }
                        _ => unreachable!(),
                    }
                    let late = self.reader.subscribe(now, 2).unwrap().unwrap();
                    assert_eq!(values::prices(&late), prices);
                    self.reader.leave(now, 2);
                }
            }
        }
        assert_eq!(
            (self.pending_cycles, self.pending_bytes),
            (0, 0),
            "lost batch prefix"
        );
    }

    pub(super) fn end(&mut self, now: Time, abort: Option<[u8; 10]>, reason: Reason) {
        if let Some(payload) = abort {
            self.reader.aborted(now, self.binding, &payload).unwrap();
        } else {
            self.writer.detach(now, CLIENT, self.binding);
            self.reader.lost(now, self.binding);
        }
        self.poll(now);
        assert_eq!(self.broken, Some(reason));
        assert_eq!(self.reader.state(), State::Broken(reason));
        assert!(!self.writer.subscribed(CLIENT));
        self.expected.clear();
        self.partial.clear();
        self.controls.clear();
        self.held = 0;
        self.connected = false;
        self.sampled = false;
    }

    pub(super) fn caught_up(&self) {
        assert!(self.sampled && self.expected.is_empty() && self.partial.is_empty());
        assert_eq!(self.reader.state(), State::Connected);
        assert_eq!(self.writer.deadline(), None, "unacknowledged prefix");
    }
}
