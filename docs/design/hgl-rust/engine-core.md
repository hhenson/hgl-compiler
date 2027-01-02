# Engine core of the `hgl-rust` runtime, version 2

**Proposed, 25 Dec 2026; agreed in part.** Agreed by the architect (comment 170278 on hgl-compiler#2929): sections 1 to 4 as the shape of
R1, and decisions 1a, 2a, 3a, 4a, 6a. Decided by the owner [D]: a nested graph runs inside its host node at that node's rank, and the order
between a `map`'s members is the implementation's. Not agreed: merging nodes of one graph into one piece (section 2). Not ruled: decisions 5
and 8. The rest is proposed. Version 1 is `engine-core-v1.md`. This version mends the structures after the reviews in `reviews/`
(`engine-rules.md` F, `soundness.md` S, `lifecycle.md` L, `performance.md` P, `plan.md`, `carbon.md` C), the studies beside it (`scale.md`,
`references.md`, `dynamic-children.md`), the architect's seven points (comment 168938 on hgl-compiler#2929, A1 to A7) and the gaps G1 to G13
of `hgraph-patterns.md`. Read against core `5c2b628`, spec `1d946aa`, hgraph `2fbf6ec83`. The behaviour of the graph is fixed by the rules;
the mechanism is free. "(inference)" marks what no rule states. Section 9 names the program a test must run for each mend; none has run.
`design/engine-bench` runs the loop of sections 2 to 5 on synthetic nodes; section 8 says what is measured.

## 0. From hgraph: kept, and changed with a reason (numbers: the patterns of `hgraph-patterns.md`, hgraph at 2fbf6ec83)

| hgraph pattern | Here | Reason for a change |
| --- | --- | --- |
| Plan apart from instance; one planned block per graph (5, 24) | Kept | v1's "a heap object per endpoint" was wrong (P3-10) |
| Valid and modified are times; no clean-up pass (16, 18) | Kept; one word, negative for a loss | Memory: one word a value |
| Slots never move, erased late (37) | Kept | |
| Rank order, one pass (6) | Kept; the assembler gives `seq` at start: rank first, then the order of wiring | The engine has no order of its own (G2) |
| Every node visited each cycle (6) | A bitset by `seq`: only due pieces | 2.7 ns for each node present (E1): cost 4 |
| A write calls its subscribers | Subscriber lists in the plan, marked after the body | The marks see the net change; one list serves every child |
| Activity on the reader (15) | Kept; an input passive by declaration and never switched is not subscribed. One that is switched is, and the reader filters | A wasted visit costs a node visit (P2-5) |
| Three times a node; a child's next time in four places (6, 25) | No child clock: one bit a level, one hint a node | Cost 4 |
| A child made by builders, its inputs bound one by one (24, 26) | An image and constants of the template; nothing is bound | Costs 1 and 2 |
| A fixed child starts inside its host's start (10) | Kept (G3, A2); of a `capture` only the first part | A failure ends the part, and a later one starts in the host's turn |
| Equal calls are one node (2) | Kept: by the compiler, and by the assembler for launch `const`s, once a template, comparing as HGL does (G1) | |
| A reader is re-bound when a reference changes (21, 22) | A designation is a value, read through with a generation | No link to re-point; about half of December's runtime fixes were there |
| Type-erased operations for every value (36) | Typed generated code; an operations record only for keys, store, trace, checkpoint (G12) | Indirect calls a tick |
| Nodes stored in builder order | Storage along the path of an event, apart from `seq` | 2 to 4 times a node when cold (P2-2) |
| One node, one call | Pieces | 15 to 30 times warm (P2-3) |
| Observers before and after each node (7) | A second walk chosen once a run (G9); core has no rules for observers yet | No test per node in the plain walk |
| Three ways to drive the clock (8); push sources first (9) | Kept (G10, G13); only sources that hold something are due | |

## 1. Structures
```rust
pub type Time = i64;                                     // microseconds; 0 is core's `never`
pub unsafe trait Stored: 'static + Send + Sync {}        // no inline cell; by the generator, the engine, or a native type's author
// Ruled (170601): under forbid(unsafe_code) generated code cannot write this impl; a macro_rules! of the engine checks each field and writes it.
pub struct Off<T: Stored>(u32, PhantomData<fn() -> T>);  // private; made only by Layout::place::<T>() (aligned, checked)
pub struct OuterOff<T: Stored>(u8, u32, PhantomData<fn() -> T>);   // a link n hosts up; taken only by cx.outer
#[repr(C)] pub struct Slot<T> { stamp: Time, value: T }  // >0 valid, published then; <0 lost its value then; 0 never
pub struct Table {                                       // not generic: dict, set, key set of a host
    keys_at: Time, entries_at: Time, net_keys: i32, net_entries: i32, valid_entries: u32, published_empty: bool,
    touched_at: Time, touched: Chunks<u32>, index: StepIndex, free: Chunks<u32>, ops: &'static KeyOps,
    key_at: Chunks<i64>,                                 // per slot: time of the key's last change << 2 | held | held_before
    gen: Chunks<u32> }                                   // per slot: raised when the key leaves
pub struct KeyOps { size: u32, align: u32, hash: fn(*const u8) -> u64, eq: fn(*const u8, *const u8) -> bool, drop: fn(*mut u8) }
pub struct RefSlot { changed_at: Time, to: Designation }                     // Designation: steps from a root (section 5)
pub struct Record { run: fn(Lower, Upper, &Record, &mut Cx) -> Flow, off: u32, links: u16, subs: u16 }  // links and lists follow inline
pub struct NodeRef { path: Path, piece: u32 }            // Path: (slot, gen) per host from the root; nothing is registered
pub struct Header { start_no: u64, due: u64 }            // head of every block; a larger due set follows it
pub struct Cx<'r> { now: Time, first_start: u64, sched: &'r mut Sched, outer: Outer<'r> }
pub enum Flow { Idle, Ran(u64 /* exported outputs that ticked */), Fail(Failure) }
// Ruled (170601): Ran also carries outputs that lost their value; an active input that loses its value wakes its reader (TIME-3, END-4).
```
Three memories. **Plan**, per template: one `Record` per piece in storage order, and the lists of hooks, drops and fields that `init` must
make. **Block**, per instance: a header, then values. **Sched**, per run: hints, watches, wanted keys, feedback deltas, the cycle's
re-pointed designations, marks waiting for their level, the retire list. The due word is in the header and a host holds a bit a child
(`scale.md` 6.2); the engine writes them between bodies, when no view is out, so `Cx` carries no due set (S9). A child is named by its path;
its `gen` and slot are the host's arrays (`scale.md` 6.4).
**As built**, `Sched` has less: no watches, wanted keys, waiting marks or retire list. `DESIGN.md` section 5 says where each lies.

## 2. Pieces, order, and why the borrows hold
- **A piece** is the unit of the plan and the contract: one node now, more than one only once merging is agreed (below); written here for
  one or more nodes of one graph function in one Rust function, called directly in `seq` order. An interior node runs when an active input
  is modified or its scheduler delivered now. In the cycle its instance started, a valid input counts as modified (CTRL-2, END-2); a node
  with no valid input, no constant to publish and no wake does not run then (C8). An interior output keeps its stamp unless the compiler
  shows that no reader outside the piece, no `last_modified` and no delta asks. A piece is convex and its nodes are one run of `seq`; each
  node keeps its descriptor, hooks, drops and scheduler state in the plan (C10).
- **Slices (agreed, 170278).** R1a: the engine for scalars, one node a piece through the function pointer. R1b: one `map` child and one
  reference written by hand, as tests. The node IR holds what is known for each step of the wiring: per output exported or interior, and its
  readers per field; per input passive by declaration or switched; the facts on writes; per template whether the result is made or returned,
  and the lists of hooks and drops. K1 is out.
- **`seq`** is the order of evaluation, of the due set and of failures inside one graph: rank first (TIME-2), then the order of wiring; no
  program may rely on the order inside a rank. The assembler gives it at start, with each node's place: the generated wiring runs once, and
  a graph's nodes can depend on a launch constant (`if n > 2 { piece(piece(x)) } else { piece(x) }`), so the compiler stores no `seq` and no
  piece (agreed, 170278; "the engine reads it from the IR" is withdrawn). Push sources hold the lowest `seq` (G13).
- **An unused node is wired out** (the owner; FN-3 as hgl_spec#643 changes it). Before it gives `seq`, the assembler walks back from the
  sinks, the results and the sends over every link and leaves out what it does not reach: no record, no place, no hook. In a child graph
  the child's result is a root of that walk, and a host that holds a sink is kept with it.
- **A nested graph runs inside its host node, at that node's rank [D].** A branch, a `map` member and any other child is its own graph:
  evaluating the host runs it, and its ranks are not seen outside. The order between a `map`'s members is the implementation's [D]: slot
  order here, and a runner may take them in parallel.
- **Merging nodes of one graph into one piece is open (not agreed, 170278).** Rank orders the nodes of one graph, and a failure or a logged
  line shows it. A run of consecutive `seq` in one function reorders nothing, but with rank first such a run seldom holds a chain; the gain
  measured in section 8 is for merging along a path, which moves a node before nodes of lower rank that it does not depend on. Those
  figures, and `seq` along the path, are no target. A note on it would have to show: (1) which nodes may be merged unseen: a rule the
  compiler checks, under which no program can tell the order apart: no failure that could be the first (ERR-17.1), no logged line, no native
  call, no observer between them; (2) what a failure inside a merged piece reports, and what has and has not run when it cuts the walk
  short, equal to the unmerged run; (3) a differential test: every program merged and unmerged gives the same values, deltas, failures and
  logged lines, on both targets; (4) the share of nodes of real programs the rule lets merge, and the gain measured under that rule on a
  quiet host; (5) that each node keeps its identity for hooks, drops, scheduler state and reports.
- **Storage order** is another topological order: a piece is placed after its last input, depth first, so the pieces of one event are
  neighbours; its `Record` lies in the same order with links and subscriber lists inline (P2-2, P2-4).
- **Links.** `Off<T>` where the connection has the input's type. Where HGL widens (TYPE-3, TYPE-10: `list<f64, 2>` given to `list<f64>`,
  `Trade` to an abstract `Priced`) and for a structural composite, the assembler writes a widening: a list of parts, a fixed list seen as a
  list, a table of field offsets. `In<T>` hides it; the check is the assembler's, by layout id, not rustc's (C10).
- **The borrow argument.** (1) Storage order is topological: every input of piece p inside its template lies below p's offset. (2) The
  engine calls p with `split_at_mut(off_p)`: `Lower` is the block below, shared; `Upper` is the rest, exclusive, and gives out p's own
  struct only. (3) So what p reads and what p writes cannot overlap, whatever `seq` is; `seq` has only to be topological too, so that the
  inputs have run. (4) A link upward is read through `cx.outer`, the host's `Lower`: the host lies above its own inputs. (5) The target of a
  designation is an input of the node that made it, or that node's output, so it lies below every reader (inference from END-10); a `ref`
  through a feedback is the exception and is open (S11). Given up: v1's split at a level for threads inside a graph; that will need pieces
  grouped into ranges.
- **Ruled (170601).** A `ref` through a feedback carries the value, not the designation (CSVC-5); S11 is closed.

## 3. Values and deltas
- **Scalar**: `stamp`. Generated code reaches a value and its stamp only through the views `In<T>` and `Out<T>`, so a stamp's width and
  place are the emitter's and the engine's (section 10). `Out<T>` holds the stamp saved at entry, for `last_modified(out)` and "valid
  before" (END-6), and whether the place was invalidated in this evaluation (END-4); a helper with `var endpoint<T>` is given it (C5,
  FN-15).
