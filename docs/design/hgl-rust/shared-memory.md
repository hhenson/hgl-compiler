# Shared memory between processes for hgl-rust: study with a prototype

**Proposed, 25 Dec 2026. Nothing here is agreed** except the owner's points marked *agreed*: a bytes base with typed values read in
place on top; it stands beside the proactor (our own network and timers) and threads (vendor libraries); many co-operating processes,
one thread a graph; back-pressure is a message, never a hidden block; a reader with another definition of a type is refused.
Given and not repeated: `memory-types.md` (the one layout), `engine-core.md` v2, `operations.md`, `native-port.md`; `services.md`
section 5 names the seam. The prototype is not part of this change (Rust: 1,250 lines of queue and
adaptor, 1,600 of model, tests and benches, and rt-proto's engine, copied; `check.sh` runs every proof, `bench.sh` every figure). [P] proposed, (built) and
(not built) say what the prototype has. Section 7 gives the scope of every figure: one loaded x86 host, no ARM, no macOS.

## 0. The proposal in short

A **log, not a ring and not slots** [P]: one writer, any number of readers, append-only segment files that every process maps;
a reader keeps its own position and the writer knows nothing of it. The reason is the owner's "read in place": a committed frame
never changes, so a `&T` to it is sound for as long as the reader holds the segment. A ring overwrites; a reader overtaken in the
middle of a read would hold bytes that change, which Rust forbids for a reference, so a ring must copy out and check afterwards.
With `retain: n` on tmpfs the log uses memory like a ring of n segments; with `retain: all` on a disk the same code is the recording.
One mechanism gives the live link, the late joiner (from the beginning, the end, or a sequence number) and replay.

## 1. Layout and memory ordering (built)

```text
<dir>/lock            flock, held by the one writer for its life; the kernel frees it when the writer dies
<dir>/meta   4 KiB    magic(last) version segment-size layout-hash retain bounded reserve | hints: epoch, tail segment,
                      first segment, next seq | data futex + sleepers | space futex + sleepers | 16 reader slots {pid, segment}
<dir>/seg-0000000007  header 64 B: magic, index, first seq, layout hash; then frames on 8-byte bounds, then zeros or a ROLL mark
   frame:  +0 commit word: 0 = nothing yet | MSG<<32 + length | ROLL<<32      +8 seq      +16 payload, padded to 8
```

| Word | Written by | Ordering | Why |
|---|---|---|---|
| payload, seq | writer, before the commit | plain | nobody may look yet |
| the word after the frame | writer, before the commit | relaxed store of 0 | a killed writer may have left payload bytes where the next commit word lies |
| commit word | writer, last | store release, load acquire | the only ordering that carries data; a reader touches nothing of a frame before it |
| ROLL mark | writer, after the next segment is complete | release | a reader that follows it always finds a whole segment |
| hints in meta | writer | relaxed | never trusted: a reader checks them against files and commit words, bounds-checked, read once |
| sleepers flag, futex word | both sides | a full fence between "store mine" and "load yours" on each side | section 2 |
| first-segment hint, reader slot | writer, reader (bounded mode) | the same fence pattern | a segment a reader has just entered is never removed |

**Example.** Appending 64 bytes is: store seq, copy 64 bytes, store 0 ahead, store the commit word, a fence, a load of the
sleepers flag: 34 ns median, no system call (load 45-108; 40-50 ns at load 162-188). Without the fence 40-48 ns on the same cores
at the same time (40-50 with it): its cost is below the noise of this host.

**What x86 hides and what it does not.** x86 orders all stores, so `Relaxed` in place of release/acquire on the commit word passes
every real test there and fails on ARM; only the model (loom) refuses it. x86 does *not* order a store before a later load (the
store buffer), so the two fences are needed on x86 as well; there the fence is one `lock or`, on ARM `dmb ish`.

**Soundness.** The unsafe core is one file (`src/sys.rs`, 271 lines) with four invariants: shared words only through atomics and
treated as untrusted input; every offset checked and the file length checked before mapping; plain bytes are either uncommitted
(writer only) or committed (frozen, so `&[u8]` and `&T` in place are sound); one writer by `flock`. Outside it: two `unsafe`
blocks in the log (write uncommitted, read frozen) and the typed view. Generated graph code stays `forbid(unsafe)`.

**A slot for "the latest value only"** (a seqlock) is not proposed: its reads copy, and an IMAGE frame in the log with the late
start of section 6 gives the same. Recommendation: no second structure until a use is measured to need one.

## 2. Waiting and waking

A reader has two ways, chosen by a setting of the reading side [P]; both are (built) and run in the engine.

- **Spin**: looks at the commit word, memory only. In the engine the proactor does not block and looks once a turn.
  One way 0.11 us p50, 7.7 us p99 (load 44-107); a spinner holds a core.
- **Sleep**: a futex on a word in `meta`, waited for with `IORING_OP_FUTEX_WAIT` on the engine's own ring (kernel 6.7 or later;
  shared futex, keyed by file and offset). So the engine still has ONE wait, with the hint h of engine-core as its deadline, and
  the queue is one more completion beside sockets and timers. The writer makes a system call only if the sleepers flag is set.
  One way 2.5 us p50 (load 44-107): a `futex` wake, the scheduler, one completion. While a reader sleeps the writer pays one
  system call a commit (not timed apart).

