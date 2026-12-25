# Scale: the four known costs of hgraph, budgets for `hgl-rust`, and a prototype

**Proposed, 25 Dec 2026. Nothing here is agreed.** hgraph code read only as `git show 2fbf6ec83:PATH` (the clone's HEAD is older; six of the references below were read
again that way); hgraph measured through the compiled tool with SDK 0.9.41. Prototype: the study's bench, kept outside the repository (one file, `rustc -O`; `scale-v1.rs` is it before
the 64-bit mode), outputs and hgraph runs are kept with the study's bench, outside the repository. Host: 128 cores, load average 155-300 in every run: times ±30%
and more, worst cycles are the host's. Bytes and allocation counts do not depend on load. Section numbers are kept: engine-core.md version 2 cites them.

The owner's concern: large graphs in use take many minutes to start, and starting and stopping the elements of a `map` has been costly. So **time to first tick** and **key churn**.

## 1. Where the four costs come from in hgraph
Measured here: compiled HGL, `-O2`, one cycle then stop (construction + first tick + teardown; not separable).

| Case | Nodes | CPU s | Peak RSS | Per unit, net of the fixed cost |
| --- | --- | --- | --- | --- |
| Static chain | 10,000 | 0.11-0.12 | 27-30 MB | 11 us and 2.3-2.6 KB a node |
| `map`, 1,000 keys, child of 10 nodes | 10,000 | 0.12 | 26 MB | 11 us and 2.1 KB a node |
| `map`, 100,000 keys, child of 10 nodes | 1,000,000 | 12.7 | 1,935 MB | 133 us and 19.8 KB a child |
| `map`, 100,000 keys, child of 3 nodes | 300,000 | 6.1 | 916 MB | 64 us and 9.1 KB a child |
| Dictionary of 100,000 keys, no `map` | 0 | 0.33 | 47 MB | 4.4 us and 430 B a key |

Fit: **10 us and 1.5 KB a node, plus 34 us and 4.5 KB a child**: 10 million nodes need two minutes and 15-20 GB before the first tick. That is the "many minutes".

Measured in another C++ prototype (17 October 2026: idle core, 250,000 inner graphs of 5 nodes in chained and nested maps, 500 updates a cycle):

| Engine, all nodes C++ | Population | RSS | Ordinary cycle p50 | All 250,000 due | Remove / restore 475 graphs |
| --- | --- | --- | --- | --- | --- |
| hgraph, then current | 4.23 s = 16.9 us a graph | 1.50 GB = 6.0 KB a graph | 4.16 ms = 8.3 us an update | 0.78 s = 3.1 us a graph | 5.6 / 15.8 ms |
| That prototype | 0.89 s = 3.6 us | 0.22 GB = 0.9 KB | 1.10 ms = 2.2 us | 0.19 s = 0.74 us | 1.6 / 5.8 ms |

His hgraph figures per node are 3-4 times below mine (other release, other path, idle host): unexplained, both kept. His reasons taken over: measure by phase (wiring,
construction, population, cycles, stop) and by class of cycle, through public interfaces, with a checksum, memory per inner graph with all the engine adds; a child has
no engine or clock, only a small context (64-72 B, 7.9 ns to make, `benchmarks/evaluation_context.md`), the rest shared on the stack.

Why, from the code (sizes computed from declarations; the gap to the measured bytes is not traced):

