# Review: adaptor interface (rt-proto)

Scope: rt-proto `src/engine.rs`, `proactor.rs`, `tcp_async.rs`, `tcp_threaded.rs`, `tests/adaptors.rs`, `src/bin/bench.rs`.
Proof: `reviews/adaptors-work/tests/break.rs`, run as `memcap 16G timeout -k 10 300 cargo test --release --test break`
on Linux 7.0, io_uring allowed. All 9 tests FAIL on the prototype (each is written to pass once mended). Original tests not re-run.
"Run" = shown by a failing test; "read" = shown by the code only; "suspected" = not shown.

## P1

**A1. A busy graph starves every proactor socket for ever (run: b1, sleeping and spinning).**
`Engine::run` enters the kernel only in `idle()` (`wait`/`poll_kernel`) or in `end_cycle` when the submission queue is
non-empty. With `DEFER_TASKRUN` a parked `recv` completes only inside an enter that fetches events. A graph whose every
`collect()` finds something that does not come from the ring (a zero-delay timer re-armed each cycle; a threaded
adaptor that keeps the queue non-empty) never idles, so `reap()` finds nothing: 16 bytes written by the peer were
not seen in 3 s. This is exactly the decided mix (vendor feed on a thread + own socket on the loop): the feed starves
the order socket. Mend: every `collect()` asks the kernel when `submission().taskrun()` is set (no system call
otherwise); promise it in the interface ("the kernel is asked once per cycle, busy or not").
Control: the same test with the timer at 200 us (`B1_US=200`), so the graph idles between cycles, passes.

