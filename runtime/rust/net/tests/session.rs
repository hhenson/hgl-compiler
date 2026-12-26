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
            max_pending_bytes: BLOCK as u32,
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
                Event::Live(a, s) => assert_eq!(self.session.live(), Some((a, s))),
                Event::End(id, why) => {
                    self.streams.remove(&id).expect("one end per open");
                    self.ends.push((id, why));
                }
                Event::Dead(..) => assert!(self.streams.is_empty()),
                Event::Renew => panic!("unexpected counter exhaustion"),
            }
        }
    }

    fn read(&mut self, now: Time, a: link::Attempt, mut bytes: &[u8]) {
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
            self.writes.push((net.now(), n));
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
                network::Event::Read(bytes) => peer.read(now, a, &bytes),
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
        let a = self.peers[0].session.live().unwrap();
        assert_eq!(self.peers[1].session.live(), Some(a));
        a.0
    }
}

// #3546.1–2. Simultaneous dials, an interrupted prefix, then a clean transfer.
#[test]
fn recover_and_transfer() {
    for seed in 0..64 {
        let mut pair = Pair::new(seed, carrier());
        pair.run(32);
        let a = pair.connected();
        let now = pair.net.now();
        let id = pair.peers[0].open(now);
        pair.peers[0].send(now, id, 100_000);
        pair.run(12);
        let [x, y] = pair.peers.each_ref().map(|p| p.id);
        match seed % 5 {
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
            _ => pair.restart(0),
        }
        pair.run(90);
        if !pair.peers[1].alive {
            pair.restart(1);
        }
        pair.net.heal();
        pair.run(200);
        pair.connected();
        for p in &pair.peers {
            assert!(p.streams.is_empty());
        }
        let now = pair.net.now();
        let id = pair.peers[1].open(now);
        pair.peers[1].send(now, id, 2048);
        pair.run(110);
        assert_eq!(pair.peers[0].streams[&id].received, 2048);
        pair.peers[1].session.close(pair.net.now(), id).unwrap();
        pair.run(20);
        for p in &pair.peers {
            assert!(p.streams.is_empty());
        }
    }
}
