//! Virtual time and complete discovery messages only (hgl-compiler#3534).
use hgl_net::locator::{Action, Client, Fence, Locator, Notice, Owner, Peer, Settings, Traffic};
use hgl_net::{ProcessId, SessionId, Time};
use std::time::Duration;

fn at(ms: u64) -> Time {
    Time(Duration::from_millis(ms))
}
const A: usize = 0;
const B: usize = 1;
const NAME: &str = "shop";

fn process(i: usize) -> ProcessId {
    ProcessId(i as u128 + 1)
}
fn peer(i: usize) -> Peer {
    Peer {
        process: process(i),
        session: SessionId(i as u64 + 1),
    }
}
fn settings() -> Settings {
    Settings {
        collect: Duration::ZERO,
        ..Settings::default()
    }
}

struct World {
    locator: Locator,
    clients: [Client; 3],
    now: Time,
}

impl World {
    fn new(s: Settings) -> Self {
        let mut locator = Locator::new(at(0), 1, s).unwrap();
        let clients = std::array::from_fn(|i| {
            locator.connect(at(0), peer(i)).unwrap();
            let mut c = Client::new(process(i), s).unwrap();
            c.connect(at(0), peer(i).session, Duration::ZERO).unwrap();
            c
        });
        Self {
            locator,
            clients,
            now: at(0),
        }
    }

    fn tick(&mut self, ms: u64) {
        self.now = at(ms);
        self.locator.tick(self.now).unwrap();
        for c in &mut self.clients {
            c.tick(self.now);
        }
    }

    fn request(&mut self, i: usize) -> Vec<u8> {
        let Some(Traffic::Send(_, bytes)) = self.clients[i].poll(self.now) else {
            panic!("expected request")
        };
        bytes
    }

    fn deliver(&mut self, i: usize) {
        let bytes = self.request(i);
        self.locator
            .receive(self.now, peer(i), &bytes, |_, _| true)
            .unwrap();
    }

    fn response(&mut self, i: usize) -> Vec<u8> {
        let Some(Action::Session(Traffic::Send(to, bytes))) = self.locator.poll(self.now).unwrap()
        else {
            panic!("expected reply")
        };
        assert_eq!(to, peer(i));
        bytes
    }

    fn notice(&mut self, i: usize) -> Option<Notice> {
        let bytes = self.response(i);
        self.clients[i].receive(self.now, peer(i), &bytes).unwrap()
    }

    fn challenge(&mut self) -> (Owner, Vec<u8>) {
        let Some(Action::Challenge(owner, bytes)) = self.locator.poll(self.now).unwrap() else {
            panic!("expected a direct check")
        };
        (owner, bytes)
    }

    fn claim(&mut self, i: usize) {
        self.clients[i].register(self.now, NAME, "host:42").unwrap();
        self.deliver(i);
    }

    fn grant_a(&mut self) -> Owner {
        self.claim(A);
        let owner = self.locator.owner(NAME).unwrap().clone();
        assert_eq!(
            self.notice(A),
            Some(Notice::Granted(NAME.into(), owner.grant))
        );
        self.deliver(A);
        owner
    }
}

// #3534.1,2,6. A fresh process at the same address cannot answer for A.
#[test]
fn only_a_timely_graph_answer_keeps_the_name() {
    for ms in [999, 1000, 1100] {
        let mut w = World::new(settings());
        let first = w.grant_a();
        w.claim(B);
        let (target, check) = w.challenge();
        assert_eq!(target, first);
        assert!(w.clients[B].answer(at(0), &check).is_err());
        let reply = w.clients[A].answer(at(0), &check).unwrap();
        assert!(w.locator.answer(at(0), process(B), &reply).is_err());
        w.tick(ms);
        let result = w.locator.answer(w.now, process(A), &reply);
        if ms < 1000 {
            result.unwrap();
            assert_eq!(w.locator.owner(NAME), Some(&first));
            assert_eq!(w.notice(B), Some(Notice::Rejected(NAME.into(), first)));
        } else {
            assert!(result.is_err());
            let next = w.locator.owner(NAME).unwrap().clone();
            assert!(next.grant > first.grant);
            assert_eq!(next.process, process(B));
            assert_eq!(
                w.notice(A),
                Some(Notice::Retired(NAME.into(), next.clone()))
            );
            assert_eq!(w.notice(B), Some(Notice::Granted(NAME.into(), next.grant)));
            let mut receiver = Fence::default();
            assert!(receiver.accept(next.process, next.grant));
            assert!(!receiver.accept(first.process, first.grant));
            assert!(!receiver.accept(first.process, next.grant));
        }
    }
}