| Cost | Where | What is done |
| --- | --- | --- |
| 1 Construction | `src/hgraph/runtime/graph.cpp:801-834` | Per node `construct_node_storage` and a schedule record (three times, 24 B), then `bind_edges`, a path walk per edge (`:611`); `attach_nodes`, a table call per node (`:856-866`); start is a pass over all edges (`:1399-1435`) and a scan for the next wake (`:586-592`). One block per graph, no heap object per node, but every node is constructed, bound and attached singly through type-erased tables |
| 2 Child start | `src/hgraph/runtime/map_node.cpp:800-880` | Per key: copy of the key, the **whole** `construct_graph_storage` of the child, key source bind, creation of the result entry (`:861`), bind of every child input and the output (`:867-874`), child start, a schedule observer. A `compose` map builds a `GraphBuilder` and a separate graph per key (`:833-846`). A source that re-points re-runs both binds for every slot (`:1378-1394`) |
| 2 Reduce | `src/hgraph/runtime/reduce_node.cpp:96-302` | One nested graph per inner point of the tree (`:46-51`); inputs re-bound along the path to the root at each add and remove (`:612`, `:2112`, `:2918`); two banks swapped when capacity changes (`:238-241`). Only "lifted" kernels avoid the graphs (`:294-302`) |
| 3 Memory | `runtime/node.cpp:411-420`, `runtime/graph.h:162-166`, `types/time_series/ts_data/types.h:77-100`, `ts_input/target_link.h:240-265` | Node record 56 B, schedule 24, output tracking 48 + value, input link about 144 (tracking, link state with a vptr, notifier): **at least 280 B a scalar node**, nested graph header about 312; measured 1.5-2.6 KB. Children of one template share only the builder |
| 4 Scheduling | `graph.cpp:1700-1737` | Each evaluation of a graph scans **every** node (least of three times, compare, fold the next time): a child of 50 nodes with one due pays 50. The `map` is sound: due bitmap, heap of `(when, slot)` (`map_node.cpp:185-226`, `:1284-1291`), no walk over keys. A child with a wake also costs a tree node in its parent (`graph.cpp:243`) |

Kept (the owner's patterns, and they work): one block per graph; children by slot; a due bitmap and a heap in the map; the heap-indexed reduce tree; lifted kernels. The
cost is per-child work that is equal for every child (construct, bind, attach each node) and 300-2,000 B of bookkeeping a node.

## 2. Budgets
Budget = two to three times the prototype, whose nodes are `f64` adds without hooks, containers or references. Bytes and allocations are tests; times are recorded.

| Unit | hgraph (measured here) | Budget | Prototype | Reason |
| --- | --- | --- | --- | --- |
| Bytes, scalar node, every node different | 2.3-2.6 KB | **64** | 36.1 (32-bit stamp), 40.1 (64-bit) | Plan entry 24-32, link 4, subscriber 4, value 8, stamp 4-8, due 1/8 |
| Bytes, one input | about 144 computed | **8** in the plan, **0** in a child | 8 | A link is an offset, a subscriber a rank |
| Bytes, node inside a child | 1.5 KB | **16** | 12; 16 with 64-bit stamps | Value 8 + stamp; the plan is the template's |
| Bytes, child, fixed part | 4.5 KB | **96** | 16 in the block + 51 in the host | Header: start, wake, due word. Host: generation, key index, source, result, two bits |
| Bytes, child of 2 / 10 / 50 nodes | 9.1 KB (3 nodes) / 19.8 KB / - | **128 / 256 / 900** | 93 / 189 / 669 resident, all included; 101 / 229 / 869 with 64-bit stamps | 96 + 16 a node |
| To first tick, a node | 10-11 us | **100 ns** | 19-36 ns | Section 4 |
| Start of a child of 10 | 133 us | **500 ns** | 130-260; 216-312 with first evaluation | A copy of the image, no binding |
| Stop of a child of 10 | inside the 133 us | **no more than a start** | 60-290 | 3.4 |
| One key due of 1,000,000 | not measured | **1 us** | 300-430 ns a child, 30-43 a node | Two cache misses: block, source slot |
| All children due | another prototype: 3.1 us a graph | **10 ns a node, linear** | 62-64 ns a child of 10 | Slot order is memory order |
| Quiet map of any size | - | **10 ns a cycle** | 3.4-4.6 ns | One word |
| Reduce, bytes a key | a nested graph per inner point | **16** (8 inner, 8 leaf) | 16.8 | 3.5 |
| Reduce, one change | log n graph evaluations | **1 us** cold, **100 ns** warm | 312 / 43 ns, 20 levels | 20 loads, upper levels cached |

Same shape, 10 scalar nodes a child: a start about 600 times cheaper than hgraph as measured here, memory about 100.
- **Shared by all children of a template**: code, plan entries, links, ranks, levels, subscriber and port masks, `const` values, the initial image, the lists of nodes
  with `start`/`stop` hooks and of fields that need a drop, `NodeDesc`. **A child owns**: values, stamps, state, a due word, start time, pending wake. **The host owns,
  per slot**: key, generation, source slot, result entry, a due bit, a free bit.
- **Relative links.** A link inside a template is an offset from the child's own block; a link to the outside is a port the host resolves once. A child is a byte copy
  of the image: **no binding step exists**, and a source that re-points changes one field of the host (against `map_node.cpp:867-874` and `:1378-1394`).
- **Stamps.** Proposed: values and stamps in separate runs of a block; a 32-bit stamp in microseconds from a base held per page (71 minutes); before the range ends the
  engine re-bases the pages written since, older stamps becoming "valid, before the base" (0.3-0.45 ns a stamp: 3-5 ms for 10 million, every half hour, page by page);
  64 bits where the program reads a value's time, and in windows. Measured against 64 bits: no difference in time when all are due (64.0 against 64.1 ns a child; 7.6
  against 7.5 ns a node); in memory 40 B a child of 10 (21%) and 200 B a child of 50 (30%), and a start of a child of 50 at 396 against 713 ns, since a start is a copy.
  Validity bits with one stamp a child (2 bits a node) would save 4 B more: not prototyped.
