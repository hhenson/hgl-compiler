//! Linux proactor. Only this module places addresses in kernel requests.
//! A flight owns all their storage until its one completion is reaped.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::net::{TcpListener, TcpStream};
use std::ops::Range;
use std::os::fd::{AsRawFd, FromRawFd};
use std::ptr;
use std::sync::Arc;
use std::time::Duration;

use io_uring::{IoUring, opcode, squeue, types};
use socket2::{Domain, SockAddr, Socket, Type};

use crate::{Backend, Completion, Done, Kind, Op};

pub(super) struct Ring {
    queue: IoUring,
    next: u64,
    waiting: VecDeque<(u64, Flight)>,
    active: HashMap<u64, (u64, Flight)>,
}

enum Flight {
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
    pub(super) fn new() -> io::Result<Self> {
        let queue = IoUring::new(256)?;
        // We need a deadline on the enter itself, lossless completions,
        // and synchronous cancellation at shutdown. Probe before any loans.
        let params = queue.params();
        if !params.is_feature_ext_arg()
            || !params.is_feature_nodrop()
            || !params.is_feature_fast_poll()
        {
            return Err(io::ErrorKind::Unsupported.into());
        }
        cancel(&queue)?;
        queue.submit()?;
        Ok(Self {
            queue,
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

    fn reap(&mut self, limit: usize, mut give: impl FnMut(Completion)) {
        for entry in self.queue.completion().take(limit) {
            let (tag, flight) = self
                .active
                .remove(&entry.user_data())
                .expect("one result per flight");
            give(Completion {
                tag,
                done: flight.finish(entry.result()),
            });
        }
    }
}

impl Backend for Ring {
    const KIND: Kind = Kind::Uring;

    fn start(&mut self, tag: u64, op: Op) -> Option<Done> {
        let flight = match op {
            Op::Accept(s) => Flight::Accept(s),
            Op::Connect(addr) => match Socket::new(Domain::for_address(addr), Type::STREAM, None) {
                Ok(s) => Flight::Connect(s, Arc::new(addr.into())),
                Err(e) => return Some(Done::Connected(Err(e))),
            },
            Op::Receive(s, buf) => Flight::Receive(s, buf),
            Op::Send(s, buf, range) => Flight::Send(s, buf, range),
            Op::Close(_) => unreachable!("handled by Sockets"),
        };
        self.waiting.push_back((tag, flight));
        None
    }

    fn poll(
        &mut self,
        timeout: Option<Duration>,
        limit: usize,
        ready: &mut VecDeque<Completion>,
    ) -> io::Result<()> {
        self.fill();
        // Never wait behind a full submission queue. A later request may
        // be the send that unblocks one of the reads in this submission.
        let result = match timeout {
            _ if !self.waiting.is_empty() || timeout == Some(Duration::ZERO) => self.queue.submit(),
            None => self.queue.submit_and_wait(1),
            Some(delay) => {
                let ts = types::Timespec::from(delay);
                let args = types::SubmitArgs::new().timespec(&ts);
                self.queue.submitter().submit_with_args(1, &args)
            }
        };
        if let Err(e) = result
            && !matches!(
                e.raw_os_error(),
                Some(libc::ETIME | libc::EINTR | libc::EBUSY)
            )
        {
            return Err(e);
        }
        self.reap(limit, |completion| ready.push_back(completion));
        Ok(())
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

impl Drop for Ring {
    fn drop(&mut self) {
        if self.active.is_empty() {
            return;
        }
        // No SQPOLL: entries never submitted cannot start during drop.
        // Reap successful accepts too, so their new descriptors close.
        while cancel(&self.queue).is_err_and(|e| e.kind() == io::ErrorKind::Interrupted) {}
        let unsent = self.queue.submission().len();
        self.reap(usize::MAX, drop);
        // A burst of cancellations may overflow the completion queue.
        // With no new submissions, enter again to flush the overflow.
        while unsent == 0 && self.queue.submission().cq_overflow() {
            if self.queue.submit().is_err() || self.queue.completion().is_empty() {
                break;
            }
            self.reap(usize::MAX, drop);
        }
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
