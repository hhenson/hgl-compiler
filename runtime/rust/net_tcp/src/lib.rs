//! Nonblocking TCP for a single engine loop (#3547). The owner polls for
//! readiness between graph cycles and supplies bytes only on a writer turn.
//! [peer] joins this carrier to the service protocol and the engine wait.
#![cfg(unix)]

pub mod peer;

use rustix::event::{PollFd, PollFlags, poll};
use rustix::net::{self, AddressFamily, SocketType, sockopt};
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::fd::AsFd;
use std::time::{Duration, Instant};

/// Start a nonblocking connection. Wait for writability and check
/// `take_error`, then verify `peer_addr` before passing it to [Driver::new].
/// Wait again on NotConnected or EINPROGRESS, within the original timeout.
pub fn dial(addr: SocketAddr) -> io::Result<TcpStream> {
    let family = if addr.is_ipv4() {
        AddressFamily::INET
    } else {
        AddressFamily::INET6
    };
    let fd = net::socket(family, SocketType::STREAM, None)?;
    rustix::io::fcntl_setfd(&fd, rustix::io::FdFlags::CLOEXEC)?;
    let stream = TcpStream::from(fd);
    stream.set_nonblocking(true)?;
    match net::connect(&stream, &addr) {
        Ok(()) | Err(rustix::io::Errno::INPROGRESS) => Ok(stream),
        Err(e) => Err(e.into()),
    }
}

/// Accept only after read readiness. A stale readiness can yield WouldBlock.
pub fn listen(addr: SocketAddr) -> io::Result<TcpListener> {
    let listener = TcpListener::bind(addr)?;
    listener.set_nonblocking(true)?;
    Ok(listener)
}

/// Wait for just the selected operation (write when true, read otherwise).
/// Errors and hangups wake the owner to collect the socket result.
pub fn ready(fd: &impl AsFd, writing: bool, wait: Duration) -> io::Result<bool> {
    wait_for(fd, operation(writing), wait)
}

fn operation(writing: bool) -> PollFlags {
    if writing {
        PollFlags::OUT
    } else {
        PollFlags::IN
    }
}

