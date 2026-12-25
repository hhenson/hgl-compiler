# Review: lifecycle (start/stop, failure, time, feedback, arrivals, replay, checkpoint, determinism)

Reviewed: engine-core.md (25 Dec), rt-proto, against core fmain, spec 1d946aa, hgraph 2fbf6ec83. Findings appended as found.

## Findings (written as found; severity first)

### L1. P2. A Rust panic skips every `stop` hook: breaks CRUN-6 and RUN-4 (engine-core §6, owner table row 8)
- Design: "A Rust panic is an engine fault, caught where the run was called: the run fails, no `stop` hook runs."
- Rules: CRUN-6 "However a run ends, every node that started is stopped, in the reverse of the order they started in."
  RUN-4 "Normal teardown is required after failure." Neither has an exception for a fault of the target.
- Why it bites: owner decision 1 makes native code Rust. A panic in a native function (slice index, `unwrap`, overflow in a
  debug build, a vendor binding) is then not an engine fault but a failed node, and on hgraph the same native fault is a C++/
  Python exception that is reported as that node's evaluation failure and teardown runs. Different observable result
  (`record`'s `stop { _store_put(..) }` never runs, an adaptor's `stop` never closes its link).
- Program: `fn f(x: i64) -> i64 { state n: i64 = 0; when modified(x) { return native_that_panics(x) } stop { log("stopped") } }`
  -> hgraph: failure names `f`, phase evaluate, "stopped" logged. hgl-rust as designed: no "stopped".
- Mend: `catch_unwind` at the node call (the fn pointer boundary, cold path only), turn it into `Flow::Fail` with phase and
  `NodeDesc`, mark the node's own struct poisoned (its `stop` is skipped or run: owner question O3), then the normal stop walk.
  Only a panic inside the engine's own walk is an engine fault.

### L2. P2. `capture` "clears the child's remaining due bits" breaks the due-set invariant for nested instances (§2, §6)
- Design §2: `mark(NodeRef)` "sets the node's bit, the child's bit in its host and the host's bit in its parent, and stops at
  a bit already set." §6: capture "clears the child's remaining due bits".
- Fault (by reading, not run: no prototype has hosts in hosts): the captured child holds a `map`; grandchild g has node n due
  (bit n of g, bit g of the map host's child set, host's bit in the capture child). A node of lower rank fails. Capture
  clears the capture child's word only. Bit g and bit n stay set in Sched. Next cycle a timer marks n: n is already set, the
  mark stops, the host's bit in the capture child is never set, the wake is lost for ever (and "no graph caches a next time",
  so nothing recovers it). The same holds for every abandoned walk that is not the end of the run.
- Also unstated: the failed node's own half-done writes. Its epilogue (net-change count, subscriber marks, `touched` owner
  clear) does not run on `Flow::Fail`; ERR-8 says "Earlier writes remain visible". A dictionary left with `died == now`
  slots and no retire entry, or a non-zero net count carried into the next cycle, ticks falsely or leaks a slot.
- Program: `let c = capture(g, d)` where `fn g(d: dict<str,i64>) -> dict<str,i64> { let a = fails_on_3(d["x"]); map(h, d) }`
  with `h` holding `yield 1s: ..`; make `a` fail in the cycle a key is added; expect the key's 1 s wake on both targets.
- Mend: abandon = one engine routine: walk the failed instance's due summary downwards clearing every level, run the failed
  node's epilogue in "failed" mode (retire, counts, no marks), drain the retire list for that subtree. State it as the rule
  "after a captured failure no due bit below the capture host is set".

### L3. P2. Which nodes run after a captured failure is asserted, not derived, and decides traces (§6 "inference")
- ERR-8: "Capture ends the failed pass without rollback or immediate retry... unrelated outer/sibling work continues...
  Earlier writes remain visible." No rule says whether nodes of the captured graph that do NOT depend on the failed node,
  and were due, still run in that cycle. The design drops all of them ("clears remaining due bits"); they have inputs with
  `stamp == now` they will never see again (a missed tick, not a late one).
