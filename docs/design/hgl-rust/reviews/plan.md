# Review: plan (is the hgl-rust plan small, ordered, provable; what is missing to "every case passes")

Status: complete (25 minutes; census by keyword only, nothing built or run). Read: hgl-compiler#2929 (body, comments
168003, 168055, 168177, 168463, 168490), README decisions 1-14, engine-core.md. Nothing built.

## Findings (first pass, before the census)

**P1-1. R1 as planned is not the engine of the study; it is rebuilt at slice 4.** 168003 section 3: "one struct for each
graph, one field for each node, in wire order. Calls are direct ... a wake flag for each node ... No `dyn`, no `static`, no
`unsafe` ... Linking pieces at start comes with sub-graphs (slice 4)". engine-core.md sections 0-5: plan + block + Sched,
`Entry { eval: fn(..) }` per node, due bitset by rank, `Off<T>`, about 150 lines of `unsafe`, templates. These are two
engines. Owner decisions 6 (pieces assembled at start) and 12 (references from the start) are both put off to slice 4 by
the plan. Mend: R1 builds the study's spine (plan, block, due set, entry table, instance header, designation read) and its
hand-written test holds a scalar chain, one `map` child and one designation; the emitter of R2 targets that from its first
line. Merged direct calls stay the optimisation they were agreed to be.

**P1-2. The plan ends at slice 7 "native adaptors"; the goal is "every conformance case of core and std".** No slice holds:
core's native operations in Rust (text, dates, zoned times, tenors, formatting: `hgl/native` is 10 files of C++ today, the
value crate is `i64`/`f64` only), `capture` and failures, feedbacks, the store, sources, `ref`, real time, `hgl build`,
`run` and `prepare` for the target, the std natives (bytes, sockets) in Rust, and the harness that runs each pack on both
targets and counts. Mend: the slice list below.

**P2-1. Rank inside a level is decided twice.** Decision 10 (first failure in evaluation order, same on every target) needs
one order on both targets. engine-core "7 a) order of wiring, the same on hgraph" is an assumption: hgraph ranks in its own
builder. Smallest program: two nodes of one level that both fail in one cycle. Mend: shared lowering writes the rank into
the Graph IR; both emitters obey it; the C++ move is one PR of its own (it may change the C++). Before R2.

**P2-2. Natives in Rust have no slice and no format.** Core declares its natives in `hgl/native/*.hgl` (10 files) and the
compiler's `runtime/hgraph` implements them; std carries its own C++ in `native/hgraph/std/` (file, line reader, socket,
TCP client, text) with three C++ tests. Census of core's accepted cases (249 files): `str` in 114, `list<` in 98, structs
in 67, `dict<` in 50, dates in 27. With a value crate of `i64` and `f64` the count of passing cases stays near zero until
slice 3. Mend: a natives line from day one (below, D), proved without the engine by running one operand table through the
C++ function and the Rust one; and the `prepare` form of `native/hgl-rust/` settled before std (slice 7a).

**P2-3. `yield` as an `async` body does not fit the engine's storage rules (suspected, not run).** 168055: "an `async`
body in safe, stable Rust did it by hand"; engine-core invariant 5: "Stored types ... hold offsets and handles, never a
reference", section 6: "every state and output type has a field table" (checkpoint). A future is an opaque type with no
field table, cannot be named for `Layout::place::<T>()` except by inference, and cannot borrow `Cx` across a `yield`.
Mend: experiment S0 (SOURCE-1 `counter` inside the block of bench/rt, with `stop` reading the count and a restore from a
field table) before slice 3; if it fails, the state-machine pass goes into lowering.

