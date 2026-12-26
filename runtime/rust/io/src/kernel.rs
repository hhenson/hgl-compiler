//! Kernel interfaces for the real-time loop. The clock is another source
//! of the socket wait (CRUN-5), including when UTC jumps while asleep.

use std::io;
use std::time::Duration;

use crate::Deadline;
use mio::{Poll, Token};

/// Reserved for the wall timer in a readiness wait.
pub(super) const TIMER: Token = Token(usize::MAX);
/// A system clock change has its own token, distinct from the timer.
pub(super) const CALENDAR: Token = Token(usize::MAX - 1);

#[cfg(target_os = "linux")]
pub(super) use linux::{Ring, Timer};

/// Kernel policy can allow any subset of these enter forms. Check all
/// three before admission, including both forms used by Ring::poll.
#[cfg(any(target_os = "linux", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Enter {
    Timed,
    Submit,
    Wait,
}

#[cfg(any(target_os = "linux", test))]
pub(super) fn probe(mut enter: impl FnMut(Enter) -> io::Result<()>) -> io::Result<()> {
    enter(Enter::Timed)?;
    enter(Enter::Submit)?;
    enter(Enter::Wait)
}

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

    use super::{Deadline, Duration, Enter, Poll, TIMER, io, probe};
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
            let mut queue = IoUring::new(256)?;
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
            probe(|form| match form {
                Enter::Timed => {
                    let zero = types::Timespec::from(Duration::ZERO);
                    let args = types::SubmitArgs::new().timespec(&zero);
                    match queue.submitter().submit_with_args(1, &args) {
                        Err(e) if e.raw_os_error() == Some(libc::ETIME) => Ok(()),
                        result => result.map(drop),
                    }
                }
                Enter::Submit => {
                    // SAFETY: a NOP borrows no memory or descriptors. There
                    // are no other requests on this freshly opened queue.
                    unsafe { queue.submission().push(&opcode::Nop::new().build()) }
                        .map_err(io::Error::other)?;
                    if queue.submit()? != 1 {
                        return Err(io::Error::other("io_uring did not submit the probe"));
                    }
                    Ok(())
                }
                Enter::Wait => {
                    queue.submit_and_wait(1)?;
                    let nop = queue
                        .completion()
                        .next()
                        .ok_or_else(|| io::Error::other("missing io_uring probe completion"))?;
                    if nop.result() < 0 {
                        return Err(io::Error::from_raw_os_error(-nop.result()));
                    }
                    Ok(())
                }
            })?;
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
pub(super) struct Timer {
    #[cfg(target_os = "macos")]
    calendar: macos::Calendar,
}

#[cfg(not(target_os = "linux"))]
impl Timer {
    pub(super) fn register(_poll: &Poll) -> io::Result<Self> {
        Ok(Self {
            #[cfg(target_os = "macos")]
            calendar: macos::Calendar::register(_poll)?,
        })
    }

    #[cfg(all(test, target_os = "macos"))]
    pub(super) fn signal_calendar(&self) -> io::Result<u32> {
        self.calendar.signal()
    }

    #[cfg(target_os = "macos")]
    pub(super) fn changed(&mut self) -> io::Result<()> {
        self.calendar.renew()
    }

    #[cfg(target_vendor = "apple")]
    pub(super) fn arm(&self, poll: &Poll, deadline: Deadline) -> io::Result<Option<Duration>> {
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
        install(poll, change)?;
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

#[cfg(target_vendor = "apple")]
fn install(poll: &Poll, change: libc::kevent) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    use std::ptr;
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
    Ok(())
}

#[cfg(target_os = "macos")]
mod macos {
    //! XNU converts a calendar deadline only when the timer is armed.
    //! A Mach host notification wakes the same kqueue if UTC changes
    //! afterwards (CRUN-5). No dispatch queue or helper thread is needed.

    use mach2::kern_return::{KERN_SUCCESS, kern_return_t};
    use mach2::mach_init::mach_host_self;
    use mach2::mach_port::{mach_port_allocate, mach_port_deallocate, mach_port_destroy};
    use mach2::port::{
        MACH_PORT_RIGHT_PORT_SET, MACH_PORT_RIGHT_RECEIVE, mach_port_right_t, mach_port_t,
    };
    use mach2::traps::mach_task_self;

