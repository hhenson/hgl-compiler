//! hgl-compiler#3528, promises 1–4. Explore the real parts with a tiny
//! adversarial transport. Only the driver, history and virtual clock live here.

use hgl_net::link::{Action, Attempt, Link, Message, Settings};
use hgl_net::{ProcessId, SessionId, Time};
use std::time::Duration;

type Session = (Attempt, SessionId);

fn settings() -> Settings {
    Settings {
        send_after: Duration::from_millis(2),
        dead_after: Duration::from_millis(7),
        handshake: Duration::from_millis(5),
        retry_min_ms: 1,
        retry_initial_ms: 3,
        retry_max_ms: 12,
        ..Settings::default()
    }
}

#[derive(Clone, Copy, Debug)]
struct Flight {
    from: usize,
    action: Action,
}

// The trace checks every control against the peer's retirement notices,
// independently of whether the part still has a choice for that session.
fn session(m: Message) -> SessionId {
    match m {
        Message::Choose(s)
        | Message::Accept(s)
        | Message::Confirm(s)
        | Message::Confirmed(s)
        | Message::Heartbeat(s) => s,
    }
}

fn check_record<T: Eq + std::fmt::Debug>(
    value: T,
    mut bytes: Vec<u8>,
    decode: fn(&[u8]) -> Result<T, hgl_net::Error>,
) {
    assert_eq!(decode(&bytes), Ok(value));
    for cut in 0..bytes.len() {
        assert_eq!(decode(&bytes[..cut]), Err(hgl_net::Error::Short));
    }
    bytes.push(0);
    assert!(decode(&bytes).is_err());
}

#[derive(Clone)]
struct World {
    now: Time,
    ids: [ProcessId; 2],
    sides: [Option<Link>; 2],
    next_id: u128,
    // Independent local connect and remote accept notifications.
    opens: Vec<(usize, Attempt, Time)>,
    writes: Vec<Flight>,
    written: Vec<Session>,
    pending: Vec<Flight>,
    history: Vec<Flight>,
    // An independent record of what the driver has been told it may use.
    using: [Option<Session>; 2],
    opened: [Vec<Attempt>; 2],
    // Transport facts known at each end, independent of Link's admission
    // result. Remember even a close that beat its open notification.
    dialing: [Option<Attempt>; 2],
    closed: [Vec<Attempt>; 2],
    abandoned: [Vec<SessionId>; 2],
    heard: [Time; 2],
    sent: [Time; 2],
}

impl World {
    fn established(dialler: usize) -> Self {
        let mut w = Self::new();
        w.timer(dialler);
        w.open_pair(0);
        w.handshake();
        assert!(w.using.iter().all(Option::is_some));
        w
    }

    fn new() -> Self {
        let ids = [ProcessId(1), ProcessId(2)];
        Self {
            now: Time::default(),
            ids,
            sides: [0, 1].map(|i| Some(Link::new(ids[i], ids[1 - i], settings()).unwrap())),
            next_id: 3,
            opens: vec![],
            writes: vec![],
            written: vec![],
            pending: vec![],
            history: vec![],
            using: [None; 2],
            opened: [vec![], vec![]],
            dialing: [None; 2],
            closed: [vec![], vec![]],
            abandoned: [vec![], vec![]],
            heard: [Time::default(); 2],
            sent: [Time::default(); 2],
        }
    }

    fn part(&mut self, i: usize) -> &mut Link {
        self.sides[i].as_mut().unwrap()
    }

    fn saw(&self, action: Action) -> bool {
        self.history.iter().any(|f| f.action == action)
    }

    fn drain(&mut self, i: usize) {
        while let Some(action) = self.part(i).poll() {
            let lower = self.ids[i] < self.ids[1 - i];
            let flight = Flight { from: i, action };
            match action {
                Action::Dial(a) => {
                    assert_eq!((a.from, a.to), (self.ids[i], self.ids[1 - i]));
                    assert!(!self.saw(action));
                    assert_eq!(self.dialing[i].replace(a), None);
                    for at in [i, 1 - i] {
                        self.opens.push((at, a, self.now));
                    }
                }
                Action::Send(a, m) => {
                    assert!(self.opened[i].contains(&a));
                    assert!(!self.retired(i, session(m)), "send after retirement");
                    match m {
                        Message::Choose(_) => assert!(lower, "only the lower identity decides"),
                        Message::Accept(s) => {
                            assert!(!lower && self.saw(Action::Send(a, Message::Choose(s))));
                        }
                        Message::Confirm(s) => {
                            assert!(lower && self.saw(Action::Send(a, Message::Accept(s))));
                        }
                        Message::Confirmed(s) => {
                            assert!(!lower && self.saw(Action::Send(a, Message::Confirm(s))));
                        }
                        Message::Heartbeat(s) => {
                            assert_eq!(self.using[i], Some((a, s)));
                            assert!(self.now.since(self.sent[i]) >= settings().send_after);
                        }
                    }
                    // A live reply goes through the carrier too. Enqueueing
                    // it cannot reset the send timer or cancel a heartbeat.
                    if self.using[i].is_some() || matches!(m, Message::Confirmed(_)) {
                        self.writes.push(flight);
                    } else {
                        self.pending.push(flight);
                    }
                }
                Action::Live(a, s) => {
                    assert_eq!(self.using[i].replace((a, s)), None);
                    assert!(self.opened[i].contains(&a));
                    assert!(self.written.contains(&(a, s)), "unconfirmed data");
                    assert!(
                        !self
                            .history
                            .iter()
                            .any(|f| f.from == i && f.action == action)
                    );
                    self.heard[i] = self.now;
                    self.sent[i] = self.now;
                }
                Action::Stop(a, s) => {
                    assert_eq!(self.using[i].take(), Some((a, s)));
                    assert_eq!(self.part(i).poll(), Some(Action::Dead(a, s)));
                    assert_eq!(self.part(i).poll(), Some(Action::Close(a)));
                    self.closed[i].push(a);
                    self.opened[i].retain(|x| *x != a);
                    self.pending.push(Flight {
                        from: i,
                        action: Action::Close(a),
                    });
                }
                Action::Close(a) => {
                    assert_ne!(self.using[i].map(|x| x.0), Some(a));
                    if self.dialing[i] == Some(a) {
                        self.dialing[i] = None;
                    }
                    self.closed[i].push(a);
                    self.opened[i].retain(|x| *x != a);
                    self.pending.push(flight);
                }
                _ => panic!("unexpected action {action:?}"),
            }
            self.history.push(flight);
        }
        self.check();
    }

    fn retired(&self, i: usize, s: SessionId) -> bool {
        self.abandoned[i].iter().any(|&old| s <= old)
    }

    fn check(&self) {
        for i in 0..2 {
            assert_eq!(self.sides[i].as_ref().and_then(Link::live), self.using[i]);
            if let Some((a, s)) = self.using[i] {
                assert!(!self.retired(i, s), "still using a retired session");
                assert!(self.ids.contains(&a.from) && self.ids.contains(&a.to));
                assert!(self.opened[i].contains(&a));
            }
        }
        if let [Some(a), Some(b)] = self.using {
            assert_eq!(a, b, "two carriers");
        }
    }

    fn timer(&mut self, i: usize) {
        self.timer_with(i, 0);
    }

