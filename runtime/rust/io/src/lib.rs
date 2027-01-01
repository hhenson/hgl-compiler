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

use hgl_engine::Time;
use socket2::SockRef;

mod admitted;
#[cfg(any(target_os = "linux", test))]
mod drain;
#[allow(
    unsafe_code,
    reason = "kernel timers, submissions and accepted descriptors"
)]
mod kernel;
mod readiness;
mod turns;

pub use admitted::Admitted;
pub use turns::{Inbox, Loop, Report, Settings, Submit, Wake};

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

/// Rejected before admission. The caller retains the socket and any buffer.
pub struct Refused {
    /// Why the socket could not be made safe to close on the graph thread.
    pub error: io::Error,
    /// The original operation, still owned by the caller.
    pub op: Op,
}

// A failed request can contain the entire application buffer.
impl std::fmt::Debug for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Refused")
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.error.fmt(f)
    }
}

impl std::error::Error for Refused {}

impl Op {
    // Do this before *any* path can drop a handle, including invalid
    // ranges, cancellation and listener options inherited by an accept.
    fn admit(self) -> Result<Self, Refused> {
        let socket = match &self {
            Self::Accept(s) => SockRef::from(s),
            Self::Send(s, ..) | Self::Receive(s, _) | Self::Close(s) => SockRef::from(s),
            Self::Connect(_) => return Ok(self),
        };
        // macOS refuses setsockopt after a disconnect even when linger
        // is already off. In that case the handle is safe as it stands.
        let result = socket.linger().and_then(|linger| match linger {
            Some(_) => socket.set_linger(None),
            None => Ok(()),
        });
        match result {
            Ok(()) => Ok(self),
            Err(error) => Err(Refused { error, op: self }),
        }
    }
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
    /// A registry error after the transfer. Never resend a successful
    /// prefix because of this error. Retire the affected handle.
    pub cleanup_error: Option<io::Error>,
}

/// When the wait must return (CRUN-5). UTC can jump while asleep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deadline {
    /// Collect only what is already ready.
    Now,
    /// Absolute microseconds since the Unix epoch.
    At(Time),
    /// Nothing scheduled.
    Never,
}

/// A proactor on the graph thread. Tests supply a script instead of sockets.
pub trait Io {
    /// The selected implementation.
    fn kind(&self) -> Kind;
    /// Queue one request. Even immediate results come back through [`Self::wait`].
    fn submit(&mut self, tag: u64, op: Op);
    /// Why a preferred backend was unavailable, if known.
    fn fallback(&self) -> Option<&io::Error> {
        None
    }
    /// Wait once, until the wall deadline or a completion. Append at most
    /// `limit` completions. Zero room means wait only for the finite deadline
    /// of a batch already held for a future cycle.
    fn wait(
        &mut self,
        deadline: Deadline,
        limit: usize,
        into: &mut Vec<Completion>,
    ) -> io::Result<()>;
}

/// Open the selected socket implementation. No background worker is started.
fn sockets(kind: Kind) -> io::Result<Box<dyn Io>> {
    select::<Box<dyn Io>>(
        kind,
        || {
            #[cfg(target_os = "linux")]
            {
                Ok(Box::new(Sockets::new(kernel::Ring::new()?, None)))
            }
            #[cfg(not(target_os = "linux"))]
            Err(io::ErrorKind::Unsupported.into())
        },
        |fallback| Ok(Box::new(Sockets::new(readiness::Ready::new()?, fallback))),
    )
}

fn select<T>(
    kind: Kind,
    ring: impl FnOnce() -> io::Result<T>,
    readiness: impl FnOnce(Option<io::Error>) -> io::Result<T>,
) -> io::Result<T> {
    if kind == Kind::Readiness {
        return readiness(None);
    }
    match ring() {
        Ok(io) => Ok(io),
        Err(error) => readiness(Some(error)),
    }
}