- **Empty and quiet children.** A quiet child is never read: no scan, clock or queue entry. A child whose image is zero starts without a copy on a page that comes
  zeroed. **Lazy parts**: containers, windows and nested hosts are an empty handle in the image and take memory at their first write; a nested `map` without keys is 16
  B.
- **Different nodes against children.** Nodes wired by a loop pay a plan entry each: 36-40 B, 10 million in 345-383 MB; in children 12-16 B. The compiler should turn a
  wiring loop of equal bodies into one template with N blocks. How the bodies are stored is the implementation's own choice, never a rule.
- **Memory is reused, not given back** (the owner, 25 December; OPEN.md C3). Blocks lie in chunks that never move. A slot that is free goes on the free list and is taken
  again by its number, as in hgraph. Memory may grow and does not shrink.
- **Giving chunks back is not part of version 1.** What the prototype showed, for a later version: 2 MiB chunks of one reservation, the lowest free slot taken first, a chunk
  without a live child returned (`madvise`) after the cycle. 1,000,000 children of 10 nodes: 190 MB; 126 MB after the upper half went; 190 MB after it returned. After a **random** half went: 190 MB, since blocks do
  not move. They may: nothing holds a child's address, only `(slot, generation)`; moving costs a slot-to-block table (4 B, one load).

## 3. Scheduling in maps, churn, stop, reduce
**3.1 Finding the due child.** Each host has a bitset over its slots with summary levels; a child has one due word in its header (two up to 128 nodes). `mark` sets the
node's bit, the child's bit in its host, the host's bit in its parent, and stops at a bit already set. The walk takes the lowest slot, so in memory order.

| 1,000,000 children of 10 nodes | Prototype |
| --- | --- |
| Nothing due | 3.4 ns a cycle |
| 10 keys due | 3.0-4.3 us a cycle, 300-430 ns a child (children of 2: 220-260 ns; of 50: 910-945) |
| 10 leaf children due, three hosts deep (100 x 100 x 100) | 2.3 us a cycle, 226 ns to mark through three hosts and find one |
| All due | 62-64 ns a child, 6.2 ns a node (children of 2: 10 ns a node; of 50: 4.0-4.4) |
| A timer in every child, 10 fire a cycle | 4.1 us a cycle, 406 ns a child; setting one 31 ns |
| All 800,000 timers fire in one cycle | 154 ns a child: the heap, not the walk |