**P2-4. "Compared cycle by cycle" has no tool.** Cases assert recorded outputs; that proves only what a case's author
wrote down. Decision 3 asks for the same program on both, compared by cycle. Mend: slice H1, a canonical per-cycle record
of every graph-level output of an `eval` (time, value or delta text by core's formatting rule), written by both targets,
and a differ; the base line files come from hgraph and are not edited by hand.

**P2-5. No count of progress.** "Rust refuses `Typed` with a normal 'not written' report" gives no ratchet. Mend: a
checked-in list per pack: case, state on hgl-rust (pass / not written / fails), the count may only rise; a refusal is told
from a failure by its code. Part of R4.

**P2-6. The freeze of `nodes.rs`, `calls.rs`, `expressions.rs`, `statements.rs` "while N1 to N4 are open" has no end.**
Slices 2 to 5 move decisions out of the same files, so the freeze lasts the whole N line, while decision 2 says work on
hgraph goes on (`nodes.rs`: 63 commits in 14 days). Mend: a standing rule: a fix in a frozen file stacks on the open N
pull request's head and is landed with it; the N author is the owner of those four files until slice 5 ends.

**P2-7. Slice 6 "services" is one slice.** libhglrt grew 14.6k to 27.3k lines for it on hgraph. It is at least five:
feedback; channels inside one graph; service implementations and their order; the bounded queue and wake from outside;
processes that exchange messages. Split below.

**P2-8. Real time is first run in slice 6/7.** Decision 3 (lowest latency per event) is the aim and is measured last. Mend:
the loop's one waiting place is an interface of R1 (simulated clock is its first user), and slice L1 (real clock, proactor
timers, one hand-written TCP echo node from rt-proto) runs beside slice 2, with the event-to-result measurement.

**P3-1.** The engine's own `replay` and `record` (R1 shortcut) hide differences until slice 3; keep one case that runs
both forms when slice 3 lands, then delete the engine's.
**P3-2.** No measurement is named after slice 1. Each slice below names one.

## The missing part: slices from today to "every case of core and std passes on hgl-rust"

Packs today: core 94 accepted language files, 100 runtime, 55 core_conformance (2,785 test and assert lines), 150
rejected (no target); std 9 test files (2 live). "Both" = the same cases by `hgl test` on hgraph and hgl-rust, the
per-cycle record of H1 equal, the case list of H1 only rising. Lanes, one author each: **A** lowering (owns the four
frozen files), **B** engine, **C** emitter, CLI and harness, **D** natives and real time. PR counts are estimates.

