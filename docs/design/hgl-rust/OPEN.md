# hgl-rust: what is open

The studies and reviews mark 76 points for the owner or as open. Sorted here: **A** five for the owner, which change
what a program means or how the owner works with the system; **B** eighteen, ruled by the architect (comment 170601 on
hgl-compiler#2929); **C** fifty-one taken as their study recommends, so that the owner can object. No slice of stage
1 or 2 of PLAN.md waits for any of them.
Settled and not asked again: the order by rank is promised (the owner, 21 December: "what is visible depends on rank
ordering, anything at the same rank is non-deterministic"); inside a rank the order is the wiring's and no program may
rely on it; between a `map`'s members it is the implementation's; no context; a panic fails the run and every `stop`
runs; the first failure with file and line.

## A. For the owner

Two questions of the first version are answered and out. Old A1, the order of two nodes that do not depend on each
other: by rank, promised (above; the store shows it too, CAP-6). Old A2, the other members when one fails under a
`capture`: MAP-12 allows that they ran or not and what they completed stands; the engine finishes the due members.

**A1 (was A3). The order of a set or dictionary where a program can see it.**
A set gets "b", then "a"; the program calls `format(s)` or loops with `for`. CTRL-12 promises no order.
a) No order: the two targets may print differently and records are compared as sets. b) Insertion order on every
target: on hgl-rust 8 B a member, paid only by collections a program iterates or prints; on hgraph it costs work
too, since freed slots are reused there as well. c) Sorted: needs an order on every key type.
**Recommend b**: text is then equal on both targets and on every host.

**A2 (was A4). What a native type of a library can do.**
`dict<decimal, f64>` with `export native type decimal` is accepted today for any native type; nothing says it can be a key.
a) Its abilities follow from the candidates it declares (`eq_`, `compare_`, `convert`) and one new core operator for
hash; a type with no `eq_` is then no key. b) A list of abilities in the declaration (new syntax). c) Stay implicit.
**Recommend a**: existing constructs, and a new type then costs its author a few lines and the compiler nothing.

**A3 (was A5). Reaching a service of another process, and where its address is chosen.**
`quotes("ABC")` is called in process B; the prices are in process A. No rule lets a client call another run.
a) A pair of adaptors over a library `link` (TCP or shared memory), today's syntax; HGL names the link only
(`{name: "quotes.prices"}`, proposed), host and port are in the run's configuration. b) The same with the address in the
`bind`: one application a deployment. c) A new application statement that makes both ends from the interface.
**Recommend a** now; c can be added later without breaking a.

**A4 (was A6). A `map` member that returns a reference: what does the result's delta hold?** The rules are silent.
```hgl
fn child(key: str, n: i64, a: f64, b: f64) -> f64 => pick(key == "a", a, b)
let r = map(child, ks, a, b)
```
`a` ticks. a) `delta_value(r)` holds the keys whose member designates `a`. b) A compile error. c) The entry changes only
when the member runs. **Recommend a**: a graph passes a reference on unmarked (FN-16), so a reader must see the tick.

**A5 (was A7). What a user installs to build for hgl-rust.**
Building a program for the Rust target on a fresh machine.
a) A Rust toolchain of the pinned version beside `hgl`, as a C++ compiler today; the crates are vendored in the release
and the build is offline. b) The release carries the toolchain: nothing to install, a large package a platform.
**Recommend a**.

