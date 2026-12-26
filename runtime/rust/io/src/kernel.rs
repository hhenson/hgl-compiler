//! Kernel interfaces for the real-time loop. The clock is another source
//! of the socket wait (CRUN-5), including when UTC jumps while asleep.

use std::io;
use std::time::Duration;

use crate::Deadline;
use mio::{Poll, Token};

/// Reserved for the wall timer in a readiness wait.
pub(super) const TIMER: Token = Token(usize::MAX);

#[cfg(target_os = "linux")]
pub(super) use linux::{Ring, Timer};

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::{HashMap, VecDeque};
    use std::net::{TcpListener, TcpStream};
    use std::ops::Range;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
    use std::ptr;
    use std::sync::Arc;

    use io_uring::{IoUring, opcode, squeue, types};
    use socket2::{Domain, SockAddr, Socket, Type};

    use super::{Deadline, Duration, Poll, TIMER, io};
    use crate::drain::Drain;
    use crate::{Backend, Completion, Done, Kind, Op};

    /// One absolute CLOCK_REALTIME timer per backend. Setting it again also
    /// clears the previous expiration. The timer never publishes graph input.
    pub(crate) struct Timer(OwnedFd);

    impl Timer {
        fn new() -> io::Result<Self> {
            // SAFETY: these are valid timerfd flags. Only a successful call
            // hands us a new descriptor, which OwnedFd closes exactly once.
            let fd = unsafe {
                libc::timerfd_create(libc::CLOCK_REALTIME, libc::TFD_CLOEXEC | libc::TFD_NONBLOCK)
            };
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: the new descriptor has no other owner.
            Ok(Self(unsafe { OwnedFd::from_raw_fd(fd) }))
        }

        pub(crate) fn register(poll: &Poll) -> io::Result<Self> {
            let timer = Self::new()?;
            poll.registry().register(
                &mut mio::unix::SourceFd(&timer.0.as_raw_fd()),
                TIMER,
                mio::Interest::READABLE,
            )?;
            Ok(timer)
        }

        pub(crate) fn arm(&self, _: &Poll, deadline: Deadline) -> io::Result<Option<Duration>> {
            match deadline {
                Deadline::Now => return Ok(Some(Duration::ZERO)),
                Deadline::At(at) => self.set(at)?,
                Deadline::Never => (),
            }
            Ok(None)
        }

        #[allow(
            clippy::useless_conversion,
            reason = "time_t can be narrower on 32-bit targets"
        )]
        fn set(&self, at: i64) -> io::Result<()> {
            let spec = libc::itimerspec {
                it_interval: libc::timespec {
                    tv_sec: 0,
                    tv_nsec: 0,
                },
                it_value: libc::timespec {
                    tv_sec: (at / 1_000_000)
                        .try_into()
                        .map_err(|_| io::ErrorKind::InvalidInput)?,
                    tv_nsec: ((at % 1_000_000) * 1000) as _,
                },
            };
            // SAFETY: the fd is live, spec is initialized and borrowed only
            // for this call. The optional output pointer is null.
            if unsafe {
                libc::timerfd_settime(
                    self.0.as_raw_fd(),
                    libc::TFD_TIMER_ABSTIME,
                    &spec,
                    ptr::null_mut(),
                )
            } < 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }
    }

    /// Owns each loan until its single completion has been collected.
    pub(crate) struct Ring {
        queue: IoUring,
        timer: Timer,
        watching: bool,
        next: u64,
        waiting: VecDeque<(u64, Flight)>,
        active: HashMap<u64, (u64, Flight)>,
    }

    enum Flight {
        Clock(RawFd),
        Accept(TcpListener),
        Connect(Socket, Arc<SockAddr>),
        Receive(TcpStream, Vec<u8>),
        Send(TcpStream, Vec<u8>, Range<usize>),
    }

    impl Flight {
        fn entry(&mut self) -> squeue::Entry {
            // Like a short write, a transfer beyond the opcode's size is
            // continued by submitting the remaining suffix.
            let size = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
            match self {
                Self::Clock(fd) => {
                    opcode::PollAdd::new(types::Fd(*fd), libc::POLLIN as u32).build()
                }
                Self::Accept(s) => {
                    opcode::Accept::new(types::Fd(s.as_raw_fd()), ptr::null_mut(), ptr::null_mut())
                        .flags(libc::SOCK_CLOEXEC)
                        .build()
                }
                Self::Connect(s, addr) => {
                    opcode::Connect::new(types::Fd(s.as_raw_fd()), addr.as_ptr().cast(), addr.len())
                        .build()
                }
                Self::Receive(s, buf) => {
                    opcode::Recv::new(types::Fd(s.as_raw_fd()), buf.as_mut_ptr(), size(buf.len()))
                        .build()
                }
                Self::Send(s, buf, range) => opcode::Send::new(
                    types::Fd(s.as_raw_fd()),
                    buf[range.clone()].as_ptr(),
                    size(range.len()),
                )
                .flags(libc::MSG_NOSIGNAL)
                .build(),
            }
        }

        fn finish(self, res: i32) -> Done {
            let result = if res < 0 {
                Err(io::Error::from_raw_os_error(-res))
            } else {
                Ok(res as usize)
            };
            match self {
                Self::Clock(_) => unreachable!("timer handled by reap"),
                Self::Accept(s) => Done::Accepted(
                    s,
                    result.map(|fd| {
                        // SAFETY: a successful one-shot accept installs a fresh fd,
                        // handed to us exactly once by this entry's completion.
                        unsafe { TcpStream::from_raw_fd(fd as _) }
                    }),
                ),
                Self::Connect(s, _) => Done::Connected(result.map(|_| s.into())),
                Self::Receive(s, buf) => Done::Received(s, buf, result),
                Self::Send(s, buf, _) => Done::Sent(s, buf, result),
            }
        }
    }

    impl Ring {
        pub(crate) fn new() -> io::Result<Self> {
            let queue = IoUring::new(256)?;
            // Test timed enter, fast poll, lossless completions and
            // synchronous cancellation before accepting any loans.
            let params = queue.params();
            if !params.is_feature_ext_arg()
                || !params.is_feature_nodrop()
                || !params.is_feature_fast_poll()
            {
                return Err(io::ErrorKind::Unsupported.into());
            }
            cancel(&queue)?;
            // A policy can allow ordinary enter but refuse EXT_ARG. Probe
            // that exact form with no loans and a zero timeout.
            let zero = types::Timespec::from(Duration::ZERO);
            let args = types::SubmitArgs::new().timespec(&zero);
            if let Err(e) = queue.submitter().submit_with_args(1, &args)
                && e.raw_os_error() != Some(libc::ETIME)
            {
                return Err(e);
            }
            Ok(Self {
                queue,
                timer: Timer::new()?,
                watching: false,
                next: 0,
                waiting: VecDeque::new(),
                active: HashMap::new(),
            })
        }

        fn fill(&mut self) {
            let mut sq = self.queue.submission();
            while !sq.is_full() {
                let Some((tag, mut flight)) = self.waiting.pop_front() else {
                    break;
                };
                let id = self.next;
                self.next = self.next.checked_add(1).expect("exhausted I/O ids");
                let entry = flight.entry().user_data(id);
                self.active.insert(id, (tag, flight));
                // SAFETY: a fresh id keeps the socket and allocation in active.
                // Moving a Vec or Arc never moves its bytes. No one accesses
                // them until reap, even on interruption or drop. Sockets checked
                // the send range, and receive writes at most the buffer length.
                unsafe { sq.push(&entry) }.expect("room checked before push");
            }
        }

        fn reap(&mut self, limit: usize, mut give: impl FnMut(Completion)) -> io::Result<()> {
            for entry in self.queue.completion().take(limit) {
                let (tag, flight) = self
                    .active
                    .remove(&entry.user_data())
                    .expect("one result per flight");
                if matches!(flight, Flight::Clock(_)) {
                    self.watching = false;
                    if entry.result() < 0 {
                        return Err(io::Error::from_raw_os_error(-entry.result()));
                    }
                    continue;
                }
                give(Completion {
                    tag,
                    done: flight.finish(entry.result()),
                    cleanup_error: None,
                });
            }
            Ok(())
        }
    }

    impl Backend for Ring {
        const KIND: Kind = Kind::Uring;

        fn start(&mut self, tag: u64, op: Op) -> Option<Done> {
            let flight = match op {
                Op::Accept(s) => Flight::Accept(s),
                Op::Connect(addr) => {
                    match Socket::new(Domain::for_address(addr), Type::STREAM, None) {
                        Ok(s) => Flight::Connect(s, Arc::new(addr.into())),
                        Err(e) => return Some(Done::Connected(Err(e))),
                    }
                }
                Op::Receive(s, buf) => Flight::Receive(s, buf),
                Op::Send(s, buf, range) => Flight::Send(s, buf, range),
                Op::Close(_) => unreachable!("handled by Sockets"),
            };
            self.waiting.push_back((tag, flight));
            None
        }

        fn poll(
            &mut self,
            deadline: Deadline,
            limit: usize,
            ready: &mut VecDeque<Completion>,
        ) -> io::Result<()> {
            if let Deadline::At(at) = deadline {
                self.timer.set(at)?;
                if !self.watching {
                    self.waiting
                        .push_front((0, Flight::Clock(self.timer.0.as_raw_fd())));
                    self.watching = true;
                }
            }
            self.fill();
            // Never wait behind a full submission queue. A later request may
            // be the send that unblocks one of the reads in this submission.
            let result = if !self.waiting.is_empty() || deadline == Deadline::Now {
                self.queue.submit()
            } else {
                self.queue.submit_and_wait(1)
            };
            if let Err(e) = result
                && !matches!(
                    e.raw_os_error(),
                    Some(libc::ETIME | libc::EINTR | libc::EBUSY)
                )
            {
                return Err(e);
            }
            self.reap(limit, |completion| ready.push_back(completion))
        }
    }

    fn cancel(queue: &IoUring) -> io::Result<()> {
        match queue
            .submitter()
            .register_sync_cancel(None, types::CancelBuilder::any().all())
        {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }

    impl Drain for Ring {
        fn unsent(&mut self) -> usize {
            self.queue.submission().len()
        }

        fn discard_completions(&mut self) -> bool {
            let before = self.active.len();
            // Cancellation of the timer is expected. Keep reaping past it.
            while self.reap(usize::MAX, drop).is_err() {}
            self.active.len() < before
        }

        fn overflow(&mut self) -> bool {
            self.queue.submission().cq_overflow()
        }

        fn get_events(&mut self, submit: u32) -> io::Result<()> {
            assert_eq!(submit, 0);
            // SAFETY: only flush overflow. No submissions, no blocking,
            // no signal mask, no pointer for the kernel to retain.
            unsafe {
                self.queue.submitter().enter::<libc::sigset_t>(
                    0,
                    0,
                    io_uring::EnterFlags::GETEVENTS.bits(),
                    None,
                )
            }
            .map(drop)
        }
    }

    impl Drop for Ring {
        fn drop(&mut self) {
            if self.active.is_empty() {
                return;
            }
            // No SQPOLL: entries never submitted cannot start during drop.
            // Reap successful accepts too, so their new descriptors close.
            while cancel(&self.queue).is_err_and(|e| e.kind() == io::ErrorKind::Interrupted) {}
            let unsent = self.drain_cancelled();
            if self.active.len() != unsent {
                // A broken ring failed to confirm cancellation. Closing one
                // alone is asynchronous. Leak only unconfirmed loans, never
                // free storage that the kernel may still be writing.
                let first_unsent = self.next - unsent as u64;
                for (id, loan) in self.active.drain() {
                    if id < first_unsent {
                        std::mem::forget(loan);
                    }
                }
            }
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub(super) struct Timer;

#[cfg(not(target_os = "linux"))]
impl Timer {
    pub(super) fn register(_: &Poll) -> io::Result<Self> {
        Ok(Self)
    }

    #[cfg(target_vendor = "apple")]
    pub(super) fn arm(&self, poll: &Poll, deadline: Deadline) -> io::Result<Option<Duration>> {
        use std::os::fd::AsRawFd;
        use std::ptr;
        let at = match deadline {
            Deadline::Now => return Ok(Some(Duration::ZERO)),
            Deadline::Never => return Ok(None),
            Deadline::At(at) => at,
        };
        // NOTE_ABSOLUTE without NOTE_MACHTIME uses the gettimeofday epoch.
        // Replacing the same one-shot timer moves the next wake.
        let change = libc::kevent {
            ident: TIMER.0,
            filter: libc::EVFILT_TIMER,
            flags: libc::EV_ADD | libc::EV_ONESHOT,
            fflags: libc::NOTE_USECONDS | libc::NOTE_ABSOLUTE | libc::NOTE_MACH_CONTINUOUS_TIME,
            data: at.try_into().map_err(|_| io::ErrorKind::InvalidInput)?,
            udata: TIMER.0 as *mut _,
        };
        // SAFETY: mio owns this kqueue. One initialized change, no output
        // events and no wait. udata is only a token and never dereferenced.
        if unsafe {
            libc::kevent(
                poll.as_raw_fd(),
                &change,
                1,
                ptr::null_mut(),
                0,
                ptr::null(),
            )
        } < 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(None)
    }

    #[cfg(not(target_vendor = "apple"))]
    pub(super) fn arm(&self, _: &Poll, deadline: Deadline) -> io::Result<Option<Duration>> {
        use hgl_engine::{ComputerClock, HostClock};
        Ok(match deadline {
            Deadline::Now => Some(Duration::ZERO),
            Deadline::Never => None,
            Deadline::At(at) => Some(Duration::from_micros(
                at.saturating_sub(ComputerClock::new().utc()).max(0) as u64,
            )),
        })
    }
}