```text
sleeper:  t = word;  sleepers = 1;  FENCE;  look for news;  none: futex wait while word == t
writer:   commit;    FENCE;  if sleepers != 0 { sleepers = 0;  word += 1;  futex wake all }
```

**No wake is lost**: the fences are totally ordered; if the writer's is first the sleeper's look sees the commit; if the sleeper's
is first the writer sees the flag, and the wait returns at once because the word moved. The ticket must be read *before* the flag
is set (the other order loses a wake: a test keeps that failure). The writer clears the flag, so a killed sleeper costs one spare
call and nothing more; a writer killed between commit and wake is mended by the next writer, which notifies when it opens.
Checked by loom over every interleaving up to 2 or 3 forced switches (240 to 28,700 a test) and by mutants: removing either
fence, the notify, or the notify at open is caught as a deadlock.

**Example.** A risk graph reads prices. Spinning it sees a price 0.11 us after the send; sleeping 2.5 us, and on this loaded
host 1 % of messages over 1 ms (a sleeping thread loses its core; TCP and the Unix socket show the same tail, section 7).
**Recommendation**: sleep by default, spin by a setting of the launch for a graph given its own core; "spin for n us, then
sleep" is the usual middle (not built, not measured).

## 3. A crashed writer, a crashed reader

- **Writer killed at any instruction** (built). Readers never see half a message: the commit word is last. The next writer takes
  the lock, scans the last segment to the first zero commit word, and goes on at that sequence number; the newest file counts
  only if the one before it ends in a ROLL mark. `epoch` (the count of writer starts) rises by one. Proved three ways: stopped at
  each of its 98 steps in one process (102 with retention); at each of 34 steps under loom with a reader beside it; 124 SIGKILLs of a real writer in
  6.9 s with 400,000 messages re-read and checked, none lost, none twice, no late wake. 13 of 13 mutants are caught.
- **How the reader learns it** (not built) [P]: a `pidfd` of the writer polled on the same ring (macOS: `EVFILT_PROC`), then
  the lock as the fact. That is `link.peer_lost` of services.md, at once and without heartbeats. Today a reader sees only the
  new epoch.
- **Reader killed, default mode**: nothing to mend; it held nothing (69 and 66 SIGKILLs of sleeping and resuming readers).
- **Reader killed, bounded mode** (built): its slot holds a segment. A writer that finds the queue full tests the owners
  (`kill(pid, 0)`) and evicts the dead. Limits: a zombie and a reused pid count as alive. Mend [P, not built]: a lock file a
  slot, which the kernel frees as it does the writer's. A reader *stopped* in a debugger is a full queue: that is pressure, and
  the operator needs a command to evict a slot [P].
- **The machine dies** (not covered): frames carry no checksum and nothing is synced. Decision 7.

**Example.** The pricing process is killed mid-append and started again: readers see messages 0..n-1, then n from the new
writer, with epoch 2; a sleeping reader is woken by the new writer's open. **Recommendation**: keep the lock as the one fact
of "a writer lives", for writers and for slots.

## 4. Back-pressure: a message to the graph, never a hidden block

- **Default** (built): the writer never waits and never knows its readers; no reader is tied to it. A reader whose segment was
  removed by retention is told `Overtaken { expected, resumed }` with exact counts and goes on at the oldest kept message; its
  adaptor gives the graph an event (services.md: `failed`, then the image again). Measured: a reader that paused every 200
  messages was overtaken 35 times and knew of each of its 2,349,285 lost messages (seen + lost = written).
