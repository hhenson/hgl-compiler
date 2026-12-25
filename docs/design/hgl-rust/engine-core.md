# Engine core of the `hgl-rust` runtime

**Proposed, 25 Dec 2026. Nothing here is agreed.** Read against core `fmain`, spec `1d946aa` and hgraph `2fbf6ec83`.
"(inference)" marks what I conclude and no rule states. I/O and the node IR are other documents. Experiments: section 8.

## 0. Shape: three kinds of memory in a run, each with one writer

| Memory | Holds | Written by |
| --- | --- | --- |
| Plan, one per graph template | Nodes in unique rank order: functions, offset, level, links to inputs, subscriber ranks, port masks | The assembler at start, then never |
| Block, one per graph instance | Every value: outputs, state, stamps, collection slots, child slabs | Each node, its own part only |
| Sched, one per run | Due bits of every instance, timer queue, watches, instance records, retire list, values in a feedback, the store | Anyone, through `&mut Cx` |

```rust
pub type Time = i64;                                     // microseconds; 0 is core's `never`
#[repr(C)] pub struct Slot<T> { stamp: Time, value: T }  // >0 valid, published then; <0 lost its value then
pub struct Off<T> { o: u32, _p: PhantomData<fn() -> T> } // made only by Layout::place::<T>()
pub struct Block { words: Box<[MaybeUninit<u64>]> }      // never moves, never grows
pub struct Lower<'a>(&'a [MaybeUninit<u64>]);  pub struct Upper<'a>(&'a mut [MaybeUninit<u64>], u32);  // shared; exclusive
pub struct Entry { eval: fn(&mut Block, &Entry, &mut Cx) -> Flow, off: u32, level_start: u32, links: u32, subs: (u32, u32) }
pub struct Cx<'r> { now: Time, due: &'r mut DueSet, sched: &'r mut Sched, plan: &'r Plan, outer: &'r Outer<'r> }
pub struct NodeRef { inst: u32, gen: u32, rank: u32 }    // the only name of a node from outside its instance
#[repr(C)] struct Scale { out: Slot<f64>, k: f64 }  struct ScaleLinks { a: Off<Slot<f64>> }   // generated, safe
fn scale(own: &mut Scale, l: &ScaleLinks, lo: Lower, cx: &mut Cx) -> Flow {
    let a = lo.at(l.a);                                  // one load, one add, one compare
    if a.stamp != cx.now { return Flow::Idle }           // prologue: was I really woken?
    own.out = Slot { stamp: cx.now, value: a.value * own.k };
    Flow::Ticked                                         // the engine then marks plan.subs[e.subs], once
}
```

## 1. Storage
One block per graph instance (root, each child of `map`, `switch`, `reduce`), in rank order; a node's part is one struct.

| Shape | Value | Validity and times | Delta |
| --- | --- | --- | --- |
| Scalar, nullable, atomic | `Slot.value` at the producer, read by reference | One word: `stamp > 0` valid and last published then, `< 0` lost its value then, `0` never; `modified` is `stamp == now` | The value |
| Struct, tuple, `list<V, N>` | Children in place, each its own slot or store | Each child's stamp; the parent keeps its last tick and a count of valid children | Computed on read: children with `stamp == now`; `removed` is those with `stamp == -now`. Nothing stored |
| `dict`, `set`, `list<V>` | Slot table: keys, per-slot value, hash index from key to slot. Slots never move | Per slot `born`, `died`, `mark` and `gen`; one stamp for the whole | `touched`: the slots changed in the cycle `touched_at`, each once (`mark == now`) |
| Window | Ring of `(time, V)` in the producer's struct | Arrival is the stamp; `left: Slot<V>` is the value that left | The newest entry; `removed_value` is `left` when `left.stamp == now` |
| `ref` result | A designation (section 3) | Stamp of its last change | None |