- hgraph does the same only by accident of its scan (a stale `schedule[i] == T` is skipped next cycle); it is not a rule.
- With "order inside a level" undefined (TIME-2 "the order of two nodes of one rank is undefined") the set of nodes that ran
  before the failure differs between targets unless ranks are made equal: this is where owner decision 10 needs more than
  "the first failure": it needs the same total order, else the *writes that remain visible* differ.
- Program: `capture(g, x)`, `fn g(x: i64) -> i64 { let a = boom(x); let b = count(x); b }` (a, b same level, a wired first).
  Trace of `.value`: design gives no tick of `b` in the failing cycle and `count` one behind for ever.
- Mend: rule text in core ERR-8: "the nodes of the captured graph not yet evaluated in that cycle are not evaluated in it",
  plus hgl_spec#636's total order. Until then mark the conformance case as target-defined.

### L4. P2. Stop order: a per-instance list equals CRUN-6's per-node order only if an instance never starts twice, and four cases are unanswered (§6)
- CRUN-6 is per node. The design's list is per instance. Equal only if no instance ever starts nodes at two different times.
  Cases the text does not cover:
  a) a `switch`/`if` branch stopped and started again (flip): its place in the list must move to the end; "one block kept per
     branch template" suggests the record is reused in place. Not said.
  b) a child stopped during the run: its `stop` hooks run in reverse rank at once, but §1 "Late erase" frees after the cycle.
     A `stop` failure there is phase "stop" and "escapes every capture" (ERR-8): the cycle is abandoned mid-host; L2 applies.
  c) a `start` that fails at node k of an instance: "up to the number that started". Does node k count as started? CRUN-6
     "every node that started is stopped" is silent on a node whose `start` raised. hgraph: check `start_node`/`stop_node`
     pairing: read, node k is NOT stopped (see hgraph facts below). Must be the same on both.
  d) a failed `stop`: do the remaining `stop` hooks still run, and which failure is reported when an evaluation failure is
     followed by a `stop` failure? CRUN-2: "A failure ... in stopping a node fails the run as at any other end". RUN-4:
     "Normal teardown is required after failure." Nothing on the second failure. Decision 10 covers "evaluation order" only.
- Mend: keep a per-run start sequence number per instance (re-stamped on restart), stop by descending sequence; write the
  three answers (c, d) into core CRUN-6 and test them.

