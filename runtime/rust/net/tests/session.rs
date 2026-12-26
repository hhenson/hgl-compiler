//! #3546. Two real sessions on a scripted, byte-only carrier.
mod network;

use hgl_net::{
    ChannelId, ProcessId, SessionId, Time, frame, link, mux,
    session::{Event, Reason, Session, Settings},
};
use network::Network;
use std::{collections::BTreeMap, time::Duration};

const MS: Duration = Duration::from_millis(1);
const BLOCK: usize = 192;
const HEADER: usize = frame::HEADER_LEN + mux::HEADER;
// The largest control is an offer with three further u32 fields.
const CONTROL: usize = HEADER + 12;
const URGENT: usize = 32;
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
            queue_bytes: BLOCK + CONTROL + HEADER + URGENT,
            control_bytes: CONTROL,
            ..Default::default()
        },
    }
}

// #3546 uses local write completions. Even a valid #3530 receipt budget
// would reject the first drain after the carrier had committed bytes.
#[test]
fn session_requires_local_completions() {
    let (local, peer) = (ProcessId(1), ProcessId(2));
    let mut s = Settings::default();
    assert!(Session::new(local, peer, s).is_ok());
    s.mux.receipt_slots = 8;
    s.mux.envelope_bytes = frame::HEADER_LEN;
    assert!(mux::Mux::new(s.mux, hgl_net::SessionId(1), local, peer).is_ok());
    // The session reports the incompatible mode before layer validation,
    // even if the slot budget itself would fail the mux check.
    for slots in [8, 1] {
        s.mux.receipt_slots = slots;
        assert_eq!(
            Session::new(local, peer, s).err(),
            Some(hgl_net::Error::Malformed(
                "session requires local completions"
            ))
        );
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
    accepted: bool,
    granted: bool,
    released: usize,
    complete: usize,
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
    aborted: Vec<(ChannelId, [u8; mux::ABORT_BYTES], usize, usize)>,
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
            aborted: vec![],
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
            let mut last = false;
            let n = self
                .session
                .read(now, a, bytes, |event| match event {
                    mux::Event::Opened(id) => {
                        assert!(self.streams.insert(id, Stream::default()).is_none());
                    }
                    mux::Event::Accepted(id) => self.streams.get_mut(&id).unwrap().accepted = true,
                    mux::Event::Granted(id) => self.streams.get_mut(&id).unwrap().granted = true,
                    mux::Event::Released(id) => {
                        let s = self.streams.get_mut(&id).unwrap();
                        s.released += 1;
                        s.granted = false;
                    }
                    mux::Event::Offered(id, _) => assert!(self.streams.contains_key(&id)),
                    mux::Event::Aborted(id, payload) => {
                        let s = self.streams.remove(&id).expect("abort once");
                        assert!(s.complete < s.received);
                        self.aborted.push((id, payload, s.complete, s.received));
                    }
                    mux::Event::Rejected(_) | mux::Event::Declined(_) | mux::Event::Refused(_) => {
                        panic!("unexpected refusal {event:?}")
                    }
                    mux::Event::Last(id, data) | mux::Event::Data(id, data) => {
                        last = matches!(event, mux::Event::Last(..));
                        let s = self
                            .streams
                            .get_mut(&id)
                            .expect("data inside open interval");
                        for &b in data {
                            assert_eq!(b, byte(self.other, id, s.received));
                            s.received += 1;
                        }
                        if last {
                            s.complete = s.received;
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
                if last {
                    self.session.release(now, id).unwrap();
                }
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
            self.actions(net);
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

    fn deliver(&mut self) {
        let now = self.net.now();
        while let Some((id, a, event)) = self.net.poll() {
            let peer = self.peers.iter_mut().find(|p| p.id == id).unwrap();
            assert!(peer.alive);
            match event {
                network::Event::Open(accepted) => {
                    assert!(accepted <= now);
                    if peer.session.opened(now, a, accepted).is_err() {
                        self.net.close(id, a);
                    }
                }
                network::Event::Read(bytes) => peer.read(&mut self.net, a, &bytes),
                network::Event::Broken => peer.session.broken(now, a).unwrap(),
            }
            peer.actions(&mut self.net);
        }
    }

    fn step(&mut self) {
        self.deliver();
        let now = self.net.now();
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

// #3546.3 and #3530.3. Without a dedicated slot, Q plus at most one turn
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
    pair.run(16 + (seed % 12) as usize);
    assert!(pair.peers[0].streams[&small].accepted);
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

// #3546.3, hgl_std#134 §4. Use the actual mux admission bound for
// scheduled blocks. Seven competing turns take longer than the bound.
// With one tick of transit, a write in tick t arrives at t+1.
fn periodic(seed: u64) {
    let config = network::Settings {
        spread: 0,
        ..carrier()
    };
    let mut pair = Pair::new(seed, config);
    pair.run(16);
    let a = pair.connected();
    let now = pair.net.now();
    let sender = &mut pair.peers[0];
    let drain = MS * settings().mux.queue_bytes.div_ceil(config.rate) as u32;
    let slots = mux::UrgentSlots {
        count: 1,
        drain,
        extra: Duration::ZERO,
    };
    let period = 2 * drain;
    let bound = sender
        .session
        .admit_urgent(slots, 1, period, URGENT)
        .unwrap();
    assert_eq!(bound, period);
    let small = sender.open(now);
    for _ in 1..settings().mux.channels {
        let id = sender.open(now);
        sender.send(now, id, 1 << 20);
    }
    pair.run(32 + seed as usize % 12);
    assert!(pair.peers[0].streams.values().all(|s| s.accepted));
    for turn in 1..=3 {
        let due = pair.net.now();
        let sender = &mut pair.peers[0];
        sender.streams.get_mut(&small).unwrap().remaining = URGENT;
        sender.session.ready_urgent(due, small).unwrap();
        pair.run(bound.as_millis() as usize);
        pair.deliver();
        assert_eq!(pair.peers[1].streams[&small].received, turn * URGENT);
    }
    assert_eq!(pair.connected(), a);
    for (&id, stream) in &pair.peers[0].streams {
        if id != small {
            assert!(stream.remaining > 0 && pair.peers[1].streams[&id].received > 0);
        }
    }
}

#[test]
fn admitted_turns_meet_the_scheduled_bound() {
    replay(periodic);
}

fn dial(session: &mut Session) -> link::Attempt {
    session.tick(Time::default(), 0).unwrap();
    let Some(Event::Dial(a)) = session.poll() else {
        panic!("missing initial dial")
    };
    a
}

fn handshake(session: &mut Session, now: Time, a: link::Attempt) -> Vec<u8> {
    let mut buf = [0; BLOCK];
    let n = session.write(now, a, &mut buf, |_, _| panic!()).unwrap();
    assert!(n > frame::HEADER_LEN);
    buf[..n].to_vec()
}

// A repeated link message still needs a fresh frame sequence (#3529).
fn repeat(
    session: &mut Session,
    now: Time,
    a: link::Attempt,
    sequence: u64,
    message: link::Message,
) {
    let mut writer = frame::Writer::new(settings().frame).unwrap();
    let mut buf = [0; BLOCK];
    let bytes = message.encode();
    let head = frame::MessageHead {
        kind: frame::Kind::Control,
        session: SessionId(0),
        channel: ChannelId(0),
        sequence,
    };
    writer
        .start(now, head, 0, bytes.len() as u32, &bytes)
        .unwrap();
    let n = writer.write(now, &mut buf);
    assert_eq!(session.read(now, a, &buf[..n], |_| panic!()), Ok(n));
}

// #3528.2, #3546.1, #3642. The first close is still in flight when H
// receives both choices. Its single reply slot must follow the winner.
#[test]
fn crossed_choices_replace_the_unsent_accept() {
    let (l, h) = (ProcessId(1), ProcessId(2));
    let mut low = Session::new(l, h, settings()).unwrap();
    let mut high = Session::new(h, l, settings()).unwrap();
    let (first, winner) = (dial(&mut low), dial(&mut high));
    let opened = Time(MS);
    low.opened(opened, first, opened).unwrap();
    let old = handshake(&mut low, opened, first);
    low.broken(opened, first).unwrap();
    assert_eq!(low.poll(), Some(Event::Close(first)));
    low.opened(opened, winner, opened).unwrap();
    let new = handshake(&mut low, opened, winner);

    let now = Time(2 * MS);
    high.opened(now, first, opened).unwrap();
    high.opened(now, winner, opened).unwrap();
    assert_eq!(high.read(now, first, &old, |_| panic!()), Ok(old.len()));
    assert_eq!(high.read(now, winner, &new, |_| panic!()), Ok(new.len()));
    assert_eq!(high.poll(), Some(Event::Close(first)));
    let accept = handshake(&mut high, now, winner);
    low.read(now, winner, &accept, |_| panic!()).unwrap();
    let confirm = handshake(&mut low, now, winner);
    high.read(now, winner, &confirm, |_| panic!()).unwrap();
    // An earlier step repeated now cannot displace the final Confirmed.
    repeat(
        &mut high,
        now,
        winner,
        2,
        link::Message::Choose(SessionId(2)),
    );
    let confirmed = handshake(&mut high, now, winner);
    low.read(now, winner, &confirmed, |_| panic!()).unwrap();
    for session in [&mut low, &mut high] {
        assert_eq!(session.poll(), Some(Event::Live(winner, SessionId(2))));
    }
}

// #3546.3–4, #3642. Repeat a valid handshake record with fresh frame
// numbers. Even a continuous stream must leave the admitted turn available.
#[test]
fn live_replies_yield_to_admitted_turns() {
    use link::Message::{Accept, Choose, Confirm, Confirmed};
    for (side, repeats) in [(0, 1), (1, 1), (0, 87), (1, 87)] {
        let mut pair = Pair::new(
            0,
            network::Settings {
                spread: 0,
                ..carrier()
            },
        );
        pair.run(16);
        let a = pair.connected();
        let id = pair.peers[side].open(pair.net.now());
        pair.run(10);
        let now = pair.net.now();
        assert!(pair.peers[side].streams[&id].accepted);
        let session = &mut pair.peers[side].session;
        let (_, s) = session.live().unwrap();
        let period = MS * 24;
        session
            .admit_urgent(mux::UrgentSlots::default(), 1, period, URGENT)
            .unwrap();
        session.ready_urgent(now, id).unwrap();

        // Two incoming handshake frames, then the mux ACCEPT.
        for sequence in 3..3 + repeats {
            let message = match (side, sequence % 2) {
                (0, _) => Accept(s),
                (_, 0) => Choose(s),
                _ => Confirm(s),
            };
            repeat(session, now, a, sequence, message);
        }
        let mut buf = [0; BLOCK];
        let n = session
            .write(now, a, &mut buf, |channel, out| {
                assert_eq!(channel, id);
                out[..URGENT].fill(1);
                mux::Fill {
                    written: URGENT,
                    more: false,
                }
            })
            .unwrap();
        assert_eq!(n, HEADER + URGENT);
        assert_eq!(mux::record_channel(&buf[frame::HEADER_LEN..n]), Ok(id));
        // hgl_std#134 §3. Answer duplicates once the writer is idle.
        let reply = handshake(session, now, a);
        let expected = if side == 0 { Confirm(s) } else { Confirmed(s) };
        assert_eq!(
            link::Message::decode(&reply[frame::HEADER_LEN..]),
            Ok(expected)
        );
        assert_eq!(session.write(now, a, &mut buf, |_, _| panic!()), Ok(0));
    }
}

// #3528.4, #3546.1, hgl_std#134 §3. The higher peer missed choice 2.
// A late authenticated retry still retires 1 and its staged channel bytes.
#[test]
fn expired_retry_retires_the_channel_and_its_staged_write() {
    for through in [2, u64::MAX] {
        let mut pair = Pair::new(0, carrier());
        pair.run(90);
        let old = pair.connected();
        let now = pair.net.now();
        let high = &mut pair.peers[1];
        let (_, session) = high.session.live().unwrap();
        let id = high.open(now);
        let s = &mut high.session;
        let mut bytes = [0; BLOCK];
        let n = s.prepare(now, old, &mut bytes, |_, _| panic!()).unwrap();
        assert_eq!(n, HEADER);
        let retry = link::Attempt {
            from: high.other,
            to: high.id,
            number: 2,
            replaces: Some(hgl_net::SessionId(through)),
        };
        s.opened(now, retry, Time::default()).unwrap();
        assert_eq!(s.poll(), Some(Event::End(id, Reason::Replaced)));
        assert_eq!(s.poll(), Some(Event::Dead(old, session)));
        assert_eq!(s.poll(), Some(Event::Close(old)));
        assert_eq!(s.poll(), Some(Event::Close(retry)));
        if through == u64::MAX {
            assert_eq!(s.poll(), Some(Event::Renew));
            assert_eq!(s.deadline(), None);
        }
        assert_eq!(s.poll(), None);
        assert!(s.written(now, old, n).is_err());
        assert!(s.prepare(now, retry, &mut bytes, |_, _| panic!()).is_err());
        assert_eq!(s.live(), None);
    }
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
    let [victim, sender] = if index == 0 {
        pair.peers.each_mut()
    } else {
        let [left, right] = pair.peers.each_mut();
        [right, left]
    };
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
        // Corrupt only the tag of a real OPEN, leaving both channel
        // numbers intact so that the record reaches the mux decoder.
        sender.open(now);
        let len = sender
            .session
            .write(now, a, &mut input, |_, _| panic!())
            .unwrap();
        input[frame::HEADER_LEN] = 0xff;
        len
    };
    let cut = 1 + pair.net.sample() as usize % (frame::HEADER_LEN - 1);

    assert_eq!(
        victim.session.read(now, a, &input[..cut], |_| panic!()),
        Ok(cut)
    );
    let error = victim
        .session
        .read(now, a, &input[cut..length], |_| panic!())
        .unwrap_err();
    assert_eq!(
        error,
        hgl_net::Error::Malformed(if seed % 4 < 2 {
            "frame version"
        } else {
            "mux control"
        })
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

// #3528.2 and #3546.1. The two cursors are independent: a complete
// carrier write can still leave bytes in the frame writer and vice versa.
#[test]
fn confirmation_needs_both_cursors_and_the_original_deadline() {
    for finish in [false, true] {
        let mut pair = Pair::new(
            0,
            network::Settings {
                rate: BLOCK,
                buffer: BLOCK,
                spread: 0,
                ..carrier()
            },
        );
        pair.run(4);
        pair.deliver();
        let now = pair.net.now();
        let a = pair
            .net
            .writable()
            .into_iter()
            .find(|(id, _, _)| *id == pair.peers[1].id)
            .unwrap()
            .1;
        let high = &mut pair.peers[1].session;
        let mut bytes = [0; BLOCK];
        let first = high
            .prepare(now, a, &mut bytes[..1], |_, _| panic!())
            .unwrap();
        assert_eq!(first, 1);
        high.written(now, a, first).unwrap();
        assert!(high.open(now).is_err());
        let rest = high
            .prepare(now, a, &mut bytes[first..], |_, _| panic!())
            .unwrap();
        assert!(rest > 1);
        assert!(high.written(now, a, rest + 1).is_err());
        high.written(now, a, rest - 1).unwrap();
        assert!(high.prepare(now, a, &mut bytes, |_, _| panic!()).is_err());
        assert_eq!(high.live(), None);
        assert_eq!(high.poll(), None);
        // The accept was at zero and the open was at one.
        let deadline = Time(settings().link.handshake);
        assert_eq!(high.deadline(), Some(deadline));
        if finish {
            high.written(deadline, a, 1).unwrap();
            assert!(matches!(high.poll(), Some(Event::Live(path, _)) if path == a));
            assert!(high.open(deadline).is_ok());
        } else {
            high.tick(deadline, 0).unwrap();
            assert_eq!(high.poll(), Some(Event::Close(a)));
            assert!(high.written(deadline, a, 1).is_err());
            assert_eq!(high.live(), None);
        }
    }
}

// #3546.2. Keep the entire valid inner OPEN but route it to another
// channel in the outer frame. Neither an Opened nor an ACCEPT may escape.
#[test]
fn frame_channel_must_agree_before_admission() {
    let mut pair = Pair::new(1, carrier());
    pair.run(20);
    let a = pair.connected();
    let now = pair.net.now();
    let [sender, receiver] = &mut pair.peers;
    let id = sender.open(now);
    let mut bytes = [0; BLOCK];
    let n = sender
        .session
        .write(now, a, &mut bytes, |_, _| panic!())
        .unwrap();
    // Read the independent frame head after the two handshake records.
    // Channel follows version, kind and session in the v1 header (#3529).
    assert_eq!(&bytes[10..18], &id.0.to_be_bytes());
    assert_eq!(mux::record_channel(&bytes[frame::HEADER_LEN..n]), Ok(id));
    bytes[10..18].copy_from_slice(&(id.0 + 2).to_be_bytes());
    assert_eq!(
        receiver.session.read(now, a, &bytes[..n], |_| panic!()),
        Err(hgl_net::Error::Malformed("record channel"))
    );
    receiver.actions(&mut pair.net);
    assert!(receiver.ends.is_empty());
    assert!(receiver.session.live().is_none());
}

// #3530.2 and #3546.2. Return credit after each copy, release only on
// Last. Reuse the same slot and abort mid-frame on the second transfer.
fn sized(seed: u64) {
    let mut pair = Pair::new(seed, carrier());
    pair.run(20);
    let a = pair.connected();
    let now = pair.net.now();
    let sender = &mut pair.peers[0];
    let id = sender.session.open_sized(now).unwrap();
    sender.streams.insert(id, Stream::default());
    pair.run(12);
    let size = 2 * settings().mux.window + 1 + seed as u32 % 125;
    let offer = mux::Offer {
        size: mux::Size {
            encoded: size,
            decoded: size,
        },
        reply: None,
    };
    for round in 0..2 {
        let now = pair.net.now();
        let sender = &mut pair.peers[0];
        assert!(sender.streams[&id].accepted);
        assert_eq!(sender.streams[&id].released, round);
        sender.session.offer(now, id, offer).unwrap();
        assert!(sender.session.ready(now, id).is_err());
        pair.run(12);
        assert!(pair.peers[0].streams[&id].granted);
        pair.peers[0].send(pair.net.now(), id, size as usize);
        if round == 0 {
            pair.run(130);
            assert_eq!(pair.peers[1].streams[&id].complete, size as usize);
        } else {
            pair.run(7);
            let submitted = pair.peers[0].streams[&id].sent;
            assert!(submitted > size as usize && submitted < 2 * size as usize);
            let payload = [seed as u8; mux::ABORT_BYTES];
            pair.peers[0]
                .session
                .abort(pair.net.now(), id, payload)
                .unwrap();
            pair.run(30);
            assert_eq!(
                pair.peers[1].aborted,
                [(id, payload, size as usize, submitted)]
            );
            assert_eq!(pair.connected(), a);
            assert!(pair.peers.iter().all(|p| p.streams.is_empty()));
        }
    }
}

#[test]
fn sized_transfers_cross_windows_and_abort_in_order() {
    replay(sized);
}

// #3546.5. A stalled carrier holds a complete staged frame past S. The
// write that resumes it must start a fresh interval even after tick.
#[test]
fn staged_open_does_not_reset_the_idle_timer() {
    let mut pair = Pair::new(0, carrier());
    pair.run(20);
    let a = pair.connected();
    let now = pair.net.now();
    let peer = &mut pair.peers[0];
    let due = peer.live_since.unwrap().after(MS * IDLE);
    peer.open(now);
    let s = &mut peer.session;
    let mut buf = [0; BLOCK];
    let n = s.prepare(now, a, &mut buf, |_, _| panic!()).unwrap();
    assert_eq!(n, HEADER);
    assert_eq!(s.deadline(), Some(due));
    s.tick(due, 0).unwrap();
    s.written(due, a, 1).unwrap();
    assert_eq!(s.deadline(), Some(due.after(MS * IDLE)));
    let resumed = due.after(MS);
    s.written(resumed, a, n - 1).unwrap();
    assert_eq!(s.write(resumed, a, &mut buf, |_, _| panic!()), Ok(0));
    assert_eq!(s.deadline(), Some(resumed.after(MS * IDLE)));
}