    fn timer_with(&mut self, i: usize, sample: u32) {
        let now = self.now;
        let before = self.using[i];
        let silent = self.using[i].is_some() && now.since(self.heard[i]) >= settings().dead_after;
        let due = now.since(self.sent[i]) >= settings().send_after;
        self.part(i).tick(now, sample).unwrap();
        self.drain(i);
        if silent {
            assert_eq!(self.using[i], None, "silent connection still live");
        } else if let Some((a, s)) = before {
            assert_eq!(self.using[i], before, "premature timeout");
            if due {
                assert_eq!(
                    self.writes
                        .iter()
                        .filter(
                            |f| f.from == i && f.action == Action::Send(a, Message::Heartbeat(s))
                        )
                        .count(),
                    1,
                    "missing or doubled heartbeat"
                );
            }
        }
    }

    // A reply in the trace proves what the other end already knew.
    // A dial issued before that knowledge cannot displace a pending retry.
    fn stale_open(&self, i: usize, a: Attempt) -> bool {
        if self.closed[i].contains(&a) || self.opened[i].contains(&a) {
            return true;
        }
        if a.from == self.ids[i] {
            return self.dialing[i] != Some(a);
        }
        a.from != self.ids[1 - i]
            || a.to != self.ids[i]
            || self.abandoned[i].iter().any(|&s| a.replaces < Some(s))
            || self.history.iter().any(|f| {
                f.from == i
                    && matches!(
                        f.action,
                        Action::Send(path, Message::Accept(s) | Message::Confirm(s))
                        if self.ids.contains(&path.from) && self.ids.contains(&path.to)
                            && a.replaces < Some(s)
                    )
            })
    }

    // A rival retry must leave L's newer choice intact even before Live.
    // Recover it from the driver's Choose and Close history.
    fn newer_choice(&self, i: usize, rival: Attempt) -> Option<(Attempt, Option<Time>)> {
        let link = self.sides[i].as_ref()?;
        if rival.from != self.ids[1 - i] || self.ids[i] > rival.from {
            return None;
        }
        self.history.iter().rev().find_map(|f| {
            if let Action::Send(a, Message::Choose(s)) = f.action
                && f.from == i
                && a != rival
                && Some(s) > rival.replaces
                && self.opened[i].contains(&a)
            {
                Some((a, link.deadline()))
            } else {
                None
            }
        })
    }

    fn open(&mut self, (i, a, start): (usize, Attempt, Time)) {
        let now = self.now;
        let newer = self.newer_choice(i, a);
        let expired = now > start.after(settings().handshake);
        let stale = self.stale_open(i, a);
        let Some(link) = &mut self.sides[i] else {
            return;
        };
        let before = (link.live(), link.deadline());
        let result = link.opened(now, a, start);
        if stale || (expired && a.from == self.ids[i]) {
            assert!(result.is_err(), "stale dial admitted at {i}: {a:?}");
        } else if a.from == self.ids[i] {
            assert!(result.is_ok(), "outstanding dial lost: {a:?}");
        } else if let Some(s) = a.replaces {
            self.abandoned[i].push(s);
        }
        if result.is_err() {
            assert_eq!((link.live(), link.deadline()), before);
            assert_eq!(link.poll(), None);
            self.check();
            return;
        }
        if a.from == self.ids[i] {
            self.dialing[i] = None;
        }
        self.opened[i].push(a);
        self.drain(i);
        assert_eq!(self.newer_choice(i, a), newer);
        if expired {
            assert!(self.closed[i].contains(&a));
            assert!(!self.opened[i].contains(&a));
        } else if self.ids[i] > self.ids[1 - i] {
            assert!(
                self.opened[i].contains(&a),
                "follower closed a healthy dial"
            );
        }
    }

    // Convenience for examples only. The explorer schedules each separately.
    fn open_pair(&mut self, index: usize) -> Attempt {
        let first = self.opens.remove(index);
        let second = self.opens.remove(index);
        self.open(first);
        self.open(second);
        first.1
    }

    // Keep queued and written records distinct. Only a completed write
    // can become input, and it can still be lost before delivery.
    fn write(&mut self, k: usize) {
        let f = self.writes.remove(k);
        let i = f.from;
        let now = self.now;
        let Action::Send(a, m) = f.action else {
            unreachable!()
        };
        let stale = self.closed[i].contains(&a)
            || (self.ids.contains(&a.from)
                && self.ids.contains(&a.to)
                && self.retired(i, session(m)));
        let Some(link) = &mut self.sides[i] else {
            return;
        };
        if stale {
            let before = (link.live(), link.deadline());
            assert!(!link.heartbeat_due(now, a));
            assert!(link.sent(now, a).is_err());
            if let Message::Confirmed(s) = m {
                assert!(link.confirmed_written(now, a, s).is_err());
            }
            assert_eq!((link.live(), link.deadline()), before);
            assert_eq!(link.poll(), None);
            return;
        }
        if let Message::Confirmed(s) = m
            && self.using[i] != Some((a, s))
        {
            if link.confirmed_written(now, a, s).is_err() {
                return;
            }
            self.written.push((a, s));
            self.drain(i);
        } else {
            if matches!(m, Message::Heartbeat(_)) && !link.heartbeat_due(now, a) {
                return;
            }
            if link.sent(now, a).is_err() {
                return;
            }
            self.sent[i] = now;
            assert!(!link.heartbeat_due(now, a));
            self.writes.retain(|queued| {
                queued.from != i
                    || !matches!(queued.action, Action::Send(path, Message::Heartbeat(_)) if path == a)
            });
        }
        self.pending.push(f);
    }

    fn handshake(&mut self) {
        for _ in 0..4 {
            if !self.writes.is_empty() {
                self.write(0);
            }
            self.control();
        }
    }

    fn control(&mut self) {
        let k = self
            .pending
            .iter()
            .position(|f| matches!(f.action, Action::Send(..)))
            .unwrap();
        let f = self.pending.remove(k);
        self.deliver(f);
    }

    // Every nonempty proper prefix has the same link effect. The pending
    // record can still complete later, disappear, or outlive the connection.
    fn prefix(&mut self, f: Flight) {
        let Action::Send(a, _) = f.action else {
            unreachable!()
        };
        let i = 1 - f.from;
        let now = self.now;
        if let Some(link) = &mut self.sides[i] {
            let live = self.using[i].is_some_and(|(current, _)| current == a)
                && now.since(self.heard[i]) <= settings().dead_after;
            assert_eq!(link.received(now, a).is_ok(), live);
            if live {
                self.heard[i] = now;
            }
        }
        self.check();
    }

    fn deliver(&mut self, f: Flight) {
        let now = self.now;
        let i = 1 - f.from;
        if self.sides[i].is_none() {
            return;
        }
        match f.action {
            Action::Send(a, m) => {
                self.prefix(f);
                let stale = !self.opened[i].contains(&a)
                    || self.closed[i].contains(&a)
                    || self.retired(i, session(m));
                let link = self.part(i);
                let before = (link.live(), link.deadline());
                let result = link.receive(now, a, m);
                if stale {
                    assert!(result.is_err(), "accepted stale control {m:?} on {a:?}");
                    assert_eq!((link.live(), link.deadline()), before);
                    assert_eq!(link.poll(), None, "replied on an abandoned attempt");
                }
                self.drain(i);
            }
            Action::Close(a) => self.cut(i, a),
            _ => unreachable!(),
        }
    }