- **The state before the evaluation** (F2, A4; #2929, comments 170988 and 171039). Needed where the node IR's facts on writes show a
  place written twice, an `invalidate`, a removal, or `last_modified(out)` after a write. One form for each output, chosen when the
  program is compiled: an output that mixed both would read `now` as an old stamp.
  1. **Local.** Scalars, and parts reached by fixed steps (fields, tuple positions, entries of a `list<V, N>`) with each value around
     them, while at most 8 stamps are needed: read into locals at the start of the evaluation. A small fixed list copies all its stamps,
     so any index works, in a loop too. A write stamps at once; the epilogue puts back the stamp of a place that was invalid and ends
     invalid.
  2. **Stamp at the end.** Dictionaries, growing lists, and fixed parts with more than 8 stamps: a write changes the value and marks the
     entry touched. The stamps are set in one step at the end of this node's own evaluation, for each member and not once for the host,
     before any other code runs. Until then the stamp still is the old one.
     - Two marks an entry: "valid now" (a held key may have no value, MAP-10) and "invalidated in this evaluation" (a write after
       `invalidate` fails, one after a removal does not, END-4). A `Table` has them in its slot word, a list in the stamp's own word,
       fixed parts with fewer than 16 children as bits in `Out`.
     - Counts of valid children and "published empty" stay current at each write; `valid(out)` reads those, not the stamp.
     - Written at once: the empty stamp of a new slot, and the arrival times in a window, which are data.
     - A removal leaves the stamps inside the entry alone. Up to 16 members there is no touched list: the end looks at each slot.
  3. The epilogue runs on every way out: the end, `return`, a failure, a panic (`stop` may read `out`).
  A native function asks its `Out`: form 1 gives the stamp of the start of the evaluation, not of the call; form 2 reads it (FN-15).
- **Struct, tuple, `list<V, N>`** written by one node lie in place with a word of their own: a stamp (published at all: a `T?` holding
  `null`, a composite with no children) and the count of valid children (C5, TYPE-9, END-7). The delta is read from the child stamps; from
  16 children up from a `touched` list, with the stamps in their own array (P2-8). A structural composite (`Quote(bid: bid, ask: ask)` in a
  graph makes no node, TYPE-5) has no storage: tick, validity and delta are read from its parts.
- **A dictionary has two planes** (F4, G7, A3). Keys: `key_at` and two flags; with `key_at == now`, `held` alone is added, `held_before`
  alone removed, both removed and restored. Entries: each entry's own `stamp`. `keys(d)` ticks on `net_keys`; `d` ticks on `net_entries`, on
  a change of validity, or when a child was sampled or left (F5d, F9); `d` is valid with a valid entry or published empty. A slot enters
  `touched` once. Per slot 12 B beside key and entry; v1 had 32.
- **Ruled (170601).** The slot is one word (marks, generation, hash) as in `memory-types.md`: 8 B, no time a key. Stores up to 64 slots may move; only a `Table`'s blocks move, a member's block never.
- **Removal walks the value** (F1): each valid child gets `-now`. A restore in the same evaluation starts from an invalid V. For a slot that
  ends removed the writer's epilogue raises `gen` (S6); the key and the bytes stay for the delta's `removed` until the drain. A read through
  a designation, and the split input of the leaving child in its `stop`, say invalid (F3, A1, MAP-7).
- **Ruled (170601).** In `stop` the split input is invalid only where that argument lost the key; if `keys` dropped it, the input can still be read (MAP-7).
- **`list<V>`**: entries by position in `Chunks`, and `size` with its own stamp. Clearing a position in bounds is the entry's `-now`: no
  change of size, no generation (C6, END-10).
- **Window**: ring, arrival stamp, `left: Slot<V>`. `modified` and `last_modified` are the later of arrival, exit and sample; emptied by
  exits it stays valid; in a parent's delta an exit alone gives `null` (C5, END-9, TYPE-16c). A sample (branch start, new designation) is
  modified with no delta; a `signal` is modified and no more (F5a).
- **Off the event** (P2-6): `Chunks` never move; the index grows in steps (two tables, a bounded number of moves per insert). No
  size of a collection is given at launch (the owner: a program has too many to name one). Chunks are touched ahead; the retire list is drained in slices when nothing waits. An insert that finds its key still
  awaiting the drain takes the slot back.
- **Key operations** (G12): size, alignment, hash, equality, drop; a move is a copy of bytes. The table calls them only where its own state
  is whole (S7). A block is allocated at 16 bytes; `place` refuses a type that needs more (A7).

## 4. Waking and the cycle
- **Marks.** After the body the engine marks the lists of the exported outputs in `Flow::Ran`. An input passive by declaration that the
  reader never switches is not listed and costs nothing a tick (measured, section 8). One that the reader can `activate` or `passivate`
  is listed from the start, whatever it is by declaration, and the reader's record filters (agreed, 4a; built in 2d, #3169). In its place
  for such inputs, in a slice of its own, at the latest with 4d: the writer's entry names a list that the reader leaves and joins (section
  8). Lists are per field where the compiler sees readers of single fields.