hgraph facts read at 2fbf6ec83 `src/hgraph/runtime/graph.cpp` (for L3, L4): a node whose `start` throws "never really
started" and is NOT stopped; the ones before it are stopped in reverse (l.1366-1423). Stop is best effort: every node gets a
stop attempt, the FIRST stop failure in stop order is rethrown after all (`FirstExceptionRecorder`, l.1480-1552). A failed
captured pass is cleaned by an explicit routine (`retire_failed_pass`, `finish_failed_evaluation`, try_except_node.cpp l.113);
a non-evaluate phase is rethrown through the capture (l.103). `stop` hooks are called with `state.evaluation_time` (suspected: the last cycle's time; the stop routine also has a separate `stop_time`, not traced). Evaluation
order is the node index (`evaluation_cursor`), so "order inside a level" on hgraph is whatever order the builder was given.

### L5. P2. Real time: rt-proto's clock breaks CRUN-5, CSVC-1 and CAP-4; engine-core does not say how T is picked in real time
- rt-proto `engine.rs`: `self.et = wall_clock_us().max(self.et + 1)` for every cycle, timers included, and
  `Ctx::schedule` is `Instant::now() + delay`.
- CRUN-5: "a cycle runs when the host clock reaches its scheduled time". CSVC-1 item 2: "Where a scheduled time is no later
  than that time, the next cycle is the scheduled one, at its own time". CAP-4: a `duration` is counted from the evaluation
  time; only `on_wall_clock: true` is "the later of the evaluation time and `clock.now`".
- Shown by reading: `yield 1s: clock.evaluation_time` gives S, S+1s, S+2s exactly on hgraph and by rule; rt-proto gives
  S+1s+jitter and drifts (each delay starts from `Instant::now()`, a second clock that NTP does not step).
- CSVC-1 item 1: "Where the clock has not reached that time, the cycle runs when it does": after a backward clock step, or
  two cycles within 1 us, rt-proto runs at once at `et + 1`, ahead of the clock. The rule says wait.
- engine-core §2 "Pick T" has no real-time text at all: no wait, no `end`/`length` (CRUN-2), no host stop, no
  `on_wall_clock` wake (absent from the whole document), no join between the heap of hints and the proactor's one wait.
- Mend: one queue, in evaluation time, the engine-core heap. The proactor's wait takes the first live hint as its deadline.
  T = hint time if hint <= max(clock, prev + 1us), else that max once the clock reaches it. Wall-clock wakes are a second
  kind of hint in the same heap. rt-proto's `fire_timers` -> `Arrival::Timer` path goes.

### L6. P2. Stale hints are dropped only at the top of the heap: a re-armed time-out grows the heap without bound (§2 Timers)
- "Before choosing the next cycle the engine drops hints whose node no longer holds that wake." Only the top is examined.
- Program: `when modified(x) { schedule(s, 30s, tag: "idle") }` at 1M ticks/s: CAP-4 "One asked for under a tag replaces the
  pending wake of that tag": one pending wake, but 30M dead `(time, NodeRef)` hints (480 MB) and a log(30M) push per tick.
  The commonest timer pattern in an adaptor. By reading; not run (timers are not prototyped: §9).
- Mend: the scheduler state keeps its hint's heap position (indexed heap, remove in place), or one hint per node for its
  earliest wake, re-pushed only when the earliest moves earlier. State the bound: hints <= pending wakes.
- Also missing: CAP-4 "Wakes delivered in that cycle are no longer pending when the node runs" and `is_scheduled_now` "stays
  true for the rest of that evaluation after `un_schedule` or `reset`": needs a "delivered now" time in the scheduler state,
  set when the hint fires, apart from the pending list. Not in §2.

### L7. P2. "The first failure in evaluation order" is not one node across targets, nor across 1 and N threads (§6, §7)
- §6: "with unique ranks 'the first failure in evaluation order' ... is one node." Unique in one engine only. TIME-2: "the
  order of two nodes of one rank is undefined." hgraph's order is its builder's index order. Unless the compiler emits the
  total order in the node IR and BOTH targets take it, two same-level failures name different nodes.
- Children of one host: §3 walks "the source's `touched`" (order of this cycle's writes). §7 merges threads "in slot order".
  Two children failing in one cycle: the first differs between 1 thread and N, inside this design. hgraph's order between
  keys is a third one. §9 lists "rank between a `map`'s children" as a risk with no mend.
- Program: `map(boom, d)` with `d` given `{"b": 0, "a": 0}` in one cycle (both divide by zero): which key does the failure
  name? And `let p = boom(x); let q = boom2(x)`.
- Mend: node IR carries `seq` per node (the total order); children are visited in a stated order (ascending key is the only
  one independent of history and of slot numbers; costs a sort only when >1 child is due). Decision for the owner O2.

### L8. P2. Record and replay of a real-time run: no rule, no design, and rt-proto hides a batching policy that decides cycles
- Rules have `replay`/`record` for an eval's inputs and result only (execution.md). CRUN-4 promises the same cycles only
  "where no node reads the host clock", in simulation. Nothing says what a real-time run must log to be replayed. CSVC-1
  item 5: "nor is an order between the arrivals of two instances".
- A replay equals the run only if these are logged per cycle: T; per channel instance the count pending "as the cycle
  began" (CSVC-3) and their bytes; each `clock.now` read; each `on_wall_clock` wake's time; the host stop. Engine-core's one
  line ("take arrivals from the adaptor queue into their source nodes") is the tap, and has none.
- rt-proto `collect()` cuts a batch before a second `Opened` and at the queue's capacity: unruled policy that changes which
  cycle an arrival is in. Either it is a rule (then hgraph does it too) or it is logged.
- Mend: an arrival log `(T, instance, n taken-from-pending)` written at the tap; replay is a simulation whose adaptor
  reads that log; conformance: record on hgl-rust, replay on hgraph and back, equal traces.

### L9. P2. Determinism: three holes (§1, §3, §6 checkpoint)
1. Order of a `dict`/`set`. CTRL-12: "A set and a dictionary promise no order." formatting.md: "a set and a dictionary are
   written in the order a `for` over them visits". So `format(d)` and a `for` that keeps the last differ between hgraph and
   the slot table (free-list reuse), and after a checkpoint restore unless slot numbers AND the free list are restored
   (§6 stores "keys in slot order" only). execution.md demands the restored run be "the same as the uninterrupted run".
   The hash index must never be iterated and its seed must be a constant (std `RandomState` differs per process): unstated.
2. Float. Rules fix IEEE for division only (NUM-*). `reduce` over a dict is "in any order and grouping" (mapping.md:151): a
   float sum depends on tree shape; the tree is "grown by adding a root", so it depends on history and is not in the
   checkpoint list. Transcendentals come from the platform libm on hgraph and from Rust std on hgl-rust: last-bit
   differences across targets and machines. State: no `mul_add`, no fast-math, one libm in the value-rules crate.
3. Delta order: `touched` is in write order; a delta's `for` therefore depends on evaluation history. Same remedy as 1.
- Program: `fn f(d: dict<str, f64>) -> str { format(reduce(add, d)) + format(d) }` fed `a,b,c`, remove `b`, add `z`, add `b`;
  compare traces on both targets and across a checkpoint at each cycle.

### L10. P2. Checkpoint list is short of what the rules already imply (§6)
- Missing: the start-order list of instances (CRUN-6 after restore); slot numbers and free lists (L9); the `reduce` tree's
  shape; CAP-4's per-node dropped-wake count ("their count is logged when the node stops") and warned-once flag; the
  delivered/pending split of wakes; pending arrivals and their `max_pending` count (CSVC-2 item 2); activity bits
  (`passivate`); `started_at`/`rebound_at`.
- Rules silent: TIME-6 "Initializers do not overwrite restored state. Cache is ... initialized on every start using
  available restored state." Does a restore run `start` hooks (and so re-open links, re-`schedule(0s)`)? If yes a restored
  node's `schedule` in `start` duplicates a restored pending wake. The design says only "`init` is apart from `restore`".
- Test: every lifecycle test below, run once whole and once split by a checkpoint after each cycle; outputs and logs equal.

### L11. P3. Smaller
- `stop` hooks' evaluation time is unstated in the design; hgraph gives the last cycle's (the start when there was none);
  a host stop an hour after the last cycle shows the difference through `clock.evaluation_time` in `stop`.
- Feedback: "schedules T + 1us" must not make a cycle at or after `end` (CSVC-5 item 3: "a value due then is not
  delivered") and must not keep a host-stopped run alive; in real time the delivery cycle is at T + 1us exactly, not at the
  clock (L5). The feedback's holder must die with its instance's `gen`, else a value reaches a new occupant.
- A window's expiry hint makes a cycle ("its generated `expire` runs before the walk"): a simulation with no `end` then
  ends later than one where expiry is lazy. No rule quoted for either; hgraph has an expiry queue (rfc_0007). Needs a rule.
- rt-proto `Graph` has no start, stop or failure result, and pending arrivals at stop are dropped silently: fine for the
  I/O experiment, but nothing prototyped covers CRUN-2's "Any cycle under way is completed and no cycle follows".
- `Time = i64` in engine-core, `et: u64` in rt-proto.

## Topic table

| Topic | Rule | engine-core / rt-proto | Missing | Test (both targets) |
| --- | --- | --- | --- | --- |
| Start/stop symmetry | CRUN-6, RUN-4 | per-instance list, reverse rank | restart moves place; failed `start` (L4) | nodes log in `start`/`stop`; a `switch` flips twice; compare log order |
| `stop` after failure | CRUN-6, RUN-4 | walk stops, then stop walk; panic: none | L1; failing `stop` after failing eval | node 3 of 5 fails; `stop` of 5..1 logged; then a `stop` that fails too |
| Failure in nested child | ERR-4, ERR-8 | host returns `Fail` | start/stop failure of a child "escapes every capture": abandon path (L2) | `capture(map(f, d))`, `f` fails in `start` for key "x" |
| `capture` | ERR-7, ERR-8 | clears due bits | L2, L3 | L2 and L3 programs |
| Two failures | hgl_spec#636, TIME-2 | unique rank | L7 | L7 programs |
| End of simulation | CRUN-2, CRUN-4 | first live hint | window expiry, feedback at `end` | `yield` chain with last wake withdrawn: no cycle at its time; output length |
| Real time | CRUN-5, CSVC-1 | none / wall clock | L5 | integration test: `yield 10ms` x100, times exact multiples |
| Timers, withdrawn wakes | CAP-4, CRUN-4 | lazy hints | L6 | child of a `map` un_schedules; assert no cycle (count cycles by a root `record`) |
| Feedback | CSVC-5, TIME-2 | Sched holds value | L11 | service loop; value published at `end - 1us` is not delivered |
| Arrivals | CSVC-1..3 | taken before the walk | which are "pending as the cycle began" when taken lazily by `wire(x)` | adaptor offers 3 during a slow cycle: `wire` 1 per cycle, `burst` 3 in one |
| Record/replay | execution.md | none | L8 | record live, replay on the other target |
| Checkpoint | TIME-6 | list in §6 | L10 | split-run equality |
| Determinism | CRUN-4, CTRL-12 | rank order | L9 | L9 program on two machines and both targets |

None of the programs above was run: no prototype has hooks, capture, timers or hosts in hosts (§9 says so). L2, L6, L7 are by
reading the design text; L1, L4, L5 are quoted rule against quoted design.

## For the owner
- O1. After a captured failure, do the other nodes of the captured graph that were due still run in that cycle: a) none
  (hgraph today), b) those not downstream of the failure; recommend a, written into ERR-8.
- O2. Order between two children of one `map` due in one cycle (decides the first failure): a) ascending key, b) order of
  the cycle's writes, c) undefined; recommend a.
- O3. A node whose `start` failed: a) is not stopped (hgraph), b) is stopped; recommend a, written into CRUN-6.
- O4. A `stop` that fails: a) the rest still run and the earliest failure of the run is reported (evaluation before stop,
  then stop order), b) stopping ends there; recommend a.
- O5. Order a `for` and `format` see in a `dict`/`set`: a) stays undefined and conformance never depends on it, b) insertion
  order, a key added again goes last; recommend b (it is the only way to "identical results on both targets").
- O6. Float results across targets: a) bit-equal for + - * / and sqrt, a stated tolerance for the rest and for a `reduce`
  over a `dict`, b) bit-equal everywhere through one shared library in both targets; recommend a.
- O7. A panic in native Rust code: a) that node's evaluation failure, teardown runs (as an exception does on hgraph), b) an
  engine fault with no `stop` hooks (the study's row 8); recommend a.
- O8. `clock.evaluation_time` in a `stop` hook: a) the last cycle's time, b) the end time; recommend a (hgraph).
- O9. Does resuming from a checkpoint run `start` hooks: a) yes, with restored `state` and pending wakes kept as restored,
  b) no; recommend a, with `schedule` in `start` replacing a restored untagged wake of the same time.