| Id | Content | Needs | Proof on both targets | Measurement | PRs | Lane |
| --- | --- | --- | --- | --- | --- | --- |
| H0 | Benchmark set of compiled programs (design/baseline: scalar, structs, keyed, windows, desk) in the repository | - | Runs on hgraph; outputs kept | hgraph: ns a node, a key, a `switch` flip, a sample | 2 | C |
| H1 | Per-cycle record of an `eval` and a differ; case list per pack with state per target; `hgl_targets` selects | - | hgraph writes the base line | Cases: pass, not written, fail | 2 | C |
| V1 | Value crate, `i64` and `f64` (#2941) | - | Operand table through C++ and Rust, equal | ns a call | 1 | D |
| K1 | Rank written by shared lowering (P2-1) | - | Two failures in one level: same node named | - | 2 | A |
| N0, E0, S0 | Experiments, not landed: places (N0); hooks, watch, window, feedback in bench/rt (E0); `yield` in a block (S0) | - | Pass rules as written in each finding | E0: `unsafe` lines, ns | 0 | A, B, B |
| 1N | N1, N2, N3, N4a, N4b, N5 as planned | K1 | C++ byte for byte; `compare-emit.sh` 0 | `Typed` forms left | 6 | A |
| 1R | R1 spine with hand-written chain, `map` child, designation (P1-1); R2; R3; R4 | V1, E0; R2: 1N | 3 scalar cases, same wrong cycle named | Chain of 1 and 100: ns a node, both | 5 | B, C |
| D1-D6 | Core natives in Rust, by family: text; formatting and output; dates, durations; zoned times; tenors, weekdays; lists, key sets | V1, N4a list | Operand tables equal to C++; then their cases | Natives provided of the list; ns a call | 6 | D |
| 2a | Value functions, lifted calls, enums, ordering | 1N, 1R | Cases of core written in HGL (`>`) | Cases | 3 | A, C |
| 2b | `state`, timers, alarms, tagged wakes (33 and 39 files) | 2a | Withdrawn wake makes no cycle; record equal | ns a timer; idle cycles 0 | 4 | A, B, C |
| 2c | `T?`, results, failures, `capture` (19 files) | 2a | First failure: same node, file, line, cycle | - | 2 | B, C |
| 3a | Structs, tuples, `list<V, N>`: paths, child stamps | 2a | Delta text equal each cycle | ns a field tick | 4 | A, B, C |
| 3b | `dict`, `set`, `list<V>`: slot table, net delta, late erase | 3a | Remove and restore wakes nobody; deltas equal | ns a key write against H0 | 5 | A, B, C |
| 3c | Sources, `yield` | S0, 3a | SOURCE cases; `stop` reads state | - | 3 | A, B, C |
| 3d | The store; core's `replay` and `record` in HGL replace the engine's | 3b, 3c | One case under both forms, then the old one deleted | - | 2 | C |
| 3e | Proof for decision 11: one new scalar type added on a branch | 3b, D1 | Its cases on both | Files and lines touched per target | 0 | D |
| 4a | Templates, assembly at start, launch `const` | 3b | Same program, two `const` sets, records equal | Start time; ns a node unchanged | 2 | B, C |
| 4b | `switch`, temporal `if` | 4a | Start and stop order in the record | Flip us against H0 | 2 | B, C |
| 4c | `map` | 4a | State survives remove and restore; MAP cases | ns a key against H0 (keyed, desk) | 3 | A, B, C |
| 4d | `reduce` | 4c | RED cases | ns a key | 2 | B, C |
| 4e | `ref`: designation, watch, stale read | 4c | Rebind tick; freed key reads invalid, both | Wasted wakes a tick; ns a read through | 3 | A, B, C |
| 5 | Windows | 3b; 4e for window of a `ref` | 15 window files; removed value equal | ns a sample (windows) | 3 | A, B, C |
| L1 | Real clock, one waiting place, proactor timers, one hand-written TCP node (rt-proto) | 1R | Live tier only, path-gated | Event to result p50, p99 against hgraph's C++ socket | 2 | D |
| 6a | Feedback | 2b | Value appears at T + 1us | - | 1 | B, C |
| 6b | `provide`, `subscribe`, `request` in one graph (about 10 core files) | 4c, 4e, 6a | Service cases; order of ServicePlan | ns a request | 4 | B, C |
| 6c | Bounded queue, wake from outside, overload, clock | L1, 6b | Live tier; simulated arrival order equal | Backlog cleared us | 2 | D, B |
| 7a | `prepare` and `native/hgl-rust/` in a library; Cargo deps from `hgl.toml` | D1 | std `text` cases | - | 2 | C |
| 7b | std natives in Rust in hgl_std: text, file and readers, socket and TCP client, with their native tests | 7a, 6c | std packs; 3 native tests ported | Round trip against C++ | 4 | D |
| 7c | `hgl build`, `run`; toolchain and vendored crates in the release; Linux and macOS | 7a | A built program gives the same record | Build seconds, cold and after one edit | 3 | C |
| 8 | Close: zero "not written" in both lists; `Typed` gone; differ over every `eval` equal or explained by a rule | all | Both packs whole, both targets, in the release gate | The four H0 figures, both | 2 | A, C |

- **About 80 pull requests.** Not on this way: shared memory queue, checkpoint, threads inside a graph, merging, moving
  the engine out. They need the owner's word that "done" is without them (below).
- **Side by side, four authors.** Now: A K1 and N0; B E0 and S0; C H0 and H1; D V1 then D1-D6 (free of the engine until
  7b). Slice 1: A the N line; B R1; C R2 behind N; D natives and L1. From slice 2 each family is A (IR) then B and C
  together; D never waits. 4b, 4d, 5 and 6a can each run beside 4c or 4e. hgraph and the C++ sockets touch lane A's files
  only: P2-6.
- **Each slice lands only with** its row of the case list raised and its measurement written beside H0's figure.

## Decisions still open on the whole way

**Settled by a present rule (no question):** which failure is reported (hgl_spec#636); a rule wins over hgraph, and a
difference is the Rust target's fault until shown; engine in `runtime/rust`; value crate first; proactor for our own I/O,
threads for vendors; std natives per target under `native/<target>/`, deps in `hgl.toml` (adaptor design, 21 Dec); net
change per cycle (one cycle, one change); live tests in a path-gated tier (no real-time unit tests); every platform
builds; queue bounds, spin and wait are settings; an hgraph fault found by the differ is fixed in hgraph by its process.

**For the architect:** R1's shape (P1-1); rank in lowering (P2-1); what the per-cycle record holds (P2-4); `yield` after
S0 (P2-3); the `prepare` form for Rust (P2-2); the standing rule for the frozen files (P2-6); engine-core's questions 1
to 6 and 8 (none shows in HGL; 1 and 4 leave hgraph's patterns and need their reason written, decision 13); the text of
`f64` and of dates where C++ and Rust print differently; the time-zone data both targets read; the Rust toolchain pin.

**For the owner:** the list at the end.

## Risks: early sign, and where to stop or turn

| Risk | Sign that shows it early | Stop or change |
| --- | --- | --- |
| The N line stalls in the hottest files | An N pull request open over 3 days or restacked more than twice | Not past N3 in 10 working days: N carries node parts only, value code moves after slice 2 |
| One tree cannot print both languages | N0's C++ differs in more than numbers, or its Rust needs `unsafe` | `Value` gets explicit holds before N3 |
| The split borrow does not hold for hooks, watches, feedback | E0 needs a second `unsafe` module or a `RefCell` | Take typed arenas before R2, not after slice 4 |
| References cost too much | 4e: a read through costs over twice a direct one; wasted wakes grow with candidates | Watches for fixed candidates too; do not start 5 and 6b before it is fixed |
| Rule gaps flood the owner | Over a tenth of a slice's cases differ with no rule to decide | Pause that slice, bring the questions in one batch |
| Generated Rust builds too slowly | Core pack on hgl-rust over twice the hgraph wall time at 3b | Crate per module, generated code at `opt-level` 0, a cache, before slice 4 |
| The aim (latency) is missed | 1R: a node costs more than on hgraph; L1: p99 above hgraph's | Do not enter slice 4 until 1R, 3b and L1 beat H0 |
| Services move under the port | Rule or runtime changes for services land on hgraph each week | 6b starts when the hgraph service cases stood a week; D does 7b first |
| Too much open work for the train | 20 open compiler pull requests, or gate median over 15 min | Two lanes (A and B) until it clears |
| Natives differ in text or time | Operand tables differ for `f64` text or zone changes | The architect writes the rule; a C++ habit is never copied without one |
| The count looks flat | Under 10 cases pass after slice 2 (`str` in 114 files, lists in 98) | Expected: until 3b measure `Typed` forms left and natives provided |

## For the owner
1. Is "done" every case of core and std, without shared memory, checkpoint, threads in a graph and merging? a) yes, those follow; b) shared memory is in. Recommend a.
2. Order of starts and rank between the children of one `map` (no rule): a) order of wiring, then order of first arrival of the key, the same on both; b) undefined. Recommend a.
3. A stop asked by a node (no rule): a) the cycle ends, then `stop` hooks in reverse order; b) at once. Recommend a.
4. Overload in real time and a clock that steps back (no rule): a) the bounded queue holds the adaptor back and engine time never goes back; b) drop with a count. Recommend a.
5. What a user of `hgl-rust` must install: a) a Rust toolchain of the pinned version, crates vendored in the release; b) the release carries the toolchain. Recommend a.
6. Platforms at "done": a) Linux and macOS in real time, Windows simulated packs only; b) all three in real time. Recommend a.