- **Net delta without a copy (END-5, TIME-7).** No pass clears a flag: a flag is a time compared with `now`, and `touched` is
  cleared by its owner at its first write of a later cycle. The state before the evaluation is not saved: the stamps give it.
  A member was held before iff `born < now`. Removing one born in this cycle frees it at once: nothing to report. Removing an
  older one sets `died = now` and leaves key and value in place. Setting it again in the same evaluation clears `died`: a set
  then reports nothing, a dictionary `updated` if the value's stamp is `now`. The delta view walks `touched` and tells added,
  updated and removed from the stamps. A count of net changes, read in the node's epilogue, decides whether the collection
  ticks: remove-and-restore ends at zero and wakes nobody. Only a collection written whole costs by its size. A scalar is
  moved in, never compared; a write then `invalidate` needs "was valid before" (END-4): one local, where `invalidate` occurs.
- **Late erase.** A removed slot is freed after the cycle from a retire list (cost by removals); its generation goes up then.
  `stop` hooks and delta readers still see the value in the cycle (MAP-7), and no cycle starts with a dead slot.
- **Reaching a value.** Inside a piece: a field of a generated struct. Between pieces: `lo.at(link)`, the link a `u32` in the
  plan. A split `map` input adds one index, the child's slot. No indirect call, hash or count.
- **Branch start (END-2, CTRL-2).** The instance header has `started_at`; for an input from outside the template `modified` is
  `stamp == now || (started_at == now && stamp > 0)`, and its delta view is then the whole value.

## 2. Waking and the cycle
- **Unique rank.** Level is one more than the highest level a node depends on (TIME-2). Rank is the position after sorting by
  (level, order of wiring): unique, and the same in every run.
- **A write marks nothing.** After the body the engine marks the node's subscribers once, if the output ticked or lost its
  value: `for r in plan.subs[range] { due.set(r) }`. The lists are fixed facts of the plan: ranks in the same instance, shared
  by all children of a template. No callback, no foreign code.
- **Activity is the reader's**: a bit in its own struct, which `passivate` clears. A woken node's generated prologue asks: did
  an active input tick or lose its value, is a wake of mine due, did my instance start now? If not, the body does not run. So
  marking may be coarse; a wasted wake costs about 6 ns (E2).
- **Due set.** A bitset by rank for each instance, in Sched: one word up to 64 nodes, two levels up to 4,096, three above. The
  walk takes the lowest bit, clears it, calls the node. A mark at or below the running rank is an engine fault, reported and
  never lost. hgraph visits every node every cycle and takes the least of three times for each, twice (`evaluate_nodes`,
  `next_node_wake`); E1 prices that loop.
- **Timers.** One queue for the run: a heap of `(time, NodeRef)` hints. The truth is the node's scheduler state: its pending
  `(time, tag)` list, or one time for an alarm. Before choosing the next cycle the engine drops hints whose node no longer
  holds that wake (replaced, cancelled, stopped), so a withdrawn wake makes no cycle (CAP-4, CRUN-4). A window of a duration
  has one hint, for its oldest value (inference: its exits are in arrival order); its generated `expire` runs before the walk.
- **One cycle.** Pick T; fire the hints at T; take arrivals from the adaptor queue into their source nodes (CSVC-1, CSVC-3);
  walk the root's due set, each host walking its due children inside its own rank; drain the retire list. A value fed back
  schedules T + 1us (CSVC-5).

| Fact | Its one place |
| --- | --- |
| Node r of instance i is due now | Bit r of i's due words |
| Some node of child c is due | Bit c of the host's child set: a summary level of the same bitset, kept by the one `mark` |
| A node wants a wake at t | The node's scheduler state; the heap holds hints only |
| The time, and the next cycle's | `cx.now`: a child has no clock. The first live hint or an arrival: no graph caches a "next time" |

hgraph holds a child's next time in four fields (`schedule.children`, `child_wakes`, the child's `next_scheduled_time`,
`parent_wake`). Here `mark(NodeRef)` from outside an instance sets the node's bit, the child's bit in its host and the host's
bit in its parent, and stops at a bit already set.

## 3. Dynamic parts
- **Template.** The pieces of `f` are assembled once per call site into a child plan: ranks, links, port masks, an image of
  initial state. Every child shares it. A child is one block of the plan's size with a header `{started_at, slot, gen}`, taken
  from the host's slab: chunks of equal blocks that never move.