fn wait_for(fd: &impl AsFd, flags: PollFlags, wait: Duration) -> io::Result<bool> {
    let mut fds = [PollFd::new(fd, flags)];
    let timeout = wait.try_into().map_err(|_| io::ErrorKind::InvalidInput)?;
    match poll(&mut fds, Some(&timeout)) {
        Ok(n) => Ok(n != 0),
        Err(rustix::io::Errno::INTR) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// A protocol endpoint on the caller's thread. Errors terminate the connection.
pub trait Endpoint {
    /// End the exchange once the final outgoing block has drained.
    fn finished(&self) -> bool {
        false
    }
    /// Consume this chunk, saving partial records across calls.
    fn receive(&mut self, bytes: &[u8]) -> io::Result<()>;
    /// Fill the next block. Zero means there is no work until the next event.
    fn produce(&mut self, block: &mut [u8]) -> io::Result<usize>;
    /// The kernel accepted this many bytes of the ordered prefix.
    fn sent(&mut self, bytes: usize) -> io::Result<()>;
}

/// One socket with a single pending write. The kernel send buffer is bounded
/// separately because a successful write need not have reached the peer.
pub struct Driver<S = TcpStream> {
    stream: S,
    finishing: bool,
    input: Box<[u8]>,
    output: Box<[u8]>,
    sent: u64,
    received: u64,
    start: usize,
    end: usize,
}

/// Maximum bytes per operation, including carrier headers.
pub const BLOCK: usize = 16 * 1024;

/// Per-direction budget including the kernel send buffer.
pub const QUEUE: usize = 84 * 1024;

/// hgl_std#134 §4. Reserve a staged block, intervening controls and an
/// urgent block outside the socket, even after local write completion.
pub const CONTROL: usize = 4096;
/// Largest reported socket buffer compatible with those reservations.
pub const SOCKET_LIMIT: usize = QUEUE - 2 * BLOCK - CONTROL;

fn check_capacity(capacity: usize) -> io::Result<()> {
    if capacity > SOCKET_LIMIT {
        return Err(io::Error::other("send buffer exceeds writer budget"));
    }
    Ok(())
}

impl Driver {
    /// Take a connected socket. Linux doubles SO_SNDBUF, so read it back.
    pub fn new(stream: TcpStream) -> io::Result<Self> {
        stream.set_nonblocking(true)?;
        let capacity = Self::configure(&stream)?;
        Self::with_buffer(stream, capacity)
    }

    // The engine lends buffers to its proactor instead of polling here.
    fn configure(stream: &TcpStream) -> io::Result<usize> {
        stream.set_nodelay(true)?;
        let request = if cfg!(target_os = "linux") {
            SOCKET_LIMIT / 2
        } else {
            2 * BLOCK
        };
        sockopt::set_socket_send_buffer_size(stream, request)?;
        let capacity = sockopt::socket_send_buffer_size(stream)?;
        check_capacity(capacity)?;
        Ok(capacity)
    }

    /// Wait for input or a stalled write. After the final read only
    /// writable space can make progress, even if EOF is readable.
    pub fn wait(&self, timeout: Duration) -> io::Result<bool> {
        wait_for(&self.stream, self.interest(), timeout)
    }
}

// The same cursor and turn limits drive scripted streams in unit tests.
impl<S: Read + Write> Driver<S> {
    fn with_buffer(stream: S, capacity: usize) -> io::Result<Self> {
        check_capacity(capacity)?;
        Ok(Self {
            stream,
            finishing: false,
            input: vec![0; BLOCK].into_boxed_slice(),
            output: vec![0; BLOCK].into_boxed_slice(),
            sent: 0,
            received: 0,
            start: 0,
            end: 0,
        })
    }

    /// Bytes written and read since setup, including all protocol headers.
    pub fn byte_counts(&self) -> (u64, u64) {
        (self.sent, self.received)
    }

    /// Return the nonblocking socket once the endpoint has finished.
    /// Fail if an unsent prefix would be lost.
    pub fn into_stream(self) -> io::Result<S> {
        if self.pending() {
            return Err(io::Error::other("unfinished TCP write"));
        }
        Ok(self.stream)
    }

    /// Whether any produced bytes still await a socket write.
    pub fn pending(&self) -> bool {
        self.start != self.end
    }

    fn interest(&self) -> PollFlags {
        if self.finishing {
            PollFlags::OUT
        } else if self.pending() {
            PollFlags::IN | PollFlags::OUT
        } else {
            PollFlags::IN
        }
    }

    /// Service both directions without waiting. Stop after four blocks each
    /// or the loop's shared deadline. Return true if another turn is due now.
    pub fn turn(&mut self, endpoint: &mut impl Endpoint, until: Instant) -> io::Result<bool> {
        self.turn_at(endpoint, until, Instant::now)
    }

    fn turn_at(
        &mut self,
        endpoint: &mut impl Endpoint,
        until: Instant,
        now: impl Fn() -> Instant,
    ) -> io::Result<bool> {
        self.finishing = endpoint.finished();
        let mut read = !self.finishing;
        let mut write = true;
        for _ in 0..4 {
            if self.finishing && !self.pending() {
                return Ok(false);
            }
            if read {
                if now() >= until {
                    return Ok(true);
                }
                match self.stream.read(&mut self.input) {
                    Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                    Ok(n) => {
                        self.received += n as u64;
                        endpoint.receive(&self.input[..n])?;
                        self.finishing = endpoint.finished();
                        read = !self.finishing;
                        if self.finishing && !self.pending() {
                            return Ok(false);
                        }
                        write = true;
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => read = false,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => return Ok(true),
                    Err(e) => return Err(e),
                }
            }
            if write {
                if now() >= until {
                    return Ok(true);
                }
                if self.start == self.end {
                    self.start = 0;
                    self.end = endpoint.produce(&mut self.output)?;
                    self.finishing = endpoint.finished();
                    read &= !self.finishing;
                    if self.end > BLOCK {
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    if self.end == 0 {
                        write = false;
                        continue;
                    }
                }
                if now() >= until {
                    return Ok(true);
                }
                match self.stream.write(&self.output[self.start..self.end]) {
                    Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                    Ok(n) => {
                        self.sent += n as u64;
                        self.start += n;
                        endpoint.sent(n)?;
                        self.finishing = endpoint.finished();
                        read &= !self.finishing;
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => write = false,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => return Ok(true),
                    Err(e) => return Err(e),
                }
            }
            if !read && !write {
                break;
            }
        }
        Ok((read || write) && (!self.finishing || self.pending()))
    }
}

#[cfg(test)]
mod tests;