    use super::{CALENDAR, Poll, install, io};

    // mach/host_notify.h, mach/mach_host.h and mach/mach_port.h. These
    // two routines are absent from the mach2 bindings.
    const HOST_NOTIFY_CALENDAR_CHANGE: i32 = 0;
    unsafe extern "C" {
        fn host_request_notification(
            host: mach_port_t,
            kind: i32,
            port: mach_port_t,
        ) -> kern_return_t;
        fn mach_port_insert_member(
            task: mach_port_t,
            port: mach_port_t,
            set: mach_port_t,
        ) -> kern_return_t;
    }

    fn check(code: kern_return_t) -> io::Result<()> {
        if code == KERN_SUCCESS {
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "Mach calendar notification failed ({code})"
            )))
        }
    }

    /// An exclusively owned receive right or port set in this process.
    struct Port(mach_port_t);

    impl Port {
        fn new(right: mach_port_right_t) -> io::Result<Self> {
            let mut name = 0;
            // SAFETY: libSystem has initialized this task's port. The
            // output is writable and a successful allocation gives ownership.
            check(unsafe { mach_port_allocate(mach_task_self(), right, &mut name) })?;
            Ok(Self(name))
        }

        fn subscribe(set: &Self) -> io::Result<Self> {
            let receive = Self::new(MACH_PORT_RIGHT_RECEIVE)?;
            // SAFETY: both names are live in this task. The kernel makes
            // a send-once right from our receive right. Release just the
            // host reference here, including on a failed subscription.
            unsafe {
                check(mach_port_insert_member(mach_task_self(), receive.0, set.0))?;
                let host = mach_host_self();
                let result =
                    host_request_notification(host, HOST_NOTIFY_CALENDAR_CHANGE, receive.0);
                mach_port_deallocate(mach_task_self(), host);
                check(result)?;
            }
            Ok(receive)
        }
    }

    impl Drop for Port {
        fn drop(&mut self) {
            // SAFETY: each allocated name has exactly this owner. Destroying
            // a receive right also removes its queued notification and membership.
            unsafe {
                mach_port_destroy(mach_task_self(), self.0);
            }
        }
    }

    pub(super) struct Calendar {
        receive: Port,
        set: Port,
    }

    impl Calendar {
        pub(super) fn register(poll: &Poll) -> io::Result<Self> {
            let set = Port::new(MACH_PORT_RIGHT_PORT_SET)?;
            let receive = Port::subscribe(&set)?;
            install(
                poll,
                libc::kevent {
                    ident: set.0 as usize,
                    filter: libc::EVFILT_MACHPORT,
                    flags: libc::EV_ADD,
                    fflags: 0,
                    data: 0,
                    udata: CALENDAR.0 as *mut _,
                },
            )?;
            Ok(Self { receive, set })
        }

        #[cfg(test)]
        pub(super) fn signal(&self) -> io::Result<mach_port_t> {
            use mach2::message::{
                MACH_MSG_TYPE_MAKE_SEND, MACH_SEND_MSG, MACH_SEND_TIMEOUT, mach_msg,
                mach_msg_header_t,
            };
            let size = size_of::<mach_msg_header_t>() as u32;
            let mut msg = mach_msg_header_t {
                msgh_bits: MACH_MSG_TYPE_MAKE_SEND,
                msgh_size: size,
                msgh_remote_port: self.receive.0,
                ..Default::default()
            };
            // SAFETY: send only the initialized header to our own receive
            // right. MAKE_SEND creates the right for this message.
            check(unsafe {
                mach_msg(
                    &mut msg,
                    MACH_SEND_MSG | MACH_SEND_TIMEOUT,
                    size,
                    0,
                    0,
                    0,
                    0,
                )
            })?;
            Ok(self.receive.0)
        }

        pub(super) fn renew(&mut self) -> io::Result<()> {
            // Subscribe again before discarding the message and before
            // the loop re-reads UTC. Changes in the gap are then visible.
            self.receive = Port::subscribe(&self.set)?;
            Ok(())
        }
    }
}
