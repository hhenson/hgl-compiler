# hgl-rust: the plan

Section 5 gives dependencies. Section 6 gives the order across lanes as of 26 December 2026
(hgl-compiler#2929). A hand-wired engine test can precede the emitter that generates the same program.
The generated program still has to match hgraph.

## 1. Rules of the plan
- **Parallel work.** Use the available authors. Split by files and by what can be proved independently. A slice
  starts when its dependencies have landed or the issue names a PR to build on and land after. One author takes
  the node IR through N4b and the remaining part of N5.
- **Reserved for N3 and N4.** In `crates/hgl_hgraph/src/emit/`, leave `nodes.rs`, `calls.rs`, `expressions.rs`
  and `statements.rs` to that author. Reserve `crates/hgl_lower/src/code.rs` and `crates/hgl_lower/src/code/`
  as well. Moving an existing pass to type facts stays a separate change.
- **Every slice lands alone** through the train and leaves main releasable: the hgraph target's C++ is byte for byte
  what it was, and the plan can stop after any slice.
- **Gates.** Counts (allocations, bytes, work counters) and Miri fail a build. Miri (#3003) needs a nightly toolchain on the
  builders, a recipe change of its own, and until that lands the author runs Miri and reports it. Times are recorded beside hgraph's on
  one machine with the load, and reviewed. The pack list of cases not yet passing only shrinks.
- **Reviews** follow the fleet's rules. No gate waits for a Carbon review; its findings go into the slice that runs.
- **Size.** S: one or two days. M: three to five. Anything larger is split before it starts. Stage 1 is S and M only.

## 2. Notes and rule text before their slice (the architect's; OPEN.md part B)
| Note | Says | Needed by |
| --- | --- | --- |
| Layout (ruled) | One word a slot, small stores may move, an atomic count for shared text; five conditions (DESIGN.md 19) | 3a, 3b |
| SOURCE-2 to 4 (ruled) | Agreed as written; the spec text is marked agreed | 3d |
| Stop order and `reduce` (ruled) | By structure (`838.v4` on hgl_core#838); no value while a member is not whole, where `f` is a value function | 4b, 4c |
| Unused nodes (ruled) | FN-3: a node whose result nothing uses is wired out, `null_sink` keeps one (hgl_spec#643) | R1a.2, R2.7, 4a |
| `capture` (ruled) | ERR-8: a failure ends the captured part, `restart` (hgl_spec#645, landed) | 4d |
| Change of endpoint (ruled) | CTRL-13: always the whole difference, at every depth, from what the reader held before the cycle; an `if` has no option (hgl_spec#648, landed) | 4e.2 to 4e.4 |
| Native nodes | The provider contract of a native node on hgl-rust; `services.md` section 3 is the base | 7c |
| Merging | With the order by rank promised: how much can be merged unseen (nodes that cannot fail, log, touch the store or call native code). To the owner, with figures, only if that is too little | nothing in this plan |

## 3. Budgets (DESIGN.md section 2), by name
| Set | Gate (count) | Report (time), budget |
| --- | --- | --- |
| G1 construction | Allocations at start independent of the number of nodes; plan <= 64 B a node; frame <= 16 + 16 B a scalar node | First tick at 1,000,000 and 10,000,000 nodes: 100 ns a node |
| G2 members | 0 allocations for a start into a slab with room and for a stop; binds at a start == 0; bytes copied == frame size; hooks run == hooks declared; plan equal at 1 and 100,000 members; host <= 96 B a member | Start of a member of 10: 500 ns; a stop no more than a start |
| G3 memory | G1 and G2; `reduce` <= 16 B a key; one hint a node; K keys added, removed and added again take the slots of the first round and add no chunk; a table 8 B a slot beside key and entry; an empty collection no heap | 256 B a member of 10; resident memory at 1,000,000 members |
| G4 scheduling | Members visited == due; nodes evaluated == due; words read to find a due member <= levels + 1; a tick and a quiet cycle allocate nothing; one change costs the same work at 10,000 and 1,000,000 within a factor of two | One key due of 1,000,000: 1 us; all due: 10 ns a node; a quiet map: 10 ns |
| G5 mesh | On the book of chains that the bench times, no more than the limits in `runtime/rust/tests/counts/mesh.rs`, which may only fall: allocations of a steady tick, a stop and a start into a slab with room; bytes a member beside its key and frame, and bytes an ask. A quiet cycle allocates nothing. The aim is `map`'s: 0 allocations, host <= 96 B a member | Start a member and a tick of three at 1,000 and 100,000 members (bench), no budget yet |

## 4. Right from the first slice, because it cannot be added later
| What | Why |
| --- | --- |
| Every effect of a piece goes through `Cx`; no global, no thread-local, no `static` in generated code | Several runs in one test, a parallel runner later |
| A place (`at`) on every failing operation, kept through every lowering step | ERR-17: file and line equal on both targets |
| Every graph is a template with ports; the root is one without; links are relative; upward only by one that says how many hosts | Cost 2: a member's start binds nothing |
| A holder keeps slot and generation or a path, never an address; nothing is freed inside a cycle | References; the unsafe core's proof |
| `In<T>` and `Out<T>` are the only door to a value and its times | Stamp width, layout and values in shared memory can change in the emitter alone |
| Marks after the body from lists; an input passive by declaration and never switched is in none; the record of a node with an `Activity` filters | TIME-3; the trade acceptor's market data costs nothing |
| `init` apart from `restore`; an image holds nothing that owns memory | Cost 2; a checkpoint stays possible |
| One routine for a walk cut short, clearing the due words below | A wake lost for ever otherwise (lifecycle L2) |
| The contract speaks of pieces, one node each | Merging, if agreed, rebuilds no generated code |
| `Stored: Send + Sync`, written by the engine's `macro_rules!`; generated code `#![forbid(unsafe_code)]`; the unsafe core one module under Miri | Soundness is proven once |
| Counting allocator and work counters in the engine's tests | The four costs cannot slip unseen |
| Record mode, the compare tool and the shrinking list of pending cases | "Behaviour exact" is a number each day |
| One routine of the host picks the next due member; due bits are cleared piece by piece; no rank or order of members in a frame, a plan or a link | `mesh`: ranks between members that change while the program runs (dynamic-children 5) |
| `NodeDesc`, spans and the line map; observation in the walk only | Failure reports, tracing, a debugger |
| Every input not fixed by T passes one tap; the ONE wait has timers, arrivals, stop and control | Replay; adaptors later without a second loop |

## 5. The slices
**Stage 1: scalars end to end.**
| Slice | Size | Delivers, can be run | Tests against hgraph | Budgets | Needs |
| --- | --- | --- | --- | --- | --- |
| N1 (#3002) | S | `Node` whole but bodies in the IR, read by the C++ emitter; IR goldens and checker | C++ goldens byte for byte; `compare-emit.sh`; hgraph pack unchanged | 0 bytes of C++ diff; count of `hir` reads recorded | #2898 and #2883 |
| N2 (#3296) | S | Guards, `Let`, `If`, `Publish`, `Leave`; the `pick` program joins the goldens first | as N1 | as N1 | N1 |
| N3 (#3556) | S | Reads, literals, `Convert`, `Not`, `And`, `Or`, `Test Null`, `Take`, `If` value, `Ask` | as N1 | as N1 | N2, #2887 and #2892 |
| N4a, N4b | S, S | The checked list of core's operations; `Call`, `Argument`, defaults | as N1 | as N1 | N3 |
| N5, run plan (#3285) | S | Trace bindings, comparisons and expected failures in test order | as N1 | as N1 | Run plans from lowering |
| N5, remaining | S | Finish the C++ test statements that still use `statements.rs` after #3285 | as N1 | as N1 | N4b |
| V1 (#2941) | M | Crate `hgl_value_rules`, exactly as #2941 says: functions for `i64` and `f64` arithmetic. The table of candidates called by name comes later | Operand tables through hgraph's C++ and through Rust: equal results and failures | none | release 2026.12.14 |
| R1a.1 | S | Unsafe core: `Stored`, `Off`, `OuterOff`, `Layout`, `Stamped`, `In`, `Out`, the frame split | none (no behaviour yet); Miri, by the author until the builders have it | <= 500 lines, `unsafe` in one module | release 2026.12.14 |
| R1a.2 | M | Plan, `Record`, assembler (`seq`, storage order, links, lists; unused nodes left out of the plan, FN-3), frame, walk, due word, `Flow`, hooks; T1's chain written by hand | hgraph's record of `baseline/scalar.hgl` equals the hand-written chain's; `invoice` of hgl_spec#643 by hand, with and without a sink on the unread result | G1 gate and report; no record and no byte of the frame for an unused node | R1a.1 |
| R1a.3 | S | Hints, choice of T, `step`, `Failure` with place, the cut-short routine, the panic catch | engine-core section 9's scalar programs by hand, expected values from hgraph | one hint a node; a tick and a quiet cycle allocate nothing | R1a.2 |
| R1b.1 | M | One `map` member by hand: slab, image, `init`s, hooks, generation, three passes, drain, `cx.outer` | hgraph's record of `baseline/keyed.hgl`; the `children` model, 40 seeds | G2, G4 gates; B a key reported (bench: 95 to 109) | R1a.3 |
| R1b.2 (#3040) | M | References by hand, in a graph and in the members of a `map`: the designation, one resolver a reference, the wants of a host by key. No inbox: a want lies in the host | Rows 1, 8, 11, 12 of references against the model, in random graphs at three depths and with pauses; Miri: a stale designation meets no new occupant | a want 24 B; a key that ticks runs as many resolvers as it has readers (1, 10, 1,000); bench, a cycle: 0.26 us with 1 reader, 74 to 85 us with 1,000 | R1b.1 |
| H1 | S | Record mode and compare tool in the compiler's tests; the list of pending cases per target | hgraph against itself: equal records twice | none | release 2026.12.14 |
| H2 (#3041) | S | The baseline programs and hgraph's record of them in `runtime/rust/tests/baseline`; the engine's record from the hand-written nodes, compared in every `cargo test`; the engine's list of pending cases | `scalar.hgl` and the programs of R1a.3 equal, and since R1b.1 `keyed.hgl` and `children.hgl` too: all 33, none pending | the time of the SDK test that makes hgraph's record again, reported | H1, R1a.3 |
| X1 | M | The reference interpreter for scalars over N1 to N5: a trial, in tests only. No slice waits for it; after stage 2 it stays only if it found faults the comparison with hgraph missed | the scalar pack: hgraph's records against the reference's | 100,000 node evaluations a second | N5, V1 |
| R2.1 (#3097) | S | Crates, functions of graphs, tests of bare `eval`s, `main`; a form not written leaves out what reaches it. The emitter reads no `ExprKind` and no `Callee`, from here on | The golden of R3 but its nodes: `chained`, `chain`, `chain_out`, both tests, `main` and what each crate uses; names compiled with Cargo, with no warning | none | R3 |
| R2.2 (#3098) | S | Traces, by the engine's own `replay`: the first programs of HGL with a result that run | `passed`, `flag`: equal records | a tick of a trace allocates nothing | R2.1 |
| R2.3 (#3099) | S | Lifted calls of core's natives, come forward from slice 2: `x * y + 1` in a graph | The programs of #3099: equal records and failures | G1 on generated code; a warm node and the first tick reported | R2.2, V1 |
| R2.6 (#3102) | S | `assert eval`, `assert raises` | Both targets say the same of a test that fails; core's cases that pass, counted for R4 | none | R2.3, #3285 and the native table #3274 |
| R2.4 (#3100) | S | Nodes: handlers, guards, publish; `Typed` reports "not written" | `gated`, `both`, `quiet`: equal records; an input that is passive wakes nothing (count) | a tick and a quiet cycle allocate nothing | N1, N2, N3; R2.2 |
| R2.7 (#3103) | S | Done. Generic instances; nodes without a result, `null_sink` (FN-3) | `kept` of #3103; an unread result beside a sink does not run | no record for an unused node (count) | N1, N2, N3; R2.3, R2.4 |
| R2.5 (#3101) | S | Operations in a node, each with its place | `divides`, `pass`, `over`, `two_failures` of `timed.hgl`; the first of two failures, by its line | none | N4a, N4b; R2.3, R2.4 |
| R3 (#3048) | M | Done on a program written by hand (`crates/hgl_rust_driver/tests/goldens/scalar`, R2.1's golden): `--target hgl-rust` in the CLI, hidden; cargo offline, the engine and test host carried by `hgl` and nothing vendored, a named oldest toolchain, newer ones accepted (OPEN.md A5); the test host. R2 joins it: `hgl_rust::transpile` writes the crates | Record of `chain_10` and `chain_out_10` equal; with R2, `hgl test` on the scalar cases, both targets. Not all of `scalar.hgl` is R2's: its value functions, the lifted call of one and `state` come with 2b, its source with 3d | build of that program on a busy host: first 1.6 s, one line changed 0.1 s, nothing changed 0.0 s | R1a.3 |
| R4 | S | CI: pack on both targets, record compare, counts, bench report | Every scalar case passes on both (roughly 57 of 1,338); a seeded wrong cell is named alike | G1 | R2.1 to R2.7, R3, H1 |

**Stage 2: functions and time.**
| Slice | Size | Delivers, can be run | Tests against hgraph | Budgets | Needs |
| --- | --- | --- | --- | --- | --- |
| 2a | M | IR: functions, lifted calls, `Set`, `Do`, `Var`, `For`, `While`, `Switch`, cells, `Demand::Whole` | C++ byte for byte | as N1 | N4b for value functions |
| 2b | M | Emitter for 2a, lifted calls of a function among it; `state`, `cache` | Pack FN, NUM, EXPR; record; of `scalar.hgl` all but its source | warm node reported (bench: 36 ns) | 2a for value functions, R4 for the remaining work |
| 2c.1 (#3147) | M | `scheduler` with tags and `alarm` by hand, in a graph and in the members of a `map` | hgraph's record of `baseline/waits.hgl`, 13 programs; core's `scheduled_wakes.hgl` and `tagged_wakes.hgl` by hand; random graphs at three depths against the model, with pauses, and their cycles | one hint a node, and one for a `map`; an ask among 10,000 pending reads at most 64 entries; nothing allocated for an `alarm`, or to ask again | R1b.2 |
| 2c.2 (#3163) | M | By hand: the other properties of `clock`, wakes `on_wall_clock` in real time, `logger` with the warning for a dropped wake, store, run configuration | hgraph's record of `baseline/given.hgl`, 24 programs; core's `run_store.hgl`, and of `capability_members.hgl`, `scheduled_wakes.hgl` and `run_lifecycle.hgl` what the slice makes possible, by hand; a table for real time; the random graphs of 2c.1 with the option, in real time and with their records | no clock read where no node reads one, and one read for a request on the wall clock; one hint a node; nothing allocated for a record, a dropped wake, or a value of a key that has one; no call at the stop of a member that can drop no wake | 2c.1 |
| 2c.3 | S | The emitter's part of 2c.1, 2c.2 and 2d. It sets `Piece::DROPS`, `CLOCKED` and `SWITCHED` | Pack TIME, CAP; record | as 2c.1 and 2d, on generated code | 2b, 2c.2, 2d |
| 2d (#3169) | M | `activate`, `passivate`, `is_active` by hand, in a graph, in members and behind references: the reader filters | hgraph's record of `baseline/activity.hgl`, 20 programs; core's `input_activity.hgl`, and of `input_bindings.hgl` and `scheduled_wakes.hgl` the cases that switch an input, by hand; random graphs at three depths against a model, with pauses, and their cycles | no body run by a million ticks of a passivated input; nothing allocated to switch or to filter; 8 bytes in the frame of a node that switches an input or asks `is_active`, none in others | 2c.2 |
| V2 | M | In `hgl_value_rules`: the text of `i64`, `f64`, `bool` and `str`, with a specifier and with none, and `write`. The emitter's part, `format` itself, comes with 2b | One table of texts through C++ and Rust; pack FMT with 2b | none | V1 |
| V3a | M | Date, time, datetime, civil datetime and duration, in `hgl_value_rules`: their values, arithmetic, texts and specifiers | Tables through C++ and Rust; pack temporal with 2b | none | V2 |
| V3b | S | Zones: zoned datetime, zoned time and timezone. Waits for native-port 10.2, whose zone data it is | The same, on one version of the data | none | V3a, 10.2 |

**Stage 3: types and collections.**
| Slice | Size | Delivers, can be run | Tests against hgraph | Budgets | Needs |
| --- | --- | --- | --- | --- | --- |
| 3a (#3276) | M | By hand, the `Value` trait, `TypeDef`, one layout, equality, hash, order, text and a memory report | Laws V1 to V6 on both targets; a test type added with no engine file changed | scalar 16 B, `str` 24 B | #3199 for the layout, R4 for generated use |
| 3b.1 (#3275, #3445) | M | `Table` with slots, word and index. Sets and the key view use the key plane alone | Laws S1 to S7 against a model, including a key with no value, whole writes, removal and drain | G3 table, small stores and bounded growth | No 3a dependency for the table or sets |
| 3b.2 (#3569) | M | Entry plane, delta and apply. Keep the two marks of an evaluation and stamp at its end. Record “had no value before” in the stamp for `In` and `Out` (references 4.1) | S1 to S7 with invalidation of an entry and of the collection, a failure between writes, a write after invalidation (fails) and after removal (succeeds), `last_modified(out[k])` after a write. Then nested lists and structs with a stamp per child and the prior list size. Pack END, CTRL-12, MAP-10 on generated code | G3 table. Above 16,777,216 members the table must work or give a named failure | 3b.1 and 3a for stamped entries |
| 3b.3 (#3580) | M | Measure reads per update before tuning | Keep S1 to S7 passing. Compare with a plain map doing the same stamp and change tracking, and with immediate stamping where the node never looks back | Report worst insert at 1,000,000 keys (budget 1 ms) and update time (budget twice a plain map) | #3574 |
| 3b.4 (#3724) | M | The hosts, `map`, `reduce` and references on the table, with its key type; the old dictionary goes. A reference names an entry by a key of any type | Every record, model and count as before; `keys.hgl`: `map` by text and by a struct | No budget worse by more than 5% without a reason | 3b.2, 3b.3 |
| 3c | M | IR `Part`, `Step`, `Make`, deltas, output facts; structs, tuples, lists in place; the old stamp in locals | Pack TYPE, endpoints; C++ byte for byte; `out[i] = 1.0; invalidate(out[j])`, `i == j`, on `list<f64, 4>` (locals), `list<f64, 100>` and a dictionary (stamps at the end): equal; the same on a part of an empty struct: no tick | composite word; `touched` from 16 children | 2a, 3a |
| 3d | M | Sources: `Work::Source`, `Yield` (first the experiment: `async` body or state machine) | Pack SOURCE; record; `scalar.hgl` whole, generated against hgraph | a source's state lies in its frame | SOURCE note for the trial and hand-wired engine (#3579), then 3c for generated sources |
| 3e | S | Core's `record` and `replay` run on hgl-rust | One case through the engine's tap and through HGL: equal | none | 3b, 3c |

**Stage 4: nested graphs and references.**
| Slice | Size | Delivers, can be run | Tests against hgraph | Budgets | Needs |
| --- | --- | --- | --- | --- | --- |
| 4a | M | `Template` whole, ports, links; `switch` and `if` with fixed members | Pack CTRL; `branch_samples`; a selector apart from the input (the uncaught fault of `children test`); `direct` and `arm` of hgl_spec#643: a host that holds a sink stays, and its unread result runs (`arm`); without a child graph only the sink stays (`direct`) | G2 for a branch | R1b.1 and #3357 for fixed scalar branches by hand (#3277), 3c for generated branches |
| 4b | M | `map` over dict, set and `list<V>` (over `list<V, N>` it is wiring: nodes of the graph around it); the result column; the many-member workload in HGL | Pack MAP; `keyed_map_key_changes.hgl`; its checksum (6,705,000 events) on both | G2, G3, G4; times beside hgraph's and that workload's own engine | 4a, 3b |
| 4c | M | `reduce`, tree and ordered | Pack RED; the reduce programs of the many-member workload (two keys in different subtrees, 1 % burst, remove and restore) | <= 16 B a key; calls of `f` for one change <= levels | Dictionary slots for the engine trial (#3570), 4b for generated programs |
| 4d | S | By hand in `runtime/rust` (#3856), scalar and dictionary results and sinks. `capture`: the end of a part, its new start, `restart`, `.value` and `.error` held by the host; failures in members, a cut-short walk through hosts | Pack ERR, CAP; lifecycle L2's program; `examples.captured_lifetimes` (ERR-8); a restart by an input that the part reads only passively; a new part whose `dict` result lacks an old key | no scan in a cut-short walk; a `map` finishes its due members (MAP-12); `restart: false`: a million later ticks evaluate nothing (count) | 4b |
| 4e.1 | S | Scalar resolver | `reference_ticks.hgl`, rows 1, 8, 9, 14 and random graphs against the model | ns a reader reported | 4a, R1b.2 |
| 4e.2 (#3860) | S | Hand-wired selections by integer key or position, saved entries and recursive field deltas on a key change | Rows 4, 5, 11, 12, `reference_children.hgl` positions, expiry in `reference_ticks.hgl`, `examples.changed_endpoint.by_key` and a snapshot model in `graph::selections` | ns a reader reported; watch 24 B | 4e.1, 3b.4 |
| 4e.3 to 4e.4 | S each | Whole structs and lists, then `switch` and `if` with collections and references | Remaining rows, `reference_children.hgl` fields, the rest of `examples.changed_endpoint` and the four tests of references 4.1 | ns a reader reported; watch 24 B | 4e.2 |
| 4f | M | References in members of `map` and `reduce`; `reduce(map)`, `map` in `map`, a result of designations | Row 6; the composed programs before any host figure is quoted | bytes a member of five nodes with one reference | 4c, 4e.4 |
| Mesh by hand (#3857) | M | One host for joined meshes. Keyed feeds choose reads before stateful computation. Outside requests, inline creation, changing ranks, circles and retirement. Whole plans follow below | [mesh.md](mesh.md) §2 traces and a recursive model, including reversals, handovers and repairs | Three computations per sparse tick at 1,000 and 100,000 members. One visit per member per pass to count holds on a ring, one membership list per ring. Times in the graph bench | R1b.2 |
| Mesh plans by hand (#3903) | M | MESH-2, MESH-4 to MESH-6 items 1–5, MESH-9. A plan per implementation. Inline asks in branches and maps, including keys chosen by earlier results. | [mesh.md](mesh.md) §7, changing edges and losses against recursion, read-through aliases and pre-edit collection snapshots, pauses and handovers, growing circles across instances, hidden state and repair, text and struct keys, recursive instance bound | Three completed walks per sparse tick at 1,000 and 100,000 members. One pause per batch of new map targets. Two edge visits per single ticking leg in a steady basket. At most one rank visit per member on a newly requested chain. One retained result per changed endpoint shared by moving readers, none after the last one leaves. Graph bench reports times alongside map | #3857 |
| Mesh in a graph by hand (#3904) | M | MESH-2 item 3, MESH-3, MESH-6 item 6, MESH-7, MESH-8 item 2. The joined meshes as one node of the graph of a run. Asks from outside in the graph, a branch, a `capture` and `map` members, on the key book of a `subscribe`. Members as clients of `feed` and `subscribe`. `capture` in a member and around an ask | [mesh.md](mesh.md) §7: each row of the table in MESH-3, a handover inside against a request on its way, four askers of one member, the trace of `steady` and its variants through random pauses, a failure past the capture of its asker | A tick of one member walks one entry of 1,000 that ask for one each, and evaluates five nodes. A request for a key that is held makes no cycle | #3903, 6a, 4d |

**Stages 5 to 9.**
| Slice | Size | Delivers, can be run | Tests against hgraph | Budgets | Needs |
| --- | --- | --- | --- | --- | --- |
| 5 | M | Windows: ring, the value that left, an exit cycle only where read | Pack windows (END-9); with 4d: a window in the `.value` of a `capture` that empties while the part is ended | no cycle for an unread exit | 3a for the ring alone (#3571), 3b and 4d for the full slice |
| 6a (#3858) | M | Hand-wired `feed` and `subscribe` in graphs and `map` members, direct and feedback key books (keys of any `Key` type) | Simulated SVC and CSVC traces, hgraph activity records for shared and keyed reads | 10,000 members make one keys tick, one changed entry wakes one of 10,000 distinct readers. Times in the graph bench | R1b.2 by hand, 4f for generation |
| 6b | M | `request`, `publish`, clients in members, ids, time-outs | Pack; late client, removed client | post O(answers) by counter; a feed read by every member reported | 6a |
| 6c | M | Channels and `Connector`; HGL adaptors; the connector pack (scripted offers and cycles) | The connector pack on both targets | offer at the bound refused; nothing allocated a tick | 6b |
| T | M | Tenors as HGL over four primitives; the remaining value natives. **Every case of core and std passes** | The whole pack on both; nightly random programs | all gates | 5, 6c, V3b |
| 7a | M | The loop, clock rules and one wait for wakes and I/O. Vendor adaptors have their own threads | Live tier, path-gated: a busy graph still reads; nothing queued is lost at the peer's end | arrival to observation reported | Engine loop by hand with 7b (#3578), 6c for channels |
| 7b | M, M | Our network uses a proactor on the engine thread. Use io_uring on Linux when available and a readiness wait otherwise. Then the TCP client, file and line readers | Bytes equal to hgraph's adaptors; a task that wakes itself delays no cycle | one kernel entry a turn | With 7a for socket I/O, then the adaptors |
| 7c | M | Native providers: `<module>.decl.rs` from `hgl prepare`, the traits, a vendor thread behind a C interface | NATIVE pack; a missing provider fails by name | none | native note, 7a |
| 8a (#3859, first part) | M | TCP sessions on the engine wait. Crossed dials and 17 channels in both directions. IMAGE, DELTA, END, slow reader and restarts follow | No hgraph counterpart. Virtual time and [two processes](tcp-pair.md) by hand. Service bench's 19 tests and laws for the full slice | Count bytes and interleaved deliveries, report turns and elapsed time | Protocol and TCP trial under #3527, 7a and 7b |
| 8b | M, M | The shared-memory queue: the log, its model, kill tests, mutants | as 8a; the model | append and roll reported (bench: 30 ns, 2 to 3 ms) | Prototype under #3527, 8a for integration |
| 8c | M | Typed values read in place over the one layout | A delta of `dict<str, f64>` read where it lies; another definition refused | copies a key only where the result lacks it | 8b, 3a |
| 9 | M each | Status page, event ring, `hgl ps`, trace and profile readers | none | observation off costs nothing in generated code | R4 |

The first part of 3c (#4543) writes structs, tuples and lists of a fixed length: a node reads their parts
and gives one whole, a graph reads the parts of that, and an `atomic` struct is one value. Lowering gives
`Part`, `Step` and `Make` beside the typed leaves, and the plan of a hook's `var`, loop
and expression statement beside its typed statement (#5247). A node now writes and invalidates one part, reads back its
result and passes on an input.
Each part has its own readers (#4547). A struct can be generic, and a part an enum, a nullable, a struct in a
tuple or a list, or a list in a struct. An `atomic` of any struct with an ordinary form is one value (#5302).
A window of scalars is a part too, and an entry of a dictionary (#5316).
Refused are a struct with a list that grows, a set or a dictionary as a part of a connection, a nullable
struct as one, and one that holds itself (TYPE-6). Left are general composite deltas, field defaults, write facts,
the valid-child count, delayed stamps above 8 and sparse edits from 16 children.

Generated code uses the table of 3b for sets and dictionaries of scalars (#4599): a node reads and writes
one by key, whole or as a change, and a graph follows one entry. A dictionary of structs, tuples or fixed
lists keeps each entry as an `InPlace`, whose parts are written, stamped and followed alone (#4608). A node reads
the properties of a change, a call lifts over a set or a dictionary, and value code changes a local in place and has
keys with parts (#5199). A place inside a local is changed in place, and the `updated` of a dictionary of structs,
tuples or fixed lists of scalars is read (#5212). A list of scalars that grows is the dictionary of its positions, in a
node, a lifted call and a branch too (#5215). Left of slice 3b on generated code: a list that grows of anything else,
a dictionary of such lists, one of sets or of dictionaries in a node, a key of a connection that has parts or is an
enum, a key that has chosen fields (TYPE-25, #3966), and the `updated` of a dictionary whose entries hold structs,
tuples or lists.

Ordinary values hold structs, tuples, lists, sets, dictionaries and nullables in value functions, hooks
and assertions (#4683). They are the engine's `Both`, `Vec` and `Option`, so no type is generated and a
crate can name a struct of another. Lowering gives `Member`, `Compare`, the plan of a structural `==`
(`hgl_lower::equality`) and each computed constant as a function. Left: `append`, a write of a field, a
result, and a lifted call over such a value.

Of 2c.3, generated nodes have `scheduler`, `alarm`, `clock`, `logger` and the store, in every hook, in a value
function that is lent one, in a branch and in a member of a `map`, and they switch their inputs. Lowering says what
woke a node and what it uses (`hgl_lower::capabilities`), and the marks `DROPS`, `CLOCKED` and `SWITCHED` come from
that. A graph puts values in the store and reads it as it is built. A bound of an `eval` is any ordinary value, and an
integration test has its `run_config` and makes a `run` in real time. Reported with their place: a capability under another name, a store
key that a setting gives, `buffer_pool`, a switched `ref` input,
and `scheduled()` in the first value of a cell.

Of V2 and V3a, generated code has `format`, `debug_print` and `write` in value functions and nodes, over scalars,
dates, times, durations, enums, and lists, sets, dictionaries and tuples of these (#5201). `format` and `debug_print`
also take a struct, by its own `convert`. In a graph both take scalars, with `require_valid` and `sample`, and `format` also
`not_valid` and `ticked`. There both take an enum, a set, a dictionary of scalars or of tuples, a tuple and a fixed
list, a struct and a dictionary of structs. A `convert` that can fail gives its error where the
result is read. A `debug_print` of a type with its own `convert` stands in the program's crate (#5308).
Reported with their place: in a graph, a `format` with no connection and no `trigger`, and a dictionary whose entries are
or hold a fixed list; the text of an `error`, a result or a `Type`; a tenor on a connection or as a setting
of a lifted call, as value code alone writes its text; and every zone.

A `signal` is a connection of the engine's `Signal`, which carries nothing (#5311). A graph takes any connection as
one, a node asks whether it ticked and whether it is valid, and a `trigger` is one. A graph also tests a connection of
a nullable scalar or enum against null, compares two of a nullable scalar, reads a payload that a test proved and reads
a property of a date or a time. Reported with their place: each of these of a nullable composite (#5215), a `T` taken as a
`result`, a comparison by an `==` that the program declares, a property of a value with a zone, and a parameter that is
a `bytes`, whose `is_contiguous` waits for that.

Of 2b's cells, generated code has a `state` and a `cache` of every ordinary value that a local can have (#4627,
#5200). Left is one that holds a change.

Of 4a, generated code has `if` and `switch` over a connection (#4627, #4737, #5200): with
and without `else`, by a `bool`, an integer, a text or an enum, with an early `return`, a `var` that a branch
assigns and ordinary values. A result is a scalar, an enum, a nullable of one, a struct, a tuple, a fixed list, an
`atomic` of one of these three, a set or a growing list of scalars, or a dictionary of scalars or of composites, and a branch takes
any of these. Several results are the parts of one composite. A node takes, keeps and gives an enum and a nullable
of one, and takes and gives the nullable of a struct or of a set, a dictionary or a growing list of scalars. Reported with their place: the nullable of a tuple or a fixed list on a connection, and a set, a dictionary or a growing
list among several results (#5215), and a window as a result or taken.
A failure as the graph is built keeps the order of the source (ERR-17), without a second wiring of a branch.

Of 4b, generated code has `map` over dictionaries, sets and lists of scalars that grow (#4736, #5192), up to four with
`keys` among them: a callback named or written in place, settings, the key, and each join. Over a fixed list it is
wiring, a pass for each position. An entry, a result and a connection that all members share can be a scalar, a struct,
a tuple, a fixed list, or a set or a dictionary of scalars, and a function can give nothing. A `map` can stand in a
branch or in a member of another, over a dictionary made there. A cycle evaluates only the members with something new.
The pricing example uses `map` on both targets. Reported with their place: a list that grows of anything but scalars,
more than four splits, a join that only wiring knows, and a trace of a dictionary of collections. 4b is not
complete: the many-member workload, its checksum and its times are left (#5211).

Of 4d, generated code has `capture` of a graph, a node, a lifted call and a `map` (#5191): with a scalar, an `error`, a
`result`, a struct, a tuple, a fixed list, a set or a dictionary of scalars, or no result, with `restart`, in a branch, in
a member and in another. `.value` and `.error` can go to a node, to a branch and out of the graph, and a node and a value
function make, test, take apart and raise an `error` and a `result` of a scalar. Reported with their place: a window taken
or given, a dictionary of structs or an `atomic` as the result, an input given to a `ref` parameter, a `capture` read in a
function written in place, and the equality of two errors or results.

Of 4c, generated code has `reduce` over the values of a dictionary of scalars, also one that a `map` made, and the
tree and ordered forms over a list of a fixed size (#5193). The function is a value function, a node or a graph, with
what it captures, and with or without an identity. A value function takes at most 16 B a key where a
value has 8 bytes. A text has 24 in each result. A node or a graph has a frame for each step. hgraph does not fold a dictionary (#370), so the programs of one run on hgl-rust alone. Reported
with their place: a `reduce` over a set or a list that grows, a struct or a collection as a member or a result, a
function that takes each position as null, and a collection that the function captures. A `reduce` by a graph in a
member of a mesh fails the run where a later walk of a cycle evaluates it; one that leaves it out goes on. The reduce
programs of the many-member workload are left too.

Of 4e.1, generated nodes have `ref` parameters and `ref` results of scalars, enums and nullables of these (#5301): of an
input whole, of a position of a fixed list, a field, a tuple position and an entry of a dictionary by key, in a graph, a
branch, a member of a `map` and a step of a `reduce`, and beside a timer. Reported with their place: a reference to a
composite, to a collection or to a `str?`, a child of a `ref` parameter, a position of a list that grows, a
designated input beside one that is switched, a `capture` that gives a connection to a `ref` parameter
or takes the result of a node that gives one, and a `ref` input that is given what left a branch, a member or a step, a part of an
entry that a key selects in a graph, or an entry that a member of a `map` can lack (#5965).

R2's scalar graph and node wiring is complete through R2.7. The first part
of 2b writes the value functions `step` and `mixed` and the piece that lifts
`step` in the scalar example from #3071. R2.5 tracks operations and their failure
locations inside handlers.

Of 3d, generated code has sources (#5194): lowering cuts a body into stages and the Rust writer makes a
state machine of them, with `state`, `cache`, `start`, `stop`, `clock`, `logger` and the store (#5223), loops, settings that are scalars or lists of them, and each type of
result that a node gives but two: a window of a duration over lists, sets or dictionaries, and a nullable
composite. The scalar example runs whole from it. Reported with their place: those two,
and a setting of any other type. Of 3e,
core's `replay` waits for a list as an argument in a graph. `record` waits for a list in a `state`, `clock`
and `global_state` in a node, `stop` in a node, and `delta_value` as a result.

## 6. Side by side

The lanes identify the work. Several authors can work in a lane when their files are separate.

| Stage | A lowering | B engine | C emitter, CLI, harness | D values, natives, reference |
| --- | --- | --- | --- | --- |
| 1 | N1 to N4b, N5 in two parts | R1a and R1b | H1, H2, R3, R2.1 to R2.3, R2.6, R2.4, R2.7, R2.5, R4 | V1, X1 (trial) |
| 2 | 2a | 2c.1, 2c.2, 2d | 2b, 2c.3 | V2, V3a, V3b |
| 3 | 3c (IR) | 3b.1 to 3b.3, 3d by hand | 3c and 3d (emitter), 3e | 3a |
| 4 | 4a (IR) | 4a to 4d (engine) | emitter of each | 4e, the many-member workload, 4f |
| 5, 6 | service plan | 5, 6a, 6b | 6c | T |
| 7 to 9 | - | 7a, 7b, 8b | 9 | 7c, 8a, 8c |

### Lowering and the Rust emitter

N1 and N2 landed in #3287 and #3506. N3 (#3563) precedes N4a and N4b. The run plan part of N5 landed
separately in #3343. That lets work on assertions start while the node IR is still being built.

| Order for core | What unlocks it |
| --- | --- |
| R2.6 (#3102), `assert eval` and `assert raises` | R2.3, the native table and the test plan are on main |
| R2.4 (#3100), handlers | N3 |
| R2.7 (#3103), generic instances and sinks | R2.4. Most of core's value functions are generic |
| R2.5 (#3101), operations in handlers | R2.4 and N4b |
| 2a then 2b, value functions | Start after N4b alongside the rest of N5. Do `if`, `let`, `return` and calls before `var`, `for` and `while` |
| 3c, collections, nullable values and text | Use the type and table work below. Then take `state`, timers and the rest of 2c.3 |

Core's case counter (#3282) and native table (#3274) landed before R4. Numbers, text and bytes, dates and
times, and tenors (#3278 to #3281) share the table. N4a adds the checked operation list in lowering.
R4 compares the scalar pack on both targets.

### Portability alongside N3 and N4

Move one language decision at a time to `hgl_lower`. Keep C++ representation and refusals in hgraph.
Run `scripts/compare-emit.sh` against the base and record the exact counts in `crates/hgl_source_checks/src/tests/hgraph_boundary.rs`.
The first three moves reduced expression and callee reads in `keyed.rs` from 86 to 17 (#3283),
`store.rs` from 32 to 2 (#3284) and `tests.rs` from 9 to 4 (#3285).

| Issue | Decision moving into lowering | Base |
| --- | --- | --- |
| #3286 (#3576) | Containment, inheritance and delta field types in `composites/layouts.rs` (113 to 63 type reads in #3576) | #3264 |
| #3582 | Child paths and declared endpoint types in `endpoints.rs` | main |
| #3584 | Which designations a `ref` result samples or follows in `references.rs` | main, independent of #3582 |
| #3585 | Delta properties and omitted values in `composites/construction.rs` | #3576 for `property_type` |

### Engine, values and network

| Work that can run by hand | What still follows |
| --- | --- |
| 3b.1 and sets landed in #3322 and #3457. The 3a layout landed in #3516 | Stamped dictionary entries (#3574), then cost per update (#3580), then the hosts, `map` and references over any key (#3724). Add nested deltas separately |
| Fixed scalar `switch` and `if` (#3481), tree and ordered `reduce` (#3577) | Generate them with 4a and 4c. A hand-wired reduction can run before generated `map` |
| The window ring (#3572) and the source experiment (#3579) | Schedule exits only for readers. Compare async and a state machine, then build `Work::Source` by hand before generating sources |
| One loop for proactor completions and clock wakes (#3578) | Test with scripted I/O first. Bind channels after 6c |

The network protocol (#3527) runs alongside the engine. Codec (#3543) and feed (#3568 and #3542)
landed on main. Frame (#3536) merged into `operator/net-base`. Until it reaches main, include #3536
in the stack for both the simulated session (#3546) and the single-thread TCP trial (#3547).
Exercise link, mux, image and locator in virtual time. The session joins frame, link and mux.
The TCP trial can start with frame and mux. It and the shared-memory prototype (#3548) precede
service binding. Generating HGL `feed` and `subscribe` follows the hand-wired 6a runtime.

## 7. The four costs, where each is first measured
| Cost | By hand | On generated code | Acceptance |
| --- | --- | --- | --- |
| 1 Construction | R1a.2 | R2.3, R4; again in each stage on its newest kind of node | 10,000,000 nodes to the first tick |
| 2 Start and stop of a member | R1b.1 | 4a, 4b | the lifecycle classes (remove, restore, nested) |
| 3 Memory | R1a.2, R1b.1 | 3b, 4b, 4c, 6b | the workload's 250,000 members and a 2,500,000 profile |
| 4 Scheduling in `map` | R1b.1 | 4b, 6b | the workload's cycle classes; one key due of 1,000,000 |

## 8. Risks
| Risk | Sign | Answer |
| --- | --- | --- |
| The C++ changes while decisions move into lowering | `compare-emit.sh` fails | One decision a pull request; a C++ change is a pull request of its own |
| The table is correct and slow (2 to 6 times a plain map a tick) | 3b's report | Its named mends inside 3b.3; the budget is a report, the laws are the gate |
| A pattern proven in one instance fails across members (references, watches) | 4f's composed programs | R1b.2 and 4e run in a member from the start; no figure before 4f |
| Rust build time of generated crates | R3's report | Dev profile at opt 0 for generated crates, the engine built once |
| The hgraph base line is wrong where a rule says otherwise | A difference in the records | hgl-rust follows the rule; the case goes on the list of differences (OPEN.md part D) with its program, and the owner validates it, since the rule may be the bad one |
| The plan outruns the authors | A slice waits more than a week | Stop after the stage; every stage ends releasable |

## 9. Not in this plan
A checkpoint; threads in a graph; merging (after its note); giving chunks back and compaction of a slab; a proactor for macOS
and Windows; narrow stamps; users' observers; generated `mesh`. Each is kept possible by section 4.