- **Due set.** The header's word, with more words behind it where a template has over 64 pieces; a host holds one bit a child. A mark from
  outside walks the path down from the root, sets a bit a level and stops at a set bit. A mark for a reader in another instance (a watch)
  waits in Sched until the walk is back at the level that owns it; that reader is later in `seq`.
- **Timers** (L6, P2-7). Scheduler state: the pending wakes, `delivered` (CAP-4: `is_scheduled_now`) and `hinted`. At most one hint a node:
  pushed when its earliest wake moves before `hinted`; a hint that fires early pushes the true next time. Hints are grouped by time, one
  queue for the run: firing a group sets bits that the walk takes in order, so a burst is linear. Measured: all due at one time 4 ns a hint
  against 68 to 107 for a heap of single hints; each at its own time, ten a cycle: 228 to 302 against 139 at 100,000 hints and 932 at
  1,000,000. A withdrawn wake makes no cycle (CRUN-4). For an `alarm`, `scheduled()` is false in a cycle where an active input ticked or was
  invalidated (C8, TIME-11).
- **A wake at `now` asked in `start`** sets the piece's due bit and makes no hint (F6).
- **T** (L5, G8, G10). One queue of hints, in evaluation time, and one `next()`; three drivers. Simulation: the first live hint. Real time:
  hint h if h <= max(clock, last + 1us), else that maximum when an arrival waits; the I/O loop's one wait takes h as its deadline; a
  wall-clock wake is a second kind of hint, and one already due makes the next cycle. Stepped from outside: `step(to)` refuses to pass a
  hint. A value fed back makes no cycle at or after `end` (CSVC-5).
