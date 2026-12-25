# Review: performance of engine-core.md (NAME = performance)

Scope: the measurements and performance reasoning of `engine-core.md` section 8 and what rests on them, against owner
decision 3 (README: "the lowest latency for each event"). Code: `design/reviews/performance-work` (copy of `bench/rt` plus
`src/ext.rs` and `map::tail`). Outputs there: `base.txt`, `ext.txt`, `path.txt`, `tail2.txt`, `tail3.txt`.

Runs: Threadripper 9980X (64 cores, 128 threads; L2 1 MiB a core, L3 32 MiB a group), release, `taskset -c` on one core
(37; X1 repeated on 37, 11, 90), load average 150-237 the whole time: no quiet core existed. Figures are medians of
per-event samples (200,000 warm, 1,500 cold) unless marked; a sample carries 45-55 ns of timer (3 ns a node in X1).
Maxima are not attributable on this host; p99.9 is indicative only. "Cold" = 64 MiB walked between events (L1 to L3 gone):
an upper bound. "Warm, 100,000 nodes" = data in L3, not L2: the lower bound for a graph that size.

## What was reproduced (these figures stand)

- E1 scan 2.7 ns a node (45 ns / 2.70 us / 265 us), bitset 22-26 ns, heap 6-13 ns; E1b bitset 5-10 ns, heap 20-37 ns.
- E2 7.3-7.8 ns block + fn pointer, 6.0-7.3 links in plan, bounds check free (6.83 against 6.77), arenas 5.6-6.7, fused 1.25-1.40.
- E3 37 / 84 / 833 ns a cycle at 100 / 10,000 / 1,000,000 keys; stop-or-start 31 / 66 / 262 ns after taking off the feed.
- E1's scan is fair to hgraph's loop, and kind to it: `evaluate_nodes` (graph.cpp:1701-1737 at 2fbf6ec83) does the two
  `next_node_wake` calls per node as copied, plus a `child_wakes` tree lookup when a node has scheduled children, and two
  observer calls, a scope guard and an exception wrapper for each due node, none of which E1 charges.

## Findings

### P2-1. "Expected for a real node: 6-8 ns" falls: it holds only for one node kind, neighbours in memory, hot caches
Place: section 8 E2, section 5 "Dispatch", decision 5. E2 is a chain where every node is the same function (`add_eval`),
stored next to its input, all 1,000 or 100,000 due every cycle. X1 times one event = a path of 16 nodes in a graph of
100,000, a random path per event (ns per node, median; three cores):

