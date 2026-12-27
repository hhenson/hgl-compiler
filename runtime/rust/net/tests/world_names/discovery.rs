//! Discovery carrier and independent durable-grant checks (#3534, #3608.3–4).
use super::{NAMES, Owner, ProcessId, Random, Time, ms};
use hgl_net::locator::{Action, Client, Epoch, History, Locator, Notice, Peer, Settings, Traffic};
use hgl_net::{SessionId, wire::Reader};

const CHECK: u64 = 8;
const DEAD: u64 = 10;
const BEAT: u64 = 4;

fn settings() -> Settings {
    Settings {
        collect: ms(4),
        spread: ms(2),
        heartbeat: ms(BEAT),
        dead: ms(DEAD),
        retry: ms(5),
        check: ms(CHECK),
        ..Settings::default()
    }
}

// Observe the nonce on the wire, independently of the storage request.
struct Challenge {
    run: u32,
    nonce: u64,
    name: String,
    owner: Owner,
    end: Time,
    answered: bool,
    accepted: bool,
}

fn key(bytes: &[u8]) -> (u32, u64) {
    let mut r = Reader::new(bytes);
    assert!(matches!(r.u8(), Ok(7 | 8)));
    (r.u32().unwrap(), r.u64().unwrap())
}

enum Kind {
    Request,
    Response,
    Check,
    Answer,
}

struct Flight {
    due: Time,
    process: ProcessId,
    session: Option<Peer>,
    kind: Kind,
    bytes: Vec<u8>,
}

struct Session {
    peer: Peer,
    // Client first, directory second.
    sent: [Time; 2],
    heard: [Time; 2],
    tail: [Time; 2],
    pending: [Vec<(u64, Time)>; 2],
}

impl Session {
    fn received(&mut self, now: Time, at: usize, bytes: &[u8]) {
        // The cumulative ACK follows process, session and epoch.
        let ack = u64::from_be_bytes(bytes[28..36].try_into().unwrap());
        self.pending[at].retain(|&(n, _)| n > ack);
        self.heard[at] = now;
    }

    fn expires(&self, at: usize) -> Time {
        let mut last = self.heard[at];
        if let Some(&(_, first)) = self.pending[at].first() {
            last = last.min(first);
        }
        last.after(ms(DEAD))
    }
}

/// One directory, its durable storage and each process's discovery client.
pub(super) struct Discovery {
    /// Clients retain their registrations and watches across locator loss.
    pub(super) clients: Vec<Client>,
    ids: Vec<ProcessId>,
    sessions: Vec<Option<Session>>,
    next: u64,
    isolated: Vec<Time>,
    locator: Locator,
    offline: Option<Time>,
    reserved: Option<Epoch>,
    disk: Option<History>,
    saving: Option<(Time, History)>,
    evidence: Vec<(String, Owner)>,
    challenges: Vec<Challenge>,
    queue: Vec<Flight>,
    rival: bool,
}

impl Discovery {
    /// Cold start. Process identities change by a multiple of the world size.
    pub(super) fn new(n: usize) -> Self {
        let mut reserved = None;
        let epoch = Epoch::reserve(Time::default(), 1, settings(), &mut reserved).unwrap();
        let ids: Vec<_> = (1..=n).map(|i| ProcessId(i as u128)).collect();
        let clients = ids
            .iter()
            .map(|&id| Client::new(id, settings()).unwrap())
            .collect();
        let mut d = Self {
            clients,
            ids,
            sessions: (0..n).map(|_| None).collect(),
            next: 0,
            isolated: vec![Time::default(); n],
            locator: Locator::new(Time::default(), epoch, settings()).unwrap(),
            offline: None,
            reserved,
            disk: None,
            saving: None,
            evidence: vec![],
            challenges: vec![],
            queue: vec![],
            rival: false,
        };
        for i in 0..n {
            d.boot(Time::default(), i);
        }
        d
    }

    /// Current authenticated start of this process.
    pub(super) fn id(&self, i: usize) -> ProcessId {
        self.ids[i]
    }