## B. Ruled by the architect (comment 170601; the numbers are those of the first version)
1. Slot layout: agreed, one word a slot and small stores may move, with five conditions (DESIGN.md 19); shared text keeps an atomic count.
2. References: agreed, one resolver a reference; it is no node and takes no rank of its own, so it moves no order.
3. Crates: agreed, one a module, opt 0 in dev; natives with `unsafe` of their own are a crate without the `forbid`.
4. Stop order: agreed, by structure; it follows from decision 17 and hgraph's `map` does it; the new text is `838.v3` on hgl_core#838.
5. `reduce`, a member not whole: agreed, no value; only where `f` is a value function, a node or graph decides for itself.
6. SOURCE-2 to 4: agreed as written; the spec text is marked agreed before slice 3d.
7. Native nodes: the architect writes the note before slice 7c; `services.md` section 3 is the base.
8. Types as facts: agreed; moving an existing pass is a pull request of its own, never part of N1 to N5.
9. Merging: one node a piece. The architect's note asks how much can be merged unseen with the order by rank promised: nodes that cannot fail, log, touch the store or call native code. To the owner, with figures, only if that is too little.
10. Reference interpreter: yes for scalars (X1), as a trial, in tests only; no slice waits for it; after stage 2 it stays only if it found faults that the comparison with hgraph missed.
11. `passivate`: agreed, the filter first, the list later; the list lies in the frame, since a plan is shared by all members.
12. A `ref` through a feedback: no. The value crosses, not the designation; otherwise the far reader would tick in the same cycle, not one step later (CSVC-5).
13. Timers: agreed, one queue with hints grouped by time.
14. Stamps: agreed, 64 bits; leaving one out is under condition 2 of the layout.
15. Missing service rules: agreed, written with slices 6c and 8a.
16. `all_valid`: agreed, one level deep; it does not ask optional children (END-7).
17. A stop asked by a node: left out; core has no such operation, so there is nothing to rule.
18. Rule text after the owner's answers: agreed (CTRL-12 after A1, a member that returns a reference after A4, CTRL-13 for C18).

## C. Taken as recommended (one line each; say so to change one)
**Engine and cycle**
1. `last_modified` is exact however long ago (scale 2).
2. The expected size of a collection may be given at launch; without it growth is bounded for each insert (engine-core).
3. A `map` returns memory when a whole chunk empties; no compaction for now (scale 3).
4. A wiring loop that makes N equal bodies stays N sets of nodes for now (scale 4).
5. Removed keys stop before added ones start; every start comes before the first evaluation of any (dynamic-children).
6. Between a flip and the new branch's first publication the result of a `switch` has no value (dynamic-children).
7. A first evaluation or a delivered wake that a captured failure cut off runs at the host's next evaluation (hgraph#2252).
8. A node wakes when an active input is modified or loses its value (`when valid([])` then runs; TIME-3, END-4), its scheduler fires or its instance starts; a wake that finds none of these runs no body (patterns 6). Corrected by the architect.
9. A node nobody reads runs, as the rule says; hgraph removing it is a listed difference (patterns 1).
10. The result of `reduce` ticks in every cycle a member ticks, as a lifted call does (patterns 7).
11. A feedback carries the cycle's delta, one smallest step later (patterns 4).
12. No room is kept for `mesh`: the rank of a member is fixed (patterns 2, 8).
13. Where hgraph and a rule differ the rule wins, and the case joins a list of differences with its program.
14. Overload and a clock that steps back: the bound holds the adaptor back; engine time never goes back (plan 4).

**References** (`references.md` 9)
15. The same endpoint under another designation: the reader is not woken, a `ref` follower is.
16. A child held and not valid in the new target is removed in the delta, as a key of a `dict` is.
17. A sampled copy of a selection does not follow the key: a saved dictionary entry expires for good and the key coming back is a new target (END-10); the selection it was taken from does follow. Corrected by the architect.
18. Keys after a quiet flip (`tick_on_change: false`) are never reported removed.

**Types and natives** (`memory-types.md` 8, `native-port.md` 10, soundness)
19. A library type needed as a constant is written in HGL with `impl const fn`; a native type is a value of run time only.
20. A new shape (a container with its own delta) is spec and engine work, not library syntax.
21. A recording or queue with another definition of a type is refused, naming both.
22. A native type stored in a frame: `Stored` is written by the engine's macro, which checks each field; a type with `unsafe` of its own lives in a crate without the `forbid`.
23. Zone data is carried by the runtime and named in `hgl.lock`; a difference from hgraph on a host with other data is named.
24. A vendor's C++ is reached through a C interface declared in `native/rust/`.
25. A library's Rust natives are source files built into the program's crate; those with `unsafe` of their own are a crate without the `forbid`.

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
