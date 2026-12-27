//! #3859. Drive the actual submission decisions on virtual time. No
//! sockets, clock reads or sleeps, including for heartbeat and loss.
use super::*;
use hgl_net::{ChannelId, SessionId, mux};

#[derive(Default)]
struct Log {
    events: Vec<Event>,
    beats: usize,
    data: Vec<(ChannelId, Vec<u8>)>,
    taken: Option<(ChannelId, usize)>,
    credits: Vec<ChannelId>,
}

impl Channels for Log {
    fn event(&mut self, _: Time, event: Event) -> Result<(), Error> {
        self.events.push(event);
        Ok(())
    }

    fn receive(&mut self, _: Time, event: mux::Event<'_>) -> Result<(), Error> {
        match event {
            mux::Event::Heartbeat => self.beats += 1,
            mux::Event::Accepted(_) | mux::Event::Opened(_) => {}
            mux::Event::Data(id, bytes) => {
                self.data.push((id, bytes.to_vec()));
                assert!(self.taken.replace((id, bytes.len())).is_none());
            }
            mux::Event::Credit(id) => self.credits.push(id),
            _ => panic!("unexpected {event:?}"),
        }
        Ok(())
    }

    fn drive(&mut self, now: Time, session: &mut Session) -> Result<(), Error> {
        if let Some((id, n)) = self.taken.take() {
            session.taken(now, id, n)?;
        }
        Ok(())
    }

    fn fill(&mut self, _: Time, id: ChannelId, out: &mut [u8]) -> mux::Fill {
        out[..32].fill(id.0 as u8);
        mux::Fill {
            written: 32,
            more: false,
        }
    }
}

fn at(ms: u64) -> Time {
    Time(Duration::from_millis(ms))
}

fn start(local: u128) -> (State, Log, u64, Attempt) {
    let mut state =
        State::new(ProcessId(local), ProcessId(3 - local), Settings::default()).unwrap();
    let mut log = Log::default();
    let requests = state.finish(at(0), 0, &mut log).unwrap();
    let [Request::Dial(tag)] = requests[..] else {
        panic!()
    };
    let [Event::Dial(a)] = log.events[..] else {
        panic!()
    };
    (state, log, tag, a)
}

#[test]
fn sorted_opens_and_duplicate_prefix_keep_the_same_winner() {
    let (mut state, mut log, out, a) = start(1);
    let incoming = state.accepted(at(1)).unwrap().unwrap();
    let other = Attempt {
        from: a.to,
        to: a.from,
        ..a
    };
    // The accepted side arrives first in the batch. The lower dial wins.
    state
        .received(at(1), incoming, other.encode(), PREFIX, &mut log)
        .unwrap();
    state.connected(out);
    let requests = state.finish(at(1), 0, &mut log).unwrap();
    assert_eq!(log.events, [Event::Dial(a), Event::Close(other)]);
    assert!(!state.active(incoming));
    let [Request::Write(tag, buf, range)] = &requests[..] else {
        panic!()
    };
    assert_eq!(*tag, out);
    assert_eq!(&buf[range.clone()], a.encode());
    let duplicate = state.accepted(at(2)).unwrap().unwrap();
    state
        .received(at(2), duplicate, other.encode(), PREFIX, &mut log)
        .unwrap();
    state.finish(at(2), 0, &mut log).unwrap();
    assert!(!state.active(duplicate));
    assert!(state.active(out));
}

#[test]
fn incomplete_prefix_is_bounded_and_a_late_completion_cannot_revive_it() {
    let (mut state, mut log, out, _) = start(2);
    for _ in 0..state.settings.link.max_connections {
        state.accepted(at(1)).unwrap().unwrap();
    }
    assert_eq!(state.accepted(at(1)).unwrap(), None);
    state.begin(at(3002), 0, &mut log).unwrap();
    assert!(state.paths.is_empty());
    state.connected(out);
    assert!(state.finish(at(3002), 0, &mut log).unwrap().is_empty());
    assert_eq!(
        state.deadline(),
        Some(Time(at(3252).0 - Duration::from_nanos(1)))
    );
    let retry = state.finish(at(3252), 0, &mut log).unwrap();
    let [Request::Dial(tag)] = retry[..] else {
        panic!()
    };
    assert_ne!(tag, out);
    state.broken(at(3253), out, &mut log).unwrap();
    assert!(state.active(tag));
}

struct End {
    state: State,
    log: Log,
    tag: u64,
    read: Option<Vec<u8>>,
    write: Option<(Vec<u8>, Range<usize>)>,
}