    fn cut(&mut self, i: usize, a: Attempt) {
        let now = self.now;
        let newer = self.newer_choice(i, a);
        if !self.opened[i].contains(&a) && self.dialing[i] != Some(a) {
            self.closed[i].push(a);
            if a.from == self.ids[1 - i]
                && a.to == self.ids[i]
                && let Some(s) = a.replaces
            {
                self.abandoned[i].push(s);
            }
        }
        self.part(i).broken(now, a).unwrap();
        self.drain(i);
        assert_eq!(self.newer_choice(i, a), newer);
    }

    fn die(&mut self, i: usize) {
        self.sides[i] = None;
        self.using[i] = None;
        self.opened[i].clear();
        self.dialing[i] = None;
        self.abandoned[i].clear();
        self.check();
    }

    fn restart(&mut self, i: usize) {
        self.die(i);
        let id = ProcessId(self.next_id);
        self.next_id += 1;
        self.ids[i] = id;
        self.abandoned[1 - i].clear();
        self.sides[i] = Some(Link::new(id, self.ids[1 - i], settings()).unwrap());
        let now = self.now;
        if let Some(peer) = &mut self.sides[1 - i] {
            peer.restarted(now, id).unwrap();
            self.drain(1 - i);
            assert!(self.opened[1 - i].is_empty());
        }
        self.check();
    }

    fn next(&self) -> Option<Time> {
        self.sides
            .iter()
            .flatten()
            .filter_map(Link::deadline)
            .min()
            .map(|t| t.max(self.now))
    }

    // Two concrete fair continuations from EVERY prefix, not a proof over
    // arbitrary fair schedules. Forward uses equal minimum retry delays.
    // Reverse also reverses timer order and gives one end maximum jitter.
    fn heal(mut self, reverse: bool) {
        for i in 0..2 {
            if self.sides[i].is_none() {
                self.restart(i);
            }
        }
        let mut stable = None;
        for _ in 0..96 {
            // Finish admission before releasing buffered controls.
            if !self.opens.is_empty() {
                let event = self
                    .opens
                    .remove(if reverse { self.opens.len() - 1 } else { 0 });
                self.open(event);
            } else if !self.writes.is_empty() {
                self.write(if reverse { self.writes.len() - 1 } else { 0 });
            } else if !self.pending.is_empty() {
                let index = if reverse { self.pending.len() - 1 } else { 0 };
                let f = self.pending.remove(index);
                self.deliver(f);
            } else {
                if let [Some(session), Some(_)] = self.using {
                    if let Some((prior, since)) = stable
                        && prior == session
                    {
                        if self.now.since(since) >= settings().dead_after {
                            return;
                        }
                    } else {
                        stable = Some((session, self.now));
                    }
                }
                self.now = self.next().expect("no route to a retry");
                for i in if reverse { [1, 0] } else { [0, 1] } {
                    self.timer_with(i, if reverse && i == 1 { u32::MAX } else { 0 });
                }
            }
        }
        panic!("did not converge: {:?}", self.history);
    }

    // Every enabled timer, dial, message, loss, repetition, local break,
    // death and restart. A pending flight may be delayed past any other.
    fn explore(&self, depth: usize) -> usize {
        self.check();
        self.clone().heal(false);
        self.clone().heal(true);
        let mut states = 1;
        if depth == 0 {
            return states;
        }
        let mut branch = |w: Self| {
            states += w.explore(depth - 1);
        };
        for (k, &event) in self.opens.iter().enumerate() {
            let a = event.1;
            check_record(a, a.encode(), Attempt::decode);
            let mut w = self.clone();
            w.opens.remove(k);
            branch(w.clone());
            w.open(event);
            branch(w);
            let mut repeated = self.clone();
            repeated.open(event);
            branch(repeated);
        }
        for k in 0..self.writes.len() {
            let mut w = self.clone();
            w.write(k);
            branch(w);
        }
        for (k, &f) in self.pending.iter().enumerate() {
            if let Action::Send(_, m) = f.action {
                check_record(m, m.encode(), Message::decode);
                let mut w = self.clone();
                w.prefix(f);
                branch(w);
            }
            let mut w = self.clone();
            w.pending.remove(k);
            branch(w.clone());
            w.deliver(f);
            branch(w);
            let mut repeated = self.clone();
            repeated.deliver(f);
            branch(repeated);
        }
        for i in 0..2 {
            if let Some(side) = &self.sides[i] {
                if let Some(t) = side.deadline()
                    && Some(t.max(self.now)) == self.next()
                {
                    let mut w = self.clone();
                    w.now = t.max(self.now);
                    w.timer(i);
                    branch(w);
                }
                // A connection can fail while the dial is still pending,
                // including before either end receives its notification.
                for a in self.opened[i].iter().copied().chain(self.dialing[i]) {
                    let mut w = self.clone();
                    w.cut(i, a);
                    branch(w);
                }
                let mut w = self.clone();
                w.die(i);
                branch(w);
            }
            let mut w = self.clone();
            w.restart(i);
            branch(w);
        }
        states
    }
}

#[test]
fn every_prefix_is_safe_and_recovers() {
    let mut w = World::new();
    let mut states = w.explore(5);
    // Also start at crossed dials, each handshake boundary and a live pair.
    w.timer(0);
    w.timer(1);
    states += w.explore(4);
    w.open_pair(2);
    for _ in 0..3 {
        states += w.explore(3);
        w.control();
    }
    states += w.explore(3);
    w.write(0);
    states += w.explore(3);
    w.control();
    states += w.explore(3);
    // Three idle sends precede the first silence deadline. Seed that
    // boundary explicitly so a shallow prefix can reach one-sided death.
    let mut silent = World::established(0);
    silent.die(1);
    for _ in 0..3 {
        silent.now = silent.next().unwrap();
        silent.timer(0);
        silent.write(0);
    }
    assert_eq!(silent.next(), Some(Time(settings().dead_after)));
    states += silent.explore(3);
    // Include the race between a partial read and expiry at the same time.
    let mut edge = heartbeat_at_deadline();
    states += edge.explore(3);
    edge.prefix(edge.pending[0]);
    states += edge.explore(3);
    // Race the skipped session's successor against the delayed Confirm and
    // against an outstanding write. Keep the earlier closes in flight.
    let (mut delayed, x, confirm) = pending_confirm();
    let mut writing = delayed.clone();
    delayed.pending.push(confirm);
    writing.deliver(confirm);
    for mut race in [delayed, writing] {
        skip_choice(&mut race, x);
        states += race.explore(3);
    }
    // On L, race the older retry's open and close with Accept for z.
    let (mut lower, _, rival) = awaiting_accept();
    states += lower.explore(3);
    lower.cut(1, rival);
    states += lower.explore(3);
    // A retry accepted at 1 ms has expired by H's silence deadline.
    // Race its authentication and close with the timer and pending write.
    let mut late = World::established(0);
    let (x, _) = late.using[0].unwrap();
    late.cut(0, x);
    late.timer(0);
    late.now = ms(1);
    late.timer(0);
    late.now = ms(2);
    late.timer(1);
    late.now = ms(6);
    late.timer(0);
    late.now = ms(7);
    states += late.explore(3);
    eprintln!("{states} prefixes");
}