At this size the figures count cache misses (block, source slot, heap path), not instructions.

**3.2 Timers.** One binary heap of hints for the run suits few timers, not a million: 12-24 B a hint, 20 levels a pop, and a burst is no linear walk (154 against 62
ns). Proposed: hints per host; where children share a period, buckets by due time (a push, no sift); a fired bucket sets bits that the walk takes in slot order.

**3.3 Churn.** Each cycle `rate` keys leave and `rate` arrive while 10 others tick; a quarter of the children hold a timer, one node in five has state; 20,000 cycles.

| Children x nodes | Rate | Median cycle | p99 | Worst | Allocations (starts) | RSS before / after |
| --- | --- | --- | --- | --- | --- | --- |
| 1,000,000 x 10 | 10 | 8.4 us | 91 us | 3.3 ms | 3 (200,000) | 184.4 / 184.5 MB |
| 1,000,000 x 10 | 100 | 42.5 us | 182 us | 9.0 ms | 4 (2,000,000) | 184.3 / 186.4 MB |
| 100,000 x 50 | 10 | 16.5 us | 41 us | 4.0 ms | 3 (200,000) | 66.8 / 66.8 MB |
| 250,000 x 5 (a user's size) | 25 | 11.5 us | 32 us | 3.1 ms | 4 (500,000) | 33.4 / 33.9 MB |

A stop, a start and the first evaluation together are about 400 ns (8.4 us less 4.3 for the ten ticks, over ten). The allocations are growth of the hint heap. The worst
cycles are milliseconds on a host at load 240-300; nothing in the program coincides with them; an idle pinned core is needed to say more. Against a user's lifecycle
cycles (475 graphs: 5.6 and 15.8 ms on hgraph, 1.6 and 5.8 on another C++ prototype) the budget is 0.25 ms. **Not in the prototype**: a nested `map` inside the churned child (on
start 16 B of image; on stop the stop of its own children), hooks with real work.

**3.4 What a stop must do.** In the cycle, because a reader can see it: run the `stop` hooks, in reverse rank, of the nodes that have one (a list in the template:
without hooks there is no loop); report the key removed in the result; raise the slot's generation; set its free bit. After the cycle, in a batch from the retire list:
drop fields that own memory (a list in the template; scalars have none), stop nested children. Never: unbind an input, remove a subscription, clear
hints or watches singly; a stale one is discarded when met, by its generation. The measured 60-290 ns is mostly the removal from the key index, which belongs to the
dictionary that lost the key; a `map` that reuses that dictionary's slot numbers has no index of its own.

**3.5 Reduce.** For a pure `f`: arrays by level, `level[l][i] = f(level[l-1][2i], level[l-1][2i+1])`, leaves by the source's slot number, a missing side passed through.
No node, instance or link: n-1 entries of the value's size; growth appends to each level and adds one on top. 1,000,000 keys: 16.8 B a key; built by single adds 189 ns
a key; all keys in one cycle, bottom-up, 1.25 ns a key; one change 312 ns cold, 43 warm; a removal 281 ns. Where `f` is a sub-graph with state the arrays hold blocks of
its template: still no binding, the inputs of entry `i` are `2i` and `2i+1` by arithmetic. hgraph has only the general case, lifted kernels apart.

## 4. Construction: from the plan to the first tick
Every node different, one thread, memory not yet touched (the template form is the last line):

| Nodes | Stamps | Plan | First touch of memory | Start hooks, 1 node in 10 | First evaluation of all | Total | A node |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1,000,000 | 32 / 64 bit | 9.4 / 12.6 ms | 2.7 / 4.8 | 0.8 / 1.1 | 6.1 / 7.5 | 19.0 / 25.9 ms | 19 / 26 ns |
| 10,000,000 | 32 / 64 bit | 150 / 212 ms | 51 / 50 | 12 / 19 | 67 / 79 | 280 / 360 ms | 28 / 36 ns |
| 10,000,000 in 1,000,000 children | 32 / 64 bit | shared | in the add | none | in the cycle | 216-249 / 312 ms | 22-25 / 31 ns |

- **At compile time, per piece**: layout, offsets, ranks and levels inside the piece, relative links, subscriber lists and masks, the image, hook and drop lists, as
  `static` tables. **At start**: read `const` values, choose pieces, give each a base rank and offset, resolve links between pieces, reserve memory. Planning is by
  piece, not by node, and once per template. Here the plan is half of the start: it is the part to move to compile time.
- **Memory**: one reservation per block and per host. Zero pages from the system are the initial state wherever the image is zero: nothing is written twice. First touch
  of 1 GiB in 4 KiB pages: 292 ms (1.1 us a page), 15-25% of a start. **Huge pages on request made it worse here**: 1 GiB took 73 s, and adding 1,000,000 children 5.3 s
  against 0.17 s (the loaded host compacts memory inside the page fault). Never requested by default: a setting.
- **Start hooks** run from a list of the nodes that declare one. **First evaluation** is a cycle with the ports marked: the engine never passes over all nodes.
- Not in the prototype: a plan read from a file, `const`-dependent wiring, containers, references, services. 100 ns a node leaves a factor of three to five for them.

## 5. Prototype runs
`scale flat32|flat64 N`, `map K T [wide] [huge]`, `churn K T RATE`, `reduce N`, `nest`, `pages`, `sortend N`; each prints the load, and counts allocator calls itself. A
tick, a quiet cycle and a reduce change made 0 allocations; building 1,000,000 different nodes 8; adding 1,000,000 children 123-127 (table growth).

## 6. What must change in engine-core.md, and the limits as tests
All from slice 1: they fix layouts that generated code relies on. Version 2's answer is in brackets (section 8).
1. **`Slot<T> { stamp: Time, value: T }`**: stamps leave the value; their width is the template's choice. [Not taken.]
2. **"A bitset by rank for each instance, in Sched"**: the due word in the child's header, a bit a child in its host. [Taken.]
3. **Timers**: hints per host with buckets, not one heap for the run. [Not taken: one heap, one hint a node.]
4. **Child header `{started_at, slot, gen}`**: generation and slot are the host's arrays. [Taken. The reason given, that a freed block's pages can be
   returned, is not part of version 1.]
