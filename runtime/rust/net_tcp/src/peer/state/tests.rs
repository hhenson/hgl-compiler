//! #3859. Drive the actual submission decisions on virtual time. No
//! clock reads or sleeps. Only the completion test needs loopback sockets.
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
    state.queue(Report::Read(incoming, other.encode(), PREFIX));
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
    state.queue(Report::Read(duplicate, other.encode(), PREFIX));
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
    assert_eq!(state.accepted(at(3001)).unwrap(), None);
    state.begin(at(3002), 0, &mut log).unwrap();
    assert!(!state.active(out));
    let fresh = state.accepted(at(3002)).unwrap().unwrap();
    state.connected(out);
    let requests = state.finish(at(3002), 0, &mut log).unwrap();
    assert!(
        matches!(&requests[..], [Request::Read(tag, buf)] if *tag == fresh && buf.len() == PREFIX)
    );
    assert_eq!(state.paths.len(), 1);
    assert!(state.active(fresh));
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
        to.state.queue(Report::Read(to.tag, input, last));
        self.state.queue(Report::Written(self.tag, buf, last));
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
        self.state.queue(Report::Written(self.tag, buf, 1));
        to.state.queue(Report::Read(to.tag, input, 1));
        self.submit(now);
        to.submit(now);
    }
}

fn confirming() -> (End, End, Attempt) {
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
    (low, high, a)
}

fn joined() -> (End, End, Attempt) {
    let (mut low, mut high, a) = confirming();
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
        low.state.queue(Report::Written(low.tag, buf, n));
    }
    high.state.queue(Report::Read(high.tag, input, used));
    high.submit(now);
    assert_eq!(high.log.data, ids.map(|id| (id, vec![id.0 as u8; 32])));
    for _ in ids {
        high.deliver(&mut low, now);
    }
    assert_eq!(low.log.credits, ids);
}

fn retry(a: Attempt) -> Attempt {
    Attempt {
        number: 2,
        replaces: Some(SessionId(1)),
        ..a
    }
}

// hgl_std#134 §3. A final byte just after expiry proves retirement but
// cannot make the expired retry usable. Ignore old traffic in this batch.
#[test]
fn expired_prefix_still_retires_the_live_path() {
    let (mut low, mut high, old) = joined();
    let tag = high.state.accepted(at(6)).unwrap().unwrap();
    let replacement = retry(old);
    let prefix = replacement.encode();
    high.state
        .queue(Report::Read(tag, prefix.clone(), PREFIX - 1));
    let requests = high.state.finish(at(6), 0, &mut high.log).unwrap();
    assert!(matches!(&requests[..], [Request::Read(t, buf)] if *t == tag && buf.len() == 1));

    low.submit(at(2005));
    let (buf, range) = low.write.take().unwrap();
    let now = at(3007);
    high.state.begin(now, 0, &mut high.log).unwrap();
    high.state
        .queue(Report::Read(tag, vec![prefix[PREFIX - 1]], 1));
    high.state.queue(Report::Read(high.tag, buf, range.len()));
    high.state.finish(now, 0, &mut high.log).unwrap();
    assert_eq!(high.log.beats, 0);
    assert!(high.log.events.ends_with(&[
        Event::Dead(old, SessionId(1)),
        Event::Close(old),
        Event::Close(replacement)
    ]));
    assert!(high.state.paths.is_empty());
}

#[test]
fn cleanup_after_prefix_respects_admission_and_duplicate_rejection() {
    let (_, mut high, old) = joined();
    for a in [old, retry(old)] {
        let tag = high.state.accepted(at(6)).unwrap().unwrap();
        high.state.queue(Report::Read(tag, a.encode(), PREFIX));
        high.state.queue(Report::Lost(tag));
        high.state.finish(at(6), 0, &mut high.log).unwrap();
        assert!(!high.state.active(tag));
        assert_eq!(high.state.active(high.tag), a == old);
    }
    assert!(high.log.events.ends_with(&[
        Event::Dead(old, SessionId(1)),
        Event::Close(old),
        Event::Close(retry(old))
    ]));
}

