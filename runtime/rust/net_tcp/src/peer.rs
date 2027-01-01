//! One trusted process pair on the engine's graph thread (#3859).
//!
//! Use a dedicated listener on a trusted network. The owner supplies the
//! known starts and address. The dial prefix checks routing, it does not
//! authenticate an untrusted network. Give this pair its own completion
//! stream (tag zero is the listener). Call [Peer::advance] before the first
//! wait and after every turn with the graph's admitted batch. Limit
//! [Loop::turn_for] to [Peer::deadline] minus the current monotonic time.
//! Drop the loop and pair together at shutdown.
//!
//! [Channels] owns service data. The driver neither interprets payloads
//! nor returns credit before the owner consumes them.

use super::{BLOCK, Driver};
use hgl_io::{Completion, Done, Loop, Op};
use hgl_net::session::{Event, Session, Settings};
use hgl_net::{ChannelId, Error, ProcessId, Time, mux};
use std::collections::BTreeMap;
use std::io;
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};

mod state;
use state::{Report, Request, State};

/// Channel owner on the same thread. Errors stop the run.
pub trait Channels {
    /// Observe all session events in order, including channel teardown.
    fn event(&mut self, now: Time, event: Event) -> Result<(), Error>;
    /// Consume or copy the borrowed payload before returning.
    fn receive(&mut self, now: Time, event: mux::Event<'_>) -> Result<(), Error>;
    /// While live, apply pending channel operations, including taken and
    /// release. Called after each record and before offering writer space.
    /// Leave link events and the session's carrier methods to the driver.
    fn drive(&mut self, now: Time, session: &mut Session) -> Result<(), Error>;
    /// Supply the next credited block for the selected channel.
    fn fill(&mut self, now: Time, channel: ChannelId, out: &mut [u8]) -> mux::Fill;
}

/// Socket ownership for one pair. Keep a handle to interrupt both loans
/// when the session closes a losing or expired connection.
pub struct Peer {
    state: State,
    listener: Option<TcpListener>,
    address: SocketAddr,
    sockets: BTreeMap<u64, TcpStream>,
    connecting: usize,
    limit: usize,
}

// #4135: accept can deliver the pending error of an individual
// connection. Descriptor, resource and listener errors still stop the run.
fn connection_failure(error: &io::Error) -> bool {
    use io::ErrorKind;
    matches!(
        error.kind(),
        ErrorKind::ConnectionAborted
            | ErrorKind::ConnectionReset
            | ErrorKind::ConnectionRefused
            | ErrorKind::NotConnected
            | ErrorKind::BrokenPipe
            | ErrorKind::TimedOut
            | ErrorKind::HostUnreachable
            | ErrorKind::NetworkUnreachable
            | ErrorKind::NetworkDown
    ) || error.raw_os_error() == Some(rustix::io::Errno::PROTO.raw_os_error())
}

// Linux accept(2) can also return these pending errors from the
// incoming connection. During socket configuration they are setup errors.
fn failed_arrival(error: &io::Error) -> bool {
    #[cfg(target_os = "linux")]
    {
        use rustix::io::Errno;
        if [
            Errno::NOPROTOOPT,
            Errno::HOSTDOWN,
            Errno::NONET,
            Errno::OPNOTSUPP,
        ]
        .iter()
        .any(|code| error.raw_os_error() == Some(code.raw_os_error()))
        {
            return true;
        }
    }
    connection_failure(error)
}

// #4135: on a stream that just completed its handshake, setting
// TCP_NODELAY can also return EINVAL after a reset. Keep setup errors
// such as exceeding the writer budget fatal.
fn configured(
    stream: &TcpStream,
    configure: impl FnOnce(&TcpStream) -> io::Result<usize>,
) -> io::Result<bool> {
    match configure(stream) {
        Ok(_) => Ok(true),
        Err(e) if connection_failure(&e) || e.kind() == io::ErrorKind::InvalidInput => Ok(false),
        Err(e) => Err(e),
    }
}

impl Peer {
    /// Start with a bound listener, before either side has dialled.
    pub fn new(
        local: ProcessId,
        remote: ProcessId,
        settings: Settings,
        listener: TcpListener,
        address: SocketAddr,
    ) -> Result<Self, Error> {
        Ok(Self {
            state: State::new(local, remote, settings)?,
            listener: Some(listener),
            address,
            sockets: BTreeMap::new(),
            connecting: 0,
            limit: settings.link.max_connections,
        })
    }

