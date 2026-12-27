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

| Carrier and load | Median | p99 | p99.9 | Worst | Slowest answer | Skipped | Late | Misses |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Session, orders | 65.4 | 112.0 | 139.2 | 520.1 | 520.1 | 0 | 0 | 0 |
| Session, deltas | 28.0 | 97.6 | 954.4 | Miss | 2,180 | 62 | 1 | 63 |
| Session, images | 50.8 | 143.5 | 271.8 | Miss | 1,823 | 9 | 0 | 9 |
| Session, held | 52.1 | 172.7 | Miss | Miss | 4,589 | 162 | 22 | 184 |
| Plain, orders | 62.2 | 163.9 | Miss | Miss | 7,522 | 123 | 9 | 132 |
| Plain, deltas | 50.7 | Miss | Miss | Miss | 15,090 | 1,039 | 66 | 1,105 |
| Plain, images | 60.5 | 269.1 | Miss | Miss | 5,780 | 234 | 19 | 253 |
| Plain, held | 78.1 | Miss | Miss | Miss | 24,645 | 3,339 | 262 | 3,601 |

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

Those runs used an 84 KiB ceiling. The driver retained one 16 KiB
block and requested a 32 KiB socket send buffer. It accepted a reported
size up to 68 KiB, leaving no separate urgent reservation at the limit.
The [revised budget](#writer-and-reader-controls-after-3652) follows below.
The loop checks time between operations and limits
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

## Wired pair, one order outstanding

The operator ran `fdb057a3` for 100 s per condition on a wired LAN, with
a Mac listening and Linux calling while running three builds. Average ping
was 0.44 ms. Of 100,000 planned slots per row, all issued orders received
answers. No deltas were lost and neither end allocated after warm-up.
The old program counted skipped, unanswered and late together as misses.
With no unanswered orders, subtracting skipped gives the replies over 5 ms.

| Carrier and load | Scheduled p50 (µs) | Skipped | Late | Misses | Slowest answer (ms) | Image MiB/s |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Session, orders | 470 | 1,923 | 7 | 1,930 | 24.5 | — |
| Session, deltas | 380 | 1,610 | 10 | 1,620 | 21.7 | — |
| Session, images | 495 | 1,309 | 7 | 1,316 | 10.4 | 52.7 |
| Session, held | 513 | 1,123 | 2 | 1,125 | 9.1 | 50.5 |
| Plain, orders | 372 | 189 | 0 | 189 | 4.8 | — |
| Plain, deltas | 350 | 1,578 | 1 | 1,579 | 5.1 | — |
| Plain, images | 416 | 3,444 | 6 | 3,450 | 9.3 | 59.3 |
| Plain, held | 420 | 5,139 | 9 | 5,148 | 10.0 | 57.6 |

### Why about 50 MiB/s?

Both carriers allow two image pieces in flight. A piece has to arrive in
full and its credit has to come back before that slot can be reused.

`2 × 16,317 B / 0.00044 s / 1,048,576 B per MiB = 70.7 MiB/s`

That estimate uses ping as a proxy. At the 495 µs median order round trip
during images, the same calculation gives 62.9 MiB/s. Sustaining 52.7 MiB/s
uses one window every 591 µs on average, compared with 525 µs for plain
TCP at 59.3 MiB/s and 32.7 µs for the session on loopback at 952.43 MiB/s.
These are equivalent turnover times derived from throughput. Neither ping
nor an order includes the same work as sending a full piece, consuming it
and returning credit.

The two-piece limit explains the scale of the drop. The 84 KiB writer
budget has no pacing timer and would allow 186 MiB/s at 0.44 ms if used
as a window. The requested socket send buffer was only 32 KiB. These runs
apply the same credit and socket limits to plain TCP, so they cannot
separate socket backpressure from credit waits or establish cable capacity.

### Where the order delay can enter

Session minus plain scheduled medians were 98, 30, 79 and 93 µs in table
order. They include the caller waking to issue the request. The trials ran
successively under changing load, with different skipped slots.

For an isolated order, the listener returns credit as soon as it consumes
the request. The mux selects that control before the ready echo. Each
`Session::prepare` stages one frame, so the driver normally writes 67 bytes
of credit, then 99 bytes of echo. Plain TCP writes one 32-byte reply.
Both session frames can leave in one driver turn. The caller may get them
in one read, two reads or with another poll between them. No extra round
trip is required. The original run did not time those steps.

The optional `--probe` repeats isolated orders with one outstanding and
no loss. It runs credit first, echo first and plain in order. The middle run
returns credit after staging the echo. That changes the order of the
two writes while keeping both frames and copies. The caller measures
planned time to request fill and fill to reply separately. For credit
first it also measures the interval between decoding credit and seeing
the echo, counting replies that required another socket read or an
intervening poll. A poll can return immediately. The listener times
request delivery to echo fill, including the credit write when it goes
first. Intervals overlap and their medians cannot be added.

In three 10 s runs per condition on shared macOS loopback, the listener's
median request-to-fill interval was 6.25–7.42 µs with credit first,
0.67–0.83 µs with echo first and 0.33–0.46 µs for plain TCP. In each
session run the listener wrote 166 bytes per issued order plus 627 bytes
for warm-up and termination. Of 24,472 credit-first replies, 5,947 needed
another read and 1,380 had a poll in between. Median credit-to-echo time
was 0.21–0.29 µs. Neither end allocated during measurement.

This identifies an extra write on the reply path. On loopback its local
cost was a few microseconds. Median planned-to-fill delay varied from
9 to 302 µs across the nine samples as load changed. We cannot assign
the wired gap to copies or wake-ups from those runs. Repeat `--probe`
on the wired pair with the same roles. A long credit-to-echo interval
with frequent polls and a shorter fill-to-echo time after reversing the
writes would implicate separate arrival of the two frames. Compare
planned-to-fill separately to check for scheduling delay.

## Wired pair, up to 16 outstanding orders

On 26 December the operator ran `54259148` with the same roles, two
image blocks of credit and no loss injection. The Linux caller was again
busy. Each row has 100,000 planned slots. Times in µs cover answered
orders only. Late means over 5 ms. Both ends reported zero steady-state
allocations and no order was lost, duplicated or reordered.

| Carrier and load | p50 | p99 | p99.9 | Max | Skipped | Late | Misses | Image MiB/s |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Session, orders | 480 | 1,135 | 3,222 | 48,073 | 671 | 39 | 710 | — |
| Session, deltas | 366 | 1,678 | 3,014 | 15,650 | 384 | 10 | 394 | — |
| Session, images | 492 | 2,702 | 4,787 | 11,430 | 1,010 | 87 | 1,097 | 51.7 |
| Session, held | 472 | 1,979 | 4,545 | 36,252 | 868 | 91 | 959 | 54.7 |
| Plain, orders | 399 | 995 | 3,458 | 21,422 | 614 | 61 | 675 | — |
| Plain, deltas | 337 | 1,098 | 3,529 | 16,698 | 1,200 | 33 | 1,233 | — |
| Plain, images | 468 | 3,053 | 9,263 | 38,059 | 6,501 | 360 | 6,861 | 50.3 |
| Plain, held | 485 | 3,383 | 9,657 | 31,624 | 8,570 | 321 | 8,891 | 47.9 |

During both image loads, the session's p99.9 was about half that of
plain TCP. All eight conditions failed the 99.9% pass mark. With images,
1,010 skipped slots plus 87 late replies gave the session 1,097 misses.
Plain TCP had 6,501 skipped slots and 360 late replies for 6,861 misses.
This run recorded only the combined skip count.

### How each planned slot counts

The caller plans one order per millisecond. The first answer by the
deadline, including one exactly at the deadline, counts as `on_time`.
A later first answer counts as `late`. A sent order without an answer
counts as `lost`, including an intentionally suppressed echo. An order
never issued counts as `skipped`. Each slot contributes once.

The trial now splits `skipped` into two counts.

- `skipped_limit` counts slots blocked by the outstanding order limit
  or a full send queue. If a reply frees a full window, earlier planned
  instants stay skipped. An instant exactly at that reply remains
  eligible if the loop has not already checked it.
- `skipped_loop` counts other slots the loop passed over. When the
  caller wakes late it can issue only the current millisecond's order.
  It never sends a burst to fill earlier gaps. If the window was full
  across a gap, those slots count against the limit first.

Both ends report `orders.misses = skipped + lost + late` and
`orders.pass` for each condition (hgl_std#134, trial on one connection).
At least 99.9% of **all planned slots** must be on time. For 100,000
slots, 100 misses pass and 101 fail. The trial prints every condition
even after a failed mark.

### Proposed image credit setting

Use one block in transmission plus enough whole blocks to cover a credit
round trip, with a minimum of two blocks for the hold and a maximum
of four for the writer budget.

`blocks = clamp(1 + ceil(setup RTT / target block time), 2, 4)`

The default target is 125 µs per 16 KiB block, or 125 MiB/s before
headers. This is a sizing target, independent of the 1 ms loop turn and
the guaranteed drain rate. At 440 µs the calculation asks for five
blocks and selects four, or 65,268 payload bytes. At the observed
51.7 MiB/s the two-block window turned over every 602 µs. Four blocks
at that same turnover would give 103.4 MiB/s. The larger window can
itself change turnover. This estimate awaits a wired comparison.

Before the matrix, both roles check settings on one setup connection.
For automatic sizing with images the caller times nine 32-byte echoes
on its monotonic clock and shares the median, rounded up to µs. The
connection closes before measurement. Both carriers use the same choice
for images and held images throughout the run. The session's mux applies
one initial byte limit to every channel in those conditions. Plain TCP
counts image blocks.

On macOS loopback, two-second checks of all eight conditions selected
two blocks at 53 µs with the default target and four at 76 µs with
`--block-us 1`. The latter suppressed every hundredth echo. Both roles
agreed on credit, byte counts and order outcomes and allocated nothing
after warm-up. Fixed windows of two, three and four passed the old hold
check on both carriers. The producer stopped after two pieces, so those
runs did not exhaust the wider windows.

### Writer and reader controls after #3652

The previous driver could put 68 KiB in the socket and stage another
16 KiB ahead of an ordinary order. Local write completion frees mux
space while TCP may still hold the bytes. The new driver requests
24 KiB on Linux (which doubles the request) and 32 KiB on macOS.
Both carriers reject a reported send buffer over 48 KiB. The session
gives the mux the remaining 36 KiB of the 84 KiB budget (hgl_std#134 §4).

| Ahead of one credited urgent order | Maximum |
| --- | ---: |
| Reported socket buffer | 48 KiB |
| Unwritten suffix of one staged block, including headers | 16 KiB |
| Intervening controls (at most eight, each at most 79 bytes) | 4 KiB allowance |
| Total ahead, leaving 16 KiB for urgent work | 68 KiB |

With prompt service and a guaranteed drain of 4 KiB/ms, this gives
**17 ms to start after admission**. It excludes older orders awaiting
admission, credit waits, stalls and peer processing. The session reserves
one urgent slot for a 32-byte order in each direction. Its 1 ms turnover
is a trial target. Draining 84 KiB at 4 KiB/ms takes 21 ms, so that
rate alone cannot guarantee the target. TCP guarantees neither rate here.

The held reader now retains the full window for one second after warm-up.
The producer stays ready. Only mux byte credit or plain TCP slot credit
stops piece `window + 1`. Orders continue during the hold. A listener
with a stalled write or overdue delta awaiting credit waits for socket
progress or its next protocol or stop deadline.

Scripted tests cover these changes. **All eight wired conditions above
with 16 outstanding orders missed the 99.9% target.** No new measurement
is included. A quiet two-machine comparison remains outstanding.

## Repeat

The default is 16 outstanding orders and automatic image credit. Use
`--block-us N` to change the block time or `--image-window N` to fix the
window at 2, 3 or 4 blocks. Use `--image-window 2` to repeat the second
wired configuration and add `--outstanding 1` for the earlier one.
For image loads the JSON gives `image_window` and `image_credit_bytes`.
Automatic sizing also reports `setup_rtt_us` and `block_us`.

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
and `count = answered + lost`. The pass mark uses
`scheduled = on_time + misses`. The first reply counts once. Duplicates
increment `doubled`. A first reply below the highest sequence seen increments
`out_of_order`. The `rtt_us` ranks cover replies and `scheduled_us` covers
all slots, with `null` for a rank beyond the last answer. Each end counts
its own socket bytes from warm-up through finish, excluding setup and
the report exchange.

For the diagnostic alone use `loop 10 --probe` or run
`listen "$ADDR" 10 --probe` and `dial "$ADDR" 10 --probe` on the pair.
Each role prints three lines. The two session lines differ in
`echo_first`. Only the credit-first caller reports `credit_to_echo_us`,
`another_read` and `polled` observations.

Use `loop 2` for a smoke run. Loopback collects both roles' lines, then
prints a recovery record for both faults. Use `recovery` for that record
alone. Normal tests never run the trial.
