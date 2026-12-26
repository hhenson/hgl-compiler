//! Nonblocking TCP for a single engine loop (#3547). The owner polls for
//! readiness between graph cycles and supplies bytes only on a writer turn.
//! This crate has no knowledge of the format of those bytes.
#![cfg(unix)]

use rustix::event::{PollFd, PollFlags, poll};
use rustix::net::{self, AddressFamily, SocketType, sockopt};
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::fd::AsFd;
use std::time::{Duration, Instant};

/// Start a nonblocking connection. Wait for writability and check
/// `take_error` before passing the stream to [Driver::new].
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

/// Collect readiness, optionally sleeping until the next timer when idle.
/// Errors and hangups wake the owner to collect the socket result.
pub fn ready(fd: &impl AsFd, writing: bool, wait: Duration) -> io::Result<bool> {
    let mut flags = PollFlags::IN;
    if writing {
        flags |= PollFlags::OUT;
    }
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
pub struct Driver {
    stream: TcpStream,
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

impl Driver {
    /// Take a connected socket. Linux doubles SO_SNDBUF, so read it back.
    pub fn new(stream: TcpStream) -> io::Result<Self> {
        stream.set_nonblocking(true)?;
        stream.set_nodelay(true)?;
        sockopt::set_socket_send_buffer_size(&stream, 2 * BLOCK)?;
        if sockopt::socket_send_buffer_size(&stream)? > QUEUE - BLOCK {
            return Err(io::Error::other("send buffer exceeds writer budget"));
        }
        Ok(Self {
            stream,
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
    pub fn into_stream(self) -> io::Result<TcpStream> {
        if self.pending() {
            return Err(io::Error::other("unfinished TCP write"));
        }
        Ok(self.stream)
    }

    /// Whether any produced bytes still await a socket write.
    pub fn pending(&self) -> bool {
        self.start != self.end
    }

    /// Wait for input or a stalled write. Use zero when other work is due.
    pub fn wait(&self, timeout: Duration) -> io::Result<bool> {
        ready(&self.stream, self.pending(), timeout)
    }

    /// Service both directions without waiting. Stop after four blocks each
    /// or the loop's shared deadline. Return true if another turn is due now.
    pub fn turn(&mut self, endpoint: &mut impl Endpoint, until: Instant) -> io::Result<bool> {
        let mut read = true;
        let mut write = true;
        for _ in 0..4 {
            if endpoint.finished() && !self.pending() {
                break;
            }
            if read {
                if Instant::now() >= until {
                    return Ok(true);
                }
                match self.stream.read(&mut self.input) {
                    Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                    Ok(n) => {
                        self.received += n as u64;
                        endpoint.receive(&self.input[..n])?;
                        if endpoint.finished() {
                            break;
                        }
                        write = true;
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => read = false,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => return Ok(true),
                    Err(e) => return Err(e),
                }
            }
            if write {
                if Instant::now() >= until {
                    return Ok(true);
                }
                if self.start == self.end {
                    self.start = 0;
                    self.end = endpoint.produce(&mut self.output)?;
                    if self.end > BLOCK {
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    if self.end == 0 {
                        write = false;
                        continue;
                    }
                }
                if Instant::now() >= until {
                    return Ok(true);
                }
                match self.stream.write(&self.output[self.start..self.end]) {
                    Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                    Ok(n) => {
                        self.sent += n as u64;
                        self.start += n;
                        endpoint.sent(n)?;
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
        Ok(read || write)
    }
}
