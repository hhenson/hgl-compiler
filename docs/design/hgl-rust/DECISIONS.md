# Measured choices for hgl-rust

[README.md](README.md) records the owner's decisions, including value lifetime and the shared log.
These comparisons inform the design (#3758). They change no engine behaviour.

Run `cargo bench -p hgl_engine --bench decisions` from the root for D1–D3. Each row gives ns per
publication, copy first. The current result and flag precede the recorded v2 and original v1 pairs.
The [bench](../../../runtime/rust/benches/decisions.rs) warms both paths, alternates their order
and reports the median of seven samples each. `pairs` counts how often the chosen path took over
1.2 times the alternative. `REVISIT` requires both a median ratio above 1.2 and at least five
such pairs. `MIXED` means only one condition held. No timing gates a build.

## Runs on 27 December 2026

Rust 1.100.0. `idle` means no added work. `busy` adds workers to the existing load.

| Recorded run | Machine | Starting conditions | Added workers |
|---|---|---|---|
| [v2 macOS](../../../runtime/rust/benches/decisions/macos-v2.txt) `f7d54d836d3c` | Apple M5 Ultra, 36 cores | 93% CPU idle | 18 |
| [v1 macOS](../../../runtime/rust/benches/decisions/macos.txt) `20d27aeea539` | Apple M5 Ultra, 36 cores | 73–78% CPU idle | 18 |
| [v1 Linux, loaded](../../../runtime/rust/benches/decisions/linux-loaded.txt) `e438fdad1878` | AMD Threadripper 9980X, 64 cores, 128 threads | Load average 163 | 64 |

Both v1 Linux passes ran under load (#3758, comment 199413). The 1 MiB results were noisy.
Compare machines within v1 only. It flagged on the median ratio alone. Keep both originals
when adding a quiet Linux v2 repeat. The 25 December citations identify the study commits.

## D1. Keep a value past the cycle on one thread

**Copy into each holder and let the writer reuse its buffer.** A window keeping the last book
must still see it after the next update. Sharing with `Rc` saves copies but makes the writer
allocate. Revisit copying where sharing wins by the margin above (#3759). D1 times only
non-atomic sharing. Shared text needs an atomic count ([DESIGN §19](DESIGN.md), ruling 170601).

**v2 macOS.** All three runs flagged the same 28 cases across both loads. At 4 KiB and 1 MiB,
sharing won full replacements and, with four or ten holders, both partial writes. At 4 KiB with
one holder and no added work, copy vs share took 67.94 vs 49.38 ns for replacement but 35.66 vs
51.64 ns for a one-byte edit. With four holders that edit cost 137.47 vs 51.49 ns.

**v1 comparison.** Both machines flagged 4 KiB even for one-byte edits with four or ten holders.
One holder replacing 4 KiB favoured sharing on the Mac and copying on Linux (51.48 vs 74.95 ns
without added workers). Both flagged some 8–32 B cases with ten holders using boxed buffers.
None recurred with inline values on the Mac. Repeat quietly on Linux to check small values and
locate the single-holder crossover.

On 25 December 2026, [memory-types §§3,5,9](memory-types.md) (`7d8c8070f`, 128 cores, load 137–175)
measured 10–11 ns per tick for inline text up to 22 B and 3.8–4.1 ns for longer, already shared text
with a non-atomic count. It left the cost of atomic counts open.

## D2. Keep a value on another thread

**Copy for the adaptor thread and update in place.** Readers sharing a snapshot via `Arc` update
the same atomic count, but the writer needs just one new block however many threads kept the
last one. Revisit copying where sharing wins by the same margin (#3759).

**v2 macOS.** The same ten cases flagged in three runs. With both loads, they were full 1 MiB
replacements at every reader count and both partial writes at ten readers. One reader replacing
1 MiB took 28.25 vs 15.33 µs without added workers. A half-write with four readers under added
load varied (`MIXED`, `REVISIT`, `MIXED`). No smaller case consistently flagged.

**v1 comparison.** Both machines flagged full 1 MiB replacement with one reader. With four, the
Mac always flagged it while Linux favoured copying before adding workers and sharing afterwards.
With ten readers and added workers Linux alone flagged full 16 B and 64 B writes. Repeat quietly
on Linux with v2 to check these cases and the partial writes at 1 MiB. The v1 ratios included
barrier waits and the first release of private reader blocks.

### What v2 times in D1 and D2

Holders retain the old bytes before the next write changes one byte, half or all of the value
(`changed` in bytes). Copies use fixed-size inline arrays through 256 B and reuse boxed buffers
at 4 KiB and 1 MiB. Shared partial writes use `make_mut` (clone the old block, then patch).
Full writes allocate directly from the replacement. The bench checks both versions after timing.

D2 starts each reader with a clone of the published batch and discards the first round.
It adds the longest reader's copy or clone time to the writer's update time, excluding lock
acquisition and barrier waits. Each sample takes the median of 31 such rounds divided by
the batch size (1,024 outputs through 256 B, 128 at 4 KiB, one at 1 MiB). Scheduling can
still interrupt timed work. This estimates work on the critical path, excluding delivery latency.

## D3. Read through a reference during the cycle

**Copy up to 16 B once into the resolver field and follow the link above that** ([design](DESIGN.md)).
Revisit this limit where the other path wins by the margin above (#3760). The engine currently
copies every supported `T: Copy`. After selection, v2 writes either the value or the candidate
number into a heap slot. Each reader uses all of an 8 B value or a 16 B bid and ask. For larger
records it reads just the first 16 B.

**v2 macOS.** No flag in three runs. With one reader and no added work, field vs link took
1.43 vs 5.44 ns at 8 B and 1.30 vs 4.15 ns at 16 B. The link dropped to 0.90 ns at 32 B.
Check these differences in a graph before changing the cutoff.

**v1 comparison.** The link used a local index and readers took only eight bytes. Both machines
favoured the link at 8 and 16 B with one reader. Only the Mac flagged those cases without added
work (0.74 vs 0.51 ns and 0.84 vs 0.50 ns). At 16 B with ten readers both favoured the field.
Linux alone flagged the link at 32 B with ten readers and added workers. Repeat quietly with
equivalent slots to check the single-reader reversal and the 16–32 B boundary at ten readers.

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