- **One key table per `map`.** Key set, children and result entries are parallel arrays over one slot number (MAP-10). With
  one split dictionary and no `keys` the source's slot numbers are reused; otherwise a `u32` array maps source slot to host
  slot.
- **One key's tick.** The host subscribes to the dictionary. It walks the source's `touched`; for each slot it ORs the port's
  mask (a constant of the template) into the child's due word and walks it. The child's last node writes its result entry in
  the host's dictionary in place. The host's epilogue marks the result's readers once.
- **Start**: take a slot, copy the image, run `start` hooks in rank order, set `started_at`, mark the ports. **Stop**: run
  `stop` hooks in reverse rank, drop what needs dropping, put the slot on the retire list; its hints and watches die with its
  generation. Neither allocates while the slab has room (E3: 31-55 ns each for a small child).
- **State that survives.** An update never touches the child. Remove-and-restore in one evaluation is no change of the key
  set, so the child keeps its state (MAP-7). A key that returns in a later cycle gets a fresh block.
- **`switch`, temporal `if`**: one block kept per branch template; a flip is a stop and a start. **`reduce`, tree form**: a
  binary tree of `f` instances over slot numbers, grown by adding a root. A node with one valid side holds the index of the
  subtree it passes on and the time that index changed (inference from RED-2). Nothing is re-pointed.
- **References** (`ref` results, a selection `d[k]`, a branch that returns an outer endpoint):
  - A designation is a value, `{root, path, slot, gen}`, stored once at its producer, and its reader is a fixed subscriber of
    that producer. When the designation changes, the reader itself, at its own rank, notes `rebound_at = now` and reads
    through the designation from then on: one more load and a compare of `gen`. `rebound_at` gives the tick with the held
    value and the window samples of TIME-10, as `started_at` does.
  - To hear the target's later ticks: where the candidates are fixed endpoints the reader subscribes to all of them and its
    prologue filters. Where the target is a collection's entry the reader has a *watch* in Sched under (container, slot),
    looked up by the container's epilogue per touched slot.
  - **A stale reference cannot reach a new occupant.** Every read through a designation or a `NodeRef` compares `gen`. A freed
    slot has a higher one, so the old designation fails: the reader is invalid, is woken once without a tick (END-10) and
    drops its watch. A slot whose `gen` reaches `u32::MAX` is not used again.

## 4. Safe Rust
- **The fight.** A node holds `&mut` to its output and state while it reads other nodes' outputs in the same allocation.
- **The shape.** Everything a node reads was written at a lower level: the graph has no cycle, a value fed back waits in Sched
  for a node of its own to publish it next cycle, and a designation names only what reached its producer (inference). So the
  block is split at the node's level with std's `split_at_mut` into `Lower` (shared) and `Upper` (exclusive), and the node's
  struct is taken from `Upper`: the borrow checker proves the aliasing. Scheduling state is another object.
- **Children.** The host's struct owns slab and result: a child's block and its result entry are disjoint fields of the host's
  `&mut`, and child nodes read the parent's `Lower` through `cx.outer`. In the `reduce` tree a parent's index is below its
  children's: the same split.
- **Generated code has no `unsafe`**, and wiring is typed Rust (`n.a = px.out()`): rustc checks every link's type.
- **The unsafe core**, about 150 lines in one module: `Lower::at::<T>` and `Upper::own::<T>` (a word range seen as a `T`),
  `init::<T>` and teardown, and the same over slab chunks. Its invariants:
  1. An `Off<T>` comes only from `Layout::place::<T>()`: aligned, sized, overlapping nothing. An entry's function and offset
     are made together by `Assembler::add::<N>()`.
  2. Every placed value is initialised before its first view, dropped once, never moved.
  3. An offset is used only with blocks of its own layout: links live in that plan; an id is compared in debug.
  4. `at` checks that its range ends inside `Lower`, `own` that it lies inside `Upper`: shared and exclusive views cannot
     overlap whatever the generator emits. The check costs nothing measurable (E2).
  5. Stored types are `'static` and `Send`; they hold offsets and handles, never a reference, `Rc` or `Cell`.