impl End {
    fn submit(&mut self, now: Time) {
        for request in self.state.finish(now, 0, &mut self.log).unwrap() {
            match request {
                Request::Read(tag, buf) if tag == self.tag => {
                    assert!(self.read.replace(buf).is_none())
                }
                Request::Write(tag, buf, range) if tag == self.tag => {
                    assert!(self.write.replace((buf, range)).is_none());
                }
                _ => panic!("unexpected operation"),
            }
        }
    }

    // Split every record before its last byte. A staged confirmation
    // authorizes no application traffic until the final completion.
    fn deliver(&mut self, to: &mut End, now: Time) {
        let (buf, range) = self.write.take().unwrap();
        let last = range.end - 1;
        let mut input = to.read.take().unwrap();
        input[..last].copy_from_slice(&buf[..last]);
        to.state
            .received(now, to.tag, input, last, &mut to.log)
            .unwrap();
        self.state
            .sent(now, self.tag, buf, last, &mut self.log)
            .unwrap();
        self.submit(now);
        to.submit(now);
        let (buf, range) = self.write.take().unwrap();
        assert_eq!(range, last..last + 1);
        if now == at(5) {
            assert!(self.read.is_none());
            assert_eq!(self.state.session.live(), None);
        }
        let mut input = to.read.take().unwrap();
        input[0] = buf[last];
        self.state
            .sent(now, self.tag, buf, 1, &mut self.log)
            .unwrap();
        to.state
            .received(now, to.tag, input, 1, &mut to.log)
            .unwrap();
        self.submit(now);
        to.submit(now);
    }
}

fn joined() -> (End, End, Attempt) {
    let (mut state, log, tag, a) = start(1);
    state.connected(tag);
    let mut low = End {
        state,
        log,
        tag,
        read: None,
        write: None,
    };
    let (mut state, mut log, losing, _) = start(2);
    state.broken(at(0), losing, &mut log).unwrap();
    let tag = state.accepted(at(0)).unwrap().unwrap();
    let mut high = End {
        state,
        log,
        tag,
        read: None,
        write: None,
    };
    low.submit(at(0));
    high.submit(at(0));
    low.deliver(&mut high, at(1)); // dial prefix
    low.deliver(&mut high, at(2)); // Choose
    high.deliver(&mut low, at(3)); // Accept
    low.deliver(&mut high, at(4)); // Confirm
    high.deliver(&mut low, at(5)); // Confirmed
    for end in [&low, &high] {
        assert_eq!(end.state.session.live(), Some((a, SessionId(1))));
        assert_eq!(end.state.deadline(), Some(at(2005)));
    }
    (low, high, a)
}

#[test]
fn fragmented_confirmation_heartbeat_and_deadline_tie() {
    let (mut low, mut high, a) = joined();
    low.submit(at(2005));
    high.submit(at(2005));
    // Keep the sender alive beyond the receiver's deadline while its
    // first heartbeat is still in flight.
    high.deliver(&mut low, at(2006));
    // The second heartbeat is overdue. Ticking through 6255 before
    // the read would also expire the receiver's silence timer.
    assert_eq!(high.state.deadline(), Some(at(4006)));
    high.state.begin(at(6255), 0, &mut high.log).unwrap();
    low.deliver(&mut high, at(6255));
    assert_eq!(high.log.beats, 1);
    assert_eq!(high.state.deadline(), Some(at(12505)));
    high.state.begin(at(12506), 0, &mut high.log).unwrap();
    assert!(!high.state.active(high.tag));
    assert!(high.log.events.contains(&Event::Dead(a, SessionId(1))));
}

#[test]
fn one_read_can_complete_two_channels_and_return_both_credits() {
    let (mut low, mut high, _) = joined();
    let now = at(6);
    let ids = [ChannelId(1), ChannelId(3)];
    for id in ids {
        assert_eq!(low.state.session.open(now).unwrap(), id);
    }
    low.submit(now);
    for _ in ids {
        low.deliver(&mut high, now);
        high.deliver(&mut low, now);
    }
    for id in ids {
        low.state.session.ready(now, id).unwrap();
    }
    let mut input = high.read.take().unwrap();
    let mut used = 0;
    for _ in ids {
        low.submit(now);
        let (buf, range) = low.write.take().unwrap();
        let n = range.len();
        input[used..used + n].copy_from_slice(&buf[range]);
        used += n;
        low.state.sent(now, low.tag, buf, n, &mut low.log).unwrap();
    }
    high.state
        .received(now, high.tag, input, used, &mut high.log)
        .unwrap();
    assert_eq!(high.log.data, ids.map(|id| (id, vec![id.0 as u8; 32])));
    high.submit(now);
    for _ in ids {
        high.deliver(&mut low, now);
    }
    assert_eq!(low.log.credits, ids);
}