fn ms(n: u64) -> Time {
    Time(Duration::from_millis(n))
}

fn actions(link: &mut Link) -> Vec<Action> {
    std::iter::from_fn(|| link.poll()).collect()
}

// #3528 promises 1 and 2. Even a sole incoming dial can win. A slow loser
// and a late third dial cannot displace it.
#[test]
fn crossed_dials_wait_for_both_confirmations() {
    for first in 0..2 {
        let mut w = World::new();
        w.timer(0);
        w.timer(1);
        let a = w.open_pair(first * 2);
        w.open_pair(0);
        assert_eq!(w.using, [None, None]);
        assert_eq!(w.opened[1].len(), 2);
        let s = SessionId(1);
        assert!(w.part(0).receive(ms(0), a, Message::Confirmed(s)).is_err());
        assert_eq!(w.part(0).live(), None);
        for (control, reply, live) in [
            (Message::Choose(s), Some(Message::Accept(s)), [None, None]),
            (Message::Accept(s), Some(Message::Confirm(s)), [None, None]),
            (
                Message::Confirm(s),
                Some(Message::Confirmed(s)),
                [None, Some((a, s))],
            ),
            (Message::Confirmed(s), None, [Some((a, s)); 2]),
        ] {
            let k = w
                .pending
                .iter()
                .position(|f| f.action == Action::Send(a, control))
                .unwrap();
            let f = w.pending.remove(k);
            w.deliver(f);
            if matches!(control, Message::Confirm(_)) {
                assert_eq!(w.using, [None, None]);
                w.write(0);
            }
            assert_eq!(w.using, live);
            let start = w.history.len();
            w.deliver(f);
            assert_eq!(w.using, live);
            let repeated: Vec<_> = w.history[start..].iter().map(|f| f.action).collect();
            assert!(repeated.into_iter().eq(reply.map(|m| Action::Send(a, m))));
        }
        w.write(0);
        while let Some(f) = w.pending.pop() {
            w.deliver(f);
            if !w.writes.is_empty() {
                w.write(0);
            }
        }
        assert_eq!(w.using, [Some((a, s)); 2]);
        let third = Attempt {
            from: w.ids[1],
            to: w.ids[0],
            number: 2,
            replaces: None,
        };
        assert!(w.part(0).opened(ms(1), third, ms(1)).is_err());
        assert_eq!(w.part(0).poll(), None);
        assert_eq!(w.part(0).live(), Some((a, s)));
    }
}

// #3528 promise 3. The socket need never report a break.
#[test]
fn partial_bytes_and_writes_move_independent_deadlines() {
    let mut w = World::established(1);
    let link = w.part(0);
    let (a, s) = link.live().unwrap();
    link.sent(ms(1), a).unwrap();
    link.tick(ms(2), 0).unwrap();
    assert_eq!(link.poll(), None);
    assert_eq!(link.deadline(), Some(ms(3)));
    for t in [3, 5, 7, 9, 11] {
        if t == 5 {
            link.received(ms(t), a).unwrap();
        }
        link.tick(ms(t), 0).unwrap();
        assert_eq!(actions(link), [Action::Send(a, Message::Heartbeat(s))]);
        assert!(link.heartbeat_due(ms(t), a));
        link.sent(ms(t), a).unwrap();
    }
    assert_eq!(link.deadline(), Some(ms(12)));
    let mut timely = link.clone();
    timely.received(ms(12), a).unwrap();
    timely.tick(ms(12), 0).unwrap();
    assert_eq!(timely.live(), Some((a, s)));
    link.tick(ms(12), 0).unwrap();
    assert_eq!(link.live(), None);
    assert_eq!(
        actions(link),
        [Action::Stop(a, s), Action::Dead(a, s), Action::Close(a)]
    );
    assert!(link.receive(ms(13), a, Message::Heartbeat(s)).is_err());
    assert!(link.received(ms(13), a).is_err());
    assert!(link.sent(ms(13), a).is_err());
    assert_eq!(link.poll(), None);
}

// #3528 promises 1, 3 and 4. hgl_std#134, Connection and channels.
// Either side may have detected failure first. Hold back the old close.
#[test]
fn replacement_retires_the_named_session_and_preserves_its_successor() {
    for i in 0..2 {
        let mut w = World::established(i);
        let (old, s) = w.using[i].unwrap();
        w.cut(i, old);
        assert_eq!(w.using[1 - i], Some((old, s)));
        w.timer(i);
        w.now = ms(1);
        w.timer(i);
        let dial = w.opens[0];
        let a = w.open_pair(0);
        assert_eq!(a.replaces, Some(s));
        assert_eq!(w.using, [None, None]);
        w.handshake();
        let new = Some((a, SessionId(2)));
        assert_eq!(w.using, [new; 2]);
        while let Some(f) = w.pending.pop() {
            w.deliver(f);
        }
        w.open(dial);
        let late = Attempt {
            number: a.number + 1,
            ..a
        };
        assert!(w.part(1 - i).opened(ms(1), late, ms(1)).is_err());
        assert_eq!(w.part(1 - i).live(), new);
    }
}

// #3528 promise 4. The new start reverses which side decides. Session
// numbers can coincide, but no completion of the old attempt can pass.
#[test]
fn restart_fences_dials_and_controls_even_with_the_same_session_number() {
    let mut w = World::established(0);
    let prior = w.history.clone();
    w.restart(0);
    assert_eq!(w.using, [None, None]);
    w.timer(0);
    w.open_pair(0);
    w.handshake();
    let new = w.using;
    assert_eq!(new[0].unwrap().1, SessionId(1));
    for f in prior {
        if let Action::Dial(a) = f.action {
            for i in 0..2 {
                w.open((i, a, ms(0)));
            }
        } else if matches!(f.action, Action::Send(..)) {
            w.deliver(f);
        }
        assert_eq!(w.using, new);
    }
    w.heal(false);
}

// #3528 promise 5. Only the first sample after failure chooses the delay.
#[test]
fn retry_samples_once_across_the_inclusive_range() {
    for (sample, delay) in [(0, 1), (1 << 31, 2), (u32::MAX, 3)] {
        let mut link = Link::new(ProcessId(1), ProcessId(2), settings()).unwrap();
        link.tick(ms(0), 0).unwrap();
        let Some(Action::Dial(first)) = link.poll() else {
            unreachable!()
        };
        link.broken(ms(5), first).unwrap();
        assert_eq!(link.poll(), Some(Action::Close(first)));
        link.tick(ms(5), sample).unwrap();
        link.tick(ms(4 + delay), !sample).unwrap();
        assert_eq!(link.poll(), None);
        assert_eq!(link.deadline(), Some(ms(5 + delay)));
        link.tick(ms(5 + delay), !sample).unwrap();
        assert_eq!(
            link.poll(),
            Some(Action::Dial(Attempt { number: 2, ..first }))
        );
    }
}