const CALLER: usize = 2;

fn rejoin(w: &mut World, i: usize, delay: u64) -> Peer {
    let fresh = Peer {
        session: SessionId(10 + i as u64),
        ..peer(i)
    };
    w.clients[i]
        .connect(w.now, fresh.session, Duration::from_millis(delay))
        .unwrap();
    w.locator.connect(w.now, fresh).unwrap();
    fresh
}

// #3534.3,4. Lose discovery while the old and new owners each serve.
// Their reports can arrive in either order. Only the losing name ends.
#[test]
fn recovery_collects_both_orders_and_preserves_unrelated_service() {
    for order in [[A, B], [B, A]] {
        let mut w = World::new(settings());
        let old = w.grant_a();
        w.clients[A].register(w.now, "other", "host:42").unwrap();
        w.deliver(A);
        let other = w.locator.owner("other").unwrap().grant;
        assert_eq!(w.notice(A), Some(Notice::Granted("other".into(), other)));
        w.locator.disconnect(w.now, peer(A)).unwrap();
        w.clients[A].disconnect(w.now, peer(A)).unwrap();
        w.claim(B);
        assert_eq!(w.challenge().0, old);
        w.tick(1000);
        let new = w.locator.owner(NAME).unwrap().clone();
        assert_eq!(w.notice(B), Some(Notice::Granted(NAME.into(), new.grant)));
        for i in [B, CALLER] {
            w.clients[i].disconnect(w.now, peer(i)).unwrap();
        }
        assert_eq!(w.clients[A].serving(NAME), Some(old.grant));
        w.clients[CALLER].register(w.now, "new", "there").unwrap();
        w.clients[CALLER].watch(w.now, NAME).unwrap();
        assert_eq!(w.clients[CALLER].poll(w.now), None);

        let s = Settings {
            collect: Duration::from_secs(1),
            ..settings()
        };
        w.locator = Locator::new(w.now, 2, s).unwrap();
        assert_eq!(w.locator.owner(NAME), None);
        let peers: [Peer; 3] = std::array::from_fn(|i| rejoin(&mut w, i, 100 * (i as u64 + 1)));
        for (i, p) in peers.iter().enumerate() {
            assert_eq!(w.clients[i].deadline(), Some(at(1100 + i as u64 * 100)));
            assert_eq!(w.clients[i].poll(w.now), None);
            assert!(w.clients[i].disconnect(w.now, peer(i)).is_err());
            assert_eq!(p.process, process(i));
        }
        w.tick(1300);
        for i in [CALLER, order[0], order[1]] {
            while let Some(Traffic::Send(_, bytes)) = w.clients[i].poll(w.now) {
                w.locator
                    .receive(w.now, peers[i], &bytes, |name, o| {
                        if name == "other" {
                            o.grant == other
                        } else {
                            o == &new || o == &old
                        }
                    })
                    .unwrap();
            }
        }
        assert_eq!(w.locator.owner(NAME), Some(&new));
        w.tick(1999);
        assert_eq!(w.locator.owner("new"), None);
        let mut notices = vec![];
        while let Some(Action::Session(Traffic::Send(to, bytes))) = w.locator.poll(w.now).unwrap() {
            let i = peers.iter().position(|p| *p == to).unwrap();
            notices.extend(w.clients[i].receive(w.now, to, &bytes).unwrap());
        }
        assert_eq!(notices, [Notice::Retired(NAME.into(), new.clone())]);
        assert_eq!(w.clients[A].serving(NAME), None);
        assert_eq!(w.clients[A].serving("other"), Some(other));
        w.tick(2000);
        let fresh = w.locator.owner("new").unwrap().grant;
        assert!(fresh > new.grant);
        assert_eq!(
            w.notice_from(peers[CALLER]),
            Some(Notice::Current(NAME.into(), Some(new)))
        );
        assert_eq!(
            w.notice_from(peers[CALLER]),
            Some(Notice::Granted("new".into(), fresh))
        );
    }
}