## 5. Generated code and engine library
| Engine, its own crate, compiled once | Generated for a program |
| --- | --- |
| Loop, due set, timers, Sched, assembler, block, slab, slot table, window ring, designations and watches, hosts of `map`, `switch`, `reduce`, capture, the shared crate of value rules, walkers for trace and checkpoint | For each node kind: struct, links, `eval` with prologue and epilogue, `start`, `stop`. For each graph function: `build(&mut Assembler, consts)`. Value functions, struct and delta types, a static `NodeDesc` (name, file and line, field table) |

- **Nothing in the engine is generic over a node or a template.** A host takes `&'static Template` (functions and sizes): one
  indirect call per child cycle, and the host's code exists once. The HGL compiler instantiates generics itself and emits each
  distinct node kind once.
- **Containers** are a `SlotTable` that is not generic (stamps, index, free list, `touched`), kept out of line, under a thin
  typed shell. Measured, 1,000 value types through a dictionary, release: 17.7 s and 1.77 MB against 36.9 s and 2.81 MB when
  generic; but only with the core `#[inline(never)]` or in another crate (inlined, the split was slower: 76.6 s to 53.6 s).
- **One Rust crate per HGL module.** Measured, 2,000 node kinds (40,000 lines), 12 jobs: one crate 7.9 s dev, 17.9 s release,
  4.4 s after a one-line edit; ten crates 1.6 s, 2.1-3.6 s, 0.8 s. Dev builds: generated crates at `opt-level` 0, the engine
  at 3. No derive, proc macro or `format!` in generated code: codecs, trace and checkpoint read the static field tables.
- **Dispatch.** One function pointer per node evaluation. Merging the nodes of a graph function whose wiring no launch `const`
  decides into one piece (direct calls, local due bits) is the merging already agreed as an optimisation: 4-5 times per node
  (E2).