// #3528. Neither pending attempts nor undrained events can grow without bound.
#[test]
fn excess_or_malformed_input_cannot_accumulate() {
    let mut link = Link::new(
        ProcessId(2),
        ProcessId(1),
        Settings {
            max_connections: 2,
            ..settings()
        },
    )
    .unwrap();
    let dial = |number| Attempt {
        from: ProcessId(1),
        to: ProcessId(2),
        number,
        replaces: None,
    };
    for n in 1..=1000 {
        assert_eq!(link.opened(ms(0), dial(n), ms(0)).is_ok(), n <= 2);
    }
    link.tick(ms(5), 0).unwrap();
    for n in 1001..=2000 {
        assert!(link.opened(ms(5), dial(n), ms(5)).is_err());
    }
    assert_eq!(
        actions(&mut link),
        [Action::Close(dial(1)), Action::Close(dial(2))]
    );
    assert!(link.opened(ms(5), dial(999), ms(5)).is_err());
    link.opened(ms(5), dial(1001), ms(5)).unwrap();
    assert!(Attempt::decode(&dial(0).encode()).is_err());
    assert!(Message::decode(&[255; 9]).is_err());
    assert!(Message::decode(&Message::Choose(SessionId(0)).encode()).is_err());
    assert!(
        link.receive(ms(6), dial(1001), Message::Confirm(SessionId(1)))
            .is_err()
    );
    assert_eq!(link.live(), None);
}

// #3528 promise 3. A blocked write consumes no further queue space and a
// data write cancels the outstanding heartbeat before it starts.
#[test]
fn queued_heartbeat_is_rechecked_at_the_writer() {
    let mut w = World::established(0);
    let link = w.part(1);
    let (a, s) = link.live().unwrap();
    link.tick(ms(2), 0).unwrap();
    assert_eq!(actions(link), [Action::Send(a, Message::Heartbeat(s))]);
    link.tick(ms(4), 0).unwrap();
    assert_eq!(link.poll(), None);
    assert!(link.heartbeat_due(ms(4), a));
    link.sent(ms(4), a).unwrap();
    assert!(!link.heartbeat_due(ms(4), a));
    assert_eq!(link.deadline(), Some(ms(6)));
}

// #3528 promise 5. hgl_std#134, retry settings.
#[test]
fn successive_failures_double_the_retry_ceiling_up_to_the_limit() {
    let mut link = Link::new(ProcessId(1), ProcessId(2), settings()).unwrap();
    let mut now = ms(0);
    for wait in [3, 6, 12, 12] {
        link.tick(now, 0).unwrap();
        let Some(Action::Dial(a)) = link.poll() else {
            unreachable!()
        };
        link.broken(now, a).unwrap();
        assert_eq!(link.poll(), Some(Action::Close(a)));
        link.tick(now, u32::MAX).unwrap();
        now = now.after(Duration::from_millis(wait));
        assert_eq!(link.deadline(), Some(now));
    }
}

// #3528 promise 2. Drain the control actions, but stall the actual carrier.
#[test]
fn only_the_last_confirmed_byte_opens_the_gate() {
    let mut w = World::new();
    w.timer(0);
    let a = w.open_pair(0);
    for _ in 0..3 {
        w.control();
    }
    let s = SessionId(1);
    assert_eq!(w.writes[0].action, Action::Send(a, Message::Confirmed(s)));
    assert_eq!(w.using, [None; 2]);
    assert_eq!(w.part(1).deadline(), Some(ms(5)));
    // One byte of Confirmed is not permission to send waiting data.
    w.now = ms(4);
    w.part(1).sent(ms(4), a).unwrap();
    assert_eq!(w.part(1).deadline(), Some(ms(5)));
    assert!(w.part(1).confirmed_written(ms(4), a, SessionId(2)).is_err());
    assert_eq!(w.part(1).live(), None);

    let mut expired = w.clone();
    expired.now = ms(5);
    expired.timer(1);
    assert_eq!(expired.pending[0].action, Action::Close(a));
    assert!(expired.part(1).confirmed_written(ms(5), a, s).is_err());
    assert_eq!(expired.part(1).live(), None);

    let mut broken = w.clone();
    broken.cut(1, a);
    assert!(broken.part(1).confirmed_written(ms(4), a, s).is_err());
    let mut restarted = w.clone();
    restarted.restart(0);
    assert!(restarted.part(1).confirmed_written(ms(4), a, s).is_err());
    restarted.write(0);
    assert_eq!(restarted.using, [None; 2]);
    restarted.heal(true);

    // A completion at T precedes the timer. Lose that record before
    // delivery. L still cannot use the connection and expires at T.
    w.now = ms(5);
    w.write(0);
    assert_eq!(w.using, [None, Some((a, s))]);
    assert_eq!(w.part(1).deadline(), Some(ms(7)));
    w.pending.clear();
    w.timer(0);
    assert_eq!(w.using[0], None);
    assert_eq!(w.pending[0].action, Action::Close(a));
    w.heal(false);
}

// #3528 promise 4. H's outgoing y was cancelled when L's x won. The
// carrier withholds both the y notification and its close until retry z.
#[test]
fn unseen_losing_dial_cannot_steal_the_retry() {
    for lose_confirmed in [false, true] {
        let mut w = World::new();
        w.timer(0);
        w.timer(1);
        let x = w.open_pair(0);
        let y = w.opens[0].1;
        for _ in 0..3 {
            w.control();
        }
        w.write(0);
        if lose_confirmed {
            w.pending
                .retain(|f| !matches!(f.action, Action::Send(_, Message::Confirmed(_))));
            assert_eq!(w.using[0], None);
        } else {
            w.control();
            assert_eq!(w.using[0], Some((x, SessionId(1))));
        }
        assert_eq!(w.using[1], Some((x, SessionId(1))));
        assert!(w.saw(Action::Close(y)));
        w.cut(0, x);
        w.timer(0);
        w.now = ms(1);
        w.timer(0);
        let z = w.opens[2].1;
        let deadline = w.part(0).deadline();
        assert_eq!(deadline, Some(ms(6)));
        w.open((0, y, ms(0)));
        assert_eq!(w.part(0).poll(), None);
        assert_eq!(w.part(0).deadline(), deadline);
        assert_eq!(w.open_pair(2), z);
        w.handshake();
        assert_eq!(w.using, [Some((z, SessionId(2))); 2]);
        // Both completion notifications and the old closes now race live data.
        while let Some(event) = w.opens.pop() {
            w.open(event);
        }
        while let Some(f) = w.pending.pop() {
            w.deliver(f);
        }
        assert_eq!(w.using, [Some((z, SessionId(2))); 2]);
    }
}

// hgl_std#134 §3. T includes authentication at the receiving end.
#[test]
fn inbound_handshake_budget_starts_at_accept() {
    let a = Attempt {
        from: ProcessId(2),
        to: ProcessId(1),
        number: 1,
        replaces: None,
    };
    let mut lower = Link::new(a.to, a.from, Settings::default()).unwrap();
    assert!(lower.opened(ms(3001), a, ms(0)).is_err());
    assert_eq!(lower.poll(), None);
    let mut lower = Link::new(a.to, a.from, Settings::default()).unwrap();
    lower.opened(ms(2900), a, ms(0)).unwrap();
    assert_eq!(
        lower.poll(),
        Some(Action::Send(a, Message::Choose(SessionId(1))))
    );
    assert_eq!(lower.deadline(), Some(ms(3000)));
    lower.tick(ms(3000), 0).unwrap();
    assert_eq!(actions(&mut lower), [Action::Close(a)]);
}

