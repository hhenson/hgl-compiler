# A local carrier for two processes (#3548)

This prototype carries opaque blocks below `link` and `mux` (hgl_std#134 §4).
Use one `Launch` per budget slot. Before the graph starts, `connect` tries
one trusted direct child with a fresh generation. The child checks the
inherited object and answers on its private socket. If the first claim
fails, the child shuts down that socket so the parent can select TCP
without waiting for child exit. Never replay after a live failure.

* **Scope.** The launch supplies identity, permission and locality. No
  discovery or unrelated peers. Reserve stdin and stdout for the two
  descriptors. Each fresh child can claim them once, even if the first
  endpoint is dropped. Neither process may pass them or the mapping on.
  Linux preallocates a size-sealed memfd. macOS fills an unlinked file and needs
  both programs to keep its size fixed. The bytes remain untrusted.
* **Space.** Two rings in 165,504 bytes before page rounding. Each holds
  four 16 KiB blocks and a fifth available to control. On full, retain the
  unsent bytes upstream and try other peers. Retire on link close. Keep
  even a failed launch charged until `reap` or `wait` observes that child's exit.
  Never use a pid check, silence or a kill request to reclaim a slot.
* **Read.** A private cursor selects the slot. Only its next commit counts
  as input. Copy atomic words into private storage, check generation and
  sequence again and acknowledge. Decode and validate only the returned
  slice. A peer can send arbitrary bytes. No borrowed view, replay log or
  sharing a body among readers.
* **Wait.** Use `arm` for input alone. With a held block, use
  `arm_for_space` with its control flag for input **or** space. Both
  drain stale hints, set interest and recheck before returning a descriptor
  to poll with the link deadline. Retry both directions on a wake or
  `None`. A release can leave only the reserved slot free.
* **Ordering.** In the sequentially consistent order, either the recheck
  sees the commit or release, or the peer sees the interest and wakes
  the waiter. Death before wake gives EOF. Only fresh reads and successful
  sends move the silence clocks. Layout version 2 refuses older peers
  because they cannot wake a writer.

## Trial

Run from the repository root, one command at a time.

```sh
cargo test -j1 -p hgl_net_shm -- --test-threads=1
cargo run -j1 --release -p hgl_net_shm --example trial -- check
cargo run -j1 --release -p hgl_net_shm --example trial -- measure
```

The model checks two publications, an optional stale hint and writer
death at each step. All 13,634 schedules finish by step 23. A bulk
writer waiting for two releases finishes in 2,698 schedules through
step 17. Both models catch a missing recheck or wake. Unit tests stop
at each payload word and length store, including reuse, and drive a real
link on virtual time. The process check refuses duplicate inheritance
while held and after drop. It reuses a reaped slot, kills a parked
reader and forces a generation mismatch. The refusing child echoes over
TCP while its mapping stays charged until exit.

macOS arm64, release, three runs of 1,000 echoes after 100 warmups per
condition. Each column gives the median of the three runs, except the
range of their medians. Times in µs. One request outstanding. TCP uses
loopback with Nagle disabled. Pipes use one anonymous pipe each way.

| Carrier | Bytes | Reader | RTT p50 | p50 range | RTT p99 | Send p50 | CPU ms/MiB |
|---|---:|---|---:|---:|---:|---:|---:|
| shm | 32 | busy | 0.750 | 0.208–1.000 | 1.000 | 0.208 | 28.312 |
| tcp | 32 | busy | 40.833 | 23.416–41.084 | 77.167 | 1.708 | 1270.546 |
| pipe | 32 | busy | 3.083 | 0.875–4.500 | 53.500 | 1.000 | 164.921 |
| shm | 32 | idle | 20.084 | 14.875–54.875 | 154.792 | 7.584 | 893.633 |
| tcp | 32 | idle | 83.334 | 46.666–97.583 | 140.041 | 17.334 | 2160.820 |
| pipe | 32 | idle | 63.334 | 17.834–91.208 | 1957.917 | 4.333 | 3379.413 |
| shm | 16384 | busy | 4.625 | 1.833–5.375 | 6.084 | 1.000 | 0.316 |
| tcp | 16384 | busy | 33.958 | 32.041–37.833 | 97.916 | 3.375 | 2.314 |
| pipe | 16384 | busy | 13.333 | 5.833–23.541 | 459.917 | 0.917 | 0.902 |
| shm | 16384 | idle | 26.000 | 18.958–45.459 | 819.542 | 8.417 | 2.757 |
| tcp | 16384 | idle | 94.750 | 79.667–120.584 | 195.167 | 22.625 | 4.891 |
| pipe | 16384 | idle | 23.500 | 23.375–27.833 | 91.666 | 5.333 | 1.569 |

The caller spins for the reply. Busy readers spin too. For idle trials
the caller requests a 250 µs sleep before starting the timer. Readers
block on input. The shared reader entered poll for all 6,000 idle echoes.
CPU sums user and system time of both processes over both payloads,
including checks and pacing overhead. Round trips hide queueing.

Shared memory won both busy sizes. Waking added 7.376 and 7.417 µs to
median shared send time and 19.334 and 21.375 µs to median round trip
(32 bytes and 16 KiB). These differences include scheduling. The shared and pipe
idle ranges overlap at both sizes. These figures cover macOS only.
