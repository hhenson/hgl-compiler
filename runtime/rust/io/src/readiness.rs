//! The portable proactor. Each loan has its own registration until the
//! first completed operation. No operation waits inside an event handler.

use std::collections::{HashMap, VecDeque};
use std::io::{self, Read, Write};
use std::net::SocketAddr;
use std::ops::Range;

use mio::event::Source;
use mio::net::{TcpListener, TcpStream};
use mio::{Events, Interest, Poll, Token};

use crate::kernel::{CALENDAR, TIMER, Timer};
use crate::{Backend, Completion, Deadline, Done, Kind, Op};

/// A spurious writable edge can precede connection establishment.
fn connected(peer: io::Result<SocketAddr>) -> Option<io::Result<usize>> {
    match peer {
        Err(e) if e.kind() == io::ErrorKind::NotConnected || in_progress(&e) => None,
        result => Some(result.map(|_| 0)),
    }
}

fn in_progress(error: &io::Error) -> bool {
    #[cfg(unix)]
    {
        error.raw_os_error() == Some(libc::EINPROGRESS)
    }
    #[cfg(not(unix))]
    {
        error.kind() == io::ErrorKind::WouldBlock
    }
}

fn free_token<T>(next: &mut usize, loans: &HashMap<Token, T>) -> Token {
    loop {
        let token = Token(*next);
        *next = next.wrapping_add(1);
        if token != TIMER && token != CALENDAR && !loans.contains_key(&token) {
            return token;
        }
    }
}

pub(super) struct Ready {
    poll: Poll,
    timer: Timer,
    events: Events,
    next: usize,
    loans: HashMap<Token, (u64, Loan)>,
}

enum Loan {
    Accept(TcpListener),
    Connect(TcpStream),
    Receive(TcpStream, Vec<u8>),
    Send(TcpStream, Vec<u8>, Range<usize>),
}

impl Loan {
    fn source(&mut self) -> (&mut dyn Source, Interest) {
        match self {
            Self::Accept(s) => (s, Interest::READABLE),
            Self::Receive(s, _) => (s, Interest::READABLE),
            Self::Connect(s) | Self::Send(s, ..) => (s, Interest::WRITABLE),
        }
    }

    fn failed(self, error: io::Error) -> Done {
        match self {
            Self::Accept(s) => Done::Accepted(s.into(), Err(error)),
            Self::Connect(_) => Done::Connected(Err(error)),
            Self::Receive(s, buf) => Done::Received(s.into(), buf, Err(error)),
            Self::Send(s, buf, _) => Done::Sent(s.into(), buf, Err(error)),
        }
    }

    /// A stale edge is no completion. Otherwise remove the registration
    /// before returning the handle for another loan.
    fn attempt(mut self, tag: u64, poll: &Poll) -> Result<Completion, Self> {
        let mut accepted = None;
        let result = match &mut self {
            Self::Accept(s) => s.accept().map(|(stream, _)| {
                accepted = Some(stream.into());
                0
            }),
            Self::Connect(s) => match s.take_error() {
                Ok(Some(e)) | Err(e) => Err(e),
                Ok(None) => match connected(s.peer_addr()) {
                    None => return Err(self),
                    Some(result) => result,
                },
            },
            Self::Receive(s, buf) => s.read(buf),
            Self::Send(s, buf, range) => s.write(&buf[range.clone()]),
        };
        if result
            .as_ref()
            .is_err_and(|e| e.kind() == io::ErrorKind::WouldBlock)
        {
            return Err(self);
        }
        let cleanup = poll.registry().deregister(self.source().0);
        Ok(finish(tag, result, cleanup, |result| match self {
            Self::Accept(s) => Done::Accepted(s.into(), result.map(|_| accepted.unwrap())),
            Self::Connect(s) => Done::Connected(result.map(|_| s.into())),
            Self::Receive(s, buf) => Done::Received(s.into(), buf, result),
            Self::Send(s, buf, _) => Done::Sent(s.into(), buf, result),
        }))
    }
}

fn finish(
    tag: u64,
    result: io::Result<usize>,
    cleanup: io::Result<()>,
    wrap: impl FnOnce(io::Result<usize>) -> Done,
) -> Completion {
    // Deregistration cannot undo a successful transfer or restore its bytes.
    Completion {
        tag,
        done: wrap(result),
        cleanup_error: cleanup.err(),
    }
}

impl Ready {
    pub(super) fn new() -> io::Result<Self> {
        let poll = Poll::new()?;
        Ok(Self {
            timer: Timer::register(&poll)?,
            poll,
            events: Events::with_capacity(1),
            next: 0,
            loans: HashMap::new(),
        })
    }

    fn register(&mut self, tag: u64, mut loan: Loan) -> Option<Done> {
        let token = free_token(&mut self.next, &self.loans);
        let (source, interest) = loan.source();
        if let Err(e) = self.poll.registry().register(source, token, interest) {
            return Some(loan.failed(e));
        }
        self.loans.insert(token, (tag, loan));
        None
    }
}

