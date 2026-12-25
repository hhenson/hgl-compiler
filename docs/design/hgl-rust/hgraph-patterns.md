# hgraph's core patterns, for the `hgl-rust` engine

**Study, 25 Dec 2026. Nothing here is agreed.** hgraph at `2fbf6ec83` (the clone's HEAD, `2fa764918`, is 189 commits older; only the [H-] items below rest on it); compiler `1ffba3f61`;
core `5c2b628`; spec `1d946aa`. Compared with `engine-core.md` (240 lines, 09:17) and `node-ir.md` (219 lines, 08:59), unchanged when this was finished.
Verdicts follow the **behaviour** (owner, 25 Dec: the behaviour must be achieved, the implementation is tuned to Rust).

How far each statement is checked:
- **[R]** read by me in the source or document at `2fbf6ec83`. **[H]** from a helper's reading at `2fbf6ec83`, not re-read by me.
- **[H-]** references only: a helper's reading at `2fa764918` plus its check of the changes up to the pin (two changed hunks unread).
- "(inferred)" marks a reason nobody wrote down. Nothing was built or run. Counts of fixes are keyword matches on commit subjects: a ranking, no more.
- Paths: `AR` = docs/source/developer_guide/architecture.rst, `ND` = …/nested_graphs.rst, `GW` = …/graph_wiring.rst, `DS` = …/data_structures,
  `TSR` = DS/plans_and_ops/time_series.rst, `FC` = DS/forwarding_chains.rst, `LS` = DS/linking_strategies.rst, `BV` = …/binding_vocabulary.rst.

## A. Building against running

### 1. Wiring is a phase of its own
- Problem: user code runs once; the run needs one flat ordered graph. Behaviour: a built graph is fixed; "Restart is not supported by design (ruling 2026-07-04)" (AR, Lifecycle Teardown) [H].
- How: `Wiring` collects instances; `finish()` resolves, prunes, ranks, turns pointers into indices and gives a reusable `GraphBuilder`; graphs flatten, only nodes survive [H].
- Why: "rank is only known once the whole graph exists" (GW, Identity at wiring time) [H]. Without: add-order was taken as rank order, "the fragility" the rank pass removed (same) [H].
- Cost: heavy allocation at wiring only. **Rust: REFINE.** The compiler does it; start-up keeps a small assembler for what launch `const`s decide (agreed point 6).

### 2. Equal calls are one node
- Behaviour: equal value-producing calls share one node; sinks never; a passive use is part of identity. Tests "identical nodes are interned to one", "identical sink nodes are not interned" [H]. HGL: "Equal calls share one node" (functions-and-phases.md:182) [R].
- How: `add_node` interns on (definition, inputs, scalars) [H]. Why: sinks "each must run for its own side effect" (GW, The shared core) [H].
- Without: `a + passive(b)` and `a + b` became one node (84d91529d, hgraph#2339) [H]: every fact that bears identity must be in the key.
- **Rust: KEEP the rule, REFINE the place.** Compile-time for known constants; at start-up for launch `const`s, comparing values with the sign of zero and NaN as HGL has it. See gap G1.

### 3. Only what a sink reaches exists
- Behaviour: "A top-level graph without sinks is empty" (GW:120) [R]; pruned nodes get no life cycle (d059a5245, 2026-10-07) [R].
- HGL said otherwise when this was read: "A node runs whether or not its result is read" (functions-and-phases.md:174) [R]. **The owner has since ruled as hgraph does** (25 December, hgl_spec#643): an unused node is wired out, and `null_sink` keeps one.
- One difference stays: a branch, a `map` or a `capture` that holds a sink is kept though its own result is not read (hgl_spec#643, item 2); hgraph drops it with its sink.
- **Rust: KEEP**, in the plan: the assembler leaves such a node out at start, since a launch constant can decide what is used. The running engine has no such pass.

### 4. Signatures, resolution and overloads
- Problem: bind generics and choose one candidate from an open set. Behaviour: "Resolution is deterministic … no decision is ever made from hash-map iteration order" (operators.rst) [H]; `REF[X]` matches `X`, a reference is seen only where declared (RFC 0036) [H-].
- Why at run time: "the candidate set is open … the winner depends on the runtime-interned schemas" (operators.rst) [H]. Without: `debug_print` over a map printed reference tokens (#847) [H].
- Cost: two resolvers that must agree, fixed again and again [H]. **Rust: NO LONGER NEEDED.** The analyser resolves all of it.

### 5. Builders: recipe apart from instance
- Behaviour: none of its own. How: an interned type record (schema, plan, ops) per node kind makes many instances; a nested graph's builder is its child template [H].
- Why: "the shared recipe, not the runtime state" (DS/schemas/graph.rst) [H]. **Rust: KEEP** (engine-core's plan and template are this).

## B. The cycle

### 6. Rank order and one pass
- Behaviour: a node runs at most once a cycle, after all it reads; a wake for a node not yet reached runs in this cycle (AR, Graph Flattening And Order) [H]. HGL TIME-2 [R].
- How: Kahn's sort, ready nodes in a queue, "insertion order breaks ties", push sources first (graph_wiring.cpp:1086-1164) [R]. Each node has three times (`notification`, `scheduler`, `children`); the loop visits **every** node and takes their least twice (graph.cpp:1700-1737) [R].
- Backward edges are allowed in three declared cases only (feedback, output forwarding, a capture's paired source): "Anything else pointing backward is a wiring bug" (AR:284-330) [H].
- Why no check of a backward wake: "protected with wiring/compiler tests rather than additional production checks in the scheduling hot path" (AR, Graph Scheduler) [H].
- Without: a wake for a node already passed is set to `now` and never read again (graph.cpp:1092) [R]; AR says it should be "an invalid graph", the code drops it [H]. Cost: work by number of nodes, in every graph and child, every cycle.
- **Rust: KEEP the order, REFINE the walk** (engine-core's due set, with the backward wake reported). The order inside a level: gap G2.

### 7. The steps of a cycle and the two queues of callbacks
- Behaviour: order is evaluation, after-callbacks (last in first out), then before-callbacks of the next cycle (first in first out); a failed evaluation still drains the after queue. Tests "one-shot evaluation notifications fire at cycle boundaries", "a failed evaluation still drains its after notifications" [H].
- Why: "even a partial graph evaluation must run the after queue before teardown" (executor.cpp:847) [H]. No pass clears deltas: reads compare a time with the cycle's (AR, Notification Propagation) [H].
- **Rust: KEEP the absence of a clean-up pass; REFINE** the callbacks into engine-owned lists (retire list, window deadlines). User-visible hooks: gap G9.

### 8. One clock, three ways to drive it
- Behaviour: evaluation time never goes back; no scheduled cycle is skipped; `end` is exclusive; an idle simulation ends, an idle real-time run waits. Tests "the end bound is exclusive", "stepping over due work is refused, not silently dropped" [H]. CRUN-2 to 5 [R].
- How: run state lives in the executor; the clock is a read-only view; in simulation `now` is evaluation time plus time spent in the cycle [H].
- Why one object: "there is deliberately no separate EvaluationEngine/EvaluationClock object (recorded decision)" (executor.h:2-5) [H].
- Without: `step()` "could destroy scheduled work with no error and no trace" (907fb64b1) [H]. **Rust: KEEP.** The third mode, stepped from outside, is what a child process or an embedding needs: gap G10.

### 9. Push sources first, pull sources by time
- Behaviour: one sender's values arrive in order; they enter at the start of a cycle, before every node, at a time the engine chooses; no order across sources. Test "push sources form the runtime prefix across implementations" [H]. CSVC-1 [R].
- How: the queue stores, then wakes ("Work is always stored before notification", real_time_adaptors.rst) [H]; a flag makes the cycle evaluate **all** push nodes (graph.cpp:1658-1692) [R]. Push sources are refused outside real time [H].
- Why: "One queue is one order … Several push sources cannot promise that at any price" (RFC 0027) [H]. Without: an unbounded queue lets "broker rate … determine graph memory use" (RFC 0015) [H].
- **Rust: KEEP** (it is CSVC-9/10 and agreed point 5); REFINE: evaluate only the sources that hold something.

### 10. Life cycle and its symmetry
- Behaviour: start in rank order, stop in reverse; a start that fails stops only what started, and the node that failed gets no stop; every stop is tried. Test "a node's own start exception skips its after-start notification" (test_lifecycle_observers.cpp:406, title [R], assertions [H]). CRUN-6 [R].
- Why: "downstream nodes should be stopped before the upstream nodes they depend on" (AR, Lifecycle Ordering) [H]. A fixed child starts inside its host's start (nested_graph_node.cpp:303-311, try_except_node.cpp:55) [R].
- Without: stop left dynamically activated inputs active (58f991cbf, hgraph#2006) [H]. **Rust: KEEP.** See gap G3.

### 11. Scheduler and alarm
- Behaviour: every time asked for fires; a tag replaces its earlier wake; a wake outlives an earlier evaluation caused by an input; in start `now` may be asked, later only the future. Tests "a wake that is not in the future is reported, not kept", "single-shot scheduler: a wake survives an earlier input-driven evaluation" [H]. CAP-4, CAP-5 [R].
- How: a sorted list of (time, tag) in the node, only where the node asks for one; the earliest feeds the graph's `scheduler` time [H].
- Why: "Nodes that do not require scheduling must not allocate or carry scheduler state" (AR, Node Scheduler) [H]. A wall-clock wake already due becomes the next cycle, never dropped: "dropping the alarm silently kills a self-rescheduling chain" (node.cpp:128-135) [H].
- Without: a start-cycle wake was overwritten by a later request (337596e6d, hgraph#2001) [H]. **Rust: KEEP** (engine-core has it); wall-clock wakes: gap G8.

### 12. Windows expire though their source is silent
- Behaviour: a value at `t` leaves at `t + range + 1us` with nobody ticking (RFC 0007) [H]. How: one heap of deadlines at the root, evaluated after the push sources (graph.cpp:1695) [R].
- Why: "Add no scheduler state to producer nodes" (RFC 0007) [H]. Without: "values 1,2,3 used to remain visible until t=20s" (same) [H]. **Rust: KEEP** (engine-core: one hint per window).

### 13. A cycle can pause and go on
- Behaviour: a paused cycle resumes at the same time on the node that paused; only `mesh_` uses it; at the root it is an error [H]. How: evaluation returns a bool, the loop's index is the cursor (graph.cpp:1623-1631) [R].
- Why: "the substrate the mesh_ engine is built on" (DS/overview/execution_layer.rst) [H]. **Rust: LATER** (the word "mesh" is not in the pinned spec [R]). `mesh` will come (the owner, 25 December), and ranks between children then change at run time. A member's due word is already such a cursor: `dynamic-children.md` section 5.

## C. Endpoints

### 14. The output owns, the input borrows
- Behaviour: binding and activating are silent: a reader bound to a valid output sees valid, not modified, and is not woken. Test "TSInput activation subscribes without notifying for an already-valid target" [H]. Bound, valid and active are independent (BV) [H].
- Why: "It does not allocate an independent output-payload copy" (TSR:306) [H]. Cost: each input is its own object, with a link, two notifiers and a lazily made tree [H].
- **Rust: KEEP the behaviour, REFINE** to an offset read (engine-core §1).

### 15. Activity is the reader's; the node's gate is validity
- Behaviour: a passive input wakes nobody and stays readable; a woken node runs only if its required inputs are valid, else the wake is dropped (node.cpp:987) [R]. "eval does not re-poll modified flags" (node.cpp:1324) [R]. TIME-3, TIME-4 [R].
- Without: activity lost when storage was replaced (f443c788d, #2056) [H]; keyed activity across re-points took 12 commits (hgraph#2115) [H-].
- **Rust: KEEP the behaviour.** engine-core moves the filter into the reader's prologue and gives its reason (a wasted wake costs about 6 ns). A changed pattern with a stated reason.

### 16. Valid and modified are times
- Behaviour: valid = has a stamp; modified = stamp is this cycle's. `all_valid` is **one level deep** (test "all-valid on a nested list is a one-level check") [H]. A set or dictionary that ticked empty is valid [H]. A clear wakes active readers, which then read invalid and **not** modified [H].
- Why: modified "must be an O(1) query — consumers test it on every active input on every tick" (DS/schemas/time_series.rst:160) [H].
- Without: a bundle with an unset field read `{'a': 7, 'b': 0}` (483b8dbdf); ruling of 2026-07-06: unset "must never surface as a default value" [H].
- Cost: 48 bytes of tracking a level [H]. The time of a clear is not kept on the stamp, so libhglrt carries a loss record (node-ir.md §4) [R].
- **Rust: KEEP; REFINE** as engine-core does (a negative stamp keeps the time of the loss).

### 17. Sampled
- Behaviour: a reader whose target changed, or whose branch started, sees the held value as this cycle's change, once; the producer is untouched; a passive input is not sampled. Tests "switch_: … a swap samples the held input", "… does not sample a passive held input" [H]. TIME-10 [R].
- Why: "This is not polling, periodic sampling, or a second copy of the source" (BV:81) [H]. Without: an idle evaluation saw an old delta (d3a83ebe8); a sibling's tick made an unchanged child look re-pointed (f38c2937b) [H].
- Cost: the most reworked area of the endpoints [H]. **Rust: KEEP the behaviour; REFINE** to `started_at` and `rebound_at` (engine-core). Gaps G4 to G6.

### 18. Delta: net per cycle, cleaned lazily
- Behaviour: many writes, one tick, the final value; added and removed never overlap; a removed item stays readable in its cycle; erase then restore reads modified; add then erase on a valid dictionary ticks nothing. Tests "TSD delta window survives a stale child record within the cycle" and the erase/restore cases of test_ts_output.cpp [H]. TIME-7, END-5 [R].
- How: bit masks per slot, reset at the first write of a later cycle; a scope holds a node's notifications until its writes are known not to cancel (node.cpp:1351) [H].
- Why: "Because reads are cycle-gated, a stale delta is never observable" (TSR:1836) [H]. Without: rebasing on an old record "would erase sibling marks already recorded this cycle" (issue #38) [H].
- Cost: resetting touches every word of capacity, not the changed slots [H]. **Rust: KEEP; REFINE** to engine-core's `touched` list and net count.
- Trap to keep: "Netting covers membership, not the state of a retained child" (TSR:1263) [H].

### 19. The kinds and what each adds
| Kind | Adds | Rust |
| --- | --- | --- |
| TS, SIGNAL | value and stamp; SIGNAL a tick with no value | KEEP |
| TSB | fields in place, unset fields by hidden validity words | KEEP (struct) |
| TSL | fixed: strides; growing: grows and is cut only at the tail ("That shape is TSD[int, C]", RFC 0031) | KEEP |
| TSS | key slots, added and removed | KEEP |
| TSD | a child per slot; a key may exist with **no value**; membership and value are two planes; a key set readable on its own | KEEP, see G7 |
| TSW | ring or queue with times; one change a cycle; expiry by deadline | KEEP |
| REF | a designation as a value | section D |
All [H]. `contains` and `is_empty` are ordinary nodes; built-in outputs were "Not ported": the saving "mattered at Python node costs, not at C++" (LS:678) [H-].

### 20. Null is a state of the value, not of the time series
- Behaviour: a null is a valid tick; silence is none; an invalid source "does not become a valid null" (RFC 0050) [H]. TYPE-15 (cited in TIME-1 [R]; its own text not read).
- Why not a "valid but null" endpoint: it "touches every atomic read and write" (RFC 0050, Alternatives) [H]. **Rust: KEEP** (`Option<T>` as the payload).

## D. References

### 21. A reference is an opaque value that names an endpoint
- Behaviour: stored, emitted, compared, never dereferenced by a node; equality is by what it names now; one whose target is gone equals the empty one [H-]. TIME-10 [R].
- Why: "A reference passes a handle to a time-series rather than its value, used to rebind what an input points at without copying data" (user_guide/cpp/authoring_nodes.rst:869) [H-].
- Cost: five words, a shared lifetime guard and a subscription for each new one [H-]. **Rust: REFINE** to engine-core's `{root, path, slot, gen}`.

### 22. A reader follows the reference; a change looks like a tick
- Behaviour, all of it required of the new engine [R at FC:100-112, 195-242 unless marked]:
  1. One record a cycle, compared at the cycle's boundary (P4). Ending the cycle where it began "is not a move" (P6); a node already woken may run and read `modified() == false`.
  2. On a keyed change `removed = prior \ current`, `added = current \ prior` (P5); below the link a dictionary step is matched by key, a list step by index: "A slot is never carried from one producer to the other".
  3. An active dictionary child "is identified by its key (hgraph#2115)"; a key that is absent is awaited.
  4. A target that goes away wakes active readers once: invalid, not modified [H-]. A stop is silent and readable to the end of its cycle (P7) [H-].
  5. Membership removals include a key that never had a value (24045d231, 2d5d794d3; test "A reference reader is told that a key without a value was removed") [H-]; LS still says the opposite.
- Why: "Retargeting therefore must LOOK like a tick to consumers" (LS:576) [H-].
- Without: reading link by link cost "18 links took 1.2 s; 100 links did not finish in ten minutes" (FC, What is wrong today) [H-]; a re-point by search cost 14 s at 32,000 keys, 2 ms by lookup [H].
- Cost: the largest class of runtime fixes by subject (lifetime, wrong delta, lost wake, lost activity) [H-]; an interior re-point still does not resubscribe the outer reader (hgraph#2264, FC:153) [R].
- **Rust: KEEP every rule above; the links, alternatives and proxies are NO LONGER NEEDED** if a designation is read through (engine-core §3). Gaps G4 to G6.

### 23. References are invisible unless declared
- Behaviour: a generic parameter binds the dereferenced type at every depth (RFC 0036) [H-]. Without: "sixty-four places have to agree" (same) [H-].
- **Rust: NO LONGER NEEDED** in the engine: FN-16 and the analyser decide it.

## E. Nested graphs

### 24. A child graph: template, in-place storage, no stubs
- Behaviour: a child reads outer endpoints by identity, never a copy; a removed child is stopped at once and stays readable for that cycle. Tests "map_: removed children stop before their source slot erases" [H]. MAP-7 (as engine-core cites it; its text not read by me).
- Why no stub nodes: "boundaries are wiring-only values, compiled into binding specs" (ND:260) [H]; a copying terminal "would give the passed-through series a new identity" (ND, Boundary) [H].
- Cost: a branch flip is 38% construction, 18% stop, 10% start, and 10% evaluating the branch (RFC 0048) [H]. **Rust: KEEP** (engine-core's slab and links).

### 25. The parent wakes for its child
- Behaviour: a child due by its own timer runs though the parent was woken by an input (#175); after a captured failure, later alarms of skipped nodes are kept (#2252) [H].
- How: the child's next time is held in the child, in the parent's wake tree and in the node's `children` time [R: graph.cpp:265, 347].
- Without: "the wake-up was lost permanently" (45c0b349c) [H]. **Rust: REFINE** to engine-core's one bit per level; the first behaviour above is its test. The second (hgraph#2252) has no counterpart in Rust: a captured part ends with its failure (29).

### 26. `map`: one child a key
- Behaviour: a new child samples its inputs in the cycle it is made; a key that returns in a **later** cycle gets a fresh child (test "map_: a removed key re-added later gets a fresh child instance"); children run in slot order; an entry leaves the result when its child does or when the child's result goes invalid [H].
- Remove and add in **one** cycle: the key set nets it out, so the child keeps its state (inferred by the helper from code; no test) [H]. `mesh_` builds a new one (hgraph#2373) [H]. The map can also reuse a stopped graph it finds in the slot (map_node.cpp:813-858) [R]; whether that is reachable is not shown: Q2.
- **Rust: KEEP** (engine-core agrees with the map).

### 27. `switch`
- Behaviour: a flip stops the old branch and starts a fresh one; switching back gives fresh state; a silent new branch reads invalid, the old value withdrawn; a branch that returns a reference publishes one change a cycle and never passes through the empty one [H]. CTRL-2 (as the compiler's target document cites it [R]).
- Without: "Any switch_ whose output is a REF went silent after its first branch change" (b2e3bf66f, #650) [H]. **Rust: KEEP** the behaviour.

### 28. `reduce`
- Behaviour: only valid members count; no zero given: empty stays invalid, one member passes through; a zero is never an operand of two or more. Tests "reduce: omitted zero leaves empty invalid and bypasses the combiner for a singleton" [H]. RED-2, RED-6 (rule heads [R]).
- How: tree form, the last leaf moves into a hole; ordered form, a chain cut and grown at the tail, surviving links keep their state [H].
- Without: the ordered chain rebuilt on every change of length: 4,000 elements 10.3 s, then 12 ms (8fcd0ac68) [H]. Cost: a combiner "several hundred bytes for a value of eight bytes" (RFC 0047) [H].
- **Rust: KEEP the rules; REFINE**: where `f` is a lifted value function, cells and no child graphs (RFC 0047 stage 1). engine-core has the tree only.

### 29. `try_except` and capture by key
- Behaviour: the failed child is kept, not stopped or reset; its result "is unspecified and may remain observable"; start and stop failures escape (error_handling.rst, Model) [H]. ERR-8 (as engine-core cites it).
- **Rust: DIFFERS** (the owner, 25 December; hgl_spec#645). A failure ends the captured part: it stops and its state and timers are gone. A new part starts at the next input tick, unless `restart: false`. `capture` of a node means the same as `capture` of a graph with that node alone. OPEN.md part D has the three entries for the list of differences; DESIGN.md 13 the mechanism.

### 30. `mesh`, `component`
- `mesh`: instances that depend on each other settle in one cycle by re-ranking; a cycle is an error [H]. **LATER** (pattern 13): it is not in version 1, and `dynamic-children.md` section 5 says what room is left for it.
- `component`: no nested graph, an identity for recording: "Instances that share one id share its recordings" (component.h) [H]. **Rust: KEEP the idea** as the node path a checkpoint names.

### 31. Feedback
- Behaviour: the value fed back is seen one smallest step later, and that cycle exists because of it; silent with no default; a passive read lets a loop come to rest. Tests "stdlib feedback without a default is initially silent" [H]. TIME-2 [R], CSVC-5 (rule head [R]).
- How: a sink copies the cycle's **delta** into a source's state and wakes it; the edge has no rank [H]. Why a delta and not the value: not stated (inferred by the helper: to replay adds and removes). **Rust: KEEP.**

## F. Around the graph

### 32. Services, shared outputs, context
- Behaviour: clients and implementation meet by path, so all clients of a path share one; keys are counted and leave with their last client; a re-added key never shows a stale value. Tests "service subscription keys are reference counted across captures", "successive subscription keys are published in order" [H].
- Why: "everything funnels through `schedule_node`" (services.rst, boundary model) [H]. A delay is added only where a cycle needs it: 0, 1 or 2 cycles, decided while wiring (RFC 0014) [H].
- Without: a one-cycle delay went unseen because the test asserted values, not cycles, "which is precisely why the latency went unnoticed" (RFC 0012) [H].
- Context is resolved while wiring: it "adds no runtime context relay, global lookup, or per-child allocation" [H]; the helper infers it needs no engine feature beyond boundary inputs. Whether HGL has an equivalent was not determined here.
- **Rust: KEEP the rules** (SVC, CSVC); the design is the services study's. Several hgraph documents on service timing are stale against RFC 0014 and the tests [H]: take the tests.

### 33. State, recordable state, record and replay, checkpoint
- Behaviour: state lives as long as its node, and is never reset because nothing restarts; a start hook sees restored state and may not overwrite it; restored inputs "are not new events" [H]. TIME-6 [R].
- A checkpoint is taken only between cycles and holds outputs with their **original times**, recordable state, pending wakes, activity, keys with slots and the order of free slots; no deltas, no queues, no plain state [H].
- Why: "Current node outputs are the values future ticks observe"; applying images by ordinary writes "creates ticks, schedules downstream nodes, destroys original modification times" (RFC 0023) [H].
- Without: a restored store iterated (3,0) for (0,3) and an order-sensitive reduce gave 40 for 76 (ff9e5ab04) [H]. Replay is a source node on engine time, no second clock [H].
- Not covered by hgraph: no checkpoint code in the service nodes and no test of a service inside a recovered component [H].
- **Rust: KEEP.** engine-core §6 lists most of it; the order of free slots: gap G11.

### 34. Errors
- Behaviour: capture is chosen while wiring and paid only there; a clean run never ticks the error; the error names the node that raised, never its host. Tests for hgraph#2253, #2259 [H]. ERR-4, ERR-5 (as the two documents cite them).
- **Rust: KEEP**; a failure is a value (engine-core §6), and "the first failure in evaluation order" rests on gap G2.

### 35. Injectables and the run's store
- Behaviour: a node gets what its signature names, and storage only for that. Why: "dependencies are defined as a function input that advises the runtime what is required" (injectables.rst) [H]. TIME-8 [R].
- The store is copied per run: it is what "lets distinct runs proceed on distinct threads"; "there is no thread-local anywhere in the runtime, ruling 2026-09-05" (AR, Global State Lifecycle) [H].
- Without: setters at wiring "silently ignored … a failure of design" (d809ff638) [H]. **Rust: KEEP** (node-ir's capabilities; one store a run).

## G. Types and memory

### 36. Schema, plan, operations, view
- Behaviour: equal schemas are one pointer; a value with no hash fails, it never returns a made-up one [H].
- Why apart: "Separating allocation from construction is what lets the runtime mix strategies — heap, arena, pool, inline storage" (DS/plans_and_ops/index.rst:35) [H]. Why erased: types "are not all known to the execution loop" (DS/unified_type_erasure.rst:11) [H].
- Cost, measured there: an erased scalar read 10.2 ns, a child of a fixed composite 59.3 ns [H].
- **Rust: REFINE.** Typed code for nodes (the compiler knows); one erased path kept for what is shared by size: the slot table, codecs, checkpoint, trace. See G12.

### 37. Slots that never move, erased late
- Behaviour: an element's address holds across cycles; free order is "a function of the key history alone" (TSR:1559) [H]. Test "KeySlotStore capacity growth commutes with the pending-erase flush" [H].
- Why: readers "borrow concrete TSData addresses across evaluation cycles", so "Compacting storage cannot be used" (TSR:1436, 1450) [H]. No generation today: liveness is checked by times [H].
- Cost: capacity is never given back [H]. **Rust: KEEP**, the free list and the reuse by slot number too; chunks are not given back in version 1 either (OPEN.md C3). **REFINE** with a generation (engine-core).

### 38. Adding a type is many places
- Found: a new scalar (`tenor`, b33bef98c) touched 26 files; a new value shape (`Optional`) about 35; a kind is switched on in 39 files [H].
- Free from the operations table: life cycle, hash, equality, order, text. Not free: each codec, tables, manifest, operators, the compiler's bridge [H].
- **Rust: REFINE.** One trait a type with derived codecs and field tables, so a scalar is one type and one registration (owner's point 13).

### 39. Shared values and memory figures
- A large immutable value is kept by count in a process-wide arena: retention "from O(payload) to O(1)" (RFC 0028); a pool chosen by thread was rejected as "invisible at the point of use" (RFC 0029) [H].
- Measured against the Python runtime: sparse retained capacity 69 MiB for 619; 27 of the 69 not attributed [H]. The stated danger is ownership, not allocation: "failing to unsubscribe before slot reuse" (memory_utilisation.rst:324) [H].
- **Rust: KEEP the idea** (`Arc`); decide with the shared-memory study.

## Gaps in `engine-core.md` and `node-ir.md`
What they drop or change with no reason given, or miss. "Not found" means a search of both files for the words gave nothing.

| # | Pattern | What the two documents say | What hgraph does, and the evidence |
| --- | --- | --- | --- |
| G1 | Equal calls are one node (2) | Not found in either. engine-core: pieces are "assembled once per call site" | An HGL rule the hgraph target gets from hgraph's interning. With launch `const`s the assembler must do it at start, on identity of values |
| G2 | Order inside a level (6) | engine-core decision 7: "(level, order of wiring) … the same on hgraph" | hgraph's order is the order nodes become ready [R]. Wired a, b, x, y with x reading b and y reading a: hgraph a, b, y, x; engine-core a, b, x, y (derived by me from the loop, not run). "The same first failure on both targets" depends on it |
| G3 | A fixed child starts in its host's start (10) | engine-core §6: children are "never inside a `start` (inference)" | `nested_` and `try_except` start the child there [R]. engine-core's own `capture` is such a host. It fixes the order of starts and so of stops (CRUN-6) |
| G4 | A watch on a key that is absent (22.3) | engine-core: a watch "under (container, slot)" | The reader is on a **key**; an absent key has no slot and is awaited [R]. TIME-10: a designation changes "when a dictionary entry appears or reappears" |
| G5 | What a re-pointed reader sees removed (22.2) | engine-core: "the tick with the held value" | removed and added are defined on membership against what the reader showed before, at every depth, by key [R] |
| G6 | Away and back in one cycle (22.1) | `rebound_at = now` on any change | Not a move: stamps restored; and a woken node may read not modified, where engine-core's prologue would not run the body [R]. Check against TIME-3 before deciding |
| G7 | A key with no value; which plane `removed` reports (19, 22.5) | engine-core: one `born`/`died` a slot | Membership and value are separate; three fixes in one day were this mistake (2d5d794d3, 24045d231, 81e2186d0) [H] |
| G8 | Wall-clock wakes (11) | Not found | A wake already due comes next cycle, never dropped; CAP-4 has the option |
| G9 | Observers of a run (7) | Only "walkers for trace and checkpoint" | Before and after each node, graph, start and stop; free when unused [H]. core: observers "have no rules yet" [R] |
| G10 | A run stepped from outside (8) | Not found | The third mode; it refuses to step over due work. Needed for many co-operating processes |
| G11 | Order of free slots in a checkpoint (33, 37) | engine-core: "each host's keys in slot order" | Free order "is semantic" (RFC 0023): it must be restored too, or iteration order changes after a restart (ff9e5ab04) [H] |
| G12 | The operations a non-generic slot table needs (36) | engine-core: `SlotTable` "not generic", no list | Hash, equality, drop, move and layout by key type: that is an operations table, and hgraph's catalogue lists the least set |
| G13 | Push sources as the first ranks (9) | Not found ("arrivals … into their source nodes") | A prefix of the order, refused with a rank dependency [R]. May be the I/O study's |

Changed with a stated reason, so not gaps: the reader's prologue filters wakes (15); a bitset replaces the scan (6); a negative stamp for a loss (16); designations replace links (22); one bit a level replaces the child's several times (25).
Agreed by both: no clean-up pass, late erase, plan apart from instance, activity on the reader, net delta, the validity gate (`required` in node-ir), a key removed and restored in one cycle keeps its child (26). No longer agreed: a failed child kept (29).

## Questions for the owner
Answered on 25 December: 1, as hgraph does, an unused node is wired out (hgl_spec#643); 4, yes, the delta; 7, yes, it ticks; 8, `mesh` will come, so room is left (`dynamic-children.md` section 5).

1. hgraph removes every node no sink reaches, HGL says a node runs whether or not its result is read: which is meant, for example for a node with `state` whose result nobody uses?
2. A key removed and added again in one cycle keeps its child's state in `map_` and gets a new instance in `mesh_`: is that difference a rule, and is the map's path that reuses a stopped graph dead code?
3. Inside one level hgraph orders nodes by when they became ready, not by wiring order: must the Rust engine copy that exactly, so that the first failure and the order of two `put`s to the store are the same?
4. Feedback carries the cycle's delta, not the value, and no reason is written: is it so that a set fed back replays its adds and removes?
5. `all_valid` is one level deep, and for a window means "minimum reached": is one level the rule you want, for example for a list of structs?
6. A wake does not imply modified (after an away-and-back re-point the node runs and reads not modified): should a node body run in that case, or may the engine skip it?
7. Reduce's root ticks in every cycle a live member ticks, changed sum or not, and "no test pins this" (RFC 0047): is that tick part of the behaviour?
8. If `mesh` comes to HGL, ranks between children change at run time: should the engine leave room for that now, or is a fixed rank a child acceptable?