impl World {
    fn notice_from(&mut self, p: Peer) -> Option<Notice> {
        let Some(Action::Session(Traffic::Send(to, bytes))) = self.locator.poll(self.now).unwrap()
        else {
            panic!("expected reply")
        };
        assert_eq!(to, p);
        self.clients[p.process.0 as usize - 1]
            .receive(self.now, p, &bytes)
            .unwrap()
    }
}

// #3534.3,4. A discovery reconnect can race the timeout on the old grant.
#[test]
fn retirement_during_reconnect_is_reported_once() {
    let mut w = World::new(settings());
    w.grant_a();
    w.claim(B);
    w.challenge();
    w.locator.disconnect(w.now, peer(A)).unwrap();
    w.clients[A].disconnect(w.now, peer(A)).unwrap();
    let a = rejoin(&mut w, A, 1500);
    w.tick(1000);
    assert!(matches!(w.notice(B), Some(Notice::Granted(..))));
    w.deliver(B);
    w.tick(1500);
    let report = w.request(A);
    w.locator.receive(w.now, a, &report, |_, _| true).unwrap();
    assert!(matches!(w.notice_from(a), Some(Notice::Retired(..))));
    assert_eq!(w.locator.poll(w.now).unwrap(), None);
}

// #3534.5. Deliver the second change before the snapshot. Lose its first
// retry and duplicate the snapshot. A gap is never acknowledged as filled.
#[test]
fn a_watch_repairs_gaps_then_refreshes_the_exact_route() {
    let mut w = World::new(settings());
    let old = w.grant_a();
    w.clients[CALLER].watch(w.now, NAME).unwrap();
    w.deliver(CALLER);
    let snapshot = w.response(CALLER);
    w.claim(B);
    w.challenge();
    w.tick(1000);
    let new = w.locator.owner(NAME).unwrap().clone();
    w.notice(A);
    w.notice(B);
    w.deliver(A);
    w.deliver(B);
    let _lost = w.response(CALLER);
    let change = w.response(CALLER);
    let c = &mut w.clients[CALLER];
    let p = peer(CALLER);
    assert_eq!(c.receive(w.now, p, &change), Ok(None));
    assert_eq!(
        c.receive(w.now, p, &snapshot),
        Ok(Some(Notice::Current(NAME.into(), Some(old))))
    );
    assert_eq!(c.receive(w.now, p, &snapshot), Ok(None));
    w.deliver(CALLER);
    w.tick(1500);
    assert_eq!(
        w.notice(CALLER),
        Some(Notice::Current(NAME.into(), Some(new.clone())))
    );
    assert_eq!(w.clients[CALLER].receive(w.now, p, &change), Ok(None));
    w.clients[CALLER].disconnect(w.now, p).unwrap();
    w.locator.disconnect(w.now, p).unwrap();
    assert_eq!(w.clients[CALLER].known(NAME), Some(&new));
    let fresh = rejoin(&mut w, CALLER, 0);
    assert!(w.clients[CALLER].receive(w.now, fresh, &snapshot).is_err());
    let bytes = w.request(CALLER);
    w.locator
        .receive(w.now, fresh, &bytes, |_, _| false)
        .unwrap();
    assert_eq!(
        w.notice_from(fresh),
        Some(Notice::Current(NAME.into(), Some(new)))
    );
}

// #3534.1–6. Real messages in both directions, including direct checks.
// A restart leaves old packets in flight. The oracle remembers issued grants
// across directory loss, as an authenticated grant verifier would.
#[derive(Clone, Debug)]
enum Packet {
    Request(Peer, Vec<u8>),
    Response(Peer, Vec<u8>),
    Check(ProcessId, Vec<u8>),
    Answer(ProcessId, Vec<u8>),
}