    /// Map even an old process identity to its original slot.
    pub(super) fn slot(&self, id: ProcessId) -> usize {
        (id.0 as usize - 1) % self.ids.len()
    }

    fn register(&mut self, now: Time, i: usize, name: &str) {
        self.clients[i]
            .register(now, name, &format!("host-{i}"))
            .unwrap();
    }

    fn boot(&mut self, now: Time, i: usize) {
        self.register(now, i, NAMES[i]);
        if i == 1 && self.rival {
            self.register(now, 1, NAMES[0]);
        }
        self.clients[i]
            .watch(now, NAMES[(i + 1) % self.ids.len()])
            .unwrap();
    }

    /// New service competing with process zero.
    pub(super) fn claim(&mut self, now: Time, rng: &mut Random) {
        self.rival = true;
        self.register(now, 1, NAMES[0]);
        self.client_poll(now, 1, rng);
    }

    /// Process replacement loses local state, including any pending grants.
    pub(super) fn crash(&mut self, now: Time, i: usize) {
        self.disconnect(now, i);
        self.ids[i].0 += self.clients.len() as u128;
        self.clients[i] = Client::new(self.id(i), settings()).unwrap();
        self.boot(now, i);
    }

    /// Silence without close on both discovery and direct check routes.
    pub(super) fn isolate(&mut self, now: Time, i: usize) {
        self.isolated[i] = now.after(ms(16));
    }

    /// Lose an entire discovery connection. Old messages stay in flight.
    pub(super) fn disconnect(&mut self, now: Time, i: usize) {
        if let Some(s) = self.sessions[i].take() {
            self.clients[i].disconnect(now, s.peer).unwrap();
            self.locator.disconnect(now, s.peer).unwrap();
        }
    }

    /// Only durable state survives. Existing bindings must remain usable.
    pub(super) fn outage(&mut self, now: Time) {
        for i in 0..self.ids.len() {
            let name = NAMES[(i + 1) % self.ids.len()];
            let known = self.clients[i].known(name).cloned();
            let serving = NAMES.map(|n| self.clients[i].serving(n));
            self.disconnect(now, i);
            assert_eq!(self.clients[i].known(name), known.as_ref());
            assert_eq!(NAMES.map(|n| self.clients[i].serving(n)), serving);
        }
        self.offline = Some(now.after(ms(12)));
        self.saving = None;
    }

    fn connect(&mut self, now: Time, rng: &mut Random) {
        if let Some(until) = self.offline {
            if now < until {
                return;
            }
            self.offline = None;
            let epoch = Epoch::reserve(
                now,
                self.locator.epoch() + 1,
                settings(),
                &mut self.reserved,
            )
            .unwrap();
            self.locator = match self.disk.clone() {
                Some(h) => Locator::recover(now, epoch, settings(), h),
                None => Locator::new(now, epoch, settings()),
            }
            .unwrap();
        }
        for i in 0..self.ids.len() {
            if self.sessions[i].is_none() && self.isolated[i] <= now {
                self.next += 1;
                let peer = Peer {
                    process: self.id(i),
                    session: SessionId(self.next),
                };
                self.locator.connect(now, peer).unwrap();
                self.clients[i]
                    .connect(
                        now,
                        peer.session,
                        self.locator.epoch(),
                        ms(rng.pick(3) as u64),
                    )
                    .unwrap();
                self.sessions[i] = Some(Session {
                    peer,
                    sent: [now; 2],
                    heard: [now; 2],
                    tail: [now; 2],
                    pending: Default::default(),
                });
                self.client_poll(now, i, rng);
            }
        }
    }