## 6. Failure, `capture`, stop order, checkpoint
- An HGL failure is a value: `eval` returns `Flow::Fail`, never a panic. The walk stops at once: no higher rank, no later
  cycle (ERR-5). Node, file and line come from `NodeDesc`; with unique ranks "the first failure in evaluation order" (agreed
  today, hgl_spec#636) is one node. A Rust panic is an engine fault, caught where the run was called: the run fails, no `stop`
  hook runs.
- **`capture`** is a host with one child. When the child's walk fails the host clears the child's remaining due bits
  (inference: "ends the failed pass"), keeps the child and its writes (ERR-8) and publishes `.error`.
- **Stop order (CRUN-6).** An instance starts its nodes in rank order in one go, and children are made during evaluation,
  never inside a `start` (inference: the order of starts has no rule). Sched keeps the live instances in start order; the end
  walks that list backwards, each instance in reverse rank up to the number that started.
- **Checkpoint** (TIME-6: a facility, not a promise). Taken between cycles only: due sets empty, retire list drained. It needs
  node `state`, outputs with stamps, pending wakes (the heap is rebuilt), values in a feedback, each host's keys in slot
  order, the store, and adaptor and channel state (no rule yet). Designations and watches are written by path and key, not
  slot and `gen`; a node is known by path and kind, not offset. To keep it possible now: every state and output type has a
  field table, and `init` is apart from `restore`.

## 7. Several threads later
A node touches its own struct (`&mut`), lower levels (`&`) and `Cx`. Parallel evaluation needs no more:
- **Children of a host**: disjoint blocks and entries, the parent's `Lower` frozen while the host runs. Each child gets a `Cx`
  that buffers timers, watches, marks and log lines; the host merges them in slot order.
- **Nodes of one level**: `Upper` split into the nodes' structs; `Lower` ends at the level's start, which is why the split is
  by level and not by node. Marks go to per-thread buffers or an atomic OR.
- Kept from day one: no global or thread-local state, `Send` values, every effect outside the own struct through `Cx`, and the
  failure reported is the lowest rank's.

## 8. Cost and experiments
Build host under a load average of 150-260 on 128 cores, release builds, minima of 5-7 runs: read every figure as ±20%. The
code is hand-written in the shape the generator would emit (`design/bench/rt`; builds in `ct`, `ws`).

**E1. Four nodes due of N, per cycle.** "Scan" copies the shape of hgraph's loop, not hgraph.

| N | Scan | Bitset | Binary heap with a flag per node |
| --- | --- | --- | --- |
| 10 | 41-48 ns | 15 ns (two levels), 25 ns (three) | 9-12 ns |
| 1,000 | 2.6-2.7 us | 15 ns, 25 ns | 8-9 ns |
| 100,000 | 254-264 us | 22-25 ns (three levels) | 9-12 ns |

The scan costs 2.6 ns for each node that exists. The heap wins on one chain and loses 3-5 times when many are marked at once
(16 to 4,096 of 100,000: bitset 6.6-7.8 ns a node, heap 20-36 ns). Choice: bitset.

**E2. A scalar tick through a node**, chains of 1,000 and 100,000, per node evaluation, mark, walk and call included: block
with split borrow and function pointer 5.9-7.3 ns (6.1 with the bounds check, 6.2 without); typed arenas of `Cell` 4.7-6.7 ns;
eight nodes merged into one piece 1.1-1.3 ns. Expected for a real node: 6-8 ns and its body; the cost is the trip through the
due set and the call, not the access to values. hgraph's recorded 36-52 ns a node was Python-driven: an order of size only.

**E3. One key through a `map`**: dictionary, host, child of two nodes (one with state), result dictionary, one reader.

| Keys | Whole cycle | Of that, the source's dictionary write | Stop or start of a child, mean |
| --- | --- | --- | --- |
| 100 | 46 ns | 15 ns | 31 ns |
| 10,000 | 81 ns | 25 ns | 55 ns |
| 1,000,000 | 824 ns | 302 ns | 253 ns |

Expected: 30-60 ns a key while the map fits the cache. At a million keys each array is a cache miss, so a slot's data must sit
together and beside its child. hgraph's recorded 210-263 ns a key and 5.7-7.7 us a `switch` flip are other workloads.

## 9. Rejected, and risks
Also rejected: the whole program as one generated struct and function (wiring depends on launch `const`s; kept as merging).
1. **Typed arenas of cells** (`Vec<Cell<T>>` per type, indices: the only design with no `unsafe`). Equal speed for scalars
   (E2). Rejected: a struct's fields and a node's state scatter over arenas; values that are not `Copy` need `RefCell` (a
   flag, a check and a panic path per read) or clones; a child is no longer one block, so start, stop and checkpoint work type
   by type; `Cell` is not `Sync`, so threads later would be a redesign.
2. **hgraph's shape in Rust**: a heap object per endpoint, type-erased operation tables, subscriber callbacks run inside a
   write, references as links re-pointed on change. In Rust that is `Rc<RefCell<..>>` with borrow panics at run time, and it
   keeps what the collected facts of 25 Dec say to avoid: 8-10 indirect calls a tick and the moving links behind about half of
   December's runtime fixes (their figures, not re-measured).

Risks: rules this had to assume (order of starts, rank between a `map`'s children, what a capture leaves due, a checkpoint's
contents, a stop asked by a node); the same first failure on both targets needs hgraph's order within a level; a reader of
many candidate targets is woken by each; invariant 3 is checked in debug builds only; large maps are bound by cache misses;
hooks, watches, windows, feedback and services are not prototyped; figures are from a loaded host and hand-written code.

## Decisions for the owner
| # | Question | Options | Recommended |
| --- | --- | --- | --- |
| 1 | Storage | a) one block per instance, split borrows by level, about 150 lines of `unsafe`; b) typed cell arenas, none | a |
| 2 | Finding the nodes due | a) bitset by unique rank; b) heap; c) scan as hgraph | a |
| 3 | Who filters a wake | a) producer marks fixed lists, the reader's prologue decides, activity in the reader; b) lists changed on `passivate` | a |
| 4 | References | a) designation as a value, read through with a generation, watches by slot; b) links re-pointed | a |
| 5 | Merging nodes into pieces | a) function pointer per node first, merging as the first optimisation; b) merging from the start | a |
| 6 | Rust crates | a) one per HGL module; b) one per program | a |
| 7 | Order inside a level | a) order of wiring, the same on hgraph (with hgl_spec#636); b) undefined | a |
| 8 | A Rust panic | a) the run fails as an engine fault, no `stop` hooks; b) the process aborts | a |