- **A window's exit** makes a cycle only where the plan has a reader of it. L11 finds no rule for that cycle: END-9 is it.
- **A walk cut short** (L2, A-small, C9). One routine: clear the due words of the failed instance and all below it; run the failed piece's
  epilogue without marks; drain that sub-tree's retire entries. Nothing is kept for one step later: a failure ends the captured part or
  ends the run, so no instance goes on after one (hgl_spec#645). What the host of a `capture` then does is DESIGN.md 13.

## 5. Children
- **Fixed children** (A2, G3): a `map` over `list<V, N>` and the graph of a `capture` are part of the host's template: their blocks lie in
  the host's struct, they start inside the host's `start` in `seq` order (RUN-4) and stop with it; no slab, no key table. For a `capture`
  this holds for the first part only: a failure stops the part, and a later one starts in the host's turn, as a branch does. A `switch` or `if`
  holds its branches' blocks the same way; a branch starts when it is selected, fresh, with a new `gen` (CTRL-2). v1's "never inside a
  `start`" is withdrawn.
- **Ruled (170601).** A `map` over `list<V, N>` has no child graph: its calls are nodes of the graph around it, with that graph's ranks (MAP-7, hgl_core#838).
- **Dynamic children.** Start: slot, copy of the image, which holds no value that owns memory; the listed `init`s make those (C1, S8); the
  listed `start` hooks, `start_no`, due bits. Nothing is bound, nothing is registered. Stop: the listed hooks in reverse, `gen` raised, due
  bits cleared; drops and frees of nested hosts wait for the drain (`scale.md` 3.4). The slot goes on the free list and is taken again by
  its number, as in hgraph. Chunks are not given back in version 1 (the owner, OPEN.md C3).
- **Three passes of a host** (F7, F8). 1: over the sources' `touched`, update `held`, the count of sources holding each key. 2: stop the
  leaving, which do not run again, then start the entering (this engine's order; no rule may demand it, OPEN.md C5). 3: walk the due
  children in slot order. A key that moves between the sources of
  an `.outer` join never leaves.
- **The result** (F13, A5). The value column of the result is the slab: the entry of key k is the result field of block k
  (`dynamic-children.md`); the keys are the host's table; no entry is made at start. So a result made by the child's last piece and one that
  other pieces of the child read too are one case: a piece writes its own struct, the others read it below them. For a child that returns an
  outer endpoint or a `ref` the host is the resolver: a value of 16 B or less is copied into that field when the target ticks (a watch, the
  host's inbox), a larger one is a `RefSlot` read through. Measured in `references.md`: 10 to 12 ns a child a tick, 22 to 26 at 1,000,000
  children; the rules are silent on such a child (its decision 1).
- **`reduce`.** Tree: level arrays of pair results over slot numbers; growth adds a level on top and nothing moves (16 B a key in
  `scale.md`'s prototype). One valid side passes through. Two valid sides call `f` directly where it is a value function; where `f` has
  state the pair owns an instance in a slab by pair index, stopped when a side leaves and fresh when it returns (RED-2). A level is written
  while the levels below are read: the same split, over arrays (S10). Ordered form: a chain over positions, each step reading the last valid
  step below (F10, RED-5). Each pair holds a bit: a valid member lies below it. Pass-through and `zero` go by that bit, never by what `f`
  gave (C7, RED-2).
- **Ruled (170601).** A pair holds two bits: "waits" and "ran and gave none" differ (RED-2; `dynamic-children.md` section 4).
- **A designation** is a list of steps from a root: a field; a table entry `(slot, gen)`, which is weak: once the entry goes away it designates nothing, and a returning key is a new entry (END-10); a list position,
  also counted from the end, which is logical: empty while the list does not reach it, and following the list as it grows (C4, FN-16,
  IDX-6). `books[v][s]` is two entry steps.
- **One resolver a reference** (`references.md`, its form S; C3, C4, C11). The plan builder puts a resolver piece after the source of a
  `ref` and its candidates, below every reader. It holds what the reference named and showed, the watch on the target and the wanted key,
  and copies a value of 16 B or less into an ordinary slot: readers are plain, in any instance, and none registers. Measured there (load 226
  to 246): with 1,000 readers 6.4 to 6.6 ns a reader against 6.3 to 6.5 direct and 10.5 to 13.8 where each reader resolves; flat with chain
  depth (6.8 at depth 4 against 20 to 25); a candidate that is not designated, ticking under 1,000 readers: 29 ns a cycle against 9.7 to 12
  us. It loses with one reader (38.8 against 25.9 ns a cycle). The state is needed by rule: END-4 in the cycle of a move, a removal by what
  the reader held, and one endpoint reached through two references (FN-16: no tick) cannot be told from stamps on the writer. "Each reader
  registers" and `sampled_at` are withdrawn.
- **Collections and windows** are not copied: their readers resolve inline. The delta of a re-pointed reader is what it holds now against
  what it held before the cycle, by key and at every depth (G5; how, `references.md` 4.1: the prototype's bits a key do not reach a nested
  child); by size, and only when the delta is read (5.8 to 23 ns an entry
  there).
- **Watches** belong to resolvers and hosts: a head a slot and wanted keys by key in Sched, fired from the owner's epilogue; an entry is
  `(path, argument)`, 24 B; a host has an inbox. A stale one is dropped when met, by its generation.
- **A selection is not a saved `ref`** (F11, G4). `d[k]` keeps its keys and its resolver resolves level by level: a level with an entry is
  watched, one without is in that table's wanted keys, looked at on insertion only; a growing list: a watch on its size.
- **A change of endpoint always gives the whole difference** (CTRL-13, hgl_spec#648): what the reader held before the cycle and the new
  target lacks is removed, at every depth, a child of a list, a tuple or a struct as a key of a `dict`. Every flip of `if` or `switch` ticks the resolver's slot, also when both
  branches are one connection (F5b, CTRL-13). A `ref` input, a follower, wakes on `changed_at`; after its target expired, a write of the empty designation wakes the
  follower once and no value reader (C4, TIME-10).
- **Away and back** in one evaluation nets to nothing (G6, TIME-7): the resolver runs after the writer and sees one designation.

## 6. The unsafe core: invariants as types
1. `place<T: Stored>`: `'static`, `Send`, `Sync`, no inline cell (S1, S6, S7). Private fields, no `forge`, checked sums (S4, S10).
2. A view is made only by `Instance::walk`, which holds a block with the records of its own template; nothing takes a block and a record
   apart. A child block taken from a slab is compared with its template's id in every build (A7, S3).
3. A link upward is `OuterOff<T>`, taken only by `cx.outer`; the assembler compares layout ids at start in every build.
4. A split is made from a `Record`: aligned (S5). `at` and `own` check bounds (free: 6.83 against 6.77 ns, P).
5. Values are made only by the start routine. A guard on its stack counts values made and nodes started; on a failure or an unwind it stops
   and drops exactly those at once, so a live instance is whole and stores no count (C12, S2, S9). A slot whose `gen` is at its last value
   is not used again.
6. Native code gets `&T` and `&mut T`, never an offset or a view (A7). `engine-bench/src/ucore.rs` builds these six: an offset carries its
   plan's id, compared at every read (8 B a link); links are typed and lie inline in the record; its 5 tests pass under Miri (nightly 1.103
   as found in `reviews/soundness-work`, strict provenance, stacked and tree borrows). 484 lines, about 50 of them with `unsafe`. Generated
   code is `#![forbid(unsafe_code)]` and has no `static`. Miri runs the module in CI; the review's ten programs are its first tests.

## 7. Failure, stop, order, checkpoint
- **A failure** carries the site of the operation that failed (file and line, also inside a `const fn`: the value function returns it), the
  node and the path of its instance; an `error` raised again keeps its first site (C9, ERR-4, hgl_spec#636).
- **A panic in node code** (A6, L1): caught once, round the walk; the cursor names the node. The run fails as an engine fault and no
  `capture` takes it; every node that started is stopped (CRUN-6), the node that panicked too: generated code is safe Rust, so its fields
  are whole values. A second panic in a `stop` is caught and stopping goes on. v1's "no `stop` hook runs" is withdrawn.
- **Stop order** (L4, RUN-4): starts follow `seq`; each instance start takes the next `start_no`, a branch started again a new one. The end
  of a run sorts the live instances by `start_no` and stops them in reverse, each in reverse piece order. A node whose `start` failed is not
  stopped; a failing `stop` does not end the stopping; the first failure in order is reported (hgraph today; L's questions O3, O4). A `stop`
  hook reads the last cycle's time (O8).
- **Ruled (170601).** Stop goes by structure: each graph stops its nodes in the reverse of their rank, a host its members at its place (`838.v4` on hgl_core#838); no sort by `start_no`.
- **Determinism** (L9, G11). The index is never iterated and its seed is a constant; a `for` follows slot order; the checkpoint holds slot
  numbers and the free list in order. No `mul_add`, no fast-math, one libm in the value crate.
- **Checkpoint** adds to v1's list (L10): `start_no` of every instance, the `reduce` levels, delivered and pending wakes, dropped-wake
  counts, activity, each resolver's state and designation, watches, wanted keys, pending arrivals.
- **Generic nodes** (A-small): an instance whose types come from another module is emitted in the crate of the module that asks for it; two
  askers hold two copies. Build time only (inference; for the study of builds).

## 8. The four costs: measured, counted, quoted
Measured = `design/engine-bench`, this document's loop (pieces, storage along the path, records inline, a bit a child in the host, two
planes, bounded drain) on synthetic `f64` nodes: one run each, release, the build host at load 135 to 150 on 128 cores, so +-30 %. Warm =
least of 5 means; cold = median after 64 MiB walked, an upper bound. Counted = from the structs. Quoted = `scale.md` (its own prototype) or
`performance.md`.

| Cost | hgraph (measured in `scale.md`) | Measured here | Counted or quoted |
| --- | --- | --- | --- |
| 1. Construction | 11 us and 2.3 to 2.6 KB a node | 91 to 98 ns a node to the first tick, at 1,000,000 and at 10,000,000 different nodes: assemble 53 to 57 (`place`, record, `const` by index), instantiate 9, first tick of all 24 to 35; 15 allocations; plan 36.7 B and block 24.9 B a node | The image is 24.9 B a node more unless the root's is released after start. `scale.md`'s 19 to 36 ns is a floor: no `place`, record or `const` read |
| 2. Start and stop of a member | 133 us and 19.8 KB a child of 10 | Member of 2 nodes, one a cycle, the whole cycle with its source dictionary and a reader: start 238 to 309 ns at 100,000 members, 385 to 493 at 1,000,000; stop 334 and 780. The source dictionary alone: 82 to 92 and 201 to 276; 191 and 683 (with the bench's pick of a random live key). The rest, by subtraction, is the member: start 150 to 220 ns, stop 100 to 145. A start into a slot freed long ago (309, 493) costs more than one into fresh memory in a row (238, 385): the slot is cold. Load of all in one cycle: 91 to 157 ns a key. Allocations in 1,000 stop, start and tick cycles: 0 | `scale.md`, 64-bit stamps, without a source: start 79 to 91 ns into a slot just freed, 176 to 214 into fresh memory, stop 62 to 74; a child of 10: 229 B (237 with `start_no`), 262 ns, 312 with the first evaluation; of 50: 869 B, 713 ns. v2's "170 to 216 ns and 189 B" was the 32-bit layout: withdrawn |
| 3. Memory | 9.1 KB a child of 3 | 95 B a key of the smallest `map` with its source dictionary, by a counting allocator less the 32 B of the load's own write lists: source table 32 to 35 (key 8, key time 8, generation 4, index 8 to 11, delta list 4), entry 16, member block 40, bits 0.3, result's delta list 4 | 44 B of it are stamps and generations (v1: 104 of 170 to 190). The bench made its index in full size at the start, which the engine does not; chunk slack is not in the figure |
| 4. Scheduling in a map | every node of a woken child is scanned | Quiet 6 to 7 ns a cycle. 10 random keys due: 175 ns a key at 100,000 members, 322 at 1,000,000, of which the source dictionary 42 and 207, so the map 115 to 135. 1 key: 535 and 617 (source 148 and 454). Cold 1.1 to 5.8 us a key. All due: 19.5 and 79 ns a key (source 7.8 and 68), so the map 11 to 12 ns a member of 2, linear. A random key is a miss in each of index, key planes, entry, block and bits (inference from the 1 against 10 figures) | `scale.md`, 10 random of 1,000,000: 218 to 263 ns a child of 2, 300 to 430 of 10, 910 to 945 of 50; all due 21 ns a child of 2. v1's "30 to 56 ns a key" held only inside the cache (10,000 keys): withdrawn |

**A node** (measured: an event is a source and 16 nodes of 16 kinds among 106,250; ns a node, warm and cold). v1's order, storage by rank:
73 and 654. The agreed shape, `seq` by rank and storage along the path: 36 and 484, so storage order halves a warm node. Open, no target
until merging is agreed: `seq` along the path too, 32 and 302; merged into two pieces of 8, 6.4 and 181 (among 10,000,000 nodes: 137 and 362
single, 55 and 228 merged). `performance.md`'s X1 had 82 to 153 and 600 for the first, 4.7 to 5.9 and 150 for the last. **A passive reader:
the owner's trade acceptor** (measured: one quote feed with one active reader and N acceptors that read the latest quote when they trade;
the whole graph in the cache; 9 alternating rounds in one process, least and median; load 100 to 130). *Passive by declaration* (`when
modified(trade)`): a quote costs 16.8 to 17.4 ns at N = 1, 10 and 100 against 17.0 with no acceptor; counted, the feed's list has no entry
for it and no piece runs: nothing. *Passivated at run time*, a quote while all are passive, for each reader: the reader filters +5.3 to +5.7
ns (median 6.5 to 7.2), 548 ns a quote at N = 100; an edge bit tested by the marker +0.4 to +1.1, 125 ns at N = 100; a list the reader
leaves and joins +0.0 to +0.6, 17.8 ns at N = 100. A trade and the next quote (activate, read, passivate), for each reader: filter +13 to
+18 ns, bit +15 to +20, list +16 to +28. So the list wins once a reader stays passive for more than about two ticks of its input, at any N,
and the bit is never better than the list from N = 10. At 60,000 quotes a trade the filter is 0.33 ms a reader a minute. Not measured: a
reader active most of the time (the list adds one indirection), a cold graph (the earlier run: a wasted visit far from its writer +80 to
+310 ns), readers inside a `map`'s children (there the host would hold the list for each port). 2d measured
those for the filter: 20 ns for each of 10,000 members (`DESIGN.md`, 8).

**Limits a slice must meet** (`scale.md` sections 2 and 6: tests that count and fail, in the engine's suite from slice 1). Allocations: a
tick, a quiet cycle, a start into a slab with room and a stop make none (here 0 in 1,000 cycles). Bytes: plan <= 64 a node where every node
differs (here 36.7), block <= 16 + 16 a scalar node, host <= 96 a child, a template's plan equal at 1 and at 100,000 children, `reduce` <=
16 a key, one hint a node. Work: children visited == children due, nodes evaluated == nodes due, binds at a start == 0, slots visited in
rising order. Budgets, recorded with the load and reviewed, not asserted: first tick 100 ns a node (here 91 to 98), start of a child of 10
in 500 ns (not measured here), a stop no more than a start (here, by subtraction), one key due of 1,000,000 in 1 us (here 322 to 617 ns for
a member of 2), all due 10 ns a node (here 6), a quiet map 10 ns (here 6 to 7). Huge pages are a setting, never the default: the first touch
of 1 GiB took 73 s on this host (`scale.md`).

## 9. Each mend and the program a test must run (sketches; spellings as the reviews quote them)

A node whose result nothing uses is wired out (FN-3, hgl_spec#643): a test's program returns the results named here or ends them in `null_sink`.

| Id | Mend | Smallest program, and what it must show |
| --- | --- | --- |
| F1, C6 | Removal stamps the children | `out: dict<i64, Pair>` holds `1: Pair(a: 9, b: 9)`; one evaluation removes key 1 and sets `a: 1`: delta `1: (a: 1, removed: {"b",})` |
| F2, A4, C5 | locals at the start; stamps at the end for a `list<f64, 100>` and a dictionary, with equal results | `out: list<f64, 4>` invalid; `out[i] = 1.0; invalidate(out[j])`, `i == j` at run time: no tick, no `removed`. `out = 1.0; log(last_modified(out))`: the earlier time |
| F3, A1 | Split input invalid in `stop` | `map(f, prices)`, `f` holds `stop { log(valid(price)) }`; remove "a": false |
| F4, G7, A3, C6 | Two planes | `let r = map(f, prices)`, `f` silent: adding "a" ticks `keys(r)`, not `r`, and `valid(r)` is false; `invalidate(out)` in the child later ticks `r` with `removed: {"a",}`, not `keys(r)` |
| F5a | A sample has no delta | `map(f, prices, w)`, `w` a valid window; add a key: the child sees `modified(w)` and `delta_value(w)` is `err` |
| F5b | A flip ticks | `if c { a } else { a }`: a flip of `c` ticks the reader once with the held value |
| F5d, F9, C6 | Tick on validity | `out: set<i64>` never published; add 1 and remove 1 in one evaluation: valid, empty, one tick |
| F6, C8 | Due bit from `start` | `map(f, prices)`, `f`: `start { schedule(scheduler, 0s) }`, `when scheduled() { out = 1 }`: 1 in the cycle the key enters |
| F7 | `held` | `map{join: .outer}(f, xs, ys)`; one cycle removes "a" from `xs` and adds it to `ys`: the child's state survives |
| F8 | Stops first | `map(f, prices, tick)`; `tick` publishes in the cycle "a" leaves: the child of "a" does not run |
| F10, C7 | Ordered form, fresh step | `reduce(sub_, xs, 0)` over a list; invalidate `xs[1]`, set it again: the step's state is fresh |
| F11, G4 | Wanted keys | `let p = prices["a"]` with "a" absent; add "a": `p` ticks. Remove and add later: `p` ticks with the new entry |
| F12 | Feedback holds the delta | A service loop over a `set`: the far end's delta equals the near end's, one step later |
| F13, A5c, C3 | Entries that are designations | `fn pick(p: f64, key: str, book: dict<str, f64>) -> f64 { book[key] }`; `let r = map(pick, prices, book)`: a tick of `book["a"]` gives `delta_value(r)` with "a" only |
| A5b | A result read inside the child | `fn f(p: f64) -> f64 { let m = mid(p); log(m); m }` under `map`: the log and the entry agree in every cycle |
| A2, G3 | Fixed children | `map(f, xs)` with `xs: list<f64, 3>`, `f` logs in `start` and `stop`: three starts in graph order during the graph's start, stops reversed |
| G1 | Equal calls | `let a = f(x, n); let b = f(x, m)`, launch `const n = 1, m = 1`, `f` logs in `start`: one line |
| G5 | Re-pointed set | `a = {1, 2}`, `b = {2, 3}`, `let s = if c { a } else { b }`; flip `c`: added `{3}`, removed `{1}`. The same at every depth: `examples.changed_endpoint` |
| G6 | Away and back | A node sets its `ref` result to `b` and back to `a` in one evaluation: the reader is not evaluated |
| G8, L5 | Wall clock, T | `yield 10ms` a hundred times: times are exact multiples. A wall-clock wake already due: the next cycle (integration tier) |
| G10 | Stepped run | `step(to)` past a pending wake: refused, the wake is not lost |
| S6 | Generation at stop | A `ref` into a `switch` branch, read by a later node in the cycle of the flip: invalid, never the new branch's value |
| A6, L1 | Panic | `fn f(x: i64) -> i64 { when modified(x) { return native_that_panics(x) } stop { log("stopped") } }`: the failure names `f`; "stopped" is logged, also when a second `stop` panics |
| L2 | A walk cut short | `capture(g, d)`: `g` holds a failing node and `map(h, d)`, `h` holds `yield 1s`; fail in the cycle a key is added: the failure stops `g` and every member. The next tick of `d` starts a new `g`; each `h` then yields 1 s after that start |
| L4 | `start_no` | Nodes log in `start` and `stop`; a `switch` flips twice: the stop log is the start log reversed |
| L6, P2-7 | One hint a node | `when modified(x) { schedule(s, 30s, tag: "idle") }`, a million ticks: one cycle 30 s after the last; the queue holds one hint |
| L9, G11 | Order saved | `format(d)` after `a, b, c`, remove `b`, add `z`, add `b`: equal across a checkpoint taken at each cycle |
| P2-2, P2-3 | Storage order, pieces | A diamond `h(f(a), g(a))` built in both storage orders, as one piece and as three: four equal traces, `last_modified` included. Miri on the split |
| G13 | Sources first | An adaptor's value and a timer due at one time: one cycle, and every node of it sees the arrival |
| S1-S10, A7, G12, C2 | The unsafe core | No HGL program: the ten programs of `soundness.md` under Miri in CI, and a key type whose `hash` panics inside an insert |
| C1 | Image and `init` | `fn tagged(x: i64) -> str { state prefix: str = "heap"; when { prefix += "!"; return prefix } }` under `map` with two keys: each child has its own text (and Miri on the start) |
| C3, C11 | Resolver | `map(child, ks, a, b)`, `child` returns `pick(key == "a", a, b)`: a tick of `a` gives a delta with "a" only. 64 readers of `pick_slot(idxs[i], a, b, c, d)`: a tick of `a` evaluates only those that name `a` (count) |
| C4 | Steps | `read_one(pin_tail(xs, latch))`, `xs` empty at the latch: ticks at the first value of `xs` and follows the last position. `read_one(books[v][s])` across a removal and return of `books[v]` |
| C4 | Follower after expiry | A target expires; the producer then returns the empty designation: a `ref` follower runs once, the value reader does not |
| R2 | State of a reference | `follow(route(g, pick(f, x, y), x))`; one cycle moves `inner` from `x` to `y` and turns `g` false: `x` before and after, so the reader is not woken (decision 2 of `references.md`) |
| C5 | Composite word, parts | `watch_quote(Quote(bid: bid, ask: ask))`: `(valid, all_valid)` as one side ticks, then both. A `Quote?` holding `null`: valid and all valid |
| C5 | Window exit | `read_box_delta` over `rolling_window<i64, 3us, 0s>`: at the exit time modified, `delta_value(b).w` is `null`, `valid(b.w)` true |
| C6 | List gap | `delta<list<i64>>(removed: {0, 1})` on `[10, 20]`: size 2, invalid; a `ref` to `xs[0]` has not expired |
| C7 | Member bit | `reduce{associative: true}(sum_q, qs, zero)`, one `Quote` valid but not whole: no result, not `zero` |
| C8 | Start wake, alarm | `if open { watch_any(x) }`, `x` invalid when `open` turns true: `watch_any` does not run. An `alarm` due in a cycle its input ticks: `scheduled()` false |
| C9 | Ended part, site | `capture(inner, x, t)` of `carbon.md` finding 9, `x = 0` at `t + 1us`: `c.error` names the line of `12 // x`; after the error neither 7 nor 8 comes by itself. The next tick of `x` starts a new part, whose source skips the targets that are past |
| C10 | Widening, rank | `read_any_list(pair) + read_priced(hold(t))`, `pair: list<f64, 2>`, `t: atomic<Trade>`, two modules: builds and runs. Nodes of ranks 0 and 1 of one graph failing in one cycle: the report names the node of rank 0 (TIME-2, ERR-17.1) |
| D1 | Nested at the host's rank | `map(f, d)`, `f` of three ranks, feeding `g` outside: every node of a member runs in the host's turn, before `g`; two members failing in one cycle: either report is right |
| D2 | Passive input | `when modified(trade)` reading `quote`: a million ticks of `quote` evaluate the node 0 times (count). A node that passivates `quote`: the same count while passive, and the latest quote at the next trade |
| C12 | Start guard | `map(child, xs)`, `child = ok_start(x) + fail_start(x, 0)`: "started" and "stopped" are both put; the run fails in phase start |
| P2-6 | Growth off the event | A `dict` loaded with 1,000,000 keys, one a cycle: no cycle above a stated bound (bench, not conformance) |

## 10. Refused, differences, open
- **Refused.** Abort on a panic (S 7): CRUN-6 asks for `stop`. Children run by ascending key (L7, O2): a sort in the scheduling path and an
  order over every key type; the order between members is the implementation's [D], so the engine uses slot order and no program may rely on
  it. Storage in `seq` order (P2-2 shows the cost). "A window's exit cycle has no rule" (L11): END-9. A word per slot for the old stamp
  (F2's second option): 8 B on every slot against a list used by few nodes.
- **Not covered.** Observers beyond the second walk (G9: no rules yet). Record and replay of a real-time run (L8): the arrival tap can log
  `(T, instance, count)`; no rule says what. A window through a feedback (F12): not designed. `mesh` will come after version 1; `dynamic-children.md` 5 says what room it has. Values read in place from shared
  memory (C10): `In<T>` is the only door generated code has; the layout of a value outside the block is `memory-types.md`'s.
- **The studies beside this one.** Taken, and cited where used: from `scale.md` the due word in the header, the host's arrays, level arrays
  for `reduce`, lists of hooks and drops, and its limits as counting tests; from `dynamic-children.md` the result column and paths; from
  the study of contexts that a captured input is an `OuterOff`, so a child's start does nothing for it. Differences: (1) `scale.md` 6.1: 32-bit
  stamps in their own runs from slice 1 (4 B a node, no time lost in its run). Here 64 bits beside the value in slice 1: a re-base is a pass
  over old stamps in a design with no pass, and END-6 then rests on the compiler finding every read of a time; the views of section 3 keep
  the change inside the emitter (its question 2 for the owner). (2) `scale.md` 6.3: hints per host in buckets. Taken in part: hints grouped
  by time in one queue for the run (section 4, measured); buckets per host are not built. (3) `scale.md` 7.1: stop in reverse slot order.
  CRUN-6 gives the order; `start_no` costs 8 B a child, no list, no work at a stop, one sort at the end. (4) `dynamic-children.md` raises
  `gen` at the free, so a reader sees a stopped child's value in the stop cycle. Here at the stop: the entry is removed in that cycle
  (MAP-10), so a read through a designation says invalid (inference), and S6 does not rest on two slots. Its header `{started_at,
  stopped_at}` is `start_no` here. (5) `references.md`: its form S is taken whole (section 5); its five questions go to the owner as it
  states them. `memory-types.md` was not in this folder to read.
- **For the owner, through the architect's batch.** What runs after a captured failure (L3, O1): answered, nothing of the part. The order of a `for` over a `dict` (O5):
  slot order here, and no order is promised (OPEN.md A1). A `ref` through a feedback (S11). A launch figure for the size of a collection (P2-6): answered, none.
  Whether `capture` may take a panic (here: no). The width of a stamp (`scale.md` question 2; R1 keeps 64 bits). Before slice 3 (170278):
  `memory-types.md` and this document differ on the slot layout, on moving small stores and on shared text; R1 needs none of them and keeps
  `Send + Sync`.
- **Ruled (170601).** Of these: stop goes by structure, not by `start_no` (difference 3); slot layout and small stores as `memory-types.md` has them, shared text with an atomic count; a `ref` through a feedback carries the value.

## Decisions
| # | Question | Options | State |
| --- | --- | --- | --- |
| 1 | Storage | a) one block per instance, split borrows, unsafe core with `Stored`; b) cell arenas | a, agreed (170278) |
| 2 | Storage order | a) along the event path, apart from `seq`; b) follows `seq` | a, agreed |
| 3 | Pieces | a) the contract speaks of pieces from R1, one node a piece; b) merging inside slice 1; c) one node a call | a, agreed; merging itself is open (section 2) |
| 4 | Passive inputs | a) declared passive and never switched: not subscribed; switched: the reader filters; b) an edge bit; c) a list the reader leaves and joins | a, agreed, and built in 2d (#3169). c for inputs passivated at run time comes in a slice of its own, at the latest with 4d, whose ended parts need it |
| 5 | References | a) one resolver a reference, plain readers, values of 16 B or less copied; b) each reader resolves; c) links re-pointed | a recommended; not ruled |
| 6 | A panic in node code | a) engine fault, every `stop` runs; b) abort | a, agreed (CRUN-6) |
| 7 | Order between children of one `map` | | Decided by the owner [D]: the implementation's; slot order here |
| 8 | Rust crates | a) one per HGL module; b) one per program | a recommended; not ruled |
