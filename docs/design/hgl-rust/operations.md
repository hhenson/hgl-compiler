# Running and understanding a graph of the `hgl-rust` target

**Proposed, 25 Dec 2026. Nothing here is agreed.** Read against core `fmain`, hgraph `2fbf6ec83`, engine-core.md. "(inference)"
marks what no rule states, "(not tried)" what no run backs. Tool and file names are examples, not HGL spellings. Trials: `ops-work`.

## 0. Shape: three things written by the graph thread, read by everyone else
| Thing | Holds | Read by |
| --- | --- | --- |
| Descriptions, static, generated | Per node kind a `NodeDesc` (name, HGL file and line, field tables); per call site its place; a line map from generated Rust to HGL | Every tool, the failure report, debugger scripts |
| Status page, per process, 4 KB of shared memory | State, heartbeat, cycle count, T and wall time of the last cycle, lag, the node now running, queue depths, machine report | Supervisor, metrics agent, `hgl ps`: no message and no system call in the graph |
| Event ring, per process, shared memory | 16-byte events: cycle begin and its cause, node evaluated, instance started or stopped, reference re-bound, adaptor poll, log record, failure | Trace, profile, crash report, a user's own observer: a drain thread or another process |

Only the graph thread reads values (section 3). Core has no contract for observers of a run (minimal-api.md): no HGL surface here.

## 1. From hgraph: kept and changed
| hgraph | Here | Reason for a change |
| --- | --- | --- |
| `LifecycleObserver`: 17 virtual hooks, one list per executor, asked before and after every node; observers are user code | No callback: the walk writes events, observers read the ring | Foreign code in the walk is on the "avoid" list; a slow observer is a slow graph; a reader gets the same facts |
| `EvaluationTrace`: `[IN]`/`[OUT]` lines with values, built as `std::string` in the cycle, filter by path substring | Same vocabulary and filter; the reader formats from an event and a value encoded through the field table | No allocation or formatting on the graph thread |
| `EvaluationProfiler`: count, total, max, recent per node and phase; scheduling lag, load | Same figures, computed by the reader from events; lag and load on the status page | One source of timings |
| Inspector: a node wired into the graph, rows over Perspective, expand, follow an input to its source and a REF to its target, 10 matches at a time "to avoid blocking the graph" | Same navigation, as requests served between cycles within a time budget | Works on a program nobody prepared |
| `__trace_back_depth__`, `capture_values` on a failure | Kept (section 6) | Cheaper: stamps are times |
| gdb/lldb printers over type records, reading memory only | Kept, over `NodeDesc` and field tables, plus the line map | Rust has no `#line` |
| Checkpoint and input journal (RFC 0023, proposed) | Kept; the shared-memory log is the journal (section 9) | |

## 2. What happened and why
- **Names.** A node instance is named by its path: the call sites from the root with the key at each `map`
  (`book.hgl:41 quotes["EURUSD"] / pricer.hgl:12 mid`). A `NodeRef` becomes a path through the instance records; a path, a name
  or a `file:line` becomes every live `NodeRef` made there. Whatever leaves the process uses paths, never offsets or ranks.
- **Why a node ran, in the last cycle.** Nothing is recorded: the inputs with `stamp == T`, a wake of its own due at T, or
  `started_at == T`: what the prologue of engine-core section 2 asks.
- **Why a node ran, earlier.** The ring holds `node evaluated {inst, rank, flow, clock}` in walk order. Subscriber lists are
  fixed in the plan, so the reader rebuilds who woke whom: X ran because the producer of an active input has a `Ticked` event
  earlier in that cycle. Recorded is only what the plan cannot give: the cause of the cycle, a designation re-bound (old and
  new target), an instance started or stopped (with its key).
- **Cause of a cycle**, always written: `cycle begin {T, wall, seq}`, then per cause a timer hint (NodeRef, tag), arrivals
  (source, count, position of the first, wall time the oldest was received) or a fed-back value; at the end count and clock.
- **Trace of one cycle**: the events between two `cycle begin`, in hgraph's vocabulary with HGL places. Values are added for
  the nodes a filter selects: the walk encodes the output's delta into the ring with the codec of the typed shared-memory
  queues and the checkpoint (one codec over field tables; cost by size; cut at a set length).
- **`eval` today** compares result traces (TST-5) and reports the first difference with file, line and time. Added by the tool,
  not the language: the run is repeated with the ring on, and the report adds the trace of the cycle that differs and the way
  back from the result to the inputs that ticked. A simulation repeats exactly, so the first run keeps nothing.

## 3. Inspecting a live graph
- A control channel (a Unix socket on the proactor: one more source of the ONE wait) takes requests. The graph thread serves
  them between cycles, for at most a set time in each gap (default 50 us), and goes on in the next gap.
