//! #3546. Two real sessions on a scripted, byte-only carrier.
mod network;

use hgl_net::{
    ChannelId, ProcessId, Time, frame, link, mux,
    session::{Event, Reason, Session, Settings},
};
use network::Network;
use std::{collections::BTreeMap, time::Duration};

const MS: Duration = Duration::from_millis(1);
const BLOCK: usize = 192;
const HEADER: usize = frame::HEADER_LEN + mux::HEADER;
const IDLE: u32 = 20;

fn settings() -> Settings {
    Settings {
        link: link::Settings {
            send_after: MS * IDLE,
            dead_after: MS * 60,
            handshake: MS * 80,
            retry_min_ms: 1,
            retry_initial_ms: 4,
            retry_max_ms: 8,
            max_connections: 3,
        },
        frame: frame::Settings {
            max_frame_bytes: BLOCK as u32,
            max_pending_bytes: 16 * 1024,
            max_message_bytes: BLOCK as u32,
            max_pending_messages: 1,
        },
        mux: mux::Settings {
            block_bytes: BLOCK,
            channels: 8,
            window: 1024,
            queue_bytes: BLOCK + HEADER,
            control_bytes: HEADER,
            ..Default::default()
        },
    }
}

fn carrier() -> network::Settings {
    network::Settings {
        delay: 1,
        spread: 2,
        rate: 32,
        buffer: 96,
        read: 37,
    }
}

#[derive(Default)]
struct Stream {
    remaining: usize,
    sent: usize,
    received: usize,
}

// The value at each offset depends on both endpoints and the channel.
// No expected byte is obtained from the encoder or the transport.
fn byte(from: ProcessId, id: ChannelId, offset: usize) -> u8 {
    (offset ^ (offset >> 8) ^ (id.0 as usize * 37) ^ from.0 as usize) as u8
}

struct Peer {
    id: ProcessId,
    other: ProcessId,
    session: Session,
    streams: BTreeMap<ChannelId, Stream>,
    ends: Vec<(ChannelId, Reason)>,
    beats: Vec<Time>,
    writes: Vec<(Time, usize)>,
    alive: bool,
    live_since: Option<Time>,
    record_writes: bool,
}

impl Peer {
    fn new(id: ProcessId, other: ProcessId) -> Self {
        Self {
            id,
            other,
            session: Session::new(id, other, settings()).unwrap(),
            streams: BTreeMap::new(),
            ends: vec![],
            beats: vec![],
            writes: vec![],
            alive: true,
            live_since: None,
            record_writes: false,
        }
    }

    fn open(&mut self, now: Time) -> ChannelId {
        let id = self.session.open(now).unwrap();
        assert!(self.streams.insert(id, Stream::default()).is_none());
        id
    }

    fn send(&mut self, now: Time, id: ChannelId, size: usize) {
        self.streams.get_mut(&id).unwrap().remaining += size;
        self.session.ready(now, id).unwrap();
    }

    fn actions(&mut self, net: &mut Network) {
        while let Some(event) = self.session.poll() {
            match event {
                Event::Dial(a) => net.dial(link::Attempt::decode(&a.encode()).unwrap()),
                Event::Close(a) => net.close(self.id, a),
                Event::Live(a, s) => {
                    assert_eq!(self.session.live(), Some((a, s)));
                    self.live_since = Some(net.now());
                }
                Event::End(id, why) => {
                    self.streams.remove(&id).expect("one end per open");
                    self.ends.push((id, why));
                }
                Event::Dead(..) => assert!(self.streams.is_empty()),
                Event::Renew => panic!("unexpected counter exhaustion"),
            }
        }
    }