5. **Start and stop**: hook and drop lists in the template; drops and nested stops after the cycle. [Taken; page return is not part of version 1.]
6. **Reduce**: level arrays; "a tree of `f` instances" only as blocks in those arrays. [Taken.]
7. **"Sched keeps the live instances in start order"**: a list entry a child and work at every stop. [Now `start_no`.]
8. **Links**: a template's links are relative and no step binds a child. [Taken.]
9. **Its section 8**: a user's benchmark (250,000 inner graphs, its checksum, its phases and cycle classes) as the acceptance run of the `map` slice. [Not yet there.]

Limits as tests that count and fail, in the engine's suite from slice 1:
- **Allocations** (a counting allocator, as in the prototype): a tick 0; a quiet cycle 0; a start into a slab with room 0; a stop 0; S starts and stops at constant
  size: a constant (table growth), never proportional to S.
- **Bytes**: plan bytes a node `<= 64` for different nodes; block bytes `<= 16 + 16 x` scalar nodes; host bytes a child `<= 96`; a template's plan equal at 1 and at
  100,000 children; reduce `<= 16` B a key for an 8-byte value; K keys added and removed, then K added again: the slots of the first round are
  taken and no chunk is added; at most one hint a node.
- **Work counters** (test builds): children visited == children due; nodes evaluated == nodes due; words read to find a due child `<= levels + 1`; calls of `f` for one
  reduce change `<= levels`; bytes copied at a start == block size; hooks run == hooks declared; binds at a start == 0; slots visited in rising order.