// Leave the first heartbeat in flight until the receiver's D. Its own
// outbound heartbeat is queued behind a blocked write.
fn heartbeat_at_deadline() -> World {
    let mut w = World::established(0);
    w.now = ms(2);
    w.timer(0);
    w.timer(1);
    w.write(0);
    w.now = ms(4);
    w.timer(0);
    w.now = ms(7);
    w
}

// #3528 promise 3. Decode gives Short, but even one byte resets silence.
#[test]
fn heartbeat_prefix_at_expiry_can_complete_or_time_out() {
    let mut w = heartbeat_at_deadline();
    let f = w.pending[0];
    let Action::Send(_, m) = f.action else {
        unreachable!()
    };
    assert_eq!(
        Message::decode(&m.encode()[..1]),
        Err(hgl_net::Error::Short)
    );
    let mut loss = w.clone();
    loss.timer(1);
    assert_eq!(loss.using[1], None);
    w.prefix(f);
    w.timer(1);
    assert_eq!(w.heard[1], ms(7));
    assert_eq!(w.part(1).deadline(), Some(ms(14)));
    let mut complete = w.clone();
    complete.now = ms(8);
    complete.control();
    assert_eq!(complete.part(1).deadline(), Some(ms(15)));
    complete.now = ms(14);
    complete.timer(1);
    assert!(complete.using[1].is_some());
    w.now = ms(14);
    w.timer(1);
    assert_eq!(w.using[1], None);
    w.control();
    assert_eq!(w.using[1], None);
}

// #3528 promises 1 and 4. Each local completion races the remote one,
// including a break on the first end before notification on the second.
#[test]
fn separate_open_notifications_survive_equal_retry_deadlines() {
    for dialler in 0..2 {
        for first in 0..2 {
            let mut w = World::new();
            w.timer(dialler);
            w.timer(1 - dialler);
            let event = w.opens.remove(first);
            let late = w.opens.remove(0);
            w.open(event);
            w.now = ms(5);
            w.cut(event.0, event.1);
            w.timer(0);
            w.timer(1);
            // Both the original deadline and the first end's break have
            // passed. A notification now cannot alter either timer.
            w.now = ms(6);
            for i in 0..2 {
                assert_eq!(w.part(i).deadline(), Some(ms(6)));
            }
            w.open(late);
            for i in 0..2 {
                assert_eq!(w.part(i).deadline(), Some(ms(6)));
            }
            w.clone().heal(false);
            w.heal(true);
        }
    }
}

// #3528 promise 4. L chose H's y, so H already knows that L's earlier x
// cannot be a successor. Delay x until the final write is pending.
#[test]
fn choice_fences_rivals_before_the_final_write() {
    let mut w = World::new();
    w.timer(0);
    w.timer(1);
    let y = w.open_pair(2);
    for _ in 0..3 {
        w.control();
    }
    let late = w.opens.remove(1);
    w.open(late);
    assert_eq!(w.opened[1], [y]);
    w.write(0);
    w.cut(1, y);
    w.timer(1);
    assert_eq!(w.part(1).deadline(), Some(ms(1)));
    w.now = ms(1);
    w.timer(1);
    let retry = w.dialing[1].unwrap();
    assert_eq!(retry.replaces, Some(SessionId(1)));
    assert_eq!(w.part(1).deadline(), Some(ms(6)));
    w.heal(true);
}

// #3528 promise 4. H sees the retry for session 1 before ever seeing
// Choose(1). The delayed choice must produce no Accept and no timer change.
#[test]
fn retry_retires_a_choice_before_it_arrives() {
    let mut w = World::new();
    w.timer(0);
    let x = w.open_pair(0);
    let old = w.pending.remove(0);
    w.cut(0, x);
    w.timer(0);
    w.now = ms(1);
    w.timer(0);
    let z = w.open_pair(0);
    assert_eq!(z.replaces, Some(SessionId(1)));
    let before = w.part(1).deadline();
    w.deliver(old);
    assert_eq!(w.part(1).deadline(), before);
    // If both connections fail before Choose(2), the next dial must
    // still tell L that H knows session 1 is gone.
    let mut failed = w.clone();
    failed.cut(1, x);
    failed.cut(1, z);
    failed.timer(1);
    failed.now = ms(2);
    failed.timer(1);
    assert_eq!(failed.dialing[1].unwrap().replaces, Some(SessionId(1)));
    w.handshake();
    assert_eq!(w.using, [Some((z, SessionId(2))); 2]);
    w.deliver(old);
    w.heal(false);
}

// #3528 promise 4. Without Accept, L cannot assume that H heard Choose.
// H's first retry can legitimately name no previous session.
#[test]
fn lost_choice_still_allows_a_fresh_peer_dial() {
    let mut w = World::new();
    w.timer(0);
    let x = w.open_pair(0);
    w.pending.clear();
    for i in 0..2 {
        w.cut(i, x);
        w.timer(i);
    }
    w.now = ms(1);
    w.timer(1);
    let y = w.open_pair(0);
    assert_eq!(y.replaces, None);
    w.handshake();
    assert_eq!(w.using, [Some((y, SessionId(2))); 2]);
}

// #3528 promise 4. Break the dial before either completion, then deliver
// Close before the remote admission. Neither late callback can revive it.
#[test]
fn close_before_either_open_leaves_both_retries_alone() {
    for i in 0..2 {
        let mut w = World::new();
        w.timer(i);
        let x = w.dialing[i].unwrap();
        w.cut(i, x);
        let close = w.pending.remove(0);
        assert_eq!(close.action, Action::Close(x));
        w.deliver(close);
        w.timer(i);
        w.timer(1 - i);
        w.now = ms(1);
        w.timer(i);
        let retries = w.dialing;
        assert!(retries.iter().all(Option::is_some));
        for _ in 0..2 {
            let late = w.opens.remove(0);
            w.open(late);
            assert_eq!(w.dialing, retries);
        }
        w.heal(false);
    }
}

// #3528 promise 3. Duplicate handshake traffic on a live session counts
// only when written, whether the idle heartbeat was queued already or not.
#[test]
fn written_live_replies_postpone_or_cancel_the_heartbeat() {
    for i in 0..2 {
        for queued in [false, true] {
            let mut w = World::established(0);
            let (a, s) = w.using[i].unwrap();
            let (request, reply) = if i == 0 {
                (Message::Accept(s), Message::Confirm(s))
            } else {
                (Message::Choose(s), Message::Accept(s))
            };
            w.now = ms(1);
            w.deliver(Flight {
                from: 1 - i,
                action: Action::Send(a, request),
            });
            assert_eq!(w.writes[0].action, Action::Send(a, reply));
            assert_eq!(w.part(i).deadline(), Some(ms(2)));
            if queued {
                w.now = ms(2);
                w.timer(i);
                assert!(w.part(i).heartbeat_due(ms(2), a));
            }
            w.write(0);
            assert_eq!(w.sent[i], w.now);
            assert!(w.writes.is_empty());
            let due = w.now.after(settings().send_after);
            assert_eq!(w.part(i).deadline(), Some(due));
            w.now = ms(2);
            w.timer(i);
            assert!(w.writes.is_empty());
            w.now = due;
            w.timer(i);
            assert_eq!(w.writes[0].action, Action::Send(a, Message::Heartbeat(s)));
        }
    }
}