    fn read(&mut self, net: &mut Network, a: link::Attempt, mut bytes: &[u8]) {
        let now = net.now();
        while !bytes.is_empty() {
            let mut taken = None;
            let n = self
                .session
                .read(now, a, bytes, |event| match event {
                    mux::Event::Opened(id) => {
                        assert!(self.streams.insert(id, Stream::default()).is_none());
                    }
                    mux::Event::Data(id, data) => {
                        let s = self
                            .streams
                            .get_mut(&id)
                            .expect("data inside open interval");
                        for &b in data {
                            assert_eq!(b, byte(self.other, id, s.received));
                            s.received += 1;
                        }
                        taken = Some((id, data.len()));
                    }
                    mux::Event::Closed(id) => {
                        self.streams.remove(&id).expect("one ordered close");
                    }
                    mux::Event::Heartbeat => self.beats.push(now),
                    mux::Event::Credit(_) => {}
                })
                .unwrap();
            assert!(n > 0);
            self.actions(net);
            if let Some((id, count)) = taken {
                self.session.taken(now, id, count).unwrap();
            }
            bytes = &bytes[n..];
        }
    }

    fn write(&mut self, net: &mut Network, a: link::Attempt, mut space: usize) {
        let mut buf = [0; BLOCK];
        while space > 0 {
            let max = space.min(buf.len());
            let size = 1 + net.sample() as usize % max;
            let n = self
                .session
                .write(net.now(), a, &mut buf[..size], |id, out| {
                    let s = self.streams.get_mut(&id).unwrap();
                    let n = s.remaining.min(out.len());
                    for b in &mut out[..n] {
                        *b = byte(self.id, id, s.sent);
                        s.sent += 1;
                    }
                    s.remaining -= n;
                    mux::Fill {
                        written: n,
                        more: s.remaining > 0,
                    }
                })
                .unwrap();
            if n == 0 {
                break;
            }
            net.send(self.id, a, &buf[..n]);
            if self.record_writes {
                self.writes.push((net.now(), n));
            }
            space -= n;
        }
    }
}

struct Pair {
    net: Network,
    peers: [Peer; 2],
}

impl Pair {
    fn new(seed: u64, config: network::Settings) -> Self {
        let (a, b) = (ProcessId(1), ProcessId(2));
        Self {
            net: Network::new(seed, config),
            peers: [Peer::new(a, b), Peer::new(b, a)],
        }
    }

    fn step(&mut self) {
        let now = self.net.now();
        while let Some((id, a, event)) = self.net.poll() {
            let peer = self.peers.iter_mut().find(|p| p.id == id).unwrap();
            assert!(peer.alive);
            match event {
                network::Event::Open(accepted) => {
                    assert!(accepted <= now);
                    if peer.session.opened(now, a).is_err() {
                        self.net.close(id, a);
                    }
                }
                network::Event::Read(bytes) => peer.read(&mut self.net, a, &bytes),
                network::Event::Broken => peer.session.broken(now, a).unwrap(),
            }
            peer.actions(&mut self.net);
        }
        for p in &mut self.peers {
            if p.alive && p.session.deadline().is_some_and(|t| t <= now) {
                p.session.tick(now, self.net.sample()).unwrap();
                p.actions(&mut self.net);
            }
        }
        for (id, a, space) in self.net.writable() {
            let p = self.peers.iter_mut().find(|p| p.id == id).unwrap();
            p.write(&mut self.net, a, space);
        }
        if let [Some(a), Some(b)] = self.peers.each_ref().map(|p| p.session.live()) {
            assert_eq!(a, b);
        }
        self.net.advance();
    }

    fn run(&mut self, ms: usize) {
        for _ in 0..ms {
            self.step();
        }
    }

    fn restart(&mut self, i: usize) {
        let old = self.peers[i].id;
        let new = ProcessId(old.0 + 2);
        self.net.restart(old, new);
        let other = &mut self.peers[1 - i];
        other.session.restarted(self.net.now(), new).unwrap();
        other.other = new;
        other.actions(&mut self.net);
        self.peers[i] = Peer::new(new, other.id);
    }

    fn connected(&self) -> link::Attempt {
        assert_eq!(self.net.connections(), 1);
        let a = self.peers[0].session.live().unwrap();
        assert_eq!(self.peers[1].session.live(), Some(a));
        a.0
    }
}

