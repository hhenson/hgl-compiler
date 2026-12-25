# hgl-rust: what is open

The studies and reviews mark 76 points for the owner or as open. Sorted here: **A** seven that change what a
program means or how the owner works with the system; **B** eighteen for the architect; **C** fifty-one taken as their
study recommends, so that the owner can object. No slice of stage 1 or 2 of PLAN.md waits for any of them.
Settled and not asked again: the order inside a rank (wiring; no program may rely on it) and between a `map`'s members
(the implementation's), no context, a panic fails the run and every `stop` runs, the first failure with file and line.

## A. For the owner

**A1. Two nodes that do not depend on each other: is their order promised?** Decides merging (DESIGN.md 21).
`let p = f(x)`, `let q = g(p)`, `let r = h(y)`: today `f`, `h`, `g` run in that order (rank). Seen only in logged lines and in which of two failures is reported.
a) Promised: rank order as now; only nodes that can neither fail nor log may ever be merged. b) Only "after all it
reads" is promised; the order is fixed by the build, not by rank: `f`, `g`, `h` may be one piece (bench: 6 against 36 ns
a warm node). **Recommend b**, in force only once the architect's note and a merged-against-unmerged test exist.

**A2. A member fails under a `capture` outside its `map`: do the other due members run?**
`capture(g, d)`, `g` holds `map(h, d)`; keys "a" and "b" tick in one cycle and `h` fails for "a".
a) "b" does not run and its tick is lost: only a runner on one thread can give this. b) The `map` finishes the members
due in that cycle, then the failure leaves it; nothing else of the captured graph runs (hgraph's keyed capture goes on
to the other keys already). **Recommend b**: it follows from "no member relies on another" and keeps a parallel runner.

**A3. The order of a set or dictionary where a program can see it.**
A set gets "b", then "a"; the program calls `format(s)` or loops with `for`. CTRL-12 promises no order.
a) No order: the two targets may print differently and records are compared as sets. b) Insertion order on every
target: 8 B a member, paid only by collections a program iterates or prints. c) Sorted: needs an order on every key type.
**Recommend b**: text is then equal on both targets and on every host.

**A4. What a native type of a library can do.**
`dict<decimal, f64>` with `export native type decimal` is accepted today for any native type; nothing says it can be a key.
a) Its abilities follow from the candidates it declares (`eq_`, `compare_`, `convert`) and one new core operator for
hash; a type with no `eq_` is then no key. b) A list of abilities in the declaration (new syntax). c) Stay implicit.
**Recommend a**: existing constructs, and a new type then costs its author a few lines and the compiler nothing.

**A5. Reaching a service of another process, and where its address is chosen.**
`quotes("ABC")` is called in process B; the prices are in process A. No rule lets a client call another run.
a) A pair of adaptors over a library `link` (TCP or shared memory), today's syntax; HGL names the link only
(`{name: "quotes.prices"}`, proposed), host and port are in the run's configuration. b) The same with the address in the
`bind`: one application a deployment. c) A new application statement that makes both ends from the interface.
**Recommend a** now; c can be added later without breaking a.

**A6. A `map` member that returns a reference: what does the result's delta hold?** The rules are silent.
```hgl
fn child(key: str, n: i64, a: f64, b: f64) -> f64 => pick(key == "a", a, b)
let r = map(child, ks, a, b)
```
`a` ticks. a) `delta_value(r)` holds the keys whose member designates `a`. b) A compile error. c) The entry changes only
when the member runs. **Recommend a**: a graph passes a reference on unmarked (FN-16), so a reader must see the tick.

**A7. What a user installs to build for hgl-rust.**
Building a program for the Rust target on a fresh machine.
a) A Rust toolchain of the pinned version beside `hgl`, as a C++ compiler today; the crates are vendored in the release
and the build is offline. b) The release carries the toolchain: nothing to install, a large package a platform.
**Recommend a**.

