# A local carrier for two processes (#3548)

This prototype carries opaque blocks below `link` and `mux` (hgl_std#134 §4).
Use one `Launch` per budget slot. Before the graph starts, `connect` tries
one trusted direct child with a fresh generation. The child checks the
inherited object and answers on its private socket. Failure selects the
caller's TCP dial before link admission. Never replay after a live failure.

* **Scope.** The launch supplies identity, permission and locality. No
  discovery or unrelated peers. Reserve stdin and stdout for the two
  descriptors. Neither process may pass them or the mapping on. Linux
  preallocates a size-sealed memfd. macOS fills an unlinked file and needs
  both programs to keep its size fixed. The bytes remain untrusted.
* **Space.** Two rings in 165,504 bytes before page rounding. Each holds
  four 16 KiB blocks and a fifth available to control. On full, retain the
  unsent bytes upstream and try other peers. Retire on link close. Keep
  even a failed launch charged until `reap` observes that child's exit.
  Never use a pid check, silence or a kill request to reclaim a slot.
* **Read.** A private cursor selects the slot. Only its next commit counts
  as input. Copy atomic words into private storage, check generation and
  sequence again and acknowledge. Decode and validate only the returned
  slice. A peer can send arbitrary bytes. No borrowed view, replay log or
  sharing a body among readers.
* **Wait.** After an empty read, `arm` drains stale hints, sets the flag
  and checks again. Poll the returned descriptor with the link deadline.
  In the sequentially consistent order, either the check sees publication
  or the writer's exchange sees the flag. A wake remains readable until
  drained. Death between commit and wake gives EOF. Report a break or run
  the ordinary link timer. Only fresh reads and successful sends move the
  respective silence clocks.

## Trial

Run from the repository root, one command at a time.

```sh
cargo test -j1 -p hgl_net_shm -- --test-threads=1
cargo run -j1 --release -p hgl_net_shm --example trial -- check
cargo run -j1 --release -p hgl_net_shm --example trial -- measure
```

The model checks two publications, an optional stale hint and writer
death at each step. All 13,634 schedules finish by step 23. Removing
the recheck or notification leaves a sleeping reader. Unit tests stop
at each payload word and length store, including reuse, and drive a real
link on virtual time. The opt-in process check stalls and kills a reader
beside a working peer, then forces a generation mismatch and uses TCP.

macOS arm64, release, three runs of 1,000 echoes after 100 warmups per
condition. Each column gives the median of the three runs, except the
range of their medians. Times in µs. One request outstanding. TCP uses
loopback with Nagle disabled. Pipes use one anonymous pipe each way.

| Carrier | Bytes | Reader | RTT p50 | p50 range | RTT p99 | Send p50 | CPU ms/MiB |
|---|---:|---|---:|---:|---:|---:|---:|
| shm | 32 | busy | 0.750 | 0.208–1.125 | 0.917 | 0.292 | 25.969 |
| tcp | 32 | busy | 44.500 | 43.708–45.708 | 84.042 | 2.083 | 1452.360 |
| pipe | 32 | busy | 3.375 | 0.917–3.833 | 163.334 | 1.000 | 278.233 |
| shm | 32 | idle | 19.000 | 10.083–577.875 | 928.667 | 7.416 | 730.759 |
| tcp | 32 | idle | 93.584 | 28.083–681.084 | 837.375 | 13.834 | 2263.777 |
| pipe | 32 | idle | 17.500 | 11.583–1198.625 | 807.166 | 4.167 | 691.028 |
| shm | 16384 | busy | 4.875 | 1.750–5.042 | 13.125 | 1.125 | 0.336 |
| tcp | 16384 | busy | 53.083 | 45.041–53.917 | 103.750 | 4.709 | 3.361 |
| pipe | 16384 | busy | 25.792 | 17.333–936.417 | 1077.125 | 2.875 | 2.916 |
| shm | 16384 | idle | 21.542 | 15.208–1020.000 | 220.750 | 9.208 | 1.612 |
| tcp | 16384 | idle | 86.875 | 47.666–748.958 | 331.125 | 18.792 | 4.175 |
| pipe | 16384 | idle | 37.958 | 17.708–63.167 | 326.167 | 4.958 | 1.857 |

The caller spins for the reply. Busy readers spin too. For idle trials
the caller requests a 250 µs sleep before starting the timer. Readers
block on input. The shared reader entered poll for all 6,000 idle echoes.
CPU sums user and system time of both processes over both payloads,
including checks and pacing overhead. Round trips hide queueing.

Shared memory won both busy sizes. Waking added 7.124 and 8.083 µs to
median shared send time and 18.250 and 16.667 µs to median round trip
(32 bytes and 16 KiB). These differences include scheduling. The idle
ranges overlap widely. No stable idle winner or Linux figures yet.
