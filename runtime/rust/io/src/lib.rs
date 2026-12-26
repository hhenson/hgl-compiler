//! Real-time I/O beside the Rust engine (#3578, DESIGN §14). The dependency
//! points from here to the engine. A generated simulation needs only the latter.
//!
//! Wire a source with an [`Inbox`] in its constants, then give [`Loop`] the
//! source's node and a clone of that inbox. The caller lends whole sockets and
//! buffers until completion. For simultaneous reading and writing, use
//! [`TcpStream::try_clone`] once to give each direction its own handle.

use std::collections::VecDeque;
use std::io;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::ops::Range;
use std::time::Duration;

mod readiness;
#[cfg(target_os = "linux")]
#[allow(unsafe_code, reason = "kernel submission and accepted descriptors")]
mod ring;
mod turns;

pub use turns::{Inbox, Loop, Settings, Submit, Wake};

/// The implementation to try, or the one actually running ([`Loop::kind`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Linux submission and completion queues. Falls back to readiness when
    /// unavailable, including where the kernel refuses setup.
    Uring,
    /// Nonblocking sockets and one readiness wait (epoll or kqueue).
    Readiness,
}

/// One request. Submit at most one per direction of a stream at a time.
#[derive(Debug)]
pub enum Op {
    /// Take the next connection, returning the listener too.
    Accept(TcpListener),
    /// Start a TCP connection without a blocking name lookup.
    Connect(SocketAddr),
    /// Read into the initialized length of a nonempty buffer.
    Receive(TcpStream, Vec<u8>),
    /// Write this range. Resubmit the suffix on a short write.
    Send(TcpStream, Vec<u8>, Range<usize>),
    /// Release this handle. The last handle closes the connection.
    Close(TcpStream),
}

/// A completed request, including the original buffer on failure.
#[derive(Debug)]
pub enum Done {
    /// The listener and the new stream, if any.
    Accepted(TcpListener, io::Result<TcpStream>),
    /// The new stream, if any.
    Connected(io::Result<TcpStream>),
    /// The count is the received prefix. Zero ends only this direction.
    Received(TcpStream, Vec<u8>, io::Result<usize>),
    /// The number of bytes of the requested range sent.
    Sent(TcpStream, Vec<u8>, io::Result<usize>),
    /// The handle has been dropped.
    Closed,
}

/// The caller's tag and the result it identifies.
#[derive(Debug)]
pub struct Completion {
    /// Opaque to the loop. The kernel never sees it.
    pub tag: u64,
    /// What the socket did.
    pub done: Done,
}

/// A proactor on the graph thread. Tests supply a script instead of sockets.
pub trait Io {
    /// The selected implementation.
    fn kind(&self) -> Kind;
    /// Queue one request. Even immediate results come back through [`Self::wait`].
    fn submit(&mut self, tag: u64, op: Op);
    /// Wait once, at most `timeout` (no deadline if absent). Append at most
    /// `limit` completions. Zero room means wait only for the finite deadline
    /// of a batch already held for a future cycle.
    fn wait(
        &mut self,
        timeout: Option<Duration>,
        limit: usize,
        into: &mut Vec<Completion>,
    ) -> io::Result<()>;
}

/// Open the selected socket implementation. No background worker is started.
fn sockets(kind: Kind) -> io::Result<Box<dyn Io>> {
    #[cfg(target_os = "linux")]
    if kind == Kind::Uring
        && let Ok(ring) = ring::Ring::new()
    {
        return Ok(Box::new(Sockets::new(ring)));
    }
    let _ = kind;
    Ok(Box::new(Sockets::new(readiness::Ready::new()?)))
}

/// Immediate results and results of the wait share one FIFO. Even with a
/// backlog of closes we still visit the kernel once a turn for the readers.
trait Backend {
    const KIND: Kind;
    fn start(&mut self, tag: u64, op: Op) -> Option<Done>;
    fn poll(
        &mut self,
        timeout: Option<Duration>,
        limit: usize,
        ready: &mut VecDeque<Completion>,
    ) -> io::Result<()>;
}

struct Sockets<B> {
    backend: B,
    ready: VecDeque<Completion>,
}

impl<B> Sockets<B> {
    fn new(backend: B) -> Self {
        Self {
            backend,
            ready: VecDeque::new(),
        }
    }
}

impl<B: Backend> Io for Sockets<B> {
    fn kind(&self) -> Kind {
        B::KIND
    }

    fn submit(&mut self, tag: u64, op: Op) {
        let invalid = io::ErrorKind::InvalidInput;
        let done = match op {
            Op::Close(s) => {
                drop(s);
                Some(Done::Closed)
            }
            Op::Receive(s, buf) if buf.is_empty() => {
                Some(Done::Received(s, buf, Err(invalid.into())))
            }
            Op::Send(s, buf, range) if buf.get(range.clone()).is_none() => {
                Some(Done::Sent(s, buf, Err(invalid.into())))
            }
            Op::Send(s, buf, range) if range.is_empty() => Some(Done::Sent(s, buf, Ok(0))),
            op => self.backend.start(tag, op),
        };
        if let Some(done) = done {
            self.ready.push_back(Completion { tag, done });
        }
    }

    fn wait(
        &mut self,
        timeout: Option<Duration>,
        limit: usize,
        into: &mut Vec<Completion>,
    ) -> io::Result<()> {
        // A full batch before start (or before last + 1 us) leaves no
        // room. Waiting on more readable sockets then would spin.
        if limit == 0 {
            if let Some(delay) = timeout
                && !delay.is_zero()
            {
                std::thread::sleep(delay);
            }
            return Ok(());
        }
        let wait = if self.ready.is_empty() {
            timeout
        } else {
            Some(Duration::ZERO)
        };
        match self.backend.poll(wait, limit, &mut self.ready) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => (),
            Err(e) => return Err(e),
        }
        into.extend(self.ready.drain(..limit.min(self.ready.len())));
        Ok(())
    }
}