#[test]
fn simultaneous_retry_prevents_even_a_transient_live_event() {
    for retry_first in [true, false] {
        let (_, mut high, old) = confirming();
        let (buf, range) = high.write.take().unwrap();
        let last = range.end - 1;
        high.state.queue(Report::Written(high.tag, buf, last));
        high.submit(at(5));
        let (buf, range) = high.write.take().unwrap();
        assert_eq!(range.len(), 1);
        let tag = high.state.accepted(at(5)).unwrap().unwrap();
        let prefix = Report::Read(tag, retry(old).encode(), PREFIX);
        let written = Report::Written(high.tag, buf, 1);
        let batch = if retry_first {
            [prefix, written]
        } else {
            [written, prefix]
        };
        for report in batch {
            high.state.queue(report);
        }
        high.state.finish(at(5), 0, &mut high.log).unwrap();
        assert!(high.state.active(tag));
        assert!(!high.state.active(high.tag));
        assert!(!high.log.events.iter().any(|e| matches!(e, Event::Live(..))));
    }
}

/// #4135: a failed arrival leaves the listener ready for resubmission.
/// A failed dial retires its tag before the next read or write.
#[test]
fn socket_failures_before_admission() {
    use crate::peer::{Completion, Done, Peer, TcpListener, TcpStream, io};

    let (state, mut log, tag, _) = start(1);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let mut peer = Peer {
        state,
        listener: Some(listener),
        address,
        sockets: BTreeMap::new(),
        connecting: 1,
        limit: 1,
    };
    let completion = |tag, done| Completion {
        tag,
        done,
        cleanup_error: None,
    };
    let reset = |_: &TcpStream| Err(io::ErrorKind::InvalidInput.into());
    for error in [
        io::ErrorKind::ConnectionReset.into(),
        io::ErrorKind::TimedOut.into(),
        io::ErrorKind::NetworkDown.into(),
        rustix::io::Errno::PROTO.into(),
        #[cfg(target_os = "linux")]
        rustix::io::Errno::NOPROTOOPT.into(),
        #[cfg(target_os = "linux")]
        rustix::io::Errno::HOSTDOWN.into(),
        #[cfg(target_os = "linux")]
        rustix::io::Errno::NONET.into(),
        #[cfg(target_os = "linux")]
        rustix::io::Errno::OPNOTSUPP.into(),
    ] {
        let failed = Done::Accepted(peer.listener.take().unwrap(), Err(error));
        peer.complete(at(1), completion(0, failed), reset).unwrap();
    }
    let listener = peer.listener.take().unwrap();
    let client = TcpStream::connect(address).unwrap();
    let (server, _) = listener.accept().unwrap();
    #[cfg(target_os = "linux")]
    {
        // The same errno from setsockopt must still stop the run.
        let setup = rustix::io::Errno::NOPROTOOPT;
        let error = crate::peer::configured(&server, |_| Err(setup.into())).unwrap_err();
        assert_eq!(error.raw_os_error(), Some(setup.raw_os_error()));
    }
    let accepted = Done::Accepted(listener, Ok(server));
    peer.complete(at(1), completion(0, accepted), reset)
        .unwrap();
    assert!(peer.listener.is_some());
    assert_eq!(peer.state.paths.len(), 1);
    let connected = Done::Connected(Ok(client));
    peer.complete(at(1), completion(tag, connected), reset)
        .unwrap();
    assert_eq!(peer.connecting, 0);
    assert!(peer.sockets.is_empty());
    peer.state.finish(at(1), 0, &mut log).unwrap();
    assert!(!peer.state.active(tag));

    let listener = peer.listener.take().unwrap();
    let failed = Done::Accepted(listener, Err(io::ErrorKind::PermissionDenied.into()));
    let error = peer
        .complete(at(2), completion(0, failed), reset)
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
}