struct Model {
    w: World,
    peers: [Peer; 3],
    epoch: u32,
    serial: u64,
    packets: Vec<Packet>,
    issued: Vec<Owner>,
    seen: Vec<Option<Owner>>,
    highest: Option<hgl_net::Grant>,
    stale: bool,
    s: Settings,
}

impl Model {
    fn start() -> Self {
        let s = Settings {
            retry: Duration::from_millis(50),
            check: Duration::from_millis(100),
            collect: Duration::from_millis(75),
            heartbeat: Duration::from_millis(250),
            ..settings()
        };
        let mut w = World::new(s);
        for i in [A, B] {
            w.clients[i].register(w.now, NAME, "same").unwrap();
        }
        w.clients[CALLER].watch(w.now, NAME).unwrap();
        let mut m = Self {
            w,
            peers: std::array::from_fn(peer),
            epoch: 1,
            serial: 3,
            packets: vec![],
            issued: vec![],
            seen: vec![],
            highest: None,
            stale: false,
            s,
        };
        m.drain();
        m
    }

    fn drain(&mut self) {
        if let Some(o) = self.w.locator.owner(NAME) {
            if let Some(old) = self.issued.iter().find(|old| old.grant == o.grant) {
                assert_eq!(old, o, "grant reused");
            } else {
                assert!(self.issued.last().is_none_or(|old| old.grant < o.grant));
                self.issued.push(o.clone());
            }
        }
        let now = self.w.now;
        for c in &mut self.w.clients {
            while let Some(action) = c.poll(now) {
                let Traffic::Send(p, b) = action else {
                    panic!("unexpected close")
                };
                self.packets.push(Packet::Request(p, b));
            }
        }
        while let Some(action) = self.w.locator.poll(now).unwrap() {
            self.packets.push(match action {
                Action::Challenge(o, b) => Packet::Check(o.process, b),
                Action::Session(Traffic::Send(p, b)) => Packet::Response(p, b),
                _ => panic!("unexpected close"),
            });
        }
    }

    fn deliver(&mut self, packet: Packet, cut: bool) {
        let now = self.w.now;
        let part = |b: Vec<u8>| if cut { b[..b.len() / 2].to_vec() } else { b };
        match packet {
            Packet::Request(p, b) => {
                let result = self.w.locator.receive(now, p, &part(b), |name, o| {
                    name == NAME && self.issued.contains(o)
                });
                assert_eq!(
                    result.is_ok(),
                    !cut && self.peers.contains(&p),
                    "{result:?}"
                );
            }
            Packet::Response(p, b) => {
                let Some(i) = self.peers.iter().position(|q| q.process == p.process) else {
                    return;
                };
                let result = self.w.clients[i].receive(now, p, &part(b));
                if cut || self.peers[i] != p {
                    assert!(result.is_err());
                    return;
                }
                match result.unwrap() {
                    Some(Notice::Current(_, current)) => {
                        self.stale = false;
                        assert_eq!(i, CALLER);
                        if let Some(o) = &current {
                            assert!(self.issued.contains(o));
                            assert!(self.highest.is_none_or(|g| g <= o.grant));
                            self.highest = Some(o.grant);
                            assert!(
                                self.seen
                                    .last()
                                    .and_then(Option::as_ref)
                                    .is_none_or(|prev| prev.grant < o.grant)
                            );
                        } else {
                            assert!(self.seen.is_empty());
                        }
                        self.seen.push(current);
                    }
                    Some(Notice::Stale(_)) => {
                        assert!(self.highest.is_some());
                        assert!(self.w.clients[CALLER].known(NAME).is_none());
                        self.stale = true;
                    }
                    Some(Notice::Granted(_, g)) => {
                        assert!(
                            self.issued
                                .iter()
                                .any(|o| o.process == p.process && o.grant == g)
                        );
                    }
                    Some(Notice::Retired(..) | Notice::Rejected(..)) => {
                        assert_eq!(self.w.clients[i].serving(NAME), None)
                    }
                    None => {}
                }
            }
            Packet::Check(id, b) => {
                if let Some(i) = self.peers.iter().position(|p| p.process == id)
                    && let Ok(reply) = self.w.clients[i].answer(now, &part(b))
                {
                    assert!(!cut);
                    self.packets.push(Packet::Answer(id, reply));
                }
            }
            Packet::Answer(id, b) => {
                let before = self.w.locator.owner(NAME).cloned();
                if self.w.locator.answer(now, id, &part(b)).is_ok() {
                    assert!(!cut);
                    assert_eq!(before.as_ref().unwrap().process, id);
                    assert_eq!(before.as_ref(), self.w.locator.owner(NAME));
                }
            }
        }
    }