// #3528 promise 4. H still knows only session 1. L loses that connection,
// chooses 2 locally, then loses 2 before H sees its dial or choice. Hold
// both closes. The next authenticated attempt tells H that 2 is over.
fn skip_choice(w: &mut World, first: Attempt) -> Attempt {
    let mut path = first;
    for n in 1..=2 {
        w.cut(0, path);
        w.timer(0);
        w.now = ms(n);
        w.timer(0);
        let local = w.opens.remove(w.opens.len() - 2);
        w.open(local);
        path = local.1;
        assert_eq!(path.replaces, Some(SessionId(n)));
    }
    path
}

fn pending_confirm() -> (World, Attempt, Flight) {
    let mut w = World::new();
    w.timer(0);
    let x = w.open_pair(0);
    w.control();
    w.control();
    let confirm = w.pending.remove(0);
    assert_eq!(
        confirm.action,
        Action::Send(x, Message::Confirm(SessionId(1)))
    );
    (w, x, confirm)
}

// Deliver the old completion, choice and closes only after session 3 wins.
fn finish_after_skip(mut w: World, z: Attempt) {
    let i = w
        .pending
        .iter()
        .position(|f| f.action == Action::Send(z, Message::Choose(SessionId(3))))
        .unwrap();
    w.pending.swap(0, i);
    let old = w.pending.split_off(1);
    w.handshake();
    let live = [Some((z, SessionId(3))); 2];
    assert_eq!(w.using, live);
    while let Some(event) = w.opens.pop() {
        w.open(event);
    }
    for f in old {
        w.deliver(f);
    }
    assert_eq!(w.using, live);
    w.heal(false);
}

#[test]
fn delayed_confirm_cannot_displace_a_retry_across_skipped_choices() {
    let (mut w, x, confirm) = pending_confirm();
    let z = skip_choice(&mut w, x);
    let retry = w.opens.pop().unwrap();
    w.open(retry);
    w.deliver(confirm);
    assert_eq!(w.part(1).deadline(), Some(ms(7)));
    assert!(w.writes.is_empty());
    finish_after_skip(w, z);
}

#[test]
fn skipped_choice_invalidates_outstanding_confirmation_writes() {
    let (mut w, x, confirm) = pending_confirm();
    w.deliver(confirm);
    w.part(1).sent(ms(0), x).unwrap(); // Only a prefix was written.
    let z = skip_choice(&mut w, x);
    let retry = w.opens.pop().unwrap();
    w.open(retry);
    let deadline = w.part(1).deadline();
    assert!(w.part(1).sent(ms(2), x).is_err());
    w.write(0);
    assert_eq!(w.using, [None; 2]);
    assert_eq!(w.part(1).deadline(), deadline);
    assert_eq!(w.part(1).poll(), None);
    finish_after_skip(w, z);
}

#[test]
fn skipped_choice_stops_live_traffic_before_late_writes() {
    let (mut w, x, confirm) = pending_confirm();
    w.deliver(confirm);
    w.write(0);
    // Leave a duplicate reply in the writer and Confirmed in flight.
    w.deliver(confirm);
    let z = skip_choice(&mut w, x);
    w.timer(1);
    assert_eq!(w.writes.len(), 2); // reply and idle heartbeat
    let retry = w.opens.pop().unwrap();
    w.open(retry);
    assert_eq!(w.using, [None; 2]);
    assert!(w.saw(Action::Stop(x, SessionId(1))));
    let count = w.pending.len();
    while !w.writes.is_empty() {
        w.write(0);
    }
    assert_eq!(w.pending.len(), count);
    assert!(w.part(1).received(ms(2), x).is_err());
    finish_after_skip(w, z);
}

// #3528 promise 4. Even if the authenticated retry is already closed,
// its retirement notice arrives before the old confirmation.
#[test]
fn skipped_choice_close_before_open_also_retires_the_old_path() {
    let (mut w, x, confirm) = pending_confirm();
    let z = skip_choice(&mut w, x);
    w.cut(0, z);
    let close = w.pending.pop().unwrap();
    assert_eq!(close.action, Action::Close(z));
    w.deliver(close);
    let before = w.part(1).deadline();
    w.deliver(confirm);
    let late = w.opens.pop().unwrap();
    w.open(late);
    assert_eq!(w.part(1).deadline(), before);
    assert!(w.writes.is_empty());
    w.heal(true);
}

// #3528 promise 4. Both ends have retired 1. L has chosen z for 2 but
// hasn't heard Accept yet. H's competing y can only retire through 1.
fn awaiting_accept() -> (World, Attempt, Attempt) {
    let mut w = World::established(0);
    let (old, _) = w.using[0].unwrap();
    for i in 0..2 {
        w.cut(i, old);
        w.timer(i);
    }
    w.now = ms(1);
    w.timer(0);
    w.timer(1);
    let z = w.open_pair(0);
    let y = w.dialing[1].unwrap();
    assert_eq!(y.replaces, Some(SessionId(1)));
    assert!(w.saw(Action::Send(z, Message::Choose(SessionId(2)))));
    assert_eq!(w.using, [None; 2]);
    (w, z, y)
}

#[test]
fn older_retry_preserves_the_newer_choice_awaiting_accept() {
    for close_first in [false, true] {
        let (mut w, z, y) = awaiting_accept();
        let deadline = w.part(0).deadline();
        assert_eq!(deadline, Some(ms(6)));
        if close_first {
            w.cut(1, y);
            let close = w.pending.pop().unwrap();
            assert_eq!(close.action, Action::Close(y));
            w.deliver(close);
        }
        let incoming = w.opens.remove(1);
        assert_eq!(incoming.1, y);
        w.open(incoming);
        assert!(!w.saw(Action::Close(z)));
        assert_eq!(w.opened[0], [z]);
        assert_eq!(w.part(0).deadline(), deadline);
        // No clock step, redial or substitute choice can repair this trace.
        w.handshake();
        assert_eq!(w.using, [Some((z, SessionId(2))); 2]);
    }
}