    fn commit(&mut self, now: Time, h: History) {
        for (name, owner) in &h.current {
            let o = owner.as_ref().unwrap();
            let old = self
                .disk
                .as_ref()
                .and_then(|d| d.current.get(name))
                .and_then(Option::as_ref);
            if old == Some(o) {
                continue;
            }
            let a = &h.attempts[&(name.clone(), o.process, o.start)];
            assert_eq!(a.grant, Some(o.grant));
            assert_eq!(a.address, o.address);
            assert!(self.disk.as_ref().is_none_or(|d| d.high < o.grant));
            assert!(self.evidence.iter().all(|(_, prev)| prev.grant != o.grant));
            if let Some(old) = old {
                let c = self
                    .challenges
                    .iter()
                    .find(|c| c.run == h.epoch.number && Some(c.nonce) == a.nonce)
                    .expect("unchallenged takeover");
                assert_eq!((&c.name, &c.owner), (name, old));
                // The save was requested one step before this commit.
                assert!(now > c.end && !c.answered, "premature or answered takeover");
                assert!(o.grant > old.grant);
            }
            self.evidence.push((name.clone(), o.clone()));
        }
        let (high, revision) = (h.high, h.revision);
        h.commit(now, self.reserved.unwrap(), &mut self.disk)
            .unwrap();
        self.locator.persisted(now, high, revision).unwrap();
    }

    fn traffic(&mut self, now: Time, from: usize, t: Traffic, rng: &mut Random) {
        match t {
            Traffic::Send(peer, bytes) => {
                let i = self.slot(peer.process);
                let session = self.sessions[i].as_mut().unwrap();
                assert_eq!(session.peer, peer);
                // #3534 discovery frame tag follows the 60-byte envelope.
                if bytes[60] == 0 {
                    assert!(
                        now.since(session.sent[from]) >= ms(BEAT),
                        "heartbeat amid traffic"
                    );
                }
                let seq = u64::from_be_bytes(bytes[44..52].try_into().unwrap());
                if seq != 0 && !session.pending[from].iter().any(|&(n, _)| n == seq) {
                    session.pending[from].push((seq, now));
                }
                session.sent[from] = now;
                session.tail[from] = session.tail[from].max(now.after(rng.delay()));
                let kind = if from == 0 {
                    Kind::Request
                } else {
                    Kind::Response
                };
                self.queue.push(Flight {
                    due: session.tail[from],
                    process: peer.process,
                    session: Some(peer),
                    kind,
                    bytes,
                });
            }
            Traffic::Close(peer) => {
                let i = self.slot(peer.process);
                let s = self.sessions[i].take().unwrap();
                assert_eq!(s.peer, peer);
                // The oldest unacknowledged message also has a deadline.
                if from == 0 || now <= s.expires(from) {
                    assert_eq!(now, s.expires(from), "incorrect discovery expiry");
                }
                if from == 0 {
                    self.locator.disconnect(now, peer).unwrap();
                } else {
                    self.clients[i].disconnect(now, peer).unwrap();
                }
            }
        }
    }

    fn client_poll(&mut self, now: Time, i: usize, rng: &mut Random) {
        while let Some(t) = self.clients[i].poll(now) {
            self.traffic(now, 0, t, rng);
        }
    }

    fn challenge(&mut self, now: Time, owner: Owner, bytes: Vec<u8>, rng: &mut Random) {
        let (run, nonce) = key(&bytes);
        let name = self
            .evidence
            .iter()
            .find(|(_, o)| *o == owner)
            .unwrap()
            .0
            .clone();
        assert_eq!(
            self.disk.as_ref().unwrap().current[&name].as_ref(),
            Some(&owner)
        );
        if let Some(c) = self
            .challenges
            .iter()
            .find(|c| (c.run, c.nonce) == (run, nonce))
        {
            assert_eq!(c.owner, owner);
            assert!(!c.answered && now < c.end);
        } else {
            self.challenges.push(Challenge {
                run,
                nonce,
                name,
                owner: owner.clone(),
                end: now.after(ms(CHECK)),
                answered: false,
                accepted: false,
            });
        }
        self.queue.push(Flight {
            due: now.after(rng.delay()),
            process: owner.process,
            session: None,
            kind: Kind::Check,
            bytes,
        });
    }

