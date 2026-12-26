//! Data connections (#3528, #3608.1–2,6). The carrier keeps the original
//! attempt on every callback, even across re-use of both process slots.
use super::{Owner, ProcessId, Random, Time, ms};
use hgl_net::SessionId;
use hgl_net::link::{Action, Attempt, Link, Message, Settings};

const BEAT: u64 = 3;
const DEAD: u64 = 8;

fn link(local: ProcessId, remote: ProcessId) -> Link {
    Link::new(
        local,
        remote,
        Settings {
            send_after: ms(BEAT),
            dead_after: ms(DEAD),
            handshake: ms(12),
            retry_min_ms: 1,
            retry_initial_ms: 2,
            retry_max_ms: 3,
            ..Settings::default()
        },
    )
    .unwrap()
}

type Path = (Attempt, SessionId);

#[derive(Default)]
struct Monitor {
    live: Option<Path>,
    last: Option<Path>,
    heard: Time,
    sent: Time,
    closed: Vec<Attempt>,
}

enum Packet {
    Open,
    Control(Message),
    Data(Owner),
    Fragment,
    Close,
}

struct Flight {
    due: Time,
    to: usize,
    attempt: Attempt,
    packet: Packet,
}

/// Both halves of one pair, including competing dials and late completions.
pub(super) struct Pair {
    /// Process slots in ascending order.
    pub(super) slots: [usize; 2],
    /// A fresh start waits for discovery before initiating data traffic.
    pub(super) enabled: bool,
    ids: [ProcessId; 2],
    links: [Link; 2],
    monitor: [Monitor; 2],
    queue: Vec<Flight>,
    muted: Vec<(Attempt, usize)>,
    confirmed: Vec<Path>,
    inbox: [Vec<Owner>; 2],
}

impl Pair {
    /// Install two independent endpoints. Both first timers are due now.
    pub(super) fn new(slots: [usize; 2], ids: [ProcessId; 2]) -> Self {
        Self {
            slots,
            enabled: true,
            ids,
            links: [link(ids[0], ids[1]), link(ids[1], ids[0])],
            monitor: Default::default(),
            queue: vec![],
            muted: vec![],
            confirmed: vec![],
            inbox: Default::default(),
        }
    }

    /// Does this pair include the given process?
    pub(super) fn contains(&self, slot: usize) -> bool {
        self.slots.contains(&slot)
    }

    /// Both sides must have confirmed the very same path.
    pub(super) fn connected(&self) -> bool {
        self.monitor[0].live.is_some() && self.monitor[0].live == self.monitor[1].live
    }

    /// Snapshot the carrier for checking continuity through locator loss.
    pub(super) fn path(&self) -> (Attempt, SessionId) {
        assert!(self.connected());
        self.monitor[0].live.unwrap()
    }

    /// One start is gone. The survivor learns the authenticated new identity.
    pub(super) fn restart(&mut self, now: Time, slot: usize, id: ProcessId) {
        let i = usize::from(self.slots[1] == slot);
        self.enabled = false;
        self.ids[i] = id;
        self.links[i] = link(id, self.ids[1 - i]);
        let m = &mut self.monitor[i];
        if let Some(path) = m.live.take() {
            m.last = Some(path);
        }
        self.links[1 - i].restarted(now, id).unwrap();
        self.drain(now, 1 - i, ms(1));
        assert!(!self.connected());
    }

    /// Break the whole connection or blackhole just one direction. Neither
    /// endpoint is told about a blackhole, even if it keeps writing.
    pub(super) fn cut(&mut self, now: Time, slot: usize, silent: bool) {
        let i = usize::from(self.slots[1] == slot);
        let mut attempts: Vec<_> = self.queue.iter().map(|f| f.attempt).collect();
        attempts.extend(self.monitor.iter().filter_map(|m| m.live.map(|p| p.0)));
        for a in attempts {
            if silent {
                self.muted.push((a, i));
            } else {
                for end in 0..2 {
                    self.broken(now, end, a);
                }
            }
        }
    }

