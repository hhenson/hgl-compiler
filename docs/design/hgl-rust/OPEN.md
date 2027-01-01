# hgl-rust: what is open

The studies and reviews mark 76 points for the owner or as open. Sorted here: **A** five that the owner has
answered (25 December): what a program means, or how one works with the system; **B** eighteen, ruled by the architect (comment 170601 on
hgl-compiler#2929); **C** fifty-one that a study recommends: 1 to 14 and 16 to 18 are answered by the owner, 19 to 42
wait for an answer, the rest is taken as proposed, so that the owner can object. **D** is the list of differences from
hgraph. PLAN.md goes by the proposals until an answer says otherwise.
Settled and not asked again: the order by rank is promised (the owner, 21 December: "what is visible depends on rank
ordering, anything at the same rank is non-deterministic"); inside a rank the order is the wiring's and no program may
rely on it; between a `map`'s members it is the implementation's; no context; a panic fails the run and every `stop`
runs; the first failure with file and line.

## A. Answered by the owner (25 December)

Two older questions went first. The order of two nodes that do not depend on each other: by rank, promised (above; the
store shows it too, CAP-6). The other members when one fails under a `capture`: MAP-12 allows that they ran or not and
what they completed stands; the engine finishes the due members.

**A1. The order of a set or dictionary where a program can see it** (`format(s)`, `for`): no order is promised; CTRL-12
stays. "If it is convenient to use in order it does not matter, but I do not believe we should require it of an
implementation." So hgl-rust goes by slot and pays nothing for an order. The two targets may print differently: a
comparison takes sets and dictionaries in the order of their members' text (#3001), and no test of the pack relies on
the order in which a program prints or visits them.

**A2. What a native type of a library can do**: its abilities follow from the candidates it declares (`eq_`, `compare_`,
`convert`) and one new core operator for hash. A type with no `eq_` or no hash is no key.

**A3. A service of another process**: a pair of adaptors over a library `link` (TCP or shared memory), today's syntax.
HGL names the link only (`{name: "quotes.prices"}`, proposed); host and port are in the run's configuration.

**A4. A `map` member that returns a reference**: the result's delta holds the keys whose member designates an input that
ticked, though the member did not run.
```hgl
fn child(key: str, n: i64, a: f64, b: f64) -> f64 => pick(key == "a", a, b)
let r = map(child, ks, a, b)        // `a` ticks: delta_value(r) holds every key whose member designates `a`
```

**A5. What a user installs to build for hgl-rust**: a Rust toolchain beside `hgl`, as a C++ compiler today. The release
names the oldest version that it takes, the one that it is built and tested with; a newer one is accepted. The crates
are vendored and the build is offline.

## B. Ruled by the architect (comment 170601; the numbers are those of the first version)
1. Slot layout: agreed, one word a slot and small stores may move, with five conditions (DESIGN.md 19); shared text keeps an atomic count.
2. References: agreed, one resolver a reference; it is no node and takes no rank of its own, so it moves no order.
3. Crates: agreed, one a module, opt 0 in dev; natives with `unsafe` of their own are a crate without the `forbid`.
4. Stop order: agreed, by structure; it follows from decision 17 and hgraph's `map` does it; the new text is `838.v4` on hgl_core#838.
5. `reduce`, a member not whole: agreed, no value; only where `f` is a value function, a node or graph decides for itself.
6. SOURCE-2 to 4: agreed as written; the spec text is marked agreed before slice 3d.
7. Native nodes: the architect writes the note before slice 7c; `services.md` section 3 is the base.
8. Types as facts: agreed; moving an existing pass is a pull request of its own, never part of N1 to N5.
9. Merging: one node a piece. The architect's note asks how much can be merged unseen with the order by rank promised: nodes that cannot fail, log, touch the store or call native code. To the owner, with figures, only if that is too little.
10. Reference interpreter: yes for scalars (X1), as a trial, in tests only; no slice waits for it; after stage 2 it stays only if it found faults that the comparison with hgraph missed.
11. `passivate`: agreed, the filter first (built, 2d), the list later, in a slice of its own and at the latest with 4d; the list lies in the frame, since a plan is shared by all members.
12. A `ref` through a feedback: no. The value crosses, not the designation; otherwise the far reader would tick in the same cycle, not one step later (CSVC-5).
13. Timers: agreed, one queue with hints grouped by time.
14. Stamps: agreed, 64 bits; leaving one out is under condition 2 of the layout.
15. Missing service rules: agreed, written with slices 6c and 8a.
16. `all_valid`: agreed, one level deep; it does not ask optional children (END-7).
17. A stop asked by a node: left out; core has no such operation, so there is nothing to rule.
18. Rule text after the owner's answers: agreed (CTRL-12 stays as it is, by A1; a member that returns a reference, by A4; CTRL-13 is written: hgl_spec#648, landed).

## C. The points taken as a study recommends

### Answered by the owner (25 December): 1 to 14, engine and cycle
The answers are in comment 172045 on hgl-compiler#2929, those to 7 and 9 in hgl_spec#645 and hgl_spec#643.

1. Yes: `last_modified` is exact however long ago (scale 2).
2. No: no expected size of a collection is given at launch, since a program has too many to name one. Growth stays spread over the inserts, as an internal matter (engine-core 3).
3. Not a requirement: a `map` need not return memory. A free list, and reuse by slot number as in hgraph; memory may grow and not shrink. Giving chunks back, and its test, are not part of version 1 (scale 2).
4. Yes: a wiring loop that makes N equal bodies stays N sets of nodes for now. How a repeated body is stored is the implementation's own choice, never a rule (scale 2).
5. The implementation's choice: removed keys stop before added ones start, and every start comes before the first evaluation of any. This engine may keep that order; no rule may demand it (dynamic-children 0).
6. Yes: between a flip and the new branch's first publication the result of a `switch` has no value (dynamic-children 3).
7. Withdrawn: nothing that a captured failure cut off runs later. The failure ends the captured part: it stops and its state is gone. A new part starts when an input ticks again, unless `restart: false` (ERR-8, hgl_spec#645, landed; DESIGN.md 13).
8. Yes, and scheduled wakes and removed and invalidated items are events too: a node wakes when an active input is modified, an item of it removed or invalidated among that, or loses its value (`when valid([])` then runs; TIME-3, END-4), its scheduler fires or its instance starts. A wake that finds none of these runs no body (patterns 6).
9. No: an unused node is wired out, as in hgraph; `null_sink` keeps one (hgl_spec#643, which replaces the answer of 21 December). The pruning is part of making the plan, at start (DESIGN.md 6).
10. Yes: the result of `reduce` ticks in every cycle a member ticks, as a lifted call does (patterns 7). `drop_dups` stays the program's own choice; a property on an output that drops equal values may be considered later.
11. Yes: a feedback carries the cycle's delta, one smallest step later (patterns 4).
12. `mesh` will come, so "no room is kept" is withdrawn. It is not in version 1; dynamic-children 5 says how ranks between members can change later. Answered since, on hgl-compiler#3022: it is a declaration of its own beside `operator`, with implementations chosen by `requires` and by the key's actual type, and may have a default block; one asks by its name, `price("VOD")`, as of a `subscribe`, and `map(price, wanted)` makes a collection; members ask each other within one cycle, also those of two meshes, and an ask from outside is answered at once where the member lives and one cycle later where it does not; a circle at any moment of a cycle is an `err` of each member on it, so every mesh gives a `result<T, error>`; errors are a `result` or a `capture` inside a member. The text for choosing is one for `mesh` and `dispatch` (hgl-compiler#3793; `mesh.md`).
13. Yes, but the owner validates each case: where hgraph and a rule differ, hgl-rust follows the rule and the case joins the list of differences (part D) with its program. It counts as settled only after that, since the rule may be the bad one.
14. Time is given at ingress, in the cycle that takes the value, and engine time never goes back. Back-pressure is the queue and its limits, by the engine's rules (DESIGN.md 14).

### Answered by the owner (25 December): 16 to 18, references and branches
The answers are in comment 173181 on hgl-compiler#2929.

16. Yes: a child that the new target lacks is removed in the delta, for a list, a tuple and a struct as for a `dict`, at every depth (hgl_spec#648). `if go { b } else { a }`, `a` holds bid 1 and ask 9, `b` only bid 2: when `go` turns true the delta is bid 2 and "ask removed".
17. A designation is weak. When its endpoint goes away it designates nothing, and it never dangles. A key that comes back is a new endpoint and does not bring the reference back (END-10, and hgraph's TS-23, as they stand). A selection `d[k]` is no kept reference: it selects anew when the key returns (TIME-10). The runtime's own code holds no designation where fixed wiring can do it; a weak one is the fallback (references 4.2).
18. Falls away: the option `if{tick_on_change}` is dropped, since hgraph's `if_then_else` has none (hgl_spec#648, landed). A change from one endpoint to another always gives the whole difference, removals included: `bids` holds x and y, `asks` holds x; the change to `asks` gives x and "y removed".

### 15 to 42: only where hgl-rust would differ from hgraph
The text is that of comment 172630, for the owner; name a number to change it. 16 to 18 are answered above; **19 to 42
wait for the owner's answer**. Each has what hgraph does today (read at `2fbf6ec83`; the places in its source are in the comment),
the proposal and one example.

**Names.** `dict` is TSD, `list<V, N>` is TSL, `ref` is REF. An *adaptor* is hgraph's `service_adaptor_impl` with its push source and sink. A *link* is new: an adaptor between two of our own processes. A *recording* is what `record` writes and `replay` reads.

#### Types and native code

**19. A library's own type as a constant**
- *hgraph:* any registered C++ type or Python class can be a wiring constant or a default.
- *Proposal:* a type written in C++ or Rust exists only while the program runs. A type written in HGL can also be a constant.
- *Example:* `const TICK: decimal = ...` works if `decimal` is an HGL struct, and is an error if it is a native type.

**21. Data written with an older definition of a type**
- *hgraph:* recorded frames and checkpoints are refused. The binary value store does not check. The JSON store leaves new fields unset.
- *Proposal:* always refused, with both definitions in the message.
- *Example:* `Quote` gains `size`; replaying last week's recording stops at the start and shows the two forms of `Quote`.

**23. Time zone data**
- *hgraph:* the host's own database.
- *Proposal:* a copy comes with the program, its version named in `hgl.lock`.
- *Example:* a country moves its clock change, and one of two hosts has the update. In hgraph the same program wakes an hour apart on them. Here both follow the version in the lock file until you raise it.

**24. A vendor's C++ library**
- *hgraph:* the extension is C++ and calls it directly.
- *Proposal:* Rust cannot, so a small C interface stands between them, written once for each vendor library.
- *Example:* `extern "C" fx_open(...)` around the vendor's session class; the Rust adaptor calls that.

**25. How a library brings its native nodes**
- *hgraph:* as a compiled extension, usually its own wheel.
- *Proposal:* as source, built together with the program.
- *Example:* a program that uses `std.socket` compiles its Rust files on the first build. There is no binary that must match the engine's version.

#### Between processes

**26. A reader that joins late or starts again**
- *hgraph:* from Kafka, the kept messages from a chosen place, or only new ones. No way to begin with the present value. (Inside one graph a late subscriber does get the present value.)
- *Proposal:* on a link it first gets one tick with the present value.
- *Example:* a risk graph starts after 300 price updates. It gets one tick with today's prices, not 300, and not nothing.

**29. A test of several processes**
- *hgraph:* nothing for separate programs. `dmap_` and `spawn_` workers follow their owner's clock.
- *Proposal:* a file lists the programs and their links, and the tool runs them on one virtual clock. No new `test` syntax.
- *Example:* pricing and risk with 250 us between them: a price at 0 must reach risk at 250 us, the same in every run.

**30 and 34. What carries the data**
- *hgraph:* sockets to its own workers, Kafka to others, files or S3 for recordings. No shared memory.
- *Proposal:* one log that we build, in shared memory for a link and on disk for a recording. On macOS a link uses a socket at first.
- *Example:* pricing keeps the last n blocks of prices in memory for risk. With "keep all" on disk, the same code is the day's recording.

**31. How a waiting reader waits**
- *hgraph:* it always sleeps.
- *Proposal:* it sleeps, and a launch setting can make it spin instead.
- *Example:* asleep, risk sees a price after about 2.5 us; spinning after 0.11 us, for the price of a whole core (medians of a prototype).

**32. A reader slower than the writer**
- *hgraph:* `spawn_` blocks the writer when its buffer is full. A push queue grows without limit unless `max_pending` is set.
- *Proposal:* the writer never waits. A reader that falls too far behind is told, and continues from the present value. A program can set a limit; then the *writing* graph gets a message that the queue is full.
- *Example:* a screen stops for 2 s. Prices go on; the screen is told that it missed some and shows the latest.

**33. The other process dies**
- *hgraph:* the run fails when a `spawn_` or `dmap_` worker dies. When a Kafka broker goes, the graph goes on and sees a status.
- *Proposal:* for a link, as with Kafka: a status at once, the values held stay valid, and the graph decides.
- *Example:* pricing is killed. Risk sees "peer lost" and may stop trading; its last prices are still there to read.

**35. When a recording is safe**
- *hgraph:* by default it is written at `stop`, so a crash loses all of it. With `flush_rows` or `flush_interval` each finished part is kept, and is forced to disk (`fsync`).
- *Proposal:* a killed process loses nothing it has written. A power failure may damage the end of it: no `fsync` and no checksum until a recording must serve as a record of truth. **On a power failure this is weaker than hgraph with flushing on.**
- *Example:* `kill -9` at noon: the morning replays. The power goes at noon: perhaps not all of it.

**36. A helper thread for files**
- *hgraph:* files are written on the graph's thread.
- *Proposal:* the graph's thread writes, and a second thread only prepares the next file. It touches nothing of the graph.
- *Example:* without it, one write in many takes 2 to 3 ms instead of 30 ns, inside a cycle.

**37. Replaying what came over a link**
- *hgraph:* `record` stores each value with its evaluation time, and `replay` gives it back at that time.
- *Proposal:* `record` and `replay` stay. For a link we store only which message was taken in which cycle, since the log still has the messages.
- *Example:* yesterday's risk run is repeated from pricing's log and a short list: "cycle at 10:00:00.0001 took prices up to number 4711".

#### Sockets

hgraph has WebSocket and HTTP, and no plain TCP.

**38. A connection ends while the graph is told to slow down**
- *hgraph:* the graph is never told to slow down. The transport stops reading, drops, or closes.
- *Proposal:* the graph gets a "slow down" message and later an "all clear". When the connection ends, its end counts as the "all clear".
- *Example:* a send queue is full and the peer leaves. The program gets one message, the end, and does not wait for an "all clear" that never comes.

**39. The peer has finished sending**
- *hgraph:* a WebSocket close ends both directions.
- *Proposal:* on TCP the program may still send until it ends its own side.
- *Example:* a client sends a request and says "that was all"; the server can still send the answer.

**41. Bytes taken but never sent**
- *hgraph:* a delivery report for each message. As its code reads, messages still queued on a WebSocket *server* are dropped without one.
- *Proposal:* the end message carries the number of bytes not sent.
- *Example:* "connection ended, 4,096 bytes not sent".

**42. Queued bytes when the graph stops**
- *hgraph:* Kafka and HTTP calls get up to 5 s to finish, a setting. Queued WebSocket messages of a client are not sent.
- *Proposal:* sockets do as Kafka does: send what is queued, up to a time limit that is a setting.
- *Example:* the last order goes into the socket's queue as the graph stops. It is still sent.

#### As hgraph does, or internal
- 15. The same endpoint under another designation: the reader is not woken.
- 20. A new shape (a container with its own delta) is spec and engine work, not library syntax.
- 22. Internal to Rust. A native type stored in a frame: `Stored` is written by the engine's macro, which checks each field; a type with `unsafe` of its own lives in a crate without the `forbid`.
- 27. Each process has its own evaluation time; only the order within one link is promised (as two programs over Kafka).
- 28. Request ids do not travel; the link adaptor keeps its own table.
- 40. A failed connect attempt is a state message with its error (as hgraph's WebSocket client).

Run for these points, in hgraph 0.9.37 and in a build of 23 December, with the same results: 15, 16, 17 and the plain change
of branch of 18; not at `2fbf6ec83` itself. All else about hgraph is read in its source.

### 43 to 51: taken as recommended (say so to change one)
**Sockets**
- 43. An adaptor that fails ends its streams with the error; the graph goes on (as in hgraph).
- 44. UDP and multicast get a message type of their own: one piece, one datagram, with the sender's address.
- 45. Open, data and end of one short stream inside one cycle are one change.

**Operations and the plan** (`operations.md`, review plan)
- 46. Users' observers: none in the process; they read the event ring.
- 47. In production the default level is 1, with one cycle in 64 traced.
- 48. Processes are started and restarted by systemd or the site's supervisor; an upgrade matches state by path and field name.
- 49. Programs get a log facility in std, formatted outside the cycle; live inspection is the graph thread's, between cycles.
- 50. A machine setting the host cannot give: `required` for each setting, default a warning.
- 51. "Done" is every case of core and std on hgl-rust; real time on Linux first, macOS by threads, Windows simulated only.

## D. The list of differences from hgraph
Each case where hgraph and a rule differ, with its program; the owner validates each one (C13). It grows with the slices that
compare records (DESIGN.md 18).

The program of the first three is `bill` of `examples.captured_lifetimes` (ERR-8, hgl_spec#645), captured, with `x` = 2, 0, _, _, 3 and `n` = 1, 2, _, 3, _.

| hgraph today | HGL's rule | State |
| --- | --- | --- |
| `try_except_` keeps the child graph and its state. Work due in the failed cycle is dropped, later timers stay | The part stops and its state and timers are gone. A new one starts at the next input tick (ERR-8) | Ruled by the owner |
| `exception_time_series` keeps the node and its state | The same rule as for a graph | Ruled by the owner |
| No setting | `capture{restart: bool}`, default true | Ruled by the owner |
| At a change of target, a child of a list, a tuple or a struct that the new target lacks silently stops being valid; hgraph names a lost child for a TSD only (the program of C16) | It is removed in the delta, as a key of a `dict` is (CTRL-13, hgl_spec#648) | Ruled by the owner |
| A branch, a `map` or a `capture` that holds a sink is dropped where nothing reads its result, and the sink with it | It stays with its sink (FN-3, hgl_spec#643 item 2; hgl-compiler#3016) | To be validated |
| In `stop`, a member of a `map` whose key left still finds the entry valid (the program of hgl-compiler#2151) | The entry is invalid where its own dictionary lost the key (MAP-7) | To be validated |
| Two equal reads of a property of a connection are two nodes: `seen(trade.month)` written twice, with a stateful sink `seen`, runs two sinks (hgl-compiler#5530; `equal_reads_feed_one_sink` of `goldens/signals/signals.hgl` in `hgl_rust_driver`) | A property read lifts a value candidate, and equal lifted calls are one node, so there is one sink (IDX-8, FN-3, FN-6) | Settled by rule FN-3, by the operator (hgl-compiler#5311, comment 258693); to be validated by the owner. That hgraph writes twice was read in its source and is still to be seen in a run |

hgraph is not changed. For the hgraph target the compiler declines `restart: false` with a clear message; a plain `capture`
there keeps today's behaviour until the compiler follows. The text has landed (hgl_spec#645).

### Scheduling in hgraph 0.9.41 and the Rust engine (#3210)

The hgraph and hglrt observations come from the source audit on hgl-compiler#2930 (comment 179704).
The Rust checks use hand-wired graphs and scripted clocks. No hgraph rerun or new baseline record.
All six comparisons await validation under C13.

| Probe | hgraph or hglrt | Rust engine and evidence |
| --- | --- | --- |
| Schedule a tagged wake at +2us and an untagged one at +5us, then call `un_schedule(scheduler)` | Wakes at +5us (#2145) | Wakes at +2us. Only the untagged wake is cancelled (CAP-4, CAP-8). See also [book](../../../runtime/rust/tests/common/waits.rs) with inputs `1 _ 4`. |
| Read `clock.cycle_time` in a late cycle or after UTC jumps | Wall time minus evaluation time, floored at zero | Elapsed steady time since the cycle began (CAP-8). See [a_clock_tells_the_time_of_its_run](../../../runtime/rust/tests/graph/given.rs). |
| Omit the end and request a first tick at `start = latest_end`, then try `start = forever` | Neither run has a cycle | Both start and stop without a cycle (CRUN-2, CRUN-3). See [a_run_without_time_starts_and_stops_its_nodes](../../../runtime/rust/tests/graph/given.rs). |
| Ask for 0s in `start`. Read `is_scheduled_now` there and in `stop` after a failed scheduled evaluation or a run with no cycles | True in these hooks | [Wakes](../../../runtime/rust/src/wakes.rs) reports false outside delivery to the body (CAP-4). With no cycles the wake remains pending. |
| Request a valid wall-clock duration in real time. Separately, make the logger panic on the final count of dropped wakes | Two clock reads. The drop logger swallows the exception. | One UTC read, zero for a rejected delay (CAP-4, TIME-8). A logger panic after a successful stop gives `engine.panic` (CRUN-6). See the [clock and log tests](../../../runtime/rust/tests/graph/given.rs). |
| Run at 149us with the clock at 149us and exclusive end 150us, then ask for the next cycle | Waits for the end unless stopped or woken | Returns `Next::End` immediately (CRUN-2, CRUN-3). See [a_wake_at_the_end_does_not_run](../../../runtime/rust/tests/graph/drivers.rs). |