- Times: recorded at each release by the same programs against the study's bench (kept outside the repository) and the large-graph benchmark, with the load; reviewed, not asserted.

## 7. Choices for the owner (no rule decides)
| # | Question | Options | Recommended |
| --- | --- | --- | --- |
| 1 | Order in which the children of one `map` stop when the run ends | **Withdrawn**: engine-core version 2 reads CRUN-6 as reverse order of start | Cost in section 8 |
| 2 | Can a program read the exact time of a value's last change however long ago? | a) always: 64-bit stamps everywhere, 4 B and more a node; b) only where the program reads it; the compiler widens those | b, after slice 1. **Answered:** a, exact however long ago (OPEN.md C1) |
| 3 | When keys leave at random, does a `map` compact its children to return memory? | a) no: memory returns only when a 2 MiB chunk empties; b) between cycles past a threshold, by moving blocks (unseen in HGL) | a in slice 1, layout ready for b. **Answered:** neither is required; free list and reuse by slot number, and no chunk is returned in version 1 (C3) |
| 4 | A wiring loop that makes N equal bodies | a) N node sets, 36-40 B a node; b) one template with N blocks, 12-16 B a node | b, after the `map` slice. **Answered:** a for now (C4); the storage is the implementation's own choice, never a rule |

## 8. engine-core.md version 2 against the prototype
| Claim of version 2 | Holds? | Measured (`out2-*.txt`) |
| --- | --- | --- |
| "About 90 to 110 B a key of the smallest `map`" | Yes, at the upper edge | 101 B a child of 2 nodes with 64-bit stamps, 109 with `start_no`; only if the index keeps no key (mine with the key in it: 25 B) |
| "`scale.md`: a child of 10 nodes 170 to 216 ns and 189 B" | **No**: that is the 32-bit layout | With its own 64-bit stamps: 229 B (237 with `start_no`), start 262 ns, 312 with first evaluation; a child of 50: 869 B, 713 ns |
| "31 to 66 ns a start or stop, child of two nodes, warm" | Stop yes; start **only into reused slots** | At 1,000,000 keys: stop 62-74 ns, start 79-91 ns reused, 176-214 ns into fresh memory |
| "30 to 56 ns a key warm" (scheduling) | **Not at a million keys** | 10 random keys due: 218-263 ns a child of 2, 300-430 of 10, 910-945 of 50; all due 21 ns a child of 2. The row needs both |
| "19 to 26 ns a node to the first tick" (construction) | A floor only | 28-36 ns at 10,000,000; the prototype has no `place`, record a piece or `const` read: version 2's assembler is not measured |
| "`start_no` costs 8 B a child, no list, no work at a stop, one sort at the end" | Yes | The sort: 40 ms for 1,000,000 children, 376 ms for 10,000,000, and 12-16 B a child while it runs |
| One heap, one hint a node | A choice with a price | 406 ns a fired child at 10 of 1,000,000; a burst 154 against 62 ns a child: the one walk that is not linear |
| 64-bit stamps beside the value | In time yes; in memory within budget, little room | Children of 2 / 10 / 50: 109 / 237 / 877 B against 128 / 256 / 900; a value under 8 bytes pays 16 (computed) |

Also open in version 2: a header of 16 B holds the due word and `start_no`; a pending wake or `started_at` makes it 24 (counted). The result read in the slab is one
cache line a child for a reader of all values (suspected, not run).

Not prototyped, so not claimed: hooks with real work, children with containers or references, nested hosts inside a churned child, timer buckets, block compaction,
validity bits, a plan read from a program file, a user's workload itself.