## B. For the architect (one line each, with the recommendation)
1. Slot layout before slice 3: one word a slot (marks, generation, hash), small stores may move up to 64 slots, an entry stamp only where read; shared text keeps an atomic count until its price is measured.
2. References (decision 5 of #2929, not ruled): one resolver a reference, `references.md` form S.
3. Generated crates (decision 8, not ruled): one crate an HGL module, opt 0 in the dev profile.
4. CRUN-6: read "each graph stops its nodes in the reverse of their rank, a host its members at its place", as hgraph does; `start_no` stays until ruled.
5. RED-2: the result of a tree `reduce` has no value while any of two or more valid members is not whole; it hides the grouping.
6. SOURCE-2 to 4 move from proposed into the rules before slice 3d.
7. Native nodes on hgl-rust: the note before slice 7c; the contract of `services.md` section 3 as its base.
8. Types in the compiler: one row of facts a built-in scalar, passes moved one at a time, no `match` on a scalar's name in new code.
9. Merging: the note follows A1; until then one node a piece and no merged figure is a target.
10. The reference interpreter as `--target reference` (about 3,000 lines, tests only): yes, by lane D, never on the longest chain.
11. Inputs passivated at run time: the list a reader leaves and rejoins, from the slice that brings `passivate`; the filter until then.
12. A `ref` through a feedback: the designation travels as a value and is checked by generation where it arrives.
13. Timers: one queue with hints grouped by time; buckets a host only if slice 4b's report is over budget.
14. Stamps: 64 bits and exact for ever; a narrower one only where the IR shows no reader, and not before stage 4.
15. Rules missing for services (`services.md` 7): CSVC-9 for an offer from a task; CSVC-20.1, the entry gets value and delta; codes of a link and `native.panic`; the identity of a run; a simulated link. Written with slices 6c and 8a.
16. `all_valid` stays one level deep, and "minimum reached" for a window, as `Demand::Whole` carries it.
17. A stop asked by a node (no rule): the cycle ends, then the `stop` hooks run.
18. Rule text after the owner's answers: CTRL-12 (A3), a member that returns a reference (A6), CTRL-13 for a quiet flip (C18).

## C. Taken as recommended (one line each; say so to change one)
**Engine and cycle**
1. `last_modified` is exact however long ago (scale 2).
2. The expected size of a collection may be given at launch; without it growth is bounded for each insert (engine-core).
3. A `map` returns memory when a whole chunk empties; no compaction for now (scale 3).
4. A wiring loop that makes N equal bodies stays N sets of nodes for now (scale 4).
5. Removed keys stop before added ones start; every start comes before the first evaluation of any (dynamic-children).
6. Between a flip and the new branch's first publication the result of a `switch` has no value (dynamic-children).
7. A first evaluation or a delivered wake that a captured failure cut off runs at the host's next evaluation (hgraph#2252).
8. A wake with nothing modified runs no body (TIME-3); hgraph's extra evaluation is not copied (patterns 6).
9. A node nobody reads runs, as the rule says; hgraph removing it is a listed difference (patterns 1).
10. The result of `reduce` ticks in every cycle a member ticks, as a lifted call does (patterns 7).
11. A feedback carries the cycle's delta, one smallest step later (patterns 4).
12. No room is kept for `mesh`: the rank of a member is fixed (patterns 2, 8).
13. Where hgraph and a rule differ the rule wins, and the case joins a list of differences with its program.
14. Overload and a clock that steps back: the bound holds the adaptor back; engine time never goes back (plan 4).

**References** (`references.md` 9)
15. The same endpoint under another designation: the reader is not woken, a `ref` follower is.
16. A child held and not valid in the new target is removed in the delta, as a key of a `dict` is.
17. A sampled copy of a selection follows the key, as its source does.
18. Keys after a quiet flip (`tick_on_change: false`) are never reported removed.

**Types and natives** (`memory-types.md` 8, `native-port.md` 10, soundness)
19. A library type needed as a constant is written in HGL with `impl const fn`; a native type is a value of run time only.
20. A new shape (a container with its own delta) is spec and engine work, not library syntax.
21. A recording or queue with another definition of a type is refused, naming both.
22. A native type stored in a frame: its author writes one `unsafe impl Stored`.
23. Zone data is carried by the runtime and named in `hgl.lock`; a difference from hgraph on a host with other data is named.
24. A vendor's C++ is reached through a C interface declared in `native/rust/`.
25. A library's Rust natives are source files built into the program's crate.

**Processes and shared memory** (`services.md` 8, `shared-memory.md` 8)
26. A late or restarted reader first ticks once, with the present value.
27. Each process has its own evaluation time; only the order within one link is promised.
28. Request ids do not travel; the link adaptor keeps its own table.
29. A test of several processes is a manifest of the tool under one virtual clock; no new `test` syntax.
30. The queue is one segmented log, built here: `retain: n` in memory for a link, `retain: all` on disk for a recording.
31. A reader sleeps by default; spinning is a setting of the launch.
32. The writer never waits for a reader; an overtaken reader is told; a bound only where the publishing program sets one.
33. A killed writer is an event at once; values stay valid and the graph decides.
34. No shared memory on macOS at first: the same link over a Unix socket.
35. A recording is good after a clean stop or a killed process; checksums and syncs come when one is a record of truth.
36. The next segment is made ready by a helper thread of the writing process, which touches nothing of the graph.
37. Replay: the tap logs (T, queue, seq) and the queue's directory is the data.

**Sockets** (review adaptors, 1 to 8)
38. A stream that ends while pressure is on: the end implies pressure off.
39. After the peer's `last: true` the program may still send until its own.
40. A failed connect attempt is a state message with its error.
41. Bytes taken and never sent are counted on the end message.
42. At stop, queued bytes are sent with `last` inside a time limit that is a setting.
43. An adaptor that fails ends its streams with the error; the graph goes on.
44. UDP and multicast get a message type of their own: one piece, one datagram, with the sender's address.
45. Open, data and end of one short stream inside one cycle are one change.

**Operations and the plan** (`operations.md`, review plan)
46. Users' observers: none in the process; they read the event ring.
47. In production the default level is 1, with one cycle in 64 traced.
48. Processes are started and restarted by systemd or the site's supervisor; an upgrade matches state by path and field name.
49. Programs get a log facility in std, formatted outside the cycle; live inspection is the graph thread's, between cycles.
50. A machine setting the host cannot give: `required` for each setting, default a warning.
51. "Done" is every case of core and std on hgl-rust; real time on Linux first, macOS by threads, Windows simulated only.
