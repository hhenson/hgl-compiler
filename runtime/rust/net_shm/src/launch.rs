//! Prototype rendezvous for a trusted launcher and a direct child.
//! Inheritance binds the two capabilities to an exact local launch,
//! without an address, pid lookup or externally accessible file name.
//! Setup may block, so do it before starting the graph.
use super::{Endpoint, Mapping, VERSION, invalid};
use nix::fcntl::{FcntlArg, FdFlag, fcntl};
use std::fs::File;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, ExitStatus};
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::{Relaxed, Release};
use std::time::Duration;

/// The selected transport before link admission.
pub enum Carrier<'a> {
    /// A child checked and acknowledged this generation.
    Shared(&'a mut Endpoint),
    /// The caller's ordinary TCP path, with the local failure for diagnosis.
    Tcp(TcpStream, io::Error),
}

/// One budget slot. Keep a fixed number in the engine, including
/// retired launches, and reuse each only after [Launch::reap].
#[derive(Default)]
pub struct Launch {
    active: Option<(Child, Endpoint)>,
}

impl Launch {
    /// Try a private mapping first. If either end refuses, dial TCP
    /// before handing the connection to link. Supply a fresh nonzero
    /// generation and a trusted child that calls [Endpoint::inherit].
    /// Use the same setup timeout as [Self::start].
    pub fn connect(
        &mut self,
        command: Command,
        generation: u64,
        timeout: impl Into<Option<Duration>>,
        tcp: impl FnOnce() -> io::Result<TcpStream>,
    ) -> io::Result<Carrier<'_>> {
        match self.start(command, generation, timeout) {
            Ok(endpoint) => Ok(Carrier::Shared(endpoint)),
            Err(reason) => Ok(Carrier::Tcp(tcp()?, reason)),
        }
    }

    /// Start only the shared path. A failed handshake still occupies
    /// this slot until the exact child has exited. A duration limits the
    /// handshake read. None waits for the answer or closure without a timer.
    pub fn start(
        &mut self,
        mut command: Command,
        generation: u64,
        timeout: impl Into<Option<Duration>>,
    ) -> io::Result<&mut Endpoint> {
        if self.active.is_some() {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let (map, file) = Mapping::create()?;
        map.layout().version.store(VERSION, Relaxed);
        map.layout().generation.store(generation, Release);
        let (signal, remote) = UnixStream::pair()?;
        signal.set_read_timeout(timeout.into())?;
        let endpoint = Endpoint::open(map, signal, generation, 0)?;
        endpoint.signal.set_nonblocking(false)?;
        let child = command.stdin(file).stdout(OwnedFd::from(remote)).spawn()?;
        let (_, endpoint) = self.active.insert((child, endpoint));
        drop(command);
        let mut answer = [0];
        let result = endpoint
            .signal
            .read_exact(&mut answer)
            .and_then(|_| endpoint.signal.set_nonblocking(true))
            .and_then(|_| endpoint.check());
        if result.is_err() || answer != [1] {
            endpoint.revoke();
            return Err(result.err().unwrap_or_else(invalid));
        }
        Ok(endpoint)
    }

    /// Borrow the same live endpoint again on a later event-loop turn.
    /// A revoked attempt stays inaccessible even if a peer restores the
    /// generation in shared memory.
    pub fn endpoint(&mut self) -> io::Result<&mut Endpoint> {
        let (_, endpoint) = self.active.as_mut().ok_or_else(invalid)?;
        endpoint.check()?;
        Ok(endpoint)
    }

    /// Stop using this attempt. The child's lifetime still counts.
    pub fn retire(&mut self) {
        if let Some((_, endpoint)) = &mut self.active {
            endpoint.revoke();
        }
    }

    /// Ask the OS to kill this child. This alone never releases the slot.
    pub fn kill(&mut self) -> io::Result<()> {
        self.active.as_mut().ok_or_else(invalid)?.0.kill()
    }

    /// Block until this child exits and release its slot. Use outside
    /// the graph loop, which calls [Self::reap] instead.
    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        let (child, _) = self.active.as_mut().ok_or_else(invalid)?;
        // Child caches the exit status. Let the graph's nonblocking
        // path collect it and release the slot in both cases.
        child.wait()?;
        self.reap()?.ok_or_else(invalid)
    }

    /// Check the actual child handle without waiting. An exit status
    /// proves death even if the pid has already been reused.
    pub fn reap(&mut self) -> io::Result<Option<ExitStatus>> {
        let Some((child, _)) = &mut self.active else {
            return Ok(None);
        };
        let status = child.try_wait()?;
        if status.is_some() {
            self.active = None;
        }
        Ok(status)
    }
}

impl Endpoint {
    /// Child startup only. Reserve stdin and stdout for the mapping and
    /// wake socket. Do not forward them or the mapping to descendants.
    /// The expected generation comes from the trusted launch request.
    /// The one call consumes the claim, including on failure or drop.
    pub fn inherit(generation: u64) -> io::Result<Self> {
        // #3548.1. Each launch execs one fresh child. A process-local
        // static survives endpoint drop and cannot be reset by the peer.
        // Only mutual exclusion is needed, so the atomic swap is relaxed.
        static CLAIMED: AtomicBool = AtomicBool::new(false);
        if CLAIMED.swap(true, Relaxed) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        Self::claim(generation).inspect_err(|_| {
            // Dropping a clone leaves stdout open. Shut down the inherited
            // socket itself so a live child can use TCP even if cloning
            // failed. A duplicate claim above must leave it alone.
            use nix::sys::socket::{Shutdown, shutdown};
            let _ = shutdown(io::stdout().as_raw_fd(), Shutdown::Both);
        })
    }

    fn claim(generation: u64) -> io::Result<Self> {
        // Do not leak these capabilities on a later exec. Direct children
        // must also agree not to fork with the mapping or pass it on.
        for fd in [io::stdin().as_fd(), io::stdout().as_fd()] {
            fcntl(fd, FcntlArg::F_SETFD(FdFlag::FD_CLOEXEC))?;
        }
        let file = File::from(io::stdin().as_fd().try_clone_to_owned()?);
        let signal = UnixStream::from(io::stdout().as_fd().try_clone_to_owned()?);
        let map = Mapping::open(&file)?;
        let mut endpoint = Self::open(map, signal, generation, 1)?;
        endpoint.signal.write_all(&[1])?;
        Ok(endpoint)
    }

    fn revoke(&mut self) {
        self.generation = 0;
        self.map.layout().generation.store(0, Release);
        let _ = self.signal.shutdown(Shutdown::Both);
    }
}