impl Backend for Ready {
    const KIND: Kind = Kind::Readiness;

    fn start(&mut self, tag: u64, op: Op) -> Option<Done> {
        let loan = match op {
            Op::Accept(s) => match s.set_nonblocking(true) {
                Err(e) => Err(Done::Accepted(s, Err(e))),
                Ok(()) => Ok(Loan::Accept(TcpListener::from_std(s))),
            },
            Op::Connect(addr) => TcpStream::connect(addr)
                .map(Loan::Connect)
                .map_err(|e| Done::Connected(Err(e))),
            Op::Receive(s, buf) => match s.set_nonblocking(true) {
                Err(e) => Err(Done::Received(s, buf, Err(e))),
                Ok(()) => Ok(Loan::Receive(TcpStream::from_std(s), buf)),
            },
            Op::Send(s, buf, range) => match s.set_nonblocking(true) {
                Err(e) => Err(Done::Sent(s, buf, Err(e))),
                Ok(()) => Ok(Loan::Send(TcpStream::from_std(s), buf, range)),
            },
            Op::Close(_) => unreachable!("handled by Sockets"),
        };
        match loan {
            Ok(loan) => self.register(tag, loan),
            Err(done) => Some(done),
        }
    }

    fn poll(
        &mut self,
        deadline: Deadline,
        limit: usize,
        ready: &mut VecDeque<Completion>,
    ) -> io::Result<()> {
        if self.events.capacity() != limit {
            self.events = Events::with_capacity(limit);
        }
        let timeout = self.timer.arm(&self.poll, deadline)?;
        self.poll.poll(&mut self.events, timeout)?;
        for event in &self.events {
            let token = event.token();
            #[cfg(target_os = "macos")]
            if token == CALENDAR {
                self.timer.changed()?;
                continue;
            }
            let Some((tag, loan)) = self.loans.remove(&token) else {
                continue;
            };
            match loan.attempt(tag, &self.poll) {
                Ok(completion) => ready.push_back(completion),
                Err(loan) => {
                    self.loans.insert(token, (tag, loan));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CRUN-5. Deliver a message to the real subscription port without
    /// changing the computer's clock. Both waits must renew the subscription.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "manual macOS kqueue check"]
    fn calendar_messages_wake_socket_and_timer_only_waits() {
        use crate::{Io, Sockets};
        fn backend(sockets: &Sockets<Ready>, limit: usize) -> &Ready {
            if limit == 0 {
                sockets.timer_only.as_deref().unwrap()
            } else {
                &sockets.backend
            }
        }
        let mut sockets = Sockets::new(Ready::new().unwrap(), None);
        let mut batch = Vec::new();
        // Initialize the separate timer-only wait with a past deadline.
        sockets.wait(Deadline::At(1), 0, &mut batch).unwrap();
        let future = hgl_engine::HostClock::utc(&hgl_engine::ComputerClock::new()) + 3_600_000_000;
        for limit in [1, 0] {
            let mut previous = None;
            for _ in 0..2 {
                let port = backend(&sockets, limit).timer.signal_calendar().unwrap();
                assert_ne!(previous.replace(port), Some(port));
                sockets
                    .wait(Deadline::At(future), limit, &mut batch)
                    .unwrap();
                let events = &backend(&sockets, limit).events;
                assert!(events.iter().any(|event| event.token() == CALENDAR));
                assert!(batch.is_empty());
            }
        }
    }

    #[test]
    fn wrap_skips_timer_and_outstanding_zero() {
        let mut next = usize::MAX - 2;
        let loans = HashMap::from([(Token(0), "outstanding")]);
        assert_eq!(free_token(&mut next, &loans), Token(usize::MAX - 2));
        assert_eq!(free_token(&mut next, &loans), Token(1));
    }

    #[test]
    fn spurious_connect_edges_then_success() {
        assert!(connected(Err(io::ErrorKind::NotConnected.into())).is_none());
        #[cfg(unix)]
        assert!(connected(Err(io::Error::from_raw_os_error(libc::EINPROGRESS))).is_none());
        assert!(
            connected(Ok("127.0.0.1:1".parse().unwrap()))
                .unwrap()
                .is_ok()
        );
        assert!(
            connected(Err(io::ErrorKind::ConnectionRefused.into()))
                .unwrap()
                .is_err()
        );
    }

    #[test]
    fn a_registry_error_does_not_replace_the_result() {
        let completion = finish(3, Ok(17), Err(io::Error::other("deregister")), |transfer| {
            assert_eq!(transfer.unwrap(), 17);
            Done::Closed
        });
        assert_eq!(completion.cleanup_error.unwrap().to_string(), "deregister");
    }
}
