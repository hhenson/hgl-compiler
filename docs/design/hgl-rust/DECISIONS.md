# Measured choices for hgl-rust

[README.md](README.md) records the owner's decisions, including value lifetime and the shared log.
These comparisons inform the design (#3758). They change no engine behaviour.

Run `cargo bench -p hgl_engine --bench decisions` from the root. Linux and macOS also run
the [D4 process comparison](#d4-deliver-the-latest-quote-between-processes).

For D1–D3 each row gives ns per publication, copy first. The current result and flag
precede the Mac and three Linux runs
(v2 for D1 and D2, v3 for D3), then the original v1 pairs.
The [bench](../../../runtime/rust/benches/decisions.rs) warms both paths, alternates their order
and reports the median of seven samples each. `pairs` counts how often the chosen path took over
1.2 times the alternative. `REVISIT` requires both a median ratio above 1.2 and at least five
such pairs. `MIXED` means only one condition held. No timing gates a build.

The command ends by naming each entry with a `REVISIT` row in either load (`D1-list` and
`D1-str` apart from `D1`, likewise for D2), how many it had, and the cases that no recorded
run of the same table had flagged on any machine. The v1 runs do not count.

For each load, consider switching where all three runs on that machine reported `REVISIT`
for the same case. A lower median alone can be too close or too variable to justify a change.
The [typed D1 and D2 rows](#typed-lists-and-text-3759) show the current run and three Mac runs.

## Runs on 27 December 2026

Rust 1.100.0. `idle` means no added work. `busy` adds workers to the existing load.

| Recorded run | Machine | Starting conditions | Added workers |
|---|---|---|---|
| [D4 macOS, runs 1–3](../../../runtime/rust/benches/decisions/macos-process.txt) `f9434f4c3010` | Apple M5 Ultra, 36 cores | 93%, 88–90%, 93% CPU idle | 18 |
| [v2/v3 Linux, runs 1–3](../../../runtime/rust/benches/decisions/linux-v2-v3.txt) `a7c0a1e4b9c9` | AMD Threadripper 9980X, 64 cores, 128 threads | Load averages 64.29, 78.02, 90.22 | 64 |
| [v3 macOS, D3](../../../runtime/rust/benches/decisions/macos-d3-v3.txt) `350bdc56ab15` | Apple M5 Ultra, 36 cores | 74–78% CPU idle | 18 |
| [v2 macOS](../../../runtime/rust/benches/decisions/macos-v2.txt) `f7d54d836d3c` | Apple M5 Ultra, 36 cores | 93% CPU idle | 18 |
| [Typed D1 and D2 macOS, runs 1–3](../../../runtime/rust/benches/decisions/macos-typed.txt) `dfac34466178` | Apple M5 Ultra, 36 cores | Load averages 29.71, 32.63, 45.18 | 18 |
| [v1 macOS](../../../runtime/rust/benches/decisions/macos.txt) `20d27aeea539` | Apple M5 Ultra, 36 cores | 73–78% CPU idle | 18 |
| [v1 Linux, loaded](../../../runtime/rust/benches/decisions/linux-loaded.txt) `e438fdad1878` | AMD Threadripper 9980X, 64 cores, 128 threads | Load average 163 | 64 |

The operator ran Linux three times in succession under a 32 GiB cap (#3758, comment 199914).
Load reached 113.11 after run 3. Even `idle` had competing work. Repeat the disputed cases
on quiet Linux. The separate v1 results used the median ratio alone. Both v1 Linux passes
ran under heavy load (163, comment 199413). The 25 December citations identify the study commits.

## D1. Keep a value past the cycle on one thread

**Copy into each holder and let the writer reuse its buffer.** A window keeping the last book
must still see it after the next update. Sharing with `Rc` saves copies but makes the writer
allocate. Revisit copying where sharing wins by the margin above (#3759). Only the byte
comparison uses `Rc`. Shared text needs an atomic count ([DESIGN §19](DESIGN.md), ruling 170601).

**v2 macOS.** Copy through 256 B. At 4 KiB and 1 MiB, switch to sharing for full replacements
and, with four or ten holders, both partial writes (28 cases across both loads). At 4 KiB with
one holder and no added work, copy vs share took 67.94 vs 49.38 ns for replacement but 35.66 vs
51.64 ns for a one-byte edit. With four holders that edit cost 137.47 vs 51.49 ns.

**v2 Linux.** Copy through 64 B for all counts. The 19 repeatable flags break down by holder count.

| Holders | Where to switch to sharing |
|---|---|
| 1 | None. Even for full 1 MiB replacement, copying took only 1.02–1.10 times the sharing time. |
| 4 | Full 4 KiB replacement under both loads. Without added workers also switch for partial 4 KiB writes and full 1 MiB replacement. |
| 10 | Full 256 B replacement and every write at 4 KiB and 1 MiB under both loads. Partial 256 B results varied. |

With ten holders replacing 4 KiB without added workers, copying took 3.57–4.31 times
the sharing time. At 1 MiB with four holders, recheck partial writes and busy full replacements.

**v1 comparison.** Both machines flagged 4 KiB even for one-byte edits with four or ten holders.
One holder replacing 4 KiB favoured sharing on the Mac and copying on Linux (51.48 vs 74.95 ns
without added workers). Both flagged some 8–32 B cases with ten holders using boxed buffers.
None recurred with inline values on either machine.

On 25 December 2026, [memory-types §§3,5,9](memory-types.md) (`7d8c8070f`, 128 cores, load 137–175)
measured 10–11 ns per tick for inline text up to 22 B and 3.8–4.1 ns for longer, already shared text
with a non-atomic count. It left the cost of atomic counts open.

## D2. Keep a value on another thread

**Copy for the adaptor thread and update in place.** Readers sharing a snapshot via `Arc` update
the same atomic count, but the writer needs just one new block however many threads kept the
last one. Revisit copying where sharing wins by the same margin (#3759).

**v2 macOS.** Copy through 4 KiB. Switch to sharing for full 1 MiB replacements at every
reader count and both partial writes at ten readers (ten repeatable flags). One reader replacing
1 MiB took 28.25 vs 15.33 µs without added workers. A half-write with four readers under added
load varied (`MIXED`, `REVISIT`, `MIXED`). No smaller case consistently flagged.

**v2 Linux.** Copy through 256 B and for one-byte edits at 4 KiB. All 11 repeatable flags
for switching to sharing fall into these groups.

| Size | Without added workers | With added workers |
|---|---|---|
| 4 KiB | Full replacement with four or ten readers | None |
| 1 MiB | Full replacement at all counts, half with four or ten, one byte with ten | Full replacement at all counts |

For ten readers replacing 4 KiB, run 1 took 881.41 vs 408.43 ns without added workers and
133.02 vs 146.24 ns with them. Recheck the load effect, single-reader full 4 KiB writes
(flagged twice without added workers) and partial writes before relying on a size alone.

**v1 comparison.** Both machines flagged full 1 MiB replacement with one reader. With four, the
Mac always flagged it while Linux favoured copying before adding workers and sharing afterwards.
With ten readers and added workers Linux alone flagged full 16 B and 64 B writes. Neither
recurred with v2. The v1 ratios included barrier waits and the first release of private reader blocks.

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

### Typed lists and text (#3759)

**Keep the one-cycle rule and existing representations.** Full 1 MiB replacements warrant
testing a new shared block at every holder count on both paths. Smaller writes depend on
how many holders keep the old value and where they run. The operator will measure these
rows on quiet Linux with the same command before we choose a threshold.

The [typed workloads](../../../runtime/rust/benches/decisions/typed.rs) use the same timing
and version checks as v2. Both paths require `Send + Sync`, even on one thread. Sizes and
changes count payload bytes. Each flag tests the cost of copying against atomic sharing.

- `-list` compares the engine's `Vec<i64>` with `Arc<[i64]>`. The writer changes the first
  price, half the history or all of it. A shared partial write uses `Arc::make_mut`.
- `-str` compares a reusable `String` with the engine's long `Str` (`Arc<str>`). The writer
  replaces the last byte, half or all of an ASCII string. It truncates and appends in place
  for `String`. For a partial `Str` write it assembles the prefix and replacement in reusable
  scratch. A full write constructs `Str` directly. Short inline text is outside this comparison.

**macOS.** Counts include each case that flagged in all three runs at a given load.
Rows apply to both loads unless specified. No case through 256 B qualified. Both loads
had competing work.

| Path | 4 KiB | 1 MiB |
|---|---|---|
| D1 list (27) | All writes with 4 or 10 holders. Full with 1 only without added workers. | Full at every count. Both partial writes with 4 or 10. |
| D1 text (25) | Same as list. | Full at every count. Both partial writes with 10. With 4, half without added workers and one byte with them. |
| D2 list (10) | None | Full at every count. Both partial writes with 10. |
| D2 text (7) | None | Full at every count. Half with 10 only without added workers. |

In run 1 without added workers, one local holder replacing a 4 KiB list took 72.76 vs
52.73 ns (copy vs share). Editing one price reversed it to 38.19 vs 55.36 ns. With four
holders that edit took 148.03 vs 56.99 ns. Across threads, one reader replacing 1 MiB of
text took 29.13 vs 16.04 µs, against 13.00 vs 39.46 µs for one byte.

A verification run after adding the table (`793bec10b537`) still flagged every full
1 MiB replacement. With ten D2 list readers the one-price edit failed to repeat under
either load, as did the half-write with added workers. Recheck these partial writes.

The edit method matters. In three preliminary runs (`88d9ed7a078f`), replacing the first half
of a 4 KiB `String` with `replace_range` cost 775–794 ns per publication with one local holder
and no added workers. Replacing the last half by truncating and appending took 54–55 ns.
Only the latter measurements enter the table.

## D3. Read through a reference during the cycle

**Copy up to 16 B once into the resolver field and follow the link above that** ([design](DESIGN.md)).
Revisit this limit where the other path wins by the margin above (#3760). The engine currently
copies every supported `T: Copy`. After selection, v3 writes the whole value or the candidate
number. The two sources, field and index occupy separate 128 B aligned heap slots. Both paths
read the first 8 B for an 8 B value and the first 16 B otherwise. All sizes from 16 B up
share one compiled link loop.

These are the smallest tested sizes from which the link had a lower median at every
tested size, in all three runs under both loads. The table shows the direction of the
difference. The flags below also account for its size and consistency within each run.

| Machine | 1 reader | 4 readers | 10 readers |
|---|---|---|---|
| macOS | 16 B | 32 B | 256 B |
| Linux | 8 B | 64 B | 256 B |

**v3 macOS.** All three runs flagged copying 8 and 16 B with one reader and no added work.
Field vs link took 0.88 vs 0.73 ns and 0.91 vs 0.73 ns respectively. Neither flagged with added workers.
At 32 B with ten readers and added workers the link flagged once (4.60 vs 6.11 ns), then
gave `MIXED`, then no flag. Only the single idle reader warrants testing an earlier switch.

**v3 Linux.** Keep the proposed 16 B cutoff pending a quiet repeat. No case flagged in all
three runs. At 16 B with one reader the link was faster, but only one run per load flagged
copying. With ten readers and no added workers the field won twice, then took 6.75 vs 6.63 ns.
Under added load the third run took 38.69 vs 7.28 ns but only four pairs cleared the margin.
At 32 B the field won all three runs with four readers under both loads and with ten readers
without added work. Recheck 32–64 B with multiple readers on both machines and include
selection and watches in a graph before moving the cutoff.

**Control for the superseded v2 Mac result.** In v2 the idle link took 5.44 ns at 8 B with
one reader and 4.53 with four. At 16 vs 32 B it took 4.15 vs 0.90 ns with one reader.
The generated code differed despite equal read widths. At 16 B it reloaded the index and
destination together from the stack. At 32 B it loaded them separately. The original heap
addresses are unknown.

In a separate one-reader probe, moving both sources from offsets 16 and 48 within the index
line to offsets 128 and 256 left the 8 B link at 3.98 ns in both layouts (median of 15 batches
of 200,000). Removing `black_box` on the write destination alone gave 0.72 and 0.71 ns.
The probe shows sensitivity to the timing code even with separate lines. In v3 both writers
store directly and each reader still sees an opaque slot. The idle 8 B link now takes 0.73 ns
with one reader and 2.18 with four. At 16 vs 32 B it takes 0.73 vs 0.70 ns with one reader,
2.21 vs 2.22 with four and 5.25 vs 4.91 with ten. Discard the v2 no-flag conclusion for D3.

**v1 comparison.** The link used a local index and readers took only eight bytes. Both machines
favoured the link at 8 and 16 B with one reader. Only the Mac flagged those cases without added
work (0.74 vs 0.51 ns and 0.84 vs 0.50 ns). At 16 B with ten readers both favoured the field.
Linux alone flagged the link at 32 B with ten readers and added workers.

On 25 December 2026, [engine-core §5](engine-core.md) and [references §6](references.md)
(`7d8c8070f`, 128 cores, load 226–246) measured the whole resolver. At 1,000 readers it took
6.4–6.6 ns per reader against 6.3–6.5 direct and 10.5–13.8 with each reader resolving.
At one reader it lost, 38.8 against 25.9 ns per cycle. That comparison included selection and watches.

## D4. Deliver the latest quote between processes

**Keep the log** ([README decision 5](README.md)). A reader can use a committed quote in
place and catch up after a pause. A display that needs just the latest bid and ask could use
one overwritten slot. Each reader must copy it and retry if the writer changed the version.
An update can disappear between reads.

**macOS.** The 16 B bid and ask never flagged. With one reader and no added workers,
the log p50 was 83 ns and the slot 83–84 ns. All three recorded runs flagged the log at
8 B with ten readers and 32 B with four or ten readers without added workers. A fourth
check repeated both 32 B flags but missed the margin at 8 B (334 vs 292 ns). At 32 B with
ten readers the log p50 was 375–417 ns against 292 ns for the slot. With added workers,
the slot skipped 23, 66 and 1 of 60,000 deliveries respectively. No busy flag repeated
across all runs. Check those small sizes on Linux and with bursty quotes before adding
a latest-only path (#3787). The smallest gaps approach one clock tick (about 42 ns).

Linux: to be measured on a quiet server.

The [bench](../../../runtime/rust/benches/decisions/process.rs) uses the prototype's single
writer, commit word and spinning readers (`3e6df8586`). It touches the mapped pages before
timing. No segment changes, sleeping or recovery. One process sends to 1, 4 or 10 others.
The first word carries the send time and the last the sequence where it fits. The log reader
uses those words directly. The slot reader copies every word atomically and checks the version.

Each path sends 2,200 records at least 50 µs apart, or 220 at 500 µs for 1 MiB.
Discard the first 200 or 20 respectively. Report ns from send to validated read.
Take the middle reader by p50 (upper middle for four), then the middle of three trials
by p50, keeping its p99. `skipped` sums missed slot updates across all readers and trials.
The log must deliver every sequence in order.

Each pair counts as a slot win if the log p50 exceeds 1.2 times the slot p50 and the slot
p99 is no higher. Alternate which path runs first. `REVISIT` requires at least two wins out of three,
the same advantage in the reported figures and no skips. The current result precedes three
recorded Mac runs in the same column order.

On 25 December 2026, [shared-memory §§1,7](shared-memory.md) (`986a8f045`, Linux x86, 64 cores,
128 threads, load 42–188) reported a 34 ns median append and 25.9 million 64 B messages/s on tmpfs.
One-way p50/p99 in µs were 0.11/7.65 spinning, 0.12/0.35 spinning with pages reserved and
2.46/1,177 sleeping. The slot was unmeasured.

## Bounded storage (#3797)

Run `cargo test -p hgl_engine --test counts bounded_ -- --nocapture`.
The counts below compare the same tests before and after the change.

| Workload | Before | After |
|---|---:|---:|
| 1,000 timer requests, peak hints including replay | 1,001 | 2 |
| Instance lookups on the final `next` after cancellation | 1,000 | 0 |
| Growth after the first cycle | 25 allocations, 67,388 B | 0 |
| First cycle of one map member, 1 scalar arm | 2,292 B | 2,332 B |
| First cycle of one map member, 100 equal scalar arms | 12,588 B | 2,332 B |
| Visiting the other 99 arms | 495 allocations, 31,680 B | 0 |

**Timers (CAP-4, CRUN-4).** Replay sets the wake to `3000 - T` at T = 1 through 1,000
and clears it at 1,001. In the implementation measured here, each timer kept a stable entry
number, unlinking took constant time, and adding or removing a distinct deadline repaired
the indexed heap in logarithmic time. See [the current deadline tree](DESIGN.md#8-waking-and-the-cycle)
for retirement since #3824.

On a warm return with 28 clustered start deadlines, the first replacement left a deleted
bucket and grew the time index once (544 B). Reserving that index for both start and
first-walk insertions reduced return allocations to zero (`branches::clustered_alarms_on_return`).

**Switches (CTRL-2, CTRL-13).** Each arm contains one counter. Bytes include the whole
cycle's retained storage, excluding the plan. A switch copies its scalar result and stops
the old arm before the next starts. Reuse one frame sized for the largest arm and run
initializers on every entry. This avoids a four-slot slab and an image per visited arm.
Nested hosts still save their own buffers by arm because their typed offsets differ.