    fn broken(&mut self, now: Time, i: usize, a: Attempt) {
        self.links[i].broken(now, a).unwrap();
        self.drain(now, i, ms(1));
        if !self.monitor[i].closed.contains(&a) {
            self.monitor[i].closed.push(a);
        }
        assert!(self.links[i].live().is_none_or(|p| p.0 != a));
    }

    fn queue(
        &mut self,
        now: Time,
        delay: std::time::Duration,
        to: usize,
        a: Attempt,
        packet: Packet,
    ) {
        // Each direction is FIFO. An earlier write may still be in transit.
        let due = self
            .queue
            .iter()
            .rev()
            .find(|f| f.attempt == a && f.to == to)
            .map_or(now.after(delay), |f| f.due.max(now.after(delay)));
        self.queue.push(Flight {
            due,
            to,
            attempt: a,
            packet,
        });
    }

    fn drain(&mut self, now: Time, i: usize, delay: std::time::Duration) {
        let mut written = None;
        while let Some(action) = self.links[i].poll() {
            let m = &mut self.monitor[i];
            match action {
                Action::Dial(a) => {
                    assert_eq!((a.from, a.to), (self.ids[i], self.ids[1 - i]));
                    self.queue(now, delay, 1 - i, a, Packet::Open);
                }
                Action::Send(a, msg) => {
                    match msg {
                        Message::Confirmed(s) => {
                            written = Some((a, s));
                        }
                        Message::Heartbeat(s) => {
                            assert_eq!(m.live, Some((a, s)));
                            assert_eq!(now.since(m.sent), ms(BEAT), "heartbeat outside silence");
                            assert!(self.links[i].heartbeat_due(now, a));
                            self.links[i].sent(now, a).unwrap();
                            m.sent = now;
                        }
                        _ => {}
                    }
                    self.queue(now, delay, 1 - i, a, Packet::Control(msg));
                }
                Action::Live(a, s) => {
                    assert!(self.confirmed.contains(&(a, s)));
                    assert!(!m.closed.contains(&a));
                    assert_eq!(m.live.replace((a, s)), None, "two usable paths");
                    m.sent = now;
                    m.heard = now;
                    if let Some(other) = self.monitor[1 - i].live {
                        assert_eq!(other, (a, s), "peers disagree");
                    }
                }
                Action::Stop(a, s) => {
                    assert_eq!(m.live.take(), Some((a, s)));
                    m.last = Some((a, s));
                    assert_eq!(self.links[i].poll(), Some(Action::Dead(a, s)));
                    assert_eq!(self.links[i].poll(), Some(Action::Close(a)));
                    self.close(now, i, a);
                }
                Action::Close(a) => {
                    assert!(m.live.is_none_or(|p| p.0 != a));
                    self.close(now, i, a);
                }
                Action::Dead(..) | Action::Renew => panic!("unexpected teardown"),
            }
        }
        // Confirmed can be followed by loser closures. Drain them before
        // reporting either the partial or the final write completion.
        if let Some((a, s)) = written {
            self.links[i].sent(now, a).unwrap();
            self.links[i].confirmed_written(now, a, s).unwrap();
            self.confirmed.push((a, s));
            self.drain(now, i, delay);
        }
        assert_eq!(self.links[i].live(), self.monitor[i].live);
    }

    fn close(&mut self, now: Time, i: usize, a: Attempt) {
        self.monitor[i].closed.push(a);
        if !self.monitor[1 - i].closed.contains(&a) {
            self.queue(now, ms(1), 1 - i, a, Packet::Close);
        }
    }