- **Bounded**, the writer's setting (built): readers take slots; no segment a reader is in is removed; `append` returns
  `Full`, a value, not a wait. The adaptor keeps the bytes, gives the graph `Pressure(true)` in the same cycle, and a task waits
  on the *space* futex (readers notify as they leave a segment) through the same ring; when the held bytes are out the graph
  gets `Pressure(false)`. The graph decides: stop, conflate, or drop the reader. Tested in the engine, sleeping and spinning:
  3,000 messages into a queue of two 64 KiB segments, the cycle ended, order kept; and 1.5 M messages between processes with
  458 `Full`s and no loss.
- The adaptor's hold has no bound in the prototype. [P] It is the `Connector` bound of services.md, not a second queue.
- **tmpfs full**: with `reserve` (pages taken when a segment is made) the roll fails with an error; without it the first touch
  of a page is SIGBUS. [P] `reserve` is always on for tmpfs, and the error becomes the same pressure message (not built, not tested).

**Example.** A GUI stalls for 2 s under 1 M prices a second. Default: prices flow, the GUI is told it lost n messages and takes
an image. Bounded: the pricing graph is told within its cycle and chooses. **Recommendation**: default as above; bounded only
where the writing program asks for it.

## 5. Different versions of a type on the two sides

*Agreed*: refused. (Built): `meta` and every segment header carry a 64-bit layout word; `Reader::open` and a second
`Writer::open` with another word fail with `Layout { file, wanted }` before a byte is read; layout 0 is "raw bytes, no check" for
the bytes base. The prototype's word is FNV-1a over name, field names, types, offsets and size of a fixed record (`record!`, with
compile-time checks: no padding, alignment at most 8); the real one is the fingerprint of memory-types.

- One queue has one type for its life; a new definition is a new queue name. A hash names no difference, so [P] the text of the
  definition lies beside it in `meta` and the refusal prints both (`link.definition` of services.md).
- In place: frames and the layout's parts are 8-aligned, so a field is read where it lies. The view borrows the reader until
  its next `poll`; the prototype's engine event owns its bytes (one copy at the hand-over). [P] A view that lives through a
  cycle needs the reader to keep a segment mapped until `cycle_done` (not built). The typed tail of memory-types (offsets,
  text) was not run through this queue; the bench of services.md did that on its own.
- A C++ program (the hgraph target) can read and write the format: plain structs, `std::atomic_ref<uint64_t>` on the commit
  word, `flock`, a futex. Possible, not built; the format is the 30 lines at the top of `src/log.rs`.

**Example.** The writer has `Quote { bid, ask }`, a reader was built with `Quote { bid, ask, size }`: the open fails and names
both. **Recommendation**: decision 5 a of memory-types here too; b (fields added at the end) fits later, since a frame has
its own length.

## 6. The engine, the seam, Linux and macOS

**Author's view** (built, `src/shm_async.rs`, 165 lines, beside the TCP adaptor of rt-proto, same events):
`shm_async::connect(engine, ShmConfig { rx, start, tx, tx_settings, batch })` against `tcp_async::connect(engine, TcpConfig { addr, .. })`;
the graph gets `Opened`, `Bytes`, `Pressure`, `Overtaken`, `Closed` and calls `cx.send`. A send is an append in the cycle's own
thread: no hand-over, no system call unless a reader sleeps. At most `batch` messages enter a cycle.

**The seam of services.md.** `QueueWriter.append`, `epoch` and `QueueReader.poll`, `wait`, Lost are there. `mark_image(seq)` is
one more hint word, a start "at the last image", and a retention rule: the segment of the last image is never removed
(not built, about 30 lines). Kind, epoch and the writer's time belong in the body, so TCP and the queue carry the same bytes.
**Record and replay**: `retain: all` on a disk is the recording of one input. engine-core v2 leaves open what the arrival tap
logs; with a queue, (T, queue, seq) is enough, since the bytes are in the log. A reader of a finished recording needs no
write access to `meta` (not built: readers map it writable today).

| Need | Linux | macOS (nothing run) |
|---|---|---|
| Files | tmpfs (`/dev/shm`) or any disk | plain files; no tmpfs |
| One writer | `flock` | `flock` |
| Sleep on a word, across processes | futex, shared | `os_sync_wait_on_address`, shared flag, 14.4 or later |
| Join the engine's one wait | io_uring futex wait, kernel 6.7 or later | kqueue cannot wait on an address |
| Writer's death as an event | pidfd on the ring | `EVFILT_PROC` |
| Pages ahead | `fallocate`, `MAP_POPULATE` | `F_PREALLOCATE`, touch |

