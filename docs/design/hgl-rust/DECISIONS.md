# Measured choices for hgl-rust

[README.md](README.md) records the owner's decisions, including value lifetime and the shared log.
These comparisons inform the design (#3758). They change no engine behaviour.

Run `cargo bench -p hgl_engine --bench decisions` from the repository root for D1–D3.
Each row gives current, macOS and loaded Linux times in ns per publication, copy first in each pair.
`REVISIT` names the decision and case when the current run's chosen path takes over
1.2 times the alternative. The 20% margin is a review aid. Repeat a flagged case before acting.
No time gates a build.

**27 December 2026.** The [bench](../../../runtime/rust/benches/decisions.rs) used Rust 1.100.0
and the median of seven runs after warm-up, alternating order. `idle` means no added work.
`busy` adds CPU workers to the existing load.

| Recorded run | Machine | Starting conditions | Added workers |
|---|---|---|---|
| [macOS](../../../runtime/rust/benches/decisions/macos.txt) `20d27aeea539` | Apple M5 Ultra, 36 cores | 73–78% CPU idle | 18 |
| [Linux, loaded](../../../runtime/rust/benches/decisions/linux-loaded.txt) `e438fdad1878` | AMD Threadripper 9980X, 64 cores, 128 threads | Load average 163 | 64 |

Both Linux passes ran under load (#3758, comment 199413). The 1 MiB results were noisy.
Keep this run when adding a quiet Linux repeat. The 25 December citations identify the study
commits. Their prototypes have no revision in this repository.

## D1. Keep a value past the cycle on one thread

**Copy into each holder and let the writer reuse its buffer.** A window keeping the last book must
still see it after the next update. Sharing with `Rc` saves the holder's copy but makes the writer
allocate a new block. `Rc` is only a local comparison. Shared text still needs an atomic count
([DESIGN §19](DESIGN.md), ruling 170601).

**Revisit copying when it costs over 1.2 times sharing, including the next write** (#3759).
Both machines crossed that line at 4 KiB for four or ten holders, even with a one-byte edit.
For ten holders a full replacement stayed over the line from 256 B on both machines.
For one holder at 4 KiB both favoured copying a one-byte edit. Full replacement reversed the
result only on the Mac. Without added workers, copy vs share took 73.69 vs 54.10 ns on macOS and
51.48 vs 74.95 ns on Linux. At 1 MiB the Mac still flagged full replacement for one holder
while Linux was within 3%. Repeat quietly to locate the single-holder crossover and check
whether four holders still benefit from sharing partial writes at 1 MiB as they did on the Mac.

On 25 December 2026, [memory-types §§3,5,9](memory-types.md) (`7d8c8070f`, 128 cores, load 137–175)
measured 10–11 ns per tick for inline text up to 22 B and 3.8–4.1 ns for longer, already shared text
with a non-atomic count. It left the cost of atomic counts open.

## D2. Keep a value on another thread

**Copy for the adaptor thread and update in place.** An `Arc` can keep a price snapshot alive across
threads. Its readers update the same atomic count, but the next snapshot needs just one new block
however many threads kept the last one.

**Revisit copying when it costs over 1.2 times sharing across threads** (#3759).
Both machines flagged a full 1 MiB replacement for one reader in both passes. Without added
workers, copy vs share took 39.47 vs 20.91 µs on macOS and 296.50 vs 77.64 µs on Linux.
The Mac flagged full replacement at that size for all reader counts and nothing else. With four
Linux readers the full write favoured copying before adding workers and sharing afterwards.
With ten readers and added workers Linux also flagged full 16 B and 64 B writes. Repeat
quietly to check whether those small cases recur and whether sharing wins full 1 MiB writes
for four and ten readers.

### How to read D1 and D2

The reader retains the old bytes before the writer changes one byte, half or all of the value
(`changed` in bytes). Each side replaces its previous holding. Copies reuse equal-sized boxed slices.
A shared partial write uses `make_mut` (copy the entire old block, then patch). A full write builds the
new block directly from the replacement bytes. The bench checks both versions after timing.
These are byte buffers. A compiler can do better for a fixed-size scalar.

D2 uses one thread per reader. Two barriers and a read/write lock per batch separate reads from
the next write. Each of 12 rounds updates 1,024 independent outputs through 256 B, 128 at 4 KiB
and one at 1 MiB. The figures include synchronisation and allocation during the cycles.
Thread creation and initial storage are outside the clock.

## D3. Read through a reference during the cycle

**Copy up to 16 B once into the resolver field and follow the link above that** ([design](DESIGN.md)).
For a bid and ask this lets every reader use the same ordinary field. The engine currently copies
every supported `T: Copy`. The bench isolates the proposed cutoff after selection. Each reader uses
the first eight bytes, directly or via the selected candidate number.

**Revisit the limit if the chosen path costs over 1.2 times the alternative** (#3760).
Both machines favoured the link at 16 B with one reader and the field with ten. Only the Mac
flagged the single reader. Without added workers the field vs link took 0.84 vs 0.50 ns on macOS
and 1.01 vs 0.97 ns on Linux. With ten readers and added workers Linux alone flagged the link
at 32 B (5.78 vs 7.11 ns). Repeat quietly to test both sides of the cutoff and recheck the
576.96 ns Linux link outlier at 16 B with ten readers. Confirm the result in a graph.

On 25 December 2026, [engine-core §5](engine-core.md) and [references §6](references.md)
(`7d8c8070f`, 128 cores, load 226–246) measured the whole resolver. At 1,000 readers it took
6.4–6.6 ns per reader against 6.3–6.5 direct and 10.5–13.8 with each reader resolving.
At one reader it lost, 38.8 against 25.9 ns per cycle. That comparison included selection and watches.

## D4. Deliver the latest quote between processes

Keep the log (README decision 5). A separate overwritten slot could suit a reader that only wants the
latest bid and ask, if copying and checking the slot beats reading a committed frame in place.
The two-process comparison is the second part of #3758.

On 25 December 2026, [shared-memory §§1,7](shared-memory.md) (`986a8f045`, Linux x86, 64 cores,
128 threads, load 42–188) reported a 34 ns median append and 25.9 million 64 B messages/s on tmpfs.
One-way p50/p99 in µs were 0.11/7.65 spinning, 0.12/0.35 spinning with pages reserved and
2.46/1,177 sleeping. The slot was unmeasured.