    fn reconnect(&mut self, i: usize, replace: bool, delay: u64) {
        let now = self.w.now;
        self.w.clients[i].disconnect(now, self.peers[i]).unwrap();
        self.serial += 1;
        let p = &mut self.peers[i];
        p.session = SessionId(self.serial);
        if replace {
            p.process = ProcessId(self.serial.into());
            self.w.clients[i] = Client::new(p.process, self.s).unwrap();
            if i == CALLER {
                self.w.clients[i].watch(now, NAME).unwrap();
                self.highest = None;
            } else {
                self.w.clients[i].register(now, NAME, "same").unwrap();
            }
        }
        self.w.locator.connect(now, *p).unwrap();
        self.w.clients[i]
            .connect(now, p.session, Duration::from_millis(delay))
            .unwrap();
        if i == CALLER {
            self.seen.clear();
            self.stale = false;
        }
    }

    fn restart(&mut self) {
        self.epoch += 1;
        self.w.locator = Locator::new(self.w.now, self.epoch, self.s).unwrap();
        for i in [A, B, CALLER] {
            self.reconnect(i, false, i as u64 * 25);
        }
    }

    fn step(&mut self, x: u64) {
        let i = (x as usize / 32) % 3;
        match x % 32 {
            0 => self.restart(),
            1 | 2 => {
                self.w
                    .locator
                    .disconnect(self.w.now, self.peers[i])
                    .unwrap();
                self.reconnect(i, i != CALLER && x % 32 == 1, 25);
            }
            3..=7 => self.advance(),
            _ if self.packets.is_empty() => self.advance(),
            event => {
                let index = (x >> 16) as usize % self.packets.len();
                let packet = self.packets.swap_remove(index);
                if event >= 12 {
                    if event < 16 {
                        self.packets.push(packet.clone());
                    }
                    self.deliver(packet, event >= 29);
                }
            }
        }
        self.drain();
    }

    fn advance(&mut self) {
        self.w.tick(self.w.now.0.as_millis() as u64 + 25);
    }

    fn heal(&mut self) {
        for _ in 0..20 {
            while let Some(packet) = self.packets.pop() {
                self.deliver(packet, false);
                self.drain();
            }
            self.advance();
            self.drain();
        }
        let current = self.w.locator.owner(NAME);
        let older = current.is_some_and(|o| Some(o.grant) < self.highest);
        assert_eq!(self.stale, older);
        if !older {
            assert_eq!(self.seen.last().map(Option::as_ref), Some(current));
        }
        assert_eq!(
            self.w.clients[CALLER].known(NAME),
            current.filter(|_| !older)
        );
        for i in [A, B] {
            if let Some(grant) = self.w.clients[i].serving(NAME) {
                assert_eq!(
                    current.map(|o| (o.grant, o.process)),
                    Some((grant, self.peers[i].process))
                );
            }
        }
    }
}

#[test]
fn two_claimants_and_one_watcher_survive_4096_schedules_to_depth_48() {
    for seed in 1..=4096_u64 {
        let mut x = seed;
        let mut m = Model::start();
        for _ in 0..48 {
            x = x
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            m.step(x >> 16);
        }
        m.heal();
    }
}

