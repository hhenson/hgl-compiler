//! The portable proactor. Each loan has its own registration until the
//! first completed operation. No operation waits inside an event handler.

use std::collections::{HashMap, VecDeque};
use std::io::{self, Read, Write};
use std::ops::Range;
use std::time::Duration;

use mio::event::Source;
use mio::net::{TcpListener, TcpStream};
use mio::{Events, Interest, Poll, Token};

use crate::{Backend, Completion, Done, Kind, Op};

pub(super) struct Ready {
    poll: Poll,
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
    fn attempt(mut self, poll: &Poll) -> Result<Done, Self> {
        let mut accepted = None;
        let result = match &mut self {
            Self::Accept(s) => s.accept().map(|(stream, _)| {
                accepted = Some(stream.into());
                0
            }),
            Self::Connect(s) => match s.take_error() {
                Ok(Some(e)) | Err(e) => Err(e),
                Ok(None) => match s.peer_addr() {
                    Err(e) if e.kind() == io::ErrorKind::NotConnected => return Err(self),
                    result => result.map(|_| 0),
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
        if let Err(e) = poll.registry().deregister(self.source().0) {
            return Ok(self.failed(e));
        }
        Ok(match self {
            Self::Accept(s) => Done::Accepted(s.into(), result.map(|_| accepted.unwrap())),
            Self::Connect(s) => Done::Connected(result.map(|_| s.into())),
            Self::Receive(s, buf) => Done::Received(s.into(), buf, result),
            Self::Send(s, buf, _) => Done::Sent(s.into(), buf, result),
        })
    }
}

impl Ready {
    pub(super) fn new() -> io::Result<Self> {
        Ok(Self {
            poll: Poll::new()?,
            events: Events::with_capacity(1),
            next: 0,
            loans: HashMap::new(),
        })
    }

    fn register(&mut self, tag: u64, mut loan: Loan) -> Option<Done> {
        let token = Token(self.next);
        self.next = self.next.wrapping_add(1);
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
        timeout: Option<Duration>,
        limit: usize,
        ready: &mut VecDeque<Completion>,
    ) -> io::Result<()> {
        if self.events.capacity() != limit {
            self.events = Events::with_capacity(limit);
        }
        self.poll.poll(&mut self.events, timeout)?;
        for event in &self.events {
            let token = event.token();
            let Some((tag, loan)) = self.loans.remove(&token) else {
                continue;
            };
            match loan.attempt(&self.poll) {
                Ok(done) => ready.push_back(Completion { tag, done }),
                Err(loan) => {
                    self.loans.insert(token, (tag, loan));
                }
            }
        }
        Ok(())
    }
}