macOS options: a) one helper thread a process blocks on the address and posts `EVFILT_USER`: one more thread hop; b) a datagram
socket or pipe a sleeping reader, which kqueue can read: the writer pays a call a sleeper and must find them (iceoryx2 does
this); c) spin only. The same gap exists on Linux where io_uring is refused (container profiles often do; kernels before 6.7).
**Recommendation**: Linux with io_uring first. When a fall-back is needed, ONE: the helper thread, for macOS, containers and old
kernels; until then such a place runs the same link over a Unix socket (decision 6).

## 7. What is measured, and what is not

Host: 64 cores, 128 threads, kernel 7.0, **busy with a release throughout: load average 42 to 188**. Each run is pinned to the
least busy cores of the quietest cache group at that moment. Latency: a 64-byte message every 50 us, 20,000 timed after 2,000;
five runs; the figure is the median of the runs; us. The sender always spins; "sleep" is the receiver; of 4 readers, the middle one.

| One way | p50 | p99 | p99.9 | load | Round trip | p50 | p99 | p99.9 | load |
|---|---|---|---|---|---|---|---|---|---|
| queue, spin | 0.11 | 7.65 | 17.4 | 44-107 | queue, spin | 0.18 | 11.0 | 19.3 | 42-124 |
| queue, spin, pages reserved | 0.12 | 0.35 | 5.10 | 44-107 | queue, sleep | 2.32 | 28.0 | 250 | 42-124 |
| queue, sleep | 2.46 | 1,177 | 2,975 | 44-107 | queue on ZFS, spin | 0.14 | 16.6 | 36.6 | 42-132 |
| queue on ZFS, spin | 0.11 | 16.9 | 28.2 | 44-106 | queue on ZFS, sleep | 2.60 | 72.8 | 456 | 42-132 |
| queue on ZFS, sleep | 2.37 | 2,616 | 3,574 | 44-106 | TCP loopback, spin | 5.14 | 8.46 | 16.3 | 42-138 |
| TCP loopback, spin | 4.04 | 7.98 | 17.4 | 44-112 | TCP loopback, sleep | 7.49 | 109 | 711 | 42-138 |
| TCP loopback, sleep | 7.25 | 2,238 | 3,184 | 43-112 | Unix socket, spin | 1.26 | 2.21 | 10.5 | 42-141 |
| Unix socket, spin | 0.91 | 1.95 | 9.63 | 43-112 | Unix socket, sleep | 4.34 | 26.3 | 583 | 49-141 |
| Unix socket, sleep | 3.06 | 797 | 3,054 | 43-112 | **toy graph in the far process** | | | | |
| queue, 4 readers, spin | 0.13 | 6.04 | 301 | 42-112 | queue, spin | 0.37 | 4.13 | 26.3 | 46-143 |
| queue, 4 readers, sleep | 2.58 | 848 | 2,857 | 42-124 | queue, sleep | 3.19 | 176 | 2,428 | 46-143 |
| **an engine and graph on both sides** | | | | | TCP, spin | 6.09 | 10.1 | 27.2 | 45-153 |
| queue, spin (round trip) | 0.46 | 3.67 | 29.5 | 45-157 | TCP, sleep | 9.06 | 243 | 975 | 45-154 |
| queue, sleep (round trip) | 5.29 | 212 | 1,584 | 45-157 | | | | | |

| Throughput (load 45-143) | 64 B, M msg/s | 4 KiB, MB/s | Burst through the toy graph, M msg/s |
|---|---|---|---|
| queue on tmpfs | 25.9 | 2,634 | 14.0 spin, 13.0 sleep |
| queue on ZFS | 17.1 | 1,692 | |
| TCP loopback | 0.45 | 1,753 | 0.50 spin, 0.43 sleep |
| Unix socket | 2.96 | 4,166 | |

- **Reading the tails.** One way the sender keeps sending while a receiver is off its core, so one stall of 2 ms shows in many
  messages; a round trip waits for its reply and hides the stall. The one-way tail is the honest one, and for a sleeper it is
  this host's scheduler under load: all three transports show it. A quiet host was not measured.