// #3534.1–6. Exhaust the event tree from the three initial sends. At each
// node choose any pending delivery or loss, the next timer, or a restart
// of any one of the four processes. Replay prefixes to avoid duplicating
// live services. Delays, cuts and duplicates also run in the longer model.
#[test]
fn every_order_of_delivery_loss_timer_and_restart_to_depth_four() {
    fn visit(path: &mut Vec<usize>) {
        let mut m = Model::start();
        for &choice in path.iter() {
            match choice {
                0 => m.restart(),
                1..=3 => {
                    let i = choice - 1;
                    m.w.locator.disconnect(m.w.now, m.peers[i]).unwrap();
                    m.reconnect(i, true, 0);
                }
                4 => {
                    let next =
                        m.w.clients
                            .iter()
                            .filter_map(Client::deadline)
                            .chain(m.w.locator.deadline())
                            .min()
                            .unwrap();
                    m.w.tick(next.0.as_millis() as u64);
                }
                _ => {
                    let packet = m.packets.swap_remove((choice - 5) / 2);
                    if choice % 2 == 1 {
                        m.deliver(packet, false);
                    }
                }
            }
            m.drain();
        }
        if path.len() == 4 {
            m.heal();
            return;
        }
        for choice in 0..5 + m.packets.len() * 2 {
            path.push(choice);
            visit(path);
            path.pop();
        }
    }
    visit(&mut vec![]);
}

// #3534.2,3. Fragments and ordinary sends defer the corresponding timer.
// A dead session closes exactly once. Neither end revokes a quiet grant.
#[test]
fn heartbeats_only_fill_silence_and_silence_never_revokes() {
    let mut w = World::new(settings());
    let first = w.grant_a();
    for i in [B, CALLER] {
        w.locator.disconnect(w.now, peer(i)).unwrap();
    }
    let p = peer(A);
    w.clients[A].activity(at(1500), p, false).unwrap();
    w.locator.activity(at(1500), p, true).unwrap();
    w.locator.activity(at(1700), p, false).unwrap();
    w.clients[A].activity(at(1700), p, true).unwrap();
    w.tick(2000);
    assert_eq!(w.clients[A].poll(w.now), None);
    assert_eq!(w.locator.poll(w.now).unwrap(), None);
    assert_eq!(w.clients[A].deadline(), Some(at(3500)));
    assert_eq!(w.locator.deadline(), Some(at(3700)));
    w.tick(3500);
    let beat = w.request(A);
    w.locator.receive(w.now, p, &beat, |_, _| false).unwrap();
    assert_eq!(w.clients[A].poll(w.now), None);
    w.tick(3700);
    let missed = w.response(A);
    w.tick(7950);
    assert_eq!(w.clients[A].poll(w.now), Some(Traffic::Close(p)));
    assert!(w.clients[A].receive(w.now, p, &missed).is_err());
    assert_eq!(w.clients[A].poll(w.now), None);
    assert_eq!(w.clients[A].serving(NAME), Some(first.grant));
    w.tick(9750);
    assert_eq!(
        w.locator.poll(w.now).unwrap(),
        Some(Action::Session(Traffic::Close(p)))
    );
    assert!(w.locator.receive(w.now, p, &beat, |_, _| true).is_err());
    assert_eq!(w.locator.owner(NAME), Some(&first));
    assert_eq!(w.locator.deadline(), None);
}

// #3534.2. No late result can settle a second claim on the same grant.
#[test]
fn each_claim_checks_the_current_holder_with_a_new_nonce() {
    let mut w = World::new(settings());
    w.grant_a();
    w.claim(B);
    let (first, check) = w.challenge();
    w.claim(CALLER);
    w.tick(500);
    assert_eq!(w.challenge(), (first.clone(), check.clone()));
    let reply = w.clients[A].answer(w.now, &check).unwrap();
    w.locator.answer(w.now, process(A), &reply).unwrap();
    let (target, second) = w.challenge();
    assert_eq!(target, first);
    assert_ne!(check, second);
    assert!(w.locator.answer(w.now, process(A), &reply).is_err());
    w.tick(1500);
    assert_eq!(w.locator.owner(NAME).unwrap().process, process(CALLER));
}