    fn poll(&mut self, now: Time, rng: &mut Random) {
        while let Some(action) = self.locator.poll(now).unwrap() {
            match action {
                Action::Persist(h) => {
                    assert!(self.saving.replace((now.after(ms(1)), h)).is_none());
                }
                Action::Session(t) => self.traffic(now, 1, t, rng),
                Action::Challenge(o, b) => self.challenge(now, o, b, rng),
                Action::SessionChallenge(peer, bytes) => {
                    let i = self.slot(peer.process);
                    self.sessions[i].as_mut().unwrap().sent[1] = now;
                    self.queue.push(Flight {
                        due: now.after(rng.delay()),
                        process: peer.process,
                        session: Some(peer),
                        kind: Kind::Check,
                        bytes,
                    });
                }
                Action::Renew => panic!("unexpected epoch exhaustion"),
            }
        }
    }

    fn notice(&mut self, now: Time, i: usize, notice: Notice) {
        match notice {
            Notice::Granted(name, g) => {
                let owner = self.disk.as_ref().unwrap().current[&name].as_ref().unwrap();
                assert_eq!((owner.process, owner.grant), (self.id(i), g));
                assert_eq!(self.clients[i].serving(&name), Some(g));
            }
            Notice::Expired(name) => self.register(now, i, &name),
            Notice::Rejected(name, owner) => {
                // #3534: an undecided claim revoked by a restart is over.
                // A new graph can compete with a *crashed* old start.
                if self.id(self.slot(owner.process)) != owner.process {
                    self.register(now, i, &name);
                }
            }
            Notice::Retired(name, _) => assert_eq!(self.clients[i].serving(&name), None),
            Notice::Current(name, owner) => {
                assert_eq!(self.clients[i].known(&name), owner.as_ref());
                if let Some(o) = owner {
                    assert!(self.evidence.contains(&(name, o)));
                }
            }
            Notice::Waiting(..) => {}
            other => panic!("unexpected notice {other:?}"),
        }
    }

    fn deliver(&mut self, now: Time, f: Flight, rng: &mut Random) {
        let i = self.slot(f.process);
        if self.isolated[i] > now {
            return;
        }
        let session = self.sessions[i].as_mut();
        let stale = f.session.is_some() && session.as_ref().map(|s| s.peer) != f.session;
        let bytes = &f.bytes;
        match f.kind {
            Kind::Request => {
                let r = self
                    .locator
                    .receive(now, f.session.unwrap(), bytes, |n, o| {
                        self.evidence
                            .iter()
                            .any(|(name, owner)| n == name && o == owner)
                    });
                if stale {
                    assert!(r.is_err());
                    return;
                }
                r.unwrap();
                session.unwrap().received(now, 1, bytes);
            }
            Kind::Response => {
                let r = self.clients[i].receive(now, f.session.unwrap(), bytes);
                if stale {
                    assert!(r.is_err());
                    return;
                }
                session.unwrap().received(now, 0, bytes);
                if let Some(n) = r.unwrap() {
                    self.notice(now, i, n);
                }
                self.client_poll(now, i, rng);
            }
            Kind::Check => {
                let peer = f.session;
                let reply = if let Some(p) = peer {
                    let r = self.clients[i].answer_on_session(now, p, bytes);
                    if stale {
                        assert!(r.is_err());
                        return;
                    }
                    session.unwrap().heard[0] = now;
                    r
                } else {
                    self.clients[i].answer(now, bytes)
                };
                if self.id(i) != f.process {
                    assert!(reply.is_err());
                    return;
                }
                if let Ok(bytes) = reply {
                    if let Some(p) = peer {
                        self.clients[i].activity(now, p, false).unwrap();
                        self.sessions[i].as_mut().unwrap().sent[0] = now;
                    }
                    // Three-process worlds hold direct answers until the
                    // exact deadline, including replies to the retry.
                    let due = if peer.is_none() && self.ids.len() == 3 {
                        let id = key(&bytes);
                        self.challenges
                            .iter()
                            .find(|c| (c.run, c.nonce) == id)
                            .unwrap()
                            .end
                            .max(now.after(ms(1)))
                    } else {
                        now.after(rng.delay())
                    };
                    self.queue.push(Flight {
                        due,
                        kind: Kind::Answer,
                        bytes,
                        ..f
                    });
                }
            }
            Kind::Answer => {
                let peer = f.session;
                let (run, nonce) = key(bytes);
                let c = self
                    .challenges
                    .iter_mut()
                    .find(|c| (c.run, c.nonce) == (run, nonce))
                    .unwrap();
                let valid = !stale && run == self.locator.epoch() && now <= c.end && !c.answered;
                let r = if let Some(p) = peer {
                    self.locator.answer_on_session(now, p, bytes)
                } else {
                    self.locator.answer(now, f.process, bytes)
                };
                if r.is_ok() {
                    assert!(valid, "stale challenge answer accepted");
                    c.accepted = true;
                    if peer.is_some() {
                        session.unwrap().heard[1] = now;
                    }
                }
                // A disconnected claimant can have cancelled the contest.
                // Either way, this nonce can never authorise a takeover.
                if valid {
                    c.answered = true;
                }
            }
        }
        self.poll(now, rng);
    }