#[test]
fn refused_ordinary_enter_after_timed_success_selects_readiness() {
    use kernel::Enter::{Submit, Timed, Wait};
    for denied in [Submit, Wait] {
        let mut calls = Vec::new();
        let selected = select(
            Kind::Uring,
            || {
                kernel::probe(|form| {
                    calls.push(form);
                    if form == denied {
                        return Err(io::ErrorKind::PermissionDenied.into());
                    }
                    Ok(())
                })?;
                Ok(Kind::Uring)
            },
            |reason| {
                assert_eq!(reason.unwrap().kind(), io::ErrorKind::PermissionDenied);
                Ok(Kind::Readiness)
            },
        )
        .unwrap();
        assert_eq!(selected, Kind::Readiness);
        assert_eq!(calls, [Timed, Submit, Wait][..calls.len()]);
        assert_eq!(calls.last(), Some(&denied));
    }
}

/// The one file that writes unsafe code stays small enough to be read as a
/// whole (hgl-compiler#5621).
#[test]
fn the_kernel_boundary_is_at_most_650_lines() {
    let lines = include_str!("kernel.rs").lines().count();
    assert!(lines <= 650, "{lines} lines");
}

/// Audit source as well as the crate lint, which a local attribute can
/// override. The engine's `unsafe_stays_in_memory_and_stored` does the same.
#[test]
fn unsafe_stays_in_kernel() {
    use std::path::Path;

    // Miri's isolation does not allow this source audit to read the filesystem.
    if cfg!(miri) {
        return;
    }

    // Joined here because this file is itself audited.
    let keyword = concat!("un", "safe");
    // Cargo and the packed runner both start in the crate directory.
    assert!(Path::new("src/kernel.rs").is_file(), "missing I/O sources");
    let mut directories = vec![Path::new("src").to_path_buf()];
    while let Some(directory) = directories.pop() {
        for entry in directory.read_dir().unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if path == Path::new("src/kernel.rs") {
                continue;
            }
            if entry.file_type().unwrap().is_dir() {
                directories.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let source = std::fs::read_to_string(&path).unwrap();
                for (line, text) in source.lines().enumerate() {
                    if text.trim_start().starts_with("//") {
                        continue;
                    }
                    let mut words = text.split(|c: char| !c.is_alphanumeric() && c != '_');
                    assert!(
                        !words.any(|word| word == keyword),
                        "{}:{} writes {keyword}",
                        path.display(),
                        line + 1
                    );
                }
            }
        }
    }
}

/// Immediate results and results of the wait share one FIFO. Even with a
/// backlog of closes we still visit the kernel once a turn for the readers.
trait Backend {
    const KIND: Kind;
    fn start(&mut self, tag: u64, op: Op) -> Option<Done>;
    fn poll(
        &mut self,
        deadline: Deadline,
        limit: usize,
        ready: &mut VecDeque<Completion>,
    ) -> io::Result<()>;
}

struct Sockets<B> {
    backend: B,
    timer_only: Option<Box<readiness::Ready>>,
    fallback: Option<io::Error>,
    ready: VecDeque<Completion>,
}

impl<B> Sockets<B> {
    fn new(backend: B, fallback: Option<io::Error>) -> Self {
        Self {
            backend,
            timer_only: None,
            fallback,
            ready: VecDeque::new(),
        }
    }
}

impl<B: Backend> Io for Sockets<B> {
    fn kind(&self) -> Kind {
        B::KIND
    }

    fn fallback(&self) -> Option<&io::Error> {
        self.fallback.as_ref()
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
            self.ready.push_back(Completion {
                tag,
                done,
                cleanup_error: None,
            });
        }
    }

    fn wait(
        &mut self,
        deadline: Deadline,
        limit: usize,
        into: &mut Vec<Completion>,
    ) -> io::Result<()> {
        // A full batch before start (or before last + 1 us) leaves no
        // room. Waiting on more readable sockets then would spin.
        let result = if limit == 0 {
            if !matches!(deadline, Deadline::At(_)) {
                return Ok(());
            }
            // Same timer and calendar-change path as the socket wait,
            // with no registrations for sockets that are already readable.
            if self.timer_only.is_none() {
                self.timer_only = Some(Box::new(readiness::Ready::new()?));
            }
            self.timer_only
                .as_mut()
                .unwrap()
                .poll(deadline, 1, &mut self.ready)
        } else {
            let wait = if self.ready.is_empty() {
                deadline
            } else {
                Deadline::Now
            };
            self.backend.poll(wait, limit, &mut self.ready)
        };
        match result {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => (),
            Err(e) => return Err(e),
        }
        into.extend(self.ready.drain(..limit.min(self.ready.len())));
        Ok(())
    }
}
