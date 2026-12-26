# TCP on the engine thread

Manual trial for #3547 at `56bbc1df7` (hgl_std#134, `a0c1c83b`).
The later mux change adds optional cumulative receipts. This driver uses
local write completions.
We used a release build on a shared Apple silicon Mac with IPv4 loopback,
one thread in each of two processes and no injected loss. The trial runs the
engine's network work alone. It uses one nonblocking socket per end,
`poll`, TCP_NODELAY and no async runtime. On macOS it polls without sleeping
for sub-millisecond waits. CPU time includes that cost.

## Order latency

One 32-byte request each millisecond for 100 seconds, one outstanding.
Latency starts at the planned instant and ends when the caller checks the
reply. Skipped and unanswered slots rank after every finite answer. **Miss**
at a percentile means that rank has no answer. The target was 99,900 of
100,000 within 2 ms. Miss counts include late replies.

Times in µs. No issued request went unanswered. The slowest finite
answer is shown alongside the worst scheduled slot.

| Carrier and load | Median | p99 | p99.9 | Worst | Slowest answer | Skipped | Misses |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Session, orders | 65.4 | 112.0 | 139.2 | 520.1 | 520.1 | 0 | 0 |
| Session, deltas | 28.0 | 97.6 | 954.4 | Miss | 2,180 | 62 | 63 |
| Session, images | 50.8 | 143.5 | 271.8 | Miss | 1,823 | 9 | 9 |
| Session, held | 52.1 | 172.7 | Miss | Miss | 4,589 | 162 | 184 |
| Plain, orders | 62.2 | 163.9 | Miss | Miss | 7,522 | 123 | 132 |
| Plain, deltas | 50.7 | Miss | Miss | Miss | 15,090 | 1,039 | 1,105 |
| Plain, images | 60.5 | 269.1 | Miss | Miss | 5,780 | 234 | 253 |
| Plain, held | 78.1 | Miss | Miss | Miss | 24,645 | 3,339 | 3,601 |

Deltas are numbered 64-byte messages due every 100 µs. Both image cases
keep the deltas and offer full blocks continuously in the reply direction.
Timing begins after a warm-up echo and, for images, the second piece.
The plain echo uses the same fixed-size messages, with a type byte inside
each and one zero byte to return an image slot. The session uses link,
frame and mux (#3551). Both check message contents, consecutive revisions
and final counts. The data is synthetic. No graph, feed, image codec,
locator, authentication or TLS is involved.

## Reader hold and cost

| Load | MiB/s received | Caller CPU µs/MiB | Server CPU µs/MiB | Answers during hold |
| --- | ---: | ---: | ---: | ---: |
| Session, images | 952.43 | 686.9 | 667.8 | — |
| Session, held | 912.36 | 708.0 | 686.8 | 1,000 |
| Plain, images | 791.13 | 748.8 | 673.2 | — |
| Plain, held | 561.61 | 930.1 | 868.7 | 1,000 |

Each image piece fills a 16 KiB block including 38 bytes of framing and
29 bytes of mux. A 32,634-byte window gives two pieces per channel.
In the held case the caller retains both for one second and withholds
their credit while draining TCP. A third piece before release fails the
run, as does a hold without replies or without subsequent image progress.

CPU is process time per MiB of image payload, including orders, deltas,
verification and the hold. Rates include the final exchange. The allocator
counts requests and peak requested heap bytes on the loop thread. It excludes
stack, kernel storage and allocator overhead.

Both ends made zero allocation requests after warm-up in all eight runs.
Peak requested heap during setup and measurement, including 100,000
caller samples, was 1,718,500 bytes at the caller and 118,468 at the server
for the session. Plain TCP peaked at 1,681,743 and 81,719 bytes respectively.

## What the settings bought

The session met the deadline target for orders alone, deltas and continuous
images. The hold run missed it by 84 slots even though all 1,000 orders in
the first second got answers. The 16 KiB rotation and two-piece window
allowed concurrent replies and limited unread image data to 32,634 bytes.
This run gives no reason to enlarge the block.

The 84 KiB setting is a ceiling. The driver retains at most one 16 KiB
block and requests a 32 KiB socket send buffer. It checks the kernel's
reported size against the remaining 68 KiB. It never tried to queue
84 KiB in user space. The loop checks time between operations and limits
each turn to four reads and four writes. A running operation or a descheduled
process can cross 1 ms. The four session runs crossed it twice at the caller
and three times at the server. Plain TCP crossed it 81 and 93 times respectively.

These are successive runs on a shared machine. Other work, including
compiler checks during the plain TCP comparison, varied. The measurements
do not isolate framing overhead or prove a worst-case delay.

## Recovery

From locally dropping the connection to the first checked 32-byte answer
took 376.421 ms. From killing the server to the first answer from a new process
on the same address took 380.524 ms. Each is one observation. The caller kept
its session state, reported the failed attempt and used the link layer's
retry timer with a fixed midpoint sample (375 ms). The supervisor supplied
the new peer identity after restart. There was no service discovery.

## Repeat

The table above used a single outstanding order. The trial now allows
16 by default. Use `--outstanding 1` to restrict it to the original window.

```sh
cargo run --locked --release -p hgl_net_tcp --example trial -- loop 100
cargo run --locked --release -p hgl_net_tcp --example trial -- loop 100 --loss-every 100
```

For a trusted pair, set `ADDR` to the listener's numeric address and port.
Start the listener first. Set `N=0` on both ends for the baseline, then
repeat with `N=100` to omit every hundredth echo.

```sh
cargo run --locked --release -p hgl_net_tcp --example trial -- listen "$ADDR" 100 --deadline-ms 5 --loss-every "$N"
cargo run --locked --release -p hgl_net_tcp --example trial -- dial "$ADDR" 100 --deadline-ms 5 --loss-every "$N"
```

The default 100 seconds gives 100,000 planned slots per condition. Both
roles must agree on the settings. Use `--load orders|deltas|images|held`
or `--carrier session|plain` for a subset. The deadline defaults to 2 ms
on loopback and 5 ms elsewhere. The listener suppresses every Nth issued
order's application echo. Both ends know the schedule, so an omitted echo
occupies no reply slot. TCP still delivers the request. This measures
application omissions and does not exercise TCP packet retransmission.

Each end prints one JSON line per condition. After timing, the caller
sends its order results to the listener. Only the caller times replies,
from planned issue to receipt. In `orders`, `scheduled = count + skipped`
and `count = answered + lost`. A slot skipped at a full window or after
a delayed wake is never issued. Only answers past the deadline are
`late`. The first reply counts once, with duplicates reported in
`doubled`. A first reply below the highest sequence seen increments
`out_of_order`. The `rtt_us` ranks cover replies and `scheduled_us` covers
all slots, with `null` for a rank beyond the last answer. Each end counts
its own socket bytes from warm-up through finish, excluding setup and
the report exchange.

Use `loop 2` for a smoke run. Loopback collects both roles' lines, then
prints a recovery record for both faults. Use `recovery` for that record
alone. Normal tests never run the trial.