- **Where the queue loses.** At 4 KiB the Unix socket carries more (4,166 against 2,634 MB/s): the log writes every page
  for the first time, the socket's buffer is warm. And **the roll is the writer's worst moment**: one append in 200,000 makes a
  16 MiB segment and removes the oldest: 2.0 to 2.8 ms against 30 ns (load 162-188). With pages reserved the p99.9 of an
  append falls from 2.0 to 0.32 us and the roll rises to 10 ms. Decision 8.
- TCP and the socket pay a system call a message here; nobody batched. Disk and tmpfs differ little because nothing is synced.

**Not measured, not tested.** ARM and macOS (no macOS machine was available; loom stands in for weak memory within its bounds:
2 or 3 forced switches, fences in place of SeqCst accesses). A quiet host. A disk other than ZFS; any sync; loss of power.
Huge pages, pages prepared by a helper, small segments. Spin then sleep. More than 4 readers; many queues in one engine.
A zombie or reused pid in a slot; a full tmpfs; a file cut short by a third party after it was mapped; a hostile `meta`
(readers bounds-check it; it was not fuzzed). The fall-back without io_uring. A C++ peer. The real layout and fingerprint of
memory-types. **No run of the prototype was refused.** One turn ended when the account ran out and was taken up again.

**Build or take** (versions of 23 Dec). iceoryx2 0.11.0: zero-copy samples, C++ and Python bindings, dead-node clean-up; no
log and no replay, its wake is a socket a listener. tickertape 1.1.0: the closest (one writer, mapped segments, replay, futex,
C header), one month old. xchannel 7.0.0: the same model, by its own words "no file descriptor to hand to epoll". Aeron
(rusteron 0.3.8): a media driver, a Java archive, polling only. Chronicle Queue: Java; C++ only in Enterprise. None joins a
proactor's one wait through io_uring, none carries our fingerprint. The queue here is 1,250 lines.

## 8. Left for the owner

| # | Example | Options | Recommendation |
|---|---|---|---|
| 1 | A risk process reads prices; a tool joins at noon and wants the day so far | a) one segmented log: `retain: n` on tmpfs for a link, `retain: all` on a disk for a recording; b) a ring: fixed memory, readers copy and check; c) both | a |
| 2 | 0.11 us spinning, 2.5 us sleeping; a spinner holds a core | a) sleep by default, spin by a setting of the launch; b) spin by default; c) spin n us, then sleep (not built) | a now; c once measured |
| 3 | A GUI reader stalls 2 s under 1 M prices a second | a) the writer never waits, the reader is told `Overtaken`; bounded with a `Pressure` message only where the writing program sets it; b) always bounded; c) never bounded | a: no reader is tied to a writer unless the publisher says so |
| 4 | The pricing process is killed; what does the risk graph see, and when | a) an event at once (pidfd, `EVFILT_PROC`), values stay, the graph decides; b) silence for longer than a setting (needs heartbeats); c) nothing until a new writer | a (not built) |
| 5 | `Quote` gains `size`; the reader is last week's build | a) refused at open, both definitions named; b) fields added at the end read with a default | a, as memory-types decision 5; store the definition's text beside the hash |
| 6 | Two graphs on a MacBook | a) helper thread and `EVFILT_USER`, which also serves containers and old kernels; b) a socket a sleeping reader; c) spin only there; d) no shared memory on macOS: the same link over a Unix socket | d until someone needs it, then a; nothing was run on macOS |
| 7 | Power fails during a recorded run | a) a recording is good after a clean stop or a killed process (built); b) a checksum a frame and a sync at each roll: the tail is lost, the rest proved (not built) | a now; b when a recording is a record of truth |
| 8 | The worst append is the roll: 2 to 3 ms, or 10 ms with pages reserved, against 30 ns | a) the next segment is made ready by a helper thread of the writing process, as Chronicle's pre-toucher; b) small segments (1 MiB), more files; c) accept | a, if a housekeeping thread beside "one thread a graph" is acceptable; else b |
| 9 | Yesterday's risk run is replayed | a) the reading engine's tap logs (T, queue, seq) and the queue directory is the data; b) the tap logs the bytes again | a; rests on the open point of engine-core v2 |
| 10 | Take iceoryx2 or tickertape, or build | a) build: 1,250 lines with model, kill tests and mutants; b) iceoryx2: no log; c) tickertape: closest, one month old | a |