**A2. `last: true` does not exist in either direction, and the peer's end destroys our unsent bytes (run: b3).**
`Port::send(conn, &[u8])` has no end marker; `NetEvent::Closed(None)` is both "peer ended sending" and "stream gone".
On `recv == 0` both adaptors drop the write side and clear `out` (`tcp_async.rs:62-63,127-131`, `tcp_threaded.rs:116,204-207`).
Peer sends 16 MB, ends its sending, then reads: got 13.6 MB (proactor), 6.9 MB (threaded) of 16 MB. Breaks the agreed
socket design (hgl_std#88: "the end of sending is `last: true` on the piece, sent and received"). Mend: the two
directions end separately: in, `Data{last}`; out, `send(.., last)` = FIN after the queued bytes; the stream is over
when both have ended or on an error.

**A3. One task that yields stops the engine, and `stop()` with it (run: b2).**
`Rt::run_ready` is `while let Some(id) = ready.pop()`: a task that wakes itself (`yield_now`, the usual way to be
fair), or a waker called steadily from another thread, keeps it from returning. No cycle, no timer, no stop.
Mend: a pass polls only what was ready when it began (take the length first), then the cycle; say so in the promise.

## P2

**A4. The two adaptors show the graph different things, and neither keeps "one cycle, one change" (run: b4).**
Threaded: 10 `Bytes` + `Closed` for one connection in one batch; proactor: 1 (it reads on only after `cycle_done`).
`Pressure(true)` and `Pressure(false)` can share a batch too (read). `Graph::evaluate(batch: Vec<Arrival>)` leaves
the folding to every graph. Owner rule "one cycle, one change" (writes in a cycle net to one value/delta). Mend: the
engine folds per stream before the cycle: bytes chained in order, latest pressure, at most one end; `collect()`'s
special case (split at any port's `Opened`, which also makes N opening ports cost N cycles for everyone, and makes
`cycle_done`'s promise false) goes.

**A5. A panic in one in-loop adaptor ends the whole graph; a dead vendor thread is never noticed (run: b5; read).**
`run_ready` polls with no `catch_unwind`. On the thread side a panicked worker emits nothing: the graph keeps
`send`ing into `out` for ever (or panics itself on the poisoned `Mutex` at `tcp_threaded.rs:54`). No event says
"the adaptor is dead". Mend: catch at the task and at the thread's top; every stream of that adaptor ends with the error.

**A6. Dropping a read loses data, by design (run: existing test `dropping_a_pending_read...`, `dropped_bytes == 5`).**
"Do not put a timeout around it" is not a promise an interface can keep: `first()` in `tcp_async.rs` itself drops a
pending read, and on kqueue/epoll the same drop loses nothing, so behaviour would differ by platform. Mend: the
socket, not the future, owns the read: bytes of an orphaned completion are kept and handed to the next `recv` on it.

**A7. Stop and restart (run: b6; read).** `stop` is never cleared: a second `run()` returns at once. `Drop` joins
adaptor threads with no limit (a vendor call that blocks hangs the process; the TCP worker alone can take 1 s in
`connect_timeout`), drops unsent bytes, sends no end, and the graph never sees `Closed`. `Rt::shutdown` gives up
after a fixed 1 s and leaks. Mend: stop in two steps with a deadline (a setting): ports told to stop -> flush, send
`last`, report stopped -> engine ends; a thread that misses the deadline is detached and reported.

**A8. Time is the wall clock (read).** `Rt::sleep`, `Ctx::schedule` and reconnect use `Instant::now()`; `et` uses
`SystemTime`. No simulation or test on virtual time is possible (owner rule: unit tests on virtual time), a timer
asked for `et + d` can fire at an `et` below that after a clock step, and the async `connect` has no time-out at all
(kernel SYN retries, ~2 min). Mend: one engine clock behind `Io::sleep`/`schedule`, timers keyed on engine time.

**A9. No fallback where io_uring is refused, none for macOS (read; suspected for containers).** `Engine::new` fails
when `io_uring_setup` is denied (Docker's default seccomp profile, `kernel.io_uring_disabled`, gVisor) or the flags
are unknown (`DEFER_TASKRUN` needs 6.1). `WakeFd.fd: Arc<File>` (an eventfd) is public and polled by the threaded
adaptor; `Rt::read(&Arc<F>)` exists only for it. The completion shape (buffer in, buffer out) does fit kqueue/epoll;
the Linux parts must leave the interface. Mend: `Io` is a trait; back ends uring, epoll, kqueue chosen at start;
the wake-up is an engine method, not a descriptor; the same tests run on every back end.

**A10. Bytes are copied at every hand-over and come from the heap (read).** `Bytes(buf[..n].to_vec())`, `send(&[u8])`
+ `extend`, `mem::swap` of one growing `Vec`. The agreed design: `bytes` is one type, one block or chained; the pool
is a value and injectable. The interface cannot pass a chained value (no vectored send) nor name a pool. Mend:
`Bytes` by value both ways, receive buffers from the run's pool, `sendv` for chains.

**A11. Only one client stream per port is modelled (read).** No accept, so nothing shows many streams on one port:
`Link` has one `conn`, one `out`, one pressure state; `Conn` is per port and starts again per adaptor. Agreed: one
channel for client and server, a stream is the same whoever opened it. Mend: stream ids unique per run, state per
stream; prototype accept before freezing. UDP/multicast do not fit `Bytes` at all (no peer address, boundaries
are merged, no `recvmsg`/membership); TLS needs an end without `close_notify` to be an error, never `last`.

## P3

- A12 (run: b7). Stream ends with pressure on: no `Pressure(false)`; events `[Opened, Pressure(true), Closed]`.
- A13 (read). A refused or timed-out connect emits nothing: the graph cannot tell "trying" from "never asked".
- A14 (read). `free_slot` scans the whole table per operation and per spawn: O(n) each, O(n^2) with many streams.
- A15 (read). A dropped `sleep` leaves its timer; a `timeout` per message fills the map; late wakes hit a reused slot.
- A16 (read). Thread queue full: the worker `thread::sleep(50us)` in a loop, and stops WRITING too, not only reading.
- A17 (read). Ring of 256 and one eventfd + ring per engine; two engines on one thread cannot both wait: the
  proactor must belong to the thread, not to the graph, before nested or many graphs per thread exist.

## What the bench does not show
One connection, one peer, loopback, a spinning client, a graph that is idle between messages (so A1 never bites),
16-byte records, no slow consumer, no reconnect, no half-close, no TLS, no second port, no vendor thread beside the
proactor, no measurement of copies/allocations per message, nothing with 1k+ streams (A14), nothing on epoll/kqueue.

## The interface as I would freeze it

`Bytes` (one block or chained), `Block` (one block cut from a pool), `Pool`, `Time`, `Error` are the core's types.
Datagrams (UDP, multicast) are NOT in it: they need their own event (see "For the owner").
Compiles with stub types (`adaptors-work/iface/lib.rs`, rustc, edition 2024); 80 lines; not implemented.

```rust
/// One stream for the whole run. Never reused: a late message cannot reach a successor.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct StreamId(pub u64);

/// What an adaptor tells the graph about one stream.
/// Order per stream, as emitted: `Opened`, then `Data`/`Pressure`, then exactly one `Ended`.
/// Before a cycle the engine folds all of one stream into ONE change: bytes chained in order,
/// the latest pressure, at most one end. An `Opened` after an end waits for the next cycle.
pub enum Event {
    Opened,
    /// `last`: the peer has ended its sending; ours may go on. No `Data` follows it.
    Data { bytes: Bytes, last: bool },
    /// Information only. Nothing is held back, refused or dropped because of it.
    Pressure(bool),
    /// Over in both directions; `error: None` once both sides have sent `last`. Implies
    /// pressure off. `unsent`: bytes that `send` took and that never left.
    Ended { error: Option<Error>, unsent: u64 },
}

/// The graph's side of an adaptor. Called on the graph's thread, inside a cycle only.
pub trait Port {
    /// Never blocks, never fails, never copies: the piece is kept until sent or the stream ends.
    /// `last` ends our sending after these bytes (FIN; TLS close_notify); reading goes on.
    /// A piece for an ended or unknown stream is dropped and counted.
    fn send(&mut self, stream: StreamId, piece: Bytes, last: bool);
    /// Gives the stream up now, both ways. Answered by `Ended`.
    fn abort(&mut self, stream: StreamId);
    /// First step of stop: open nothing new, send what is queued and `last`, then call
    /// `Sink::stopped`. After `deadline` (engine time) the engine goes on without this port.
    fn stop(&mut self, deadline: Time);
}

/// The adaptor's way into its engine: `LocalSink` (graph's thread) or `ThreadSink` (`Send`).
pub trait Sink {
    /// A fresh id, unique in the run.
    fn new_stream(&self) -> StreamId;
    /// Order is kept per sink. Local: always `Ok`. Thread: `Err` hands the event back when the
    /// queue is full. A full queue may stop this adaptor's reading, never its writing.
    fn try_emit(&self, stream: StreamId, event: Event) -> Result<(), Event>;
    /// Thread only: blocks until there is room, the limit has passed, or stop. No polling.
    fn wait_room(&self, limit: Duration) -> bool;
    /// The run's pool: received bytes are cut from it.
    fn pool(&self) -> &Pool;
    /// The adaptor is dead: each of its streams gets `Ended { error }`; the graph goes on.
    /// The engine calls this itself when a task or an adaptor thread panics.
    fn failed(&self, error: Error);
    fn stopped(&self);
}

/// An adaptor before the run. Called once, on the graph's thread, before the first cycle.
pub trait Adaptor {
    /// In-loop: spawn tasks on `start.io()` with `start.local_sink()`. Vendor library: start
    /// its thread with `start.thread_sink()`. No blocking call here, in a task or in a `Port`.
    fn start(self: Box<Self>, start: &mut Start) -> Box<dyn Port>;
}

/// The proactor of one THREAD, shared by every graph on it; io_uring, epoll or kqueue behind.
/// The engine promises: a pass polls each ready task at most once; the kernel is asked once
/// per cycle, busy or not; a panic in a task ends its adaptor only; all time is engine time.
pub trait Io: Clone + 'static {
    type Socket;
    fn spawn(&self, task: impl Future<Output = ()> + 'static);
    /// Buffers go in by value and come back by value; in between the kernel owns them.
    /// Dropping any of these futures is safe. A dropped `recv` loses nothing: bytes already
    /// received go to the next `recv` on that socket. After a dropped `send` the amount sent
    /// is unknown, so the socket refuses further sends.
    fn connect(&self, to: SocketAddr, limit: Duration) -> impl Future<Output = Result<Self::Socket, Error>>;
    fn accept(&self, on: &Self::Socket) -> impl Future<Output = Result<Self::Socket, Error>>;
    fn recv(&self, from: &Self::Socket, into: Block) -> impl Future<Output = (Result<usize, Error>, Block)>;
    /// Sends a first part of the chain (vectored); the count says how much.
    fn send(&self, to: &Self::Socket, bytes: Bytes) -> impl Future<Output = (Result<usize, Error>, Bytes)>;
    /// FIN after what has been sent.
    fn end_sending(&self, on: &Self::Socket) -> Result<(), Error>;
    /// Engine time: virtual in simulation. Dropping it removes the timer.
    fn sleep(&self, delay: Duration) -> impl Future<Output = ()>;
    /// Lets the cycle and the other tasks run once.
    fn yield_now(&self) -> impl Future<Output = ()>;
    /// Done when the cycle that folded this task's latest emit has ended.
    fn cycle_done(&self) -> impl Future<Output = ()>;
}
```

Not frozen by this, and needed first: accept and many streams per port in the prototype (A11); the epoll back end
passing the same tests (A9); shared memory as a third maker of `Sink` (same events, `Bytes` over a shared pool).

## For the owner

1. A stream ends while pressure is on: (a) the end implies pressure off, (b) a `tcp_pressure` off is sent first; recommend (a).
2. After the peer's `last: true` the program may still send until its own `last: true`: (a) yes, (b) the stream ends at once; recommend (a), as agreed "sent and received".
3. A failed connect attempt: (a) silent retry, (b) a state message with the error per attempt; recommend (b).
4. Bytes taken by a send and never sent when the stream ends: (a) not reported, (b) counted on the end message; recommend (b).
5. At stop: (a) queued bytes are dropped, (b) sent, with `last`, inside a time limit that is a setting; recommend (b).
6. An adaptor that fails (panic, vendor error): (a) the graph stops, (b) its streams end with the error and the graph goes on; recommend (b).
7. UDP and multicast: (a) through the stream channel, (b) their own message type, one piece = one datagram with the sender's address; recommend (b).
8. Open, data and end of one short stream in one cycle: (a) one change, (b) the open alone, the rest next cycle; recommend (a).