// #3534.1–6. Exercise every cut before allowing each complete packet through.
// Also give every message a duplicate now and a delayed copy after restart.
#[test]
fn every_message_cut_repeated_and_late() {
    let mut m = Model::start();
    let mut late = vec![];
    for step in 0..32 {
        if step == 16 {
            m.restart();
            m.drain();
        }
        while !m.packets.is_empty() {
            let packet = m.packets.remove(0);
            let bytes = match &packet {
                Packet::Request(_, b)
                | Packet::Response(_, b)
                | Packet::Check(_, b)
                | Packet::Answer(_, b) => b,
            };
            for cut in 0..bytes.len() {
                let input = &bytes[..cut];
                let now = m.w.now;
                match &packet {
                    Packet::Request(p, _) => {
                        assert!(m.w.locator.receive(now, *p, input, |_, _| true).is_err())
                    }
                    Packet::Response(p, _) => {
                        let i = m.peers.iter().position(|q| q == p).unwrap();
                        assert!(m.w.clients[i].receive(now, *p, input).is_err());
                    }
                    Packet::Check(id, _) => {
                        let i = m.peers.iter().position(|q| q.process == *id).unwrap();
                        assert!(m.w.clients[i].answer(now, input).is_err());
                    }
                    Packet::Answer(id, _) => assert!(m.w.locator.answer(now, *id, input).is_err()),
                }
            }
            late.push(packet.clone());
            m.deliver(packet.clone(), false);
            m.deliver(packet, false);
            m.drain();
        }
        m.advance();
        m.drain();
    }
    assert!(late.iter().any(|p| matches!(p, Packet::Answer(..))));
    m.restart();
    for packet in late {
        m.deliver(packet, false);
    }
    m.heal();
}

// #3534.1–6. Drop each send in turn, including both directions of the
// check, the empty lookup, both grants' traffic, heartbeats and recovery.
#[test]
fn lose_each_send_in_turn_and_converge() {
    fn run(drop_at: Option<usize>, silence: bool) -> usize {
        let mut m = Model::start();
        let mut sends = 0;
        for step in 0..36 {
            if step == 20 {
                m.restart();
                m.drain();
            }
            while !m.packets.is_empty() {
                let packet = m.packets.remove(0);
                sends += 1;
                if Some(sends) == drop_at || (silence && matches!(packet, Packet::Answer(..))) {
                    continue;
                }
                m.deliver(packet, false);
                m.drain();
            }
            m.advance();
            m.drain();
        }
        m.heal();
        sends
    }
    for silence in [true, false] {
        for drop_at in 1..=run(None, silence) {
            run(Some(drop_at), silence);
        }
    }
}

// #3534. Hard limits apply before allocation or installation. A lagging
// watcher loses its session without preventing the new owner's grant.
#[test]
fn bounds_and_overflow_are_local_to_the_offending_peer() {
    use hgl_net::Error;
    let mut w = World::new(Settings {
        names: 1,
        peers: 3,
        text: 8,
        window: 1,
        ..settings()
    });
    assert!(w.locator.connect(w.now, peer(3)).is_err());
    assert!(w.clients[A].register(w.now, NAME, "very long").is_err());
    w.clients[CALLER].watch(w.now, NAME).unwrap();
    assert!(w.clients[CALLER].watch(w.now, "other").is_err());
    let watch = w.request(CALLER);
    let mut bad = watch.clone();
    // Identity, session, cumulative ack, sequence, tag, then the name length.
    bad[41..45].copy_from_slice(&u32::MAX.to_be_bytes());
    assert_eq!(
        w.locator.receive(w.now, peer(CALLER), &bad, |_, _| true),
        Err(Error::TooLong {
            asked: u32::MAX.into(),
            limit: 8
        })
    );
    bad = watch.clone();
    bad.push(0);
    assert!(
        w.locator
            .receive(w.now, peer(CALLER), &bad, |_, _| true)
            .is_err()
    );
    assert!(
        w.locator
            .receive(w.now, peer(B), &watch, |_, _| true)
            .is_err()
    );
    w.locator
        .receive(w.now, peer(CALLER), &watch, |_, _| true)
        .unwrap();
    let _lost = w.response(CALLER);
    let first = w.grant_a();
    assert_eq!(
        w.locator.poll(w.now).unwrap(),
        Some(Action::Session(Traffic::Close(peer(CALLER))))
    );
    w.clients[B].register(w.now, "other", "host").unwrap();
    let bytes = w.request(B);
    assert_eq!(
        w.locator.receive(w.now, peer(B), &bytes, |_, _| true),
        Err(Error::TooLong { asked: 2, limit: 1 })
    );
    assert_eq!(w.locator.owner(NAME), Some(&first));
    assert_eq!(w.locator.owner("other"), None);
}

