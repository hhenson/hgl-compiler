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
        retry_max_ms: 3,
        ..Settings::default()
    }
}

#[derive(Clone, Copy, Debug)]
struct Flight {
    from: usize,
    action: Action,
}

#[derive(Clone)]
struct World {
    now: Time,
    ids: [ProcessId; 2],
    sides: [Option<Link>; 2],
    next_id: u128,
    pending: Vec<Flight>,
    history: Vec<Flight>,
    // An independent record of what the driver has been told it may use.
    using: [Option<Session>; 2],
    opened: [Vec<Attempt>; 2],
    heard: [Time; 2],
    sent: [Time; 2],
}

impl World {
    fn new() -> Self {
        let ids = [ProcessId(1), ProcessId(2)];
        Self {
            now: Time::default(),
            ids,
            sides: [0, 1].map(|i| Some(Link::new(ids[i], ids[1 - i], settings()).unwrap())),
            next_id: 3,
            pending: vec![],
            history: vec![],
            using: [None; 2],
            opened: [vec![], vec![]],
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
                }
                Action::Send(a, m) => {
                    assert!(self.opened[i].contains(&a));
                    match m {
                        Message::Choose(_) => assert!(lower, "only the lower identity decides"),
                        Message::Confirm(s) => {
                            assert!(!lower && self.saw(Action::Send(a, Message::Choose(s))));
                        }
                        Message::Commit(s) => {
                            assert!(lower && self.saw(Action::Send(a, Message::Confirm(s))));
                        }
                        Message::Heartbeat(s) => {
                            assert_eq!(self.using[i], Some((a, s)));
                            assert!(self.now.since(self.sent[i]) >= settings().send_after);
                        }
                    }
                    self.sent[i] = self.now;
                }
                Action::Live(a, s) => {
                    assert_eq!(self.using[i].replace((a, s)), None);
                    assert!(self.opened[i].contains(&a));
                    assert!(
                        self.saw(Action::Send(a, Message::Commit(s))),
                        "unconfirmed data"
                    );
                    assert!(
                        !self.saw(action)
                            || !self
                                .history
                                .iter()
                                .any(|f| f.from == i && f.action == action)
                    );
                    self.heard[i] = self.now;
                }
                Action::Stop(a, s) => {
                    assert_eq!(self.using[i].take(), Some((a, s)));
                    assert_eq!(self.part(i).poll(), Some(Action::Dead(a, s)));
                    assert_eq!(self.part(i).poll(), Some(Action::Close(a)));
                    self.opened[i].retain(|x| *x != a);
                    self.pending.push(Flight {
                        from: i,
                        action: Action::Close(a),
                    });
                }
                Action::Close(a) => {
                    assert_ne!(self.using[i].map(|x| x.0), Some(a));
                    self.opened[i].retain(|x| *x != a);
                }
                _ => panic!("unexpected action {action:?}"),
            }
            if matches!(
                action,
                Action::Dial(_) | Action::Send(..) | Action::Close(_)
            ) {
                self.pending.push(flight);
            }
            self.history.push(flight);
        }
        self.check();
    }

    fn check(&self) {
        for i in 0..2 {
            assert_eq!(self.sides[i].as_ref().and_then(Link::live), self.using[i]);
            if let Some((a, _)) = self.using[i] {
                assert!(self.ids.contains(&a.from) && self.ids.contains(&a.to));
                assert!(self.opened[i].contains(&a));
            }
        }
        if let [Some(a), Some(b)] = self.using {
            assert_eq!(a, b, "two carriers");
        }
    }

    fn timer(&mut self, i: usize) {
        let now = self.now;
        let silent = self.using[i].is_some() && now.since(self.heard[i]) >= settings().dead_after;
        self.part(i).tick(now, 0).unwrap();
        self.drain(i);
        if silent {
            assert_eq!(self.using[i], None, "silent connection still live");
        }
    }

    fn deliver(&mut self, f: Flight) {
        let now = self.now;
        let i = 1 - f.from;
        if let Action::Dial(a) = f.action {
            // The dial completed. Either end can already have abandoned it.
            for j in [f.from, i] {
                if self.sides[j].is_some() && self.part(j).opened(now, a).is_ok() {
                    assert!(!self.opened[j].contains(&a));
                    self.opened[j].push(a);
                    self.drain(j);
                }
            }
        } else if self.sides[i].is_some() {
            match f.action {
                Action::Send(a, m) => {
                    let old = self.using[i];
                    let known = self.opened[i].contains(&a);
                    if self.part(i).receive(now, a, m).is_ok() && old.map(|x| x.0) == Some(a) {
                        self.heard[i] = now;
                    }
                    self.drain(i);
                    if !known {
                        assert_eq!(old, self.using[i], "retired attempt changed the winner");
                    }
                }
                Action::Close(a) => self.cut(i, a),
                _ => unreachable!(),
            }
        }
    }

    fn cut(&mut self, i: usize, a: Attempt) {
        let now = self.now;
        self.part(i).broken(now, a).unwrap();
        self.drain(i);
    }

    fn die(&mut self, i: usize) {
        self.sides[i] = None;
        self.using[i] = None;
        self.opened[i].clear();
        self.check();
    }

    fn restart(&mut self, i: usize) {
        self.die(i);
        let id = ProcessId(self.next_id);
        self.next_id += 1;
        self.ids[i] = id;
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

    // A constructive liveness check from EVERY prefix. Restore failed peers,
    // give every outstanding packet a turn, then run timely reliable delivery.
    fn heal(mut self) {
        for i in 0..2 {
            if self.sides[i].is_none() {
                self.restart(i);
            }
        }
        for _ in 0..64 {
            if !self.pending.is_empty() {
                let f = self.pending.remove(0);
                self.deliver(f);
            } else if self.using.iter().all(Option::is_some) {
                return;
            } else {
                self.now = self.next().expect("no route to a retry");
                for i in 0..2 {
                    self.timer(i);
                }
            }
        }
        panic!("did not converge: {:?}", self.history);
    }

    // Every enabled timer, dial, message, loss, repetition, local break,
    // death and restart. A pending flight may be delayed past any other.
    fn explore(&self, depth: usize) -> usize {
        self.check();
        self.clone().heal();
        let mut states = 1;
        if depth == 0 {
            return states;
        }
        let mut branch = |w: Self| {
            w.check();
            states += w.explore(depth - 1);
        };
        for (k, &f) in self.pending.iter().enumerate() {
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
                for &a in &self.opened[i] {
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
    for _ in 0..4 {
        let f = w.pending.pop().unwrap();
        w.deliver(f);
        states += w.explore(3);
    }
    eprintln!("{states} prefixes");
}