| Shape | Warm | Cold |
| --- | --- | --- |
| Neighbours, 1 kind (E2's shape) | 8.8-13.1 | 149-177 |
| Neighbours, 16 kinds at random | 19-35 | 232-281 |
| Scattered (path nodes n/16 ranks apart), 1 kind | 13-19 | 327-376 |
| Scattered, 16 kinds | 82-153 (p99.9 617-900) | 607-623 (p99.9 1,475) |
| The 16 nodes merged into 2 pieces of 8, scattered | 4.7-5.9 | 148-151 |
| Control: 1,024 nodes (fits L2), scattered, 16 kinds | 12-15 | |

Cause (inference from the control row): with several kinds the indirect call is mispredicted, and the mispredict stops the
CPU from starting the next node's cache misses early; each hop then waits for its own. One kind hides it, a small graph
hides it. A 16-node event is 1.3-2.4 us warm and 9.8 us cold, not 16 x 7 ns = 0.11 us. Mend: state E2 as the floor; put
X1's shapes in the bench; decide merging and memory order (P2-2, P2-3) on these figures.

### P2-2. Storage in rank order with rank = (level, order of wiring) is the scattered case by construction
Place: section 1 "in rank order", section 2 "Unique rank", section 4 "split at the node's level". A path of depth d
crosses d levels, and each level holds that level's nodes of the whole graph, so the d nodes of one event sit in d distant
places of the block and of the plan. E2 never saw this: its bench splits at the node's own offset (`split: o.o`) and its
chain is in address order. Measured cost of the order alone (X1, 1 kind): 327-376 against 149-177 ns cold; with kinds
82-153 against 19-35 warm. Mend: storage order is any topological order chosen for locality (a node directly after its
last input, depth first); `split_at_mut` at the node's own offset still proves the aliasing, since every input is
topologically earlier; rank stays (level, wiring) for the due set and the failure order. The plan record goes the same
way (P2-4). Cost to state: section 7's "nodes of one level" split no longer falls out of the layout.

### P2-3. Decision 5 (function pointer first, merging later) is the wrong way round for the stated aim
Place: decision 5, section 5 "Dispatch". The doc prices merging at 4-5 times of 7 ns. X1: merged pieces give 15-30 times
warm (82-153 to 4.7-5.9 ns a node) and 4 times cold (607-623 to 148-151), because direct calls and fixed offsets let the
misses overlap, interior outputs need no due bit, and interior stamps can go (a stamp is needed only where a reader
outside the piece, `last_modified` (END-6) or a delta asks). Retrofitting changes what the generator emits (prologue,
epilogue, `Flow`, who marks). Mend: option b, or a: with the IR and the plan defined on pieces from the first slice and a
single-node piece as the fallback.

### P2-4. The engine loop of section 2 was not measured; the bench marks inside the node from an inline field
Place: section 0 `Entry { .., links: u32, subs: (u32, u32) }`, section 2 "A write marks nothing". In `bench/rt` the node
calls `cx.due.set(own.sub)` or `set(e.l[1])` itself, with one subscriber, and reads its link from its own struct or from
`Entry.l`. The design's loop adds a `Flow` test, a subscriber range in a second array and links in a third: two more
cache lines a node when cold (suspected 100-200 ns of the 600; not run). `DueSet` in the bench is three-level only: the
"15 ns (two levels)" column of E1 and "one word up to 64 nodes" have no code behind them in `design/bench`. Mend: one
variable-length plan record per node (function, offset, links, subscribers inline) in storage order; bench the loop as
designed.

### P2-5. "A wasted wake costs about 6 ns (E2)" is not measured, and decision 3a rests on it
Place: section 2 "Activity is the reader's", decision 3. E2 has no passive reader. A wake is a node visit: 6 ns only in
E2's shape, 82-153 ns warm and about 600 ns cold in X1's. Three places multiply it:
- A passivated input stays in the fixed list (core END-5: "Activity belongs to each input binding and controls whether
  it schedules its node"; capabilities.md:131: "a passive input wakes nothing"). The result is conformant; the cost is
  a node visit per tick. An input
  that is passive by declaration must be dropped from `subs` by the assembler; the doc does not say so.
- One `subs` range per node: a struct output with 20 fields wakes every reader of any field when one field ticks.
  hgraph subscribes at the level observed (notifiable.h: "registers a `Notifiable` pointer at the level it wants").
- A reader of many candidate targets (references) is woken by each: admitted under risks, unpriced.
Mend: static passivity and per-field ranges settled in the plan; the dynamic case priced by a bench of a passive reader.

### P2-6. The 99.9th percentile is unprotected: growth and frees happen inside the event
Place: section 1 "Slot table", "Late erase"; section 3 "Start"; E3. E3 reserves everything (`Dict::new(nkeys)`,
`kids: Vec::with_capacity`), so it cannot see any of this. X2, a dictionary loaded to 1,000,000 keys one key a cycle:
- Index growth: median 121-150 ns; the `set` that makes the index rehash takes 2.1 ms at key 114,688, 3.0-4.4 ms at
  229,376, 3.0-11.6 ms at 458,752 and 15.2-19.8 ms at 917,504 (7/8 of a power of two each time; three runs of two set-ups, `tail3.txt`
  prints the set numbers). All reserved: none of these; what is left there (1-3 ms at random sets) is the host's load.
- Arrays that move when they grow add 1.1, 2.4 and 7.3 ms at 2^17, 2^18, 2^19 keys. The design's "slots never move"
  avoids this only if the arrays are chunked; the bench's are `Vec`s.
- First touch of reserved memory: p99 1.0 us, p99.9 1.9 us (whole map path: p99 1.4 us, p99.9 3.5 us) against 100-120 ns.
- One cycle that removes 100,000 keys: 14.3-25.0 ms (three runs), of that the late erase 5.6-8.1 ms; 1,000 keys:
  207-296 us. Dictionary alone, no child stopped. "Drain the retire list" sits before the next cycle, so the next event waits for it.
- Slab chunks are not in the bench (a `Vec`); a new chunk is the same first-touch cost per page (suspected).
Mend: an index that grows in steps (two tables, a bounded number of moves per insert) or is sized from a launch figure;
chunks and arrays touched ahead of use, outside a cycle; the retire list drained in bounded slices when no event waits
(the generation rises at once, the index entry and the free-list push follow later).

### P2-7. Timer hints dropped lazily grow without bound for a re-armed timeout
Place: section 2 "Timers". A node that re-arms a 5 s timeout on every tick leaves one stale hint per tick in the heap for
5 s: 10,000 ticks a second on each of 1,000 keys is 50 million hints of 24 bytes (1.2 GB). X4, one push and one stale pop a tick:
50 ns at 1,000 hints, 90 ns (p99 981) at 1,000,000, 581 ns (p99 2,153) at 16,000,000. Mend: at most one hint a node:
push only when the new time is earlier than the hinted one; when a hint fires early, push the node's real next time.

### P2-8. A delta "computed on read" costs by size for wide fixed values, per reader, per tick
Place: section 1 table, row "Struct, tuple, `list<V, N>`". X3, one element of `list<float, N>` changed, one read of the
delta: N=1,000: 320 ns warm, 4.1 us cold; N=100,000: 31 us. Stamps kept apart from values: 180 ns, 2.5 us, 15 us. Every
reader pays it again. Mend: above a small N keep the `touched` list the dynamic collections already have; below it keep
the scan but with stamps in their own array.

### P3-9. No figure for memory, though owner decision 11 asks for it; stamps are over half of a key
From the bench structs, one key of the smallest `map` (child of two nodes): source slot 56 bytes (key 8, `Meta` 32,
value 16), index 19-39, result slot 56, child 40, live flag 1: 170-190 bytes, of which stamps, marks and generations
are 104. A `set<int>` member is 8 bytes of payload in 60-80. hgraph for comparison keeps 24 bytes of schedule a node
(`GraphNodeSchedule`) and two times plus a parent link and an observer set per tracked level (`TSDataTracking`); a
total for hgraph was not measured here. Mend: a table of bytes per node, per key and per child in section 8; `born`,
`died`, `mark` as one word if a rule allows (suspected saving 16 bytes a slot).

### P3-10. Section 9.2 describes hgraph as "a heap object per endpoint"; at 2fbf6ec83 hgraph plans one block per graph
`GraphRuntimeStorageLayout`, `node_locations[i].offset` (graph.cpp:395-407, 555-562) and `TSDataLayout.value_offset /
tracking_offset` (ts_data/types.h) are planned offsets in one allocation. What differs is the callback inside a write
(`Notifiable::notify`) and the type-erased tables. Owner decision 13 wants a stated reason for each departure: restate it.

### P3-11. No like-for-like figure against hgraph exists
E2 and E3 quote hgraph's figures as "Python-driven" and "other workloads". Only E1's loop shape is compared. E1's N is a
flat root graph; hgraph scans only the graphs it evaluates, so for a program of many small children the scan is root
nodes plus the woken children's, not all nodes (1,000 root nodes: 2.7 us a cycle, still 100 times the bitset). Mend: one
program run on both, or drop the comparison from the cost section.

### P3-12. Left out of every bench, each on the path of an event (not run; listed so the plan prices them)
Strings and other owning values (a free and an allocation per tick, drops at stop); wide values moved whole; the
parent's "last tick and count of valid children" written on each child write; a prologue over several inputs (one
possible miss each); start with an image copy and hooks (E3 writes three fields, and its churn reuses the slot just
freed, so it is hot); watches (a hash lookup in Sched per touched slot of every container: suspected, mend a watch bit
in the slot's `Meta`, which has 4 spare bytes); recording and trace (no cost model; must be a second loop, not a test per
node); `Flow::Fail` and `NodeDesc` (cheap, suspected).

## Which three changes give most

1. Merge from the start (P2-3): 15-30 times warm, 4 times cold per node, measured.
2. Order memory along the event path and put the plan record in one place (P2-2, P2-4), and wake only what will run
   (P2-5): 2-4 times per node measured for the order alone.
3. Take growth, frees and stale timers off the event (P2-6, P2-7): removes the 15-20 ms, 14-25 ms and unbounded cases.

## For the owner

- Expected size of a collection or `map`: a) a launch setting or annotation that reserves and pre-touches index and
  slabs, b) no figure, the engine grows in bounded steps, c) both; recommended c, with b as the default.
- Whether the order of evaluation may differ from the order of storage (rank stays as agreed in hgl_spec#636, memory is
  laid out by path): a) yes, b) storage follows rank; recommended a. It shows in HGL only through checkpoint and trace order.