- Asked by path, name pattern or `file:line`. Per node: output value, valid or not, time of the last tick or of the loss;
  state fields; each input's source and whether it is active; due bit; pending wakes `(time, tag)`. Per collection: size, then
  children by key, a page at a time (key, born, died, value). Per `map`, `switch`, `reduce`: its child instances. Per reference:
  the designation as a path, live or stale. Per adaptor and channel: queue length, capacity, high-water mark, age of the oldest
  item, pushes that blocked, last poll. Per run: the next timers.
- One walker in the engine over `NodeDesc` and field tables does all of it; generated code has none. `watch PATH` asks for
  value events of one node in the ring: a live view with no polling.

## 4. Latency, and what watching costs (measured)
`ops-work`: chains of 1,000 and 100,000 scalar nodes in the shape of engine-core E2, release, least of 9, two runs, host
under a load average of 210. Compiled out: 3.7 ns a node evaluation. Runs differ by ±0.3 ns: smaller figures are noise.

| Way | Added per node evaluation |
| --- | --- |
| A branch per node on a flag in `Cx`, off | -0.06 to +0.28 |
| hgraph's shape, an observer list asked before and after, empty | 0.00 to +0.12 |
| A branch per cycle that picks a second copy of the walk, off | -0.07 to +0.08 |
| The node now running stored in one cell, always | +0.26 to +0.39 |
| On: event `(rank, T)` to the ring, no clock | +0.5 to +0.8 |
| On: one clock read and an event (a duration is the next event's clock less this one) | +5.8 to +6.1 |
| On: two clock reads and an event; or totals per node; or a virtual observer | +14.2 to +15.5 |
| On in one cycle of 64 | +0.1 to +0.65 |

`rdtsc` is 8.6-8.9 ns here, `clock_gettime` 21-23 ns. **The switch costs nothing measurable, the clock is the whole cost, the
ring and a virtual call are noise beside it.** Hence: no compiled-out build (the binary debugged is the binary that runs), one
flag in `Cx` set per cycle, one `rdtsc` per event, turned into time by the reader.

| Level | Written | Cost |
| --- | --- | --- |
| 0, always | Cycle record (two clock reads, about 18 ns a cycle, computed), node now running, status page | +0.3 to +0.4 ns a node |
| 1, sampled (proposed default) | Level 2 in one cycle of N | level 2 / N |
| 2, timed | An event per node evaluation; the reader builds histograms by node kind, call site and, on request, instance | +6 ns a node |
| 3, values | Level 2 and encoded values for a filter | by size |

- **Per adaptor**, always on (per event, not per node): an arrival carries the wall time it was received and its position in
  its source, 16 bytes through the queue of CSVC-9/10. With the cycle record that gives per event the wait in the queue, the
  cycle, and receive-to-send where the output adaptor stamps what it sends: the figure of decision 3.
- **A slow node** is named without tracing. A watchdog thread reads the cell and the cycle's start; past a set limit it writes
  "cycle at T has run 12 ms, in `pricer.hgl:12 mid` of `quotes["EURUSD"]`" and marks the status page.
- **A blocked adaptor.** Each proactor poll is timed, always (rt-proto: a blocked async task stops the whole graph and the
  compiler does not warn); past the limit the adaptor is named with the line of its HGL declaration. A threaded adaptor that
  finds its queue full counts the blocked pushes and the time blocked; the graph side reports depth and oldest age.

## 5. Logs
- Engine and adaptor log sites are static data (id, level, format string, place, argument types). The hot path writes `{clock,
  site, arguments as words}` to the ring: 8-9 ns, the clock read, against 65-99 ns for `format!` into a `String`. A drain
  formats. In a full ring trace events overwrite the oldest; warnings and errors make the writer wait (a setting).
- `debug_print` formats in the cycle, as DBG-1 demands ("written when the call is evaluated, to the stream itself"): choice 5.

## 6. Failure and crash reports
- **An HGL failure** (`Flow::Fail`): path, file and line (decision 10); then the activation: the inputs that ticked at T and,
  back through the links, their producers, to a set depth; values only if allowed (business data: off by default, as hgraph's
  `capture_values`); then the last K cycle records.
- **An engine fault or a kill.** Ring and status page are a file mapping and outlive the process. Tried: a writer killed with
  SIGKILL three times; each time the reader found the node that was running and the last 65,472 events in sequence, the
  counter one event behind at most; writing cost about 1 ns an event. So a tool reports the last cycles, the node running
  and the last log lines, and no signal handler has to work in a broken process. A machine crash loses the unsynced tail.

## 7. Debugger and profiler with HGL lines (not tried)
- Rust has no `#line`. The generator writes beside each crate a line map (generated file and line to HGL file, line, column)
  and names each node function so that its symbol demangles to the HGL path.
- gdb and lldb scripts as hgraph's `tools/debugger`: HGL frames in a backtrace, a node printed by path through the field
  tables, breakpoints by `file.hgl:line`; they read memory only. `perf` output and Rust backtraces go through the line map.
  Later: rewrite the DWARF line tables after the build, so that every tool shows HGL lines unaided.

## 8. The machine as configuration
- Not HGL source: one program runs on a laptop and on a server. A `machine` part of the process's entry in the group file:
  core of the graph thread, cores of adaptor threads, scheduling class and priority, waiting by spin, sleep, or spin for a set
  time first (rt-proto p50: 6.0-6.6 us spinning, 10.5-18.3 us sleeping), locked memory, pages of 4 KB, 2 MB or 1 GB,
  pre-faulted, NUMA node, timer slack. Every figure is a setting with a default.
- Start order: pin, map memory, touch every page, build. So blocks and their out-of-line parts come from an arena the start
  hands in; engine-core's `Block { words: Box<..> }` and the global allocator cannot give huge pages or a mapping.
- The machine report (status page, log): what the engine got against what was asked, and what it can only read (isolated
  cores, frequency governor, C-states, interrupt affinity).

## 9. A group of processes, and what shared memory gives almost for free
- **Health**: the graph thread writes the status page each cycle and, idle, at each heartbeat (the ONE wait has a timeout).
  Alive is a heartbeat that advances; healthy is lag (wall time less T, CRUN-5) and queue ages under their limits.
- **Metrics**: an agent per machine reads status pages and rings and serves Prometheus or OpenTelemetry; the graph serves no
  HTTP. A program learns of a dead peer through its channel's status (CSVC-4; inference): no new HGL surface.
- **Start, stop, restart one.** No start order: the reader of a queue whose writer is not up waits. Stop: a signal wakes the
  ONE wait, the cycle ends, nodes stop in reverse order (CRUN-6), the ring is drained, the page says stopped. Restart: a
  reader resumes from its stored position; a writer takes over its queue at its end (death must free the one-writer lock).
- **The log is a recording**, where the queue's files are kept as Chronicle's are (shm study). Inputs stay in the log with
  positions; the cycle record adds what the log lacks: which records were taken in which cycle at which T. Together they
  replay a production process exactly, on another machine, in simulation, at level 3, under a debugger, with no other
  recording (not tried). A vendor feed gets this by living in a gateway process that writes a queue. A second reader is a
  tap: monitoring, or the next version run beside the current one and compared cycle by cycle, as the two targets are.
- **Upgrade with state kept**: "checkpoint and stop" between cycles (engine-core section 6) with paths, kinds, field tables and
  each queue's position; the new program restores, replays the tail of its inputs, goes live. After a crash the same from the
  last periodic checkpoint, its earlier writes counted off against the end of its output queues (inference; not tried). Changed state: choice 4.

## 10. In the engine from slice 1, because it is dear to add later
1. `NodeDesc` with place, field tables for every state and output type, and instance paths by call site and key.
2. Source spans on every statement of the node IR through every lowering step, and the line map.
3. Observation lives in the walk and `Cx`, never in generated code; engine log and trace sites are static data, no `format!`.
4. The cycle record, the cell of the node now running and the status page, always on.
5. Memory from an arena handed in at start (huge pages, locked, pre-faulted, mappable); pin before mapping.
6. An arrival carries receive time and source position through the queue; polls are timed; adaptors report depth and blocking.
7. The ONE wait has a control source and a heartbeat timeout beside timers, queue, stop and completions.
8. Every input not determined by T passes one step ("take arrivals") that can be journalled; wall time only from the engine.
9. `init` apart from `restore`; whatever leaves the process is named by path.

## Choices for the owner
| # | Question | Options | Recommended |
| --- | --- | --- | --- |
| 1 | Observers written by users (no contract in core) | a) none in the process, they read the ring; b) callbacks in the walk, as hgraph | a |
| 2 | Default level in production | a) 0; b) 1 with one cycle in 64; c) 2 | b |
| 3 | Who starts and restarts processes | a) systemd or the site's supervisor; ours are `hgl ps`, the agent, unit files; b) our own supervisor | a |
| 4 | Upgrade when state changed | a) match by path and field name, new field initial, changed type refused; b) also a migration written in HGL; c) refuse any change | a, b when needed |
| 5 | A log for programs, formatted outside the cycle | a) none, `debug_print` only; b) a std facility writing records | b, with std |
| 6 | A machine setting the host cannot give | a) warn and report; b) fail the start; c) `required` per setting | c, default warn |
| 7 | Live inspection | a) the graph thread between cycles, within a budget; b) another process reads the blocks (needs plain data behind a version) | a |