    /// Next required turn even without socket completions.
    pub fn deadline(&self) -> Option<Time> {
        self.state.deadline()
    }

    /// Process one bounded engine batch and submit work for later turns.
    /// Supply a fresh uniform sample for link retry jitter. A socket failure
    /// goes to its own session. A local setup or submission error ends the run.
    pub fn advance(
        &mut self,
        turns: &mut Loop<'_>,
        now: Time,
        sample: u32,
        batch: Vec<Completion>,
        app: &mut impl Channels,
    ) -> io::Result<()> {
        self.state
            .begin(now, sample, app)
            .map_err(io::Error::other)?;
        for c in batch {
            self.complete(now, c, Driver::configure)?;
        }
        let requests = self
            .state
            .finish(now, sample, app)
            .map_err(io::Error::other)?;
        self.sockets.retain(|tag, socket| {
            if self.state.active(*tag) {
                return true;
            }
            let _ = socket.shutdown(Shutdown::Both);
            false
        });
        if let Some(listener) = self.listener.take() {
            turns.submit(0, Op::Accept(listener)).map_err(|e| e.error)?;
        }
        for request in requests {
            let (tag, op) = match request {
                Request::Dial(tag) => {
                    // An expired kernel connect can still be outstanding.
                    // Its eventual completion cannot acquire another tag.
                    if self.connecting >= self.limit {
                        self.state.broken(now, tag, app).map_err(io::Error::other)?;
                        continue;
                    }
                    self.connecting += 1;
                    (tag, Op::Connect(self.address))
                }
                Request::Read(tag, buf) => (tag, Op::Receive(self.sockets[&tag].try_clone()?, buf)),
                Request::Write(tag, buf, range) => {
                    (tag, Op::Send(self.sockets[&tag].try_clone()?, buf, range))
                }
            };
            turns.submit(tag, op).map_err(|e| e.error)?;
        }
        Ok(())
    }

    fn complete(
        &mut self,
        now: Time,
        c: Completion,
        configure: impl FnOnce(&TcpStream) -> io::Result<usize>,
    ) -> io::Result<()> {
        let tag = c.tag;
        match c.done {
            Done::Accepted(listener, result) => {
                self.listener = Some(listener);
                if let Some(error) = c.cleanup_error {
                    return Err(error);
                }
                let stream = match result {
                    Err(e) if failed_arrival(&e) => return Ok(()),
                    other => other?,
                };
                if configured(&stream, configure)?
                    && let Some(tag) = self.state.accepted(now).map_err(io::Error::other)?
                {
                    self.sockets.insert(tag, stream);
                }
                return Ok(());
            }
            Done::Connected(result) => {
                self.connecting -= 1;
                if !self.state.active(tag) {
                    return Ok(());
                }
                let Ok(stream) = result else {
                    self.state.queue(Report::Lost(tag));
                    return Ok(());
                };
                match configured(&stream, configure) {
                    Ok(true) => {
                        self.sockets.insert(tag, stream);
                        self.state.connected(tag);
                    }
                    outcome => {
                        self.state.queue(Report::Lost(tag));
                        return outcome.map(|_| ());
                    }
                }
            }
            Done::Received(_, buf, Ok(n)) => self.state.queue(Report::Read(tag, buf, n)),
            Done::Sent(_, buf, Ok(n)) => self.state.queue(Report::Written(tag, buf, n)),
            Done::Received(..) | Done::Sent(..) => self.state.queue(Report::Lost(tag)),
            Done::Closed => return Err(io::Error::other("unexpected close completion")),
        };
        // A failed deregistration cannot undo a successful prefix.
        if c.cleanup_error.is_some() {
            self.state.queue(Report::Lost(tag));
        }
        Ok(())
    }
}