// #3546.1–2. Simultaneous dials, an interrupted prefix, then a clean transfer.
// Allow two full handshake intervals, maximum backoff and a fresh
// four-record exchange (200 ms with the settings above).
fn recover_and_transfer(seed: u64) {
    let mut pair = Pair::new(seed, carrier());
    pair.run(32);
    let a = pair.connected();
    let now = pair.net.now();
    let id = pair.peers[0].open(now);
    pair.peers[0].send(now, id, 100_000);
    pair.run(12 + seed as usize % 19);
    let [x, y] = pair.peers.each_ref().map(|p| p.id);
    match seed % 6 {
        0 => pair.net.reset(a),
        1 => pair.net.stall(x, y),
        2 => {
            pair.net.stall(x, y);
            pair.net.stall(y, x);
        }
        3 => {
            pair.net.kill(y);
            pair.peers[1].alive = false;
        }
        4 => pair.restart(0),
        _ => pair.net.stall(y, x),
    }
    pair.run(90 + seed as usize % 33);
    if !pair.peers[1].alive {
        pair.restart(1);
    }
    pair.net.heal();
    pair.run(200);
    assert_ne!(pair.connected(), a);
    for p in &pair.peers {
        if p.id == x || p.id == y {
            assert_eq!(p.ends.len(), 1);
        }
        assert!(p.streams.is_empty());
    }
    let now = pair.net.now();
    let id = pair.peers[1].open(now);
    pair.peers[1].send(now, id, 2048);
    pair.run(10);
    pair.peers[0].send(pair.net.now(), id, 512);
    pair.run(140);
    assert_eq!(pair.peers[1].streams[&id].received, 512);
    assert_eq!(pair.peers[0].streams[&id].received, 2048);
    pair.peers[1].session.close(pair.net.now(), id).unwrap();
    pair.run(20);
    for p in &pair.peers {
        assert!(p.streams.is_empty());
    }
}

// #3546.3 and #3530.3. From eligibility, Q plus at most one turn
// per predecessor plus the entire small turn. Control is in reverse.
// With one tick in flight, the last byte written in tick t is read at
// t+1. The first write is in tick zero, so ceil(bytes/rate) includes it.
fn urgent(seed: u64) {
    let config = network::Settings {
        spread: 0,
        ..carrier()
    };
    let mut pair = Pair::new(seed, config);
    pair.run(16);
    pair.connected();
    let now = pair.net.now();
    let p = &mut pair.peers[0];
    let bulk = [p.open(now), p.open(now)];
    let small = p.open(now);
    for id in bulk {
        p.send(now, id, 1 << 20);
    }
    pair.run(10 + (seed % 12) as usize);
    assert!(pair.peers[1].streams.contains_key(&small));
    let size = 1 + seed as usize % 32;
    let bound =
        (settings().mux.queue_bytes + bulk.len() * BLOCK + HEADER + size).div_ceil(config.rate);
    let now = pair.net.now();
    pair.peers[0].send(now, small, size);
    pair.run(bound + 1);
    let receiver = &pair.peers[1];
    assert_eq!(receiver.streams[&small].received, size);
    for id in bulk {
        assert!(receiver.streams[&id].received > 0);
        assert!(pair.peers[0].streams[&id].remaining > 0);
    }
    assert!(receiver.beats.is_empty());
}