// #3534.1,4,6. Only a verified report from a previous epoch can recover a
// grant. A missing report can never collide with a fresh allocation.
#[test]
fn unverified_reports_and_old_epochs_cannot_displace_new_grants() {
    let mut w = World::new(settings());
    let first = w.grant_a();
    w.clients[A].disconnect(w.now, peer(A)).unwrap();
    w.locator = Locator::new(w.now, 2, settings()).unwrap();
    let p = rejoin(&mut w, A, 0);
    let report = w.request(A);
    assert!(w.locator.receive(w.now, p, &report, |_, _| false).is_err());
    assert_eq!(w.locator.owner(NAME), None);
    w.locator.connect(w.now, peer(B)).unwrap();
    w.claim(B);
    let current = w.locator.owner(NAME).unwrap().clone();
    assert!(current.grant > first.grant);
    w.locator.receive(w.now, p, &report, |_, _| true).unwrap();
    assert_eq!(
        w.notice_from(p),
        Some(Notice::Retired(NAME.into(), current.clone()))
    );
    assert_eq!(w.locator.owner(NAME), Some(&current));
}

// #3534.4. The caller can skip entire ranges. A gap in the previous
// range needs the issuance record. Future numbers fail even without it.
#[test]
fn caller_reserves_a_higher_range_and_unissued_numbers_are_errors() {
    use hgl_net::{Error, Grant};
    let mut w = World::new(settings());
    let first = w.grant_a();
    w.clients[A].disconnect(w.now, peer(A)).unwrap();
    w.locator = Locator::new(w.now, 9, settings()).unwrap();
    let p = rejoin(&mut w, A, 0);
    let report = w.request(A);
    let with_number = |number: u64| {
        let mut bytes = report.clone();
        let start = bytes.len() - size_of::<u64>();
        bytes[start..].copy_from_slice(&number.to_be_bytes());
        bytes
    };
    let base = 9_u64 << 32;
    let gap = with_number(first.grant.0 + 1);
    assert_eq!(
        w.locator
            .receive(w.now, p, &gap, |_, owner| owner == &first),
        Err(Error::Unexpected("unverified grant"))
    );
    for number in [1 << 32, base, base + 1, u64::MAX] {
        assert_eq!(
            w.locator
                .receive(w.now, p, &with_number(number), |_, _| true),
            Err(Error::Unexpected("unissued grant"))
        );
        assert_eq!(w.locator.owner(NAME), None);
    }
    w.locator.connect(w.now, peer(B)).unwrap();
    w.claim(B);
    assert_eq!(w.locator.owner(NAME).unwrap().grant, Grant(base + 1));
    assert_eq!(
        w.locator
            .receive(w.now, p, &with_number(base + 2), |_, _| true),
        Err(Error::Unexpected("unissued grant"))
    );
    w.locator
        .receive(w.now, p, &report, |_, owner| owner == &first)
        .unwrap();
    assert_eq!(w.locator.owner(NAME).unwrap().process, process(B));
    assert!(matches!(w.notice_from(p), Some(Notice::Retired(..))));
}

// #3534.1,2. Distinguish a lost grant from a lost acknowledgement.
// After replacement the retry must never start the former owner.
#[test]
fn a_lost_decision_cannot_reactivate_a_retired_owner() {
    for lost_grant in [true, false] {
        let mut w = World::new(settings());
        w.claim(A);
        let original = w.response(A);
        if !lost_grant {
            assert!(matches!(
                w.clients[A].receive(w.now, peer(A), &original),
                Ok(Some(Notice::Granted(..)))
            ));
        }
        w.claim(B);
        w.challenge();
        w.tick(1000);
        let next = w.locator.owner(NAME).unwrap().clone();
        assert_eq!(w.notice(A), None);
        assert_eq!(
            w.notice(A),
            Some(if lost_grant {
                Notice::Rejected(NAME.into(), next)
            } else {
                Notice::Retired(NAME.into(), next)
            })
        );
        assert_eq!(w.clients[A].receive(w.now, peer(A), &original), Ok(None));
        assert_eq!(w.clients[A].serving(NAME), None);
    }
}