    /// Inputs at a deadline precede the timer. Storage completion and grant
    /// delivery are separate steps so a restart can split them.
    pub(super) fn step(&mut self, now: Time, rng: &mut Random) {
        self.connect(now, rng);
        if self.offline.is_some() {
            return;
        }
        if self.saving.as_ref().is_some_and(|(due, _)| *due <= now) {
            let (_, h) = self.saving.take().unwrap();
            self.commit(now, h);
        }
        self.poll(now, rng);
        let mut j = 0;
        while j < self.queue.len() {
            if self.queue[j].due > now {
                j += 1;
                continue;
            }
            let f = self.queue.remove(j);
            self.deliver(now, f, rng);
        }
        for i in 0..self.clients.len() {
            if self.clients[i].deadline().is_some_and(|t| t <= now) {
                self.clients[i].tick(now);
                self.client_poll(now, i, rng);
            }
        }
        if self.locator.deadline().is_some_and(|t| t <= now) {
            self.locator.tick(now).unwrap();
            self.poll(now, rng);
        }
        for s in self.sessions.iter().flatten() {
            assert!(now < s.expires(0), "late client timeout");
            if now >= s.expires(1) {
                // A pending storage barrier can hold the Close notification.
                // The session must still reject input at the exact tick.
                assert!(self.saving.is_some(), "late directory timeout");
                assert!(self.locator.activity(now, s.peer, true).is_err());
            }
        }
    }

    /// The isolated contest must have actually run, with one check nonce.
    pub(super) fn contest(&self, silent: bool) {
        assert_eq!(self.challenges.len(), 1, "missing or repeated contest");
        let check = &self.challenges[0];
        assert_eq!(check.owner.process, self.id(0));
        assert_eq!(check.accepted, !silent, "timely graph answer lost");
        let owner = self.locator.owner(NAMES[0]).unwrap();
        assert_eq!(
            owner.process,
            self.id(usize::from(silent)),
            "wrong contest winner"
        );
        if !silent {
            assert_eq!(owner, &check.owner);
        }
    }

    /// Every process, grant and watch must agree after recovery.
    pub(super) fn recovered(&self) {
        let h = self.disk.as_ref().unwrap();
        for (i, &name) in NAMES.iter().take(self.clients.len()).enumerate() {
            let owner = h.current[name].as_ref().unwrap();
            assert_eq!(self.locator.owner(name), Some(owner));
            assert!(self.clients[i].connected());
            let reader = &self.clients[(i + self.ids.len() - 1) % self.ids.len()];
            assert_eq!(reader.known(name), Some(owner));
            assert_eq!(reader.position(name).unwrap().run, self.locator.epoch());
            for (j, client) in self.clients.iter().enumerate() {
                assert_eq!(
                    client.serving(name),
                    (owner.process == self.id(j)).then_some(owner.grant)
                );
            }
        }
    }
}