// #3546.5. The carrier can take an entire heartbeat in one tick.
// Observe every write as well as every decoded heartbeat.
fn silence(seed: u64) {
    let config = network::Settings {
        rate: 96,
        ..carrier()
    };
    let mut pair = Pair::new(seed, config);
    pair.run(20);
    pair.connected();
    let first = pair.peers.each_ref().map(|p| {
        let now = pair.net.now();
        let due = p.live_since.unwrap().after(MS * IDLE);
        assert_eq!(p.session.deadline(), Some(due));
        assert!(due > now);
        due
    });
    for peer in &mut pair.peers {
        peer.record_writes = true;
    }
    pair.run(80);
    for (i, p) in pair.peers.iter().enumerate() {
        let mut by_time = BTreeMap::new();
        for &(time, n) in &p.writes {
            *by_time.entry(time).or_insert(0usize) += n;
        }
        assert_eq!(by_time.len(), 4);
        for (j, (time, count)) in by_time.into_iter().enumerate() {
            assert_eq!(time, first[i].after(MS * (IDLE * j as u32)));
            assert_eq!(count, HEADER);
        }
        assert_eq!(p.beats.len(), 4);
    }
    let now = pair.net.now();
    for p in &mut pair.peers {
        p.record_writes = false;
        let id = p.open(now);
        p.send(now, id, 1 << 20);
    }
    pair.run(100);
    for p in &pair.peers {
        assert_eq!(p.beats.len(), 4);
        assert!(p.streams.values().any(|s| s.received > 1024));
    }
}

// #3546.4. Even the simulator and observer allocations count against
// the two endpoints' combined frame, turn and writer allowances.
fn replay(test: fn(u64)) {
    let s = settings();
    let per_path = s.frame.max_pending_bytes as usize + s.frame.max_frame_bytes as usize;
    let budget = 2 * (s.link.max_connections * per_path + s.mux.queue_bytes + s.mux.block_bytes);
    let mut high = 0;
    for seed in 0..2048 {
        let (_, _, peak) = std::panic::catch_unwind(|| hgl_alloc_count::measure(|| test(seed)))
            .unwrap_or_else(|panic| {
                eprintln!("replay seed {seed}");
                std::panic::resume_unwind(panic)
            });
        high = high.max(peak);
        assert!(peak < budget, "seed {seed}: {peak} >= {budget}");
    }
    eprintln!("peak {high} bytes of {budget}");
}

#[test]
fn partitions_and_restarts() {
    replay(recover_and_transfer);
}

#[test]
fn urgent_delivery() {
    replay(urgent);
}

#[test]
fn heartbeats_only_when_idle() {
    replay(silence);
}

// #3546.4. Exercise the frame and mux checks separately, with a full
// channel table. A fatal record must end each channel exactly once.
fn rubbish(seed: u64) {
    let mut pair = Pair::new(seed, carrier());
    pair.run(20);
    let a = pair.connected();
    let now = pair.net.now();
    let index = seed as usize % 2;
    let victim = &mut pair.peers[index];
    for _ in 0..settings().mux.channels {
        victim.open(now);
    }
    assert!(victim.session.open(now).is_err());
    let mut input = [0; BLOCK];
    for b in &mut input {
        *b = pair.net.sample() as u8;
    }
    let length = if seed % 4 < 2 {
        input[0] = 0xff;
        input.len()
    } else {
        // Each side has read exactly two handshake controls.
        let mut writer = frame::Writer::new(settings().frame).unwrap();
        let head = frame::MessageHead {
            kind: frame::Kind::Data,
            session: victim.session.live().unwrap().1,
            channel: ChannelId(0),
            sequence: 2,
        };
        let len = 1 + pair.net.sample() as usize % (BLOCK - frame::HEADER_LEN);
        input[0] = 0xff;
        writer
            .start(now, head, 0, len as u32, &input[..len])
            .unwrap();
        writer.write(now, &mut input)
    };
    let cut = 1 + pair.net.sample() as usize % (frame::HEADER_LEN - 1);

    assert_eq!(
        victim.session.read(now, a, &input[..cut], |_| panic!()),
        Ok(cut)
    );
    assert!(
        victim
            .session
            .read(now, a, &input[cut..length], |_| panic!())
            .is_err()
    );
    victim.actions(&mut pair.net);
    assert_eq!(victim.ends.len(), settings().mux.channels);
    assert!(victim.ends.iter().all(|(_, r)| *r == Reason::Protocol));
    assert!(victim.session.read(now, a, &input, |_| panic!()).is_err());
    pair.run(200);
    assert_ne!(pair.connected(), a);
}

#[test]
fn malformed_input_retires_the_path() {
    replay(rubbish);
}