    fn deliver(&mut self, now: Time, f: Flight, rng: &mut Random) {
        let (i, a) = (f.to, f.attempt);
        if self.muted.contains(&(a, i)) {
            return;
        }
        if matches!(f.packet, Packet::Close) {
            self.broken(now, i, a);
            return;
        }
        if matches!(f.packet, Packet::Open) {
            // Simultaneous completions have already been ordered by dialler.
            for end in [1 - i, i] {
                let stale = !self.ids.contains(&a.from)
                    || !self.ids.contains(&a.to)
                    || self.monitor[end].closed.contains(&a);
                let opened = self.links[end].opened(now, a, now);
                if stale {
                    assert!(opened.is_err(), "reopened a retired attempt");
                }
                if opened.is_err() {
                    self.close(now, end, a);
                }
                self.drain(now, end, rng.delay());
            }
            return;
        }
        let m = &mut self.monitor[i];
        let stale =
            m.closed.contains(&a) || !self.ids.contains(&a.from) || !self.ids.contains(&a.to);
        let live = m.live.is_some_and(|p| p.0 == a);
        match f.packet {
            Packet::Control(msg) => {
                let result = self.links[i].receive(now, a, msg);
                if stale {
                    assert!(result.is_err(), "accepted a retired control");
                } else if live {
                    result.unwrap();
                    m.heard = now;
                }
            }
            Packet::Data(_) | Packet::Fragment => {
                assert_eq!(self.links[i].received(now, a).is_ok(), live);
                if live {
                    m.heard = now;
                    if let Packet::Data(owner) = f.packet {
                        self.inbox[i].push(owner);
                    }
                }
            }
            _ => unreachable!(),
        }
        self.drain(now, i, rng.delay());
    }

    // Replay callbacks *into* the replacement, without filtering in the carrier.
    fn stale(&mut self, now: Time, i: usize, (a, s): Path) {
        let l = &mut self.links[i];
        let before = (l.live(), l.deadline());
        assert!(l.received(now, a).is_err());
        assert!(l.sent(now, a).is_err());
        assert!(l.confirmed_written(now, a, s).is_err());
        assert!(l.receive(now, a, Message::Heartbeat(s)).is_err());
        assert!(l.receive(now, a, Message::Confirmed(s)).is_err());
        l.broken(now, a).unwrap();
        assert_eq!(l.poll(), None);
        assert_eq!((l.live(), l.deadline()), before);
    }

    /// Deliver due messages first. A byte at the deadline still saves a link.
    pub(super) fn step(&mut self, now: Time, rng: &mut Random) {
        let mut j = 0;
        while j < self.queue.len() {
            if self.queue[j].due > now {
                j += 1;
                continue;
            }
            let flight = self.queue.remove(j);
            self.deliver(now, flight, rng);
        }
        if !self.enabled {
            return;
        }
        let lower = usize::from(self.ids[1] < self.ids[0]);
        for i in [lower, 1 - lower] {
            let m = &self.monitor[i];
            let before = m.live;
            let expired = before.is_some() && now.since(m.heard) == ms(DEAD);
            if self.links[i].deadline().is_some_and(|d| d <= now) {
                self.links[i].tick(now, rng.sample()).unwrap();
                self.drain(now, i, rng.delay());
            }
            let m = &mut self.monitor[i];
            if expired {
                assert_eq!(m.live, None, "late death");
            } else if before.is_some() {
                assert_eq!(m.live, before, "early death");
                assert!(now.since(m.sent) < ms(BEAT), "missing heartbeat");
            }
            if m.live.is_some()
                && let Some(old) = m.last.take()
            {
                self.stale(now, i, old);
            }
            if let Some((a, _)) = self.monitor[i].live
                && rng.pick(5) == 0
            {
                self.write(now, i, a, Packet::Fragment, rng);
            }
        }
    }

    fn write(&mut self, now: Time, i: usize, a: Attempt, packet: Packet, rng: &mut Random) {
        self.links[i].sent(now, a).unwrap();
        self.monitor[i].sent = now;
        self.queue(now, rng.delay(), 1 - i, a, packet);
    }

    /// Submit an application message only after both confirmations.
    pub(super) fn send(&mut self, now: Time, slot: usize, owner: Owner, rng: &mut Random) {
        let i = usize::from(self.slots[1] == slot);
        if self.connected() {
            let (a, _) = self.monitor[i].live.unwrap();
            self.write(now, i, a, Packet::Data(owner), rng);
        }
    }

    /// Take all application bytes for this reader, in order.
    pub(super) fn arrived(&mut self, slot: usize) -> impl Iterator<Item = Owner> {
        let i = usize::from(self.slots[1] == slot);
        let n = if self.contains(slot) {
            self.inbox[i].len()
        } else {
            0
        };
        self.inbox[i].drain(..n)
    }
}