// #3528 promise 4, hgl_std#134 §3. H missed choice 2.
// The retry naming it authenticates just after its own admission budget.
#[test]
fn expired_retry_retires_the_old_carrier_in_either_notification_order() {
    let x = Attempt {
        from: ProcessId(1),
        to: ProcessId(2),
        number: 1,
        replaces: None,
    };
    let s = SessionId(1);
    let z = Attempt {
        number: 3,
        replaces: Some(SessionId(2)),
        ..x
    };
    for close_first in [false, true] {
        let mut h = Link::new(x.to, x.from, Settings::default()).unwrap();
        h.opened(ms(0), x, ms(0)).unwrap();
        h.receive(ms(0), x, Message::Choose(s)).unwrap();
        assert_eq!(actions(&mut h), [Action::Send(x, Message::Accept(s))]);
        h.receive(ms(0), x, Message::Confirm(s)).unwrap();
        assert_eq!(actions(&mut h), [Action::Send(x, Message::Confirmed(s))]);
        h.confirmed_written(ms(0), x, s).unwrap();
        assert_eq!(actions(&mut h), [Action::Live(x, s)]);
        h.tick(ms(2000), 0).unwrap();
        assert_eq!(actions(&mut h), [Action::Send(x, Message::Heartbeat(s))]);
        h.sent(ms(2000), x).unwrap();

        let now = ms(3501);
        let mut expected = vec![Action::Stop(x, s), Action::Dead(x, s), Action::Close(x)];
        if close_first {
            h.broken(now, z).unwrap();
        } else {
            let result = h.opened(now, z, ms(500));
            assert_eq!(h.live(), None);
            result.unwrap();
            expected.push(Action::Close(z));
        }
        assert_eq!(actions(&mut h), expected);
        assert_eq!(h.deadline(), Some(now));
        if close_first {
            assert!(h.opened(now, z, ms(500)).is_err());
        } else {
            h.broken(now, z).unwrap();
        }
        assert!(h.receive(now, z, Message::Choose(SessionId(3))).is_err());
        assert_eq!(h.poll(), None);
        h.tick(now, 0).unwrap();
        assert_eq!(h.deadline(), Some(ms(3751)));
        h.tick(ms(3751), 0).unwrap();
        assert!(matches!(h.poll(), Some(Action::Dial(a)) if a.replaces == z.replaces));
    }
}

// #3528 promises 1 and 4. Once Renew has been drained, even a fresh
// incoming attempt must wait for a new pair of process starts.
fn check_renewal(mut h: Link, a: Attempt, now: Time) {
    assert_eq!(h.live(), None);
    assert_eq!(h.deadline(), None);
    let later = Attempt {
        number: a.number + 1,
        replaces: Some(SessionId(u64::MAX)),
        ..a
    };
    assert!(h.opened(now, later, now).is_err());
    h.broken(now, later).unwrap();
    h.broken(now, a).unwrap();
    assert!(
        h.receive(now, a, Message::Choose(SessionId(u64::MAX)))
            .is_err()
    );
    assert!(h.confirmed_written(now, a, SessionId(u64::MAX)).is_err());
    for t in [now, ms(4000), ms(8000)] {
        h.tick(t, 0).unwrap();
        assert_eq!(h.poll(), None);
        assert_eq!(h.deadline(), None);
    }
    h.restarted(ms(8000), ProcessId(3)).unwrap();
    h.tick(ms(8000), 0).unwrap();
    h.tick(ms(8250), 0).unwrap();
    assert_eq!(
        actions(&mut h),
        [Action::Dial(Attempt {
            from: a.to,
            to: ProcessId(3),
            number: 1,
            replaces: None
        })]
    );
}

fn incoming(number: u64) -> Attempt {
    Attempt {
        from: ProcessId(1),
        to: ProcessId(2),
        number,
        replaces: None,
    }
}

// hgl_std#134 §3. Retirement through the last session leaves no successor,
// even if the retry itself is too late or already closed.
#[test]
fn retirement_through_max_renews_on_open_close_or_expiry() {
    let a = Attempt {
        replaces: Some(SessionId(u64::MAX)),
        ..incoming(2)
    };
    check_record(a, a.encode(), Attempt::decode);
    for (now, closed) in [(ms(500), false), (ms(500), true), (ms(3501), false)] {
        let mut h = Link::new(a.to, a.from, Settings::default()).unwrap();
        // Both an outstanding dial and an undecided path must end first.
        h.tick(now, 0).unwrap();
        let Some(Action::Dial(out)) = h.poll() else {
            panic!("missing dial")
        };
        h.opened(now, incoming(1), now).unwrap();
        let mut expected = Vec::new();
        if closed {
            h.broken(now, a).unwrap();
        } else {
            h.opened(now, a, ms(500)).unwrap();
            expected.push(Action::Close(a));
        }
        expected.extend([
            Action::Close(out),
            Action::Close(incoming(1)),
            Action::Renew,
        ]);
        assert_eq!(actions(&mut h), expected);
        assert!(h.opened(now, out, now).is_err());
        h.broken(now, out).unwrap();
        check_renewal(h, a, now);
    }
}

#[test]
fn last_choice_can_confirm_and_renews_only_on_loss() {
    let a = incoming(1);
    let s = SessionId(u64::MAX);
    let choose = Message::Choose(s);
    check_record(choose, choose.encode(), Message::decode);
    let mut h = Link::new(a.to, a.from, Settings::default()).unwrap();
    h.opened(ms(0), a, ms(0)).unwrap();
    h.receive(ms(0), a, choose).unwrap();
    assert_eq!(actions(&mut h), [Action::Send(a, Message::Accept(s))]);

    let mut lost = h.clone();
    let rival = Attempt {
        replaces: Some(s),
        ..incoming(2)
    };
    lost.broken(ms(1), a).unwrap();
    assert_eq!(actions(&mut lost), [Action::Close(a), Action::Renew]);
    check_renewal(lost, a, ms(1));

    let mut replaced = h.clone();
    replaced.opened(ms(1), rival, ms(1)).unwrap();
    assert_eq!(
        actions(&mut replaced),
        [Action::Close(a), Action::Close(rival), Action::Renew]
    );
    check_renewal(replaced, rival, ms(1));

    let mut expired = h.clone();
    expired.tick(ms(3000), 0).unwrap();
    assert_eq!(actions(&mut expired), [Action::Close(a), Action::Renew]);
    check_renewal(expired, a, ms(3000));

    h.receive(ms(1), a, Message::Confirm(s)).unwrap();
    assert_eq!(actions(&mut h), [Action::Send(a, Message::Confirmed(s))]);
    h.confirmed_written(ms(1), a, s).unwrap();
    assert_eq!(actions(&mut h), [Action::Live(a, s)]);
    let mut restarted = h.clone();
    restarted.restarted(ms(2), ProcessId(3)).unwrap();
    let mut ended = vec![Action::Stop(a, s), Action::Dead(a, s), Action::Close(a)];
    assert_eq!(actions(&mut restarted), ended);
    h.broken(ms(2), a).unwrap();
    ended.push(Action::Renew);
    assert_eq!(actions(&mut h), ended);
    check_renewal(h, a, ms(2));
}

// The wire encodes absence as zero. A typed carrier cannot supply zero
// as a real session or even consume a dial number with such a record.
#[test]
fn zero_replacement_cannot_poison_either_notification() {
    let good = Attempt {
        from: ProcessId(2),
        to: ProcessId(1),
        ..incoming(1)
    };
    let bad = Attempt {
        replaces: Some(SessionId(0)),
        ..good
    };
    for closed in [false, true] {
        let mut l = Link::new(bad.to, bad.from, Settings::default()).unwrap();
        if closed {
            l.broken(ms(0), bad).unwrap();
        } else {
            assert!(l.opened(ms(0), bad, ms(0)).is_err());
        }
        assert_eq!(l.poll(), None);
        l.tick(ms(0), 0).unwrap();
        let Some(Action::Dial(out)) = l.poll() else {
            panic!("missing initial dial")
        };
        assert_eq!(out.replaces, None);
        check_record(out, out.encode(), Attempt::decode);
        l.opened(ms(0), good, ms(0)).unwrap();
    }
}
