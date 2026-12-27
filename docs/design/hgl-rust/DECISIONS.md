# Measured choices for hgl-rust

[README.md](README.md) records the owner's decisions, including value lifetime and the shared log.
These comparisons inform the design (#3758). They change no engine behaviour.

Run `cargo bench -p hgl_engine --bench decisions` from the repository root for D1–D3.
Each row gives current and [recorded](../../../runtime/rust/benches/decisions/macos.txt) nanoseconds
per publication, copy first. `REVISIT` names the decision and case when the chosen path takes over
1.2 times the alternative. The 20% margin is a review aid. Repeat a flagged case before acting.
No time gates a build.

**27 December 2026**, macOS, Apple M5 Ultra (36 cores), Rust 1.100.0, [bench](../../../runtime/rust/benches/decisions.rs)
at `20d27aeea539`. Median of seven after warm-up, alternating order. `idle` means no added work
(73–78% CPU idle just before the run on a shared machine). `busy` adds 18 CPU workers, half the available
parallelism rounded up. The earlier results below cite the commits that recorded the studies.
Their prototypes have no revision in this repository.

## D1. Keep a value past the cycle on one thread

**Copy into each holder and let the writer reuse its buffer.** A window keeping the last book must
still see it after the next update. Sharing with `Rc` saves the holder's copy but makes the writer
allocate a new block. `Rc` is only a local comparison. Shared text still needs an atomic count
([DESIGN §19](DESIGN.md), ruling 170601).

**Revisit copying when it costs over 1.2 times sharing, including the next write** (#3759).
With one holder, full replacement crossed that line at 4 KiB and stayed over it at 1 MiB
under both loads. A partial write never did. At 4 KiB idle, copy vs share took 73.69 vs 54.10 ns
for replacement and 38.11 vs 57.24 ns for a one-byte edit. With four or ten holders, even partial
writes crossed at 4 KiB. For ten holders a full replacement stayed over the line from 256 B.
Smaller sizes varied. All three writes crossed at 32 B and none at 64 B.

On 25 December 2026, [memory-types §§3,5,9](memory-types.md) (`7d8c8070f`, 128 cores, load 137–175)
measured 10–11 ns per tick for inline text up to 22 B and 3.8–4.1 ns for longer, already shared text
with a non-atomic count. It left the cost of atomic counts open.

## D2. Keep a value on another thread

**Copy for the adaptor thread and update in place.** An `Arc` can keep a price snapshot alive across
threads. Its readers update the same atomic count, but the next snapshot needs just one new block
however many threads kept the last one.

**Revisit copying when it costs over 1.2 times sharing across threads** (#3759).
Only full replacements at 1 MiB crossed that line in the recorded run, for all reader counts
under both loads. For one reader, copy vs share took 39.47 vs 20.91 µs idle and 48.44 vs 25.87 µs
busy. With a one-byte change, idle times were 18.59 vs 35.82 µs. A repeat also flagged one busy
half-write case. Check on the deployment machine.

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
With one reader at 16 B the field lost, 0.84 vs 0.50 ns idle and 0.91 vs 0.63 ns busy.
With ten at 16 B it won narrowly, 3.69 vs 4.22 ns idle. Check the single-reader case in a graph
before changing the cutoff.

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
